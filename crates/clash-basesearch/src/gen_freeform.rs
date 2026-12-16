//! Non-rectilinear Freeform Open-Channel & Dead-Zone Base Generator.
//!
//! Breaks out of closed box lattices by generating:
//! - Offset or corner Town Hall islands surrounded by 2-tile open pathing moats
//! - C-shaped open-mouth bait channels that split Root Riders, Dragons, and heroes
//! - Asymmetric flanking bastions and interior dead-zone corridors
//!
//! Hard gate: CoC legality ONLY (exact 325 walls, 0 interior holes, valid TH17
//! inventory). Unconventional shapes are preserved for MAP-Elites exploration.

use std::collections::VecDeque;
use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_layout::rules::BaseRules;

use crate::generator::BaseGenerator;
use crate::genome::{ArchStyle, BaseGenome, VILLAGE, WALL_BUDGET_TH17};
use crate::skeleton::{RoomRole, RoomSpec, WallSkeleton};
use crate::traps::TrapTrafficHint;
use crate::{build_th17_from_skeleton, BuiltTh17Base, Rng64};

#[derive(Clone, Copy, Debug)]
pub struct FreeformChannelGenerator {
    pub allow_eq_tower: bool,
}

impl Default for FreeformChannelGenerator {
    fn default() -> Self {
        Self {
            allow_eq_tower: true,
        }
    }
}

fn empty_skeleton() -> WallSkeleton {
    WallSkeleton {
        grid: [[false; VILLAGE as usize]; VILLAGE as usize],
        interior: [[false; VILLAGE as usize]; VILLAGE as usize],
        room_id: [[None; VILLAGE as usize]; VILLAGE as usize],
        rooms: Vec::new(),
        wall_count: 0,
    }
}

fn set_wall(skel: &mut WallSkeleton, x: i32, y: i32, val: bool) {
    if !(3..VILLAGE - 3).contains(&x) || !(3..VILLAGE - 3).contains(&y) {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if skel.grid[uy][ux] != val {
        skel.grid[uy][ux] = val;
        if val {
            skel.wall_count += 1;
        } else {
            skel.wall_count -= 1;
        }
    }
}

/// Draw a wall ring `[x0..=x1] x [y0..=y1]` with optional open mouth gap on one edge.
fn draw_enclosure(
    skel: &mut WallSkeleton,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    open_side: Option<usize>,
    gap_half: i32,
    budget: usize,
) {
    let mx = (x0 + x1) / 2;
    let my = (y0 + y1) / 2;
    for x in x0..=x1 {
        if skel.wall_count >= budget {
            return;
        }
        if open_side != Some(0) || (x - mx).abs() > gap_half {
            set_wall(skel, x, y0, true);
        }
        if skel.wall_count >= budget {
            return;
        }
        if open_side != Some(1) || (x - mx).abs() > gap_half {
            set_wall(skel, x, y1, true);
        }
    }
    for y in y0..=y1 {
        if skel.wall_count >= budget {
            return;
        }
        if open_side != Some(2) || (y - my).abs() > gap_half {
            set_wall(skel, x0, y, true);
        }
        if skel.wall_count >= budget {
            return;
        }
        if open_side != Some(3) || (y - my).abs() > gap_half {
            set_wall(skel, x1, y, true);
        }
    }
}

/// Flood-fill exterior from map boundary and classify every non-wall interior tile
/// into connected rooms (plus explicit open-mouth pocket bounding boxes).
pub(crate) fn finalize_skeleton_rooms(
    skel: &mut WallSkeleton,
    planned: &[(i32, i32, i32, i32, RoomRole, bool)],
) {
    let n = VILLAGE as usize;
    let mut exterior = [[false; VILLAGE as usize]; VILLAGE as usize];
    let mut q = VecDeque::new();
    for i in 0..n {
        for (x, y) in [(i, 0), (i, n - 1), (0, i), (n - 1, i)] {
            if !skel.grid[y][x] && !exterior[y][x] {
                exterior[y][x] = true;
                q.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = q.pop_front() {
        for (dx, dy) in [(1_isize, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = x as isize + dx;
            let ny = y as isize + dy;
            if nx >= 0 && nx < n as isize && ny >= 0 && ny < n as isize {
                let (ux, uy) = (nx as usize, ny as usize);
                if !skel.grid[uy][ux] && !exterior[uy][ux] {
                    exterior[uy][ux] = true;
                    q.push_back((ux, uy));
                }
            }
        }
    }

    skel.rooms.clear();
    for (idx, &(ix0, iy0, ix1, iy1, role, open_mouth)) in planned.iter().enumerate() {
        let mut tiles = Vec::new();
        let mut mouth_tiles = Vec::new();
        let x_lo = ix0.max(4);
        let x_hi = ix1.min(VILLAGE - 5);
        let y_lo = iy0.max(4);
        let y_hi = iy1.min(VILLAGE - 5);
        for y in y_lo..=y_hi {
            for x in x_lo..=x_hi {
                let (ux, uy) = (x as usize, y as usize);
                if skel.grid[uy][ux] || skel.room_id[uy][ux].is_some() {
                    continue;
                }
                // Closed rooms must strictly exclude exterior grass (e.g. corners outside 45-deg diamonds).
                if !open_mouth && exterior[uy][ux] {
                    continue;
                }
                skel.interior[uy][ux] = true;
                skel.room_id[uy][ux] = Some(idx);
                tiles.push((x, y));
                if open_mouth && (x == x_lo || x == x_hi || y == y_lo || y == y_hi) {
                    let wall_flanks = (skel.is_wall(x - 1, y) || skel.is_wall(x + 1, y))
                        || (skel.is_wall(x, y - 1) || skel.is_wall(x, y + 1));
                    let open_out = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                        let nx = x + dx;
                        let ny = y + dy;
                        (nx < x_lo || nx > x_hi || ny < y_lo || ny > y_hi)
                            && (0..VILLAGE).contains(&nx)
                            && (0..VILLAGE).contains(&ny)
                            && !skel.grid[ny as usize][nx as usize]
                    });
                    if open_out && wall_flanks && mouth_tiles.len() < 4 {
                        mouth_tiles.push((x, y));
                    }
                }
            }
        }
        if tiles.is_empty() {
            continue;
        }
        let cx = tiles.iter().map(|t| f64::from(t.0)).sum::<f64>() / tiles.len() as f64 + 0.5;
        let cy = tiles.iter().map(|t| f64::from(t.1)).sum::<f64>() / tiles.len() as f64 + 0.5;
        let real_id = skel.rooms.len();
        for &(x, y) in &tiles {
            skel.room_id[y as usize][x as usize] = Some(real_id);
        }
        skel.rooms.push(RoomSpec {
            id: real_id,
            role,
            x0: x_lo,
            y0: y_lo,
            x1: x_hi,
            y1: y_hi,
            center: (cx, cy),
            tiles,
            has_open_mouth: open_mouth,
            mouth_tiles,
        });
    }

    // Any remaining enclosed interior tiles become Extra Wing rooms so buildings can pack them.
    for y in 4..(VILLAGE - 4) {
        for x in 4..(VILLAGE - 4) {
            let (ux, uy) = (x as usize, y as usize);
            if !skel.grid[uy][ux] && !exterior[uy][ux] && skel.room_id[uy][ux].is_none() {
                skel.interior[uy][ux] = true;
                let mut comp = Vec::new();
                let mut cq = VecDeque::new();
                cq.push_back((ux, uy));
                let rid = skel.rooms.len();
                skel.room_id[uy][ux] = Some(rid);
                while let Some((cx, cy)) = cq.pop_front() {
                    comp.push((cx as i32, cy as i32));
                    for (dx, dy) in [(1_isize, 0), (-1, 0), (0, 1), (0, -1)] {
                        let nx = cx as isize + dx;
                        let ny = cy as isize + dy;
                        if nx >= 4
                            && nx < (VILLAGE - 4) as isize
                            && ny >= 4
                            && ny < (VILLAGE - 4) as isize
                        {
                            let (nux, nuy) = (nx as usize, ny as usize);
                            if !skel.grid[nuy][nux]
                                && !exterior[nuy][nux]
                                && skel.room_id[nuy][nux].is_none()
                            {
                                skel.interior[nuy][nux] = true;
                                skel.room_id[nuy][nux] = Some(rid);
                                cq.push_back((nux, nuy));
                            }
                        }
                    }
                }
                if comp.len() >= 9 {
                    let x0 = comp.iter().map(|t| t.0).min().unwrap();
                    let y0 = comp.iter().map(|t| t.1).min().unwrap();
                    let x1 = comp.iter().map(|t| t.0).max().unwrap();
                    let y1 = comp.iter().map(|t| t.1).max().unwrap();
                    let cx =
                        comp.iter().map(|t| f64::from(t.0)).sum::<f64>() / comp.len() as f64 + 0.5;
                    let cy =
                        comp.iter().map(|t| f64::from(t.1)).sum::<f64>() / comp.len() as f64 + 0.5;
                    skel.rooms.push(RoomSpec {
                        id: rid,
                        role: RoomRole::OuterWing,
                        x0,
                        y0,
                        x1,
                        y1,
                        center: (cx, cy),
                        tiles: comp,
                        has_open_mouth: false,
                        mouth_tiles: Vec::new(),
                    });
                } else {
                    for &(tx, ty) in &comp {
                        skel.room_id[ty as usize][tx as usize] = None;
                    }
                }
            }
        }
    }
}

/// Build a non-rectilinear open-channel / island-moat / bait-funnel TH17 skeleton.
pub fn build_freeform_skeleton(rng: &mut Rng64) -> WallSkeleton {
    let mut skel = empty_skeleton();
    let budget = WALL_BUDGET_TH17 - 20;

    // Choose topology archetype: 0 = Off-Center Island + Moat, 1 = Twin Split Islands + Channel,
    // 2 = Corner Teaser + Open Bait Funnel.
    let mode = rng.next_usize(3);
    let mut planned: Vec<(i32, i32, i32, i32, RoomRole, bool)> = Vec::new();

    match mode {
        0 => {
            // Offset Town Hall island (can be central OR pushed deep toward an edge/corner)
            let cx = 22 + rng.range_i32(-5, 5);
            let cy = 22 + rng.range_i32(-5, 5);
            let hw = 5;
            let hh = 5;
            draw_enclosure(
                &mut skel,
                cx - hw,
                cy - hh,
                cx + hw,
                cy + hh,
                None,
                0,
                budget,
            );
            planned.push((
                cx - hw + 1,
                cy - hh + 1,
                cx + hw - 1,
                cy + hh - 1,
                RoomRole::TownHall,
                false,
            ));

            // 2-tile open moat around the island (zero spawn holes by geometry!)
            let moat = 2;
            let outer_x0 = (cx - hw - moat - 5).max(8);
            let outer_x1 = (cx + hw + moat + 5).min(VILLAGE - 9);
            let outer_y0 = (cy - hh - moat - 5).max(8);
            let outer_y1 = (cy + hh + moat + 5).min(VILLAGE - 9);
            let open_side = Some(rng.next_usize(4));
            draw_enclosure(
                &mut skel, outer_x0, outer_y0, outer_x1, outer_y1, open_side, 1, budget,
            );

            // Place 3 asymmetric flanking bastions strictly outside the TH island + moat
            let wings = [
                (
                    outer_x0 + 1,
                    outer_y0 + 1,
                    cx - hw - 2,
                    cy - 1,
                    RoomRole::Killbox,
                ),
                (
                    cx + hw + 2,
                    outer_y0 + 1,
                    outer_x1 - 1,
                    cy + 2,
                    RoomRole::CentralCc,
                ),
                (
                    outer_x0 + 1,
                    cy + hh + 2,
                    outer_x1 - 1,
                    outer_y1 - 1,
                    RoomRole::HeavyFlank,
                ),
            ];
            for (i, (x0, y0, x1, y1, role)) in wings.into_iter().enumerate() {
                if x1 - x0 >= 5 && y1 - y0 >= 5 {
                    let mouth = if i == 2 {
                        Some(rng.next_usize(4))
                    } else {
                        None
                    };
                    draw_enclosure(&mut skel, x0, y0, x1, y1, mouth, 1, budget);
                    planned.push((x0 + 1, y0 + 1, x1 - 1, y1 - 1, role, mouth.is_some()));
                }
            }
        }
        1 => {
            // Twin Split Islands separated by an open 2-tile central pathing channel!
            let vertical = rng.chance(0.5);
            let gap = 2;
            if vertical {
                let mid = 22 + rng.range_i32(-2, 2);
                let l_x0 = (mid - gap - 9).max(6);
                let l_x1 = mid - gap;
                let r_x0 = mid + gap;
                let r_x1 = (mid + gap + 9).min(VILLAGE - 7);
                let y0 = 11 + rng.range_i32(-2, 2);
                let y1 = 33 + rng.range_i32(-2, 2);
                draw_enclosure(&mut skel, l_x0, y0, l_x1, y1, None, 0, budget);
                draw_enclosure(&mut skel, r_x0, y0, r_x1, y1, None, 0, budget);
                let my = (y0 + y1) / 2;
                let my_r = my + rng.range_i32(-1, 1);
                for x in l_x0..=l_x1 {
                    set_wall(&mut skel, x, my, true);
                }
                for x in r_x0..=r_x1 {
                    set_wall(&mut skel, x, my_r, true);
                }
                // C-shaped open bait pocket at channel ends
                let top_y0 = (y0 - 6).max(5);
                draw_enclosure(
                    &mut skel,
                    mid - 5,
                    top_y0,
                    mid + 5,
                    y0 - 1,
                    Some(0),
                    2,
                    budget,
                );
                planned.push((
                    l_x0 + 1,
                    y0 + 1,
                    l_x1 - 1,
                    my - 1,
                    RoomRole::TownHall,
                    false,
                ));
                planned.push((
                    r_x0 + 1,
                    y0 + 1,
                    r_x1 - 1,
                    my_r - 1,
                    RoomRole::Killbox,
                    false,
                ));
                planned.push((
                    l_x0 + 1,
                    my + 1,
                    l_x1 - 1,
                    y1 - 1,
                    RoomRole::CentralCc,
                    false,
                ));
                planned.push((
                    r_x0 + 1,
                    my_r + 1,
                    r_x1 - 1,
                    y1 - 1,
                    RoomRole::HeavyFlank,
                    false,
                ));
                planned.push((
                    mid - 4,
                    top_y0 + 1,
                    mid + 4,
                    y0 - 2,
                    RoomRole::OuterWing,
                    true,
                ));
            } else {
                let mid = 22 + rng.range_i32(-2, 2);
                let t_y0 = (mid - gap - 9).max(6);
                let t_y1 = mid - gap;
                let b_y0 = mid + gap;
                let b_y1 = (mid + gap + 9).min(VILLAGE - 7);
                let x0 = 11 + rng.range_i32(-2, 2);
                let x1 = 33 + rng.range_i32(-2, 2);
                draw_enclosure(&mut skel, x0, t_y0, x1, t_y1, None, 0, budget);
                draw_enclosure(&mut skel, x0, b_y0, x1, b_y1, None, 0, budget);
                let mx = (x0 + x1) / 2;
                let mx_b = mx + rng.range_i32(-1, 1);
                for y in t_y0..=t_y1 {
                    set_wall(&mut skel, mx, y, true);
                }
                for y in b_y0..=b_y1 {
                    set_wall(&mut skel, mx_b, y, true);
                }
                planned.push((
                    x0 + 1,
                    t_y0 + 1,
                    mx - 1,
                    t_y1 - 1,
                    RoomRole::TownHall,
                    false,
                ));
                planned.push((mx + 1, t_y0 + 1, x1 - 1, t_y1 - 1, RoomRole::Killbox, false));
                planned.push((
                    x0 + 1,
                    b_y0 + 1,
                    mx_b - 1,
                    b_y1 - 1,
                    RoomRole::CentralCc,
                    false,
                ));
                planned.push((
                    mx_b + 1,
                    b_y0 + 1,
                    x1 - 1,
                    b_y1 - 1,
                    RoomRole::HeavyFlank,
                    false,
                ));
            }
        }
        _ => {
            // Corner Teaser TH + Deep Opposite Killbox + Disjoint Central CC + Open Bait Funnels
            let corner = rng.next_usize(4);
            let (th_cx, th_cy, kb_cx, kb_cy) = match corner {
                0 => (11, 11, 31, 31),
                1 => (32, 11, 12, 31),
                2 => (11, 32, 31, 12),
                _ => (32, 32, 12, 12),
            };
            draw_enclosure(
                &mut skel,
                th_cx - 5,
                th_cy - 5,
                th_cx + 5,
                th_cy + 5,
                None,
                0,
                budget,
            );
            draw_enclosure(
                &mut skel,
                kb_cx - 5,
                kb_cy - 5,
                kb_cx + 5,
                kb_cy + 5,
                Some(corner),
                2,
                budget,
            );
            // Disjoint Central CC island bridging the diagonal + outer ring shield walls
            draw_enclosure(&mut skel, 18, 18, 25, 25, None, 0, budget);
            draw_enclosure(&mut skel, 5, 17, 15, 26, Some(3), 1, budget);
            draw_enclosure(&mut skel, 28, 17, 38, 26, Some(1), 1, budget);
            draw_enclosure(&mut skel, 17, 5, 26, 15, Some(0), 1, budget);
            draw_enclosure(&mut skel, 17, 28, 26, 38, Some(2), 1, budget);
            // Flanking open-mouth C-wings on the off-diagonal corners
            let (f1x, f1y, f2x, f2y) = match corner {
                0 | 3 => (32, 11, 11, 32),
                _ => (11, 11, 32, 32),
            };
            draw_enclosure(
                &mut skel,
                f1x - 5,
                f1y - 5,
                f1x + 5,
                f1y + 5,
                Some(1),
                2,
                budget,
            );
            draw_enclosure(
                &mut skel,
                f2x - 5,
                f2y - 5,
                f2x + 5,
                f2y + 5,
                Some(2),
                2,
                budget,
            );
            planned.push((
                th_cx - 4,
                th_cy - 4,
                th_cx + 4,
                th_cy + 4,
                RoomRole::TownHall,
                false,
            ));
            planned.push((
                kb_cx - 4,
                kb_cy - 4,
                kb_cx + 4,
                kb_cy + 4,
                RoomRole::Killbox,
                true,
            ));
            planned.push((19, 19, 24, 24, RoomRole::CentralCc, false));
            planned.push((
                f1x - 4,
                f1y - 4,
                f1x + 4,
                f1y + 4,
                RoomRole::HeavyFlank,
                true,
            ));
            planned.push((
                f2x - 4,
                f2y - 4,
                f2x + 4,
                f2y + 4,
                RoomRole::OuterWing,
                true,
            ));
        }
    }

    finalize_skeleton_rooms(&mut skel, &planned);
    skel
}

impl BaseGenerator for FreeformChannelGenerator {
    fn name(&self) -> &'static str {
        "freeform-channel"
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
        let skel = build_freeform_skeleton(rng);
        build_th17_from_skeleton(skel, &genome, rules, catalog, hint, Some("freeform"))
    }
}
