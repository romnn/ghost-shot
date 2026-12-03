//! The command line, with freeze's names for the window, font and input flags.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{ArgAction, Parser};
use color_eyre::eyre;

use crate::font;
use crate::grid::Rgb;
use crate::options::{self, Options, Typeface};
use crate::render::{Rgba, Sides};
use crate::scenario;
use crate::theme;

/// Renders terminal output to a PNG or SVG, drawn by Ghostty's terminal core in freeze's window.
///
/// The options a config sets apply unless given here.
#[derive(Debug, Parser)]
#[command(version)]
pub struct Cli {
    /// The ANSI file to render, or `-` to read standard input.
    #[arg(required_unless_present = "execute", conflicts_with = "execute")]
    pub input: Option<PathBuf>,

    /// A command to run in a terminal and capture, split into words as a shell does, but run
    /// without one; without `--size`, it must end and write lines of text.
    #[arg(short = 'x', long, value_name = "COMMAND")]
    pub execute: Option<String>,

    /// A scenario of waits, keys and shots that drives `--execute`, one shot per image.
    #[arg(long, value_name = "FILE", requires_all = ["execute", "size"])]
    pub scenario: Option<PathBuf>,

    /// An environment variable for `--execute`, as `NAME=VALUE`; repeatable. `TERM` is
    /// `xterm-256color` and `COLORTERM` `truecolor` unless given.
    #[arg(long, value_name = "NAME=VALUE", value_parser = parse_env)]
    pub env: Vec<EnvVar>,

    /// The directory `--execute` runs in; the current one by default.
    #[arg(long, value_name = "DIR", requires = "execute")]
    pub cwd: Option<PathBuf>,

    /// How long `--execute` may take, waits and settling included, such as `30s`.
    #[arg(long, value_name = "DURATION", default_value = "30s", value_parser = parse_timeout)]
    pub timeout: Duration,

    /// Where to write the PNG, or SVG for a name ending in `.svg`.
    #[arg(short, long, default_value = "ghost-shot.png")]
    pub output: PathBuf,

    /// A config in freeze's JSON: the preset `base` or `full`, `user` for
    /// `$XDG_CONFIG_HOME/ghost-shot/user.json` (`~/.config` by default), or a file.
    #[arg(short, long)]
    pub config: Option<String>,

    /// The terminal's size in cells, such as `80x24`; by default the widest line and the number
    /// of lines.
    #[arg(long, value_name = "COLSxROWS", value_parser = parse_size)]
    pub size: Option<Size>,

    /// A terminal theme: `default`, ghost-shot's own and the default, a name from Ghostty's
    /// collection, such as "Catppuccin Latte", or a Ghostty theme file.
    /// Repeat it as `<variant>=<theme>` for several images: the first is written to `--output`,
    /// each other to the same name with `-<variant>` added, such as
    /// `--theme dark=X --theme light=Y -o shot.png` writing `shot.png` and `shot-light.png`.
    /// `default` has a `dark` and a `light` variant, picked by the variant name, and is dark
    /// without one.
    #[arg(long = "theme", value_name = "[VARIANT=]THEME", value_parser = parse_theme)]
    pub themes: Vec<ThemeChoice>,

    /// The terminal's background and the window's color, such as `#1e1e2e`; the theme's by
    /// default.
    #[arg(short, long, value_parser = options::parse_rgb)]
    pub background: Option<Rgb>,

    /// Transparent space around the window in points.
    /// Accepts all sides, `vertical,horizontal`, or `top,right,bottom,left`.
    /// The default fits the shadow.
    #[arg(short, long, value_parser = options::parse_sides)]
    pub margin: Option<Sides>,

    /// Space between the window's edge and the text in points, given like `--margin`; 20 by
    /// default.
    #[arg(short, long, value_parser = options::parse_sides)]
    pub padding: Option<Sides>,

    /// Draws macOS-style window controls; `--window=false` turns off a config's.
    #[arg(
        long,
        action = ArgAction::Set,
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "true",
        value_name = "BOOL"
    )]
    pub window: Option<bool>,

    /// The image's width in points, margin included, which crops or pads the screen; 0 for as
    /// wide as the screen needs.
    #[arg(short = 'W', long, value_parser = parse_length)]
    pub width: Option<f32>,

    /// The image's height in points, given like `--width`.
    #[arg(short = 'H', long, value_parser = parse_length)]
    pub height: Option<f32>,

    /// The window's corner radius in points; 0 by default.
    #[arg(short = 'r', long = "border.radius", value_parser = parse_length)]
    pub border_radius: Option<f32>,

    /// The window border's width in points; 0 by default.
    #[arg(long = "border.width", value_parser = parse_length)]
    pub border_width: Option<f32>,

    /// The window border's color; #515151 by default.
    #[arg(long = "border.color", value_parser = options::parse_rgb)]
    pub border_color: Option<Rgb>,

    /// The shadow's blur, the standard deviation of a Gaussian in points; no shadow when it and
    /// the offsets are zero, as by default.
    #[arg(long = "shadow.blur", value_parser = parse_blur)]
    pub shadow_blur: Option<f32>,

    /// The shadow's horizontal offset in points.
    #[arg(long = "shadow.x", allow_negative_numbers = true, value_parser = parse_offset)]
    pub shadow_x: Option<f32>,

    /// The shadow's vertical offset in points.
    #[arg(long = "shadow.y", allow_negative_numbers = true, value_parser = parse_offset)]
    pub shadow_y: Option<f32>,

    /// The shadow's color, `#rrggbb` or with alpha as `#rrggbbaa`; black by default.
    #[arg(long = "shadow.color", value_parser = options::parse_rgba)]
    pub shadow_color: Option<Rgba>,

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

    /// The font size in points; 14 by default.
    #[arg(long = "font.size", value_parser = parse_font_size)]
    pub font_size: Option<f32>,

    /// The cell height relative to the font size; 1.2 by default.
    #[arg(long = "line-height", value_parser = parse_line_height)]
    pub line_height: Option<f32>,

    /// The pixels per point.
    #[arg(long, default_value_t = 2.0, value_parser = parse_scale)]
    pub scale: f32,

    /// Draws characters no font has a glyph for as blanks instead of failing.
    #[arg(long)]
    pub allow_missing_glyphs: bool,
}

impl Cli {
    /// The options given on the command line, which win over a config's.
    pub fn options(&self) -> Options {
        Options {
            window: self.window,
            padding: self.padding,
            margin: self.margin,
            background: self.background,
            width: self.width,
            height: self.height,
            border_radius: self.border_radius,
            border_width: self.border_width,
            border_color: self.border_color,
            shadow_blur: self.shadow_blur,
            shadow_x: self.shadow_x,
            shadow_y: self.shadow_y,
            shadow_color: self.shadow_color,
            typeface: self.typeface(),
            font_size: self.font_size,
            line_height: self.line_height,
        }
    }

    /// The typeface the font flags choose, if any.
    fn typeface(&self) -> Option<Typeface> {
        // freeze's file wins over its family name, which then only labels it.
        if !self.font_files.is_empty() {
            return Some(Typeface::Files(self.font_files.clone()));
        }
        if let Some(family) = &self.font_family {
            return Some(Typeface::Family(family.clone()));
        }
        match self.fonts.as_slice() {
            [] => None,
            // One value names a family when it is one; a file of that name is `./name`.
            [name] if let Some(family) = name.to_str().filter(|name| font::is_family(name)) => {
                Some(Typeface::Family(family.to_owned()))
            }
            files => Some(Typeface::Files(files.to_vec())),
        }
    }
}

/// The images `themes` draw, the first written to `output` and each other to its name with
/// `-<variant>` before the extension, or one image of [`theme::DEFAULT`] without themes.
///
/// # Errors
///
/// Returns an error when a theme after the first has no variant name, or two variants would
/// write the same file.
pub fn shots<'a>(themes: &'a [ThemeChoice], output: &Path) -> eyre::Result<Vec<Shot<'a>>> {
    let Some((first, others)) = themes.split_first() else {
        return Ok(vec![Shot {
            variant: None,
            theme: theme::DEFAULT,
            output: output.to_owned(),
        }]);
    };
    let mut shots = vec![Shot {
        variant: first.variant.as_deref(),
        theme: &first.theme,
        output: output.to_owned(),
    }];
    if let Some(variant) = first.variant.as_deref().filter(|name| !is_name(name)) {
        eyre::bail!("{}", not_a_variant(variant));
    }
    for choice in others {
        let Some(variant) = &choice.variant else {
            eyre::bail!(
                "theme {} needs a variant name, as in `light={}`, since only the first theme is \
                 written to --output",
                choice.theme,
                choice.theme
            );
        };
        if !is_name(variant) {
            eyre::bail!("{}", not_a_variant(variant));
        }
        // Names that differ only in case collide on a case-insensitive file system.
        if shots
            .iter()
            .filter_map(|shot| shot.variant)
            .any(|other| other.eq_ignore_ascii_case(variant))
        {
            eyre::bail!("two theme variants are named {variant}");
        }
        shots.push(Shot {
            variant: Some(variant),
            theme: &choice.theme,
            output: with_suffix(output, variant),
        });
    }
    Ok(shots)
}

/// A theme and the variant it draws, as `--theme` takes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    pub variant: Option<String>,
    /// A built-in theme's name or a theme file's path.
    pub theme: String,
}

/// An image to render: its variant, the theme it draws with and where it goes.
pub struct Shot<'a> {
    pub variant: Option<&'a str>,
    /// A built-in theme's name or a theme file's path, [`theme::DEFAULT`] when none is given.
    pub theme: &'a str,
    pub output: PathBuf,
}

/// `path` with `-<suffix>` before its extension.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(format!("-{suffix}"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    path.with_file_name(name)
}

/// An environment variable for `--execute`.
#[derive(Debug, Clone)]
pub struct EnvVar {
    pub name: OsString,
    pub value: OsString,
}

/// A terminal size in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// Whether `name` is a variant or shot name: letters, digits, `-` and `_`, so that it fits in a
/// file name.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

fn not_a_variant(name: &str) -> String {
    format!("theme variant {name:?} is not letters, digits, `-` and `_`, as a file name needs")
}

/// Parses `[<variant>=]<theme>`; a theme whose name has an `=` after a word that could be a
/// variant name is given as `x=<theme>`.
fn parse_theme(value: &str) -> Result<ThemeChoice, String> {
    let choice = match value.split_once('=') {
        Some((variant, theme)) if is_name(variant) => ThemeChoice {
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

/// The largest terminal size in cells.
pub const MAX_CELLS: u16 = 1000;

fn parse_env(value: &str) -> Result<EnvVar, String> {
    match value.split_once('=') {
        Some((name, value)) if !name.is_empty() => Ok(EnvVar {
            name: name.into(),
            value: value.into(),
        }),
        _ => Err(format!("expected NAME=VALUE, not {value}")),
    }
}

fn parse_timeout(value: &str) -> Result<Duration, String> {
    scenario::duration(value).map_err(|err| err.to_string())
}

fn parse_number(value: &str, valid: fn(f32) -> Result<f32, String>) -> Result<f32, String> {
    let number = value
        .parse::<f32>()
        .map_err(|_| format!("expected a number, not {value}"))?;
    valid(number)
}

fn parse_length(value: &str) -> Result<f32, String> {
    parse_number(value, options::length)
}

fn parse_offset(value: &str) -> Result<f32, String> {
    parse_number(value, options::offset)
}

fn parse_blur(value: &str) -> Result<f32, String> {
    parse_number(value, options::blur)
}

fn parse_font_size(value: &str) -> Result<f32, String> {
    parse_number(value, options::font_size)
}

fn parse_line_height(value: &str) -> Result<f32, String> {
    parse_number(value, options::line_height)
}

fn parse_scale(value: &str) -> Result<f32, String> {
    parse_number(value, options::scale)
}
