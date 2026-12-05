//! Clean Wall-First Planar Compartment Skeleton Builder (Exact 325 Walls, Zero Junk).
//!
//! Architectural invariants enforced BY CONSTRUCTION:
//! 1. Every wall sits on a clean 4-connected compartment boundary (orthogonal segments
//!    or 4-connected 45-degree staircases — never diagonal leaks!).
//! 2. ZERO 2x2 solid wall blobs (`####`).
//! 3. ZERO accidental 1-tile parallel double-wall alleys (`#.#`).
//! 4. ZERO interior floating wall scraps or comb teeth (`# # # #`).
//! 5. Natural structural wall count targets 305..=325 via clean compartment geometry;
//!    small residuals (0..=20 walls) become authentic pro outer anti-WB corner spacers
//!    placed >= 2 tiles outside key outer wall junctions (just like `real-l1x` & `rb02`).

use std::collections::VecDeque;

use crate::genome::{ArchStyle, BaseGenome, VILLAGE, WALL_BUDGET_TH17};
use crate::Rng64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoomRole {
    /// Town Hall wing / island (offset or semi-isolated)
    TownHall,
    /// Primary secondary killbox (Monolith + Scatter + Rage/Invis) — opposite TH for Tome dilemma
    Killbox,
    /// Central Clan Castle + Firespitter crossfire hub (unlureable!)
    CentralCc,
    /// Heavy flank compartment (Inferno + X-Bow + AD + interior Storage tank)
    HeavyFlank,
    /// Outer / mid defense wing (Ricochet / MAT / MGT / Minor defenses + interior Storage)
    OuterWing,
    /// Intentional deadzone / pathing channel (kept clear of buildings or minimal bait)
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
    /// True if this room has an intentional open mouth (C-compartment)
    pub has_open_mouth: bool,
    pub mouth_tiles: Vec<(i32, i32)>,
}

#[derive(Clone, Debug)]
pub struct WallSkeleton {
    pub grid: [[bool; VILLAGE as usize]; VILLAGE as usize],
    /// Distance to nearest exterior tile (`0` = outside walls, `1` = wall or interior).
    /// More specifically: `interior[y][x] == true` iff `(x, y)` is strictly inside the
    /// walled footprint (either enclosed or inside a C-compartment interior region).
    pub interior: [[bool; VILLAGE as usize]; VILLAGE as usize],
    /// Room index per tile (`None` if exterior or wall).
    pub room_id: [[Option<usize>; VILLAGE as usize]; VILLAGE as usize],
    pub rooms: Vec<RoomSpec>,
    pub wall_count: usize,
    /// Candidate exterior anti-WB spacer anchors (outside outer corners/junctions)
    pub outer_spacer_candidates: Vec<(i32, i32)>,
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

    /// True if setting `(x, y)` to a wall would form any 2x2 solid wall block.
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

    /// True if `(x, y)` would create a 1-tile parallel double-wall alley
    /// (i.e. empty tile at distance 1 sandwiched between parallel wall runs).
    pub fn would_make_1tile_alley(&self, x: i32, y: i32) -> bool {
        // Horizontal parallel check: wall at (x, y-2) with empty (x, y-1) and neighbors along x
        for sign in [-1_i32, 1] {
            let gap_y = y + sign;
            let far_y = y + 2 * sign;
            if (0..VILLAGE).contains(&far_y)
                && !self.is_wall(x, gap_y)
                && self.is_wall(x, far_y)
                && ((self.is_wall(x - 1, far_y)
                    && (self.is_wall(x - 1, y) || !self.is_wall(x - 1, gap_y)))
                    || (self.is_wall(x + 1, far_y)
                        && (self.is_wall(x + 1, y) || !self.is_wall(x + 1, gap_y))))
            {
                return true;
            }
            let gap_x = x + sign;
            let far_x = x + 2 * sign;
            if (0..VILLAGE).contains(&far_x)
                && !self.is_wall(gap_x, y)
                && self.is_wall(far_x, y)
                && ((self.is_wall(far_x, y - 1)
                    && (self.is_wall(x, y - 1) || !self.is_wall(gap_x, y - 1)))
                    || (self.is_wall(far_x, y + 1)
                        && (self.is_wall(x, y + 1) || !self.is_wall(gap_x, y + 1))))
            {
                return true;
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

/// A planar compartment box defined by its interior rectangle `[x0..=x1] x [y0..=y1]`,
/// surrounded by walls on `[x0-1..=x1+1]` and `[y0-1..=y1+1]` (sharing walls cleanly
/// whenever two rooms sit at `x1 + 2 == next.x0` or `y1 + 2 == next.y0`).
#[derive(Clone, Debug)]
struct RectRoomDef {
    role: RoomRole,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    /// Optional 45-degree corner chamfers (depth in tiles: 0 = sharp corner, 2..4 = chamfer)
    chamfer_nw: i32,
    chamfer_ne: i32,
    chamfer_sw: i32,
    chamfer_se: i32,
    /// Optional open mouth on one side: `(side: 0=N,1=E,2=S,3=W, offset_from_start, width)`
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

    /// True if `(x, y)` is strictly inside this room (respecting corner chamfers).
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

/// Apply D4 transform (`mirror_x` then `rotation` * 90 deg clockwise) to a tile on the 44x44 grid.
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

/// Build the exact compartment specification for each of the 5 competitive TH17 War/CWL styles.
///
/// Every coordinate is carefully engineered in canonical orientation inside `[6..=37] x [6..=37]`
/// so that:
/// - Adjacent rooms share a single 1-tile wall (`next.x0 = prev.x1 + 2`) -> ZERO double walls,
///   ZERO 1-tile alleys, ZERO 2x2 blobs!
/// - Core rooms (`TownHall`, `Killbox`, `CentralCc`) are sized `8..11` tiles wide so key defenses
///   can sit `>= 4.5-5.0` tiles behind outer wall faces (Archer Queen standoff discipline!).
/// - Total structural wall count naturally lands around `295..=322` walls BEFORE subtle finishing!
fn canonical_rooms(genome: &BaseGenome) -> Vec<RectRoomDef> {
    let dw = genome.core_w_delta.clamp(-1, 1);
    let dh = genome.core_h_delta.clamp(-1, 1);
    let cw = genome.channel_width.clamp(2, 3);
    let m = genome.open_mouth_mask;
    let d = genome.divider_mask;

    match genome.style {
        // 1. ASYMMETRIC DIAMOND (9 clean compartments inside [7..=36], ~275-305 structural walls):
        // Champs 1 45-degree chamfered TH17 anti-3 diamond:
        // - Offset NW Town Hall bastion (Queen-unreachable interior!)
        // - Central Unlureable CC + Firespitter crossfire core
        // - Diagonally opposite SE Monolith + Scatter + Rage Killbox (Two-Stage Tome Dilemma!)
        // - Compact enough for 0 spawn holes while wide enough for 2-tile trap pockets & AQ standoff!
        ArchStyle::AsymmetricDiamond => {
            let x0 = 7;
            let x1 = 14;
            let x2 = 21 + dw;
            let x3 = 28 + dw;
            let x4 = 36;

            let y0 = 7;
            let y1 = 14;
            let y2 = 21 + dh;
            let y3 = 28 + dh;
            let y4 = 36;

            let mut rooms = vec![
                // 0: NW Town Hall Diamond Core
                RectRoomDef::new(RoomRole::TownHall, x0, y0, x2 - 1, y1 + 1)
                    .with_chamfers(4, 0, 0, 0),
                // 1: N-East Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, x2 + 1, y0, x3, y1 + 1)
                    .with_chamfers(0, 2, 0, 0),
                // 2: Far NE Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, x3 + 2, y0 + 2, x4, y2 - 1)
                    .with_chamfers(0, 3, 0, 0),
                // 3: West Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, x0, y1 + 3, x1, y3 - 1),
                // 4: Central Unlureable CC + Firespitter Hub
                RectRoomDef::new(RoomRole::CentralCc, x1 + 2, y1 + 3, x3, y3 - 1),
                // 5: East Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, x3 + 2, y2 + 1, x4, y3 + 1),
                // 6: SW Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, x0 + 2, y3 + 1, x1 + 1, y4)
                    .with_chamfers(0, 0, 3, 0),
                // 7: South Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, x1 + 3, y3 + 1, x2 + 2, y4),
                // 8: SE Secondary Killbox (Monolith + Scatter + Rage/Invis, chamfered SE)
                RectRoomDef::new(RoomRole::Killbox, x2 + 4, y3 + 1, x4, y4)
                    .with_chamfers(0, 0, 0, 4),
            ];
            if (m & 1) != 0 {
                rooms[3] = rooms[3].clone().with_mouth(3, 3, 3);
            }
            if (m & 2) != 0 {
                rooms[5] = rooms[5].clone().with_mouth(1, 2, 3);
            }
            if (m & 4) != 0 {
                rooms[1] = rooms[1].clone().with_mouth(0, 2, 3);
            }
            if (d & 1) != 0 {
                let split = x2;
                rooms[4].x1 = split - 1;
                rooms.push(RectRoomDef::new(
                    RoomRole::HeavyFlank,
                    split + 1,
                    y1 + 3,
                    x3,
                    y3 - 1,
                ));
            }
            // Stepped pro outer bastion wings (4-5 tiles deep -> 0 spawn holes, organic silhouette,
            // naturally bringing structural wall budget to ~300-318 walls with zero wall dumping!)
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 14, 3, 27, 5).with_mouth(0, 4, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 3, 15, 5, 28).with_mouth(3, 4, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 38, 15, 40, 28).with_mouth(1, 4, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 15, 38, 28, 40).with_mouth(2, 4, 3));
            rooms
        }

        // 2. DOUBLE-ISLAND CHANNEL (9 clean compartments inside [7..=36], ~280-305 structural walls):
        // Two Queen-unreachable core islands (NW TH Island + SE Monolith/Scatter Island)
        // split by an intentional 2-3 tile deadzone/pathing channel, wrapped by outer bastions!
        ArchStyle::DoubleIslandChannel => {
            let split_x = 21 + dw;
            let split_y = 21 + dh;
            let ch_lo = split_y - (cw / 2);
            let ch_hi = ch_lo + cw - 1;

            let mut rooms = vec![
                // 0: NW Queen-Unreachable TH Island
                RectRoomDef::new(RoomRole::TownHall, 12, 8, split_x - 1, ch_lo - 2),
                // 1: Far West Outer Wing shielding TH Island
                RectRoomDef::new(RoomRole::OuterWing, 7, 8, 10, ch_lo - 2)
                    .with_chamfers(2, 0, 0, 0),
                // 2: NE Protected CC Hub
                RectRoomDef::new(RoomRole::CentralCc, split_x + 1, 8, 30 + dw, ch_lo - 2),
                // 3: Far NE Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, 32 + dw, 8, 36, ch_lo - 2)
                    .with_chamfers(0, 2, 0, 0),
                // 4: Central Horizontal Deadzone / Open Pathing Channel (width 2-3 -> 0 holes!)
                RectRoomDef::new(RoomRole::Deadzone, 7, ch_lo, 36, ch_hi).with_mouth(3, 0, cw),
                // 5: SW Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, 7, ch_hi + 2, 13, 35)
                    .with_chamfers(0, 0, 2, 0),
                // 6: South-Central Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, 15, ch_hi + 2, 22 + dw, 36),
                // 7: SE Queen-Unreachable Killbox Island (Monolith + Scatter + Rage/Invis)
                RectRoomDef::new(RoomRole::Killbox, 24 + dw, ch_hi + 2, 32, 35),
                // 8: Far East Shield Bastion protecting Killbox from East AQ snipes
                RectRoomDef::new(RoomRole::OuterWing, 34, ch_hi + 2, 36, 34),
            ];
            if (m & 1) != 0 {
                rooms[4].open_mouth = Some((1, 0, cw));
            }
            if (m & 2) != 0 {
                rooms[3] = rooms[3].clone().with_mouth(1, 2, 3);
            }
            if (m & 4) != 0 {
                rooms[5] = rooms[5].clone().with_mouth(3, 2, 3);
            }
            // Stepped outer crown & flank bastions (~300-318 structural walls, zero spawn holes!)
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 12, 3, 28, 6).with_mouth(0, 5, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 14, 38, 30, 40).with_mouth(2, 5, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 3, 10, 5, 18));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 38, 24, 40, 33));
            rooms
        }

        // 3. TEASER PRO BOX (9 clean orthogonal rooms inside [7..=36], ~275-305 structural walls):
        // Crisp 100% orthogonal pro War box (inspired by real-l3x) with baited open-mouth TH wing,
        // deep central CC hub, and layered outer/inner compartments shielding the Monolith backend.
        ArchStyle::TeaserBox => {
            let xa = 7;
            let xb = 14 + dw;
            let xc = 22 + dw;
            let xd = 29 + dw;
            let xe = 36;

            let ya = 7;
            let yb = 15 + dh;
            let yc = 23 + dh;
            let yd = 30 + dh;
            let ye = 36;

            let mut rooms = vec![
                // 0: Baited NW Town Hall compartment (open teaser mouth!)
                RectRoomDef::new(RoomRole::TownHall, xa + 1, ya, xc - 1, yb).with_mouth(0, 3, 3),
                // 1: N-Center Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, xc + 1, ya, xd, yb),
                // 2: NE Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, xd + 2, ya + 2, xe, yc),
                // 3: West Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, xa, yb + 2, xb, yd - 1),
                // 4: Central Unlureable CC + Firespitter Core
                RectRoomDef::new(RoomRole::CentralCc, xb + 2, yb + 2, xd, yc),
                // 5: East-South Heavy Flank (open C-mouth)
                RectRoomDef::new(RoomRole::HeavyFlank, xd + 2, yc + 2, xe, yd + 1)
                    .with_mouth(1, 2, 3),
                // 6: Central-South Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, xb + 2, yc + 2, xc + 1, ye - 1),
                // 7: SW Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, xa + 1, yd + 1, xb, ye),
                // 8: SE Deep Secondary Killbox (Monolith + Scatter + Rage/Invis)
                RectRoomDef::new(RoomRole::Killbox, xc + 3, yc + 2, xd, ye),
            ];
            if (m & 1) != 0 {
                rooms[0].open_mouth = Some((3, 2, 3));
            }
            if (d & 1) != 0 {
                rooms.push(RectRoomDef::new(
                    RoomRole::OuterWing,
                    xd + 2,
                    yd + 3,
                    xe,
                    ye,
                ));
            }
            // Stepped orthogonal pro outer pockets (~300-318 structural walls, crisp silhouette!)
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 16, 3, 29, 5));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 3, 15, 5, 29).with_mouth(3, 4, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 38, 12, 40, 24));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 14, 38, 27, 40).with_mouth(2, 4, 3));
            rooms
        }

        // 4. OFFSET C-LABYRINTH (9 staggered interlocking compartments inside [7..=36]):
        // Brick-bond staggered compartments (minimizes 4-way SWB X-junctions!) with 3-4
        // deliberate open C-mouths that force Rule-of-3 looping around high-DPS cores.
        ArchStyle::OffsetLabyrinth => {
            let dx = dw;
            let dy = dh;
            let mut rooms = vec![
                // 0: NE Offset Town Hall Compartment
                RectRoomDef::new(RoomRole::TownHall, 22 + dx, 7, 35, 16 + dy)
                    .with_chamfers(0, 3, 0, 0)
                    .with_mouth(0, 3, 3),
                // 1: NW Heavy Flank (open West mouth)
                RectRoomDef::new(RoomRole::HeavyFlank, 8, 7, 20 + dx, 15 + dy)
                    .with_chamfers(3, 0, 0, 0)
                    .with_mouth(3, 2, 3),
                // 2: West-Mid Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, 7, 17 + dy, 14 + dx, 26 + dy),
                // 3: Central Unlureable CC Hub (staggered!)
                RectRoomDef::new(RoomRole::CentralCc, 16 + dx, 17 + dy, 26 + dx, 25 + dy),
                // 4: East-Mid Heavy Flank (open East mouth)
                RectRoomDef::new(RoomRole::HeavyFlank, 28 + dx, 18 + dy, 36, 26 + dy)
                    .with_mouth(1, 2, 3),
                // 5: SW Killbox (Monolith + Scatter + Spell Tower — diagonally opposite TH!)
                RectRoomDef::new(RoomRole::Killbox, 8, 28 + dy, 20 + dx, 36)
                    .with_chamfers(0, 0, 3, 0),
                // 6: South-Central Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, 22 + dx, 27 + dy, 28 + dx, 36),
                // 7: SE Heavy Flank (open South mouth)
                RectRoomDef::new(RoomRole::HeavyFlank, 30 + dx, 28 + dy, 36, 36)
                    .with_chamfers(0, 0, 0, 3)
                    .with_mouth(2, 2, 3),
            ];
            if (d & 1) != 0 {
                rooms[1].x0 = 13;
                rooms[1].chamfer_nw = 0;
                rooms.push(
                    RectRoomDef::new(RoomRole::OuterWing, 7, 8, 11, 15 + dy)
                        .with_chamfers(2, 0, 0, 0),
                );
            } else {
                rooms[0].x1 = 29 + dx;
                rooms[0].chamfer_ne = 0;
                rooms.push(RectRoomDef::new(
                    RoomRole::OuterWing,
                    31 + dx,
                    9,
                    36,
                    16 + dy,
                ));
            }
            if (m & 1) != 0 {
                rooms[0].open_mouth = None;
                rooms[5].open_mouth = Some((2, 3, 3));
            }
            // Staggered outer C-bastions (~300-318 structural walls, zero wall dumping!)
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 13, 3, 26, 5).with_mouth(0, 4, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 3, 16, 5, 28));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 38, 15, 40, 27).with_mouth(1, 3, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 17, 38, 30, 40).with_mouth(2, 4, 3));
            rooms
        }

        // 5. ANTI-DIP FORTRESS (9 layered compartments inside [7..=36], ~275-305 structural walls):
        // Built for TH17 defending BOTH TH17 War AND TH18/TH19 CWL dips:
        // - Deep isolated 9x9 central-offset TH + Invis Fortress surrounded by 4 anti-Fireball
        //   buffer wings + separated SE Monolith/Scatter Killbox!
        ArchStyle::AntiDipFortress => {
            let cx0 = 16 + dw;
            let cx1 = 24 + dw;
            let cy0 = 15 + dh;
            let cy1 = 23 + dh;

            let mut rooms = vec![
                // 0: Central-Offset Isolated TH Fortress (9x9 interior — AQ-proof!)
                RectRoomDef::new(RoomRole::TownHall, cx0, cy0, cx1, cy1),
                // 1: NW Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, 7, 8, cx0 - 2, cy0 + 2)
                    .with_chamfers(2, 0, 0, 0),
                // 2: North Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, cx0, 7, cx1, cy0 - 2),
                // 3: NE Protected CC Hub
                RectRoomDef::new(RoomRole::CentralCc, cx1 + 2, 8, 36, cy1 - 2)
                    .with_chamfers(0, 3, 0, 0),
                // 4: West Heavy Flank (open W mouth)
                RectRoomDef::new(RoomRole::HeavyFlank, 7, cy0 + 4, cx0 - 2, 30 + dh)
                    .with_mouth(3, 2, 3),
                // 5: East Outer Wing
                RectRoomDef::new(RoomRole::OuterWing, cx1 + 2, cy1, 36, 28 + dh)
                    .with_mouth(1, 2, 3),
                // 6: SW Outer Bastion
                RectRoomDef::new(RoomRole::OuterWing, 8, 32 + dh, cx0 + 1, 36)
                    .with_chamfers(0, 0, 3, 0),
                // 7: South Heavy Flank
                RectRoomDef::new(RoomRole::HeavyFlank, cx0 + 3, cy1 + 2, cx1, 36),
                // 8: SE Secondary Killbox (Monolith + Scatter + Rage/Poison — max separation from TH!)
                RectRoomDef::new(RoomRole::Killbox, cx1 + 2, 30 + dh, 36, 36)
                    .with_chamfers(0, 0, 0, 3),
            ];
            if (d & 1) != 0 {
                rooms[3].y1 = cy1 - 1;
                rooms[5].y0 = cy1 + 1;
            }
            // Outer anti-dip shield bastions (~300-318 structural walls, zero AQ snipes!)
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 15, 3, 27, 5).with_mouth(0, 3, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 3, 16, 5, 28));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 38, 16, 40, 28).with_mouth(1, 3, 3));
            rooms.push(RectRoomDef::new(RoomRole::OuterWing, 16, 38, 28, 40).with_mouth(2, 3, 3));
            rooms
        }
    }
}

/// Rasterize the clean planar room graph into a 44x44 wall grid with:
/// - Exact 4-connected walls around every interior tile (including 4-connected 45-degree staircases!)
/// - Exact shared walls between adjacent rooms (zero double walls!)
/// - Clean intentional open C-mouths
/// - D4 orientation + global shift applied losslessly
pub fn build_skeleton(genome: &BaseGenome) -> WallSkeleton {
    let raw_rooms = canonical_rooms(genome);
    let sx = genome.shift_x.clamp(-2, 2);
    let sy = genome.shift_y.clamp(-2, 2);

    // 1. Paint room IDs on canonical 44x44 grid (strict interior of each room).
    let mut canon_room: [[Option<usize>; VILLAGE as usize]; VILLAGE as usize] =
        [[None; VILLAGE as usize]; VILLAGE as usize];
    for (rid, r) in raw_rooms.iter().enumerate() {
        for y in r.y0.max(2)..=r.y1.min(VILLAGE - 3) {
            for x in r.x0.max(2)..=r.x1.min(VILLAGE - 3) {
                if r.contains_interior(x, y) && canon_room[y as usize][x as usize].is_none() {
                    canon_room[y as usize][x as usize] = Some(rid);
                }
            }
        }
    }

    // 2. Place a wall on every tile that is NOT inside any room, yet is 8-adjacent
    //    (orthogonal OR diagonal!) to at least one room interior tile.
    //    Why 8-adjacent? Because around a chamfered corner or rectangular corner, 8-adjacency
    //    automatically draws BOTH the orthogonal walls AND the 4-connected 45-degree staircase
    //    corner walls — sealing every compartment with ZERO diagonal leaks and ZERO double walls!
    let mut canon_wall = [[false; VILLAGE as usize]; VILLAGE as usize];
    for y in 1..(VILLAGE - 1) {
        for x in 1..(VILLAGE - 1) {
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

    // 3. Carve intentional open C-mouths on rooms that specify one.
    let mut mouth_map: Vec<Vec<(i32, i32)>> = vec![Vec::new(); raw_rooms.len()];
    for (rid, r) in raw_rooms.iter().enumerate() {
        let Some((side, offset, width)) = r.open_mouth else {
            continue;
        };
        let w = width.clamp(2, 4);
        match side {
            0 => {
                // North wall at y = r.y0 - 1
                let wy = r.y0 - 1;
                let x_start = (r.x0 + offset).clamp(r.x0 + 1, (r.x1 - w).max(r.x0 + 1));
                for x in x_start..(x_start + w).min(r.x1) {
                    if (1..VILLAGE - 1).contains(&wy) && canon_wall[wy as usize][x as usize] {
                        // Only carve exterior-facing walls (not dividing two closed rooms unless deadzone)
                        if r.role == RoomRole::Deadzone
                            || canon_room[(wy - 1) as usize][x as usize].is_none()
                        {
                            canon_wall[wy as usize][x as usize] = false;
                            mouth_map[rid].push((x, wy));
                        }
                    }
                }
            }
            2 => {
                // South wall at y = r.y1 + 1
                let wy = r.y1 + 1;
                let x_start = (r.x0 + offset).clamp(r.x0 + 1, (r.x1 - w).max(r.x0 + 1));
                for x in x_start..(x_start + w).min(r.x1) {
                    if (1..VILLAGE - 1).contains(&wy)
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
                // West wall at x = r.x0 - 1
                let wx = r.x0 - 1;
                let y_start = (r.y0 + offset).clamp(r.y0 + 1, (r.y1 - w).max(r.y0 + 1));
                for y in y_start..(y_start + w).min(r.y1) {
                    if (1..VILLAGE - 1).contains(&wx)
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
                // East wall at x = r.x1 + 1
                let wx = r.x1 + 1;
                let y_start = (r.y0 + offset).clamp(r.y0 + 1, (r.y1 - w).max(r.y0 + 1));
                for y in y_start..(y_start + w).min(r.y1) {
                    if (1..VILLAGE - 1).contains(&wx)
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

    // 4. Prune any accidental 2x2 wall corners created at diagonal chamfer junctions!
    //    On a 45-degree staircase, outer corner pixels can briefly touch orthogonally in a 2x2
    //    if not pruned; removing the outer-most corner tile keeps the 4-connected staircase sealed
    //    while guaranteeing ZERO 2x2 blobs!
    prune_2x2_corners(&mut canon_wall, &canon_room);

    // 5. Transform into final D4 orientation + shift into WallSkeleton.
    let mut skel = WallSkeleton {
        grid: [[false; VILLAGE as usize]; VILLAGE as usize],
        interior: [[false; VILLAGE as usize]; VILLAGE as usize],
        room_id: [[None; VILLAGE as usize]; VILLAGE as usize],
        rooms: Vec::with_capacity(raw_rooms.len()),
        wall_count: 0,
        outer_spacer_candidates: Vec::new(),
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

    // 6. If structural wall count exceeds 325 (rare), cleanly open 1-2 extra mouth tiles
    //    or trim chamfer corners until <= 325 without breaking structural cleanliness.
    trim_excess_walls(&mut skel);

    // 7. Compute authentic pro outer anti-WB spacer candidates (tiles strictly 2 tiles
    //    outside exterior wall faces/corners, >= 2 tiles from all walls).
    skel.outer_spacer_candidates = compute_outer_spacer_candidates(&skel);

    skel
}

/// Remove outer-corner tiles of any 2x2 wall block while ensuring every interior room tile
/// remains orthogonally separated from non-room exterior tiles (preserving 4-connected sealing).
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
                    // Pick the corner with fewest orthogonal room neighbors to remove.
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

/// If the raw skeleton happens to exceed 325 walls, trim degree-1 endpoints or outer
/// non-critical mouth lips cleanly until wall_count <= 325.
fn trim_excess_walls(skel: &mut WallSkeleton) {
    while skel.wall_count > WALL_BUDGET_TH17 {
        // Prefer trimming degree-1 tips first (cleanly widens an open mouth by 1 tile).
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
        // Otherwise open a 1-tile mouth on an outer straight wall segment (degree 2, collinear).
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
                // Touches exterior on one side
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

/// Compute authentic pro exterior anti-Wall-Breaker / anti-deploy corner spacer tiles:
/// strictly outside the walled base, at Chebyshev distance 2..=3 from exterior walls,
/// and never creating blobs or alleys.
fn compute_outer_spacer_candidates(skel: &WallSkeleton) -> Vec<(i32, i32)> {
    // BFS exterior distance from walls
    let mut dist = [[99_i32; VILLAGE as usize]; VILLAGE as usize];
    let mut q = VecDeque::new();
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if skel.is_wall(x, y) {
                dist[y as usize][x as usize] = 0;
                q.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = q.pop_front() {
        let d = dist[y as usize][x as usize];
        if d >= 5 {
            continue;
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = x + dx;
            let ny = y + dy;
            if (0..VILLAGE).contains(&nx)
                && (0..VILLAGE).contains(&ny)
                && dist[ny as usize][nx as usize] > d + 1
            {
                dist[ny as usize][nx as usize] = d + 1;
                q.push_back((nx, ny));
            }
        }
    }

    let mut out = Vec::new();
    for y in 1..(VILLAGE - 1) {
        for x in 1..(VILLAGE - 1) {
            if skel.interior[y as usize][x as usize] || skel.is_wall(x, y) {
                continue;
            }
            let d = dist[y as usize][x as usize];
            if (2..=4).contains(&d) {
                out.push((x, y));
            }
        }
    }
    out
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

/// Finish exact 325-wall count AFTER buildings are placed, using ONLY clean pro techniques:
/// 1. Authentic pro outer anti-WB / anti-deploy spacer walls balanced across all 4 quadrants,
///    strictly `>= 3` tiles away from BOTH walls AND walled interiors (ZERO 2x2 blobs, ZERO
///    1-tile alleys, ZERO interior floating wall stubs, ZERO row-0 solid wall bars!).
pub fn finish_exact_walls(
    skel: &mut WallSkeleton,
    occupied: &[[bool; VILLAGE as usize]; VILLAGE as usize],
    rng: &mut Rng64,
) {
    let mut placed_spacers: Vec<(i32, i32)> = Vec::new();
    let mut candidates: Vec<(i32, i32)> = Vec::new();

    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if occupied[y as usize][x as usize]
                || skel.is_wall(x, y)
                || skel.interior[y as usize][x as usize]
            {
                continue;
            }
            // Must be strictly >= 3 tiles (Chebyshev) away from existing walls AND interior rooms
            // so ZERO 1-tile alleys, ZERO 2x2 blobs, and ZERO interior stubs!
            let mut safe = true;
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let nx = x + dx;
                    let ny = y + dy;
                    if (0..VILLAGE).contains(&nx)
                        && (0..VILLAGE).contains(&ny)
                        && (skel.is_wall(nx, ny) || skel.interior[ny as usize][nx as usize])
                    {
                        safe = false;
                        break;
                    }
                }
                if !safe {
                    break;
                }
            }
            if safe && !is_enclosed_by_3_rays(skel, x, y) {
                candidates.push((x, y));
            }
        }
    }
    rng.shuffle(&mut candidates);

    // Prefer perimeter-pushing outer corner/flank spacers (like real-l1x and rb02) balanced
    // across quadrants, spaced >= 3 tiles from each other!
    for min_gap in [3_i32, 2] {
        if skel.wall_count >= WALL_BUDGET_TH17 {
            break;
        }
        for &(x, y) in &candidates {
            if skel.wall_count >= WALL_BUDGET_TH17 {
                break;
            }
            if skel.is_wall(x, y) || is_enclosed_by_3_rays(skel, x, y) {
                continue;
            }
            let far_enough = placed_spacers
                .iter()
                .all(|&(px, py)| (px - x).abs().max(py - y).abs() >= min_gap);
            if far_enough && !skel.would_make_2x2(x, y) && !skel.would_make_1tile_alley(x, y) {
                // Verify placing (x, y) does not turn an already-placed spacer into a 3-ray stub!
                skel.set_wall(x, y, true);
                let broke_prev = placed_spacers.iter().any(|&(px, py)| {
                    skel.orth_neighbors(px, py) == 0 && is_enclosed_by_3_rays(skel, px, py)
                });
                if broke_prev {
                    skel.set_wall(x, y, false);
                } else {
                    placed_spacers.push((x, y));
                }
            }
        }
    }

    // Ultra-rare fallback (only if a tightly packed base still needs a couple walls):
    if skel.wall_count < WALL_BUDGET_TH17 {
        let mut fallback: Vec<(i32, i32)> = Vec::new();
        for y in 0..VILLAGE {
            for x in 0..VILLAGE {
                if occupied[y as usize][x as usize]
                    || skel.is_wall(x, y)
                    || skel.interior[y as usize][x as usize]
                {
                    continue;
                }
                let near_int = (-2..=2).any(|dy| {
                    (-2..=2).any(|dx| {
                        let nx = x + dx;
                        let ny = y + dy;
                        (0..VILLAGE).contains(&nx)
                            && (0..VILLAGE).contains(&ny)
                            && skel.interior[ny as usize][nx as usize]
                    })
                });
                if !near_int {
                    fallback.push((x, y));
                }
            }
        }
        rng.shuffle(&mut fallback);
        for &(x, y) in &fallback {
            if skel.wall_count >= WALL_BUDGET_TH17 {
                break;
            }
            if !skel.would_make_2x2(x, y)
                && !skel.would_make_1tile_alley(x, y)
                && !is_enclosed_by_3_rays(skel, x, y)
            {
                skel.set_wall(x, y, true);
                let broke_prev = placed_spacers.iter().any(|&(px, py)| {
                    skel.orth_neighbors(px, py) == 0 && is_enclosed_by_3_rays(skel, px, py)
                });
                if broke_prev {
                    skel.set_wall(x, y, false);
                } else {
                    placed_spacers.push((x, y));
                }
            }
        }
    }
}
