//! Runs the ghostshot binary on recorded output and checks the images it writes.
//!
//! Golden images are compared byte for byte on `x86_64` Linux, where they were made; tiny-skia's
//! float paths may round a level differently elsewhere.
//! Run with `GHOSTSHOT_BLESS=1` to write new golden images after reviewing the change.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use color_eyre::eyre::{self, OptionExt as _, WrapErr as _};
use googletest::prelude::*;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Runs ghostshot with `args` and `stdin`, writing to a fresh file named after `name`, and returns
/// the process's output and the image's bytes, if it wrote one.
fn ghostshot(name: &str, args: &[&str], stdin: &[u8]) -> eyre::Result<(Output, Option<Vec<u8>>)> {
    let png = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
    if png.exists() {
        std::fs::remove_file(&png)?;
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_ghostshot"))
        .current_dir(golden_dir())
        .args(args)
        .arg("--output")
        .arg(&png)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_eyre("no stdin")?
        .write_all(stdin)?;
    let output = child.wait_with_output()?;
    let image = png.exists().then(|| std::fs::read(&png)).transpose()?;
    Ok((output, image))
}

/// Renders `args` and compares the image with `tests/golden/<name>.png`.
fn golden(name: &str, args: &[&str]) -> eyre::Result<()> {
    let (output, image) = ghostshot(name, args, b"")?;
    let image = image.ok_or_else(|| {
        eyre::eyre!(
            "ghostshot failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    // The same binary gives the same bytes on every target.
    let (_, again) = ghostshot(&format!("{name}-again"), args, b"")?;
    assert!(
        again.as_ref() == Some(&image),
        "{name}: a second run wrote different bytes"
    );

    let path = golden_dir().join(format!("{name}.png"));
    if std::env::var_os("GHOSTSHOT_BLESS").is_some() {
        std::fs::write(&path, &image)?;
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let expected =
            std::fs::read(&path).wrap_err_with(|| format!("no golden image {}", path.display()))?;
        assert!(
            image == expected,
            "{name}: the image differs from {}; review it and bless with GHOSTSHOT_BLESS=1",
            path.display()
        );
    }
    Ok(())
}

/// The width and height a PNG's header gives.
fn dimensions(png: &[u8]) -> eyre::Result<(u32, u32)> {
    let header = png.get(16..24).ok_or_eyre("not a PNG")?;
    let (width, height) = header.split_at(4);
    Ok((
        u32::from_be_bytes(width.try_into()?),
        u32::from_be_bytes(height.try_into()?),
    ))
}

/// A decoded PNG's RGBA pixels and its width.
fn decode(png: &[u8]) -> eyre::Result<(Vec<u8>, usize)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or_eyre("image too large")?];
    let info = reader.next_frame(&mut buffer)?;
    buffer.truncate(info.buffer_size());
    Ok((buffer, usize::try_from(info.width)?))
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

/// Without `--size`, the screen is as wide as the widest line and has a row per line.
#[googletest::test]
fn guesses_the_size_from_the_lines() -> eyre::Result<()> {
    let args = ["-", "--padding", "0", "--scale", "1"];
    let (_, image) = ghostshot("guess", &args, b"ab\n\x1b[31mabcd\x1b[0m\n")?;
    let image = image.ok_or_eyre("no image")?;
    // At 14 points and one pixel per point, a cell is 8 by 17 pixels.
    expect_that!(dimensions(&image)?, eq((4 * 8, 2 * 17)));

    // Characters of several bytes count as the columns they may fill, not as their bytes.
    let line = format!("{}\n", "─".repeat(334));
    let (_, image) = ghostshot("long-line", &args, line.as_bytes())?;
    expect_that!(
        dimensions(&image.ok_or_eyre("no image")?)?,
        eq((334 * 8, 17))
    );

    // Progress output that returns to the start of its line is as wide as its widest update.
    let progress = b"10%\r50%\r100% done\n";
    let (_, image) = ghostshot("progress", &args, progress)?;
    expect_that!(dimensions(&image.ok_or_eyre("no image")?)?, eq((9 * 8, 17)));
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
        ("image", &image),
    ] {
        let (output, image) = ghostshot(name, &["-"], stdin)?;
        expect_that!(image, none(), "{name}");
        expect_that!(
            String::from_utf8(output.stderr)?,
            contains_substring("--size"),
            "{name}"
        );
    }

    // With a size, the cursor stops at the screen's edge as in any terminal.
    let (_, image) = ghostshot("motion-sized", &["-", "--size", "20x1"], b"A\x1b[100CB\n")?;
    expect_that!(image, some(anything()));
    Ok(())
}

/// The guessed width keeps a line's trailing spaces when they draw an underline.
#[googletest::test]
fn keeps_decorated_trailing_spaces() -> eyre::Result<()> {
    let args = ["-", "--padding", "0", "--scale", "1"];
    let (_, image) = ghostshot("underlined", &args, b"ab\x1b[4m  \x1b[0m\n")?;
    expect_that!(dimensions(&image.ok_or_eyre("no image")?)?, eq((4 * 8, 17)));
    Ok(())
}

/// A cluster that no font has in its own form takes a font that has a canonically equivalent one:
/// the built-in fonts have `ἆ` but not its decomposition.
#[googletest::test]
fn shapes_canonically_equivalent_clusters() -> eyre::Result<()> {
    let (output, image) = ghostshot("decomposed", &["-"], "\u{3b1}\u{313}\u{342}\n".as_bytes())?;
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
    let (output, image) = ghostshot("italic", &["-", "--font.file", italic], b"\x1b[1mbold\n")?;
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
        let (output, image) = ghostshot("huge", args, b"A\n")?;
        expect_that!(image, none(), "{args:?}");
        expect_that!(output.status.code(), some(eq(2).or(eq(1))), "{args:?}");
    }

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
    let (output, image) = ghostshot("many-cells", &args, many.as_bytes())?;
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
    let (output, image) = ghostshot("missing", &["-"], "漢字\n".as_bytes())?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("--font.fallback")
    );

    let args = ["-", "--allow-missing-glyphs"];
    let (_, image) = ghostshot("missing-allowed", &args, "漢字\n".as_bytes())?;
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
    let (_, image) = ghostshot("transparent", &args, b"hello\n")?;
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
    let (_, image) = ghostshot("narrow", &args, b"hello\n")?;
    let (pixels, width) = decode(&image.ok_or_eyre("no image")?)?;
    // The right margin is 12 points, 24 pixels, wide; the middle control would reach into it.
    let margin: Vec<[u8; 4]> = (0..pixels.len() / 4 / width)
        .flat_map(|y| (width - 24..width).map(move |x| (x, y)))
        .filter_map(|(x, y)| pixel(&pixels, width, x, y))
        .collect();
    expect_that!(margin, each(eq(&[0, 0, 0, 0])));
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
    let (_, image) = ghostshot("corner", &args, b"\x1b[48;2;255;0;0m  ")?;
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
