//! Compartment layouts on the pattern measured on current (crafted-defense)
//! pro ranked TH16 bases (`local/th16-bases/traits.pl`): one wall outline
//! spanning nearly the whole map, split into a handful of large compartments
//! that hold several defenses each, the wall network mirror-symmetric (left
//! to right on screen, or about a screen diagonal), compartments opened by
//! one- and two-tile doors, the Town Hall in a keep of one or two rings, and
//! single walls standing in the bigger compartments. Paired buildings sit in
//! mirrored spots; the outer ring, outside pillars and traps are placed as in
//! `design.rs`.
use crate::layout::AdmittedLayout;

use super::design::{defense, finish_outside, inside_share, Outside};
use super::spatial::{size, Board};
use super::{Context, Proposal, ProposalRng, Rejection};

/// The mirror the wall network keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Symmetry {
    /// (x, y) -> (y, x): left to right on screen.
    Screen,
    /// (x, y) -> (lo + hi - x, y): about a screen diagonal.
    Diagonal,
}

impl Symmetry {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "screen" => Some(Self::Screen),
            "diagonal" => Some(Self::Diagonal),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PatternParams {
    /// None draws one of the two per seed.
    pub symmetry: Option<Symmetry>,
    /// Outline inset from the map edge, inclusive range.
    pub inset: (i32, i32),
    /// Compartments, inclusive range (mirror pairs count twice).
    pub rooms: (usize, usize),
    /// Chance each straight wall run of 5 or more tiles gets a door.
    pub doors: f64,
    /// Rings of walls around the Town Hall.
    pub keep_rings: usize,
    /// Chance a non-defense small enough for the outer band is walled in.
    pub others_inside: f64,
    /// Single walls standing inside compartments.
    pub inner_pillars: usize,
    /// Walls held back as pillars outside the outline.
    pub pillars: usize,
    /// Deal the outer ring round-robin by building type.
    pub mix: bool,
    /// How walled-in buildings are placed.
    pub placement: Placement,
    /// Allow doors in the walls of the Town Hall's compartment.
    pub core_doors: bool,
    /// Keep splitting compartments past `rooms` until at most this many
    /// walls are left over for pillars (None stops at `rooms`).
    pub spare_walls: Option<usize>,
    /// Keep splitting while any compartment has more interior tiles.
    pub max_room: Option<i32>,
    /// Wall in each defense with its human inside share (`design.rs`)
    /// instead of always.
    pub defense_shares: bool,
    /// Town Hall centre at most this many tiles from the map centre.
    pub th_reach: Option<f64>,
}

/// Placement of walled-in buildings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Each into the compartment with the most free share, packed against
    /// what is already there.
    Snug,
    /// Each at its type's distance from the Town Hall on the 31 pro bases
    /// (`ring_distance`), kept off other buildings and off its own type.
    Layered {
        /// Weight of the distance miss, per tile.
        layering: f64,
        /// Weight of each footprint edge tile touching another building.
        spacing: f64,
        /// Each building's target distance moves up to this many tiles.
        jitter: f64,
    },
}

impl Placement {
    pub fn layered() -> Self {
        Self::Layered {
            layering: 1.0,
            spacing: 1.0,
            jitter: 2.0,
        }
    }
}

impl Default for PatternParams {
    fn default() -> Self {
        Self {
            symmetry: None,
            inset: (2, 4),
            rooms: (6, 12),
            doors: 0.35,
            keep_rings: 1,
            others_inside: 0.5,
            inner_pillars: 8,
            pillars: 0,
            mix: true,
            placement: Placement::Snug,
            core_doors: true,
            spare_walls: None,
            max_room: None,
            defense_shares: false,
            th_reach: None,
        }
    }
}

/// Mean distance in tiles from the Town Hall's centre to each defense type's
/// centre on the 31 digitized pro bases (`local/th16-bases/placement.pl`).
/// Other buildings aim for the outer compartments.
pub fn ring_distance(key: &str) -> f64 {
    match key {
        "sweeper" => 8.3,
        "st" => 10.3,
        "crafting" => 10.7,
        "inferno" => 11.7,
        "tesla" => 14.2,
        "eagle" => 14.2,
        "cc" => 14.5,
        "mono" => 14.6,
        "scatter" => 15.2,
        "mat" => 15.5,
        "ric" => 16.4,
        "ad" => 16.5,
        "xbow" => 16.9,
        "cannon" => 18.4,
        "bt" => 19.1,
        "at" => 19.2,
        "wt" => 20.3,
        "mortar" => 21.3,
        _ => 20.0,
    }
}

impl PatternParams {
    pub fn validate(&self) -> Result<(), String> {
        if self.inset.0 < 0 || self.inset.0 > self.inset.1 || self.inset.1 > 19 {
            return Err("pattern.inset must be an ordered range within 0..=19".to_owned());
        }
        if self.rooms.0 == 0 || self.rooms.0 > self.rooms.1 || self.rooms.1 > 1936 {
            return Err("pattern.rooms must be an ordered range within 1..=1936".to_owned());
        }
        if self.keep_rings > 5 {
            return Err("pattern.keep_rings must be at most 5 to fit on the board".to_owned());
        }
        if self.inner_pillars > 1936 || self.pillars > 1936 {
            return Err("pattern pillar counts must be at most 1936".to_owned());
        }
        for (name, chance) in [("doors", self.doors), ("others_inside", self.others_inside)] {
            if !chance.is_finite() || !(0.0..=1.0).contains(&chance) {
                return Err(format!("pattern.{name} must be a probability within 0..=1"));
            }
        }
        Ok(())
    }
}

/// A compartment: walls on its boundary rows and columns, inclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Rect {
    fn interior(&self) -> (i32, i32) {
        (self.x1 - self.x0 - 1, self.y1 - self.y0 - 1)
    }

    fn area(&self) -> i32 {
        let (w, h) = self.interior();
        w.max(0) * h.max(0)
    }

    fn boundary(&self) -> Vec<(i32, i32)> {
        let mut tiles = Vec::new();
        for x in self.x0..=self.x1 {
            tiles.push((x, self.y0));
            tiles.push((x, self.y1));
        }
        for y in self.y0 + 1..self.y1 {
            tiles.push((self.x0, y));
            tiles.push((self.x1, y));
        }
        tiles
    }

    fn holds(&self, (x, y): (i32, i32), s: i32) -> bool {
        x > self.x0 && y > self.y0 && x + s - 1 < self.x1 && y + s - 1 < self.y1
    }
}

#[derive(Clone, Copy)]
struct Mirror {
    symmetry: Symmetry,
    sum: i32,
}

impl Mirror {
    fn tile(&self, (x, y): (i32, i32)) -> (i32, i32) {
        match self.symmetry {
            Symmetry::Screen => (y, x),
            Symmetry::Diagonal => (self.sum - x, y),
        }
    }

    /// Top corner of the mirrored footprint of a building of size `s`.
    fn footprint(&self, (x, y): (i32, i32), s: i32) -> (i32, i32) {
        match self.symmetry {
            Symmetry::Screen => (y, x),
            Symmetry::Diagonal => (self.sum - x - s + 1, y),
        }
    }

    fn rect(&self, r: Rect) -> Rect {
        match self.symmetry {
            Symmetry::Screen => Rect {
                x0: r.y0,
                y0: r.x0,
                x1: r.y1,
                y1: r.x1,
            },
            Symmetry::Diagonal => Rect {
                x0: self.sum - r.x1,
                y0: r.y0,
                x1: self.sum - r.x0,
                y1: r.y1,
            },
        }
    }
}

/// A compartment and its mirror twin (None when it is its own mirror).
#[derive(Clone, Debug)]
struct Leaf {
    rect: Rect,
    twin: Option<Rect>,
}

const MIN_INTERIOR: i32 = 4;

/// Children of a self-mirrored compartment, as leaves.
fn split_self(rect: Rect, mirror: &Mirror, rng: &mut ProposalRng) -> Option<Vec<Leaf>> {
    match mirror.symmetry {
        Symmetry::Screen => {
            // A cross at c: two smaller self-mirrored squares on the axis and
            // a mirrored pair off it.
            let (a, b) = (rect.x0, rect.x1);
            if b - a < 2 * (MIN_INTERIOR + 1) {
                return None;
            }
            let c = a
                + MIN_INTERIOR
                + 1
                + rng.index((b - a - 2 * (MIN_INTERIOR + 1) + 1) as usize) as i32;
            let low = Rect {
                x0: a,
                y0: a,
                x1: c,
                y1: c,
            };
            let high = Rect {
                x0: c,
                y0: c,
                x1: b,
                y1: b,
            };
            let off = Rect {
                x0: c,
                y0: a,
                x1: b,
                y1: c,
            };
            Some(vec![
                Leaf {
                    rect: low,
                    twin: None,
                },
                Leaf {
                    rect: high,
                    twin: None,
                },
                Leaf {
                    rect: off,
                    twin: Some(mirror.rect(off)),
                },
            ])
        }
        Symmetry::Diagonal => {
            let (w, h) = rect.interior();
            // Across the axis (two self-mirrored halves), or two cuts
            // mirrored about it (a pair either side of a self-mirrored middle).
            let across = h > 2 * MIN_INTERIOR && (rng.unit() < 0.5 || w < 3 * MIN_INTERIOR + 2);
            if across {
                let c =
                    rect.y0 + MIN_INTERIOR + 1 + rng.index((h - 2 * MIN_INTERIOR) as usize) as i32;
                return Some(vec![
                    Leaf {
                        rect: Rect { y1: c, ..rect },
                        twin: None,
                    },
                    Leaf {
                        rect: Rect { y0: c, ..rect },
                        twin: None,
                    },
                ]);
            }
            // Left cut at c, right at sum - c; the middle keeps at least
            // MIN_INTERIOR tiles.
            let lowest = rect.x0 + MIN_INTERIOR + 1;
            let highest = (mirror.sum - 1 - MIN_INTERIOR) / 2;
            if highest < lowest {
                return None;
            }
            let c = lowest + rng.index((highest - lowest + 1) as usize) as i32;
            let left = Rect { x1: c, ..rect };
            Some(vec![
                Leaf {
                    rect: left,
                    twin: Some(mirror.rect(left)),
                },
                Leaf {
                    rect: Rect {
                        x0: c,
                        x1: mirror.sum - c,
                        ..rect
                    },
                    twin: None,
                },
            ])
        }
    }
}

/// Two children of a compartment cut across its longer side.
fn split_free(rect: Rect, rng: &mut ProposalRng) -> Option<(Rect, Rect)> {
    let (w, h) = rect.interior();
    let vertical = if w > 2 * MIN_INTERIOR && h > 2 * MIN_INTERIOR {
        rng.unit() < w as f64 / (w + h) as f64
    } else {
        w > 2 * MIN_INTERIOR
    };
    if vertical {
        if w <= 2 * MIN_INTERIOR {
            return None;
        }
        let c = rect.x0 + MIN_INTERIOR + 1 + rng.index((w - 2 * MIN_INTERIOR) as usize) as i32;
        Some((Rect { x1: c, ..rect }, Rect { x0: c, ..rect }))
    } else {
        if h <= 2 * MIN_INTERIOR {
            return None;
        }
        let c = rect.y0 + MIN_INTERIOR + 1 + rng.index((h - 2 * MIN_INTERIOR) as usize) as i32;
        Some((Rect { y1: c, ..rect }, Rect { y0: c, ..rect }))
    }
}

fn wall_tiles(leaves: &[Leaf], keep: &[Rect]) -> std::collections::BTreeSet<(i32, i32)> {
    let mut tiles = std::collections::BTreeSet::new();
    for leaf in leaves {
        tiles.extend(leaf.rect.boundary());
        if let Some(twin) = leaf.twin {
            tiles.extend(twin.boundary());
        }
    }
    for ring in keep {
        tiles.extend(ring.boundary());
    }
    tiles
}

fn count_rooms(leaves: &[Leaf]) -> usize {
    leaves.iter().map(|l| 1 + l.twin.is_some() as usize).sum()
}

/// Maximal straight wall runs between junctions, corners and ends.
fn straight_runs(walls: &std::collections::BTreeSet<(i32, i32)>) -> Vec<Vec<(i32, i32)>> {
    let has = |x: i32, y: i32| walls.contains(&(x, y));
    let straight = |x: i32, y: i32, horizontal: bool| {
        if horizontal {
            has(x - 1, y) && has(x + 1, y) && !has(x, y - 1) && !has(x, y + 1)
        } else {
            has(x, y - 1) && has(x, y + 1) && !has(x - 1, y) && !has(x + 1, y)
        }
    };
    let mut runs = Vec::new();
    for horizontal in [true, false] {
        let mut seen = std::collections::BTreeSet::new();
        for &(x, y) in walls {
            if seen.contains(&(x, y)) || !straight(x, y, horizontal) {
                continue;
            }
            let (dx, dy) = if horizontal { (1, 0) } else { (0, 1) };
            let (mut sx, mut sy) = (x, y);
            while straight(sx - dx, sy - dy, horizontal) {
                sx -= dx;
                sy -= dy;
            }
            let mut run = Vec::new();
            let (mut cx, mut cy) = (sx, sy);
            while straight(cx, cy, horizontal) {
                run.push((cx, cy));
                seen.insert((cx, cy));
                cx += dx;
                cy += dy;
            }
            runs.push(run);
        }
    }
    runs
}

fn door_tiles(run: &[(i32, i32)], start: usize, width: usize, mirror: &Mirror) -> Vec<(i32, i32)> {
    let mut doors = std::collections::BTreeSet::new();
    for &tile in &run[start..start + width] {
        doors.insert(tile);
        doors.insert(mirror.tile(tile));
    }
    doors.into_iter().collect()
}

fn open_doors(
    walls: &mut std::collections::BTreeSet<(i32, i32)>,
    closed: &std::collections::BTreeSet<(i32, i32)>,
    mirror: &Mirror,
    chance: f64,
    rng: &mut ProposalRng,
) -> Vec<(i32, i32)> {
    let runs = straight_runs(walls);
    let mut decided = std::collections::BTreeSet::new();
    let mut doors = Vec::new();
    for run in &runs {
        if run.len() < 5 || decided.contains(&run[0]) || run.iter().any(|t| closed.contains(t)) {
            continue;
        }
        decided.extend(run.iter().copied());
        decided.extend(run.iter().map(|&t| mirror.tile(t)));
        if rng.unit() >= chance {
            continue;
        }
        let width = 1 + rng.index(2);
        let start = 1 + rng.index(run.len() - width - 1);
        let mut opening = door_tiles(run, start, width, mirror);
        // On a self-mirrored run, two two-tile doors can join across the
        // axis into a four-tile breach. Narrow that pair to single tiles.
        let merged = opening.iter().any(|&(x, y)| {
            [(1, 0), (0, 1)].iter().any(|&(dx, dy)| {
                opening.contains(&(x + dx, y + dy)) && opening.contains(&(x + 2 * dx, y + 2 * dy))
            })
        });
        if merged {
            opening = door_tiles(run, start, 1, mirror);
        }
        doors.extend(opening);
    }
    for tile in &doors {
        walls.remove(tile);
    }
    doors
}

pub fn pattern_with(
    context: &Context,
    parent: &AdmittedLayout,
    seed: u64,
    params: &PatternParams,
) -> Result<Proposal, Rejection> {
    params.validate().map_err(Rejection::InvalidConfig)?;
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

    let symmetry = params.symmetry.unwrap_or(if rng.unit() < 0.5 {
        Symmetry::Screen
    } else {
        Symmetry::Diagonal
    });
    let lo = params.inset.0 + rng.index((params.inset.1 - params.inset.0 + 1) as usize) as i32;
    let hi = 43 - lo;
    let mirror = Mirror {
        symmetry,
        sum: lo + hi,
    };
    let root = Rect {
        x0: lo,
        y0: lo,
        x1: hi,
        y1: hi,
    };

    // Keep walls are reserved before the compartments are cut.
    let keep_walls: usize = (0..params.keep_rings).map(|k| 4 * (5 + 8 * k)).sum();
    let budget = owned_walls.saturating_sub(params.inner_pillars + params.pillars + keep_walls);
    let target = params.rooms.0 + rng.index(params.rooms.1 - params.rooms.0 + 1);
    let mut leaves = vec![Leaf {
        rect: root,
        twin: None,
    }];
    let mut stuck = 0;
    let wants_split = |leaves: &[Leaf]| {
        count_rooms(leaves) < target
            || params
                .spare_walls
                .is_some_and(|spare| wall_tiles(leaves, &[]).len() + spare < budget)
            || params
                .max_room
                .is_some_and(|cap| leaves.iter().any(|l| l.rect.area() > cap))
    };
    while wants_split(&leaves) && stuck < 40 {
        // Split one of the larger compartments.
        let mut order: Vec<usize> = (0..leaves.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(leaves[i].rect.area()));
        let oversized = params.max_room.map_or(0, |cap| {
            order
                .iter()
                .take_while(|&&i| leaves[i].rect.area() > cap)
                .count()
        });
        let pick = order[rng.index(order.len().min(oversized.max(3)))];
        let leaf = leaves[pick].clone();
        let children = match leaf.twin {
            None => split_self(leaf.rect, &mirror, &mut rng),
            Some(_) => split_free(leaf.rect, &mut rng).map(|(a, b)| {
                vec![
                    Leaf {
                        rect: a,
                        twin: Some(mirror.rect(a)),
                    },
                    Leaf {
                        rect: b,
                        twin: Some(mirror.rect(b)),
                    },
                ]
            }),
        };
        let Some(children) = children else {
            stuck += 1;
            continue;
        };
        let mut trial = leaves.clone();
        trial.remove(pick);
        trial.extend(children);
        if wall_tiles(&trial, &[]).len() > budget {
            stuck += 1;
            continue;
        }
        leaves = trial;
    }

    // Town Hall keep: on the axis, in the self-mirrored compartment that
    // holds it best, at a seeded point along the axis.
    let mut spots: Vec<(Rect, (i32, i32))> = Vec::new();
    // Offset and size of the keep's outermost ring (or the bare TH).
    let (margin, extent) = match params.keep_rings {
        0 => (0, 4),
        rings => {
            let m = 1 + 4 * (rings as i32 - 1);
            (m, 4 + 2 * m)
        }
    };
    for leaf in leaves.iter().filter(|l| l.twin.is_none()) {
        let r = leaf.rect;
        for t in r.x0.min(r.y0)..=r.x1.max(r.y1) {
            let corner = match symmetry {
                Symmetry::Screen => (t, t),
                Symmetry::Diagonal => {
                    if (mirror.sum - 3) % 2 != 0 {
                        continue;
                    }
                    ((mirror.sum - 3) / 2, t)
                }
            };
            if r.holds((corner.0 - margin, corner.1 - margin), extent) {
                spots.push((r, corner));
            }
        }
    }
    if let Some(reach) = params.th_reach {
        spots.retain(|(_, c)| {
            ((c.0 as f64 + 2.0 - 22.0).powi(2) + (c.1 as f64 + 2.0 - 22.0).powi(2)).sqrt() <= reach
        });
    }
    if spots.is_empty() {
        return Err(Rejection::NotApplicable("no room for the keep".to_owned()));
    }
    let (core_room, corner) = spots[rng.index(spots.len())];
    let keep: Vec<Rect> = (0..params.keep_rings as i32)
        .map(|k| Rect {
            x0: corner.0 - 1 - 4 * k,
            y0: corner.1 - 1 - 4 * k,
            x1: corner.0 + 4 + 4 * k,
            y1: corner.1 + 4 + 4 * k,
        })
        .collect();

    // Walls, then doors in mirrored pairs of straight runs.
    let mut walls = wall_tiles(&leaves, &keep);
    let mut closed: std::collections::BTreeSet<(i32, i32)> = keep
        .first()
        .map(|r| r.boundary().into_iter().collect())
        .unwrap_or_default();
    if !params.core_doors {
        // No lane into the Town Hall's compartment.
        closed.extend(core_room.boundary());
        closed.extend(core_room.boundary().into_iter().map(|t| mirror.tile(t)));
    }
    let doors = open_doors(&mut walls, &closed, &mirror, params.doors, &mut rng);
    if walls.len() + params.inner_pillars + params.pillars > owned_walls {
        return Err(Rejection::RepairBudget);
    }

    let mut board = Board::new();
    let mut occupied = [false; 1936];
    let index = |(x, y): (i32, i32)| (y * 44 + x) as usize;
    let take = |board: &mut Board, occupied: &mut [bool; 1936], p: (i32, i32), s: i32| {
        board.take(p, s);
        for dy in 0..s {
            for dx in 0..s {
                occupied[index((p.0 + dx, p.1 + dy))] = true;
            }
        }
    };
    for &w in &walls {
        take(&mut board, &mut occupied, w, 1);
    }
    for &d in &doors {
        // Doors stay open: nothing is built on them.
        take(&mut board, &mut occupied, d, 1);
    }
    let mut placed = vec![false; n];
    draft.buildings[th].position = corner;
    take(&mut board, &mut occupied, corner, 4);
    placed[th] = true;

    // Walled-in buildings, paired by type for mirrored spots.
    let mut inside: Vec<usize> = (0..n)
        .filter(|&i| {
            let key = &draft.buildings[i].key;
            let walled = if defense(key) {
                !params.defense_shares || rng.unit() < inside_share(key)
            } else {
                rng.unit() < params.others_inside
            };
            i != th && (walled || sizes[i] > lo)
        })
        .collect();
    for i in (1..inside.len()).rev() {
        inside.swap(i, rng.index(i + 1));
    }
    inside.sort_by_key(|&i| {
        (
            !defense(&draft.buildings[i].key),
            std::cmp::Reverse(sizes[i]),
            draft.buildings[i].key.clone(),
        )
    });
    let mut units: Vec<Vec<usize>> = Vec::new();
    let mut k = 0;
    while k < inside.len() {
        if k + 1 < inside.len()
            && draft.buildings[inside[k]].key == draft.buildings[inside[k + 1]].key
        {
            units.push(vec![inside[k], inside[k + 1]]);
            k += 2;
        } else {
            units.push(vec![inside[k]]);
            k += 1;
        }
    }

    // Each unit goes to the compartment (pair) with the most free share,
    // avoiding a second building of the same type, packed snug.
    let mut used = vec![0i32; leaves.len()];
    let mut keys: Vec<Vec<String>> = vec![Vec::new(); leaves.len()];
    let mut extra: Vec<usize> = (0..n)
        .filter(|&i| i != th && !inside.contains(&i))
        .collect();
    let snug = |occupied: &[bool; 1936], p: (i32, i32), s: i32| -> i32 {
        let mut touching = 0;
        for d in -1..=s {
            for (x, y) in [
                (p.0 + d, p.1 - 1),
                (p.0 + d, p.1 + s),
                (p.0 - 1, p.1 + d),
                (p.0 + s, p.1 + d),
            ] {
                if !(0..44).contains(&x) || !(0..44).contains(&y) || occupied[index((x, y))] {
                    touching += 1;
                }
            }
        }
        touching
    };
    let open = |occupied: &[bool; 1936], board: &Board, p: (i32, i32), s: i32| {
        board.fits(p, s) && (0..s).all(|d| (0..s).all(|e| !occupied[index((p.0 + d, p.1 + e))]))
    };
    if let Placement::Layered {
        layering,
        spacing,
        jitter,
    } = params.placement
    {
        // Innermost types first, then the other buildings largest first.
        let rank = |unit: &Vec<usize>| {
            let key = &draft.buildings[unit[0]].key;
            let ring = if defense(key) || key == "cc" {
                ring_distance(key)
            } else {
                100.0 - sizes[unit[0]] as f64
            };
            (ring * 10.0) as i64
        };
        units.sort_by_key(rank);
        let mut built = [false; 1936];
        for dy in 0..4 {
            for dx in 0..4 {
                built[index((corner.0 + dx, corner.1 + dy))] = true;
            }
        }
        let centre = (corner.0 as f64 + 2.0, corner.1 as f64 + 2.0);
        let mut centres: Vec<(String, (f64, f64))> = Vec::new();
        let contacts = |built: &[bool; 1936], p: (i32, i32), s: i32| -> i32 {
            let mut touching = 0;
            for d in 0..s {
                for (x, y) in [
                    (p.0 + d, p.1 - 1),
                    (p.0 + d, p.1 + s),
                    (p.0 - 1, p.1 + d),
                    (p.0 + s, p.1 + d),
                ] {
                    if (0..44).contains(&x) && (0..44).contains(&y) && built[index((x, y))] {
                        touching += 1;
                    }
                }
            }
            touching
        };
        for unit in units {
            let s = sizes[unit[0]];
            let key = draft.buildings[unit[0]].key.clone();
            let pair = unit.len() == 2;
            let target = ring_distance(&key) + jitter * (2.0 * rng.unit() - 1.0);
            let mut best: Option<(f64, (i32, i32), Option<(i32, i32)>)> = None;
            for leaf in &leaves {
                for r in std::iter::once(leaf.rect).chain(leaf.twin) {
                    for y in r.y0 + 1..r.y1 {
                        for x in r.x0 + 1..r.x1 {
                            let p = (x, y);
                            if !r.holds(p, s) || !open(&occupied, &board, p, s) {
                                continue;
                            }
                            let q = mirror.footprint(p, s);
                            let mut second = None;
                            let mut score = 0.0;
                            if pair {
                                let overlap = (p.0 - q.0).abs() < s && (p.1 - q.1).abs() < s;
                                if overlap || !open(&occupied, &board, q, s) {
                                    continue;
                                }
                                second = Some(q);
                            } else if leaf.twin.is_none() && q == p {
                                // A lone building on the axis is its own mirror.
                                score += 2.0;
                            }
                            let c = (x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                            let d = ((c.0 - centre.0).powi(2) + (c.1 - centre.1).powi(2)).sqrt();
                            let same = centres
                                .iter()
                                .filter(|(k, o)| {
                                    *k == key && (o.0 - c.0).powi(2) + (o.1 - c.1).powi(2) < 36.0
                                })
                                .count();
                            score += -layering * (d - target).abs()
                                - spacing * contacts(&built, p, s) as f64
                                - 2.0 * same as f64
                                + 0.5 * rng.unit();
                            if best.as_ref().is_none_or(|(b, _, _)| score > *b) {
                                best = Some((score, p, second));
                            }
                        }
                    }
                }
            }
            let Some((_, p, second)) = best else {
                extra.extend(unit);
                continue;
            };
            for (&i, position) in unit.iter().zip(std::iter::once(p).chain(second)) {
                draft.buildings[i].position = position;
                take(&mut board, &mut occupied, position, s);
                for dy in 0..s {
                    for dx in 0..s {
                        built[index((position.0 + dx, position.1 + dy))] = true;
                    }
                }
                centres.push((
                    key.clone(),
                    (
                        position.0 as f64 + s as f64 / 2.0,
                        position.1 as f64 + s as f64 / 2.0,
                    ),
                ));
                placed[i] = true;
            }
        }
        units = Vec::new();
    }
    for unit in units {
        let s = sizes[unit[0]];
        let key = draft.buildings[unit[0]].key.clone();
        let pair = unit.len() == 2;
        let mut order: Vec<(f64, usize)> = (0..leaves.len())
            .map(|l| {
                let area = leaves[l].rect.area().max(1) as f64;
                let free = 1.0 - used[l] as f64 / area;
                let same = keys[l].iter().filter(|k| **k == key).count() as f64;
                // A lone building prefers a self-mirrored compartment.
                let lone = if !pair && leaves[l].twin.is_some() {
                    0.3
                } else {
                    0.0
                };
                (free - 0.4 * same - lone + 0.1 * rng.unit(), l)
            })
            .collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut done = false;
        for (_, l) in order {
            let leaf = &leaves[l];
            let r = leaf.rect;
            let mut best: Option<(f64, (i32, i32), Option<(i32, i32)>)> = None;
            for y in r.y0 + 1..r.y1 {
                for x in r.x0 + 1..r.x1 {
                    let p = (x, y);
                    if !r.holds(p, s) || !open(&occupied, &board, p, s) {
                        continue;
                    }
                    let mut second = None;
                    let mut score = snug(&occupied, p, s) as f64 + 0.5 * rng.unit();
                    let q = mirror.footprint(p, s);
                    if pair {
                        let overlap = (p.0 - q.0).abs() < s && (p.1 - q.1).abs() < s;
                        if overlap || !open(&occupied, &board, q, s) {
                            continue;
                        }
                        second = Some(q);
                    } else if leaf.twin.is_none() && q == p {
                        // A lone building on the axis is its own mirror.
                        score += 4.0;
                    }
                    if best.as_ref().is_none_or(|(b, _, _)| score > *b) {
                        best = Some((score, p, second));
                    }
                }
            }
            if let Some((_, p, second)) = best {
                draft.buildings[unit[0]].position = p;
                take(&mut board, &mut occupied, p, s);
                placed[unit[0]] = true;
                if let Some(q) = second {
                    draft.buildings[unit[1]].position = q;
                    take(&mut board, &mut occupied, q, s);
                    placed[unit[1]] = true;
                }
                used[l] += if pair && leaf.twin.is_some() {
                    s * s
                } else {
                    s * s * unit.len() as i32
                };
                keys[l].push(key.clone());
                done = true;
                break;
            }
        }
        if !done {
            extra.extend(unit);
        }
    }

    // Single walls inside compartments, mirrored, on open tiles away from
    // other walls and buildings.
    let mut walls: Vec<(i32, i32)> = walls.into_iter().collect();
    let mut inner = 0;
    let mut candidates: Vec<(i32, i32)> = Vec::new();
    for leaf in &leaves {
        let r = leaf.rect;
        for y in r.y0 + 2..r.y1 - 1 {
            for x in r.x0 + 2..r.x1 - 1 {
                let clear =
                    (-1..=1).all(|dy| (-1..=1).all(|dx| !occupied[index((x + dx, y + dy))]));
                if clear {
                    candidates.push((x, y));
                }
            }
        }
    }
    for i in (1..candidates.len()).rev() {
        candidates.swap(i, rng.index(i + 1));
    }
    for p in candidates {
        if inner + 2 > params.inner_pillars || walls.len() + 2 > owned_walls {
            break;
        }
        let q = mirror.tile(p);
        let clear = |t: (i32, i32)| {
            (-1..=1).all(|dy| (-1..=1).all(|dx| !occupied[index((t.0 + dx, t.1 + dy))]))
        };
        if !clear(p) || !clear(q) {
            continue;
        }
        for t in if p == q { vec![p] } else { vec![p, q] } {
            take(&mut board, &mut occupied, t, 1);
            walls.push(t);
            inner += 1;
        }
    }
    let spare = owned_walls.saturating_sub(walls.len());
    let outside = Outside {
        sizes: &sizes,
        placed: &placed,
        extra,
        walls,
        mix: params.mix,
        pillars: params.pillars.max(spare),
        fill_holes: true,
    };
    finish_outside(
        context,
        parent,
        draft,
        board,
        outside,
        &mut rng,
        "generate/Pattern",
        seed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_map_footprints_onto_each_other() {
        let screen = Mirror {
            symmetry: Symmetry::Screen,
            sum: 43,
        };
        assert_eq!(screen.footprint((5, 9), 3), (9, 5));
        let diagonal = Mirror {
            symmetry: Symmetry::Diagonal,
            sum: 43,
        };
        // A 3x3 at x 5..7 mirrors to x 36..38.
        assert_eq!(diagonal.footprint((5, 9), 3), (36, 9));
        let r = Rect {
            x0: 3,
            y0: 3,
            x1: 20,
            y1: 30,
        };
        assert_eq!(diagonal.rect(diagonal.rect(r)), r);
        assert_eq!(screen.rect(screen.rect(r)), r);
    }

    #[test]
    fn splits_keep_compartments_within_their_parent() {
        for symmetry in [Symmetry::Screen, Symmetry::Diagonal] {
            let mirror = Mirror { symmetry, sum: 43 };
            let root = Rect {
                x0: 3,
                y0: 3,
                x1: 40,
                y1: 40,
            };
            for seed in 0..30 {
                let mut rng = ProposalRng::new(seed);
                let children = split_self(root, &mirror, &mut rng).expect("the root splits");
                for leaf in children {
                    for r in std::iter::once(leaf.rect).chain(leaf.twin) {
                        assert!(r.x0 >= 3 && r.y0 >= 3 && r.x1 <= 40 && r.y1 <= 40, "{r:?}");
                        let (w, h) = r.interior();
                        assert!(w >= MIN_INTERIOR && h >= MIN_INTERIOR, "{r:?}");
                    }
                    if leaf.twin.is_none() {
                        assert_eq!(mirror.rect(leaf.rect), leaf.rect);
                    }
                }
            }
        }
    }

    #[test]
    fn straight_runs_stop_at_corners() {
        let r = Rect {
            x0: 0,
            y0: 0,
            x1: 6,
            y1: 4,
        };
        let walls: std::collections::BTreeSet<(i32, i32)> = r.boundary().into_iter().collect();
        let mut lengths: Vec<usize> = straight_runs(&walls).iter().map(Vec::len).collect();
        lengths.sort_unstable();
        assert_eq!(lengths, vec![3, 3, 5, 5]);
    }

    #[test]
    fn mirrored_doors_stay_narrow_and_leave_the_inner_keep_closed() {
        let outline = Rect {
            x0: 3,
            y0: 3,
            x1: 40,
            y1: 40,
        };
        let keep = Rect {
            x0: 17,
            y0: 17,
            x1: 26,
            y1: 26,
        };
        let inner_ring: std::collections::BTreeSet<_> = keep.boundary().into_iter().collect();
        for symmetry in [Symmetry::Screen, Symmetry::Diagonal] {
            let mirror = Mirror { symmetry, sum: 43 };
            for seed in 0..100 {
                let mut walls: std::collections::BTreeSet<_> =
                    outline.boundary().into_iter().collect();
                walls.extend(&inner_ring);
                let doors = open_doors(
                    &mut walls,
                    &inner_ring,
                    &mirror,
                    1.0,
                    &mut ProposalRng::new(seed),
                );
                assert!(!doors.is_empty());
                assert!(inner_ring.is_subset(&walls));
                assert!(walls.iter().all(|&tile| walls.contains(&mirror.tile(tile))));
                for &(x, y) in &doors {
                    assert!(!walls.contains(&(x, y)));
                    for (dx, dy) in [(1, 0), (0, 1)] {
                        assert!(
                            !doors.contains(&(x + dx, y + dy))
                                || !doors.contains(&(x + 2 * dx, y + 2 * dy)),
                            "merged doors at ({x}, {y}), {symmetry:?} seed {seed}"
                        );
                    }
                }
            }
        }
    }
}
