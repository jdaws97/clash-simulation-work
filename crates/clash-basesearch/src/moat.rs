//! Island-and-moat layouts for a 1-star defense: high destruction with the Town
//! Hall still standing. Most troops take the nearest target, so a Town Hall
//! across a wide empty moat is not chosen while any ring building is closer:
//! armies work around the ring (destruction climbs, the timer runs) rather than
//! crossing. Single walls spaced through the moat keep it undroppable, traps
//! wait for whatever does cross, and a small island beside the Town Hall (its
//! Invisibility Spell Towers and long-range killers) fires across the moat.
use crate::layout::AdmittedLayout;

use super::design::defense;
use super::pattern::ring_distance;
use super::repair::{finish, RepairLimits};
use super::spatial::{size, Board};
use super::{Context, Proposal, ProposalRng, Rejection};

#[derive(Clone, Debug)]
pub struct MoatParams {
    /// Moat half-width from the Town Hall's centre (Chebyshev tiles), inclusive range.
    pub radius: (i32, i32),
    /// Town Hall centre offset from the map centre, per axis, up to this many tiles.
    pub th_offset: i32,
    /// Building types sharing the island with the Town Hall, each with a count.
    pub island: Vec<(String, usize)>,
    /// Tiles between ring buildings (at 2, E-Drag lightning cannot chain).
    pub gap: i32,
    /// Wall line along the moat's outer edge.
    pub fence: bool,
    /// Wall line around the outside of the ring.
    pub perimeter: bool,
    /// Rings of walls around the island.
    pub keep_rings: usize,
    /// Spacing of the single walls in the moat.
    pub pillar_step: i32,
    /// Weight of keeping a ring building at its type's depth.
    pub layering: f64,
    /// Every defense in one dense core around the Town Hall; only non-defenses
    /// in the ring. `radius` is then the moat's width beyond the core.
    pub fortress: bool,
    /// Tiles between core buildings in a fortress.
    pub core_gap: i32,
    /// Wall lines through a fortress core, every this many tiles (0: none).
    pub core_cells: i32,
    /// Wall lines around the core, one tile apart.
    pub fence_layers: usize,
    /// Types placed nearest the Town Hall, in this order, ahead of the rest.
    pub core_first: Vec<String>,
    /// Chance a trap goes inside the core instead of the moat or ring.
    pub traps_in_core: f64,
    /// Non-defense types also placed in a fortress core (high-HP armor).
    pub core_extra: Vec<String>,
    /// Weight keeping the same defense type apart in a fortress core.
    pub core_spread: f64,
    /// Pack the core in a circle instead of a square.
    pub round_core: bool,
    /// Pull ring buildings toward two opposite lobes, splitting an unfunneled
    /// air drop (weight per radian off a lobe's axis; 0: an even ring).
    pub lobes: f64,
    /// Types placed last in a fortress core, so on its outer edge.
    pub core_last: Vec<String>,
    /// Spell Tower modes, dealt in turn (empty keeps the template's).
    pub spell_towers: Vec<String>,
    /// Stack the Tornado and ground traps on the free tiles nearest the Town
    /// Hall: big ground troops that reach the core walk into Springs and stop
    /// in front of Bombs.
    pub ground_stack: bool,
    /// Clear tiles between the Town Hall and any other building (at 2,
    /// E-Drag lightning cannot chain onto it).
    pub th_gap: i32,
}

impl Default for MoatParams {
    fn default() -> Self {
        Self {
            radius: (8, 10),
            th_offset: 2,
            island: vec![("st".to_owned(), 2), ("inferno".to_owned(), 1)],
            gap: 1,
            fence: true,
            perimeter: true,
            keep_rings: 0,
            pillar_step: 3,
            layering: 1.0,
            fortress: false,
            core_gap: 0,
            core_cells: 0,
            fence_layers: 1,
            core_first: Vec::new(),
            traps_in_core: 0.0,
            core_extra: Vec::new(),
            core_spread: 3.0,
            round_core: false,
            lobes: 0.0,
            core_last: Vec::new(),
            spell_towers: Vec::new(),
            ground_stack: false,
            th_gap: 0,
        }
    }
}

impl MoatParams {
    pub fn validate(&self) -> Result<(), String> {
        if self.radius.0 < 0 || self.radius.0 > self.radius.1 || self.radius.1 > 16 {
            return Err("moat.radius must be an ordered range within 0..=16".to_owned());
        }
        if !(0..=8).contains(&self.th_offset) {
            return Err("moat.th_offset must be within 0..=8".to_owned());
        }
        if !(0..=3).contains(&self.gap) {
            return Err("moat.gap must be within 0..=3".to_owned());
        }
        if !(2..=6).contains(&self.pillar_step) {
            return Err("moat.pillar_step must be within 2..=6".to_owned());
        }
        if self.keep_rings > 2 {
            return Err("moat.keep_rings must be at most 2".to_owned());
        }
        Ok(())
    }
}

const MOAT: u8 = 1;
const BUILT: u8 = 2;
const WALL: u8 = 3;
const TRAP: u8 = 4;

struct Grid {
    cells: [u8; 1936],
}

impl Grid {
    fn at(&self, x: i32, y: i32) -> u8 {
        if (0..44).contains(&x) && (0..44).contains(&y) {
            self.cells[(y * 44 + x) as usize]
        } else {
            BUILT
        }
    }

    fn set(&mut self, x: i32, y: i32, value: u8) {
        if (0..44).contains(&x) && (0..44).contains(&y) {
            self.cells[(y * 44 + x) as usize] = value;
        }
    }

    /// Footprint free of everything and at least `gap` tiles off other buildings.
    fn fits(&self, (x, y): (i32, i32), s: i32, gap: i32, allow_moat: bool) -> bool {
        if x < 0 || y < 0 || x + s > 44 || y + s > 44 {
            return false;
        }
        for py in y..y + s {
            for px in x..x + s {
                let cell = self.at(px, py);
                if cell == BUILT || cell == WALL || (cell == MOAT && !allow_moat) {
                    return false;
                }
            }
        }
        for py in y - gap..y + s + gap {
            for px in x - gap..x + s + gap {
                if (0..44).contains(&px) && (0..44).contains(&py) && self.at(px, py) == BUILT {
                    return false;
                }
            }
        }
        true
    }

    fn fill(&mut self, (x, y): (i32, i32), s: i32, value: u8) {
        for py in y..y + s {
            for px in x..x + s {
                self.set(px, py, value);
            }
        }
    }
}

pub fn moat_with(
    context: &Context,
    parent: &AdmittedLayout,
    seed: u64,
    params: &MoatParams,
) -> Result<Proposal, Rejection> {
    context.check(parent)?;
    let mut rng = ProposalRng::new(seed);
    let mut draft = parent.layout().clone();
    let n = draft.buildings.len();
    if !params.spell_towers.is_empty() {
        let towers = draft.buildings.iter_mut().filter(|b| b.key == "st");
        for (next, building) in towers.enumerate() {
            let mode = &params.spell_towers[next % params.spell_towers.len()];
            building.mode = Some(
                crate::layout::model::Mode::parse(mode)
                    .ok_or_else(|| Rejection::NotApplicable(format!("unknown mode {mode}")))?,
            );
        }
    }
    let sizes: Vec<i32> = draft
        .buildings
        .iter()
        .map(|b| size(context, &b.key, false))
        .collect::<Result<_, _>>()?;
    let th = draft
        .buildings
        .iter()
        .position(|b| b.key == "th")
        .ok_or_else(|| Rejection::NotApplicable("no Town Hall".to_owned()))?;
    let mut radius =
        params.radius.0 + rng.index((params.radius.1 - params.radius.0 + 1) as usize) as i32;
    let offset = |rng: &mut ProposalRng| {
        rng.index((2 * params.th_offset + 1) as usize) as i32 - params.th_offset
    };
    let corner = (20 + offset(&mut rng), 20 + offset(&mut rng));
    let centre = (corner.0 as f64 + 2.0, corner.1 as f64 + 2.0);
    let chebyshev = |x: f64, y: f64| (x - centre.0).abs().max((y - centre.1).abs());

    let mut grid = Grid { cells: [0; 1936] };
    let mut board = Board::new();
    let mut placed = vec![false; n];
    let place = |i: usize,
                 p: (i32, i32),
                 grid: &mut Grid,
                 board: &mut Board,
                 draft: &mut crate::layout::Layout,
                 placed: &mut Vec<bool>| {
        draft.buildings[i].position = p;
        board.take(p, sizes[i]);
        grid.fill(p, sizes[i], BUILT);
        placed[i] = true;
    };
    place(th, corner, &mut grid, &mut board, &mut draft, &mut placed);

    // The island: chosen types packed against the Town Hall, spread around it.
    let mut island_tiles = 0;
    for (key, count) in &params.island {
        let mut left = *count;
        for i in 0..n {
            if left == 0 {
                break;
            }
            if placed[i] || draft.buildings[i].key != *key {
                continue;
            }
            let s = sizes[i];
            let mut best: Option<(f64, (i32, i32))> = None;
            for y in corner.1 - s - 2..=corner.1 + 6 {
                for x in corner.0 - s - 2..=corner.0 + 6 {
                    if !grid.fits((x, y), s, 0, true) {
                        continue;
                    }
                    let (cx, cy) = (x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                    // As close as possible, away from other island buildings.
                    let reach = chebyshev(cx, cy);
                    let mut crowd = 0.0;
                    for (j, other) in draft.buildings.iter().enumerate() {
                        if placed[j] && j != th {
                            let d =
                                (other.position.0 as f64 - cx).hypot(other.position.1 as f64 - cy);
                            crowd += 4.0 / (1.0 + d);
                        }
                    }
                    let score = reach + crowd + 0.3 * rng.unit();
                    if best.is_none_or(|(b, _)| score < b) {
                        best = Some((score, (x, y)));
                    }
                }
            }
            let Some((_, p)) = best else { break };
            place(i, p, &mut grid, &mut board, &mut draft, &mut placed);
            island_tiles = island_tiles
                .max(chebyshev(p.0 as f64 + s as f64, p.1 as f64 + s as f64).ceil() as i32);
            left -= 1;
        }
    }

    // A fortress: every defense packed around the Town Hall, innermost types
    // first, the same type kept apart.
    if params.fortress {
        let mut core: Vec<usize> = (0..n)
            .filter(|&i| {
                !placed[i]
                    && (defense(&draft.buildings[i].key)
                        || draft.buildings[i].key == "cc"
                        || params.core_extra.contains(&draft.buildings[i].key))
            })
            .collect();
        for i in (1..core.len()).rev() {
            core.swap(i, rng.index(i + 1));
        }
        core.sort_by_key(|&i| {
            let key = &draft.buildings[i].key;
            match params.core_first.iter().position(|k| k == key) {
                Some(first) => first as i64 - 1000,
                None if params.core_last.contains(key) => 1000,
                None => (ring_distance(key) * 10.0) as i64,
            }
        });
        let mut centres: Vec<(String, f64, f64)> = Vec::new();
        for i in core {
            let key = draft.buildings[i].key.clone();
            let s = sizes[i];
            let mut best: Option<(f64, (i32, i32))> = None;
            for gap in (0..=params.core_gap).rev() {
                for y in 0..=44 - s {
                    for x in 0..=44 - s {
                        if !grid.fits((x, y), s, gap, true) {
                            continue;
                        }
                        let apart = (x - (corner.0 + 3)).max(corner.0 - (x + s - 1));
                        let apart = apart.max((y - (corner.1 + 3)).max(corner.1 - (y + s - 1)));
                        if apart - 1 < params.th_gap {
                            continue;
                        }
                        let (cx, cy) = (x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                        let same = centres
                            .iter()
                            .filter(|(k, ox, oy)| *k == key && (ox - cx).hypot(oy - cy) < 7.0)
                            .count() as f64;
                        let reach = if params.round_core {
                            (cx - centre.0).hypot(cy - centre.1)
                        } else {
                            chebyshev(cx, cy)
                        };
                        let score = reach + params.core_spread * same + rng.unit();
                        if best.is_none_or(|(b, _)| score < b) {
                            best = Some((score, (x, y)));
                        }
                    }
                }
                if best.is_some() {
                    break;
                }
            }
            let Some((_, p)) = best else {
                return Err(Rejection::RepairBudget);
            };
            place(i, p, &mut grid, &mut board, &mut draft, &mut placed);
            centres.push((
                key,
                p.0 as f64 + s as f64 / 2.0,
                p.1 as f64 + s as f64 / 2.0,
            ));
            island_tiles = island_tiles
                .max(chebyshev(p.0 as f64, p.1 as f64).ceil() as i32)
                .max(chebyshev((p.0 + s) as f64, (p.1 + s) as f64).ceil() as i32);
        }
        radius += island_tiles;
    }
    for y in 0..44 {
        for x in 0..44 {
            if grid.at(x, y) == 0 && chebyshev(x as f64 + 0.5, y as f64 + 0.5) <= radius as f64 {
                grid.set(x, y, MOAT);
            }
        }
    }

    // The ring: innermost types first at their depth beyond the moat, spread
    // around the circle, the rest behind them, largest first.
    let mut order: Vec<usize> = (0..n).filter(|&i| !placed[i]).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.index(i + 1));
    }
    let rank = |i: usize| -> i64 {
        let key = &draft.buildings[i].key;
        if defense(key) || key == "cc" {
            (ring_distance(key) * 10.0) as i64
        } else {
            1000 - sizes[i] as i64
        }
    };
    order.sort_by_key(|&i| rank(i));
    let lobe_axis = rng.unit() * std::f64::consts::PI;
    let mut centres: Vec<(String, f64, f64)> = Vec::new();
    for i in order {
        let key = draft.buildings[i].key.clone();
        let s = sizes[i];
        // Depth beyond the moat: inner defenses at the edge, others further out.
        let depth = if params.fortress {
            0.0
        } else if defense(&key) || key == "cc" {
            (ring_distance(&key) - 8.0).max(0.0) * 0.6
        } else {
            8.0
        };
        let target = radius as f64 + 1.0 + depth + s as f64 / 2.0;
        let mut best: Option<(f64, (i32, i32))> = None;
        for gap in (0..=params.gap).rev() {
            for y in 0..=44 - s {
                for x in 0..=44 - s {
                    if !grid.fits((x, y), s, gap, false) {
                        continue;
                    }
                    let (cx, cy) = (x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                    let miss = (chebyshev(cx, cy) - target).abs();
                    let same = centres
                        .iter()
                        .filter(|(k, ox, oy)| *k == key && (ox - cx).hypot(oy - cy) < 12.0)
                        .count() as f64;
                    let off_axis = ((cy - centre.1).atan2(cx - centre.0) - lobe_axis)
                        .rem_euclid(std::f64::consts::PI);
                    let off_axis = off_axis.min(std::f64::consts::PI - off_axis);
                    let score =
                        params.layering * miss + 2.0 * same + params.lobes * off_axis + rng.unit();
                    if best.is_none_or(|(b, _)| score < b) {
                        best = Some((score, (x, y)));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        let Some((_, p)) = best else {
            return Err(Rejection::RepairBudget);
        };
        place(i, p, &mut grid, &mut board, &mut draft, &mut placed);
        centres.push((
            key,
            p.0 as f64 + s as f64 / 2.0,
            p.1 as f64 + s as f64 / 2.0,
        ));
    }

    // Walls: keep rings, the fence, single walls through the moat, the
    // perimeter, and whatever is left spaced out beyond the ring.
    let owned = draft.walls.len();
    let mut walls: Vec<(i32, i32)> = Vec::new();
    let add_wall = |p: (i32, i32), grid: &mut Grid, walls: &mut Vec<(i32, i32)>| {
        let free = matches!(grid.at(p.0, p.1), 0 | MOAT)
            && (0..44).contains(&p.0)
            && (0..44).contains(&p.1);
        if free && walls.len() < owned {
            grid.set(p.0, p.1, WALL);
            walls.push(p);
        }
    };
    let square = |half: i32| -> Vec<(i32, i32)> {
        let (cx, cy) = (corner.0 + 2, corner.1 + 2);
        let mut tiles = Vec::new();
        for d in -half..half {
            tiles.push((cx + d, cy - half));
            tiles.push((cx + d, cy + half - 1));
            tiles.push((cx - half, cy + d));
            tiles.push((cx + half - 1, cy + d));
        }
        tiles
    };
    for ring in 0..params.keep_rings as i32 {
        for p in square(island_tiles.max(2) + 1 + 2 * ring) {
            add_wall(p, &mut grid, &mut walls);
        }
    }
    if params.fortress && params.core_cells > 0 {
        let (cx, cy) = (corner.0 + 2, corner.1 + 2);
        let cell = params.core_cells;
        for y in 0..44 {
            for x in 0..44 {
                let inside = chebyshev(x as f64 + 0.5, y as f64 + 0.5) <= island_tiles as f64;
                if inside && ((x - cx).rem_euclid(cell) == 0 || (y - cy).rem_euclid(cell) == 0) {
                    add_wall((x, y), &mut grid, &mut walls);
                }
            }
        }
    }
    if params.fence {
        for layer in 0..params.fence_layers as i32 {
            for p in square(radius + 1 + layer) {
                add_wall(p, &mut grid, &mut walls);
            }
        }
    }
    let step = params.pillar_step;
    let phase = rng.index(step as usize) as i32;
    for y in (phase..44).step_by(step as usize) {
        for x in (phase..44).step_by(step as usize) {
            if grid.at(x, y) == MOAT {
                add_wall((x, y), &mut grid, &mut walls);
            }
        }
    }
    if params.perimeter {
        let extent = |axis_low: bool, use_x: bool| -> i32 {
            let values = draft
                .buildings
                .iter()
                .zip(&sizes)
                .filter(|(b, _)| b.key != "th")
                .map(|(b, &s)| {
                    let v = if use_x { b.position.0 } else { b.position.1 };
                    if axis_low {
                        v - 1
                    } else {
                        v + s
                    }
                });
            if axis_low {
                values.min().unwrap_or(0).max(0)
            } else {
                values.max().unwrap_or(43).min(43)
            }
        };
        let (x0, x1, y0, y1) = (
            extent(true, true),
            extent(false, true),
            extent(true, false),
            extent(false, false),
        );
        for x in x0..=x1 {
            add_wall((x, y0), &mut grid, &mut walls);
            add_wall((x, y1), &mut grid, &mut walls);
        }
        for y in y0..=y1 {
            add_wall((x0, y), &mut grid, &mut walls);
            add_wall((x1, y), &mut grid, &mut walls);
        }
    }
    // Spare walls: single walls on open tiles, spaced, outside the moat.
    for y in (0..44).step_by(2) {
        for x in (0..44).step_by(2) {
            if walls.len() >= owned {
                break;
            }
            if grid.at(x, y) == 0 {
                add_wall((x, y), &mut grid, &mut walls);
            }
        }
    }
    for y in 0..44 {
        for x in 0..44 {
            if walls.len() >= owned {
                break;
            }
            add_wall((x, y), &mut grid, &mut walls);
        }
    }
    if walls.len() < owned {
        return Err(Rejection::RepairBudget);
    }
    for (wall, &p) in draft.walls.iter_mut().zip(&walls) {
        wall.position = p;
        board.take(p, 1);
    }

    // Traps: air traps and the Tornado in the moat close to the island, ground
    // traps split between the moat and the ring's lanes.
    let mut budget = 4_000_000;
    let trap_count = draft.traps.len();
    let stacked = |key: &str| {
        params.ground_stack && matches!(key, "tornado" | "giant" | "skeleton" | "spring" | "bomb")
    };
    for kind in ["tornado", "giant", "skeleton", "spring", "bomb"] {
        if !params.ground_stack {
            break;
        }
        for t in 0..trap_count {
            if draft.traps[t].key != kind {
                continue;
            }
            let s = size(context, kind, true)?;
            let mut best: Option<(f64, (i32, i32))> = None;
            for y in 0..=44 - s {
                for x in 0..=44 - s {
                    if !board.fits((x, y), s) {
                        continue;
                    }
                    let (cx, cy) = (x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                    let d = (cx - centre.0).hypot(cy - centre.1);
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, (x, y)));
                    }
                }
            }
            let Some((_, p)) = best else {
                return Err(Rejection::RepairBudget);
            };
            board.take(p, s);
            grid.fill(p, s, TRAP);
            draft.traps[t].position = p;
        }
    }
    for t in 0..trap_count {
        let key = draft.traps[t].key.clone();
        if stacked(&key) {
            continue;
        }
        let s = size(context, &key, true)?;
        let in_core = rng.unit() < params.traps_in_core;
        let in_moat = match key.as_str() {
            "seeking" | "airbomb" | "tornado" | "giga" => true,
            _ => rng.unit() < 0.5,
        };
        let mut best: Option<(f64, (i32, i32))> = None;
        for y in 0..=44 - s {
            for x in 0..=44 - s {
                if !board.fits((x, y), s) {
                    continue;
                }
                let d = chebyshev(x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                let aim = if in_core {
                    rng.unit() * island_tiles.max(4) as f64
                } else if in_moat {
                    if key == "tornado" {
                        island_tiles as f64 + 1.0
                    } else {
                        island_tiles as f64
                            + 1.0
                            + rng.unit() * (radius - island_tiles).max(1) as f64
                    }
                } else {
                    radius as f64 + 2.0 + rng.unit() * 8.0
                };
                let score = (d - aim).abs() + rng.unit();
                if best.is_none_or(|(b, _)| score < b) {
                    best = Some((score, (x, y)));
                }
            }
        }
        let Some((_, p)) = best else {
            let p = board.near((22, 22), s, &mut budget)?;
            draft.traps[t].position = p;
            continue;
        };
        board.take(p, s);
        grid.fill(p, s, TRAP);
        draft.traps[t].position = p;
    }
    finish(
        context,
        parent,
        draft,
        "generate/Moat",
        seed,
        RepairLimits::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_rejects_bad_ranges() {
        let mut params = MoatParams::default();
        assert!(params.validate().is_ok());
        params.radius = (10, 8);
        assert!(params.validate().is_err());
    }

    #[test]
    fn grid_gap_keeps_buildings_apart() {
        let mut grid = Grid { cells: [0; 1936] };
        grid.fill((10, 10), 3, BUILT);
        assert!(!grid.fits((13, 10), 3, 1, false));
        assert!(grid.fits((14, 10), 3, 1, false));
        assert!(!grid.fits((14, 10), 3, 2, false));
        assert!(grid.fits((15, 10), 3, 2, false));
    }
}
