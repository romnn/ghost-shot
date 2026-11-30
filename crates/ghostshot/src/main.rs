//! ghostshot turns terminal output into deterministic PNG images: libghostty-vt emulates the
//! terminal, and the screen is drawn in freeze's window with pinned fonts.

mod cli;
mod config;
mod font;
mod grid;
mod options;
mod render;
mod size;
mod sprite;
mod terminal;
mod theme;

use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser as _;
use color_eyre::eyre::{self, WrapErr as _};

use crate::cli::{Cli, Size};
use crate::font::{FontOptions, Fonts};
use crate::grid::{Grid, Rgb};
use crate::options::Settings;
use crate::terminal::{Colors, Setup, Terminal};

/// Ghostty's default colors, which a theme replaces.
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

/// The most pixels an image, a screen or a kitty image may have, about 5800 by 5800, which keeps
/// the few buffers of that size alive at once within a gigabyte.
const MAX_PIXELS: u64 = 1 << 25;

/// The most bytes of output ghostshot reads.
const MAX_INPUT_BYTES: u64 = 16 * 1024 * 1024;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match screenshots(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ghostshot: {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// Renders the output `cli` names once per theme, and writes the images once all have rendered.
fn screenshots(cli: &Cli) -> eyre::Result<()> {
    // Parsing a color freezes the decoder libghostty-vt uses, so it is installed first.
    terminal::install_png_decoder()?;
    let config = cli
        .config
        .as_deref()
        .map(config::load)
        .transpose()?
        .unwrap_or_default();
    // Themes on the command line replace the config's.
    let themes = if cli.themes.is_empty() {
        &config.themes
    } else {
        &cli.themes
    };
    let given = cli.options();
    let defaults = Colors {
        foreground: DEFAULT_FOREGROUND,
        background: DEFAULT_BACKGROUND,
        palette: [None; 256],
    };
    // Every image's options and theme are settled before the input is read, which from a terminal
    // waits for its end.
    let shots = cli::shots(themes, &cli.output)?;
    let mut images = Vec::with_capacity(shots.len());
    for shot in &shots {
        let mut settings = Settings::new(cli.scale);
        settings.apply(&config.options);
        let variant = shot.variant.and_then(|variant| {
            config
                .variants
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(variant))
        });
        if let Some((_, options)) = variant {
            settings.apply(options);
        }
        settings.apply(&given);
        let mut colors = match shot.theme {
            Some(theme) => theme::load(theme, &defaults)?,
            None => defaults,
        };
        if let Some(background) = settings.background {
            colors.background = background;
        }
        images.push((&shot.output, settings, colors));
    }
    // A variant the command line's themes leave out stays unused, but one that no theme names at
    // all is a misspelling.
    for (name, _) in &config.variants {
        let named = config
            .themes
            .iter()
            .chain(&cli.themes)
            .filter_map(|choice| choice.variant.as_deref())
            .any(|variant| variant.eq_ignore_ascii_case(name));
        if !named {
            eyre::bail!("the config's variants.{name} is not the name of a theme variant");
        }
    }

    let output = read(&cli.input)?;
    let mut pngs = Vec::with_capacity(images.len());
    for (path, settings, colors) in images {
        let fonts = Fonts::load(&FontOptions {
            typeface: &settings.typeface,
            fallbacks: &cli.font_fallbacks,
            size: settings.font_size * cli.scale,
        })?;
        let metrics = fonts.metrics(settings.line_height)?;
        let setup = Setup {
            cell_width: metrics.cell_width,
            cell_height: metrics.cell_height,
            colors,
        };
        let grid = replay(&output, cli.size, &setup)?;
        let rendered = render::render(&grid, &fonts, metrics, &settings.frame)?;
        if !rendered.missing.is_empty() && !cli.allow_missing_glyphs {
            eyre::bail!(
                "no font has a glyph for {:?}; add a font that has with --font.fallback, or draw \
                 blanks with --allow-missing-glyphs",
                rendered.missing
            );
        }
        pngs.push((path, rendered.png));
    }
    for (path, png) in pngs {
        std::fs::write(path, png)
            .wrap_err_with(|| format!("failed to write {}", path.display()))?;
    }
    Ok(())
}

/// Reads the bytes at `path`, or standard input when `path` is `-`, at most
/// [`MAX_INPUT_BYTES`].
fn read(path: &Path) -> eyre::Result<Vec<u8>> {
    let source: Box<dyn Read> = if path == Path::new("-") {
        Box::new(std::io::stdin())
    } else {
        let file = std::fs::File::open(path)
            .wrap_err_with(|| format!("failed to read {}", path.display()))?;
        Box::new(file)
    };
    let mut bytes = Vec::new();
    // One byte more than allowed tells a file of exactly the limit from a longer one.
    source
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .wrap_err_with(|| format!("failed to read {}", path.display()))?;
    if u64::try_from(bytes.len())? > MAX_INPUT_BYTES {
        eyre::bail!("the input is longer than {MAX_INPUT_BYTES} bytes");
    }
    Ok(bytes)
}

/// Replays recorded output in a terminal of `size`, or of the size [`size::guess`] finds for it,
/// with the cell size and colors of `setup`.
fn replay(output: &[u8], size: Option<Size>, setup: &Setup) -> eyre::Result<Grid> {
    if size.is_none() && output.is_empty() {
        eyre::bail!("the input is empty; give a screen size with --size to render a blank one");
    }
    // The line feed that ends the last line would scroll the first row off the screen.
    let output = output
        .strip_suffix(b"\r\n")
        .or_else(|| output.strip_suffix(b"\n"))
        .unwrap_or(output);
    let size = size.map_or_else(|| size::guess(output, setup), Ok)?;
    let Size { cols, rows } = size;
    let pixels = u64::from(cols)
        * u64::from(setup.cell_width)
        * u64::from(rows)
        * u64::from(setup.cell_height);
    if pixels > MAX_PIXELS {
        eyre::bail!("a screen of {cols}x{rows} cells is more pixels than ghostshot draws");
    }
    let mut terminal = Terminal::new(size, setup)?;
    terminal.write(output);
    if terminal.resized()? {
        eyre::bail!("the output changes the terminal's size, which a screenshot cannot follow");
    }
    terminal.grid()
}
