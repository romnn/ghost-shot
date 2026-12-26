//! A command running in a pseudo-terminal that libghostty-vt emulates, driven step by step and
//! captured screen by screen.
//!
//! One loop owns everything the steps depend on: the frame a viewer sees, when it last changed,
//! whether the output ended and how the command exited. [`Session::drive_until`] takes turns of
//! reading output until a step's condition on that state holds, so every step shares the same
//! deadline, query answers and notion of a visible frame.

use std::time::{Duration, Instant};

use color_eyre::eyre;
use portable_pty::ExitStatus;

use crate::cli::Size;
use crate::grid::{Cell, Grid};
use crate::pty::{self, Output, Pty};
use crate::scenario::Step;
use crate::terminal::{Colors, Setup, Terminal};

/// How long the screen must hold still to count as settled.
const SETTLE: Duration = Duration::from_millis(500);

/// How long a turn waits for output before looking at the clock again.
const POLL: Duration = Duration::from_millis(50);

/// How long a command may take to act on input sent after the last shot, such as a key that
/// quits it, before it is stopped.
const GRACE: Duration = Duration::from_secs(1);

/// How long the output of a failed command must pause to be over where another process keeps the
/// terminal open, so that it does not end.
const LAST_OUTPUT: Duration = Duration::from_millis(100);

/// Everything a command wrote, up to a limit.
struct Transcript {
    bytes: Vec<u8>,
    limit: usize,
}

/// The command did not do what a step waited for before the timeout.
#[derive(Debug, thiserror::Error)]
#[error("the command did not {what} within the {}s timeout{screen}", .after.as_secs_f32())]
struct Timeout {
    what: String,
    after: Duration,
    /// [`Session::screen`] at the timeout.
    screen: String,
}

/// A running command and the terminal it writes to.
pub struct Session {
    pty: Pty,
    terminal: Terminal,
    /// When the whole capture must be done.
    deadline: Instant,
    timeout: Duration,
    /// Everything the command wrote, kept only when asked for, up to its limit; a transcript is
    /// all such a session captures, so it keeps no frames.
    transcript: Option<Transcript>,
    /// The frame a viewer sees: the screen after the last output read outside a synchronized
    /// update.
    frame: Grid,
    /// When the frame last changed.
    shown_at: Instant,
    held: bool,
    ended: bool,
    /// Whether the command exited, successfully, since [`Session::turn`] fails otherwise.
    exited: bool,
    /// When the next turn ends at the latest, for a condition waiting for a time.
    wake: Instant,
}

impl Session {
    /// Starts `command` in a terminal of `size` with `setup`'s cells and colors, to be done with
    /// within `timeout`; with `transcript`, everything it writes is kept for [`Session::finish`],
    /// up to that many bytes.
    pub fn start(
        command: &pty::Command<'_>,
        size: Size,
        setup: &Setup,
        timeout: Duration,
        transcript: Option<usize>,
    ) -> eyre::Result<Self> {
        let deadline = Instant::now() + timeout;
        let term = command
            .env
            .iter()
            .rev()
            .find(|variable| variable.name == "TERM")
            .and_then(|variable| variable.value.to_str())
            .unwrap_or("xterm-256color");
        let terminal = Terminal::running(size, setup, term)?;
        let frame = terminal.grid()?;
        let pty = Pty::spawn(command, size, setup.cell_width, setup.cell_height)?;
        Ok(Self {
            pty,
            terminal,
            deadline,
            timeout,
            transcript: transcript.map(|limit| Transcript {
                bytes: Vec::new(),
                limit,
            }),
            frame,
            shown_at: Instant::now(),
            held: false,
            ended: false,
            exited: false,
            wake: Instant::now() + POLL,
        })
    }

    /// Runs the command until it ends and returns everything it wrote.
    ///
    /// # Errors
    ///
    /// Returns an error when the command does not end before the timeout, fails, or writes more
    /// than the transcript's limit.
    pub fn finish(mut self) -> eyre::Result<Vec<u8>> {
        self.drive_until("end", |session| Ok(session.over().then_some(())))
            .map_err(|err| {
                // Only a command still running at the timeout wants --size.
                if err.is::<Timeout>() {
                    err.wrap_err("give --size to capture a program that keeps running")
                } else {
                    err
                }
            })?;
        Ok(self
            .transcript
            .map(|transcript| transcript.bytes)
            .unwrap_or_default())
    }

    /// Runs a step other than a shot, which [`Session::shot`] takes.
    ///
    /// # Errors
    ///
    /// Returns an error when the step does not finish before the timeout, or the command ends
    /// before showing what a step waits for.
    pub fn run(&mut self, step: &Step) -> eyre::Result<()> {
        match step {
            Step::Wait(text) => self.drive_until(&format!("show {text:?}"), |session| {
                if session
                    .frame
                    .rows
                    .iter()
                    .any(|row| line(row).contains(text))
                {
                    return Ok(Some(()));
                }
                if session.over() {
                    eyre::bail!(
                        "the command ended before the screen showed {text:?}{}",
                        session.screen()?
                    );
                }
                Ok(None)
            }),
            Step::Send(bytes) => self.pty.write(bytes.clone()),
            Step::Key(keys) => {
                for key in keys {
                    // Each key is encoded for the modes the output before it turned on.
                    let bytes = self.terminal.encode_key(key)?;
                    self.pty.write(bytes)?;
                    self.drain()?;
                }
                Ok(())
            }
            Step::Sleep(duration) => {
                let until = Instant::now() + *duration;
                if until > self.deadline {
                    eyre::bail!(
                        "sleeping {}s would pass the {}s timeout",
                        duration.as_secs_f32(),
                        self.timeout.as_secs_f32()
                    );
                }
                self.drive_until("sleep", |session| {
                    session.wake = session.wake.min(until);
                    Ok((Instant::now() >= until).then_some(()))
                })
            }
            Step::Settle | Step::Shot(_) => self.settle(),
        }
    }

    /// Settles, then captures the frame in each of `variants`' colors, the first being the
    /// terminal's own.
    ///
    /// # Errors
    ///
    /// Returns an error when the screen does not settle before the timeout.
    pub fn shot(&mut self, variants: &[Colors]) -> eyre::Result<Vec<Grid>> {
        self.settle()?;
        // A settled frame is the screen as it is, which each variant recolors.
        let mut grids = Vec::with_capacity(variants.len());
        for colors in variants {
            self.terminal.set_colors(colors)?;
            grids.push(self.terminal.grid()?);
        }
        if let Some(first) = variants.first() {
            self.terminal.set_colors(first)?;
        }
        Ok(grids)
    }

    /// Gives the command [`GRACE`] to act on input sent after the last shot, such as a key that
    /// quits it, before it is stopped.
    ///
    /// # Errors
    ///
    /// Returns an error when the command exits unsuccessfully meanwhile.
    pub fn wind_down(mut self) -> eyre::Result<()> {
        let until = (Instant::now() + GRACE).min(self.deadline);
        self.drive_until("stop", |session| {
            if session.over() {
                return Ok(Some(()));
            }
            Ok((Instant::now() >= until).then_some(()))
        })
    }

    /// Takes turns until `ready` gives a value, failing at the deadline; `what` says what the
    /// command did not do in time.
    fn drive_until<T>(
        &mut self,
        what: &str,
        mut ready: impl FnMut(&mut Self) -> eyre::Result<Option<T>>,
    ) -> eyre::Result<T> {
        loop {
            if let Some(value) = ready(self)? {
                return Ok(value);
            }
            if Instant::now() >= self.deadline {
                return Err(self.timed_out(what)?);
            }
            // A condition that waits for a time sets the turn to end then.
            let wake = std::mem::replace(&mut self.wake, Instant::now() + POLL);
            self.turn(wake.saturating_duration_since(Instant::now()).min(POLL))?;
        }
    }

    /// Reads the output that is already waiting, without waiting for more.
    fn drain(&mut self) -> eyre::Result<()> {
        loop {
            if Instant::now() >= self.deadline {
                return Err(self.timed_out("take its keys")?);
            }
            if !self.turn(Duration::ZERO)? {
                return Ok(());
            }
        }
    }

    /// The error for what the command did not do in time.
    fn timed_out(&self, what: &str) -> eyre::Result<eyre::Report> {
        Ok(Timeout {
            what: what.to_owned(),
            after: self.timeout,
            screen: self.screen()?,
        }
        .into())
    }

    /// Waits until the frame has shown something and held still for [`SETTLE`] with no
    /// synchronized update open, or the command ended.
    ///
    /// The frame must hold still from now on, too, since input just sent may not have shown yet.
    fn settle(&mut self) -> eyre::Result<()> {
        let start = Instant::now();
        self.drive_until("settle", |session| {
            if session.ended {
                if !session.exited {
                    return Ok(None);
                }
                if session.held {
                    eyre::bail!(
                        "the command ended within a synchronized update it never drew{}",
                        session.screen()?
                    );
                }
                return Ok(Some(()));
            }
            let still = session.shown_at.max(start).elapsed() >= SETTLE;
            Ok((still && !session.held && !blank(&session.frame)).then_some(()))
        })
    }

    /// Whether the command's output ended and it was reaped.
    fn over(&self) -> bool {
        self.ended && self.exited
    }

    /// The text a viewer sees, to end an error message with.
    fn screen(&self) -> eyre::Result<String> {
        if self.transcript.is_some() {
            Ok(quote(&self.terminal.rows()?))
        } else {
            Ok(quote(&self.frame.rows))
        }
    }

    /// Reads one chunk of output, waiting up to `wait` for it, and takes it in; returns whether a
    /// chunk came.
    ///
    /// # Errors
    ///
    /// Returns an error when the command failed.
    fn turn(&mut self, wait: Duration) -> eyre::Result<bool> {
        if !self.exited
            && let Some(status) = self.pty.exit_status()?
        {
            if !status.success() {
                return Err(self.failure(&status)?);
            }
            self.exited = true;
        }
        match self.pty.read((Instant::now() + wait).min(self.deadline))? {
            Output::Bytes(bytes) => {
                self.take(&bytes)?;
                Ok(true)
            }
            Output::End => {
                self.ended = true;
                // The output is over, so only the command's exit is left to wait for.
                if !self.exited {
                    std::thread::sleep(wait.min(Duration::from_millis(5)));
                }
                Ok(false)
            }
            Output::Nothing => Ok(false),
        }
    }

    /// The error for a command that exited with `status`, once its last output was read.
    fn failure(&mut self, status: &ExitStatus) -> eyre::Result<eyre::Report> {
        while Instant::now() < self.deadline
            && let Output::Bytes(bytes) = self
                .pty
                .read((Instant::now() + LAST_OUTPUT).min(self.deadline))?
        {
            self.terminal.write(&bytes);
        }
        // Nothing ends a synchronized update that the command left open, so what it wrote counts.
        let screen = quote(&self.terminal.rows()?);
        Ok(eyre::eyre!("the command failed, {status}{screen}"))
    }

    /// Feeds output to the terminal, answers its queries and updates the frame.
    fn take(&mut self, bytes: &[u8]) -> eyre::Result<()> {
        self.terminal.write(bytes);
        let replies = self.terminal.take_replies();
        if !replies.is_empty() {
            self.pty.write(replies)?;
        }
        if self.terminal.resized()? {
            eyre::bail!(
                "the command changed the terminal's size, which a screenshot cannot follow"
            );
        }
        if let Some(Transcript { bytes: kept, limit }) = &mut self.transcript {
            kept.extend_from_slice(bytes);
            if kept.len() > *limit {
                eyre::bail!("the command wrote more than {limit} bytes");
            }
            return Ok(());
        }
        // A synchronized update shows nothing until it ends, when what it drew shows at once.
        if self.terminal.held()? {
            self.held = true;
        } else {
            let frame = self.terminal.grid()?;
            if frame != self.frame {
                self.frame = frame;
                self.shown_at = Instant::now();
            }
            self.held = false;
        }
        Ok(())
    }
}

/// The text of a screen to end an error message with, without its blank rows, or nothing for one
/// without text.
fn quote(rows: &[Vec<Cell>]) -> String {
    let mut quoted = String::new();
    for row in rows {
        let line = line(row);
        if !line.trim().is_empty() {
            quoted.push('\n');
            quoted.push_str(line.trim_end());
        }
    }
    if !quoted.is_empty() {
        quoted.insert_str(0, "; its screen showed:");
    }
    quoted
}

/// The text a row of the screen shows, with a space for each empty cell.
fn line(row: &[Cell]) -> String {
    row.iter()
        .filter(|cell| !cell.spacer)
        .map(|cell| {
            if cell.text.is_empty() {
                " "
            } else {
                cell.text.as_str()
            }
        })
        .collect()
}

/// Whether the screen shows nothing yet: no text, colored cell or image.
fn blank(grid: &Grid) -> bool {
    grid.placements.is_empty()
        && grid
            .rows
            .iter()
            .flatten()
            .all(|cell| cell.text.trim().is_empty() && cell.bg.is_none())
}
