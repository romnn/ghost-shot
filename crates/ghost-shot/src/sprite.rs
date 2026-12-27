//! Line art drawn to fill its cell exactly, as Ghostty draws it, so lines join across cells at any
//! line height: box drawing, block elements, braille and the powerline separators.
//!
//! The geometry follows Ghostty's `src/font/sprite/draw/`.

use tiny_skia::{FillRule, LineCap, Mask, PathBuilder, Stroke, Transform};

use crate::font::float;

/// The shapes that draw a line-art character in a cell, in the cell's pixels.
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub shapes: Vec<Shape>,
}

/// A part of a sprite; where parts overlap, a pixel takes the most coverage any gives it.
pub enum Shape {
    /// The pixels from `(x0, y0)` up to `(x1, y1)`, covered by `coverage` out of 255.
    Rect {
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
        coverage: u8,
    },
    /// A filled outline, anti-aliased.
    Path(tiny_skia::Path),
    /// A part of the outline before it, along the cell's edge.
    ///
    /// The SVG fills it without anti-aliasing, as it does the background of the cell beside it, so
    /// that the two meet at any size.
    Edge { x0: f32, y0: f32, x1: f32, y1: f32 },
}

impl Sprite {
    /// The cell's coverage, row by row.
    pub fn coverage(&self) -> Vec<u8> {
        let (Ok(width), Ok(height)) = (usize::try_from(self.width), usize::try_from(self.height))
        else {
            return Vec::new();
        };
        let mut alpha = vec![0; width * height];
        for shape in &self.shapes {
            match shape {
                &Shape::Rect {
                    x0,
                    y0,
                    x1,
                    y1,
                    coverage,
                } => {
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let at = usize::try_from(y)
                                .ok()
                                .zip(usize::try_from(x).ok())
                                .map(|(y, x)| y * width + x);
                            if let Some(pixel) = at.and_then(|at| alpha.get_mut(at)) {
                                *pixel = (*pixel).max(coverage);
                            }
                        }
                    }
                }
                Shape::Edge { .. } => {}
                Shape::Path(path) => {
                    let Some(mut mask) = Mask::new(self.width, self.height) else {
                        continue;
                    };
                    mask.fill_path(path, FillRule::Winding, true, Transform::identity());
                    for (pixel, &covered) in alpha.iter_mut().zip(mask.data()) {
                        *pixel = (*pixel).max(covered);
                    }
                }
            }
        }
        alpha
    }
}

/// Draws `ch` in a cell of `width` by `height` pixels with light lines `thickness` pixels thick,
/// or returns `None` when `ch` is not line art.
pub fn draw(ch: char, width: u32, height: u32, thickness: u32) -> Option<Sprite> {
    let painter: fn(&mut Canvas, char) = match ch {
        '\u{2500}'..='\u{257F}' => Canvas::box_drawing,
        '\u{2580}'..='\u{259F}' => Canvas::block,
        '\u{2800}'..='\u{28FF}' => Canvas::braille,
        '\u{E0B0}'..='\u{E0BF}' => Canvas::powerline,
        _ => return None,
    };
    let mut canvas = Canvas {
        width,
        height,
        thickness,
        shapes: Vec::new(),
    };
    painter(&mut canvas, ch);
    let Canvas { shapes, .. } = canvas;
    Some(Sprite {
        width,
        height,
        shapes,
    })
}

/// The style of one of the four lines from a cell's edge to its center.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Nothing,
    Light,
    Heavy,
    Double,
}

/// The lines from each edge of a cell to its center.
#[derive(Debug, Clone, Copy)]
struct Lines {
    up: Line,
    right: Line,
    down: Line,
    left: Line,
}

/// Coverage values for the shade characters.
const LIGHT_SHADE: u8 = 0x40;
const MEDIUM_SHADE: u8 = 0x80;
const DARK_SHADE: u8 = 0xc0;
const FULL: u8 = 0xff;

struct Canvas {
    width: u32,
    height: u32,
    thickness: u32,
    shapes: Vec<Shape>,
}

impl Canvas {
    fn box_drawing(&mut self, ch: char) {
        let light = self.thickness;
        let heavy = 2 * light;
        match ch {
            '\u{2504}' => self.dash_horizontal(3, light, light.max(4)),
            '\u{2505}' => self.dash_horizontal(3, heavy, light.max(4)),
            '\u{2506}' => self.dash_vertical(3, light, light.max(4)),
            '\u{2507}' => self.dash_vertical(3, heavy, light.max(4)),
            '\u{2508}' => self.dash_horizontal(4, light, light.max(4)),
            '\u{2509}' => self.dash_horizontal(4, heavy, light.max(4)),
            '\u{250A}' => self.dash_vertical(4, light, light.max(4)),
            '\u{250B}' => self.dash_vertical(4, heavy, light.max(4)),
            '\u{254C}' => self.dash_horizontal(2, light, light),
            '\u{254D}' => self.dash_horizontal(2, heavy, heavy),
            '\u{254E}' => self.dash_vertical(2, light, heavy),
            '\u{254F}' => self.dash_vertical(2, heavy, heavy),
            '\u{256D}'..='\u{2570}' => self.arc(ch),
            '\u{2571}' => self.diagonal(true),
            '\u{2572}' => self.diagonal(false),
            '\u{2573}' => {
                self.diagonal(true);
                self.diagonal(false);
            }
            _ => {
                if let Some(lines) = lines(ch) {
                    self.lines(lines);
                }
            }
        }
    }

    /// Draws lines from the edges to the center, joined the way Ghostty joins them.
    fn lines(&mut self, lines: Lines) {
        use Line::Double;

        let Lines {
            up,
            right,
            down,
            left,
        } = lines;
        let (width, height) = (self.width, self.height);
        let light = self.thickness;
        let h = Offsets::across(height, light);
        let v = Offsets::across(width, light);

        // Where each line stops at the center, so that it covers the lines it crosses.
        let up_bottom = center_stop(
            [left, right],
            [up, down],
            [h.heavy_end, h.double_end, h.light_end, h.light_start],
        );
        let down_top = center_stop(
            [left, right],
            [up, down],
            [h.heavy_start, h.double_start, h.light_start, h.light_end],
        );
        let left_right = center_stop(
            [up, down],
            [left, right],
            [v.heavy_end, v.double_end, v.light_end, v.light_start],
        );
        let right_left = center_stop(
            [up, down],
            [left, right],
            [v.heavy_start, v.double_start, v.light_start, v.light_end],
        );
        // A double line meeting another double line stops at its inner stroke instead.
        let meet = |other: Line, inner: u32, stop: u32| if other == Double { inner } else { stop };

        match up {
            Line::Nothing => {}
            Line::Light => self.fill(v.light_start, 0, v.light_end, up_bottom, FULL),
            Line::Heavy => self.fill(v.heavy_start, 0, v.heavy_end, up_bottom, FULL),
            Line::Double => {
                let left_bottom = meet(left, h.light_start, up_bottom);
                let right_bottom = meet(right, h.light_start, up_bottom);
                self.fill(v.double_start, 0, v.light_start, left_bottom, FULL);
                self.fill(v.light_end, 0, v.double_end, right_bottom, FULL);
            }
        }
        match right {
            Line::Nothing => {}
            Line::Light => self.fill(right_left, h.light_start, width, h.light_end, FULL),
            Line::Heavy => self.fill(right_left, h.heavy_start, width, h.heavy_end, FULL),
            Line::Double => {
                let top_left = meet(up, v.light_end, right_left);
                let bottom_left = meet(down, v.light_end, right_left);
                self.fill(top_left, h.double_start, width, h.light_start, FULL);
                self.fill(bottom_left, h.light_end, width, h.double_end, FULL);
            }
        }
        match down {
            Line::Nothing => {}
            Line::Light => self.fill(v.light_start, down_top, v.light_end, height, FULL),
            Line::Heavy => self.fill(v.heavy_start, down_top, v.heavy_end, height, FULL),
            Line::Double => {
                let left_top = meet(left, h.light_end, down_top);
                let right_top = meet(right, h.light_end, down_top);
                self.fill(v.double_start, left_top, v.light_start, height, FULL);
                self.fill(v.light_end, right_top, v.double_end, height, FULL);
            }
        }
        match left {
            Line::Nothing => {}
            Line::Light => self.fill(0, h.light_start, left_right, h.light_end, FULL),
            Line::Heavy => self.fill(0, h.heavy_start, left_right, h.heavy_end, FULL),
            Line::Double => {
                let top_right = meet(up, v.light_start, left_right);
                let bottom_right = meet(down, v.light_start, left_right);
                self.fill(0, h.double_start, top_right, h.light_start, FULL);
                self.fill(0, h.light_end, bottom_right, h.double_end, FULL);
            }
        }
    }

    /// Draws `count` dashes that tile into an even dashed line, with half a gap at either end.
    fn dash_horizontal(&mut self, count: u32, thickness: u32, gap: u32) {
        if self.width < 2 * count {
            self.lines(lines_of(Line::Nothing, Line::Light));
            return;
        }
        let gap = gap.min(self.width / (2 * count));
        let dashes = self.width - count * gap;
        let (dash, mut extra) = (dashes / count, dashes % count);
        let y = self.height.saturating_sub(thickness) / 2;
        let mut x = gap / 2;
        for _ in 0..count {
            // The pixels left over widen the first dashes, where they show less than in gaps.
            let end = x + dash + u32::from(extra > 0);
            extra = extra.saturating_sub(1);
            self.fill(x, y, end, y + thickness, FULL);
            x = end + gap;
        }
    }

    /// Draws `count` dashes that tile into an even dashed line, with a whole gap at the bottom.
    fn dash_vertical(&mut self, count: u32, thickness: u32, gap: u32) {
        if self.height < 2 * count {
            self.lines(lines_of(Line::Light, Line::Nothing));
            return;
        }
        let gap = gap.min(self.height / (2 * count));
        let dashes = self.height - count * gap;
        let (dash, mut extra) = (dashes / count, dashes % count);
        let x = self.width.saturating_sub(thickness) / 2;
        let mut y = 0;
        for _ in 0..count {
            let end = y + dash + u32::from(extra > 0);
            extra = extra.saturating_sub(1);
            self.fill(x, y, x + thickness, end, FULL);
            y = end + gap;
        }
    }

    /// Draws a rounded corner, `╭╮╯╰`, joining the light lines of its two edges.
    fn arc(&mut self, ch: char) {
        let (width, height) = (float(self.width), float(self.height));
        let thickness = float(self.thickness);
        let center_x = float(self.width.saturating_sub(self.thickness) / 2) + thickness / 2.0;
        let center_y = float(self.height.saturating_sub(self.thickness) / 2) + thickness / 2.0;
        let radius = width.min(height) / 2.0;
        // How far the curve's inner control points sit from the center, relative to the radius.
        let control = 0.25 * radius;
        // The vertical edge the arc starts from and the horizontal edge it ends at.
        let (edge_y, toward_y) = match ch {
            '\u{256D}' | '\u{256E}' => (height, 1.0),
            _ => (0.0, -1.0),
        };
        let (edge_x, toward_x) = match ch {
            '\u{256D}' | '\u{2570}' => (width, 1.0),
            _ => (0.0, -1.0),
        };
        let mut path = PathBuilder::new();
        path.move_to(center_x, edge_y);
        path.line_to(center_x, center_y + toward_y * radius);
        path.cubic_to(
            center_x,
            center_y + toward_y * control,
            center_x + toward_x * control,
            center_y,
            center_x + toward_x * radius,
            center_y,
        );
        path.line_to(edge_x, center_y);
        if let Some(path) = path.finish() {
            self.stroke(&path, thickness);
        }
    }

    /// Draws a light diagonal from corner to corner, `╱` when `rising` and `╲` otherwise.
    fn diagonal(&mut self, rising: bool) {
        let (width, height) = (float(self.width), float(self.height));
        // Overshooting the corners by half a pixel along the line keeps diagonals in adjacent
        // cells joined.
        let slope_x = (width / height).min(1.0);
        let slope_y = (height / width).min(1.0);
        let (start_y, end_y) = if rising {
            (height + 0.5 * slope_y, -0.5 * slope_y)
        } else {
            (-0.5 * slope_y, height + 0.5 * slope_y)
        };
        let mut path = PathBuilder::new();
        path.move_to(-0.5 * slope_x, start_y);
        path.line_to(width + 0.5 * slope_x, end_y);
        if let Some(path) = path.finish() {
            self.stroke(&path, float(self.thickness));
        }
    }

    /// Draws a block element: part of the cell filled, a shade, or quadrants.
    fn block(&mut self, ch: char) {
        let (width, height) = (self.width, self.height);
        // A block of a fraction of the cell's width and height, against the given edges.
        let mut part = |right: bool, bottom: bool, fraction_x: f32, fraction_y: f32| {
            let w = scale(width, fraction_x);
            let h = scale(height, fraction_y);
            let x = if right { width - w } else { 0 };
            let y = if bottom { height - h } else { 0 };
            self.fill(x, y, x + w, y + h, FULL);
        };
        match ch {
            '\u{2580}' => part(false, false, 1.0, 0.5),
            '\u{2581}'..='\u{2587}' => {
                let eighths = u32::from(ch) - 0x2580;
                part(false, true, 1.0, eighths_fraction(eighths));
            }
            '\u{2588}' => part(false, false, 1.0, 1.0),
            '\u{2589}'..='\u{258F}' => {
                let eighths = 0x2590 - u32::from(ch);
                part(false, false, eighths_fraction(eighths), 1.0);
            }
            '\u{2590}' => part(true, false, 0.5, 1.0),
            '\u{2591}' => self.fill(0, 0, width, height, LIGHT_SHADE),
            '\u{2592}' => self.fill(0, 0, width, height, MEDIUM_SHADE),
            '\u{2593}' => self.fill(0, 0, width, height, DARK_SHADE),
            '\u{2594}' => part(false, false, 1.0, 0.125),
            '\u{2595}' => part(true, false, 0.125, 1.0),
            _ => {
                // Quadrants as bits: top left, top right, bottom left, bottom right.
                let quadrants: u8 = match ch {
                    '\u{2596}' => 0b0010,
                    '\u{2597}' => 0b0001,
                    '\u{2598}' => 0b1000,
                    '\u{2599}' => 0b1011,
                    '\u{259A}' => 0b1001,
                    '\u{259B}' => 0b1110,
                    '\u{259C}' => 0b1101,
                    '\u{259D}' => 0b0100,
                    '\u{259E}' => 0b0110,
                    _ => 0b0111,
                };
                // The halves meet at the same pixel from both sides, so quadrants tile.
                let (left_end, top_end) = (scale(width, 0.5), scale(height, 0.5));
                let (right_start, bottom_start) =
                    (width - scale(width, 0.5), height - scale(height, 0.5));
                for (bit, (x0, y0, x1, y1)) in [
                    (0b1000, (0, 0, left_end, top_end)),
                    (0b0100, (right_start, 0, width, top_end)),
                    (0b0010, (0, bottom_start, left_end, height)),
                    (0b0001, (right_start, bottom_start, width, height)),
                ] {
                    if quadrants & bit != 0 {
                        self.fill(x0, y0, x1, y1, FULL);
                    }
                }
            }
        }
    }

    /// Draws a braille pattern's dots as squares, spaced as evenly as the cell allows.
    fn braille(&mut self, ch: char) {
        let (width, height) = (self.width, self.height);
        let mut dot = (width / 4).min(height / 8);
        let mut x_spacing = width / 4;
        let mut y_spacing = height / 8;
        let mut x_margin = x_spacing / 2;
        let mut y_margin = y_spacing / 2;
        let mut x_left = width.saturating_sub(2 * x_margin + x_spacing + 2 * dot);
        let mut y_left = height.saturating_sub(2 * y_margin + 3 * y_spacing + 4 * dot);

        // Hand out the leftover pixels: first a visible dot, then margins, spacing, margins
        // again and finally bigger dots.
        if x_left >= 2 && y_left >= 4 && dot == 0 {
            dot += 1;
            x_left -= 2;
            y_left -= 4;
        }
        if x_left >= 2 && x_margin == 0 {
            x_margin = 1;
            x_left -= 2;
        }
        if y_left >= 2 && y_margin == 0 {
            y_margin = 1;
            y_left -= 2;
        }
        if x_left >= 1 {
            x_spacing += 1;
            x_left -= 1;
        }
        if y_left >= 3 {
            y_spacing += 1;
            y_left -= 3;
        }
        if x_left >= 2 {
            x_margin += 1;
            x_left -= 2;
        }
        if y_left >= 2 {
            y_margin += 1;
            y_left -= 2;
        }
        if x_left >= 2 && y_left >= 4 {
            dot += 1;
        }

        let xs = [x_margin, x_margin + dot + x_spacing];
        let ys = [0, 1, 2, 3].map(|row| y_margin + row * (dot + y_spacing));
        // Unicode numbers the dots down the left column, down the right, then the bottom row.
        let dots = [
            (0, 0),
            (0, 1),
            (0, 2),
            (1, 0),
            (1, 1),
            (1, 2),
            (0, 3),
            (1, 3),
        ];
        let pattern = u32::from(ch) - 0x2800;
        for (bit, (col, row)) in dots.into_iter().enumerate() {
            if pattern & 1 << bit == 0 {
                continue;
            }
            let (Some(&x), Some(&y)) = (xs.get(col), ys.get(row)) else {
                continue;
            };
            self.fill(x, y, x + dot, y + dot, FULL);
        }
    }

    /// Draws a powerline separator: a triangle or half circle on the left or right edge, or a
    /// diagonal across the cell, each as a solid shape or a line.
    fn powerline(&mut self, ch: char) {
        let (width, height) = (float(self.width), float(self.height));
        // Whether a triangle stands on the right edge, and how far down its tip on the other is.
        let (right, tip) = match ch {
            '\u{E0B0}' | '\u{E0B1}' => (false, height / 2.0),
            '\u{E0B2}' | '\u{E0B3}' => (true, height / 2.0),
            '\u{E0B4}'..='\u{E0B7}' => return self.half_circle(ch),
            '\u{E0B8}' => (false, height),
            '\u{E0BA}' => (true, height),
            '\u{E0BC}' => (false, 0.0),
            '\u{E0BE}' => (true, 0.0),
            '\u{E0B9}' | '\u{E0BF}' => return self.diagonal(false),
            _ => return self.diagonal(true),
        };
        let edge = if right { width } else { 0.0 };
        let mut path = PathBuilder::new();
        path.move_to(edge, 0.0);
        path.line_to(width - edge, tip);
        path.line_to(edge, height);
        if matches!(ch, '\u{E0B1}' | '\u{E0B3}') {
            self.powerline_line(path);
        } else {
            self.powerline_shape(path, right, width / 4.0, tip / 4.0, (height - tip) / 4.0);
        }
    }

    /// Draws a half circle on the left edge, or on the right edge for U+E0B6 and U+E0B7, solid or
    /// as a line within the solid one's edge.
    fn half_circle(&mut self, ch: char) {
        let (width, height) = (float(self.width), float(self.height));
        let right = matches!(ch, '\u{E0B6}' | '\u{E0B7}');
        let solid = matches!(ch, '\u{E0B4}' | '\u{E0B6}');
        let inset = if solid {
            0.0
        } else {
            float(self.thickness) / 2.0
        };
        // The cell's width, or less where that would be more than half of its height.
        let radius = width.min(height / 2.0);
        let reach = radius - inset;
        // The control point distance that makes a cubic Bézier approximate a quarter circle.
        let control = reach * 0.552_284_8;
        let x = |distance: f32| if right { width - distance } else { distance };
        let (top, upper) = (inset, radius);
        let (lower, bottom) = (height - radius, height - inset);
        let mut path = PathBuilder::new();
        path.move_to(x(0.0), top);
        path.cubic_to(x(control), top, x(reach), upper - control, x(reach), upper);
        path.line_to(x(reach), lower);
        path.cubic_to(
            x(reach),
            lower + control,
            x(control),
            bottom,
            x(0.0),
            bottom,
        );
        if solid {
            // How far the circle has bent away from the cell's top a quarter of its radius in.
            let bend = radius * (1.0 - (15.0_f32 / 16.0).sqrt());
            self.powerline_shape(path, right, radius / 4.0, bend, bend);
        } else {
            self.powerline_line(path);
        }
    }

    /// Fills a powerline shape on the left or right edge of the cell.
    ///
    /// `inwards` from that edge, the shape is `above` and `below` short of the cell's height.
    fn powerline_shape(
        &mut self,
        mut path: PathBuilder,
        right: bool,
        inwards: f32,
        above: f32,
        below: f32,
    ) {
        path.close();
        if let Some(path) = path.finish() {
            self.fill_path(&path);
        }
        let (width, height) = (float(self.width), float(self.height));
        let x0 = if right { width - inwards } else { 0.0 };
        self.shapes.push(Shape::Edge {
            x0,
            y0: above,
            x1: x0 + inwards,
            y1: height - below,
        });
    }

    fn powerline_line(&mut self, path: PathBuilder) {
        if let Some(path) = path.finish() {
            self.stroke(&path, float(self.thickness));
        }
    }

    /// Covers the pixels from `(x0, y0)` up to `(x1, y1)` with at least `value`.
    fn fill(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, value: u8) {
        let (x1, y1) = (x1.min(self.width), y1.min(self.height));
        if x0 < x1 && y0 < y1 {
            self.shapes.push(Shape::Rect {
                x0,
                y0,
                x1,
                y1,
                coverage: value,
            });
        }
    }

    fn stroke(&mut self, path: &tiny_skia::Path, width: f32) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Butt,
            ..Stroke::default()
        };
        if let Some(outline) = path.stroke(&stroke, 1.0) {
            self.fill_path(&outline);
        }
    }

    fn fill_path(&mut self, path: &tiny_skia::Path) {
        self.shapes.push(Shape::Path(path.clone()));
    }
}

/// Where light, heavy and double strokes centered across a cell's height or width start and end.
///
/// A double stroke is two light ones a light stroke's width apart, so its outer edges are a light
/// width beyond the light stroke's.
struct Offsets {
    light_start: u32,
    light_end: u32,
    heavy_start: u32,
    heavy_end: u32,
    double_start: u32,
    double_end: u32,
}

impl Offsets {
    fn across(size: u32, light: u32) -> Self {
        let heavy = 2 * light;
        let light_start = size.saturating_sub(light) / 2;
        let heavy_start = size.saturating_sub(heavy) / 2;
        Self {
            light_start,
            light_end: light_start + light,
            heavy_start,
            heavy_end: heavy_start + heavy,
            double_start: light_start.saturating_sub(light),
            double_end: light_start + 2 * light,
        }
    }
}

/// Where a line from one edge stops at the center, given the lines `across` it and the two lines
/// `along` its axis, its own included.
///
/// `stops` are the stops for a heavy, a double and a light line across it, and for lines across
/// that only meet it from one side, where it ends at the near edge of theirs.
fn center_stop(across: [Line; 2], along: [Line; 2], stops: [u32; 4]) -> u32 {
    use Line::{Double, Heavy, Nothing};

    let [first, second] = across;
    let [this, other] = along;
    let [heavy, double, light, near] = stops;
    if first == Heavy || second == Heavy {
        heavy
    } else if first != second || this == other {
        if first == Double || second == Double {
            double
        } else {
            light
        }
    } else if first == Nothing && second == Nothing {
        light
    } else {
        near
    }
}

/// The lines of a box-drawing character made only of lines from the edges to the center, as
/// `[up, right, down, left]`.
#[expect(
    clippy::too_many_lines,
    reason = "a lookup table with one line per character reads best in Unicode order"
)]
fn lines(ch: char) -> Option<Lines> {
    use Line::{Double as D, Heavy as H, Light as L, Nothing as N};

    let [up, right, down, left] = match ch {
        '\u{2500}' => [N, L, N, L],
        '\u{2501}' => [N, H, N, H],
        '\u{2502}' => [L, N, L, N],
        '\u{2503}' => [H, N, H, N],
        '\u{250C}' => [N, L, L, N],
        '\u{250D}' => [N, H, L, N],
        '\u{250E}' => [N, L, H, N],
        '\u{250F}' => [N, H, H, N],
        '\u{2510}' => [N, N, L, L],
        '\u{2511}' => [N, N, L, H],
        '\u{2512}' => [N, N, H, L],
        '\u{2513}' => [N, N, H, H],
        '\u{2514}' => [L, L, N, N],
        '\u{2515}' => [L, H, N, N],
        '\u{2516}' => [H, L, N, N],
        '\u{2517}' => [H, H, N, N],
        '\u{2518}' => [L, N, N, L],
        '\u{2519}' => [L, N, N, H],
        '\u{251A}' => [H, N, N, L],
        '\u{251B}' => [H, N, N, H],
        '\u{251C}' => [L, L, L, N],
        '\u{251D}' => [L, H, L, N],
        '\u{251E}' => [H, L, L, N],
        '\u{251F}' => [L, L, H, N],
        '\u{2520}' => [H, L, H, N],
        '\u{2521}' => [H, H, L, N],
        '\u{2522}' => [L, H, H, N],
        '\u{2523}' => [H, H, H, N],
        '\u{2524}' => [L, N, L, L],
        '\u{2525}' => [L, N, L, H],
        '\u{2526}' => [H, N, L, L],
        '\u{2527}' => [L, N, H, L],
        '\u{2528}' => [H, N, H, L],
        '\u{2529}' => [H, N, L, H],
        '\u{252A}' => [L, N, H, H],
        '\u{252B}' => [H, N, H, H],
        '\u{252C}' => [N, L, L, L],
        '\u{252D}' => [N, L, L, H],
        '\u{252E}' => [N, H, L, L],
        '\u{252F}' => [N, H, L, H],
        '\u{2530}' => [N, L, H, L],
        '\u{2531}' => [N, L, H, H],
        '\u{2532}' => [N, H, H, L],
        '\u{2533}' => [N, H, H, H],
        '\u{2534}' => [L, L, N, L],
        '\u{2535}' => [L, L, N, H],
        '\u{2536}' => [L, H, N, L],
        '\u{2537}' => [L, H, N, H],
        '\u{2538}' => [H, L, N, L],
        '\u{2539}' => [H, L, N, H],
        '\u{253A}' => [H, H, N, L],
        '\u{253B}' => [H, H, N, H],
        '\u{253C}' => [L, L, L, L],
        '\u{253D}' => [L, L, L, H],
        '\u{253E}' => [L, H, L, L],
        '\u{253F}' => [L, H, L, H],
        '\u{2540}' => [H, L, L, L],
        '\u{2541}' => [L, L, H, L],
        '\u{2542}' => [H, L, H, L],
        '\u{2543}' => [H, L, L, H],
        '\u{2544}' => [H, H, L, L],
        '\u{2545}' => [L, L, H, H],
        '\u{2546}' => [L, H, H, L],
        '\u{2547}' => [H, H, L, H],
        '\u{2548}' => [L, H, H, H],
        '\u{2549}' => [H, L, H, H],
        '\u{254A}' => [H, H, H, L],
        '\u{254B}' => [H, H, H, H],
        '\u{2550}' => [N, D, N, D],
        '\u{2551}' => [D, N, D, N],
        '\u{2552}' => [N, D, L, N],
        '\u{2553}' => [N, L, D, N],
        '\u{2554}' => [N, D, D, N],
        '\u{2555}' => [N, N, L, D],
        '\u{2556}' => [N, N, D, L],
        '\u{2557}' => [N, N, D, D],
        '\u{2558}' => [L, D, N, N],
        '\u{2559}' => [D, L, N, N],
        '\u{255A}' => [D, D, N, N],
        '\u{255B}' => [L, N, N, D],
        '\u{255C}' => [D, N, N, L],
        '\u{255D}' => [D, N, N, D],
        '\u{255E}' => [L, D, L, N],
        '\u{255F}' => [D, L, D, N],
        '\u{2560}' => [D, D, D, N],
        '\u{2561}' => [L, N, L, D],
        '\u{2562}' => [D, N, D, L],
        '\u{2563}' => [D, N, D, D],
        '\u{2564}' => [N, D, L, D],
        '\u{2565}' => [N, L, D, L],
        '\u{2566}' => [N, D, D, D],
        '\u{2567}' => [L, D, N, D],
        '\u{2568}' => [D, L, N, L],
        '\u{2569}' => [D, D, N, D],
        '\u{256A}' => [L, D, L, D],
        '\u{256B}' => [D, L, D, L],
        '\u{256C}' => [D, D, D, D],
        '\u{2574}' => [N, N, N, L],
        '\u{2575}' => [L, N, N, N],
        '\u{2576}' => [N, L, N, N],
        '\u{2577}' => [N, N, L, N],
        '\u{2578}' => [N, N, N, H],
        '\u{2579}' => [H, N, N, N],
        '\u{257A}' => [N, H, N, N],
        '\u{257B}' => [N, N, H, N],
        '\u{257C}' => [N, H, N, L],
        '\u{257D}' => [L, N, H, N],
        '\u{257E}' => [N, L, N, H],
        '\u{257F}' => [H, N, L, N],
        _ => return None,
    };
    Some(Lines {
        up,
        right,
        down,
        left,
    })
}

/// A straight line through the cell: `vertical` up and down, `horizontal` left and right.
fn lines_of(vertical: Line, horizontal: Line) -> Lines {
    Lines {
        up: vertical,
        right: horizontal,
        down: vertical,
        left: horizontal,
    }
}

fn eighths_fraction(eighths: u32) -> f32 {
    float(eighths) / 8.0
}

/// `fraction` of `size` pixels, rounded to a whole pixel.
fn scale(size: u32, fraction: f32) -> u32 {
    u32::try_from(crate::font::round(float(size) * fraction)).unwrap_or(0)
}
