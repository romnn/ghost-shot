//! ghost-shot turns terminal output into deterministic PNG images: libghostty-vt emulates the
//! terminal, and the screen is drawn in freeze's window with pinned fonts.
//!
//! The command line is the only interface (ADR 2); this library exists so the binary and the
//! fuzz targets share one build of the code, and is not published.

mod cli;
mod config;
mod font;
mod grid;
mod options;
mod pty;
mod render;
mod scenario;
mod session;
mod size;
mod sprite;
mod terminal;
mod theme;

#[cfg(any(fuzzing, test))]
pub mod fuzz;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use clap::Parser as _;
use color_eyre::eyre::{self, WrapErr as _};

use crate::cli::{Cli, Shot, Size, ThemeChoice};
use crate::config::Config;
use crate::font::{FontOptions, Fonts, Metrics};
use crate::grid::{Grid, Image, Rgb};
use crate::options::{Options, Settings};
use crate::render::{Format, ShadowClipping, Sides};
use crate::scenario::Step;
use crate::session::Session;
use crate::terminal::{Colors, Setup, Terminal};

/// Ghostty's default colors, under the colors a theme sets.
const GHOSTTY_COLORS: Colors = Colors {
    foreground: Rgb {
        r: 0xff,
        g: 0xff,
        b: 0xff,
    },
    background: Rgb {
        r: 0x28,
        g: 0x2c,
        b: 0x34,
    },
    palette: [None; 256],
};

/// The most pixels an image, a screen or a kitty image may have, about 5800 by 5800, which keeps
/// the few buffers of that size alive at once within a gigabyte.
const MAX_PIXELS: u64 = 1 << 25;

/// The most cells the shots of a running command keep until they are drawn, two of the largest
/// screens.
const MAX_KEPT_CELLS: usize = 2 * 1000 * 1000;

/// The most bytes of output ghost-shot reads.
const MAX_INPUT_BYTES: u64 = 16 * 1024 * 1024;

/// Runs the command line with the process's arguments.
pub fn run() -> ExitCode {
    let cli = Cli::parse();
    match screenshots(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ghost-shot: {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// A theme variant's options, colors and fonts.
struct Variant {
    /// Where the variant's image of the input or of a command without a scenario goes.
    output: PathBuf,
    settings: Settings,
    colors: Colors,
    fonts: Fonts,
    metrics: Metrics,
}

impl Variant {
    fn setup(&self) -> Setup {
        Setup {
            cell_width: self.metrics.cell_width,
            cell_height: self.metrics.cell_height,
            colors: self.colors,
        }
    }
}

/// Renders what `cli` names once per theme, and writes the images once all have rendered.
fn screenshots(cli: &Cli) -> eyre::Result<()> {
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
    // Every image's options, theme and fonts are settled before the input is read, which from a
    // terminal waits for its end.
    let shots = cli::shots(themes, &cli.output)?;
    let variants = shots
        .iter()
        .map(|shot| variant(cli, &config, shot))
        .collect::<eyre::Result<Vec<_>>>()?;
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

    let images = match (&cli.execute, &cli.input) {
        (Some(command), _) => execute(cli, command, themes, &variants)?,
        (None, Some(input)) => replay_all(&read(input)?, cli, &variants)?,
        (None, None) => eyre::bail!("give an input file or a command to --execute"),
    };
    for ImageFile { path, bytes } in images {
        std::fs::write(&path, bytes)
            .wrap_err_with(|| format!("failed to write {}", path.display()))?;
    }
    Ok(())
}

/// The options, colors and fonts of the image `shot` names.
fn variant(cli: &Cli, config: &Config, shot: &Shot<'_>) -> eyre::Result<Variant> {
    let settings = settings(cli.scale, config, shot.variant, &cli.options());
    let mut colors = theme::load(shot.theme, shot.variant, &GHOSTTY_COLORS)?;
    if let Some(background) = settings.background {
        colors.background = background;
    }
    let fonts = Fonts::load(&FontOptions {
        typeface: &settings.typeface,
        fallbacks: &cli.font_fallbacks,
        size: settings.font_size * cli.scale,
    })?;
    let metrics = fonts.metrics(settings.line_height)?;
    Ok(Variant {
        output: shot.output.clone(),
        settings,
        colors,
        fonts,
        metrics,
    })
}

/// The options of the image of `variant`, at `scale` pixels per point: the defaults, then the
/// config's options, the variant's in the config, and the command line's `flags`, each overriding
/// the ones before.
fn settings(scale: f32, config: &Config, variant: Option<&str>, flags: &Options) -> Settings {
    let mut settings = Settings::new(scale);
    settings.apply(&config.options);
    let options = variant.and_then(|variant| {
        config
            .variants
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(variant))
    });
    if let Some((_, options)) = options {
        settings.apply(options);
    }
    settings.apply(flags);
    settings
}

/// An image to write and where it goes.
struct ImageFile {
    path: PathBuf,
    bytes: Vec<u8>,
}

/// A step of a scenario and, for a shot, the file each variant's image goes to, in the order of
/// the variants.
struct Planned<'s> {
    step: &'s Step,
    outputs: Vec<PathBuf>,
}

/// A screen captured for one variant, to draw once the command is done.
struct Capture<'v> {
    output: PathBuf,
    grid: Grid,
    variant: &'v Variant,
}

/// Replays recorded output once per variant, and renders each.
fn replay_all(output: &[u8], cli: &Cli, variants: &[Variant]) -> eyre::Result<Vec<ImageFile>> {
    variants
        .iter()
        .map(|variant| {
            let grid = replay(output, cli.size, &variant.setup())?;
            Ok(ImageFile {
                path: variant.output.clone(),
                bytes: render_image(&grid, variant, &variant.output, cli)?,
            })
        })
        .collect()
}

/// Runs `command` in a terminal and captures it: without `--size`, everything it writes until it
/// ends, as recorded output; with it, the screens of its scenario's shots, or the screen it settles
/// on.
fn execute(
    cli: &Cli,
    command: &str,
    themes: &[ThemeChoice],
    variants: &[Variant],
) -> eyre::Result<Vec<ImageFile>> {
    let argv = shell_words::split(command)
        .map_err(|err| eyre::eyre!("--execute {command:?} does not split into words: {err}"))?;
    let command = pty::Command {
        argv: &argv,
        env: &cli.env,
        cwd: cli.cwd.as_ref(),
    };
    let first = variants
        .first()
        .ok_or_else(|| eyre::eyre!("there is no image to render"))?;
    let Some(size) = cli.size else {
        // As wide as any guess, so that no line wraps before its width is measured.
        let size = Size {
            cols: cli::MAX_CELLS,
            rows: 24,
        };
        let limit = usize::try_from(MAX_INPUT_BYTES)?;
        let session = Session::start(&command, size, &first.setup(), cli.timeout, Some(limit))?;
        return replay_all(&session.finish()?, cli, variants);
    };

    // The command sees one terminal, so every variant draws its cells at the same size.
    let cells = |variant: &Variant| (variant.metrics.cell_width, variant.metrics.cell_height);
    if variants
        .iter()
        .any(|variant| cells(variant) != cells(first))
    {
        eyre::bail!(
            "theme variants of a running command must draw cells of one size, so they cannot \
             change the font, its size or the line height"
        );
    }
    let steps = match &cli.scenario {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .wrap_err_with(|| format!("failed to read {}", path.display()))?;
            scenario::parse(&text).wrap_err_with(|| format!("scenario {}", path.display()))?
        }
        None => vec![Step::Shot(String::new())],
    };
    let plan = plan(cli, themes, variants, &steps)?;

    let colors: Vec<Colors> = variants.iter().map(|variant| variant.colors).collect();
    let mut session = Session::start(&command, size, &first.setup(), cli.timeout, None)?;
    let mut captures = Vec::new();
    // The shots' kitty images stay alive until they are drawn, so they share one budget; a
    // snapshot shares the images of the one before it that did not change.
    let mut kept: Vec<Rc<Image>> = Vec::new();
    let mut cells = 0;
    for Planned { step, outputs } in plan {
        if !matches!(step, Step::Shot(_)) {
            session.run(step)?;
            continue;
        }
        let grids = session.shot(&colors)?;
        for placement in grids.iter().flat_map(|grid| &grid.placements) {
            if !kept.iter().any(|image| Rc::ptr_eq(image, &placement.image)) {
                kept.push(Rc::clone(&placement.image));
            }
        }
        let pixels: u64 = kept
            .iter()
            .map(|image| u64::from(image.width) * u64::from(image.height))
            .sum();
        cells += grids
            .iter()
            .flat_map(|grid| &grid.rows)
            .map(Vec::len)
            .sum::<usize>();
        if pixels > MAX_PIXELS || cells > MAX_KEPT_CELLS {
            eyre::bail!("the shots are more than ghost-shot keeps until it draws them; take fewer");
        }
        for ((output, grid), variant) in outputs.into_iter().zip(grids).zip(variants) {
            captures.push(Capture {
                output,
                grid,
                variant,
            });
        }
    }
    // Input after the last shot, such as a key that quits, is meant to be acted on; otherwise
    // the command is stopped right away.
    if matches!(steps.last(), Some(Step::Shot(_))) {
        // Dropping the session stops the command, which must happen before the images are drawn.
        // ast-grep-ignore: no-explicit-drop
        drop(session);
    } else {
        session.wind_down()?;
    }
    // Images are drawn once the command is done, so drawing never keeps it waiting.
    captures
        .into_iter()
        .map(|capture| {
            Ok(ImageFile {
                bytes: render_image(&capture.grid, capture.variant, &capture.output, cli)?,
                path: capture.output,
            })
        })
        .collect()
}

/// Pairs each step with the files it writes, one per variant for a shot, all known before the
/// command starts.
fn plan<'s>(
    cli: &Cli,
    themes: &[ThemeChoice],
    variants: &[Variant],
    steps: &'s [Step],
) -> eyre::Result<Vec<Planned<'s>>> {
    let mut plan = Vec::with_capacity(steps.len());
    let mut taken = Vec::new();
    for step in steps {
        let Step::Shot(name) = step else {
            plan.push(Planned {
                step,
                outputs: Vec::new(),
            });
            continue;
        };
        let outputs: Vec<PathBuf> = if name.is_empty() {
            variants
                .iter()
                .map(|variant| variant.output.clone())
                .collect()
        } else {
            let mut base = cli.output.with_file_name(name);
            if let Some(extension) = cli.output.extension() {
                base.set_extension(extension);
            }
            cli::shots(themes, &base)?
                .into_iter()
                .map(|shot| shot.output)
                .collect()
        };
        for output in &outputs {
            // Names that differ only in case collide on a case-insensitive file system.
            let key = output.to_string_lossy().to_lowercase();
            if taken.contains(&key) {
                eyre::bail!("two shots or variants would write {}", output.display());
            }
            taken.push(key);
        }
        plan.push(Planned { step, outputs });
    }
    Ok(plan)
}

/// Draws `grid` with `variant`'s options and fonts, as PNG or as SVG for an output named `.svg`.
fn render_image(grid: &Grid, variant: &Variant, output: &Path, cli: &Cli) -> eyre::Result<Vec<u8>> {
    let rendered = render::render(
        grid,
        &variant.fonts,
        variant.metrics,
        &variant.settings.frame,
        Format::of(output),
    )?;
    if !rendered.missing.is_empty() && !cli.allow_missing_glyphs {
        eyre::bail!(
            "no font has a glyph for {:?}; add a font that has with --font.fallback, or draw \
             blanks with --allow-missing-glyphs",
            rendered.missing
        );
    }
    if let Some(ShadowClipping {
        margin:
            Sides {
                top,
                right,
                bottom,
                left,
            },
        narrow,
        short,
    }) = rendered.shadow_clipping
    {
        let resize = match (narrow, short) {
            (true, true) => ". increase --width and --height to fit the window and shadow",
            (true, false) => ". increase --width to fit the window and shadow",
            (false, true) => ". increase --height to fit the window and shadow",
            (false, false) => "",
        };
        let path = output.display();
        if [top, right, bottom, left]
            .into_iter()
            .all(|side| options::length(side).is_ok())
        {
            eprintln!(
                "ghost-shot: warning: {path}: the margin can clip the shadow. it needs at least --margin {top},{right},{bottom},{left}{resize}"
            );
        } else {
            eprintln!(
                "ghost-shot: warning: {path}: the shadow needs more than the maximum explicit margin. remove the margin from your flags and config or reduce the shadow{resize}"
            );
        }
    }
    Ok(rendered.bytes)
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
    let output = without_final_line_feed(output);
    let size = size.map_or_else(|| size::guess(output, setup), Ok)?;
    let Size { cols, rows } = size;
    let pixels = u64::from(cols)
        * u64::from(setup.cell_width)
        * u64::from(rows)
        * u64::from(setup.cell_height);
    if pixels > MAX_PIXELS {
        eyre::bail!("a screen of {cols}x{rows} cells is more pixels than ghost-shot draws");
    }
    let mut terminal = Terminal::recorded(size, setup)?;
    terminal.write(output);
    if terminal.resized()? {
        eyre::bail!("the output changes the terminal's size, which a screenshot cannot follow");
    }
    terminal.grid()
}

/// `output` without the line feed that ends its last line, which would scroll the first row off
/// the screen.
fn without_final_line_feed(output: &[u8]) -> &[u8] {
    output
        .strip_suffix(b"\r\n")
        .or_else(|| output.strip_suffix(b"\n"))
        .unwrap_or(output)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::options::strategy::options;
    use crate::render::{Border, Frame, Shadow};

    /// The value the last of `sources` that sets one gives.
    fn last<T>(sources: &[&Options], value: impl Fn(&Options) -> Option<T>) -> Option<T> {
        sources.iter().rev().find_map(|options| value(options))
    }

    proptest! {
        /// Every option of an image comes from the last source that sets it, of the config, the
        /// image's variant in the config, and the command line, and otherwise from the defaults.
        #[test]
        fn takes_each_option_from_the_last_source_that_sets_it(
            config in options(),
            dark in options(),
            light in options(),
            flags in options(),
            variant in prop::sample::select(vec![None, Some("DARK"), Some("light"), Some("dim")]),
            scale in (1..=8_u8).prop_map(|halves| f32::from(halves) / 2.0),
        ) {
            // Variants match their names in any case, and a variant the config lacks adds none.
            let chosen = match variant {
                Some("DARK") => Some(&dark),
                Some("light") => Some(&light),
                _ => None,
            };
            let sources: Vec<&Options> = [Some(&config), chosen, Some(&flags)]
                .into_iter()
                .flatten()
                .collect();
            let defaults = Settings::new(scale);
            let config = Config {
                themes: Vec::new(),
                options: config.clone(),
                variants: vec![
                    ("dark".to_owned(), dark.clone()),
                    ("Light".to_owned(), light.clone()),
                ],
            };

            // An explicit `false` turns off a window an earlier source turned on, a width or
            // height of zero makes it automatic again, and a family replaces files an earlier
            // source gave, or the reverse, while the font size resolves on its own.
            let default = defaults.frame;
            let automatic = |length: f32| (length > 0.0).then_some(length);
            let expected = Settings {
                frame: Frame {
                    scale,
                    margin: last(&sources, |options| options.margin),
                    padding: last(&sources, |options| options.padding).unwrap_or(default.padding),
                    controls: last(&sources, |options| options.window).unwrap_or(default.controls),
                    width: last(&sources, |options| options.width).map_or(default.width, automatic),
                    height: last(&sources, |options| options.height)
                        .map_or(default.height, automatic),
                    border: Border {
                        radius: last(&sources, |options| options.border_radius)
                            .unwrap_or(default.border.radius),
                        width: last(&sources, |options| options.border_width)
                            .unwrap_or(default.border.width),
                        color: last(&sources, |options| options.border_color)
                            .unwrap_or(default.border.color),
                    },
                    shadow: Shadow {
                        blur: last(&sources, |options| options.shadow_blur)
                            .unwrap_or(default.shadow.blur),
                        x: last(&sources, |options| options.shadow_x).unwrap_or(default.shadow.x),
                        y: last(&sources, |options| options.shadow_y).unwrap_or(default.shadow.y),
                        color: last(&sources, |options| options.shadow_color)
                            .unwrap_or(default.shadow.color),
                    },
                },
                background: last(&sources, |options| options.background),
                typeface: last(&sources, |options| options.typeface.clone())
                    .unwrap_or(defaults.typeface),
                font_size: last(&sources, |options| options.font_size)
                    .unwrap_or(defaults.font_size),
                line_height: last(&sources, |options| options.line_height)
                    .unwrap_or(defaults.line_height),
            };
            prop_assert_eq!(settings(scale, &config, variant, &flags), expected);
        }
    }
}
