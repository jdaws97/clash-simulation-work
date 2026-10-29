//! From-scratch layouts on the pattern human TH16 bases share: a walled core
//! of small rooms, each holding one or two key defenses plus fillers and
//! packed snug so neighbouring rooms share walls and leave no drop spots, and
//! a ring of outer defenses mixed with economy and army buildings around it.
//! Inside shares come from the user's base and rb01-rb10 (references only).
use crate::layout::AdmittedLayout;

use super::repair::{finish, RepairLimits};
use super::spatial::{distance, size, Board};
use super::{Context, Proposal, ProposalRng, Rejection};

/// Fraction of each building type walled in across the 11 human TH16 bases.
pub(crate) fn inside_share(key: &str) -> f64 {
    match key {
        "th" | "crafting" | "st" => 1.0,
        "tesla" | "sweeper" => 0.9,
        "inferno" => 0.88,
        "eagle" => 0.82,
        "scatter" => 0.73,
        "bh" => 0.69,
        "banner" => 0.68,
        "mono" => 0.64,
        "ad" => 0.61,
        "mat" | "ric" | "cc" => 0.55,
        "xbow" => 0.5,
        "es" => 0.43,
        "cannon" => 0.39,
        "gs" => 0.25,
        "at" => 0.23,
        "wt" => 0.22,
        "bob" | "herohall" => 0.18,
        "bt" => 0.14,
        "mortar" => 0.11,
        "ds" | "workshop" | "dsf" | "dbarracks" => 0.09,
        _ => 0.0,
    }
}

/// Defenses a room is built around; everything else walled in is a filler.
pub(crate) fn anchor(key: &str) -> bool {
    matches!(
        key,
        "inferno"
            | "eagle"
            | "scatter"
            | "mono"
            | "xbow"
            | "ad"
            | "st"
            | "sweeper"
            | "mat"
            | "ric"
            | "crafting"
            | "cc"
            | "wt"
            | "at"
            | "mortar"
            | "bt"
            | "cannon"
    )
}

pub(crate) fn defense(key: &str) -> bool {
    anchor(key) || key == "tesla"
}

/// The outer ring dealt round-robin by type: defenses first, then the rest,
/// each pass taking one building of every type in a seeded order.
fn mixed(
    ring: &[usize],
    buildings: &[crate::layout::model::BuildingPlacement],
    rng: &mut ProposalRng,
) -> Vec<usize> {
    let mut out = Vec::with_capacity(ring.len());
    for want_defense in [true, false] {
        let mut types: Vec<(&str, Vec<usize>)> = Vec::new();
        for &i in ring {
            let key = buildings[i].key.as_str();
            if defense(key) != want_defense {
                continue;
            }
            match types.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push(i),
                None => types.push((key, vec![i])),
            }
        }
        for k in (1..types.len()).rev() {
            types.swap(k, rng.index(k + 1));
        }
        while types.iter().any(|(_, list)| !list.is_empty()) {
            for (_, list) in &mut types {
                if let Some(i) = list.pop() {
                    out.push(i);
                }
            }
        }
    }
    out
}

/// Packs footprints into the smallest near-square block: offsets and extent.
fn pack(sizes: &[i32]) -> (Vec<(i32, i32)>, i32, i32) {
    let mut placed: Vec<(i32, i32, i32)> = Vec::new();
    let (mut w, mut h) = (0, 0);
    for &s in sizes {
        let mut best = None;
        for y in 0..=h {
            for x in 0..=w {
                if placed
                    .iter()
                    .any(|&(px, py, ps)| x < px + ps && px < x + s && y < py + ps && py < y + s)
                {
                    continue;
                }
                let (nw, nh) = (w.max(x + s), h.max(y + s));
                let key = (nw * nh, nw.max(nh), y, x);
                if best.is_none_or(|(k, _)| key < k) {
                    best = Some((key, (x, y)));
                }
            }
        }
        let (_, (x, y)) = best.expect("an empty corner always fits");
        placed.push((x, y, s));
        w = w.max(x + s);
        h = h.max(y + s);
    }
    (placed.iter().map(|&(x, y, _)| (x, y)).collect(), w, h)
}

const FREE: u8 = 0;
const ROOM: u8 = 1;
const WALL: u8 = 2;

struct Grid([u8; 1936]);

impl Grid {
    fn at(&self, x: i32, y: i32) -> u8 {
        if (0..44).contains(&x) && (0..44).contains(&y) {
            self.0[(y * 44 + x) as usize]
        } else {
            WALL
        }
    }

    /// New wall tiles a room interior at (x, y) of w x h needs, or None if
    /// it would overlap or touch another room's interior or leave the map.
    fn cost(&self, x: i32, y: i32, w: i32, h: i32) -> Option<usize> {
        if x < 2 || y < 2 || x + w > 42 || y + h > 42 {
            return None;
        }
        for ty in y..y + h {
            for tx in x..x + w {
                if self.at(tx, ty) != FREE {
                    return None;
                }
            }
        }
        let mut new = 0;
        for ty in y - 1..=y + h {
            for tx in x - 1..=x + w {
                if (x..x + w).contains(&tx) && (y..y + h).contains(&ty) {
                    continue;
                }
                match self.at(tx, ty) {
                    ROOM => return None,
                    FREE => new += 1,
                    _ => {}
                }
            }
        }
        Some(new)
    }

    fn build(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for ty in y - 1..=y + h {
            for tx in x - 1..=x + w {
                let inner = (x..x + w).contains(&tx) && (y..y + h).contains(&ty);
                let cell = &mut self.0[(ty * 44 + tx) as usize];
                if inner {
                    *cell = ROOM;
                } else if *cell == FREE {
                    *cell = WALL;
                }
            }
        }
    }

    fn walls(&self) -> usize {
        self.0.iter().filter(|&&c| c == WALL).count()
    }
}

/// Steps (8-neighbour) from each tile to the nearest occupied tile; 0 on one.
fn gaps(occupied: &[bool; 1936]) -> [u8; 1936] {
    let mut gap = [u8::MAX; 1936];
    let mut queue = std::collections::VecDeque::new();
    for (i, &o) in occupied.iter().enumerate() {
        if o {
            gap[i] = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = ((i % 44) as i32, (i / 44) as i32);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if !(0..44).contains(&nx) || !(0..44).contains(&ny) {
                    continue;
                }
                let j = (ny * 44 + nx) as usize;
                if gap[j] == u8::MAX {
                    gap[j] = gap[i] + 1;
                    queue.push_back(j);
                }
            }
        }
    }
    gap
}

/// Enclosed drop spots, as admission counts them: tiles of the map and its
/// 3-tile margin outside every blocking tile's 1-tile no-deploy margin that
/// an 8-neighbour walk from the margin's edge cannot reach.
fn hole_tiles(blocking: &[(i32, i32)]) -> Vec<(i32, i32)> {
    const LO: i32 = -3;
    const SPAN: i32 = 50;
    let cell = |x: i32, y: i32| ((y - LO) * SPAN + (x - LO)) as usize;
    let inside = |x: i32, y: i32| (LO..LO + SPAN).contains(&x) && (LO..LO + SPAN).contains(&y);
    let mut blocked = vec![false; (SPAN * SPAN) as usize];
    for &(x, y) in blocking {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if inside(x + dx, y + dy) {
                    blocked[cell(x + dx, y + dy)] = true;
                }
            }
        }
    }
    let mut seen = vec![false; (SPAN * SPAN) as usize];
    let mut queue = std::collections::VecDeque::new();
    for k in LO..LO + SPAN {
        for (x, y) in [(k, LO), (k, LO + SPAN - 1), (LO, k), (LO + SPAN - 1, k)] {
            if !blocked[cell(x, y)] && !seen[cell(x, y)] {
                seen[cell(x, y)] = true;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if inside(nx, ny) && !blocked[cell(nx, ny)] && !seen[cell(nx, ny)] {
                    seen[cell(nx, ny)] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
    }
    let mut out = Vec::new();
    for y in LO..LO + SPAN {
        for x in LO..LO + SPAN {
            if !blocked[cell(x, y)] && !seen[cell(x, y)] {
                out.push((x, y));
            }
        }
    }
    out
}

/// Design choices under test; the defaults are the original generator.
#[derive(Clone, Debug)]
pub struct DesignParams {
    /// Key defenses per room, inclusive range.
    pub anchors: (usize, usize),
    /// Multiplier on the human inside shares (TH, Spell Towers stay inside).
    pub inside_scale: f64,
    /// TH centre this many tiles from the map centre, in a random direction.
    pub th_offset: Option<f64>,
    /// Free tiles between buildings in a room, and between them and its walls.
    pub gap: i32,
    pub pad: i32,
    /// Key defenses moved into the TH's own room (a keep); the main core is
    /// then built around the map centre instead of around the TH.
    pub keep: usize,
    /// Walls held back from rooms and spread as single pillars around the
    /// base, pushing drop points outward.
    pub pillars: usize,
    /// Deal the outer ring round-robin by building type (types in a seeded
    /// order) instead of by size, so neighbours differ.
    pub mix: bool,
}

impl Default for DesignParams {
    fn default() -> Self {
        Self {
            anchors: (1, 2),
            inside_scale: 1.0,
            th_offset: None,
            gap: 0,
            pad: 0,
            keep: 0,
            pillars: 0,
            mix: false,
        }
    }
}

pub fn design(
    context: &Context,
    parent: &AdmittedLayout,
    seed: u64,
) -> Result<Proposal, Rejection> {
    design_with(context, parent, seed, &DesignParams::default())
}

pub fn design_with(
    context: &Context,
    parent: &AdmittedLayout,
    seed: u64,
    params: &DesignParams,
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
            i != th
                && rng.unit() < {
                    let share = inside_share(&draft.buildings[i].key);
                    if share >= 1.0 {
                        1.0
                    } else {
                        (params.inside_scale * share).min(1.0)
                    }
                }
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

    // Rooms: the TH with up to two fillers, then one or two anchors each with
    // fillers dealt round-robin.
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
    for (k, f) in fillers.into_iter().enumerate() {
        let room = 1 + k % (rooms.len() - 1).max(1);
        let room = room.min(rooms.len() - 1);
        rooms[room].push(f);
    }

    // Lay rooms snug around the TH: fewest new walls first, then nearest.
    let centre = match params.th_offset {
        None => (14 + rng.index(9) as i32, 14 + rng.index(9) as i32),
        Some(r) => {
            let angle = rng.unit() * std::f64::consts::TAU;
            (
                (20.0 + r * angle.cos()).round() as i32,
                (20.0 + r * angle.sin()).round() as i32,
            )
        }
    };
    let snug = 2 + rng.index(4) as i64;
    let mut grid = Grid([FREE; 1936]);
    let mut board = Board::new();
    let mut placed = vec![false; n];
    let mut extra = outer.clone();
    let mut queue: std::collections::VecDeque<Vec<usize>> = rooms.into();
    // The keep's interior, so the main core can stay clear of it.
    let mut keep_room: Option<(i32, i32, i32, i32)> = None;
    while let Some(mut members) = queue.pop_front() {
        members.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));
        // With a keep, the TH room sits at its offset and the rest gather at
        // the map centre.
        let aim = if params.keep > 0 && !members.contains(&th) {
            (20, 20)
        } else {
            centre
        };
        // Spacing: footprints packed `gap` apart, then `pad` free tiles to the walls.
        let (offsets, w, h) = pack(
            &members
                .iter()
                .map(|&i| sizes[i] + params.gap)
                .collect::<Vec<_>>(),
        );
        let (w, h) = (
            w - params.gap + 2 * params.pad,
            h - params.gap + 2 * params.pad,
        );
        let offsets: Vec<(i32, i32)> = offsets
            .into_iter()
            .map(|(dx, dy)| (dx + params.pad, dy + params.pad))
            .collect();
        let mut best: Option<((i64, i64, i32, i32), (i32, i32))> = None;
        for y in 2..=42 - h {
            for x in 2..=42 - w {
                let Some(new) = grid.cost(x, y, w, h) else {
                    continue;
                };
                if let Some((kx, ky, kw, kh)) = keep_room {
                    let gx = (kx - (x + w)).max(x - (kx + kw));
                    let gy = (ky - (y + h)).max(y - (ky + kh));
                    if gx.max(gy) < 4 {
                        continue;
                    }
                }
                if grid.walls() + new + params.pillars > owned_walls {
                    continue;
                }
                let d = distance((2 * x + w, 2 * y + h), (2 * aim.0 + 4, 2 * aim.1 + 4));
                let key = (snug * new as i64 * 16 + d, d, y, x);
                if best.is_none_or(|(k, _)| key < k) {
                    best = Some((key, (x, y)));
                }
            }
        }
        let Some((_, (x, y))) = best else {
            if members.contains(&th) {
                return Err(Rejection::RepairBudget);
            }
            // No walls left for this room: its buildings join the outer ring.
            extra.extend(members);
            continue;
        };
        grid.build(x, y, w, h);
        if params.keep > 0 && members.contains(&th) {
            keep_room = Some((x, y, w, h));
        }
        for (&i, &(dx, dy)) in members.iter().zip(&offsets) {
            draft.buildings[i].position = (x + dx, y + dy);
            board.take((x + dx, y + dy), sizes[i]);
            placed[i] = true;
        }
        // Spare walls wall in outer defenses too, two to a room.
        if queue.is_empty() && grid.walls() + 16 + params.pillars < owned_walls {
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
            if grid.at(x, y) == WALL {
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
        fill_holes: false,
    };
    finish_outside(
        context,
        parent,
        draft,
        board,
        outside,
        &mut rng,
        "generate/Design",
        seed,
    )
}

/// A walled core already laid out, and what is left to place around it.
pub(crate) struct Outside<'a> {
    pub sizes: &'a [i32],
    /// Buildings already placed (inside walls).
    pub placed: &'a [bool],
    /// Buildings for the outer ring.
    pub extra: Vec<usize>,
    /// Wall tiles in use; the remaining walls become pillars or are parked.
    pub walls: Vec<(i32, i32)>,
    pub mix: bool,
    pub pillars: usize,
    /// Spend spare walls on single walls that take enclosed drop spots
    /// (holes) out of play, before any pillars.
    pub fill_holes: bool,
}

/// Places the outer ring, pillars, parked walls and traps around a walled
/// core, then repairs and admits the layout.
#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_outside(
    context: &Context,
    parent: &AdmittedLayout,
    mut draft: crate::layout::Layout,
    mut board: Board,
    outside: Outside<'_>,
    rng: &mut ProposalRng,
    label: &str,
    seed: u64,
) -> Result<Proposal, Rejection> {
    let Outside {
        sizes,
        placed,
        extra,
        walls,
        mix,
        pillars: pillar_count,
        fill_holes,
    } = outside;
    // Outer ring: defenses spread evenly by angle first, then the rest, each
    // packed against what is already there.
    let mut ring: Vec<usize> = extra.into_iter().filter(|&i| !placed[i]).collect();
    ring.sort_by_key(|&i| {
        (
            !defense(&draft.buildings[i].key),
            std::cmp::Reverse(sizes[i]),
        )
    });
    if mix {
        ring = mixed(&ring, &draft.buildings, rng);
    }
    let (cx, cy) = walls
        .iter()
        .fold((0.0, 0.0), |(a, b), &(x, y)| (a + x as f64, b + y as f64));
    let core = (cx / walls.len() as f64, cy / walls.len() as f64);
    let reach = walls
        .iter()
        .map(|&(x, y)| ((x as f64 - core.0).powi(2) + (y as f64 - core.1).powi(2)).sqrt())
        .fold(0.0, f64::max);
    let spin = rng.unit() * std::f64::consts::TAU;
    let mut budget = 4_000_000;
    let count = ring.len().max(1) as f64;
    let mut occupied = [false; 1936];
    for &(x, y) in &walls {
        occupied[(y * 44 + x) as usize] = true;
    }
    for ((b, &s), _) in draft
        .buildings
        .iter()
        .zip(sizes)
        .zip(placed)
        .filter(|(_, &p)| p)
    {
        for dy in 0..s {
            for dx in 0..s {
                occupied[((b.position.1 + dy) * 44 + b.position.0 + dx) as usize] = true;
            }
        }
    }
    for (k, &i) in ring.iter().enumerate() {
        // Layer by layer: the free spot touching what is there (gaps of at
        // most one tile leave no drop spot) nearest this building's angle.
        let angle = spin + std::f64::consts::TAU * k as f64 / count + 0.3 * (rng.unit() - 0.5);
        let gap = gaps(&occupied);
        let s = sizes[i];
        let mut best: Option<(f64, (i32, i32))> = None;
        for y in 0..=44 - s {
            for x in 0..=44 - s {
                if !board.fits((x, y), s) {
                    continue;
                }
                let contact = (0..s)
                    .flat_map(|dy| (0..s).map(move |dx| (dx, dy)))
                    .map(|(dx, dy)| gap[((y + dy) * 44 + x + dx) as usize])
                    .min()
                    .unwrap();
                let (cx, cy) = (
                    x as f64 + s as f64 / 2.0 - core.0,
                    y as f64 + s as f64 / 2.0 - core.1,
                );
                let turn = (cy.atan2(cx) - angle).rem_euclid(std::f64::consts::TAU);
                let arc = turn.min(std::f64::consts::TAU - turn) * cx.hypot(cy);
                let score = 40.0 * (contact.max(2) - 2) as f64 + arc;
                if best.is_none_or(|(b, _)| score < b) {
                    best = Some((score, (x, y)));
                }
            }
        }
        let (_, position) = best.ok_or(Rejection::RepairBudget)?;
        board.take(position, s);
        for dy in 0..s {
            for dx in 0..s {
                occupied[((position.1 + dy) * 44 + position.0 + dx) as usize] = true;
            }
        }
        draft.buildings[i].position = position;
    }

    // Held-back walls become pillars: each on the open tile 2-4 steps from the
    // base that takes the most drop tiles out of play. Any still unused go to
    // the map's edge rows; traps go near the core.
    let mut pillars: Vec<(i32, i32)> = Vec::new();
    if fill_holes {
        loop {
            if walls.len() + pillars.len() >= draft.walls.len() {
                break;
            }
            let mut blocking: Vec<(i32, i32)> = walls.iter().chain(&pillars).copied().collect();
            for (b, &s) in draft.buildings.iter().zip(sizes) {
                if b.key != "tesla" {
                    for dy in 0..s {
                        for dx in 0..s {
                            blocking.push((b.position.0 + dx, b.position.1 + dy));
                        }
                    }
                }
            }
            let holes = hole_tiles(&blocking);
            if holes.is_empty() {
                break;
            }
            // The free tile whose no-deploy margin covers the most holes.
            let mut best: Option<(usize, (i32, i32))> = None;
            for &(hx, hy) in &holes {
                for (x, y) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (hx + dx, hy + dy))) {
                    if !(0..44).contains(&x)
                        || !(0..44).contains(&y)
                        || occupied[(y * 44 + x) as usize]
                        || !board.fits((x, y), 1)
                    {
                        continue;
                    }
                    let covered = holes
                        .iter()
                        .filter(|&&(a, b)| (a - x).abs() <= 1 && (b - y).abs() <= 1)
                        .count();
                    if best.is_none_or(|(c, _)| covered > c) {
                        best = Some((covered, (x, y)));
                    }
                }
            }
            let Some((_, p)) = best else { break };
            occupied[(p.1 * 44 + p.0) as usize] = true;
            board.take(p, 1);
            pillars.push(p);
        }
    }
    while pillars.len() < pillar_count && walls.len() + pillars.len() < draft.walls.len() {
        let gap = gaps(&occupied);
        let mut best: Option<((usize, std::cmp::Reverse<u8>), (i32, i32))> = None;
        for y in 1..43 {
            for x in 1..43 {
                let here = gap[(y * 44 + x) as usize];
                if !(2..=4).contains(&here) || !board.fits((x, y), 1) {
                    continue;
                }
                let blocked = (-1..=1)
                    .flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
                    .filter(|&(a, b)| gap[(b * 44 + a) as usize] >= 2)
                    .count();
                let key = (blocked, std::cmp::Reverse(here));
                if best.is_none_or(|(k, _)| key > k) {
                    best = Some((key, (x, y)));
                }
            }
        }
        let Some((_, p)) = best else { break };
        occupied[(p.1 * 44 + p.0) as usize] = true;
        board.take(p, 1);
        pillars.push(p);
    }
    let placed_walls: Vec<(i32, i32)> = walls.iter().chain(&pillars).copied().collect();
    for (k, wall) in draft.walls.iter_mut().enumerate() {
        wall.position = if let Some(&p) = placed_walls.get(k) {
            p
        } else {
            board.near(
                (((k * 7) % 44) as i32, if k % 2 == 0 { 0 } else { 43 }),
                1,
                &mut budget,
            )?
        };
    }
    for t in &mut draft.traps {
        let r = reach * rng.unit();
        let angle = rng.unit() * std::f64::consts::TAU;
        let aim = (
            (core.0 + r * angle.cos()).round() as i32,
            (core.1 + r * angle.sin()).round() as i32,
        );
        t.position = board.near(aim, size(context, &t.key, true)?, &mut budget)?;
    }
    finish(context, parent, draft, label, seed, RepairLimits::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::model::BuildingPlacement;

    fn building(key: &str) -> BuildingPlacement {
        BuildingPlacement {
            id: key.to_owned(),
            key: key.to_owned(),
            position: (0, 0),
            mode: None,
        }
    }

    #[test]
    fn holes_are_enclosed_tiles_outside_every_no_deploy_margin() {
        // A closed 9x9 ring of walls: its 7x7 inside minus the ring's
        // one-tile margin leaves a 5x5 drop spot.
        let mut ring = Vec::new();
        for k in 10..=18 {
            ring.extend([(k, 10), (k, 18), (10, k), (18, k)]);
        }
        assert_eq!(hole_tiles(&ring).len(), 25);
        // A pillar in the middle covers 9 of them.
        ring.push((14, 14));
        assert_eq!(hole_tiles(&ring).len(), 16);
        // An opening in the ring lets the outside in.
        ring.retain(|&t| t != (14, 10) && t != (13, 10) && t != (15, 10));
        assert!(hole_tiles(&ring).is_empty());
    }

    #[test]
    fn mixed_ring_deals_types_round_robin_defenses_first() {
        let buildings: Vec<BuildingPlacement> = ["gm", "at", "gm", "at", "wt", "ec", "wt", "gm"]
            .into_iter()
            .map(building)
            .collect();
        let ring: Vec<usize> = (0..buildings.len()).collect();
        let order = mixed(&ring, &buildings, &mut ProposalRng::new(3));
        assert_eq!(order.len(), ring.len());
        let keys: Vec<&str> = order.iter().map(|&i| buildings[i].key.as_str()).collect();
        // Every defense precedes every other building.
        let last_defense = keys.iter().rposition(|k| defense(k)).unwrap();
        let first_other = keys.iter().position(|k| !defense(k)).unwrap();
        assert!(last_defense < first_other);
        // No two neighbours share a type while another type is still left.
        assert_ne!(keys[0], keys[1]);
        assert_ne!(keys[2], keys[3]);
        assert_ne!(keys[4], keys[5]);
    }
}
