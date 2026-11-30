//! Draws the terminal screen: cell backgrounds, images, text, line art and text decorations.
//!
//! One walk over the grid decides what is drawn where and in which order; a [`Surface`] draws it,
//! as a PNG's pixels or an SVG's elements, and each surface draws every shape by the same rules.

use color_eyre::eyre;

use tiny_skia::{
    FilterQuality, LineCap, PathBuilder, Pattern, Pixmap, PixmapRef, PremultipliedColorU8, Rect,
    SpreadMode, Stroke, Transform,
};

use crate::font::{Fonts, Metrics, Pixels, PlacedGlyph, Style, Typesetter, float};
use crate::grid::{Cell, Grid, Layer, Placement, Rgb, Underline};
use crate::sprite::{self, Sprite};

/// The kitty graphics placeholder, whose cells show an image the render state already placed.
const IMAGE_PLACEHOLDER: char = '\u{10EEEE}';

/// What the screen is drawn on, in the screen's pixels from its top-left corner.
pub trait Surface {
    /// Fills a rectangle of whole pixels.
    fn fill(&mut self, rect: PixelRect, paint: Paint);
    /// Strokes a wave across `span` pixels, `thickness` thick, from `(x, y)`.
    fn curly(&mut self, x: u32, y: u32, span: u32, thickness: u32, paint: Paint);
    /// Draws the part of an image a placement shows, scaled to its destination.
    fn image(&mut self, placement: &Placement);
    /// Draws line art in a cell whose top-left corner is `(x, y)`.
    fn sprite(&mut self, x: u32, y: u32, ch: char, sprite: &Sprite, paint: Paint);
    /// Draws a glyph with its pen on the baseline at `(x, y)`.
    ///
    /// # Errors
    ///
    /// Returns an error when the glyph is too large to draw.
    fn glyph(
        &mut self,
        typesetter: &mut Typesetter<'_>,
        placed: PlacedGlyph,
        x: i32,
        y: i32,
        paint: Paint,
    ) -> eyre::Result<()>;
}

/// A rectangle of whole pixels.
#[derive(Debug, Clone, Copy)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Draws `grid` on `surface` and returns the grapheme clusters no font had glyphs for.
///
/// Cells without a background of their own stay transparent, so the window shows through them.
///
/// # Errors
///
/// Returns an error when a glyph is too large to draw.
pub fn draw(
    surface: &mut impl Surface,
    grid: &Grid,
    fonts: &Fonts,
    metrics: Metrics,
) -> eyre::Result<Vec<String>> {
    let cells = || {
        grid.rows.iter().zip(0..).flat_map(move |(row, y)| {
            row.iter().zip(0..).map(move |(cell, x)| {
                let origin = Origin {
                    x: x * metrics.cell_width,
                    y: y * metrics.cell_height,
                };
                (cell, origin)
            })
        })
    };

    // Images below backgrounds, backgrounds, images below text, text, images above text
    draw_images(surface, grid, Layer::BelowBackground);
    for (cell, origin) in cells() {
        if let Some(bg) = cell.bg {
            let rect = PixelRect {
                x: origin.x,
                y: origin.y,
                width: metrics.cell_width,
                height: metrics.cell_height,
            };
            surface.fill(rect, bg.into());
        }
    }
    draw_images(surface, grid, Layer::BelowText);
    let mut text = Text {
        typesetter: Typesetter::new(fonts, metrics),
        metrics,
        missing: Vec::new(),
    };
    for (cell, origin) in cells().filter(|(cell, _)| !cell.spacer) {
        text.draw(surface, cell, origin)?;
    }
    draw_images(surface, grid, Layer::AboveText);

    let mut missing = text.missing;
    missing.sort_unstable();
    missing.dedup();
    Ok(missing)
}

/// A cell's top-left corner in the screen's pixels.
#[derive(Debug, Clone, Copy)]
struct Origin {
    x: u32,
    y: u32,
}

/// Draws cells' text and decorations.
struct Text<'a> {
    typesetter: Typesetter<'a>,
    metrics: Metrics,
    missing: Vec<String>,
}

impl Text<'_> {
    fn draw(
        &mut self,
        surface: &mut impl Surface,
        cell: &Cell,
        origin: Origin,
    ) -> eyre::Result<()> {
        let metrics = self.metrics;
        let span = if cell.wide { 2 } else { 1 } * metrics.cell_width;
        // Faint text is drawn half transparent, as Ghostty draws it by default.
        let opacity = if cell.faint { 128 } else { 255 };
        self.decorate(surface, cell, origin, span, opacity);
        let paint = Paint {
            color: cell.fg,
            opacity,
        };

        let mut chars = cell.text.chars();
        let (Some(first), rest) = (chars.next(), chars.as_str()) else {
            return Ok(());
        };
        if first == ' ' && rest.is_empty() || first == IMAGE_PLACEHOLDER {
            return Ok(());
        }
        if rest.is_empty()
            && let Some(sprite) =
                sprite::draw(first, span, metrics.cell_height, metrics.line_thickness)
        {
            surface.sprite(origin.x, origin.y, first, &sprite, paint);
            return Ok(());
        }

        let style = Style {
            bold: cell.bold,
            italic: cell.italic,
        };
        let Some(glyphs) = self.typesetter.shape(&cell.text, style, span) else {
            self.missing.push(cell.text.clone());
            return Ok(());
        };
        for &placed in &glyphs {
            let x = signed(origin.x) + placed.x;
            let y = signed(origin.y) + placed.y;
            surface.glyph(&mut self.typesetter, placed, x, y, paint)?;
        }
        Ok(())
    }

    /// Draws the cell's underline, strikethrough and overline across `span` pixels.
    fn decorate(
        &self,
        surface: &mut impl Surface,
        cell: &Cell,
        origin: Origin,
        span: u32,
        opacity: u8,
    ) {
        let Metrics {
            cell_width,
            underline,
            strikethrough,
            line_thickness: thickness,
            ..
        } = self.metrics;
        let Origin { x, y } = origin;
        let line = |offset: i32| y.saturating_add_signed(offset);
        let color = Paint {
            color: cell.underline_color,
            opacity,
        };
        let fg = Paint {
            color: cell.fg,
            opacity,
        };
        match cell.underline {
            Underline::None => {}
            Underline::Single => fill(surface, x, line(underline), span, thickness, color),
            Underline::Double => {
                fill(surface, x, line(underline), span, thickness, color);
                fill(
                    surface,
                    x,
                    line(underline) + 2 * thickness,
                    span,
                    thickness,
                    color,
                );
            }
            Underline::Dotted => {
                // Square dots a thickness apart, which tile across cells of an even width.
                let step = usize::try_from(2 * thickness).unwrap_or(usize::MAX);
                for dot in (0..span).step_by(step) {
                    fill(
                        surface,
                        x + dot,
                        line(underline),
                        thickness,
                        thickness,
                        color,
                    );
                }
            }
            Underline::Dashed => {
                // One dash in the middle half of each cell.
                for start in (0..span).step_by(usize::try_from(cell_width).unwrap_or(1)) {
                    let dash = cell_width / 2;
                    fill(
                        surface,
                        x + start + dash / 2,
                        line(underline),
                        dash,
                        thickness,
                        color,
                    );
                }
            }
            Underline::Curly => surface.curly(x, line(underline), span, thickness, color),
        }
        if cell.strikethrough {
            fill(surface, x, line(strikethrough), span, thickness, fg);
        }
        if cell.overline {
            fill(surface, x, y, span, thickness, fg);
        }
    }
}

/// Fills a rectangle of whole pixels from `(x, y)`.
fn fill(surface: &mut impl Surface, x: u32, y: u32, width: u32, height: u32, paint: Paint) {
    let rect = PixelRect {
        x,
        y,
        width,
        height,
    };
    surface.fill(rect, paint);
}

/// Draws the images of `layer`.
fn draw_images(surface: &mut impl Surface, grid: &Grid, layer: Layer) {
    for placement in grid
        .placements
        .iter()
        .filter(|placement| placement.layer == layer)
    {
        surface.image(placement);
    }
}

/// A PNG's pixels, blended in 8-bit integers wherever that decides the result.
impl Surface for Pixmap {
    fn fill(&mut self, rect: PixelRect, paint: Paint) {
        let PixelRect {
            x,
            y,
            width,
            height,
        } = rect;
        let Some(rect) = Rect::from_xywh(float(x), float(y), float(width), float(height)) else {
            return;
        };
        let mut paint = paint.paint();
        paint.anti_alias = false;
        self.fill_rect(rect, &paint, Transform::identity(), None);
    }

    fn curly(&mut self, x: u32, y: u32, span: u32, thickness: u32, paint: Paint) {
        let Some(path) = wave(x, y, span, thickness) else {
            return;
        };
        let stroke = Stroke {
            width: float(thickness),
            line_cap: LineCap::Butt,
            ..Stroke::default()
        };
        let mut paint = paint.paint();
        paint.anti_alias = true;
        self.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    fn image(&mut self, placement: &Placement) {
        let image = &placement.image;
        if let Some(image) = PixmapRef::from_bytes(&image.rgba, image.width, image.height) {
            draw_image(self, placement, image);
        }
    }

    fn sprite(&mut self, x: u32, y: u32, _: char, sprite: &Sprite, paint: Paint) {
        let coverage = sprite.coverage();
        let bitmap = Bitmap {
            x: signed(x),
            y: signed(y),
            width: sprite.width,
            pixels: &coverage,
        };
        blend_mask(self, &bitmap, paint);
    }

    fn glyph(
        &mut self,
        typesetter: &mut Typesetter<'_>,
        placed: PlacedGlyph,
        x: i32,
        y: i32,
        paint: Paint,
    ) -> eyre::Result<()> {
        let Some(glyph) = typesetter.glyph(placed)? else {
            return Ok(());
        };
        let bitmap = |pixels| Bitmap {
            x: x + glyph.left,
            y: y - glyph.top,
            width: glyph.width,
            pixels,
        };
        match &glyph.pixels {
            Pixels::Mask(alpha) => blend_mask(self, &bitmap(alpha), paint),
            Pixels::Color(rgba) => blend_rgba(self, &bitmap(rgba), paint.opacity),
        }
        Ok(())
    }
}

/// A wave with one period per cell, centered on the underline at `y`, from `x` across `span`.
pub fn wave(x: u32, y: u32, span: u32, thickness: u32) -> Option<tiny_skia::Path> {
    let thickness = float(thickness);
    let amplitude = thickness;
    let center = float(y) + thickness / 2.0;
    let (start, end) = (float(x), float(x + span));
    // Quadratic curves through the wave's crests, half a period each.
    let half = (end - start) / if span > 0 { 2.0 } else { 1.0 };
    let mut path = PathBuilder::new();
    path.move_to(start, center);
    path.quad_to(
        start + half / 2.0,
        center - 2.0 * amplitude,
        start + half,
        center,
    );
    path.quad_to(start + 1.5 * half, center + 2.0 * amplitude, end, center);
    path.finish()
}

/// Draws the part of `image` a placement shows, scaled to its destination.
///
/// The whole image is sampled, so the rows of a placeholder placement, each its own placement,
/// blend across their seams as one image does.
fn draw_image(pixmap: &mut Pixmap, placement: &Placement, image: PixmapRef<'_>) {
    let source = placement.source;
    let (scale_x, scale_y) = (
        float(placement.width) / float(source.width),
        float(placement.height) / float(source.height),
    );
    let Some(destination) = Rect::from_xywh(
        float(placement.x),
        float(placement.y),
        float(placement.width),
        float(placement.height),
    ) else {
        return;
    };
    let transform = Transform::from_row(
        scale_x,
        0.0,
        0.0,
        scale_y,
        float(placement.x) - float(source.x) * scale_x,
        float(placement.y) - float(source.y) * scale_y,
    );
    let paint = tiny_skia::Paint {
        shader: Pattern::new(
            image,
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            1.0,
            transform,
        ),
        ..tiny_skia::Paint::default()
    };
    pixmap.fill_rect(destination, &paint, Transform::identity(), None);
}

/// Pixels with their top-left corner at `(x, y)`, `width` per row.
struct Bitmap<'a> {
    x: i32,
    y: i32,
    width: u32,
    pixels: &'a [u8],
}

/// Blends coverage in `color` at `opacity` over the pixmap.
fn blend_mask(pixmap: &mut Pixmap, mask: &Bitmap<'_>, paint: Paint) {
    let Paint {
        color: Rgb { r, g, b },
        opacity,
    } = paint;
    blend(pixmap, mask, 1, |coverage| {
        let &[alpha] = coverage else {
            return [0; 4];
        };
        [r, g, b, scale(alpha, opacity)]
    });
}

/// Blends unpremultiplied RGBA pixels at `opacity` over the pixmap.
fn blend_rgba(pixmap: &mut Pixmap, image: &Bitmap<'_>, opacity: u8) {
    blend(pixmap, image, 4, |pixel| {
        let &[r, g, b, a] = pixel else {
            return [0; 4];
        };
        [r, g, b, scale(a, opacity)]
    });
}

/// `value * factor / 255`, rounded.
fn scale(value: u8, factor: u8) -> u8 {
    u8::try_from((u32::from(value) * u32::from(factor) + 127) / 255).unwrap_or(u8::MAX)
}

/// Blends each pixel of `bitmap`, `channels` bytes that `color` turns into unpremultiplied RGBA,
/// over the pixmap with source-over in 8-bit integers, so the result never depends on float
/// rounding.
fn blend(
    pixmap: &mut Pixmap,
    bitmap: &Bitmap<'_>,
    channels: usize,
    color: impl Fn(&[u8]) -> [u8; 4],
) {
    let (Ok(width), Ok(height), Ok(bitmap_width)) = (
        i32::try_from(pixmap.width()),
        i32::try_from(pixmap.height()),
        usize::try_from(bitmap.width),
    ) else {
        return;
    };
    let pixels = pixmap.pixels_mut();
    let rows = bitmap.pixels.chunks_exact(bitmap_width.max(1) * channels);
    for (row, dy) in rows.zip(0..) {
        let y = bitmap.y + dy;
        if !(0..height).contains(&y) {
            continue;
        }
        for (source, dx) in row.chunks_exact(channels).zip(0..) {
            let x = bitmap.x + dx;
            let rgba = color(source);
            let [_, _, _, alpha] = rgba;
            if alpha == 0 || !(0..width).contains(&x) {
                continue;
            }
            let Some(destination) = usize::try_from(y * width + x)
                .ok()
                .and_then(|at| pixels.get_mut(at))
            else {
                continue;
            };
            *destination = over(rgba, *destination);
        }
    }
}

/// `source`, unpremultiplied, composited over the premultiplied `destination`.
fn over(source: [u8; 4], destination: PremultipliedColorU8) -> PremultipliedColorU8 {
    let [r, g, b, a] = source.map(u32::from);
    let keep = 255 - a;
    // Each result is a weighted average of 8-bit values, so it fits in a `u8`.
    let channel = |value: u32| u8::try_from((value + 127) / 255).unwrap_or(u8::MAX);
    let mix = |source: u32, destination: u8| source * a + u32::from(destination) * keep;
    let alpha = channel(a * 255 + u32::from(destination.alpha()) * keep);
    // Clamping each channel to the alpha keeps the color a valid premultiplied one.
    PremultipliedColorU8::from_rgba(
        channel(mix(r, destination.red())).min(alpha),
        channel(mix(g, destination.green())).min(alpha),
        channel(mix(b, destination.blue())).min(alpha),
        alpha,
    )
    .unwrap_or(destination)
}

/// A color drawn at an opacity out of 255.
#[derive(Debug, Clone, Copy)]
pub struct Paint {
    pub color: Rgb,
    pub opacity: u8,
}

impl Paint {
    fn paint(self) -> tiny_skia::Paint<'static> {
        let Rgb { r, g, b } = self.color;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(r, g, b, self.opacity);
        paint
    }
}

impl From<Rgb> for Paint {
    fn from(color: Rgb) -> Self {
        Self {
            color,
            opacity: 255,
        }
    }
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}
