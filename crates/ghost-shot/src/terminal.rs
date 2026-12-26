//! The libghostty-vt terminal: the only module that touches libghostty-vt.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use color_eyre::eyre::{self, WrapErr as _};
use libghostty_vt::key::{self, Mods, OptionAsAlt};
use libghostty_vt::kitty::graphics::ImageFormat;
use libghostty_vt::mode::Mode;
use libghostty_vt::render::{
    CellIterator, Colors as RenderColors, ImageIterator, ImageLayer, ImageProtocol, RenderState,
    RowIterator, Snapshot,
};
use libghostty_vt::report::{ColorScheme, SizeReportSize};
use libghostty_vt::screen::CellWide;
use libghostty_vt::style::{StyleColor, Underline as GhosttyUnderline};
use libghostty_vt::{color, sys};

use crate::cli::Size;
use crate::grid::{Cell, Grid, Image, Layer, Placement, Rgb, Source, Underline};

/// The most memory kitty images may take, Ghostty's default; an image larger than ghost-shot draws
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

/// A kitty image's pixels: its ID and the generation, which changes whenever they may.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ImageKey {
    id: u32,
    generation: u64,
}

/// The cursor's position, counted from 0, and whether it waits at the right margin.
#[cfg(any(fuzzing, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
    pub pending_wrap: bool,
}

/// A terminal of a fixed size in cells and pixels, with kitty graphics on.
pub struct Terminal {
    inner: libghostty_vt::Terminal<'static, 'static>,
    size: Size,
    cell_width: u32,
    cell_height: u32,
    /// Ghostty's palette, which each theme's entries replace.
    palette: color::Palette,
    /// The replies to the program's queries, not yet sent to it.
    replies: Rc<RefCell<Vec<u8>>>,
    /// The kitty images of the last snapshot by ID and generation, which change with their
    /// pixels, so later snapshots share the pixels instead of copying them again.
    images: RefCell<HashMap<ImageKey, Rc<Image>>>,
}

impl Terminal {
    /// Creates a terminal for recorded output, where a line feed also returns to the first column,
    /// as output recorded with bare line feeds expects, until the output itself turns that mode
    /// off.
    pub fn recorded(size: Size, setup: &Setup) -> eyre::Result<Self> {
        let mut terminal = Self::new(size, setup)?;
        terminal.inner.set_default_mode(Mode::LINEFEED, true)?;
        Ok(terminal)
    }

    /// Creates a terminal for a running program, answering its queries as Ghostty does, such as
    /// for the cursor position, the size in cells and pixels, the modes, colors and the color
    /// scheme, for [`Terminal::take_replies`] to collect; `term` is the terminfo name it reports.
    pub fn running(size: Size, setup: &Setup, term: &str) -> eyre::Result<Self> {
        let mut terminal = Self::new(size, setup)?;
        let replies = Rc::clone(&terminal.replies);
        terminal.inner.on_pty_write(move |_, bytes| {
            replies.borrow_mut().extend_from_slice(bytes);
        })?;
        let report = SizeReportSize {
            rows: size.rows,
            columns: size.cols,
            cell_width: setup.cell_width,
            cell_height: setup.cell_height,
        };
        terminal.inner.on_size(move |_| Some(report))?;
        let background = ghostty_rgb(setup.colors.background);
        // Ghostty's own rule for a light background.
        let scheme = if background.perceived_luminance() > 0.5 {
            ColorScheme::Light
        } else {
            ColorScheme::Dark
        };
        terminal.inner.on_color_scheme(move |_| Some(scheme))?;
        terminal.inner.set_terminfo_name(term)?;
        Ok(terminal)
    }

    fn new(size: Size, setup: &Setup) -> eyre::Result<Self> {
        register_png_decoder()?;
        let Size { cols, rows } = size;
        let Setup {
            cell_width,
            cell_height,
            colors,
        } = *setup;
        let mut inner = libghostty_vt::Terminal::new(cols, rows)?;
        // Images have no size in cells without the cells' size in pixels.
        inner.resize(cols, rows, cell_width, cell_height)?;
        inner.set_kitty_image_storage_limit(Some(IMAGE_STORAGE_LIMIT))?;
        // A screenshot shows only the screen, so nothing scrolled off it needs keeping; a limit
        // of no bytes turns scrollback off, while one of no lines still keeps a page.
        inner.set_scrollback_max_bytes(Some(0))?;
        // Ghostty's app groups the characters of an emoji sequence into one cell by default.
        inner.set_default_mode(Mode::GRAPHEME_CLUSTER, true)?;
        let palette = inner.default_color_palette()?;
        let mut terminal = Self {
            inner,
            size,
            cell_width,
            cell_height,
            palette,
            replies: Rc::default(),
            images: RefCell::default(),
        };
        terminal.set_colors(&colors)?;
        Ok(terminal)
    }

    /// Sets the default colors and the palette, keeping any the program set itself.
    pub fn set_colors(&mut self, colors: &Colors) -> eyre::Result<()> {
        let Colors {
            foreground,
            background,
            palette,
        } = *colors;
        // The render state reports default colors only once both are set.
        self.inner
            .set_default_fg_color(Some(ghostty_rgb(foreground)))?;
        self.inner
            .set_default_bg_color(Some(ghostty_rgb(background)))?;
        let mut defaults = self.palette;
        for (index, color) in (0..=u8::MAX).zip(palette) {
            if let Some(color) = color {
                defaults.set(color::PaletteIndex(index), ghostty_rgb(color));
            }
        }
        self.inner.set_default_color_palette(Some(defaults))?;
        Ok(())
    }

    /// The replies to the program's queries since the last call.
    pub fn take_replies(&self) -> Vec<u8> {
        std::mem::take(&mut *self.replies.borrow_mut())
    }

    /// Whether the program holds the screen in a synchronized update, drawn only once it ends.
    pub fn held(&self) -> eyre::Result<bool> {
        Ok(self.inner.mode(Mode::SYNC_OUTPUT)?)
    }

    /// The bytes a press of `key` sends, encoded for the modes the program turned on, such as
    /// application cursor keys or the kitty keyboard protocol.
    pub fn encode_key(&self, key: &KeyPress) -> eyre::Result<Vec<u8>> {
        let KeyCode { key: code, text } = key_code(&key.name)
            .ok_or_else(|| eyre::eyre!("ghost-shot knows no key named {}", key.name))?;
        let mut mods = Mods::empty();
        mods.set(Mods::CTRL, key.ctrl);
        mods.set(Mods::ALT, key.alt);
        // An upper-case letter is typed with Shift.
        let upper = text.is_some_and(char::is_uppercase);
        mods.set(Mods::SHIFT, key.shift || upper);
        let mut event = key::Event::new()?;
        event
            .set_action(key::Action::Press)
            .set_key(code)
            .set_mods(mods);
        if let Some(text) = text {
            event.set_unshifted_codepoint(text.to_ascii_lowercase());
            // The encoder works from the typed text whatever modifiers are held.
            let typed = if key.shift {
                text.to_ascii_uppercase()
            } else {
                text
            };
            event.set_utf8(Some(typed.to_string()));
        }
        let mut encoder = key::Encoder::new()?;
        encoder.set_options_from_terminal(&self.inner);
        // On macOS, the encoder would take Alt for the Option key, which types other characters.
        encoder.set_macos_option_as_alt(OptionAsAlt::True);
        let mut bytes = Vec::new();
        encoder.encode_to_vec(&event, &mut bytes)?;
        Ok(bytes)
    }

    /// Feeds a program's output to the terminal.
    pub fn write(&mut self, bytes: &[u8]) {
        self.inner.vt_write(bytes);
    }

    /// The cursor's column, counted from 0.
    pub fn cursor_column(&self) -> eyre::Result<u16> {
        Ok(self.inner.cursor_x()?)
    }

    /// Where the cursor is, and whether it waits at the right margin for the next character to
    /// wrap.
    #[cfg(any(fuzzing, test))]
    pub fn cursor(&self) -> eyre::Result<Cursor> {
        Ok(Cursor {
            col: self.inner.cursor_x()?,
            row: self.inner.cursor_y()?,
            pending_wrap: self.inner.is_cursor_pending_wrap()?,
        })
    }

    /// Whether erasing now paints a background color of its own.
    pub fn erases_in_color(&self) -> eyre::Result<bool> {
        Ok(self.inner.cursor_style()?.bg_color != StyleColor::None)
    }

    /// Whether the output changed the terminal's size, as DECCOLM switches to 132 columns.
    pub fn resized(&self) -> eyre::Result<bool> {
        Ok(self.inner.cols()? != self.size.cols || self.inner.rows()? != self.size.rows)
    }

    /// The cells of the visible screen, without its images.
    pub fn rows(&self) -> eyre::Result<Vec<Vec<Cell>>> {
        let mut state = RenderState::new()?;
        let snapshot = state.update(&self.inner)?;
        rows(&snapshot, &snapshot.colors()?)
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
        let mut previous = self.images.take();
        let mut images: HashMap<ImageKey, Rc<Image>> = HashMap::new();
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
            let key = ImageKey {
                id,
                generation: entry.image_generation()?,
            };
            let image = if let Some(image) = images.get(&key) {
                Rc::clone(image)
            } else {
                let image = if let Some(image) = previous.remove(&key) {
                    image
                } else {
                    let Some(stored) = graphics.image(id) else {
                        continue;
                    };
                    let Some(pixels) = stored.data()? else {
                        continue;
                    };
                    let (width, height) = (stored.width()?, stored.height()?);
                    // Checked before the pixels are expanded to RGBA.
                    if u64::from(width) * u64::from(height) > pixels_left {
                        eyre::bail!("the kitty images are more pixels than ghost-shot draws");
                    }
                    Rc::new(Image {
                        width,
                        height,
                        rgba: premultiplied(stored.format()?, pixels),
                    })
                };
                pixels_left = pixels_left
                    .checked_sub(u64::from(image.width) * u64::from(image.height))
                    .ok_or_else(|| {
                        eyre::eyre!("the kitty images are more pixels than ghost-shot draws")
                    })?;
                images.insert(key, Rc::clone(&image));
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

        self.images.replace(images);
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

/// The bindings' decoder for kitty images sent as PNG, which libghostty-vt leaves to its embedder.
static PNG_DECODER: sys::RustPngDecoder = sys::RustPngDecoder::new();

/// Registers the PNG decoder once per process, and returns the first registration's result to
/// every later call.
///
/// libghostty-vt takes a decoder only before its first use, so every function of this module that
/// calls into it calls this first.
fn register_png_decoder() -> eyre::Result<()> {
    static REGISTERED: OnceLock<Result<(), libghostty_vt::Error>> = OnceLock::new();
    let registered = *REGISTERED.get_or_init(|| sys::PNG_DECODER.install_with(|| &PNG_DECODER));
    registered.wrap_err("failed to register the PNG decoder with libghostty-vt")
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

/// A key and the modifiers held with it, by name, such as `down`, `H` or `ctrl+c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPress {
    pub name: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// Whether ghost-shot knows a key named `name`.
pub fn is_key(name: &str) -> bool {
    key_code(name).is_some()
}

/// A key and the character it types, if any.
struct KeyCode {
    key: key::Key,
    text: Option<char>,
}

/// The key named `name`.
fn key_code(name: &str) -> Option<KeyCode> {
    use key::Key;
    let mut chars = name.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return character_key(ch);
    }
    let code = match name {
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Escape,
        "backspace" => Key::Backspace,
        "space" => {
            return Some(KeyCode {
                key: Key::Space,
                text: Some(' '),
            });
        }
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => return None,
    };
    Some(KeyCode {
        key: code,
        text: None,
    })
}

/// The key that types `ch`.
fn character_key(ch: char) -> Option<KeyCode> {
    use key::Key;

    const LETTERS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];
    const DIGITS: [Key; 10] = [
        Key::Digit0,
        Key::Digit1,
        Key::Digit2,
        Key::Digit3,
        Key::Digit4,
        Key::Digit5,
        Key::Digit6,
        Key::Digit7,
        Key::Digit8,
        Key::Digit9,
    ];
    let code = match ch {
        'a'..='z' | 'A'..='Z' => LETTERS
            .get(usize::from(
                u8::try_from(ch.to_ascii_lowercase()).ok()? - b'a',
            ))
            .copied(),
        '0'..='9' => DIGITS
            .get(
                ch.to_digit(10)
                    .and_then(|digit| usize::try_from(digit).ok())?,
            )
            .copied(),
        // Other characters are typed as text, which every keyboard mode passes on.
        _ if !ch.is_control() => Some(Key::Unidentified),
        _ => None,
    };
    code.map(|key| KeyCode {
        key,
        text: Some(ch),
    })
}

/// Parses a color in Ghostty's syntax, such as `#rrggbb` or an X11 name.
pub fn parse_color(value: &str) -> eyre::Result<Rgb> {
    register_png_decoder()?;
    Ok(rgb(color::Rgb::parse(value)?))
}

/// Parses a palette entry in Ghostty's syntax, `N=COLOR`, into its index and color.
pub fn parse_palette_entry(value: &str) -> eyre::Result<(u8, Rgb)> {
    register_png_decoder()?;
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

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    fn press(name: &str, ctrl: bool) -> KeyPress {
        KeyPress {
            name: name.to_owned(),
            ctrl,
            alt: false,
            shift: false,
        }
    }

    /// Keys are encoded for the modes the program turned on.
    #[googletest::test]
    fn encodes_keys_for_the_programs_modes() -> eyre::Result<()> {
        let setup = Setup {
            cell_width: 10,
            cell_height: 20,
            colors: Colors {
                foreground: Rgb {
                    r: 255,
                    g: 255,
                    b: 255,
                },
                background: Rgb { r: 0, g: 0, b: 0 },
                palette: [None; 256],
            },
        };
        let mut terminal = Terminal::running(Size { cols: 10, rows: 2 }, &setup, "xterm")?;
        expect_that!(terminal.encode_key(&press("down", false))?, eq(b"\x1b[B"));
        expect_that!(terminal.encode_key(&press("H", false))?, eq(b"H"));
        let shifted = KeyPress {
            shift: true,
            ..press("h", false)
        };
        expect_that!(terminal.encode_key(&shifted)?, eq(b"H"));
        expect_that!(terminal.encode_key(&press("c", true))?, eq(b"\x03"));
        expect_that!(terminal.encode_key(&press("enter", false))?, eq(b"\r"));
        expect_that!(terminal.encode_key(&press("C", true))?, eq(b"\x1b[99;6u"));
        expect_that!(terminal.encode_key(&press("[", true))?, eq(b"\x1b[91;5u"));
        let alt = |name| KeyPress {
            alt: true,
            ..press(name, false)
        };
        expect_that!(terminal.encode_key(&alt("h"))?, eq(b"\x1bh"));
        expect_that!(terminal.encode_key(&alt("H"))?, eq(b"\x1bH"));

        // A running program's line feed keeps the column, unlike recorded output's.
        terminal.write(b"abc\nZ\x1b[6n");
        expect_that!(terminal.take_replies(), eq(b"\x1b[2;5R"));

        // Application cursor keys, as full-screen programs turn on.
        terminal.write(b"\x1b[?1h");
        expect_that!(terminal.encode_key(&press("down", false))?, eq(b"\x1bOB"));
        Ok(())
    }

    /// A kitty image that did not change is shared by every snapshot, recolored or not, instead
    /// of copied into each.
    #[googletest::test]
    fn shares_unchanged_images_between_snapshots() -> eyre::Result<()> {
        let setup = Setup {
            cell_width: 10,
            cell_height: 20,
            colors: Colors {
                foreground: Rgb {
                    r: 255,
                    g: 255,
                    b: 255,
                },
                background: Rgb { r: 0, g: 0, b: 0 },
                palette: [None; 256],
            },
        };
        let mut terminal = Terminal::running(Size { cols: 10, rows: 2 }, &setup, "xterm")?;
        // A 1 by 1 black RGB image, placed at the cursor.
        terminal.write(b"\x1b_Gf=24,s=1,v=1,a=T;AAAA\x1b\\");
        let first = terminal.grid()?;
        let image = |grid: &Grid| {
            grid.placements
                .first()
                .map(|placement| Rc::clone(&placement.image))
        };
        let shared = image(&first).ok_or_else(|| eyre::eyre!("no image"))?;

        terminal.write(b"text");
        let mut light = setup.colors;
        light.background = Rgb {
            r: 255,
            g: 255,
            b: 255,
        };
        terminal.set_colors(&light)?;
        let second = terminal.grid()?;
        expect_that!(
            image(&second).is_some_and(|image| Rc::ptr_eq(&image, &shared)),
            eq(true)
        );
        Ok(())
    }
}
