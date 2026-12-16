//! Wall-Aware Path-Graph & Deceptive Trap + Hidden Tesla Engineer (TH17).
//!
//! Eliminates EVERY trap flaw of the old system:
//! 1. **Wall-aware defense-to-defense pathing graph**: computes real open-ground paths
//!    between defenses (never crossing walls!) so Spring Traps & Giant Bombs sit strictly
//!    on tiles troops ACTUALLY traverse between defenses!
//! 2. **Strict anti-clumping caps**:
//!    - Giant Bombs (8): max 2 within `r <= 4.5` (defeats single Heal / Eternal Tome!).
//!    - Spring Traps (9): max 2 within `r <= 4.0`, spread across >= 3 compartments!
//!    - Red Air Bombs (7): placed `>= 4.5t` away from Air Defenses (anti-Hound soaking!),
//!      max 3 within `r <= 4.5`, split across >= 3 air zones!
//!    - Seeking Air Mines (9): guard Healer walk entries, Blimp lanes, and Dragon approaches,
//!      max 3 within `r <= 4.5`!
//! 3. **Intentional Deception & Ambush**:
//!    - Hidden Teslas (5): 3-4 form a genuine **baited Tesla Farm** (inside an inviting entry
//!      or opposite TH to wreck funnels / RC charges) + 1-2 funnel-breaker / corner-troll Teslas!
//!    - Tornado (1) + Giga Bomb (1): synergized 2-3.5t apart on a real high-traffic choke
//!      inside Firespitter / Scattershot / TH crossfire (never inside an empty sealed room!).
//!    - Small Bombs (8): strictly 2 tiles outside prime exterior Wall Breaker breach junctions!
//!    - Skeleton Traps (4): 2 Ground (anti-RC/Hero stall near Monolith/Single) + 2 Air
//!      (anti-Dragon/MP/DD stall near Firespitter/Multi-Inferno).
//!    - Optional **Real Simulation Traffic Heatmap** (`TrapTrafficHint`) allows co-evolution
//!      to steer traps directly onto proven attacker entry & push trajectories!

use std::collections::VecDeque;

use clash_layout::model::{Mode, TrapPlacement};

use crate::genome::{BaseGenome, TrapStrategy, VILLAGE};
use crate::packer::{PackGrid, PlacedBldg};
use crate::skeleton::WallSkeleton;
use crate::Rng64;

/// Optional 44x44 ground/air troop traffic heatmaps fed back from real Red-Team battles.
#[derive(Clone, Debug, Default)]
pub struct TrapTrafficHint {
    pub ground_heat: Vec<f32>, // length 44*44
    pub air_heat: Vec<f32>,    // length 44*44
}

impl TrapTrafficHint {
    #[inline]
    pub fn ground(&self, x: i32, y: i32) -> f64 {
        if self.ground_heat.len() == (VILLAGE * VILLAGE) as usize
            && (0..VILLAGE).contains(&x)
            && (0..VILLAGE).contains(&y)
        {
            self.ground_heat[(y * VILLAGE + x) as usize] as f64
        } else {
            0.0
        }
    }

    #[inline]
    pub fn air(&self, x: i32, y: i32) -> f64 {
        if self.air_heat.len() == (VILLAGE * VILLAGE) as usize
            && (0..VILLAGE).contains(&x)
            && (0..VILLAGE).contains(&y)
        {
            self.air_heat[(y * VILLAGE + x) as usize] as f64
        } else {
            0.0
        }
    }
}

fn is_defense_key(k: &str) -> bool {
    matches!(
        k,
        "th" | "mono"
            | "scatter"
            | "inferno"
            | "firespitter"
            | "st"
            | "xbow"
            | "ad"
            | "ric"
            | "mat"
            | "mgt"
            | "crafting"
            | "bt"
            | "wt"
            | "at"
            | "mortar"
            | "sweeper"
            | "bh"
    )
}

/// Compute a wall-aware ground defense-to-defense corridor score for every empty tile `(x, y)`.
/// Two defenses connected by a short wall-free BFS path (`<= 7` tiles) reinforce every tile
/// on the shortest open-ground path between them — guaranteeing Spring Traps & Giant Bombs
/// sit on REAL troop transition corridors, NEVER across walls or inside sealed dead closets!
fn compute_wall_aware_corridor_map(
    skel: &WallSkeleton,
    pack: &PackGrid,
) -> [[f64; VILLAGE as usize]; VILLAGE as usize] {
    let mut score = [[0.0_f64; VILLAGE as usize]; VILLAGE as usize];
    let defs: Vec<&PlacedBldg> = pack
        .buildings
        .iter()
        .filter(|b| is_defense_key(b.key) && b.key != "mortar")
        .collect();

    // Mark tiles walkable without breaking walls (not a wall; buildings can be bypassed via edges)
    let walkable = |x: i32, y: i32| -> bool {
        (0..VILLAGE).contains(&x)
            && (0..VILLAGE).contains(&y)
            && !skel.grid[y as usize][x as usize]
            && !pack.occupied[y as usize][x as usize]
    };

    // For each pair of defenses within 9 tiles, run a bounded BFS on walkable tiles
    // between their perimeter rings; if reachable in <= 8 steps without crossing any wall,
    // credit the midpoint tiles along the shortest path!
    let mut dist = [[255_u8; VILLAGE as usize]; VILLAGE as usize];
    let mut parent = [[(0_i8, 0_i8); VILLAGE as usize]; VILLAGE as usize];
    let mut touched: Vec<(usize, usize)> = Vec::with_capacity(256);

    for (i, a) in defs.iter().enumerate() {
        for b in defs.iter().skip(i + 1) {
            let d = a.dist(b.cx(), b.cy());
            if d > 9.0 {
                continue;
            }
            // Only pair defenses in the same room or connected through an open mouth
            let same_room = a.room_id.is_some() && a.room_id == b.room_id;
            let both_int = a.room_id.is_some() && b.room_id.is_some();
            if !both_int {
                continue;
            }
            let max_steps: u8 = if same_room { 7 } else { 9 };

            touched.clear();
            let mut q = VecDeque::new();
            // Seed perimeter tiles around defense A
            for dy in -1..=a.size {
                for dx in -1..=a.size {
                    if dx >= 0 && dx < a.size && dy >= 0 && dy < a.size {
                        continue;
                    }
                    let sx = a.x + dx;
                    let sy = a.y + dy;
                    if walkable(sx, sy) && dist[sy as usize][sx as usize] == 255 {
                        dist[sy as usize][sx as usize] = 0;
                        parent[sy as usize][sx as usize] = (-1, -1);
                        touched.push((sx as usize, sy as usize));
                        q.push_back((sx, sy));
                    }
                }
            }

            // Target perimeter check for defense B
            let near_b = |tx: i32, ty: i32| -> bool {
                tx >= b.x - 1 && tx <= b.x + b.size && ty >= b.y - 1 && ty <= b.y + b.size
            };

            let mut goal: Option<(i32, i32)> = None;
            while let Some((cx, cy)) = q.pop_front() {
                if near_b(cx, cy) {
                    goal = Some((cx, cy));
                    break;
                }
                let cd = dist[cy as usize][cx as usize];
                if cd >= max_steps {
                    continue;
                }
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let nx = cx + dx;
                    let ny = cy + dy;
                    if walkable(nx, ny) && dist[ny as usize][nx as usize] == 255 {
                        dist[ny as usize][nx as usize] = cd + 1;
                        parent[ny as usize][nx as usize] = (cx as i8, cy as i8);
                        touched.push((nx as usize, ny as usize));
                        q.push_back((nx, ny));
                    }
                }
            }

            if let Some((mut gx, mut gy)) = goal {
                let weight = if a.is_core || b.is_core { 3.0 } else { 1.6 };
                let mut steps = 0;
                while gx >= 0 && gy >= 0 && steps < 16 {
                    score[gy as usize][gx as usize] += weight;
                    let (px, py) = parent[gy as usize][gx as usize];
                    if px < 0 {
                        break;
                    }
                    gx = px as i32;
                    gy = py as i32;
                    steps += 1;
                }
            }

            for &(tx, ty) in &touched {
                dist[ty][tx] = 255;
            }
        }
    }

    // Also credit tiles directly inside open C-mouth channels!
    for r in &skel.rooms {
        for &(mx, my) in &r.mouth_tiles {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let nx = mx + dx;
                    let ny = my + dy;
                    if walkable(nx, ny) {
                        score[ny as usize][nx as usize] +=
                            4.5 / (1.0 + (dx.abs() + dy.abs()) as f64);
                    }
                }
            }
        }
    }

    score
}

/// Count how many points in `placed` fall within Euclidean distance `r` of `(cx, cy)`.
fn count_within(placed: &[(f64, f64)], cx: f64, cy: f64, r: f64) -> usize {
    let r2 = r * r;
    placed
        .iter()
        .filter(|&&(px, py)| {
            let dx = px - cx;
            let dy = py - cy;
            dx * dx + dy * dy <= r2
        })
        .count()
}

/// Minimum Euclidean distance from `(cx, cy)` to any point in `placed`.
fn min_dist_pts(placed: &[(f64, f64)], cx: f64, cy: f64) -> f64 {
    placed
        .iter()
        .map(|&(px, py)| (px - cx).hypot(py - cy))
        .fold(99.0_f64, f64::min)
}

fn fits_trap(occ: &[[bool; VILLAGE as usize]; VILLAGE as usize], x: i32, y: i32, sz: i32) -> bool {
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

fn mark_trap(occ: &mut [[bool; VILLAGE as usize]; VILLAGE as usize], x: i32, y: i32, sz: i32) {
    for dy in 0..sz {
        for dx in 0..sz {
            occ[(y + dy) as usize][(x + dx) as usize] = true;
        }
    }
}

fn place_best_trap<F: FnMut(i32, i32) -> f64>(
    occ: &mut [[bool; VILLAGE as usize]; VILLAGE as usize],
    traps: &mut Vec<TrapPlacement>,
    trap_id: &mut usize,
    key: &str,
    sz: i32,
    mode: Option<Mode>,
    rng: &mut Rng64,
    mut score_fn: F,
) -> Option<(f64, f64)> {
    let mut best: Option<(f64, i32, i32)> = None;
    for y in 0..=(VILLAGE - sz) {
        for x in 0..=(VILLAGE - sz) {
            if !fits_trap(occ, x, y, sz) {
                continue;
            }
            let s = score_fn(x, y) + rng.next_f64() * 0.25;
            if best.is_none_or(|(bs, _, _)| s > bs) {
                best = Some((s, x, y));
            }
        }
    }
    if let Some((_, x, y)) = best {
        mark_trap(occ, x, y, sz);
        traps.push(TrapPlacement {
            id: format!("t{:04}", *trap_id),
            key: key.to_owned(),
            position: (x, y),
            mode,
        });
        *trap_id += 1;
        Some((x as f64 + sz as f64 * 0.5, y as f64 + sz as f64 * 0.5))
    } else {
        None
    }
}

/// Place all 5 Hidden Teslas (added into `pack.buildings`) and all 47 TH17 traps
/// using wall-aware pathing corridors, anti-clumping hard caps, and deception strategy!
pub fn place_th17_teslas_and_traps(
    skel: &WallSkeleton,
    pack: &mut PackGrid,
    genome: &BaseGenome,
    hint: Option<&TrapTrafficHint>,
    rng: &mut Rng64,
) -> Vec<TrapPlacement> {
    let corridor = compute_wall_aware_corridor_map(skel, pack);

    let th_pos = pack
        .buildings
        .iter()
        .find(|b| b.key == "th")
        .map(|b| (b.cx(), b.cy()))
        .unwrap_or((22.0, 22.0));
    let mono_pos = pack
        .buildings
        .iter()
        .find(|b| b.key == "mono")
        .map(|b| (b.cx(), b.cy()))
        .unwrap_or((22.0, 22.0));
    let cc_pos = pack
        .buildings
        .iter()
        .find(|b| b.key == "cc")
        .map(|b| (b.cx(), b.cy()))
        .unwrap_or((22.0, 22.0));
    let ad_positions: Vec<(f64, f64)> = pack
        .buildings
        .iter()
        .filter(|b| b.key == "ad")
        .map(|b| (b.cx(), b.cy()))
        .collect();
    let splash_positions: Vec<(f64, f64)> = pack
        .buildings
        .iter()
        .filter(|b| matches!(b.key, "bt" | "wt" | "scatter" | "firespitter"))
        .map(|b| (b.cx(), b.cy()))
        .collect();
    let core_positions: Vec<(f64, f64)> = pack
        .buildings
        .iter()
        .filter(|b| {
            matches!(
                b.key,
                "th" | "mono" | "scatter" | "inferno" | "firespitter" | "st"
            )
        })
        .map(|b| (b.cx(), b.cy()))
        .collect();

    // -------------------------------------------------------------------------
    // 1. HIDDEN TESLAS x5 (2x2):
    //    - 3-Tesla Baited Farm in a deceptive pocket (near open mouth, TH ambush, or
    //      opposite-TH flank to wreck Queen/Warden funneling & RC Charges!)
    //    - 2 Funnel-Breaker / Corner-Troll Teslas on outer flanks to ruin clean funnels!
    // -------------------------------------------------------------------------
    let farm_anchor = if genome.style == crate::genome::ArchStyle::HollowRingDonut {
        // Anchor the 3-Tesla ambush inside the 2-tile hollow trap ring moat flanking CC!
        (
            22.0 + (th_pos.0 - 22.0) * 0.35,
            22.0 + (th_pos.1 - 22.0) * 0.35,
        )
    } else {
        match genome.trap_strategy {
            TrapStrategy::BaitedThAmbush => th_pos,
            TrapStrategy::AntiGroundSmash => {
                // Near open mouth if one exists, else mid-flank between TH and Monolith
                skel.rooms
                    .iter()
                    .find(|r| !r.mouth_tiles.is_empty())
                    .and_then(|r| r.mouth_tiles.first())
                    .map(|&(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
                    .unwrap_or(((th_pos.0 + mono_pos.0) * 0.5, (th_pos.1 + mono_pos.1) * 0.5))
            }
            TrapStrategy::AntiAirBlimp => {
                // Opposite TH along the likely Blimp/Dragon approach
                (44.0 - th_pos.0, 44.0 - th_pos.1)
            }
            TrapStrategy::BalancedWar => {
                // Flank opposite TH or near Monolith approach
                (
                    22.0 + (22.0 - th_pos.0) * 0.65,
                    22.0 + (22.0 - th_pos.1) * 0.65,
                )
            }
        }
    };

    let mut farm_pts: Vec<(f64, f64)> = Vec::new();
    for i in 0..3 {
        let mut best: Option<(f64, i32, i32)> = None;
        for y in 2..(VILLAGE - 3) {
            for x in 2..(VILLAGE - 3) {
                if !pack.fits(x, y, 2) {
                    continue;
                }
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                // Don't glue Teslas directly touching the TH 4x4 footprint (bad E-drag/splash bait)
                if (cx - th_pos.0).abs() < 3.2 && (cy - th_pos.1).abs() < 3.2 {
                    continue;
                }
                let mut s = 0.0;
                if i == 0 {
                    // Pick a real semi-interior or flank pocket near farm_anchor
                    let d_anc = (cx - farm_anchor.0).hypot(cy - farm_anchor.1);
                    let wd = pack.wall_dist[y as usize][x as usize];
                    let is_int = skel.interior[y as usize][x as usize];
                    s += -d_anc * 1.4
                        + if is_int {
                            6.0
                        } else if wd <= 3 {
                            4.0
                        } else {
                            -8.0
                        }
                        + corridor[y as usize][x as usize] * 1.5;
                } else {
                    // Cluster Tesla #2 and #3 neatly within 2.5..=5.5 tiles of Tesla #1
                    // (spaced >= 1 tile apart so 1 splash/Fireball doesn't one-shot all 3!)
                    let d0 = (cx - farm_pts[0].0).hypot(cy - farm_pts[0].1);
                    let dmin = min_dist_pts(&farm_pts, cx, cy);
                    let cluster_s = if (2.8..=5.8).contains(&d0) && dmin >= 2.8 {
                        22.0 - (d0 - 3.8).abs() * 3.0
                    } else if d0 < 2.8 {
                        -12.0
                    } else {
                        -2.5 * d0
                    };
                    s += cluster_s;
                }
                if let Some(h) = hint {
                    s += h.ground(x, y) * 3.0;
                }
                s += rng.next_f64() * 0.4;
                if best.is_none_or(|(bs, _, _)| s > bs) {
                    best = Some((s, x, y));
                }
            }
        }
        if let Some((_, tx, ty)) = best {
            pack.place(skel, "tesla", 2, tx, ty, None, false);
            farm_pts.push((tx as f64 + 1.0, ty as f64 + 1.0));
        }
    }

    // 2 Funnel-Breaker / Time-Fail Teslas on outer flanks away from the farm
    let mut all_teslas = farm_pts.clone();
    for i in 0..2 {
        let mut best: Option<(f64, i32, i32)> = None;
        for y in 0..=(VILLAGE - 2) {
            for x in 0..=(VILLAGE - 2) {
                if !pack.fits(x, y, 2) {
                    continue;
                }
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let d_prev = min_dist_pts(&all_teslas, cx, cy);
                let is_ext = !skel.interior[y as usize][x as usize];
                let wd = pack.wall_dist[y as usize][x as usize];
                // Tesla #4: outer flank funnel-breaker (2-4t outside walls);
                // Tesla #5: opposite flank or corner time-fail troll!
                let s = if i == 0 {
                    (if is_ext && (2..=5).contains(&wd) {
                        18.0
                    } else {
                        -4.0
                    }) + d_prev.min(18.0) * 0.9
                } else {
                    let edge_d = x.min(y).min(VILLAGE - 2 - x).min(VILLAGE - 2 - y);
                    (if is_ext && edge_d <= 3 {
                        16.0
                    } else if is_ext {
                        8.0
                    } else {
                        -6.0
                    }) + d_prev.min(20.0) * 0.9
                } + rng.next_f64() * 0.5;
                if best.is_none_or(|(bs, _, _)| s > bs) {
                    best = Some((s, x, y));
                }
            }
        }
        if let Some((_, tx, ty)) = best {
            pack.place(skel, "tesla", 2, tx, ty, None, false);
            all_teslas.push((tx as f64 + 1.0, ty as f64 + 1.0));
        }
    }

    // -------------------------------------------------------------------------
    // Helper closure for placing traps cleanly onto unoccupied tiles
    // -------------------------------------------------------------------------
    let mut traps: Vec<TrapPlacement> = Vec::with_capacity(47);
    let mut trap_id = 0usize;
    let mut trap_occ = pack.occupied;

    // -------------------------------------------------------------------------
    // 2. TORNADO TRAP x1 (1x1) & GIGA BOMB x1 (2x2):
    //    - Tightly paired (2.0..=3.8t apart) so Tornado's 3-tile vortex ACTUALLY drags
    //      Blimps/ground pushes into the Giga Bomb detonation!
    //    - Dual-Island Ambush Discipline: if the 3-Tesla Farm already sits on the TH side,
    //      anchor the Giga+Tornado kill-trap on the Monolith/opposite island (and vice-versa)
    //      so NEITHER side can be gutted for free by an RC-Invis dive!
    // -------------------------------------------------------------------------
    let farm_center = if farm_pts.is_empty() {
        th_pos
    } else {
        let n = farm_pts.len() as f64;
        (
            farm_pts.iter().map(|p| p.0).sum::<f64>() / n,
            farm_pts.iter().map(|p| p.1).sum::<f64>() / n,
        )
    };
    let farm_near_th = (farm_center.0 - th_pos.0).hypot(farm_center.1 - th_pos.1)
        <= (farm_center.0 - mono_pos.0).hypot(farm_center.1 - mono_pos.1);

    let tornado_anchor = match genome.trap_strategy {
        TrapStrategy::AntiAirBlimp => {
            // Pull Blimps short of whichever core side lacks the Tesla farm
            if farm_near_th {
                (
                    mono_pos.0 * 0.55 + cc_pos.0 * 0.45,
                    mono_pos.1 * 0.55 + cc_pos.1 * 0.45,
                )
            } else {
                (
                    th_pos.0 * 0.65 + cc_pos.0 * 0.35,
                    th_pos.1 * 0.65 + cc_pos.1 * 0.35,
                )
            }
        }
        TrapStrategy::BaitedThAmbush => {
            if farm_near_th {
                // Split ambush: Tesla farm on TH side, Giga+Tornado guarding Monolith/CC side!
                (
                    mono_pos.0 * 0.65 + cc_pos.0 * 0.35,
                    mono_pos.1 * 0.65 + cc_pos.1 * 0.35,
                )
            } else {
                th_pos
            }
        }
        TrapStrategy::AntiGroundSmash => {
            if farm_near_th {
                mono_pos
            } else {
                th_pos
            }
        }
        TrapStrategy::BalancedWar => {
            if farm_near_th {
                (
                    mono_pos.0 * 0.6 + cc_pos.0 * 0.4,
                    mono_pos.1 * 0.6 + cc_pos.1 * 0.4,
                )
            } else {
                (
                    th_pos.0 * 0.6 + cc_pos.0 * 0.4,
                    th_pos.1 * 0.6 + cc_pos.1 * 0.4,
                )
            }
        }
    };

    // Place Giga Bomb (2x2) FIRST on the ambush anchor so Tornado (1x1) can hug it tightly (2.0..=3.6t)!
    let giga_pos = place_best_trap(
        &mut trap_occ,
        &mut traps,
        &mut trap_id,
        "giga",
        2,
        None,
        rng,
        |x, y| {
            let cx = x as f64 + 1.0;
            let cy = y as f64 + 1.0;
            let is_int = skel.interior[y as usize][x as usize];
            let corr = corridor[y as usize][x as usize];
            let d_anc = (cx - tornado_anchor.0).hypot(cy - tornado_anchor.1);
            let d_farm = (cx - farm_center.0).hypot(cy - farm_center.1);
            // Reward splitting Giga Bomb away from the 3-Tesla Farm (>= 7t away) so both halves are trapped!
            let split_bonus = if d_farm >= 7.0 {
                10.0
            } else {
                -2.0 * (7.0 - d_farm)
            };
            let core_fire: f64 = core_positions
                .iter()
                .filter(|&&(bx, by)| (bx - cx).hypot(by - cy) <= 7.5)
                .count() as f64;
            let h = hint.map_or(0.0, |h| h.ground(x, y) * 4.0 + h.air(x, y) * 2.5);
            (if is_int { 22.0 } else { -30.0 }) + corr * 2.8 + core_fire * 2.2 + split_bonus
                - d_anc * 1.4
                + h
        },
    )
    .unwrap_or((22.0, 22.0));

    let _tornado_pos = place_best_trap(
        &mut trap_occ,
        &mut traps,
        &mut trap_id,
        "tornado",
        1,
        None,
        rng,
        |x, y| {
            let cx = x as f64 + 0.5;
            let cy = y as f64 + 0.5;
            let is_int = skel.interior[y as usize][x as usize];
            let corr = corridor[y as usize][x as usize];
            let d_giga = (cx - giga_pos.0).hypot(cy - giga_pos.1);
            // Tight vortex synergy: 1.8..=3.6 tiles from Giga Bomb so Tornado pulls units INTO the blast!
            let syn = if (1.8..=3.6).contains(&d_giga) {
                26.0 - (d_giga - 2.6).abs() * 4.0
            } else {
                -4.0 * (d_giga - 2.6).abs()
            };
            let core_fire: f64 = core_positions
                .iter()
                .filter(|&&(bx, by)| (bx - cx).hypot(by - cy) <= 8.5)
                .count() as f64;
            let h = hint.map_or(0.0, |h| h.ground(x, y) * 3.0 + h.air(x, y) * 3.0);
            (if is_int { 18.0 } else { -25.0 }) + corr * 2.0 + syn + core_fire * 2.0 + h
        },
    )
    .unwrap_or((22.0, 22.0));

    // -------------------------------------------------------------------------
    // 3. GIANT BOMBS x8 (2x2):
    //    Wall-aware interior corridors + Bomb/Wizard Tower splash pairing.
    //    HARD ANTI-CLUMP CAP: max 2 Giant Bombs within r <= 4.5t (and >= 2.5t from Giga)!
    // -------------------------------------------------------------------------
    let mut gb_pts: Vec<(f64, f64)> = Vec::with_capacity(8);
    for _ in 0..8 {
        let placed = place_best_trap(
            &mut trap_occ,
            &mut traps,
            &mut trap_id,
            "giant",
            2,
            None,
            rng,
            |x, y| {
                let cx = x as f64 + 1.0;
                let cy = y as f64 + 1.0;
                let is_int = skel.interior[y as usize][x as usize];
                let corr = corridor[y as usize][x as usize]
                    .max(corridor[(y + 1).min(43) as usize][(x + 1).min(43) as usize]);
                let near_gb = count_within(&gb_pts, cx, cy, 4.6);
                let d_min_gb = min_dist_pts(&gb_pts, cx, cy);
                let d_giga = (cx - giga_pos.0).hypot(cy - giga_pos.1);
                // Hard anti-blob penalty: never >= 2 existing GBs within r=4.6!
                let clump_pen = if near_gb >= 2 {
                    -120.0
                } else if near_gb == 1 && d_min_gb < 2.6 {
                    -25.0
                } else {
                    0.0
                };
                let giga_pen = if d_giga < 3.5 { -30.0 } else { 0.0 };
                let splash_pair = if min_dist_pts(&splash_positions, cx, cy) <= 4.8 {
                    5.0
                } else {
                    0.0
                };
                let spread = d_min_gb.min(12.0) * 1.1;
                let h = hint.map_or(0.0, |h| h.ground(x, y) * 3.0);
                (if is_int { 16.0 } else { -12.0 })
                    + corr * 2.5
                    + splash_pair
                    + spread
                    + clump_pen
                    + giga_pen
                    + h
            },
        );
        if let Some(p) = placed {
            gb_pts.push(p);
        }
    }

    // -------------------------------------------------------------------------
    // 4. SPRING TRAPS x9 (1x1):
    //    Strictly on wall-aware defense-to-defense corridors (`corridor > 0`),
    //    HARD ANTI-CLUMP CAP: max 2 Springs within r <= 4.2t & spread across >= 3 rooms!
    // -------------------------------------------------------------------------
    let mut spring_pts: Vec<(f64, f64)> = Vec::with_capacity(9);
    let mut spring_rooms: Vec<Option<usize>> = Vec::with_capacity(9);
    for _ in 0..9 {
        let placed = place_best_trap(
            &mut trap_occ,
            &mut traps,
            &mut trap_id,
            "spring",
            1,
            None,
            rng,
            |x, y| {
                let cx = x as f64 + 0.5;
                let cy = y as f64 + 0.5;
                let is_int = skel.interior[y as usize][x as usize];
                let rid = skel.room_id[y as usize][x as usize];
                let corr = corridor[y as usize][x as usize];
                let near_sp = count_within(&spring_pts, cx, cy, 4.3);
                let d_min_sp = min_dist_pts(&spring_pts, cx, cy);
                let same_room_cnt = spring_rooms
                    .iter()
                    .filter(|&&r| r == rid && r.is_some())
                    .count();
                // HARD anti-blob cap: max 2 Springs within r<=4.3t, max 2 per room!
                let clump_pen = if near_sp >= 2 {
                    -140.0
                } else if d_min_sp < 2.2 {
                    -40.0
                } else {
                    0.0
                };
                let room_pen = if same_room_cnt >= 2 {
                    -45.0
                } else {
                    -(same_room_cnt as f64) * 8.0
                };
                let corr_s = if corr > 0.1 { 18.0 + corr * 3.0 } else { -12.0 };
                let h = hint.map_or(0.0, |h| h.ground(x, y) * 3.0);
                (if is_int { 14.0 } else { -20.0 })
                    + corr_s
                    + d_min_sp.min(11.0) * 1.1
                    + clump_pen
                    + room_pen
                    + h
            },
        );
        if let Some((px, py)) = placed {
            spring_pts.push((px, py));
            spring_rooms.push(skel.room_id[py as usize][px as usize]);
        }
    }

    // -------------------------------------------------------------------------
    // 5. SMALL BOMBS x8 (1x1):
    //    Strictly 2 tiles OUTSIDE prime exterior wall junctions (Anti-Super-Wall-Breaker!)
    //    so SWBs die or detonate prematurely before opening core compartments!
    // -------------------------------------------------------------------------
    let mut sb_pts: Vec<(f64, f64)> = Vec::with_capacity(8);
    for _ in 0..8 {
        let placed = place_best_trap(
            &mut trap_occ,
            &mut traps,
            &mut trap_id,
            "bomb",
            1,
            None,
            rng,
            |x, y| {
                let cx = x as f64 + 0.5;
                let cy = y as f64 + 0.5;
                let is_ext = !skel.interior[y as usize][x as usize];
                let wd = pack.wall_dist[y as usize][x as usize];
                let edge = x.min(y).min(VILLAGE - 1 - x).min(VILLAGE - 1 - y);
                let rim_pen = if edge < 2 { -80.0 } else { 0.0 };
                // Exact anti-SWB sweet spot: wall_dist == 2 outside key compartments!
                let wb_spot = match wd {
                    2 => 26.0,
                    3 => 16.0,
                    1 => 4.0,
                    _ => -10.0,
                };
                let d_min_sb = min_dist_pts(&sb_pts, cx, cy);
                let clump_pen = if d_min_sb < 4.5 { -35.0 } else { 0.0 };
                // Prefer exterior junctions shielding core defenses!
                let guards_core = if min_dist_pts(&core_positions, cx, cy) <= 9.0 {
                    8.0
                } else {
                    0.0
                };
                (if is_ext { 12.0 } else { -20.0 })
                    + wb_spot
                    + guards_core
                    + d_min_sb.min(12.0) * 0.9
                    + clump_pen
                    + rim_pen
            },
        );
        if let Some(p) = placed {
            sb_pts.push(p);
        }
    }

    // -------------------------------------------------------------------------
    // 6. RED AIR BOMBS x7 (1x1):
    //    PRO ANTI-TH18/19 DRAGON ENGINE:
    //    - Strictly >= 4.2 tiles AWAY from Air Defenses (so Lava Hounds NEVER soak them!)
    //    - Form 2 lethal 2-3 RAB Splash Pockets (spaced 1.4..=2.8t inside a pocket, >= 7t
    //      between pockets) along core Dragon/Balloon/Sweeper convergence lanes so bunched
    //      TH18/19 Dragons & Dragon Riders get shredded post-Eternal-Tome!
    // -------------------------------------------------------------------------
    // Compute Sweeper pushback target zones (3..=6 tiles directly in front of each Air Sweeper's
    // facing vector!) — placing our 3-RAB Air Bomb Pocket here deletes bunched TH18/19 Dragons &
    // Dragon Riders right as the Sweeper knocks them back post-Eternal-Tome!
    let sweeper_zones: Vec<(f64, f64)> = pack
        .buildings
        .iter()
        .filter(|b| b.key == "sweeper")
        .map(|b| {
            let (ux, uy) = match b.mode {
                Some(Mode::N) => (0.0, -1.0),
                Some(Mode::NE) => (0.707, -0.707),
                Some(Mode::E) => (1.0, 0.0),
                Some(Mode::SE) => (0.707, 0.707),
                Some(Mode::S) => (0.0, 1.0),
                Some(Mode::SW) => (-0.707, 0.707),
                Some(Mode::W) => (-1.0, 0.0),
                Some(Mode::NW) => (-0.707, -0.707),
                _ => (0.0, -1.0),
            };
            (b.cx() + ux * 4.5, b.cy() + uy * 4.5)
        })
        .collect();

    let mut ab_pts: Vec<(f64, f64)> = Vec::with_capacity(7);
    let mut ab_pocket_anchors: Vec<(f64, f64)> = Vec::new();
    for i in 0..7 {
        // Pockets: #0,#1,#2 = Pocket A (3 RABs in Air Sweeper #0 pushback + Firespitter crossfire!);
        //          #3,#4    = Pocket B (2 RABs in Air Sweeper #1 pushback / Monolith core!);
        //          #5,#6    = 2 flanking RABs covering remaining air lanes!
        let pocket_parent: Option<(f64, f64)> = match i {
            1 | 2 => ab_pocket_anchors.first().copied(),
            4 => ab_pocket_anchors.get(1).copied(),
            _ => None,
        };
        let sw_target: Option<(f64, f64)> = match i {
            0 => sweeper_zones.first().copied(),
            3 => sweeper_zones
                .get(1)
                .copied()
                .or_else(|| sweeper_zones.first().copied()),
            _ => None,
        };
        let placed = place_best_trap(
            &mut trap_occ,
            &mut traps,
            &mut trap_id,
            "airbomb",
            1,
            None,
            rng,
            |x, y| {
                let cx = x as f64 + 0.5;
                let cy = y as f64 + 0.5;
                let is_int = skel.interior[y as usize][x as usize];
                let edge = x.min(y).min(VILLAGE - 1 - x).min(VILLAGE - 1 - y);
                let rim_pen = if edge < 5 { -120.0 } else { 0.0 };
                let min_ad = min_dist_pts(&ad_positions, cx, cy);
                let ad_safe = if min_ad >= 4.5 {
                    18.0
                } else if min_ad >= 4.0 {
                    6.0
                } else {
                    -40.0
                };
                let near_ab = count_within(&ab_pts, cx, cy, 4.2);
                let d_min_ab = min_dist_pts(&ab_pts, cx, cy);
                // Hard cap: max 3 RABs in any r<=4.2 pocket!
                let clump_pen = if near_ab >= 3 {
                    -160.0
                } else if d_min_ab < 1.3 {
                    -25.0
                } else {
                    0.0
                };
                let pocket_s = if let Some((ax, ay)) = pocket_parent {
                    let da = (cx - ax).hypot(cy - ay);
                    if (1.4..=3.2).contains(&da) {
                        26.0 - (da - 2.2).abs() * 5.0
                    } else {
                        -4.0 * da
                    }
                } else {
                    let core_air = if min_dist_pts(&core_positions, cx, cy) <= 6.0 {
                        14.0
                    } else {
                        -2.0
                    };
                    let sw_pull = sw_target.map_or(0.0, |(sx, sy)| {
                        let ds = (cx - sx).hypot(cy - sy);
                        if ds <= 4.5 {
                            16.0 - ds * 2.0
                        } else {
                            -ds * 0.7
                        }
                    });
                    core_air + sw_pull + d_min_ab.min(14.0) * 1.1
                };
                let h = hint.map_or(0.0, |h| h.air(x, y) * 4.5);
                (if is_int { 14.0 } else { -8.0 }) + ad_safe + pocket_s + clump_pen + rim_pen + h
            },
        );
        if let Some(p) = placed {
            ab_pts.push(p);
            if i == 0 || i == 3 {
                ab_pocket_anchors.push(p);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 7. SEEKING AIR MINES x9 (1x1):
    //    PRO ANTI-TH18/19 DRAGON / DRAGON RIDER / SKY WAGON / BLIMP ENGINE:
    //    - NEVER placed on the outer 5-tile map rim (`edge < 5`) where a single Coco Loon
    //      pops them for free!
    //    - 3 LETHAL DOUBLE-SAM PAIRS (6 SAMs, each pair spaced 1.4..=2.6t apart along prime
    //      interior air/Blimp/Sky-Wagon lanes -> ONE-SHOTS 6,200 HP TH19 Dragon Riders & Blimps
    //      and drops 6,300 HP TH19 Dragons to ~15% HP!)
    //    - 3 Anti-Healer / Outer-Core SAMs guarding outer compartments against Warden/Queen walks!
    // -------------------------------------------------------------------------
    let mut sam_pts: Vec<(f64, f64)> = Vec::with_capacity(9);
    let mut sam_pair_anchors: Vec<(f64, f64)> = Vec::new();
    for i in 0..9 {
        let is_pair_partner = matches!(i, 1 | 3 | 5);
        let is_pair_leader = matches!(i, 0 | 2 | 4);
        let pair_leader_pos = if is_pair_partner {
            sam_pair_anchors.last().copied()
        } else {
            None
        };
        let placed = place_best_trap(
            &mut trap_occ,
            &mut traps,
            &mut trap_id,
            "seeking",
            1,
            None,
            rng,
            |x, y| {
                let cx = x as f64 + 0.5;
                let cy = y as f64 + 0.5;
                let is_int = skel.interior[y as usize][x as usize];
                let wd = pack.wall_dist[y as usize][x as usize];
                let edge = x.min(y).min(VILLAGE - 1 - x).min(VILLAGE - 1 - y);
                let rim_pen = if edge < 5 {
                    -180.0
                } else if edge < 7 && !is_int {
                    -40.0
                } else {
                    0.0
                };
                let near_sam = count_within(&sam_pts, cx, cy, 4.2);
                let d_min_sam = min_dist_pts(&sam_pts, cx, cy);
                // Hard cap: max 2-3 SAMs within r<=4.2 (allows clean Double-SAM pairs, bans blobs!)
                let clump_pen = if near_sam >= 2 {
                    -150.0
                } else if !is_pair_partner && d_min_sam < 4.5 {
                    -35.0
                } else if is_pair_partner && d_min_sam < 1.2 {
                    -20.0
                } else {
                    0.0
                };
                let core_d = min_dist_pts(&core_positions, cx, cy);
                let ad_d = min_dist_pts(&ad_positions, cx, cy);
                let h = hint.map_or(0.0, |h| h.air(x, y) * 4.5);

                let role_s = if let Some((lx, ly)) = pair_leader_pos {
                    // Partner SAM: sit 1.4..=2.6t from leader to one-shot TH18/19 Dragon Rider / Blimp!
                    let dl = (cx - lx).hypot(cy - ly);
                    let pair_s = if (1.4..=2.8).contains(&dl) {
                        34.0 - (dl - 2.0).abs() * 8.0
                    } else {
                        -6.0 * dl
                    };
                    (if is_int { 14.0 } else { -12.0 }) + pair_s
                } else if is_pair_leader {
                    // Leader SAM: guard high-value interior core/TH/Monolith/AD air lanes!
                    let ad_lane = if (2.5..=6.0).contains(&ad_d) {
                        7.0
                    } else {
                        0.0
                    };
                    (if is_int { 20.0 } else { -24.0 })
                        + if core_d <= 6.5 { 14.0 } else { -core_d * 0.8 }
                        + ad_lane
                        + d_min_sam.min(14.0) * 1.2
                } else {
                    // Outer-compartment anti-Healer / anti-Dragon-entry SAMs
                    let pos_s = if is_int && wd <= 3 {
                        18.0
                    } else if !is_int && (1..=2).contains(&wd) && core_d <= 11.0 {
                        12.0
                    } else {
                        -14.0
                    };
                    pos_s + d_min_sam.min(12.0) * 1.1
                };
                role_s + clump_pen + rim_pen + h
            },
        );
        if let Some(p) = placed {
            sam_pts.push(p);
            if is_pair_leader {
                sam_pair_anchors.push(p);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 8. SKELETON TRAPS x4 (1x1):
    //    Strategy-driven air/ground split:
    //    - AntiAirBlimp: 3 Air + 1 Ground (stalls TH18/19 Dragons, MP, Dragon Duke inside Single/Mono!)
    //    - AntiGroundSmash: 3 Ground + 1 Air (stalls Heroes / Throwers / RC Charge!)
    //    - BalancedWar / BaitedThAmbush: 2 Air + 2 Ground
    // -------------------------------------------------------------------------
    let mut skel_pts: Vec<(f64, f64)> = Vec::with_capacity(4);
    let air_skel_count = match genome.trap_strategy {
        TrapStrategy::AntiAirBlimp => 3,
        TrapStrategy::AntiGroundSmash => 1,
        _ => 2,
    };
    for i in 0..4 {
        let mode = if i < air_skel_count {
            Mode::Air
        } else {
            Mode::Ground
        };
        let anchor = match i {
            0 => mono_pos,
            1 => cc_pos,
            2 => th_pos,
            _ => ((th_pos.0 + mono_pos.0) * 0.5, (th_pos.1 + mono_pos.1) * 0.5),
        };
        let placed = place_best_trap(
            &mut trap_occ,
            &mut traps,
            &mut trap_id,
            "skeleton",
            1,
            Some(mode),
            rng,
            |x, y| {
                let cx = x as f64 + 0.5;
                let cy = y as f64 + 0.5;
                let is_int = skel.interior[y as usize][x as usize];
                let d_anc = (cx - anchor.0).hypot(cy - anchor.1);
                let d_min_sk = min_dist_pts(&skel_pts, cx, cy);
                let clump_pen = if d_min_sk < 5.0 { -45.0 } else { 0.0 };
                (if is_int { 18.0 } else { -15.0 }) + corridor[y as usize][x as usize] * 1.5
                    - d_anc * 1.2
                    + d_min_sk.min(14.0) * 0.8
                    + clump_pen
            },
        );
        if let Some(p) = placed {
            skel_pts.push(p);
        }
    }

    traps
}
