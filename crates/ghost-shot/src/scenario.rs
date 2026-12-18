//! Scenario files: the waits, keys and shots that drive a command to the screens to capture.
//!
//! One command per line, `#` starting a comment, and strings in double quotes with `\e`, `\r`,
//! `\n`, `\t`, `\\`, `\"` and `\xNN` escapes:
//!
//! ```text
//! wait "Services"      # until the screen shows the text
//! type "-----"         # text, as typed
//! key down down H      # named keys, encoded for the program's keyboard mode
//! settle               # until the screen holds still
//! send "\e[<0;32;12M"  # raw bytes, such as a mouse report
//! sleep 200ms
//! shot healthcheck     # writes healthcheck.png next to --output, and its variants
//! ```

use std::time::Duration;

use color_eyre::eyre::{self, WrapErr as _};

use crate::cli;
use crate::terminal::{self, KeyPress};

/// One command of a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Waits until a row of the screen shows the text.
    Wait(String),
    /// Presses keys one after the other.
    Key(Vec<KeyPress>),
    /// Waits until the screen holds still.
    Settle,
    /// Sends text as typed, or raw bytes.
    Send(Vec<u8>),
    /// Waits, still answering the program's queries.
    Sleep(Duration),
    /// Settles, then captures the screen as the named image.
    Shot(String),
}

/// Parses a scenario file's text.
///
/// # Errors
///
/// Returns an error naming the line of the first command that does not parse.
pub fn parse(text: &str) -> eyre::Result<Vec<Step>> {
    let mut steps = Vec::new();
    for (number, line) in (1..).zip(text.lines()) {
        let step = parse_line(line).wrap_err_with(|| format!("line {number}"))?;
        steps.extend(step);
    }
    Ok(steps)
}

fn parse_line(line: &str) -> eyre::Result<Option<Step>> {
    let tokens = tokens(line)?;
    let Some((command, arguments)) = tokens.split_first() else {
        return Ok(None);
    };
    let Token::Word(command) = command else {
        eyre::bail!("a line starts with a command, not a string");
    };
    let string = || match arguments {
        [Token::Text(bytes)] => Ok(bytes.clone()),
        _ => Err(eyre::eyre!("{command} takes one string in double quotes")),
    };
    let word = || match arguments {
        [Token::Word(word)] => Ok(word.as_str()),
        _ => Err(eyre::eyre!("{command} takes one word")),
    };
    let step = match command.as_str() {
        "wait" => Step::Wait(String::from_utf8(string()?).wrap_err("wait takes text, not bytes")?),
        "type" => {
            let text = string()?;
            if std::str::from_utf8(&text).is_err() {
                eyre::bail!("type takes text; send takes bytes");
            }
            Step::Send(text)
        }
        "send" => Step::Send(string()?),
        "key" => {
            if arguments.is_empty() {
                eyre::bail!("key takes one or more key names");
            }
            let keys = arguments
                .iter()
                .map(|argument| match argument {
                    Token::Word(name) => key(name),
                    Token::Text(_) => Err(eyre::eyre!("key takes key names, not strings")),
                })
                .collect::<eyre::Result<_>>()?;
            Step::Key(keys)
        }
        "settle" if arguments.is_empty() => Step::Settle,
        "sleep" => Step::Sleep(duration(word()?)?),
        "shot" => {
            let name = word()?;
            if !cli::is_name(name) {
                eyre::bail!(
                    "shot {name:?} is not letters, digits, `-` and `_`, as a file name needs"
                );
            }
            Step::Shot(name.to_owned())
        }
        _ => eyre::bail!("{command} is not a scenario command, or takes no arguments"),
    };
    Ok(Some(step))
}

/// A key name with `ctrl+`, `alt+` and `shift+` before it for the modifiers held.
fn key(spec: &str) -> eyre::Result<KeyPress> {
    let mut press = KeyPress {
        name: String::new(),
        ctrl: false,
        alt: false,
        shift: false,
    };
    let mut rest = spec;
    loop {
        if let Some(after) = rest.strip_prefix("ctrl+") {
            press.ctrl = true;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("alt+") {
            press.alt = true;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("shift+") {
            press.shift = true;
            rest = after;
        } else {
            break;
        }
    }
    if !terminal::is_key(rest) {
        eyre::bail!("{spec} is not a key ghost-shot knows");
    }
    press.name = rest.to_owned();
    Ok(press)
}

/// A duration such as `200ms`, `2s` or `1m30s`.
///
/// # Errors
///
/// Returns an error for anything else.
pub fn duration(text: &str) -> eyre::Result<Duration> {
    humantime::parse_duration(text)
        .map_err(|err| eyre::eyre!("expected a duration such as 200ms or 2s, not {text}: {err}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Text(Vec<u8>),
}

/// The words and strings of a line, up to a `#` outside a string.
fn tokens(line: &str) -> eyre::Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
        } else if ch == '#' {
            break;
        } else if ch == '"' {
            chars.next();
            tokens.push(Token::Text(string(&mut chars)?));
        } else {
            let mut word = String::new();
            while let Some(&ch) = chars.peek()
                && !ch.is_whitespace()
                && ch != '"'
                && ch != '#'
            {
                word.push(ch);
                chars.next();
            }
            tokens.push(Token::Word(word));
        }
    }
    Ok(tokens)
}

/// The bytes of a string after its opening quote, through its closing one.
fn string(chars: &mut impl Iterator<Item = char>) -> eyre::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        match chars.next() {
            None => eyre::bail!("a string has no closing quote"),
            Some('"') => return Ok(bytes),
            Some('\\') => {
                let byte = match chars.next() {
                    Some('e') => 0x1b,
                    Some('r') => b'\r',
                    Some('n') => b'\n',
                    Some('t') => b'\t',
                    Some('\\') => b'\\',
                    Some('"') => b'"',
                    Some('x') => {
                        let digits: String = chars.take(2).collect();
                        u8::from_str_radix(&digits, 16)
                            .map_err(|_| eyre::eyre!(r"\x takes two hex digits, not {digits:?}"))?
                    }
                    other => eyre::bail!(r"\{} is not an escape", other.unwrap_or(' ')),
                };
                bytes.push(byte);
            }
            Some(ch) => bytes.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use indoc::{formatdoc, indoc};
    use proptest::collection::vec;
    use proptest::prelude::{
        Just, Strategy, TestCaseError, any, prop_assert, prop_assert_eq, prop_oneof, proptest,
    };
    use proptest::sample::{Index, select};

    use super::*;

    /// Every command parses, with its comments, escapes and key modifiers.
    #[googletest::test]
    fn parses_every_command() -> eyre::Result<()> {
        let steps = parse(indoc! {r#"
            # a scenario
            wait "Services" # until shown
            type "a\"b"
            key down ctrl+c H

            settle
            send "\e[<0;32;12M\x07"
            sleep 1s500ms
            shot health-check
        "#})?;
        let press = |name: &str, ctrl| KeyPress {
            name: name.to_owned(),
            ctrl,
            alt: false,
            shift: false,
        };
        expect_that!(
            steps,
            elements_are![
                eq(&Step::Wait("Services".to_owned())),
                eq(&Step::Send(b"a\"b".to_vec())),
                eq(&Step::Key(vec![
                    press("down", false),
                    press("c", true),
                    press("H", false)
                ])),
                eq(&Step::Settle),
                eq(&Step::Send(b"\x1b[<0;32;12M\x07".to_vec())),
                eq(&Step::Sleep(Duration::from_millis(1500))),
                eq(&Step::Shot("health-check".to_owned())),
            ]
        );
        Ok(())
    }

    /// A mistake names its line and what is wrong.
    #[googletest::test]
    fn refuses_mistakes_by_line() {
        for (text, message) in [
            (
                indoc! {r#"
                    settle
                    pause "x"
                "#},
                "line 2: pause is not a scenario command",
            ),
            ("key dwon", "dwon is not a key"),
            (r#"type "open"#, "no closing quote"),
            ("sleep 5", "expected a duration"),
            ("shot ../x", "is not letters, digits"),
            (r#"send "\xZZ""#, "two hex digits"),
        ] {
            let error = parse(text).err().map(|err| format!("{err:#}"));
            expect_that!(error, some(contains_substring(message)), "{text}");
        }
    }

    /// `text` in double quotes, with control characters, quotes and backslashes escaped.
    fn quote(text: &str) -> String {
        let escaped: String = text
            .chars()
            .map(|ch| match ch {
                '\x1b' => r"\e".to_owned(),
                '\r' => r"\r".to_owned(),
                '\n' => r"\n".to_owned(),
                '\t' => r"\t".to_owned(),
                '"' | '\\' => format!(r"\{ch}"),
                _ if ch.is_ascii_control() => format!(r"\x{:02x}", u32::from(ch)),
                _ => ch.to_string(),
            })
            .collect();
        format!(r#""{escaped}""#)
    }

    /// `bytes` in double quotes, every byte that is not printable ASCII as `\xNN`.
    fn quote_bytes(bytes: &[u8]) -> String {
        let escaped: String = bytes
            .iter()
            .map(|&byte| match byte {
                b'"' | b'\\' => format!(r"\{}", char::from(byte)),
                _ if byte == b' ' || byte.is_ascii_graphic() => char::from(byte).to_string(),
                _ => format!(r"\x{byte:02X}"),
            })
            .collect();
        format!(r#""{escaped}""#)
    }

    /// The line of a scenario that gives `step`.
    fn write(step: &Step) -> String {
        match step {
            Step::Wait(text) => format!("wait {}", quote(text)),
            Step::Key(presses) => {
                let mut line = "key".to_owned();
                for press in presses {
                    line.push(' ');
                    for (held, modifier) in [
                        (press.ctrl, "ctrl+"),
                        (press.alt, "alt+"),
                        (press.shift, "shift+"),
                    ] {
                        if held {
                            line.push_str(modifier);
                        }
                    }
                    line.push_str(&press.name);
                }
                line
            }
            Step::Settle => "settle".to_owned(),
            Step::Send(bytes) => match std::str::from_utf8(bytes) {
                Ok(text) => format!("type {}", quote(text)),
                Err(_) => format!("send {}", quote_bytes(bytes)),
            },
            Step::Sleep(duration) => format!("sleep {}ms", duration.as_millis()),
            Step::Shot(name) => format!("shot {name}"),
        }
    }

    fn step() -> impl Strategy<Value = Step> {
        let press = (
            select(vec![
                "down", "enter", "esc", "f12", "space", "a", "Z", "7", "é", "/",
            ]),
            any::<[bool; 3]>(),
        )
            .prop_map(|(name, [ctrl, alt, shift])| KeyPress {
                name: name.to_owned(),
                ctrl,
                alt,
                shift,
            });
        prop_oneof![
            any::<String>().prop_map(Step::Wait),
            vec(press, 1..4).prop_map(Step::Key),
            Just(Step::Settle),
            any::<String>().prop_map(|text| Step::Send(text.into_bytes())),
            vec(any::<u8>(), 0..12).prop_map(Step::Send),
            (0..100_000_u64).prop_map(|millis| Step::Sleep(Duration::from_millis(millis))),
            "[a-zA-Z0-9_-]{1,12}".prop_map(Step::Shot),
        ]
    }

    /// A generated scenario: its steps, and its text with comments, blank lines and indents.
    #[derive(Debug, Clone)]
    struct Scenario {
        steps: Vec<Step>,
        text: String,
    }

    fn scenario() -> impl Strategy<Value = Scenario> {
        vec((step(), 0..4_u8), 0..12).prop_map(|decorated| {
            let mut text = String::new();
            for (step, decoration) in &decorated {
                let line = write(step);
                let line = match decoration {
                    0 => line,
                    1 => format!(r#"{line}  # a "comment""#),
                    2 => format!(" \t{line}"),
                    _ => formatdoc! {"
                        # {line}

                        {line}"},
                };
                text.push_str(&line);
                text.push('\n');
            }
            Scenario {
                steps: decorated.into_iter().map(|(step, _)| step).collect(),
                text,
            }
        })
    }

    proptest! {
        /// Any text is refused exactly when one of its lines is refused on its own, with an error
        /// naming the first such line, and never panics.
        #[test]
        fn names_the_line_of_any_error(
            text in prop_oneof![
                any::<String>(),
                r#"((wait|type|send|key|settle|sleep|shot|#)? ?[a-z0-9+"\\ ]{0,10}\n){0,5}"#,
            ],
        ) {
            let first = (1..)
                .zip(text.lines())
                .find(|(_, line)| parse(line).is_err())
                .map(|(number, _)| format!("line {number}: "));
            let error = parse(&text).err().map(|err| format!("{err:#}"));
            prop_assert_eq!(error.is_some(), first.is_some(), "{:?}", error);
            if let (Some(error), Some(first)) = (&error, &first) {
                prop_assert!(error.starts_with(first.as_str()), "{error}, not {first}");
            }
        }

        /// A scenario gives back exactly the steps it was written from.
        #[test]
        fn reads_the_steps_a_scenario_gives(Scenario { steps, text } in scenario()) {
            let parsed = parse(&text).map_err(|err| TestCaseError::fail(format!("{err:#}")))?;
            prop_assert_eq!(parsed, steps, "{}", text);
        }

        /// A line that is not a command is refused by its number.
        #[test]
        fn names_the_line_of_a_mistake(
            Scenario { text, .. } in scenario(),
            mistake in select(vec![
                r#"pause "x""#,
                "key dwon",
                r#"type "open"#,
                "sleep 5",
                "shot ../x",
                r#"send "\xZZ""#,
                r#""text" wait"#,
                "settle now",
                "key",
                "wait",
                r#"type "\xff""#,
            ]),
            at in any::<Index>(),
        ) {
            let mut lines: Vec<&str> = text.lines().collect();
            let at = at.index(lines.len() + 1);
            lines.insert(at, mistake);
            let error = parse(&lines.join("\n")).err().map(|err| format!("{err:#}"));
            let named = format!("line {}: ", at + 1);
            prop_assert!(
                error.as_ref().is_some_and(|error| error.starts_with(&named)),
                "{mistake} on {named}gives {error:?}"
            );
        }
    }
}
