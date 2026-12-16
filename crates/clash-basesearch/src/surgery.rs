//! Direct Layout-Level Surgical Optimizer & Beam Evolver (v6 Extreme).
//!
//! Operates directly on admitted, pro-hygiene-passing TH17 `Layout`s WITHOUT re-packing
//! from scratch, guided by live 24h-scout red-team `WarCwlEval` telemetry (`failure_heat`,
//! `tome_expiry_heat`, `air_heat`, `ground_heat`, `per_army` entry angles & 3-star failures).
//!
//! v6 Extreme upgrades:
//! - **Diverse Elite Beam (`beam_width` elites)** instead of single hill-climbing, avoiding
//!   premature convergence to local optima.
//! - **Anti-Bait / Anti-Arrow Spell Tower Surgery**: deepens edge-baitable (`edge < 11`) or
//!   45°-diagonal-exposed Spell Towers by swapping/sliding them into deep core pockets.
//! - **Coordinated Tesla Farm & Corner Timefail Surgery**: relocates Hidden Tesla clusters
//!   onto breakthrough heatmaps or plants corner timefail bait Teslas.
//! - **Targeted Anti-Meteor-Golem / Anti-Thrower Surgery**: relocates staggered Giant Bombs,
//!   Spring Traps, and Ground Skeletons onto `ground_heat + failure_heat` corridors and tests
//!   core Monolith/Single-Inferno positioning.
//! - **Exact-325 Wall-Conserving Micro-Shifts**: moves non-articulation wall spurs to reshape
//!   funnel baffles while preserving exact 325 walls and 0 interior spawn holes.
//! - **Fresh CRN-Paired Verification**: every promotion beats its parent on a fresh rotated
//!   higher-seed CRN evaluation, preventing fixed-seed overfitting.

use std::collections::BTreeSet;
use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_layout::admit::admit;
use clash_layout::model::{CcEntry, HeroBinding, Layout, Mode};
use clash_layout::rules::BaseRules;

use crate::audit::{audit_layout, ProHygieneReport};
use crate::genome::{CcPreset, HeroQuartet, VILLAGE};
use crate::redteam::{evaluate_th17_war_cwl, RedTeamConfig, WarCwlEval};
use crate::{layout_fingerprint, strict_th17_policy, Rng64};

const SWEEPER_DIRS: [Mode; 8] = [
    Mode::N,
    Mode::NE,
    Mode::E,
    Mode::SE,
    Mode::S,
    Mode::SW,
    Mode::W,
    Mode::NW,
];
const FIRESPITTER_DIRS: [Mode; 4] = [Mode::N, Mode::E, Mode::S, Mode::W];

#[derive(Clone, Debug)]
pub struct PolishConfig {
    /// Number of surgical evolution rounds
    pub iters: usize,
    /// Number of valid hygiene-passing surgical neighbors evaluated per round
    pub batch: usize,
    /// Diverse elite beam width (`1..=6`; default 3 for v6 beam search)
    pub beam_width: usize,
    /// Fast screening seeds per army (`1..=2`)
    pub fast_seeds: usize,
    /// Fresh CRN verification seeds per army before promoting (`3..=6`)
    pub verify_seeds: usize,
    /// Allow Earthquake Spell Tower mode flips
    pub allow_eq_tower: bool,
    /// Optimize for Ranked/Legends mode instead of War/CWL
    pub ranked: bool,
    /// Include TH19 dips (16 dip armies in confirm playoff)
    pub th19_dips: bool,
    /// Extra zero-scout hidden-layer (Trap/Tesla/CC) blitz evaluations on the best shell
    pub hidden_blitz: usize,
    /// Deterministic PRNG seed
    pub seed: u64,
    /// Worker thread count for `evaluate_th17_war_cwl`
    pub threads: usize,
}

impl Default for PolishConfig {
    fn default() -> Self {
        Self {
            iters: 50,
            batch: 6,
            beam_width: 3,
            fast_seeds: 1,
            verify_seeds: 5,
            allow_eq_tower: false,
            ranked: false,
            th19_dips: true,
            hidden_blitz: 24,
            seed: 2026_1206,
            threads: 14,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PolishResult {
    pub layout: Layout,
    pub audit: ProHygieneReport,
    pub start_verify_score: f64,
    pub best_verify_score: f64,
    pub promotions: usize,
    pub candidates_evaluated: usize,
    pub mutation_log: Vec<String>,
}

/// Footprint side length of a building key on the 44x44 grid.
#[inline]
fn bldg_size(key: &str) -> i32 {
    match key {
        "th" | "camp" | "workshop" | "herohall" => 4,
        "st" | "inferno" | "sweeper" | "bh" | "banner" | "tesla" | "bob" => 2,
        _ => 3,
    }
}

/// Footprint side length of a trap key.
#[inline]
fn trap_size(key: &str) -> i32 {
    match key {
        "giga" | "giant" => 2,
        _ => 1,
    }
}

#[inline]
fn is_interior_swappable_3x3(key: &str) -> bool {
    matches!(
        key,
        "mono"
            | "scatter"
            | "firespitter"
            | "ad"
            | "xbow"
            | "mgt"
            | "ric"
            | "mat"
            | "crafting"
            | "wt"
            | "at"
            | "bt"
            | "gs"
            | "es"
            | "ds"
            | "cc"
    )
}

#[inline]
fn is_interior_swappable_2x2(key: &str) -> bool {
    matches!(
        key,
        "st" | "inferno" | "sweeper" | "bh" | "banner" | "tesla"
    )
}

#[inline]
fn edge_dist(x: i32, y: i32, sz: i32) -> i32 {
    x.min(y).min(VILLAGE - (x + sz)).min(VILLAGE - (y + sz))
}

/// Build an occupancy grid of walls + buildings (optionally excluding `skip_bldg_idx`).
fn build_bldg_wall_occ(
    layout: &Layout,
    skip_bldg_idx: Option<usize>,
) -> [[bool; VILLAGE as usize]; VILLAGE as usize] {
    let mut occ = [[false; VILLAGE as usize]; VILLAGE as usize];
    for w in &layout.walls {
        let (x, y) = w.position;
        if (0..VILLAGE).contains(&x) && (0..VILLAGE).contains(&y) {
            occ[y as usize][x as usize] = true;
        }
    }
    for (i, b) in layout.buildings.iter().enumerate() {
        if Some(i) == skip_bldg_idx {
            continue;
        }
        let sz = bldg_size(&b.key);
        for dy in 0..sz {
            for dx in 0..sz {
                let nx = b.position.0 + dx;
                let ny = b.position.1 + dy;
                if (0..VILLAGE).contains(&nx) && (0..VILLAGE).contains(&ny) {
                    occ[ny as usize][nx as usize] = true;
                }
            }
        }
    }
    occ
}

/// Build an occupancy grid of walls + buildings + traps (excluding traps in `skip_trap_idxs`).
fn build_full_occ(
    layout: &Layout,
    skip_trap_idxs: &[usize],
) -> [[bool; VILLAGE as usize]; VILLAGE as usize] {
    let mut occ = build_bldg_wall_occ(layout, None);
    for (i, t) in layout.traps.iter().enumerate() {
        if skip_trap_idxs.contains(&i) {
            continue;
        }
        let sz = trap_size(&t.key);
        for dy in 0..sz {
            for dx in 0..sz {
                let nx = t.position.0 + dx;
                let ny = t.position.1 + dy;
                if (0..VILLAGE).contains(&nx) && (0..VILLAGE).contains(&ny) {
                    occ[ny as usize][nx as usize] = true;
                }
            }
        }
    }
    occ
}

#[inline]
fn rect_free(occ: &[[bool; VILLAGE as usize]; VILLAGE as usize], x: i32, y: i32, sz: i32) -> bool {
    if x < 0 || y < 0 || x + sz > VILLAGE || y + sz > VILLAGE {
        return false;
    }
    for dy in 0..sz {
        for dx in 0..sz {
            if occ[(y + dy) as usize][(x + dx) as usize] {
                return false;
            }
        }
    }
    true
}

#[inline]
fn mark_rect(
    occ: &mut [[bool; VILLAGE as usize]; VILLAGE as usize],
    x: i32,
    y: i32,
    sz: i32,
    val: bool,
) {
    for dy in 0..sz {
        for dx in 0..sz {
            if (0..VILLAGE).contains(&(x + dx)) && (0..VILLAGE).contains(&(y + dy)) {
                occ[(y + dy) as usize][(x + dx) as usize] = val;
            }
        }
    }
}

/// Pick top-K hot `(x, y)` tiles from a weighted combination of the 44x44 heatmaps.
fn sample_hot_tiles(
    ev: &WarCwlEval,
    w_tome: f32,
    w_air: f32,
    w_fail: f32,
    w_ground: f32,
    min_edge: i32,
) -> Vec<(i32, i32, f32)> {
    let mut scored = Vec::with_capacity(256);
    for y in min_edge..(VILLAGE - min_edge) {
        for x in min_edge..(VILLAGE - min_edge) {
            let idx = (y * VILLAGE + x) as usize;
            let v = ev.tome_expiry_heat.get(idx).copied().unwrap_or(0.0) * w_tome
                + ev.air_heat.get(idx).copied().unwrap_or(0.0) * w_air
                + ev.totem_air_heat.get(idx).copied().unwrap_or(0.0) * (w_air * 1.4)
                + ev.failure_heat.get(idx).copied().unwrap_or(0.0) * w_fail
                + ev.ground_heat.get(idx).copied().unwrap_or(0.0) * w_ground;
            if v > 0.05 {
                scored.push((x, y, v));
            }
        }
    }
    scored.sort_by(|a, b| b.2.total_cmp(&a.2));
    scored.truncate(48);
    scored
}

/// Find nearest free `(x, y)` of size `sz` within `radius` tiles of `(tx, ty)`.
fn nearest_free_tile(
    occ: &[[bool; VILLAGE as usize]; VILLAGE as usize],
    tx: i32,
    ty: i32,
    sz: i32,
    min_edge: i32,
    radius: i32,
    rng: &mut Rng64,
) -> Option<(i32, i32)> {
    let mut cands: Vec<(i32, i32, i32)> = Vec::new();
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let x = tx + dx;
            let y = ty + dy;
            if edge_dist(x, y, sz) < min_edge {
                continue;
            }
            if rect_free(occ, x, y, sz) {
                cands.push((x, y, dx * dx + dy * dy));
            }
        }
    }
    if cands.is_empty() {
        return None;
    }
    cands.sort_by_key(|c| c.2);
    let top_n = cands.len().min(6);
    let pick = cands[rng.next_usize(top_n)];
    Some((pick.0, pick.1))
}

/// Minimum center-to-center distance from `(x, y, sz)` to any Air Defense in `layout`.
fn min_dist_to_ad(layout: &Layout, x: i32, y: i32, sz: i32) -> f64 {
    let cx = x as f64 + sz as f64 * 0.5;
    let cy = y as f64 + sz as f64 * 0.5;
    layout
        .buildings
        .iter()
        .filter(|b| b.key == "ad")
        .map(|b| {
            let bx = b.position.0 as f64 + 1.5;
            let by = b.position.1 as f64 + 1.5;
            (cx - bx).hypot(cy - by)
        })
        .fold(99.0_f64, f64::min)
}

/// Map an angle in radians (from base center toward attacking army entry edge) to nearest 8-way Mode.
fn angle_to_sweeper_mode(rad: f64) -> Mode {
    let deg = rad.to_degrees().rem_euclid(360.0);
    match ((deg + 22.5) / 45.0).floor() as usize % 8 {
        0 => Mode::E,
        1 => Mode::SE,
        2 => Mode::S,
        3 => Mode::SW,
        4 => Mode::W,
        5 => Mode::NW,
        6 => Mode::N,
        _ => Mode::NE,
    }
}

/// Relocate any traps overlapped by a moved building rectangle `(np.0, np.1, sz)` near `old`.
fn displace_overlapped_traps(
    layout: &mut Layout,
    np: (i32, i32),
    old: (i32, i32),
    sz: i32,
    rng: &mut Rng64,
) -> bool {
    let mut trap_occ = build_full_occ(layout, &[]);
    for ti in 0..layout.traps.len() {
        let tp = layout.traps[ti].position;
        let tsz = trap_size(&layout.traps[ti].key);
        let overlaps =
            tp.0 < np.0 + sz && tp.0 + tsz > np.0 && tp.1 < np.1 + sz && tp.1 + tsz > np.1;
        if overlaps {
            let min_edge = match layout.traps[ti].key.as_str() {
                "seeking" | "airbomb" => 5,
                "giga" | "tornado" | "giant" => 4,
                _ => 2,
            };
            let Some(reloc) = nearest_free_tile(&trap_occ, old.0, old.1, tsz, min_edge, 7, rng)
            else {
                return false;
            };
            layout.traps[ti].position = reloc;
            mark_rect(&mut trap_occ, reloc.0, reloc.1, tsz, true);
        }
    }
    true
}

/// Apply one single surgical operator to `layout` in place. Returns a human-readable tag if mutated.
fn apply_one_surgical_op(
    layout: &mut Layout,
    ev: &WarCwlEval,
    allow_eq_tower: bool,
    air_crisis: bool,
    golem_crisis: bool,
    rng: &mut Rng64,
) -> Option<String> {
    let roll = rng.next_usize(100);
    match roll {
        // 0..14: Exact Same-Size Building Swap (3x3 <-> 3x3 or 2x2 <-> 2x2)
        0..=13 => {
            let swap_2x2 = rng.chance(0.45);
            let idxs: Vec<usize> = layout
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    let sz = bldg_size(&b.key);
                    if edge_dist(b.position.0, b.position.1, sz) < 5 {
                        return false;
                    }
                    if swap_2x2 {
                        sz == 2 && is_interior_swappable_2x2(&b.key)
                    } else {
                        sz == 3 && is_interior_swappable_3x3(&b.key)
                    }
                })
                .map(|(i, _)| i)
                .collect();
            if idxs.len() < 2 {
                return None;
            }
            let a = idxs[rng.next_usize(idxs.len())];
            let mut b = idxs[rng.next_usize(idxs.len())];
            for _ in 0..8 {
                if b != a && layout.buildings[b].key != layout.buildings[a].key {
                    break;
                }
                b = idxs[rng.next_usize(idxs.len())];
            }
            if a == b || layout.buildings[a].key == layout.buildings[b].key {
                return None;
            }
            let pa = layout.buildings[a].position;
            let pb = layout.buildings[b].position;
            layout.buildings[a].position = pb;
            layout.buildings[b].position = pa;
            Some(format!(
                "swap({}@{:?}<->{}@{:?})",
                layout.buildings[a].key, pb, layout.buildings[b].key, pa
            ))
        }

        // 14..22: Anti-Bait / Anti-Arrow Deep Spell Tower Surgery (v6!)
        // Specifically rescues edge-baitable (edge < 11) or Giant-Arrow-exposed Spell Towers!
        14..=21 => {
            let st_idxs: Vec<usize> = layout
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, b)| b.key == "st")
                .map(|(i, _)| i)
                .collect();
            if st_idxs.is_empty() {
                return None;
            }
            // Prefer an edge-baitable Spell Tower (edge < 11) if one exists!
            let si = st_idxs
                .iter()
                .copied()
                .find(|&i| {
                    edge_dist(
                        layout.buildings[i].position.0,
                        layout.buildings[i].position.1,
                        2,
                    ) < 11
                })
                .unwrap_or_else(|| st_idxs[rng.next_usize(st_idxs.len())]);

            if rng.chance(0.55) {
                // Swap ST with a deep interior 2x2 building (edge >= 11!)
                let deep_2x2: Vec<usize> = layout
                    .buildings
                    .iter()
                    .enumerate()
                    .filter(|&(i, b)| {
                        i != si
                            && bldg_size(&b.key) == 2
                            && is_interior_swappable_2x2(&b.key)
                            && b.key != "st"
                            && edge_dist(b.position.0, b.position.1, 2) >= 11
                    })
                    .map(|(i, _)| i)
                    .collect();
                if deep_2x2.is_empty() {
                    return None;
                }
                let other = deep_2x2[rng.next_usize(deep_2x2.len())];
                let pa = layout.buildings[si].position;
                let pb = layout.buildings[other].position;
                layout.buildings[si].position = pb;
                layout.buildings[other].position = pa;
                // Optionally also flip Invis -> Rage/Poison when deepening to prevent Giant Arrow pre-trigger
                if layout.buildings[si].mode == Some(Mode::Invis) && rng.chance(0.4) {
                    layout.buildings[si].mode = Some(if rng.chance(0.6) {
                        Mode::Rage
                    } else {
                        Mode::Poison
                    });
                }
                Some(format!(
                    "st_deep_swap({:?}->{:?} with {}, mode={:?})",
                    pa, pb, layout.buildings[other].key, layout.buildings[si].mode
                ))
            } else {
                // Slide ST into a deep (edge >= 11) open interior tile near TH/Monolith/Firespitter!
                let old = layout.buildings[si].position;
                let occ = build_bldg_wall_occ(layout, Some(si));
                let anchors: Vec<(i32, i32)> = layout
                    .buildings
                    .iter()
                    .filter(|b| matches!(b.key.as_str(), "th" | "mono" | "firespitter" | "scatter"))
                    .map(|b| b.position)
                    .collect();
                if anchors.is_empty() {
                    return None;
                }
                let anc = anchors[rng.next_usize(anchors.len())];
                let np = nearest_free_tile(&occ, anc.0, anc.1, 2, 11, 5, rng)?;
                if np == old {
                    return None;
                }
                let saved = layout.clone();
                layout.buildings[si].position = np;
                if !displace_overlapped_traps(layout, np, old, 2, rng) {
                    *layout = saved;
                    return None;
                }
                Some(format!("st_deep_slide({:?}->{:?})", old, np))
            }
        }

        // 22..32: Exact-Tile Building Slide (1..=3 tiles, nudging displaced traps out cleanly)
        22..=31 => {
            let idxs: Vec<usize> = layout
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    matches!(
                        b.key.as_str(),
                        "st" | "sweeper"
                            | "inferno"
                            | "firespitter"
                            | "scatter"
                            | "mono"
                            | "ad"
                            | "xbow"
                            | "tesla"
                            | "banner"
                            | "bh"
                    )
                })
                .map(|(i, _)| i)
                .collect();
            if idxs.is_empty() {
                return None;
            }
            let bi = idxs[rng.next_usize(idxs.len())];
            let sz = bldg_size(&layout.buildings[bi].key);
            let old = layout.buildings[bi].position;
            let min_edge = if layout.buildings[bi].key == "st" {
                11
            } else {
                6
            };
            let occ = build_bldg_wall_occ(layout, Some(bi));
            let mut cands = Vec::new();
            for dy in -3..=3 {
                for dx in -3..=3 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = old.0 + dx;
                    let ny = old.1 + dy;
                    if edge_dist(nx, ny, sz) >= min_edge && rect_free(&occ, nx, ny, sz) {
                        cands.push((nx, ny));
                    }
                }
            }
            if cands.is_empty() {
                return None;
            }
            let np = cands[rng.next_usize(cands.len())];
            let saved = layout.clone();
            layout.buildings[bi].position = np;
            if !displace_overlapped_traps(layout, np, old, sz, rng) {
                *layout = saved;
                return None;
            }
            Some(format!(
                "slide({}@{:?}->{:?})",
                layout.buildings[bi].key, old, np
            ))
        }

        // 32..40: Coordinated Hidden Tesla Farm / Corner Timefail Surgery (v6!)
        32..=39 => {
            let tes_idxs: Vec<usize> = layout
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, b)| b.key == "tesla")
                .map(|(i, _)| i)
                .collect();
            if tes_idxs.is_empty() {
                return None;
            }
            if rng.chance(0.45) {
                // Plant a single corner timefail troll Tesla (far map corners!) to bleed 20s off 150s+ attacks!
                let ti = tes_idxs[rng.next_usize(tes_idxs.len())];
                let old = layout.buildings[ti].position;
                let occ = build_bldg_wall_occ(layout, Some(ti));
                let corners = [(1, 1), (41, 1), (1, 41), (41, 41), (2, 1), (40, 41)];
                let c = corners[rng.next_usize(corners.len())];
                let np = nearest_free_tile(&occ, c.0, c.1, 2, 0, 3, rng)?;
                if np == old {
                    return None;
                }
                let saved = layout.clone();
                layout.buildings[ti].position = np;
                if !displace_overlapped_traps(layout, np, old, 2, rng) {
                    *layout = saved;
                    return None;
                }
                Some(format!("corner_tesla({:?}->{:?})", old, np))
            } else {
                // Relocate 2 Teslas together onto a failure_heat / tome_expiry_heat ambush pocket!
                let hot = sample_hot_tiles(ev, 1.4, 1.0, 1.6, 1.0, 5);
                if hot.is_empty() {
                    return None;
                }
                let pick = hot[rng.next_usize(hot.len().min(14))];
                let t1 = tes_idxs[rng.next_usize(tes_idxs.len())];
                let old1 = layout.buildings[t1].position;
                let occ1 = build_bldg_wall_occ(layout, Some(t1));
                let p1 = nearest_free_tile(&occ1, pick.0, pick.1, 2, 4, 4, rng)?;
                let saved = layout.clone();
                layout.buildings[t1].position = p1;
                if !displace_overlapped_traps(layout, p1, old1, 2, rng) {
                    *layout = saved;
                    return None;
                }
                if tes_idxs.len() >= 2 {
                    let t2 = tes_idxs
                        .iter()
                        .copied()
                        .filter(|&idx| idx != t1)
                        .nth(rng.next_usize(tes_idxs.len() - 1))
                        .unwrap();
                    let old2 = layout.buildings[t2].position;
                    let occ2 = build_bldg_wall_occ(layout, Some(t2));
                    if let Some(p2) = nearest_free_tile(&occ2, p1.0, p1.1, 2, 4, 4, rng) {
                        let saved2 = layout.clone();
                        layout.buildings[t2].position = p2;
                        if !displace_overlapped_traps(layout, p2, old2, 2, rng) {
                            *layout = saved2;
                        } else {
                            return Some(format!(
                                "tesla_farm({:?}->{:?},{:?}->{:?})",
                                old1, p1, old2, p2
                            ));
                        }
                    }
                }
                Some(format!("tesla_ambush({:?}->{:?})", old1, p1))
            }
        }

        // 40..51: Deep Heatmap-Targeted Double-SAM Pair Relocation (anti-Totem Dragon killer!)
        // When air_crisis is active, plant SAM pairs DEEP (`edge >= 8`) so Sky Wagon Balloons/Boogers
        // die outside and 6,300 HP Dragons + Dragon Riders fly straight into 2x SAM post-Tome!
        40..=50 => {
            let sam_idxs: Vec<usize> = layout
                .traps
                .iter()
                .enumerate()
                .filter(|(_, t)| t.key == "seeking")
                .map(|(i, _)| i)
                .collect();
            if sam_idxs.len() < 2 {
                return None;
            }
            let min_edge = if air_crisis && rng.chance(0.75) { 8 } else { 5 };
            let hot = sample_hot_tiles(ev, 2.0, 1.4, 1.0, 0.0, min_edge);
            if hot.is_empty() {
                return None;
            }
            let pick = hot[rng.next_usize(hot.len().min(16))];
            let s1 = sam_idxs[rng.next_usize(sam_idxs.len())];
            let mut s2 = sam_idxs[rng.next_usize(sam_idxs.len())];
            if s2 == s1 {
                s2 = sam_idxs
                    [(sam_idxs.iter().position(|&i| i == s1).unwrap() + 1) % sam_idxs.len()];
            }
            let mut occ = build_full_occ(layout, &[s1, s2]);
            let p1 = nearest_free_tile(&occ, pick.0, pick.1, 1, min_edge, 4, rng)?;
            mark_rect(&mut occ, p1.0, p1.1, 1, true);
            let mut partners = Vec::new();
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let d2 = dx * dx + dy * dy;
                    if (2..=8).contains(&d2) {
                        let nx = p1.0 + dx;
                        let ny = p1.1 + dy;
                        if edge_dist(nx, ny, 1) >= min_edge && rect_free(&occ, nx, ny, 1) {
                            partners.push((nx, ny));
                        }
                    }
                }
            }
            let p2 = if partners.is_empty() {
                nearest_free_tile(&occ, pick.0, pick.1, 1, min_edge, 4, rng)?
            } else {
                partners[rng.next_usize(partners.len())]
            };
            layout.traps[s1].position = p1;
            layout.traps[s2].position = p2;
            // Coordinated Anti-Totem Trap Web: when air_crisis is active, also snap 1-2 Air Bombs
            // (>= 4.6t from ADs) and 1 Air Skeleton directly onto the SAME post-Tome kill corridor!
            if air_crisis && rng.chance(0.55) {
                let mut extra_tags = Vec::new();
                let ab_idxs: Vec<usize> = layout
                    .traps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.key == "airbomb")
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&ai) = ab_idxs.get(rng.next_usize(ab_idxs.len().max(1))) {
                    let mut occ2 = build_full_occ(layout, &[ai]);
                    for _ in 0..8 {
                        if let Some(ap) = nearest_free_tile(&occ2, p1.0, p1.1, 1, min_edge, 4, rng)
                        {
                            if min_dist_to_ad(layout, ap.0, ap.1, 1) >= 4.6 {
                                layout.traps[ai].position = ap;
                                mark_rect(&mut occ2, ap.0, ap.1, 1, true);
                                extra_tags.push(format!("rab@{ap:?}"));
                                break;
                            }
                        }
                    }
                }
                let sk_idxs: Vec<usize> = layout
                    .traps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.key == "skeleton")
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&ski) = sk_idxs.get(rng.next_usize(sk_idxs.len().max(1))) {
                    let occ3 = build_full_occ(layout, &[ski]);
                    if let Some(skp) = nearest_free_tile(&occ3, p1.0, p1.1, 1, min_edge, 4, rng) {
                        layout.traps[ski].position = skp;
                        layout.traps[ski].mode = Some(Mode::Air);
                        extra_tags.push(format!("askel@{skp:?}"));
                    }
                }
                if !extra_tags.is_empty() {
                    return Some(format!(
                        "totem_web({:?},{:?}+{})",
                        p1,
                        p2,
                        extra_tags.join("+")
                    ));
                }
            }
            Some(format!("double_sam({:?},{:?})", p1, p2))
        }

        // 51..59: Heatmap-Targeted 3-RAB (Air Bomb) Pocket (strictly >= 4.6t from ADs!)
        51..=58 => {
            let ab_idxs: Vec<usize> = layout
                .traps
                .iter()
                .enumerate()
                .filter(|(_, t)| t.key == "airbomb")
                .map(|(i, _)| i)
                .collect();
            if ab_idxs.len() < 2 {
                return None;
            }
            let hot = sample_hot_tiles(ev, 1.5, 1.6, 0.8, 0.0, 5);
            let valid_hot: Vec<(i32, i32, f32)> = hot
                .into_iter()
                .filter(|&(x, y, _)| min_dist_to_ad(layout, x, y, 1) >= 4.6)
                .collect();
            if valid_hot.is_empty() {
                return None;
            }
            let pick = valid_hot[rng.next_usize(valid_hot.len().min(12))];
            let count = if ab_idxs.len() >= 3 && rng.chance(0.55) {
                3
            } else {
                2
            };
            let mut chosen = Vec::with_capacity(count);
            let start = rng.next_usize(ab_idxs.len());
            for k in 0..count {
                chosen.push(ab_idxs[(start + k) % ab_idxs.len()]);
            }
            let mut occ = build_full_occ(layout, &chosen);
            let mut placed = Vec::new();
            for &ti in &chosen {
                let mut best_p = None;
                for _ in 0..10 {
                    if let Some(p) = nearest_free_tile(&occ, pick.0, pick.1, 1, 5, 3, rng) {
                        if min_dist_to_ad(layout, p.0, p.1, 1) >= 4.6 {
                            best_p = Some(p);
                            break;
                        }
                    }
                }
                let p = best_p?;
                mark_rect(&mut occ, p.0, p.1, 1, true);
                layout.traps[ti].position = p;
                placed.push(p);
            }
            Some(format!("rab_pocket({:?})", placed))
        }

        // 59..68: Heatmap-Targeted Tornado + Giga Bomb Corridor Relocation!
        59..=67 => {
            let torn_idx = layout.traps.iter().position(|t| t.key == "tornado");
            let giga_idx = layout.traps.iter().position(|t| t.key == "giga");
            let hot = sample_hot_tiles(
                ev,
                if air_crisis { 2.0 } else { 1.2 },
                if air_crisis { 1.4 } else { 0.8 },
                1.5,
                if golem_crisis { 1.8 } else { 0.5 },
                5,
            );
            if hot.is_empty() {
                return None;
            }
            let pick = hot[rng.next_usize(hot.len().min(14))];
            let mut skip = Vec::new();
            let move_torn = torn_idx.is_some() && rng.chance(0.8);
            let move_giga = giga_idx.is_some() && (!move_torn || rng.chance(0.55));
            if move_torn {
                skip.push(torn_idx.unwrap());
            }
            if move_giga {
                skip.push(giga_idx.unwrap());
            }
            let mut occ = build_full_occ(layout, &skip);
            let mut desc = Vec::new();
            if move_giga {
                let gi = giga_idx.unwrap();
                if let Some(gp) = nearest_free_tile(&occ, pick.0, pick.1, 2, 5, 4, rng) {
                    layout.traps[gi].position = gp;
                    mark_rect(&mut occ, gp.0, gp.1, 2, true);
                    desc.push(format!("giga@{:?}", gp));
                }
            }
            if move_torn {
                let ti = torn_idx.unwrap();
                let anchor = if move_giga {
                    layout.traps[giga_idx.unwrap()].position
                } else {
                    (pick.0, pick.1)
                };
                if let Some(tp) = nearest_free_tile(&occ, anchor.0, anchor.1, 1, 5, 3, rng) {
                    layout.traps[ti].position = tp;
                    desc.push(format!("torn@{:?}", tp));
                }
            }
            if desc.is_empty() {
                None
            } else {
                Some(format!("giga_torn({})", desc.join("+")))
            }
        }

        // 68..76: Targeted Anti-Meteor-Golem / Anti-Thrower Ground Trap Cluster (v6!)
        68..=75 => {
            let hot = sample_hot_tiles(ev, 0.4, 0.0, 1.5, 2.2, 4);
            if hot.is_empty() {
                return None;
            }
            let pick = hot[rng.next_usize(hot.len().min(14))];
            let roll_g = rng.next_usize(3);
            if roll_g == 0 {
                // Move a Giant Bomb + Spring Trap pair onto the Meteor Golem / Thrower path!
                let gb_idxs: Vec<usize> = layout
                    .traps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.key == "giant")
                    .map(|(i, _)| i)
                    .collect();
                let spr_idxs: Vec<usize> = layout
                    .traps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.key == "spring")
                    .map(|(i, _)| i)
                    .collect();
                if gb_idxs.is_empty() || spr_idxs.is_empty() {
                    return None;
                }
                let gi = gb_idxs[rng.next_usize(gb_idxs.len())];
                let si = spr_idxs[rng.next_usize(spr_idxs.len())];
                let mut occ = build_full_occ(layout, &[gi, si]);
                let gp = nearest_free_tile(&occ, pick.0, pick.1, 2, 4, 4, rng)?;
                mark_rect(&mut occ, gp.0, gp.1, 2, true);
                let sp = nearest_free_tile(&occ, gp.0, gp.1, 1, 4, 3, rng)?;
                layout.traps[gi].position = gp;
                layout.traps[si].position = sp;
                Some(format!("anti_golem_gb_spr({:?},{:?})", gp, sp))
            } else if roll_g == 1 {
                // Move 2 Spring Traps onto ground_heat to fling Throwers / Meteormites / Ruin Knights!
                let spr_idxs: Vec<usize> = layout
                    .traps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.key == "spring")
                    .map(|(i, _)| i)
                    .collect();
                if spr_idxs.len() < 2 {
                    return None;
                }
                let i1 = rng.next_usize(spr_idxs.len());
                let s1 = spr_idxs[i1];
                let s2 = spr_idxs[(i1 + 1 + rng.next_usize(spr_idxs.len() - 1)) % spr_idxs.len()];
                let mut occ = build_full_occ(layout, &[s1, s2]);
                let p1 = nearest_free_tile(&occ, pick.0, pick.1, 1, 4, 3, rng)?;
                mark_rect(&mut occ, p1.0, p1.1, 1, true);
                let p2 = nearest_free_tile(&occ, pick.0, pick.1, 1, 4, 4, rng)?;
                layout.traps[s1].position = p1;
                layout.traps[s2].position = p2;
                Some(format!("anti_golem_springs({:?},{:?})", p1, p2))
            } else {
                // Move Skeleton Trap onto ground_heat / tome_expiry_heat (Ground vs Golem, Air vs Dragon!)
                let sk_idxs: Vec<usize> = layout
                    .traps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.key == "skeleton")
                    .map(|(i, _)| i)
                    .collect();
                if sk_idxs.is_empty() {
                    return None;
                }
                let si = sk_idxs[rng.next_usize(sk_idxs.len())];
                let occ = build_full_occ(layout, &[si]);
                let p = nearest_free_tile(&occ, pick.0, pick.1, 1, 5, 3, rng)?;
                layout.traps[si].position = p;
                layout.traps[si].mode = Some(if golem_crisis && rng.chance(0.55) {
                    Mode::Ground
                } else {
                    Mode::Air
                });
                Some(format!("skel({:?},{:?})", p, layout.traps[si].mode))
            }
        }

        // 76..82: Air Sweeper Aim Optimization
        76..=81 => {
            let sw_idxs: Vec<usize> = layout
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, b)| b.key == "sweeper")
                .map(|(i, _)| i)
                .collect();
            if sw_idxs.is_empty() {
                return None;
            }
            let si = sw_idxs[rng.next_usize(sw_idxs.len())];
            let old = layout.buildings[si].mode;
            let new_mode = if air_crisis && rng.chance(0.70) {
                // Prioritize aiming directly INTO Totem Sky-Wagon Dragons (Air Sweepers ignore Totems!)
                let totem_angles: Vec<f64> = ev
                    .per_army
                    .iter()
                    .filter(|r| r.three_star_rate >= 0.50 && r.army_id.contains("totem"))
                    .map(|r| r.chosen_plan_angle)
                    .collect();
                let air_losers: Vec<f64> = if !totem_angles.is_empty() && rng.chance(0.75) {
                    totem_angles
                } else {
                    ev.per_army
                        .iter()
                        .filter(|r| {
                            r.three_star_rate > 0.25
                                && (r.army_id.contains("dragon") || r.army_id.contains("hydra"))
                        })
                        .map(|r| r.chosen_plan_angle)
                        .collect()
                };
                if !air_losers.is_empty() {
                    let ang = air_losers[rng.next_usize(air_losers.len())];
                    let base_dir = angle_to_sweeper_mode(ang);
                    if Some(base_dir) == old {
                        let pos = SWEEPER_DIRS
                            .iter()
                            .position(|&m| m == base_dir)
                            .unwrap_or(0);
                        let delta = if rng.chance(0.5) { 1 } else { 7 };
                        SWEEPER_DIRS[(pos + delta) % 8]
                    } else {
                        base_dir
                    }
                } else {
                    SWEEPER_DIRS[rng.next_usize(SWEEPER_DIRS.len())]
                }
            } else {
                SWEEPER_DIRS[rng.next_usize(SWEEPER_DIRS.len())]
            };
            if Some(new_mode) == old {
                return None;
            }
            layout.buildings[si].mode = Some(new_mode);
            Some(format!("sweeper_aim({:?}->{:?})", old, new_mode))
        }

        // 82..87: Firespitter Aim Rotation
        82..=86 => {
            let fs_idxs: Vec<usize> = layout
                .buildings
                .iter()
                .enumerate()
                .filter(|(_, b)| b.key == "firespitter")
                .map(|(i, _)| i)
                .collect();
            if fs_idxs.is_empty() {
                return None;
            }
            let fi = fs_idxs[rng.next_usize(fs_idxs.len())];
            let old = layout.buildings[fi].mode;
            let nm = FIRESPITTER_DIRS[rng.next_usize(FIRESPITTER_DIRS.len())];
            if Some(nm) == old {
                return None;
            }
            layout.buildings[fi].mode = Some(nm);
            Some(format!("firespitter_aim({:?}->{:?})", old, nm))
        }

        // 87..93: Spell Tower / Inferno / X-Bow / MGT / Crafting Mode Flip
        87..=92 => match rng.next_usize(5) {
            0 => {
                let st_idxs: Vec<usize> = layout
                    .buildings
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.key == "st")
                    .map(|(i, _)| i)
                    .collect();
                if st_idxs.is_empty() {
                    return None;
                }
                let si = st_idxs[rng.next_usize(st_idxs.len())];
                let pool: &[Mode] = if air_crisis && rng.chance(0.75) {
                    &[Mode::Poison, Mode::Rage]
                } else if allow_eq_tower {
                    &[Mode::Rage, Mode::Poison, Mode::Invis, Mode::Eq]
                } else {
                    &[Mode::Rage, Mode::Poison, Mode::Invis]
                };
                let old = layout.buildings[si].mode;
                let nm = pool[rng.next_usize(pool.len())];
                if Some(nm) == old {
                    return None;
                }
                layout.buildings[si].mode = Some(nm);
                Some(format!("st_mode({:?}->{:?})", old, nm))
            }
            1 => {
                let inf_idxs: Vec<usize> = layout
                    .buildings
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.key == "inferno")
                    .map(|(i, _)| i)
                    .collect();
                if inf_idxs.is_empty() {
                    return None;
                }
                // Under air_crisis, prefer flipping a Single Inferno -> Multi to shred Totem+Minion swarms!
                let single_idx = if air_crisis && rng.chance(0.80) {
                    inf_idxs
                        .iter()
                        .copied()
                        .find(|&i| layout.buildings[i].mode == Some(Mode::Single))
                } else {
                    None
                };
                let ii = single_idx.unwrap_or_else(|| inf_idxs[rng.next_usize(inf_idxs.len())]);
                let nm = if layout.buildings[ii].mode == Some(Mode::Single) {
                    Mode::Multi
                } else {
                    Mode::Single
                };
                layout.buildings[ii].mode = Some(nm);
                Some(format!("inferno_mode({:?})", nm))
            }
            2 => {
                let xb_idxs: Vec<usize> = layout
                    .buildings
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.key == "xbow")
                    .map(|(i, _)| i)
                    .collect();
                if xb_idxs.is_empty() {
                    return None;
                }
                let ground_idx = if air_crisis && rng.chance(0.85) {
                    xb_idxs
                        .iter()
                        .copied()
                        .find(|&i| layout.buildings[i].mode == Some(Mode::Ground))
                } else {
                    None
                };
                let xi = ground_idx.unwrap_or_else(|| xb_idxs[rng.next_usize(xb_idxs.len())]);
                let nm = if layout.buildings[xi].mode == Some(Mode::Both) {
                    Mode::Ground
                } else {
                    Mode::Both
                };
                layout.buildings[xi].mode = Some(nm);
                Some(format!("xbow_mode({:?})", nm))
            }
            3 => {
                let ci = layout.buildings.iter().position(|b| b.key == "crafting")?;
                let pool = [Mode::Hunter, Mode::Candle, Mode::Cake];
                let old = layout.buildings[ci].mode;
                let nm = pool[rng.next_usize(pool.len())];
                if Some(nm) == old {
                    return None;
                }
                layout.buildings[ci].mode = Some(nm);
                Some(format!("crafting_mode({:?})", nm))
            }
            _ => {
                let mi = layout.buildings.iter().position(|b| b.key == "mgt")?;
                let nm = if layout.buildings[mi].mode == Some(Mode::Short) {
                    Mode::Long
                } else {
                    Mode::Short
                };
                layout.buildings[mi].mode = Some(nm);
                Some(format!("mgt_mode({:?})", nm))
            }
        },

        // 93..96: Exact-325 Wall-Conserving Micro-Shift (open-mouth / funnel baffle tweak, v6!)
        93..=95 => {
            let mut wall_set: BTreeSet<(i32, i32)> =
                layout.walls.iter().map(|w| w.position).collect();
            // Pick a leaf/spur wall (1 orthogonal neighbor) so moving it never breaks a room seal
            let leaf_idxs: Vec<usize> = layout
                .walls
                .iter()
                .enumerate()
                .filter(|(_, w)| {
                    let (x, y) = w.position;
                    let deg = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .filter(|&&(dx, dy)| wall_set.contains(&(x + dx, y + dy)))
                        .count();
                    deg == 1
                })
                .map(|(i, _)| i)
                .collect();
            if leaf_idxs.is_empty() {
                return None;
            }
            let wi = leaf_idxs[rng.next_usize(leaf_idxs.len())];
            let old = layout.walls[wi].position;
            wall_set.remove(&old);
            let occ = build_full_occ(layout, &[]);
            // Attach it to another outer wall tile inside [4..=39] as a 1-tile anti-SWB baffle
            let anchor = layout.walls[rng.next_usize(layout.walls.len())].position;
            let mut dests = Vec::new();
            for &(dx, dy) in &[(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = anchor.0 + dx;
                let ny = anchor.1 + dy;
                if (4..=39).contains(&nx) && (4..=39).contains(&ny) && rect_free(&occ, nx, ny, 1) {
                    dests.push((nx, ny));
                }
            }
            if dests.is_empty() {
                return None;
            }
            let np = dests[rng.next_usize(dests.len())];
            layout.walls[wi].position = np;
            Some(format!("wall_shift({:?}->{:?})", old, np))
        }

        // 96..100: Defending Hero Quartet / Banner Permutation OR CC Preset Swap!
        _ => {
            if rng.chance(0.55) {
                if rng.chance(0.5) && layout.setup.heroes.len() >= 2 {
                    let n = layout.setup.heroes.len();
                    let a = rng.next_usize(n);
                    let b = (a + 1 + rng.next_usize(n - 1)) % n;
                    let ba = layout.setup.heroes[a].banner.clone();
                    let bb = layout.setup.heroes[b].banner.clone();
                    layout.setup.heroes[a].banner = bb;
                    layout.setup.heroes[b].banner = ba;
                    Some(format!(
                        "hero_banner_swap({}<->{})",
                        layout.setup.heroes[a].hero, layout.setup.heroes[b].hero
                    ))
                } else {
                    let q = HeroQuartet::ALL[rng.next_usize(HeroQuartet::ALL.len())];
                    let banners: Vec<Option<String>> = layout
                        .setup
                        .heroes
                        .iter()
                        .map(|h| h.banner.clone())
                        .collect();
                    let names = q.names();
                    layout.setup.heroes = names
                        .into_iter()
                        .enumerate()
                        .map(|(i, hero)| HeroBinding {
                            hero,
                            banner: banners.get(i).cloned().flatten(),
                        })
                        .collect();
                    Some(format!("heroes({:?})", q))
                }
            } else {
                let cc = if air_crisis && rng.chance(0.70) {
                    let aa_cc = [
                        CcPreset::TripleSuperMinionHh,
                        CcPreset::IceSuperMinionHh,
                        CcPreset::SuperMinionDragonHh,
                        CcPreset::SuperDragonIce,
                        CcPreset::HoundHeadhunter,
                    ];
                    aa_cc[rng.next_usize(aa_cc.len())]
                } else {
                    CcPreset::ALL[rng.next_usize(CcPreset::ALL.len())]
                };
                layout.setup.cc_troops = cc
                    .troops()
                    .into_iter()
                    .map(|(name, count)| CcEntry {
                        name,
                        source: None,
                        level: None,
                        count,
                        object_form: true,
                    })
                    .collect();
                Some(format!("cc({:?})", cc))
            }
        }
    }
}

/// A local move never re-packs the parent. For a ground breach, move the
/// end of a nearby baffle by at most four tiles towards observed traffic.
/// For air, rotate the sweeper covering a successful entry. Hidden-only
/// variants keep the same scout and use independent real simulations.
pub fn route_neighbors(
    parent: &Layout,
    ev: &WarCwlEval,
    rules: &BaseRules,
    cat: &Arc<Catalog>,
    seed: u64,
) -> Result<Vec<(Layout, ProHygieneReport, String)>, String> {
    let mut result = Vec::new();
    let mut seen = BTreeSet::from([layout_fingerprint(parent)]);
    let mut rng = Rng64::new(seed ^ layout_fingerprint(parent));
    let accept = |l: &Layout| {
        admit(l.clone(), rules, cat.clone(), &strict_th17_policy()).ok()?;
        let audit = audit_layout(l, cat);
        audit.passed.then_some(audit)
    };
    let mut air: Vec<_> = ev
        .per_army
        .iter()
        .filter(|a| {
            a.three_star_rate > 0.0
                && ["dragon", "hydra", "lalo"]
                    .iter()
                    .any(|f| a.army_id.contains(f))
        })
        .collect();
    air.sort_by(|a, b| {
        b.three_star_rate
            .total_cmp(&a.three_star_rate)
            .then_with(|| b.clear_margin.total_cmp(&a.clear_margin))
    });
    for hit in air {
        let angle = hit.chosen_plan_angle;
        let target = angle_to_sweeper_mode(angle);
        let best = parent
            .buildings
            .iter()
            .enumerate()
            .filter(|(_, b)| b.key == "sweeper" && b.mode != Some(target))
            .max_by(|(_, a), (_, b)| {
                let projection =
                    |p: (i32, i32)| p.0 as f64 * angle.cos() + p.1 as f64 * angle.sin();
                projection(a.position).total_cmp(&projection(b.position))
            });
        if let Some((i, _)) = best {
            let mut l = parent.clone();
            l.buildings[i].mode = Some(target);
            if let Some(audit) = accept(&l) {
                seen.insert(layout_fingerprint(&l));
                result.push((l, audit, format!("aim {} at {:.3}", hit.army_id, angle)));
                break;
            }
        }
    }
    let occ = build_full_occ(parent, &[]);
    let walls: BTreeSet<_> = parent.walls.iter().map(|w| w.position).collect();
    let mut moves = Vec::new();
    for (i, w) in parent.walls.iter().enumerate() {
        let (x, y) = w.position;
        let degree = |a, b| {
            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .filter(|&&(dx, dy)| {
                    (a + dx, b + dy) != (x, y) && walls.contains(&(a + dx, b + dy))
                })
                .count()
        };
        if degree(x, y) != 1 {
            continue;
        }
        for u in (x - 4).max(4)..=(x + 4).min(39) {
            for v in (y - 4).max(4)..=(y + 4).min(39) {
                if (x - u).abs() + (y - v).abs() > 4
                    || occ[v as usize][u as usize]
                    || degree(u, v) != 1
                {
                    continue;
                }
                let j = (v * VILLAGE + u) as usize;
                let value = ev.ground_heat[j] * (1.0 + ev.failure_heat[j]);
                if value > 0.0 {
                    moves.push((value, i, (u, v)));
                }
            }
        }
    }
    moves.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, i, pos) in moves.into_iter().take(24) {
        let mut l = parent.clone();
        l.walls[i].position = pos;
        if let Some(audit) = accept(&l) {
            seen.insert(layout_fingerprint(&l));
            result.push((
                l,
                audit,
                format!("baffle {:?} to {:?}", parent.walls[i].position, pos),
            ));
            break;
        }
    }
    // Try to break the best combined Arrow and Backpack line. This
    // changes visible geometry and must receive a fresh scout.
    for candidate in opening_repairs(parent, rules, cat, 1)? {
        if seen.insert(layout_fingerprint(&candidate.0)) {
            result.push(candidate);
        }
    }
    let mut hidden = 0;
    for _ in 0..8 {
        if let Some((l, audit, tag)) =
            propose_hidden_only_neighbor(parent, ev, rules, cat.clone(), &mut rng)
        {
            if seen.insert(layout_fingerprint(&l)) {
                result.push((l, audit, format!("hidden {tag}")));
                hidden += 1;
                if hidden == 2 {
                    break;
                }
            }
        }
    }
    Ok(result)
}

/// Generate one admitted, strict-hygiene-passing surgical neighbor of `base`.
pub fn propose_surgical_neighbor(
    base: &Layout,
    ev: &WarCwlEval,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
    allow_eq_tower: bool,
    rng: &mut Rng64,
) -> Option<(Layout, ProHygieneReport, String)> {
    let air_crisis = ev.per_army.iter().any(|r| {
        r.three_star_rate >= 0.65 && (r.army_id.contains("dragon") || r.army_id.contains("hydra"))
    });
    let golem_crisis = ev.per_army.iter().any(|r| {
        r.three_star_rate >= 0.65
            && (r.army_id.contains("meteor")
                || r.army_id.contains("thrower")
                || r.army_id.contains("root"))
    });
    let policy = strict_th17_policy();
    for _attempt in 0..48 {
        let mut cand = base.clone();
        // 40% single pinpoint edit, 40% 2-op combo, 20% 3-op combo
        let n_ops = if rng.chance(0.40) {
            1
        } else if rng.chance(0.67) {
            2
        } else {
            3
        };
        let mut tags = Vec::new();
        for _ in 0..n_ops {
            if let Some(tag) =
                apply_one_surgical_op(&mut cand, ev, allow_eq_tower, air_crisis, golem_crisis, rng)
            {
                tags.push(tag);
            }
        }
        if tags.is_empty() {
            continue;
        }
        if admit(cand.clone(), rules, Arc::clone(&catalog), &policy).is_err() {
            continue;
        }
        let rep = audit_layout(&cand, &catalog);
        if !rep.passed {
            continue;
        }
        return Some((cand, rep, tags.join(" + ")));
    }
    None
}

/// Generate one admitted surgical neighbor directly from a `Layout` + optional 44×44
/// failure heatmap (works uniformly across Procedural, Freeform, Diagonal, and Anchor bases).
#[allow(clippy::too_many_arguments)]
pub fn propose_lab_surgical_neighbor(
    base: &Layout,
    failure_heat: Option<&[f32]>,
    air_crisis: bool,
    ground_crisis: bool,
    require_hygiene: bool,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
    allow_eq_tower: bool,
    rng: &mut Rng64,
) -> Option<(Layout, ProHygieneReport, String)> {
    let grid_len = crate::redteam::GRID_LEN;
    let heat: Vec<f32> = match failure_heat {
        Some(h) if h.len() == grid_len => h.to_vec(),
        _ => vec![0.25_f32; grid_len],
    };
    let ev = WarCwlEval {
        ground_heat: heat.clone(),
        air_heat: heat.clone(),
        totem_air_heat: heat.clone(),
        failure_heat: heat.clone(),
        tome_expiry_heat: heat.clone(),
        rc_charge_heat: heat.clone(),
        healer_heat: heat,
        ..WarCwlEval::default()
    };
    let parent_st_ok = crate::audit::spell_towers_have_good_coverage(base, &catalog);
    let parent_st_score: i32 = base
        .buildings
        .iter()
        .filter(|b| b.key == "st")
        .map(|st| {
            let (cnt, inner, stor, _) = crate::audit::spell_tower_aura_stats(base, st, &catalog);
            (cnt as i32) * 3 + (inner as i32) * 2 - (stor as i32) * 8
        })
        .sum();
    let policy = strict_th17_policy();
    for _attempt in 0..48 {
        let mut cand = base.clone();
        let n_ops = if rng.chance(0.40) {
            1
        } else if rng.chance(0.67) {
            2
        } else {
            3
        };
        let mut tags = Vec::new();
        for _ in 0..n_ops {
            if let Some(tag) = apply_one_surgical_op(
                &mut cand,
                &ev,
                allow_eq_tower,
                air_crisis,
                ground_crisis,
                rng,
            ) {
                tags.push(tag);
            }
        }
        if tags.is_empty() {
            continue;
        }
        if admit(cand.clone(), rules, Arc::clone(&catalog), &policy).is_err() {
            continue;
        }
        let cand_st_ok = crate::audit::spell_towers_have_good_coverage(&cand, &catalog);
        if !cand_st_ok {
            let cand_st_score: i32 = cand
                .buildings
                .iter()
                .filter(|b| b.key == "st")
                .map(|st| {
                    let (cnt, inner, stor, _) =
                        crate::audit::spell_tower_aura_stats(&cand, st, &catalog);
                    (cnt as i32) * 3 + (inner as i32) * 2 - (stor as i32) * 8
                })
                .sum();
            // Never degrade Spell Tower coverage or swap storages into ST rings;
            // if parent was weak, only accept strict improvement!
            if parent_st_ok || cand_st_score <= parent_st_score {
                continue;
            }
        }
        let rep = audit_layout(&cand, &catalog);
        if require_hygiene && !rep.passed {
            continue;
        }
        return Some((cand, rep, tags.join(" + ")));
    }
    None
}

/// Break a visible Arrow + Backpack line by exchanging an exposed defense
/// with a same-size structure. Re-scout after every swap because a storage
/// site can still intersect the original line after a defense moves there.
/// This proposes candidates only. The full evaluator controls promotion.
pub fn opening_repairs(
    base: &Layout,
    rules: &BaseRules,
    catalog: &Arc<Catalog>,
    limit: usize,
) -> Result<Vec<(Layout, ProHygieneReport, String)>, String> {
    use clash_layout::tactical::TacticalMap;
    let mut out = Vec::new();
    if limit == 0 {
        return Ok(out);
    }
    let map = TacticalMap::analyze(base, catalog)?;
    let Some(before) = map.strongest_air_opening() else {
        return Ok(out);
    };
    let ray = &map.giant_arrow_rays[before.ray];
    let lane = map
        .backpack_lanes
        .iter()
        .find(|lane| lane.deploy == before.duke)
        .expect("selected perimeter lane");
    let policy = strict_th17_policy();
    // Visible indices exclude hidden buildings. Only use positions for mapping.
    let index = |tile| {
        base.buildings
            .iter()
            .position(|b| b.position == tile)
            .expect("visible site")
    };
    let mut targets = before.removed.clone();
    for r in &map.giant_arrow_rays {
        if r.ad_hits >= 3 || r.ad_hits + r.sweeper_hits + r.spell_tower_hits >= 5 {
            for &idx in &r.hit_buildings {
                if matches!(map.buildings[idx].key.as_str(), "ad" | "sweeper" | "st")
                    && !targets.contains(&idx)
                {
                    targets.push(idx);
                }
            }
        }
    }
    targets.sort_by_key(|i| (!before.combined.contains(i), map.buildings[*i].key != "ad"));
    for i in targets {
        let target = &map.buildings[i];
        if !matches!(target.key.as_str(), "ad" | "st" | "sweeper" | "at" | "wt") {
            continue;
        }
        for other in &map.buildings {
            if other.size != target.size
                || ray.hit_buildings.contains(&other.index)
                || lane.hits.contains(&other.index)
                || !matches!(
                    other.key.as_str(),
                    "gs" | "es" | "ds" | "bh" | "bt" | "ric" | "mortar"
                )
            {
                continue;
            }
            let mut cand = base.clone();
            cand.buildings[index(target.pos)].position = other.pos;
            cand.buildings[index(other.pos)].position = target.pos;
            if admit(cand.clone(), rules, Arc::clone(catalog), &policy).is_err() {
                continue;
            }
            let next = TacticalMap::analyze(&cand, catalog)?;
            let Some(after) = next.strongest_air_opening() else {
                continue;
            };
            let fixes_arrow = map.summary.max_arrow_ad_hits >= 3
                && next.summary.max_arrow_ad_hits < 3
                && after.removed.len() <= before.removed.len();
            if !fixes_arrow && !after.cmp_value(&before).is_lt() {
                continue;
            }
            let audit = audit_layout(&cand, catalog);
            if !audit.passed {
                continue;
            }
            let tag = format!(
                "opening({}@{:?}<->{}@{:?}, removals {}->{}, HP {:.0}->{:.0})",
                target.key,
                target.pos,
                other.key,
                other.pos,
                before.removed.len(),
                after.removed.len(),
                before.hp_removed,
                after.hp_removed
            );
            out.push((cand, audit, tag));
            if out.len() == limit {
                return Ok(out);
            }
        }
    }
    Ok(out)
}

#[derive(Clone)]
struct BeamMember {
    layout: Layout,
    audit: ProHygieneReport,
    fast_eval: WarCwlEval,
    verify_eval: WarCwlEval,
    fp: u64,
}

/// Propose a strictly hidden-layer mutation (Hidden Teslas, hidden traps, or CC troops)
/// preserving the EXACT visible layout so `VisiblePlanCache` skips 100% of Stage-1 scouting!
fn propose_hidden_only_neighbor(
    base: &Layout,
    ev: &WarCwlEval,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
    rng: &mut Rng64,
) -> Option<(Layout, ProHygieneReport, String)> {
    let base_vis = crate::visible_layout_fingerprint(base);
    let base_full = layout_fingerprint(base);
    let air_crisis = ev.per_army.iter().any(|r| {
        r.three_star_rate >= 0.65 && (r.army_id.contains("dragon") || r.army_id.contains("hydra"))
    });
    let golem_crisis = ev.per_army.iter().any(|r| {
        r.three_star_rate >= 0.65
            && (r.army_id.contains("meteor")
                || r.army_id.contains("thrower")
                || r.army_id.contains("root"))
    });
    let policy = strict_th17_policy();
    for _attempt in 0..48 {
        let mut cand = base.clone();
        let mut tags = Vec::new();
        let n_ops = if rng.chance(0.55) { 1 } else { 2 };
        for _ in 0..n_ops {
            let roll = rng.next_usize(100);
            let tag = match roll {
                0..=14 => {
                    // Hidden CC package swap
                    let pick = if air_crisis && rng.chance(0.70) {
                        let aa_cc = [
                            CcPreset::TripleSuperMinionHh,
                            CcPreset::IceSuperMinionHh,
                            CcPreset::SuperMinionDragonHh,
                            CcPreset::SuperDragonIce,
                            CcPreset::HoundHeadhunter,
                        ];
                        aa_cc[rng.next_usize(aa_cc.len())]
                    } else {
                        let presets = CcPreset::ALL;
                        presets[rng.next_usize(presets.len())]
                    };
                    let new_cc: Vec<CcEntry> = pick
                        .troops()
                        .iter()
                        .map(|(name, count)| CcEntry {
                            name: name.clone(),
                            source: None,
                            level: None,
                            count: *count,
                            object_form: true,
                        })
                        .collect();
                    if cand.setup.cc_troops == new_cc {
                        None
                    } else {
                        cand.setup.cc_troops = new_cc;
                        Some(format!("cc({})", pick.name()))
                    }
                }
                15..=31 => {
                    // Hidden Tesla farm / ambush relocation
                    let tes_idxs: Vec<usize> = cand
                        .buildings
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| b.key == "tesla")
                        .map(|(i, _)| i)
                        .collect();
                    if tes_idxs.is_empty() {
                        None
                    } else {
                        let hot = sample_hot_tiles(ev, 1.4, 1.0, 1.6, 1.0, 4);
                        if hot.is_empty() {
                            None
                        } else {
                            let pick = hot[rng.next_usize(hot.len().min(16))];
                            let t1 = tes_idxs[rng.next_usize(tes_idxs.len())];
                            let old1 = cand.buildings[t1].position;
                            let occ1 = build_bldg_wall_occ(&cand, Some(t1));
                            nearest_free_tile(&occ1, pick.0, pick.1, 2, 4, 4, rng).and_then(|p1| {
                                if p1 == old1 {
                                    return None;
                                }
                                let saved = cand.clone();
                                cand.buildings[t1].position = p1;
                                if !displace_overlapped_traps(&mut cand, p1, old1, 2, rng) {
                                    cand = saved;
                                    return None;
                                }
                                Some(format!("h_tesla({:?}->{:?})", old1, p1))
                            })
                        }
                    }
                }
                32..=54 => {
                    // Deep SAM pair relocation onto air + tome_expiry heatmap
                    let sam_idxs: Vec<usize> = cand
                        .traps
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.key == "seeking")
                        .map(|(i, _)| i)
                        .collect();
                    let min_edge = if air_crisis && rng.chance(0.75) { 8 } else { 5 };
                    let hot = sample_hot_tiles(ev, 2.0, 1.4, 1.0, 0.0, min_edge);
                    if sam_idxs.is_empty() || hot.is_empty() {
                        None
                    } else {
                        let si = sam_idxs[rng.next_usize(sam_idxs.len())];
                        let pick = hot[rng.next_usize(hot.len().min(18))];
                        let occ = build_full_occ(&cand, &[si]);
                        nearest_free_tile(&occ, pick.0, pick.1, 1, min_edge, 4, rng).map(|np| {
                            let old = cand.traps[si].position;
                            cand.traps[si].position = np;
                            format!("h_sam({:?}->{:?})", old, np)
                        })
                    }
                }
                55..=70 => {
                    // Air Bomb relocation onto air + failure heatmap (away from ADs)
                    let ab_idxs: Vec<usize> = cand
                        .traps
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.key == "airbomb")
                        .map(|(i, _)| i)
                        .collect();
                    let hot = sample_hot_tiles(ev, 1.8, 1.5, 1.2, 0.0, 6);
                    if ab_idxs.is_empty() || hot.is_empty() {
                        None
                    } else {
                        let ai = ab_idxs[rng.next_usize(ab_idxs.len())];
                        let pick = hot[rng.next_usize(hot.len().min(18))];
                        let occ = build_full_occ(&cand, &[ai]);
                        nearest_free_tile(&occ, pick.0, pick.1, 1, 6, 4, rng).map(|np| {
                            let old = cand.traps[ai].position;
                            cand.traps[ai].position = np;
                            format!("h_rab({:?}->{:?})", old, np)
                        })
                    }
                }
                71..=82 => {
                    // Tornado Trap relocation onto tome_expiry + failure choke
                    let torn_idx = cand.traps.iter().position(|t| t.key == "tornado");
                    let hot = sample_hot_tiles(ev, 1.5, 2.0, 1.6, 0.4, 7);
                    if let (Some(ti), false) = (torn_idx, hot.is_empty()) {
                        let pick = hot[rng.next_usize(hot.len().min(14))];
                        let occ = build_full_occ(&cand, &[ti]);
                        nearest_free_tile(&occ, pick.0, pick.1, 1, 7, 4, rng).map(|np| {
                            let old = cand.traps[ti].position;
                            cand.traps[ti].position = np;
                            format!("h_tornado({:?}->{:?})", old, np)
                        })
                    } else {
                        None
                    }
                }
                _ => {
                    // Ground trap (Giant Bomb / Spring / Skeleton) relocation onto ground + failure heat
                    let key = if golem_crisis && rng.chance(0.55) {
                        "giant"
                    } else if rng.chance(0.55) {
                        "spring"
                    } else {
                        "skeleton"
                    };
                    let sz = if key == "giant" { 2 } else { 1 };
                    let idxs: Vec<usize> = cand
                        .traps
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.key == key)
                        .map(|(i, _)| i)
                        .collect();
                    let hot = sample_hot_tiles(ev, 0.3, 0.6, 1.4, 2.0, 5);
                    if idxs.is_empty() || hot.is_empty() {
                        None
                    } else {
                        let ti = idxs[rng.next_usize(idxs.len())];
                        let pick = hot[rng.next_usize(hot.len().min(16))];
                        let occ = build_full_occ(&cand, &[ti]);
                        nearest_free_tile(&occ, pick.0, pick.1, sz, 5, 4, rng).map(|np| {
                            let old = cand.traps[ti].position;
                            cand.traps[ti].position = np;
                            if key == "skeleton" && rng.chance(0.4) {
                                cand.traps[ti].mode = if cand.traps[ti].mode == Some(Mode::Air) {
                                    Some(Mode::Ground)
                                } else {
                                    Some(Mode::Air)
                                };
                            }
                            format!("h_{key}({:?}->{:?})", old, np)
                        })
                    }
                }
            };
            if let Some(t) = tag {
                tags.push(t);
            }
        }
        if tags.is_empty()
            || crate::visible_layout_fingerprint(&cand) != base_vis
            || layout_fingerprint(&cand) == base_full
        {
            continue;
        }
        if admit(cand.clone(), rules, Arc::clone(&catalog), &policy).is_err() {
            continue;
        }
        let rep = audit_layout(&cand, &catalog);
        if !rep.passed {
            continue;
        }
        return Some((cand, rep, tags.join(" + ")));
    }
    None
}

/// Run a multi-round, diverse-beam, CRN-verified surgical optimization loop on an existing TH17 `Layout`.
pub fn polish_layout(
    initial: &Layout,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
    cfg: &PolishConfig,
) -> Result<PolishResult, String> {
    let mut rng = Rng64::new(cfg.seed);
    let beam_k = cfg.beam_width.clamp(1, 6);
    let dip_armies = if cfg.th19_dips { 8 } else { 4 };
    let fast_cfg = RedTeamConfig {
        ranked: cfg.ranked,
        tactical_k: if cfg.ranked { 3 } else { 4 },
        surgical_variants: if cfg.ranked { 0 } else { 1 },
        scout_samples: 2,
        eval_seeds: cfg.fast_seeds.max(1),
        include_dips: true,
        max_th17_armies: if cfg.ranked { 8 } else { 6 },
        max_dip_armies: dip_armies,
        measure_deception: false,
        seed: cfg.seed,
        threads: cfg.threads.max(1),
    };
    let verify_cfg = RedTeamConfig {
        ranked: cfg.ranked,
        tactical_k: if cfg.ranked { 3 } else { 5 },
        surgical_variants: if cfg.ranked { 0 } else { 2 },
        scout_samples: 2,
        eval_seeds: cfg.verify_seeds.max(3),
        include_dips: true,
        max_th17_armies: if cfg.ranked { 8 } else { 6 },
        max_dip_armies: dip_armies,
        measure_deception: false,
        seed: cfg.seed.wrapping_add(77_777),
        threads: cfg.threads.max(1),
    };
    let screen_margin = if cfg.ranked { 0.30 } else { 5.0 };
    let promote_margin = if cfg.ranked { 0.35 } else { 5.0 };
    let beam_slack = if cfg.ranked { 0.25 } else { 3.0 };

    let init_audit = audit_layout(initial, &catalog);
    let init_fast = evaluate_th17_war_cwl(initial, Arc::clone(&catalog), &fast_cfg, &[])?;
    let init_verify = evaluate_th17_war_cwl(initial, Arc::clone(&catalog), &verify_cfg, &[])?;
    let start_verify_score = init_verify.composite_score;

    println!(
        "[v6-beam init mode={}] beam={} fast={:.2} verify={:.2} (TH17 3*={:.1}% | THsurv={:.1}% | Dip 3*={:.1}% | Tr={:.2})",
        if cfg.ranked { "ranked" } else { "war" },
        beam_k,
        init_fast.composite_score,
        init_verify.composite_score,
        init_verify.th17_mean_3star * 100.0,
        init_verify.th17_th_surv * 100.0,
        init_verify.dip_mean_3star * 100.0,
        init_verify.defender_trophies,
    );

    let mut beam = vec![BeamMember {
        layout: initial.clone(),
        audit: init_audit.clone(),
        fast_eval: init_fast.clone(),
        verify_eval: init_verify.clone(),
        fp: layout_fingerprint(initial),
    }];
    // Permanent Hall-of-Fame archive (always preserves `initial` + every verified leader!)
    let mut hall_of_fame: Vec<BeamMember> = vec![beam[0].clone()];

    let mut promotions = 0usize;
    let mut candidates_evaluated = 0usize;
    let mut mutation_log = Vec::new();
    // Keep random exploration in each batch. Avoid proposing the same repair
    // every round while a leader remains unchanged.
    let mut repair_parent = None;
    let mut repairs = Vec::new().into_iter();

    for iter in 0..cfg.iters {
        // Rotate fast screening seed every 5 rounds so fast search explores broad battle RNG
        let mut iter_fast_cfg = fast_cfg.clone();
        iter_fast_cfg.seed = cfg.seed.wrapping_add((iter as u64 / 5).wrapping_mul(313));

        if iter > 0 && iter % 5 == 0 {
            for m in &mut beam {
                m.fast_eval =
                    evaluate_th17_war_cwl(&m.layout, Arc::clone(&catalog), &iter_fast_cfg, &[])?;
            }
        }

        let mut iter_best: Option<(usize, Layout, ProHygieneReport, WarCwlEval, String)> = None;
        for b_i in 0..cfg.batch {
            let parent_idx = if b_i == 0 || beam.len() == 1 {
                0
            } else {
                b_i % beam.len()
            };
            let parent = &beam[parent_idx];
            let directed = if b_i == 0 && cfg.batch > 1 {
                if repair_parent != Some(parent.fp) {
                    repairs = opening_repairs(&parent.layout, rules, &catalog, cfg.iters - iter)?
                        .into_iter();
                    repair_parent = Some(parent.fp);
                }
                repairs.next()
            } else {
                None
            };
            let Some((cand, rep, tag)) = directed.or_else(|| {
                propose_surgical_neighbor(
                    &parent.layout,
                    &parent.verify_eval,
                    rules,
                    Arc::clone(&catalog),
                    cfg.allow_eq_tower,
                    &mut rng,
                )
            }) else {
                continue;
            };
            let ev = evaluate_th17_war_cwl(&cand, Arc::clone(&catalog), &iter_fast_cfg, &[])?;
            candidates_evaluated += 1;
            if ev.composite_score > parent.fast_eval.composite_score + screen_margin {
                let better = iter_best
                    .as_ref()
                    .is_none_or(|(_, _, _, prev, _)| ev.composite_score > prev.composite_score);
                if better {
                    iter_best = Some((parent_idx, cand, rep, ev, tag));
                }
            }
        }

        if let Some((parent_idx, cand, rep, fast_ev, tag)) = iter_best {
            // Confirm on a FRESH high-seed CRN sample against the current beam leader (`beam[0]`)!
            let mut fresh_verify_cfg = verify_cfg.clone();
            fresh_verify_cfg.seed = cfg
                .seed
                .wrapping_add(77_777 + (iter as u64 + 1).wrapping_mul(1_009));
            let ver_leader = evaluate_th17_war_cwl(
                &beam[0].layout,
                Arc::clone(&catalog),
                &fresh_verify_cfg,
                &[],
            )?;
            let ver_cand =
                evaluate_th17_war_cwl(&cand, Arc::clone(&catalog), &fresh_verify_cfg, &[])?;
            let fp = layout_fingerprint(&cand);
            let is_new_leader =
                ver_cand.composite_score > ver_leader.composite_score + promote_margin;
            let enters_beam = !beam.iter().any(|m| m.fp == fp)
                && (beam.len() < beam_k
                    || ver_cand.composite_score > ver_leader.composite_score - beam_slack);

            if is_new_leader {
                promotions += 1;
                let msg = format!(
                    "iter {:02} [p{}->LEAD]: CRN-verify({}s) {:.2} -> {:.2} ({:+.2}) (TH17 {:.1}% | Dip {:.1}% | Tr {:.2}) [{}]",
                    iter + 1,
                    parent_idx,
                    fresh_verify_cfg.eval_seeds,
                    ver_leader.composite_score,
                    ver_cand.composite_score,
                    ver_cand.composite_score - ver_leader.composite_score,
                    ver_cand.th17_mean_3star * 100.0,
                    ver_cand.dip_mean_3star * 100.0,
                    ver_cand.defender_trophies,
                    tag
                );
                println!("  + {msg}");
                mutation_log.push(msg);
                beam[0].verify_eval = ver_leader;
                let member = BeamMember {
                    layout: cand,
                    audit: rep,
                    fast_eval: fast_ev,
                    verify_eval: ver_cand,
                    fp,
                };
                if !hall_of_fame.iter().any(|h| h.fp == fp) {
                    hall_of_fame.push(member.clone());
                }
                beam.insert(0, member);
                beam.truncate(beam_k);
            } else if enters_beam {
                let member = BeamMember {
                    layout: cand,
                    audit: rep,
                    fast_eval: fast_ev,
                    verify_eval: ver_cand,
                    fp,
                };
                beam.push(member);
                if beam.len() > beam_k {
                    let mut worst_i = 1;
                    for i in 2..beam.len() {
                        if beam[i].verify_eval.composite_score
                            < beam[worst_i].verify_eval.composite_score
                        {
                            worst_i = i;
                        }
                    }
                    beam.remove(worst_i);
                }
            }
        }
    }

    // Zero-scout Hidden-Layer Blitz on the leading shell! Because visible layout is frozen,
    // `VisiblePlanCache` skips 100% of Stage-1 scouting (~5x-8x faster per candidate).
    if cfg.hidden_blitz > 0 && !beam.is_empty() {
        let mut blitz_cfg = verify_cfg.clone();
        blitz_cfg.eval_seeds = cfg.verify_seeds.clamp(2, 4);
        blitz_cfg.seed = cfg.seed.wrapping_add(333_333);
        let mut best_h = beam[0].clone();
        best_h.verify_eval =
            evaluate_th17_war_cwl(&best_h.layout, Arc::clone(&catalog), &blitz_cfg, &[])?;
        let blitz_margin = if cfg.ranked { 0.15 } else { 2.0 };
        println!(
            "  [Hidden-Layer Blitz] Exhaustive zero-scout CC sweep ({} presets) + {} Trap/Tesla co-optimizations (base={:.2})...",
            CcPreset::ALL.len(),
            cfg.hidden_blitz,
            best_h.verify_eval.composite_score
        );
        // Step 1: Exhaustively test every TH17 CC preset on the frozen visible shell (zero scout cost!)
        let policy = strict_th17_policy();
        for preset in CcPreset::ALL {
            let mut cand = best_h.layout.clone();
            cand.setup.cc_troops = preset
                .troops()
                .into_iter()
                .map(|(name, count)| CcEntry {
                    name,
                    source: None,
                    level: None,
                    count,
                    object_form: true,
                })
                .collect();
            if cand.setup.cc_troops == best_h.layout.setup.cc_troops {
                continue;
            }
            if admit(cand.clone(), rules, Arc::clone(&catalog), &policy).is_err() {
                continue;
            }
            let ev = evaluate_th17_war_cwl(&cand, Arc::clone(&catalog), &blitz_cfg, &[])?;
            candidates_evaluated += 1;
            if ev.composite_score > best_h.verify_eval.composite_score + blitz_margin {
                promotions += 1;
                let msg = format!(
                    "blitz-cc: {:.2} -> {:.2} ({:+.2}) [cc({})]",
                    best_h.verify_eval.composite_score,
                    ev.composite_score,
                    ev.composite_score - best_h.verify_eval.composite_score,
                    preset.name()
                );
                println!("  + {msg}");
                mutation_log.push(msg);
                let rep = audit_layout(&cand, &catalog);
                let fp = layout_fingerprint(&cand);
                best_h = BeamMember {
                    layout: cand,
                    audit: rep,
                    fast_eval: ev.clone(),
                    verify_eval: ev,
                    fp,
                };
                if !hall_of_fame.iter().any(|h| h.fp == fp) {
                    hall_of_fame.push(best_h.clone());
                }
            }
        }
        // Step 2: Heatmap-guided Trap & Hidden Tesla co-optimization (zero scout cost!)
        for bi in 0..cfg.hidden_blitz {
            let Some((cand, rep, tag)) = propose_hidden_only_neighbor(
                &best_h.layout,
                &best_h.verify_eval,
                rules,
                Arc::clone(&catalog),
                &mut rng,
            ) else {
                continue;
            };
            let ev = evaluate_th17_war_cwl(&cand, Arc::clone(&catalog), &blitz_cfg, &[])?;
            candidates_evaluated += 1;
            if ev.composite_score > best_h.verify_eval.composite_score + blitz_margin {
                promotions += 1;
                let msg = format!(
                    "blitz {:02}: {:.2} -> {:.2} ({:+.2}) [{}]",
                    bi + 1,
                    best_h.verify_eval.composite_score,
                    ev.composite_score,
                    ev.composite_score - best_h.verify_eval.composite_score,
                    tag
                );
                println!("  + {msg}");
                mutation_log.push(msg);
                let fp = layout_fingerprint(&cand);
                best_h = BeamMember {
                    layout: cand,
                    audit: rep,
                    fast_eval: ev.clone(),
                    verify_eval: ev,
                    fp,
                };
            }
        }
        if !hall_of_fame.iter().any(|h| h.fp == best_h.fp) {
            hall_of_fame.push(best_h.clone());
        }
        beam[0] = best_h;
    }

    // Final ZERO-REGRESSION CRN head-to-head playoff across Hall-of-Fame elites
    // (always including `initial` + top promoted leaders + final beam members!).
    for m in &beam {
        if !hall_of_fame.iter().any(|h| h.fp == m.fp) {
            hall_of_fame.push(m.clone());
        }
    }
    if hall_of_fame.len() > 8 {
        let init_m = hall_of_fame.remove(0);
        hall_of_fame.sort_by(|a, b| {
            b.verify_eval
                .composite_score
                .total_cmp(&a.verify_eval.composite_score)
        });
        hall_of_fame.truncate(7);
        hall_of_fame.insert(0, init_m);
    }

    println!(
        "  [v6.1 Playoff] Running held-out CRN tournament across {} Hall-of-Fame elites...",
        hall_of_fame.len()
    );
    let playoff_seeds = [
        cfg.seed.wrapping_add(555_555),
        cfg.seed.wrapping_add(888_888),
    ];
    let mut best_idx = 0usize;
    let mut best_final_score = f64::NEG_INFINITY;
    for (i, m) in hall_of_fame.iter().enumerate() {
        let mut sum_score = 0.0;
        let mut sum_th17 = 0.0;
        let mut sum_dip = 0.0;
        let mut sum_tr = 0.0;
        for &ps in &playoff_seeds {
            let mut pcfg = RedTeamConfig::war_confirm(ps, cfg.threads);
            pcfg.ranked = cfg.ranked;
            pcfg.measure_deception = false;
            if cfg.th19_dips {
                pcfg.max_dip_armies = 16;
            }
            if cfg.ranked {
                pcfg.tactical_k = 3;
                pcfg.surgical_variants = 0;
                pcfg.scout_samples = 2;
            }
            let ev = evaluate_th17_war_cwl(&m.layout, Arc::clone(&catalog), &pcfg, &[])?;
            sum_score += ev.composite_score;
            sum_th17 += ev.th17_mean_3star;
            sum_dip += ev.dip_mean_3star;
            sum_tr += ev.defender_trophies;
        }
        let avg_score = sum_score / playoff_seeds.len() as f64;
        println!(
            "    HoF[{}]{}: avg={:.2} | TH17={:.1}% | Dip={:.1}% | Tr={:.2}",
            i,
            if i == 0 { " (init)" } else { "       " },
            avg_score,
            sum_th17 / playoff_seeds.len() as f64 * 100.0,
            sum_dip / playoff_seeds.len() as f64 * 100.0,
            sum_tr / playoff_seeds.len() as f64,
        );
        if avg_score > best_final_score {
            best_final_score = avg_score;
            best_idx = i;
        }
    }
    let winner = hall_of_fame.swap_remove(best_idx);

    Ok(PolishResult {
        layout: winner.layout,
        audit: winner.audit,
        start_verify_score,
        best_verify_score: best_final_score,
        promotions,
        candidates_evaluated,
        mutation_log,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::genome::{ArchStyle, BaseGenome};
    use crate::redteam::{ArmyEvalRow, ArmyTier, GRID_LEN};
    use crate::{build_th17_base, Rng64};
    use clash_data::catalog::Catalog;
    use clash_data::json::Json;
    use clash_layout::rules::BaseRules;
    use std::path::Path;

    fn load_data() -> (BaseRules, Arc<Catalog>) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("data")
            .join("generated");
        let rules = BaseRules::load(&root.join("base_rules.json")).expect("rules");
        let cat = Arc::new(Catalog::load(&root.join("catalog.json")).expect("catalog"));
        (rules, cat)
    }

    fn synthetic_eval() -> WarCwlEval {
        let mut heat = vec![0.0_f32; GRID_LEN];
        for y in 12..32 {
            for x in 12..32 {
                heat[(y * VILLAGE + x) as usize] = 1.0;
            }
        }
        WarCwlEval {
            ranked: false,
            defender_trophies: 0.0,
            th17_worst_3star: 0.5,
            th17_worst_army: "totem-sky-wagon-dragons-17-1".to_owned(),
            th17_top3_3star: 0.3,
            th17_mean_3star: 0.2,
            th17_one_star_or_less: 0.1,
            th17_avg_stars: 2.1,
            th17_avg_destruction: 80.0,
            th17_th_surv: 0.1,
            th17_timefail_rate: 0.1,
            dip_mean_3star: 0.6,
            dip_worst_3star: 1.0,
            dip_one_star_or_less: 0.0,
            dip_avg_stars: 2.6,
            dip_avg_destruction: 90.0,
            dip_th_surv: 0.0,
            deception_stars_saved: 0.2,
            deception_3star_prevented: 0.2,
            composite_score: 180.0,
            eval_seeds: 3,
            per_army: vec![ArmyEvalRow {
                traces: Vec::new(),
                defender_trophies: 0.0,
                unused_spells: 0.0,
                undeployed_units: 0.0,
                housing: Json::Null,
                army_id: "totem-sky-wagon-dragons-18-1".to_owned(),
                archetype: "totem-sky-wagon-dragons".to_owned(),
                tier: ArmyTier::Th18Dip,
                three_star_rate: 1.0,
                one_star_or_less_rate: 0.0,
                avg_stars: 3.0,
                avg_destruction: 100.0,
                th_kill_rate: 1.0,
                timefail_rate: 0.0,
                avg_time: 75.0,
                clear_margin: 105.0,
                avg_units_left: 10.0,
                avg_trap_damage: 1000.0,
                defense: Default::default(),
                chosen_plan_angle: 0.5,
                rep_seed_idx: 0,
                chosen_plan: Json::Null,
            }],
            ground_heat: heat.clone(),
            air_heat: heat.clone(),
            totem_air_heat: heat.clone(),
            failure_heat: heat.clone(),
            tome_expiry_heat: heat.clone(),
            rc_charge_heat: heat.clone(),
            healer_heat: heat,
            wb_target_walls: vec![],
            building_survival: Default::default(),
            sector_vuln: vec![],
        }
    }

    #[test]
    fn route_edits_preserve_inventory_and_parent() {
        let (rules, cat) = crate::tests::load_data();
        let base = crate::generate_clean_th17_base(
            crate::genome::ArchStyle::Procedural,
            false,
            418,
            &rules,
            cat.clone(),
        )
        .unwrap();
        let layout = base.admitted.layout();
        let original = layout.clone();
        let edits = route_neighbors(layout, &synthetic_eval(), &rules, &cat, 456).unwrap();
        assert!(edits.iter().any(|(_, _, tag)| tag.starts_with("hidden")));
        for (child, audit, tag) in edits {
            assert!(audit.passed);
            assert_eq!(child.walls.len(), 325);
            assert_ne!(layout_fingerprint(layout), layout_fingerprint(&child));
            if tag.starts_with("hidden") {
                assert_eq!(
                    crate::visible_layout_fingerprint(layout),
                    crate::visible_layout_fingerprint(&child)
                );
            }
            if tag.starts_with("baffle") {
                assert_eq!(layout.buildings, child.buildings);
                assert_eq!(layout.traps, child.traps);
                assert_eq!(
                    child
                        .walls
                        .iter()
                        .zip(&layout.walls)
                        .filter(|(a, b)| a != b)
                        .count(),
                    1
                );
            }
        }
        assert_eq!(layout, &original);
    }

    #[test]
    fn key_sizes_match_real_th17_layout_keys() {
        assert_eq!(bldg_size("th"), 4);
        assert_eq!(bldg_size("camp"), 4);
        assert_eq!(bldg_size("workshop"), 4);
        assert_eq!(bldg_size("herohall"), 4);
        assert_eq!(bldg_size("bob"), 2);
        assert_eq!(bldg_size("helper"), 3);
        assert_eq!(trap_size("giga"), 2);
        assert_eq!(trap_size("giant"), 2);
        assert_eq!(trap_size("seeking"), 1);
        assert_eq!(trap_size("airbomb"), 1);
        assert_eq!(trap_size("skeleton"), 1);
    }

    #[test]
    fn all_critical_trap_and_building_surgical_ops_are_live_not_noops() {
        let (rules, cat) = load_data();
        let mut rng = Rng64::new(4242);
        let mut built = None;
        for _ in 0..32 {
            let g = BaseGenome::random(ArchStyle::AntiDipFortress, false, &mut rng);
            if let Ok(b) = build_th17_base(&g, &rules, Arc::clone(&cat), None) {
                if b.audit.passed {
                    built = Some(b);
                    break;
                }
            }
        }
        let base = built
            .expect("built valid TH17 base")
            .admitted
            .layout()
            .clone();
        let ev = synthetic_eval();

        let mut seen_double_sam = false;
        let mut seen_rab_pocket = false;
        let mut seen_gb_spr = false;
        let mut seen_skel = false;
        let mut seen_giga_torn = false;
        let mut seen_st_deep = false;
        let mut seen_tesla = false;
        let mut seen_swap = false;

        let mut op_rng = Rng64::new(9999);
        for _ in 0..800 {
            let mut cand = base.clone();
            if let Some(tag) = apply_one_surgical_op(&mut cand, &ev, false, true, true, &mut op_rng)
            {
                if tag.starts_with("double_sam(") || tag.starts_with("totem_web(") {
                    seen_double_sam = true;
                } else if tag.starts_with("rab_pocket(") {
                    seen_rab_pocket = true;
                } else if tag.starts_with("anti_golem_gb_spr(") {
                    seen_gb_spr = true;
                } else if tag.starts_with("skel(") {
                    seen_skel = true;
                } else if tag.starts_with("giga_torn(") {
                    seen_giga_torn = true;
                } else if tag.starts_with("st_deep_") {
                    seen_st_deep = true;
                } else if tag.starts_with("corner_tesla(") || tag.starts_with("tesla_ambush(") {
                    seen_tesla = true;
                } else if tag.starts_with("swap(") {
                    seen_swap = true;
                }
            }
        }

        assert!(
            seen_double_sam,
            "double_sam operator must fire (uses 'seeking')"
        );
        assert!(
            seen_rab_pocket,
            "rab_pocket operator must fire (uses 'airbomb')"
        );
        assert!(
            seen_gb_spr,
            "anti_golem_gb_spr operator must fire (uses 'giant')"
        );
        assert!(seen_skel, "skel operator must fire (uses 'skeleton')");
        assert!(seen_giga_torn, "giga_torn operator must fire");
        assert!(seen_st_deep, "st_deep operator must fire");
        assert!(seen_tesla, "tesla surgery operator must fire");
        assert!(seen_swap, "building swap operator must fire");

        // Also confirm `propose_surgical_neighbor` reliably emits admitted, audit-passing neighbors!
        let mut valid_neighbors = 0usize;
        for _ in 0..10 {
            if propose_surgical_neighbor(&base, &ev, &rules, Arc::clone(&cat), false, &mut op_rng)
                .is_some()
            {
                valid_neighbors += 1;
            }
        }
        assert!(
            valid_neighbors >= 8,
            "expected >= 8/10 valid surgical neighbors, got {valid_neighbors}"
        );
    }
}
