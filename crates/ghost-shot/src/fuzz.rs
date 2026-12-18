//! Entry points for the fuzz targets in `fuzz/`, compiled under cargo-fuzz's `--cfg fuzzing` and
//! for the crate's tests, whose property tests check the same invariants.
//!
//! Each function takes one input, which ghost-shot may accept or refuse with an error.
//! It panics when an invariant breaks, which the fuzzer reports as a crash.
//!
//! A replayed screen's invariants: it has the size's rows and columns, each wide character is
//! followed by its spacer, and its images hold all their pixels, within ghost-shot's budget.

use std::path::PathBuf;
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use clap::Parser as _;

use crate::cli::{Cli, MAX_CELLS, Shot, Size};
use crate::config::{self, Config};
use crate::grid::{Cell, Grid, Image};
use crate::terminal::{Cursor, Setup, Terminal};
use crate::{GHOSTTY_COLORS, MAX_PIXELS, Variant, render, scenario, size, theme};

/// The screen [`replay`] draws, small so that each input renders quickly.
const REPLAY_SIZE: Size = Size { cols: 20, rows: 6 };

/// The screen [`kitty`] reads, the size the golden kitty test is recorded at.
const KITTY_SIZE: Size = Size { cols: 40, rows: 12 };

/// A terminal's cell size and Ghostty's colors, for the checks that draw nothing and so load no
/// fonts.
pub(crate) const SETUP: Setup = Setup {
    cell_width: 10,
    cell_height: 20,
    colors: GHOSTTY_COLORS,
};

/// The commands [`kitty`] sends a whole input in as one payload, picked by the input's first
/// byte: a PNG, and RGB and RGBA pixels compressed with zlib.
const ENVELOPES: [&[u8]; 3] = [
    b"a=T,f=100,q=2",
    b"a=T,f=24,o=z,s=4,v=4,q=2",
    b"a=T,f=32,o=z,s=4,v=4,q=2",
];

thread_local! {
    /// ghost-shot's default image with the built-in fonts, loaded once per process.
    static VARIANT: Variant = default_variant();

    /// A cell no output has touched.
    static BLANK: Cell = blank();
}

/// Calls `f` with ghost-shot's default image, whose fonts load once per process.
pub(crate) fn with_default_variant<T>(f: impl FnOnce(&Variant) -> T) -> T {
    VARIANT.with(f)
}

fn default_variant() -> Variant {
    #[expect(
        clippy::expect_used,
        reason = "the default command line always parses, and a fuzz target has no error to return"
    )]
    let cli = Cli::try_parse_from(["ghost-shot", "-"]).expect("parse the default command line");
    let shot = Shot {
        variant: None,
        theme: theme::DEFAULT,
        output: PathBuf::new(),
    };
    #[expect(
        clippy::expect_used,
        reason = "the built-in fonts load on every run, and a fuzz target has no error to return"
    )]
    let variant = crate::variant(&cli, &Config::default(), &shot).expect("load the built-in fonts");
    variant
}

/// Replays `output` on a small screen, checks the screen, and draws it as PNG and as SVG.
///
/// # Panics
///
/// Panics when the screen breaks an invariant or does not draw.
pub fn replay(output: &[u8]) {
    with_default_variant(|variant| {
        let Ok(grid) = crate::replay(output, Some(REPLAY_SIZE), &variant.setup()) else {
            return;
        };
        check(&grid, REPLAY_SIZE);
        for format in [render::Format::Png, render::Format::Svg] {
            let rendered = render::render(
                &grid,
                &variant.fonts,
                variant.metrics,
                &variant.settings.frame,
                format,
            );
            assert!(
                rendered.is_ok(),
                "a screen of {REPLAY_SIZE:?} does not draw as {format:?}: {:?}",
                rendered.err()
            );
        }
    });
}

/// Replays kitty graphics commands and checks the screen and its images.
///
/// Input that starts with ESC is terminal output, kitty graphics commands and all.
/// Any other input is one payload of any bytes, which the command its first byte picks carries
/// as base64, so the fuzzer mutates pixels, PNG and zlib data directly.
///
/// # Panics
///
/// Panics when the screen breaks an invariant.
pub fn kitty(input: &[u8]) {
    kitty_screen(input, &SETUP);
}

/// The screen [`kitty`] checks, with the cell size and colors of `setup`, or `None` when
/// ghost-shot refuses its input.
fn kitty_screen(input: &[u8], setup: &Setup) -> Option<Grid> {
    let output = match input.split_first() {
        None | Some((0x1b, _)) => input.to_vec(),
        Some((choice, payload)) => {
            let [png, rgb, rgba] = ENVELOPES;
            let control = match choice % 3 {
                0 => png,
                1 => rgb,
                _ => rgba,
            };
            let payload = BASE64.encode(payload);
            [b"\x1b_G", control, b";", payload.as_bytes(), b"\x1b\\"].concat()
        }
    };
    let grid = crate::replay(&output, Some(KITTY_SIZE), setup).ok()?;
    check(&grid, KITTY_SIZE);
    Some(grid)
}

/// Replays output at the size ghost-shot guesses for it and on a much wider screen of the same
/// height, and returns whether it guessed one.
///
/// Every prefix of the output that ends between two characters or control sequences, and the
/// whole output, is written at once to two fresh terminals, as the command line writes it.
/// The screens are compared directly, without the pixel budget of a drawn image.
///
/// # Panics
///
/// Panics when the guessed size has a row for other than each line, or cut something off: when
/// after a prefix the cursor stands elsewhere on the wide screen, a cursor waiting at the right
/// margin counting as past it, or the wide screen shows other than the guessed one with blanks
/// beyond it; or when a screen breaks an invariant.
#[must_use]
pub fn guess(output: &[u8]) -> bool {
    let output = crate::without_final_line_feed(output);
    let (Ok(size), Ok(text)) = (size::guess(output, &SETUP), std::str::from_utf8(output)) else {
        return false;
    };
    let lines = text.split('\n');
    assert_eq!(
        usize::from(size.rows),
        lines.clone().count(),
        "rows of {size:?}"
    );
    // A byte moves the cursor at most a tab's eight columns, so the reference screen has room
    // beyond any column the output reaches, up to twice the widest guess.
    let longest = lines.map(str::len).max().unwrap_or_default();
    let wide_size = Size {
        cols: u16::try_from(longest * 8 + 2).map_or(2 * MAX_CELLS, |cols| cols.min(2 * MAX_CELLS)),
        rows: size.rows,
    };
    // Each prefix is compared, from the empty one, so empty output is compared too, through the
    // whole output.
    let mut end = 0;
    loop {
        #[expect(
            clippy::expect_used,
            reason = "a token that ends inside a character is a broken check, which must fail"
        )]
        let (prefix, rest) = text
            .split_at_checked(end)
            .expect("a prefix ends between characters");
        let guessed = Replayed::new(prefix, size);
        let wide = Replayed::new(prefix, wide_size);
        let place = |Replayed { cursor, .. }: &Replayed, cols: u16| {
            let col = cursor.col + u16::from(cursor.pending_wrap && cursor.col + 1 == cols);
            (cursor.row, col)
        };
        assert_eq!(
            place(&guessed, size.cols),
            place(&wide, wide_size.cols),
            "the cursor after {prefix:?} on {size:?} and on {wide_size:?}"
        );
        BLANK.with(|blank| {
            for (row, cells) in (0..).zip(&wide.grid.rows) {
                for (col, cell) in (0..).zip(cells) {
                    let expected = guessed
                        .grid
                        .rows
                        .get(row)
                        .and_then(|cells| cells.get(col))
                        .unwrap_or(blank);
                    assert_eq!(
                        cell, expected,
                        "cell {col},{row} after {prefix:?} on {wide_size:?} and on {size:?}"
                    );
                }
            }
        });
        if rest.is_empty() {
            check(&guessed.grid, size);
            check(&wide.grid, wide_size);
            assert!(
                guessed.grid.placements.is_empty(),
                "output with images has a guessed size"
            );
            break;
        }
        end += token_len(rest);
    }
    true
}

/// The length in bytes of the character or control sequence `text` starts with: a CSI sequence
/// through its final byte, or an OSC string through its BEL or string terminator.
fn token_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    let through = |rest: &[u8], end: fn(&u8) -> bool| {
        rest.iter().position(end).map_or(rest.len(), |at| at + 1)
    };
    let len = match bytes {
        [0x1b, b'[', rest @ ..] => 2 + through(rest, |byte| (0x40..=0x7e).contains(byte)),
        [0x1b, b']', rest @ ..] => {
            match rest.iter().position(|&byte| matches!(byte, 0x07 | 0x1b)) {
                Some(at) if rest.get(at) == Some(&0x07) => 2 + at + 1,
                Some(at) => 2 + at + 2,
                None => bytes.len(),
            }
        }
        _ => text.chars().next().map_or(bytes.len(), char::len_utf8),
    };
    len.min(bytes.len()).max(1)
}

/// A fresh terminal's screen and cursor after one write of `text`.
struct Replayed {
    grid: Grid,
    cursor: Cursor,
}

impl Replayed {
    fn new(text: &str, size: Size) -> Self {
        #[expect(
            clippy::expect_used,
            reason = "a terminal of at most twice `MAX_CELLS` columns and rows always opens, and a \
                      fuzz target has no error to return"
        )]
        let mut terminal = Terminal::recorded(size, &SETUP).expect("create a terminal");
        terminal.write(text.as_bytes());
        #[expect(
            clippy::expect_used,
            reason = "a terminal reads back its screen after any output, and a fuzz target has no \
                      error to return"
        )]
        let (grid, cursor) = (
            terminal.grid().expect("read the screen"),
            terminal.cursor().expect("read the cursor"),
        );
        Self { grid, cursor }
    }
}

fn blank() -> Cell {
    #[expect(
        clippy::expect_used,
        reason = "an empty screen of one cell always reads"
    )]
    let cell = Replayed::new("", Size { cols: 1, rows: 1 })
        .grid
        .rows
        .into_iter()
        .flatten()
        .next()
        .expect("a screen of one cell has a cell");
    cell
}

/// Parses a config's text.
pub fn config(text: &str) {
    // Any text parses or is refused; only a panic is a finding.
    drop(config::parse(text, "fuzz"));
}

/// Parses a theme file's text.
pub fn theme(text: &str) {
    drop(theme::parse(text.lines(), &GHOSTTY_COLORS));
}

/// Parses a scenario's text.
pub fn scenario(text: &str) {
    drop(scenario::parse(text));
}

/// Checks a replayed screen's invariants.
fn check(grid: &Grid, size: Size) {
    assert_eq!(grid.rows.len(), usize::from(size.rows), "rows of {size:?}");
    for cells in &grid.rows {
        assert_eq!(cells.len(), usize::from(size.cols), "columns of {size:?}");
        let mut after_wide = false;
        for cell in cells {
            assert_eq!(
                cell.spacer, after_wide,
                "a wide cell without its spacer: {cells:?}"
            );
            after_wide = cell.wide;
        }
        assert!(!after_wide, "a wide cell in the last column: {cells:?}");
    }
    let mut images: Vec<&Rc<Image>> = Vec::new();
    for placement in &grid.placements {
        let image = &placement.image;
        let pixels = u64::from(image.width) * u64::from(image.height);
        assert_eq!(
            u64::try_from(image.rgba.len()).ok(),
            Some(pixels * 4),
            "the RGBA pixels of a {}x{} image",
            image.width,
            image.height
        );
        if !images.iter().any(|seen| Rc::ptr_eq(seen, image)) {
            images.push(image);
        }
    }
    let pixels: u64 = images
        .iter()
        .map(|image| u64::from(image.width) * u64::from(image.height))
        .sum();
    assert!(pixels <= MAX_PIXELS, "the images hold {pixels} pixels");
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use color_eyre::eyre;

    use super::*;

    /// The kitty seed that only queries, and so draws nothing.
    const QUERY: &str = "query.ansi";

    /// Every committed kitty seed but the query draws an image that shows, in part where it lies
    /// partly off the screen, so a change that drops images, refuses a payload format, or
    /// draws none of an image that crosses the screen's edge fails here instead of leaving the
    /// fuzzer with nothing to check.
    #[test]
    fn draws_an_image_for_every_kitty_seed() -> eyre::Result<()> {
        let seeds = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/kitty");
        for entry in std::fs::read_dir(&seeds)? {
            let path = entry?.path();
            // The images are drawn, so they take the cells the fonts measure.
            let setup = with_default_variant(Variant::setup);
            let grid = kitty_screen(&std::fs::read(&path)?, &setup)
                .ok_or_else(|| eyre::eyre!("{} is refused", path.display()))?;
            if path.file_name().is_some_and(|name| name == QUERY) {
                continue;
            }
            let without_images = Grid {
                placements: Vec::new(),
                ..grid.clone()
            };
            let [with, without] = with_default_variant(|variant| {
                [&grid, &without_images].map(|grid| {
                    let frame = &variant.settings.frame;
                    let png = render::Format::Png;
                    render::render(grid, &variant.fonts, variant.metrics, frame, png)
                        .map(|rendered| rendered.bytes)
                })
            });
            assert!(
                with? != without?,
                "{} draws no image: {:?}",
                path.display(),
                grid.placements
            );
        }
        Ok(())
    }
}
