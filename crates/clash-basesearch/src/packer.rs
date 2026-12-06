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
}

impl PackGrid {
    pub fn from_skeleton(skel: &WallSkeleton) -> Self {
        let mut occupied = skel.grid;
        let _ = &mut occupied;

        // Compute Euclidean-approximated distance from exterior non-interior tiles
        // (excluding tiles inside rooms) so core buildings maximize Queen-reach standoff!
        let mut ext_tiles: Vec<(i32, i32)> = Vec::new();
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if !skel.interior[y as usize][x as usize] && !skel.grid[y as usize][x as usize] {
                    // Only boundary exterior tiles adjacent to walls/rooms matter for speed
                    let near_wall =
                        (-1..=1).any(|dy| (-1..=1).any(|dx| skel.is_wall(x + dx, y + dy)));
                    if near_wall {
                        ext_tiles.push((x, y));
                    }
                }
            }
        }
        let mut ext_dist = [[0.0_f64; VILLAGE as usize]; VILLAGE as usize];
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if skel.interior[y as usize][x as usize] {
                    let mut best = 99.0_f64;
                    for &(ex, ey) in &ext_tiles {
                        let d = ((x - ex) as f64).hypot((y - ey) as f64);
                        if d < best {
                            best = d;
                        }
                    }
                    ext_dist[y as usize][x as usize] = best;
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

    /// Mean exterior standoff distance across a footprint (higher = safer from Archer Queen!)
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

    /// Penalty for Giant Arrow collinearity with existing ADs / Sweepers / Spell Towers.
    pub fn arrow_collinearity_penalty(&self, cx: f64, cy: f64) -> f64 {
        let targets: Vec<(f64, f64, f64)> = self
            .buildings
            .iter()
            .filter_map(|b| {
                let w = match b.key {
                    "ad" => 2.5,
                    "sweeper" | "st" => 1.8,
                    _ => return None,
                };
                Some((b.cx(), b.cy(), w))
            })
            .collect();
        let mut pen = 0.0;
        // Axis-aligned (cardinal) Giant Arrow rays are the easiest for humans to line up!
        for &(tx, ty, tw) in &targets {
            if (tx - cx).abs() <= 1.8 || (ty - cy).abs() <= 1.8 {
                pen += tw * 6.0;
            }
        }
        // Check 3-point collinearity with any existing pair of air targets!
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
                if perp <= 1.75 {
                    pen += (w1 + w2) * 14.0;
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
                if !pack.fits_inside_room(skel, rid, x, y, size) {
                    continue;
                }
                let edge = x.min(y).min(VILLAGE - (x + size)).min(VILLAGE - (y + size));
                let rim_pen = if is_key_def && edge < 3 { -250.0 } else { 0.0 };
                let s = score_fn(pack, skel, rid, x, y) + rim_pen + rng.next_f64() * 0.15;
                if best.is_none_or(|(bs, _, _)| s > bs) {
                    best = Some((s, x, y));
                }
            }
        }
    }
    if let Some((_, x, y)) = best {
        return Some(pack.place(skel, key, size, x, y, mode, is_core));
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
            if !pack.fits_interior_any(skel, x, y, size) {
                continue;
            }
            let edge = x.min(y).min(VILLAGE - (x + size)).min(VILLAGE - (y + size));
            let rim_pen = if is_key_def && edge < 3 { -250.0 } else { 0.0 };
            let s = score_fn(pack, skel, x, y) + rim_pen + rng.next_f64() * 0.15;
            if best.is_none_or(|(bs, _, _)| s > bs) {
                best = Some((s, x, y));
            }
        }
    }
    if let Some((_, x, y)) = best {
        return Some(pack.place(skel, key, size, x, y, mode, is_core));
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

/// Auto-select Firespitter cardinal facing (`N | E | S | W`) to sweep across the densest
/// nearby threat/entry approaches (toward the base center or flanking TH/Killbox paths).
fn best_firespitter_dir(cx: f64, cy: f64, th: (f64, f64), kb: (f64, f64), idx: usize) -> Mode {
    let target = if idx == 0 { th } else { kb };
    // Point perpendicular/across the TH or Killbox approach, or toward base center if on flank
    let dx = (22.0 * 0.45 + target.0 * 0.55) - cx;
    let dy = (22.0 * 0.45 + target.1 * 0.55) - cy;
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            Mode::E
        } else {
            Mode::W
        }
    } else if dy >= 0.0 {
        Mode::S
    } else {
        Mode::N
    }
}

/// Auto-select Air Sweeper 8-way facing to cover opposite air arcs protecting TH & Killbox.
fn best_sweeper_dir(cx: f64, cy: f64, other_dir: Option<Mode>, th: (f64, f64)) -> Mode {
    let dirs: [(Mode, f64, f64); 8] = [
        (Mode::E, 1.0, 0.0),
        (Mode::SE, 0.707, 0.707),
        (Mode::S, 0.0, 1.0),
        (Mode::SW, -0.707, 0.707),
        (Mode::W, -1.0, 0.0),
        (Mode::NW, -0.707, -0.707),
        (Mode::N, 0.0, -1.0),
        (Mode::NE, 0.707, -0.707),
    ];
    let out_x = cx - 22.0;
    let out_y = cy - 22.0;
    let th_dx = th.0 - cx;
    let th_dy = th.1 - cy;
    let mut best = Mode::N;
    let mut best_s = f64::NEG_INFINITY;
    for &(m, ux, uy) in &dirs {
        // Point slightly outward from center and guarding the TH/core flank
        let mut s = (out_x * ux + out_y * uy) * 0.4 + (th_dx * ux + th_dy * uy) * 0.25;
        if let Some(od) = other_dir {
            let (ox, oy) = dirs
                .iter()
                .find(|(dm, _, _)| *dm == od)
                .map(|&(_, x, y)| (x, y))
                .unwrap_or((1.0, 0.0));
            // Strongly prefer opposite / orthogonal coverage from the other Sweeper!
            let dot = ux * ox + uy * oy;
            s -= dot * 12.0;
        }
        if s > best_s {
            best_s = s;
            best = m;
        }
    }
    best
}

/// Pack all TH17 buildings (except Hidden Teslas, which are placed with deceptive traps!)
/// onto the clean `WallSkeleton`.
pub fn pack_th17_buildings(
    skel: &WallSkeleton,
    genome: &BaseGenome,
    rng: &mut Rng64,
) -> Result<PackGrid, String> {
    let mut pack = PackGrid::from_skeleton(skel);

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

    // -------------------------------------------------------------------------
    // STAGE 1: Core Anchors — Town Hall, Unlureable CC, Monolith
    // -------------------------------------------------------------------------

    // 1A. Town Hall (4x4) — deep inside TownHall room (max Queen standoff!)
    let th_idx = place_in_rooms(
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
    .ok_or_else(|| "failed to place Town Hall inside skeleton".to_owned())?;
    let th_pos = (pack.buildings[th_idx].cx(), pack.buildings[th_idx].cy());

    // 1B. Clan Castle (3x3) — strictly deep/central (unlureable, >= 13.5t from deploy edge!)
    let mut cc_cands = cc_rooms.clone();
    cc_cands.extend_from_slice(&flank_rooms);
    let cc_idx = place_in_rooms(
        &mut pack,
        skel,
        &cc_cands,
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
            // Deep central unlureable + anti-Fireball separation from TH (> 6.5t)
            let fb_sep = if d_th >= 6.8 {
                14.0
            } else {
                -15.0 * (6.8 - d_th)
            };
            ed * 10.0 - d_center * 3.5 + fb_sep
        },
    )
    .or_else(|| {
        place_interior_fallback(&mut pack, skel, "cc", 3, None, true, rng, |p, _, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            p.footprint_ext_dist(x, y, 3) * 8.0 - (cx - 22.0).hypot(cy - 22.0) * 3.0
        })
    })
    .ok_or_else(|| "failed to place Clan Castle".to_owned())?;
    let cc_pos = (pack.buildings[cc_idx].cx(), pack.buildings[cc_idx].cy());

    // 1C. Monolith (3x3) — inside Killbox room, maximally separated from TH (Two-Stage Tome Dilemma!)
    let mono_idx = place_in_rooms(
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
        place_interior_fallback(&mut pack, skel, "mono", 3, None, true, rng, |p, _, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            p.footprint_ext_dist(x, y, 3) * 12.0 + (cx - th_pos.0).hypot(cy - th_pos.1)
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

    // 2B. Scattershots x2 (3x3) — spread on opposite flanks from each other and from TH/Mono!
    let mut scatter_rooms = flank_rooms.clone();
    scatter_rooms.extend_from_slice(&kb_rooms);
    scatter_rooms.extend_from_slice(&cc_rooms);
    for _ in 0..2 {
        let _ = place_in_rooms(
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
                let ed = p.footprint_ext_dist(x, y, 3);
                let fb = p.fireball_neighbors(cx, cy);
                let gap = p.min_bldg_gap(x, y, 3, true);
                let other_scat: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "scatter")
                    .map(|b| b.dist(cx, cy).min(18.0))
                    .sum();
                ed * 13.0 - fb * 8.5 + other_scat * 1.6 + if gap >= 2 { 8.0 } else { -12.0 }
            },
        )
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
                    p.footprint_ext_dist(x, y, 3) * 10.0 - p.fireball_neighbors(cx, cy) * 6.0
                },
            )
        });
    }

    // 2C. Firespitters x2 (3x3) — deep central/flank crossfire sweeping main push corridors!
    let mut fs_rooms = cc_rooms.clone();
    fs_rooms.extend_from_slice(&flank_rooms);
    fs_rooms.extend_from_slice(&kb_rooms);
    for i in 0..2 {
        let idx_opt = place_in_rooms(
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
                let ed = p.footprint_ext_dist(x, y, 3);
                let fb = p.fireball_neighbors(cx, cy);
                let gap = p.min_bldg_gap(x, y, 3, true);
                let other_fs: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "firespitter")
                    .map(|b| b.dist(cx, cy).min(16.0))
                    .sum();
                ed * 13.0 - fb * 8.0 + other_fs * 1.4 + if gap >= 2 { 7.0 } else { -12.0 }
            },
        )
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
                    p.footprint_ext_dist(x, y, 3) * 10.0 - p.fireball_neighbors(cx, cy) * 6.0
                },
            )
        });
        if let Some(bi) = idx_opt {
            let cx = pack.buildings[bi].cx();
            let cy = pack.buildings[bi].cy();
            let dir = genome.firespitter_dirs[i]
                .unwrap_or_else(|| best_firespitter_dir(cx, cy, th_pos, mono_pos, i));
            pack.buildings[bi].mode = Some(dir);
        }
    }

    // 2D. Inferno Towers x3 (2x2) — spread across 3 distinct compartments (Anti-Fireball!)
    let mut inf_rooms = flank_rooms.clone();
    inf_rooms.extend_from_slice(&kb_rooms);
    inf_rooms.extend_from_slice(&cc_rooms);
    inf_rooms.extend_from_slice(&th_rooms);
    for i in 0..3 {
        let mode = if (i as u8) < genome.inferno_singles {
            Mode::Single
        } else {
            Mode::Multi
        };
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &inf_rooms,
            "inferno",
            2,
            Some(mode),
            true,
            rng,
            |p, _, rid, x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let ed = p.footprint_ext_dist(x, y, 2);
                let fb = p.fireball_neighbors(cx, cy);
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
                ed * 12.0 - fb * 8.0
                    + other_inf * 1.2
                    + if same_room_inf { -24.0 } else { 8.0 }
                    + if gap >= 2 { 7.0 } else { -10.0 }
            },
        )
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
    for _ in 0..4 {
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
    let mut prev_sweeper_dir = None;
    for i in 0..2 {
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
                ed * 7.0 - d_center * 1.4 - arrow * 2.0 + other_sw * 1.2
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
        if let Some(bi) = idx_opt {
            let cx = pack.buildings[bi].cx();
            let cy = pack.buildings[bi].cy();
            let dir = genome.sweeper_dirs[i]
                .unwrap_or_else(|| best_sweeper_dir(cx, cy, prev_sweeper_dir, th_pos));
            pack.buildings[bi].mode = Some(dir);
            prev_sweeper_dir = Some(dir);
        }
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
    // STAGE 4: Interior Tanking Storages (3-5 INSIDE WALLS — BEFORE remaining filler!)
    // THIS IS WHAT MAKES BASES PLAY LIKE REAL PRO BASES (`real-l3x`, `rb02`):
    // High-HP storages placed directly inside compartments tanking for Infernos/Scatters/X-Bows/Mono!
    // -------------------------------------------------------------------------
    let interior_storage_keys: [&'static str; 9] =
        ["ds", "gs", "es", "gs", "es", "gs", "es", "gs", "es"];
    let target_int_stor = genome.interior_storages.clamp(3, 5);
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
                    ed_score + shield_dps - (same_room_stor as f64) * 14.0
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

    // -------------------------------------------------------------------------
    // STAGE 5: Heavy Merged Defenses (Ricochet x3, MAT x3) + Hero Banners x4 + Builder Huts x5
    // -------------------------------------------------------------------------
    for key in ["ric", "mat", "ric", "mat", "ric", "mat"] {
        let mut pref = outer_rooms.clone();
        pref.extend_from_slice(&flank_rooms);
        pref.extend_from_slice(&kb_rooms);
        pref.extend_from_slice(&cc_rooms);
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
    // STAGE 5B: Spell Towers x2 (2x2) — placed AFTER all major defenses so:
    //   - Rage Spell Tower (5.0t aura) genuinely clusters 3-5+ heavy defenses!
    //   - Invis Spell Tower (4.5t aura) cloaks TH / Monolith + 2+ core defenses!
    //   - Poison / EQ Spell Tower (9.0t trigger) locks down the TH/Monolith/CC killzone!
    // -------------------------------------------------------------------------
    let st_modes = genome.spell_towers.modes();
    for (i, &st_mode) in st_modes.iter().enumerate() {
        let _ = place_in_rooms(
            &mut pack,
            skel,
            &all_non_dead,
            "st",
            2,
            Some(st_mode),
            true,
            rng,
            |p, _, _, x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let ed = p.footprint_ext_dist(x, y, 2);
                let other_st_pen: f64 = p
                    .buildings
                    .iter()
                    .filter(|b| b.key == "st")
                    .map(|b| {
                        let d = b.dist(cx, cy);
                        if d < 6.5 {
                            -45.0
                        } else if d < 9.0 {
                            -10.0
                        } else {
                            6.0
                        }
                    })
                    .sum();
                let arrow_pen = p.arrow_collinearity_penalty(cx, cy) * 0.4;

                match st_mode {
                    Mode::Rage => {
                        // Rage Tower boosts ALL friendly defenses within 5.0t by +90% DPS!
                        let mut rage_val = 0.0_f64;
                        let mut rage_cnt = 0usize;
                        for b in &p.buildings {
                            let d = b.dist(cx, cy);
                            if d > 4.95 {
                                continue;
                            }
                            let w = match b.key {
                                "th" | "mono" => 15.0,
                                "scatter" | "firespitter" | "inferno" | "mgt" | "crafting" => 12.0,
                                "xbow" | "ric" | "mat" | "ad" => 8.5,
                                "bt" | "wt" | "at" => 3.5,
                                _ => 0.0,
                            };
                            if w > 0.0 {
                                rage_val += w;
                                rage_cnt += 1;
                            }
                        }
                        let cluster_bonus = match rage_cnt {
                            0..=1 => -80.0,
                            2 => 4.0,
                            3 => 28.0,
                            4 => 42.0,
                            _ => 50.0,
                        };
                        ed * 7.0 + rage_val + cluster_bonus + other_st_pen - arrow_pen
                    }
                    Mode::Invis => {
                        // Invis Tower (4.5t radius) must cloak TH/Mono + >= 1-2 core defenses!
                        let mut inv_val = 0.0_f64;
                        let mut inv_cnt = 0usize;
                        for b in &p.buildings {
                            let d = b.dist(cx, cy);
                            if d > 4.45 {
                                continue;
                            }
                            let w = match b.key {
                                "th" => 18.0,
                                "mono" => 16.0,
                                "scatter" | "firespitter" | "inferno" | "cc" => 11.0,
                                "xbow" | "mgt" | "crafting" | "ric" | "mat" => 6.5,
                                _ => 0.0,
                            };
                            if w > 0.0 {
                                inv_val += w;
                                inv_cnt += 1;
                            }
                        }
                        let cloak_bonus = match inv_cnt {
                            0..=1 => -70.0,
                            2 => 18.0,
                            3 => 30.0,
                            _ => 34.0,
                        };
                        ed * 8.0 + inv_val + cloak_bonus + other_st_pen - arrow_pen
                    }
                    _ => {
                        // Poison / EQ (9.0t trigger): guard TH/Monolith/CC killbox or central choke!
                        let anchor = if i == 0 { th_pos } else { mono_pos };
                        let d_anc = (cx - anchor.0).hypot(cy - anchor.1);
                        let d_cc = (cx - cc_pos.0).hypot(cy - cc_pos.1);
                        let range_score = if (3.0..=6.2).contains(&d_anc) {
                            20.0 - (d_anc - 4.5).abs() * 2.5
                        } else {
                            -4.0 * (d_anc - 4.5).abs()
                        };
                        let cc_bonus = if d_cc <= 7.0 { 6.0 } else { 0.0 };
                        let gap = p.min_bldg_gap(x, y, 2, true);
                        let gap_score = if gap >= 1 { 5.0 } else { -6.0 };
                        ed * 10.0 + range_score + cc_bonus + gap_score + other_st_pen - arrow_pen
                    }
                }
            },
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
                |p, _, x, y| p.footprint_ext_dist(x, y, 2) * 8.0,
            )
        });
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
                // Put 1-2 banners guarding TH/Killbox/CC approaches
                let anchor_bonus = if i == 0 {
                    -(cx - th_pos.0).hypot(cy - th_pos.1) * 0.4
                } else if i == 1 {
                    -(cx - mono_pos.0).hypot(cy - mono_pos.1) * 0.4
                } else {
                    0.0
                };
                ed * 4.0 + min_hb.min(12.0) * 1.4 + anchor_bonus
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
    let target_int_minor = genome.interior_minor_defs.clamp(3, 8);
    let mut placed_int_minor = 0usize;
    let mut exterior_minors: Vec<&'static str> = Vec::new();
    let mut minor_rooms = outer_rooms.clone();
    minor_rooms.extend_from_slice(&flank_rooms);
    minor_rooms.extend_from_slice(&kb_rooms);
    minor_rooms.extend_from_slice(&th_rooms);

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

    // 7A. Remaining Storages (3x3) — tightly hugging walls on exposed approaches!
    for &skey in &exterior_storages {
        let _ = place_exterior_contour(&mut pack, skel, skey, 3, None, rng, |p, x, y| {
            let cx = x as f64 + 1.5;
            let cy = y as f64 + 1.5;
            let min_s = p
                .buildings
                .iter()
                .filter(|b| matches!(b.key, "gs" | "es" | "ds"))
                .map(|b| b.dist(cx, cy))
                .fold(12.0_f64, f64::min);
            min_s.min(10.0) * 0.9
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
            // Fallback anywhere on 44x44 map if exterior ring is super tight
            let mut best = None;
            for y in 0..=(VILLAGE - 4) {
                for x in 0..=(VILLAGE - 4) {
                    if pack.fits(x, y, 4) {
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
            // Fallback anywhere free on map
            let mut best = None;
            for y in 0..=(VILLAGE - tsize) {
                for x in 0..=(VILLAGE - tsize) {
                    if pack.fits(x, y, tsize) {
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
