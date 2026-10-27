//! Screen-overlay masks: the parts of a video's frames that are not the village.
//!
//! Within one video the overlay (loot and player panels, buttons, army bar,
//! channel graphics) sits in the same place in every attack while the bases
//! change, so pixels that barely vary across a video's attack keyframes are
//! overlay. A mask is built once per video and stored next to its keyframes as
//! `hud-mask.png` (white = overlay).

use std::path::{Path, PathBuf};

use image::{GrayImage, Luma, RgbImage};

/// Name of the mask file in a video's keyframe folder.
pub const MASK_FILE: &str = "hud-mask.png";

/// Pixels whose colour varies less than `max_std` (per channel, 0-255) across
/// `frames`, closed and grown by `grow` px so panel edges and text are covered.
pub fn build(frames: &[PathBuf], max_std: f64, grow: u32) -> Result<GrayImage, String> {
    let images = frames
        .iter()
        .map(|path| {
            image::open(path)
                .map(|i| i.to_rgb8())
                .map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    build_images(&images, max_std, grow)
}

/// `build` on decoded frames.
pub fn build_images(frames: &[RgbImage], max_std: f64, grow: u32) -> Result<GrayImage, String> {
    if frames.len() < 3 {
        return Err("an overlay mask needs at least 3 frames of one video".into());
    }
    let mut sum: Vec<f64> = Vec::new();
    let mut sum_sq: Vec<f64> = Vec::new();
    let (mut width, mut height) = (0u32, 0u32);
    for rgb in frames {
        if sum.is_empty() {
            (width, height) = rgb.dimensions();
            sum = vec![0.0; rgb.as_raw().len()];
            sum_sq = vec![0.0; rgb.as_raw().len()];
        } else if rgb.dimensions() != (width, height) {
            return Err("frame sizes differ".into());
        }
        for (i, &v) in rgb.as_raw().iter().enumerate() {
            sum[i] += v as f64;
            sum_sq[i] += (v as f64).powi(2);
        }
    }
    let n = frames.len() as f64;
    let mut mask = GrayImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 3) as usize;
            let std = (0..3)
                .map(|c| {
                    (sum_sq[at + c] / n - (sum[at + c] / n).powi(2))
                        .max(0.0)
                        .sqrt()
                })
                .fold(0.0f64, f64::max);
            if std < max_std {
                mask.put_pixel(x, y, Luma([255]));
            }
        }
    }
    // Close the holes changing digits and icons leave inside static panels.
    let mut closed = erode(&dilate(&mask, 12), 12);
    // The army bar: in the lower 40% of the frame, a row that is a fifth
    // overlay (within the game picture, not pillarbox bars) belongs to the
    // bar, and everything below it does too.
    let game: Vec<u32> = (0..width)
        .filter(|&x| (0..height).any(|y| closed.get_pixel(x, y)[0] == 0))
        .collect();
    if let Some(bar) = (height * 6 / 10..height).find(|&y| {
        game.iter()
            .filter(|&&x| closed.get_pixel(x, y)[0] > 0)
            .count()
            * 5
            >= game.len()
    }) {
        for y in bar..height {
            for x in 0..width {
                closed.put_pixel(x, y, Luma([255]));
            }
        }
    }
    Ok(dilate(&closed, grow))
}

fn morph(mask: &GrayImage, radius: u32, keep_if_any: bool) -> GrayImage {
    if radius == 0 {
        return mask.clone();
    }
    let (w, h) = mask.dimensions();
    let r = radius as i64;
    // Separable square structuring element: rows, then columns.
    let pass = |src: &GrayImage, horizontal: bool| {
        let mut out = GrayImage::new(w, h);
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let mut any = false;
                let mut all = true;
                for d in -r..=r {
                    let (sx, sy) = if horizontal { (x + d, y) } else { (x, y + d) };
                    let on = sx >= 0
                        && sy >= 0
                        && sx < w as i64
                        && sy < h as i64
                        && src.get_pixel(sx as u32, sy as u32)[0] > 0;
                    any |= on;
                    all &= on;
                }
                if (keep_if_any && any) || (!keep_if_any && all) {
                    out.put_pixel(x as u32, y as u32, Luma([255]));
                }
            }
        }
        out
    };
    pass(&pass(mask, true), false)
}

fn dilate(mask: &GrayImage, radius: u32) -> GrayImage {
    morph(mask, radius, true)
}

fn erode(mask: &GrayImage, radius: u32) -> GrayImage {
    morph(mask, radius, false)
}

/// The mask stored beside a keyframe, if its video has one.
pub fn load_for(image: &Path) -> Option<GrayImage> {
    let path = image.parent()?.join(MASK_FILE);
    Some(image::open(path).ok()?.to_luma8())
}

/// Whether (x, y) is overlay under the video's mask; nothing is without one
/// (screenshots, or videos whose mask is not built yet).
pub fn excluded(mask: Option<&GrayImage>, x: f64, y: f64) -> bool {
    mask.is_some_and(|m| {
        let (px, py) = (x.max(0.0) as u32, y.max(0.0) as u32);
        px >= m.width() || py >= m.height() || m.get_pixel(px, py)[0] > 0
    })
}
