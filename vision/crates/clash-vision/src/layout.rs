//! A village layout from one frame: detections snapped to the fitted grid.
//!
//! The detector gives building types and walls; `gridfit` recovers the village
//! grid from them; each detection's footprint corner snaps to a whole tile
//! (off-grid detections are dropped as false), overlapping footprints keep the
//! stronger detection, and the layout is shifted to sit centred in the 44x44
//! village (frames fix the grid only up to a whole-tile shift). Levels come
//! from per-level sprite matching within the inferred Town Hall's caps.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use image::GrayImage;
use serde_json::{json, Value};

use crate::assist::{self, Levels, Match};
use crate::dataset::Image;
use crate::detect;
use crate::geometry::Grid;
use crate::gridfit::{self, Anchor};
use crate::model::Detector;
use crate::synth::Bank;

/// Detections further than this from a whole-tile corner are dropped.
const MAX_OFF_GRID: f64 = 0.35;

struct Placed {
    class: usize,
    tile: (i64, i64),
    size: i64,
    score: f32,
    x: f64,
    y: f64,
}

pub struct Options<'a> {
    pub threshold: f32,
    pub mask: Option<&'a GrayImage>,
    pub bank: Option<&'a Bank>,
    pub caps_dir: Option<&'a Path>,
}

#[allow(clippy::too_many_lines)]
pub fn build(
    model: &Detector,
    classes: &[String],
    sizes: &[(String, f64)],
    image: &Image,
    options: &Options,
) -> Result<Value, String> {
    let wall = classes.iter().position(|c| c == "wall");
    let size_of = |class: usize| -> Option<f64> {
        if Some(class) == wall {
            return Some(1.0);
        }
        sizes
            .iter()
            .find(|(k, _)| *k == classes[class])
            .map(|(_, s)| *s)
    };
    let found: Vec<detect::Detection> = detect::run(
        model,
        image,
        classes.len(),
        36.0 / image.tile_px,
        options.threshold,
    )
    .into_iter()
    .filter(|d| !crate::hud::excluded(options.mask, d.x, d.y, image.width, image.height))
    .collect();
    let anchors: Vec<Anchor> = found
        .iter()
        .filter_map(|d| {
            Some(Anchor {
                x: d.x,
                y: d.y,
                size: size_of(d.class)?,
                weight: d.score as f64,
            })
        })
        .collect();
    let lattice = gridfit::fit(&anchors, image.tile_px, 0.12).ok_or("too few detections")?;
    // Snap, strongest first; buildings before walls so a wall never displaces one.
    let mut order: Vec<&detect::Detection> = found.iter().collect();
    order.sort_by(|a, b| {
        (Some(a.class) == wall)
            .cmp(&(Some(b.class) == wall))
            .then(b.score.total_cmp(&a.score))
    });
    let mut occupied: HashSet<(i64, i64)> = HashSet::new();
    let mut placed: Vec<Placed> = Vec::new();
    let (mut off_grid, mut overlapping) = (0usize, 0usize);
    for d in order {
        let Some(size) = size_of(d.class) else {
            continue;
        };
        let (tile, error) = gridfit::snap(&lattice, d.x, d.y, size);
        if error > MAX_OFF_GRID {
            off_grid += 1;
            continue;
        }
        let s = size as i64;
        let cells_at = |t: (i64, i64)| -> Vec<(i64, i64)> {
            (0..s)
                .flat_map(|i| (0..s).map(move |j| (t.0 + i, t.1 + j)))
                .collect()
        };
        if cells_at(tile).iter().any(|c| occupied.contains(c)) {
            overlapping += 1;
            continue;
        }
        occupied.extend(cells_at(tile));
        placed.push(Placed {
            class: d.class,
            tile,
            size: s,
            score: d.score,
            x: d.x,
            y: d.y,
        });
    }
    // Place the 44x44 village where it holds the most detections (stray ones
    // outside the village stay out), centring the occupied box among ties,
    // and drop whatever falls outside.
    let min_x = placed.iter().map(|p| p.tile.0).min().unwrap_or(0);
    let max_x = placed.iter().map(|p| p.tile.0 + p.size).max().unwrap_or(44);
    let min_y = placed.iter().map(|p| p.tile.1).min().unwrap_or(0);
    let max_y = placed.iter().map(|p| p.tile.1 + p.size).max().unwrap_or(44);
    let inside = |p: &Placed, sx: i64, sy: i64| {
        let (x, y) = (p.tile.0 + sx, p.tile.1 + sy);
        x >= 0 && y >= 0 && x + p.size <= 44 && y + p.size <= 44
    };
    let mut best = (0usize, i64::MAX, (0i64, 0i64));
    for sx in (44 - max_x)..=(-min_x).max(44 - max_x) {
        for sy in (44 - max_y)..=(-min_y).max(44 - max_y) {
            let held = placed.iter().filter(|p| inside(p, sx, sy)).count();
            // Distance from centring the occupied box, as a tie-break.
            let off = (2 * (min_x + sx) + (max_x - min_x) - 44).abs()
                + (2 * (min_y + sy) + (max_y - min_y) - 44).abs();
            if held > best.0 || (held == best.0 && off < best.1) {
                best = (held, off, (sx, sy));
            }
        }
    }
    let shift = best.2;
    let outside = placed.len() - best.0;
    placed.retain(|p| inside(p, shift.0, shift.1));
    let (ox, oy) = lattice.grid.project(-shift.0 as f64, -shift.1 as f64);
    let grid = Grid {
        cx: ox,
        top: oy,
        ..lattice.grid
    };
    let levels = match options.bank {
        Some(bank) => read_levels(image, bank, classes, &placed, wall, options.caps_dir)?,
        None => (None, BTreeMap::new()),
    };
    let mut buildings = Vec::new();
    let mut walls = Vec::new();
    for (i, p) in placed.iter().enumerate() {
        let (x, y) = (p.tile.0 + shift.0, p.tile.1 + shift.1);
        if Some(p.class) == wall {
            walls.push(json!([x, y]));
        } else {
            let mut b = json!({"key": classes[p.class], "x": x, "y": y, "score": p.score});
            if let Some(level) = levels.1.get(&i) {
                b["level"] = json!(level);
            }
            buildings.push(b);
        }
    }
    Ok(json!({
        "image": image.name,
        "grid": {"cx": grid.cx, "top": grid.top, "a": grid.a, "b": grid.b},
        "tile_px": lattice.tile_px,
        "coherence": lattice.coherence,
        "town_hall": levels.0,
        "dropped": {"off_grid": off_grid, "overlapping": overlapping, "outside": outside},
        "buildings": buildings,
        "walls": walls,
    }))
}

/// Sprite levels for placed buildings: every level of the detected type near
/// each detection, then the Town Hall inferred from those levels, then the
/// best level within that hall's caps. Returns (Town Hall, level by index).
fn read_levels(
    image: &Image,
    bank: &Bank,
    classes: &[String],
    placed: &[Placed],
    wall: Option<usize>,
    caps_dir: Option<&Path>,
) -> Result<(Option<u32>, BTreeMap<usize, u32>), String> {
    let only = |class: usize, cap: u32| Levels {
        top: usize::MAX,
        caps: Some(BTreeMap::from([(class, cap)])),
    };
    let (indices, first): (Vec<usize>, Vec<Match>) = placed
        .iter()
        .enumerate()
        .filter(|(_, p)| Some(p.class) != wall)
        .filter_map(|(i, p)| {
            let m = assist::best_match(
                image,
                bank,
                p.x,
                p.y,
                image.tile_px,
                0.25,
                &only(p.class, 99),
            )?;
            Some((i, m))
        })
        .collect();
    let th = match caps_dir {
        Some(dir) => assist::infer_th(bank, &first, dir, classes)?,
        None => None,
    };
    let caps = match (th, caps_dir) {
        (Some(th), Some(dir)) => Some(assist::load_caps(dir, th, classes)?),
        _ => None,
    };
    let mut levels = BTreeMap::new();
    for (i, m) in indices.into_iter().zip(first) {
        let class = placed[i].class;
        let level = match &caps {
            Some(caps) => {
                let Some(&cap) = caps.get(&class) else {
                    continue; // not buildable at this hall: leave the level unread
                };
                let p = &placed[i];
                assist::best_match(
                    image,
                    bank,
                    p.x,
                    p.y,
                    image.tile_px,
                    0.25,
                    &only(class, cap),
                )
                .map(|m| bank.entries[m.entry].level)
            }
            None => Some(bank.entries[m.entry].level),
        };
        if let Some(level) = level {
            levels.insert(i, level);
        }
    }
    Ok((th, levels))
}
