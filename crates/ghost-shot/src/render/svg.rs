//! Writes the layout as SVG: the same shapes the PNG draws, as vectors.
//!
//! Each glyph outline, line-art character and kitty image is defined once and referred to by every
//! cell that shows it. Glyphs the PNG draws from a bitmap in the font, such as color emoji, are
//! embedded as those pixels.

use std::collections::HashMap;
use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use color_eyre::eyre::{self, OptionExt as _};
use indoc::formatdoc;
use swash::zeno::Command;
use tiny_skia::{ColorU8, PathBuilder, PathSegment, Pixmap, PixmapRef};

use super::screen::{self, Paint, PixelRect, Surface, wave};
use super::{Layout, Rect, Rendered, controls, shadow};
use crate::font::{Fonts, GlyphKey, Metrics, Pixels, PlacedGlyph, Typesetter, float};
use crate::grid::{Grid, Image, Placement, Rgb};
use crate::sprite::{Shape, Sprite};

/// Draws the layout's image as SVG.
pub fn render(
    grid: &Grid,
    fonts: &Fonts,
    metrics: Metrics,
    layout: &Layout,
) -> eyre::Result<Rendered> {
    let Layout {
        width,
        height,
        window,
        ..
    } = *layout;
    let mut svg = Svg::default();

    let outline = path_data(&layout.outline()?);
    write!(
        svg.defs,
        r#"<clipPath id="window"><path d="{outline}"/></clipPath>"#
    );
    svg.draw_shadow(layout, &outline);

    write!(svg.body, r#"<g clip-path="url(#window)">"#);
    let window_color = if layout.border > 0 {
        layout.border_color
    } else {
        grid.background
    };
    write!(svg.body, "{}", rect(window, window_color));
    let inside = layout.inside(window)?.map(|inside| path_data(&inside));
    if let Some(inside) = &inside {
        write!(
            svg.body,
            r#"<path d="{inside}" fill="{}"/>"#,
            hex(grid.background)
        );
        write!(
            svg.defs,
            r#"<clipPath id="inside"><path d="{inside}"/></clipPath>"#
        );
    }
    for control in layout.controls.into_iter().flat_map(controls) {
        write!(
            svg.body,
            r#"<circle cx="{}" cy="{}" r="{}" fill="{}"/>"#,
            num(float(window.x) + control.x),
            num(float(window.y) + control.y),
            num(control.radius),
            hex(control.color),
        );
    }

    let mut missing = Vec::new();
    if layout.screen_shows() {
        // A nested viewport crops the screen to the window less its padding, as the PNG does.
        if inside.is_some() {
            write!(svg.body, r#"<g clip-path="url(#inside)">"#);
        }
        write!(
            svg.body,
            r#"<svg x="{}" y="{}" width="{}" height="{}" overflow="hidden">"#,
            window.x + layout.padding.left,
            window.y + layout.padding.top,
            layout.screen_width,
            layout.screen_height,
        );
        missing = screen::draw(&mut svg, grid, fonts, metrics)?;
        write!(svg.body, "</svg>");
        if inside.is_some() {
            write!(svg.body, "</g>");
        }
    }
    write!(svg.body, "</g>");

    let Svg { defs, body, .. } = svg;
    // `xlink:href` rather than SVG 2's `href`, which older viewers such as Inkscape 1.1 ignore.
    let document = formatdoc! {r#"
        <svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}" viewBox="0 0 {width} {height}">
        <defs>{defs}</defs>
        {body}
        </svg>
    "#};
    Ok(Rendered {
        bytes: document.into_bytes(),
        missing,
        shadow_clipping: layout.shadow_clipping,
    })
}

/// The SVG's definitions and drawing, written as the screen is drawn.
///
/// Definitions are numbered in the order they are first used, so the same screen always gives the
/// same document.
#[derive(Default)]
struct Svg {
    defs: String,
    body: String,
    /// How each glyph drawn so far is drawn.
    glyphs: HashMap<GlyphKey, GlyphDef>,
    /// The number of each grayscale bitmap glyph defined so far, in each color it was drawn in.
    tinted: HashMap<Tint, usize>,
    /// The number of each line-art character defined so far.
    sprites: HashMap<SpriteKey, usize>,
    /// The number of each kitty image defined so far, by the image the grid shares between its
    /// placements.
    images: HashMap<*const Image, usize>,
}

/// How a glyph is drawn: the definition of its outline or color pixels, as the PNG draws them.
#[derive(Debug, Clone, Copy)]
enum GlyphDef {
    Outline(usize),
    Color(usize),
    /// A grayscale bitmap from the font, defined once per color the text has.
    Bitmap,
    /// A glyph that shows nothing.
    Nothing,
}

/// A grayscale bitmap glyph in a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Tint {
    glyph: GlyphKey,
    color: Rgb,
}

/// A line-art character in a cell of a width, one or two columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct SpriteKey {
    ch: char,
    width: u32,
}

impl Surface for Svg {
    fn fill(&mut self, rect: PixelRect, paint: Paint) {
        let PixelRect {
            x,
            y,
            width,
            height,
        } = rect;
        write!(
            self.body,
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{}"{}/>"#,
            hex(paint.color),
            opacity("opacity", paint.opacity),
        );
    }

    fn curly(&mut self, x: u32, y: u32, span: u32, thickness: u32, paint: Paint) {
        let Some(path) = wave(x, y, span, thickness) else {
            return;
        };
        write!(
            self.body,
            r#"<path d="{}" fill="none" stroke="{}" stroke-width="{thickness}"{}/>"#,
            path_data(&path),
            hex(paint.color),
            opacity("opacity", paint.opacity),
        );
    }

    fn image(&mut self, placement: &Placement) {
        let image = &placement.image;
        let next = self.images.len();
        let number = *self
            .images
            .entry(std::ptr::from_ref(&**image))
            .or_insert(next);
        if number == next {
            let Some(png) = PixmapRef::from_bytes(&image.rgba, image.width, image.height)
                .and_then(|pixmap| pixmap.encode_png().ok())
            else {
                return;
            };
            write!(
                self.defs,
                r#"<image id="i{number}" width="{}" height="{}" preserveAspectRatio="none" xlink:href=""#,
                image.width, image.height,
            );
            push_data_uri(&mut self.defs, &png);
            write!(self.defs, r#""/>"#);
        }
        // The viewport shows the placement's source rectangle of the image, scaled to fill it.
        let source = placement.source;
        write!(
            self.body,
            r##"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{} {} {} {}" preserveAspectRatio="none"><use xlink:href="#i{number}"/></svg>"##,
            placement.x,
            placement.y,
            placement.width,
            placement.height,
            source.x,
            source.y,
            source.width,
            source.height,
        );
    }

    fn sprite(&mut self, x: u32, y: u32, ch: char, sprite: &Sprite, paint: Paint) {
        let key = SpriteKey {
            ch,
            width: sprite.width,
        };
        let next = self.sprites.len();
        let number = *self.sprites.entry(key).or_insert(next);
        if number == next {
            // A symbol clips what it draws to its viewport, the cell, as the PNG's sprite does.
            write!(
                self.defs,
                r#"<symbol id="s{number}" viewBox="0 0 {} {}">"#,
                sprite.width, sprite.height
            );
            for shape in &sprite.shapes {
                match shape {
                    &Shape::Rect {
                        x0,
                        y0,
                        x1,
                        y1,
                        coverage,
                    } => write!(
                        self.defs,
                        r#"<rect x="{x0}" y="{y0}" width="{}" height="{}"{}/>"#,
                        x1 - x0,
                        y1 - y0,
                        opacity("opacity", coverage),
                    ),
                    Shape::Path(path) => {
                        write!(self.defs, r#"<path d="{}"/>"#, path_data(path));
                    }
                }
            }
            write!(self.defs, "</symbol>");
        }
        write!(
            self.body,
            r##"<use xlink:href="#s{number}" x="{x}" y="{y}" width="{}" height="{}" fill="{}"{}/>"##,
            sprite.width,
            sprite.height,
            hex(paint.color),
            opacity("opacity", paint.opacity),
        );
    }

    fn glyph(
        &mut self,
        typesetter: &mut Typesetter<'_>,
        placed: PlacedGlyph,
        x: i32,
        y: i32,
        paint: Paint,
    ) -> eyre::Result<()> {
        let key = placed.key();
        let def = if let Some(&def) = self.glyphs.get(&key) {
            def
        } else {
            let def = self.define_glyph(typesetter, placed)?;
            self.glyphs.insert(key, def);
            def
        };
        let id = match def {
            GlyphDef::Nothing => return Ok(()),
            GlyphDef::Outline(number) => format!("g{number}"),
            GlyphDef::Color(number) => format!("c{number}"),
            GlyphDef::Bitmap => {
                let tint = Tint {
                    glyph: key,
                    color: paint.color,
                };
                let next = self.tinted.len();
                let number = *self.tinted.entry(tint).or_insert(next);
                if number == next {
                    let Some(glyph) = typesetter.glyph(placed)? else {
                        return Ok(());
                    };
                    let Pixels::Mask(alpha) = &glyph.pixels else {
                        return Ok(());
                    };
                    let Rgb { r, g, b } = paint.color;
                    let rgba: Vec<u8> = alpha.iter().flat_map(|&a| [r, g, b, a]).collect();
                    let image = Bitmap {
                        id: format!("b{number}"),
                        left: glyph.left,
                        top: glyph.top,
                        width: glyph.width,
                        rgba: &rgba,
                    };
                    image.define(&mut self.defs)?;
                }
                format!("b{number}")
            }
        };
        // A `fill` colors an outline and leaves an image as it is.
        write!(
            self.body,
            r##"<use xlink:href="#{id}" x="{x}" y="{y}" fill="{}"{}/>"##,
            hex(paint.color),
            opacity("opacity", paint.opacity),
        );
        Ok(())
    }
}

impl Svg {
    /// Draws the window's shadow behind its outline.
    fn draw_shadow(&mut self, layout: &Layout, outline: &str) {
        let Some(shadow) = &layout.shadow else {
            return;
        };
        let color = Rgb {
            r: shadow.color.r,
            g: shadow.color.g,
            b: shadow.color.b,
        };
        let shape = format!(
            r#"<path d="{outline}" transform="translate({} {})" fill="{}"{}/>"#,
            shadow.x,
            shadow.y,
            hex(color),
            opacity("fill-opacity", shadow.color.a),
        );
        // A blur too small for the PNG's to change anything leaves the shadow's edge hard there.
        if shadow::blurs(shadow.sigma) {
            // The region reaches as far past the image as the blur does, so the part of the shape
            // beyond the image's edge still blurs into it.
            let reach = shadow.svg_reach();
            write!(
                self.defs,
                r#"<filter id="shadow" filterUnits="userSpaceOnUse" x="{start}" y="{start}" width="{w}" height="{h}"><feGaussianBlur stdDeviation="{sigma}"/></filter>"#,
                start = num(-reach),
                w = num(float(layout.width) + 2.0 * reach),
                h = num(float(layout.height) + 2.0 * reach),
                sigma = num(shadow.sigma),
            );
            write!(self.body, r#"<g filter="url(#shadow)">{shape}</g>"#);
        } else {
            write!(self.body, "{shape}");
        }
    }

    /// Decides how a glyph is drawn, from the source the PNG draws it from, and defines its
    /// outline or color pixels.
    fn define_glyph(
        &mut self,
        typesetter: &mut Typesetter<'_>,
        placed: PlacedGlyph,
    ) -> eyre::Result<GlyphDef> {
        // Rasterizing picks the source the PNG draws, and shows whether the glyph has any pixels.
        let Some(glyph) = typesetter.glyph(placed)? else {
            return Ok(GlyphDef::Nothing);
        };
        match &glyph.pixels {
            Pixels::Mask(_) if glyph.outline => {
                let Some(path) = typesetter
                    .outline(placed)
                    .and_then(|path| glyph_path(&path))
                else {
                    return Ok(GlyphDef::Nothing);
                };
                let number = self.glyphs.len();
                write!(
                    self.defs,
                    r#"<path id="g{number}" d="{}"/>"#,
                    path_data(&path)
                );
                Ok(GlyphDef::Outline(number))
            }
            Pixels::Mask(_) => Ok(GlyphDef::Bitmap),
            Pixels::Color(rgba) => {
                let number = self.glyphs.len();
                let image = Bitmap {
                    id: format!("c{number}"),
                    left: glyph.left,
                    top: glyph.top,
                    width: glyph.width,
                    rgba,
                };
                image.define(&mut self.defs)?;
                Ok(GlyphDef::Color(number))
            }
        }
    }
}

/// A glyph's unpremultiplied RGBA pixels, `width` per row, placed relative to the pen on the
/// baseline.
struct Bitmap<'a> {
    id: String,
    left: i32,
    top: i32,
    width: u32,
    rgba: &'a [u8],
}

impl Bitmap<'_> {
    /// Defines the pixels as an embedded PNG.
    fn define(&self, defs: &mut String) -> eyre::Result<()> {
        let height = glyph_height(self.width, self.rgba.len() / 4)?;
        write!(
            defs,
            r#"<image id="{}" x="{}" y="{}" width="{}" height="{height}" xlink:href=""#,
            self.id, self.left, -self.top, self.width,
        );
        push_data_uri(defs, &color_png(self.width, self.rgba)?);
        write!(defs, r#""/>"#);
        Ok(())
    }
}

/// A glyph's outline with y growing downward, as SVG's does.
fn glyph_path(commands: &[Command]) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    for command in commands {
        match *command {
            Command::MoveTo(to) => path.move_to(to.x, -to.y),
            Command::LineTo(to) => path.line_to(to.x, -to.y),
            Command::QuadTo(control, to) => path.quad_to(control.x, -control.y, to.x, -to.y),
            Command::CurveTo(first, second, to) => {
                path.cubic_to(first.x, -first.y, second.x, -second.y, to.x, -to.y);
            }
            Command::Close => path.close(),
        }
    }
    path.finish()
}

/// A path's outline in SVG path syntax.
fn path_data(path: &tiny_skia::Path) -> String {
    let mut data = String::new();
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(to) => write!(data, "M{} {}", num(to.x), num(to.y)),
            PathSegment::LineTo(to) => write!(data, "L{} {}", num(to.x), num(to.y)),
            PathSegment::QuadTo(control, to) => write!(
                data,
                "Q{} {} {} {}",
                num(control.x),
                num(control.y),
                num(to.x),
                num(to.y)
            ),
            PathSegment::CubicTo(first, second, to) => write!(
                data,
                "C{} {} {} {} {} {}",
                num(first.x),
                num(first.y),
                num(second.x),
                num(second.y),
                num(to.x),
                num(to.y)
            ),
            PathSegment::Close => data.push('Z'),
        }
    }
    data
}

/// The rows of a glyph's bitmap of `pixels` pixels, `width` per row.
fn glyph_height(width: u32, pixels: usize) -> eyre::Result<u32> {
    Ok(u32::try_from(pixels)? / width.max(1))
}

/// Unpremultiplied RGBA pixels, `width` per row, encoded as PNG.
fn color_png(width: u32, rgba: &[u8]) -> eyre::Result<Vec<u8>> {
    let height = glyph_height(width, rgba.len() / 4)?;
    let mut pixmap = Pixmap::new(width, height).ok_or_eyre("the glyph has no pixels")?;
    let (pixels, _) = rgba.as_chunks::<4>();
    for (pixel, &[r, g, b, a]) in pixmap.pixels_mut().iter_mut().zip(pixels) {
        *pixel = ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Ok(pixmap.encode_png()?)
}

/// Appends `png` as a data URI.
fn push_data_uri(text: &mut String, png: &[u8]) {
    text.push_str("data:image/png;base64,");
    BASE64.encode_string(png, text);
}

/// A rectangle filling `rect` with `color`.
fn rect(rect: Rect, color: Rgb) -> String {
    let Rect {
        x,
        y,
        width,
        height,
    } = rect;
    format!(
        r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{}"/>"#,
        hex(color)
    )
}

fn hex(Rgb { r, g, b }: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The attribute `name` for an opacity out of 255, or nothing when it is opaque.
fn opacity(name: &str, opacity: u8) -> String {
    if opacity == u8::MAX {
        return String::new();
    }
    // Four decimals tell every level apart, the faintest included.
    format!(r#" {name}="{}""#, decimal(f32::from(opacity) / 255.0, 4))
}

/// A length to the hundredth of a pixel.
fn num(value: f32) -> String {
    decimal(value, 2)
}

/// `value` with at most `places` decimals and no trailing zeros.
fn decimal(value: f32, places: usize) -> String {
    let text = format!("{value:.places$}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "-0" | "" => "0".to_owned(),
        _ => text.to_owned(),
    }
}

/// Appends formatted text to a `String`, which cannot fail, so `write!` stands alone.
trait Append {
    fn write_fmt(&mut self, arguments: fmt::Arguments<'_>);
}

impl Append for String {
    fn write_fmt(&mut self, arguments: fmt::Arguments<'_>) {
        self.push_str(&fmt::format(arguments));
    }
}
