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

/// How often the screen is looked at while waiting on it.
const POLL: Duration = Duration::from_millis(50);

/// A running command and the terminal it writes to.
pub struct Session {
    pty: Pty,
    terminal: Terminal,
    /// When the whole capture must be done.
    deadline: Instant,
    timeout: Duration,
    /// Everything the command wrote, kept only when asked for.
    transcript: Option<Vec<u8>>,
    /// The command's output ended, so the screen changes no more.
    ended: bool,
}

impl Session {
    /// Starts `command` in a terminal of `size` with `setup`'s cells and colors, to be done with
    /// within `timeout`; with `transcript`, everything it writes is kept for [`Session::finish`].
    pub fn start(
        command: &pty::Command<'_>,
        size: Size,
        setup: &Setup,
        timeout: Duration,
        transcript: bool,
    ) -> eyre::Result<Self> {
        let mut terminal = Terminal::new(size, setup)?;
        let term = command
            .env
            .iter()
            .rev()
            .find(|(key, _)| key == "TERM")
            .and_then(|(_, value)| value.to_str())
            .unwrap_or("xterm-256color");
        terminal.answer_queries(term)?;
        let pty = Pty::spawn(command, size, setup.cell_width, setup.cell_height)?;
        Ok(Self {
            pty,
            terminal,
            deadline: Instant::now() + timeout,
            timeout,
            transcript: transcript.then(Vec::new),
            ended: false,
        })
    }

    /// Runs the command until its output ends and returns everything it wrote.
    ///
    /// # Errors
    ///
    /// Returns an error when the output does not end before the timeout, or is longer than
    /// `max_bytes`.
    pub fn finish(mut self, max_bytes: usize) -> eyre::Result<Vec<u8>> {
        while !self.ended {
            self.check_deadline("end; give --size to capture a program that keeps running")?;
            self.pump(Instant::now() + POLL)?;
            if self
                .transcript
                .as_ref()
                .is_some_and(|bytes| bytes.len() > max_bytes)
            {
                eyre::bail!("the command wrote more than {max_bytes} bytes");
            }
        }
        Ok(self.transcript.unwrap_or_default())
    }

    /// Runs one step, calling `shot` with the screen in every color of `variants` for a shot.
    ///
    /// # Errors
    ///
    /// Returns an error when the step does not finish before the timeout, or the command exits
    /// before showing what a step waits for.
    pub fn run(
        &mut self,
        step: &Step,
        variants: &[Colors],
        mut shot: impl FnMut(&str, Vec<Grid>),
    ) -> eyre::Result<()> {
        match step {
            Step::Wait(text) => self.wait(text),
            Step::Type(bytes) | Step::Send(bytes) => {
                self.pty.write(bytes.clone());
                Ok(())
            }
            Step::Key(keys) => {
                for key in keys {
                    // Each key is encoded for the modes the ones before it may have changed.
                    let bytes = self.terminal.encode_key(key)?;
                    self.pty.write(bytes);
                    self.pump(Instant::now())?;
                }
                Ok(())
            }
            Step::Settle => self.settle(),
            Step::Sleep(duration) => {
                let until = Instant::now() + *duration;
                while Instant::now() < until {
                    self.pump(until.min(Instant::now() + POLL))?;
                }
                Ok(())
            }
            Step::Shot(name) => {
                self.settle()?;
                shot(name, self.grids(variants)?);
                Ok(())
            }
        }
    }

    /// The screen in each of `variants`' colors, the first being the terminal's own.
    fn grids(&mut self, variants: &[Colors]) -> eyre::Result<Vec<Grid>> {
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

    /// Waits until a row of the screen shows `text`.
    fn wait(&mut self, text: &str) -> eyre::Result<()> {
        loop {
            if shows(&self.terminal.grid()?, text) {
                return Ok(());
            }
            if self.ended {
                eyre::bail!("the command's output ended before the screen showed {text:?}");
            }
            self.check_deadline(&format!("show {text:?}"))?;
            self.pump(Instant::now() + POLL)?;
        }
    }

    /// Waits until the screen has shown something and held still for [`SETTLE`] with no
    /// synchronized update open, or the command's output ended.
    fn settle(&mut self) -> eyre::Result<()> {
        let mut screen = self.terminal.grid()?;
        let mut changed = Instant::now();
        loop {
            if self.ended {
                return Ok(());
            }
            if changed.elapsed() >= SETTLE && !blank(&screen) && !self.terminal.held()? {
                return Ok(());
            }
            self.check_deadline("settle")?;
            self.pump(Instant::now() + POLL)?;
            let now = self.terminal.grid()?;
            if now != screen {
                screen = now;
                changed = Instant::now();
            }
        }
    }

    /// Feeds the command's output to the terminal and sends back the terminal's replies, until
    /// `until` or the output ends.
    fn pump(&mut self, until: Instant) -> eyre::Result<()> {
        loop {
            match self.pty.read(until.min(self.deadline)) {
                Output::Bytes(bytes) => {
                    self.terminal.write(&bytes);
                    if let Some(transcript) = &mut self.transcript {
                        transcript.extend_from_slice(&bytes);
                    }
                    let replies = self.terminal.take_replies();
                    if !replies.is_empty() {
                        self.pty.write(replies);
                    }
                    if self.terminal.resized()? {
                        eyre::bail!(
                            "the command changed the terminal's size, which a screenshot cannot \
                             follow"
                        );
                    }
                }
                Output::End => {
                    self.ended = true;
                    return Ok(());
                }
                Output::Nothing => return Ok(()),
            }
        }
    }

    fn check_deadline(&self, what: &str) -> eyre::Result<()> {
        if Instant::now() >= self.deadline {
            eyre::bail!(
                "the command did not {what} within the {}s timeout",
                self.timeout.as_secs_f32()
            );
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
