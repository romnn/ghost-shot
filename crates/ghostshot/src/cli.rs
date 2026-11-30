//! The command line, with freeze's names for the window, font and input flags.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use clap::Parser;
use color_eyre::eyre;

use crate::font;
use crate::grid::Rgb;
use crate::render::{Border, Frame, Rgba, Shadow, Sides};

/// Renders terminal output to a PNG, drawn by Ghostty's terminal core in freeze's window.
#[derive(Debug, Parser)]
#[command(version)]
pub struct Cli {
    /// The ANSI file to render, or `-` to read standard input.
    pub input: PathBuf,

    /// Where to write the PNG.
    #[arg(short, long, default_value = "ghostshot.png")]
    pub output: PathBuf,

    /// The terminal's size in cells, such as `80x24`; by default the widest line and the number
    /// of lines.
    #[arg(long, value_name = "COLSxROWS", value_parser = parse_size)]
    pub size: Option<Size>,

    /// A terminal theme: a name from Ghostty's collection, such as "Catppuccin Latte", or a
    /// Ghostty theme file. Repeat it as `<variant>=<theme>` for several images: the first is
    /// written to `--output`, each other to the same name with `-<variant>` added, such as
    /// `--theme dark=X --theme light=Y -o shot.png` writing `shot.png` and `shot-light.png`.
    #[arg(long = "theme", value_name = "[VARIANT=]THEME", value_parser = parse_theme)]
    pub themes: Vec<ThemeChoice>,

    /// The terminal's background and the window's color, such as `#1e1e2e`; the theme's by
    /// default.
    #[arg(short, long, value_parser = parse_rgb)]
    pub background: Option<Rgb>,

    /// Transparent space around the window in points: all sides, `vertical,horizontal`, or
    /// `top,right,bottom,left`.
    #[arg(short, long, default_value = "0", value_parser = parse_sides)]
    pub margin: Sides,

    /// Space between the window's edge and the text in points, given like `--margin`.
    #[arg(short, long, default_value = "20", value_parser = parse_sides)]
    pub padding: Sides,

    /// Draws macOS-style window controls.
    #[arg(long)]
    pub window: bool,

    /// The image's width in points, margin included, which crops or pads the screen.
    #[arg(short = 'W', long, value_parser = parse_length)]
    pub width: Option<f32>,

    /// The image's height in points, margin included, which crops or pads the screen.
    #[arg(short = 'H', long, value_parser = parse_length)]
    pub height: Option<f32>,

    /// The window's corner radius in points.
    #[arg(short = 'r', long = "border.radius", default_value_t = 0.0, value_parser = parse_length)]
    pub border_radius: f32,

    /// The window border's width in points.
    #[arg(long = "border.width", default_value_t = 0.0, value_parser = parse_length)]
    pub border_width: f32,

    /// The window border's color.
    #[arg(long = "border.color", default_value = "#515151", value_parser = parse_rgb)]
    pub border_color: Rgb,

    /// The shadow's blur, the standard deviation of a Gaussian in points; no shadow when it and
    /// the offsets are zero.
    #[arg(long = "shadow.blur", default_value_t = 0.0, value_parser = parse_blur)]
    pub shadow_blur: f32,

    /// The shadow's horizontal offset in points.
    #[arg(
        long = "shadow.x",
        default_value_t = 0.0,
        allow_negative_numbers = true,
        value_parser = parse_offset
    )]
    pub shadow_x: f32,

    /// The shadow's vertical offset in points.
    #[arg(
        long = "shadow.y",
        default_value_t = 0.0,
        allow_negative_numbers = true,
        value_parser = parse_offset
    )]
    pub shadow_y: f32,

    /// The shadow's color, `#rrggbb` or with alpha as `#rrggbbaa`.
    #[arg(long = "shadow.color", default_value = "#000000", value_parser = parse_rgba)]
    pub shadow_color: Rgba,

    /// The font to draw text with: a built-in family, geist-mono (the default), jetbrains-mono,
    /// ibm-plex-mono or source-code-pro; or a font file, repeated for up to four faces of one
    /// family told apart by their own style.
    #[arg(
        long = "font",
        value_name = "FAMILY|FILE",
        conflicts_with_all = ["font_family", "font_files"]
    )]
    pub fonts: Vec<PathBuf>,

    /// freeze's name for a built-in family, as `--font` takes it.
    #[arg(long = "font.family", value_name = "FAMILY")]
    pub font_family: Option<String>,

    /// freeze's name for a font file, as `--font` takes it; it wins over `--font.family`, as in
    /// freeze.
    #[arg(long = "font.file", value_name = "FILE")]
    pub font_files: Vec<PathBuf>,

    /// A font file for characters the family lacks, such as CJK or emoji; repeatable, tried in
    /// order.
    #[arg(long = "font.fallback")]
    pub font_fallbacks: Vec<PathBuf>,

    /// The font size in points.
    #[arg(long = "font.size", default_value_t = 14.0, value_parser = parse_font_size)]
    pub font_size: f32,

    /// The cell height relative to the font size.
    #[arg(long = "line-height", default_value_t = 1.2, value_parser = parse_line_height)]
    pub line_height: f32,

    /// The pixels per point.
    #[arg(long, default_value_t = 2.0, value_parser = parse_scale)]
    pub scale: f32,

    /// Draws characters no font has a glyph for as blanks instead of failing.
    #[arg(long)]
    pub allow_missing_glyphs: bool,
}

impl Cli {
    /// The typeface the font flags choose.
    pub fn typeface(&self) -> Typeface<'_> {
        // freeze's file wins over its family name, which then only labels it.
        if !self.font_files.is_empty() {
            return Typeface::Files(&self.font_files);
        }
        if let Some(family) = &self.font_family {
            return Typeface::Family(family);
        }
        match self.fonts.as_slice() {
            [] => Typeface::Family(DEFAULT_FAMILY),
            // One value names a family when it is one; a file of that name is `./name`.
            [name] if let Some(family) = name.to_str().filter(|name| font::is_family(name)) => {
                Typeface::Family(family)
            }
            files => Typeface::Files(files),
        }
    }

    /// The window and the space around it.
    pub fn frame(&self) -> Frame {
        Frame {
            scale: self.scale,
            margin: self.margin,
            padding: self.padding,
            controls: self.window,
            width: self.width,
            height: self.height,
            border: Border {
                radius: self.border_radius,
                width: self.border_width,
                color: self.border_color,
            },
            shadow: Shadow {
                blur: self.shadow_blur,
                x: self.shadow_x,
                y: self.shadow_y,
                color: self.shadow_color,
            },
        }
    }

    /// The images to render, the first written to `--output` and each other to its name with
    /// `-<variant>` before the extension.
    ///
    /// # Errors
    ///
    /// Returns an error when a theme after the first has no variant name, or two variants would
    /// write the same file.
    pub fn shots(&self) -> eyre::Result<Vec<Shot<'_>>> {
        let Some((first, others)) = self.themes.split_first() else {
            return Ok(vec![Shot {
                theme: None,
                output: self.output.clone(),
            }]);
        };
        let mut shots = vec![Shot {
            theme: Some(&first.theme),
            output: self.output.clone(),
        }];
        let mut variants: Vec<String> = first
            .variant
            .iter()
            .map(|variant| variant.to_lowercase())
            .collect();
        for choice in others {
            let Some(variant) = &choice.variant else {
                eyre::bail!(
                    "--theme {} needs a variant name, as in `light={}`, since only the first \
                     theme is written to --output",
                    choice.theme,
                    choice.theme
                );
            };
            // Names that differ only in case collide on a case-insensitive file system.
            if variants.contains(&variant.to_lowercase()) {
                eyre::bail!("two --theme variants are named {variant}");
            }
            variants.push(variant.to_lowercase());
            shots.push(Shot {
                theme: Some(&choice.theme),
                output: with_suffix(&self.output, variant),
            });
        }
        Ok(shots)
    }
}

/// A theme and the variant it draws, as `--theme` takes them.
#[derive(Debug, Clone)]
pub struct ThemeChoice {
    pub variant: Option<String>,
    /// A built-in theme's name or a theme file's path.
    pub theme: String,
}

/// An image to render: the theme it draws with and where it goes.
pub struct Shot<'a> {
    /// The theme, or none for Ghostty's default colors.
    pub theme: Option<&'a str>,
    pub output: PathBuf,
}

/// `path` with `-<suffix>` before its extension.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = match path.extension() {
        Some(extension) => format!("{stem}-{suffix}.{}", extension.to_string_lossy()),
        None => format!("{stem}-{suffix}"),
    };
    path.with_file_name(name)
}

/// The built-in family drawn without a font flag.
const DEFAULT_FAMILY: &str = "geist-mono";

/// The fonts text is drawn with.
pub enum Typeface<'a> {
    /// A built-in family, by name.
    Family(&'a str),
    /// Up to four font files of one family.
    Files(&'a [PathBuf]),
}

/// A terminal size in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// Parses `[<variant>=]<theme>`, where a variant name is letters, digits, `-` and `_`, so that it
/// fits in a file name; a theme whose name has an `=` after such a word is given as `x=<theme>`.
fn parse_theme(value: &str) -> Result<ThemeChoice, String> {
    let is_variant = |name: &str| {
        !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    };
    let choice = match value.split_once('=') {
        Some((variant, theme)) if is_variant(variant) => ThemeChoice {
            variant: Some(variant.to_owned()),
            theme: theme.to_owned(),
        },
        _ => ThemeChoice {
            variant: None,
            theme: value.to_owned(),
        },
    };
    if choice.theme.is_empty() {
        return Err("a theme needs a name or a file".to_owned());
    }
    Ok(choice)
}

fn parse_size(value: &str) -> Result<Size, String> {
    let error =
        || format!("expected COLSxROWS, each from 1 to {MAX_CELLS}, such as 80x24, not {value}");
    let (cols, rows) = value.split_once('x').ok_or_else(error)?;
    let (Ok(cols), Ok(rows)) = (cols.parse(), rows.parse()) else {
        return Err(error());
    };
    if !(1..=MAX_CELLS).contains(&cols) || !(1..=MAX_CELLS).contains(&rows) {
        return Err(error());
    }
    Ok(Size { cols, rows })
}

/// The largest length in points, which keeps every image size within 32 bits of pixels.
const MAX_LENGTH: f32 = 10_000.0;

/// The largest terminal size in cells.
pub const MAX_CELLS: u16 = 1000;

fn parse_length(value: &str) -> Result<f32, String> {
    parse_number(value, 0.0..=MAX_LENGTH)
}

fn parse_offset(value: &str) -> Result<f32, String> {
    parse_number(value, -MAX_LENGTH..=MAX_LENGTH)
}

/// A blur wider than this takes more memory than any shadow needs.
fn parse_blur(value: &str) -> Result<f32, String> {
    parse_number(value, 0.0..=50.0)
}

fn parse_font_size(value: &str) -> Result<f32, String> {
    parse_positive(value, 1000.0)
}

fn parse_line_height(value: &str) -> Result<f32, String> {
    parse_positive(value, 10.0)
}

fn parse_scale(value: &str) -> Result<f32, String> {
    parse_positive(value, 16.0)
}

fn parse_positive(value: &str, max: f32) -> Result<f32, String> {
    match parse_number(value, 0.0..=max)? {
        0.0 => Err(format!("expected a number above 0, not {value}")),
        number => Ok(number),
    }
}

fn parse_number(value: &str, range: RangeInclusive<f32>) -> Result<f32, String> {
    match value.parse::<f32>() {
        Ok(number) if range.contains(&number) => Ok(number),
        _ => Err(format!(
            "expected a number from {} to {}, not {value}",
            range.start(),
            range.end()
        )),
    }
}

fn parse_sides(value: &str) -> Result<Sides, String> {
    let lengths = value
        .split(',')
        .map(|length| match length.trim().parse::<f32>() {
            Ok(length) if (0.0..=MAX_LENGTH).contains(&length) => Ok(length),
            _ => Err(format!("{length} is not a length in points")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    match *lengths.as_slice() {
        [all] => Ok(Sides {
            top: all,
            right: all,
            bottom: all,
            left: all,
        }),
        [vertical, horizontal] => Ok(Sides {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }),
        [top, right, bottom, left] => Ok(Sides {
            top,
            right,
            bottom,
            left,
        }),
        _ => Err(format!(
            "expected 1, 2 or 4 comma-separated lengths, not {}",
            lengths.len()
        )),
    }
}

fn parse_rgb(value: &str) -> Result<Rgb, String> {
    match *parse_hex(value)? {
        [r, g, b] => Ok(Rgb { r, g, b }),
        _ => Err(format!("expected a color as #rrggbb, not {value}")),
    }
}

fn parse_rgba(value: &str) -> Result<Rgba, String> {
    match *parse_hex(value)? {
        [r, g, b] => Ok(Rgba { r, g, b, a: 255 }),
        [r, g, b, a] => Ok(Rgba { r, g, b, a }),
        _ => Err(format!(
            "expected a color as #rrggbb or #rrggbbaa, not {value}"
        )),
    }
}

/// The bytes of a `#`-prefixed hexadecimal color.
fn parse_hex(value: &str) -> Result<Vec<u8>, String> {
    let error = || format!("expected a hexadecimal color such as #1e1e2e, not {value}");
    let digits = value.strip_prefix('#').ok_or_else(error)?;
    if digits.len() % 2 != 0 || !digits.is_ascii() {
        return Err(error());
    }
    (0..digits.len())
        .step_by(2)
        .map(|at| {
            digits
                .get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(error)
        })
        .collect()
}
