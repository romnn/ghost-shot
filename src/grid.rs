//! Reads a libghostty-vt terminal's screen into plain data the renderer draws.

use libghostty_vt::Terminal;
use libghostty_vt::color::Rgb;
use libghostty_vt::kitty::graphics::ImageFormat;
use libghostty_vt::render::{
    CellIterator, ImageIterator, ImageLayer, ImageProtocol, RenderState, RowIterator,
};
use libghostty_vt::screen::CellWide;
use libghostty_vt::style::Underline;

/// One terminal cell with its colors resolved through the terminal's palette.
#[derive(Debug, Clone)]
pub struct Cell {
    /// The grapheme cluster the cell shows, empty for a blank cell.
    pub text: String,
    pub fg: Rgb,
    pub bg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// Whether the glyph spans this cell and the next.
    pub wide: bool,
    /// Whether this cell is the second half of a wide glyph, drawn by the cell before it.
    pub spacer: bool,
}

/// One rectangle of a kitty graphics image, in the screen's pixels.
#[derive(Debug, Clone)]
pub struct Placement {
    pub layer: ImageLayer,
    pub z: i32,
    /// The destination's top-left corner relative to the screen's, which can be negative.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// The part of the image shown, in image pixels.
    pub source: [u32; 4],
    pub image_width: u32,
    pub image_height: u32,
    /// The image's pixels as unpremultiplied RGBA, row by row.
    pub rgba: Vec<u8>,
}

/// A terminal screen as the renderer needs it.
#[derive(Debug, Clone)]
pub struct Grid {
    pub rows: Vec<Vec<Cell>>,
    pub background: Rgb,
    pub placements: Vec<Placement>,
}

impl Grid {
    /// Reads the active screen of `terminal`, whose cells are `cell` pixels in size.
    pub fn read(
        terminal: &Terminal<'_, '_>,
        cell: (u32, u32),
    ) -> Result<Self, libghostty_vt::Error> {
        let mut state = RenderState::new()?;
        let snapshot = state.update(terminal)?;
        let colors = snapshot.colors()?;

        // Cells
        let mut rows = Vec::new();
        let mut row_iterator = RowIterator::new()?;
        let mut cell_iterator = CellIterator::new()?;
        let mut row_it = row_iterator.update(&snapshot)?;
        while let Some(row) = row_it.next() {
            let mut cells = Vec::new();
            let mut cell_it = cell_iterator.update(row)?;
            while let Some(cell) = cell_it.next() {
                let style = cell.style()?;
                let wide = cell.raw_cell()?.wide()?;
                let mut fg = cell.fg_color()?.unwrap_or(colors.foreground);
                let mut bg = cell.bg_color()?.unwrap_or(colors.background);
                if style.inverse {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if style.faint {
                    fg = mix(fg, bg);
                }
                if style.invisible {
                    fg = bg;
                }
                cells.push(Cell {
                    text: cell.graphemes()?.into_iter().collect(),
                    fg,
                    bg,
                    bold: style.bold,
                    italic: style.italic,
                    underline: style.underline != Underline::None,
                    strikethrough: style.strikethrough,
                    wide: wide == CellWide::Wide,
                    spacer: matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead),
                });
            }
            rows.push(cells);
        }

        // Images, positioned by the render state and filled from the kitty image storage
        let graphics = terminal.kitty_graphics()?;
        let mut placements = Vec::new();
        let mut image_iterator = ImageIterator::new()?;
        let mut image_it = image_iterator.update(&snapshot)?;
        while let Some(entry) = image_it.next() {
            if !matches!(entry.protocol(), Ok(ImageProtocol::Kitty)) {
                continue;
            }
            let Some(image) = graphics.image(entry.image_id()?) else {
                continue;
            };
            let Some(pixels) = image.data()? else {
                continue;
            };
            let col = i64::from(entry.viewport_col()?);
            let row = i64::from(entry.viewport_row()?);
            let x = col * i64::from(cell.0) + i64::from(entry.cell_offset_x()?);
            let y = row * i64::from(cell.1) + i64::from(entry.cell_offset_y()?);
            placements.push(Placement {
                layer: entry.layer()?,
                z: entry.z()?,
                x: i32::try_from(x).unwrap_or(i32::MAX),
                y: i32::try_from(y).unwrap_or(i32::MAX),
                width: entry.pixel_width()?,
                height: entry.pixel_height()?,
                source: [
                    entry.source_x()?,
                    entry.source_y()?,
                    entry.source_width()?,
                    entry.source_height()?,
                ],
                image_width: image.width()?,
                image_height: image.height()?,
                rgba: to_rgba(image.format()?, pixels),
            });
        }
        // Iteration order is not drawing order.
        placements.sort_by_key(|placement| (placement.layer as i32, placement.z));

        Ok(Self {
            rows,
            background: colors.background,
            placements,
        })
    }

    /// The screen as text, one line per row without trailing blanks, as review-tui's QA `.txt`
    /// files write it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for row in &self.rows {
            let line: String = row
                .iter()
                .filter(|cell| !cell.spacer)
                .map(|cell| {
                    if cell.text.is_empty() {
                        " "
                    } else {
                        cell.text.as_str()
                    }
                })
                .collect();
            text.push_str(line.trim_end());
            text.push('\n');
        }
        text
    }
}

/// The color halfway between `a` and `b`, which is how a faint cell's foreground is drawn.
fn mix(a: Rgb, b: Rgb) -> Rgb {
    let half = |x: u8, y: u8| u8::try_from((u16::from(x) + u16::from(y)) / 2).unwrap_or(u8::MAX);
    Rgb {
        r: half(a.r, b.r),
        g: half(a.g, b.g),
        b: half(a.b, b.b),
    }
}

/// Converts decoded kitty image pixels to RGBA.
fn to_rgba(format: ImageFormat, pixels: &[u8]) -> Vec<u8> {
    match format {
        ImageFormat::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        ImageFormat::Gray => pixels.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        ImageFormat::GrayAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        // The storage always holds PNGs decoded to RGBA.
        _ => pixels.to_vec(),
    }
}
