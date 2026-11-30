//! Draws the terminal screen: cell backgrounds, images, text, line art and text decorations.

use std::collections::HashMap;

use color_eyre::eyre;

use tiny_skia::{
    Color, FilterQuality, LineCap, PathBuilder, Pattern, Pixmap, PremultipliedColorU8, Rect,
    SpreadMode, Stroke, Transform,
};

use crate::font::{Fonts, Metrics, Pixels, Style, Typesetter, float};
use crate::grid::{Cell, Grid, Image, Layer, Placement, Rgb, Underline};
use crate::sprite;

/// The kitty graphics placeholder, whose cells show an image the render state already placed.
const IMAGE_PLACEHOLDER: char = '\u{10EEEE}';

/// The screen's pixels, or `None` when no part of it is visible, and the grapheme clusters no font
/// had glyphs for.
pub struct Screen {
    pub pixmap: Option<Pixmap>,
    pub missing: Vec<String>,
}

/// Draws the top-left `width` by `height` pixels of `grid`.
///
/// Cells without a background of their own stay transparent, so the window shows through them.
///
/// # Errors
///
/// Returns an error when a glyph is too large to draw.
pub fn draw(
    grid: &Grid,
    fonts: &Fonts,
    metrics: Metrics,
    width: u32,
    height: u32,
) -> eyre::Result<Screen> {
    let Some(mut pixmap) = Pixmap::new(width, height) else {
        return Ok(Screen {
            pixmap: None,
            missing: Vec::new(),
        });
    };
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
    draw_images(&mut pixmap, grid, Layer::BelowBackground);
    for (cell, origin) in cells() {
        if let Some(bg) = cell.bg {
            fill(
                &mut pixmap,
                origin.x,
                origin.y,
                metrics.cell_width,
                metrics.cell_height,
                bg,
            );
        }
    }
    draw_images(&mut pixmap, grid, Layer::BelowText);
    let mut text = Text {
        typesetter: Typesetter::new(fonts, metrics),
        metrics,
        missing: Vec::new(),
    };
    for (cell, origin) in cells().filter(|(cell, _)| !cell.spacer) {
        text.draw(&mut pixmap, cell, origin)?;
    }
    draw_images(&mut pixmap, grid, Layer::AboveText);

    let mut missing = text.missing;
    missing.sort_unstable();
    missing.dedup();
    Ok(Screen {
        pixmap: Some(pixmap),
        missing,
    })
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
    fn draw(&mut self, pixmap: &mut Pixmap, cell: &Cell, origin: Origin) -> eyre::Result<()> {
        let metrics = self.metrics;
        let span = if cell.wide { 2 } else { 1 } * metrics.cell_width;
        // Faint text is drawn half transparent, as Ghostty draws it by default.
        let opacity = if cell.faint { 128 } else { 255 };
        self.decorate(pixmap, cell, origin, span, opacity);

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
            blend_mask(
                pixmap,
                &Bitmap {
                    x: signed(origin.x),
                    y: signed(origin.y),
                    width: sprite.width,
                    pixels: &sprite.alpha,
                },
                cell.fg,
                opacity,
            );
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
            let Some(glyph) = self.typesetter.glyph(placed)? else {
                continue;
            };
            let bitmap = |pixels| Bitmap {
                x: signed(origin.x) + placed.x + glyph.left,
                y: signed(origin.y) + placed.y - glyph.top,
                width: glyph.width,
                pixels,
            };
            match &glyph.pixels {
                Pixels::Mask(alpha) => blend_mask(pixmap, &bitmap(alpha), cell.fg, opacity),
                Pixels::Color(rgba) => blend_rgba(pixmap, &bitmap(rgba), opacity),
            }
        }
        Ok(())
    }

    /// Draws the cell's underline, strikethrough and overline across `span` pixels.
    fn decorate(&self, pixmap: &mut Pixmap, cell: &Cell, origin: Origin, span: u32, opacity: u8) {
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
            Underline::Single => fill(pixmap, x, line(underline), span, thickness, color),
            Underline::Double => {
                fill(pixmap, x, line(underline), span, thickness, color);
                fill(
                    pixmap,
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
                        pixmap,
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
                        pixmap,
                        x + start + dash / 2,
                        line(underline),
                        dash,
                        thickness,
                        color,
                    );
                }
            }
            Underline::Curly => curly(pixmap, x, line(underline), span, thickness, color),
        }
        if cell.strikethrough {
            fill(pixmap, x, line(strikethrough), span, thickness, fg);
        }
        if cell.overline {
            fill(pixmap, x, y, span, thickness, fg);
        }
    }
}

/// Draws a wave with one period per cell, centered on the underline.
fn curly(pixmap: &mut Pixmap, x: u32, y: u32, span: u32, thickness: u32, color: Paint) {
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
    let Some(path) = path.finish() else {
        return;
    };
    let stroke = Stroke {
        width: thickness,
        line_cap: LineCap::Butt,
        ..Stroke::default()
    };
    let mut paint = color.paint();
    paint.anti_alias = true;
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// Draws the images of `layer`, each scaled to its destination.
fn draw_images(pixmap: &mut Pixmap, grid: &Grid, layer: Layer) {
    // An image placed through placeholders comes as one placement per row.
    let mut images: HashMap<u32, Option<Pixmap>> = HashMap::new();
    for placement in grid
        .placements
        .iter()
        .filter(|placement| placement.layer == layer)
    {
        let image = images
            .entry(placement.image_id)
            .or_insert_with(|| premultiply(&placement.image));
        if let Some(image) = image {
            draw_image(pixmap, placement, image);
        }
    }
}

fn premultiply(image: &Image) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(image.width, image.height)?;
    for (pixel, rgba) in pixmap
        .pixels_mut()
        .iter_mut()
        .zip(image.rgba.as_chunks::<4>().0)
    {
        let &[r, g, b, a] = rgba;
        *pixel = Color::from_rgba8(r, g, b, a).premultiply().to_color_u8();
    }
    Some(pixmap)
}

/// Draws the part of `image` a placement shows, scaled to its destination.
///
/// The whole image is sampled, so the rows of a placeholder placement, each its own placement,
/// blend across their seams as one image does.
fn draw_image(pixmap: &mut Pixmap, placement: &Placement, image: &Pixmap) {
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
            image.as_ref(),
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
fn blend_mask(pixmap: &mut Pixmap, mask: &Bitmap<'_>, color: Rgb, opacity: u8) {
    blend(pixmap, mask, 1, |coverage| {
        let &[alpha] = coverage else {
            return [0; 4];
        };
        [color.r, color.g, color.b, scale(alpha, opacity)]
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

/// A color drawn at an opacity.
#[derive(Debug, Clone, Copy)]
struct Paint {
    color: Rgb,
    opacity: u8,
}

impl Paint {
    fn paint(self) -> tiny_skia::Paint<'static> {
        let Rgb { r, g, b } = self.color;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(r, g, b, self.opacity);
        paint
    }
}

/// Fills a rectangle of whole pixels.
fn fill(pixmap: &mut Pixmap, x: u32, y: u32, width: u32, height: u32, color: impl Into<Paint>) {
    let Some(rect) = Rect::from_xywh(float(x), float(y), float(width), float(height)) else {
        return;
    };
    let mut paint = color.into().paint();
    paint.anti_alias = false;
    pixmap.fill_rect(rect, &paint, Transform::identity(), None);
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
