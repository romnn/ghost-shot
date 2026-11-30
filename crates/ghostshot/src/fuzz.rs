//! Entry points for the fuzz targets in `fuzz/`, compiled under cargo-fuzz's `--cfg fuzzing` and
//! for the crate's tests, whose property tests check the same invariants.
//!
//! Each function takes one input, which ghostshot may accept or refuse with an error.
//! It panics when an invariant breaks, which the fuzzer reports as a crash.
//!
//! A replayed screen's invariants: it has the size's rows and columns, each wide character is
//! followed by its spacer, and its images hold all their pixels, within ghostshot's budget.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use clap::Parser as _;

use crate::cli::{Cli, Shot, Size};
use crate::config::{self, Config};
use crate::grid::{Cell, Grid, Image};
use crate::terminal::{Cursor, Setup, Terminal};
use crate::{DEFAULT_COLORS, MAX_PIXELS, Variant, render, scenario, size, terminal, theme};

/// The screen [`replay`] draws, small so that each input renders quickly.
const REPLAY_SIZE: Size = Size { cols: 20, rows: 6 };

/// The screen [`kitty`] reads, the size the golden kitty test is recorded at.
const KITTY_SIZE: Size = Size { cols: 40, rows: 12 };

/// A terminal's cell size and Ghostty's colors, for the checks that draw nothing and so load no
/// fonts.
pub(crate) const SETUP: Setup = Setup {
    cell_width: 10,
    cell_height: 20,
    colors: DEFAULT_COLORS,
};

/// The start of a kitty graphics command, and the string terminator that ends it.
const COMMAND: &[u8] = b"\x1b_G";
const TERMINATOR: &[u8] = b"\x1b\\";

/// The commands [`kitty`] sends a whole input in as one payload, picked by the input's first
/// byte: a PNG, and RGB and RGBA pixels compressed with zlib.
const ENVELOPES: [&[u8]; 3] = [
    b"a=T,f=100,q=2",
    b"a=T,f=24,o=z,s=4,v=4,q=2",
    b"a=T,f=32,o=z,s=4,v=4,q=2",
];

thread_local! {
    /// ghostshot's default image with the built-in fonts, loaded once per process.
    static VARIANT: Variant = default_variant();

    /// A cell no output has touched.
    static BLANK: Cell = blank();
}

#[expect(
    clippy::expect_used,
    reason = "libghostty-vt takes the decoder unless a terminal or color came first, which the \
              entry points never do before this, and a fuzz target has no error to return"
)]
fn install_png_decoder() {
    // libghostty-vt takes a PNG decoder only once, before its first use.
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| terminal::install_png_decoder().expect("install the PNG decoder"));
}

#[expect(
    clippy::expect_used,
    reason = "the defaults and the built-in fonts load on every run, and a fuzz target has no \
              error to return"
)]
fn default_variant() -> Variant {
    install_png_decoder();
    let cli = Cli::try_parse_from(["ghostshot", "-"]).expect("parse the default command line");
    let shot = Shot {
        variant: None,
        theme: None,
        output: PathBuf::new(),
    };
    crate::variant(&cli, &Config::default(), &shot).expect("load the built-in fonts")
}

/// Replays `output` on a small screen, checks the screen, and draws it as PNG and as SVG.
///
/// # Panics
///
/// Panics when the screen breaks an invariant or does not draw.
pub fn replay(output: &[u8]) {
    VARIANT.with(|variant| {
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
/// Input that starts with ESC is terminal output whose kitty graphics commands carry their
/// payloads as raw bytes, which are encoded as base64 before the terminal reads them, so the
/// fuzzer mutates pixels, PNG and zlib data directly.
/// Any other input is one payload of any bytes, sent in the command its first byte picks.
///
/// # Panics
///
/// Panics when the screen breaks an invariant.
pub fn kitty(input: &[u8]) {
    kitty_screen(input);
}

/// The screen [`kitty`] checks, or `None` when ghostshot refuses its input.
fn kitty_screen(input: &[u8]) -> Option<Grid> {
    install_png_decoder();
    let output = match input.split_first() {
        None => Vec::new(),
        Some((0x1b, _)) => encode_payloads(input),
        Some((choice, payload)) => {
            let [png, rgb, rgba] = ENVELOPES;
            let control = match choice % 3 {
                0 => png,
                1 => rgb,
                _ => rgba,
            };
            let payload = BASE64.encode(payload);
            [COMMAND, control, b";", payload.as_bytes(), TERMINATOR].concat()
        }
    };
    let grid = crate::replay(&output, Some(KITTY_SIZE), &SETUP).ok()?;
    check(&grid, KITTY_SIZE);
    Some(grid)
}

/// `input` with the payload of every kitty graphics command encoded as base64; a command runs to
/// its terminator, or to the end of the input.
fn encode_payloads(input: &[u8]) -> Vec<u8> {
    let find = |haystack: &[u8], needle: &[u8]| {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    };
    let mut output = Vec::with_capacity(input.len() * 2);
    let mut rest = input;
    while let Some(start) = find(rest, COMMAND) {
        let (before, command) = rest.split_at(start);
        output.extend_from_slice(before);
        let end = find(command, TERMINATOR).unwrap_or(command.len());
        let (command, after) = command.split_at(end);
        match command.iter().position(|&byte| byte == b';') {
            Some(semicolon) => {
                let (control, payload) = command.split_at(semicolon + 1);
                output.extend_from_slice(control);
                output.extend_from_slice(BASE64.encode(payload).as_bytes());
            }
            None => output.extend_from_slice(command),
        }
        rest = after;
    }
    output.extend_from_slice(rest);
    output
}

/// Replays output at the size ghostshot guesses for it and on a screen with more columns and
/// rows, and returns whether it guessed one.
///
/// The screens are compared directly, without the pixel budget of a drawn image.
///
/// # Panics
///
/// Panics when the guessed size cut something off: when after any character of the output the
/// cursor stands elsewhere on the larger screen, or the larger screen differs from the guessed one
/// in a cell they share or is not blank beyond it; or when a screen breaks an invariant.
#[must_use]
pub fn guess(output: &[u8]) -> bool {
    let output = crate::without_final_line_feed(output);
    let (Ok(size), Ok(text)) = (size::guess(output, &SETUP), std::str::from_utf8(output)) else {
        return false;
    };
    let wide_size = Size {
        cols: size.cols + 3,
        rows: size.rows + 1,
    };
    let guessed = Replayed::new(text, size);
    let wide = Replayed::new(text, wide_size);
    check(&guessed.grid, size);
    check(&wide.grid, wide_size);
    // A cursor waiting to wrap at the right margin stands where a wider screen puts it.
    for (at, (narrow, wide)) in guessed.cursors.iter().zip(&wide.cursors).enumerate() {
        let reach = |cursor: &Cursor| (cursor.col + u16::from(cursor.pending_wrap), cursor.row);
        assert_eq!(
            reach(narrow),
            reach(wide),
            "the cursor after character {at} on {size:?} and on {wide_size:?}"
        );
    }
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
                    "cell {col},{row} on {wide_size:?} differs from the guessed {size:?}"
                );
            }
        }
    });
    assert!(
        guessed.grid.placements.is_empty() && wide.grid.placements.is_empty(),
        "output with images has a guessed size"
    );
    true
}

/// A replay's screen, and the cursor after each character of the output.
struct Replayed {
    grid: Grid,
    cursors: Vec<Cursor>,
}

impl Replayed {
    #[expect(
        clippy::expect_used,
        reason = "a terminal of at most `MAX_CELLS` and a few more columns and rows reads any \
                  output, and a fuzz target has no error to return"
    )]
    fn new(text: &str, size: Size) -> Self {
        let mut terminal = Terminal::recorded(size, &SETUP).expect("create a terminal");
        let mut cursors = Vec::new();
        for ch in text.chars() {
            terminal.write(ch.encode_utf8(&mut [0; 4]).as_bytes());
            cursors.push(terminal.cursor().expect("read the cursor"));
        }
        Self {
            grid: terminal.grid().expect("read the screen"),
            cursors,
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "an empty screen of one cell always reads"
)]
fn blank() -> Cell {
    Replayed::new("", Size { cols: 1, rows: 1 })
        .grid
        .rows
        .into_iter()
        .flatten()
        .next()
        .expect("a screen of one cell has a cell")
}

/// Parses a config's text.
pub fn config(text: &str) {
    // Any text parses or is refused; only a panic is a finding.
    drop(config::parse(text, "fuzz"));
}

/// Parses a theme file's text.
pub fn theme(text: &str) {
    drop(theme::parse(text.lines(), &DEFAULT_COLORS));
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

    /// Every committed kitty seed places an image of its own pixels where the screen shows part
    /// of it, so a change that drops every image, or refuses a payload format, fails here
    /// instead of leaving the fuzzer with nothing to check.
    #[test]
    fn places_an_image_for_every_kitty_seed() -> eyre::Result<()> {
        let seeds = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/kitty");
        let screen_width = i64::from(KITTY_SIZE.cols) * i64::from(SETUP.cell_width);
        let screen_height = i64::from(KITTY_SIZE.rows) * i64::from(SETUP.cell_height);
        let mut seen = 0;
        for entry in std::fs::read_dir(&seeds)? {
            let path = entry?.path();
            let grid = kitty_screen(&std::fs::read(&path)?)
                .ok_or_else(|| eyre::eyre!("{} is refused", path.display()))?;
            let shown = grid.placements.iter().any(|placement| {
                let (x, y) = (i64::from(placement.x), i64::from(placement.y));
                placement.image.width > 0
                    && placement.width > 0
                    && placement.height > 0
                    && x < screen_width
                    && y < screen_height
                    && x + i64::from(placement.width) > 0
                    && y + i64::from(placement.height) > 0
            });
            assert!(
                shown,
                "{} shows no image: {:?}",
                path.display(),
                grid.placements
            );
            seen += 1;
        }
        assert!(seen >= 10, "only {seen} kitty seeds in {}", seeds.display());
        Ok(())
    }
}
