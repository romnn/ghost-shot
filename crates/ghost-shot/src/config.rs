//! Config files in freeze's JSON, the built-in presets, and the options each variant overrides.

use std::fmt;
use std::marker::PhantomData;
use std::path::PathBuf;

use color_eyre::eyre::{self, WrapErr as _};
use indoc::indoc;
use serde::Deserialize;
use serde::de::{IgnoredAny, MapAccess, Visitor};

use crate::cli::ThemeChoice;
use crate::options::{self, Options, Typeface};

/// freeze's `base` preset with ghost-shot's padding, and the theme's background instead of a fixed
/// one.
const BASE: &str = r#"{ "font": { "family": "JetBrains Mono" } }"#;

/// freeze's `full` preset, adapted as `base` is.
const FULL: &str = indoc! {r#"
    {
        "window": true,
        "border": { "radius": 8, "width": 1 },
        "shadow": { "blur": 24, "y": 12 },
        "font": { "family": "JetBrains Mono" }
    }
"#};

/// What a config sets: the themes to draw, the options for every image, and the options each
/// variant overrides.
#[derive(Debug, Default, PartialEq)]
pub struct Config {
    pub themes: Vec<ThemeChoice>,
    pub options: Options,
    pub variants: Vec<(String, Options)>,
}

/// Loads the preset `base` or `full`, the user's config for `user`, or else the config file at
/// `selection`; a file named like a preset is given as `./name`.
///
/// The user's config is `$XDG_CONFIG_HOME/ghost-shot/user.json`, or under `~/.config` when that is
/// unset or relative.
///
/// # Errors
///
/// Returns an error when the file cannot be read, is not a config, or sets a value out of range.
pub fn load(selection: &str) -> eyre::Result<Config> {
    let text = match selection {
        "base" => BASE.to_owned(),
        "full" => FULL.to_owned(),
        "user" => read(&user_config()?)?,
        path => read(&PathBuf::from(path))?,
    };
    parse(&text, selection)
}

/// Parses the JSON text of the config named `name`.
///
/// # Errors
///
/// Returns an error when the text is not a config, or sets a value out of range; the error names
/// the config and the key.
pub fn parse(text: &str, name: &str) -> eyre::Result<Config> {
    let raw: Raw = serde_json::from_str(text)
        .wrap_err_with(|| format!("config {name} is not ghost-shot's or freeze's JSON"))?;
    raw.into_config().wrap_err_with(|| format!("config {name}"))
}

fn user_config() -> eyre::Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        // The XDG specification ignores a relative directory.
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".config")))
        .ok_or_else(|| eyre::eyre!("there is no home directory to find the user's config in"))?;
    Ok(base.join("ghost-shot").join("user.json"))
}

fn read(path: &PathBuf) -> eyre::Result<String> {
    std::fs::read_to_string(path).wrap_err_with(|| format!("failed to read {}", path.display()))
}

/// A config as freeze writes it, with ghost-shot's `shadow.color` and `variants`.
///
/// Keys of freeze's that do not apply to a terminal screenshot are accepted and ignored; any other
/// key is an error, so a misspelled one never draws a plausible but wrong image.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    theme: Option<RawTheme>,
    variants: Option<Ordered<Raw>>,
    window: Option<bool>,
    padding: Option<RawSides>,
    margin: Option<RawSides>,
    background: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    border: Option<RawBorder>,
    shadow: Option<RawShadow>,
    font: Option<RawFont>,
    line_height: Option<f32>,
    // freeze's code highlighting, line selection and own settings, accepted and dropped.
    #[serde(rename = "language")]
    _language: Option<IgnoredAny>,
    #[serde(rename = "wrap")]
    _wrap: Option<IgnoredAny>,
    #[serde(rename = "show_line_numbers")]
    _show_line_numbers: Option<IgnoredAny>,
    #[serde(rename = "output")]
    _output: Option<IgnoredAny>,
    #[serde(rename = "config")]
    _config: Option<IgnoredAny>,
    #[serde(rename = "version")]
    _version: Option<IgnoredAny>,
    #[serde(rename = "Input")]
    _input: Option<IgnoredAny>,
    #[serde(rename = "Interactive")]
    _interactive: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBorder {
    radius: Option<f32>,
    width: Option<f32>,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShadow {
    blur: Option<f32>,
    x: Option<f32>,
    y: Option<f32>,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFont {
    family: Option<String>,
    file: Option<RawFiles>,
    size: Option<f32>,
    // Every cell is shaped on its own, so there are no ligatures to turn on.
    #[serde(rename = "ligatures")]
    _ligatures: Option<IgnoredAny>,
}

/// Lengths as freeze takes them: a number, a list of them, or a string such as `"0"`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawSides {
    One(f32),
    List(Vec<f32>),
    Text(String),
}

/// One font file, as freeze takes it, or several faces.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawFiles {
    One(PathBuf),
    List(Vec<PathBuf>),
}

/// A theme for one image, or an object of variant names and themes, in the file's order.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawTheme {
    One(String),
    Variants(Ordered<String>),
}

/// An object's entries in the file's order, duplicates kept, so the first variant stays first and
/// a repeated name is reported rather than lost.
struct Ordered<T>(Vec<(String, T)>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OrderedVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for OrderedVisitor<T> {
            type Value = Ordered<T>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered<T>, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Ordered(entries))
            }
        }
        deserializer.deserialize_map(OrderedVisitor(PhantomData))
    }
}

impl Raw {
    fn into_config(self) -> eyre::Result<Config> {
        let themes = match &self.theme {
            Some(RawTheme::Variants(Ordered(variants))) => variants
                .iter()
                .map(|(variant, theme)| ThemeChoice {
                    variant: Some(variant.clone()),
                    theme: theme.clone(),
                })
                .collect(),
            _ => self
                .theme_name()
                .map(|theme| ThemeChoice {
                    variant: None,
                    theme: theme.to_owned(),
                })
                .into_iter()
                .collect(),
        };
        let mut variants: Vec<(String, Options)> = Vec::new();
        for (name, raw) in self.variants.iter().flat_map(|Ordered(entries)| entries) {
            if variants
                .iter()
                .any(|(other, _)| other.eq_ignore_ascii_case(name))
            {
                eyre::bail!("variants.{name} is given twice");
            }
            if raw.theme.is_some() || raw.variants.is_some() {
                eyre::bail!(
                    "variants.{name} sets a theme or variants, which only the top level sets"
                );
            }
            let options = raw.options().wrap_err_with(|| format!("variants.{name}"))?;
            variants.push((name.clone(), options));
        }
        Ok(Config {
            themes,
            options: self.options()?,
            variants,
        })
    }

    /// The theme a single `theme` names, unless it is empty or freeze's `charm`, a syntax theme.
    fn theme_name(&self) -> Option<&str> {
        match &self.theme {
            Some(RawTheme::One(theme)) if !theme.is_empty() && theme != "charm" => Some(theme),
            _ => None,
        }
    }

    fn options(&self) -> eyre::Result<Options> {
        let check = |key: &str, result: Result<f32, String>| {
            result.map_err(|err| eyre::eyre!("{key}: {err}"))
        };
        let number = |key: &str, value: Option<f32>, valid: fn(f32) -> Result<f32, String>| {
            value.map(|value| check(key, valid(value))).transpose()
        };
        let border = self.border.as_ref();
        let shadow = self.shadow.as_ref();
        let font = self.font.as_ref();
        Ok(Options {
            window: self.window,
            padding: sides("padding", self.padding.as_ref())?,
            margin: sides("margin", self.margin.as_ref())?,
            background: color("background", self.background.as_deref(), options::parse_rgb)?,
            width: number("width", self.width, options::length)?,
            height: number("height", self.height, options::length)?,
            border_radius: number(
                "border.radius",
                border.and_then(|b| b.radius),
                options::length,
            )?,
            border_width: number(
                "border.width",
                border.and_then(|b| b.width),
                options::length,
            )?,
            border_color: color(
                "border.color",
                border.and_then(|b| b.color.as_deref()),
                options::parse_rgb,
            )?,
            shadow_blur: number("shadow.blur", shadow.and_then(|s| s.blur), options::blur)?,
            shadow_x: number("shadow.x", shadow.and_then(|s| s.x), options::offset)?,
            shadow_y: number("shadow.y", shadow.and_then(|s| s.y), options::offset)?,
            shadow_color: color(
                "shadow.color",
                shadow.and_then(|s| s.color.as_deref()),
                options::parse_rgba,
            )?,
            typeface: font.and_then(RawFont::typeface),
            font_size: number("font.size", font.and_then(|f| f.size), options::font_size)?,
            line_height: number("line_height", self.line_height, options::line_height)?,
        })
    }
}

impl RawFont {
    /// The file or files, which win over the family as in freeze, or else the family; an empty
    /// string, as freeze saves an unset one, sets neither.
    fn typeface(&self) -> Option<Typeface> {
        let files = match &self.file {
            Some(RawFiles::One(file)) => vec![file.clone()],
            Some(RawFiles::List(files)) => files.clone(),
            None => Vec::new(),
        };
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter(|file| !file.as_os_str().is_empty())
            .collect();
        if !files.is_empty() {
            return Some(Typeface::Files(files));
        }
        self.family
            .as_ref()
            .filter(|family| !family.is_empty())
            .map(|family| Typeface::Family(family.clone()))
    }
}

fn sides(key: &str, value: Option<&RawSides>) -> eyre::Result<Option<crate::render::Sides>> {
    let parsed = match value {
        None => return Ok(None),
        Some(RawSides::One(length)) => options::sides(&[*length]),
        Some(RawSides::List(lengths)) => options::sides(lengths),
        Some(RawSides::Text(text)) => options::parse_sides(text),
    };
    parsed.map(Some).map_err(|err| eyre::eyre!("{key}: {err}"))
}

/// The color `value` gives, where an empty string, as freeze saves an unset one, gives none.
fn color<T>(
    key: &str,
    value: Option<&str>,
    parse: fn(&str) -> Result<T, String>,
) -> eyre::Result<Option<T>> {
    value
        .filter(|value| !value.is_empty())
        .map(|value| parse(value).map_err(|err| eyre::eyre!("{key}: {err}")))
        .transpose()
}

#[cfg(test)]
mod tests {
    use indoc::formatdoc;
    use proptest::collection::vec;
    use proptest::prelude::*;
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::grid::Rgb;
    use crate::options::strategy::options;
    use crate::render::{Rgba, Sides};

    /// Names of variants, distinct in any case.
    const NAMES: [&str; 3] = ["dark", "Light", "dim"];

    /// A value out of range at a key, which is `section.key` when it has a section.
    #[derive(Debug, Clone, Copy)]
    struct Fault {
        section: Option<&'static str>,
        key: &'static str,
        value: &'static str,
    }

    const FAULTS: [Fault; 7] = [
        Fault {
            section: Some("shadow"),
            key: "blur",
            value: "99",
        },
        Fault {
            section: None,
            key: "width",
            value: "-1",
        },
        Fault {
            section: Some("font"),
            key: "size",
            value: "0",
        },
        Fault {
            section: None,
            key: "line_height",
            value: "11",
        },
        Fault {
            section: Some("border"),
            key: "color",
            value: r#""red""#,
        },
        Fault {
            section: Some("shadow"),
            key: "color",
            value: r##""#12345""##,
        },
        Fault {
            section: None,
            key: "margin",
            value: "[1, 2, 3]",
        },
    ];

    fn hex(Rgb { r, g, b }: Rgb) -> Value {
        json!(format!("#{r:02x}{g:02x}{b:02x}"))
    }

    /// Sides in the shortest of freeze's forms: one number, a `"vertical, horizontal"` string,
    /// or a list of four.
    fn sides(sides: Sides) -> Value {
        let Sides {
            top,
            right,
            bottom,
            left,
        } = sides;
        let all = Sides {
            top,
            right: top,
            bottom: top,
            left: top,
        };
        let pair = Sides {
            top,
            right,
            bottom: top,
            left: right,
        };
        if sides == all {
            json!(top)
        } else if sides == pair {
            json!(format!("{top}, {right}"))
        } else {
            json!([top, right, bottom, left])
        }
    }

    /// The object of the keys that have a value.
    fn section<const N: usize>(entries: [(&str, Option<Value>); N]) -> Map<String, Value> {
        entries
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value?)))
            .collect()
    }

    /// The JSON object of a config that sets `options`.
    fn to_json(options: &Options) -> Map<String, Value> {
        let Options {
            window,
            padding,
            margin,
            background,
            width,
            height,
            border_radius,
            border_width,
            border_color,
            shadow_blur,
            shadow_x,
            shadow_y,
            shadow_color,
            typeface,
            font_size,
            line_height,
        } = options;
        let border = section([
            ("radius", border_radius.map(Value::from)),
            ("width", border_width.map(Value::from)),
            ("color", border_color.map(hex)),
        ]);
        let shadow_color =
            shadow_color.map(|Rgba { r, g, b, a }| json!(format!("#{r:02x}{g:02x}{b:02x}{a:02x}")));
        let shadow = section([
            ("blur", shadow_blur.map(Value::from)),
            ("x", shadow_x.map(Value::from)),
            ("y", shadow_y.map(Value::from)),
            ("color", shadow_color),
        ]);
        // One file is a string; with several, a family stands beside them, as freeze saves its
        // label, and the files win.
        let (family, file) = match typeface {
            None => (None, None),
            Some(Typeface::Family(family)) => (Some(json!(family)), None),
            Some(Typeface::Files(files)) => match files.as_slice() {
                [file] => (None, Some(json!(file))),
                files => (Some(json!("JetBrains Mono")), Some(json!(files))),
            },
        };
        let font = section([
            ("family", family),
            ("file", file),
            ("size", font_size.map(Value::from)),
        ]);
        let nested =
            |object: Map<String, Value>| (!object.is_empty()).then_some(Value::Object(object));
        section([
            ("window", window.map(Value::from)),
            ("padding", padding.map(sides)),
            ("margin", margin.map(sides)),
            ("background", background.map(hex)),
            ("width", width.map(Value::from)),
            ("height", height.map(Value::from)),
            ("line_height", line_height.map(Value::from)),
            ("border", nested(border)),
            ("shadow", nested(shadow)),
            ("font", nested(font)),
        ])
    }

    /// The text of an object's member, `"key": value`.
    fn member(key: &str, value: &str) -> String {
        format!("{}: {value}", json!(key))
    }

    /// The text of an object with `members` in their order, which `serde_json`'s map would sort.
    fn object(members: &[String]) -> String {
        format!("{{{}}}", members.join(", "))
    }

    /// Sets `fault`'s value in `object`.
    fn inject(object: &mut Map<String, Value>, fault: Fault) -> Result<(), TestCaseError> {
        let Fault {
            section,
            key,
            value,
        } = fault;
        let value: Value =
            serde_json::from_str(value).map_err(|err| TestCaseError::fail(err.to_string()))?;
        let object = match section {
            None => object,
            Some(section) => {
                let section = object.entry(section).or_insert_with(|| json!({}));
                section
                    .as_object_mut()
                    .ok_or_else(|| TestCaseError::fail("a section is not an object"))?
            }
        };
        object.insert(key.to_owned(), value);
        Ok(())
    }

    proptest! {
        /// Any text parses or is refused, and never panics.
        #[test]
        fn parses_any_text_without_panicking(text in any::<String>()) {
            drop(parse(&text, "any"));
        }

        /// A config cut short, or with text after its end, is refused as not JSON, with the
        /// line and column `serde_json` finds the mistake at.
        #[test]
        fn locates_the_mistake_in_malformed_json(
            options in options(),
            cut in any::<prop::sample::Index>(),
            truncate in any::<bool>(),
        ) {
            let text = serde_json::to_string_pretty(&Value::Object(to_json(&options)))
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            // Any proper prefix of an object is unfinished, and nothing may follow its end.
            let text = if truncate {
                let cut = cut.index(text.len());
                text.get(..cut).unwrap_or_default().to_owned()
            } else {
                formatdoc! {"
                    {text}
                    ,"}
            };
            let err = parse(&text, "test")
                .err()
                .ok_or_else(|| TestCaseError::fail(format!("{text} parsed")))?;
            let json = err
                .chain()
                .find_map(|cause| cause.downcast_ref::<serde_json::Error>())
                .ok_or_else(|| TestCaseError::fail(format!("{err:#} is no JSON error")))?;
            let message = format!("{err:#}");
            let located = format!("at line {} column {}", json.line(), json.column());
            prop_assert!(
                message.starts_with("config test is not ghost-shot's or freeze's JSON: ")
                    && message.contains(&located),
                "{} does not say {}",
                message,
                located
            );
        }

        /// A config gives back the themes and options it sets, its variants' too, in the order
        /// the file gives them.
        #[test]
        fn reads_the_values_a_config_sets(
            options in options(),
            variants in vec(options(), 0..=3),
            names in Just(NAMES.to_vec()).prop_shuffle(),
            theme in prop_oneof![
                Just(None),
                Just(Some(Vec::new())),
                "[A-Z][a-z ]{0,10}".prop_map(|theme| Some(vec![theme])),
                vec("[A-Z][a-z ]{0,10}", 1..=3).prop_map(Some),
            ],
        ) {
            let mut members: Vec<String> = to_json(&options)
                .iter()
                .map(|(key, value)| member(key, &value.to_string()))
                .collect();
            let mut expected = Config {
                themes: Vec::new(),
                options: options.clone(),
                variants: Vec::new(),
            };
            // A list of one theme is written as a single theme without a variant name.
            match theme.as_deref() {
                None => {}
                Some([theme]) => {
                    members.push(member("theme", &json!(theme).to_string()));
                    expected.themes.push(ThemeChoice {
                        variant: None,
                        theme: theme.clone(),
                    });
                }
                Some(themes) => {
                    let mut map = Vec::new();
                    for (name, theme) in names.iter().zip(themes) {
                        map.push(member(name, &json!(theme).to_string()));
                        expected.themes.push(ThemeChoice {
                            variant: Some((*name).to_owned()),
                            theme: theme.clone(),
                        });
                    }
                    members.push(member("theme", &object(&map)));
                }
            }
            if !variants.is_empty() {
                let mut map = Vec::new();
                for (name, options) in names.iter().zip(&variants) {
                    map.push(member(name, &Value::Object(to_json(options)).to_string()));
                    expected.variants.push(((*name).to_owned(), options.clone()));
                }
                members.push(member("variants", &object(&map)));
            }
            let text = object(&members);
            let config = parse(&text, "test")
                .map_err(|err| TestCaseError::fail(format!("{err:#}")))?;
            prop_assert_eq!(config, expected, "{}", text);
        }

        /// A value out of range is refused with an error that names the config, the variant if
        /// in one, and the key.
        #[test]
        fn names_the_key_of_a_value_out_of_range(
            options in options(),
            fault in prop::sample::select(&FAULTS[..]),
            in_variant in any::<bool>(),
        ) {
            let mut object = to_json(&options);
            let key = match fault.section {
                Some(section) => format!("{section}.{}", fault.key),
                None => fault.key.to_owned(),
            };
            let named = if in_variant {
                let mut variant = to_json(&options);
                inject(&mut variant, fault)?;
                object.insert("variants".to_owned(), json!({ "dark": variant }));
                format!("config test: variants.dark: {key}: ")
            } else {
                inject(&mut object, fault)?;
                format!("config test: {key}: ")
            };
            let text = Value::Object(object).to_string();
            let error = parse(&text, "test").err().map(|err| format!("{err:#}"));
            prop_assert!(
                error.as_ref().is_some_and(|error| error.starts_with(&named)),
                "{text} gives {error:?}, not an error about {named}"
            );
        }
    }
}
