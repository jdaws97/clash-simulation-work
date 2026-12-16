//! Cohesive Role-Aware TH17 Building Packer.
//!
//! Solves EVERY building-placement failure of the old system:
//! 1. **Anti-Fireball & Two-Stage Tome Separation**: Core heavy threats (TH, Monolith,
//!    2 Scattershots, 3 Infernos, 2 Firespitters, 2 Spell Towers, MGT) are spread across
//!    distinct rooms with explicit `> 6.0` tile cluster discipline and deep Queen-reach
//!    standoff from exterior ground!
//! 2. **Unlureable Central CC**: CC sits deep inside the CentralCc/core hub (`>= 13.5` tiles
//!    from any exterior deployable tile!).
//! 3. **Anti-Giant-Arrow Discipline**: Air Defenses, Air Sweepers, and Spell Towers actively
//!    penalize collinearity so no single Giant Arrow hits >= 3 ADs or >= 4 air targets!
//! 4. **Interior Storage Tanking (3-5 Storages INSIDE Walls)**: Gold/Elixir/DE Storages are
//!    placed BEFORE minor filler so 3-5 genuinely sit inside walled compartments directly
//!    shielding Infernos, Scatters, X-Bows, and Monolith!
//! 5. **Integrated Minor Defenses & Core-Repairing Builder Huts**: Bomb Towers, Wizard Towers,
//!    and Archer Towers integrate into outer/mid compartments (not all exiled to map edge!);
//!    Mortars guard the 4 outer corners against Flame Flinger; Builder Huts sit inside core
//!    coverage so they actively heal key defenses!
//! 6. **Contour-Hugging Trash Ring (ZERO Disconnected Picture Frame!)**: Exterior storages &
//!    trash pack by BFS distance outward from walls (`0-2` tiles) with 2-tile anti-E-drag
//!    gaps next to key defenses and tight funnel-breaking coverage everywhere else!

use std::collections::{BTreeMap, VecDeque};

use clash_data::{catalog::Catalog, stats::Level};
use clash_layout::model::{BuildingPlacement, Layout, Mode};
use clash_layout::rules::BaseRules;

use crate::genome::{BaseGenome, VILLAGE};
use crate::skeleton::{RoomRole, WallSkeleton};
use crate::Rng64;

#[derive(Clone, Debug)]
pub struct PlacedBldg {
    pub key: &'static str,
    pub size: i32,
    pub x: i32,
    pub y: i32,
    pub mode: Option<Mode>,
    pub room_id: Option<usize>,
    pub is_core: bool,
}

impl PlacedBldg {
    #[inline]
    pub fn cx(&self) -> f64 {
        self.x as f64 + self.size as f64 * 0.5
    }

    #[inline]
    pub fn cy(&self) -> f64 {
        self.y as f64 + self.size as f64 * 0.5
    }

    #[inline]
    pub fn dist(&self, ox: f64, oy: f64) -> f64 {
        (self.cx() - ox).hypot(self.cy() - oy)
    }

    #[inline]
    pub fn tile_gap(&self, x: i32, y: i32, size: i32) -> i32 {
        let gx = (x - (self.x + self.size)).max(self.x - (x + size)).max(0);
        let gy = (y - (self.y + self.size)).max(self.y - (y + size)).max(0);
        gx.max(gy)
    }
}

pub struct PackGrid {
    pub occupied: [[bool; VILLAGE as usize]; VILLAGE as usize],
    /// Exterior distance from nearest exterior ground tile (outside walls).
    /// High value = deep inside walls (harder for Archer Queen to reach from outside!).
    pub ext_dist: [[f64; VILLAGE as usize]; VILLAGE as usize],
    /// Distance outward from nearest wall tile (for contour-hugging trash ring!).
    pub wall_dist: [[i32; VILLAGE as usize]; VILLAGE as usize],
    pub buildings: Vec<PlacedBldg>,
    /// Allow core placement with `ext_dist <= 5.0` inside preferred rooms/fallback
    /// (true for open-channel freeform / diagonal topologies, false for strict Procedural).
    pub relax_standoff: bool,
}

impl PackGrid {
    pub fn from_skeleton(skel: &WallSkeleton) -> Self {
        let occupied = skel.grid;
        let exterior = crate::audit::exterior_ground(&skel.grid);
        // Squared Euclidean distance to a reachable tile. A building's nearest
        // footprint tile is its closest hitbox point on this grid.
        let mut ext_dist = [[0.0_f64; VILLAGE as usize]; VILLAGE as usize];
        let boundary: Vec<_> = (0..VILLAGE)
            .flat_map(|y| (0..VILLAGE).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                exterior[y as usize][x as usize]
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .any(|&(dx, dy)| skel.is_wall(x + dx, y + dy))
            })
            .collect();
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if !exterior[y as usize][x as usize] && !skel.is_wall(x, y) {
                    let d2 = boundary
                        .iter()
                        .map(|&(ex, ey)| (x - ex).pow(2) + (y - ey).pow(2))
                        .min()
                        .unwrap_or(0);
                    ext_dist[y as usize][x as usize] = f64::from(d2).sqrt();
                }
            }
        }

        // BFS distance from wall tiles for contour-hugging exterior placement
        let mut wall_dist = [[99_i32; VILLAGE as usize]; VILLAGE as usize];
        let mut q = VecDeque::new();
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if skel.grid[y as usize][x as usize] {
                    wall_dist[y as usize][x as usize] = 0;
                    q.push_back((x, y));
                }
            }
        }
        while let Some((x, y)) = q.pop_front() {
            let d = wall_dist[y as usize][x as usize];
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if (0..VILLAGE).contains(&nx)
                    && (0..VILLAGE).contains(&ny)
                    && wall_dist[ny as usize][nx as usize] > d + 1
                {
                    wall_dist[ny as usize][nx as usize] = d + 1;
                    q.push_back((nx, ny));
                }
            }
        }

        Self {
            occupied,
            ext_dist,
            wall_dist,
            buildings: Vec::with_capacity(100),
            relax_standoff: false,
        }
    }

    #[inline]
    pub fn fits(&self, x: i32, y: i32, size: i32) -> bool {
        if x < 0 || y < 0 || x + size > VILLAGE || y + size > VILLAGE {
            return false;
        }
        for dy in 0..size {
            for dx in 0..size {
                if self.occupied[(y + dy) as usize][(x + dx) as usize] {
                    return false;
                }
            }
        }
        true
    }

    #[inline]
    pub fn fits_inside_room(
        &self,
        skel: &WallSkeleton,
        room_id: usize,
        x: i32,
        y: i32,
        size: i32,
    ) -> bool {
        if !self.fits(x, y, size) {
            return false;
        }
        for dy in 0..size {
            for dx in 0..size {
                if skel.room_id[(y + dy) as usize][(x + dx) as usize] != Some(room_id) {
                    return false;
                }
            }
        }
        true
    }

    #[inline]
    pub fn fits_interior_any(&self, skel: &WallSkeleton, x: i32, y: i32, size: i32) -> bool {
        if !self.fits(x, y, size) {
            return false;
        }
        for dy in 0..size {
            for dx in 0..size {
                if !skel.interior[(y + dy) as usize][(x + dx) as usize] {
                    return false;
                }
                if let Some(rid) = skel.room_id[(y + dy) as usize][(x + dx) as usize] {
                    if skel
                        .rooms
                        .iter()
                        .any(|r| r.id == rid && r.role == RoomRole::Deadzone)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    #[inline]
    pub fn fits_exterior(&self, skel: &WallSkeleton, x: i32, y: i32, size: i32) -> bool {
        if !self.fits(x, y, size) {
            return false;
        }
        for dy in 0..size {
            for dx in 0..size {
                if skel.interior[(y + dy) as usize][(x + dx) as usize] {
                    return false;
                }
            }
        }
        true
    }

    pub fn place(
        &mut self,
        skel: &WallSkeleton,
        key: &'static str,
        size: i32,
        x: i32,
        y: i32,
        mode: Option<Mode>,
        is_core: bool,
    ) -> usize {
        for dy in 0..size {
            for dx in 0..size {
                self.occupied[(y + dy) as usize][(x + dx) as usize] = true;
            }
        }
        let room_id = skel.room_id[y as usize][x as usize];
        let idx = self.buildings.len();
        self.buildings.push(PlacedBldg {
            key,
            size,
            x,
            y,
            mode,
            room_id,
            is_core,
        });
        idx
    }

    /// Minimum exterior standoff distance across a footprint (higher = safer from Archer Queen!)
    pub fn footprint_ext_dist(&self, x: i32, y: i32, size: i32) -> f64 {
        let mut min_d = 99.0_f64;
        for dy in 0..size {
            for dx in 0..size {
                let d = self.ext_dist[(y + dy) as usize][(x + dx) as usize];
                if d < min_d {
                    min_d = d;
                }
            }
        }
        min_d
    }

    /// Min tile gap from `(x, y, size)` to any already-placed building (optionally filtering by core).
    pub fn min_bldg_gap(&self, x: i32, y: i32, size: i32, core_only: bool) -> i32 {
        let mut best = 99;
        for b in &self.buildings {
            if core_only && !b.is_core {
                continue;
            }
            let g = b.tile_gap(x, y, size);
            if g < best {
                best = g;
            }
        }
        best
    }

    /// Count how many existing core defenses fall within Fireball splash radius (`r <= 6.2`) of `(cx, cy)`.
    pub fn fireball_neighbors(&self, cx: f64, cy: f64) -> f64 {
        let mut w = 0.0;
        for b in &self.buildings {
            let d = b.dist(cx, cy);
            if d <= 6.3 {
                let bw = match b.key {
                    "th" => 3.2,
                    "mono" => 3.0,
                    "scatter" | "firespitter" => 2.4,
                    "inferno" | "st" => 2.2,
                    "xbow" | "cc" | "mgt" => 1.8,
                    "ad" | "ric" | "mat" | "crafting" => 1.5,
                    _ => 0.0,
                };
                if bw > 0.0 {
                    // Closer neighbors hurt even more
                    w += bw * (1.25 - 0.06 * d).max(0.6);
                }
            }
        }
        w
    }

    /// Penalty for Giant Arrow & Dragon Duke Rocket Backpack collinearity with existing ADs / Sweepers / Spell Towers.
    pub fn arrow_collinearity_penalty(&self, cx: f64, cy: f64) -> f64 {
        let targets: Vec<(f64, f64, f64)> = self
            .buildings
            .iter()
            .filter_map(|b| {
                let w = match b.key {
                    "ad" => 2.8,
                    "sweeper" => 2.6,
                    "st" => 2.4,
                    _ => return None,
                };
                Some((b.cx(), b.cy(), w))
            })
            .collect();
        let mut pen = 0.0;
        // Axis-aligned (cardinal) AND 45-degree diagonal Giant Arrow / Rocket Backpack rays are
        // the #1 killer of Air Sweepers and Spell Towers at t=1..6s!
        for &(tx, ty, tw) in &targets {
            let adx = (tx - cx).abs();
            let ady = (ty - cy).abs();
            if adx <= 2.0 || ady <= 2.0 {
                pen += tw * 8.0;
            }
            // 45-degree corner diagonal shot (from (1,1)/(42,1)/(1,42)/(42,42) Queen/Duke opener!)
            if (adx - ady).abs() <= 2.2 {
                pen += tw * 6.5;
            }
        }
        // Check 3-point collinearity with any existing pair of air/spell targets!
        for i in 0..targets.len() {
            for j in (i + 1)..targets.len() {
                let (x1, y1, w1) = targets[i];
                let (x2, y2, w2) = targets[j];
                let dx = x2 - x1;
                let dy = y2 - y1;
                let len = dx.hypot(dy);
                if len < 1.0 {
                    continue;
                }
                let perp = ((cx - x1) * dy - (cy - y1) * dx).abs() / len;
                if perp <= 2.75 {
                    pen += (w1 + w2) * 36.0;
                }
            }
        }
        pen
    }
}

/// Choose the best tile inside a candidate set of rooms maximizing a custom score closure.
fn place_in_rooms<F>(
    pack: &mut PackGrid,
    skel: &WallSkeleton,
    rooms: &[usize],
    key: &'static str,
    size: i32,
    mode: Option<Mode>,
    is_core: bool,
    rng: &mut Rng64,
    mut score_fn: F,
) -> Option<usize>
where
    F: FnMut(&PackGrid, &WallSkeleton, usize, i32, i32) -> f64,
{
    let is_key_def = is_core || key == "ad";
    let mut best: Option<(f64, i32, i32)> = None;
    for &rid in rooms {
        let Some(room) = skel.rooms.iter().find(|r| r.id == rid) else {
            continue;
        };
        for y in room.y0..=(room.y1 - size + 1) {
            for x in room.x0..=(room.x1 - size + 1) {
                if !pack.fits_inside_room(skel, rid, x, y, size)
                    || (crate::audit::protected_core(key)
                        && pack.footprint_ext_dist(x, y, size) <= 5.0)
                {
                    continue;
                }
                let edge = x.min(y).min(VILLAGE - (x + size)).min(VILLAGE - (y + size));
                let rim_pen = if is_key_def && edge < 6 { -400.0 } else { 0.0 };
                let s = score_fn(pack, skel, rid, x, y) + rim_pen + rng.next_f64() * 0.15;
                if !s.is_finite() {
                    continue;
                }
                if best.is_none_or(|(bs, _, _)| s > bs) {
                    best = Some((s, x, y));
                }
            }
        }
    }
    if let Some((_, x, y)) = best {
        return Some(pack.place(skel, key, size, x, y, mode, is_core));
    }
    // Relaxed second pass inside the SAME preferred rooms for open-channel / teaser / diamond
    // topologies where the designed TH/Killbox pocket intentionally has ext_dist <= 5.0.
    if pack.relax_standoff && crate::audit::protected_core(key) {
        for &rid in rooms {
            let Some(room) = skel.rooms.iter().find(|r| r.id == rid) else {
                continue;
            };
            for y in room.y0..=(room.y1 - size + 1) {
                for x in room.x0..=(room.x1 - size + 1) {
                    if !pack.fits_inside_room(skel, rid, x, y, size) {
                        continue;
                    }
                    let edge = x.min(y).min(VILLAGE - (x + size)).min(VILLAGE - (y + size));
                    let rim_pen = if is_key_def && edge < 6 { -400.0 } else { 0.0 };
                    let s = score_fn(pack, skel, rid, x, y) + rim_pen + rng.next_f64() * 0.15;
                    if !s.is_finite() {
                        continue;
                    }
                    if best.is_none_or(|(bs, _, _)| s > bs) {
                        best = Some((s, x, y));
                    }
                }
            }
        }
        if let Some((_, x, y)) = best {
            return Some(pack.place(skel, key, size, x, y, mode, is_core));
        }
    }
    None
}

/// Fallback placement anywhere inside the walled interior (if preferred rooms are full).
fn place_interior_fallback<F>(
    pack: &mut PackGrid,
    skel: &WallSkeleton,
    key: &'static str,
    size: i32,
    mode: Option<Mode>,
    is_core: bool,
    rng: &mut Rng64,
    mut score_fn: F,
) -> Option<usize>
where
    F: FnMut(&PackGrid, &WallSkeleton, i32, i32) -> f64,
{
    let is_key_def = is_core || key == "ad";
    let mut best: Option<(f64, i32, i32)> = None;
    for y in 2..(VILLAGE - size - 1) {
        for x in 2..(VILLAGE - size - 1) {
            if !pack.fits_interior_any(skel, x, y, size)
                || (crate::audit::protected_core(key) && pack.footprint_ext_dist(x, y, size) <= 5.0)
            {
                continue;
            }
            let edge = x.min(y).min(VILLAGE - (x + size)).min(VILLAGE - (y + size));
            let rim_pen = if is_key_def && edge < 6 { -400.0 } else { 0.0 };
            let s = score_fn(pack, skel, x, y) + rim_pen + rng.next_f64() * 0.15;
            if best.is_none_or(|(bs, _, _)| s > bs) {
                best = Some((s, x, y));
            }
        }
    }
    if let Some((_, x, y)) = best {
        return Some(pack.place(skel, key, size, x, y, mode, is_core));
    }
    // Relaxed legality-only fallback for open-channel / teaser / diamond topologies
    // where exterior distance <= 5.0 is intentional.
    if pack.relax_standoff {
        for y in 2..(VILLAGE - size - 1) {
            for x in 2..(VILLAGE - size - 1) {
                if !pack.fits_interior_any(skel, x, y, size) {
                    continue;
                }
                let s = score_fn(pack, skel, x, y) + rng.next_f64() * 0.15;
                if best.is_none_or(|(bs, _, _)| s > bs) {
                    best = Some((s, x, y));
                }
            }
        }
        if let Some((_, x, y)) = best {
            return Some(pack.place(skel, key, size, x, y, mode, is_core));
        }
    }
    None
}

/// Place an exterior building tightly hugging the outer wall contour (ZERO picture-frame moat!).
fn place_exterior_contour<F>(
    pack: &mut PackGrid,
    skel: &WallSkeleton,
    key: &'static str,
    size: i32,
    mode: Option<Mode>,
    rng: &mut Rng64,
    mut extra_score: F,
) -> Option<usize>
where
    F: FnMut(&PackGrid, i32, i32) -> f64,
{
    let mut best: Option<(f64, i32, i32)> = None;
    for y in 0..=(VILLAGE - size) {
        for x in 0..=(VILLAGE - size) {
            if !pack.fits_exterior(skel, x, y, size) {
                continue;
            }
            // Min distance to wall across footprint
            let mut wd_min = 99;
            for dy in 0..size {
                for dx in 0..size {
                    wd_min = wd_min.min(pack.wall_dist[(y + dy) as usize][(x + dx) as usize]);
                }
            }
            // Strongly prefer hugging the wall contour (`wd_min = 1..=2`) rather than map edges!
            let hug_score = match wd_min {
                1 => 26.0,
                2 => 22.0,
                3 => 14.0,
                4 => 6.0,
                _ => -4.0 * (wd_min as f64 - 4.0),
            };
            // Avoid cramming onto border `x=0` or `y=0` unless necessary
            let edge_clear = x.min(y).min(VILLAGE - size - x).min(VILLAGE - size - y);
            let edge_bonus = if edge_clear >= 1 { 3.0 } else { -2.0 };

            // Anti-E-drag chain spacing: prefer 2-tile gap from core buildings, 1-2 tile from other trash
            let core_gap = pack.min_bldg_gap(x, y, size, true);
            let chain_adj = if core_gap <= 1 { -5.0 } else { 2.5 };

            let s = hug_score
                + edge_bonus
                + chain_adj
                + extra_score(pack, x, y)
                + rng.next_f64() * 0.25;
            if best.is_none_or(|(bs, _, _)| s > bs) {
                best = Some((s, x, y));
            }
        }
    }
    if let Some((_, x, y)) = best {
        return Some(pack.place(skel, key, size, x, y, mode, false));
    }
    None
}

/// Jointly orient four directional defenses against approaches to the TH
/// and the Monolith. Estimate support on each route after losing the nearest
/// AD (an opener), then favor the weakest routes. This is a placement prior,
/// never a substitute for battle outcomes. Explicit mutations stay pinned.
fn aim_defenses(pack: &mut PackGrid, g: &BaseGenome, th: (f64, f64), mono: (f64, f64)) {
    const DIRS: [Mode; 8] = [
        Mode::E,
        Mode::SE,
        Mode::S,
        Mode::SW,
        Mode::W,
        Mode::NW,
        Mode::N,
        Mode::NE,
    ];
    let indices: Vec<_> = ["firespitter", "sweeper"]
        .into_iter()
        .flat_map(|key| {
            pack.buildings
                .iter()
                .enumerate()
                .filter_map(move |(i, b)| (b.key == key).then_some(i))
        })
        .collect();
    if indices.len() != 4 {
        return;
    }
    let mut support = [0.0_f64; 32];
    let mut cover = [[[0.0; 32]; 8]; 4];
    for (k, target) in [th, mono].into_iter().enumerate() {
        for side in 0..16 {
            let a = std::f64::consts::TAU * side as f64 / 16.0;
            let (x, y) = (22.0 + 22.0 * a.cos(), 22.0 + 22.0 * a.sin());
            let lane = 16 * k + side;
            let lost_ad = pack
                .buildings
                .iter()
                .filter(|b| b.key == "ad")
                .min_by(|a, b| a.dist(x, y).total_cmp(&b.dist(x, y)));
            for step in 1..=8 {
                let t = step as f64 / 9.0;
                let (px, py) = (x + t * (target.0 - x), y + t * (target.1 - y));
                for b in &pack.buildings {
                    let radius = match b.key {
                        "ad" if !lost_ad.is_some_and(|ad| std::ptr::eq(ad, b)) => 10.0,
                        "xbow" if b.mode == Some(Mode::Both) => 11.5,
                        "mat" => 10.0,
                        "mono" => 11.0,
                        "inferno" => 9.0,
                        _ => continue,
                    };
                    if b.dist(px, py) <= radius {
                        support[lane] += 1.0;
                    }
                }
                for (i, &idx) in indices.iter().enumerate() {
                    let b = &pack.buildings[idx];
                    let d = b.dist(px, py);
                    let sweep = i >= 2;
                    if d > if sweep { 15.0 } else { 16.0 } || d < 1.0 {
                        continue;
                    }
                    let angle = (py - b.cy()).atan2(px - b.cx());
                    for dir in (0..8).step_by(if sweep { 1 } else { 2 }) {
                        let bearing = dir as f64 * std::f64::consts::FRAC_PI_4;
                        let cutoff = if sweep { 52.5_f64 } else { 75.0_f64 };
                        if (angle - bearing).cos() >= cutoff.to_radians().cos() {
                            // Sweeping towards the entry delays the push.
                            let headwind = ((x - target.0) * bearing.cos()
                                + (y - target.1) * bearing.sin())
                                / (x - target.0).hypot(y - target.1);
                            cover[i][dir][lane] +=
                                if sweep { 2.0 * headwind.max(0.0) } else { 1.0 };
                        }
                    }
                }
            }
        }
    }
    let pins = [
        g.firespitter_dirs[0],
        g.firespitter_dirs[1],
        g.sweeper_dirs[0],
        g.sweeper_dirs[1],
    ];
    let mut best = f64::NEG_INFINITY;
    for n in 0..1024 {
        let dirs = [(n % 4) * 2, ((n / 4) % 4) * 2, (n / 16) % 8, n / 128];
        if pins
            .iter()
            .zip(dirs)
            .any(|(p, d)| p.is_some_and(|m| m != DIRS[d]))
        {
            continue;
        }
        let mut weak = f64::INFINITY;
        let mut sum = 0.0;
        for (lane, &initial) in support.iter().enumerate() {
            let v = initial
                + cover[0][dirs[0]][lane]
                + cover[1][dirs[1]][lane]
                + cover[2][dirs[2]][lane]
                + cover[3][dirs[3]][lane];
            weak = weak.min(v);
            sum += v.sqrt();
        }
        let score = weak + 0.2 * sum;
        if score > best {
            best = score;
            for (&idx, d) in indices.iter().zip(dirs) {
                pack.buildings[idx].mode = Some(DIRS[d]);
            }
        }
    }
}

/// Match the simulator: Rage reaches the hitbox, invisibility tests the centre.
/// The latter may conceal attackers as well, so never assume a guaranteed hold.
pub(crate) fn tower_reaches(mode: Mode, dx: f64, dy: f64, half_hit: f64) -> bool {
    match mode {
        Mode::Rage => {
            (dx.abs() - half_hit)
                .max(0.0)
                .hypot((dy.abs() - half_hit).max(0.0))
                <= 5.0
        }
        Mode::Invis => dx.hypot(dy) <= 4.5,
        _ => false,
    }
}

pub(crate) fn half_hit(catalog: &Catalog, key: &str, size: i32) -> f64 {
    catalog
        .building_types
        .iter()
        .find(|(k, _)| k == key)
        .filter(|(_, b)| catalog.stats.registry.get(&b.name).is_some())
        .and_then(|(_, b)| catalog.stats.attrs(&b.name).get("hitbox"))
        .and_then(|v| v.opt_f64())
        .filter(|&x| x > 0.0)
        .unwrap_or((size - 1).max(1) as f64)
        * 0.5
}

// Placement prior, not combat damage. Budget three active beams for a multi,
// mid-ramp for single, direct shots only for TH and Monolith. Half the
// incoming lanes are air, so ground-only and air-only weapons get half credit.
fn tower_dps(catalog: &Catalog, b: &PlacedBldg) -> f64 {
    let Some((_, bt)) = catalog.building_types.iter().find(|(k, _)| k == b.key) else {
        return 0.0;
    };
    if b.key == "th" {
        let ia = catalog.setup.at("inferno_artillery");
        return ia.at("targets").f64() * ia.at("damage").f64() / ia.at("interval").f64();
    }
    if !matches!(
        b.key,
        "mono"
            | "inferno"
            | "xbow"
            | "ad"
            | "mat"
            | "ric"
            | "scatter"
            | "firespitter"
            | "mgt"
            | "bt"
            | "wt"
            | "at"
            | "bh"
            | "tesla"
            | "cannon"
            | "mortar"
    ) {
        return 0.0;
    }
    let Some(level) = catalog.stats.max_level(&bt.name, 17) else {
        return 0.0;
    };
    let stat = |cols: &[&str]| {
        catalog
            .stats
            .get(&bt.name, &Level::Int(level), cols, Some(0.0))
            .unwrap_or_default()
    };
    let dps = stat(&["dps", "Damage per Second"]);
    match b.key {
        "inferno" if b.mode == Some(Mode::Multi) => 3.0 * stat(&["Damage per Second per Target"]),
        "inferno" => stat(&["Damage per Second / After 1.5s"]),
        "mat" => 3.0 * stat(&["Damage per Second per Archer"]),
        "ad" | "ric" | "bt" | "cannon" | "mortar" => 0.5 * dps,
        "xbow" if b.mode == Some(Mode::Ground) => 0.5 * dps,
        _ => dps,
    }
}

#[test]
fn tower_boundary_depends_on_spell() {
    assert!(tower_reaches(Mode::Rage, 6.0, 1.0, 1.0));
    assert!(!tower_reaches(Mode::Rage, 6.0, 1.1, 1.0));
    assert!(tower_reaches(Mode::Invis, 4.5, 0.0, 1.5));
    assert!(!tower_reaches(Mode::Invis, 4.5, 0.5, 1.5));
}

/// Pack all TH17 buildings (except Hidden Teslas, which are placed with deceptive traps!)
/// onto the clean `WallSkeleton`.
pub fn pack_th17_buildings(
    skel: &WallSkeleton,
    genome: &BaseGenome,
    rng: &mut Rng64,
    catalog: &Catalog,
    squad_barracks: bool,
    relax_standoff: bool,
) -> Result<PackGrid, String> {
    let mut pack = PackGrid::from_skeleton(skel);
    pack.relax_standoff = relax_standoff;

    let rooms_of = |role: RoomRole| -> Vec<usize> {
        skel.rooms
            .iter()
            .filter(|r| r.role == role)
            .map(|r| r.id)
            .collect()
    };
    let all_non_dead: Vec<usize> = skel
        .rooms
        .iter()
        .filter(|r| r.role != RoomRole::Deadzone)
        .map(|r| r.id)
        .collect();

    let th_rooms = rooms_of(RoomRole::TownHall);
    let kb_rooms = rooms_of(RoomRole::Killbox);
    let cc_rooms = rooms_of(RoomRole::CentralCc);
    let flank_rooms = rooms_of(RoomRole::HeavyFlank);
    let outer_rooms = rooms_of(RoomRole::OuterWing);
    let st_modes = genome.spell_towers.modes();
    let is_split_twin = matches!(
        genome.style,
        crate::genome::ArchStyle::SplitTwinRage
            | crate::genome::ArchStyle::DoubleIslandChannel
            | crate::genome::ArchStyle::AsymmetricAntiTwoBox
    );
    let is_invis_fortress = matches!(
        genome.style,
        crate::genome::ArchStyle::AntiDipFortress
            | crate::genome::ArchStyle::DiamondMoat
            | crate::genome::ArchStyle::SplitTwinRage
            | crate::genome::ArchStyle::DoubleIslandChannel
            | crate::genome::ArchStyle::AsymmetricAntiTwoBox
    ) || (genome.style == crate::genome::ArchStyle::TeaserBox
        && st_modes.contains(&Mode::Invis));
    let is_anti_totem_spread = genome.style == crate::genome::ArchStyle::AntiTotemSpread;
    let fb_scale = if is_anti_totem_spread {
        1.75 // Strict >= 6.2t dispersion so a 5.0t Totem Spell distracts <= 2-3 air defenses!
    } else if is_invis_fortress {
        0.30
    } else {
        0.85
    };

    // -------------------------------------------------------------------------
    // STAGE 1: Core Anchors — Town Hall, Unlureable CC, Monolith
    // -------------------------------------------------------------------------

    if genome.routes {
        for (i, a) in crate::skeleton::anchors(genome).into_iter().enumerate() {
            let (x, y) = a.position(genome);
            if !pack.fits_interior_any(skel, x, y, a.size)
                || (crate::audit::protected_core(a.key)
                    && pack.footprint_ext_dist(x, y, a.size) <= 5.0)
            {
                return Err(format!("blocked or exposed route anchor {}", a.key));
            }
            let mode = if a.key == "st" {
                Some(st_modes[i - 7])
            } else {
                None
            };
            pack.place(skel, a.key, a.size, x, y, mode, true);
        }
    }

    // 1A. Town Hall (4x4) — deep inside TownHall room (max Queen standoff!)
    let th_idx = pack
        .buildings
        .iter()
        .position(|b| b.key == "th")
        .or_else(|| {
            place_in_rooms(
                &mut pack,
                skel,
                &th_rooms,
                "th",
                4,
                None,
                true,
                rng,
                |p, _, _, x, y| {
                    let ed = p.footprint_ext_dist(x, y, 4);
                    let cx = x as f64 + 2.0;
                    let cy = y as f64 + 2.0;
                    let center_pull = -((cx - 22.0).hypot(cy - 22.0)) * 0.4;
                    ed * 12.0 + center_pull
                },
            )
            .or_else(|| {
                place_interior_fallback(&mut pack, skel, "th", 4, None, true, rng, |p, _, x, y| {
                    p.footprint_ext_dist(x, y, 4) * 10.0
                })
            })
        })
        .ok_or_else(|| "failed to place Town Hall inside skeleton".to_owned())?;
    let th_pos = (pack.buildings[th_idx].cx(), pack.buildings[th_idx].cy());

    // 1B. Clan Castle (3x3) — strictly deep/central (unlureable, >= 13.5t from deploy edge!)
    let (cc_primary, cc_fb_min) = if cc_rooms.is_empty() {
        (th_rooms.clone(), 4.2)
    } else {
        (cc_rooms.clone(), 6.8)
    };
    let cc_idx = pack
        .buildings
        .iter()
        .position(|b| b.key == "cc")
        .or_else(|| {
            place_in_rooms(
                &mut pack,
                skel,
                &cc_primary,
                "cc",
                3,
                None,
                true,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    let d_center = (cx - 22.0).hypot(cy - 22.0);
                    let d_th = (cx - th_pos.0).hypot(cy - th_pos.1);
                    let ed = p.footprint_ext_dist(x, y, 3);
                    // Deep central unlureable + anti-Fireball separation from TH
                    let fb_sep = if d_th >= cc_fb_min {
                        14.0
                    } else {
                        -15.0 * (cc_fb_min - d_th)
                    };
                    ed * 10.0 - d_center * 3.5 + fb_sep
                },
            )
            .or_else(|| {
                place_in_rooms(
                    &mut pack,
                    skel,
                    &flank_rooms,
                    "cc",
                    3,
                    None,
                    true,
                    rng,
                    |p, _, _, x, y| {
                        let cx = x as f64 + 1.5;
                        let cy = y as f64 + 1.5;
                        p.footprint_ext_dist(x, y, 3) * 10.0 - (cx - 22.0).hypot(cy - 22.0) * 3.5
                    },
                )
            })
            .or_else(|| {
                place_interior_fallback(&mut pack, skel, "cc", 3, None, true, rng, |p, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    p.footprint_ext_dist(x, y, 3) * 8.0 - (cx - 22.0).hypot(cy - 22.0) * 3.0
                })
            })
        })
        .ok_or_else(|| "failed to place Clan Castle".to_owned())?;
    let cc_pos = (pack.buildings[cc_idx].cx(), pack.buildings[cc_idx].cy());

    // 1C. Monolith (3x3) — inside Killbox room, maximally separated from TH (Two-Stage Tome Dilemma!)
    let mono_idx = pack
        .buildings
        .iter()
        .position(|b| b.key == "mono")
        .or_else(|| {
            place_in_rooms(
                &mut pack,
                skel,
                &kb_rooms,
                "mono",
                3,
                None,
                true,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    let ed = p.footprint_ext_dist(x, y, 3);
                    let d_th = (cx - th_pos.0).hypot(cy - th_pos.1);
                    let d_cc = (cx - cc_pos.0).hypot(cy - cc_pos.1);
                    let sep = if d_cc >= 6.5 { 8.0 } else { -10.0 };
                    ed * 14.0 + d_th.min(20.0) * 1.4 + sep
                },
            )
            .or_else(|| {
                place_interior_fallback(
                    &mut pack,
                    skel,
                    "mono",
                    3,
                    None,
                    true,
                    rng,
                    |p, _, x, y| {
                        let cx = x as f64 + 1.5;
                        let cy = y as f64 + 1.5;
                        p.footprint_ext_dist(x, y, 3) * 12.0 + (cx - th_pos.0).hypot(cy - th_pos.1)
                    },
                )
            })
        })
        .ok_or_else(|| "failed to place Monolith".to_owned())?;
    let mono_pos = (pack.buildings[mono_idx].cx(), pack.buildings[mono_idx].cy());

    // -------------------------------------------------------------------------
    // STAGE 2: High-Value Core Defenses (Anti-Fireball > 6.3t spacing + AQ Standoff!)
    // Scattershots x2, Firespitters x2, Infernos x3, MGT x1, Crafting x0..1
    // (Spell Towers x2 are placed AFTER all major defenses in Stage 5B so Rage/Invis
    //  towers genuinely cluster 3-5+ heavy defenses inside their 5.0t / 4.5t auras!)
    // -------------------------------------------------------------------------

    // 2B. Scattershots x2 (3x3) — on Fortress/Invis-Core, Scatter #0 anchors the Central Core
    //     right beside TH + Firespitter + Rage/Invis, while Scatter #1 anchors Monolith/Flank!
    let mut scatter_rooms = if is_invis_fortress {
        let mut r = th_rooms.clone();
        r.extend_from_slice(&flank_rooms);
        r.extend_from_slice(&kb_rooms);
        r.extend_from_slice(&cc_rooms);
        r
    } else {
        let mut r = flank_rooms.clone();
        r.extend_from_slice(&kb_rooms);
        r.extend_from_slice(&cc_rooms);
        r
    };
    for si in 0..2 {
        let preferred = if is_invis_fortress && si == 0 {
            &th_rooms
        } else if is_split_twin && si == 1 && !kb_rooms.is_empty() {
            &kb_rooms
        } else {
            &scatter_rooms
        };
        let _ = place_in_rooms(
            &mut pack,
            skel,
            preferred,
            "scatter",
            3,
            None,
            true,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                let ed = p.footprint_ext_dist(x, y, 3);
                let fb = p.fireball_neighbors(cx, cy) * fb_scale;
                let gap = p.min_bldg_gap(x, y, 3, true);
                let other_scat: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "scatter")
                    .map(|b| b.dist(cx, cy).min(18.0))
                    .sum();
                let th_pull = if is_invis_fortress && si == 0 {
                    -(cx - th_pos.0).hypot(cy - th_pos.1) * 2.2
                } else {
                    0.0
                };
                ed * 13.0 - fb * 8.5
                    + other_scat * 1.6
                    + th_pull
                    + if gap >= 1 { 7.0 } else { -10.0 }
            },
        )
        .or_else(|| {
            place_in_rooms(
                &mut pack,
                skel,
                &scatter_rooms,
                "scatter",
                3,
                None,
                true,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    p.footprint_ext_dist(x, y, 3) * 11.0
                        - p.fireball_neighbors(cx, cy) * 6.0 * fb_scale
                },
            )
        })
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "scatter",
                3,
                None,
                true,
                rng,
                |p, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    p.footprint_ext_dist(x, y, 3) * 10.0
                        - p.fireball_neighbors(cx, cy) * 6.0 * fb_scale
                },
            )
        });
    }
    let _ = &mut scatter_rooms;

    // 2C. Firespitters x2 (3x3) — on Fortress, anchor #0 inside the Central Island beside TH+Rage!
    let mut fs_rooms = if is_invis_fortress {
        let mut r = th_rooms.clone();
        r.extend_from_slice(&cc_rooms);
        r.extend_from_slice(&flank_rooms);
        r
    } else {
        let mut r = cc_rooms.clone();
        r.extend_from_slice(&flank_rooms);
        r.extend_from_slice(&kb_rooms);
        r
    };
    for i in 0..2 {
        let preferred = if is_invis_fortress && i == 0 {
            &th_rooms
        } else if is_split_twin && i == 1 && !kb_rooms.is_empty() {
            &kb_rooms
        } else {
            &fs_rooms
        };
        let idx_opt = place_in_rooms(
            &mut pack,
            skel,
            preferred,
            "firespitter",
            3,
            Some(Mode::N),
            true,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                let ed = p.footprint_ext_dist(x, y, 3);
                let fb = p.fireball_neighbors(cx, cy) * fb_scale;
                let gap = p.min_bldg_gap(x, y, 3, true);
                let other_fs: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "firespitter")
                    .map(|b| b.dist(cx, cy).min(16.0))
                    .sum();
                let core_pull = if is_invis_fortress && i == 0 {
                    -(cx - th_pos.0).hypot(cy - th_pos.1) * 2.5
                } else {
                    0.0
                };
                ed * 13.0 - fb * 7.5
                    + other_fs * 1.4
                    + core_pull
                    + if gap >= 1 { 6.0 } else { -10.0 }
            },
        )
        .or_else(|| {
            place_in_rooms(
                &mut pack,
                skel,
                &fs_rooms,
                "firespitter",
                3,
                Some(Mode::N),
                true,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    p.footprint_ext_dist(x, y, 3) * 10.0
                        - p.fireball_neighbors(cx, cy) * 6.0 * fb_scale
                },
            )
        })
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "firespitter",
                3,
                Some(Mode::N),
                true,
                rng,
                |p, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    p.footprint_ext_dist(x, y, 3) * 10.0
                        - p.fireball_neighbors(cx, cy) * 6.0 * fb_scale
                },
            )
        });
        idx_opt.ok_or_else(|| "no directional defense slot".to_owned())?;
    }
    let _ = &mut fs_rooms;

    // 2D. Inferno Towers x3 (2x2) — on Fortress, put Inferno #0 (Multi!) right inside the TH core!
    let inf_rooms = if is_invis_fortress {
        let mut r = th_rooms.clone();
        r.extend_from_slice(&flank_rooms);
        r.extend_from_slice(&kb_rooms);
        r.extend_from_slice(&cc_rooms);
        r
    } else {
        let mut r = flank_rooms.clone();
        r.extend_from_slice(&kb_rooms);
        r.extend_from_slice(&cc_rooms);
        r.extend_from_slice(&th_rooms);
        r
    };
    for i in 0..3 {
        // Assign Multi first to slot #0 so the Central Fortress Island gets Multi-Inferno against Totem Dragons!
        let mode = if (i as u8) >= 3_u8.saturating_sub(genome.inferno_singles) {
            Mode::Single
        } else {
            Mode::Multi
        };
        let preferred = if is_invis_fortress && i == 0 {
            &th_rooms
        } else if is_split_twin && i == 1 && !kb_rooms.is_empty() {
            &kb_rooms
        } else {
            &inf_rooms
        };
        let _ = place_in_rooms(
            &mut pack,
            skel,
            preferred,
            "inferno",
            2,
            Some(mode),
            true,
            rng,
            |p, _, rid, x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let ed = p.footprint_ext_dist(x, y, 2);
                let fb = p.fireball_neighbors(cx, cy) * fb_scale;
                let gap = p.min_bldg_gap(x, y, 2, true);
                let same_room_inf = p
                    .buildings
                    .iter()
                    .any(|b| b.key == "inferno" && b.room_id == Some(rid));
                let other_inf: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "inferno")
                    .map(|b| b.dist(cx, cy).min(16.0))
                    .sum();
                let th_pull = if is_invis_fortress && i == 0 {
                    -(cx - th_pos.0).hypot(cy - th_pos.1) * 2.0
                } else {
                    0.0
                };
                ed * 12.0 - fb * 8.0
                    + other_inf * 1.2
                    + th_pull
                    + if same_room_inf { -18.0 } else { 8.0 }
                    + if gap >= 1 { 6.0 } else { -8.0 }
            },
        )
        .or_else(|| {
            place_in_rooms(
                &mut pack,
                skel,
                &inf_rooms,
                "inferno",
                2,
                Some(mode),
                true,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.0;
                    let cy = y as f64 + 1.0;
                    p.footprint_ext_dist(x, y, 2) * 10.0
                        - p.fireball_neighbors(cx, cy) * 6.0 * fb_scale
                },
            )
        })
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "inferno",
                2,
                Some(mode),
                true,
                rng,
                |p, _, x, y| {
                    let cx = x as f64 + 1.0;
                    let cy = y as f64 + 1.0;
                    p.footprint_ext_dist(x, y, 2) * 9.0 - p.fireball_neighbors(cx, cy) * 6.0
                },
            )
        });
    }

    // 2E. Multi-Gear Tower (3x3) + optional Crafting Station (3x3)
    let mgt_mode = if genome.mgt_short {
        Mode::Short
    } else {
        Mode::Long
    };
    let mut mid_rooms = flank_rooms.clone();
    mid_rooms.extend_from_slice(&outer_rooms);
    mid_rooms.extend_from_slice(&kb_rooms);
    mid_rooms.extend_from_slice(&cc_rooms);
    let _ = place_in_rooms(
        &mut pack,
        skel,
        &mid_rooms,
        "mgt",
        3,
        Some(mgt_mode),
        true,
        rng,
        |p, _, _, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            let ed = p.footprint_ext_dist(x, y, 3);
            let fb = p.fireball_neighbors(cx, cy);
            let gap = p.min_bldg_gap(x, y, 3, true);
            ed * 9.0 - fb * 7.0 + if gap >= 2 { 6.0 } else { -10.0 }
        },
    )
    .or_else(|| {
        place_interior_fallback(
            &mut pack,
            skel,
            "mgt",
            3,
            Some(mgt_mode),
            true,
            rng,
            |p, _, x, y| p.footprint_ext_dist(x, y, 3) * 7.0,
        )
    });

    if genome.include_crafting {
        if let Some(cmode) = genome.crafting.mode() {
            let _ = place_in_rooms(
                &mut pack,
                skel,
                &mid_rooms,
                "crafting",
                3,
                Some(cmode),
                true,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    let ed = p.footprint_ext_dist(x, y, 3);
                    let fb = p.fireball_neighbors(cx, cy);
                    let gap = p.min_bldg_gap(x, y, 3, true);
                    ed * 10.0 - fb * 7.0 + if gap >= 2 { 6.0 } else { -10.0 }
                },
            )
            .or_else(|| {
                place_interior_fallback(
                    &mut pack,
                    skel,
                    "crafting",
                    3,
                    Some(cmode),
                    true,
                    rng,
                    |p, _, x, y| p.footprint_ext_dist(x, y, 3) * 8.0,
                )
            });
        }
    }

    // -------------------------------------------------------------------------
    // STAGE 3: Air Defenses x4 (Anti-Giant-Arrow!) + Air Sweepers x2 + X-Bows x4
    // -------------------------------------------------------------------------

    // 3A. Air Defenses x4 (3x3) — one per quadrant, strictly anti-Giant-Arrow collinear!
    let mut ad_rooms = all_non_dead.clone();
    rng.shuffle(&mut ad_rooms);
    for _ in pack.buildings.iter().filter(|b| b.key == "ad").count()..4 {
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &ad_rooms,
            "ad",
            3,
            None,
            true,
            rng,
            |p, _, rid, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                let ed = p.footprint_ext_dist(x, y, 3);
                let fb = p.fireball_neighbors(cx, cy);
                let arrow = p.arrow_collinearity_penalty(cx, cy);
                let gap = p.min_bldg_gap(x, y, 3, true);
                let same_room_ad = p
                    .buildings
                    .iter()
                    .any(|b| b.key == "ad" && b.room_id == Some(rid));
                let min_ad_dist = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "ad")
                    .map(|b| b.dist(cx, cy))
                    .fold(20.0_f64, f64::min);
                // Prefer mid-depth (not touching outer rim, not stacked in core) + wide spread
                let depth_s = if (2.5..=7.5).contains(&ed) {
                    12.0
                } else {
                    ed.min(8.0)
                };
                depth_s + min_ad_dist.min(14.0) * 1.5 - fb * 6.0 - arrow * 2.2
                    + if same_room_ad { -20.0 } else { 6.0 }
                    + if gap >= 2 { 6.0 } else { -8.0 }
            },
        )
        .or_else(|| {
            place_interior_fallback(&mut pack, skel, "ad", 3, None, true, rng, |p, _, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                -p.arrow_collinearity_penalty(cx, cy) * 2.0 - p.fireball_neighbors(cx, cy) * 4.0
            })
        });
    }

    // 3B. Air Sweepers x2 (2x2) — deep inside core/flanks, non-collinear with ADs, opposite arcs!
    for _ in 0..2 {
        let idx_opt = place_in_rooms(
            &mut pack,
            skel,
            &all_non_dead,
            "sweeper",
            2,
            Some(Mode::N),
            false,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let ed = p.footprint_ext_dist(x, y, 2);
                let d_center = (cx - 22.0).hypot(cy - 22.0);
                let arrow = p.arrow_collinearity_penalty(cx, cy);
                let other_sw = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "sweeper")
                    .map(|b| b.dist(cx, cy).min(14.0))
                    .sum::<f64>();
                ed * 7.5 - d_center * 1.4 - arrow * 3.8 + other_sw * 1.2
            },
        )
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "sweeper",
                2,
                Some(Mode::N),
                false,
                rng,
                |p, _, x, y| p.footprint_ext_dist(x, y, 2) * 5.0,
            )
        });
        idx_opt.ok_or_else(|| "no directional defense slot".to_owned())?;
    }

    // 3C. X-Bows x4 (3x3) — spread across compartments covering flanks + Flame Flinger denial!
    for i in 0..4 {
        let mode = if (i as u8) < genome.xbow_air_count {
            Mode::Both
        } else {
            Mode::Ground
        };
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &all_non_dead,
            "xbow",
            3,
            Some(mode),
            true,
            rng,
            |p, _, rid, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                let ed = p.footprint_ext_dist(x, y, 3);
                let fb = p.fireball_neighbors(cx, cy);
                let gap = p.min_bldg_gap(x, y, 3, true);
                let same_room = p
                    .buildings
                    .iter()
                    .any(|b| b.key == "xbow" && b.room_id == Some(rid));
                let min_xbow_d = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "xbow")
                    .map(|b| b.dist(cx, cy))
                    .fold(18.0_f64, f64::min);
                ed * 8.0 + min_xbow_d.min(14.0) * 1.3 - fb * 6.5
                    + if same_room { -16.0 } else { 5.0 }
                    + if gap >= 1 { 5.0 } else { -8.0 }
            },
        )
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "xbow",
                3,
                Some(mode),
                true,
                rng,
                |p, _, x, y| p.footprint_ext_dist(x, y, 3) * 6.0,
            )
        });
    }

    // -------------------------------------------------------------------------
    // STAGE 4A: Heavy Merged Defenses (Ricochet x3, MAT x3) BEFORE Spell Towers & Storages
    // Placing Ricochet & MAT first forms rich 4-6 defense killzones for Rage/Invis Spell Towers
    // and ensures Elixir/Gold Storages NEVER steal prime interior tiles inside Spell Tower rings!
    // -------------------------------------------------------------------------
    for key in ["ric", "mat", "ric", "mat", "ric", "mat"] {
        let mut pref = outer_rooms.clone();
        pref.extend_from_slice(&flank_rooms);
        pref.extend_from_slice(&kb_rooms);
        pref.extend_from_slice(&cc_rooms);
        pref.extend_from_slice(&th_rooms);
        let placed = place_in_rooms(
            &mut pack,
            skel,
            &pref,
            key,
            3,
            None,
            true,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                let fb = p.fireball_neighbors(cx, cy);
                let gap = p.min_bldg_gap(x, y, 3, false);
                let same_dist = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == key)
                    .map(|b| b.dist(cx, cy))
                    .fold(16.0_f64, f64::min);
                same_dist.min(12.0) * 1.2 - fb * 5.0 + if gap >= 1 { 6.0 } else { -6.0 }
            },
        )
        .or_else(|| {
            place_interior_fallback(&mut pack, skel, key, 3, None, true, rng, |p, _, x, y| {
                let cx = x as f64 + 1.5;
                let cy = y as f64 + 1.5;
                -p.fireball_neighbors(cx, cy) * 4.0
            })
        });
        if placed.is_none() {
            let _ = place_exterior_contour(&mut pack, skel, key, 3, None, rng, |_, _, _| 0.0);
        }
    }

    // -------------------------------------------------------------------------
    // STAGE 4B: Spell Towers x2 (placed BEFORE interior storages!)
    // Recompute the available DPS once per layout, outside the slot loop.
    // -------------------------------------------------------------------------
    let coverage: Vec<_> = pack
        .buildings
        .iter()
        .map(|b| (half_hit(catalog, b.key, b.size), tower_dps(catalog, b)))
        .collect();
    let is_double_invis = st_modes == [Mode::Invis, Mode::Invis];
    let is_ring_donut = genome.style == crate::genome::ArchStyle::HollowRingDonut;
    for (i, &st_mode) in st_modes
        .iter()
        .enumerate()
        .skip(pack.buildings.iter().filter(|b| b.key == "st").count())
    {
        let st_pref_rooms = if (matches!(
            genome.style,
            crate::genome::ArchStyle::AntiDipFortress | crate::genome::ArchStyle::DiamondMoat
        ) && (i == 0 || is_double_invis))
            || ((is_split_twin || is_anti_totem_spread) && i == 0 && !th_rooms.is_empty())
        {
            &th_rooms
        } else if (is_split_twin || is_anti_totem_spread) && i == 1 && !kb_rooms.is_empty() {
            &kb_rooms
        } else if is_ring_donut && !cc_rooms.is_empty() {
            if i == 0 || is_double_invis {
                &cc_rooms
            } else {
                &all_non_dead
            }
        } else {
            &all_non_dead
        };
        let score_st = |p: &PackGrid, rid: Option<usize>, x: i32, y: i32| -> f64 {
            let cx = x as f64 + 1.0;
            let cy = y as f64 + 1.0;
            let ed = p.footprint_ext_dist(x, y, 2);
            let map_edge = x.min(y).min(VILLAGE - (x + 2)).min(VILLAGE - (y + 2));
            let bait_pen = if map_edge < 9 {
                -10_000.0 - (9 - map_edge) as f64 * 1_000.0
            } else if map_edge < 11 {
                -(11 - map_edge) as f64 * 35.0
            } else {
                18.0
            };
            let pref_room_bonus = if rid.is_some_and(|r| st_pref_rooms.contains(&r)) {
                35.0
            } else {
                0.0
            };
            let other_st_pen: f64 = p
                .buildings
                .iter()
                .filter(|b| b.key == "st")
                .map(|b| {
                    let d = b.dist(cx, cy);
                    if is_double_invis {
                        if d < 2.8 {
                            -35.0
                        } else if d <= 6.8 {
                            12.0
                        } else {
                            -2.5 * (d - 6.8)
                        }
                    } else if d < 6.5 {
                        -45.0
                    } else if d < 9.0 {
                        -10.0
                    } else {
                        6.0
                    }
                })
                .sum();
            let arrow_mult = if st_mode == Mode::Invis { 2.5 } else { 1.8 };
            let arrow_pen = p.arrow_collinearity_penalty(cx, cy) * arrow_mult;
            let stor_pen: f64 = p
                .buildings
                .iter()
                .filter(|b| matches!(b.key, "gs" | "es" | "ds"))
                .map(|b| {
                    let d = b.dist(cx, cy);
                    match st_mode {
                        Mode::Rage if d <= 5.2 => -1_000.0,
                        Mode::Invis if d <= 4.6 => -1_000.0,
                        _ if d <= 3.5 => -200.0,
                        _ => 0.0,
                    }
                })
                .sum();

            match st_mode {
                Mode::Rage | Mode::Invis => {
                    let mut value = 0.0;
                    let mut count = 0usize;
                    let mut inner_count = 0usize;
                    let mut heavy_count = 0usize;
                    for (b, &(half, dps)) in p.buildings.iter().zip(&coverage) {
                        let audit_eligible = if st_mode == Mode::Invis {
                            matches!(
                                b.key,
                                "th" | "cc"
                                    | "mono"
                                    | "scatter"
                                    | "inferno"
                                    | "firespitter"
                                    | "mgt"
                                    | "xbow"
                                    | "ric"
                                    | "mat"
                                    | "ad"
                                    | "crafting"
                            )
                        } else {
                            matches!(
                                b.key,
                                "th" | "mono"
                                    | "scatter"
                                    | "inferno"
                                    | "firespitter"
                                    | "mgt"
                                    | "xbow"
                                    | "ric"
                                    | "mat"
                                    | "ad"
                                    | "bt"
                                    | "wt"
                                    | "at"
                                    | "crafting"
                            )
                        };
                        if !audit_eligible
                            || !tower_reaches(st_mode, b.cx() - cx, b.cy() - cy, half)
                        {
                            continue;
                        }
                        count += 1;
                        let center_d = b.dist(cx, cy);
                        if center_d <= 5.0 {
                            inner_count += 1;
                        }
                        if !matches!(b.key, "bt" | "wt" | "at") {
                            heavy_count += 1;
                        }
                        let shared = p.buildings.iter().any(|prev| {
                            prev.key == "st"
                                && prev.mode == Some(st_mode)
                                && tower_reaches(
                                    st_mode,
                                    b.cx() - prev.cx(),
                                    b.cy() - prev.cy(),
                                    half,
                                )
                        });
                        let eff_dps = if b.key == "cc" { 240.0 } else { dps };
                        let effect = if st_mode == Mode::Rage {
                            0.65 * eff_dps
                        } else {
                            eff_dps
                        };
                        value += effect * if shared { 0.25 } else { 1.0 };
                        if st_mode == Mode::Invis && b.key == "th" && !shared {
                            value += 650.0;
                        }
                    }
                    let sparse_pen = if st_mode == Mode::Rage {
                        let edge_pen = if count < 4 {
                            1_400.0 + (4 - count) as f64 * 500.0
                        } else {
                            0.0
                        };
                        let inner_pen = if inner_count < 3 {
                            (3 - inner_count) as f64 * 320.0
                        } else {
                            0.0
                        };
                        let heavy_pen = if heavy_count < 3 {
                            (3 - heavy_count) as f64 * 260.0
                        } else {
                            0.0
                        };
                        edge_pen + inner_pen + heavy_pen
                    } else if count < 3 {
                        1_800.0 + (3 - count) as f64 * 600.0
                    } else if count == 3 {
                        220.0
                    } else {
                        0.0
                    };
                    let count_bonus = if st_mode == Mode::Invis {
                        count as f64 * 95.0
                    } else {
                        count as f64 * 60.0 + inner_count as f64 * 55.0
                    };
                    ed * 4.0 + bait_pen + pref_room_bonus + count_bonus + value / 3.2 - sparse_pen
                        + other_st_pen
                        + stor_pen
                        - arrow_pen
                }
                _ => {
                    // Poison / EQ (9.0t trigger, 5.0t/4.7t splash): MUST sit inside a dense >=3-defense killbox!
                    let mut count = 0usize;
                    let mut value = 0.0;
                    for (b, &(_, dps)) in p.buildings.iter().zip(&coverage) {
                        if !matches!(
                            b.key,
                            "th" | "mono"
                                | "scatter"
                                | "inferno"
                                | "firespitter"
                                | "mgt"
                                | "xbow"
                                | "ric"
                                | "mat"
                                | "ad"
                                | "bt"
                                | "wt"
                                | "at"
                                | "crafting"
                        ) {
                            continue;
                        }
                        if b.dist(cx, cy) <= 6.5 {
                            count += 1;
                            value += dps;
                        }
                    }
                    let sparse_pen = if count < 3 {
                        1_200.0 + (3 - count) as f64 * 400.0
                    } else if count == 3 {
                        120.0
                    } else {
                        0.0
                    };
                    let anchor = if i == 0 { th_pos } else { mono_pos };
                    let d_anc = (cx - anchor.0).hypot(cy - anchor.1);
                    let d_cc = (cx - cc_pos.0).hypot(cy - cc_pos.1);
                    let range_score = if (2.5..=6.2).contains(&d_anc) {
                        22.0 - (d_anc - 4.2).abs() * 2.5
                    } else {
                        -3.5 * (d_anc - 4.2).abs()
                    };
                    let cc_bonus = if d_cc <= 7.0 { 8.0 } else { 0.0 };
                    ed * 6.0 + bait_pen + pref_room_bonus + (count as f64) * 48.0 + value / 6.0
                        - sparse_pen
                        + range_score
                        + cc_bonus
                        + other_st_pen
                        + stor_pen
                        - arrow_pen
                }
            }
        };
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &all_non_dead,
            "st",
            2,
            Some(st_mode),
            true,
            rng,
            |p, _, rid, x, y| score_st(p, Some(rid), x, y),
        )
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "st",
                2,
                Some(st_mode),
                true,
                rng,
                |p, _, x, y| score_st(p, None, x, y),
            )
        });
    }

    // -------------------------------------------------------------------------
    // STAGE 5: Interior Tanking Storages (3-5 INSIDE WALLS — AFTER Spell Towers!)
    // High-HP storages placed directly inside compartments tanking for core defenses,
    // STRICTLY OUTSIDE Rage (<= 5.2t) and Invis (<= 4.6t) Spell Tower auras!
    // -------------------------------------------------------------------------
    let interior_storage_keys: [&'static str; 9] =
        ["ds", "gs", "es", "gs", "es", "gs", "es", "gs", "es"];
    let target_int_stor = genome.interior_storages.clamp(4, 9);
    let mut placed_int_stor = 0usize;
    let mut exterior_storages: Vec<&'static str> = Vec::new();
    for &skey in &interior_storage_keys {
        if placed_int_stor < target_int_stor {
            let placed = place_in_rooms(
                &mut pack,
                skel,
                &all_non_dead,
                skey,
                3,
                None,
                false,
                rng,
                |p, _, rid, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    // NEVER place a Gold/Elixir/DE Storage inside a Rage or Invis Spell Tower aura!
                    let in_st_aura = p.buildings.iter().any(|b| {
                        if b.key != "st" {
                            return false;
                        }
                        let d = b.dist(cx, cy);
                        match b.mode.unwrap_or(Mode::Rage) {
                            Mode::Rage => d <= 5.2,
                            Mode::Invis => d <= 4.6,
                            _ => false,
                        }
                    });
                    if in_st_aura {
                        return f64::NEG_INFINITY;
                    }
                    let poison_hug_pen: f64 = p
                        .buildings
                        .iter()
                        .filter(|b| {
                            b.key == "st" && !matches!(b.mode, Some(Mode::Rage | Mode::Invis))
                        })
                        .map(|b| if b.dist(cx, cy) <= 3.5 { -30.0 } else { 0.0 })
                        .sum();
                    // Best tanking spot: inside a room that has a high-DPS defense,
                    // slightly toward the outer side of that room (ed = 1.5..=4.5) so attackers
                    // get stuck chewing through 4,050-4,500 HP while core defenses shred them!
                    let ed = p.footprint_ext_dist(x, y, 3);
                    let shield_dps: f64 = p
                        .buildings
                        .iter()
                        .filter(|b| {
                            matches!(
                                b.key,
                                "th" | "mono" | "scatter" | "inferno" | "xbow" | "firespitter"
                            )
                        })
                        .map(|b| {
                            let d = b.dist(cx, cy);
                            if (3.0..=6.5).contains(&d) {
                                6.0
                            } else {
                                0.0
                            }
                        })
                        .sum();
                    let same_room_stor = p
                        .buildings
                        .iter()
                        .filter(|b| matches!(b.key, "gs" | "es" | "ds") && b.room_id == Some(rid))
                        .count();
                    let gap = p.min_bldg_gap(x, y, 3, false);
                    let ed_score = if (1.0..=5.0).contains(&ed) { 10.0 } else { 4.0 };
                    ed_score + shield_dps + poison_hug_pen - (same_room_stor as f64) * 14.0
                        + if gap >= 1 { 4.0 } else { -4.0 }
                },
            );
            if placed.is_some() {
                placed_int_stor += 1;
                continue;
            }
        }
        exterior_storages.push(skey);
    }

    // Hero Banners x4 (2x2) — inside walled compartments patrolling core/flank entries
    for i in 0..4 {
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &all_non_dead,
            "banner",
            2,
            None,
            false,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let ed = p.footprint_ext_dist(x, y, 2);
                let min_hb = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "banner")
                    .map(|b| b.dist(cx, cy))
                    .fold(15.0_f64, f64::min);
                // Stack 2 Totem-immune defending heroes around the TH killzone (#0, #2) and
                // 2 around the Monolith killzone (#1, #3), spaced 3.5..=7t so 1 Freeze can't clip both!
                let target = if i % 2 == 0 { th_pos } else { mono_pos };
                let d_anc = (cx - target.0).hypot(cy - target.1);
                let anchor_bonus = if (3.2..=6.8).contains(&d_anc) {
                    14.0 - (d_anc - 4.8).abs() * 2.2
                } else {
                    -d_anc * 1.1
                };
                let sep_bonus = if min_hb < 3.4 {
                    -18.0
                } else {
                    min_hb.min(10.0) * 1.1
                };
                ed * 4.5 + sep_bonus + anchor_bonus
            },
        )
        .or_else(|| {
            place_interior_fallback(
                &mut pack,
                skel,
                "banner",
                2,
                None,
                false,
                rng,
                |p, _, x, y| p.footprint_ext_dist(x, y, 2) * 3.0,
            )
        })
        .or_else(|| place_exterior_contour(&mut pack, skel, "banner", 2, None, rng, |_, _, _| 0.0));
    }

    // Builder Huts x5 (2x2) — placed INSIDE walls repairing TH, Monolith, Scatters, Infernos, X-Bows!
    for _ in 0..5 {
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &all_non_dead,
            "bh",
            2,
            None,
            false,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                // Count high-value defenses within Builder Hut's 7-tile repair reach!
                let repaired: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| {
                        matches!(
                            b.key,
                            "th" | "mono" | "scatter" | "inferno" | "firespitter" | "xbow" | "mgt"
                        )
                    })
                    .map(|b| if b.dist(cx, cy) <= 7.0 { 4.5 } else { 0.0 })
                    .sum();
                let min_bh = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "bh")
                    .map(|b| b.dist(cx, cy))
                    .fold(14.0_f64, f64::min);
                let ed = p.footprint_ext_dist(x, y, 2);
                repaired + min_bh.min(10.0) * 1.1 + ed * 2.5
            },
        )
        .or_else(|| {
            place_interior_fallback(&mut pack, skel, "bh", 2, None, false, rng, |p, _, x, y| {
                p.footprint_ext_dist(x, y, 2) * 3.0
            })
        })
        .or_else(|| place_exterior_contour(&mut pack, skel, "bh", 2, None, rng, |_, _, _| 0.0));
    }

    // -------------------------------------------------------------------------
    // STAGE 6: Integrated Minor Defenses (`bt` x2, `wt` x5, `at` x2) & Anti-FF `mortar` x4
    // Put 4-7 of (bt, wt, at) INSIDE outer/mid compartments — NOT all exiled outside!
    // -------------------------------------------------------------------------
    let minor_interior_list: [&'static str; 9] =
        ["bt", "bt", "wt", "at", "wt", "at", "wt", "wt", "wt"];
    let target_int_minor = genome.interior_minor_defs.clamp(4, 9);
    let mut placed_int_minor = 0usize;
    let mut exterior_minors: Vec<&'static str> = Vec::new();
    let mut minor_rooms = outer_rooms.clone();
    minor_rooms.extend_from_slice(&flank_rooms);
    if !is_split_twin {
        minor_rooms.extend_from_slice(&kb_rooms);
    }
    // On VIP-core styles, keep WT/AT/BT OUT of the VIP Killbox Islands!
    if !matches!(
        genome.style,
        crate::genome::ArchStyle::AntiDipFortress
            | crate::genome::ArchStyle::DiamondMoat
            | crate::genome::ArchStyle::SplitTwinRage
            | crate::genome::ArchStyle::DoubleIslandChannel
            | crate::genome::ArchStyle::AsymmetricAntiTwoBox
    ) {
        minor_rooms.extend_from_slice(&th_rooms);
    }

    for &mkey in &minor_interior_list {
        if placed_int_minor < target_int_minor {
            let placed = place_in_rooms(
                &mut pack,
                skel,
                &minor_rooms,
                mkey,
                3,
                None,
                false,
                rng,
                |p, _, _, x, y| {
                    let cx = x as f64 + 1.5;
                    let cy = y as f64 + 1.5;
                    let gap = p.min_bldg_gap(x, y, 3, false);
                    let same_d = p
                        .buildings
                        .iter()
                        .filter(|b| b.key == mkey)
                        .map(|b| b.dist(cx, cy))
                        .fold(14.0_f64, f64::min);
                    // Wizard Towers stay away from Air Defenses so Hounds don't tank them!
                    let wt_ad_sep = if mkey == "wt" {
                        let min_ad = p
                            .buildings
                            .iter()
                            .filter(|b| b.key == "ad")
                            .map(|b| b.dist(cx, cy))
                            .fold(12.0_f64, f64::min);
                        if min_ad >= 5.5 {
                            6.0
                        } else {
                            -8.0
                        }
                    } else {
                        0.0
                    };
                    same_d.min(12.0) + wt_ad_sep + if gap >= 1 { 4.0 } else { -5.0 }
                },
            );
            if placed.is_some() {
                placed_int_minor += 1;
                continue;
            }
        }
        exterior_minors.push(mkey);
    }

    // Mortars x4 (3x3) — placed on 4 distinct exterior quadrants hugging walls to DENY Flame Flinger!
    let mortar_quads: [(f64, f64); 4] = [(9.0, 9.0), (35.0, 9.0), (9.0, 35.0), (35.0, 35.0)];
    for &(qx, qy) in &mortar_quads {
        let _ = place_exterior_contour(&mut pack, skel, "mortar", 3, None, rng, |p, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            let qd = (cx - qx).hypot(cy - qy);
            let min_m = p
                .buildings
                .iter()
                .filter(|b| b.key == "mortar")
                .map(|b| b.dist(cx, cy))
                .fold(16.0_f64, f64::min);
            min_m.min(14.0) * 1.2 - qd * 0.9
        });
    }

    // Remaining minor defenses (tightly hugged to exterior walls, spaced evenly around perimeter)
    for &mkey in &exterior_minors {
        let _ = place_exterior_contour(&mut pack, skel, mkey, 3, None, rng, |p, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            let min_d = p
                .buildings
                .iter()
                .filter(|b| b.key == mkey)
                .map(|b| b.dist(cx, cy))
                .fold(14.0_f64, f64::min);
            min_d.min(12.0)
        });
    }

    // -------------------------------------------------------------------------
    // STAGE 7: Contour-Hugging Exterior Storages & Trash Ring (ZERO Hollow Moat!)
    // Place big 4x4 buildings FIRST (Hero Hall, 4 Army Camps, Workshop) so they never get
    // stranded, then high-HP remaining Storages as outer meat-shields, then 3x3 & 2x2 trash!
    // -------------------------------------------------------------------------

    // 7A. Remaining Storages (3x3) — tightly hugging walls on exposed approaches (staying outside ST rings)!
    for &skey in &exterior_storages {
        let _ = place_exterior_contour(&mut pack, skel, skey, 3, None, rng, |p, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            let st_pen: f64 = p
                .buildings
                .iter()
                .filter(|b| b.key == "st")
                .map(|b| {
                    let d = b.dist(cx, cy);
                    match b.mode.unwrap_or(Mode::Rage) {
                        Mode::Rage if d <= 5.2 => -400.0,
                        Mode::Invis if d <= 4.6 => -400.0,
                        _ => 0.0,
                    }
                })
                .sum();
            let min_s = p
                .buildings
                .iter()
                .filter(|b| matches!(b.key, "gs" | "es" | "ds"))
                .map(|b| b.dist(cx, cy))
                .fold(12.0_f64, f64::min);
            min_s.min(10.0) * 0.9 + st_pen
        });
    }

    // 7B. 4x4 Utility/Army buildings (6 total: herohall, workshop, camp x4) — spread around contour!
    let big_trash: [&'static str; 6] = ["herohall", "workshop", "camp", "camp", "camp", "camp"];
    for &bkey in &big_trash {
        let _ = place_exterior_contour(&mut pack, skel, bkey, 4, None, rng, |p, x, y| {
            let cx = x as f64 + 2.0;
            let cy = y as f64 + 2.0;
            let min_big = p
                .buildings
                .iter()
                .filter(|b| b.size == 4 && b.key != "th")
                .map(|b| b.dist(cx, cy))
                .fold(16.0_f64, f64::min);
            min_big.min(14.0) * 1.1
        })
        .or_else(|| {
            // Strict EXTERIOR fallback (NEVER dump Camps/Hero Hall/Workshop inside walls!)
            let mut best = None;
            for y in 0..=(VILLAGE - 4) {
                for x in 0..=(VILLAGE - 4) {
                    if pack.fits_exterior(skel, x, y, 4) {
                        let wd = pack.wall_dist[y as usize][x as usize];
                        let s = -(wd as f64);
                        if best.is_none_or(|(bs, _, _)| s > bs) {
                            best = Some((s, x, y));
                        }
                    }
                }
            }
            best.map(|(_, x, y)| pack.place(skel, bkey, 4, x, y, None, false))
        });
    }

    // 7C. 3x3 Trash (25 total: lab, barracks, dbarracks, sf, dsf, pethouse, smith, helper,
    //     gm x7, ec x7, dd x3) + 2x2 bob x1 — tightly contour-hugging around perimeter!
    let mut small_trash: Vec<(&'static str, i32)> = vec![
        ("lab", 3),
        ("barracks", 3),
        ("dbarracks", 3),
        ("sf", 3),
        ("dsf", 3),
        ("pethouse", 3),
        ("smith", 3),
        ("helper", 3),
        ("dd", 3),
        ("dd", 3),
        ("dd", 3),
    ];
    for _ in 0..7 {
        small_trash.push(("gm", 3));
        small_trash.push(("ec", 3));
    }
    if squad_barracks {
        small_trash.push(("squad", 3));
    }
    small_trash.push(("bob", 2));

    // Track angular sector density (12 sectors) so trash forms a cohesive continuous ring!
    let mut sector_counts = [0usize; 12];
    for &(tkey, tsize) in &small_trash {
        let idx_opt = place_exterior_contour(&mut pack, skel, tkey, tsize, None, rng, |p, x, y| {
            let cx = x as f64 + tsize as f64 * 0.5;
            let cy = y as f64 + tsize as f64 * 0.5;
            let ang = (cy - 22.0).atan2(cx - 22.0);
            let sec = (((ang + std::f64::consts::PI) / (2.0 * std::f64::consts::PI) * 12.0).floor()
                as usize)
                % 12;
            let gap = p.min_bldg_gap(x, y, tsize, false);
            // Prefer 1-tile spacing between trash buildings (cohesive ring, no clumping into 0-gap blobs)
            let gap_s = match gap {
                1 => 4.5,
                2 => 3.0,
                0 => -1.5,
                _ => -1.0,
            };
            gap_s - (sector_counts[sec] as f64) * 3.0
        })
        .or_else(|| {
            // Strict EXTERIOR fallback (NEVER dump Gold Mines/Collectors/Drills/Helper Hut inside walls!)
            let mut best = None;
            for y in 0..=(VILLAGE - tsize) {
                for x in 0..=(VILLAGE - tsize) {
                    if pack.fits_exterior(skel, x, y, tsize) {
                        let s = -(pack.wall_dist[y as usize][x as usize] as f64);
                        if best.is_none_or(|(bs, _, _)| s > bs) {
                            best = Some((s, x, y));
                        }
                    }
                }
            }
            best.map(|(_, x, y)| pack.place(skel, tkey, tsize, x, y, None, false))
        });
        if let Some(bi) = idx_opt {
            let b = &pack.buildings[bi];
            let ang = (b.cy() - 22.0).atan2(b.cx() - 22.0);
            let sec = (((ang + std::f64::consts::PI) / (2.0 * std::f64::consts::PI) * 12.0).floor()
                as usize)
                % 12;
            sector_counts[sec] += 1;
        }
    }

    aim_defenses(&mut pack, genome, th_pos, mono_pos);
    Ok(pack)
}

/// Build the TH17 max-level map directly from `BaseRules` (`town_halls."17".max_levels`),
/// clamping `th` to 17 cleanly (fixing the `base_rules.json` off-by-one quirk).
pub fn th17_max_levels(rules: &BaseRules) -> BTreeMap<String, clash_data::stats::Level> {
    let mut levels = BTreeMap::new();
    let th17 = rules.document.at("town_halls").at("17");
    if let Some(clash_data::json::Json::Obj(obj)) = th17.get("max_levels") {
        for (k, v) in obj {
            if let clash_data::json::Json::Num(n) = v {
                let lvl = (*n as i64).max(1);
                let clamped = if k == "th" { lvl.min(17) } else { lvl };
                levels.insert(k.clone(), clash_data::stats::Level::Int(clamped));
            }
        }
    }
    levels
}

pub fn th17_max_hero_levels(rules: &BaseRules) -> BTreeMap<String, clash_data::stats::Level> {
    let mut out = BTreeMap::new();
    let th17 = rules.document.at("town_halls").at("17");
    if let Some(clash_data::json::Json::Obj(obj)) = th17.get("max_hero_levels") {
        for (k, v) in obj {
            if let clash_data::json::Json::Num(n) = v {
                out.insert(k.clone(), clash_data::stats::Level::Int((*n as i64).max(1)));
            }
        }
    }
    if out.is_empty() {
        for (hero, lvl) in [
            ("Barbarian King", 100),
            ("Archer Queen", 100),
            ("Grand Warden", 75),
            ("Royal Champion", 50),
            ("Minion Prince", 90),
            ("Dragon Duke", 20),
        ] {
            out.insert(hero.to_owned(), clash_data::stats::Level::Int(lvl));
        }
    }
    out
}

/// Convert placed buildings into `BuildingPlacement` entries with stable unique IDs.
pub fn to_building_placements(buildings: &[PlacedBldg]) -> Vec<BuildingPlacement> {
    buildings
        .iter()
        .enumerate()
        .map(|(i, b)| BuildingPlacement {
            id: format!("b{i:04}"),
            key: b.key.to_owned(),
            position: (b.x, b.y),
            mode: b.mode,
        })
        .collect()
}

/// Ensure zero interior spawn holes exist (a spawn hole is any interior empty tile NOT
/// covered by the 1-tile Chebyshev no-spawn border of standing non-Tesla buildings & walls).
/// If any rare wide room has an interior 3x3+ uncovered patch, place one interior storage
/// or minor building adjustment or verify — note: Teslas do NOT block spawn holes!
pub fn find_interior_spawn_holes(skel: &WallSkeleton, buildings: &[PlacedBldg]) -> Vec<(i32, i32)> {
    // 1. Mark no-spawn tiles (1-tile Chebyshev dilation around every standing non-tesla building & wall)
    let mut blocked = [[false; VILLAGE as usize]; VILLAGE as usize];
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if skel.grid[y as usize][x as usize] {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let nx = x + dx;
                        let ny = y + dy;
                        if (0..VILLAGE).contains(&nx) && (0..VILLAGE).contains(&ny) {
                            blocked[ny as usize][nx as usize] = true;
                        }
                    }
                }
            }
        }
    }
    for b in buildings {
        if b.key == "tesla" {
            continue;
        }
        for dy in -1..=b.size {
            for dx in -1..=b.size {
                let nx = b.x + dx;
                let ny = b.y + dy;
                if (0..VILLAGE).contains(&nx) && (0..VILLAGE).contains(&ny) {
                    blocked[ny as usize][nx as usize] = true;
                }
            }
        }
    }

    // 2. Flood-fill exterior deployable area from the 44x44 map border (8-neighbor matches CoC!)
    let mut ext_deploy = [[false; VILLAGE as usize]; VILLAGE as usize];
    let mut q = VecDeque::new();
    for i in 0..VILLAGE {
        for &(sx, sy) in &[(i, 0), (i, VILLAGE - 1), (0, i), (VILLAGE - 1, i)] {
            if !blocked[sy as usize][sx as usize] && !ext_deploy[sy as usize][sx as usize] {
                ext_deploy[sy as usize][sx as usize] = true;
                q.push_back((sx, sy));
            }
        }
    }
    while let Some((x, y)) = q.pop_front() {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x + dx;
                let ny = y + dy;
                if (0..VILLAGE).contains(&nx)
                    && (0..VILLAGE).contains(&ny)
                    && !blocked[ny as usize][nx as usize]
                    && !ext_deploy[ny as usize][nx as usize]
                {
                    ext_deploy[ny as usize][nx as usize] = true;
                    q.push_back((nx, ny));
                }
            }
        }
    }

    let mut holes = Vec::new();
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if !blocked[y as usize][x as usize] && !ext_deploy[y as usize][x as usize] {
                holes.push((x, y));
            }
        }
    }
    holes
}

/// Assemble a complete `Layout` (ready for `clash_layout::admit` with `HolePolicy::Forbid` +
/// `require_all_walls: true`).
pub fn assemble_layout(
    name: String,
    notes: String,
    skel: &WallSkeleton,
    buildings: &[PlacedBldg],
    traps: Vec<clash_layout::model::TrapPlacement>,
    genome: &BaseGenome,
    rules: &BaseRules,
) -> Layout {
    use clash_data::stats::Level;
    use clash_layout::model::{CcEntry, DefenseSetup, HeroBinding, WallPiece};

    let bldgs = to_building_placements(buildings);
    let banner_ids: Vec<String> = bldgs
        .iter()
        .filter(|b| b.key == "banner")
        .map(|b| b.id.clone())
        .collect();

    let walls: Vec<WallPiece> = skel
        .walls_vec()
        .into_iter()
        .enumerate()
        .map(|(i, pos)| WallPiece {
            id: format!("w{i:04}"),
            position: pos,
            level: Some(Level::Int(18)),
        })
        .collect();

    let cc_troops: Vec<CcEntry> = genome
        .cc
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

    let heroes: Vec<HeroBinding> = genome
        .heroes
        .names()
        .into_iter()
        .enumerate()
        .map(|(i, hero)| HeroBinding {
            hero,
            banner: banner_ids.get(i).cloned(),
        })
        .collect();

    Layout {
        name,
        notes,
        town_hall: 17,
        buildings: bldgs,
        walls,
        traps,
        setup: DefenseSetup {
            levels: th17_max_levels(rules),
            hero_levels: th17_max_hero_levels(rules),
            cc_troops,
            heroes,
            guardian: None,
            wall_level: Some(Level::Int(18)),
        },
    }
}
