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

/// freeze's `base` preset with ghostshot's padding, and the theme's background instead of a fixed
/// one.
const BASE: &str = r#"{ "font": { "family": "JetBrains Mono" } }"#;

/// freeze's `full` preset, adapted as `base` is.
const FULL: &str = indoc! {r#"
    {
        "window": true,
        "border": { "radius": 8, "width": 1 },
        "shadow": { "blur": 24, "y": 12 },
        "margin": [50, 60, 70, 60],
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
/// The user's config is `$XDG_CONFIG_HOME/ghostshot/user.json`, or under `~/.config` when that is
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
    parse(&text).wrap_err_with(|| format!("config {selection}"))
}

/// Parses a config's JSON text.
///
/// # Errors
///
/// Returns an error when the text is not a config, or sets a value out of range; the error names
/// the key.
pub fn parse(text: &str) -> eyre::Result<Config> {
    let raw: Raw = serde_json::from_str(text).wrap_err("not ghostshot's or freeze's JSON")?;
    raw.into_config()
}

fn user_config() -> eyre::Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        // The XDG specification ignores a relative directory.
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".config")))
        .ok_or_else(|| eyre::eyre!("there is no home directory to find the user's config in"))?;
    Ok(base.join("ghostshot").join("user.json"))
}

fn read(path: &PathBuf) -> eyre::Result<String> {
    std::fs::read_to_string(path).wrap_err_with(|| format!("failed to read {}", path.display()))
}

/// A config as freeze writes it, with ghostshot's `shadow.color` and `variants`.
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
    use proptest::collection::vec;
    use proptest::prelude::*;
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::grid::Rgb;
    use crate::options::strategy::options;
    use crate::render::{Rgba, Sides};

    /// Variant names in the order `serde_json`'s map writes them, which is the config's order.
    const NAMES: [&str; 3] = ["Light", "dark", "dim"];

    /// Keys of a config, at any depth, for generating JSON that comes close to one.
    const KEYS: [&str; 22] = [
        "theme",
        "variants",
        "window",
        "padding",
        "margin",
        "background",
        "width",
        "height",
        "border",
        "shadow",
        "font",
        "line_height",
        "radius",
        "color",
        "blur",
        "x",
        "y",
        "family",
        "file",
        "size",
        "ligatures",
        "dark",
    ];

    /// The keys whose values ghostshot checks once the JSON has parsed.
    const CHECKED: [&str; 14] = [
        "padding",
        "margin",
        "background",
        "width",
        "height",
        "border.radius",
        "border.width",
        "border.color",
        "shadow.blur",
        "shadow.x",
        "shadow.y",
        "shadow.color",
        "font.size",
        "line_height",
    ];

    /// A value out of range at a key, and how the error names the key.
    #[derive(Debug, Clone, Copy)]
    struct Fault {
        path: &'static [&'static str],
        value: &'static str,
        key: &'static str,
    }

    const FAULTS: [Fault; 7] = [
        Fault {
            path: &["shadow", "blur"],
            value: "99",
            key: "shadow.blur",
        },
        Fault {
            path: &["width"],
            value: "-1",
            key: "width",
        },
        Fault {
            path: &["font", "size"],
            value: "0",
            key: "font.size",
        },
        Fault {
            path: &["line_height"],
            value: "11",
            key: "line_height",
        },
        Fault {
            path: &["border", "color"],
            value: r#""red""#,
            key: "border.color",
        },
        Fault {
            path: &["shadow", "color"],
            value: r##""#12345""##,
            key: "shadow.color",
        },
        Fault {
            path: &["margin"],
            value: "[1, 2, 3]",
            key: "margin",
        },
    ];

    /// Sets the value at `path` in `object`, adding the objects on the way.
    fn insert(object: &mut Map<String, Value>, path: &[&str], value: Value) {
        match path {
            [] => {}
            [key] => {
                object.insert((*key).to_owned(), value);
            }
            [key, rest @ ..] => {
                let inner = object.entry(*key).or_insert_with(|| json!({}));
                if let Value::Object(inner) = inner {
                    insert(inner, rest, value);
                }
            }
        }
    }

    fn hex(Rgb { r, g, b }: Rgb) -> String {
        format!("#{r:02x}{g:02x}{b:02x}")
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
        let mut object = Map::new();
        let numbers = [
            (&["width"][..], width),
            (&["height"], height),
            (&["border", "radius"], border_radius),
            (&["border", "width"], border_width),
            (&["shadow", "blur"], shadow_blur),
            (&["shadow", "x"], shadow_x),
            (&["shadow", "y"], shadow_y),
            (&["font", "size"], font_size),
            (&["line_height"], line_height),
        ];
        for (path, number) in numbers {
            if let Some(number) = number {
                insert(&mut object, path, json!(number));
            }
        }
        if let Some(window) = window {
            insert(&mut object, &["window"], json!(window));
        }
        if let Some(padding) = padding {
            insert(&mut object, &["padding"], sides(*padding));
        }
        if let Some(margin) = margin {
            insert(&mut object, &["margin"], sides(*margin));
        }
        if let Some(background) = background {
            insert(&mut object, &["background"], json!(hex(*background)));
        }
        if let Some(color) = border_color {
            insert(&mut object, &["border", "color"], json!(hex(*color)));
        }
        if let Some(Rgba { r, g, b, a }) = shadow_color {
            let color = format!("#{r:02x}{g:02x}{b:02x}{a:02x}");
            insert(&mut object, &["shadow", "color"], json!(color));
        }
        match typeface {
            None => {}
            Some(Typeface::Family(family)) => {
                insert(&mut object, &["font", "family"], json!(family));
            }
            // One file is a string; with several, a family stands beside them, as freeze saves
            // its label, and the files win.
            Some(Typeface::Files(files)) => match files.as_slice() {
                [file] => {
                    insert(&mut object, &["font", "file"], json!(file));
                }
                files => {
                    insert(&mut object, &["font", "file"], json!(files));
                    insert(&mut object, &["font", "family"], json!("JetBrains Mono"));
                }
            },
        }
        object
    }

    /// JSON of a config's keys at any depth with values of any type, most of them wrong.
    fn json_value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            (-20_000.0..20_000.0_f64).prop_map(Value::from),
            "[#a-z0-9 ,.-]{0,8}".prop_map(Value::from),
        ];
        leaf.prop_recursive(3, 24, 4, |inner| {
            prop_oneof![
                vec(inner.clone(), 0..4).prop_map(Value::from),
                vec((prop::sample::select(&KEYS[..]), inner), 0..4).prop_map(|entries| {
                    Value::Object(
                        entries
                            .into_iter()
                            .map(|(key, value)| (key.to_owned(), value))
                            .collect(),
                    )
                }),
            ]
        })
    }

    proptest! {
        /// Any text, JSON or not, parses or is refused with an error that says where, and never
        /// panics.
        #[test]
        fn parses_any_text_without_panicking(
            text in prop_oneof![any::<String>(), json_value().prop_map(|value| value.to_string())],
        ) {
            if let Err(err) = parse(&text) {
                let message = format!("{err:#}");
                let placed = message.starts_with("not ghostshot's or freeze's JSON: ")
                    || message.starts_with("variants.")
                    || CHECKED.iter().any(|key| message.starts_with(&format!("{key}: ")));
                prop_assert!(placed, "{message}");
            }
        }

        /// A config gives back the themes and options it sets, its variants' too, in its order.
        #[test]
        fn reads_the_values_a_config_sets(
            options in options(),
            variants in vec(options(), 0..=3),
            theme in prop_oneof![
                Just(None),
                Just(Some(Vec::new())),
                "[A-Z][a-z ]{0,10}".prop_map(|theme| Some(vec![theme])),
                vec("[A-Z][a-z ]{0,10}", 1..=3).prop_map(Some),
            ],
        ) {
            let mut object = to_json(&options);
            let mut expected = Config {
                themes: Vec::new(),
                options: options.clone(),
                variants: Vec::new(),
            };
            // A list of one theme is written as a single theme without a variant name.
            match theme.as_deref() {
                None => {}
                Some([theme]) => {
                    object.insert("theme".to_owned(), json!(theme));
                    expected.themes.push(ThemeChoice {
                        variant: None,
                        theme: theme.clone(),
                    });
                }
                Some(themes) => {
                    let mut map = Map::new();
                    for (name, theme) in NAMES.iter().zip(themes) {
                        map.insert((*name).to_owned(), json!(theme));
                        expected.themes.push(ThemeChoice {
                            variant: Some((*name).to_owned()),
                            theme: theme.clone(),
                        });
                    }
                    object.insert("theme".to_owned(), Value::Object(map));
                }
            }
            if !variants.is_empty() {
                let mut map = Map::new();
                for (name, options) in NAMES.iter().zip(&variants) {
                    map.insert((*name).to_owned(), Value::Object(to_json(options)));
                    expected.variants.push(((*name).to_owned(), options.clone()));
                }
                object.insert("variants".to_owned(), Value::Object(map));
            }
            let text = Value::Object(object).to_string();
            let config = parse(&text).map_err(|err| TestCaseError::fail(format!("{err:#}")))?;
            prop_assert_eq!(config, expected, "{}", text);
        }

        /// A value out of range is refused with an error that names its key, and its variant.
        #[test]
        fn names_the_key_of_a_value_out_of_range(
            options in options(),
            fault in prop::sample::select(&FAULTS[..]),
            in_variant in any::<bool>(),
        ) {
            let Fault { path, value, key } = fault;
            let value: Value = serde_json::from_str(value)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            let mut object = to_json(&options);
            let prefix = if in_variant {
                let mut variant = to_json(&options);
                insert(&mut variant, path, value);
                insert(&mut object, &["variants", "dark"], Value::Object(variant));
                "variants.dark: "
            } else {
                insert(&mut object, path, value);
                ""
            };
            let text = Value::Object(object).to_string();
            let error = parse(&text).err().map(|err| format!("{err:#}"));
            let named = format!("{prefix}{key}: ");
            prop_assert!(
                error.as_ref().is_some_and(|error| error.starts_with(&named)),
                "{text} gives {error:?}, not an error about {named}"
            );
        }
    }
}
