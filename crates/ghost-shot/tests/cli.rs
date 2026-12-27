//! Runs the ghost-shot binary on recorded output and checks the images it writes.
//!
//! Golden images are compared byte for byte on `x86_64` Linux, where they were made; tiny-skia's
//! float paths may round a level differently elsewhere.
//! Run with `GHOST_SHOT_BLESS=1` to write new golden images after reviewing the change.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use color_eyre::eyre::{self, OptionExt as _, WrapErr as _};
use googletest::prelude::*;
use indoc::indoc;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Runs ghost-shot with `args` and `stdin`, writing to a fresh file named after `name`, and returns
/// the process's output and the image's bytes, if it wrote one.
fn ghost_shot(name: &str, args: &[&str], stdin: &[u8]) -> eyre::Result<(Output, Option<Vec<u8>>)> {
    run(&format!("{name}.png"), args, stdin)
}

/// Runs ghost-shot with `args` and `stdin`, writing to a fresh file named `file`, and returns the
/// process's output and the file's bytes, if it wrote one.
fn run(file: &str, args: &[&str], stdin: &[u8]) -> eyre::Result<(Output, Option<Vec<u8>>)> {
    let png = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file);
    if png.exists() {
        std::fs::remove_file(&png)?;
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_ghost-shot"))
        .current_dir(golden_dir())
        .args(args)
        .arg("--output")
        .arg(&png)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // A run that refuses its arguments exits before reading its input.
    let written = child.stdin.take().ok_or_eyre("no stdin")?.write_all(stdin);
    if let Err(err) = written
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(err.into());
    }
    let output = child.wait_with_output()?;
    let image = png.exists().then(|| std::fs::read(&png)).transpose()?;
    Ok((output, image))
}

/// Renders `args` and compares the image with `tests/golden/<name>.png`.
fn golden(name: &str, args: &[&str]) -> eyre::Result<()> {
    let (output, image) = ghost_shot(name, args, b"")?;
    let image = image.ok_or_else(|| {
        eyre::eyre!(
            "ghost-shot failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    // The same binary gives the same bytes on every target.
    let (_, again) = ghost_shot(&format!("{name}-again"), args, b"")?;
    assert!(
        again.as_ref() == Some(&image),
        "{name}: a second run wrote different bytes"
    );

    svg_matches_png(name, args, &image)?;

    let path = golden_dir().join(format!("{name}.png"));
    if std::env::var_os("GHOST_SHOT_BLESS").is_some() {
        std::fs::write(&path, &image)?;
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let expected =
            std::fs::read(&path).wrap_err_with(|| format!("no golden image {}", path.display()))?;
        assert!(
            image == expected,
            "{name}: the image differs from {}; review it and bless with GHOST_SHOT_BLESS=1",
            path.display()
        );
    }
    Ok(())
}

/// Each theme variant writes its own image: indexed colors and the background follow the theme,
/// while truecolor stays as recorded.
#[googletest::test]
fn writes_an_image_per_theme_variant() -> eyre::Result<()> {
    let text = b"\x1b[41m  \x1b[48;2;0;0;255m  \x1b[0m\n";
    let args = [
        "-",
        "--theme",
        "dark=Catppuccin Mocha",
        "--theme",
        "light=Catppuccin Latte",
    ];
    let (output, dark) = ghost_shot("variants", &args, text)?;
    let dark = dark.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    let light_path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("variants-light.png");
    let light = std::fs::read(&light_path)?;
    std::fs::remove_file(&light_path)?;

    // The first theme goes to --output and the second next to it; each takes its own red and
    // background, and the truecolor blue is the same in both.
    for (png, red, background) in [
        (&dark, [0xf3, 0x8b, 0xa8, 255], [0x1e, 0x1e, 0x2e, 255]),
        (&light, [0xd2, 0x0f, 0x39, 255], [0xef, 0xf1, 0xf5, 255]),
    ] {
        let (pixels, width) = decode(png)?;
        expect_that!(pixel(&pixels, width, 45, 45), some(eq(red)));
        expect_that!(
            pixel(&pixels, width, width - 45, 45),
            some(eq([0, 0, 255, 255]))
        );
        expect_that!(pixel(&pixels, width, 5, 5), some(eq(background)));
    }

    // --background wins over every theme's.
    let mut with_background = args.to_vec();
    with_background.extend(["--background", "#123456"]);
    let (_, image) = ghost_shot("variants-background", &with_background, text)?;
    let (pixels, width) = decode(&image.ok_or_eyre("no image")?)?;
    expect_that!(
        pixel(&pixels, width, 5, 5),
        some(eq([0x12, 0x34, 0x56, 255]))
    );
    Ok(())
}

/// Without a theme, an image has `default`'s dark colors, and a config's `dark` and `light`
/// variants of `default` write a dark and a light image.
#[googletest::test]
fn draws_the_default_theme_without_one() -> eyre::Result<()> {
    let text = b"\x1b[41m  \x1b[0m\n";
    let (output, plain) = ghost_shot("default", &["-"], text)?;
    let plain = plain.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;

    // An image without a theme is the image of `--theme default` and of `--theme dark=default`.
    for (name, theme) in [
        ("default-named", "default"),
        ("default-dark", "dark=default"),
    ] {
        let (_, image) = ghost_shot(name, &["-", "--theme", theme], text)?;
        expect_that!(image.as_ref(), some(eq(&plain)), "{theme}");
    }

    // A config's two variants write the same dark image to --output, and the light one next to
    // it.
    let path = config(
        "default-variants",
        r#"{ "theme": { "dark": "default", "light": "default" } }"#,
    )?;
    let (_, dark) = ghost_shot("default-variants", &["-", "-c", &path], text)?;
    expect_that!(dark.as_ref(), some(eq(&plain)));
    let light_path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("default-variants-light.png");
    let light = std::fs::read(&light_path)?;
    std::fs::remove_file(&light_path)?;

    // Dark takes GitHub Dark High Contrast's red and background, and light the deeper red on Ayu
    // Light's background.
    for (png, red, background) in [
        (&plain, [0xff, 0x94, 0x92, 255], [0x0a, 0x0c, 0x10, 255]),
        (&light, [0xd1, 0x2f, 0x1b, 255], [0xf8, 0xf9, 0xfa, 255]),
    ] {
        let (pixels, width) = decode(png)?;
        expect_that!(pixel(&pixels, width, 45, 45), some(eq(red)));
        expect_that!(pixel(&pixels, width, 5, 5), some(eq(background)));
    }
    Ok(())
}

/// Variants that cannot be told apart by their file name are refused before anything is written.
#[googletest::test]
fn refuses_variants_without_distinct_names() -> eyre::Result<()> {
    let cases: [(&str, &[&str], &str); 3] = [
        (
            "unnamed",
            &[
                "-",
                "--theme",
                "Catppuccin Mocha",
                "--theme",
                "Catppuccin Latte",
            ],
            "needs a variant name",
        ),
        (
            "same-name-in-case",
            &[
                "-",
                "--theme",
                "light=Catppuccin Mocha",
                "--theme",
                "Light=Catppuccin Latte",
            ],
            "two theme variants are named Light",
        ),
        (
            "unknown",
            &["-", "--theme", "No Such Theme"],
            "neither a built-in theme nor a theme file",
        ),
    ];
    for (name, args, message) in cases {
        let (output, image) = ghost_shot(name, args, b"text\n")?;
        expect_that!(image, none(), "{name}");
        expect_that!(
            String::from_utf8(output.stderr)?,
            contains_substring(message),
            "{name}"
        );
    }

    // Only the themes after the first need a name.
    let args = [
        "-",
        "--theme",
        "Catppuccin Mocha",
        "--theme",
        "light=Catppuccin Latte",
    ];
    let (_, image) = ghost_shot("first-unnamed", &args, b"text\n")?;
    expect_that!(image, some(anything()));
    std::fs::remove_file(Path::new(env!("CARGO_TARGET_TMPDIR")).join("first-unnamed-light.png"))?;
    Ok(())
}

/// A theme file sets any of the 256 colors, such as a lighter gray for a light image.
#[googletest::test]
fn reads_a_theme_file() -> eyre::Result<()> {
    let theme = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gray.theme");
    std::fs::write(&theme, "palette = 240=#d0d7de\n")?;
    let args = ["-", "--theme", theme.to_str().ok_or_eyre("path")?];
    let (output, image) = ghost_shot("theme-file", &args, b"\x1b[48;5;240m  \x1b[0m\n")?;
    let image = image.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    let (pixels, width) = decode(&image)?;
    expect_that!(
        pixel(&pixels, width, 45, 45),
        some(eq([0xd0, 0xd7, 0xde, 255]))
    );
    Ok(())
}

/// Writes `json` to a config file named after `name` and returns its path.
fn config(name: &str, json: &str) -> eyre::Result<String> {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.json"));
    std::fs::write(&path, json)?;
    path.to_str().map(str::to_owned).ok_or_eyre("path")
}

/// Renders with `args` and returns the image, failing with ghost-shot's error when it wrote none.
fn render(name: &str, args: &[&str]) -> eyre::Result<Vec<u8>> {
    let (output, image) = ghost_shot(name, args, b"\x1b[31mred\x1b[0m text\n")?;
    image.ok_or_else(|| eyre::eyre!("{name}: {}", String::from_utf8_lossy(&output.stderr)))
}

/// A preset is the same as giving its options as flags, and a flag wins over it.
#[googletest::test]
fn applies_presets_under_the_flags() -> eyre::Result<()> {
    let full = render("full", &["-", "-c", "full"])?;
    let flags = render(
        "full-flags",
        &[
            "-",
            "--window",
            "--border.radius",
            "8",
            "--border.width",
            "1",
            "--shadow.blur",
            "24",
            "--shadow.y",
            "12",
            "--font",
            "jetbrains-mono",
        ],
    )?;
    expect_that!(full, eq(&flags));

    // Flags can turn off the controls and keep the margin at zero.
    let undone = render(
        "full-undone",
        &[
            "-",
            "-c",
            "full",
            "--window=false",
            "--margin",
            "0",
            "--shadow.blur",
            "0",
        ],
    )?;
    let plain = render(
        "full-undone-flags",
        &[
            "-",
            "--border.radius",
            "8",
            "--border.width",
            "1",
            "--shadow.y",
            "12",
            "--margin",
            "0",
            "--font",
            "jetbrains-mono",
        ],
    )?;
    expect_that!(undone, eq(&plain));
    Ok(())
}

/// A config's themes keep the file's order, and a variant overrides single options of the
/// config's for its own image.
#[googletest::test]
fn applies_variant_options_to_their_image() -> eyre::Result<()> {
    let path = config(
        "variants",
        indoc! {r##"
            {
                "theme": { "light": "Catppuccin Latte", "dark": "Catppuccin Mocha" },
                "margin": 10,
                "shadow": { "blur": 4, "color": "#00000080" },
                "variants": { "Dark": { "shadow": { "color": "#ff000080" } }, "light": {} }
            }
        "##},
    )?;
    let light = render("config-variants", &["-", "-c", &path])?;
    let dark_path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("config-variants-dark.png");
    let dark = std::fs::read(&dark_path)?;
    std::fs::remove_file(&dark_path)?;

    // The first theme in the file is written to --output, with the config's shadow.
    let expected_light = render(
        "config-variants-light-flags",
        &[
            "-",
            "--theme",
            "Catppuccin Latte",
            "-m",
            "10",
            "--shadow.blur",
            "4",
            "--shadow.color",
            "#00000080",
        ],
    )?;
    expect_that!(light, eq(&expected_light));
    // The dark image keeps the config's blur and takes its variant's color.
    let expected_dark = render(
        "config-variants-dark-flags",
        &[
            "-",
            "--theme",
            "Catppuccin Mocha",
            "-m",
            "10",
            "--shadow.blur",
            "4",
            "--shadow.color",
            "#ff000080",
        ],
    )?;
    expect_that!(dark, eq(&expected_dark));

    // Themes on the command line replace the config's, and leave the light variant unused.
    let only_dark = render(
        "config-variants-only-dark",
        &["-", "-c", &path, "--theme", "dark=Catppuccin Mocha"],
    )?;
    expect_that!(only_dark, eq(&expected_dark));
    Ok(())
}

/// A font given on the command line replaces the config's whole, file and all.
#[googletest::test]
fn replaces_a_configs_font_with_the_flags() -> eyre::Result<()> {
    let path = config(
        "font",
        r#"{ "font": { "file": "missing.ttf", "size": 20 } }"#,
    )?;
    let image = render(
        "config-font",
        &["-", "-c", &path, "--font.family", "JetBrains Mono"],
    )?;
    let flags = render(
        "config-font-flags",
        &["-", "--font", "jetbrains-mono", "--font.size", "20"],
    )?;
    expect_that!(image, eq(&flags));
    Ok(())
}

/// freeze's own presets load as they are, and keys ghost-shot does not know are refused.
#[googletest::test]
fn reads_freeze_configs() -> eyre::Result<()> {
    // freeze 0.2.2's configurations/base.json.
    let freeze = config(
        "freeze-base",
        indoc! {r##"
            {
                "window": false,
                "theme": "charm",
                "border": { "radius": 0, "width": 0, "color": "#515151" },
                "shadow": { "blur": 0, "x": 0, "y": 0 },
                "padding": [20, 40, 20, 20],
                "margin": "0",
                "background": "#171717",
                "font": { "family": "JetBrains Mono", "size": 14, "ligatures": true },
                "line_height": 1.2
            }
        "##},
    )?;
    let image = render("freeze-base", &["-", "-c", &freeze])?;
    let flags = render(
        "freeze-base-flags",
        &[
            "-",
            "-p",
            "20,40,20,20",
            "-b",
            "#171717",
            "--font",
            "jetbrains-mono",
        ],
    )?;
    expect_that!(image, eq(&flags));

    for (name, json, message) in [
        (
            "misspelled",
            r#"{ "line-height": 1.5 }"#,
            "unknown field `line-height`",
        ),
        (
            "out-of-range",
            r#"{ "shadow": { "blur": 99 } }"#,
            "shadow.blur",
        ),
        (
            "path-variant",
            r#"{ "theme": { "dark": "Catppuccin Mocha", "light/preview": "Catppuccin Latte" } }"#,
            r#""light/preview" is not letters, digits"#,
        ),
        (
            "twice",
            r#"{ "theme": { "dark": "Catppuccin Mocha" }, "variants": { "dark": {}, "Dark": {} } }"#,
            "variants.Dark is given twice",
        ),
        (
            "unused-variant",
            r#"{ "theme": { "dark": "Catppuccin Mocha" }, "variants": { "lihgt": {} } }"#,
            "variants.lihgt is not the name of a theme variant",
        ),
    ] {
        let path = config(name, json)?;
        let (output, image) = ghost_shot(name, &["-", "-c", &path], b"text\n")?;
        expect_that!(image, none(), "{name}");
        expect_that!(
            String::from_utf8(output.stderr)?,
            contains_substring(message),
            "{name}"
        );
    }
    Ok(())
}

/// A command's output, captured until it ends, renders as the same output from a file does.
#[cfg(unix)]
#[googletest::test]
fn captures_a_commands_output() -> eyre::Result<()> {
    let text = r"\033[1;32mhello\033[0m world\n";
    let captured = render("execute", &["-x", &format!("printf '{text}'")])?;
    let (_, file) = ghost_shot("execute-file", &["-"], b"\x1b[1;32mhello\x1b[0m world\r\n")?;
    expect_that!(file, some(eq(&captured)));
    Ok(())
}

/// A scenario drives a program that queries the terminal and reads its input, one image per shot
/// and variant.
#[cfg(unix)]
#[googletest::test]
fn runs_a_scenario() -> eyre::Result<()> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("scenario");
    std::fs::create_dir_all(&dir)?;
    let app = dir.join("app.sh");
    // The program waits for the device attributes reply before it draws, as many programs do; it
    // turns echo off first, as a reply can arrive before `read` would.
    std::fs::write(
        &app,
        indoc! {r#"
            stty -echo
            printf '\033[c'
            IFS= read -rd c reply
            stty echo
            printf 'ready %s\r\n' "${reply#?[}"
            while IFS= read -r line; do printf 'got: %s\r\n' "$line"; done
        "#},
    )?;
    let scenario = dir.join("scenario.txt");
    std::fs::write(
        &scenario,
        indoc! {r#"
            wait "ready"
            type "hello\r"
            wait "got: hello"
            shot one
            key w o enter
            shot two
        "#},
    )?;
    let output = Command::new(env!("CARGO_BIN_EXE_ghost-shot"))
        .args(["-x", &format!("bash {}", app.display()), "--size", "30x4"])
        .args(["--scenario".as_ref(), scenario.as_os_str()])
        .args([
            "--theme",
            "dark=Catppuccin Mocha",
            "--theme",
            "light=Catppuccin Latte",
        ])
        .args(["-o".as_ref(), dir.join("shot.png").as_os_str()])
        .output()?;
    expect_that!(
        output.status.success(),
        eq(true),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Each shot writes its own image and its variant's, as the screen was at the shot.
    for (name, screen, theme) in [
        (
            "one",
            indoc! {"
                ready ?62;22
                hello
                got: hello"},
            "Catppuccin Mocha",
        ),
        (
            "one-light",
            indoc! {"
                ready ?62;22
                hello
                got: hello"},
            "Catppuccin Latte",
        ),
        // The fifth line scrolls the first off the four rows.
        (
            "two",
            indoc! {"
                got: hello
                wo
                got: wo"},
            "Catppuccin Mocha",
        ),
    ] {
        let image = std::fs::read(dir.join(format!("{name}.png")))?;
        let args = ["-", "--size", "30x4", "--theme", theme];
        let (_, expected) = ghost_shot(&format!("scenario-{name}"), &args, screen.as_bytes())?;
        expect_that!(expected, some(eq(&image)), "{name}");
    }
    Ok(())
}

/// A program that never settles or never ends stops at the timeout; this one waits for input.
#[googletest::test]
fn stops_at_the_timeout() -> eyre::Result<()> {
    let command = format!("{:?} -", env!("CARGO_BIN_EXE_ghost-shot"));
    let args = ["-x", &command, "--size", "20x2", "--timeout", "1s"];
    let (output, image) = ghost_shot("timeout", &args, b"")?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("did not settle within the 1s timeout")
    );
    Ok(())
}

/// A command's screen is captured in Windows' pseudo-console as elsewhere.
#[googletest::test]
fn captures_a_commands_screen() -> eyre::Result<()> {
    let command = format!("{:?} --version", env!("CARGO_BIN_EXE_ghost-shot"));
    let (output, image) = ghost_shot("version", &["-x", &command, "--size", "30x3"], b"")?;
    let image = image.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    let version = format!("ghost-shot {}", env!("CARGO_PKG_VERSION"));
    let (_, expected) = ghost_shot("version-file", &["-", "--size", "30x3"], version.as_bytes())?;
    expect_that!(expected, some(eq(&image)));
    Ok(())
}

/// A command that fails, floods its output, or ends inside a synchronized update writes no
/// image, and neither does one given a directory that is none.
#[cfg(unix)]
#[googletest::test]
fn refuses_commands_that_go_wrong() -> eyre::Result<()> {
    // Asks for the cursor position in a loop without ever reading the answers.
    let deaf = r#"sh -c 'stty raw -echo; while :; do printf "\033[6n"; done'"#;
    let cases: [(&str, &[&str], &str); 8] = [
        (
            "deaf",
            &["-x", deaf, "--size", "20x2", "--timeout", "5s"],
            "the command",
        ),
        (
            "failed",
            &["-x", "sh -c 'echo; echo fatal: no such thing; exit 9'"],
            indoc! {"
                the command failed, Exited with code 9; its screen showed:
                fatal: no such thing
            "},
        ),
        (
            "failed-late",
            &["-x", "sh -c 'seq 100000; echo fatal; exit 9'"],
            indoc! {"
                100000
                fatal
            "},
        ),
        (
            // Crashed within a synchronized update.
            "failed-held",
            &[
                "-x",
                r"sh -c 'printf \\033[?2026hfatal; exit 9'",
                "--size",
                "20x2",
            ],
            indoc! {"
                its screen showed:
                fatal
            "},
        ),
        (
            // The background process keeps the terminal open after the command failed.
            "failed-in-front",
            &[
                "-x",
                r#"sh -c 'trap "" HUP; sleep 12 & echo fatal; exit 9'"#,
                "--size",
                "20x2",
            ],
            indoc! {"
                the command failed, Exited with code 9; its screen showed:
                fatal
            "},
        ),
        ("flood", &["-x", "yes", "--timeout", "1s"], "the command"),
        (
            "ended-held",
            &["-x", r"printf '\033[?2026hpartial'", "--size", "20x2"],
            "synchronized update",
        ),
        (
            "cwd",
            &["-x", "pwd", "--cwd", "no-such-directory"],
            "is not a directory",
        ),
    ];
    for (name, args, message) in cases {
        let started = std::time::Instant::now();
        let (output, image) = ghost_shot(name, args, b"")?;
        expect_that!(image, none(), "{name}");
        expect_that!(
            String::from_utf8(output.stderr)?,
            contains_substring(message),
            "{name}"
        );
        expect_that!(started.elapsed().as_secs(), lt(10), "{name}");
    }
    Ok(())
}

/// A command that leaves the terminal is captured only once it exited, and not if it failed. On
/// macOS, the terminal's output does not end before that.
#[cfg(target_os = "linux")]
#[googletest::test]
fn waits_for_a_command_that_left_the_terminal() -> eyre::Result<()> {
    let command = "sh -c 'echo fatal; exec <&- >&- 2>&-; sleep 1; exit 9'";
    let (output, image) = ghost_shot("left", &["-x", command, "--size", "20x2"], b"")?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("the command failed, Exited with code 9")
    );
    Ok(())
}

/// The screen in the error of a `wait` is the one it looked at, without what an unfinished
/// synchronized update holds back.
#[cfg(unix)]
#[googletest::test]
fn shows_the_screen_a_wait_looked_at() -> eyre::Result<()> {
    let scenario = Path::new(env!("CARGO_TARGET_TMPDIR")).join("held-wait.txt");
    std::fs::write(&scenario, "wait \"Ready\"\n")?;
    let command = r#"sh -c 'printf Starting; sleep 0.2; printf "\033[?2026h\rReady"; sleep 9'"#;
    let args = ["-x", command, "--size", "20x2", "--timeout", "1s"];
    let scenario = ["--scenario", scenario.to_str().ok_or_eyre("path")?];
    let (output, _) = ghost_shot("held-wait", &[&args[..], &scenario].concat(), b"")?;
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring(indoc! {r#"
            the command did not show "Ready" within the 1s timeout; its screen showed:
            Starting
        "#})
    );
    Ok(())
}

/// Input after the last shot, such as a key that quits, reaches the program before it is stopped.
#[cfg(unix)]
#[googletest::test]
fn lets_the_program_act_on_input_after_the_last_shot() -> eyre::Result<()> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("quit");
    std::fs::create_dir_all(&dir)?;
    let marker = dir.join("quit");
    if marker.exists() {
        std::fs::remove_file(&marker)?;
    }
    let scenario = dir.join("scenario.txt");
    std::fs::write(
        &scenario,
        indoc! {r#"
            wait "running"
            shot running
            key q
        "#},
    )?;
    let command = format!(
        // Once it quits, the program closes the terminal and cleans up before it exits.
        "bash -c 'printf running; read -rsn1 key; exec <&- >&- 2>&-; sleep 0.6; \
         [ \"$key\" = q ] && touch {}'",
        marker.display()
    );
    let scenario = scenario.to_str().ok_or_eyre("path")?;
    let args = ["-x", &command, "--size", "20x2", "--scenario", scenario];
    let (output, _) = ghost_shot("quit", &args, b"")?;
    expect_that!(
        output.status.success(),
        eq(true),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    expect_that!(marker.exists(), eq(true));
    Ok(())
}

/// A frame drawn within a synchronized update shows, and starts to settle, only when the update
/// ends, so the frame drawn soon after it is the one captured.
#[cfg(unix)]
#[googletest::test]
fn settles_on_frames_a_viewer_sees() -> eyre::Result<()> {
    let script = Path::new(env!("CARGO_TARGET_TMPDIR")).join("held.sh");
    std::fs::write(
        &script,
        indoc! {r"
            printf '\033[?2026hready'; sleep 0.7; printf '\033[?2026l'; sleep 0.1
            printf '\rfinal'; sleep 5
        "},
    )?;
    let command = format!("bash {}", script.display());
    let image = render("held", &["-x", &command, "--size", "10x1"])?;
    let (_, expected) = ghost_shot("held-file", &["-", "--size", "10x1"], b"final")?;
    expect_that!(expected, some(eq(&image)));
    Ok(())
}

/// A program that draws the same frame again and again in synchronized updates has settled.
#[cfg(unix)]
#[googletest::test]
fn settles_while_the_same_frame_is_drawn_again() -> eyre::Result<()> {
    let script = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tick.sh");
    std::fs::write(
        &script,
        indoc! {r"
            while :; do
                printf '\033[?2026h'; sleep 0.01
                printf '\033[Hready'; sleep 0.01
                printf '\033[?2026l'; sleep 0.1
            done
        "},
    )?;
    let command = format!("bash {}", script.display());
    let args = ["-x", &command, "--size", "10x1", "--timeout", "10s"];
    let image = render("tick", &args)?;
    let (_, expected) = ghost_shot("tick-file", &["-", "--size", "10x1"], b"ready")?;
    expect_that!(expected, some(eq(&image)));
    Ok(())
}

/// Keys and sleeps keep to the timeout: a key during a burst of output stops at it, and short
/// sleeps take only their own time.
#[cfg(unix)]
#[googletest::test]
fn keeps_steps_to_the_timeout() -> eyre::Result<()> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("steps");
    std::fs::create_dir_all(&dir)?;
    let keys = dir.join("keys.txt");
    std::fs::write(
        &keys,
        indoc! {"
            key a
            shot keys
        "},
    )?;
    let burst = r#"sh -c 'head -c 4000000 /dev/zero | tr "\0" a; sleep 5'"#;
    let keys = keys.to_str().ok_or_eyre("path")?;
    let started = std::time::Instant::now();
    let args = [
        "-x",
        burst,
        "--size",
        "20x2",
        "--timeout",
        "150ms",
        "--scenario",
        keys,
    ];
    let (output, _) = ghost_shot("keys", &args, b"")?;
    expect_that!(output.status.success(), eq(false));
    expect_that!(started.elapsed().as_millis(), lt(1500));

    // Twelve sleeps of 1 ms and a shot fit in a second.
    let sleeps = dir.join("sleeps.txt");
    std::fs::write(
        &sleeps,
        format!("{}shot sleeps\n", "sleep 1ms\n".repeat(12)),
    )?;
    let sleeps = sleeps.to_str().ok_or_eyre("path")?;
    let args = [
        "-x",
        "sh -c 'printf hi; sleep 5'",
        "--size",
        "20x2",
        "--timeout",
        "1s",
    ];
    let (output, _) = ghost_shot(
        "sleeps",
        &[&args[..], &["--scenario", sleeps]].concat(),
        b"",
    )?;
    expect_that!(
        output.status.success(),
        eq(true),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// Shots that would write the same file, here `a-light.png` twice, are refused before the
/// command starts.
#[googletest::test]
fn refuses_shots_that_collide() -> eyre::Result<()> {
    let scenario = Path::new(env!("CARGO_TARGET_TMPDIR")).join("collide.txt");
    std::fs::write(
        &scenario,
        indoc! {"
            shot a
            shot A-light
        "},
    )?;
    let args = [
        "-x",
        "no-such-command",
        "--size",
        "20x2",
        "--scenario",
        scenario.to_str().ok_or_eyre("path")?,
        "--theme",
        "Catppuccin Mocha",
        "--theme",
        "light=Catppuccin Latte",
    ];
    let (output, image) = ghost_shot("collide", &args, b"")?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("would write")
    );
    Ok(())
}

/// The side of the square tiles an SVG's rasterization is compared with the PNG over, in pixels.
const TILE: usize = 8;

/// The most a tile may differ on average, out of 255: anti-aliasing stays below it, while a
/// missing braille dot differs by about 60 over its tile.
const MAX_TILE_DIFFERENCE: usize = 16;

/// The difference summed over one tile's pixels.
#[derive(Debug, Clone, Default)]
struct Tile {
    difference: usize,
    pixels: usize,
}

/// Renders `args` as SVG and checks that it draws what `png` shows, apart from anti-aliasing, and
/// the same bytes on every run.
fn svg_matches_png(name: &str, args: &[&str], png: &[u8]) -> eyre::Result<()> {
    let (output, svg) = run(&format!("{name}.svg"), args, b"")?;
    let svg = svg.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    let (_, again) = run(&format!("{name}-again.svg"), args, b"")?;
    assert!(
        again.as_ref() == Some(&svg),
        "{name}: a second run wrote a different SVG"
    );

    let tree = resvg::usvg::Tree::from_data(
        &svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )?;
    let size = tree.size().to_int_size();
    let mut drawn = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_eyre("the SVG has no pixels")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut drawn.as_mut(),
    );
    let (expected, width) = decode(png)?;
    assert_eq!(
        (drawn.width(), drawn.height()),
        (
            u32::try_from(width)?,
            u32::try_from(expected.len() / 4 / width)?
        ),
        "{name}: the SVG's size differs from the PNG's"
    );
    let premultiply = |&[r, g, b, a]: &[u8; 4]| -> [u8; 4] {
        let scale = |channel: u8| {
            u8::try_from((u32::from(channel) * u32::from(a) + 127) / 255).unwrap_or(u8::MAX)
        };
        [scale(r), scale(g), scale(b), a]
    };
    // Rasterizers anti-alias edges a little differently, so pixels along an edge differ a little.
    // A shape drawn in the wrong place differs far more over the tile it falls in, and a wrong
    // color, even a slightly wrong one, over the whole image.
    let (drawn_pixels, _) = drawn.data().as_chunks::<4>();
    let (expected_pixels, _) = expected.as_chunks::<4>();
    let columns = width.div_ceil(TILE);
    let mut tiles = vec![Tile::default(); columns * (expected_pixels.len() / width).div_ceil(TILE)];
    let mut total = 0;
    for (index, (svg, png)) in drawn_pixels.iter().zip(expected_pixels).enumerate() {
        let difference = svg
            .iter()
            .zip(premultiply(png))
            .map(|(&svg, png)| usize::from(svg.abs_diff(png)))
            .max()
            .unwrap_or_default();
        total += difference;
        if let Some(tile) = tiles.get_mut(index / width / TILE * columns + index % width / TILE) {
            tile.difference += difference;
            tile.pixels += 1;
        }
    }
    let worst = tiles
        .iter()
        .map(|tile| tile.difference / tile.pixels.max(1))
        .max()
        .unwrap_or_default();
    // Anti-aliasing averages well under a level over the whole image.
    let pixels = expected_pixels.len();
    if let Err(failure) = verify_that!((worst, total), (le(MAX_TILE_DIFFERENCE), lt(pixels))) {
        let review = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-svg.png"));
        drawn.save_png(&review)?;
        eyre::bail!(
            "{name}: the SVG, drawn in {}, differs from the PNG by the first on average over its \
             worst tile, and by the second over {pixels} pixels: {failure}",
            review.display()
        );
    }
    Ok(())
}

/// A decoded PNG's RGBA pixels and its width.
fn decode(png: &[u8]) -> eyre::Result<(Vec<u8>, usize)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or_eyre("image too large")?];
    let info = reader.next_frame(&mut buffer)?;
    buffer.truncate(info.buffer_size());
    Ok((buffer, usize::try_from(info.width)?))
}

/// Text that a smaller image crops away needs no font and is not in the SVG.
#[googletest::test]
fn leaves_out_what_is_cropped_away() -> eyre::Result<()> {
    let text = indoc! {"
        heading
        second
        漢字 hidden words
    "};
    let args = ["-", "--height", "60", "--width", "90"];
    let (output, svg) = run("cropped-text.svg", &args, text.as_bytes())?;
    let svg = svg.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    // Two rows fit into the 20 points between the paddings, and six columns into the 50.
    let glyphs = String::from_utf8(svg)?.matches("<use").count();
    expect_that!(glyphs, eq(12));
    Ok(())
}

/// Backgrounds, blocks, lines and powerline shapes that touch leave no seam where the SVG is drawn at
/// another size, whose pixels the edges of the cells fall into.
#[googletest::test]
fn svg_has_no_seams_between_cells() -> eyre::Result<()> {
    let text = indoc! {"
        \x1b[41m          \x1b[0m
        \x1b[41m          \x1b[0m
        ██████████
        ▓▓▓▓▓▓▓▓▓▓
        ──────────
        \x1b[4m          \x1b[0m
        \x1b[31m\u{e0b6}\x1b[41m        \x1b[0;31m\u{e0b4}\x1b[0m
        ││││││││││
        ││││││││││
    "};
    let (output, svg) = run("seams.svg", &["-"], text.as_bytes())?;
    let svg = svg.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    let tree = resvg::usvg::Tree::from_data(
        &svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )?;
    for percent in [50_u16, 67, 130] {
        let scale = f32::from(percent) / 100.0;
        let size = tree.size().to_int_size();
        let size = size.scale_by(scale).ok_or_eyre("no size")?;
        let mut drawn = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
            .ok_or_eyre("the SVG has no pixels")?;
        let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut drawn.as_mut());

        // A cell is 17 by 34 pixels and the padding 40, so the ten cells of a row end at 210. A pixel
        // within each edge of the area is left out, since the area's edge may lie in it.
        let at = |pixels: u32| pixels * u32::from(percent) / 100;
        let (left, right) = (at(40) + 1, at(210) - 1);
        let rows =
            |first: u32, count: u32| (at(40 + 34 * first) + 1)..(at(40 + 34 * (first + count)) - 1);
        let red = |x: u32, y: u32| {
            let pixel = drawn.pixel(x, y);
            pixel.map_or(0, resvg::tiny_skia::PremultipliedColorU8::red)
        };
        // The faintest and the brightest pixel of a line, which rounding sets a few levels apart.
        let range = |line: &mut dyn Iterator<Item = u8>| {
            line.fold((u8::MAX, 0), |(low, high), red| {
                (low.min(red), high.max(red))
            })
        };
        let expect_shown = |lines: Vec<(u8, u8)>, what: &str| {
            for &(low, high) in &lines {
                expect_that!(high - low, le(4), "{what} at {scale}: {lines:?}");
            }
            expect_that!(
                lines.iter().any(|&(low, _)| low > 80),
                eq(true),
                "{what} at {scale}"
            );
        };
        for (row, what) in (0..).zip([
            "background",
            "background",
            "block",
            "shade",
            "line",
            "underline",
        ]) {
            let across = |y| range(&mut (left..right).map(|x| red(x, y)));
            expect_shown(rows(row, 1).map(across).collect(), what);
        }
        // Only the middle of a round end reaches across its cell.
        let middle = at(40 + 34 * 6 + 17);
        expect_shown(
            vec![range(&mut (left..right).map(|x| red(x, middle)))],
            "round end",
        );
        for (first, what) in [(0, "background, downward"), (7, "line, downward")] {
            let down = |x| range(&mut rows(first, 2).map(|y| red(x, y)));
            expect_shown((left..right).map(down).collect(), what);
        }
    }
    Ok(())
}

/// A window too narrow for its padding shows no screen, in the SVG as in the PNG.
#[test]
fn crops_the_screen_to_nothing() -> eyre::Result<()> {
    let args = ["styles.ansi", "--width", "30", "--padding", "20"];
    let (output, png) = ghost_shot("cropped", &args, b"")?;
    let png = png.ok_or_else(|| eyre::eyre!("{}", String::from_utf8_lossy(&output.stderr)))?;
    svg_matches_png("cropped", &args, &png)
}

/// Bold, faint, italic, inverse, invisible, every underline style and color, strikethrough,
/// overline, the 16, 256 and truecolor palettes, and backgrounds.
#[test]
fn styles() -> eyre::Result<()> {
    golden("styles", &["styles.ansi"])
}

/// Box drawing, blocks, shades, braille and powerline separators joined across cells at a line
/// height other than the default.
#[test]
fn line_art() -> eyre::Result<()> {
    golden("line-art", &["line-art.ansi", "--line-height", "1.5"])
}

/// Combining marks shaped onto their base, one of them only the fallback font has, and symbols
/// from the fallback font.
#[test]
fn unicode() -> eyre::Result<()> {
    golden("unicode", &["unicode.ansi"])
}

/// What reaches past its cell shows on the first and last row and in the last column too: accents,
/// the second line of a double underline and an italic letter.
#[test]
fn edges() -> eyre::Result<()> {
    golden("edges", &["edges.ansi"])
}

/// With a color font, emoji are drawn in color and text symbols in the text's color,
/// and a sequence of characters that is one emoji takes the two cells of one.
#[googletest::test]
fn draws_emoji() -> eyre::Result<()> {
    golden(
        "emoji",
        &[
            "emoji.ansi",
            // Has `❤`, which only the selector makes an emoji, and lacks `✔`.
            "--font",
            "source-code-pro",
            "--font.fallback",
            "../fonts/emoji.ttf",
        ],
    )
}

/// Kitty images placed directly, sent as PNG and compressed RGB, below text, below backgrounds
/// and through Unicode placeholders.
#[test]
fn kitty_images() -> eyre::Result<()> {
    golden("kitty", &["kitty.ansi", "--size", "40x12"])
}

/// freeze's window: controls, rounded corners, a border, a margin and a translucent shadow.
#[test]
fn window() -> eyre::Result<()> {
    golden(
        "window",
        &[
            "unicode.ansi",
            "--window",
            "--border.radius",
            "8",
            "--border.width",
            "1",
            "--margin",
            "30",
            "--shadow.blur",
            "10",
            "--shadow.y",
            "8",
            "--shadow.color",
            "#00000066",
            "--background",
            "#1e1e2e",
        ],
    )
}

/// Without `--size`, lines of text get the size a terminal needs to show them without its right
/// margin taking part, and render exactly as with that size given.
#[googletest::test]
fn guesses_the_size_lines_need() -> eyre::Result<()> {
    for (name, output, size) in [
        (
            "lines",
            indoc! {"
                ab
                \x1b[31mabcd\x1b[0m
            "},
            "4x2",
        ),
        // grep erases after each match, and an erase reaches the cell under the cursor.
        ("grep", "a\x1b[01;31m\x1b[Kmatch\x1b[m\x1b[K rest\n", "11x1"),
        ("erase", "AB\x1b[K\n", "3x1"),
        // A backspace moves back from the cell after the last character.
        ("overstrike", "abc\x08X\n", "4x1"),
        ("progress", "10%\r50%\r100% done\n", "9x1"),
        ("trailing-space", "x \n", "2x1"),
        ("wide", "漢字\n", "4x1"),
        ("tab", "a\tb\n", "9x1"),
        // A mark after a tab attaches to the cell the tab reached, which must fit.
        ("tab-mark", "123456e\t\u{301}\n", "9x1"),
        (
            "link",
            "\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x07\n",
            "4x1",
        ),
        ("blank", "\n", "2x1"),
    ] {
        // No built-in font has CJK glyphs; the comparison only needs their cells.
        let guess = ["-", "--allow-missing-glyphs"];
        let (output_guessed, guessed) = ghost_shot(name, &guess, output.as_bytes())?;
        let sized = format!("{name}-sized");
        let given = ["-", "--allow-missing-glyphs", "--size", size];
        let (_, given) = ghost_shot(&sized, &given, output.as_bytes())?;
        expect_that!(
            guessed,
            some(anything()),
            "{name}: {}",
            String::from_utf8_lossy(&output_guessed.stderr)
        );
        expect_that!(
            guessed == given,
            eq(true),
            "{name} guessed differs from {size}"
        );
    }

    // Characters of three bytes each fill one column.
    let line = "─".repeat(334);
    let (_, guessed) = ghost_shot("long-line", &["-"], line.as_bytes())?;
    let (_, given) = ghost_shot(
        "long-line-sized",
        &["-", "--size", "334x1"],
        line.as_bytes(),
    )?;
    expect_that!(guessed.is_some() && guessed == given, eq(true));
    Ok(())
}

/// Output that does more than write lines of text only looks right at the size it was recorded
/// at, so it needs `--size`.
#[googletest::test]
fn needs_the_size_of_output_that_moves_the_cursor() -> eyre::Result<()> {
    let image = std::fs::read(golden_dir().join("kitty.ansi"))?;
    for (name, stdin) in [
        ("motion", b"A\x1b[100CB\n".as_slice()),
        ("margins", b"\x1b[10;20r\x1b[?6hA\n"),
        // An escape ends the title early, and the cursor motion after it runs.
        ("title", b"A\x1b]0;title\x1b[4CB\x07C\n"),
        // A byte that is not UTF-8 draws as a replacement character the guess would not count.
        ("malformed", b"A\x80B\n"),
        // A C1 control is no text, even encoded as UTF-8.
        ("c1", "A\u{85}B\n".as_bytes()),
        // A shell prompt mark starts a fresh line.
        ("prompt", b"X\x1b]133;A\x07Y\n"),
        // An erase in a color paints to the right margin, wherever that was.
        ("colored-erase", b"A\x1b[41m\x1b[K\n"),
        ("image", &image),
    ] {
        let (output, image) = ghost_shot(name, &["-"], stdin)?;
        expect_that!(image, none(), "{name}");
        expect_that!(
            String::from_utf8(output.stderr)?,
            contains_substring("--size"),
            "{name}"
        );
    }

    // With a size, empty output is a blank screen.
    let (_, image) = ghost_shot("empty-sized", &["-", "--size", "2x1"], b"")?;
    expect_that!(image, some(anything()));

    // With a size, the cursor stops at the screen's edge as in any terminal.
    let (_, image) = ghost_shot("motion-sized", &["-", "--size", "20x1"], b"A\x1b[100CB\n")?;
    expect_that!(image, some(anything()));
    Ok(())
}

/// A cluster that no font has in its own form takes a font that has a canonically equivalent one:
/// the built-in fonts have `ἆ` but not its decomposition.
#[googletest::test]
fn shapes_canonically_equivalent_clusters() -> eyre::Result<()> {
    let (_, composed) = ghost_shot("composed", &["-"], "\u{1f06}\n".as_bytes())?;
    expect_that!(composed, some(anything()));
    let (output, image) = ghost_shot("decomposed", &["-"], "\u{3b1}\u{313}\u{342}\n".as_bytes())?;
    expect_that!(
        image,
        eq(&composed),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// Each built-in family draws text in its own look, and freeze's `--font.family` finds one by
/// its display name.
#[googletest::test]
fn draws_with_each_built_in_family() -> eyre::Result<()> {
    let text = b"\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m plain\n";
    let mut images = Vec::new();
    for family in [
        "geist-mono",
        "jetbrains-mono",
        "ibm-plex-mono",
        "source-code-pro",
    ] {
        let (output, image) = ghost_shot(family, &["-", "--font", family], text)?;
        let image = image
            .ok_or_else(|| eyre::eyre!("{family}: {}", String::from_utf8_lossy(&output.stderr)))?;
        expect_that!(
            images.contains(&image),
            eq(false),
            "{family} looks like another family"
        );
        images.push(image);
    }

    let (_, freeze) = ghost_shot(
        "freeze-name",
        &["-", "--font.family", "JetBrains Mono"],
        text,
    )?;
    expect_that!(freeze.as_ref(), some(eq(&images[1])));

    // freeze's file wins over its family name, which only labels it.
    let plex = concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/IBMPlexMono-Regular.ttf");
    let (_, file) = ghost_shot("file", &["-", "--font", plex], text)?;
    let args = ["-", "--font.family", "JetBrains Mono", "--font.file", plex];
    let (_, labeled) = ghost_shot("labeled-file", &args, text)?;
    expect_that!(labeled, some(eq(file.as_ref().ok_or_eyre("no image")?)));
    Ok(())
}

/// Terminal symbols that Geist Mono lacks, such as powerline's branch, come from the built-in
/// fallbacks.
#[googletest::test]
fn draws_terminal_symbols_the_default_family_lacks() -> eyre::Result<()> {
    let (output, image) = ghost_shot("symbols", &["-"], "\u{e0a0} main ⋮ ␛\n".as_bytes())?;
    expect_that!(
        image,
        some(anything()),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// A single font file draws every style, even when it is not a regular face.
#[googletest::test]
fn takes_a_single_italic_font_file() -> eyre::Result<()> {
    let italic = Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/JetBrainsMonoNL-Italic.ttf");
    let italic = italic.to_str().ok_or_eyre("a non-UTF-8 path")?;
    let (output, image) = ghost_shot("italic", &["-", "--font.file", italic], b"\x1b[1mbold\n")?;
    expect_that!(
        image,
        some(anything()),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// Geometry too large to draw fails with a message instead of crashing.
#[googletest::test]
fn refuses_geometry_too_large_to_draw() -> eyre::Result<()> {
    for args in [
        &["-", "--margin", "1500000000"][..],
        &["-", "--shadow.blur", "1e30"],
        &["-", "--width", "9000", "--height", "9000"],
        // The image fits, but the blur around it does not.
        &[
            "-",
            "--width",
            "9000",
            "--height",
            "200",
            "--scale",
            "4",
            "--shadow.blur",
            "50",
        ],
    ] {
        let (output, image) = ghost_shot("huge", args, b"A\n")?;
        expect_that!(image, none(), "{args:?}");
        expect_that!(output.status.code(), some(eq(2).or(eq(1))), "{args:?}");
    }

    // A cell squeezed to a sliver still rasterizes its glyph at the font's size.
    let args = [
        "-",
        "--font.size",
        "1000",
        "--scale",
        "4",
        "--line-height",
        "0.01",
    ];
    let (output, image) = ghost_shot("huge-glyph", &args, b"A\n")?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("a glyph")
    );

    // A guessed screen is bounded in cells, however small the font draws them.
    let many = format!("{}{}", "x".repeat(1400), "\nx".repeat(1599));
    let args = [
        "-",
        "--font.size",
        "4",
        "--scale",
        "1",
        "--width",
        "40",
        "--height",
        "40",
    ];
    let (output, image) = ghost_shot("many-cells", &args, many.as_bytes())?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("--size")
    );
    Ok(())
}

/// A character no font has fails the run, unless blanks are allowed.
#[googletest::test]
fn fails_on_missing_glyphs() -> eyre::Result<()> {
    let (output, image) = ghost_shot("missing", &["-"], "漢字\n".as_bytes())?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("--font.fallback")
    );

    let args = ["-", "--allow-missing-glyphs"];
    let (_, image) = ghost_shot("missing-allowed", &args, "漢字\n".as_bytes())?;
    expect_that!(image, some(anything()));
    Ok(())
}

/// Everything outside the window and its shadow is exactly transparent, and the shadow fades to
/// exactly zero instead of leaving a faint halo.
#[googletest::test]
fn keeps_the_outside_transparent() -> eyre::Result<()> {
    let args = [
        "-",
        "--border.radius",
        "8",
        "--margin",
        "40",
        "--shadow.blur",
        "4",
    ];
    let (_, image) = ghost_shot("transparent", &args, b"hello\n")?;
    let (pixels, width) = decode(&image.ok_or_eyre("no image")?)?;
    // The image's corner lies beyond the blur's reach of the window's.
    expect_that!(pixel(&pixels, width, 0, 0), some(eq([0, 0, 0, 0])));
    // The window's rounded corner, just inside the margin, shows only shadow, never opaque.
    let [_, _, _, alpha] = pixel(&pixels, width, 40 * 2, 40 * 2).ok_or_eyre("no pixel")?;
    expect_that!(alpha, lt(255));

    // Window controls that do not fit a narrow window stay inside it.
    let args = [
        "-",
        "--window",
        "--width",
        "55",
        "--margin",
        "12",
        "--padding",
        "0",
    ];
    let (_, image) = ghost_shot("narrow", &args, b"hello\n")?;
    let (pixels, width) = decode(&image.ok_or_eyre("no image")?)?;
    // The right margin is 12 points, 24 pixels, wide; the middle control would reach into it.
    let margin: Vec<[u8; 4]> = (0..pixels.len() / 4 / width)
        .flat_map(|y| (width - 24..width).map(move |x| (x, y)))
        .filter_map(|(x, y)| pixel(&pixels, width, x, y))
        .collect();
    expect_that!(margin, each(eq(&[0, 0, 0, 0])));
    Ok(())
}

/// A shadow fits automatically, and a clipped explicit margin warns with a usable replacement.
#[googletest::test]
fn fits_shadows_without_an_explicit_margin() -> eyre::Result<()> {
    let text = b"hello\n";
    let args = [
        "-",
        "--size",
        "14x2",
        "--scale",
        "1.5",
        "--shadow.blur",
        "8",
        "--shadow.x",
        "-6",
        "--shadow.y",
        "3",
    ];
    let (output, automatic) = ghost_shot("shadow-automatic", &args, text)?;
    expect_that!(output.stderr.is_empty(), eq(true));
    let automatic = automatic.ok_or_eyre("no automatic image")?;
    let (pixels, width) = decode(&automatic)?;
    let height = pixels.len() / 4 / width;
    let edges: Vec<_> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| x == 0 || y == 0 || x + 1 == width || y + 1 == height)
        .filter_map(|(x, y)| pixel(&pixels, width, x, y))
        .collect();
    expect_that!(edges, each(eq(&[0, 0, 0, 0])));
    let (rgba, _) = pixels.as_chunks::<4>();
    assert!(rgba.iter().any(|[_, _, _, a]| (1..255).contains(a)));

    let mut explicit = args.to_vec();
    explicit.extend(["--margin", "0"]);
    let (output, cropped) = ghost_shot("shadow-cropped", &explicit, text)?;
    let warning = String::from_utf8(output.stderr)?;
    let (_, safe) = warning
        .trim()
        .split_once("--margin ")
        .ok_or_eyre("missing safe margin")?;
    let cropped = cropped.ok_or_eyre("no cropped image")?;
    let (_, cropped_width) = decode(&cropped)?;
    expect_that!(cropped_width, lt(width));

    let mut corrected = args.to_vec();
    corrected.extend(["--margin", safe]);
    let (output, corrected) = ghost_shot("shadow-corrected", &corrected, text)?;
    expect_that!(output.stderr.is_empty(), eq(true));
    expect_that!(corrected, some(eq(&automatic)));

    let path = config("shadow-zero-margin", r#"{ "margin": 0 }"#)?;
    let mut configured = args.to_vec();
    configured.extend(["-c", &path]);
    let (output, configured) = ghost_shot("shadow-configured", &configured, text)?;
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring(format!(
            "shadow-configured.png: the margin can clip the shadow. it needs at least --margin {safe}"
        ))
    );
    expect_that!(configured, some(eq(&cropped)));

    let (output, svg) = run("shadow-automatic.svg", &args, text)?;
    expect_that!(output.stderr.is_empty(), eq(true));
    expect_that!(
        String::from_utf8(svg.ok_or_eyre("no SVG")?)?,
        contains_substring(format!(r#"viewBox="0 0 {width} {height}""#))
    );
    let (output, svg) = run("shadow-cropped.svg", &explicit, text)?;
    expect_that!(svg, some(anything()));
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring(format!("--margin {safe}"))
    );
    Ok(())
}

/// A fixed canvas has to fit the window and the shadow, and the warning accounts for both.
#[googletest::test]
fn diagnoses_a_canvas_too_small_for_its_shadow() -> eyre::Result<()> {
    let text = b"hello\n";
    let args = [
        "-",
        "--scale",
        "1",
        "--width",
        "52",
        "--border.width",
        "1",
        "--shadow.blur",
        "8",
    ];
    let (output, automatic) = ghost_shot("shadow-narrow-automatic", &args, text)?;
    expect_that!(automatic, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("too small to fit the window and its shadow")
    );

    let mut explicit = args.to_vec();
    explicit.extend(["--margin", "0"]);
    let (output, cropped) = ghost_shot("shadow-narrow-cropped", &explicit, text)?;
    expect_that!(cropped, some(anything()));
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("--margin 25,25,25,25. increase --width")
    );
    Ok(())
}

/// A cell painted up to a rounded corner keeps its own color at the corner's edge, only less
/// opaque, since the window's outline cuts its contents once.
#[googletest::test]
fn cuts_the_corners_once() -> eyre::Result<()> {
    let args = [
        "-",
        "--size",
        "2x2",
        "--padding",
        "0",
        "--border.radius",
        "8",
        "--background",
        "#0000ff",
    ];
    let (_, image) = ghost_shot("corner", &args, b"\x1b[48;2;255;0;0m  ")?;
    let (pixels, width) = decode(&image.ok_or_eyre("no image")?)?;
    // The pixel at the left edge, 11 pixels down, lies on the 16-pixel corner's curve.
    let [red, green, blue, alpha] = pixel(&pixels, width, 0, 11).ok_or_eyre("no pixel")?;
    expect_that!((red, green, blue), eq((255, 0, 0)));
    expect_that!(alpha, gt(0).and(lt(255)));
    Ok(())
}

/// The RGBA of the pixel at `(x, y)` of an image `width` pixels wide.
fn pixel(pixels: &[u8], width: usize, x: usize, y: usize) -> Option<[u8; 4]> {
    let at = (y * width + x) * 4;
    pixels.get(at..at + 4)?.try_into().ok()
}
