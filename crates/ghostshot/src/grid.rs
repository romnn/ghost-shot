//! A terminal screen as plain data: everything the renderer draws, with every color resolved.
//!
//! The grid is the seam between terminal emulation and pixels, so it holds no libghostty-vt types.

use std::rc::Rc;

/// A color without alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// How a cell's text is underlined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// One terminal cell with its colors resolved through the terminal's palette, and inverse and
/// invisible applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// The grapheme cluster the cell shows, empty for a blank cell.
    pub text: String,
    pub fg: Rgb,
    /// The cell's own background, `None` where the terminal's default background shows through.
    pub bg: Option<Rgb>,
    /// Whether the text and its decorations are drawn half transparent.
    pub faint: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub underline_color: Rgb,
    pub strikethrough: bool,
    pub overline: bool,
    /// Whether the cell's text spans this cell and the next.
    pub wide: bool,
    /// Whether this cell is the second half of a wide cell, drawn by the cell before it.
    pub spacer: bool,
}

/// Where an image is drawn relative to the cells, in drawing order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    BelowBackground,
    BelowText,
    AboveText,
}

/// One rectangle of a kitty graphics image, in the screen's pixels.
#[derive(Debug, Clone)]
pub struct Placement {
    pub layer: Layer,
    pub z: i32,
    /// The kitty image ID, which orders placements of equal layer and z.
    pub image_id: u32,
    /// The destination's top-left corner relative to the screen's, which can be negative.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub source: Source,
    /// The image, shared by all its placements.
    pub image: Rc<Image>,
}

/// The part of an image a placement shows, in image pixels.
#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// An image's pixels as unpremultiplied RGBA, row by row.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A terminal screen as the renderer needs it.
#[derive(Debug, Clone)]
pub struct Grid {
    /// The rows of cells, all of the same length.
    pub rows: Vec<Vec<Cell>>,
    /// The terminal's default background, which cells without their own show.
    pub background: Rgb,
    /// The images, in drawing order.
    pub placements: Vec<Placement>,
}

impl Grid {
    /// The number of columns up to the rightmost cell that draws anything: text, a background of
    /// its own or a line.
    pub fn used_columns(&self) -> usize {
        self.rows
            .iter()
            .filter_map(|row| {
                let col = row.iter().rposition(|cell| {
                    !(cell.text.is_empty() || cell.text == " ")
                        || cell.bg.is_some()
                        || cell.underline != Underline::None
                        || cell.strikethrough
                        || cell.overline
                })?;
                // A wide cell keeps its spacer.
                let span = if row.get(col)?.wide { 2 } else { 1 };
                Some(col + span)
            })
            .max()
            .unwrap_or(0)
    }

    /// Keeps only the first `cols` columns and `rows` rows.
    pub fn truncate(&mut self, cols: usize, rows: usize) {
        self.rows.truncate(rows);
        for row in &mut self.rows {
            row.truncate(cols);
        }
    }

    /// The number of columns.
    pub fn cols(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }
}
