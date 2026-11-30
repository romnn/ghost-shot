//! Spike: feed a recorded terminal screen or a kitty graphics stream to libghostty-vt, read back its
//! cells and image placements, and render them to a PNG.
//!
//! ```text
//! ghostshot screen <file.ansi> <COLS>x<ROWS> --fonts <dir> [--text <expected.txt>] [--png <out.png>]
//! ghostshot images --fonts <dir> [--png <out.png>]
//! ```
//!
//! `--fonts` names a directory with `JetBrainsMonoNL-{Regular,Bold,Italic,BoldItalic}.ttf`.

mod grid;
mod render;

use std::path::PathBuf;
use std::process::ExitCode;

use libghostty_vt::{Terminal, sys};

use crate::grid::Grid;
use crate::render::Fonts;

/// The font size in pixels: 14 points drawn at twice the pixels, as code-review's screenshots are.
const FONT_SIZE: f32 = 28.0;

type Error = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("ghostshot: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .map(PathBuf::from)
    };
    let fonts_dir = option("--fonts")
        .ok_or("--fonts <dir> names the directory with JetBrains Mono NL's four .ttf faces")?;
    let fonts = Fonts::load(&fonts_dir, FONT_SIZE)?;
    let metrics = fonts.metrics()?;
    let cell = (metrics.cell_width, metrics.cell_height);
    println!("cell: {}x{} px", cell.0, cell.1);

    // Kitty images may arrive as PNG, which libghostty-vt hands to a decoder the host installs.
    sys::PNG_DECODER.install_with(|| Box::leak(Box::new(sys::RustPngDecoder::new())))?;

    let mut code = ExitCode::SUCCESS;
    let grid = match args.first().map(String::as_str) {
        Some("screen") => {
            let (Some(file), Some(size)) = (args.get(1), args.get(2)) else {
                return Err("usage: ghostshot screen <file.ansi> <COLS>x<ROWS>".into());
            };
            let (cols, rows) = size.split_once('x').ok_or("size is <COLS>x<ROWS>")?;
            let (cols, rows): (u16, u16) = (cols.parse()?, rows.parse()?);
            let mut terminal = terminal(cols, rows, cell)?;
            terminal.vt_write(&screen_bytes(&std::fs::read(file)?));
            let grid = Grid::read(&terminal, cell)?;
            if let Some(expected) = option("--text") {
                let expected = std::fs::read_to_string(expected)?;
                let actual = grid.text();
                if actual == expected {
                    println!("text: all {} rows match", grid.rows.len());
                } else {
                    for (row, (a, e)) in actual.lines().zip(expected.lines()).enumerate() {
                        if a != e {
                            println!("row {row} differs:\n  got  {a:?}\n  want {e:?}");
                        }
                    }
                    code = ExitCode::FAILURE;
                }
            }
            summarize(&grid);
            grid
        }
        Some("images") => {
            let mut terminal = terminal(40, 12, cell)?;
            terminal.vt_write(&images_stream());
            let grid = Grid::read(&terminal, cell)?;
            print!("{}", grid.text());
            grid
        }
        _ => return Err("usage: ghostshot screen|images ...".into()),
    };
    for placement in &grid.placements {
        println!(
            "image placement: layer {:?} z {} at ({}, {}) px, {}x{} px, source {:?} of a {}x{} image",
            placement.layer,
            placement.z,
            placement.x,
            placement.y,
            placement.width,
            placement.height,
            placement.source,
            placement.image_width,
            placement.image_height,
        );
    }
    if let Some(png) = option("--png") {
        let (bytes, missing) = render::render(&grid, &fonts)?;
        std::fs::write(&png, bytes)?;
        println!("wrote {}", png.display());
        if !missing.is_empty() {
            println!("no glyph for: {missing:?}");
        }
    }
    Ok(code)
}

/// A terminal of `cols` by `rows` cells of `cell` pixels with kitty graphics on.
fn terminal<'a>(cols: u16, rows: u16, cell: (u32, u32)) -> Result<Terminal<'a, 'a>, Error> {
    let mut terminal = Terminal::new(cols, rows)?;
    // Images have no size without the cells' pixel size.
    terminal.resize(cols, rows, cell.0, cell.1)?;
    terminal.set_kitty_image_storage_limit(Some(64 * 1024 * 1024))?;
    Ok(terminal)
}

/// A screen dump's bytes as a terminal must receive them: each line feed a new line, and no line
/// feed after the last row, which would scroll the first row away.
fn screen_bytes(dump: &[u8]) -> Vec<u8> {
    let dump = dump.strip_suffix(b"\n").unwrap_or(dump);
    let mut bytes = Vec::with_capacity(dump.len() + dump.len() / 64);
    for &byte in dump {
        if byte == b'\n' {
            bytes.push(b'\r');
        }
        bytes.push(byte);
    }
    bytes
}

/// Prints what the grid holds beyond its text, to show the styles came through.
fn summarize(grid: &Grid) {
    let cells = grid.rows.iter().flatten();
    let count = |test: fn(&grid::Cell) -> bool| cells.clone().filter(|cell| test(cell)).count();
    let mut colors: Vec<_> = cells
        .clone()
        .flat_map(|cell| [cell.fg, cell.bg])
        .map(|c| (c.r, c.g, c.b))
        .collect();
    colors.sort_unstable();
    colors.dedup();
    println!(
        "cells: {} bold, {} italic, {} underlined, {} wide, {} distinct colors",
        count(|cell| cell.bold),
        count(|cell| cell.italic),
        count(|cell| cell.underline),
        count(|cell| cell.wide),
        colors.len(),
    );
}

/// A program's output that shows two kitty images the two ways programs place them.
///
/// Image 7 is placed at the cursor with `a=T` over 10 by 4 cells.
/// Image 9 gets a virtual placement (`U=1`) of 6 by 3 cells and shows wherever the program writes
/// its Unicode placeholder cells, as review-tui and ratatui-image draw images: U+10EEEE with the
/// image's ID in the foreground color and the row and column as combining diacritics.
fn images_stream() -> Vec<u8> {
    // The first kitty row and column diacritics, for indices 0 to 5.
    const DIACRITICS: [char; 6] = [
        '\u{0305}', '\u{030D}', '\u{030E}', '\u{0310}', '\u{0312}', '\u{033D}',
    ];
    let gradient = |width: u32, height: u32, tint: [u8; 3]| -> Vec<u8> {
        (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    let shade =
                        |c: u8, t: u32| u8::try_from(u32::from(c) * t / 255).unwrap_or(u8::MAX);
                    let (tx, ty) = (x * 255 / (width - 1), y * 255 / (height - 1));
                    [
                        shade(tint[0], tx),
                        shade(tint[1], ty),
                        shade(tint[2], 255 - tx),
                        255,
                    ]
                })
            })
            .collect()
    };
    let mut out = String::new();
    out.push_str(
        "\x1b[1mkitty graphics\x1b[0m: \x1b[3mdirect\x1b[0m and \x1b[4mplaceholder\x1b[0m\r\n",
    );
    out.push_str("\x1b_Ga=T,f=32,i=7,s=16,v=8,c=10,r=4,q=2;");
    out.push_str(&base64(&gradient(16, 8, [255, 255, 255])));
    out.push_str("\x1b\\");
    out.push_str("\x1b[6;1H\x1b[32mwide: 漢字 combining: e\u{0301}\x1b[39m\r\n");
    out.push_str("\x1b_Ga=T,U=1,f=32,i=9,s=12,v=6,c=6,r=3,q=2;");
    out.push_str(&base64(&gradient(12, 6, [255, 128, 0])));
    out.push_str("\x1b\\");
    for (row, row_mark) in DIACRITICS.iter().take(3).enumerate() {
        // Move to row 8 + row, column 4, and set the image ID as the foreground color.
        out.push_str("\x1b[");
        out.push_str(&(8 + row).to_string());
        out.push_str(";4H\x1b[38;5;9m");
        for col_mark in DIACRITICS {
            out.push('\u{10EEEE}');
            out.push(*row_mark);
            out.push(col_mark);
        }
        out.push_str("\x1b[39m");
    }
    out.into_bytes()
}

/// Standard base64 with padding, which the kitty graphics protocol carries its payload in.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | u32::from(b) << (16 - 8 * i));
        // Four 6-bit symbols per 3 bytes, `=` for the symbols past a short final chunk.
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let sextet = usize::try_from(value >> shift & 63).unwrap_or(0);
            match ALPHABET.get(sextet) {
                Some(&symbol) if i <= chunk.len() => out.push(char::from(symbol)),
                _ => out.push('='),
            }
        }
    }
    out
}
