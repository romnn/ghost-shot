//! Writes the layout as SVG: the same shapes the PNG draws, as vectors.
//!
//! Each glyph is one outline in `<defs>`, each line-art character and each kitty image one
//! definition too, and every cell that shows one refers to it. Color glyphs, which have no single
//! outline, are embedded as the PNG the raster path draws.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use color_eyre::eyre::{self, OptionExt as _};
use indoc::formatdoc;
use swash::zeno::Command;
use tiny_skia::{ColorU8, PathBuilder, PathSegment, Pixmap, PixmapRef};

use super::screen::{self, Paint, PixelRect, Surface, wave};
use super::{Layout, Rect, Rendered, controls};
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
    if let Some(shadow) = &layout.shadow {
        // The filter reaches past the image, so the blur near its edge takes in the whole shape.
        let reach = 3.0 * shadow.sigma + float(shadow.x).abs().max(float(shadow.y).abs());
        write!(
            svg.defs,
            r#"<filter id="shadow" filterUnits="userSpaceOnUse" x="{start}" y="{start}" width="{w}" height="{h}"><feGaussianBlur stdDeviation="{sigma}"/></filter>"#,
            start = num(-reach),
            w = num(float(width) + 2.0 * reach),
            h = num(float(height) + 2.0 * reach),
            sigma = num(shadow.sigma),
        );
        write!(
            svg.body,
            r#"<g filter="url(#shadow)"><path d="{outline}" transform="translate({x} {y})" fill="{color}"{opacity}/></g>"#,
            x = shadow.x,
            y = shadow.y,
            color = hex(Rgb {
                r: shadow.color.r,
                g: shadow.color.g,
                b: shadow.color.b,
            }),
            opacity = opacity("fill-opacity", shadow.color.a),
        );
    }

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
    let missing = screen::draw(&mut svg, grid, fonts, metrics)?;
    write!(svg.body, "</svg>");
    if inside.is_some() {
        write!(svg.body, "</g>");
    }
    write!(svg.body, "</g>");

    let Svg { defs, body, .. } = svg;
    let document = formatdoc! {r#"
        <svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">
        <defs>{defs}</defs>
        {body}
        </svg>
    "#};
    Ok(Rendered {
        bytes: document.into_bytes(),
        missing,
    })
}

/// The SVG's definitions and drawing, written as the screen is drawn.
#[derive(Default)]
struct Svg {
    defs: String,
    body: String,
    /// The definition of each glyph drawn so far, or `None` for one that shows nothing.
    glyphs: HashMap<GlyphKey, Option<GlyphDef>>,
    /// The definition of each line-art character drawn so far, by character and width.
    sprites: HashMap<SpriteKey, String>,
    /// The kitty images defined so far, each once however many placements show it.
    images: Vec<ImageDef>,
}

#[derive(Debug, Clone)]
struct GlyphDef {
    id: String,
    /// Whether the glyph takes the text's color, as an outline does, or brings its own.
    tinted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct SpriteKey {
    ch: char,
    width: u32,
}

struct ImageDef {
    image: Rc<Image>,
    id: String,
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
        let id = if let Some(defined) = self
            .images
            .iter()
            .find(|defined| Rc::ptr_eq(&defined.image, &placement.image))
        {
            defined.id.clone()
        } else {
            let image = &placement.image;
            let Some(png) = PixmapRef::from_bytes(&image.rgba, image.width, image.height)
                .and_then(|pixmap| pixmap.encode_png().ok())
            else {
                return;
            };
            let id = format!("i{}", self.images.len());
            write!(
                self.defs,
                r#"<image id="{id}" width="{}" height="{}" preserveAspectRatio="none" href="{}"/>"#,
                image.width,
                image.height,
                data_uri(&png),
            );
            self.images.push(ImageDef {
                image: Rc::clone(image),
                id: id.clone(),
            });
            id
        };
        // The viewport shows the placement's source rectangle of the image, scaled to fill it.
        let source = placement.source;
        write!(
            self.body,
            r##"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{} {} {} {}" preserveAspectRatio="none"><use href="#{id}"/></svg>"##,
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
        let id = if let Some(id) = self.sprites.get(&key) {
            id.clone()
        } else {
            let id = format!("s{}", self.sprites.len());
            write!(self.defs, r#"<g id="{id}">"#);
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
            write!(self.defs, "</g>");
            self.sprites.insert(key, id.clone());
            id
        };
        write!(
            self.body,
            r##"<use href="#{id}" x="{x}" y="{y}" fill="{}"{}/>"##,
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
        let def = if let Some(def) = self.glyphs.get(&key) {
            def.clone()
        } else {
            let def = self.define_glyph(typesetter, placed)?;
            self.glyphs.insert(key, def.clone());
            def
        };
        let Some(GlyphDef { id, tinted }) = def else {
            return Ok(());
        };
        let fill = if tinted {
            format!(r#" fill="{}""#, hex(paint.color))
        } else {
            String::new()
        };
        write!(
            self.body,
            r##"<use href="#{id}" x="{x}" y="{y}"{fill}{}/>"##,
            opacity("opacity", paint.opacity),
        );
        Ok(())
    }
}

impl Svg {
    /// Defines a glyph as the PNG draws it: an outline, or the pixels of a color glyph, placed
    /// relative to the pen on the baseline.
    fn define_glyph(
        &mut self,
        typesetter: &mut Typesetter<'_>,
        placed: PlacedGlyph,
    ) -> eyre::Result<Option<GlyphDef>> {
        // Rasterizing picks the source the PNG draws, and shows whether the glyph has any pixels.
        let Some(glyph) = typesetter.glyph(placed)? else {
            return Ok(None);
        };
        let id = format!("g{}", self.glyphs.len());
        match &glyph.pixels {
            Pixels::Mask(_) => {
                let Some(outline) = typesetter
                    .outline(placed)
                    .and_then(|path| glyph_path(&path))
                else {
                    return Ok(None);
                };
                write!(
                    self.defs,
                    r#"<path id="{id}" d="{}"/>"#,
                    path_data(&outline)
                );
                Ok(Some(GlyphDef { id, tinted: true }))
            }
            Pixels::Color(rgba) => {
                let height = u32::try_from(rgba.len() / 4)? / glyph.width.max(1);
                let png = color_png(glyph.width, height, rgba)?;
                write!(
                    self.defs,
                    r#"<image id="{id}" x="{}" y="{}" width="{}" height="{height}" href="{}"/>"#,
                    glyph.left,
                    -glyph.top,
                    glyph.width,
                    data_uri(&png),
                );
                Ok(Some(GlyphDef { id, tinted: false }))
            }
        }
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

/// Unpremultiplied RGBA pixels, `width` per row, encoded as PNG.
fn color_png(width: u32, height: u32, rgba: &[u8]) -> eyre::Result<Vec<u8>> {
    let mut pixmap = Pixmap::new(width, height).ok_or_eyre("the glyph has no pixels")?;
    let (pixels, _) = rgba.as_chunks::<4>();
    for (pixel, &[r, g, b, a]) in pixmap.pixels_mut().iter_mut().zip(pixels) {
        *pixel = ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Ok(pixmap.encode_png()?)
}

fn data_uri(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", BASE64.encode(png))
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
    format!(r#" {name}="{}""#, num(f32::from(opacity) / 255.0))
}

/// A length to the hundredth of a pixel, with no trailing zeros.
fn num(value: f32) -> String {
    let text = format!("{value:.2}");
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
