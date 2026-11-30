//! Draws a [`Grid`] into a PNG with pinned font files: tiny-skia for the window, the cells and the
//! images, swash for the glyphs.

use std::collections::HashMap;
use std::path::Path;

use libghostty_vt::color::Rgb;
use libghostty_vt::render::ImageLayer;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use swash::{FontRef, GlyphId};
use tiny_skia::{
    Color, FillRule, FilterQuality, Mask, Paint, PathBuilder, Pixmap, PixmapPaint,
    PremultipliedColorU8, Rect, Transform,
};

use crate::grid::{Cell, Grid, Placement};

/// The four faces of one monospace family, regular, bold, italic and bold italic.
pub struct Fonts {
    faces: [Vec<u8>; 4],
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

impl Fonts {
    /// Loads `JetBrainsMonoNL-{Regular,Bold,Italic,BoldItalic}.ttf` from `dir`.
    pub fn load(dir: &Path, size: f32) -> std::io::Result<Self> {
        let face = |style: &str| std::fs::read(dir.join(format!("JetBrainsMonoNL-{style}.ttf")));
        Ok(Self {
            faces: [
                face("Regular")?,
                face("Bold")?,
                face("Italic")?,
                face("BoldItalic")?,
            ],
            size,
        })
    }

    fn face(&self, index: usize) -> FontRef<'_> {
        FontRef::from_index(&self.faces[index], 0).expect("a font file with one face")
    }

    /// The cell size and line positions, from the regular face's metrics and its `M`'s advance.
    pub fn metrics(&self) -> Metrics {
        let font = self.face(0);
        let metrics = font.metrics(&[]).scale(self.size);
        let advance = font
            .glyph_metrics(&[])
            .scale(self.size)
            .advance_width(font.charmap().map('M'));
        let baseline = metrics.ascent.round() as i32;
        Metrics {
            cell_width: advance.round() as u32,
            cell_height: (metrics.ascent + metrics.descent + metrics.leading).round() as u32,
            baseline,
            underline: baseline - metrics.underline_offset.round() as i32,
            strikeout: baseline - metrics.strikeout_offset.round() as i32,
            stroke: metrics.stroke_size.round().max(1.0) as u32,
        }
    }
}

/// A rasterized glyph: its coverage and where it sits relative to the pen on the baseline.
struct Glyph {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

/// Renders `grid` in a window and returns the PNG, and the characters no face had a glyph for.
pub fn render(grid: &Grid, fonts: &Fonts) -> (Vec<u8>, Vec<char>) {
    let metrics = fonts.metrics();
    let cols = grid.rows.first().map_or(0, Vec::len) as u32;
    let rows = grid.rows.len() as u32;
    let content_x = PADDING;
    let content_y = TITLE_BAR + PADDING / 2;
    let width = cols * metrics.cell_width + 2 * PADDING;
    let height = content_y + rows * metrics.cell_height + PADDING;
    let mut pixmap = Pixmap::new(width, height).expect("a non-empty screen");

    // The window: a rounded rectangle with every pixel outside it fully transparent
    let window = rounded_rect(width as f32, height as f32, RADIUS);
    pixmap.fill_path(
        &window,
        &paint(grid.background),
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    for (index, color) in [
        (0, (0xff, 0x5f, 0x57)),
        (1, (0xfe, 0xbc, 0x2e)),
        (2, (0x28, 0xc8, 0x40)),
    ] {
        let center = (
            PADDING as f32 + 12.0 + index as f32 * 40.0,
            TITLE_BAR as f32 / 2.0 + 8.0,
        );
        let circle = PathBuilder::from_circle(center.0, center.1, 12.0).expect("a circle");
        let rgb = Rgb {
            r: color.0,
            g: color.1,
            b: color.2,
        };
        pixmap.fill_path(
            &circle,
            &paint(rgb),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let mut clip = Mask::new(width, height).expect("a non-empty screen");
    let content = Rect::from_xywh(
        content_x as f32,
        content_y as f32,
        (cols * metrics.cell_width) as f32,
        (rows * metrics.cell_height) as f32,
    )
    .expect("a non-empty screen");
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
    for (row, cells) in grid.rows.iter().enumerate() {
        for (col, cell) in cells.iter().enumerate() {
            let (x, y) = origin(col as u32, row as u32);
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
    let mut context = ScaleContext::new();
    let mut cache: HashMap<(usize, GlyphId), Option<Glyph>> = HashMap::new();
    let mut missing = Vec::new();
    for (row, cells) in grid.rows.iter().enumerate() {
        for (col, cell) in cells.iter().enumerate() {
            let (x, y) = origin(col as u32, row as u32);
            draw_text(
                &mut pixmap,
                cell,
                fonts,
                &metrics,
                (x, y),
                &mut context,
                &mut cache,
                &mut missing,
            );
        }
    }
    draw_images(&mut pixmap, true);

    missing.sort_unstable();
    missing.dedup();
    (
        pixmap.encode_png().expect("PNG encoding of a valid pixmap"),
        missing,
    )
}

/// Draws a cell's glyphs and its underline and strikethrough.
#[expect(clippy::too_many_arguments, reason = "a spike's drawing loop")]
fn draw_text(
    pixmap: &mut Pixmap,
    cell: &Cell,
    fonts: &Fonts,
    metrics: &Metrics,
    (x, y): (u32, u32),
    context: &mut ScaleContext,
    cache: &mut HashMap<(usize, GlyphId), Option<Glyph>>,
    missing: &mut Vec<char>,
) {
    let span = if cell.wide { 2 } else { 1 } * metrics.cell_width;
    if cell.underline {
        fill(
            pixmap,
            x,
            (y as i32 + metrics.underline) as u32,
            span,
            metrics.stroke,
            cell.fg,
        );
    }
    if cell.strikethrough {
        fill(
            pixmap,
            x,
            (y as i32 + metrics.strikeout) as u32,
            span,
            metrics.stroke,
            cell.fg,
        );
    }
    let face = usize::from(cell.bold) + 2 * usize::from(cell.italic);
    // A kitty image placeholder cell shows the image, which the render state placed already.
    if cell.text.starts_with('\u{10EEEE}') {
        return;
    }
    // A base character and its combining marks share the cell's origin.
    for ch in cell.text.chars().filter(|&ch| ch != ' ') {
        let (face, id) = match fonts.face(face).charmap().map(ch) {
            0 => (0, fonts.face(0).charmap().map(ch)),
            id => (face, id),
        };
        if id == 0 {
            missing.push(ch);
            continue;
        }
        let glyph = cache.entry((face, id)).or_insert_with(|| {
            let mut scaler = context
                .builder(fonts.face(face))
                .size(fonts.size)
                .hint(false)
                .build();
            Render::new(&[Source::Outline])
                .format(Format::Alpha)
                .render(&mut scaler, id)
                .map(|image| Glyph {
                    left: image.placement.left,
                    top: image.placement.top,
                    width: image.placement.width,
                    height: image.placement.height,
                    alpha: image.data,
                })
        });
        if let Some(glyph) = glyph {
            blend_coverage(
                pixmap,
                glyph,
                x as i32 + glyph.left,
                y as i32 + metrics.baseline - glyph.top,
                cell.fg,
            );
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
    for row in 0..sh {
        for col in 0..sw {
            let at = (((sy + row) * placement.image_width + sx + col) * 4) as usize;
            let Some(&[r, g, b, a]) = placement.rgba.get(at..at + 4) else {
                continue;
            };
            let premultiplied = Color::from_rgba8(r, g, b, a).premultiply().to_color_u8();
            source.pixels_mut()[(row * sw + col) as usize] = premultiplied;
        }
    }
    let transform = Transform::from_row(
        placement.width as f32 / sw as f32,
        0.0,
        0.0,
        placement.height as f32 / sh as f32,
        (content_x as i32 + placement.x) as f32,
        (content_y as i32 + placement.y) as f32,
    );
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    pixmap.draw_pixmap(0, 0, source.as_ref(), &paint, transform, Some(clip));
}

/// Blends a glyph's coverage in `color` over the pixmap with its top-left corner at `(x, y)`.
fn blend_coverage(pixmap: &mut Pixmap, glyph: &Glyph, x: i32, y: i32, color: Rgb) {
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    let pixels = pixmap.pixels_mut();
    for row in 0..glyph.height as i32 {
        for col in 0..glyph.width as i32 {
            let (px, py) = (x + col, y + row);
            if px < 0 || py < 0 || px >= width || py >= height {
                continue;
            }
            let a = u32::from(glyph.alpha[(row * glyph.width as i32 + col) as usize]);
            if a == 0 {
                continue;
            }
            let dst = pixels[(py * width + px) as usize];
            // Source-over in premultiplied 8-bit integers, so the result never depends on float
            // rounding.
            let over =
                |s: u8, d: u8| ((u32::from(s) * a + u32::from(d) * (255 - a) + 127) / 255) as u8;
            let alpha = (a + u32::from(dst.alpha()) * (255 - a) / 255) as u8;
            let blended = PremultipliedColorU8::from_rgba(
                over(color.r, dst.red()).min(alpha),
                over(color.g, dst.green()).min(alpha),
                over(color.b, dst.blue()).min(alpha),
                alpha,
            );
            pixels[(py * width + px) as usize] = blended.expect("channels clamped to alpha");
        }
    }
}

fn fill(pixmap: &mut Pixmap, x: u32, y: u32, width: u32, height: u32, color: Rgb) {
    if let Some(rect) = Rect::from_xywh(x as f32, y as f32, width as f32, height as f32) {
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
fn rounded_rect(width: f32, height: f32, radius: f32) -> tiny_skia::Path {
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
    path.finish().expect("a closed path")
}
