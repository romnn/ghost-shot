//! Draws a [`Grid`] into a PNG with pinned font files: tiny-skia for the window, the cells and the
//! images, swash for the glyphs.

use std::collections::HashMap;
use std::path::Path;

use libghostty_vt::color::Rgb;
use libghostty_vt::render::ImageLayer;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use swash::{CacheKey, FontRef, GlyphId};
use tiny_skia::{
    Color, FillRule, FilterQuality, Mask, Paint, PathBuilder, Pixmap, PixmapPaint,
    PremultipliedColorU8, Rect, Transform,
};

use crate::Error;
use crate::grid::{Cell, Grid, Placement};

/// One face of a font file, kept with the table offset and cache key swash found when loading it.
struct Face {
    data: Vec<u8>,
    offset: u32,
    key: CacheKey,
}

impl Face {
    fn load(path: &Path) -> Result<Self, Error> {
        let data = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let font = FontRef::from_index(&data, 0)
            .ok_or_else(|| format!("{}: not a font file", path.display()))?;
        let (offset, key) = (font.offset, font.key);
        Ok(Self { data, offset, key })
    }

    fn font(&self) -> FontRef<'_> {
        FontRef {
            data: &self.data,
            offset: self.offset,
            key: self.key,
        }
    }
}

/// The four faces of one monospace family, regular, bold, italic and bold italic.
pub struct Fonts {
    regular: Face,
    bold: Face,
    italic: Face,
    bold_italic: Face,
    /// The font size in pixels.
    size: f32,
}

/// How big a cell is and where its baseline and lines sit, in pixels.
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub cell_width: u32,
    pub cell_height: u32,
    baseline: i32,
    underline: i32,
    strikeout: i32,
    stroke: u32,
}

/// The window drawn around the screen.
const PADDING: u32 = 40;
const TITLE_BAR: u32 = 56;
const RADIUS: f32 = 16.0;

/// The window controls' colors, left to right: close, minimize and zoom.
const CONTROLS: [Rgb; 3] = [
    Rgb {
        r: 0xff,
        g: 0x5f,
        b: 0x57,
    },
    Rgb {
        r: 0xfe,
        g: 0xbc,
        b: 0x2e,
    },
    Rgb {
        r: 0x28,
        g: 0xc8,
        b: 0x40,
    },
];

impl Fonts {
    /// Loads `JetBrainsMonoNL-{Regular,Bold,Italic,BoldItalic}.ttf` from `dir`.
    pub fn load(dir: &Path, size: f32) -> Result<Self, Error> {
        let face = |style: &str| Face::load(&dir.join(format!("JetBrainsMonoNL-{style}.ttf")));
        Ok(Self {
            regular: face("Regular")?,
            bold: face("Bold")?,
            italic: face("Italic")?,
            bold_italic: face("BoldItalic")?,
            size,
        })
    }

    fn face(&self, bold: bool, italic: bool) -> &Face {
        match (bold, italic) {
            (false, false) => &self.regular,
            (true, false) => &self.bold,
            (false, true) => &self.italic,
            (true, true) => &self.bold_italic,
        }
    }

    /// The cell size and line positions, from the regular face's metrics and its `M`'s advance.
    pub fn metrics(&self) -> Result<Metrics, Error> {
        let font = self.regular.font();
        let metrics = font.metrics(&[]).scale(self.size);
        let advance = font
            .glyph_metrics(&[])
            .scale(self.size)
            .advance_width(font.charmap().map('M'));
        let baseline = round(metrics.ascent);
        Ok(Metrics {
            cell_width: u32::try_from(round(advance))?,
            cell_height: u32::try_from(round(metrics.ascent + metrics.descent + metrics.leading))?,
            baseline,
            underline: baseline - round(metrics.underline_offset),
            strikeout: baseline - round(metrics.strikeout_offset),
            stroke: u32::try_from(round(metrics.stroke_size).max(1))?,
        })
    }
}

/// A rasterized glyph: its coverage and where it sits relative to the pen on the baseline.
struct Glyph {
    left: i32,
    top: i32,
    /// The width of a row of `alpha`.
    width: usize,
    alpha: Vec<u8>,
}

/// Renders `grid` in a window and returns the PNG, and the characters no face had a glyph for.
pub fn render(grid: &Grid, fonts: &Fonts) -> Result<(Vec<u8>, Vec<char>), Error> {
    let metrics = fonts.metrics()?;
    let cols = u32::try_from(grid.rows.first().map_or(0, Vec::len))?;
    let rows = u32::try_from(grid.rows.len())?;
    let content_x = PADDING;
    let content_y = TITLE_BAR + PADDING / 2;
    let width = cols * metrics.cell_width + 2 * PADDING;
    let height = content_y + rows * metrics.cell_height + PADDING;
    let mut pixmap = Pixmap::new(width, height).ok_or("the image is too large")?;
    draw_window(&mut pixmap, grid.background)?;

    let mut clip = Mask::new(width, height).ok_or("the image is too large")?;
    let content = Rect::from_xywh(
        float(content_x),
        float(content_y),
        float(cols * metrics.cell_width),
        float(rows * metrics.cell_height),
    )
    .ok_or("the screen has no cells")?;
    clip.fill_path(
        &PathBuilder::from_rect(content),
        FillRule::Winding,
        false,
        Transform::identity(),
    );

    let origin = |col: u32, row: u32| {
        (
            content_x + col * metrics.cell_width,
            content_y + row * metrics.cell_height,
        )
    };

    // Cell backgrounds, then images below text, glyphs and lines, then images above text
    for (cells, row) in grid.rows.iter().zip(0..) {
        for (cell, col) in cells.iter().zip(0..) {
            let (x, y) = origin(col, row);
            fill(
                &mut pixmap,
                x,
                y,
                metrics.cell_width,
                metrics.cell_height,
                cell.bg,
            );
        }
    }
    let draw_images = |pixmap: &mut Pixmap, above: bool| {
        for placement in &grid.placements {
            if (placement.layer == ImageLayer::AboveText) == above {
                draw_image(pixmap, placement, content_x, content_y, &clip);
            }
        }
    };
    draw_images(&mut pixmap, false);
    let mut text = TextPainter::new(fonts, metrics);
    for (cells, row) in grid.rows.iter().zip(0..) {
        for (cell, col) in cells.iter().zip(0..) {
            text.draw(&mut pixmap, cell, origin(col, row));
        }
    }
    draw_images(&mut pixmap, true);

    let mut missing = text.missing;
    missing.sort_unstable();
    missing.dedup();
    Ok((pixmap.encode_png()?, missing))
}

/// Draws the window: a rounded rectangle with every pixel outside it fully transparent, and the
/// window controls in its title bar.
fn draw_window(pixmap: &mut Pixmap, background: Rgb) -> Result<(), Error> {
    let window = rounded_rect(float(pixmap.width()), float(pixmap.height()), RADIUS)?;
    pixmap.fill_path(
        &window,
        &paint(background),
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    for (color, offset) in CONTROLS.into_iter().zip([12.0, 52.0, 92.0]) {
        let center = (float(PADDING) + offset, float(TITLE_BAR) / 2.0 + 8.0);
        let circle =
            PathBuilder::from_circle(center.0, center.1, 12.0).ok_or("a window control")?;
        pixmap.fill_path(
            &circle,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    Ok(())
}

/// Draws cells' text with the four faces, rasterizing each glyph once.
struct TextPainter<'a> {
    fonts: &'a Fonts,
    metrics: Metrics,
    context: ScaleContext,
    /// Each face's glyphs by ID, `None` for one without an outline, such as a space.
    cache: HashMap<(CacheKey, GlyphId), Option<Glyph>>,
    /// The characters no face had a glyph for, in drawing order and with repeats.
    missing: Vec<char>,
}

impl<'a> TextPainter<'a> {
    fn new(fonts: &'a Fonts, metrics: Metrics) -> Self {
        Self {
            fonts,
            metrics,
            context: ScaleContext::new(),
            cache: HashMap::new(),
            missing: Vec::new(),
        }
    }

    /// Draws a cell's glyphs and its underline and strikethrough, with the cell's top-left corner
    /// at `(x, y)`.
    fn draw(&mut self, pixmap: &mut Pixmap, cell: &Cell, (x, y): (u32, u32)) {
        let metrics = self.metrics;
        let span = if cell.wide { 2 } else { 1 } * metrics.cell_width;
        let line = |offset: i32| y.saturating_add_signed(offset);
        if cell.underline {
            fill(
                pixmap,
                x,
                line(metrics.underline),
                span,
                metrics.stroke,
                cell.fg,
            );
        }
        if cell.strikethrough {
            fill(
                pixmap,
                x,
                line(metrics.strikeout),
                span,
                metrics.stroke,
                cell.fg,
            );
        }
        // A kitty image placeholder cell shows the image, which the render state placed already.
        if cell.text.starts_with('\u{10EEEE}') {
            return;
        }
        let styled = self.fonts.face(cell.bold, cell.italic);
        // A base character and its combining marks share the cell's origin.
        for ch in cell.text.chars().filter(|&ch| ch != ' ') {
            let (face, id) = match styled.font().charmap().map(ch) {
                0 => (
                    &self.fonts.regular,
                    self.fonts.regular.font().charmap().map(ch),
                ),
                id => (styled, id),
            };
            if id == 0 {
                self.missing.push(ch);
                continue;
            }
            let glyph = self.cache.entry((face.key, id)).or_insert_with(|| {
                let mut scaler = self
                    .context
                    .builder(face.font())
                    .size(self.fonts.size)
                    .hint(false)
                    .build();
                let image = Render::new(&[Source::Outline])
                    .format(Format::Alpha)
                    .render(&mut scaler, id)?;
                Some(Glyph {
                    left: image.placement.left,
                    top: image.placement.top,
                    width: usize::try_from(image.placement.width).ok()?,
                    alpha: image.data,
                })
            });
            if let Some(glyph) = glyph {
                blend_coverage(
                    pixmap,
                    glyph,
                    signed(x) + glyph.left,
                    signed(y) + metrics.baseline - glyph.top,
                    cell.fg,
                );
            }
        }
    }
}

/// Draws an image placement scaled to its destination, clipped to the screen.
fn draw_image(
    pixmap: &mut Pixmap,
    placement: &Placement,
    content_x: u32,
    content_y: u32,
    clip: &Mask,
) {
    let [sx, sy, sw, sh] = placement.source;
    let Some(mut source) = Pixmap::new(sw, sh) else {
        return;
    };
    let row_length = usize::try_from(sw).unwrap_or(usize::MAX);
    for (pixels, row) in source.pixels_mut().chunks_exact_mut(row_length).zip(0..) {
        for (pixel, col) in pixels.iter_mut().zip(0..) {
            let Ok(at) = usize::try_from(((sy + row) * placement.image_width + sx + col) * 4)
            else {
                continue;
            };
            let Some(&[r, g, b, a]) = placement.rgba.get(at..at + 4) else {
                continue;
            };
            *pixel = Color::from_rgba8(r, g, b, a).premultiply().to_color_u8();
        }
    }
    let transform = Transform::from_row(
        float(placement.width) / float(sw),
        0.0,
        0.0,
        float(placement.height) / float(sh),
        float_signed(signed(content_x) + placement.x),
        float_signed(signed(content_y) + placement.y),
    );
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    pixmap.draw_pixmap(0, 0, source.as_ref(), &paint, transform, Some(clip));
}

/// Blends a glyph's coverage in `color` over the pixmap with its top-left corner at `(x, y)`.
fn blend_coverage(pixmap: &mut Pixmap, glyph: &Glyph, x: i32, y: i32, color: Rgb) {
    let Ok(width) = usize::try_from(pixmap.width()) else {
        return;
    };
    let pixels = pixmap.pixels_mut();
    for (coverage, row) in glyph.alpha.chunks_exact(glyph.width.max(1)).zip(0..) {
        for (&a, col) in coverage.iter().zip(0..) {
            let (Ok(px), Ok(py)) = (usize::try_from(x + col), usize::try_from(y + row)) else {
                continue;
            };
            if a == 0 || px >= width {
                continue;
            }
            let Some(dst) = pixels.get_mut(py * width + px) else {
                continue;
            };
            let a = u32::from(a);
            // Source-over in premultiplied 8-bit integers, so the result never depends on float
            // rounding.
            // Both are weighted averages of 8-bit values, so they fit in a `u8`.
            let channel = |value: u32| u8::try_from(value).unwrap_or(u8::MAX);
            let over =
                |s: u8, d: u8| channel((u32::from(s) * a + u32::from(d) * (255 - a) + 127) / 255);
            let alpha = channel(a + u32::from(dst.alpha()) * (255 - a) / 255);
            // Clamping each channel to the alpha keeps the color a valid premultiplied one.
            if let Some(blended) = PremultipliedColorU8::from_rgba(
                over(color.r, dst.red()).min(alpha),
                over(color.g, dst.green()).min(alpha),
                over(color.b, dst.blue()).min(alpha),
                alpha,
            ) {
                *dst = blended;
            }
        }
    }
}

fn fill(pixmap: &mut Pixmap, x: u32, y: u32, width: u32, height: u32, color: Rgb) {
    if let Some(rect) = Rect::from_xywh(float(x), float(y), float(width), float(height)) {
        let mut paint = paint(color);
        paint.anti_alias = false;
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn paint(color: Rgb) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, 255);
    paint.anti_alias = true;
    paint
}

/// A `width` by `height` rectangle at the origin with corners of `radius`.
fn rounded_rect(width: f32, height: f32, radius: f32) -> Result<tiny_skia::Path, Error> {
    // The control point distance that makes a cubic Bézier approximate a quarter circle.
    let k = radius * 0.552_284_8;
    let mut path = PathBuilder::new();
    path.move_to(radius, 0.0);
    path.line_to(width - radius, 0.0);
    path.cubic_to(width - radius + k, 0.0, width, radius - k, width, radius);
    path.line_to(width, height - radius);
    path.cubic_to(
        width,
        height - radius + k,
        width - radius + k,
        height,
        width - radius,
        height,
    );
    path.line_to(radius, height);
    path.cubic_to(
        radius - k,
        height,
        0.0,
        height - radius + k,
        0.0,
        height - radius,
    );
    path.line_to(0.0, radius);
    path.cubic_to(0.0, radius - k, radius - k, 0.0, radius, 0.0);
    path.close();
    path.finish()
        .ok_or_else(|| "the window is too small for its corners".into())
}

/// A pixel position or size as a signed offset, saturating at `i32::MAX`.
fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// A pixel position or size as the float tiny-skia takes.
#[expect(
    clippy::cast_precision_loss,
    reason = "pixel positions stay far below 2^24, below which every integer is an exact f32"
)]
fn float(value: u32) -> f32 {
    value as f32
}

/// A signed pixel position as the float tiny-skia takes.
#[expect(
    clippy::cast_precision_loss,
    reason = "pixel positions stay far below 2^24, below which every integer is an exact f32"
)]
fn float_signed(value: i32) -> f32 {
    value as f32
}

/// A font metric in pixels, rounded to the nearest whole pixel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "font metrics at a pixel size are a few dozen pixels, and `as` saturates any float \
              outside i32"
)]
fn round(value: f32) -> i32 {
    value.round() as i32
}
