//! Per-level building sprites (ClashKing renders, RGBA) and their calibration
//! against the labelled screenshots.
//!
//! Calibration finds, for real labelled instances, the sprite level, scale and
//! placement that best match the screenshot (normalised cross-correlation over
//! opaque sprite pixels). From that it reports each sprite set's native pixels
//! per tile and where the footprint centre sits inside the image, which the
//! synthetic scene composer needs.

use std::path::{Path, PathBuf};

use image::RgbaImage;
use serde_json::{json, Value};

use crate::dataset::{Dataset, Image};

/// Layout key -> sprite folder under buildings/home-village.
pub const FOLDERS: &[(&str, &str)] = &[
    ("ad", "air_defense"),
    ("sweeper", "air_sweeper"),
    ("at", "archer_tower"),
    ("camp", "army_camp"),
    ("barracks", "barracks"),
    ("smith", "blacksmith"),
    ("bt", "bomb_tower"),
    ("bh", "builder's_hut"),
    ("cannon", "cannon"),
    ("cc", "clan_castle"),
    ("dbarracks", "dark_barracks"),
    ("dd", "dark_elixir_drill"),
    ("ds", "dark_elixir_storage"),
    ("dsf", "dark_spell_factory"),
    ("eagle", "eagle_artillery"),
    ("ec", "elixir_collector"),
    ("es", "elixir_storage"),
    ("firespitter", "firespitter"),
    ("gm", "gold_mine"),
    ("gs", "gold_storage"),
    ("herohall", "hero_hall"),
    ("tesla", "hidden_tesla"),
    ("inferno", "inferno_tower"),
    ("lab", "laboratory"),
    ("mono", "monolith"),
    ("mortar", "mortar"),
    ("mat", "multi-archer_tower"),
    ("mgt", "multi-gear_tower"),
    ("pethouse", "pet_house"),
    ("revenge", "revenge_tower"),
    ("ric", "ricochet_cannon"),
    ("scatter", "scattershot"),
    ("sf", "spell_factory"),
    ("st", "spell_tower"),
    ("swt", "super_wizard_tower"),
    ("th", "town_hall"),
    ("wall", "wall"),
    ("wt", "wizard_tower"),
    ("workshop", "workshop"),
    ("xbow", "x-bow"),
];

pub struct Sprite {
    pub level: u32,
    pub image: RgbaImage,
}

/// All levels of one building's sprites, sorted by level.
pub fn load(root: &Path, folder: &str) -> Result<Vec<Sprite>, String> {
    let dir: PathBuf = root.join("buildings/home-village").join(folder);
    let mut sprites = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Some(level) = name
            .strip_prefix("level_")
            .and_then(|n| n.strip_suffix(".png"))
            .and_then(|n| n.parse().ok())
        else {
            continue;
        };
        let image = image::open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .to_rgba8();
        sprites.push(Sprite { level, image });
    }
    sprites.sort_by_key(|s| s.level);
    Ok(sprites)
}

/// Normalised cross-correlation of a scaled sprite against the screenshot, with
/// the sprite's top-left at (left, top). Only opaque sprite pixels count.
fn ncc(image: &Image, sprite: &RgbaImage, scale: f64, left: f64, top: f64) -> f64 {
    let (w, h) = (
        (sprite.width() as f64 * scale) as i64,
        (sprite.height() as f64 * scale) as i64,
    );
    let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    // Sample every second output pixel: plenty for a match score, twice as fast.
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let sx = ((x as f64 + 0.5) / scale) as u32;
            let sy = ((y as f64 + 0.5) / scale) as u32;
            if sx >= sprite.width() || sy >= sprite.height() {
                continue;
            }
            let p = sprite.get_pixel(sx, sy).0;
            if p[3] < 200 {
                continue;
            }
            let (ix, iy) = (left as i64 + x, top as i64 + y);
            if ix < 0 || iy < 0 || ix >= image.width as i64 || iy >= image.height as i64 {
                return -1.0;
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

pub struct Fit {
    pub level: u32,
    pub score: f64,
    /// Native sprite pixels per tile edge.
    pub px_per_tile: f64,
    /// Footprint centre inside the native sprite, in sprite pixels.
    pub anchor: (f64, f64),
    pub width: u32,
    pub height: u32,
}

/// Best (level, scale, position) for one labelled instance.
pub fn fit_instance(image: &Image, sprites: &[Sprite], cx: f64, cy: f64) -> Option<Fit> {
    let t = image.tile_px;
    let mut best: Option<Fit> = None;
    for sprite in sprites {
        let (sw, sh) = (sprite.image.width() as f64, sprite.image.height() as f64);
        // Coarse search: render scale 0.15..1.2 of native, horizontal centre within
        // 0.4 tile of the label, vertical anchor anywhere in the lower 80%.
        let mut scale = 0.15;
        while scale <= 1.2 {
            let step = (t * 0.1).max(1.5);
            let mut dx = -0.4 * t;
            while dx <= 0.4 * t {
                let left = cx + dx - sw * scale / 2.0;
                let mut ay = 0.2 * sh * scale;
                while ay <= sh * scale {
                    let top = cy - ay;
                    let score = ncc(image, &sprite.image, scale, left, top);
                    if best.as_ref().is_none_or(|b| score > b.score) {
                        best = Some(Fit {
                            level: sprite.level,
                            score,
                            px_per_tile: t / scale,
                            anchor: ((cx - left) / scale, ay / scale),
                            width: sprite.image.width(),
                            height: sprite.image.height(),
                        });
                    }
                    ay += step;
                }
                dx += step;
            }
            scale *= 1.06;
        }
    }
    best
}

/// Per-screenshot label offset measured on walls: fit the wall sprite (scale
/// fixed at the global render scale, top levels) to every labelled wall and
/// report the median offset between label centre and the fitted sprite anchor,
/// in tiles (screen axes: x right, y down).
pub fn wall_offsets(dataset: &Dataset, root: &Path, px_per_tile: f64) -> Result<Value, String> {
    let class = dataset
        .classes
        .iter()
        .position(|c| c == "wall")
        .ok_or("no wall class")?;
    let sprites: Vec<Sprite> = load(root, "wall")?.into_iter().rev().take(6).collect();
    let mut report = serde_json::Map::new();
    for image in &dataset.images {
        let t = image.tile_px;
        let scale = t / px_per_tile;
        let mut dxs = Vec::new();
        let mut dys = Vec::new();
        // Every 6th wall: plenty of samples, bounded cost.
        for instance in image
            .instances
            .iter()
            .filter(|i| i.class == class)
            .step_by(6)
        {
            let mut best = (-2.0f64, 0.0, 0.0);
            for sprite in &sprites {
                let (sw, sh) = (
                    sprite.image.width() as f64 * scale,
                    sprite.image.height() as f64 * scale,
                );
                let mut oy = -1.0;
                while oy <= 1.0 {
                    let mut ox = -0.6;
                    while ox <= 0.6 {
                        // Sprite centred horizontally on the label, bottom at label + 0.5 tile + oy.
                        let left = instance.x + ox * t - sw / 2.0;
                        let top = instance.y + (0.5 + oy) * t - sh;
                        let score = ncc(image, &sprite.image, scale, left, top);
                        if score > best.0 {
                            best = (score, ox, oy);
                        }
                        ox += 0.05;
                    }
                    oy += 0.05;
                }
            }
            if best.0 > 0.6 {
                dxs.push(best.1);
                dys.push(best.2);
            }
        }
        let median = |v: &mut Vec<f64>| {
            v.sort_by(|a, b| a.total_cmp(b));
            v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
        };
        let n = dxs.len();
        let (mx, my) = (median(&mut dxs), median(&mut dys));
        println!(
            "{}: {n} walls fitted, median offset x {mx:+.2} y {my:+.2} tiles",
            image.name
        );
        report.insert(image.name.clone(), json!({"walls": n, "dx": mx, "dy": my}));
    }
    Ok(Value::Object(report))
}

/// One good sprite fit: (class key, image name, anchor from bottom, anchor x from
/// centre), both in tiles.
struct Observation {
    key: String,
    image: String,
    level: u32,
    bottom: f64,
    x: f64,
}

/// Fit up to `per_image` instances of each class in every screenshot (classes in
/// parallel), then solve label = class anchor + screenshot offset by alternating
/// least squares. Offsets are centred on their median, so the corrected labels
/// keep the digitizers' average convention. Returns per-screenshot offsets (in
/// tiles: positive dy = labels sit too high) and per-class sprite anchors.
pub fn calibrate(dataset: &Dataset, root: &Path, per_image: usize) -> Result<Value, String> {
    let fits: Vec<Result<Vec<Observation>, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = FOLDERS
            .iter()
            .filter(|(key, _)| *key != "wall")
            .filter_map(|(key, folder)| {
                let class = dataset.classes.iter().position(|c| c == key)?;
                Some(scope.spawn(move || -> Result<Vec<Observation>, String> {
                    // Only the levels a TH14-18 base plausibly has: the top five.
                    let top: Vec<Sprite> = load(root, folder)?.into_iter().rev().take(5).collect();
                    let mut out = Vec::new();
                    for image in &dataset.images {
                        for instance in image
                            .instances
                            .iter()
                            .filter(|i| i.class == class)
                            .take(per_image)
                        {
                            let Some(fit) = fit_instance(image, &top, instance.x, instance.y)
                            else {
                                continue;
                            };
                            if fit.score < 0.7 || !(33.0..38.0).contains(&fit.px_per_tile) {
                                continue;
                            }
                            out.push(Observation {
                                key: key.to_string(),
                                image: image.name.clone(),
                                level: fit.level,
                                bottom: (fit.height as f64 - fit.anchor.1) / fit.px_per_tile,
                                x: (fit.anchor.0 - fit.width as f64 / 2.0) / fit.px_per_tile,
                            });
                        }
                    }
                    Ok(out)
                }))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("fit thread"))
            .collect()
    });
    let mut observations = Vec::new();
    for fit in fits {
        observations.extend(fit?);
    }
    let images: Vec<String> = dataset.images.iter().map(|i| i.name.clone()).collect();
    let keys: Vec<String> = {
        let mut k: Vec<String> = observations.iter().map(|o| o.key.clone()).collect();
        k.sort();
        k.dedup();
        k
    };
    // Two-way additive model, solved separately for the vertical and horizontal axes.
    let solve = |value: &dyn Fn(&Observation) -> f64| -> (Vec<f64>, Vec<f64>) {
        let mut offset = vec![0.0f64; images.len()];
        let mut anchor = vec![0.0f64; keys.len()];
        for _ in 0..100 {
            for (k, key) in keys.iter().enumerate() {
                let r: Vec<f64> = observations
                    .iter()
                    .filter(|o| &o.key == key)
                    .map(|o| {
                        value(o) - offset[images.iter().position(|i| *i == o.image).unwrap_or(0)]
                    })
                    .collect();
                anchor[k] = r.iter().sum::<f64>() / r.len().max(1) as f64;
            }
            for (i, name) in images.iter().enumerate() {
                let r: Vec<f64> = observations
                    .iter()
                    .filter(|o| &o.image == name)
                    .map(|o| value(o) - anchor[keys.iter().position(|k| *k == o.key).unwrap_or(0)])
                    .collect();
                offset[i] = if r.is_empty() {
                    0.0
                } else {
                    r.iter().sum::<f64>() / r.len() as f64
                };
            }
        }
        let mut sorted: Vec<f64> = offset.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let centre = sorted[sorted.len() / 2];
        (
            offset.iter().map(|o| o - centre).collect(),
            anchor.iter().map(|a| a + centre).collect(),
        )
    };
    let (dy, anchor_bottom) = solve(&|o: &Observation| o.bottom);
    let (dx, anchor_x) = solve(&|o: &Observation| o.x);
    let residual = |key_of: &dyn Fn(&Observation) -> f64, off: &[f64], anc: &[f64]| -> f64 {
        let r: Vec<f64> = observations
            .iter()
            .map(|o| {
                let i = images.iter().position(|n| *n == o.image).unwrap_or(0);
                let k = keys.iter().position(|n| *n == o.key).unwrap_or(0);
                key_of(o) - off[i] - anc[k]
            })
            .collect();
        (r.iter().map(|v| v * v).sum::<f64>() / r.len().max(1) as f64).sqrt()
    };
    let per_image: serde_json::Map<String, Value> = images
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let n = observations.iter().filter(|o| &o.image == name).count();
            (name.clone(), json!({"dy": dy[i], "dx": dx[i], "fits": n}))
        })
        .collect();
    let per_class: serde_json::Map<String, Value> = keys
        .iter()
        .enumerate()
        .map(|(k, key)| {
            let mut levels: Vec<u32> = observations
                .iter()
                .filter(|o| &o.key == key)
                .map(|o| o.level)
                .collect();
            levels.sort_unstable();
            (
                key.clone(),
                json!({"anchor_from_bottom": anchor_bottom[k], "anchor_x": anchor_x[k],
                       "fits": levels.len(), "fitted_levels": levels}),
            )
        })
        .collect();
    Ok(json!({
        "observations": observations.len(),
        "px_per_tile": 35.3,
        "residual_rms_tiles": {"y": residual(&|o: &Observation| o.bottom, &dy, &anchor_bottom),
                               "x": residual(&|o: &Observation| o.x, &dx, &anchor_x)},
        "images": per_image,
        "classes": per_class,
    }))
}
