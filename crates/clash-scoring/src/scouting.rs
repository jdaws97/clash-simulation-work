//! Visible-state side commitment (R5) with geometry-conditioned hidden belief
//! priors and explicit Legends 30s / War Deep scouting modes.
//!
//! Hidden priors strictly project ONLY visible base state: actual traps, Hidden
//! Teslas (count, positions, levels), Clan Castle contents/levels, notes, and
//! arbitrary metadata are never consulted.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use crate::armies::{list, put, string};
use crate::catalog::Catalog;
use crate::json::Json;
use crate::pyrandom::PyRandom;
use crate::runner::{Job, PreparedInputs, Runner};
use crate::scoring::{self, Outcome, Scenario, Scorer, Selection};
use crate::stats::Level;

pub const HIDDEN_SAMPLES: usize = 3;
pub const WAR_HIDDEN_SAMPLES: usize = 5;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScoutPolicy {
    #[default]
    Visible,
    Random,
    Oracle,
}

impl ScoutPolicy {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "visible" => Ok(Self::Visible),
            "random" => Ok(Self::Random),
            "oracle" => Ok(Self::Oracle),
            _ => Err("scout_policy must be visible, random, or oracle".to_owned()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Random => "random",
            Self::Oracle => "oracle (completed-battle upper bound)",
        }
    }
}

/// Scouting depth for visible-state planning.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScoutMode {
    /// Realistic 30-second Legends scout: evaluates all candidate sides in
    /// each group over `HIDDEN_SAMPLES` visible-only hidden-state priors and
    /// commits to the best visible side.
    #[default]
    Legends30s,
    /// Deep Clan War scout: evaluates all candidate sides in each group over
    /// `WAR_HIDDEN_SAMPLES` visible-only hidden-state priors and commits to
    /// the best visible side.
    WarDeep,
    /// Legacy random subset-of-`k` compass pairs (`C(n, k)`), kept for
    /// backwards-compatible callers and explicit ablations.
    SubsetPairs(usize),
}

impl ScoutMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "legends" | "legends-30s" | "legends30s" | "full" => Ok(Self::Legends30s),
            "war" | "war-deep" | "wardeep" => Ok(Self::WarDeep),
            "pairs" | "legacy" => Ok(Self::SubsetPairs(scoring::SCOUT)),
            _ => Err("scout_mode must be legends-30s, war-deep, or pairs".to_owned()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Legends30s => "legends-30s (full-base visible)",
            Self::WarDeep => "war-deep (full-base visible, deep ensemble)",
            Self::SubsetPairs(_) => "subset-pairs (legacy)",
        }
    }

    pub fn hidden_samples(self) -> usize {
        match self {
            Self::Legends30s | Self::SubsetPairs(_) => HIDDEN_SAMPLES,
            Self::WarDeep => WAR_HIDDEN_SAMPLES,
        }
    }

    pub fn selection_width(self) -> Option<usize> {
        match self {
            Self::Legends30s | Self::WarDeep => Some(usize::MAX),
            Self::SubsetPairs(k) => Some(k),
        }
    }
}

pub struct ScoutRun {
    pub scenarios: Vec<Scenario>,
    pub outcomes: Vec<Outcome>,
    pub source_indices: Vec<usize>,
    pub planning_battles: usize,
    pub evaluation_battles: usize,
}

fn groups(scenarios: &[Scenario]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (index, scenario) in scenarios.iter().enumerate() {
        let group = groups.iter_mut().find(|group| {
            let first = &scenarios[group[0]];
            first.army == scenario.army
                && first.town_hall == scenario.town_hall
                && first.modifier == scenario.modifier
                && first.group == scenario.group
                && first.full_scout == scenario.full_scout
        });
        if let Some(group) = group {
            group.push(index);
        } else {
            groups.push(vec![index]);
        }
    }
    groups
}

/// Stable FNV mixing, with disjoint 48-bit seed namespaces. Seeds stay exactly
/// representable in JSON. Neither hidden content nor candidate order is hashed.
fn seed(scenario: &Scenario, domain: u64, sample: usize) -> i64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let identity = format!(
        "{}|{}|{:?}|{}|{}",
        scenario.army, scenario.town_hall, scenario.modifier, scenario.group, sample
    );
    for byte in identity.bytes() {
        hash = (hash ^ byte as u64).wrapping_mul(0x100000001b3);
    }
    ((domain << 48) | (hash & ((1 << 48) - 1))) as i64
}

/// Random draws used by one scouting group, exposed for manifest isolation
/// checks. Side candidates deliberately share these common random numbers.
pub fn sample_seeds(scenario: &Scenario) -> Vec<i64> {
    sample_seeds_for_count(scenario, HIDDEN_SAMPLES)
}

/// Random draws used by one scouting group with a configurable ensemble size.
pub fn sample_seeds_for_count(scenario: &Scenario, samples: usize) -> Vec<i64> {
    let mut seeds = Vec::new();
    for sample in 0..samples {
        seeds.push(seed(scenario, 1, sample));
        seeds.push(seed(scenario, 2, sample));
    }
    seeds.push(seed(scenario, 3, 0));
    seeds.push(seed(scenario, 4, 0));
    seeds
}

fn square(x: i64, y: i64, size: usize) -> impl Iterator<Item = (i64, i64)> {
    (0..size as i64).flat_map(move |dx| (0..size as i64).map(move |dy| (x + dx, y + dy)))
}

#[derive(Clone, Debug)]
struct VisibleBuilding {
    key: String,
    cx: f64,
    cy: f64,
    is_core: bool,
    is_ad: bool,
}

fn is_core_key(key: &str) -> bool {
    matches!(
        key,
        "th" | "cc"
            | "eagle"
            | "mono"
            | "scatter"
            | "inferno"
            | "xbow"
            | "firespitter"
            | "revenge"
            | "swt"
            | "mgt"
            | "st"
            | "crafting"
    )
}

fn is_defense_key(key: &str) -> bool {
    is_core_key(key)
        || matches!(
            key,
            "ad" | "sweeper" | "mat" | "ric" | "bt" | "wt" | "at" | "cannon" | "mortar" | "bh"
        )
}

/// Visible-only spatial analysis used to condition hidden trap and Tesla
/// beliefs on base architecture without ever reading real hidden entities.
#[derive(Clone, Debug)]
pub struct VisibleGeometry {
    pub village: usize,
    pub wall_interior: Vec<bool>,
    pub base_interior: Vec<bool>,
    pub dist_to_wall: Vec<f64>,
    pub dist_to_building: Vec<f64>,
    pub inter_defense_gap: Vec<f64>,
    pub defense_ring: Vec<f64>,
    pub blimp_corridor: Vec<f64>,
    pub th_center: (f64, f64),
    pub core_center: (f64, f64),
    defenses: Vec<VisibleBuilding>,
}

impl VisibleGeometry {
    fn idx(&self, x: usize, y: usize) -> usize {
        x * self.village + y
    }

    pub fn is_interior_tile(&self, x: i64, y: i64) -> bool {
        if x < 0 || y < 0 {
            return false;
        }
        let (ux, uy) = (x as usize, y as usize);
        if ux >= self.village || uy >= self.village {
            return false;
        }
        self.base_interior[self.idx(ux, uy)]
    }

    pub fn interior_coverage(&self, x: i64, y: i64, size: usize) -> usize {
        square(x, y, size)
            .filter(|&(tx, ty)| self.is_interior_tile(tx, ty))
            .count()
    }

    pub fn wall_enclosed_coverage(&self, x: i64, y: i64, size: usize) -> usize {
        square(x, y, size)
            .filter(|&(tx, ty)| {
                tx >= 0
                    && ty >= 0
                    && (tx as usize) < self.village
                    && (ty as usize) < self.village
                    && self.wall_interior[self.idx(tx as usize, ty as usize)]
            })
            .count()
    }
}

fn multi_source_manhattan(village: usize, sources: &[(usize, usize)]) -> Vec<f64> {
    let mut dist = vec![u32::MAX; village * village];
    let mut queue = VecDeque::new();
    for &(x, y) in sources {
        if x < village && y < village {
            let idx = x * village + y;
            if dist[idx] == u32::MAX {
                dist[idx] = 0;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let next = dist[x * village + y] + 1;
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx < village && ny < village {
                let idx = nx * village + ny;
                if dist[idx] == u32::MAX {
                    dist[idx] = next;
                    queue.push_back((nx, ny));
                }
            }
        }
    }
    dist.into_iter()
        .map(|d| {
            if d == u32::MAX {
                (village * 2) as f64
            } else {
                d as f64
            }
        })
        .collect()
}

/// Analyze visible-only walls and buildings (excluding Hidden Teslas) to
/// classify interior gaps, inter-defense corridors, perimeter rings, and
/// Blimp/Town Hall approach corridors.
pub fn analyze_visible_geometry(
    layout: &Json,
    catalog: &Catalog,
) -> Result<VisibleGeometry, String> {
    let village = ((catalog.world as f64 - 2.0 * catalog.margin) as i64).max(1) as usize;
    let total = village * village;
    let mut wall_grid = vec![false; total];
    let mut wall_tiles = Vec::new();
    for wall in list(layout, "walls") {
        let x = wall.arr()[0].i64();
        let y = wall.arr()[1].i64();
        if x >= 0 && y >= 0 && (x as usize) < village && (y as usize) < village {
            let (ux, uy) = (x as usize, y as usize);
            wall_grid[ux * village + uy] = true;
            wall_tiles.push((ux, uy));
        }
    }

    let mut outside = vec![false; total];
    let mut queue = VecDeque::new();
    for x in 0..village {
        for y in [0, village - 1] {
            let idx = x * village + y;
            if !wall_grid[idx] && !outside[idx] {
                outside[idx] = true;
                queue.push_back((x, y));
            }
        }
    }
    for y in 0..village {
        for x in [0, village - 1] {
            let idx = x * village + y;
            if !wall_grid[idx] && !outside[idx] {
                outside[idx] = true;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx < village && ny < village {
                let idx = nx * village + ny;
                if !wall_grid[idx] && !outside[idx] {
                    outside[idx] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
    }
    let wall_interior: Vec<bool> = outside.iter().map(|&is_out| !is_out).collect();

    let mut defenses = Vec::new();
    let mut building_tiles = Vec::new();
    let mut def_min_x = village;
    let mut def_max_x = 0usize;
    let mut def_min_y = village;
    let mut def_max_y = 0usize;
    let mut th_center = None;
    let mut core_sum = (0.0_f64, 0.0_f64);
    let mut core_count = 0usize;
    let mut all_sum = (0.0_f64, 0.0_f64);
    let mut all_count = 0usize;

    for building in list(layout, "buildings") {
        let key = building.at("key").str();
        if key == "tesla" {
            continue;
        }
        let kind = catalog
            .building_types
            .iter()
            .find(|(name, _)| name == key)
            .ok_or_else(|| format!("unknown visible building {key}"))?;
        let x = building.at("x").i64();
        let y = building.at("y").i64();
        let size = kind.1.size;
        let cx = x as f64 + size as f64 * 0.5;
        let cy = y as f64 + size as f64 * 0.5;
        all_sum.0 += cx;
        all_sum.1 += cy;
        all_count += 1;
        for (tx, ty) in square(x, y, size) {
            if tx >= 0 && ty >= 0 && (tx as usize) < village && (ty as usize) < village {
                let (ux, uy) = (tx as usize, ty as usize);
                building_tiles.push((ux, uy));
                if is_defense_key(key) {
                    def_min_x = def_min_x.min(ux);
                    def_max_x = def_max_x.max(ux);
                    def_min_y = def_min_y.min(uy);
                    def_max_y = def_max_y.max(uy);
                }
            }
        }
        let is_th = key == "th";
        let is_core = is_core_key(key);
        let is_defense = is_defense_key(key);
        if is_th {
            th_center = Some((cx, cy));
        }
        if is_core {
            core_sum.0 += cx;
            core_sum.1 += cy;
            core_count += 1;
        }
        if is_defense {
            defenses.push(VisibleBuilding {
                key: key.to_owned(),
                cx,
                cy,
                is_core,
                is_ad: key == "ad",
            });
        }
    }

    let fallback_center = if all_count > 0 {
        (all_sum.0 / all_count as f64, all_sum.1 / all_count as f64)
    } else {
        (village as f64 * 0.5, village as f64 * 0.5)
    };
    let core_center = if core_count > 0 {
        (
            core_sum.0 / core_count as f64,
            core_sum.1 / core_count as f64,
        )
    } else {
        fallback_center
    };
    let th_center = th_center.unwrap_or(core_center);

    let dist_to_wall = multi_source_manhattan(village, &wall_tiles);
    let dist_to_building = multi_source_manhattan(village, &building_tiles);

    // Base interior combines wall-enclosed compartments AND the defended core
    // envelope (handles open-wall / teaser / anti-wall-breaker base designs
    // where interior compartments intentionally leave 1-tile wall openings).
    let mut base_interior = vec![false; total];
    let has_def_box = def_min_x <= def_max_x && def_min_y <= def_max_y;
    for x in 0..village {
        for y in 0..village {
            let idx = x * village + y;
            if wall_interior[idx] {
                base_interior[idx] = true;
                continue;
            }
            if has_def_box && x >= def_min_x && x <= def_max_x && y >= def_min_y && y <= def_max_y {
                let tx = x as f64 + 0.5;
                let ty = y as f64 + 0.5;
                let near_defs = defenses
                    .iter()
                    .filter(|d| (d.cx - tx).hypot(d.cy - ty) <= 6.5)
                    .count();
                if near_defs >= 2 || (near_defs >= 1 && dist_to_wall[idx] <= 3.0) {
                    base_interior[idx] = true;
                }
            }
        }
    }

    // Inter-defense corridors (1-tile gaps & channels between neighboring
    // defenses where ground troops and hogs/riders/yetis path).
    let mut inter_defense_gap = vec![0.0_f64; total];
    let mut defense_ring = vec![0.0_f64; total];
    for (i, a) in defenses.iter().enumerate() {
        for b in defenses.iter().skip(i + 1) {
            let dab = (a.cx - b.cx).hypot(a.cy - b.cy);
            if !(2.5..=8.5).contains(&dab) {
                continue;
            }
            let min_x = a.cx.min(b.cx).floor().max(0.0) as usize;
            let max_x = a.cx.max(b.cx).ceil().min((village - 1) as f64) as usize;
            let min_y = a.cy.min(b.cy).floor().max(0.0) as usize;
            let max_y = a.cy.max(b.cy).ceil().min((village - 1) as f64) as usize;
            for x in min_x..=max_x {
                for y in min_y..=max_y {
                    let tx = x as f64 + 0.5;
                    let ty = y as f64 + 0.5;
                    let da = (tx - a.cx).hypot(ty - a.cy);
                    let db = (tx - b.cx).hypot(ty - b.cy);
                    let detour = (da + db) - dab;
                    if detour <= 0.85 && da >= 1.2 && db >= 1.2 {
                        let bonus = if a.is_core || b.is_core { 1.6 } else { 1.0 };
                        inter_defense_gap[x * village + y] += bonus * (1.0 - detour / 1.0).max(0.1);
                    }
                }
            }
        }
        // 5-6 tile defense range ring (captures spring traps placed at
        // Thrower/Queen/Hero/support pathing rings around core defenses).
        let min_x = (a.cx - 6.5).floor().max(0.0) as usize;
        let max_x = (a.cx + 6.5).ceil().min((village - 1) as f64) as usize;
        let min_y = (a.cy - 6.5).floor().max(0.0) as usize;
        let max_y = (a.cy + 6.5).ceil().min((village - 1) as f64) as usize;
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                let d = (x as f64 + 0.5 - a.cx).hypot(y as f64 + 0.5 - a.cy);
                if (4.5..=6.5).contains(&d) {
                    let ring = 1.0 - ((d - 5.5).abs() / 1.2).min(1.0);
                    defense_ring[x * village + y] += if a.is_core { 1.4 * ring } else { ring };
                }
            }
        }
    }

    // Blimp / Town Hall approach corridor: vectors from nearest village edges
    // toward the Town Hall (guards Tornado Trap and Blimp-sniping SAMs).
    let mut blimp_corridor = vec![0.0_f64; total];
    let edges = [
        (0.0, th_center.1),
        (village as f64, th_center.1),
        (th_center.0, 0.0),
        (th_center.0, village as f64),
    ];
    let nearest_edge = edges
        .into_iter()
        .min_by(|a, b| {
            let da = (a.0 - th_center.0).hypot(a.1 - th_center.1);
            let db = (b.0 - th_center.0).hypot(b.1 - th_center.1);
            da.total_cmp(&db)
        })
        .unwrap_or((0.0, th_center.1));
    let vx = nearest_edge.0 - th_center.0;
    let vy = nearest_edge.1 - th_center.1;
    let vlen = vx.hypot(vy).max(1.0);
    let (ux, uy) = (vx / vlen, vy / vlen);
    for x in 0..village {
        for y in 0..village {
            let dx = x as f64 + 0.5 - th_center.0;
            let dy = y as f64 + 0.5 - th_center.1;
            let dist = dx.hypot(dy);
            if !(2.0..=9.5).contains(&dist) {
                continue;
            }
            let along = dx * ux + dy * uy;
            let perp = (dx * uy - dy * ux).abs();
            let cone = if along > 0.0 && perp <= 3.5 {
                2.5 * (1.0 - perp / 4.0)
            } else {
                0.5
            };
            let radial = 1.0 - ((dist - 4.2).abs() / 5.5).min(0.95);
            blimp_corridor[x * village + y] = (cone * radial).max(0.0);
        }
    }

    Ok(VisibleGeometry {
        village,
        wall_interior,
        base_interior,
        dist_to_wall,
        dist_to_building,
        inter_defense_gap,
        defense_ring,
        blimp_corridor,
        th_center,
        core_center,
        defenses,
    })
}

fn free_positions(occupied: &BTreeSet<(i64, i64)>, size: usize, village: i64) -> Vec<(i64, i64)> {
    let mut free = Vec::new();
    for x in 0..=village - size as i64 {
        for y in 0..=village - size as i64 {
            if square(x, y, size).all(|tile| !occupied.contains(&tile)) {
                free.push((x, y));
            }
        }
    }
    free
}

fn sample_weighted(
    occupied: &mut BTreeSet<(i64, i64)>,
    size: usize,
    candidates: &[((i64, i64), f64)],
    rng: &mut PyRandom,
) -> Result<(i64, i64), String> {
    if candidates.is_empty() {
        return Err(format!(
            "visible layout has no legal {size}x{size} hidden placement"
        ));
    }
    let total: f64 = candidates
        .iter()
        .map(|(_, w)| if w.is_finite() && *w > 0.0 { *w } else { 0.0 })
        .sum();
    let chosen = if total > 0.0 {
        let mut target = rng.random() * total;
        let mut selected = candidates.last().unwrap().0;
        for &(pos, weight) in candidates {
            let w = if weight.is_finite() && weight > 0.0 {
                weight
            } else {
                0.0
            };
            if target < w {
                selected = pos;
                break;
            }
            target -= w;
        }
        selected
    } else {
        candidates[rng.below(candidates.len())].0
    };
    occupied.extend(square(chosen.0, chosen.1, size));
    Ok(chosen)
}

fn filter_interior_preferred(
    geom: &VisibleGeometry,
    free: &[(i64, i64)],
    size: usize,
) -> Vec<(i64, i64)> {
    let area = size * size;
    let full: Vec<_> = free
        .iter()
        .copied()
        .filter(|&(x, y)| geom.interior_coverage(x, y, size) == area)
        .collect();
    if !full.is_empty() {
        return full;
    }
    let partial: Vec<_> = free
        .iter()
        .copied()
        .filter(|&(x, y)| geom.interior_coverage(x, y, size) > 0)
        .collect();
    if !partial.is_empty() {
        return partial;
    }
    free.to_vec()
}

fn center_of(x: i64, y: i64, size: usize) -> (f64, f64) {
    (x as f64 + size as f64 * 0.5, y as f64 + size as f64 * 0.5)
}

fn score_tesla_interior(
    geom: &VisibleGeometry,
    x: i64,
    y: i64,
    placed_teslas: &[(f64, f64)],
) -> f64 {
    let (cx, cy) = center_of(x, y, 2);
    let wall_cov = geom.wall_enclosed_coverage(x, y, 2) as f64;
    let th_d = (cx - geom.th_center.0).hypot(cy - geom.th_center.1);
    let core_d = (cx - geom.core_center.0).hypot(cy - geom.core_center.1);
    let near_core = geom
        .defenses
        .iter()
        .filter(|d| d.is_core && (cx - d.cx).hypot(cy - d.cy) <= 6.5)
        .count() as f64;
    let farm_bonus = if placed_teslas
        .iter()
        .any(|&(tx, ty)| (cx - tx).hypot(cy - ty) <= 4.5)
    {
        2.4
    } else {
        1.0
    };
    let th_pocket = if (2.5..=7.5).contains(&th_d) {
        2.5
    } else {
        1.0 / (1.0 + 0.12 * core_d)
    };
    let base = 0.4 + 0.75 * wall_cov + 0.8 * near_core + th_pocket;
    (base * farm_bonus).powi(2)
}

fn score_tesla_funnel_breaker(geom: &VisibleGeometry, x: i64, y: i64) -> f64 {
    let (cx, cy) = center_of(x, y, 2);
    let idx = geom.idx(x as usize, y as usize);
    let bdist = geom.dist_to_building[idx];
    let interior = geom.interior_coverage(x, y, 2);
    // Funnel-breaker teslas sit just outside the perimeter (2..6 tiles from
    // outer structures, not deep inside and not empty far grass).
    let ring = if interior == 0 && (2.0..=6.0).contains(&bdist) {
        3.5 - 0.4 * (bdist - 3.5).abs()
    } else if interior == 0 && bdist <= 8.0 {
        0.6
    } else {
        0.15
    };
    let edge_d = (cx - geom.core_center.0).hypot(cy - geom.core_center.1);
    let flank = if (10.0..=20.0).contains(&edge_d) {
        1.5
    } else {
        0.8
    };
    (ring * flank).max(0.01).powi(2)
}

fn score_giga_or_giant(
    geom: &VisibleGeometry,
    x: i64,
    y: i64,
    placed_heavy: &[(f64, f64)],
    is_giga: bool,
) -> f64 {
    let (cx, cy) = center_of(x, y, 2);
    let wall_cov = geom.wall_enclosed_coverage(x, y, 2) as f64;
    let near_defs = geom
        .defenses
        .iter()
        .filter(|d| (cx - d.cx).hypot(cy - d.cy) <= 5.5)
        .count() as f64;
    let near_core = geom
        .defenses
        .iter()
        .filter(|d| d.is_core && (cx - d.cx).hypot(cy - d.cy) <= 6.0)
        .count() as f64;
    let gap_sum: f64 = square(x, y, 2)
        .map(|(tx, ty)| geom.inter_defense_gap[geom.idx(tx as usize, ty as usize)])
        .sum();
    let th_d = (cx - geom.th_center.0).hypot(cy - geom.th_center.1);
    let core_d = (cx - geom.core_center.0).hypot(cy - geom.core_center.1);
    let spacing = if placed_heavy
        .iter()
        .any(|&(bx, by)| (cx - bx).hypot(cy - by) < 3.5)
    {
        0.35
    } else {
        1.0
    };
    let choke = 0.5
        + 0.7 * wall_cov
        + 1.1 * near_defs
        + if is_giga { 2.2 } else { 1.3 } * near_core
        + 0.9 * gap_sum
        + if is_giga {
            3.0 / (1.0 + 0.25 * th_d.min(core_d))
        } else {
            1.2 / (1.0 + 0.15 * core_d)
        };
    (choke * spacing).max(0.01).powi(2)
}

fn score_tornado(geom: &VisibleGeometry, x: i64, y: i64) -> f64 {
    let (cx, cy) = center_of(x, y, 1);
    let idx = geom.idx(x as usize, y as usize);
    let th_d = (cx - geom.th_center.0).hypot(cy - geom.th_center.1);
    let th_guard = if (2.0..=6.5).contains(&th_d) {
        4.0 - 0.45 * (th_d - 3.8).abs()
    } else {
        0.3 / (1.0 + 0.2 * th_d)
    };
    let corridor = 1.0 + 2.5 * geom.blimp_corridor[idx];
    let interior = if geom.base_interior[idx] { 2.5 } else { 0.4 };
    (th_guard * corridor * interior).max(0.01).powi(3)
}

fn score_seeking_air_mine(geom: &VisibleGeometry, x: i64, y: i64, perimeter_role: bool) -> f64 {
    let (cx, cy) = center_of(x, y, 1);
    let idx = geom.idx(x as usize, y as usize);
    let min_ad = geom
        .defenses
        .iter()
        .filter(|d| d.is_ad)
        .map(|d| (cx - d.cx).hypot(cy - d.cy))
        .fold(f64::INFINITY, f64::min);
    if perimeter_role {
        // Outer Healer / Queen-Walk / Warden-Walk approach belt (1..4 tiles
        // outside perimeter walls/buildings).
        let bdist = geom.dist_to_building[idx];
        let wdist = geom.dist_to_wall[idx];
        let outside = !geom.base_interior[idx];
        let belt: f64 = if outside && ((1.0..=4.0).contains(&bdist) || (1.0..=3.5).contains(&wdist))
        {
            3.5
        } else if (1.0..=5.0).contains(&bdist) {
            1.0
        } else {
            0.05
        };
        let ad_bonus: f64 = if min_ad <= 5.5 { 1.6 } else { 1.0 };
        (belt * ad_bonus).powi(2)
    } else {
        // Air Defense & Blimp flight corridor guard.
        let ad_guard = if min_ad.is_finite() && (1.5..=4.8).contains(&min_ad) {
            4.2 - 0.6 * (min_ad - 2.8).abs()
        } else {
            0.35
        };
        let blimp = 2.0 * geom.blimp_corridor[idx];
        let interior = if geom.base_interior[idx] { 1.6 } else { 0.7 };
        ((ad_guard + blimp) * interior).max(0.01).powi(2)
    }
}

fn score_air_bomb(geom: &VisibleGeometry, x: i64, y: i64) -> f64 {
    let (cx, cy) = center_of(x, y, 1);
    let idx = geom.idx(x as usize, y as usize);
    let min_ad = geom
        .defenses
        .iter()
        .filter(|d| d.is_ad)
        .map(|d| (cx - d.cx).hypot(cy - d.cy))
        .fold(f64::INFINITY, f64::min);
    // Keep Air Bombs away from ADs so Lava Hounds do not soak them; favor
    // interior splash / core clusters where Balloons and Dragons clump.
    let ad_avoid = if min_ad < 3.8 { 0.15 } else { 1.6 };
    let near_splash_or_core = geom
        .defenses
        .iter()
        .filter(|d| {
            (d.is_core || matches!(d.key.as_str(), "wt" | "mat"))
                && (cx - d.cx).hypot(cy - d.cy) <= 5.5
        })
        .count() as f64;
    let interior = if geom.base_interior[idx] { 2.0 } else { 0.25 };
    ((0.4 + 1.1 * near_splash_or_core) * ad_avoid * interior)
        .max(0.01)
        .powi(2)
}

fn score_spring_trap(geom: &VisibleGeometry, x: i64, y: i64) -> f64 {
    let idx = geom.idx(x as usize, y as usize);
    let gap = geom.inter_defense_gap[idx];
    let ring = geom.defense_ring[idx];
    let interior = if geom.base_interior[idx] { 2.2 } else { 0.35 };
    let wall_choke = if geom.dist_to_wall[idx] <= 1.5 {
        1.4
    } else {
        1.0
    };
    ((0.2 + 2.6 * gap + 0.9 * ring) * interior * wall_choke)
        .max(0.01)
        .powi(2)
}

fn score_small_bomb(geom: &VisibleGeometry, x: i64, y: i64) -> f64 {
    let idx = geom.idx(x as usize, y as usize);
    let wdist = geom.dist_to_wall[idx];
    let bdist = geom.dist_to_building[idx];
    // Anti-Wall-Breaker placement: 1-2 tiles outside exterior walls.
    let outside = !geom.wall_interior[idx];
    let score = if outside && (1.0..=2.5).contains(&wdist) {
        4.0
    } else if outside && (1.0..=3.0).contains(&bdist) {
        1.6
    } else if geom.base_interior[idx] {
        0.5
    } else {
        0.05
    };
    score * score
}

fn score_skeleton_trap(geom: &VisibleGeometry, x: i64, y: i64) -> f64 {
    let (cx, cy) = center_of(x, y, 1);
    let idx = geom.idx(x as usize, y as usize);
    let near_core = geom
        .defenses
        .iter()
        .filter(|d| d.is_core && (cx - d.cx).hypot(cy - d.cy) <= 5.5)
        .count() as f64;
    let interior = if geom.base_interior[idx] { 2.4 } else { 0.2 };
    ((0.3 + 1.4 * near_core) * interior).max(0.01).powi(2)
}

// Realistic defensive CC pools matching data/source/setup-options.json
// (TH16 50-space packages A-F + Hound-HH; TH17/18 55-space packages TH17-A..J).
const TH16_CC_PACKAGES: &[&[&str]] = &[
    &["Inferno Dragon", "Furnace", "Ice Golem"],
    &[
        "Headhunter",
        "Headhunter",
        "Rocket Balloon",
        "Ice Golem",
        "Ice Golem",
    ],
    &["Ice Golem", "Furnace", "Rocket Balloon", "Rocket Balloon"],
    &[
        "Super Minion",
        "Super Minion",
        "Rocket Balloon",
        "Ice Golem",
    ],
    &["Ice Golem", "Ice Golem", "Furnace", "Archer", "Archer"],
    &[
        "Headhunter",
        "Headhunter",
        "Headhunter",
        "Archer",
        "Archer",
        "Ice Golem",
        "Ice Golem",
    ],
    &["Lava Hound", "Headhunter", "Headhunter", "Rocket Balloon"],
];

const TH17_18_CC_PACKAGES: &[&[&str]] = &[
    &["Ice Golem", "Ice Golem", "Furnace", "Headhunter", "Archer"],
    &[
        "Ice Golem",
        "Ice Golem",
        "Ice Golem",
        "Headhunter",
        "Archer",
        "Archer",
        "Archer",
        "Archer",
    ],
    &[
        "Inferno Dragon",
        "Furnace",
        "Ice Golem",
        "Archer",
        "Archer",
        "Archer",
        "Archer",
        "Archer",
    ],
    &[
        "Super Minion",
        "Super Minion",
        "Ice Golem",
        "Headhunter",
        "Rocket Balloon",
        "Archer",
        "Archer",
    ],
    &[
        "Furnace",
        "Furnace",
        "Ice Golem",
        "Archer",
        "Archer",
        "Archer",
        "Archer",
    ],
    &[
        "Ice Golem",
        "Ice Golem",
        "Super Minion",
        "Super Minion",
        "Archer",
    ],
    &[
        "Lava Hound",
        "Ice Golem",
        "Headhunter",
        "Archer",
        "Archer",
        "Archer",
        "Archer",
    ],
    &["Lava Hound", "Furnace", "Headhunter", "Archer"],
    &[
        "Super Minion",
        "Super Minion",
        "Inferno Dragon",
        "Ice Golem",
        "Archer",
    ],
    &["Ice Golem", "Ice Golem", "Witch", "Witch", "Archer"],
];

/// A strict visible-field projection with geometry-conditioned hidden belief
/// priors: original traps, Tesla count/positions/levels, CC contents/levels,
/// notes and arbitrary metadata are never consulted.
pub fn hidden_sample(layout: &Json, catalog: &Catalog, sample_seed: i64) -> Result<Json, String> {
    let town_hall = scoring::number(layout, "town_hall", 16.0) as i64;
    if !(16..=18).contains(&town_hall) {
        return Err("visible scout priors cover defender TH16..18".to_owned());
    }
    let village = (catalog.world as f64 - 2.0 * catalog.margin) as i64;
    let mut visible = Json::Obj(Vec::new());
    for key in ["town_hall", "walls", "wall_levels", "heroes", "guardian"] {
        if let Some(value) = layout.get(key) {
            put(&mut visible, key, value.clone());
        }
    }
    let mut buildings: Vec<_> = list(layout, "buildings")
        .iter()
        .filter(|building| building.get("key").and_then(Json::opt_str) != Some("tesla"))
        .cloned()
        .collect();
    if let Some(Json::Obj(levels)) = layout.get("levels") {
        let levels: Vec<_> = levels
            .iter()
            .filter(|(key, _)| {
                key == "guardian"
                    || key != "tesla" && catalog.building_types.iter().any(|(name, _)| name == key)
            })
            .cloned()
            .collect();
        if !levels.is_empty() {
            put(&mut visible, "levels", Json::Obj(levels));
        }
    }
    put(&mut visible, "buildings", Json::Arr(buildings.clone()));
    let geom = analyze_visible_geometry(&visible, catalog)?;

    let mut occupied = BTreeSet::new();
    for wall in list(&visible, "walls") {
        occupied.insert((wall.arr()[0].i64(), wall.arr()[1].i64()));
    }
    for building in &buildings {
        let key = building.at("key").str();
        let kind = catalog
            .building_types
            .iter()
            .find(|(name, _)| name == key)
            .ok_or_else(|| format!("unknown visible building {key}"))?;
        occupied.extend(square(
            building.at("x").i64(),
            building.at("y").i64(),
            kind.1.size,
        ));
    }

    let mut rng = PyRandom::new(sample_seed);

    // 1. Place Giga Bomb & Giant Bombs FIRST on interior 2x2 core/choke gaps
    //    so heavy 2x2 traps never spill onto outer grass when interior 2x2
    //    gaps exist, followed by Hidden Teslas (interior pockets + 1 funnel
    //    breaker), then 1x1 traps.
    let counts = if town_hall == 16 {
        [8, 9, 7, 7, 8, 4, 1, 0]
    } else if town_hall == 17 {
        [8, 9, 8, 7, 9, 4, 1, 1]
    } else {
        [8, 9, 8, 8, 9, 4, 1, 1]
    };
    let [n_bomb, n_spring, n_giant, n_airbomb, n_seeking, n_skeleton, n_tornado, n_giga] = counts;

    let mut traps = Vec::new();
    let mut placed_heavy: Vec<(f64, f64)> = Vec::new();

    for _ in 0..n_giga {
        let free = free_positions(&occupied, 2, village);
        let pool = filter_interior_preferred(&geom, &free, 2);
        let scored: Vec<_> = pool
            .into_iter()
            .map(|(x, y)| {
                (
                    (x, y),
                    score_giga_or_giant(&geom, x, y, &placed_heavy, true),
                )
            })
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 2, &scored, &mut rng)?;
        placed_heavy.push(center_of(x, y, 2));
        traps.push(scoring::object(vec![
            ("key", string("giga")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    for _ in 0..n_giant {
        let free = free_positions(&occupied, 2, village);
        let pool = filter_interior_preferred(&geom, &free, 2);
        let scored: Vec<_> = pool
            .into_iter()
            .map(|(x, y)| {
                (
                    (x, y),
                    score_giga_or_giant(&geom, x, y, &placed_heavy, false),
                )
            })
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 2, &scored, &mut rng)?;
        placed_heavy.push(center_of(x, y, 2));
        traps.push(scoring::object(vec![
            ("key", string("giant")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    let tesla = catalog
        .building_types
        .iter()
        .find(|(key, _)| key == "tesla")
        .ok_or("catalog has no Hidden Tesla")?;
    let mut placed_teslas: Vec<(f64, f64)> = Vec::new();
    let interior_teslas = tesla.1.count.saturating_sub(1);
    for idx in 0..tesla.1.count {
        let free = free_positions(&occupied, tesla.1.size, village);
        let scored: Vec<_> = if idx < interior_teslas {
            let pool = filter_interior_preferred(&geom, &free, tesla.1.size);
            pool.into_iter()
                .map(|(x, y)| ((x, y), score_tesla_interior(&geom, x, y, &placed_teslas)))
                .collect()
        } else {
            free.into_iter()
                .map(|(x, y)| ((x, y), score_tesla_funnel_breaker(&geom, x, y)))
                .collect()
        };
        let (x, y) = sample_weighted(&mut occupied, tesla.1.size, &scored, &mut rng)?;
        placed_teslas.push(center_of(x, y, tesla.1.size));
        buildings.push(scoring::object(vec![
            ("key", string("tesla")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    for _ in 0..n_tornado {
        let free = free_positions(&occupied, 1, village);
        let pool = filter_interior_preferred(&geom, &free, 1);
        let scored: Vec<_> = pool
            .into_iter()
            .map(|(x, y)| ((x, y), score_tornado(&geom, x, y)))
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 1, &scored, &mut rng)?;
        traps.push(scoring::object(vec![
            ("key", string("tornado")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    let core_sams = (n_seeking * 3) / 5;
    for idx in 0..n_seeking {
        let free = free_positions(&occupied, 1, village);
        let perimeter_role = idx >= core_sams;
        let scored: Vec<_> = free
            .into_iter()
            .map(|(x, y)| ((x, y), score_seeking_air_mine(&geom, x, y, perimeter_role)))
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 1, &scored, &mut rng)?;
        traps.push(scoring::object(vec![
            ("key", string("seeking")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    for _ in 0..n_airbomb {
        let free = free_positions(&occupied, 1, village);
        let pool = filter_interior_preferred(&geom, &free, 1);
        let scored: Vec<_> = pool
            .into_iter()
            .map(|(x, y)| ((x, y), score_air_bomb(&geom, x, y)))
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 1, &scored, &mut rng)?;
        traps.push(scoring::object(vec![
            ("key", string("airbomb")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    for _ in 0..n_spring {
        let free = free_positions(&occupied, 1, village);
        let pool = filter_interior_preferred(&geom, &free, 1);
        let scored: Vec<_> = pool
            .into_iter()
            .map(|(x, y)| ((x, y), score_spring_trap(&geom, x, y)))
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 1, &scored, &mut rng)?;
        traps.push(scoring::object(vec![
            ("key", string("spring")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    for _ in 0..n_bomb {
        let free = free_positions(&occupied, 1, village);
        let scored: Vec<_> = free
            .into_iter()
            .map(|(x, y)| ((x, y), score_small_bomb(&geom, x, y)))
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 1, &scored, &mut rng)?;
        traps.push(scoring::object(vec![
            ("key", string("bomb")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ]));
    }

    let air_skeletons = if rng.below(3) == 0 { 1 } else { 2 };
    for idx in 0..n_skeleton {
        let free = free_positions(&occupied, 1, village);
        let pool = filter_interior_preferred(&geom, &free, 1);
        let scored: Vec<_> = pool
            .into_iter()
            .map(|(x, y)| ((x, y), score_skeleton_trap(&geom, x, y)))
            .collect();
        let (x, y) = sample_weighted(&mut occupied, 1, &scored, &mut rng)?;
        let mode = if idx < air_skeletons { "air" } else { "ground" };
        traps.push(scoring::object(vec![
            ("key", string("skeleton")),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
            ("mode", string(mode)),
        ]));
    }

    // Visible CC building level bounds housing; sample from realistic TH16
    // (50-space) or TH17/18 (55-space) defensive packages matching
    // data/source/setup-options.json.
    let castle = buildings
        .iter()
        .find(|building| building.at("key").str() == "cc");
    let mut cargo = Vec::new();
    if let Some(castle) = castle {
        let level = castle
            .get("level")
            .or_else(|| visible.get("levels").and_then(|levels| levels.get("cc")))
            .map(Json::i64)
            .or_else(|| catalog.stats.max_level("Clan Castle", town_hall))
            .ok_or("missing visible Clan Castle level")?;
        let mut housing = catalog
            .stats
            .get("Clan Castle", &Level::Int(level), &["Troop Capacity"], None)
            .ok_or("missing Clan Castle capacity")? as i64;
        let pool = if town_hall >= 17 && housing >= 55 {
            TH17_18_CC_PACKAGES
        } else {
            TH16_CC_PACKAGES
        };
        let names = pool[rng.below(pool.len())];
        for name in names
            .iter()
            .copied()
            .chain(std::iter::repeat_n("Archer", 55))
        {
            let space = scoring::number(
                catalog.stats.attrs(name),
                "housing_ck",
                scoring::number(catalog.stats.attrs(name), "housing", 1.0),
            ) as i64;
            if housing >= space && space > 0 {
                cargo.push(string(name));
                housing -= space;
            }
        }
    }
    put(&mut visible, "buildings", Json::Arr(buildings));
    put(&mut visible, "traps", Json::Arr(traps));
    put(&mut visible, "cc_troops", Json::Arr(cargo));
    Ok(visible)
}

impl Scorer {
    /// Selection uses hidden-state predictions only. Real-state battles start
    /// after all selections have been committed; repeat winners share one run.
    ///
    /// When `scout` is `None` under `ScoutPolicy::Visible`, defaults to
    /// full-base visible scouting (`ScoutMode::Legends30s`) across all
    /// candidate sides in each group instead of legacy 2-side pairs. Explicit
    /// `Some(k)` honors the caller's exact subset width `k`.
    pub fn scout(
        &self,
        catalog: Arc<Catalog>,
        layout_index: usize,
        threads: usize,
        policy: ScoutPolicy,
        scout: Option<usize>,
    ) -> Result<ScoutRun, String> {
        let mode = match scout {
            Some(k) => ScoutMode::SubsetPairs(k),
            None => ScoutMode::Legends30s,
        };
        self.scout_with_mode(catalog, layout_index, threads, policy, mode)
    }

    /// Run scouting with an explicit `ScoutMode` (`Legends30s`, `WarDeep`, or
    /// `SubsetPairs(k)`). Zero oracle leakage under `ScoutPolicy::Visible`.
    pub fn scout_with_mode(
        &self,
        catalog: Arc<Catalog>,
        layout_index: usize,
        threads: usize,
        policy: ScoutPolicy,
        mode: ScoutMode,
    ) -> Result<ScoutRun, String> {
        let inputs = self.runner.inputs();
        let layout = inputs
            .layouts
            .get(layout_index)
            .ok_or("layout index out of range")?;
        let town_hall = scoring::number(layout, "town_hall", 16.0) as i64;
        let groups = groups(&self.scenarios);
        let mut group_of = vec![0; self.scenarios.len()];
        for (index, group) in groups.iter().enumerate() {
            for member in group {
                group_of[*member] = index;
            }
        }
        let samples = mode.hidden_samples();
        let width = mode.selection_width();
        let mut planning_battles = 0;
        let selections = match policy {
            ScoutPolicy::Visible => {
                let mut hidden = Vec::new();
                for group in &groups {
                    for sample in 0..samples {
                        hidden.push(hidden_sample(
                            layout,
                            &catalog,
                            seed(&self.scenarios[group[0]], 1, sample),
                        )?);
                    }
                }
                let mut jobs = Vec::new();
                for (index, scenario) in self.scenarios.iter().enumerate() {
                    for sample in 0..samples {
                        jobs.push(Job::new(
                            group_of[index] * samples + sample,
                            self.plan_indices[index],
                            seed(scenario, 2, sample),
                            town_hall,
                            scenario.modifier.clone(),
                        ));
                    }
                }
                let runner = Runner::new(
                    Arc::clone(&catalog),
                    PreparedInputs::new(hidden, inputs.plans.clone()),
                );
                let rows = runner
                    .run(&jobs, threads)
                    .map_err(|error| format!("scout ensemble: {error:?}"))?;
                planning_battles = rows.len();
                let is_war = matches!(mode, ScoutMode::WarDeep);
                let utility: Vec<_> = rows
                    .chunks(samples)
                    .map(|rows| {
                        let avg_dest = scoring::sum(rows.iter().map(|row| row.destruction as f64))
                            / samples as f64;
                        let primary = if is_war {
                            let p3 = rows.iter().filter(|r| r.stars >= 3).count() as f64
                                / samples as f64;
                            let avg_stars =
                                scoring::sum(rows.iter().map(|r| r.stars as f64)) / samples as f64;
                            p3 * 100.0 + avg_stars * 10.0
                        } else {
                            scoring::sum(rows.iter().map(|row| {
                                scoring::attacker_trophies(row.stars as i64, row.destruction as f64)
                                    as f64
                            })) / samples as f64
                        };
                        (primary, avg_dest)
                    })
                    .collect();
                scoring::scouted_by(&self.scenarios, &utility, width)
            }
            ScoutPolicy::Random => groups
                .iter()
                .map(|group| {
                    let mut rng = PyRandom::new(seed(&self.scenarios[group[0]], 4, 0));
                    Selection {
                        scenario: group[rng.below(group.len())],
                        weight: scoring::sum(
                            group.iter().map(|index| self.scenarios[*index].weight),
                        ),
                    }
                })
                .collect(),
            ScoutPolicy::Oracle => Vec::new(),
        };
        let mut weights = vec![0.0; self.scenarios.len()];
        for selection in selections {
            weights[selection.scenario] += selection.weight;
        }
        let indices: Vec<_> = (0..self.scenarios.len())
            .filter(|index| policy == ScoutPolicy::Oracle || weights[*index] != 0.0)
            .collect();
        let jobs: Vec<_> = indices
            .iter()
            .map(|index| {
                let scenario = &self.scenarios[*index];
                Job::new(
                    layout_index,
                    self.plan_indices[*index],
                    seed(scenario, 3, 0),
                    town_hall,
                    scenario.modifier.clone(),
                )
            })
            .collect();
        let rows: Vec<_> = self
            .runner
            .run(&jobs, threads)
            .map_err(|error| format!("scout evaluation: {error:?}"))?
            .into_iter()
            .map(Outcome::from)
            .collect();
        let evaluation_battles = rows.len();
        if policy == ScoutPolicy::Oracle {
            for selection in scoring::scouted(&self.scenarios, &rows, width) {
                weights[selection.scenario] += selection.weight;
            }
        }
        let mut result = ScoutRun {
            scenarios: Vec::new(),
            outcomes: Vec::new(),
            source_indices: Vec::new(),
            planning_battles,
            evaluation_battles,
        };
        for (index, row) in indices.into_iter().zip(rows) {
            if weights[index] == 0.0 {
                continue;
            }
            let mut scenario = self.scenarios[index].clone();
            scenario.seed = seed(&scenario, 3, 0);
            scenario.weight = weights[index];
            result.scenarios.push(scenario);
            result.outcomes.push(row);
            result.source_indices.push(index);
        }
        Ok(result)
    }
}
