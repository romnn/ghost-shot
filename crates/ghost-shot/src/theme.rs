//! Ghostty theme files and the collection Ghostty ships, built in under Ghostty's names.

use std::path::Path;

use color_eyre::eyre::{self, WrapErr as _};

use crate::terminal::{self, Colors};

/// Ghostty's theme collection, each theme after a `# theme: <name>` line, as `task themes`
/// writes it.
const BUILT_IN: &str = include_str!("../themes/ghostty-themes.txt");

/// The line before each built-in theme.
const HEADER: &str = "# theme: ";

/// The colors a built-in theme named `source` sets, or else the theme file at that path, over
/// `defaults`.
///
/// A file that shares a built-in theme's name is reached as `./name`.
///
/// # Errors
///
/// Returns an error when `source` names neither, or the theme does not parse.
pub fn load(source: &str, defaults: &Colors) -> eyre::Result<Colors> {
    if let Some(lines) = built_in(source) {
        return parse(lines, defaults).wrap_err_with(|| format!("built-in theme {source}"));
    }
    let path = Path::new(source);
    let text = std::fs::read_to_string(path).wrap_err_with(|| {
        format!("{source} is neither a built-in theme nor a theme file that can be read")
    })?;
    parse(text.lines(), defaults).wrap_err_with(|| format!("theme file {}", path.display()))
}

/// The lines of the built-in theme named exactly `name`.
///
/// Whole lines are compared, so a checkout that ends lines with CRLF reads the same themes.
fn built_in(name: &str) -> Option<impl Iterator<Item = &'static str>> {
    let mut lines = BUILT_IN.lines();
    lines.find(|line| line.strip_prefix(HEADER) == Some(name))?;
    Some(lines.take_while(|line| !line.starts_with(HEADER)))
}

/// Parses the lines of a Ghostty theme, `key = value` and `#` comments, over `defaults`.
///
/// The cursor and selection keys are accepted for the sake of existing themes, but have no effect,
/// since a screenshot shows neither.
///
/// # Errors
///
/// Returns an error naming the line of the first entry that does not parse.
pub fn parse<'a>(lines: impl Iterator<Item = &'a str>, defaults: &Colors) -> eyre::Result<Colors> {
    let mut colors = *defaults;
    for (number, line) in (1..).zip(lines) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = parse_line(line, &mut colors);
        parsed.wrap_err_with(|| format!("line {number}"))?;
    }
    Ok(colors)
}

fn parse_line(line: &str, colors: &mut Colors) -> eyre::Result<()> {
    let Some((key, value)) = line.split_once('=') else {
        eyre::bail!("expected `key = value`, found {line:?}");
    };
    let value = value.trim();
    match key.trim() {
        "palette" => {
            let (index, color) = terminal::parse_palette_entry(value)?;
            // A palette has an entry for every `u8`.
            if let Some(entry) = colors.palette.get_mut(usize::from(index)) {
                *entry = Some(color);
            }
        }
        "foreground" => colors.foreground = terminal::parse_color(value)?,
        "background" => colors.background = terminal::parse_color(value)?,
        "cursor-color" | "cursor-text" | "selection-background" | "selection-foreground" => {}
        key => eyre::bail!("{key} is not a theme color ghost-shot knows"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use indoc::indoc;
    use proptest::collection::vec;
    use proptest::prelude::{
        Just, Strategy, TestCaseError, any, prop_assert, prop_assert_eq, prop_oneof, proptest,
    };

    use super::*;
    use crate::grid::Rgb;

    /// The color a hex literal stands for.
    const fn hex(value: u32) -> Rgb {
        let [_, r, g, b] = value.to_be_bytes();
        Rgb { r, g, b }
    }

    const DEFAULTS: Colors = Colors {
        foreground: hex(0xff_ff_ff),
        background: hex(0x00_00_00),
        palette: [None; 256],
    };

    /// Every built-in theme parses, and the collection holds all of Ghostty's.
    #[googletest::test]
    fn parses_every_built_in_theme() -> eyre::Result<()> {
        let names: Vec<&str> = BUILT_IN
            .lines()
            .filter_map(|line| line.strip_prefix(HEADER))
            .collect();
        expect_that!(names.len(), eq(914));
        for name in names {
            load(name, &DEFAULTS)?;
        }
        Ok(())
    }

    /// A built-in theme sets its sixteen colors and default colors, and only its own.
    #[googletest::test]
    fn loads_a_built_in_theme_by_its_exact_name() -> eyre::Result<()> {
        let colors = load("Catppuccin Latte", &DEFAULTS)?;
        expect_that!(colors.background, eq(hex(0xef_f1_f5)));
        expect_that!(colors.foreground, eq(hex(0x4c_4f_69)));
        expect_that!(colors.palette[0], some(eq(hex(0xbc_c0_cc))));
        expect_that!(colors.palette[15], some(eq(hex(0x6c_6f_85))));
        expect_that!(colors.palette[16], none());

        // A theme whose file lacks its final line feed stays apart from the next one.
        let hazyland = load("hazyland", &DEFAULTS)?;
        expect_that!(hazyland.background, eq(hex(0x17_12_19)));
        let next = load("iTerm2 Dark Background", &DEFAULTS)?;
        expect_that!(next.background, eq(hex(0x00_00_00)));

        // The last theme in the collection ends without a header after it.
        let last = BUILT_IN
            .rsplit(HEADER)
            .next()
            .and_then(|rest| rest.lines().next());
        expect_that!(load(last.unwrap_or_default(), &DEFAULTS), ok(anything()));

        // Names are exact: a different case is a file path, which does not exist.
        expect_that!(load("catppuccin latte", &DEFAULTS), err(anything()));
        Ok(())
    }

    /// A theme file sets any of the 256 palette entries, in Ghostty's color syntax.
    #[googletest::test]
    fn parses_ghostty_theme_syntax() -> eyre::Result<()> {
        let text = indoc! {"
            # a comment

            palette = 240=#d0d7de
            background=white
            cursor-color = #000
        "};
        let colors = parse(text.lines(), &DEFAULTS)?;
        expect_that!(colors.palette[240], some(eq(hex(0xd0_d7_de))));
        expect_that!(colors.background, eq(hex(0xff_ff_ff)));
        expect_that!(colors.foreground, eq(DEFAULTS.foreground));

        let text = indoc! {"
            palette = 0=#000
            bold-color = #fff
        "};
        let error = parse(text.lines(), &DEFAULTS)
            .err()
            .map(|err| format!("{err:#}"));
        expect_that!(
            error,
            some(contains_substring(
                "line 2: bold-color is not a theme color"
            ))
        );
        expect_that!(
            parse("palette = 256=#000\n".lines(), &DEFAULTS),
            err(anything())
        );
        Ok(())
    }

    /// A line of a theme file.
    #[derive(Debug, Clone)]
    enum Line {
        Palette {
            index: u8,
            color: Rgb,
        },
        Foreground(Rgb),
        Background(Rgb),
        /// A key that is accepted and has no effect.
        Cursor(Rgb),
        Comment,
        Blank,
    }

    fn rgb() -> impl Strategy<Value = Rgb> {
        any::<[u8; 3]>().prop_map(|[r, g, b]| Rgb { r, g, b })
    }

    fn line() -> impl Strategy<Value = Line> {
        prop_oneof![
            4 => (any::<u8>(), rgb()).prop_map(|(index, color)| Line::Palette { index, color }),
            1 => rgb().prop_map(Line::Foreground),
            1 => rgb().prop_map(Line::Background),
            1 => rgb().prop_map(Line::Cursor),
            1 => Just(Line::Comment),
            1 => Just(Line::Blank),
        ]
    }

    /// Writes `line` with `equals` between its key and value, and hex digits in upper case when
    /// `upper` is set.
    fn write(line: &Line, equals: &str, upper: bool) -> String {
        let hex = |Rgb { r, g, b }: Rgb| {
            let hex = format!("#{r:02x}{g:02x}{b:02x}");
            if upper { hex.to_uppercase() } else { hex }
        };
        match line {
            Line::Palette { index, color } => format!("palette{equals}{index}={}", hex(*color)),
            Line::Foreground(color) => format!("foreground{equals}{}", hex(*color)),
            Line::Background(color) => format!("  background{equals}{}", hex(*color)),
            Line::Cursor(color) => format!("cursor-color{equals}{}", hex(*color)),
            Line::Comment => "# palette = 0=#000000".to_owned(),
            Line::Blank => " ".to_owned(),
        }
    }

    /// A generated theme file: its lines and its text.
    #[derive(Debug, Clone)]
    struct Theme {
        lines: Vec<Line>,
        text: String,
    }

    /// Theme files of generated lines, written with varied spacing, case and line ends.
    fn theme() -> impl Strategy<Value = Theme> {
        let written = (
            line(),
            proptest::sample::select(vec!["=", " = ", "= ", " ="]),
            any::<bool>(),
        );
        let end = proptest::sample::select(vec!["\n", "\r\n"]);
        (vec(written, 0..24), end).prop_map(|(written, end)| Theme {
            text: written
                .iter()
                .map(|(line, equals, upper)| write(line, equals, *upper) + end)
                .collect(),
            lines: written.into_iter().map(|(line, _, _)| line).collect(),
        })
    }

    /// The colors `lines` set over [`DEFAULTS`], the last of each winning.
    fn colors(lines: &[Line]) -> Colors {
        let mut colors = DEFAULTS;
        for line in lines {
            match *line {
                Line::Palette { index, color } => colors.palette[usize::from(index)] = Some(color),
                Line::Foreground(color) => colors.foreground = color,
                Line::Background(color) => colors.background = color,
                Line::Cursor(_) | Line::Comment | Line::Blank => {}
            }
        }
        colors
    }

    proptest! {
        /// Any text is refused exactly when one of its lines is refused on its own, with an error
        /// naming the first such line, and never panics.
        #[test]
        fn names_the_line_of_any_error(
            text in prop_oneof![
                any::<String>(),
                "((palette|foreground|background|cursor-color|#)? ?=? ?[0-9a-zA-Z#=:/ ]{0,10}\n){0,5}",
            ],
        ) {
            let first = (1..)
                .zip(text.lines())
                .find(|(_, line)| parse(std::iter::once(*line), &DEFAULTS).is_err())
                .map(|(number, _)| format!("line {number}: "));
            let error = parse(text.lines(), &DEFAULTS).err().map(|err| format!("{err:#}"));
            prop_assert_eq!(error.is_some(), first.is_some(), "{:?}", error);
            if let (Some(error), Some(first)) = (&error, &first) {
                prop_assert!(error.starts_with(first.as_str()), "{error}, not {first}");
            }
        }

        /// A theme file sets exactly the colors its lines give.
        #[test]
        fn reads_the_colors_a_theme_sets(Theme { lines, text } in theme()) {
            let parsed = parse(text.lines(), &DEFAULTS)
                .map_err(|err| TestCaseError::fail(format!("{err:#}")))?;
            prop_assert_eq!(parsed, colors(&lines), "{}", text);
        }

        /// A line that is not a theme color is refused by its number.
        #[test]
        fn names_the_line_of_a_mistake(
            Theme { lines, text } in theme(),
            mistake in proptest::sample::select(vec![
                "bold-color = #ffffff",
                "palette = 256=#000000",
                "palette = 3",
                "foreground = notacolor",
                "background = #12345",
                "background",
            ]),
            at in any::<proptest::sample::Index>(),
        ) {
            let mut text_lines: Vec<&str> = text.lines().collect();
            let at = at.index(lines.len() + 1);
            text_lines.insert(at, mistake);
            let error = parse(text_lines.into_iter(), &DEFAULTS)
                .err()
                .map(|err| format!("{err:#}"));
            let named = format!("line {}: ", at + 1);
            prop_assert!(
                error.as_ref().is_some_and(|error| error.starts_with(&named)),
                "{mistake} on {named}gives {error:?}"
            );
        }
    }
}
