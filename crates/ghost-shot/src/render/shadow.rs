//! The window's drop shadow: its shape blurred in integer arithmetic and tinted.

use tiny_skia::{FillRule, Mask, Pixmap, PremultipliedColorU8, Transform};

use color_eyre::eyre::{self, OptionExt as _};

use super::{PixelSides, Rgba};
use crate::MAX_PIXELS;
use crate::font::{ceil, float};

/// A drop shadow in pixels.
pub struct Shadow {
    /// The standard deviation of the Gaussian blur.
    pub sigma: f32,
    pub x: i32,
    pub y: i32,
    pub color: Rgba,
}

/// The box blurs that approximate a Gaussian.
const PASSES: usize = 3;

impl Shadow {
    /// The reach reserved by the SVG blur filter.
    pub(super) fn svg_reach(&self) -> f32 {
        3.0 * self.sigma
    }

    /// The margin that leaves a clear pixel past the shadow on each side it extends to.
    pub(super) fn margin(&self) -> PixelSides {
        let boxes = box_sizes(self.sigma);
        let mut blur = i64::from(u32::try_from(reach(&boxes)).unwrap_or(u32::MAX));
        if !boxes.is_empty() {
            // Reserve the same three standard deviations as the SVG filter.
            blur = blur.max(i64::from(ceil(self.svg_reach())));
        }
        let side = |offset: i64| {
            let extent = blur + offset;
            if extent > 0 {
                u32::try_from(extent + 1).unwrap_or(u32::MAX)
            } else {
                0
            }
        };
        let (x, y) = (i64::from(self.x), i64::from(self.y));
        PixelSides {
            top: side(-y),
            right: side(x),
            bottom: side(y),
            left: side(-x),
        }
    }
}

fn reach(sizes: &[usize]) -> usize {
    sizes.iter().map(|size| size / 2).sum()
}

/// Draws the shadow of `window` onto a still empty `pixmap`.
///
/// The shape is blurred on a canvas larger than the image by the blur's reach on every side, so
/// the part of the shadow inside the image never depends on where the image's edge cuts it.
pub fn draw(pixmap: &mut Pixmap, window: &tiny_skia::Path, shadow: &Shadow) -> eyre::Result<()> {
    let sizes = box_sizes(shadow.sigma);
    let reach = reach(&sizes);
    let width = usize::try_from(pixmap.width())?;
    let height = usize::try_from(pixmap.height())?;
    let reach_px = u32::try_from(reach)?;
    let (padded_width, padded_height) = (width + 2 * reach, height + 2 * reach);
    if u64::try_from(padded_width * padded_height)? > MAX_PIXELS {
        eyre::bail!("the shadow's blur reaches over more pixels than ghost-shot draws");
    }
    let mask = Mask::new(u32::try_from(padded_width)?, u32::try_from(padded_height)?);
    let mut mask = mask.ok_or_eyre("the shadow has no pixels")?;
    let offset = |by: i32| float(i64::from(by) + i64::from(reach_px));
    mask.fill_path(
        window,
        FillRule::Winding,
        true,
        Transform::from_translate(offset(shadow.x), offset(shadow.y)),
    );
    let mut alpha: Vec<u32> = mask.data().iter().copied().map(u32::from).collect();
    for size in sizes {
        blur_rows(&mut alpha, padded_width, size);
        transpose(&mut alpha, padded_width, padded_height);
        blur_rows(&mut alpha, padded_height, size);
        transpose(&mut alpha, padded_height, padded_width);
    }
    let visible = alpha
        .chunks_exact(padded_width)
        .skip(reach)
        .take(height)
        .flat_map(|row| row.iter().skip(reach).take(width));
    let Rgba { r, g, b, a } = shadow.color;
    for (pixel, &coverage) in pixmap.pixels_mut().iter_mut().zip(visible) {
        let alpha = scale(coverage, u32::from(a));
        let premultiply = |channel: u8| u8::try_from(scale(u32::from(channel), alpha)).ok();
        let (Some(red), Some(green), Some(blue), Ok(alpha)) = (
            premultiply(r),
            premultiply(g),
            premultiply(b),
            u8::try_from(alpha),
        ) else {
            continue;
        };
        if let Some(color) = PremultipliedColorU8::from_rgba(red, green, blue, alpha) {
            *pixel = color;
        }
    }
    Ok(())
}

/// `value * factor / 255`, rounded, for 8-bit values.
fn scale(value: u32, factor: u32) -> u32 {
    (value * factor + 127) / 255
}

/// The widths of [`PASSES`] box blurs whose sum approximates a Gaussian of `sigma`, as in
/// Kovesi's "Fast Almost-Gaussian Filtering".
///
/// Each width is odd, so a box is centered on its pixel.
/// Whether a blur of `sigma` changes the shadow at all, which one under about a pixel does not.
pub fn blurs(sigma: f32) -> bool {
    !box_sizes(sigma).is_empty()
}

fn box_sizes(sigma: f32) -> Vec<usize> {
    if sigma <= 0.0 {
        return Vec::new();
    }
    let passes = float(i64::try_from(PASSES).unwrap_or(3));
    let variance = 12.0 * sigma * sigma;
    let ideal = (variance / passes + 1.0).sqrt();
    let mut lower = to_usize(ideal.floor());
    if lower.is_multiple_of(2) {
        lower = lower.saturating_sub(1);
    }
    let upper = lower + 2;
    let lower_f = float(i64::try_from(lower).unwrap_or(0));
    // How many passes use the lower width so that the variances add up.
    let lower_passes = to_usize(
        ((variance - passes * lower_f * lower_f - 4.0 * passes * lower_f - 3.0 * passes)
            / (-4.0 * lower_f - 4.0))
            .round(),
    );
    (0..PASSES)
        .map(|pass| if pass < lower_passes { lower } else { upper })
        .filter(|&size| size > 1)
        .collect()
}

/// Blurs each row of `values`, `width` long, with a box `size` pixels wide, treating pixels
/// outside the row as zero.
///
/// The box has finite support, so pixels farther from the shape than the boxes reach stay
/// exactly zero.
fn blur_rows(values: &mut [u32], width: usize, size: usize) {
    let radius = size / 2;
    let divisor = u32::try_from(size).unwrap_or(u32::MAX);
    let mut row = vec![0; width];
    for line in values.chunks_exact_mut(width) {
        row.copy_from_slice(line);
        // A running sum over the window `[x - radius, x + radius]`.
        let mut sum: u32 = row.iter().take(radius).sum();
        for (x, out) in line.iter_mut().enumerate() {
            if let Some(&entering) = row.get(x + radius) {
                sum += entering;
            }
            *out = (sum + divisor / 2) / divisor;
            if let Some(&leaving) = x.checked_sub(radius).and_then(|left| row.get(left)) {
                sum -= leaving;
            }
        }
    }
}

/// Transposes a `width` by `height` image stored row by row.
fn transpose(values: &mut Vec<u32>, width: usize, height: usize) {
    let mut transposed = vec![0; values.len()];
    for (y, line) in values.chunks_exact(width).enumerate() {
        for (x, &value) in line.iter().enumerate() {
            if let Some(slot) = transposed.get_mut(x * height + y) {
                *slot = value;
            }
        }
    }
    *values = transposed;
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "box widths are small non-negative whole numbers, and `as` saturates the rest"
)]
fn to_usize(value: f32) -> usize {
    value as usize
}
