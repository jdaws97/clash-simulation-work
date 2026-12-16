//! v4 Pro CWL Compact Wall-First Planar Compartment Skeleton Builder (Exact 325 Walls).
//!
//! Designed from real Champs 1 TH17/TH18 War & CWL anti-dip geometry (`r18a`, `r18b`, `r18c`, `r18d`):
//! 1. **Compact Walled Core (`~28x28` to `~32x32` inside `[6..=37] x [6..=37]`)**:
//!    Leaves a full 5-7 tile exterior perimeter on ALL FOUR sides so 100% of low-HP trash
//!    (Gold Mines, Elixir Collectors, Drills, Army Camps, Lab, Barracks, Hero Hall, Workshop)
//!    sits STRICTLY OUTSIDE the walls — ZERO collectors dumped inside walls!
//! 2. **ZERO 3-tile border-strip skirts** and **ZERO floating border wall dots (`x<=2 || x>=41`)**!
//! 3. **5 Distinct Pro Anti-Dip Architectures**:
//!    - `AntiDipFortress`: Compact Double-Invis/Rage Ring Fortress with 2-tile deadzone moat
//!      around a massive central killbox island (like `r18b`)!
//!    - `AsymmetricDiamond`: 45-degree chamfered pro diamond with isolated TH & Monolith islands
//!      and deep central Firespitter/CC crossfire (like `r18d`)!
//!    - `DoubleIslandChannel`: Two Queen-unreachable core islands split by an open 2-tile pathing
//!      channel, wrapped in tight defense bastions!
//!    - `TeaserBox`: Crisp 30x30 orthogonal pro War box with central TH+SpellTower hub
//!      and 8-10 clean interlocking compartments (like `r18a`)!
//!    - `OffsetLabyrinth`: Staggered brick-bond compartments eliminating 4-way SWB junctions
//!      with intentional open C-mouth traps (like `r18c`)!
//! 4. **ZERO 2x2 wall blobs, ZERO 1-tile double-wall alleys, ZERO interior floating wall stubs**,
//!    and exact 325 walls completed cleanly via interior sub-walls or tight anti-SWB wall hooks!

use crate::genome::{ArchStyle, BaseGenome, VILLAGE, WALL_BUDGET_TH17};
use crate::Rng64;
mod routes;
pub(crate) use routes::anchors;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoomRole {
    /// Town Hall wing / island (central fortress or offset Queen-unreachable bastion)
    TownHall,
    /// Primary secondary killbox (Monolith + Scatter + Rage/Invis)
    Killbox,
    /// Central Clan Castle + Firespitter crossfire hub (unlureable!)
    CentralCc,
    /// Heavy flank compartment (Inferno + X-Bow + AD + interior Storage tank)
    HeavyFlank,
    /// Outer / mid defense wing (Ricochet / MAT / MGT / Minor defenses + interior Storage)
    OuterWing,
    /// Intentional 2-tile deadzone / pathing moat (0 spawn holes by geometry, splits troop pathing!)
    Deadzone,
}

#[derive(Clone, Debug)]
pub struct RoomSpec {
    pub id: usize,
    pub role: RoomRole,
    /// Interior bounding box `[x0..=x1] x [y0..=y1]` (walls lie at `x0-1, x1+1, y0-1, y1+1`)
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub center: (f64, f64),
    pub tiles: Vec<(i32, i32)>,
    pub has_open_mouth: bool,
    pub mouth_tiles: Vec<(i32, i32)>,
}

#[derive(Clone, Debug)]
pub struct WallSkeleton {
    pub grid: [[bool; VILLAGE as usize]; VILLAGE as usize],
    pub interior: [[bool; VILLAGE as usize]; VILLAGE as usize],
    pub room_id: [[Option<usize>; VILLAGE as usize]; VILLAGE as usize],
    pub rooms: Vec<RoomSpec>,
    pub wall_count: usize,
}

impl WallSkeleton {
    pub fn walls_vec(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::with_capacity(self.wall_count);
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if self.grid[y as usize][x as usize] {
                    out.push((x, y));
                }
            }
        }
        out
    }

    pub fn is_wall(&self, x: i32, y: i32) -> bool {
        if !(0..VILLAGE).contains(&x) || !(0..VILLAGE).contains(&y) {
            return false;
        }
        self.grid[y as usize][x as usize]
    }

    fn set_wall(&mut self, x: i32, y: i32, val: bool) {
        if !(0..VILLAGE).contains(&x) || !(0..VILLAGE).contains(&y) {
            return;
        }
        let cur = self.grid[y as usize][x as usize];
        if cur != val {
            self.grid[y as usize][x as usize] = val;
            if val {
                self.wall_count += 1;
            } else {
                self.wall_count -= 1;
            }
        }
    }

    pub fn would_make_2x2(&self, x: i32, y: i32) -> bool {
        for dy in -1..=0 {
            for dx in -1..=0 {
                let bx = x + dx;
                let by = y + dy;
                if bx < 0 || by < 0 || bx + 1 >= VILLAGE || by + 1 >= VILLAGE {
                    continue;
                }
                let mut count = 0;
                for oy in 0..=1 {
                    for ox in 0..=1 {
                        let px = bx + ox;
                        let py = by + oy;
                        if (px == x && py == y) || self.grid[py as usize][px as usize] {
                            count += 1;
                        }
                    }
                }
                if count == 4 {
                    return true;
                }
            }
        }
        false
    }

    /// Exact match with `audit.rs` 1-tile parallel double-wall alley detector!
    /// Checks whether setting `(x, y)` to a wall would create ANY 1-tile alley empty tile
    /// in the 3x3 neighborhood around `(x, y)`.
    pub fn would_make_1tile_alley(&self, x: i32, y: i32) -> bool {
        let wall_at = |qx: i32, qy: i32| -> bool {
            if qx == x && qy == y {
                true
            } else {
                self.is_wall(qx, qy)
            }
        };
        for ey in (y - 1).max(1)..=(y + 1).min(VILLAGE - 2) {
            for ex in (x - 1).max(1)..=(x + 1).min(VILLAGE - 2) {
                if wall_at(ex, ey) {
                    continue;
                }
                let h_alley = wall_at(ex, ey - 1)
                    && wall_at(ex, ey + 1)
                    && ((wall_at(ex - 1, ey - 1) && wall_at(ex - 1, ey + 1))
                        || (wall_at(ex + 1, ey - 1) && wall_at(ex + 1, ey + 1)));
                let v_alley = wall_at(ex - 1, ey)
                    && wall_at(ex + 1, ey)
                    && ((wall_at(ex - 1, ey - 1) && wall_at(ex + 1, ey - 1))
                        || (wall_at(ex - 1, ey + 1) && wall_at(ex + 1, ey + 1)));
                if h_alley || v_alley {
                    return true;
                }
            }
        }
        false
    }

    pub fn orth_neighbors(&self, x: i32, y: i32) -> usize {
        let mut n = 0;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if self.is_wall(x + dx, y + dy) {
                n += 1;
            }
        }
        n
    }
}

#[derive(Clone, Debug)]
struct RectRoomDef {
    role: RoomRole,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    chamfer_nw: i32,
    chamfer_ne: i32,
    chamfer_sw: i32,
    chamfer_se: i32,
    open_mouth: Option<(u8, i32, i32)>,
}

impl RectRoomDef {
    fn new(role: RoomRole, x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self {
            role,
            x0,
            y0,
            x1,
            y1,
            chamfer_nw: 0,
            chamfer_ne: 0,
            chamfer_sw: 0,
            chamfer_se: 0,
            open_mouth: None,
        }
    }

    fn with_chamfers(mut self, nw: i32, ne: i32, sw: i32, se: i32) -> Self {
        self.chamfer_nw = nw;
        self.chamfer_ne = ne;
        self.chamfer_sw = sw;
        self.chamfer_se = se;
        self
    }

    fn with_mouth(mut self, side: u8, offset: i32, width: i32) -> Self {
        self.open_mouth = Some((side, offset, width));
        self
    }

    fn contains_interior(&self, x: i32, y: i32) -> bool {
        if x < self.x0 || x > self.x1 || y < self.y0 || y > self.y1 {
            return false;
        }
        if self.chamfer_nw > 0 && (x - self.x0) + (y - self.y0) < self.chamfer_nw {
            return false;
        }
        if self.chamfer_ne > 0 && (self.x1 - x) + (y - self.y0) < self.chamfer_ne {
            return false;
        }
        if self.chamfer_sw > 0 && (x - self.x0) + (self.y1 - y) < self.chamfer_sw {
            return false;
        }
        if self.chamfer_se > 0 && (self.x1 - x) + (self.y1 - y) < self.chamfer_se {
            return false;
        }
        true
    }
}

#[inline]
pub fn d4_tile(x: i32, y: i32, rotation: u8, mirror_x: bool) -> (i32, i32) {
    let mut tx = if mirror_x { VILLAGE - 1 - x } else { x };
    let mut ty = y;
    for _ in 0..(rotation & 3) {
        let nx = VILLAGE - 1 - ty;
        let ny = tx;
        tx = nx;
        ty = ny;
    }
    (tx, ty)
}

/// Recursive spatial partitioning with an explicit wall budget. Each cut
/// creates either a shared wall or two walls bounding a two-tile empty lane.
/// Role assignment follows geometry, so no lists of room coordinates, fixed
/// adjacency graphs or required room counts are involved.
fn procedural_rooms(g: &BaseGenome) -> Vec<RectRoomDef> {
    let seed = (u64::from(g.divider_mask) << 16)
        | u64::from(g.partition_salt.unwrap_or(g.open_mouth_mask));
    let mut rng = Rng64::new(seed);
    let (w, h) = (31 + g.core_w_delta, 31 + g.core_h_delta);
    let (x, y) = ((44 - w) / 2, (44 - h) / 2);
    let mut rooms = vec![RectRoomDef::new(
        RoomRole::HeavyFlank,
        x,
        y,
        x + w - 1,
        y + h - 1,
    )];
    let mut budget = 325 - 2 * (w + h) - 4;
    let mut cuts = Vec::new();
    loop {
        cuts.clear();
        for (idx, r) in rooms.iter().enumerate() {
            if r.role == RoomRole::Deadzone {
                continue;
            }
            for vertical in [true, false] {
                let (length, span) = if vertical {
                    (r.x1 - r.x0 + 1, r.y1 - r.y0 + 1)
                } else {
                    (r.y1 - r.y0 + 1, r.x1 - r.x0 + 1)
                };
                if span > budget || length < 11 {
                    continue;
                }
                // Prefer splitting large rooms on their longer axis. Varying
                // the cut position staggers junctions across neighboring rooms.
                let utility = (length * length * span) as f64 * (0.45 + rng.next_f64());
                cuts.push((utility, idx, vertical, length, span));
            }
        }
        let Some((_, idx, vertical, length, span)) =
            cuts.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))
        else {
            break;
        };
        let lane = length >= 16 && span <= 22 && 2 * span <= budget && rng.chance(0.32);
        let gap = if lane { 4 } else { 1 };
        let margin = 5.max(length / 4);
        let first = rng.range_i32(margin, length - gap - margin);
        let r = rooms.swap_remove(idx);
        let mut part = |lo, hi, role| {
            rooms.push(if vertical {
                RectRoomDef::new(role, r.x0 + lo, r.y0, r.x0 + hi, r.y1)
            } else {
                RectRoomDef::new(role, r.x0, r.y0 + lo, r.x1, r.y0 + hi)
            });
        };
        part(0, first - 1, RoomRole::HeavyFlank);
        if lane {
            part(first + 1, first + 2, RoomRole::Deadzone);
        }
        part(first + gap, length - 1, RoomRole::HeavyFlank);
        budget -= if lane { 2 * span } else { span };
    }
    let center = |r: &RectRoomDef| {
        (
            (r.x0 + r.x1 + 1) as f64 * 0.5,
            (r.y0 + r.y1 + 1) as f64 * 0.5,
        )
    };
    let mut anchors = Vec::new();
    for (idx, r) in rooms.iter_mut().enumerate() {
        if r.role == RoomRole::Deadzone {
            continue;
        }
        let (cx, cy) = center(r);
        let dist = (cx - 22.0).hypot(cy - 22.0);
        if dist > 13.0 {
            r.role = RoomRole::OuterWing;
        }
        if r.x0 == x && r.y0 == y {
            r.chamfer_nw = rng.range_i32(0, 3);
        }
        if r.x1 == x + w - 1 && r.y0 == y {
            r.chamfer_ne = rng.range_i32(0, 3);
        }
        if r.x0 == x && r.y1 == y + h - 1 {
            r.chamfer_sw = rng.range_i32(0, 3);
        }
        if r.x1 == x + w - 1 && r.y1 == y + h - 1 {
            r.chamfer_se = rng.range_i32(0, 3);
        }
        anchors.push((idx, cx, cy, dist));
    }
    anchors.sort_by(|a, b| a.3.total_cmp(&b.3));
    let cc = anchors.remove(0);
    rooms[cc.0].role = RoomRole::CentralCc;
    // Choose among inner anchors. Keep the two high-value objectives apart.
    let th = anchors.remove(rng.next_usize(anchors.len().min(5)));
    rooms[th.0].role = RoomRole::TownHall;
    let value = |&(_, cx, cy, d): &(usize, f64, f64, f64)| {
        (cx - th.1).hypot(cy - th.2) - 2.0 * (d - 10.0).max(0.0)
    };
    if let Some(k) = anchors.iter().max_by(|a, b| value(a).total_cmp(&value(b))) {
        rooms[k.0].role = RoomRole::Killbox;
    }
    rooms
}

/// Build compact, pro-grade compartment graphs STRICTLY inside `[6..=37] x [6..=37]`
/// (outer walls at `5..=38`, leaving 5-7 full tiles on every side for the exterior trash ring!).
/// Every room is sized for real defenses + high-HP storages — ZERO wasted space for collectors,
/// ZERO 3-tile border strips, and natural structural walls of `~295..=325`!
fn canonical_rooms(genome: &BaseGenome) -> Vec<RectRoomDef> {
    let dw = genome.core_w_delta.clamp(-1, 1);
    let dh = genome.core_h_delta.clamp(-1, 1);
    let m = genome.open_mouth_mask;
    let d = genome.divider_mask;

    match genome.style {
        ArchStyle::Procedural => {
            let mut rooms = if genome.routes {
                routes::solve(genome)
            } else {
                procedural_rooms(genome)
            };
            if genome.partition_salt.is_some() {
                routes::open_gates(&mut rooms, genome);
            }
            rooms
        }
        // =====================================================================
        // 1. ANTI-DIP RING FORTRESS (inspired by `r18b`):
        //    - Concentrated Central Fortress Core (`12x12`: TH + 2x ST + 2x Firespitters + X-Bows/Scatters!)
        //    - Full 2-tile-wide surrounding DEADZONE MOAT (0 spawn holes by geometry!)
        //    - 12 tight outer-ring defense bastions inside `[7..=36]` -> 0 empty rooms, ~305-322 walls!
        // =====================================================================
        ArchStyle::AntiDipFortress => {
            let cx0 = 16 + dw;
            let cx1 = 27 + dw;
            let cy0 = 16 + dh;
            let cy1 = 27 + dh;
            let west_x1 = cx0 - 5; // 11+dw
            let east_x0 = cx1 + 5; // 32+dw
            let north_y1 = cy0 - 5; // 11+dh
            let south_y0 = cy1 + 5; // 32+dh

            let mut rooms = vec![
                // 0: Central Fortress Island (TH + Spell Towers + Firespitters + Core DPS)
                RectRoomDef::new(RoomRole::TownHall, cx0, cy0, cx1, cy1).with_chamfers(2, 2, 2, 2),
                // 1: NW Outer Ring Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 7, 7, 15 + dw, north_y1)
                    .with_chamfers(2, 0, 0, 0),
                // 2: N-Center Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, 17 + dw, 7, 26 + dw, north_y1),
                // 3: NE Outer Ring Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 28 + dw, 7, 36, north_y1)
                    .with_chamfers(0, 2, 0, 0),
                // 4: West-Upper Flank
                RectRoomDef::new(RoomRole::OuterWing, 7, north_y1 + 2, west_x1, 18 + dh),
                // 5: West-Mid Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, 7, 20 + dh, west_x1, 24 + dh),
                // 6: West-Lower Flank
                RectRoomDef::new(RoomRole::OuterWing, 7, 26 + dh, west_x1, south_y0 - 2),
                // 7: East-Upper Flank
                RectRoomDef::new(RoomRole::OuterWing, east_x0, north_y1 + 2, 36, 18 + dh),
                // 8: East-Mid Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, east_x0, 20 + dh, 36, 24 + dh),
                // 9: East-Lower Flank
                RectRoomDef::new(RoomRole::OuterWing, east_x0, 26 + dh, 36, south_y0 - 2),
                // 10: SW Outer Ring Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 7, south_y0, 15 + dw, 36)
                    .with_chamfers(0, 0, 2, 0),
                // 11: S-Center Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, 17 + dw, south_y0, 26 + dw, 36),
                // 12: SE Killbox Bastion (Monolith + Scatter + AD!)
                RectRoomDef::new(RoomRole::Killbox, 28 + dw, south_y0, 36, 36)
                    .with_chamfers(0, 0, 0, 2),
                // 13..=16: 4 clean 2-tile-wide deadzone moat strips around the core island
                RectRoomDef::new(RoomRole::Deadzone, cx0 - 3, cy0 - 3, cx1 + 3, cy0 - 2),
                RectRoomDef::new(RoomRole::Deadzone, cx0 - 3, cy1 + 2, cx1 + 3, cy1 + 3),
                RectRoomDef::new(RoomRole::Deadzone, cx0 - 3, cy0 - 1, cx0 - 2, cy1 + 1),
                RectRoomDef::new(RoomRole::Deadzone, cx1 + 2, cy0 - 1, cx1 + 3, cy1 + 1),
            ];
            if (d & 1) != 0 {
                let split_x = 22 + dw;
                rooms[0].x1 = split_x - 1;
                rooms[0].chamfer_ne = 0;
                rooms[0].chamfer_se = 0;
                rooms.push(
                    RectRoomDef::new(RoomRole::CentralCc, split_x + 1, cy0, cx1, cy1)
                        .with_chamfers(0, 2, 0, 2),
                );
            }
            if (m & 1) != 0 {
                rooms[5] = rooms[5].clone().with_mouth(3, 1, 2);
            }
            if (m & 2) != 0 {
                rooms[8] = rooms[8].clone().with_mouth(1, 1, 2);
            }
            rooms
        }

        // =====================================================================
        // 2. ASYMMETRIC PRO DIAMOND (inspired by `r18d`):
        //    - Compact 32x32 45-degree chamfered diamond inside `[6..=37] x [6..=37]`
        //    - 12 interlocking diamond compartments + 2-tile deadzone moat pockets -> ~305-324 walls!
        // =====================================================================
        ArchStyle::AsymmetricDiamond => {
            let x0 = 6;
            let x1 = 12;
            let x2 = 19 + dw;
            let x3 = 27 + dw;
            let x4 = 37;

            let y0 = 6;
            let y1 = 12;
            let y2 = 19 + dh;
            let y3 = 27 + dh;
            let y4 = 37;

            let mut rooms = vec![
                // 0: NW Offset Town Hall Diamond Island (9x9 interior -> AQ-proof!)
                RectRoomDef::new(RoomRole::TownHall, x0 + 3, y0, x2 - 1, y1 + 3)
                    .with_chamfers(4, 0, 0, 0),
                // 1: North-Center Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, x2 + 1, y0, x3, y1 + 1),
                // 2: NE Diamond Corner Bastion
                RectRoomDef::new(RoomRole::OuterWing, x3 + 2, y0 + 2, x4, y2 - 1)
                    .with_chamfers(0, 4, 0, 0),
                // 3: West-Upper Wing
                RectRoomDef::new(RoomRole::OuterWing, x0, y1 + 2, x1, y2 + 1)
                    .with_chamfers(2, 0, 0, 0),
                // 4: Central Unlureable CC + Firespitter Hub
                RectRoomDef::new(RoomRole::CentralCc, x1 + 2, y1 + 3, x3, y3 - 1),
                // 5: East-Mid Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, x3 + 2, y2 + 1, x4, y3 - 1),
                // 6: West-Lower Wing
                RectRoomDef::new(RoomRole::OuterWing, x0, y2 + 3, x1, y3 + 1),
                // 7: Far SW Corner Pocket
                RectRoomDef::new(RoomRole::OuterWing, x0 + 2, y3 + 3, x1 + 2, y4)
                    .with_chamfers(0, 0, 3, 0),
                // 8: South-Center Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, x1 + 4, y3 + 1, x2 + 3, y4),
                // 9: SE Secondary Killbox (Monolith + Scatter + Rage/Invis!)
                RectRoomDef::new(RoomRole::Killbox, x2 + 5, y3 + 1, x4, y4)
                    .with_chamfers(0, 0, 0, 4),
                // 10: East-Lower Pocket
                RectRoomDef::new(RoomRole::OuterWing, x3 + 2, y3 + 1, x4, y3 + 4),
                // 11: Mid-North 2-tile anti-pathing deadzone separating TH from CC!
                RectRoomDef::new(RoomRole::Deadzone, x1 + 2, y1 + 1, x2 - 1, y1 + 2),
            ];
            // Adjust rooms[4] top below deadzone & add clean internal partitions (~305-320 structural walls!)
            rooms[4].y0 = y1 + 4;
            rooms[9].y0 = y3 + 6;
            rooms.push(RectRoomDef::new(
                RoomRole::HeavyFlank,
                x2 + 5,
                y3 + 1,
                x3,
                y3 + 4,
            ));
            // Always subdivide central/flank pockets cleanly so structural walls hit ~305-320
            rooms[4].x1 = x2 + 1;
            rooms.push(RectRoomDef::new(
                RoomRole::HeavyFlank,
                x2 + 3,
                y1 + 4,
                x3,
                y3 - 1,
            ));
            if (d & 1) != 0 {
                // Split South-Center flank into 2 crisp pockets
                rooms[8].y1 = y3 + 4;
                rooms.push(RectRoomDef::new(
                    RoomRole::OuterWing,
                    x1 + 4,
                    y3 + 6,
                    x2 + 3,
                    y4,
                ));
            } else {
                // Split North-Center flank into 2 crisp pockets
                rooms[1].x1 = x2 + 4;
                rooms.push(RectRoomDef::new(
                    RoomRole::OuterWing,
                    x2 + 6,
                    y0,
                    x3,
                    y1 + 1,
                ));
            }
            if (m & 1) != 0 {
                rooms[3] = rooms[3].clone().with_mouth(3, 2, 3);
            }
            if (m & 2) != 0 {
                rooms[5] = rooms[5].clone().with_mouth(1, 2, 3);
            }
            if (m & 4) != 0 {
                rooms[8] = rooms[8].clone().with_mouth(2, 2, 3);
            }
            rooms
        }

        // =====================================================================
        // 3. TEASER PRO MOAT-BOX (Pro CWL Anti-Dip Box with 2-Tile L-Deadzone Core):
        //    - Crisp 30x30 orthogonal box `[7..=36] x [7..=36]`!
        //    - Isolated 9x9 TH + Rage/Invis + Firespitter Core shielded by a 2-tile
        //      L-shaped Deadzone Channel that splits Dragons & Smash around the core!
        //    - Naturally lands at ~300-318 structural walls -> almost ZERO exterior spurs!
        // =====================================================================
        ArchStyle::TeaserBox => {
            let x0 = 7;
            let x1 = 12;
            let x2 = 22 + dw;
            let x3 = 29 + dw;
            let x4 = 36;

            let y0 = 7;
            let y1 = 12;
            let y2 = 22 + dh;
            let y3 = 29 + dh;
            let y4 = 36;

            let mut rooms = vec![
                // 0: Central-NW Isolated TH + Rage/Invis + Firespitter Core (9x9!)
                RectRoomDef::new(RoomRole::TownHall, x1 + 2, y1 + 2, x2, y2),
                // 1..=2: L-Shaped 2-Tile Deadzone Moat isolating the TH core on E & S sides!
                RectRoomDef::new(RoomRole::Deadzone, x2 + 2, y1 + 2, x2 + 3, y2 + 3),
                RectRoomDef::new(RoomRole::Deadzone, x1 + 2, y2 + 2, x2 + 1, y2 + 3),
                // Row 0 (North): 3 crisp outer defense wings
                RectRoomDef::new(RoomRole::OuterWing, x0, y0, x1 + 3, y1),
                RectRoomDef::new(RoomRole::HeavyFlank, x1 + 5, y0, x3 - 1, y1),
                RectRoomDef::new(RoomRole::OuterWing, x3 + 1, y0, x4, y1 + 2),
                // West flank (2 clean rooms)
                RectRoomDef::new(RoomRole::HeavyFlank, x0, y1 + 2, x1, y2 + 1),
                RectRoomDef::new(RoomRole::OuterWing, x0, y2 + 3, x1, y4),
                // East flank (CC Core + Killbox outside the 2-tile L-deadzone!)
                RectRoomDef::new(RoomRole::CentralCc, x2 + 5, y1 + 4, x4, y2 + 3),
                RectRoomDef::new(RoomRole::Killbox, x2 + 5, y2 + 5, x3 + 2, y4),
                RectRoomDef::new(RoomRole::OuterWing, x3 + 4, y2 + 5, x4, y4),
                // South flanks (below the 2-tile deadzone!)
                RectRoomDef::new(RoomRole::HeavyFlank, x1 + 2, y2 + 5, x2 + 3, y3 + 1),
                RectRoomDef::new(RoomRole::OuterWing, x1 + 2, y3 + 3, x2 + 3, y4),
            ];
            if (m & 1) != 0 {
                rooms[3] = rooms[3].clone().with_mouth(0, 2, 3);
            }
            if (m & 2) != 0 {
                rooms[8] = rooms[8].clone().with_mouth(1, 2, 3);
            }
            if (m & 4) != 0 {
                rooms[6] = rooms[6].clone().with_mouth(3, 2, 3);
            }
            if (d & 1) != 0 {
                rooms[4] = rooms[4].clone().with_mouth(0, 3, 3);
            }
            rooms
        }

        // =====================================================================
        // 4. DOUBLE-ISLAND CHANNEL (v7 Deep-Island Compact `[6..=37] x [6..=37]`):
        //    - Two Queen-unreachable, Spell-Tower-safe (`edge >= 10`) core islands split by an
        //      open 2-tile horizontal Deadzone Channel (with Tesla ambush!)
        //    - NW TH Island (`[11..=19] x [10..=18]`) + SE Killbox Island (`[24..=33] x [24..=33]`)
        //    - 12 tight flanking defense compartments -> ~305-324 structural walls naturally!
        // =====================================================================
        ArchStyle::DoubleIslandChannel => {
            let sx = 21 + dw;
            let sy = 21 + dh;
            let ch_lo = sy - 1;
            let ch_hi = sy;

            let mut rooms = vec![
                // 0: NW Queen-Unreachable TH + ST #0 Island (9x9+ deep interior!)
                RectRoomDef::new(RoomRole::TownHall, 11, 10, sx - 1, ch_lo - 2),
                // 1: NW Outer Shield (shields TH island from North/West baiting!)
                RectRoomDef::new(RoomRole::OuterWing, 6, 7, 19 + dw, 8),
                // 2: W-Mid Shield
                RectRoomDef::new(RoomRole::OuterWing, 6, 10, 9, ch_lo - 2),
                // 3: NE Unlureable CC + Firespitter Core
                RectRoomDef::new(RoomRole::CentralCc, sx + 1, 10, 31 + dw, ch_lo - 2),
                // 4: NE Outer Shield
                RectRoomDef::new(RoomRole::OuterWing, sx + 1, 7, 37, 8).with_chamfers(0, 1, 0, 0),
                // 5: E-Upper Shield
                RectRoomDef::new(RoomRole::OuterWing, 33 + dw, 10, 37, ch_lo - 2),
                // 6: Central Horizontal 2-Tile Deadzone Pathing Channel!
                RectRoomDef::new(RoomRole::Deadzone, 6, ch_lo, 37, ch_hi).with_mouth(3, 0, 2),
                // 7: SW-Upper Flank
                RectRoomDef::new(RoomRole::OuterWing, 6, ch_hi + 2, 12, 29),
                // 8: SW-Lower Flank
                RectRoomDef::new(RoomRole::OuterWing, 6, 31, 12, 36).with_chamfers(0, 0, 2, 0),
                // 9: South-Center Upper Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, 14, ch_hi + 2, 22 + dw, 29),
                // 10: South-Center Lower Flank
                RectRoomDef::new(RoomRole::OuterWing, 14, 31, 22 + dw, 36),
                // 11: SE Queen-Unreachable Killbox Island (Monolith + Scatter + Firespitter + ST #1!)
                RectRoomDef::new(RoomRole::Killbox, 24 + dw, ch_hi + 2, 33, 33),
                // 12: Far East-Lower Shield
                RectRoomDef::new(RoomRole::OuterWing, 35, ch_hi + 2, 37, 36),
                // 13: SE South Outer Shield
                RectRoomDef::new(RoomRole::OuterWing, 24 + dw, 35, 33, 37),
            ];
            if (m & 1) != 0 {
                rooms[6].open_mouth = Some((1, 0, 2));
            }
            if (m & 2) != 0 {
                rooms[5] = rooms[5].clone().with_mouth(1, 2, 2);
            }
            if (m & 4) != 0 {
                rooms[7] = rooms[7].clone().with_mouth(3, 2, 2);
            }
            rooms
        }

        // =====================================================================
        // 5. OFFSET C-LABYRINTH (v7 Tightened ~300-318 Structural Walls, `[7..=36] x [7..=36]`):
        //    - 15 brick-bond staggered compartments (ZERO 4-way SWB X-junctions!)
        //    - Eliminates excess perimeter wall teeth via clean internal dividers!
        // =====================================================================
        ArchStyle::OffsetLabyrinth => {
            let dx = dw;
            let dy = dh;
            let mut rooms = vec![
                // Row 0 (North staggered)
                RectRoomDef::new(RoomRole::OuterWing, 7, 7, 13 + dx, 12 + dy)
                    .with_chamfers(2, 0, 0, 0),
                RectRoomDef::new(RoomRole::HeavyFlank, 15 + dx, 7, 21 + dx, 13 + dy),
                // Sealed TH compartment (never open a mouth into TH or exterior_ground floods it!)
                RectRoomDef::new(RoomRole::TownHall, 23 + dx, 7, 30 + dx, 15 + dy),
                RectRoomDef::new(RoomRole::OuterWing, 32 + dx, 7, 36, 15 + dy)
                    .with_chamfers(0, 2, 0, 0),
                // Row 1 (Mid staggered)
                RectRoomDef::new(RoomRole::HeavyFlank, 7, 14 + dy, 13 + dx, 21 + dy)
                    .with_mouth(3, 2, 3),
                RectRoomDef::new(RoomRole::CentralCc, 15 + dx, 15 + dy, 25 + dx, 23 + dy),
                RectRoomDef::new(RoomRole::HeavyFlank, 27 + dx, 17 + dy, 36, 24 + dy)
                    .with_mouth(1, 2, 3),
                // Row 2 (Lower-Mid staggered)
                RectRoomDef::new(RoomRole::OuterWing, 7, 23 + dy, 12 + dx, 29 + dy),
                RectRoomDef::new(RoomRole::Killbox, 14 + dx, 25 + dy, 23 + dx, 31 + dy),
                RectRoomDef::new(RoomRole::OuterWing, 14 + dx, 33 + dy, 23 + dx, 36),
                RectRoomDef::new(RoomRole::HeavyFlank, 25 + dx, 26 + dy, 30 + dx, 36),
                RectRoomDef::new(RoomRole::OuterWing, 32 + dx, 26 + dy, 36, 36)
                    .with_chamfers(0, 0, 0, 2),
                // Row 3 (South-West corner pocket)
                RectRoomDef::new(RoomRole::OuterWing, 7, 31 + dy, 12 + dx, 36)
                    .with_chamfers(0, 0, 2, 0),
            ];
            // Clean internal staggered splits to bring natural walls to ~300-315!
            rooms[6].x1 = 31 + dx;
            rooms.push(RectRoomDef::new(
                RoomRole::OuterWing,
                33 + dx,
                17 + dy,
                36,
                24 + dy,
            ));
            if (d & 1) != 0 {
                rooms[5].x1 = 20 + dx;
                rooms.push(RectRoomDef::new(
                    RoomRole::HeavyFlank,
                    22 + dx,
                    15 + dy,
                    25 + dx,
                    23 + dy,
                ));
            }
            if (m & 1) != 0 {
                rooms[2].open_mouth = None;
                rooms[9].open_mouth = Some((2, 2, 3));
            }
            rooms
        }

        // =====================================================================
        // 6. SPLIT TWIN-RAGE FORTRESS (v5 Anti-Totem Dual-Killbox Architecture):
        //    - NW Killbox Island `[10..=18] x [10..=18]` (TH + Firespitter #0 + Multi-Inf #0 + Scatter #0 + Rage/Invis #0)
        //    - SE Killbox Island `[25..=33] x [25..=33]` (Monolith + Firespitter #1 + Multi-Inf #1 + Scatter #1 + Rage/Poison #1)
        //    - 21.2-tile Euclidean split: ONE Eternal Tome (8.2s) or ONE Overgrowth can NEVER cover both!
        //    - Both Killbox Spell Towers sit at `map_edge >= 11` -> IMPOSSIBLE for opening Queen to bait!
        //    - Central Anti-Lure CC Hub `[20..=23] x [20..=23]` + 2-tile Deadzone Moat flanks!
        // =====================================================================
        ArchStyle::SplitTwinRage => {
            let dx = dw;
            let dy = dh;
            let mut rooms = vec![
                // 0: NW Killbox Island (9x9 interior -> TH + Rage/Invis #0 + Firespitter #0 + Scatter #0 + Multi-Inf #0)
                RectRoomDef::new(RoomRole::TownHall, 10 + dx, 10 + dy, 18 + dx, 18 + dy)
                    .with_chamfers(1, 0, 0, 0),
                // 1: SE Killbox Island (9x9 interior -> Monolith + Rage/Poison #1 + Firespitter #1 + Scatter #1 + Multi-Inf #1)
                RectRoomDef::new(RoomRole::Killbox, 25 + dx, 25 + dy, 33 + dx, 33 + dy)
                    .with_chamfers(0, 0, 0, 1),
                // 2: Central Unlureable CC + Sweeper Hub (dead center `[19..=24]`)
                RectRoomDef::new(RoomRole::CentralCc, 19 + dx, 19 + dy, 24 + dx, 24 + dy),
                // 3: NE Heavy Anti-Air Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 23 + dx, 7, 36, 15 + dy)
                    .with_chamfers(0, 3, 0, 0),
                // 4: SW Heavy Anti-Air Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 7, 28 + dy, 20 + dx, 36)
                    .with_chamfers(0, 0, 3, 0),
                // 5: North-West Shield Strip (shields NW Killbox from edge sniping!)
                RectRoomDef::new(RoomRole::OuterWing, 7, 6, 21 + dx, 8 + dy),
                // 6: West-Upper Shield Wing
                RectRoomDef::new(RoomRole::OuterWing, 6, 10 + dy, 8 + dx, 26 + dy),
                // 7: East-Mid Flank (guards approach into SE Killbox)
                RectRoomDef::new(RoomRole::HeavyFlank, 26 + dx, 17 + dy, 37, 23 + dy),
                // 8: West-Lower Flank (guards approach into SW/NW)
                RectRoomDef::new(RoomRole::HeavyFlank, 10 + dx, 20 + dy, 17 + dx, 26 + dy),
                // 9: East-Lower Outer Shield
                RectRoomDef::new(RoomRole::OuterWing, 35 + dx, 25 + dy, 37, 36),
                // 10: South-East Outer Shield
                RectRoomDef::new(RoomRole::OuterWing, 22 + dx, 35 + dy, 33 + dx, 37),
                // 11: NE-Mid 2-tile Deadzone Moat separating CC from NE Bastion
                RectRoomDef::new(RoomRole::Deadzone, 20 + dx, 16 + dy, 24 + dx, 17 + dy),
                // 12: SW-Mid 2-tile Deadzone Moat separating CC from SW Bastion
                RectRoomDef::new(RoomRole::Deadzone, 19 + dx, 26 + dy, 23 + dx, 27 + dy),
            ];
            if (d & 1) != 0 {
                // Split NE Heavy Bastion into two crisp staggered pockets
                rooms[3].x1 = 29 + dx;
                rooms.push(
                    RectRoomDef::new(RoomRole::OuterWing, 31 + dx, 7, 36, 15 + dy)
                        .with_chamfers(0, 3, 0, 0),
                );
            }
            if (d & 2) != 0 {
                // Split SW Heavy Bastion into two crisp staggered pockets
                rooms[4].x0 = 14 + dx;
                rooms.push(
                    RectRoomDef::new(RoomRole::OuterWing, 7, 28 + dy, 12 + dx, 36)
                        .with_chamfers(0, 0, 3, 0),
                );
            }
            if (m & 1) != 0 {
                rooms[7] = rooms[7].clone().with_mouth(1, 2, 2);
            }
            if (m & 2) != 0 {
                rooms[8] = rooms[8].clone().with_mouth(3, 2, 2);
            }
            rooms
        }

        // =====================================================================
        // 7. PRO 45° DIAMOND MOAT (Fuses r18b 2-tile Deadzone Ring + r18d 45° Diamond!):
        //    - Massive chamfered 45° Diamond Core `[15..=28] x [15..=28]` (ALL tiles >= 15 from map edge!)
        //    - Full 2-tile-wide surrounding Deadzone Ring Moat (zero spawn holes, anti-AQ, anti-Smash!)
        //    - 8 chamfered outer diamond bastions -> non-collinear ADs + zero cardinal/diagonal Giant Arrow lines!
        // =====================================================================
        ArchStyle::DiamondMoat => {
            let cx0 = 15 + dw;
            let cx1 = 28 + dw;
            let cy0 = 15 + dh;
            let cy1 = 28 + dh;
            let mut rooms = vec![
                // 0: Central 45° Chamfered Diamond Fortress Core (TH + CC + BOTH Spell Towers + Firespitters + Scatters!)
                RectRoomDef::new(RoomRole::TownHall, cx0, cy0, cx1, cy1).with_chamfers(2, 2, 2, 2),
                // 1: North Apex Diamond Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 15 + dw, 6, 28 + dw, cy0 - 5)
                    .with_chamfers(1, 1, 0, 0),
                // 2: South Apex Killbox Bastion (Monolith + Scatter/AD!)
                RectRoomDef::new(RoomRole::Killbox, 15 + dw, cy1 + 5, 28 + dw, 37)
                    .with_chamfers(0, 0, 1, 1),
                // 3: West Apex Heavy Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 6, 15 + dh, cx0 - 5, 28 + dh)
                    .with_chamfers(1, 0, 1, 0),
                // 4: East Apex Heavy Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, cx1 + 5, 15 + dh, 37, 28 + dh)
                    .with_chamfers(0, 1, 0, 1),
                // 5: NW Diagonal Wing (7x7+ -> fits 3x3 minor defs & ADs!)
                RectRoomDef::new(RoomRole::OuterWing, 7, 7, 13 + dw, 13 + dh)
                    .with_chamfers(2, 0, 0, 0),
                // 6: NE Diagonal Wing
                RectRoomDef::new(RoomRole::OuterWing, 30 + dw, 7, 36, 13 + dh)
                    .with_chamfers(0, 2, 0, 0),
                // 7: SW Diagonal Wing
                RectRoomDef::new(RoomRole::OuterWing, 7, 30 + dh, 13 + dw, 36)
                    .with_chamfers(0, 0, 2, 0),
                // 8: SE Diagonal Wing
                RectRoomDef::new(RoomRole::OuterWing, 30 + dw, 30 + dh, 36, 36)
                    .with_chamfers(0, 0, 0, 2),
                // 9..=12: 4 clean 2-tile-wide Deadzone Moat strips isolating the Diamond Core!
                RectRoomDef::new(RoomRole::Deadzone, cx0 - 3, cy0 - 3, cx1 + 3, cy0 - 2),
                RectRoomDef::new(RoomRole::Deadzone, cx0 - 3, cy1 + 2, cx1 + 3, cy1 + 3),
                RectRoomDef::new(RoomRole::Deadzone, cx0 - 3, cy0 - 1, cx0 - 2, cy1 + 1),
                RectRoomDef::new(RoomRole::Deadzone, cx1 + 2, cy0 - 1, cx1 + 3, cy1 + 1),
            ];
            if (d & 1) != 0 {
                // Split North apex bastion into two crisp pockets
                let mx = 21 + dw;
                rooms[1].x1 = mx;
                rooms[1].chamfer_ne = 0;
                rooms.push(
                    RectRoomDef::new(RoomRole::OuterWing, mx + 2, 6, 29 + dw, cy0 - 5)
                        .with_chamfers(0, 2, 0, 0),
                );
            }
            if (d & 2) != 0 {
                // Split West apex bastion into two crisp pockets
                let my = 21 + dh;
                rooms[3].y1 = my;
                rooms[3].chamfer_sw = 0;
                rooms.push(
                    RectRoomDef::new(RoomRole::OuterWing, 6, my + 2, cx0 - 5, 29 + dh)
                        .with_chamfers(0, 0, 2, 0),
                );
            }
            if (m & 1) != 0 {
                rooms[3] = rooms[3].clone().with_mouth(3, 1, 2);
            }
            if (m & 2) != 0 {
                rooms[4] = rooms[4].clone().with_mouth(1, 1, 2);
            }
            rooms
        }

        // =====================================================================
        // 8. ANTI-TOTEM HOLLOW RING DONUT (v7 Champs 1 Quad-Ring Architecture):
        //    - Tight Central Unlureable CC + Double-ST/Hero Hub (`[19..=24] x [19..=24]`)
        //    - Full 2-tile-wide Hollow Trap/Tesla/Giga/SAM Ring Moat (`16..=17` & `26..=27`)
        //      forcing BOTH Dragons & Meteor Golems to split 50/50 around the donut!
        //    - 4 Heavy Offset Corner Quadrants (NW TH Bastion, SE Monolith Killbox,
        //      NE & SW Firespitter/Scatter Bastions) -> 26-tile TH-to-Monolith split!
        // =====================================================================
        ArchStyle::HollowRingDonut => {
            let dx = dw;
            let dy = dh;
            // Clamp hub shifts so NW TownHall and SE Killbox quadrants always keep >= 8x8 interior
            // with deep ext_dist > 5.0 slots for TH and Monolith!
            let hx0 = 19 + dx.max(0);
            let hx1 = 24 + dx.min(0);
            let hy0 = 19 + dy.max(0);
            let hy1 = 24 + dy.min(0);
            let mut rooms = vec![
                // 0: Central Unlureable CC + Spell Tower Core Hub (6x6 -> 0 spawn holes!)
                RectRoomDef::new(RoomRole::CentralCc, hx0, hy0, hx1, hy1),
                // 1: NW Town Hall Corner Quadrant (8x8+ interior)
                RectRoomDef::new(RoomRole::TownHall, 7, 7, hx0 - 5, hy0 - 5)
                    .with_chamfers(2, 0, 0, 0),
                // 2: SE Monolith Killbox Quadrant (26t opposite TH!)
                RectRoomDef::new(RoomRole::Killbox, hx1 + 5, hy1 + 5, 36, 36)
                    .with_chamfers(0, 0, 0, 2),
                // 3: NE Heavy Firespitter/Scatter Quadrant
                RectRoomDef::new(RoomRole::HeavyFlank, hx1 + 5, 7, 36, hy0 - 5)
                    .with_chamfers(0, 2, 0, 0),
                // 4: SW Heavy Firespitter/Scatter Quadrant
                RectRoomDef::new(RoomRole::HeavyFlank, 7, hy1 + 5, hx0 - 5, 36)
                    .with_chamfers(0, 0, 2, 0),
                // 5..=6: North Cardinal Ring Wings (split into 2 crisp pockets)
                RectRoomDef::new(RoomRole::OuterWing, hx0 - 3, 7, 21 + dx, hy0 - 5),
                RectRoomDef::new(RoomRole::OuterWing, 23 + dx, 7, hx1 + 3, hy0 - 5),
                // 7..=8: South Cardinal Ring Wings
                RectRoomDef::new(RoomRole::OuterWing, hx0 - 3, hy1 + 5, 21 + dx, 36),
                RectRoomDef::new(RoomRole::OuterWing, 23 + dx, hy1 + 5, hx1 + 3, 36),
                // 9..=10: West Cardinal Ring Wings
                RectRoomDef::new(RoomRole::OuterWing, 7, hy0 - 3, hx0 - 5, 21 + dy),
                RectRoomDef::new(RoomRole::OuterWing, 7, 23 + dy, hx0 - 5, hy1 + 3),
                // 11..=12: East Cardinal Ring Wings
                RectRoomDef::new(RoomRole::OuterWing, hx1 + 5, hy0 - 3, 36, 21 + dy),
                RectRoomDef::new(RoomRole::OuterWing, hx1 + 5, 23 + dy, 36, hy1 + 3),
                // 13..=16: Full 2-tile-wide Hollow Trap Ring Moat around central hub!
                RectRoomDef::new(RoomRole::Deadzone, hx0 - 3, hy0 - 3, hx1 + 3, hy0 - 2),
                RectRoomDef::new(RoomRole::Deadzone, hx0 - 3, hy1 + 2, hx1 + 3, hy1 + 3),
                RectRoomDef::new(RoomRole::Deadzone, hx0 - 3, hy0 - 1, hx0 - 2, hy1 + 1),
                RectRoomDef::new(RoomRole::Deadzone, hx1 + 2, hy0 - 1, hx1 + 3, hy1 + 1),
            ];
            if (m & 1) != 0 {
                rooms[5] = rooms[5].clone().with_mouth(0, 1, 2);
            }
            if (m & 2) != 0 {
                rooms[8] = rooms[8].clone().with_mouth(2, 1, 2);
            }
            if (m & 4) != 0 {
                rooms[9] = rooms[9].clone().with_mouth(3, 1, 2);
            }
            rooms
        }

        // =====================================================================
        // 9. ASYMMETRIC ANTI-2 BOX (v7 Pro CWL Offset Anti-2 Teaser Fortress):
        //    - Offset SE Town Hall Bastion (`[24..=33] x [24..=33]`, 10x10!) shielded on outer
        //      rims by shield wings & isolated on NW by a 2-tile L-Deadzone Trench (`21..=22`)!
        //    - Opposite NW Heavy Killbox (`[10..=19] x [10..=19]`, 10x10!) stacked with Monolith +
        //      Scattershots + Firespitter + Rage/Poison + deep Unlureable CC!
        //    - Forces an impossible CWL Anti-2 Tome dilemma (enter TH -> die to NW killbox;
        //      enter NW -> stall on 2-tile L-trench for a 1-star CWL hold!)
        // =====================================================================
        ArchStyle::AsymmetricAntiTwoBox => {
            let dx = dw;
            let dy = dh;
            let tx = 21 + dx; // L-trench x: [tx..=tx+1]
            let ty = 21 + dy; // L-trench y: [ty..=ty+1]
            let mut rooms = vec![
                // 0: Offset SE Town Hall + Invis/Rage Bastion (10x10 interior, deep edge >= 10!)
                RectRoomDef::new(RoomRole::TownHall, tx + 3, ty + 3, 33, 33)
                    .with_chamfers(0, 0, 0, 2),
                // 1: Opposite NW Monolith + Double-Scatter/Firespitter Heavy Killbox (10x10!)
                RectRoomDef::new(RoomRole::Killbox, 10, 10, tx - 2, ty - 2)
                    .with_chamfers(2, 0, 0, 0),
                // 2: Central-NE Unlureable CC + Firespitter Hub (edge >= 12 -> 100% unlureable!)
                RectRoomDef::new(RoomRole::CentralCc, tx + 3, 12, 31, ty - 2),
                // 3: SW Heavy Flank Bastion (guards approach across the L-trench!)
                RectRoomDef::new(RoomRole::HeavyFlank, 11, ty + 3, tx - 2, 32),
                // 4..=5: 2-tile L-Shaped Deadzone Trench separating SE TH from NW Killbox!
                RectRoomDef::new(RoomRole::Deadzone, tx, ty, tx + 1, 36),
                RectRoomDef::new(RoomRole::Deadzone, tx + 2, ty, 36, ty + 1),
                // 6: North-West Outer Wing (4t tall -> fits 3x3 defenses/storages!)
                RectRoomDef::new(RoomRole::OuterWing, 6, 6, tx - 2, 8).with_chamfers(1, 0, 0, 0),
                // 7: North-East Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, tx, 6, 36, 10).with_chamfers(0, 2, 0, 0),
                // 8: West-Upper Outer Wing (3t wide -> fits 3x3 defenses!)
                RectRoomDef::new(RoomRole::OuterWing, 6, 10, 8, ty - 2),
                // 9: West-Lower Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, 6, ty, 9, 36).with_chamfers(0, 0, 2, 0),
                // 10: East-Upper Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, 33, 12, 36, ty - 2),
                // 11: South-West Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, 11, 34, tx - 2, 36),
                // 12: Far SE Outer Rim Shield (3t wide -> protects SE TH from edge Queen/ST bait!)
                RectRoomDef::new(RoomRole::OuterWing, 35, ty + 3, 37, 37).with_chamfers(0, 0, 0, 1),
                RectRoomDef::new(RoomRole::OuterWing, tx + 3, 35, 33, 37),
            ];
            if (m & 1) != 0 {
                rooms[10] = rooms[10].clone().with_mouth(1, 2, 2);
            }
            if (m & 2) != 0 {
                rooms[9] = rooms[9].clone().with_mouth(3, 2, 2);
            }
            rooms
        }

        // =====================================================================
        // 10. ANTI-TOTEM WIDE SPREAD (v8 Wide `[5..=38] x [5..=38]` Anti-Totem Grid):
        //    - Specifically engineered to starve 5.0-tile Totem Spells & 8.2s Eternal Tomes!
        //    - Wide 34x34 compartment grid with 13 generous staggered pockets so every key
        //      air defense sits >= 6.2 tiles apart (1 Totem Spell distracts <= 2-3 defenses!)
        //    - Deep Central Unlureable CC Hub (`[18..=25] x [18..=25]`) for Lava Hound / Witch+HH!
        //    - NW TH Island & SE Monolith Killbox separated by ~25 tiles across the full diagonal!
        // =====================================================================
        ArchStyle::AntiTotemSpread => {
            let dx = dw;
            let dy = dh;
            let mut rooms = vec![
                // 0: Dead-center Unlureable CC + Sweeper Hub (edge >= 18!)
                RectRoomDef::new(RoomRole::CentralCc, 18 + dx, 18 + dy, 25 + dx, 25 + dy),
                // 1: NW Wide Town Hall Compartment (`[9..=16] x [9..=16]`)
                RectRoomDef::new(RoomRole::TownHall, 9 + dx, 9 + dy, 16 + dx, 16 + dy)
                    .with_chamfers(2, 0, 0, 0),
                // 2: SE Wide Monolith Killbox (`[27..=34] x [27..=34]`, 25t from TH!)
                RectRoomDef::new(RoomRole::Killbox, 27 + dx, 27 + dy, 34 + dx, 34 + dy)
                    .with_chamfers(0, 0, 0, 2),
                // 3: NE Wide Heavy Air Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 27 + dx, 9 + dy, 35, 16 + dy)
                    .with_chamfers(0, 2, 0, 0),
                // 4: SW Wide Heavy Air Bastion
                RectRoomDef::new(RoomRole::HeavyFlank, 8, 27 + dy, 16 + dx, 35)
                    .with_chamfers(0, 0, 2, 0),
                // 5: North-Center Wide Wing
                RectRoomDef::new(RoomRole::HeavyFlank, 18 + dx, 6, 25 + dx, 16 + dy),
                // 6: South-Center Wide Wing
                RectRoomDef::new(RoomRole::HeavyFlank, 18 + dx, 27 + dy, 25 + dx, 37),
                // 7: West-Center Wide Wing
                RectRoomDef::new(RoomRole::OuterWing, 6, 18 + dy, 16 + dx, 25 + dy),
                // 8: East-Center Wide Wing
                RectRoomDef::new(RoomRole::OuterWing, 27 + dx, 18 + dy, 37, 25 + dy),
                // 9..=12: 4 Outer Diagonal Shield Wings (`[6..=37]`) -> ~300-316 natural walls!
                RectRoomDef::new(RoomRole::OuterWing, 6, 6, 16 + dx, 7 + dy),
                RectRoomDef::new(RoomRole::OuterWing, 27 + dx, 6, 37, 7 + dy),
                RectRoomDef::new(RoomRole::OuterWing, 6, 36 + dy, 16 + dx, 37),
                RectRoomDef::new(RoomRole::OuterWing, 27 + dx, 36 + dy, 37, 37),
            ];
            if (d & 1) != 0 {
                rooms[5].y1 = 11 + dy;
                rooms.push(RectRoomDef::new(
                    RoomRole::OuterWing,
                    18 + dx,
                    13 + dy,
                    25 + dx,
                    16 + dy,
                ));
            }
            if (d & 2) != 0 {
                rooms[6].y0 = 32 + dy;
                rooms.push(RectRoomDef::new(
                    RoomRole::OuterWing,
                    18 + dx,
                    27 + dy,
                    25 + dx,
                    30 + dy,
                ));
            }
            if (m & 1) != 0 {
                rooms[7] = rooms[7].clone().with_mouth(3, 2, 3);
            }
            if (m & 2) != 0 {
                rooms[8] = rooms[8].clone().with_mouth(1, 2, 3);
            }
            rooms
        }
    }
}

pub fn build_skeleton(genome: &BaseGenome) -> WallSkeleton {
    let raw_rooms = canonical_rooms(genome);
    let sx = genome.shift_x.clamp(-2, 2);
    let sy = genome.shift_y.clamp(-2, 2);

    let mut canon_room: [[Option<usize>; VILLAGE as usize]; VILLAGE as usize] =
        [[None; VILLAGE as usize]; VILLAGE as usize];
    for (rid, r) in raw_rooms.iter().enumerate() {
        for y in r.y0.max(4)..=r.y1.min(VILLAGE - 5) {
            for x in r.x0.max(4)..=r.x1.min(VILLAGE - 5) {
                if r.contains_interior(x, y) && canon_room[y as usize][x as usize].is_none() {
                    canon_room[y as usize][x as usize] = Some(rid);
                }
            }
        }
    }

    let mut canon_wall = [[false; VILLAGE as usize]; VILLAGE as usize];
    for y in 3..(VILLAGE - 3) {
        for x in 3..(VILLAGE - 3) {
            if canon_room[y as usize][x as usize].is_some() {
                continue;
            }
            let mut touches_room = false;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x + dx;
                    let ny = y + dy;
                    if (0..VILLAGE).contains(&nx)
                        && (0..VILLAGE).contains(&ny)
                        && canon_room[ny as usize][nx as usize].is_some()
                    {
                        touches_room = true;
                        break;
                    }
                }
                if touches_room {
                    break;
                }
            }
            if touches_room {
                canon_wall[y as usize][x as usize] = true;
            }
        }
    }

    let mut mouth_map: Vec<Vec<(i32, i32)>> = vec![Vec::new(); raw_rooms.len()];
    for (rid, r) in raw_rooms.iter().enumerate() {
        let Some((side, offset, width)) = r.open_mouth else {
            continue;
        };
        let w = width.clamp(2, 4);
        match side {
            0 => {
                let wy = r.y0 - 1;
                let x_start = (r.x0 + offset).clamp(r.x0 + 1, (r.x1 - w).max(r.x0 + 1));
                for x in x_start..(x_start + w).min(r.x1) {
                    if (3..VILLAGE - 3).contains(&wy)
                        && canon_wall[wy as usize][x as usize]
                        && (r.role == RoomRole::Deadzone
                            || canon_room[(wy - 1) as usize][x as usize].is_none())
                    {
                        canon_wall[wy as usize][x as usize] = false;
                        mouth_map[rid].push((x, wy));
                    }
                }
            }
            2 => {
                let wy = r.y1 + 1;
                let x_start = (r.x0 + offset).clamp(r.x0 + 1, (r.x1 - w).max(r.x0 + 1));
                for x in x_start..(x_start + w).min(r.x1) {
                    if (3..VILLAGE - 3).contains(&wy)
                        && canon_wall[wy as usize][x as usize]
                        && (r.role == RoomRole::Deadzone
                            || canon_room[(wy + 1) as usize][x as usize].is_none())
                    {
                        canon_wall[wy as usize][x as usize] = false;
                        mouth_map[rid].push((x, wy));
                    }
                }
            }
            3 => {
                let wx = r.x0 - 1;
                let y_start = (r.y0 + offset).clamp(r.y0 + 1, (r.y1 - w).max(r.y0 + 1));
                for y in y_start..(y_start + w).min(r.y1) {
                    if (3..VILLAGE - 3).contains(&wx)
                        && canon_wall[y as usize][wx as usize]
                        && (r.role == RoomRole::Deadzone
                            || canon_room[y as usize][(wx - 1) as usize].is_none())
                    {
                        canon_wall[y as usize][wx as usize] = false;
                        mouth_map[rid].push((wx, y));
                    }
                }
            }
            _ => {
                let wx = r.x1 + 1;
                let y_start = (r.y0 + offset).clamp(r.y0 + 1, (r.y1 - w).max(r.y0 + 1));
                for y in y_start..(y_start + w).min(r.y1) {
                    if (3..VILLAGE - 3).contains(&wx)
                        && canon_wall[y as usize][wx as usize]
                        && (r.role == RoomRole::Deadzone
                            || canon_room[y as usize][(wx + 1) as usize].is_none())
                    {
                        canon_wall[y as usize][wx as usize] = false;
                        mouth_map[rid].push((wx, y));
                    }
                }
            }
        }
    }

    prune_2x2_corners(&mut canon_wall, &canon_room);
    prune_1tile_alleys(&mut canon_wall);

    let mut skel = WallSkeleton {
        grid: [[false; VILLAGE as usize]; VILLAGE as usize],
        interior: [[false; VILLAGE as usize]; VILLAGE as usize],
        room_id: [[None; VILLAGE as usize]; VILLAGE as usize],
        rooms: Vec::with_capacity(raw_rooms.len()),
        wall_count: 0,
    };

    let mut room_tiles: Vec<Vec<(i32, i32)>> = vec![Vec::new(); raw_rooms.len()];
    let mut room_mouths: Vec<Vec<(i32, i32)>> = vec![Vec::new(); raw_rooms.len()];

    let xform = |x: i32, y: i32| -> Option<(i32, i32)> {
        let (dx, dy) = d4_tile(x, y, genome.rotation, genome.mirror_x);
        let fx = dx + sx;
        let fy = dy + sy;
        if (0..VILLAGE).contains(&fx) && (0..VILLAGE).contains(&fy) {
            Some((fx, fy))
        } else {
            None
        }
    };

    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if let Some((fx, fy)) = xform(x, y) {
                if canon_wall[y as usize][x as usize] {
                    skel.set_wall(fx, fy, true);
                }
                if let Some(rid) = canon_room[y as usize][x as usize] {
                    skel.interior[fy as usize][fx as usize] = true;
                    skel.room_id[fy as usize][fx as usize] = Some(rid);
                    room_tiles[rid].push((fx, fy));
                }
            }
        }
    }

    for (rid, r) in raw_rooms.iter().enumerate() {
        for &(mx, my) in &mouth_map[rid] {
            if let Some((fx, fy)) = xform(mx, my) {
                room_mouths[rid].push((fx, fy));
            }
        }
        let tiles = std::mem::take(&mut room_tiles[rid]);
        if tiles.is_empty() {
            continue;
        }
        let mut x0 = VILLAGE;
        let mut y0 = VILLAGE;
        let mut x1 = 0;
        let mut y1 = 0;
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        for &(tx, ty) in &tiles {
            x0 = x0.min(tx);
            y0 = y0.min(ty);
            x1 = x1.max(tx);
            y1 = y1.max(ty);
            sum_x += tx as f64 + 0.5;
            sum_y += ty as f64 + 0.5;
        }
        let n = tiles.len() as f64;
        let mouths = std::mem::take(&mut room_mouths[rid]);
        skel.rooms.push(RoomSpec {
            id: rid,
            role: r.role,
            x0,
            y0,
            x1,
            y1,
            center: (sum_x / n, sum_y / n),
            tiles,
            has_open_mouth: !mouths.is_empty(),
            mouth_tiles: mouths,
        });
    }

    trim_excess_walls(&mut skel);
    skel
}

fn prune_2x2_corners(
    walls: &mut [[bool; VILLAGE as usize]; VILLAGE as usize],
    rooms: &[[Option<usize>; VILLAGE as usize]; VILLAGE as usize],
) {
    for _pass in 0..4 {
        let mut changed = false;
        for y in 0..(VILLAGE - 1) {
            for x in 0..(VILLAGE - 1) {
                if walls[y as usize][x as usize]
                    && walls[y as usize][(x + 1) as usize]
                    && walls[(y + 1) as usize][x as usize]
                    && walls[(y + 1) as usize][(x + 1) as usize]
                {
                    let corners = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
                    let mut best = None;
                    let mut best_score = usize::MAX;
                    for &(cx, cy) in &corners {
                        let mut orth_rooms = 0;
                        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let nx = cx + dx;
                            let ny = cy + dy;
                            if (0..VILLAGE).contains(&nx)
                                && (0..VILLAGE).contains(&ny)
                                && rooms[ny as usize][nx as usize].is_some()
                            {
                                orth_rooms += 1;
                            }
                        }
                        if orth_rooms < best_score {
                            best_score = orth_rooms;
                            best = Some((cx, cy));
                        }
                    }
                    if let Some((rx, ry)) = best {
                        walls[ry as usize][rx as usize] = false;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn prune_1tile_alleys(walls: &mut [[bool; VILLAGE as usize]; VILLAGE as usize]) {
    for _pass in 0..4 {
        let mut changed = false;
        for y in 1..(VILLAGE - 1) {
            for x in 1..(VILLAGE - 1) {
                if walls[y as usize][x as usize] {
                    continue;
                }
                let h_alley = walls[(y - 1) as usize][x as usize]
                    && walls[(y + 1) as usize][x as usize]
                    && ((walls[(y - 1) as usize][(x - 1) as usize]
                        && walls[(y + 1) as usize][(x - 1) as usize])
                        || (walls[(y - 1) as usize][(x + 1) as usize]
                            && walls[(y + 1) as usize][(x + 1) as usize]));
                let v_alley = walls[y as usize][(x - 1) as usize]
                    && walls[y as usize][(x + 1) as usize]
                    && ((walls[(y - 1) as usize][(x - 1) as usize]
                        && walls[(y - 1) as usize][(x + 1) as usize])
                        || (walls[(y + 1) as usize][(x - 1) as usize]
                            && walls[(y + 1) as usize][(x + 1) as usize]));
                if h_alley {
                    // Remove the wall tile with fewer neighbors (keeps main compartment intact)
                    let cands = [(x, y - 1), (x, y + 1)];
                    let &(rx, ry) = cands
                        .iter()
                        .min_by_key(|&&(cx, cy)| {
                            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .iter()
                                .filter(|&&(dx, dy)| {
                                    let nx = cx + dx;
                                    let ny = cy + dy;
                                    (0..VILLAGE).contains(&nx)
                                        && (0..VILLAGE).contains(&ny)
                                        && walls[ny as usize][nx as usize]
                                })
                                .count()
                        })
                        .unwrap();
                    walls[ry as usize][rx as usize] = false;
                    changed = true;
                } else if v_alley {
                    let cands = [(x - 1, y), (x + 1, y)];
                    let &(rx, ry) = cands
                        .iter()
                        .min_by_key(|&&(cx, cy)| {
                            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .iter()
                                .filter(|&&(dx, dy)| {
                                    let nx = cx + dx;
                                    let ny = cy + dy;
                                    (0..VILLAGE).contains(&nx)
                                        && (0..VILLAGE).contains(&ny)
                                        && walls[ny as usize][nx as usize]
                                })
                                .count()
                        })
                        .unwrap();
                    walls[ry as usize][rx as usize] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn trim_excess_walls(skel: &mut WallSkeleton) {
    while skel.wall_count > WALL_BUDGET_TH17 {
        let mut candidate = None;
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if skel.is_wall(x, y) && skel.orth_neighbors(x, y) <= 1 {
                    candidate = Some((x, y));
                    break;
                }
            }
            if candidate.is_some() {
                break;
            }
        }
        if let Some((x, y)) = candidate {
            skel.set_wall(x, y, false);
            continue;
        }
        let mut outer_straight = None;
        for y in 1..(VILLAGE - 1) {
            for x in 1..(VILLAGE - 1) {
                if !skel.is_wall(x, y) {
                    continue;
                }
                let h = skel.is_wall(x - 1, y)
                    && skel.is_wall(x + 1, y)
                    && !skel.is_wall(x, y - 1)
                    && !skel.is_wall(x, y + 1);
                let v = skel.is_wall(x, y - 1)
                    && skel.is_wall(x, y + 1)
                    && !skel.is_wall(x - 1, y)
                    && !skel.is_wall(x + 1, y);
                if !(h || v) {
                    continue;
                }
                let touches_ext = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                    !skel.is_wall(x + dx, y + dy)
                        && !skel.interior[(y + dy) as usize][(x + dx) as usize]
                });
                if touches_ext {
                    outer_straight = Some((x, y));
                    break;
                }
            }
            if outer_straight.is_some() {
                break;
            }
        }
        if let Some((x, y)) = outer_straight {
            skel.set_wall(x, y, false);
        } else {
            break;
        }
    }
}

fn is_enclosed_by_3_rays(skel: &WallSkeleton, x: i32, y: i32) -> bool {
    let mut rays_hit = 0;
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        for step in 1..=10 {
            let nx = x + dx * step;
            let ny = y + dy * step;
            if !(0..VILLAGE).contains(&nx) || !(0..VILLAGE).contains(&ny) {
                break;
            }
            if skel.is_wall(nx, ny) {
                rays_hit += 1;
                break;
            }
        }
    }
    rays_hit >= 3
}

/// Finish exact 325-wall count AFTER buildings are placed using ONLY authentic pro techniques:
/// 1. Connected 2-5 tile **Anti-SWB Wall Spurs / L-Hooks** extending cleanly outward from
///    existing exterior wall corners/midpoints (NEVER 2x2 blobs, NEVER 1-tile alleys, NEVER
///    random single wall dots on `y=0..=2` or `x=0..=2`!).
/// 2. Clean 2-5 tile **Exterior Flanking Fences** wrapping exposed outer perimeter defenses
///    at distance 3..=5 from outer walls (strictly inside `[4..=39] x [4..=39]`).
/// 3. Final exact-budget anti-WB corner spacers strictly inside `[4..=39] x [4..=39]`.
pub fn finish_exact_walls(
    skel: &mut WallSkeleton,
    occupied: &[[bool; VILLAGE as usize]; VILLAGE as usize],
    rng: &mut Rng64,
) {
    // A declared entrance must never become a convenient wall-budget filler.
    let mut reserved = *occupied;
    for &(x, y) in skel.rooms.iter().flat_map(|r| &r.mouth_tiles) {
        reserved[y as usize][x as usize] = true;
    }
    let occupied = &reserved;
    // Pass 1: Grow clean connected anti-SWB wall spurs/hooks (length 2..=5) outward from
    // exterior wall tiles into unoccupied exterior space (strictly inside [4..=39])!
    // Because spurs are 4-connected to existing walls (orth_neighbors >= 1), they look like
    // real pro anti-Wall-Breaker hooks (`r18c`/`rb02`) instead of ugly scattered dots!
    let mut anchors: Vec<(i32, i32, i32, i32)> = Vec::new();
    for y in 5..(VILLAGE - 5) {
        for x in 5..(VILLAGE - 5) {
            if !skel.is_wall(x, y) {
                continue;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if (4..VILLAGE - 4).contains(&nx)
                    && (4..VILLAGE - 4).contains(&ny)
                    && !occupied[ny as usize][nx as usize]
                    && !skel.is_wall(nx, ny)
                    && !skel.interior[ny as usize][nx as usize]
                {
                    // Must not run parallel adjacent to another wall (prevents 2x2 & 1-tile alleys!)
                    let px = -dy;
                    let py = dx;
                    if !skel.is_wall(nx + px, ny + py) && !skel.is_wall(nx - px, ny - py) {
                        anchors.push((nx, ny, dx, dy));
                    }
                }
            }
        }
    }
    rng.shuffle(&mut anchors);

    let mut spur_roots: Vec<(i32, i32)> = Vec::new();
    for &(sx, sy, dx, dy) in &anchors {
        if skel.wall_count >= WALL_BUDGET_TH17 {
            break;
        }
        // Space spurs at least 6 tiles apart and keep them short (2 tiles max -> crisp anti-SWB corner hooks!)
        if spur_roots
            .iter()
            .any(|&(rx, ry)| (rx - sx).abs() + (ry - sy).abs() < 6)
        {
            continue;
        }
        let max_len = rng
            .range_i32(2, 2)
            .min((WALL_BUDGET_TH17 - skel.wall_count) as i32);
        let mut placed_any = false;
        let mut cx = sx;
        let mut cy = sy;
        for step in 0..max_len {
            if skel.wall_count >= WALL_BUDGET_TH17 {
                break;
            }
            if !(4..VILLAGE - 4).contains(&cx)
                || !(4..VILLAGE - 4).contains(&cy)
                || occupied[cy as usize][cx as usize]
                || skel.is_wall(cx, cy)
                || skel.interior[cy as usize][cx as usize]
                || skel.would_make_2x2(cx, cy)
                || skel.would_make_1tile_alley(cx, cy)
            {
                break;
            }
            // Don't touch an unrelated wall ahead or sideways (prevents ugly accidental alleys)
            if step > 0 && skel.orth_neighbors(cx, cy) > 1 {
                break;
            }
            skel.set_wall(cx, cy, true);
            placed_any = true;
            // After 2 tiles, optionally turn 90 degrees into a clean L-hook (anti-SWB pocket!)
            if step == 1 && rng.chance(0.55) {
                let turn = if rng.chance(0.5) { 1 } else { -1 };
                let ndx = -dy * turn;
                let ndy = dx * turn;
                cx += ndx;
                cy += ndy;
            } else {
                cx += dx;
                cy += dy;
            }
        }
        if placed_any {
            spur_roots.push((sx, sy));
        }
    }

    // Pass 2: Clean connected 3-6 tile exterior baffle segments shielding outer flanks
    // strictly inside [4..=39] x [4..=39] (zero single border dots, zero alleys, zero blobs!)
    if skel.wall_count < WALL_BUDGET_TH17 {
        let mut seg_starts: Vec<(i32, i32, i32, i32)> = Vec::new();
        for y in 4..(VILLAGE - 4) {
            for x in 4..(VILLAGE - 4) {
                if occupied[y as usize][x as usize]
                    || skel.is_wall(x, y)
                    || skel.interior[y as usize][x as usize]
                {
                    continue;
                }
                let near_wall_2 =
                    (-2..=2).any(|dy| (-2..=2).any(|dx| skel.is_wall(x + dx, y + dy)));
                let near_wall_5 =
                    (-5..=5).any(|dy| (-5..=5).any(|dx| skel.is_wall(x + dx, y + dy)));
                if !near_wall_2 && near_wall_5 {
                    seg_starts.push((x, y, 1, 0));
                    seg_starts.push((x, y, 0, 1));
                }
            }
        }
        rng.shuffle(&mut seg_starts);
        for &(sx, sy, dx, dy) in &seg_starts {
            if skel.wall_count >= WALL_BUDGET_TH17 {
                break;
            }
            let rem = (WALL_BUDGET_TH17 - skel.wall_count) as i32;
            let len = rng.range_i32(3, 5).min(rem);
            if len < 2 {
                break;
            }
            let mut ok = true;
            let mut coords = Vec::with_capacity(len as usize);
            for k in 0..len {
                let cx = sx + dx * k;
                let cy = sy + dy * k;
                if !(4..VILLAGE - 4).contains(&cx)
                    || !(4..VILLAGE - 4).contains(&cy)
                    || occupied[cy as usize][cx as usize]
                    || skel.is_wall(cx, cy)
                    || skel.interior[cy as usize][cx as usize]
                    || (-2..=2).any(|oy| {
                        (-2..=2).any(|ox| {
                            let nx = cx + ox;
                            let ny = cy + oy;
                            (0..VILLAGE).contains(&nx)
                                && (0..VILLAGE).contains(&ny)
                                && (skel.is_wall(nx, ny) || skel.interior[ny as usize][nx as usize])
                        })
                    })
                    || is_enclosed_by_3_rays(skel, cx, cy)
                {
                    ok = false;
                    break;
                }
                coords.push((cx, cy));
            }
            if ok {
                for &(cx, cy) in &coords {
                    skel.set_wall(cx, cy, true);
                }
            }
        }
    }

    // Pass 3: Tight residual exact-325 finish (strictly inside [3..=40] x [3..=40], NEVER on border 0..=2!)
    if skel.wall_count < WALL_BUDGET_TH17 {
        let mut cands: Vec<(i32, i32)> = Vec::new();
        for y in 3..(VILLAGE - 3) {
            for x in 3..(VILLAGE - 3) {
                if occupied[y as usize][x as usize]
                    || skel.is_wall(x, y)
                    || skel.interior[y as usize][x as usize]
                {
                    continue;
                }
                if !is_enclosed_by_3_rays(skel, x, y) {
                    cands.push((x, y));
                }
            }
        }
        rng.shuffle(&mut cands);
        // Prefer extending existing exterior spurs/baffles (orth_neighbors == 1) before isolated tiles!
        cands.sort_by_key(|&(x, y)| {
            let n = skel.orth_neighbors(x, y);
            if n == 1 {
                0
            } else if n == 0 {
                1
            } else {
                2
            }
        });
        for &(x, y) in &cands {
            if skel.wall_count >= WALL_BUDGET_TH17 {
                break;
            }
            if !skel.would_make_2x2(x, y)
                && !skel.would_make_1tile_alley(x, y)
                && !is_enclosed_by_3_rays(skel, x, y)
            {
                skel.set_wall(x, y, true);
                // Ensure placing (x, y) did not create ANY degree-0 3-ray stub anywhere on the map!
                let mut broke = false;
                for sy in 1..(VILLAGE - 1) {
                    for sx in 1..(VILLAGE - 1) {
                        if skel.is_wall(sx, sy)
                            && skel.orth_neighbors(sx, sy) == 0
                            && is_enclosed_by_3_rays(skel, sx, sy)
                        {
                            broke = true;
                            break;
                        }
                    }
                    if broke {
                        break;
                    }
                }
                if broke {
                    skel.set_wall(x, y, false);
                }
            }
        }
    }
}
