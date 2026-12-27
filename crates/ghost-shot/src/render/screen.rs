//! Draws the terminal screen: cell backgrounds, images, text, line art and text decorations.
//!
//! One walk over the grid decides what is drawn where and in which order; a [`Surface`] draws it,
//! as a PNG's pixels or an SVG's elements.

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

/// Where the screen lies in the window, in pixels from the window's top-left corner.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// The screen's top-left corner.
    pub left: u32,
    pub top: u32,
    /// The part of the screen that shows, which cropping and the border make smaller.
    pub shown: PixelRect,
    /// Where drawing ends: with the window, or, where the screen is cropped, before the padding.
    pub right: u32,
    pub bottom: u32,
}

/// What the screen is drawn on, in pixels from the window's top-left corner.
pub trait Surface {
    /// Fills a cell's background.
    fn background(&mut self, rect: PixelRect, color: Rgb);
    /// Fills a part of a line across a cell.
    fn line(&mut self, rect: PixelRect, paint: Paint);
    /// Strokes a wave across `span` pixels, `thickness` thick, from `(x, y)`.
    fn curly(&mut self, x: u32, y: u32, span: u32, thickness: u32, paint: Paint);
    /// Draws the part of an image a placement shows, scaled to its destination with the top-left
    /// corner `(x, y)`, of which only `shown` is drawn.
    fn image(&mut self, x: i32, y: i32, shown: PixelRect, placement: &Placement);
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
    /// Ends a layer: what comes after it is drawn over it, while the shapes within one do not lie
    /// over each other.
    fn finish_layer(&mut self) {}
}

/// A rectangle of whole pixels.
#[derive(Debug, Clone, Copy)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Draws what `view` shows of `grid` on `surface` and returns the grapheme clusters no font had
/// glyphs for.
///
/// Cells without a background of their own stay transparent, so the window shows through them.
///
/// # Errors
///
/// Returns an error when a glyph is too large to draw.
pub fn draw(
    surface: &mut impl Surface,
    grid: &Grid,
    view: View,
    fonts: &Fonts,
    metrics: Metrics,
) -> eyre::Result<Vec<String>> {
    let View {
        left, top, shown, ..
    } = view;
    // The cells of each row that show, a wide character with either of its cells.
    let rows = || {
        grid.rows.iter().zip(0..).map(move |(row, y)| {
            row.iter().zip(0..).filter_map(move |(cell, x)| {
                let origin = Origin {
                    x: left + x * metrics.cell_width,
                    y: top + y * metrics.cell_height,
                };
                let shows = origin.x < shown.x + shown.width
                    && origin.x + span(cell, metrics) > shown.x
                    && origin.y < shown.y + shown.height
                    && origin.y + metrics.cell_height > shown.y;
                shows.then_some((cell, origin))
            })
        })
    };

    // Images below backgrounds, backgrounds, images below text, decorations, line art, letters,
    // images above text
    draw_images(surface, grid, view, Layer::BelowBackground);
    for (cell, origin) in rows().flatten() {
        if let Some(bg) = cell.bg {
            let rect = PixelRect {
                x: origin.x,
                y: origin.y,
                width: metrics.cell_width,
                height: metrics.cell_height,
            };
            surface.background(rect, bg);
        }
    }
    surface.finish_layer();
    draw_images(surface, grid, view, Layer::BelowText);
    for row in rows() {
        for (cell, origin) in row.filter(|(cell, _)| !cell.spacer) {
            decorate(surface, metrics, cell, origin);
        }
        // An underline can reach into the row below.
        surface.finish_layer();
    }
    let mut letters = Vec::new();
    for (cell, origin) in rows().flatten() {
        let blank = matches!(cell.text.as_str(), "" | " ");
        if cell.spacer || blank || cell.text.starts_with(IMAGE_PLACEHOLDER) {
            continue;
        }
        if !draw_sprite(surface, metrics, cell, origin) {
            letters.push((cell, origin));
        }
    }
    surface.finish_layer();
    let mut typesetter = Typesetter::new(fonts, metrics);
    let mut missing = Vec::new();
    for (cell, origin) in letters {
        if !draw_letter(surface, &mut typesetter, metrics, cell, origin)? {
            missing.push(cell.text.clone());
        }
    }
    draw_images(surface, grid, view, Layer::AboveText);

    missing.sort_unstable();
    missing.dedup();
    Ok(missing)
}

/// A cell's top-left corner.
#[derive(Debug, Clone, Copy)]
struct Origin {
    x: u32,
    y: u32,
}

/// The width of the one or two cells that a cell's text takes.
fn span(cell: &Cell, metrics: Metrics) -> u32 {
    let cells = if cell.wide { 2 } else { 1 };
    cells * metrics.cell_width
}

/// A color at the opacity of the cell's text: half for faint text, as Ghostty draws it by default.
fn paint(cell: &Cell, color: Rgb) -> Paint {
    let opacity = if cell.faint { 128 } else { 255 };
    Paint { color, opacity }
}

/// Draws the cell's text if it is a line-art character, and returns whether it was.
fn draw_sprite(surface: &mut impl Surface, metrics: Metrics, cell: &Cell, origin: Origin) -> bool {
    let mut chars = cell.text.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return false;
    };
    let span = span(cell, metrics);
    let Some(sprite) = sprite::draw(ch, span, metrics.cell_height, metrics.line_thickness) else {
        return false;
    };
    surface.sprite(origin.x, origin.y, ch, &sprite, paint(cell, cell.fg));
    true
}

/// Draws the cell's text, and returns whether a font has glyphs for it.
fn draw_letter(
    surface: &mut impl Surface,
    typesetter: &mut Typesetter<'_>,
    metrics: Metrics,
    cell: &Cell,
    origin: Origin,
) -> eyre::Result<bool> {
    let style = Style {
        bold: cell.bold,
        italic: cell.italic,
    };
    let Some(glyphs) = typesetter.shape(&cell.text, style, span(cell, metrics)) else {
        return Ok(false);
    };
    for &placed in &glyphs {
        let x = signed(origin.x) + placed.x;
        let y = signed(origin.y) + placed.y;
        surface.glyph(typesetter, placed, x, y, paint(cell, cell.fg))?;
    }
    Ok(true)
}

/// Draws the cell's underline, strikethrough and overline.
fn decorate(surface: &mut impl Surface, metrics: Metrics, cell: &Cell, origin: Origin) {
    let Metrics {
        cell_width,
        underline,
        strikethrough,
        line_thickness: thickness,
        ..
    } = metrics;
    let span = span(cell, metrics);
    let Origin { x, y } = origin;
    let line = |offset: i32| y.saturating_add_signed(offset);
    let color = paint(cell, cell.underline_color);
    let fg = paint(cell, cell.fg);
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
                    thickness.min(span - dot),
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

/// Fills a part of a line from `(x, y)`.
fn fill(surface: &mut impl Surface, x: u32, y: u32, width: u32, height: u32, paint: Paint) {
    let rect = PixelRect {
        x,
        y,
        width,
        height,
    };
    surface.line(rect, paint);
}

/// Draws the images of `layer`, as far as they lie on the part of the screen that shows.
fn draw_images(surface: &mut impl Surface, grid: &Grid, view: View, layer: Layer) {
    let screen = view.shown;
    // Where the part of `length` pixels from `start` that shows starts, and its length.
    let shown = |start: i32, length: u32, shown_start: u32, shown_length: u32| {
        let first = start.max(signed(shown_start));
        let end = start.saturating_add_unsigned(length);
        let end = end.min(signed(shown_start + shown_length));
        let shown = u32::try_from(end - first)
            .ok()
            .filter(|&length| length > 0)?;
        Some((u32::try_from(first).ok()?, shown))
    };
    for placement in &grid.placements {
        let x = placement.x.saturating_add(signed(view.left));
        let y = placement.y.saturating_add(signed(view.top));
        if placement.layer == layer
            && let Some((left, width)) = shown(x, placement.width, screen.x, screen.width)
            && let Some((top, height)) = shown(y, placement.height, screen.y, screen.height)
        {
            let shown = PixelRect {
                x: left,
                y: top,
                width,
                height,
            };
            surface.image(x, y, shown, placement);
        }
    }
}

/// A PNG's pixels, blended in 8-bit integers wherever that decides the result.
impl Surface for Pixmap {
    fn background(&mut self, rect: PixelRect, color: Rgb) {
        self.line(rect, color.into());
    }

    fn line(&mut self, rect: PixelRect, paint: Paint) {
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

    fn image(&mut self, x: i32, y: i32, shown: PixelRect, placement: &Placement) {
        let image = &placement.image;
        if let Some(image) = PixmapRef::from_bytes(&image.rgba, image.width, image.height) {
            draw_image(self, x, y, shown, placement, image);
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

/// Draws the part of `image` a placement shows, scaled to its destination at `(x, y)` and cut to
/// `shown`.
///
/// The whole image is sampled, so the rows of a placeholder placement, each its own placement,
/// blend across their seams as one image does.
fn draw_image(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    shown: PixelRect,
    placement: &Placement,
    image: PixmapRef<'_>,
) {
    let source = placement.source;
    let (scale_x, scale_y) = (
        float(placement.width) / float(source.width),
        float(placement.height) / float(source.height),
    );
    let Some(destination) = Rect::from_xywh(
        float(shown.x),
        float(shown.y),
        float(shown.width),
        float(shown.height),
    ) else {
        return;
    };
    let transform = Transform::from_row(
        scale_x,
        0.0,
        0.0,
        scale_y,
        float(x) - float(source.x) * scale_x,
        float(y) - float(source.y) * scale_y,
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
pub fn scale(value: u8, factor: u8) -> u8 {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
