//! ghostshot turns terminal output into deterministic PNG images: libghostty-vt emulates the
//! terminal, and the screen is drawn in freeze's window with pinned fonts.

mod cli;
mod font;
mod grid;
mod render;
mod sprite;
mod terminal;

use std::io::Read as _;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser as _;
use color_eyre::eyre::{self, WrapErr as _};

use crate::cli::{Cli, Size};
use crate::font::{FontOptions, Fonts, Metrics};
use crate::grid::{Grid, Rgb};
use crate::terminal::{Setup, Terminal};

/// Ghostty's default colors.
const DEFAULT_FOREGROUND: Rgb = Rgb {
    r: 0xff,
    g: 0xff,
    b: 0xff,
};
const DEFAULT_BACKGROUND: Rgb = Rgb {
    r: 0x28,
    g: 0x2c,
    b: 0x34,
};

/// The columns a tab moves the cursor at most.
const TAB_WIDTH: usize = 8;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let written = screenshot(&cli).and_then(|png| {
        std::fs::write(&cli.output, png)
            .wrap_err_with(|| format!("failed to write {}", cli.output.display()))
    });
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ghostshot: {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// Renders the output `cli` names into a PNG.
fn screenshot(cli: &Cli) -> eyre::Result<Vec<u8>> {
    let output = read(&cli.input)?;
    let fonts = Fonts::load(&FontOptions {
        family: &cli.font_family,
        files: &cli.font_files,
        fallbacks: &cli.font_fallbacks,
        size: cli.font_size * cli.scale,
    })?;
    let metrics = fonts.metrics(cli.line_height)?;
    let colors = Colors {
        foreground: DEFAULT_FOREGROUND,
        background: cli.background.unwrap_or(DEFAULT_BACKGROUND),
    };
    let grid = replay(&output, cli.size, metrics, colors)?;
    let rendered = render::render(&grid, &fonts, metrics, &cli.frame())?;
    if !rendered.missing.is_empty() && !cli.allow_missing_glyphs {
        eyre::bail!(
            "no font has a glyph for {:?}; add a font that has with --font.fallback, or draw \
             blanks with --allow-missing-glyphs",
            rendered.missing
        );
    }
    Ok(rendered.png)
}

/// Reads the bytes at `path`, or standard input when `path` is `-`.
fn read(path: &Path) -> eyre::Result<Vec<u8>> {
    if path == Path::new("-") {
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .wrap_err("failed to read standard input")?;
        Ok(bytes)
    } else {
        std::fs::read(path).wrap_err_with(|| format!("failed to read {}", path.display()))
    }
}

/// The terminal's default colors.
#[derive(Debug, Clone, Copy)]
struct Colors {
    foreground: Rgb,
    background: Rgb,
}

/// Replays recorded output in a terminal of `size`, or of the size the output needs.
///
/// Without a size, the terminal has a row per line and as many columns as the longest line can
/// fill, and the screen is cropped to the columns actually used.
/// Output that moves the cursor or erases to the edge of the screen looks different in a terminal
/// of another size, so a replay one cell larger must give the same screen, or the size is
/// required.
fn replay(
    output: &[u8],
    size: Option<Size>,
    metrics: Metrics,
    colors: Colors,
) -> eyre::Result<Grid> {
    // The line feed that ends the last line would scroll the first row off the screen.
    let output = output
        .strip_suffix(b"\r\n")
        .or_else(|| output.strip_suffix(b"\n"))
        .unwrap_or(output);
    let screen = |cols: usize, rows: usize| -> eyre::Result<Grid> {
        let mut terminal = Terminal::new(Setup {
            cols: u16::try_from(cols)?,
            rows: u16::try_from(rows)?,
            cell_width: metrics.cell_width,
            cell_height: metrics.cell_height,
            foreground: colors.foreground,
            background: colors.background,
        })?;
        terminal.write(output);
        terminal.grid()
    };
    if let Some(Size { cols, rows }) = size {
        return screen(usize::from(cols), usize::from(rows));
    }
    if output.is_empty() {
        eyre::bail!("the input is empty; give a screen size with --size to render a blank one");
    }

    let lines = output.split(|&byte| byte == b'\n');
    let rows = lines.clone().count();
    let bound = lines.map(columns_bound).max().unwrap_or(0);
    let mut grid = screen(bound, rows)?;
    let mut larger = screen(bound + 1, rows + 1)?;
    let cols = grid.used_columns();
    let same_width = larger.used_columns() == cols;
    grid.truncate(cols, rows);
    larger.truncate(cols, rows);
    if !same_width || grid.rows != larger.rows {
        eyre::bail!(
            "the output moves the cursor or erases to the screen's edge, so its screen size \
             cannot be guessed; give it with --size"
        );
    }
    Ok(grid)
}

/// The most columns `line` can fill: a column per byte of text, which a character never takes
/// fewer bytes than columns for, and [`TAB_WIDTH`] per tab.
///
/// Escape sequences fill no columns.
/// Those that move the cursor are left to the replay check in [`replay`].
fn columns_bound(line: &[u8]) -> usize {
    let mut columns = 0;
    let mut bytes = line.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\t' => columns += TAB_WIDTH,
            0x1b => match bytes.next() {
                // A control sequence ends at its final byte, `@` to `~`.
                Some(b'[') => {
                    bytes.by_ref().find(|byte| (0x40..=0x7e).contains(byte));
                }
                // A string ends at BEL or ST, `ESC \`: OSC, DCS, APC (kitty graphics), PM, SOS.
                Some(b']' | b'P' | b'_' | b'^' | b'X') => {
                    while let Some(byte) = bytes.next() {
                        if byte == 0x07 || byte == 0x1b && bytes.next_if_eq(&b'\\').is_some() {
                            break;
                        }
                    }
                }
                _ => {}
            },
            0x00..=0x1f | 0x7f => {}
            _ => columns += 1,
        }
    }
    columns
}
