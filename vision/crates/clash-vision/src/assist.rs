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
    // Per-channel sums: each channel is centred on its own mean, so a patch
    // that merely shares the sprite's colour cast does not correlate.
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = ([0.0f64; 3], [0.0f64; 3], 0.0, 0.0, 0.0);
    let mut n = 0.0f64;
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
                sa[c] += a;
                sb[c] += b;
                saa += a * a;
                sbb += b * b;
                sab += a * b;
            }
            n += 1.0;
        }
    }
    if n < 100.0 {
        return -1.0;
    }
    let mean_product = |x: &[f64; 3], y: &[f64; 3]| (0..3).map(|c| x[c] * y[c]).sum::<f64>() / n;
    let cov = sab - mean_product(&sa, &sb);
    let va = saa - mean_product(&sa, &sa);
    let vb = sbb - mean_product(&sb, &sb);
    // Flat ground and UI panels (pixel std under 12) correlate with anything.
    if vb < 144.0 * 3.0 * n {
        return -1.0;
    }
    cov / (va * vb).sqrt().max(1e-9)
}

/// Which sprite levels a search tries: the top `top` levels of each class that
/// the Town Hall caps allow (every level when no caps are known).
pub struct Levels {
    pub top: usize,
    pub caps: Option<std::collections::BTreeMap<usize, u32>>,
}

impl Levels {
    pub fn top(top: usize) -> Self {
        Self { top, caps: None }
    }

    fn allows(&self, class: usize, level: u32) -> bool {
        self.caps
            .as_ref()
            .is_none_or(|caps| caps.get(&class).is_some_and(|&cap| level <= cap))
    }
}

/// Best sprite near (x, y): every class at the levels `limits` allows, centre
/// within `radius` tiles, frame scale `tile_px` (screen px per tile edge).
pub fn best_match(
    image: &Image,
    bank: &Bank,
    x: f64,
    y: f64,
    tile_px: f64,
    radius: f64,
    limits: &Levels,
) -> Option<Match> {
    let scale = tile_px / bank.px_per_tile;
    // Entries per class, highest levels first.
    let mut by_class: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (i, e) in bank.entries.iter().enumerate() {
        if limits.allows(e.class, e.level) {
            by_class.entry(e.class).or_default().push(i);
        }
    }
    let mut best: Option<Match> = None;
    let mut class_best: std::collections::BTreeMap<usize, f64> = Default::default();
    let step = (tile_px * 0.12).max(1.0);
    for (class, mut entries) in by_class {
        entries.sort_by_key(|&i| std::cmp::Reverse(bank.entries[i].level));
        for &entry in entries.iter().take(limits.top) {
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

/// Town Hall `th` level caps by class, from `clash dataimport account caps`
/// output (`dir/th{N}.json`, `levels` keyed by building key).
pub fn load_caps(
    dir: &std::path::Path,
    th: u32,
    classes: &[String],
) -> Result<std::collections::BTreeMap<usize, u32>, String> {
    let caps = crate::overlay::read_json(&dir.join(format!("th{th}.json")))?;
    let levels = caps["levels"].as_object().ok_or("caps without levels")?;
    Ok(classes
        .iter()
        .enumerate()
        .filter_map(|(i, key)| Some((i, levels.get(key)?.as_f64()? as u32)))
        .collect())
}

/// The lowest Town Hall whose caps allow at least 90% of the confident matches
/// (score >= 0.6): building levels read from the art bound the hall from below,
/// whatever the Town Hall itself looks like (skins, name tag over it).
pub fn infer_th(
    bank: &Bank,
    matches: &[Match],
    caps_dir: &std::path::Path,
    classes: &[String],
) -> Result<Option<u32>, String> {
    let anchors: Vec<&Match> = matches.iter().filter(|m| m.score >= 0.6).collect();
    if anchors.len() < 5 {
        return Ok(None);
    }
    let allowed = anchors.len() / 10;
    for th in 1..=18 {
        let caps = load_caps(caps_dir, th, classes)?;
        let over: Vec<String> = anchors
            .iter()
            .filter(|m| {
                let e = &bank.entries[m.entry];
                caps.get(&e.class).is_none_or(|&cap| e.level > cap)
            })
            .map(|m| {
                let e = &bank.entries[m.entry];
                format!("{} L{}", classes[e.class], e.level)
            })
            .collect();
        if over.len() <= allowed {
            println!(
                "Town Hall {th} inferred from {} confident matches (over its caps: {over:?})",
                anchors.len()
            );
            return Ok(Some(th));
        }
    }
    Ok(None)
}

/// `best_match` for every seed, spread over all cores.
pub fn match_all(
    image: &Image,
    bank: &Bank,
    seeds: &[(f64, f64)],
    tile_px: f64,
    radius: f64,
    limits: &Levels,
) -> Vec<Match> {
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let chunk = seeds.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = seeds
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|p| best_match(image, bank, p.0, p.1, tile_px, radius, limits))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

/// Seeds on a square grid every `spacing` tiles, outside the screen overlay.
pub fn grid_seeds(
    width: usize,
    height: usize,
    tile_px: f64,
    spacing: f64,
    mask: Option<&image::GrayImage>,
) -> Vec<(f64, f64)> {
    let step = spacing * tile_px;
    let mut seeds = Vec::new();
    let mut y = step / 2.0;
    while y < height as f64 {
        let mut x = step / 2.0;
        while x < width as f64 {
            if !crate::hud::excluded(mask, x, y, width, height) {
                seeds.push((x, y));
            }
            x += step;
        }
        y += step;
    }
    seeds
}

/// Fraction of grass-green pixels on a ring half a tile outside a footprint
/// centred at (x, y). Buildings stand inside the grass village; sand, rocks and
/// scenery outside it are not green. Also returns the fraction of pale sand, which
/// only lies outside the village.
pub fn grass_around(image: &Image, x: f64, y: f64, size: f64, tile_px: f64) -> (f64, f64) {
    let (a, b) = (0.8 * tile_px, 0.6 * tile_px);
    let h = size / 2.0 + 0.5;
    let (mut green, mut sand, mut total) = (0usize, 0usize, 0usize);
    for k in 0..48 {
        // Walk the square ring [-h, h]^2 in tile space.
        let t = k as f64 / 12.0; // 0..4 sides
        let s = -h + 2.0 * h * t.fract();
        let (dx, dy) = match t as usize {
            0 => (s, -h),
            1 => (h, s),
            2 => (-s, h),
            _ => (-h, -s),
        };
        let (px, py) = (x + (dx - dy) * a, y + (dx + dy) * b);
        if px < 0.0 || py < 0.0 || px >= image.width as f64 || py >= image.height as f64 {
            continue;
        }
        let at = (py as usize * image.width + px as usize) * 3;
        let (r, g, bl) = (
            image.pixels[at] as i32,
            image.pixels[at + 1] as i32,
            image.pixels[at + 2] as i32,
        );
        total += 1;
        if g > r + 12 && g > bl + 12 {
            green += 1;
        }
        let pale_sand = r > 190 && g > 160 && bl > 100 && r > g && g > bl + 20;
        if pale_sand {
            sand += 1;
        }
    }
    let n = total.max(1) as f64;
    (green as f64 / n, sand as f64 / n)
}

/// Strongest matches first, dropping any within `distance` px of a stronger one.
pub fn suppress(mut matches: Vec<Match>, min_score: f64, distance: f64) -> Vec<Match> {
    matches.retain(|m| m.score >= min_score);
    matches.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Match> = Vec::new();
    for m in matches {
        if kept
            .iter()
            .all(|k| ((k.x - m.x).powi(2) + (k.y - m.y).powi(2)).sqrt() > distance)
        {
            kept.push(m);
        }
    }
    kept
}

/// The village grid behind a set of matches: buildings sit on whole tiles, so
/// every footprint corner unprojects to integer tile coordinates. Searches the
/// scale near `tile_px` and the sub-tile offset for the most coherent fit,
/// weighting matches by score. Village tiles project with a 4:3 a:b ratio
/// (a = 0.8, b = 0.6 tile edge).
pub struct Lattice {
    pub grid: crate::geometry::Grid,
    pub tile_px: f64,
    /// Mean resultant length of the corner phases (1 = perfect).
    pub coherence: f64,
}

fn corner(grid: &crate::geometry::Grid, m: &Match, size: f64) -> (f64, f64) {
    let (x, y) = grid.unproject(m.x, m.y);
    (x - size / 2.0, y - size / 2.0)
}

pub fn fit_lattice(bank: &Bank, matches: &[Match], tile_px: f64) -> Option<Lattice> {
    use std::f64::consts::TAU;
    let anchors: Vec<&Match> = matches.iter().filter(|m| m.score >= 0.6).collect();
    if anchors.len() < 4 {
        return None;
    }
    let mut best: Option<Lattice> = None;
    let mut t = tile_px * 0.9;
    while t <= tile_px * 1.1 {
        let origin = crate::geometry::Grid {
            cx: 0.0,
            top: 0.0,
            a: 0.8 * t,
            b: 0.6 * t,
        };
        let (mut sx, mut cx, mut sy, mut cy, mut w) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for m in &anchors {
            let (x, y) = corner(&origin, m, bank.entries[m.entry].size);
            sx += m.score * (TAU * x).sin();
            cx += m.score * (TAU * x).cos();
            sy += m.score * (TAU * y).sin();
            cy += m.score * (TAU * y).cos();
            w += m.score;
        }
        let coherence = ((sx * sx + cx * cx).sqrt() / w) * ((sy * sy + cy * cy).sqrt() / w);
        if best.as_ref().is_none_or(|b| coherence > b.coherence) {
            // Shift the origin so corners land on integers: the mean phase
            // (fx, fy) in tiles moves to 0.
            let (fx, fy) = (sx.atan2(cx) / TAU, sy.atan2(cy) / TAU);
            let (ox, oy) = origin.project(fx, fy);
            best = Some(Lattice {
                grid: crate::geometry::Grid {
                    cx: ox,
                    top: oy,
                    ..origin
                },
                tile_px: t,
                coherence,
            });
        }
        t += tile_px * 0.005;
    }
    best
}

/// A match's footprint corner on the lattice: (rounded tile, off-grid error in tiles).
pub fn on_lattice(bank: &Bank, lattice: &Lattice, m: &Match) -> ((i64, i64), f64) {
    let (x, y) = corner(&lattice.grid, m, bank.entries[m.entry].size);
    let (rx, ry) = (x.round(), y.round());
    ((rx as i64, ry as i64), (x - rx).abs().max((y - ry).abs()))
}

/// Review sheet: each row shows the real crop and the matched sprite rendered
/// at the frame's scale, with a green (on the grid) or red (off it) bar.
pub fn sheet(
    image: &Image,
    bank: &Bank,
    matches: &[Match],
    on_grid: &[bool],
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
        let bar = if on_grid[i] {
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

pub fn to_json(
    bank: &Bank,
    classes: &[String],
    matches: &[Match],
    lattice: Option<&Lattice>,
) -> Value {
    json!(matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let e = &bank.entries[m.entry];
            let mut v = json!({"index": i, "key": classes[e.class], "level": e.level, "score": m.score,
                   "x": m.x, "y": m.y, "runner_up": classes[m.runner_up.0], "runner_up_score": m.runner_up.1});
            if let Some(lattice) = lattice {
                let (tile, error) = on_lattice(bank, lattice, m);
                v["tile"] = json!([tile.0, tile.1]);
                v["off_grid"] = json!(error);
            }
            v
        })
        .collect::<Vec<_>>())
}
