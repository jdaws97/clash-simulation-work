//! 45-Degree Diagonal Diamond Wall-Lattice Base Generator.
//!
//! Draws 4-connected stepped 45-degree staircase diamond rings and diagonal
//! cross-spokes that break axis-aligned Super Wall Breaker junctions and create
//! genuine concentric-diamond and twin-diamond topologies unreachable by
//! rectilinear room splitters.

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_layout::rules::BaseRules;

use crate::gen_freeform::finalize_skeleton_rooms;
use crate::generator::BaseGenerator;
use crate::genome::{ArchStyle, BaseGenome, VILLAGE, WALL_BUDGET_TH17};
use crate::skeleton::{RoomRole, WallSkeleton};
use crate::traps::TrapTrafficHint;
use crate::{build_th17_from_skeleton, BuiltTh17Base, Rng64};

#[derive(Clone, Copy, Debug)]
pub struct DiagonalDiamondGenerator {
    pub allow_eq_tower: bool,
}

impl Default for DiagonalDiamondGenerator {
    fn default() -> Self {
        Self {
            allow_eq_tower: true,
        }
    }
}

fn set_wall(skel: &mut WallSkeleton, x: i32, y: i32, budget: usize) {
    if !(4..VILLAGE - 4).contains(&x) || !(4..VILLAGE - 4).contains(&y) {
        return;
    }
    let (ux, uy) = (x as usize, y as usize);
    if !skel.grid[uy][ux]
        && skel.wall_count < budget
        && !skel.would_make_2x2(x, y)
        && !skel.would_make_1tile_alley(x, y)
    {
        skel.grid[uy][ux] = true;
        skel.wall_count += 1;
    }
}

/// Draw a 4-connected 45-degree staircase diamond ring (zero 2x2 blobs, zero
/// 1-tile alleys, zero diagonal stubs) with an optional open mouth on one edge.
fn draw_staircase_diamond(
    skel: &mut WallSkeleton,
    cx: i32,
    cy: i32,
    r: i32,
    open_edge: Option<usize>,
    budget: usize,
) {
    if r < 4 {
        return;
    }
    let mid = r / 2;
    let skip = |edge: usize, d: i32| open_edge == Some(edge) && (d - mid).abs() <= 1;

    // NE staircase + East cap connector
    for d in 0..r {
        if !skip(0, d) {
            set_wall(skel, cx + 1 + d, cy - r + d, budget);
            set_wall(skel, cx + 2 + d, cy - r + d, budget);
        }
    }
    set_wall(skel, cx + r + 1, cy, budget);

    // SE staircase + South cap connector
    for d in 0..r {
        if !skip(1, d) {
            set_wall(skel, cx + r + 1 - d, cy + 1 + d, budget);
            set_wall(skel, cx + r + 1 - d, cy + 2 + d, budget);
        }
    }
    set_wall(skel, cx + 1, cy + r + 1, budget);

    // SW staircase + West cap connector
    for d in 0..r {
        if !skip(2, d) {
            set_wall(skel, cx - d, cy + r + 1 - d, budget);
            set_wall(skel, cx - 1 - d, cy + r + 1 - d, budget);
        }
    }
    set_wall(skel, cx - r, cy + 1, budget);

    // NW staircase + North cap connector
    for d in 0..r {
        if !skip(3, d) {
            set_wall(skel, cx - r + d, cy - d, budget);
            set_wall(skel, cx - r + d, cy - 1 - d, budget);
        }
    }
    set_wall(skel, cx, cy - r, budget);
}

/// Draw a 4-connected 45-degree staircase spoke from `(x0, y0)` in quadrant `(sx, sy)`
/// for `steps` diagonal steps.
fn draw_staircase_spoke(
    skel: &mut WallSkeleton,
    x0: i32,
    y0: i32,
    sx: i32,
    sy: i32,
    steps: i32,
    budget: usize,
) {
    for k in 0..steps {
        let x = x0 + sx * k;
        let y = y0 + sy * k;
        set_wall(skel, x, y, budget);
        set_wall(skel, x + sx, y, budget);
    }
}

/// Draw a rectilinear outer bastion box to anchor diagonal corners into rich multi-compartment rings.
fn draw_rect_pocket(
    skel: &mut WallSkeleton,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    open_side: Option<usize>,
    budget: usize,
) {
    let mid_x = (x0 + x1) / 2;
    let mid_y = (y0 + y1) / 2;
    for x in x0..=x1 {
        if !(open_side == Some(0) && (x - mid_x).abs() <= 1) {
            set_wall(skel, x, y0, budget);
        }
        if !(open_side == Some(2) && (x - mid_x).abs() <= 1) {
            set_wall(skel, x, y1, budget);
        }
    }
    for y in y0..=y1 {
        if !(open_side == Some(3) && (y - mid_y).abs() <= 1) {
            set_wall(skel, x0, y, budget);
        }
        if !(open_side == Some(1) && (y - mid_y).abs() <= 1) {
            set_wall(skel, x1, y, budget);
        }
    }
}

/// Build a 45-degree diagonal diamond TH17 wall skeleton.
pub fn build_diagonal_skeleton(rng: &mut Rng64) -> WallSkeleton {
    let mut skel = WallSkeleton {
        grid: [[false; VILLAGE as usize]; VILLAGE as usize],
        interior: [[false; VILLAGE as usize]; VILLAGE as usize],
        room_id: [[None; VILLAGE as usize]; VILLAGE as usize],
        rooms: Vec::new(),
        wall_count: 0,
    };
    let budget = WALL_BUDGET_TH17 - 16;

    let variant = rng.next_usize(2);
    let mut planned: Vec<(i32, i32, i32, i32, RoomRole, bool)> = Vec::new();

    if variant == 0 {
        // Concentric 45-degree Staircase Diamond with inner core + 4 diagonal cross-spokes
        // + 4 corner flank pockets anchoring the outer ring (~290 structural walls).
        let cx = 21 + rng.range_i32(-1, 1);
        let cy = 21 + rng.range_i32(-1, 1);
        let r_inner = rng.range_i32(5, 6);
        let r_outer = rng.range_i32(14, 15);
        let open_edge = if rng.chance(0.45) {
            Some(rng.next_usize(4))
        } else {
            None
        };

        draw_staircase_diamond(&mut skel, cx, cy, r_inner, None, budget);
        draw_staircase_diamond(&mut skel, cx, cy, r_outer, open_edge, budget);

        // 4 diagonal staircase cross-spokes linking inner diamond to outer diamond
        let spoke_start = (r_inner + 1) / 2 + 1;
        let spoke_len = ((r_outer - r_inner) / 2).max(3);
        draw_staircase_spoke(
            &mut skel,
            cx + spoke_start,
            cy - spoke_start,
            1,
            -1,
            spoke_len,
            budget,
        );
        draw_staircase_spoke(
            &mut skel,
            cx + spoke_start,
            cy + spoke_start,
            1,
            1,
            spoke_len,
            budget,
        );
        draw_staircase_spoke(
            &mut skel,
            cx - spoke_start,
            cy + spoke_start,
            -1,
            1,
            spoke_len,
            budget,
        );
        draw_staircase_spoke(
            &mut skel,
            cx - spoke_start,
            cy - spoke_start,
            -1,
            -1,
            spoke_len,
            budget,
        );

        // 4 outer corner bastions pulled clear of the r_outer=14 diagonal facets
        draw_rect_pocket(&mut skel, 5, 5, 11, 11, Some(0), budget);
        draw_rect_pocket(&mut skel, 32, 5, 38, 11, Some(1), budget);
        draw_rect_pocket(&mut skel, 5, 32, 11, 38, Some(3), budget);
        draw_rect_pocket(&mut skel, 32, 32, 38, 38, Some(2), budget);

        // Core + 4 wide cardinal diamond wedges covering full interior + 4 corner flank rooms
        planned.push((cx - 5, cy - 5, cx + 6, cy + 6, RoomRole::TownHall, false));
        planned.push((
            cx - r_outer + 2,
            cy - r_outer + 1,
            cx + r_outer - 1,
            cy - r_inner,
            RoomRole::Killbox,
            false,
        ));
        planned.push((
            cx - r_outer + 2,
            cy + r_inner + 1,
            cx + r_outer - 1,
            cy + r_outer,
            RoomRole::CentralCc,
            false,
        ));
        planned.push((
            cx - r_outer + 1,
            cy - r_inner,
            cx - r_inner,
            cy + r_inner + 1,
            RoomRole::HeavyFlank,
            false,
        ));
        planned.push((
            cx + r_inner + 1,
            cy - r_inner,
            cx + r_outer,
            cy + r_inner + 1,
            RoomRole::OuterWing,
            open_edge.is_some(),
        ));
        planned.push((6, 6, 10, 10, RoomRole::OuterWing, true));
        planned.push((33, 6, 37, 10, RoomRole::OuterWing, true));
        planned.push((6, 33, 10, 37, RoomRole::OuterWing, true));
        planned.push((33, 33, 37, 37, RoomRole::OuterWing, true));
    } else {
        // Twin Diagonal Diamonds offset along a 45-degree axis + twin off-axis diamond wings
        // (Anti-2-Star / Split-Core Diamond Fortress, ~270 structural walls).
        let flip = rng.chance(0.5);
        let (c1x, c1y, c2x, c2y) = if flip {
            (15, 15, 27, 27)
        } else {
            (27, 15, 15, 27)
        };
        let r1 = rng.range_i32(7, 8);
        let r2 = rng.range_i32(7, 8);
        draw_staircase_diamond(&mut skel, c1x, c1y, r1, None, budget);
        draw_staircase_diamond(&mut skel, c2x, c2y, r2, None, budget);

        let (w1x, w1y, w2x, w2y) = if flip {
            (28, 14, 14, 28)
        } else {
            (14, 14, 28, 28)
        };
        let rw = rng.range_i32(6, 7);
        draw_staircase_diamond(&mut skel, w1x, w1y, rw, Some(0), budget);
        draw_staircase_diamond(&mut skel, w2x, w2y, rw, Some(2), budget);

        // Central bridge pocket linking the 4 diamonds
        draw_rect_pocket(&mut skel, 18, 18, 25, 25, None, budget);

        planned.push((
            c1x - 5,
            c1y - 5,
            c1x + 5,
            c1y + 5,
            RoomRole::TownHall,
            false,
        ));
        planned.push((c2x - 5, c2y - 5, c2x + 5, c2y + 5, RoomRole::Killbox, false));
        planned.push((19, 19, 24, 24, RoomRole::CentralCc, false));
        planned.push((
            w1x - 4,
            w1y - 4,
            w1x + 4,
            w1y + 4,
            RoomRole::HeavyFlank,
            true,
        ));
        planned.push((
            w2x - 4,
            w2y - 4,
            w2x + 4,
            w2y + 4,
            RoomRole::OuterWing,
            true,
        ));
    }

    finalize_skeleton_rooms(&mut skel, &planned);
    skel
}

impl BaseGenerator for DiagonalDiamondGenerator {
    fn name(&self) -> &'static str {
        "diagonal-diamond"
    }

    fn sample(
        &self,
        rules: &BaseRules,
        catalog: Arc<Catalog>,
        rng: &mut Rng64,
        hint: Option<&TrapTrafficHint>,
    ) -> Result<BuiltTh17Base, String> {
        let genome =
            BaseGenome::random_with_opts(ArchStyle::Procedural, false, self.allow_eq_tower, rng);
        let skel = build_diagonal_skeleton(rng);
        build_th17_from_skeleton(skel, &genome, rules, catalog, hint, Some("diagonal"))
    }
}
