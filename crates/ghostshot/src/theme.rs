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
fn parse<'a>(lines: impl Iterator<Item = &'a str>, defaults: &Colors) -> eyre::Result<Colors> {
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
        key => eyre::bail!("{key} is not a theme color ghostshot knows"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use indoc::indoc;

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
}
