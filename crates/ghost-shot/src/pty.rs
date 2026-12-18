//! A command running in a pseudo-terminal, with its output and input on threads of their own so
//! that the one thread owning the terminal never blocks on either.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::time::Instant;

use color_eyre::eyre::{self, WrapErr as _};
use portable_pty::{Child, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system};

use crate::cli::{EnvVar, Size};

/// How many chunks of output may wait to be read, so a flood of output waits for the terminal
/// instead of filling memory.
const QUEUED_CHUNKS: usize = 16;

/// How many writes of input and replies may wait for the command to read them.
const QUEUED_WRITES: usize = 256;

/// How to start the command.
pub struct Command<'a> {
    /// The program and its arguments.
    pub argv: &'a [String],
    /// Variables set over ghost-shot's own environment, after `TERM` and `COLORTERM`.
    pub env: &'a [EnvVar],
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
    output: Receiver<std::io::Result<Vec<u8>>>,
    input: SyncSender<Vec<u8>>,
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
        let pixels = |cells: u16, cell: u32| {
            u16::try_from(u32::from(cells) * cell).map_err(|_| {
                eyre::eyre!(
                    "a terminal of {cols}x{rows} cells of {cell_width}x{cell_height} pixels is \
                     more pixels than a terminal reports"
                )
            })
        };
        let size = PtySize {
            rows,
            cols,
            pixel_width: pixels(cols, cell_width)?,
            pixel_height: pixels(rows, cell_height)?,
        };
        let [program, args @ ..] = command.argv else {
            eyre::bail!("--execute needs a command");
        };
        let cwd = match command.cwd {
            // A directory that is not one would silently run the command in the home directory.
            Some(cwd) if !cwd.is_dir() => eyre::bail!("--cwd {} is not a directory", cwd.display()),
            Some(cwd) => cwd.clone(),
            None => std::env::current_dir()?,
        };
        let pair = native_pty_system()
            .openpty(size)
            .map_err(|err| eyre::eyre!("failed to open a pseudo-terminal: {err}"))?;
        let mut builder = CommandBuilder::new(program);
        builder.args(args);
        builder.env("TERM", "xterm-256color");
        builder.env("COLORTERM", "truecolor");
        for EnvVar { name, value } in command.env {
            builder.env(name, value);
        }
        builder.cwd(cwd);
        let child = pair
            .slave
            .spawn_command(builder)
            .map_err(|err| eyre::eyre!("failed to run {program}: {err}"))?;
        // The command holds the terminal now; ghost-shot's copy would keep its output open.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| eyre::eyre!("failed to read the pseudo-terminal: {err}"))?;
        let (output_sender, output) = mpsc::sync_channel(QUEUED_CHUNKS);
        std::thread::spawn(move || {
            let mut buffer = vec![0; 64 * 1024];
            loop {
                let chunk = match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => Ok(buffer.get(..read).unwrap_or_default().to_vec()),
                    Err(err) => Err(err),
                };
                let failed = chunk.is_err();
                if output_sender.send(chunk).is_err() || failed {
                    break;
                }
            }
        });

        let mut writer = pair
            .master
            .take_writer()
            .map_err(|err| eyre::eyre!("failed to write the pseudo-terminal: {err}"))?;
        let (input, input_receiver) = mpsc::sync_channel::<Vec<u8>>(QUEUED_WRITES);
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
        })
    }

    /// The command's next output, waiting until `deadline` at most.
    ///
    /// # Errors
    ///
    /// Returns an error when reading the terminal fails.
    pub fn read(&mut self, deadline: Instant) -> eyre::Result<Output> {
        let timeout = deadline.saturating_duration_since(Instant::now());
        match self.output.recv_timeout(timeout) {
            Ok(Ok(bytes)) => Ok(Output::Bytes(bytes)),
            Ok(Err(err)) => Err(err).wrap_err("failed to read the command's output"),
            Err(RecvTimeoutError::Timeout) => {
                // Windows' pseudo-console keeps its output open after the command exits, until
                // it is closed, which hands over what is left and ends it. Elsewhere closing the
                // terminal's side would drop the unread output, which ends by itself.
                if cfg!(windows) && self.exit_status()?.is_some() {
                    self.close();
                }
                Ok(Output::Nothing)
            }
            Err(RecvTimeoutError::Disconnected) => Ok(Output::End),
        }
    }

    /// Sends `bytes` to the command as its input, without waiting for it to read them.
    ///
    /// # Errors
    ///
    /// Returns an error when the command has stopped reading its input.
    pub fn write(&self, bytes: Vec<u8>) -> eyre::Result<()> {
        match self.input.try_send(bytes) {
            Err(TrySendError::Full(_)) => eyre::bail!("the command stopped reading its input"),
            // The writer stops only once the command is gone, when input no longer matters.
            Ok(()) | Err(TrySendError::Disconnected(_)) => Ok(()),
        }
    }

    /// How the command exited, once it has.
    pub fn exit_status(&mut self) -> eyre::Result<Option<ExitStatus>> {
        self.child
            .try_wait()
            .wrap_err("failed to check on the command")
    }

    /// Closes the terminal's side on a thread of its own, since closing Windows' pseudo-console
    /// can wait on the processes still attached to it.
    fn close(&mut self) {
        if let Some(master) = self.master.take() {
            // Dropping the terminal's side is what closes it, and the only work of this thread.
            // ast-grep-ignore: no-explicit-drop
            std::thread::spawn(move || drop(master));
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // A screenshot never waits for the command after it is done with it.
        if matches!(self.child.try_wait(), Ok(None)) {
            self.child.kill().ok();
        }
        self.close();
    }
}
