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

#[cfg(test)]
mod tests {
    use clap::Parser as _;
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::sample::select;

    use super::*;
    use crate::cli::Cli;
    use crate::fuzz;

    /// Pieces of line-oriented output that move the cursor or act where it is: tabs, carriage
    /// returns, backspaces, combining marks, and an erase in the default background.
    const MOVES: [&str; 5] = ["\t", "\r", "\x08", "\u{301}", "\x1b[49m\x1b[K"];

    /// Other pieces of line-oriented output: wide characters, bells, styles and a link's end.
    const PIECES: [&str; 13] = [
        "漢",
        "😀",
        "e\u{301}",
        "\x07",
        "\x1b[1;31m",
        "\x1b[0m",
        "\x1b[m",
        "\x1b[38;5;123m",
        "\x1b[48;2;1;2;3m",
        "\x1b[4:3m",
        "\x1b[7m",
        "\x1b[2;3;9m",
        "\x1b]8;;\x07",
    ];

    /// Output that does more than write lines, which only looks right at the size it was
    /// recorded at: cursor motion, modes, erasing more than the rest of the line or in a color,
    /// images, titles and other controls.
    const REFUSED: [&str; 18] = [
        "\x1b[2A",
        "\x1b[5;5H",
        "\x1b[3G",
        "\x1b[?25l",
        "\x1b[?1049h",
        "\x1b[2J",
        "\x1b[1K",
        "\x1b[2K",
        "\x1b[41m\x1b[K",
        "\x1b_Gf=24,s=1,v=1,a=T;AAAA\x1b\\",
        "\x1b]0;title\x07",
        "\x1b7",
        "\x1bM",
        "\x0b",
        "\x0c",
        "\x0e",
        "\u{85}",
        "\x1b[10;20r",
    ];

    /// Recorded output: lines of text, and the line end after the last one, if any.
    #[derive(Debug, Clone)]
    struct Output {
        /// The lines, the last of which does not end in a line feed.
        body: String,
        end: &'static str,
    }

    impl Output {
        fn bytes(&self) -> Vec<u8> {
            format!("{}{}", self.body, self.end).into_bytes()
        }
    }

    fn piece() -> impl Strategy<Value = String> {
        prop_oneof![
            3 => "[a-z ]{1,4}",
            3 => select(&MOVES[..]).prop_map(str::to_owned),
            2 => select(&PIECES[..]).prop_map(str::to_owned),
            1 => "[a-z]{1,6}".prop_map(|host| format!("\x1b]8;id=1;https://{host}\x1b\\")),
        ]
    }

    fn line(pieces: std::ops::Range<usize>) -> impl Strategy<Value = String> {
        vec(piece(), pieces).prop_map(|pieces| pieces.concat())
    }

    fn output() -> impl Strategy<Value = Output> {
        let lines = vec((line(0..6), select(vec!["\n", "\r\n"])), 0..4);
        // The last line is never empty, so that a line feed before it is not the final one.
        (lines, line(1..6), select(vec!["", "\n", "\r\n"])).prop_map(|(lines, last, end)| {
            let mut body: String = lines
                .into_iter()
                .map(|(line, separator)| line + separator)
                .collect();
            body.push_str(&last);
            Output { body, end }
        })
    }

    /// One output's image drawn without a size, and drawn at the size guessed for its lines.
    struct Images {
        size: Size,
        guessed: Vec<u8>,
        given: Vec<u8>,
    }

    /// Renders `output` as the command line does, without a size and with the size the guess
    /// finds for its lines.
    fn render_with_and_without_the_guessed_size(output: &Output) -> eyre::Result<Images> {
        // The built-in fonts lack many characters, and the comparison only needs their cells.
        let cli = Cli::try_parse_from(["ghost-shot", "-", "--allow-missing-glyphs"])?;
        fuzz::with_default_variant(|variant| {
            let setup = variant.setup();
            let size = guess(output.body.as_bytes(), &setup)?;
            let bytes = output.bytes();
            let guessed = crate::render_image(
                &crate::replay(&bytes, None, &setup)?,
                variant,
                &variant.output,
                &cli,
            )?;
            let given = crate::render_image(
                &crate::replay(&bytes, Some(size), &setup)?,
                variant,
                &variant.output,
                &cli,
            )?;
            Ok(Images {
                size,
                guessed,
                given,
            })
        })
    }

    proptest! {
        // Each case draws two images, so fewer cases keep the tests fast.
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// Without a size, lines of text render byte for byte as with the size guessed for them.
        #[test]
        fn renders_lines_as_at_the_guessed_size(output in output()) {
            let Images { size, guessed, given } = render_with_and_without_the_guessed_size(&output)
                .map_err(|err| TestCaseError::fail(format!("{err:#}")))?;
            prop_assert!(guessed == given, "the image differs from the one at {size:?}");
        }
    }

    proptest! {
        // Each case replays every prefix of its output twice, so fewer cases keep the tests fast.
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// Lines of text get a row each and a width at which every prefix of them shows what a
        /// much wider screen shows, with nothing beyond, so the right margin never took part.
        #[test]
        fn guesses_a_size_that_cuts_nothing_off(output in output()) {
            prop_assert!(fuzz::guess(&output.bytes()), "{:?} has no size", output.bytes());
        }
    }

    proptest! {
        /// Output with any sequence beyond writing lines needs its size given.
        #[test]
        fn refuses_output_beyond_lines(
            before in output(),
            refused in select(&REFUSED[..]),
            after in output(),
        ) {
            let output = format!("{}{}{refused}{}", before.body, before.end, after.body);
            prop_assert!(guess(output.as_bytes(), &fuzz::SETUP).is_err(), "{output:?} has a size");
        }
    }
}
