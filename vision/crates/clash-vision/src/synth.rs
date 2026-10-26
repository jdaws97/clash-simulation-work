//! Copy-paste synthesis: building sprites at every level pasted onto real
//! labelled crops at legal isometric positions.
//!
//! Real crops keep real backgrounds, lighting and walls; pasted sprites add the
//! building art (other levels, other Town Halls) the screenshots lack. Sprites
//! render at the calibrated global scale and per-class footprint anchors from
//! `sprites::calibrate`; real labels hidden under a pasted sprite are dropped.

use std::path::Path;

use crate::dataset::{crop, Dataset, Rng, Sample, STRIDE};
use crate::overlay::read_json;
use crate::sprites::{load, FOLDERS};
use image::RgbaImage;

pub struct Entry {
    pub class: usize,
    /// Sprite level; kept for the planned per-level classes.
    #[allow(dead_code)]
    pub level: u32,
    pub image: RgbaImage,
    /// Footprint centre above the sprite's bottom edge, in tiles.
    pub anchor_bottom: f64,
    /// Footprint centre right of the sprite's horizontal centre, in tiles.
    pub anchor_x: f64,
    pub size: f64,
}

pub struct Bank {
    pub entries: Vec<Entry>,
    /// Native sprite pixels per tile edge.
    pub px_per_tile: f64,
}

/// Typical anchor height for buildings without a calibrated anchor, by size.
fn fallback_anchor(size: f64) -> f64 {
    match size as u32 {
        1 => 0.9,
        2 => 1.32,
        3 => 1.5,
        _ => 2.4,
    }
}

impl Bank {
    pub fn load(
        sprites: &Path,
        calibration: &Path,
        dataset: &Dataset,
        rules: &Path,
    ) -> Result<Self, String> {
        let calibration = read_json(calibration)?;
        let sizes = crate::overlay::sizes(rules)?;
        let mut entries = Vec::new();
        for (key, folder) in FOLDERS {
            if *key == "wall" {
                continue;
            }
            let Some(class) = dataset.classes.iter().position(|c| c == key) else {
                continue;
            };
            let size = sizes
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, s)| *s)
                .ok_or_else(|| format!("no size for {key}"))?;
            let fitted = &calibration["classes"][*key];
            let anchor_bottom = fitted["anchor_from_bottom"]
                .as_f64()
                .unwrap_or_else(|| fallback_anchor(size));
            let anchor_x = fitted["anchor_x"].as_f64().unwrap_or(0.0);
            for sprite in load(sprites, folder)? {
                entries.push(Entry {
                    class,
                    level: sprite.level,
                    image: sprite.image,
                    anchor_bottom,
                    anchor_x,
                    size,
                });
            }
        }
        let px_per_tile = calibration["px_per_tile"].as_f64().unwrap_or(35.3);
        Ok(Self {
            entries,
            px_per_tile,
        })
    }
}

/// Alpha-blend `sprite` into a CHW float image so its footprint centre lands at
/// (cx, cy) output pixels, at `scale` output px per native sprite px, and mark
/// the pixels it covers opaquely.
#[allow(clippy::too_many_arguments)]
fn paste(
    image: &mut [f32],
    width: usize,
    height: usize,
    entry: &Entry,
    scale: f64,
    px_per_tile: f64,
    cx: f64,
    cy: f64,
    covered: &mut [bool],
) {
    let (sw, sh) = (entry.image.width() as f64, entry.image.height() as f64);
    // Sprite top-left in output px.
    let left = cx - (sw / 2.0 + entry.anchor_x * px_per_tile) * scale;
    let top = cy - (sh - entry.anchor_bottom * px_per_tile) * scale;
    let (ow, oh) = ((sw * scale).ceil() as i64, (sh * scale).ceil() as i64);
    let plane = width * height;
    for y in 0..oh {
        for x in 0..ow {
            let (px, py) = (left as i64 + x, top as i64 + y);
            if px < 0 || py < 0 || px >= width as i64 || py >= height as i64 {
                continue;
            }
            let sx = (((x as f64) + 0.5) / scale) as u32;
            let sy = (((y as f64) + 0.5) / scale) as u32;
            if sx >= entry.image.width() || sy >= entry.image.height() {
                continue;
            }
            let p = entry.image.get_pixel(sx, sy).0;
            let alpha = p[3] as f32 / 255.0;
            if alpha <= 0.02 {
                continue;
            }
            let at = py as usize * width + px as usize;
            for c in 0..3 {
                let v = &mut image[c * plane + at];
                *v = *v * (1.0 - alpha) + p[c] as f32 / 255.0 * alpha;
            }
            if alpha > 0.6 {
                covered[at] = true;
            }
        }
    }
}

/// A real training crop with 3-12 pasted sprites at legal grid positions.
pub fn sample(
    dataset: &Dataset,
    train: &[usize],
    bank: &Bank,
    width: usize,
    height: usize,
    rng: &mut Rng,
) -> Sample {
    let image = &dataset.images[train[rng.below(train.len())]];
    let grid = image.grid.expect("training screenshots carry a grid");
    let tile_px = rng.range(24.0, 52.0);
    let scale = tile_px / image.tile_px; // output px per source px
    let [vx0, vy0, vx1, vy1] = image.village;
    let ccx = rng.range(vx0 + (vx1 - vx0) * 0.15, vx1 - (vx1 - vx0) * 0.15);
    let ccy = rng.range(vy0 + (vy1 - vy0) * 0.15, vy1 - (vy1 - vy0) * 0.15);
    let mut sample = crop(image, width, height, tile_px, ccx, ccy);
    let (x0, y0) = (
        ccx - width as f64 / scale / 2.0,
        ccy - height as f64 / scale / 2.0,
    );
    let to_output = |sx: f64, sy: f64| ((sx - x0) * scale, (sy - y0) * scale);
    let mut covered = vec![false; width * height];
    let count = 3 + rng.below(10);
    // Paste back to front so nearer sprites overlap farther ones.
    let mut placed: Vec<(f64, &Entry, f64, f64)> = Vec::new();
    for _ in 0..count {
        let entry = &bank.entries[rng.below(bank.entries.len())];
        // Random tile whose footprint centre falls inside the crop.
        let mut found = None;
        for _ in 0..20 {
            let tx = rng.below(44 - entry.size as usize + 1) as f64;
            let ty = rng.below(44 - entry.size as usize + 1) as f64;
            let (sx, sy) = grid.project(tx + entry.size / 2.0, ty + entry.size / 2.0);
            let (ox, oy) = to_output(sx, sy);
            if ox > tile_px
                && oy > tile_px
                && ox < width as f64 - tile_px
                && oy < height as f64 - tile_px
            {
                found = Some((ox, oy));
                break;
            }
        }
        if let Some((ox, oy)) = found {
            placed.push((oy, entry, ox, oy));
        }
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    let sprite_scale = tile_px / bank.px_per_tile;
    for (_, entry, ox, oy) in &placed {
        paste(
            &mut sample.image,
            width,
            height,
            entry,
            sprite_scale,
            bank.px_per_tile,
            *ox,
            *oy,
            &mut covered,
        );
    }
    // Drop real labels whose centre is now hidden, then add the pasted ones
    // (a pasted sprite can itself be hidden by a nearer pasted one).
    let hidden = |ox: f64, oy: f64| {
        let (px, py) = ((ox * STRIDE as f64) as usize, (oy * STRIDE as f64) as usize);
        px < width && py < height && covered[py * width + px]
    };
    sample.targets.retain(|t| !hidden(t.1, t.2));
    for (i, (_, entry, ox, oy)) in placed.iter().enumerate() {
        let occluded_by_later = placed[i + 1..].iter().any(|(_, other, x, y)| {
            ((x - ox).powi(2) + (y - oy).powi(2)).sqrt()
                < tile_px * (entry.size.min(other.size)) * 0.6
        });
        if !occluded_by_later {
            let extent = entry.size * tile_px * 1.6 / STRIDE as f64;
            sample
                .targets
                .push((entry.class, ox / STRIDE as f64, oy / STRIDE as f64, extent));
        }
    }
    sample
}
