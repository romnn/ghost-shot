//! Draws a [`Grid`] in freeze's window, as PNG or SVG.
//!
//! Everything outside the window and its shadow stays exactly transparent, `(0, 0, 0, 0)`.

mod screen;
mod shadow;
mod svg;

use std::path::Path;

use color_eyre::eyre::{self, OptionExt as _};
use tiny_skia::{FillRule, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::MAX_PIXELS;
use crate::font::{Fonts, Metrics, float, round};
use crate::grid::{Grid, Rgb};
use screen::{PixelRect, View};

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
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The pixels per point.
    pub scale: f32,
    /// The transparent space around the window, or `None` to fit its shadow.
    pub margin: Option<Sides>,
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub radius: f32,
    pub width: f32,
    pub color: Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq)]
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

/// The image formats ghost-shot writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
}

impl Format {
    /// SVG for a path ending in `.svg`, in any case, and PNG for any other.
    pub fn of(path: &Path) -> Self {
        match path.extension() {
            Some(extension) if extension.eq_ignore_ascii_case("svg") => Self::Svg,
            _ => Self::Png,
        }
    }
}

/// An encoded image of a screen and the grapheme clusters no font had glyphs for.
pub struct Rendered {
    pub bytes: Vec<u8>,
    pub missing: Vec<String>,
    pub shadow_clipping: Option<ShadowClipping>,
}

/// How to fit the shadow when the requested margin is too small.
#[derive(Clone, Copy)]
pub struct ShadowClipping {
    pub margin: Sides,
    /// Whether fixed dimensions also need to grow to fit the margin and window.
    pub narrow: bool,
    pub short: bool,
}

/// Renders `grid` in `frame` with `fonts`, whose cells measure `metrics`, as `format`.
pub fn render(
    grid: &Grid,
    fonts: &Fonts,
    metrics: Metrics,
    frame: &Frame,
    format: Format,
) -> eyre::Result<Rendered> {
    let layout = Layout::new(grid, metrics, frame)?;
    match format {
        Format::Png => png(grid, fonts, metrics, &layout),
        Format::Svg => svg::render(grid, fonts, metrics, &layout),
    }
}

/// Where everything goes, in whole pixels, the same for every format.
struct Layout {
    /// The whole image's size.
    width: u32,
    height: u32,
    window: Rect,
    radius: u32,
    border: u32,
    border_color: Rgb,
    view: View,
    shadow: Option<shadow::Shadow>,
    shadow_clipping: Option<ShadowClipping>,
    /// The pixels per point, for the window controls, or `None` without them.
    controls: Option<f32>,
}

impl Layout {
    fn new(grid: &Grid, metrics: Metrics, frame: &Frame) -> eyre::Result<Self> {
        let px = |points: f32| u32::try_from(round(points * frame.scale)).unwrap_or(0);
        let pixels = |sides: Sides| PixelSides {
            top: px(sides.top),
            right: px(sides.right),
            bottom: px(sides.bottom),
            left: px(sides.left),
        };
        let mut padding = pixels(frame.padding);
        let shadow = frame.shadow;
        let shadow = (shadow.color.a != 0
            && (shadow.blur > 0.0 || shadow.x != 0.0 || shadow.y != 0.0))
            .then(|| shadow::Shadow {
                sigma: shadow.blur * frame.scale,
                x: round(shadow.x * frame.scale),
                y: round(shadow.y * frame.scale),
                color: shadow.color,
            });
        let required = shadow
            .as_ref()
            .map_or_else(PixelSides::default, shadow::Shadow::margin);
        let margin = frame.margin.map_or(required, pixels);
        let border = px(frame.border.width);
        let width = frame.width.map(px);
        let height = frame.height.map(px);
        let narrow = width.is_some_and(|width| width <= required.horizontal() + 2 * border);
        let short = height.is_some_and(|height| height <= required.vertical() + 2 * border);
        if frame.margin.is_none() && shadow.is_some() && (narrow || short) {
            eyre::bail!(
                "the image is too small to fit the window and its shadow. increase --width or --height, or reduce the shadow"
            );
        }
        let shadow_clipping = (!margin.covers(required)).then(|| ShadowClipping {
            margin: required.in_points(frame.scale),
            narrow,
            short,
        });
        if frame.controls {
            padding.top += px(CONTROL_PADDING);
        }
        let screen_width = u32::try_from(grid.cols())? * metrics.cell_width;
        let screen_height = u32::try_from(grid.rows.len())? * metrics.cell_height;
        let window_width = width.map_or(padding.left + screen_width + padding.right, |width| {
            width.saturating_sub(margin.horizontal())
        });
        let window_height = height.map_or(padding.top + screen_height + padding.bottom, |height| {
            height.saturating_sub(margin.vertical())
        });
        let width = margin.horizontal() + window_width;
        let height = margin.vertical() + window_height;
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            eyre::bail!(
                "the image would be {width} by {height} pixels, more than ghost-shot draws"
            );
        }
        // Where the screen's part that shows starts along one side of the window, its length, and
        // where drawing ends: the screen is cropped to the window less its padding, and the border
        // covers what lies under it.
        let shown = |start: u32, length: u32, padding: u32, window: u32| {
            let limit = window.saturating_sub(padding);
            let first = start.max(border);
            let last = (start + length)
                .min(limit)
                .min(window.saturating_sub(border));
            let cropped = start + length > limit;
            let end = if cropped { limit } else { window };
            (first, last.saturating_sub(first), end)
        };
        let (x, shown_width, right) =
            shown(padding.left, screen_width, padding.right, window_width);
        let (y, shown_height, bottom) =
            shown(padding.top, screen_height, padding.bottom, window_height);
        let view = View {
            left: padding.left,
            top: padding.top,
            shown: PixelRect {
                x,
                y,
                width: shown_width,
                height: shown_height,
            },
            right,
            bottom,
        };
        Ok(Self {
            width,
            height,
            window: Rect {
                x: margin.left,
                y: margin.top,
                width: window_width,
                height: window_height,
            },
            radius: px(frame.border.radius),
            border,
            border_color: frame.border.color,
            view,
            shadow,
            shadow_clipping,
            controls: frame.controls.then_some(frame.scale),
        })
    }

    /// Whether any of the screen shows, which it does not when the window crops it to nothing.
    fn screen_shows(&self) -> bool {
        self.view.shown.width > 0 && self.view.shown.height > 0
    }

    /// The window's outline.
    fn outline(&self) -> eyre::Result<tiny_skia::Path> {
        self.window.rounded(self.radius)
    }

    /// The outline inside the window's border, for a window at `window`, or `None` without a
    /// border.
    fn inside(&self, window: Rect) -> eyre::Result<Option<tiny_skia::Path>> {
        if self.border == 0 {
            return Ok(None);
        }
        let inside = window
            .inset(self.border)
            .rounded(self.radius.saturating_sub(self.border))?;
        Ok(Some(inside))
    }
}

/// One of the window controls, in pixels from the window's top-left corner.
struct Control {
    x: f32,
    y: f32,
    radius: f32,
    color: Rgb,
}

/// freeze's window controls, at `scale` pixels per point.
fn controls(scale: f32) -> impl Iterator<Item = Control> {
    CONTROL_COLORS
        .into_iter()
        .zip(1..)
        .map(move |(color, index)| Control {
            x: (float(index) * CONTROL_SPACING - CONTROL_RADIUS) * scale,
            y: CONTROL_TOP * scale,
            radius: CONTROL_RADIUS * scale,
            color,
        })
}

/// Draws the layout's image as PNG.
fn png(grid: &Grid, fonts: &Fonts, metrics: Metrics, layout: &Layout) -> eyre::Result<Rendered> {
    let mut pixmap =
        Pixmap::new(layout.width, layout.height).ok_or_eyre("the image has no pixels")?;
    let outline = layout.outline()?;
    if let Some(shadow) = &layout.shadow {
        shadow::draw(&mut pixmap, &outline, shadow)?;
    }
    // The window's own pixels are freed before the PNG encoder copies the image.
    let missing = {
        let contents = draw_window(grid, fonts, metrics, layout)?;
        // The window's outline cuts its corners once, so an edge pixel is as opaque as it is
        // covered.
        pixmap.draw_pixmap(
            i32::try_from(layout.window.x)?,
            i32::try_from(layout.window.y)?,
            contents.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            Some(&mask(layout.width, layout.height, &outline)?),
        );
        contents.missing
    };

    Ok(Rendered {
        bytes: pixmap.encode_png()?,
        missing,
        shadow_clipping: layout.shadow_clipping,
    })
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
    layout: &Layout,
) -> eyre::Result<Contents> {
    let Rect { width, height, .. } = layout.window;
    let mut contents = Pixmap::new(width, height).ok_or_eyre("the window has no pixels")?;
    contents.fill(color(if layout.border > 0 {
        layout.border_color
    } else {
        grid.background
    }));
    // Inside a border, the screen's edge blends with the border it overlaps; without one, the
    // window's outline alone cuts it.
    let inside = layout.inside(Rect {
        x: 0,
        y: 0,
        width,
        height,
    })?;
    if let Some(inside) = &inside {
        fill_path(&mut contents, inside, grid.background);
    }
    for control in layout.controls.into_iter().flat_map(controls) {
        let circle = PathBuilder::from_circle(control.x, control.y, control.radius)
            .ok_or_eyre("the window controls have no size")?;
        fill_path(&mut contents, &circle, control.color);
    }
    let mut missing = Vec::new();
    if layout.screen_shows() {
        let view = layout.view;
        let mut screen =
            Pixmap::new(view.right, view.bottom).ok_or_eyre("the screen has no pixels")?;
        missing = screen::draw(&mut screen, grid, view, fonts, metrics)?;
        let inside = inside
            .map(|inside| mask(width, height, &inside))
            .transpose()?;
        contents.draw_pixmap(
            0,
            0,
            screen.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            inside.as_ref(),
        );
    }
    Ok(Contents {
        pixmap: contents,
        missing,
    })
}

#[derive(Debug, Clone, Copy, Default)]
struct PixelSides {
    top: u32,
    right: u32,
    bottom: u32,
    left: u32,
}

impl PixelSides {
    fn horizontal(self) -> u32 {
        self.left + self.right
    }

    fn vertical(self) -> u32 {
        self.top + self.bottom
    }

    fn covers(self, required: Self) -> bool {
        self.top >= required.top
            && self.right >= required.right
            && self.bottom >= required.bottom
            && self.left >= required.left
    }

    fn in_points(self, scale: f32) -> Sides {
        Sides {
            top: float(self.top) / scale,
            right: float(self.right) / scale,
            bottom: float(self.bottom) / scale,
            left: float(self.left) / scale,
        }
    }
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
