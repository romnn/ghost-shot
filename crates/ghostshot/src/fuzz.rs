//! Entry points for the fuzz targets in `fuzz/`, compiled under cargo-fuzz's `--cfg fuzzing` and
//! for the crate's tests, whose property tests check the same invariants.
//!
//! Each function takes one input and returns whether ghostshot accepts it rather than refusing it
//! with an error.
//! It panics when an invariant breaks, which the fuzzer reports as a crash.
//!
//! A replayed screen's invariants: it has the size's rows and columns, each wide character is
//! followed by its spacer, and its images hold all their pixels, within ghostshot's budget.

use std::path::PathBuf;
use std::rc::Rc;

use clap::Parser as _;

use crate::cli::{Cli, Shot, Size};
use crate::config::{self, Config};
use crate::grid::{Cell, Grid, Image};
use crate::{DEFAULT_COLORS, MAX_PIXELS, Variant, render, scenario, terminal, theme};

/// The screen [`replay`] draws, small so that each input renders quickly.
const REPLAY_SIZE: Size = Size { cols: 20, rows: 6 };

/// The screen [`kitty`] reads, the size the golden kitty test is recorded at.
const KITTY_SIZE: Size = Size { cols: 40, rows: 12 };

thread_local! {
    /// ghostshot's default image with the built-in fonts, loaded once per process.
    static VARIANT: Variant = default_variant();
}

#[expect(
    clippy::expect_used,
    reason = "the defaults and the built-in fonts load on every run, and a fuzz target has no \
              error to return"
)]
fn default_variant() -> Variant {
    // libghostty-vt takes a PNG decoder only once and only before its first use, so it is
    // installed with the first terminal's setup.
    terminal::install_png_decoder().expect("install the PNG decoder");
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
#[must_use]
pub fn replay(output: &[u8]) -> bool {
    VARIANT.with(|variant| {
        let Ok(grid) = crate::replay(output, Some(REPLAY_SIZE), &variant.setup()) else {
            return false;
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
        true
    })
}

/// Replays `output`, meant to carry kitty graphics, and checks the screen and its images.
///
/// # Panics
///
/// Panics when the screen breaks an invariant.
#[must_use]
pub fn kitty(output: &[u8]) -> bool {
    VARIANT.with(|variant| {
        let Ok(grid) = crate::replay(output, Some(KITTY_SIZE), &variant.setup()) else {
            return false;
        };
        check(&grid, KITTY_SIZE);
        true
    })
}

/// Replays `output` at the size ghostshot guesses for it and on a screen with more columns and
/// rows.
///
/// # Panics
///
/// Panics when the larger screen differs from the guessed one in a cell they share, or is not
/// blank beyond it, so that the guessed size cut something off, or when a screen breaks an
/// invariant.
#[must_use]
pub fn guess(output: &[u8]) -> bool {
    VARIANT.with(|variant| {
        let setup = variant.setup();
        let Ok(guessed) = crate::replay(output, None, &setup) else {
            return false;
        };
        let size = size_of(&guessed);
        check(&guessed, size);
        let wide_size = Size {
            cols: size.cols + 3,
            rows: size.rows + 1,
        };
        // A larger screen may be more pixels than ghostshot draws.
        let Ok(wide) = crate::replay(output, Some(wide_size), &setup) else {
            return true;
        };
        let blank = blank(&setup);
        for (row, cells) in (0..).zip(&wide.rows) {
            for (col, cell) in (0..).zip(cells) {
                let expected = guessed
                    .rows
                    .get(row)
                    .and_then(|cells| cells.get(col))
                    .unwrap_or(&blank);
                assert_eq!(
                    cell, expected,
                    "cell {col},{row} on {wide_size:?} differs from the guessed {size:?}"
                );
            }
        }
        assert!(
            guessed.placements.is_empty() && wide.placements.is_empty(),
            "output with images has a guessed size"
        );
        true
    })
}

/// Parses a config's text.
#[must_use]
pub fn config(text: &str) -> bool {
    config::parse(text).is_ok()
}

/// Parses a theme file's text.
#[must_use]
pub fn theme(text: &str) -> bool {
    theme::parse(text.lines(), &DEFAULT_COLORS).is_ok()
}

/// Parses a scenario's text.
#[must_use]
pub fn scenario(text: &str) -> bool {
    scenario::parse(text).is_ok()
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

#[expect(
    clippy::expect_used,
    reason = "a screen has at most `MAX_CELLS` columns and rows, which fit in 16 bits"
)]
fn size_of(grid: &Grid) -> Size {
    Size {
        cols: u16::try_from(grid.cols()).expect("columns fit in 16 bits"),
        rows: u16::try_from(grid.rows.len()).expect("rows fit in 16 bits"),
    }
}

/// A cell no output has touched.
#[expect(
    clippy::expect_used,
    reason = "a blank screen of one cell always replays"
)]
fn blank(setup: &terminal::Setup) -> Cell {
    let grid =
        crate::replay(b"", Some(Size { cols: 1, rows: 1 }), setup).expect("replay a blank screen");
    grid.rows
        .into_iter()
        .flatten()
        .next()
        .expect("a screen of one cell has a cell")
}
