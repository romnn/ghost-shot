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
fn pixels(png: &[u8]) -> eyre::Result<(Vec<u8>, usize)> {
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
    Ok(())
}

/// Output that moves the cursor looks different in another terminal size, so it needs `--size`.
#[googletest::test]
fn refuses_to_guess_the_size_of_cursor_motion() -> eyre::Result<()> {
    let (output, image) = ghostshot("motion", &["-"], b"A\x1b[100CB\n")?;
    expect_that!(image, none());
    expect_that!(
        String::from_utf8(output.stderr)?,
        contains_substring("--size")
    );

    // With a size, the cursor stops at the screen's edge as in any terminal.
    let (_, image) = ghostshot("motion-sized", &["-", "--size", "20x1"], b"A\x1b[100CB\n")?;
    expect_that!(image, some(anything()));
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
    let (pixels, width) = pixels(&image.ok_or_eyre("no image")?)?;
    let rows: Vec<&[u8]> = pixels.chunks_exact(width * 4).collect();
    let corner = |x: usize, y: usize| -> Option<[u8; 4]> {
        rows.get(y)?.get(x * 4..x * 4 + 4)?.try_into().ok()
    };
    // The image's corner lies beyond the blur's reach of the window's.
    expect_that!(corner(0, 0), some(eq([0, 0, 0, 0])));
    // The window's rounded corner, just inside the margin, shows only shadow, never opaque.
    let shadowed = corner(40 * 2, 40 * 2).ok_or_eyre("no pixel")?;
    let [_, _, _, alpha] = shadowed;
    expect_that!(alpha, lt(255));
    Ok(())
}
