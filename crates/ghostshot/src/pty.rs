//! A command running in a pseudo-terminal, with its output and input on threads of their own so
//! that the one thread owning the terminal never blocks on either.

use std::ffi::OsString;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use color_eyre::eyre::{self, WrapErr as _};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::cli::Size;

/// How to start the command.
pub struct Command<'a> {
    /// The program and its arguments.
    pub argv: &'a [String],
    /// Variables set over ghostshot's own environment, after `TERM` and `COLORTERM`.
    pub env: &'a [(OsString, OsString)],
    pub cwd: Option<&'a PathBuf>,
}

/// What reading the command's output gave.
pub enum Output {
    Bytes(Vec<u8>),
    /// The output ended: the command and every process it shared the terminal with exited.
    End,
    /// Nothing came before the deadline.
    Nothing,
}

/// A command running in a pseudo-terminal.
pub struct Pty {
    child: Box<dyn Child + Send + Sync>,
    /// The terminal's side, closed on Windows once the command exits.
    master: Option<Box<dyn MasterPty + Send>>,
    output: Receiver<Vec<u8>>,
    input: Sender<Vec<u8>>,
    ended: bool,
}

impl Pty {
    /// Starts `command` in a terminal of `size` cells, each `cell_width` by `cell_height` pixels.
    pub fn spawn(
        command: &Command<'_>,
        size: Size,
        cell_width: u32,
        cell_height: u32,
    ) -> eyre::Result<Self> {
        let Size { cols, rows } = size;
        // The pixel size is the whole screen's, which programs divide by the cells to size images.
        let pixels = |cells: u16, cell: u32| u16::try_from(u32::from(cells) * cell).unwrap_or(0);
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: pixels(cols, cell_width),
                pixel_height: pixels(rows, cell_height),
            })
            .map_err(|err| eyre::eyre!("failed to open a pseudo-terminal: {err}"))?;
        let [program, args @ ..] = command.argv else {
            eyre::bail!("--execute needs a command");
        };
        let mut builder = CommandBuilder::new(program);
        builder.args(args);
        builder.env("TERM", "xterm-256color");
        builder.env("COLORTERM", "truecolor");
        for (key, value) in command.env {
            builder.env(key, value);
        }
        let cwd = match command.cwd {
            Some(cwd) => cwd.clone(),
            None => std::env::current_dir()?,
        };
        builder.cwd(cwd);
        let child = pair
            .slave
            .spawn_command(builder)
            .map_err(|err| eyre::eyre!("failed to run {program}: {err}"))?;
        // The command holds the terminal now; ghostshot's copy would keep its output open.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| eyre::eyre!("failed to read the pseudo-terminal: {err}"))?;
        let (output_sender, output) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = vec![0; 64 * 1024];
            // A read error is how Linux reports that the command side closed.
            while let Ok(read @ 1..) = reader.read(&mut buffer) {
                let chunk = buffer.get(..read).unwrap_or_default().to_vec();
                if output_sender.send(chunk).is_err() {
                    break;
                }
            }
        });

        let mut writer = pair
            .master
            .take_writer()
            .map_err(|err| eyre::eyre!("failed to write the pseudo-terminal: {err}"))?;
        let (input, input_receiver) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for bytes in input_receiver {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });

        Ok(Self {
            child,
            master: Some(pair.master),
            output,
            input,
            ended: false,
        })
    }

    /// The command's next output, waiting until `deadline` at most.
    pub fn read(&mut self, deadline: Instant) -> Output {
        if self.ended {
            return Output::End;
        }
        let timeout = deadline.saturating_duration_since(Instant::now());
        match self.output.recv_timeout(timeout) {
            Ok(bytes) => Output::Bytes(bytes),
            Err(RecvTimeoutError::Timeout) => {
                // Windows' pseudo-console keeps its output open after the command exits, until
                // it is closed, which hands over what is left and ends it. Elsewhere closing the
                // terminal's side would drop the unread output, which ends by itself.
                if cfg!(windows) && matches!(self.child.try_wait(), Ok(Some(_))) {
                    self.master = None;
                }
                Output::Nothing
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.ended = true;
                Output::End
            }
        }
    }

    /// Sends `bytes` to the command as its input.
    pub fn write(&self, bytes: Vec<u8>) {
        // The writer stops only once the command is gone, when input no longer matters.
        self.input.send(bytes).ok();
    }

    /// Stops the command if it still runs.
    pub fn kill(&mut self) -> eyre::Result<()> {
        if self.child.try_wait()?.is_none() {
            self.child.kill().wrap_err("failed to stop the command")?;
        }
        Ok(())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // A screenshot never waits for the command after its last shot.
        self.kill().ok();
    }
}
