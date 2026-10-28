//! Freeform walled cores. Like `design.rs`, the walled-in buildings are dealt
//! into rooms of one or two key defenses plus fillers, but each room's
//! buildings are clustered into an irregular shape (L, T, zigzag and staircase
//! outlines, so walls run diagonally as well as straight), turned to one of
//! eight orientations, and rooms are arranged by a chosen plan instead of
//! always packing snug around the Town Hall: a snug core, radial arms, a split
//! core, a spiral or a ring around a Town Hall keep. Rooms may also keep a
//! lane of open tiles between their walls and their neighbours'. The outer
//! ring, pillars, parked walls and traps are placed as in `design.rs`.
use crate::layout::AdmittedLayout;

use super::design::{anchor, defense, finish_outside, inside_share, Outside};
use super::spatial::{distance, size, Board};
use super::{Context, Proposal, ProposalRng, Rejection};

/// How rooms are arranged around the Town Hall room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrangement {
    /// Every room as close to the Town Hall as the walls allow.
    Snug,
    /// Rooms dealt along this many radial arms.
    Arms(usize),
    /// Two cores: the Town Hall's and a second one 10-12 tiles away.
    Split,
    /// Rooms along a sunflower spiral out from the Town Hall.
    Spiral,
    /// A Town Hall keep with the other rooms in a ring around it.
    Ring,
}

impl Arrangement {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "snug" => Some(Self::Snug),
            "split" => Some(Self::Split),
            "spiral" => Some(Self::Spiral),
            "ring" => Some(Self::Ring),
            _ => text
                .strip_prefix("arms")
                .and_then(|n| n.parse().ok())
                .filter(|&n: &usize| (2..=6).contains(&n))
                .map(Self::Arms),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FreewallParams {
    /// Key defenses per room, inclusive range.
    pub anchors: (usize, usize),
    /// Multiplier on the human inside shares (TH, Spell Towers stay inside).
    pub inside_scale: f64,
    /// TH centre this many tiles from the map centre, in a random direction.
    pub th_offset: Option<f64>,
    /// 0: rooms packed compact; 1: buildings attached at random sides.
    pub wiggle: f64,
    /// Chance each building joins its room by a one-tile overlap (a step).
    pub stair: f64,
    /// Chance a room keeps its walls one tile clear of other walls.
    pub lanes: f64,
    pub arrangement: Arrangement,
    /// Key defenses moved into the Town Hall's room.
    pub keep: usize,
    /// Walls held back from rooms and spread as single pillars.
    pub pillars: usize,
    /// Deal the outer ring round-robin by building type.
    pub mix: bool,
}

impl Default for FreewallParams {
    fn default() -> Self {
        Self {
            anchors: (1, 2),
            inside_scale: 1.0,
            th_offset: None,
            wiggle: 0.6,
            stair: 0.3,
            lanes: 0.0,
            arrangement: Arrangement::Snug,
            keep: 0,
            pillars: 0,
            mix: true,
        }
    }
}

/// An irregular cluster of footprints, each touching an earlier one along at
/// least one tile of edge: offsets of each building and the cluster's tiles.
fn cluster(sizes: &[i32], wiggle: f64, stair: f64, rng: &mut ProposalRng) -> Vec<(i32, i32)> {
    let mut placed: Vec<(i32, i32, i32)> = Vec::new();
    for &s in sizes {
        if placed.is_empty() {
            placed.push((0, 0, s));
            continue;
        }
        let total: i32 = placed.iter().map(|&(_, _, ps)| ps * ps).sum::<i32>() + s * s;
        let step = rng.unit() < stair;
        let mut best: Option<(f64, (i32, i32))> = None;
        for &(px, py, ps) in &placed {
            let mut candidates = Vec::new();
            for offset in (1 - s)..ps {
                candidates.push((px + ps, py + offset));
                candidates.push((px - s, py + offset));
                candidates.push((px + offset, py + ps));
                candidates.push((px + offset, py - s));
            }
            for (x, y) in candidates {
                if placed
                    .iter()
                    .any(|&(qx, qy, qs)| x < qx + qs && qx < x + s && y < qy + qs && qy < y + s)
                {
                    continue;
                }
                let (x0, y0, x1, y1) =
                    placed
                        .iter()
                        .fold((x, y, x + s, y + s), |(a, b, c, d), &(qx, qy, qs)| {
                            (a.min(qx), b.min(qy), c.max(qx + qs), d.max(qy + qs))
                        });
                let spread = ((x1 - x0) * (y1 - y0)) as f64 / total as f64;
                // Shared edge with the building it attaches to.
                let shared = if x == px + ps || x + s == px {
                    (py + ps).min(y + s) - py.max(y)
                } else {
                    (px + ps).min(x + s) - px.max(x)
                };
                let mut score = (1.0 - wiggle) * spread + wiggle * 2.0 * rng.unit();
                if step {
                    score += 0.4 * (shared - 1) as f64;
                }
                if best.is_none_or(|(b, _)| score < b) {
                    best = Some((score, (x, y)));
                }
            }
        }
        let (_, (x, y)) = best.expect("a free side always exists");
        placed.push((x, y, s));
    }
    let x0 = placed.iter().map(|p| p.0).min().unwrap_or(0);
    let y0 = placed.iter().map(|p| p.1).min().unwrap_or(0);
    placed.iter().map(|&(x, y, _)| (x - x0, y - y0)).collect()
}

/// One of the eight orientations of a cluster (offsets of top corners).
fn orient(offsets: &[(i32, i32)], sizes: &[i32], turn: usize) -> Vec<(i32, i32)> {
    let w = offsets
        .iter()
        .zip(sizes)
        .map(|(&(x, _), &s)| x + s)
        .max()
        .unwrap_or(0);
    let h = offsets
        .iter()
        .zip(sizes)
        .map(|(&(_, y), &s)| y + s)
        .max()
        .unwrap_or(0);
    offsets
        .iter()
        .zip(sizes)
        .map(|(&(x, y), &s)| {
            let (x, y) = if turn & 4 != 0 { (y, x) } else { (x, y) };
            let (w, h) = if turn & 4 != 0 { (h, w) } else { (w, h) };
            let x = if turn & 1 != 0 { w - x - s } else { x };
            let y = if turn & 2 != 0 { h - y - s } else { y };
            (x, y)
        })
        .collect()
}

const FREE: u8 = 0;
const ROOM: u8 = 1;
const WALL: u8 = 2;

fn at(grid: &[u8; 1936], x: i32, y: i32) -> u8 {
    if (0..44).contains(&x) && (0..44).contains(&y) {
        grid[(y * 44 + x) as usize]
    } else {
        WALL
    }
}

pub fn freewall_with(
    context: &Context,
    parent: &AdmittedLayout,
    seed: u64,
    params: &FreewallParams,
) -> Result<Proposal, Rejection> {
    context.check(parent)?;
    let mut rng = ProposalRng::new(seed);
    let mut draft = parent.layout().clone();
    let owned_walls = draft.walls.len();
    let n = draft.buildings.len();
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

    // Walled-in set, sampled by the human shares; the rest is the outer ring.
    let mut inside: Vec<usize> = (0..n)
        .filter(|&i| {
            let share = inside_share(&draft.buildings[i].key);
            let chance = if share >= 1.0 {
                1.0
            } else {
                (params.inside_scale * share).min(1.0)
            };
            i != th && rng.unit() < chance
        })
        .collect();
    let mut outer: Vec<usize> = (0..n)
        .filter(|&i| i != th && !inside.contains(&i))
        .collect();
    for list in [&mut inside, &mut outer] {
        for i in (1..list.len()).rev() {
            list.swap(i, rng.index(i + 1));
        }
    }

    // Rooms: the TH with up to two fillers (and a keep), then one or two
    // anchors each with fillers dealt round-robin.
    let (mut anchors, mut fillers): (Vec<usize>, Vec<usize>) = inside
        .iter()
        .partition(|&&i| anchor(&draft.buildings[i].key));
    let mut rooms: Vec<Vec<usize>> = vec![vec![th]];
    for _ in 0..rng.index(3) {
        if let Some(f) = fillers.pop() {
            rooms[0].push(f);
        }
    }
    for _ in 0..params.keep {
        if let Some(a) = anchors.pop() {
            rooms[0].push(a);
        }
    }
    let mut cursor = 0;
    while cursor < anchors.len() {
        let take = params.anchors.0 + rng.index(params.anchors.1 - params.anchors.0 + 1);
        rooms.push(anchors[cursor..(cursor + take).min(anchors.len())].to_vec());
        cursor += take;
    }
    let others = (rooms.len() - 1).max(1);
    for (k, f) in fillers.into_iter().enumerate() {
        let room = (1 + k % others).min(rooms.len() - 1);
        rooms[room].push(f);
    }

    // Where each room aims: the plan's point for it.
    let centre = match params.th_offset {
        None => (19.0 + rng.index(7) as f64, 19.0 + rng.index(7) as f64),
        Some(r) => {
            let angle = rng.unit() * std::f64::consts::TAU;
            (22.0 + r * angle.cos(), 22.0 + r * angle.sin())
        }
    };
    let spin = rng.unit() * std::f64::consts::TAU;
    let count = rooms.len().max(2);
    let second = (centre.0 + 11.0 * spin.cos(), centre.1 + 11.0 * spin.sin());
    let aim_for = |index: usize| -> (f64, f64) {
        let toward = |r: f64, a: f64| (centre.0 + r * a.cos(), centre.1 + r * a.sin());
        let point = if index == 0 {
            centre
        } else {
            match params.arrangement {
                Arrangement::Snug => centre,
                Arrangement::Arms(k) => {
                    let arm = (index - 1) % k;
                    let step = (index - 1) / k;
                    toward(
                        5.0 + 6.0 * step as f64,
                        spin + std::f64::consts::TAU * arm as f64 / k as f64,
                    )
                }
                Arrangement::Split => {
                    if index % 2 == 1 {
                        second
                    } else {
                        centre
                    }
                }
                Arrangement::Spiral => toward(
                    4.0 + 3.0 * (index as f64).sqrt(),
                    spin + 2.399_963 * index as f64,
                ),
                Arrangement::Ring => toward(
                    10.0,
                    spin + std::f64::consts::TAU * index as f64 / (count - 1) as f64,
                ),
            }
        };
        (point.0.clamp(7.0, 37.0), point.1.clamp(7.0, 37.0))
    };
    // How much new walls weigh against distance from the aim.
    let snug = match params.arrangement {
        Arrangement::Snug | Arrangement::Split => 2 + rng.index(4) as i64,
        _ => 1,
    };

    let mut grid = [FREE; 1936];
    let mut wall_count = 0;
    let mut board = Board::new();
    let mut placed = vec![false; n];
    let mut extra = outer;
    let mut queue: std::collections::VecDeque<Vec<usize>> = rooms.into();
    let mut next = 0;
    while let Some(mut members) = queue.pop_front() {
        let index = next;
        next += 1;
        members.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));
        let member_sizes: Vec<i32> = members.iter().map(|&i| sizes[i]).collect();
        let shape = cluster(&member_sizes, params.wiggle, params.stair, &mut rng);
        let offsets = orient(&shape, &member_sizes, rng.index(8));
        // Interior and wall envelope, relative to the cluster's corner.
        let mut interior: Vec<(i32, i32)> = Vec::new();
        for (&(dx, dy), &s) in offsets.iter().zip(&member_sizes) {
            for y in dy..dy + s {
                for x in dx..dx + s {
                    interior.push((x, y));
                }
            }
        }
        let mut envelope: Vec<(i32, i32)> = Vec::new();
        for &(x, y) in &interior {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let t = (x + dx, y + dy);
                    if !interior.contains(&t) && !envelope.contains(&t) {
                        envelope.push(t);
                    }
                }
            }
        }
        let w = interior.iter().map(|t| t.0).max().unwrap_or(0) + 1;
        let h = interior.iter().map(|t| t.1).max().unwrap_or(0) + 1;
        let lane = index > 0 && rng.unit() < params.lanes;
        let aim = aim_for(index);
        let mut best: Option<((i64, i64, i32, i32), (i32, i32), usize)> = None;
        // Rooms stay 4 tiles in from the edge, leaving room for the outer ring.
        for y in 4..=40 - h {
            for x in 4..=40 - w {
                if interior
                    .iter()
                    .any(|&(dx, dy)| at(&grid, x + dx, y + dy) != FREE)
                {
                    continue;
                }
                let mut new = 0;
                let mut ok = true;
                for &(dx, dy) in &envelope {
                    let (tx, ty) = (x + dx, y + dy);
                    match at(&grid, tx, ty) {
                        ROOM => ok = false,
                        FREE => new += 1,
                        _ if lane => ok = false,
                        _ => {}
                    }
                    if lane
                        && ok
                        && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(ax, ay)| {
                            let (nx, ny) = (tx + ax, ty + ay);
                            let mine = interior.contains(&(nx - x, ny - y))
                                || envelope.contains(&(nx - x, ny - y));
                            !mine
                                && at(&grid, nx, ny) == WALL
                                && (0..44).contains(&nx)
                                && (0..44).contains(&ny)
                        })
                    {
                        ok = false;
                    }
                    if !ok {
                        break;
                    }
                }
                if !ok || wall_count + new + params.pillars > owned_walls {
                    continue;
                }
                let d = distance(
                    (2 * x + w, 2 * y + h),
                    ((2.0 * aim.0).round() as i32, (2.0 * aim.1).round() as i32),
                );
                let key = (snug * new as i64 * 16 + d, d, y, x);
                if best.is_none_or(|(k, _, _)| key < k) {
                    best = Some((key, (x, y), new));
                }
            }
        }
        let Some((_, (x, y), new)) = best else {
            if members.contains(&th) {
                return Err(Rejection::RepairBudget);
            }
            // No walls left for this room: its buildings join the outer ring.
            extra.extend(members);
            continue;
        };
        for &(dx, dy) in &interior {
            grid[((y + dy) * 44 + x + dx) as usize] = ROOM;
        }
        for &(dx, dy) in &envelope {
            let cell = &mut grid[((y + dy) * 44 + x + dx) as usize];
            if *cell == FREE {
                *cell = WALL;
            }
        }
        wall_count += new;
        for (&i, &(dx, dy)) in members.iter().zip(&offsets) {
            draft.buildings[i].position = (x + dx, y + dy);
            board.take((x + dx, y + dy), sizes[i]);
            placed[i] = true;
        }
        // Spare walls wall in outer defenses too, two to a room.
        if queue.is_empty() && wall_count + 16 + params.pillars < owned_walls {
            let mut room = Vec::new();
            while room.len() < 2 {
                let Some(k) = extra
                    .iter()
                    .position(|&i| defense(&draft.buildings[i].key) && !placed[i])
                else {
                    break;
                };
                room.push(extra.remove(k));
            }
            if !room.is_empty() {
                queue.push_back(room);
            }
        }
    }
    let mut walls: Vec<(i32, i32)> = Vec::new();
    for y in 0..44 {
        for x in 0..44 {
            if at(&grid, x, y) == WALL {
                walls.push((x, y));
                board.take((x, y), 1);
            }
        }
    }
    let outside = Outside {
        sizes: &sizes,
        placed: &placed,
        extra,
        walls,
        mix: params.mix,
        pillars: params.pillars,
        fill_holes: true,
    };
    finish_outside(
        context,
        parent,
        draft,
        board,
        outside,
        &mut rng,
        "generate/Freewall",
        seed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_touch_without_overlap() {
        let sizes = [4, 3, 3, 2, 2, 2];
        for seed in 0..40 {
            let mut rng = ProposalRng::new(seed);
            let offsets = cluster(&sizes, 0.8, 0.5, &mut rng);
            for turn in 0..8 {
                let placed = orient(&offsets, &sizes, turn);
                assert!(placed.iter().all(|&(x, y)| x >= 0 && y >= 0));
                for (i, (&(ax, ay), &a)) in placed.iter().zip(&sizes).enumerate() {
                    for (&(bx, by), &b) in placed.iter().zip(&sizes).skip(i + 1) {
                        assert!(
                            !(ax < bx + b && bx < ax + a && ay < by + b && by < ay + a),
                            "overlap at seed {seed} turn {turn}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn arrangements_parse() {
        assert_eq!(Arrangement::parse("arms3"), Some(Arrangement::Arms(3)));
        assert_eq!(Arrangement::parse("ring"), Some(Arrangement::Ring));
        assert_eq!(Arrangement::parse("arms9"), None);
    }
}
