//! Original synthetic layouts, with one inventory resolver and packing board.
//! Structural plans are placed before buildings; remaining owned walls are
//! packed only after all footprints, never created or discarded.
use std::collections::BTreeSet;

use crate::json::Json;
use crate::layout::json::{number, object, string};
use crate::layout::model::{AdmissionPolicy, InventoryPolicy, Layout, Mode, Tile};
use crate::layout::{admit, AdmittedLayout};

use super::operators::walls::rectangle;
use super::repair::{finish, RepairLimits};
use super::spatial::{distance, role, size, Board};
use super::{Context, Proposal, ProposalRng, Rejection};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Style {
    Grid,
    Offset,
    Rings,
    Wide,
    Freeform,
    Organic,
    Cram,
    Onion,
    Scatter,
    Compartment,
    Design,
}

impl Style {
    pub const ALL: [Self; 11] = [
        Self::Grid,
        Self::Offset,
        Self::Rings,
        Self::Wide,
        Self::Freeform,
        Self::Organic,
        Self::Cram,
        Self::Onion,
        Self::Scatter,
        Self::Compartment,
        Self::Design,
    ];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TownHallZone {
    Central,
    Mid,
    Edge,
}

impl TownHallZone {
    pub const ALL: [Self; 3] = [Self::Central, Self::Mid, Self::Edge];

    fn target(self, rng: &mut ProposalRng) -> Tile {
        let radius = match self {
            Self::Central => 0,
            Self::Mid => 10,
            Self::Edge => 18,
        };
        match rng.index(4) {
            0 => (20 + radius, 20),
            1 => (20, 20 + radius),
            2 => (20 - radius, 20),
            _ => (20, 20 - radius),
        }
    }
}

fn wall_plan(style: Style, rng: &mut ProposalRng) -> Vec<Tile> {
    let mut walls = BTreeSet::new();
    match style {
        Style::Grid | Style::Offset | Style::Wide => {
            let (left, right, top, bottom) = if style == Style::Wide {
                (3, 40, 10, 33)
            } else {
                (6, 37, 6, 37)
            };
            for x in left..=right {
                walls.insert((x, top));
                walls.insert((x, bottom));
            }
            for y in top..=bottom {
                walls.insert((left, y));
                walls.insert((right, y));
            }
            for y in (top + 7..bottom).step_by(8) {
                for x in left..=right {
                    walls.insert((x, y));
                }
            }
            for (band, y) in (top..bottom).step_by(8).enumerate() {
                let shift = if band % 2 == 0 { 0 } else { 4 };
                for x in (left + 8 + shift..right).step_by(9) {
                    for dy in 0..=8.min(bottom - y) {
                        walls.insert((x, y + dy));
                    }
                }
            }
        }
        Style::Rings | Style::Onion => {
            for extent in [8, 20, 32] {
                walls.extend(rectangle((22 - extent / 2, 22 - extent / 2), extent));
            }
        }
        Style::Freeform => {
            walls.extend(rectangle((5, 5), 32));
            let mut rooms = vec![(6, 6, 36, 36)];
            for _ in 0..5 {
                let i = rng.index(rooms.len());
                let (x0, y0, x1, y1) = rooms.remove(i);
                if x1 - x0 >= y1 - y0 && x1 - x0 >= 14 {
                    let cut = (x0 + x1) / 2 + rng.index(3) as i32 - 1;
                    for y in y0..=y1 {
                        walls.insert((cut, y));
                    }
                    rooms.push((x0, y0, cut - 1, y1));
                    rooms.push((cut + 1, y0, x1, y1));
                } else if y1 - y0 >= 14 {
                    let cut = (y0 + y1) / 2 + rng.index(3) as i32 - 1;
                    for x in x0..=x1 {
                        walls.insert((x, cut));
                    }
                    rooms.push((x0, y0, x1, cut - 1));
                    rooms.push((x0, cut + 1, x1, y1));
                } else {
                    rooms.push((x0, y0, x1, y1));
                }
            }
        }
        Style::Organic => {
            let seeds: Vec<_> = (0..8)
                .map(|_| (7 + rng.index(30) as i32, 7 + rng.index(30) as i32))
                .collect();
            let owner = |p: Tile| {
                seeds
                    .iter()
                    .enumerate()
                    .min_by_key(|(i, q)| (distance(p, **q), *i))
                    .unwrap()
                    .0
            };
            for y in 5..39 {
                for x in 5..39 {
                    let p = (x, y);
                    // Voronoi boundaries; axis-neighbor edges avoid diagonal
                    // facing assumptions and leave room for larger footprints.
                    if owner(p) != owner((x + 1, y)) || owner(p) != owner((x, y + 1)) {
                        walls.insert(p);
                    }
                }
            }
        }
        Style::Cram | Style::Scatter => {
            for y in (2..42).step_by(3) {
                for x in 1..43 {
                    if x % 6 < 4 && (!(7..=36).contains(&x) || !(7..=36).contains(&y)) {
                        walls.insert((x, y));
                    }
                }
            }
        }
        Style::Design => {}
        Style::Compartment => {
            // Four bands in each direction, with 5..8 free tiles per cell.
            // The fixed seam at 19 keeps the central TH footprint intact;
            // the final column also accommodates the mid-zone TH at x=30.
            let axes = std::array::from_fn::<_, 2, _>(|_| {
                let first = 6 + rng.index(2) as i32;
                let last_seam = 27 + rng.index(2) as i32;
                [
                    first,
                    first + 6,
                    19,
                    last_seam,
                    last_seam + 8 + rng.index(2) as i32,
                ]
            });
            for x in axes[0] {
                for y in axes[1][0]..=axes[1][4] {
                    walls.insert((x, y));
                }
            }
            for y in axes[1] {
                for x in axes[0][0]..=axes[0][4] {
                    walls.insert((x, y));
                }
            }
        }
    }
    if style == Style::Offset {
        walls.into_iter().map(|(x, y)| (x + 3, y - 2)).collect()
    } else {
        walls.into_iter().collect()
    }
}

/// Resolve a declared fully-merged synthetic inventory, admit it, then repack.
/// Owned-account generation uses generate() on its admitted account template.
pub fn preset(
    context: &Context,
    th: i64,
    style: Style,
    zone: TownHallZone,
    seed: u64,
) -> Result<AdmittedLayout, Rejection> {
    Ok(generate(context, &template(context, th)?, style, zone, seed)?.candidate)
}

/// The declared fully merged synthetic inventory for a TH, admitted, before
/// any style places it.
pub fn template(context: &Context, th: i64) -> Result<AdmittedLayout, Rejection> {
    let inventory = context
        .rules
        .town_halls
        .get(&th)
        .ok_or_else(|| Rejection::InvalidConfig("TH must be 16..18".to_owned()))?;
    let mut board = Board::new();
    let mut budget = 2_000_000;
    let mut buildings = Vec::new();
    let mut building_keys: Vec<_> = inventory.buildings.iter().collect();
    building_keys
        .sort_by_key(|(k, _)| (std::cmp::Reverse(size(context, k, false).unwrap_or(0)), *k));
    for (key, count) in building_keys {
        for _ in 0..*count {
            let p = board.near((0, 0), size(context, key, false)?, &mut budget)?;
            let mut fields = vec![
                ("key".to_owned(), string(key)),
                ("x".to_owned(), number(p.0)),
                ("y".to_owned(), number(p.1)),
            ];
            if key == "crafting" {
                fields.push(("mode".to_owned(), string("cake")));
            }
            buildings.push(Json::Obj(fields));
        }
    }
    let mut traps = Vec::new();
    for (key, count) in &inventory.traps {
        for _ in 0..*count {
            let p = board.near((0, 0), size(context, key, true)?, &mut budget)?;
            traps.push(object([
                ("key", string(key)),
                ("x", number(p.0)),
                ("y", number(p.1)),
            ]));
        }
    }
    let mut walls = Vec::new();
    for _ in 0..inventory.walls {
        let p = board.near((0, 0), 1, &mut budget)?;
        walls.push(Json::Arr(vec![number(p.0), number(p.1)]));
    }
    let raw = object([
        (
            "name",
            string("declared synthetic M2 generator; no real-game calibration"),
        ),
        ("town_hall", number(th as i32)),
        ("buildings", Json::Arr(buildings)),
        ("traps", Json::Arr(traps)),
        ("walls", Json::Arr(walls)),
        ("heroes", Json::Arr(Vec::new())),
        ("cc_troops", Json::Arr(Vec::new())),
        ("guardian", Json::Null),
    ]);
    let template = Layout::from_json(&raw).map_err(Rejection::Admission)?;
    let policy = AdmissionPolicy {
        require_all_walls: true,
        inventory: InventoryPolicy::FullyMerged,
        ..AdmissionPolicy::default()
    };
    let template = admit(template, &context.rules, context.catalog.clone(), &policy)
        .map_err(Rejection::Admission)?;
    Ok(template)
}

pub fn generate(
    context: &Context,
    parent: &AdmittedLayout,
    style: Style,
    zone: TownHallZone,
    seed: u64,
) -> Result<Proposal, Rejection> {
    context.check(parent)?;
    let mut rng = ProposalRng::new(seed);
    let mut draft = parent.layout().clone();
    let target = zone.target(&mut rng);
    if style == Style::Design {
        return crate::design::design(context, parent, seed);
    }
    if style == Style::Compartment {
        let mut compartment_rng = rng.clone();
        match generate_compartment(context, parent, zone, seed, target, &mut compartment_rng) {
            // Partial owned inventories may have only a handful of walls.
            // Retain bounded packing when they cannot support a closed network.
            Err(Rejection::NotApplicable(_)) => {}
            result => return result,
        }
    }
    let mut plan = wall_plan(style, &mut rng);
    // Leave the TH footprint and its immediate ring free in every zone.
    plan.retain(|&(x, y)| {
        !(target.0 - 1..=target.0 + 4).contains(&x) || !(target.1 - 1..=target.1 + 4).contains(&y)
    });
    plan.sort_by_key(|&p| (distance(p, (22, 22)), p));
    let mut board = Board::new();
    let structural = draft.walls.len().min(plan.len()).min(240);
    for (wall, position) in draft.walls.iter_mut().zip(plan).take(structural) {
        board.take(position, 1);
        wall.position = position;
    }
    let mut order: Vec<_> = (0..draft.buildings.len()).collect();
    order.sort_by_key(|&i| {
        let b = &draft.buildings[i];
        (
            b.key != "th",
            std::cmp::Reverse(size(context, &b.key, false).unwrap_or(0)),
            role(&b.key),
            i,
        )
    });
    let mut budget = 2_000_000;
    for i in order {
        let b = &mut draft.buildings[i];
        let s = size(context, &b.key, false)?;
        let aim = if b.key == "th" {
            target
        } else if style == Style::Scatter {
            (rng.index(41) as i32, rng.index(41) as i32)
        } else if matches!(style, Style::Cram | Style::Onion) {
            (20, 20)
        } else {
            let radius = role(&b.key).clamp(0, 120) / 6 + rng.index(4) as i32;
            let (dx, dy) = [
                (1, 0),
                (0, 1),
                (-1, 0),
                (0, -1),
                (1, 1),
                (-1, 1),
                (-1, -1),
                (1, -1),
            ][rng.index(8)];
            (target.0 + radius * dx, target.1 + radius * dy)
        };
        b.position = board.near(aim, s, &mut budget)?;
        if b.key == "firespitter" {
            b.mode = Some(if b.position.0 < target.0 {
                Mode::W
            } else if b.position.0 > target.0 {
                Mode::E
            } else if b.position.1 < target.1 {
                Mode::N
            } else {
                Mode::S
            });
        }
    }
    for t in &mut draft.traps {
        let aim = (
            target.0 + rng.index(19) as i32 - 8,
            target.1 + rng.index(19) as i32 - 8,
        );
        t.position = board.near(aim, size(context, &t.key, true)?, &mut budget)?;
    }
    for (i, wall) in draft.walls.iter_mut().enumerate().skip(structural) {
        let aim = if style == Style::Onion {
            (22 - (i % 33) as i32, 22 + (i % 17) as i32)
        } else {
            ((i % 44) as i32, if i % 2 == 0 { 2 } else { 41 })
        };
        wall.position = board.near(aim, 1, &mut budget)?;
    }
    finish(
        context,
        parent,
        draft,
        &format!("generate/{style:?}/{zone:?}"),
        seed,
        RepairLimits::default(),
    )
}

fn compartment_core(key: &str) -> bool {
    matches!(
        key,
        "inferno" | "scatter" | "mono" | "eagle" | "xbow" | "swt" | "firespitter" | "revenge"
    )
}

fn rotate_compartment(mut position: Tile, footprint: i32, turns: usize) -> Tile {
    for _ in 0..turns {
        position = (44 - footprint - position.1, position.0);
    }
    position
}

// Doubled centres preserve half-tile footprints without floating-point choices.
fn compartment_center(position: Tile, footprint: i32) -> Tile {
    (2 * position.0 + footprint, 2 * position.1 + footprint)
}

const COMPARTMENT_WALL: usize = usize::MAX;

/// Label wall-only, four-connected regions. Buildings never obstruct this fill.
/// Zero denotes only the border-connected exterior.
fn compartment_regions(walls: &[Tile]) -> ([usize; 44 * 44], usize) {
    const UNVISITED: usize = usize::MAX - 1;
    let mut regions = [UNVISITED; 44 * 44];
    for &(x, y) in walls {
        regions[(y * 44 + x) as usize] = COMPARTMENT_WALL;
    }
    let mut next_region = 1;
    for start in 0..regions.len() {
        if regions[start] != UNVISITED {
            continue;
        }
        let mut tiles = vec![start];
        regions[start] = next_region;
        let mut cursor = 0;
        let mut border = false;
        while cursor < tiles.len() {
            let index = tiles[cursor];
            cursor += 1;
            let x = (index % 44) as i32;
            let y = (index / 44) as i32;
            border |= x == 0 || y == 0 || x == 43 || y == 43;
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if !(0..44).contains(&nx) || !(0..44).contains(&ny) {
                    continue;
                }
                let neighbor = (ny * 44 + nx) as usize;
                if regions[neighbor] == UNVISITED {
                    regions[neighbor] = next_region;
                    tiles.push(neighbor);
                }
            }
        }
        if border {
            for index in tiles {
                regions[index] = 0;
            }
        } else {
            next_region += 1;
        }
    }
    (regions, next_region)
}

fn compartment_walls(
    target: Tile,
    count: usize,
    turns: usize,
    rng: &mut ProposalRng,
) -> Result<Vec<Tile>, Rejection> {
    let mut walls: BTreeSet<_> = wall_plan(Style::Compartment, rng).into_iter().collect();
    let left = walls.iter().map(|p| p.0).min().unwrap();
    let right = walls.iter().map(|p| p.0).max().unwrap();
    let top = walls.iter().map(|p| p.1).min().unwrap();
    let bottom = walls.iter().map(|p| p.1).max().unwrap();
    if target.0 == 38 || target.1 == 38 || target.0 == 2 || target.1 == 2 {
        // Keep the main defensive network central; attach a seventeenth room
        // for an edge TH rather than translating the entire base to the edge.
        for x in right..=42 {
            walls.insert((x, 19));
            walls.insert((x, 26));
        }
        for y in 19..=26 {
            walls.insert((42, y));
        }
    }
    if walls.len() > count {
        return Err(Rejection::NotApplicable(
            "not enough owned walls for the compartment network".to_owned(),
        ));
    }
    let (regions, _) = compartment_regions(&walls.iter().copied().collect::<Vec<_>>());
    let mut ring = Vec::new();
    for x in left - 1..=right + 1 {
        ring.push((x, top - 1));
    }
    for y in top..=bottom + 1 {
        ring.push((right + 1, y));
    }
    for x in (left - 1..=right).rev() {
        ring.push((x, bottom + 1));
    }
    for y in (top..=bottom).rev() {
        ring.push((left - 1, y));
    }
    let start = rng.index(ring.len());
    for offset in 0..ring.len() {
        if walls.len() == count {
            break;
        }
        let p = ring[(start + offset) % ring.len()];
        if regions[(p.1 * 44 + p.0) as usize] == 0 {
            walls.insert(p);
        }
    }
    if walls.len() != count {
        return Err(Rejection::NotApplicable(
            "owned walls exceed the compartment outer ring".to_owned(),
        ));
    }
    Ok(walls
        .into_iter()
        .map(|p| rotate_compartment(p, 1, turns))
        .collect())
}

struct CompartmentBoard {
    board: Board,
    regions: [usize; 44 * 44],
    loads: Vec<usize>,
}

impl CompartmentBoard {
    fn new(walls: &[Tile]) -> Self {
        let (regions, count) = compartment_regions(walls);
        let mut board = Board::new();
        for &p in walls {
            board.take(p, 1);
        }
        Self {
            board,
            regions,
            loads: vec![0; count],
        }
    }

    fn region(&self, position: Tile, footprint: i32) -> usize {
        let center = (position.0 + footprint / 2, position.1 + footprint / 2);
        self.regions[(center.1 * 44 + center.0) as usize]
    }

    fn place(
        &mut self,
        footprint: i32,
        aim: Tile,
        enclosed: bool,
        allowed: impl Fn(Tile) -> bool,
    ) -> Result<Tile, Rejection> {
        let position = (0..=44 - footprint)
            .flat_map(|y| (0..=44 - footprint).map(move |x| (x, y)))
            .filter(|&p| {
                self.board.fits(p, footprint)
                    && (self.region(p, footprint) != 0) == enclosed
                    && allowed(p)
            })
            .min_by_key(|&p| {
                let load = self.loads[self.region(p, footprint)];
                (load, distance(p, aim), p.1, p.0)
            })
            .ok_or(Rejection::RepairBudget)?;
        self.board.take(position, footprint);
        if enclosed {
            let region = self.region(position, footprint);
            self.loads[region] += 1;
        }
        Ok(position)
    }
}

fn compartment_air_spacing(candidate: Tile, centers: &[Tile]) -> bool {
    if centers.iter().any(|&p| distance(candidate, p) < 18 * 18) {
        return false;
    }
    for (i, &a) in centers.iter().enumerate() {
        for &b in &centers[..i] {
            let cross = (b.0 - a.0) as i64 * (candidate.1 - a.1) as i64
                - (b.1 - a.1) as i64 * (candidate.0 - a.0) as i64;
            // Every altitude of the triangle must exceed 1.5 tiles, including
            // distances from earlier ADs to lines through the new placement.
            let longest = distance(a, b)
                .max(distance(a, candidate))
                .max(distance(b, candidate));
            if cross * cross <= 9 * longest {
                return false;
            }
        }
    }
    true
}

fn generate_compartment(
    context: &Context,
    parent: &AdmittedLayout,
    zone: TownHallZone,
    seed: u64,
    target: Tile,
    rng: &mut ProposalRng,
) -> Result<Proposal, Rejection> {
    let turns = if target.0 < 20 {
        2
    } else if target.1 < 20 {
        3
    } else if target.1 > 20 {
        1
    } else {
        0
    };
    let mut draft = parent.layout().clone();
    let walls = compartment_walls(target, draft.walls.len(), turns, rng)?;
    let mut board = CompartmentBoard::new(&walls);
    for (wall, position) in draft.walls.iter_mut().zip(walls) {
        wall.position = position;
    }

    // Put camps and non-storage economy/army buildings outside first. Keep
    // storages as compartment fillers, and mix ordinary defenses into the ring.
    let mut outer_order: Vec<_> = draft
        .buildings
        .iter()
        .enumerate()
        .filter(|(_, b)| b.key != "th" && b.key != "ad" && !compartment_core(&b.key))
        .map(|(i, b)| {
            let priority = if b.key == "camp" {
                0
            } else if matches!(b.key.as_str(), "gs" | "es" | "ds") {
                3
            } else if role(&b.key) == 120 || b.key == "crafting" {
                1
            } else {
                2
            };
            (priority, rng.next_u64(), i)
        })
        .collect();
    outer_order.sort_unstable();
    let mut outside = vec![false; draft.buildings.len()];
    for &(_, _, i) in outer_order.iter().take(55 + rng.index(11)) {
        outside[i] = true;
    }
    let mut order: Vec<_> = (0..draft.buildings.len()).collect();
    order.sort_by_key(|&i| {
        let b = &draft.buildings[i];
        let group = if b.key == "th" {
            0
        } else if b.key == "ad" {
            1
        } else if compartment_core(&b.key) {
            2
        } else if !outside[i] {
            3
        } else {
            4
        };
        (
            group,
            std::cmp::Reverse(size(context, &b.key, false).unwrap_or(0)),
            role(&b.key),
            i,
        )
    });

    let mut air_centers = Vec::new();
    let mut camps = 0;
    for i in order {
        let b = &mut draft.buildings[i];
        let footprint = size(context, &b.key, false)?;
        b.position = if b.key == "th" {
            board.place(footprint, target, true, |p| p == target)?
        } else if b.key == "ad" {
            let anchors = [(14, 8), (31, 14), (25, 31), (8, 25)];
            let anchor = anchors[air_centers.len() % anchors.len()];
            let aim = (
                anchor.0 + rng.index(3) as i32 - 1,
                anchor.1 + rng.index(3) as i32 - 1,
            );
            let position = board.place(
                footprint,
                rotate_compartment(aim, footprint, turns),
                true,
                |p| compartment_air_spacing(compartment_center(p, footprint), &air_centers),
            )?;
            air_centers.push(compartment_center(position, footprint));
            position
        } else if compartment_core(&b.key) {
            let anchors = [
                (11, 20),
                (29, 20),
                (20, 11),
                (20, 29),
                (13, 13),
                (27, 13),
                (27, 27),
                (13, 27),
            ];
            let aim = anchors[rng.index(anchors.len())];
            board.place(footprint, aim, true, |p| {
                distance(compartment_center(p, footprint), (44, 44)) <= 28 * 28
            })?
        } else if outside[i] {
            let edge = 43 - footprint;
            let aim = if b.key == "camp" && camps < 4 {
                let corner = [(1, 1), (edge, 1), (edge, edge), (1, edge)][camps];
                camps += 1;
                corner
            } else {
                let along = 1 + rng.index(edge as usize) as i32;
                match rng.index(4) {
                    0 => (along, 1),
                    1 => (edge, along),
                    2 => (along, edge),
                    _ => (1, along),
                }
            };
            board.place(footprint, aim, false, |_| true)?
        } else {
            let aim = (8 + rng.index(27) as i32, 8 + rng.index(27) as i32);
            board.place(footprint, aim, true, |_| true)?
        };
        if b.key == "firespitter" {
            b.mode = Some(if b.position.0 < target.0 {
                Mode::W
            } else if b.position.0 > target.0 {
                Mode::E
            } else if b.position.1 < target.1 {
                Mode::N
            } else {
                Mode::S
            });
        }
    }
    let mut budget = 2_000_000;
    for trap in &mut draft.traps {
        let aim = (8 + rng.index(27) as i32, 8 + rng.index(27) as i32);
        trap.position = board
            .board
            .near(aim, size(context, &trap.key, true)?, &mut budget)?;
    }
    finish(
        context,
        parent,
        draft,
        &format!("generate/Compartment/{zone:?}"),
        seed,
        RepairLimits::default(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use super::*;
    use crate::layout::BaseRules;

    fn context() -> &'static Context {
        static CONTEXT: OnceLock<Context> = OnceLock::new();
        CONTEXT.get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            Context {
                rules: Arc::new(
                    BaseRules::load(&root.join("data/generated/base_rules.json")).unwrap(),
                ),
                catalog: Arc::new(
                    crate::catalog::Catalog::load(&root.join("data/generated/catalog.json"))
                        .unwrap(),
                ),
            }
        })
    }

    // Deliberately measure the admitted wall set independently of the packing
    // board. Buildings are non-wall tiles, including their entire footprints.
    fn measure_regions(layout: &Layout) -> (Vec<Vec<Tile>>, [usize; 44 * 44]) {
        let walls: BTreeSet<_> = layout.walls.iter().map(|w| w.position).collect();
        let mut visited = BTreeSet::new();
        let mut compartments = Vec::new();
        let mut labels = [usize::MAX; 44 * 44];
        for y in 0..44 {
            for x in 0..44 {
                let start = (x, y);
                if walls.contains(&start) || !visited.insert(start) {
                    continue;
                }
                let mut pending = vec![start];
                let mut component = Vec::new();
                let mut border = false;
                while let Some(p) = pending.pop() {
                    component.push(p);
                    border |= p.0 == 0 || p.0 == 43 || p.1 == 0 || p.1 == 43;
                    for q in [
                        (p.0 - 1, p.1),
                        (p.0 + 1, p.1),
                        (p.0, p.1 - 1),
                        (p.0, p.1 + 1),
                    ] {
                        if (0..44).contains(&q.0)
                            && (0..44).contains(&q.1)
                            && !walls.contains(&q)
                            && visited.insert(q)
                        {
                            pending.push(q);
                        }
                    }
                }
                if border {
                    for (px, py) in component {
                        labels[(py * 44 + px) as usize] = 0;
                    }
                } else if component.len() >= 4 {
                    compartments.push(component);
                    for &(px, py) in compartments.last().unwrap() {
                        labels[(py * 44 + px) as usize] = compartments.len();
                    }
                }
            }
        }
        (compartments, labels)
    }

    fn measure_layout(context: &Context, layout: &Layout, target: Tile) -> [f64; 6] {
        let (compartments, labels) = measure_regions(layout);
        assert!((10..=18).contains(&compartments.len()));
        assert_eq!(
            layout.walls.len(),
            context.rules.town_halls[&layout.town_hall].walls
        );
        let unique_walls: BTreeSet<_> = layout.walls.iter().map(|w| w.position).collect();
        assert_eq!(unique_walls.len(), layout.walls.len());

        let mut radius = 0.0_f64;
        let mut outside = 0;
        let mut core_radii = Vec::new();
        let mut air = Vec::new();
        let mut economy_inside = 0;
        let mut economy_outside = 0;
        for b in &layout.buildings {
            let footprint = size(context, &b.key, false).unwrap();
            let center = (
                b.position.0 as f64 + footprint as f64 / 2.0,
                b.position.1 as f64 + footprint as f64 / 2.0,
            );
            let center_tile = (center.0.floor() as usize, center.1.floor() as usize);
            let label = labels[center_tile.1 * 44 + center_tile.0];
            let enclosed = (1..=compartments.len()).contains(&label);
            let exterior = label == 0;
            let r = (center.0 - 22.0).hypot(center.1 - 22.0);
            radius = radius.max(r);
            outside += usize::from(exterior);
            if b.key == "th" {
                assert_eq!(b.position, target);
                assert!(enclosed, "Town Hall is outside the walls");
            }
            if matches!(
                b.key.as_str(),
                "inferno"
                    | "scatter"
                    | "mono"
                    | "eagle"
                    | "xbow"
                    | "swt"
                    | "firespitter"
                    | "revenge"
            ) {
                assert!(enclosed, "{} is outside the walls", b.key);
                core_radii.push(r);
            }
            if b.key == "ad" {
                assert!(enclosed, "Air Defense is outside the walls");
                air.push(center);
            }
            if matches!(
                b.key.as_str(),
                "gs" | "es"
                    | "ds"
                    | "gm"
                    | "ec"
                    | "dd"
                    | "camp"
                    | "barracks"
                    | "dbarracks"
                    | "lab"
                    | "sf"
                    | "dsf"
                    | "workshop"
                    | "pethouse"
                    | "smith"
                    | "herohall"
                    | "helper"
                    | "bh"
                    | "bob"
                    | "crafting"
            ) {
                economy_inside += usize::from(enclosed);
                economy_outside += usize::from(exterior);
            }
        }
        assert!(economy_inside > 0 && economy_outside > 0);
        assert!(radius >= 25.0, "outer radius {radius}");
        assert!((40..=80).contains(&outside), "outside buildings {outside}");
        let core_mean = core_radii.iter().sum::<f64>() / core_radii.len() as f64;
        assert!(core_mean <= 14.0, "core mean radius {core_mean}");
        assert_eq!(air.len(), 4);
        let mut air_distance = f64::INFINITY;
        let mut air_clearance = f64::INFINITY;
        for (i, &a) in air.iter().enumerate() {
            for (j, &b) in air.iter().enumerate().skip(i + 1) {
                let length = (b.0 - a.0).hypot(b.1 - a.1);
                air_distance = air_distance.min(length);
                for (k, &c) in air.iter().enumerate() {
                    if k != i && k != j {
                        let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
                        air_clearance = air_clearance.min(cross.abs() / length);
                    }
                }
            }
        }
        assert!(air_distance >= 9.0, "AD pair distance {air_distance}");
        assert!(air_clearance > 1.5, "AD line clearance {air_clearance}");
        [
            compartments.len() as f64,
            radius,
            outside as f64,
            air_distance,
            air_clearance,
            core_mean,
        ]
    }

    fn print_statistics(label: &str, samples: &[[f64; 6]]) {
        let metrics = [
            "compartments",
            "outer radius",
            "outside buildings",
            "AD minimum pair distance",
            "AD minimum line clearance",
            "core mean radius",
        ];
        println!("{label}: {} successes", samples.len());
        for (i, metric) in metrics.iter().enumerate() {
            let mut values: Vec<_> = samples.iter().map(|row| row[i]).collect();
            values.sort_by(f64::total_cmp);
            let middle = values.len() / 2;
            let median = (values[middle] + values[(values.len() - 1) / 2]) / 2.0;
            println!(
                "  {metric}: min={:.3}, median={median:.3}, max={:.3}",
                values[0],
                values[values.len() - 1]
            );
        }
    }

    #[test]
    fn compartment_presets_meet_human_structure_requirements() {
        let context = context();
        let mut all_samples = Vec::new();
        for th in 16..=18 {
            let mut th_samples = Vec::new();
            for zone in TownHallZone::ALL {
                let mut successes = 0;
                for seed in 0..20 {
                    let result = preset(context, th, Style::Compartment, zone, seed);
                    let layout = match result {
                        Ok(layout) => layout,
                        Err(error) => {
                            println!("TH{th}/{zone:?}/seed={seed}: {error:?}");
                            continue;
                        }
                    };
                    let target = zone.target(&mut ProposalRng::new(seed));
                    let sample = std::panic::catch_unwind(|| {
                        measure_layout(context, layout.layout(), target)
                    })
                    .unwrap_or_else(|error| {
                        eprintln!("measurement failed: TH{th}/{zone:?}/seed={seed}");
                        std::panic::resume_unwind(error)
                    });
                    th_samples.push(sample);
                    successes += 1;
                }
                assert!(
                    successes >= 18,
                    "TH{th}/{zone:?}: only {successes}/20 succeeded"
                );
            }
            print_statistics(&format!("TH{th}"), &th_samples);
            all_samples.extend(th_samples);
        }
        print_statistics("TH16..18, all zones, seeds 0..20", &all_samples);
    }
}
