//! Draws a [`Grid`] in freeze's window and encodes it as PNG.
//!
//! Everything outside the window and its shadow stays exactly transparent, `(0, 0, 0, 0)`.

mod screen;
mod shadow;

use color_eyre::eyre::{self, OptionExt as _};
use tiny_skia::{FillRule, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::font::{Fonts, Metrics, float, round};
use crate::grid::{Grid, Rgb};

/// A color with alpha, unpremultiplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Lengths on each side of a rectangle, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sides {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// The window around the screen and the space around the window, with lengths in points.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The pixels per point.
    pub scale: f32,
    /// The transparent space around the window, where its shadow falls.
    pub margin: Sides,
    /// The space between the window's edge and the screen.
    pub padding: Sides,
    /// Whether to draw macOS-style window controls above the screen.
    pub controls: bool,
    /// The whole image's size, which crops the screen, or as large as the screen needs when
    /// `None`.
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub border: Border,
    pub shadow: Shadow,
}

#[derive(Debug, Clone, Copy)]
pub struct Border {
    pub radius: f32,
    pub width: f32,
    pub color: Rgb,
}

#[derive(Debug, Clone, Copy)]
pub struct Shadow {
    /// The standard deviation of the blur.
    pub blur: f32,
    pub x: f32,
    pub y: f32,
    pub color: Rgba,
}

/// freeze's window controls: close, minimize and zoom.
const CONTROL_COLORS: [Rgb; 3] = [
    Rgb {
        r: 0xff,
        g: 0x5a,
        b: 0x54,
    },
    Rgb {
        r: 0xe6,
        g: 0xbf,
        b: 0x29,
    },
    Rgb {
        r: 0x52,
        g: 0xc1,
        b: 0x2b,
    },
];

/// freeze's control geometry in points: the radius, the distance between centers, the centers'
/// distance from the window's top, and the padding the controls add above the screen.
const CONTROL_RADIUS: f32 = 5.5;
const CONTROL_SPACING: f32 = 19.0;
const CONTROL_TOP: f32 = 12.0;
const CONTROL_PADDING: f32 = 15.0;

/// The most pixels an image or a screen may have, about 5800 by 5800, which keeps the few buffers
/// of that size alive at once within a gigabyte.
pub const MAX_PIXELS: u64 = 1 << 25;

/// A PNG of a screen and the grapheme clusters no font had glyphs for.
pub struct Rendered {
    pub png: Vec<u8>,
    pub missing: Vec<String>,
}

/// Renders `grid` in `frame` with `fonts`, whose cells measure `metrics`.
pub fn render(
    grid: &Grid,
    fonts: &Fonts,
    metrics: Metrics,
    frame: &Frame,
) -> eyre::Result<Rendered> {
    let px = |points: f32| u32::try_from(round(points * frame.scale)).unwrap_or(0);
    let [margin, mut padding] = [frame.margin, frame.padding].map(|sides| PixelSides {
        top: px(sides.top),
        right: px(sides.right),
        bottom: px(sides.bottom),
        left: px(sides.left),
    });
    if frame.controls {
        padding.top += px(CONTROL_PADDING);
    }

    // Layout
    let screen_width = u32::try_from(grid.cols())? * metrics.cell_width;
    let screen_height = u32::try_from(grid.rows.len())? * metrics.cell_height;
    let window_width = frame
        .width
        .map_or(padding.left + screen_width + padding.right, |width| {
            px(width).saturating_sub(margin.left + margin.right)
        });
    let window_height = frame
        .height
        .map_or(padding.top + screen_height + padding.bottom, |height| {
            px(height).saturating_sub(margin.top + margin.bottom)
        });
    let width = margin.left + window_width + margin.right;
    let height = margin.top + window_height + margin.bottom;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        eyre::bail!("the image would be {width} by {height} pixels, more than ghostshot draws");
    }
    let mut pixmap = Pixmap::new(width, height).ok_or_eyre("the image has no pixels")?;

    // Shadow
    let radius = px(frame.border.radius);
    let window = Rect {
        x: margin.left,
        y: margin.top,
        width: window_width,
        height: window_height,
    };
    let outline = window.rounded(radius)?;
    let shadow = frame.shadow;
    if shadow.blur > 0.0 || shadow.x != 0.0 || shadow.y != 0.0 {
        shadow::draw(
            &mut pixmap,
            &outline,
            &shadow::Shadow {
                sigma: shadow.blur * frame.scale,
                x: round(shadow.x * frame.scale),
                y: round(shadow.y * frame.scale),
                color: shadow.color,
            },
        )?;
    }

    let contents = draw_window(
        grid,
        fonts,
        metrics,
        frame,
        &WindowLayout {
            width: window_width,
            height: window_height,
            // The screen is cropped to the window less its padding.
            screen_width: screen_width
                .min(window_width.saturating_sub(padding.left + padding.right)),
            screen_height: screen_height
                .min(window_height.saturating_sub(padding.top + padding.bottom)),
            padding,
            radius,
            border: px(frame.border.width),
        },
    )?;

    // The window's outline cuts its corners once, so an edge pixel is as opaque as it is covered.
    pixmap.draw_pixmap(
        i32::try_from(window.x)?,
        i32::try_from(window.y)?,
        contents.pixmap.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        Some(&mask(width, height, &outline)?),
    );
    // The window's pixels are no longer needed while the PNG encoder copies the image.
    let Contents {
        pixmap: window_pixels,
        missing,
    } = contents;
    drop(window_pixels);

    Ok(Rendered {
        png: pixmap.encode_png()?,
        missing,
    })
}

/// The window's size and the lengths inside it, in pixels.
struct WindowLayout {
    width: u32,
    height: u32,
    /// The part of the screen the window shows.
    screen_width: u32,
    screen_height: u32,
    padding: PixelSides,
    radius: u32,
    border: u32,
}

/// The window's opaque pixels and the grapheme clusters no font had glyphs for.
struct Contents {
    pixmap: Pixmap,
    missing: Vec<String>,
}

/// Draws the window's border, background, controls and screen, all opaque.
fn draw_window(
    grid: &Grid,
    fonts: &Fonts,
    metrics: Metrics,
    frame: &Frame,
    layout: &WindowLayout,
) -> eyre::Result<Contents> {
    let &WindowLayout {
        width,
        height,
        screen_width,
        screen_height,
        padding,
        radius,
        border,
    } = layout;
    let mut contents = Pixmap::new(width, height).ok_or_eyre("the window has no pixels")?;
    contents.fill(color(if border > 0 {
        frame.border.color
    } else {
        grid.background
    }));
    // Inside a border, the screen's edge blends with the border it overlaps; without one, the
    // window's outline alone cuts it.
    let inside = if border > 0 {
        let inside = Rect {
            x: 0,
            y: 0,
            width,
            height,
        }
        .inset(border)
        .rounded(radius.saturating_sub(border))?;
        fill_path(&mut contents, &inside, grid.background);
        Some(inside)
    } else {
        None
    };
    if frame.controls {
        draw_controls(&mut contents, frame.scale)?;
    }
    let screen = screen::draw(grid, fonts, metrics, screen_width, screen_height);
    if let Some(screen_pixmap) = screen.pixmap {
        let inside = inside
            .map(|inside| mask(width, height, &inside))
            .transpose()?;
        contents.draw_pixmap(
            i32::try_from(padding.left)?,
            i32::try_from(padding.top)?,
            screen_pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            inside.as_ref(),
        );
    }
    Ok(Contents {
        pixmap: contents,
        missing: screen.missing,
    })
}

#[derive(Debug, Clone, Copy)]
struct PixelSides {
    top: u32,
    right: u32,
    bottom: u32,
    left: u32,
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Rect {
    /// The rectangle shrunk by `by` pixels on each side.
    fn inset(self, by: u32) -> Self {
        Self {
            x: self.x + by,
            y: self.y + by,
            width: self.width.saturating_sub(2 * by),
            height: self.height.saturating_sub(2 * by),
        }
    }

    /// The rectangle with corners of `radius`, limited to half its shorter side.
    fn rounded(self, radius: u32) -> eyre::Result<tiny_skia::Path> {
        let (x, y) = (float(self.x), float(self.y));
        let (width, height) = (float(self.width), float(self.height));
        let radius = float(radius).min(width / 2.0).min(height / 2.0);
        if radius <= 0.0 {
            let rect = tiny_skia::Rect::from_xywh(x, y, width, height)
                .ok_or_eyre("the window has no pixels")?;
            return Ok(PathBuilder::from_rect(rect));
        }
        // The control point distance that makes a cubic Bézier approximate a quarter circle.
        let k = radius * 0.552_284_8;
        let (right, bottom) = (x + width, y + height);
        let mut path = PathBuilder::new();
        path.move_to(x + radius, y);
        path.line_to(right - radius, y);
        path.cubic_to(
            right - radius + k,
            y,
            right,
            y + radius - k,
            right,
            y + radius,
        );
        path.line_to(right, bottom - radius);
        path.cubic_to(
            right,
            bottom - radius + k,
            right - radius + k,
            bottom,
            right - radius,
            bottom,
        );
        path.line_to(x + radius, bottom);
        path.cubic_to(
            x + radius - k,
            bottom,
            x,
            bottom - radius + k,
            x,
            bottom - radius,
        );
        path.line_to(x, y + radius);
        path.cubic_to(x, y + radius - k, x + radius - k, y, x + radius, y);
        path.close();
        path.finish().ok_or_eyre("the window has no pixels")
    }
}

/// Draws freeze's window controls at the window's top left.
fn draw_controls(window: &mut Pixmap, scale: f32) -> eyre::Result<()> {
    for (color, index) in CONTROL_COLORS.into_iter().zip(1..) {
        let center_x = (float(index) * CONTROL_SPACING - CONTROL_RADIUS) * scale;
        let center_y = CONTROL_TOP * scale;
        let circle = PathBuilder::from_circle(center_x, center_y, CONTROL_RADIUS * scale)
            .ok_or_eyre("the window controls have no size")?;
        fill_path(window, &circle, color);
    }
    Ok(())
}

/// An anti-aliased mask of `path` in an area of `width` by `height` pixels.
fn mask(width: u32, height: u32, path: &tiny_skia::Path) -> eyre::Result<Mask> {
    let mut mask = Mask::new(width, height).ok_or_eyre("the image has no pixels")?;
    mask.fill_path(path, FillRule::Winding, true, Transform::identity());
    Ok(mask)
}

fn color(color: Rgb) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(color.r, color.g, color.b, 255)
}

fn fill_path(pixmap: &mut Pixmap, path: &tiny_skia::Path, color: Rgb) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, 255);
    paint.anti_alias = true;
    pixmap.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}
