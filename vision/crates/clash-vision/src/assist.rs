//! Sprite-assisted labelling of real video frames.
//!
//! For each candidate building position, search every building sprite (top
//! levels) for the best normalised cross-correlation match near it at the
//! frame's scale. The match gives type, level and a refined footprint centre.
//! A review sheet pairs each real crop with its matched sprite so a person can
//! confirm or reject every label at a glance.

use std::path::Path;

use image::{imageops, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::{json, Value};

use crate::dataset::Image;
use crate::synth::Bank;

pub struct Match {
    pub entry: usize,
    pub score: f64,
    /// Refined footprint centre in frame pixels.
    pub x: f64,
    pub y: f64,
    /// Best score of a different class (ambiguity check).
    pub runner_up: (usize, f64),
}

/// NCC of a sprite rendered so its footprint centre sits at (cx, cy).
fn score_at(image: &Image, bank: &Bank, entry: usize, scale: f64, cx: f64, cy: f64) -> f64 {
    let e = &bank.entries[entry];
    let ppt = bank.px_per_tile;
    let (sw, sh) = (e.image.width() as f64, e.image.height() as f64);
    let left = cx - (sw / 2.0 + e.anchor_x * ppt) * scale;
    let top = cy - (sh - e.anchor_bottom * ppt) * scale;
    let (w, h) = ((sw * scale) as i64, (sh * scale) as i64);
    let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0f64);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let sx = ((x as f64 + 0.5) / scale) as u32;
            let sy = ((y as f64 + 0.5) / scale) as u32;
            if sx >= e.image.width() || sy >= e.image.height() {
                continue;
            }
            let p = e.image.get_pixel(sx, sy).0;
            if p[3] < 200 {
                continue;
            }
            let (ix, iy) = (left as i64 + x, top as i64 + y);
            if ix < 0 || iy < 0 || ix >= image.width as i64 || iy >= image.height as i64 {
                continue;
            }
            let at = (iy as usize * image.width + ix as usize) * 3;
            for (c, &value) in p.iter().take(3).enumerate() {
                let a = value as f64;
                let b = image.pixels[at + c] as f64;
                sa += a;
                sb += b;
                saa += a * a;
                sbb += b * b;
                sab += a * b;
                n += 1.0;
            }
        }
    }
    if n < 300.0 {
        return -1.0;
    }
    let cov = sab / n - (sa / n) * (sb / n);
    let va = saa / n - (sa / n).powi(2);
    let vb = sbb / n - (sb / n).powi(2);
    cov / (va * vb).sqrt().max(1e-9)
}

/// Best sprite near (x, y): every class, its top `levels` levels, centre within
/// `radius` tiles, frame scale `tile_px` (screen px per tile edge).
pub fn best_match(
    image: &Image,
    bank: &Bank,
    x: f64,
    y: f64,
    tile_px: f64,
    levels: usize,
    radius: f64,
) -> Option<Match> {
    let scale = tile_px / bank.px_per_tile;
    // Entries per class, highest levels first.
    let mut by_class: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (i, e) in bank.entries.iter().enumerate() {
        by_class.entry(e.class).or_default().push(i);
    }
    let mut best: Option<Match> = None;
    let mut class_best: std::collections::BTreeMap<usize, f64> = Default::default();
    let step = (tile_px * 0.12).max(1.0);
    for (class, mut entries) in by_class {
        entries.sort_by_key(|&i| std::cmp::Reverse(bank.entries[i].level));
        for &entry in entries.iter().take(levels) {
            let mut dy = -radius * tile_px;
            while dy <= radius * tile_px {
                let mut dx = -radius * tile_px;
                while dx <= radius * tile_px {
                    let s = score_at(image, bank, entry, scale, x + dx, y + dy);
                    let cb = class_best.entry(class).or_insert(-1.0);
                    if s > *cb {
                        *cb = s;
                    }
                    if best.as_ref().is_none_or(|b| s > b.score) {
                        best = Some(Match {
                            entry,
                            score: s,
                            x: x + dx,
                            y: y + dy,
                            runner_up: (0, -1.0),
                        });
                    }
                    dx += step;
                }
                dy += step;
            }
        }
    }
    let mut best = best?;
    let own = bank.entries[best.entry].class;
    if let Some((&c, &s)) = class_best
        .iter()
        .filter(|(c, _)| **c != own)
        .max_by(|a, b| a.1.total_cmp(b.1))
    {
        best.runner_up = (c, s);
    }
    Some(best)
}

/// Review sheet: each row shows the real crop and the matched sprite rendered
/// at the frame's scale, with a green (confident) or red (ambiguous) bar.
pub fn sheet(
    image: &Image,
    bank: &Bank,
    matches: &[Match],
    tile_px: f64,
    out: &Path,
) -> Result<(), String> {
    let cell = 96u32;
    let cols = 4u32; // pairs per row
    let rows = (matches.len() as u32).div_ceil(cols).max(1);
    let mut canvas = RgbImage::from_pixel(cell * 2 * cols, cell * rows, Rgb([20, 20, 20]));
    let frame = RgbImage::from_raw(
        image.width as u32,
        image.height as u32,
        image.pixels.clone(),
    )
    .ok_or("bad frame buffer")?;
    let scale = tile_px / bank.px_per_tile;
    for (i, m) in matches.iter().enumerate() {
        let e = &bank.entries[m.entry];
        // Real crop: 3 tiles wide, shifted up like the sprite.
        let half = tile_px * 1.6;
        let x0 = (m.x - half).max(0.0) as u32;
        let y0 = (m.y - half * 1.5).max(0.0) as u32;
        let w = ((2.0 * half) as u32).min(image.width as u32 - x0.min(image.width as u32 - 1));
        let h = ((2.0 * half) as u32).min(image.height as u32 - y0.min(image.height as u32 - 1));
        let real = imageops::resize(
            &imageops::crop_imm(&frame, x0, y0, w.max(1), h.max(1)).to_image(),
            cell,
            cell,
            imageops::FilterType::Triangle,
        );
        // Sprite rendered at the same scale and framing.
        let mut sprite = RgbaImage::from_pixel(
            (2.0 * half) as u32,
            (2.0 * half) as u32,
            Rgba([20, 20, 20, 255]),
        );
        let ppt = bank.px_per_tile;
        let left = half - (e.image.width() as f64 / 2.0 + e.anchor_x * ppt) * scale;
        let top = half * 1.5 - (e.image.height() as f64 - e.anchor_bottom * ppt) * scale;
        let scaled = imageops::resize(
            &e.image,
            ((e.image.width() as f64) * scale).max(1.0) as u32,
            ((e.image.height() as f64) * scale).max(1.0) as u32,
            imageops::FilterType::Triangle,
        );
        imageops::overlay(&mut sprite, &scaled, left as i64, top as i64);
        let sprite = imageops::resize(
            &image::DynamicImage::ImageRgba8(sprite).to_rgb8(),
            cell,
            cell,
            imageops::FilterType::Triangle,
        );
        let (cx, cy) = ((i as u32 % cols) * cell * 2, (i as u32 / cols) * cell);
        imageops::replace(&mut canvas, &real, cx as i64, cy as i64);
        imageops::replace(&mut canvas, &sprite, (cx + cell) as i64, cy as i64);
        let confident = m.score > 0.6 && m.score - m.runner_up.1 > 0.05;
        let bar = if confident {
            Rgb([40, 220, 60])
        } else {
            Rgb([230, 40, 40])
        };
        for x in 0..cell * 2 {
            for y in 0..3 {
                canvas.put_pixel(cx + x, cy + cell - 1 - y, bar);
            }
        }
    }
    canvas
        .save(out)
        .map_err(|e| format!("{}: {e}", out.display()))
}

pub fn to_json(bank: &Bank, classes: &[String], matches: &[Match]) -> Value {
    json!(matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let e = &bank.entries[m.entry];
            json!({"index": i, "key": classes[e.class], "level": e.level, "score": m.score,
                   "x": m.x, "y": m.y, "runner_up": classes[m.runner_up.0], "runner_up_score": m.runner_up.1})
        })
        .collect::<Vec<_>>())
}
