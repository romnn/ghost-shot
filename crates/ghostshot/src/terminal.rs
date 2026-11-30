//! The libghostty-vt terminal: the only module that touches libghostty-vt.

use std::collections::HashMap;
use std::rc::Rc;

use color_eyre::eyre;
use libghostty_vt::kitty::graphics::ImageFormat;
use libghostty_vt::mode::Mode;
use libghostty_vt::render::{
    CellIterator, Colors as RenderColors, ImageIterator, ImageLayer, ImageProtocol, RenderState,
    RowIterator, Snapshot,
};
use libghostty_vt::screen::CellWide;
use libghostty_vt::style::{StyleColor, Underline as GhosttyUnderline};
use libghostty_vt::{color, sys};

use crate::cli::Size;
use crate::grid::{Cell, Grid, Image, Layer, Placement, Rgb, Source, Underline};

/// The most memory kitty images may take, Ghostty's default; an image larger than ghostshot draws
/// fits, so the screenshot refuses it instead of losing it.
const IMAGE_STORAGE_LIMIT: u64 = 320 * 1024 * 1024;

/// A terminal's cell size in pixels and colors.
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    pub cell_width: u32,
    pub cell_height: u32,
    pub colors: Colors,
}

/// The default foreground and background, and the palette entries that replace Ghostty's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub foreground: Rgb,
    pub background: Rgb,
    pub palette: [Option<Rgb>; 256],
}

/// A terminal of a fixed size in cells and pixels, with kitty graphics on.
pub struct Terminal {
    inner: libghostty_vt::Terminal<'static, 'static>,
    size: Size,
    cell_width: u32,
    cell_height: u32,
}

impl Terminal {
    /// Creates a terminal.
    ///
    /// A line feed also returns to the first column, as recorded output with bare line feeds
    /// expects, until the output itself turns that mode off.
    pub fn new(size: Size, setup: &Setup) -> eyre::Result<Self> {
        let Size { cols, rows } = size;
        let Setup {
            cell_width,
            cell_height,
            colors:
                Colors {
                    foreground,
                    background,
                    palette,
                },
        } = *setup;
        let mut inner = libghostty_vt::Terminal::new(cols, rows)?;
        // Images have no size in cells without the cells' size in pixels.
        inner.resize(cols, rows, cell_width, cell_height)?;
        inner.set_kitty_image_storage_limit(Some(IMAGE_STORAGE_LIMIT))?;
        inner.set_default_mode(Mode::LINEFEED, true)?;
        // A screenshot shows only the screen, so nothing scrolled off it needs keeping; a limit
        // of no bytes turns scrollback off, while one of no lines still keeps a page.
        inner.set_scrollback_max_bytes(Some(0))?;
        // The render state reports default colors only once both are set.
        inner.set_default_fg_color(Some(ghostty_rgb(foreground)))?;
        inner.set_default_bg_color(Some(ghostty_rgb(background)))?;
        let mut defaults = inner.default_color_palette()?;
        for (index, color) in (0..=u8::MAX).zip(palette) {
            if let Some(color) = color {
                defaults.set(color::PaletteIndex(index), ghostty_rgb(color));
            }
        }
        inner.set_default_color_palette(Some(defaults))?;
        Ok(Self {
            inner,
            size,
            cell_width,
            cell_height,
        })
    }

    /// Feeds a program's output to the terminal.
    pub fn write(&mut self, bytes: &[u8]) {
        self.inner.vt_write(bytes);
    }

    /// The cursor's column, counted from 0.
    pub fn cursor_column(&self) -> eyre::Result<u16> {
        Ok(self.inner.cursor_x()?)
    }

    /// Whether erasing now paints a background color of its own.
    pub fn erases_in_color(&self) -> eyre::Result<bool> {
        Ok(self.inner.cursor_style()?.bg_color != StyleColor::None)
    }

    /// Whether the output changed the terminal's size, as DECCOLM switches to 132 columns.
    pub fn resized(&self) -> eyre::Result<bool> {
        Ok(self.inner.cols()? != self.size.cols || self.inner.rows()? != self.size.rows)
    }

    /// Reads the visible screen, with every color resolved through the terminal's palette.
    pub fn grid(&self) -> eyre::Result<Grid> {
        let mut state = RenderState::new()?;
        let snapshot = state.update(&self.inner)?;
        let colors = snapshot.colors()?;
        Ok(Grid {
            rows: rows(&snapshot, &colors)?,
            background: rgb(colors.background),
            placements: self.placements(&snapshot)?,
        })
    }

    /// The images on the screen, positioned by the render state and filled from the kitty image
    /// storage, in drawing order.
    fn placements(&self, snapshot: &Snapshot<'_, '_>) -> eyre::Result<Vec<Placement>> {
        let graphics = self.inner.kitty_graphics()?;
        let mut images: HashMap<u32, Rc<Image>> = HashMap::new();
        // The images' pixels all stay alive until the screen is drawn, so they share one budget.
        let mut pixels_left = crate::MAX_PIXELS;
        let mut placements = Vec::new();
        let mut image_iterator = ImageIterator::new()?;
        let mut image_it = image_iterator.update(snapshot)?;
        while let Some(entry) = image_it.next() {
            if !matches!(entry.protocol(), Ok(ImageProtocol::Kitty)) {
                continue;
            }
            let id = entry.image_id()?;
            let image = if let Some(image) = images.get(&id) {
                Rc::clone(image)
            } else {
                let Some(stored) = graphics.image(id) else {
                    continue;
                };
                let Some(pixels) = stored.data()? else {
                    continue;
                };
                let (width, height) = (stored.width()?, stored.height()?);
                pixels_left = pixels_left
                    .checked_sub(u64::from(width) * u64::from(height))
                    .ok_or_else(|| {
                        eyre::eyre!("the kitty images are more pixels than ghostshot draws")
                    })?;
                let image = Rc::new(Image {
                    width,
                    height,
                    rgba: premultiplied(stored.format()?, pixels),
                });
                images.insert(id, Rc::clone(&image));
                image
            };
            let x = i64::from(entry.viewport_col()?) * i64::from(self.cell_width)
                + i64::from(entry.cell_offset_x()?);
            let y = i64::from(entry.viewport_row()?) * i64::from(self.cell_height)
                + i64::from(entry.cell_offset_y()?);
            placements.push(Placement {
                layer: match entry.layer()? {
                    ImageLayer::BelowBackground => Layer::BelowBackground,
                    ImageLayer::BelowText => Layer::BelowText,
                    ImageLayer::AboveText => Layer::AboveText,
                },
                z: entry.z()?,
                image_id: id,
                x: i32::try_from(x)?,
                y: i32::try_from(y)?,
                width: entry.pixel_width()?,
                height: entry.pixel_height()?,
                source: Source {
                    x: entry.source_x()?,
                    y: entry.source_y()?,
                    width: entry.source_width()?,
                    height: entry.source_height()?,
                },
                image,
            });
        }
        // Ghostty draws in this order; the sort is stable, so an image placed twice with equal
        // keys keeps the render state's order, which is deterministic.
        placements.sort_by_key(|placement| (placement.layer, placement.z, placement.image_id));

        Ok(placements)
    }
}

/// The screen's cells, row by row.
fn rows(snapshot: &Snapshot<'_, '_>, colors: &RenderColors) -> eyre::Result<Vec<Vec<Cell>>> {
    let palette = colors.palette;
    let resolve = |color: StyleColor| match color {
        StyleColor::None => None,
        StyleColor::Palette(index) => palette.get(usize::from(index.0)).copied().map(rgb),
        StyleColor::Rgb(color) => Some(rgb(color)),
    };
    let background = rgb(colors.background);
    let foreground = rgb(colors.foreground);
    let mut rows = Vec::new();
    let mut row_iterator = RowIterator::new()?;
    let mut cell_iterator = CellIterator::new()?;
    let mut row_it = row_iterator.update(snapshot)?;
    while let Some(row) = row_it.next() {
        let mut cells = Vec::new();
        let mut cell_it = cell_iterator.update(row)?;
        while let Some(cell) = cell_it.next() {
            let style = cell.style()?;
            let wide = cell.raw_cell()?.wide()?;
            let mut fg = cell.fg_color()?.map_or(foreground, rgb);
            // The cell's background comes from its style or from an erase in a color.
            let mut bg = cell.bg_color()?.map(rgb);
            if style.inverse {
                (fg, bg) = (bg.unwrap_or(background), Some(fg));
            }
            let mut text: String = cell.graphemes()?.into_iter().collect();
            let mut underline = to_underline(style.underline);
            if style.invisible {
                text.clear();
                underline = Underline::None;
            }
            cells.push(Cell {
                text,
                fg,
                bg,
                faint: style.faint,
                bold: style.bold,
                italic: style.italic,
                underline,
                underline_color: resolve(style.underline_color).unwrap_or(fg),
                strikethrough: style.strikethrough && !style.invisible,
                overline: style.overline && !style.invisible,
                wide: wide == CellWide::Wide,
                spacer: wide == CellWide::SpacerTail,
            });
        }
        rows.push(cells);
    }

    Ok(rows)
}

/// The decoder libghostty-vt hands kitty images sent as PNG to.
static PNG_DECODER: sys::RustPngDecoder = sys::RustPngDecoder::new();

/// Installs the PNG decoder; call it once, before creating a terminal.
pub fn install_png_decoder() -> eyre::Result<()> {
    sys::PNG_DECODER.install_with(|| &PNG_DECODER)?;
    Ok(())
}

fn rgb(color: color::Rgb) -> Rgb {
    let color::Rgb { r, g, b } = color;
    Rgb { r, g, b }
}

fn ghostty_rgb(color: Rgb) -> color::Rgb {
    let Rgb { r, g, b } = color;
    color::Rgb { r, g, b }
}

fn to_underline(underline: GhosttyUnderline) -> Underline {
    match underline {
        GhosttyUnderline::Single => Underline::Single,
        GhosttyUnderline::Double => Underline::Double,
        GhosttyUnderline::Curly => Underline::Curly,
        GhosttyUnderline::Dotted => Underline::Dotted,
        GhosttyUnderline::Dashed => Underline::Dashed,
        _ => Underline::None,
    }
}

/// Parses a color in Ghostty's syntax, such as `#rrggbb` or an X11 name.
pub fn parse_color(value: &str) -> eyre::Result<Rgb> {
    Ok(rgb(color::Rgb::parse(value)?))
}

/// Parses a palette entry in Ghostty's syntax, `N=COLOR`, into its index and color.
pub fn parse_palette_entry(value: &str) -> eyre::Result<(u8, Rgb)> {
    let (index, color) = color::Palette::parse_palette_entry(value)?;
    Ok((index.0, rgb(color)))
}

/// Converts decoded kitty image pixels to premultiplied RGBA.
fn premultiplied(format: ImageFormat, pixels: &[u8]) -> Vec<u8> {
    let premultiply = |[r, g, b, a]: [u8; 4]| {
        let scale = |channel: u8| {
            u8::try_from((u16::from(channel) * u16::from(a) + 127) / 255).unwrap_or(u8::MAX)
        };
        [scale(r), scale(g), scale(b), a]
    };
    match format {
        ImageFormat::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        ImageFormat::Gray => pixels.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        ImageFormat::GrayAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| premultiply([v, v, v, a]))
            .collect(),
        // The storage holds PNG images decoded to RGBA.
        _ => pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&rgba| premultiply(rgba))
            .collect(),
    }
}
