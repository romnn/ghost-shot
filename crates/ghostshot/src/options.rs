//! The options an image is drawn with, resolved once per image from the defaults, the config, the
//! image's variant in the config, and the command line, each overriding the one before.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use crate::grid::Rgb;
use crate::render::{Border, Frame, Rgba, Shadow, Sides};

/// The fonts text is drawn with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typeface {
    /// A built-in family, by name.
    Family(String),
    /// Up to four font files of one family.
    Files(Vec<PathBuf>),
}

/// Options that a config, a variant or the command line sets; those left `None` keep the value
/// from before.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub window: Option<bool>,
    pub padding: Option<Sides>,
    pub margin: Option<Sides>,
    pub background: Option<Rgb>,
    /// The image's width in points, or automatic for 0, as in freeze.
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub border_radius: Option<f32>,
    pub border_width: Option<f32>,
    pub border_color: Option<Rgb>,
    pub shadow_blur: Option<f32>,
    pub shadow_x: Option<f32>,
    pub shadow_y: Option<f32>,
    pub shadow_color: Option<Rgba>,
    /// The family or files as one choice, so a file set earlier never outlives a family set
    /// later.
    pub typeface: Option<Typeface>,
    pub font_size: Option<f32>,
    pub line_height: Option<f32>,
}

/// Everything an image is drawn with.
#[derive(Debug, Clone)]
pub struct Settings {
    pub frame: Frame,
    /// The terminal's background, or the theme's when `None`.
    pub background: Option<Rgb>,
    pub typeface: Typeface,
    /// The font size in points.
    pub font_size: f32,
    /// The cell height relative to the font size.
    pub line_height: f32,
}

impl Settings {
    /// ghostshot's defaults, at `scale` pixels per point.
    pub fn new(scale: f32) -> Self {
        let none = Sides {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        };
        let padding = Sides {
            top: 20.0,
            right: 20.0,
            bottom: 20.0,
            left: 20.0,
        };
        Self {
            frame: Frame {
                scale,
                margin: none,
                padding,
                controls: false,
                width: None,
                height: None,
                border: Border {
                    radius: 0.0,
                    width: 0.0,
                    color: Rgb {
                        r: 0x51,
                        g: 0x51,
                        b: 0x51,
                    },
                },
                shadow: Shadow {
                    blur: 0.0,
                    x: 0.0,
                    y: 0.0,
                    color: Rgba {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                },
            },
            background: None,
            typeface: Typeface::Family("geist-mono".to_owned()),
            font_size: 14.0,
            line_height: 1.2,
        }
    }

    /// Sets every option `options` sets.
    pub fn apply(&mut self, options: &Options) {
        let Options {
            window,
            padding,
            margin,
            background,
            width,
            height,
            border_radius,
            border_width,
            border_color,
            shadow_blur,
            shadow_x,
            shadow_y,
            shadow_color,
            typeface,
            font_size,
            line_height,
        } = options;
        let frame = &mut self.frame;
        let automatic = |length: &f32| (*length > 0.0).then_some(*length);
        set(&mut frame.controls, *window);
        set(&mut frame.padding, *padding);
        set(&mut frame.margin, *margin);
        set(&mut frame.width, width.as_ref().map(automatic));
        set(&mut frame.height, height.as_ref().map(automatic));
        set(&mut frame.border.radius, *border_radius);
        set(&mut frame.border.width, *border_width);
        set(&mut frame.border.color, *border_color);
        set(&mut frame.shadow.blur, *shadow_blur);
        set(&mut frame.shadow.x, *shadow_x);
        set(&mut frame.shadow.y, *shadow_y);
        set(&mut frame.shadow.color, *shadow_color);
        set(&mut self.background, background.map(Some));
        set(&mut self.typeface, typeface.clone());
        set(&mut self.font_size, *font_size);
        set(&mut self.line_height, *line_height);
    }
}

fn set<T>(target: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *target = value;
    }
}

/// The largest length in points, which keeps every image size within 32 bits of pixels.
const MAX_LENGTH: f32 = 10_000.0;

/// A length in points.
pub fn length(number: f32) -> Result<f32, String> {
    within(number, 0.0..=MAX_LENGTH)
}

/// An offset in points, either way.
pub fn offset(number: f32) -> Result<f32, String> {
    within(number, -MAX_LENGTH..=MAX_LENGTH)
}

/// A blur wider than this takes more memory than any shadow needs.
pub fn blur(number: f32) -> Result<f32, String> {
    within(number, 0.0..=50.0)
}

pub fn font_size(number: f32) -> Result<f32, String> {
    positive(number, 1000.0)
}

pub fn line_height(number: f32) -> Result<f32, String> {
    positive(number, 10.0)
}

pub fn scale(number: f32) -> Result<f32, String> {
    positive(number, 16.0)
}

fn positive(number: f32, max: f32) -> Result<f32, String> {
    match within(number, 0.0..=max)? {
        0.0 => Err(format!("expected a number above 0, not {number}")),
        number => Ok(number),
    }
}

fn within(number: f32, range: RangeInclusive<f32>) -> Result<f32, String> {
    if range.contains(&number) {
        Ok(number)
    } else {
        Err(format!(
            "expected a number from {} to {}, not {number}",
            range.start(),
            range.end()
        ))
    }
}

/// Sides from one length for all, two for vertical and horizontal, or four from the top
/// clockwise.
pub fn sides(lengths: &[f32]) -> Result<Sides, String> {
    for &value in lengths {
        length(value)?;
    }
    match *lengths {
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
        _ => Err(format!("expected 1, 2 or 4 lengths, not {}", lengths.len())),
    }
}

/// Sides from 1, 2 or 4 comma-separated lengths.
pub fn parse_sides(value: &str) -> Result<Sides, String> {
    let lengths = value
        .split(',')
        .map(|length| {
            length
                .trim()
                .parse::<f32>()
                .map_err(|_| format!("{length} is not a length in points"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    sides(&lengths)
}

/// A color as `#rrggbb`.
pub fn parse_rgb(value: &str) -> Result<Rgb, String> {
    match *parse_hex(value)? {
        [r, g, b] => Ok(Rgb { r, g, b }),
        _ => Err(format!("expected a color as #rrggbb, not {value}")),
    }
}

/// A color as `#rrggbb`, or with alpha as `#rrggbbaa`.
pub fn parse_rgba(value: &str) -> Result<Rgba, String> {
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
