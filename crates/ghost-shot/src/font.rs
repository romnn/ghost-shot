//! Font files, cell metrics, shaping and glyph rasterization, all from pinned files and never from
//! the system's fonts.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use color_eyre::eyre::{self, WrapErr as _};

use crate::options::Typeface;
use skrifa::raw::TableProvider as _;
use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Scaler, Source, StrikeWith};
use swash::shape::ShapeContext;
use swash::text::cluster::{CharCluster, Parser, Status, Token};
use swash::text::{Codepoint, Script};
use swash::zeno::{Bounds, Command, Format, PathData as _};
use swash::{FontRef, GlyphId};
use unicode_properties::{EmojiStatus, UnicodeEmoji as _};

/// A family built into the binary: its names, the first being the one `--font` lists, and its
/// regular, bold, italic and bold-italic faces.
struct Family {
    names: &'static [&'static str],
    faces: [&'static [u8]; 4],
}

/// The built-in families, the default first.
const FAMILIES: [Family; 4] = [
    Family {
        names: &["geist-mono"],
        faces: [
            include_bytes!("../fonts/GeistMono-Regular.ttf"),
            include_bytes!("../fonts/GeistMono-Bold.ttf"),
            include_bytes!("../fonts/GeistMono-Italic.ttf"),
            include_bytes!("../fonts/GeistMono-BoldItalic.ttf"),
        ],
    },
    // The variant without ligatures, since every cell is shaped on its own.
    Family {
        names: &["jetbrains-mono", "jetbrains-mono-nl"],
        faces: [
            include_bytes!("../fonts/JetBrainsMonoNL-Regular.ttf"),
            include_bytes!("../fonts/JetBrainsMonoNL-Bold.ttf"),
            include_bytes!("../fonts/JetBrainsMonoNL-Italic.ttf"),
            include_bytes!("../fonts/JetBrainsMonoNL-BoldItalic.ttf"),
        ],
    },
    Family {
        names: &["ibm-plex-mono"],
        faces: [
            include_bytes!("../fonts/IBMPlexMono-Regular.ttf"),
            include_bytes!("../fonts/IBMPlexMono-Bold.ttf"),
            include_bytes!("../fonts/IBMPlexMono-Italic.ttf"),
            include_bytes!("../fonts/IBMPlexMono-BoldItalic.ttf"),
        ],
    },
    Family {
        names: &["source-code-pro"],
        faces: [
            include_bytes!("../fonts/SourceCodePro-Regular.ttf"),
            include_bytes!("../fonts/SourceCodePro-Bold.ttf"),
            include_bytes!("../fonts/SourceCodePro-It.ttf"),
            include_bytes!("../fonts/SourceCodePro-BoldIt.ttf"),
        ],
    },
];

/// The fallbacks for symbols a family lacks, always tried last: the regular face of
/// `jetbrains-mono`, which has powerline and other terminal symbols that not every family has,
/// then `DejaVuSansMono.ttf`, for the rest.
const FALLBACKS: [&[u8]; 2] = [
    include_bytes!("../fonts/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../fonts/DejaVuSansMono.ttf"),
];

/// Whether `name` names a built-in family.
pub fn is_family(name: &str) -> bool {
    built_in(name).is_some()
}

/// The built-in family `name` names, ignoring case and taking spaces for dashes, so that freeze's
/// `--font.family "JetBrains Mono"` finds `jetbrains-mono`.
fn built_in(name: &str) -> Option<&'static Family> {
    let name = name.to_lowercase().replace(' ', "-");
    FAMILIES
        .iter()
        .find(|family| family.names.contains(&name.as_str()))
}

/// One face of a font file.
#[derive(Clone)]
struct Face {
    data: Rc<[u8]>,
    offset: u32,
    key: swash::CacheKey,
}

impl Face {
    fn new(data: Rc<[u8]>, name: &str) -> eyre::Result<Self> {
        let font = FontRef::from_index(&data, 0)
            .ok_or_else(|| eyre::eyre!("{name} is not a font file"))?;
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

/// The faces text is drawn with: four styled faces of one family, then the fallbacks in order.
pub struct Fonts {
    /// Regular, bold, italic and bold italic, followed by the fallbacks.
    faces: Vec<Face>,
    /// The font size in pixels.
    size: f32,
}

/// The fonts to load, as the command line gives them.
pub struct FontOptions<'a> {
    pub typeface: &'a Typeface,
    /// Fonts for characters the family lacks, tried in order before the built-in fallback.
    pub fallbacks: &'a [PathBuf],
    /// The font size in pixels.
    pub size: f32,
}

/// How big a cell is and where its baseline and lines sit, in pixels from the cell's top-left
/// corner.
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub cell_width: u32,
    pub cell_height: u32,
    pub baseline: i32,
    /// The top of an underline.
    pub underline: i32,
    /// The top of a strikethrough.
    pub strikethrough: i32,
    /// The thickness of underlines, strikethroughs, overlines and light box-drawing lines.
    pub line_thickness: u32,
}

impl Fonts {
    /// Loads the fonts the options name.
    pub fn load(options: &FontOptions<'_>) -> eyre::Result<Self> {
        let mut faces = match options.typeface {
            Typeface::Family(name) => built_in(name)
                .ok_or_else(|| {
                    eyre::eyre!(
                        "there is no built-in font family {name}; they are {}",
                        FAMILIES
                            .map(|family| family.names.first().copied().unwrap_or_default())
                            .join(", ")
                    )
                })?
                .faces
                .into_iter()
                .map(|data| Face::new(Rc::from(data), name))
                .collect::<eyre::Result<Vec<_>>>()?,
            Typeface::Files(files) => family(files)?,
        };
        for path in options.fallbacks {
            faces.push(load(path)?);
        }
        for data in FALLBACKS {
            faces.push(Face::new(Rc::from(data), "a built-in fallback")?);
        }
        Ok(Self {
            faces,
            size: options.size,
        })
    }

    /// The cell size and line positions for a line height relative to the font size.
    ///
    /// The cell is as wide as the regular face's advance and `line_height` times the font size
    /// tall, with the face's ascent and descent centered in it.
    pub fn metrics(&self, line_height: f32) -> eyre::Result<Metrics> {
        let font = self
            .faces
            .first()
            .ok_or_else(|| eyre::eyre!("no regular face"))?
            .font();
        let metrics = font.metrics(&[]).scale(self.size);
        // A monospace face gives every character the same advance; a font without `M` still
        // has a space.
        let charmap = font.charmap();
        let glyph = match charmap.map('M') {
            0 => charmap.map(' '),
            glyph => glyph,
        };
        if glyph == 0 {
            eyre::bail!("the font has neither an `M` nor a space to measure its cells by");
        }
        let advance = font
            .glyph_metrics(&[])
            .scale(self.size)
            .advance_width(glyph);
        let cell_width = round(advance);
        let cell_height = round(self.size * line_height);
        if cell_width < 1 || cell_height < 1 {
            eyre::bail!("the font size and line height give cells smaller than a pixel");
        }
        let baseline = round((float(cell_height) + metrics.ascent - metrics.descent) / 2.0);
        Ok(Metrics {
            cell_width: u32::try_from(cell_width)?,
            cell_height: u32::try_from(cell_height)?,
            baseline,
            underline: baseline - round(metrics.underline_offset),
            strikethrough: baseline - round(metrics.strikeout_offset),
            line_thickness: u32::try_from(ceil(metrics.stroke_size).max(1))?,
        })
    }
}

/// Loads up to four faces of one family.
///
/// Each file goes to the face its own weight and style say it is.
/// A missing face is drawn with the nearest one given: bold italic with italic, then bold, and
/// bold or italic with regular, which is the first face given when no file is regular.
fn family(files: &[PathBuf]) -> eyre::Result<Vec<Face>> {
    if files.len() > 4 {
        eyre::bail!("--font takes at most four font files: regular, bold, italic and bold italic");
    }
    let mut slots: [Option<Face>; 4] = [None, None, None, None];
    let mut first = None;
    for path in files {
        let face = load(path)?;
        first.get_or_insert_with(|| face.clone());
        let attributes = face.font().attributes();
        let bold = attributes.weight().0 >= 600;
        let italic = attributes.style() != swash::Style::Normal;
        let slot = usize::from(bold) | usize::from(italic) << 1;
        let Some(entry) = slots.get_mut(slot) else {
            continue;
        };
        if entry.is_some() {
            eyre::bail!("{} is a second {} face", path.display(), style_name(slot));
        }
        *entry = Some(face);
    }
    let [regular, bold, italic, bold_italic] = slots;
    let regular = regular
        .or(first)
        .ok_or_else(|| eyre::eyre!("--font needs a font file"))?;
    let bold_italic = bold_italic
        .or_else(|| italic.clone())
        .or_else(|| bold.clone())
        .unwrap_or_else(|| regular.clone());
    let bold = bold.unwrap_or_else(|| regular.clone());
    let italic = italic.unwrap_or_else(|| regular.clone());
    Ok(vec![regular, bold, italic, bold_italic])
}

fn load(path: &Path) -> eyre::Result<Face> {
    let data =
        std::fs::read(path).wrap_err_with(|| format!("failed to read {}", path.display()))?;
    Face::new(Rc::from(data), &path.display().to_string())
}

fn style_name(slot: usize) -> &'static str {
    match slot {
        0 => "regular",
        1 => "bold",
        2 => "italic",
        _ => "bold italic",
    }
}

/// A glyph of a face, positioned relative to a cell's top-left corner.
#[derive(Debug, Clone, Copy)]
pub struct PlacedGlyph {
    face: usize,
    id: GlyphId,
    pub x: i32,
    pub y: i32,
}

/// Which glyph of which face, the same wherever it is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    face: usize,
    id: GlyphId,
}

impl PlacedGlyph {
    pub fn key(self) -> GlyphKey {
        GlyphKey {
            face: self.face,
            id: self.id,
        }
    }
}

/// A rasterized glyph and where its top-left corner sits relative to the pen on the baseline.
pub struct Glyph {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub pixels: Pixels,
    /// Whether the pixels fill the glyph's outline, rather than come from a bitmap in the font.
    pub outline: bool,
}

/// The most pixels one glyph's raster may have, such as 2048 by 2048.
const MAX_GLYPH_PIXELS: u64 = 4_194_304;

/// The most bytes of rasterized glyphs kept for reuse.
const MAX_CACHED_BYTES: usize = 256 * 1024 * 1024;

/// A glyph's pixels, row by row.
pub enum Pixels {
    /// Coverage, drawn in the text's color.
    Mask(Vec<u8>),
    /// Unpremultiplied RGBA, drawn as is, such as an emoji.
    Color(Vec<u8>),
}

impl Pixels {
    fn len(&self) -> usize {
        match self {
            Self::Mask(pixels) | Self::Color(pixels) => pixels.len(),
        }
    }
}

/// The text styles that pick a face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
}

/// Shapes grapheme clusters into glyphs and rasterizes them.
///
/// The raster cache only saves work: the same glyph always rasterizes the same way.
pub struct Typesetter<'a> {
    fonts: &'a Fonts,
    metrics: Metrics,
    shape: ShapeContext,
    scale: ScaleContext,
    glyphs: HashMap<GlyphKey, Option<Rc<Glyph>>>,
    /// The bytes of the glyphs in `glyphs`.
    cached_bytes: usize,
}

impl<'a> Typesetter<'a> {
    pub fn new(fonts: &'a Fonts, metrics: Metrics) -> Self {
        Self {
            fonts,
            metrics,
            shape: ShapeContext::new(),
            scale: ScaleContext::new(),
            glyphs: HashMap::new(),
            cached_bytes: 0,
        }
    }

    /// Shapes a cell's grapheme cluster, centered in a span of `span` pixels, or returns `None`
    /// when no face has a glyph for each of its characters.
    ///
    /// The cluster takes the first face that maps all of it, in its own form or a canonically
    /// equivalent one, and draws it in color for an emoji and in the text's color for anything
    /// else: the styled face, the regular face, then the fallbacks.
    /// Where no face draws it that way, it takes the first that maps it.
    pub fn shape(&mut self, text: &str, style: Style, span: u32) -> Option<Vec<PlacedGlyph>> {
        // Marks and joiners take the script of the character they attach to.
        let script = text
            .chars()
            .map(Codepoint::script)
            .find(|script| !matches!(script, Script::Common | Script::Inherited | Script::Unknown))
            .unwrap_or(Script::Latin);
        // A variation selector picks a form of the character before it and draws nothing itself, so
        // no font has to have it.
        let chars = text
            .char_indices()
            .filter(|&(_, ch)| !matches!(ch, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'));
        let tokens = chars.map(|(offset, ch)| Token {
            ch,
            offset: u32::try_from(offset).unwrap_or(u32::MAX),
            len: u8::try_from(ch.len_utf8()).unwrap_or(u8::MAX),
            info: ch.into(),
            data: 0,
        });
        let mut parser = Parser::new(script, tokens);
        let mut clusters = Vec::new();
        let mut cluster = CharCluster::new();
        while parser.next(&mut cluster) {
            clusters.push(cluster);
        }

        let emoji = is_emoji(text);
        let styled = usize::from(style.bold) | usize::from(style.italic) << 1;
        let regular = (styled != 0).then_some(0);
        let mut first = None;
        for index in [styled]
            .into_iter()
            .chain(regular)
            .chain(4..self.fonts.faces.len())
        {
            let Some(glyphs) = self.shape_with(index, clusters.clone(), script, span) else {
                continue;
            };
            if glyphs.iter().any(|&placed| self.in_color(placed)) == emoji {
                return Some(glyphs);
            }
            first.get_or_insert(glyphs);
        }
        first
    }

    /// Whether the font has a glyph in colors of its own.
    fn in_color(&mut self, placed: PlacedGlyph) -> bool {
        let Some(face) = self.fonts.faces.get(placed.face) else {
            return false;
        };
        let mut scaler = self
            .scale
            .builder(face.font())
            .size(self.fonts.size)
            .build();
        scaler.has_color_outlines() && scaler.scale_color_outline(placed.id).is_some()
            || scaler.has_color_bitmaps()
                && color_bitmap_pixels(face, self.fonts.size, placed.id).is_some()
    }

    /// Shapes clusters with one face, centered in `span` pixels, or returns `None` when the face
    /// lacks a glyph for one of their characters.
    fn shape_with(
        &mut self,
        index: usize,
        mut clusters: Vec<CharCluster>,
        script: Script,
        span: u32,
    ) -> Option<Vec<PlacedGlyph>> {
        let face = self.fonts.faces.get(index)?;
        let charmap = face.font().charmap();
        let mapped = clusters
            .iter_mut()
            .all(|cluster| cluster.map(|ch| charmap.map(ch)) == Status::Complete);
        if !mapped {
            return None;
        }
        let mut shaper = self
            .shape
            .builder(face.font())
            .script(script)
            .size(self.fonts.size)
            .build();
        for cluster in &clusters {
            shaper.add_cluster(cluster);
        }
        let mut glyphs = Vec::new();
        let mut pen = 0.0;
        shaper.shape_with(|cluster| {
            for glyph in cluster.glyphs {
                glyphs.push((glyph.id, pen + glyph.x, glyph.y));
                pen += glyph.advance;
            }
        });
        // A glyph narrower or wider than its cells, such as a fallback's or a wide character's,
        // sits in their middle.
        let offset = (float(span) - pen) / 2.0;
        Some(
            glyphs
                .into_iter()
                .map(|(id, x, y)| PlacedGlyph {
                    face: index,
                    id,
                    x: round(offset + x),
                    y: self.metrics.baseline - round(y),
                })
                .collect(),
        )
    }

    /// The outline of a placed glyph at the font size, in pixels from the pen on the baseline with
    /// y growing upward, or `None` for a glyph without one.
    pub fn outline(&mut self, placed: PlacedGlyph) -> Option<Vec<Command>> {
        let face = self.fonts.faces.get(placed.face)?;
        let mut scaler = self
            .scale
            .builder(face.font())
            .size(self.fonts.size)
            .hint(false)
            .build();
        let outline = scaler.scale_outline(placed.id)?;
        Some(outline.path().commands().collect())
    }

    /// Rasterizes a placed glyph, or returns `None` for one without pixels, such as a space.
    ///
    /// # Errors
    ///
    /// Returns an error when the glyph would take more than [`MAX_GLYPH_PIXELS`].
    pub fn glyph(&mut self, placed: PlacedGlyph) -> eyre::Result<Option<Rc<Glyph>>> {
        let key = placed.key();
        if let Some(glyph) = self.glyphs.get(&key) {
            return Ok(glyph.clone());
        }
        let glyph = self.rasterize(placed)?.map(Rc::new);
        let bytes = glyph.as_ref().map_or(0, |glyph| glyph.pixels.len());
        // Past the budget, glyphs are drawn without being kept, which costs only time.
        if self.cached_bytes + bytes <= MAX_CACHED_BYTES {
            self.cached_bytes += bytes;
            self.glyphs.insert(key, glyph.clone());
        }
        Ok(glyph)
    }

    fn rasterize(&mut self, placed: PlacedGlyph) -> eyre::Result<Option<Glyph>> {
        let Some(face) = self.fonts.faces.get(placed.face) else {
            return Ok(None);
        };
        let mut scaler = self
            .scale
            .builder(face.font())
            .size(self.fonts.size)
            .hint(false)
            .build();
        // A glyph can be far larger than its cell, so each source swash would draw it from is
        // measured before it is rasterized, in swash's order, and the first that renders wins.
        let id = placed.id;
        let mut image = None;
        if scaler.has_color_outlines()
            && let Some(outline) = scaler.scale_color_outline(id)
        {
            let pixels = raster_pixels(outline.bounds());
            image = render(&mut scaler, Source::ColorOutline(0), pixels, id)?;
        }
        if image.is_none()
            && scaler.has_color_bitmaps()
            && let Some(pixels) = color_bitmap_pixels(face, self.fonts.size, id)
        {
            let source = Source::ColorBitmap(StrikeWith::BestFit);
            image = render(&mut scaler, source, pixels, id)?;
        }
        if image.is_none()
            && let Some(outline) = scaler.scale_outline(id)
        {
            let pixels = raster_pixels(outline.bounds());
            image = render(&mut scaler, Source::Outline, pixels, id)?;
        }
        let Some(image) = image else {
            return Ok(None);
        };
        let placement = image.placement;
        if placement.width == 0 || placement.height == 0 {
            return Ok(None);
        }
        Ok(Some(Glyph {
            left: placement.left,
            top: placement.top,
            width: placement.width,
            outline: matches!(image.source, Source::Outline),
            pixels: match image.content {
                Content::Color => {
                    let mut rgba = image.data;
                    // swash composites a color outline's layers premultiplied, while a color
                    // bitmap's pixels are straight.
                    if matches!(image.source, Source::ColorOutline(_)) {
                        unpremultiply(&mut rgba);
                    }
                    Pixels::Color(rgba)
                }
                Content::Mask | Content::SubpixelMask => Pixels::Mask(image.data),
            },
        }))
    }
}

/// Whether a cell's text is meant as an emoji rather than as text: as its variation selector says,
/// or else when Unicode presents one of its characters as an emoji by default.
fn is_emoji(text: &str) -> bool {
    text.contains('\u{fe0f}')
        || !text.contains('\u{fe0e}')
            && text.chars().any(|ch| {
                matches!(
                    ch.emoji_status(),
                    EmojiStatus::EmojiPresentation
                        | EmojiStatus::EmojiPresentationAndModifierBase
                        | EmojiStatus::EmojiPresentationAndEmojiComponent
                        | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
                )
            })
}

/// Rasterizes a glyph from `source`, whose raster takes `pixels`.
fn render(
    scaler: &mut Scaler<'_>,
    source: Source,
    pixels: u64,
    id: GlyphId,
) -> eyre::Result<Option<Image>> {
    if pixels > MAX_GLYPH_PIXELS {
        eyre::bail!("a glyph would be larger than the {MAX_GLYPH_PIXELS} pixels ghost-shot draws");
    }
    Ok(Render::new(&[source])
        .format(Format::Alpha)
        .render(scaler, id))
}

/// The pixels scaling a glyph's color bitmap to `size` takes: the decoded bitmap of the strike
/// swash picks and its resized copy, which swash holds at once.
fn color_bitmap_pixels(face: &Face, size: f32, id: GlyphId) -> Option<u64> {
    let strike = face
        .font()
        .color_strikes()
        .find_by_nearest_ppem(ppem(size), id)?;
    let font = skrifa::FontRef::from_index(&face.data, 0).ok()?;
    let glyph = skrifa::GlyphId::new(u32::from(id));
    let skrifa_strike = skrifa::bitmap::BitmapStrikes::new(&font)
        .iter()
        .find(|candidate| round(candidate.ppem()) == i32::from(strike.ppem()))?;
    let bitmap = skrifa_strike
        .get(glyph)
        .or_else(|| skrifa_strike.get(sbix_alias(&font, strike.ppem(), glyph)?))?;
    let (width, height) = (bitmap.width, bitmap.height);
    let scale = size / f32::from(strike.ppem());
    let resized = |length: u32| u64::try_from(round(float(length) * scale)).unwrap_or(u64::MAX);
    Some(u64::from(width) * u64::from(height) + resized(width) * resized(height))
}

/// The glyph an `sbix` glyph's `dupe` record points at, which swash follows and skrifa does not.
fn sbix_alias(
    font: &skrifa::FontRef<'_>,
    ppem: u16,
    glyph: skrifa::GlyphId,
) -> Option<skrifa::GlyphId> {
    let sbix = font.sbix().ok()?;
    let strike = sbix
        .strikes()
        .iter()
        .filter_map(Result::ok)
        .find(|strike| strike.ppem() == ppem)?;
    let alias = strike.glyph_data(glyph).ok()??;
    if alias.graphic_type() != skrifa::Tag::new(b"dupe") {
        return None;
    }
    let &[high, low, ..] = alias.data() else {
        return None;
    };
    Some(skrifa::GlyphId::new(u32::from(u16::from_be_bytes([
        high, low,
    ]))))
}

/// The whole pixels an outline within `bounds` covers once rasterized, its edges rounded outward.
fn raster_pixels(bounds: Bounds) -> u64 {
    let span = |min: f32, max: f32| u64::try_from(round(max.ceil() - min.floor())).unwrap_or(0);
    span(bounds.min.x, bounds.max.x) * span(bounds.min.y, bounds.max.y)
}

/// The font size in pixels as the whole pixels per em that bitmap strikes are chosen by.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "font sizes are positive and far below u16::MAX pixels, and swash truncates the same \
              way when it picks a strike"
)]
fn ppem(size: f32) -> u16 {
    size as u16
}

/// Divides each pixel's color by its alpha, rounded.
fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [red, green, blue, alpha] = *pixel;
        if alpha == 0 || alpha == 255 {
            continue;
        }
        let divisor = u32::from(alpha);
        let channel = |value: u8| {
            u8::try_from(((u32::from(value) * 255 + divisor / 2) / divisor).min(255))
                .unwrap_or(u8::MAX)
        };
        *pixel = [channel(red), channel(green), channel(blue), alpha];
    }
}

/// A pixel position or size as a float.
#[expect(
    clippy::cast_precision_loss,
    reason = "pixel sizes stay far below 2^24, below which every integer is an exact f32"
)]
pub fn float(value: impl Into<i64>) -> f32 {
    value.into() as f32
}

/// A length in pixels, rounded to the nearest whole pixel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "font metrics and offsets are a few hundred pixels at most, and `as` saturates any \
              float outside i32"
)]
pub fn round(value: f32) -> i32 {
    value.round() as i32
}

/// A length in pixels, rounded up to a whole pixel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "font metrics are a few dozen pixels, and `as` saturates any float outside i32"
)]
pub(crate) fn ceil(value: f32) -> i32 {
    value.ceil() as i32
}
