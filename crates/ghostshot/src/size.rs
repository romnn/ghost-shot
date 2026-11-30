//! Guesses the terminal size line-oriented output needs, so a file renders without `--size`.
//!
//! Only lines of text qualify: printable characters, tabs, carriage returns, backspaces and bells,
//! colors and styles (SGR), links (OSC 8), and erasing to the end of the line in the default
//! background (EL).
//! Such output needs no particular size, only enough columns that the right margin never takes
//! part, and the guess is that many.
//! Everything else, such as cursor motion, screen modes or images, looks right only at the size it
//! was recorded at, and is refused.
//!
//! Ghostty measures the columns itself: the output runs in a probe terminal wider than any guess,
//! and the cursor shows how far each step reaches, so no width table is needed and nothing that
//! a later step overwrites is missed.

use color_eyre::eyre;

use crate::cli::{MAX_CELLS, Size};
use crate::terminal::{Setup, Terminal};

/// What a recognized piece of output does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A character, which moves the cursor by its width.
    Print,
    Tab,
    LineFeed,
    /// A backspace, which moves the cursor back from where it is.
    Backspace,
    /// Erasing from the cursor to the end of the line.
    Erase,
    /// A carriage return, bell, style or link, which reach no column.
    Other,
}

/// The size `output`, ended by at most one line feed, needs: a row per line and the columns its
/// lines reach.
///
/// # Errors
///
/// Returns an error when the output is not UTF-8 lines of text, or needs more than
/// [`MAX_CELLS`] columns or rows.
pub fn guess(output: &[u8], setup: &Setup) -> eyre::Result<Size> {
    // A terminal draws a byte that is not UTF-8 as a replacement character, which the probe below
    // would read as a character of some other length.
    let Ok(text) = std::str::from_utf8(output) else {
        eyre::bail!("the output is not UTF-8, so its size cannot be guessed; give it with --size");
    };
    let refuse = || {
        eyre::eyre!(
            "the output does more than write lines of text, such as moving the cursor or showing \
             images, so it only looks right at the size it was recorded at; give that size with \
             --size"
        )
    };
    // Two columns past the largest guess, so that the cursor never stops at the right margin of a
    // terminal that a guess could still fit.
    let probe_size = Size {
        cols: MAX_CELLS + 2,
        rows: 2,
    };
    let mut probe = Terminal::recorded(probe_size, setup)?;
    let mut cols = 0;
    let mut rows = 1;
    let mut rest = text;
    while !rest.is_empty() {
        let (kind, len) = recognize(rest).ok_or_else(refuse)?;
        let (token, after) = rest.split_at_checked(len).ok_or_else(refuse)?;
        // A backspace and an erase start from the cell under the cursor, which a terminal one
        // column narrower holds at its margin instead.
        if matches!(kind, Kind::Backspace | Kind::Erase) {
            cols = cols.max(probe.cursor_column()? + 1);
        }
        // An erase in a color paints to the right margin, wherever that was.
        if kind == Kind::Erase && probe.erases_in_color()? {
            return Err(refuse());
        }
        probe.write(token.as_bytes());
        match kind {
            Kind::Print => cols = cols.max(probe.cursor_column()?),
            // A tab stops at the last column of a terminal its stop does not fit, so a mark
            // printed after it would attach to the cell before.
            Kind::Tab => cols = cols.max(probe.cursor_column()? + 1),
            Kind::LineFeed => rows += 1,
            _ => {}
        }
        if cols > MAX_CELLS || rows > MAX_CELLS {
            eyre::bail!(
                "the output is more than {MAX_CELLS} columns or lines; give its size with --size"
            );
        }
        rest = after;
    }
    Ok(Size {
        cols: cols.max(1),
        rows,
    })
}

/// Recognizes the piece of output at the start of `text` and its length in bytes, or returns
/// `None` when it is not line-oriented output.
fn recognize(text: &str) -> Option<(Kind, usize)> {
    let first = text.chars().next()?;
    let kind = match first {
        '\t' => Kind::Tab,
        '\n' => Kind::LineFeed,
        '\x08' => Kind::Backspace,
        '\r' | '\x07' => Kind::Other,
        '\x1b' => return escape(text),
        // C0, DEL and C1 controls.
        _ if first.is_control() => return None,
        _ => Kind::Print,
    };
    Some((kind, first.len_utf8()))
}

/// Recognizes an escape sequence: SGR, EL to the end of the line, or an OSC 8 link.
fn escape(text: &str) -> Option<(Kind, usize)> {
    if let Some(sequence) = text.strip_prefix("\x1b[") {
        // Digits, `;` and `:` as parameters, then the final byte.
        let params = sequence
            .bytes()
            .take_while(|byte| matches!(byte, b'0'..=b';'))
            .count();
        let len = 2 + params + 1;
        return match (sequence.get(..params)?, sequence.as_bytes().get(params)?) {
            (_, b'm') => Some((Kind::Other, len)),
            ("" | "0", b'K') => Some((Kind::Erase, len)),
            _ => None,
        };
    }
    // A link: `ESC ] 8 ; params ; URI` and BEL or ST, `ESC \`, with nothing but text between.
    let link = text.strip_prefix("\x1b]8;")?;
    let fields = link.split(|ch: char| ch.is_control()).next()?;
    let end = match link.get(fields.len()..)?.as_bytes() {
        [0x07, ..] => 1,
        [0x1b, b'\\', ..] => 2,
        _ => return None,
    };
    fields
        .contains(';')
        .then_some((Kind::Other, 4 + fields.len() + end))
}
