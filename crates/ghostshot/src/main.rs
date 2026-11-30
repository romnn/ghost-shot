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

/// The most cells a terminal of a guessed size may have, whatever the font size; a thousand
/// columns by a thousand lines.
const MAX_GUESSED_CELLS: usize = 1_000_000;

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
    terminal::install_png_decoder()?;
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
/// Without a size, the output must be lines of text: colors, styles and links, erased to the end
/// of the line at most.
/// Such output looks the same in any terminal its lines fit in, so the terminal gets a row per
/// line and as many columns as the longest line can fill, and the screen is cropped to the columns
/// it uses.
/// Anything else, such as cursor motion or images, depends on the size it was recorded at.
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
    let screen = |cols: u16, rows: u16| -> eyre::Result<Grid> {
        let pixels = u64::from(cols)
            * u64::from(metrics.cell_width)
            * u64::from(rows)
            * u64::from(metrics.cell_height);
        if pixels > render::MAX_PIXELS {
            eyre::bail!("a screen of {cols}x{rows} cells is more pixels than ghostshot draws");
        }
        let mut terminal = Terminal::new(Setup {
            cols,
            rows,
            cell_width: metrics.cell_width,
            cell_height: metrics.cell_height,
            foreground: colors.foreground,
            background: colors.background,
        })?;
        terminal.write(output);
        terminal.grid()
    };
    if let Some(Size { cols, rows }) = size {
        return screen(cols, rows);
    }
    if output.is_empty() {
        eyre::bail!("the input is empty; give a screen size with --size to render a blank one");
    }

    // A terminal draws a byte that is not UTF-8 as a replacement character, which the bound below
    // would not count.
    if std::str::from_utf8(output).is_err() {
        eyre::bail!("the output is not UTF-8, so its width cannot be guessed; give it with --size");
    }
    let lines = output.split(|&byte| byte == b'\n');
    let rows = lines.clone().count();
    let bound = lines
        .map(line_columns)
        .try_fold(0, |widest, columns| Some(widest.max(columns?)))
        .ok_or_else(|| {
            eyre::eyre!(
                "the output does more than write lines of text, such as moving the cursor or \
                 showing images, so it only looks right at the size it was recorded at; give \
                 that size with --size"
            )
        })?;
    if bound.saturating_mul(rows) > MAX_GUESSED_CELLS {
        eyre::bail!("the output is too large to guess its size; give it with --size");
    }
    let (Ok(cols), Ok(rows)) = (u16::try_from(bound), u16::try_from(rows)) else {
        eyre::bail!("the output is larger than a terminal can be; give its size with --size");
    };
    let mut grid = screen(cols.max(1), rows)?;
    grid.truncate(grid.used_columns(), usize::from(rows));
    Ok(grid)
}

/// The most columns a line of text can fill, or `None` when it does more than write text.
///
/// A character fills at most two columns, and one when it takes one or two bytes, below U+0800,
/// where no character is wide; a tab fills at most [`TAB_WIDTH`].
/// A carriage return starts over at the first column, as progress output does.
/// Colors and styles (SGR), erasing to the end of the line (EL) and strings such as links (OSC)
/// fill none.
/// Every other byte that is not text is refused, so nothing a terminal would execute slips
/// through.
fn line_columns(line: &[u8]) -> Option<usize> {
    let mut widest = 0;
    let mut columns = 0;
    let mut bytes = line.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\t' => columns += TAB_WIDTH,
            b'\r' => {
                widest = widest.max(columns);
                columns = 0;
            }
            // A backspace and a bell stay on the line, and the bytes after a character's first
            // fill nothing; that first byte says how long the character is.
            0x08 | 0x07 | 0x80..=0xbf => {}
            0x1b => match bytes.next()? {
                // SGR or EL: digits, `;` and `:` as parameters, then `m` or `K`.
                b'[' => loop {
                    match bytes.next()? {
                        b'0'..=b';' => {}
                        b'm' | b'K' => break,
                        _ => return None,
                    }
                },
                // An operating system command, such as a link: text up to BEL or ST, `ESC \`.
                // Any other escape or control ends it early and starts something else.
                b']' => loop {
                    match bytes.next()? {
                        0x07 => break,
                        0x1b if bytes.next_if_eq(&b'\\').is_some() => break,
                        0x00..=0x1f | 0x7f => return None,
                        _ => {}
                    }
                },
                _ => return None,
            },
            0x00..=0x1f | 0x7f => return None,
            0xe0..=0xff => columns += 2,
            _ => columns += 1,
        }
    }
    Some(widest.max(columns))
}
