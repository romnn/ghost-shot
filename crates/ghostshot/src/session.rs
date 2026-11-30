//! A command running in a pseudo-terminal that libghostty-vt emulates, driven step by step and
//! captured screen by screen.

use std::time::{Duration, Instant};

use color_eyre::eyre;

use crate::cli::Size;
use crate::grid::Grid;
use crate::pty::{self, Output, Pty};
use crate::scenario::Step;
use crate::terminal::{Colors, Setup, Terminal};

/// How long the screen must hold still to count as settled.
const SETTLE: Duration = Duration::from_millis(500);

/// How often the screen is looked at while nothing arrives.
const POLL: Duration = Duration::from_millis(50);

/// How long a command may take to act on input sent after the last shot, such as a key that
/// quits it, before it is stopped.
const GRACE: Duration = Duration::from_secs(1);

/// A running command and the terminal it writes to.
pub struct Session {
    pty: Pty,
    terminal: Terminal,
    /// When the whole capture must be done.
    deadline: Instant,
    timeout: Duration,
    /// Everything the command wrote, kept only when asked for, up to its limit.
    transcript: Option<(Vec<u8>, usize)>,
    /// The command's output ended, so the screen changes no more.
    ended: bool,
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
        let term = command
            .env
            .iter()
            .rev()
            .find(|(key, _)| key == "TERM")
            .and_then(|(_, value)| value.to_str())
            .unwrap_or("xterm-256color");
        let terminal = Terminal::running(size, setup, term)?;
        let pty = Pty::spawn(command, size, setup.cell_width, setup.cell_height)?;
        Ok(Self {
            pty,
            terminal,
            deadline: Instant::now() + timeout,
            timeout,
            transcript: transcript.map(|limit| (Vec::new(), limit)),
            ended: false,
        })
    }

    /// Runs the command until its output ends and returns everything it wrote.
    ///
    /// # Errors
    ///
    /// Returns an error when the command does not end before the timeout, fails, or writes more
    /// than the transcript's limit.
    pub fn finish(mut self) -> eyre::Result<Vec<u8>> {
        while !self.ended {
            self.next("end; give --size to capture a program that keeps running")?;
        }
        self.check_exit()?;
        Ok(self.transcript.map(|(bytes, _)| bytes).unwrap_or_default())
    }

    /// Runs a step other than a shot.
    ///
    /// # Errors
    ///
    /// Returns an error when the step does not finish before the timeout, or the command ends
    /// before showing what a step waits for.
    pub fn run(&mut self, step: &Step) -> eyre::Result<()> {
        match step {
            Step::Wait(text) => self.wait(text),
            Step::Send(bytes) => {
                self.pty.write(bytes.clone());
                Ok(())
            }
            Step::Key(keys) => {
                for key in keys {
                    // Each key is encoded for the modes the ones before it may have changed.
                    let bytes = self.terminal.encode_key(key)?;
                    self.pty.write(bytes);
                    self.drain()?;
                }
                Ok(())
            }
            // A shot settles first, and captures through `Session::shot`.
            Step::Settle | Step::Shot(_) => self.settle(),
            Step::Sleep(duration) => {
                let until = Instant::now() + *duration;
                if until > self.deadline {
                    eyre::bail!(
                        "sleeping {}s would pass the {}s timeout",
                        duration.as_secs_f32(),
                        self.timeout.as_secs_f32()
                    );
                }
                while Instant::now() < until {
                    self.read(until)?;
                }
                Ok(())
            }
        }
    }

    /// Settles, then captures the screen in each of `variants`' colors, the first being the
    /// terminal's own.
    ///
    /// # Errors
    ///
    /// Returns an error when the screen does not settle before the timeout.
    pub fn shot(&mut self, variants: &[Colors]) -> eyre::Result<Vec<Grid>> {
        self.settle()?;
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

    /// Gives the command [`GRACE`] to act on the input sent after the last shot, such as a key
    /// that quits it, before it is stopped.
    pub fn wind_down(mut self) -> eyre::Result<()> {
        let until = (Instant::now() + GRACE).min(self.deadline);
        while !self.ended && Instant::now() < until {
            self.read(until)?;
        }
        Ok(())
    }

    /// Waits until a row of a complete frame shows `text`.
    fn wait(&mut self, text: &str) -> eyre::Result<()> {
        loop {
            if !self.terminal.held()? && shows(&self.terminal.grid()?, text) {
                return Ok(());
            }
            if self.ended {
                self.check_exit()?;
                eyre::bail!("the command's output ended before the screen showed {text:?}");
            }
            self.next(&format!("show {text:?}"))?;
        }
    }

    /// Waits until the screen has shown something and held still for [`SETTLE`] with no
    /// synchronized update open, or the command's output ended.
    fn settle(&mut self) -> eyre::Result<()> {
        let mut screen = self.terminal.grid()?;
        let mut changed = Instant::now();
        loop {
            if self.ended {
                self.check_exit()?;
                if self.terminal.held()? {
                    eyre::bail!("the command ended within a synchronized update it never drew");
                }
                return Ok(());
            }
            if changed.elapsed() >= SETTLE && !blank(&screen) && !self.terminal.held()? {
                return Ok(());
            }
            self.next("settle")?;
            let now = self.terminal.grid()?;
            if now != screen {
                screen = now;
                changed = Instant::now();
            }
        }
    }

    /// Reads the next chunk of output, or waits [`POLL`] for one, failing past the deadline.
    fn next(&mut self, what: &str) -> eyre::Result<()> {
        if Instant::now() >= self.deadline {
            eyre::bail!(
                "the command did not {what} within the {}s timeout",
                self.timeout.as_secs_f32()
            );
        }
        self.read((Instant::now() + POLL).min(self.deadline))?;
        Ok(())
    }

    /// Reads whatever output is waiting, without waiting for more.
    fn drain(&mut self) -> eyre::Result<()> {
        while !self.ended && Instant::now() < self.deadline {
            if !self.read(Instant::now())? {
                break;
            }
        }
        Ok(())
    }

    /// Feeds the next chunk of output to the terminal, waiting until `until` for it, and sends
    /// back the terminal's replies; returns whether a chunk came.
    fn read(&mut self, until: Instant) -> eyre::Result<bool> {
        let bytes = match self.pty.read(until)? {
            Output::Bytes(bytes) => bytes,
            Output::End => {
                self.ended = true;
                return Ok(false);
            }
            Output::Nothing => return Ok(false),
        };
        self.terminal.write(&bytes);
        if let Some((transcript, limit)) = &mut self.transcript {
            transcript.extend_from_slice(&bytes);
            if transcript.len() > *limit {
                eyre::bail!("the command wrote more than {limit} bytes");
            }
        }
        let replies = self.terminal.take_replies();
        if !replies.is_empty() {
            self.pty.write(replies);
        }
        if self.terminal.resized()? {
            eyre::bail!(
                "the command changed the terminal's size, which a screenshot cannot follow"
            );
        }
        Ok(true)
    }

    /// Fails when the command, whose output ended, exited unsuccessfully.
    fn check_exit(&mut self) -> eyre::Result<()> {
        // The output can end a moment before the command is reaped.
        let status = loop {
            if let Some(status) = self.pty.exit_status()? {
                break status;
            }
            if Instant::now() >= self.deadline {
                eyre::bail!("the command closed its output but did not exit within the timeout");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if !status.success() {
            eyre::bail!("the command failed, {status}");
        }
        Ok(())
    }
}

/// Whether a row of `grid` shows `text`.
fn shows(grid: &Grid, text: &str) -> bool {
    grid.rows.iter().any(|row| {
        let line: String = row
            .iter()
            .filter(|cell| !cell.spacer)
            .map(|cell| {
                if cell.text.is_empty() {
                    " "
                } else {
                    cell.text.as_str()
                }
            })
            .collect();
        line.contains(text)
    })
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
