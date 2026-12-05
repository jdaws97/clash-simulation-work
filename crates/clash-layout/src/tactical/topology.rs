//! Compartment graph, deployable mask, dead zones, islands, open channels,
//! suspected 2×2 hidden-trap pockets, and Wall Breaker breach nodes.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::model::Tile;

use super::{VisibleScene, MARGIN, VILLAGE, WORLD_SPAN};

const VILLAGE_CELLS: usize = (VILLAGE * VILLAGE) as usize;
const WORLD_CELLS: usize = (WORLD_SPAN * WORLD_SPAN) as usize;

/// An enclosed wall-bounded compartment (excluding the border-connected exterior).
#[derive(Clone, Debug)]
pub struct Compartment {
    pub id: usize,
    pub area: usize,
    pub centroid: (f64, f64),
    pub bbox: (i32, i32, i32, i32), // (x0, y0, x1, y1) inclusive
    pub building_indices: Vec<usize>,
    pub key_defense_count: usize,
    pub total_value: f64,
    pub has_th: bool,
    pub has_cc: bool,
    pub is_dead_zone: bool,
    pub is_island: bool,
    pub adjacent_compartments: Vec<usize>,
}

/// A 1- or 2-tile doorway / anti-WB open channel between collinear wall ends.
#[derive(Clone, Debug)]
pub struct OpenChannel {
    pub pos: Tile,
    pub width: i32,
    pub horizontal: bool,
    pub touches_exterior: bool,
}

/// A perimeter or outer-layer wall breach tile evaluated for Wall Breaker value.
#[derive(Clone, Debug)]
pub struct BreachNode {
    pub pos: Tile,
    pub is_junction: bool,
    pub compartments_opened: Vec<usize>,
    pub unlocked_key_defenses: Vec<usize>,
    pub unlocked_value: f64,
}

/// Complete spatial topology derived strictly from visible buildings & walls.
#[derive(Clone, Debug)]
pub struct Topology {
    /// Village wall mask (`y * 44 + x`).
    pub wall_mask: Vec<bool>,
    /// Visible-building + wall occupancy mask (`y * 44 + x`, Teslas excluded).
    pub occupied_mask: Vec<bool>,
    /// World deploy-blocked bitmap over `[-3, 47)^2` (`(y + 3) * 50 + (x + 3)`).
    pub deploy_blocked: Vec<bool>,
    /// World exterior-deployable bitmap over `[-3, 47)^2`.
    pub exterior_deployable: Vec<bool>,
    /// Exterior deployable tiles on the perimeter of the blocked zone (candidate hero/troop drops).
    pub perimeter_deploy_tiles: Vec<Tile>,
    /// Enclosed interior drop holes (tiles outside deploy mask unreachable from edge).
    pub hole_tiles: Vec<Tile>,
    /// 0-1 BFS minimum walls crossed from village border (`y * 44 + x`).
    pub wall_depth: Vec<u8>,
    /// Compartment ID per village tile (`0` = exterior, `usize::MAX` = wall, `1..` = enclosed).
    pub tile_compartment: Vec<usize>,
    /// Enclosed wall compartments (`id = 1..`).
    pub compartments: Vec<Compartment>,
    /// 1-2 tile doorways / anti-WB open channels.
    pub open_channels: Vec<OpenChannel>,
    /// Unoccupied interior 2×2 pockets visible to a scout (candidate Tesla/GB/Giga tells).
    pub suspect_2x2_gaps: Vec<Tile>,
    /// Normalized Shannon entropy (0..=1) of suspected 2×2 gaps across 8 angular sectors.
    pub gap_entropy: f64,
    /// Top Wall Breaker breach nodes ranked by unlocked defensive value.
    pub breach_nodes: Vec<BreachNode>,
}

impl Topology {
    #[inline]
    pub fn world_idx(x: i32, y: i32) -> Option<usize> {
        let wx = x + MARGIN;
        let wy = y + MARGIN;
        ((0..WORLD_SPAN).contains(&wx) && (0..WORLD_SPAN).contains(&wy))
            .then_some((wy * WORLD_SPAN + wx) as usize)
    }

    #[inline]
    pub fn is_exterior_deployable(&self, x: i32, y: i32) -> bool {
        Self::world_idx(x, y).is_some_and(|i| self.exterior_deployable[i])
    }

    #[inline]
    pub fn is_wall(&self, x: i32, y: i32) -> bool {
        (0..VILLAGE).contains(&x)
            && (0..VILLAGE).contains(&y)
            && self.wall_mask[(y * VILLAGE + x) as usize]
    }

    #[inline]
    pub fn depth_at(&self, x: i32, y: i32) -> u8 {
        if (0..VILLAGE).contains(&x) && (0..VILLAGE).contains(&y) {
            self.wall_depth[(y * VILLAGE + x) as usize]
        } else {
            0
        }
    }
}

pub(crate) fn analyze(scene: &VisibleScene) -> Topology {
    let mut wall_mask = vec![false; VILLAGE_CELLS];
    let mut occupied_mask = vec![false; VILLAGE_CELLS];
    let mut deploy_blocked = vec![false; WORLD_CELLS];

    let mut dilate = |x: i32, y: i32| {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(i) = Topology::world_idx(x + dx, y + dy) {
                    deploy_blocked[i] = true;
                }
            }
        }
    };

    for b in &scene.buildings {
        for dy in 0..b.size {
            for dx in 0..b.size {
                let tx = b.pos.0 + dx;
                let ty = b.pos.1 + dy;
                if (0..VILLAGE).contains(&tx) && (0..VILLAGE).contains(&ty) {
                    occupied_mask[(ty * VILLAGE + tx) as usize] = true;
                }
                dilate(tx, ty);
            }
        }
    }
    for &(wx, wy) in &scene.walls {
        wall_mask[(wy * VILLAGE + wx) as usize] = true;
        occupied_mask[(wy * VILLAGE + wx) as usize] = true;
        dilate(wx, wy);
    }

    // 8-connected flood fill from outer world boundary [-3, 47)^2 to separate
    // exterior deployable ground from enclosed drop holes.
    let mut exterior_deployable = vec![false; WORLD_CELLS];
    let mut queue = VecDeque::new();
    for k in -MARGIN..VILLAGE + MARGIN {
        for (x, y) in [
            (k, -MARGIN),
            (k, VILLAGE + MARGIN - 1),
            (-MARGIN, k),
            (VILLAGE + MARGIN - 1, k),
        ] {
            if let Some(i) = Topology::world_idx(x, y) {
                if !deploy_blocked[i] && !exterior_deployable[i] {
                    exterior_deployable[i] = true;
                    queue.push_back((x, y));
                }
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x + dx;
                let ny = y + dy;
                if let Some(i) = Topology::world_idx(nx, ny) {
                    if !deploy_blocked[i] && !exterior_deployable[i] {
                        exterior_deployable[i] = true;
                        queue.push_back((nx, ny));
                    }
                }
            }
        }
    }

    let mut hole_tiles = Vec::new();
    let mut perimeter_deploy_tiles = Vec::new();
    for y in -MARGIN..VILLAGE + MARGIN {
        for x in -MARGIN..VILLAGE + MARGIN {
            let idx = Topology::world_idx(x, y).unwrap();
            if !deploy_blocked[idx] && !exterior_deployable[idx] {
                hole_tiles.push((x, y));
            } else if exterior_deployable[idx] {
                // Keep exterior tiles directly bordering the deploy-blocked frontier.
                let touches_blocked =
                    [(-1, 0), (1, 0), (0, -1), (0, 1)]
                        .into_iter()
                        .any(|(dx, dy)| {
                            Topology::world_idx(x + dx, y + dy).is_some_and(|n| deploy_blocked[n])
                        });
                if touches_blocked {
                    perimeter_deploy_tiles.push((x, y));
                }
            }
        }
    }

    // 0-1 BFS wall depth from village edges (4-connected).
    let mut wall_depth = vec![u8::MAX; VILLAGE_CELLS];
    let mut deque = VecDeque::new();
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if x == 0 || y == 0 || x == VILLAGE - 1 || y == VILLAGE - 1 {
                let idx = (y * VILLAGE + x) as usize;
                let cost = u8::from(wall_mask[idx]);
                wall_depth[idx] = cost;
                if cost == 0 {
                    deque.push_front((x, y));
                } else {
                    deque.push_back((x, y));
                }
            }
        }
    }
    while let Some((x, y)) = deque.pop_front() {
        let cur = wall_depth[(y * VILLAGE + x) as usize];
        for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if !(0..VILLAGE).contains(&nx) || !(0..VILLAGE).contains(&ny) {
                continue;
            }
            let nidx = (ny * VILLAGE + nx) as usize;
            let step = u8::from(wall_mask[nidx]);
            let cand = cur.saturating_add(step);
            if cand < wall_depth[nidx] {
                wall_depth[nidx] = cand;
                if step == 0 {
                    deque.push_front((nx, ny));
                } else {
                    deque.push_back((nx, ny));
                }
            }
        }
    }

    // 4-connected wall-only compartment labeling.
    const UNVISITED: usize = usize::MAX - 1;
    let mut tile_compartment = vec![UNVISITED; VILLAGE_CELLS];
    for (idx, &is_w) in wall_mask.iter().enumerate() {
        if is_w {
            tile_compartment[idx] = usize::MAX;
        }
    }
    let mut next_id = 1usize;
    let mut raw_compartments: Vec<(usize, Vec<Tile>)> = Vec::new();
    for start in 0..VILLAGE_CELLS {
        if tile_compartment[start] != UNVISITED {
            continue;
        }
        let mut tiles = Vec::new();
        let mut q = VecDeque::from([start]);
        tile_compartment[start] = next_id;
        let mut touches_edge = false;
        while let Some(idx) = q.pop_front() {
            let x = (idx % VILLAGE as usize) as i32;
            let y = (idx / VILLAGE as usize) as i32;
            if x == 0 || y == 0 || x == VILLAGE - 1 || y == VILLAGE - 1 {
                touches_edge = true;
            }
            tiles.push((x, y));
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if !(0..VILLAGE).contains(&nx) || !(0..VILLAGE).contains(&ny) {
                    continue;
                }
                let nidx = (ny * VILLAGE + nx) as usize;
                if tile_compartment[nidx] == UNVISITED {
                    tile_compartment[nidx] = next_id;
                    q.push_back(nidx);
                }
            }
        }
        if touches_edge {
            for (x, y) in tiles {
                tile_compartment[(y * VILLAGE + x) as usize] = 0;
            }
        } else {
            raw_compartments.push((next_id, tiles));
            next_id += 1;
        }
    }

    let compartments: Vec<Compartment> = raw_compartments
        .into_iter()
        .map(|(id, tiles)| {
            let area = tiles.len();
            let (mut sx, mut sy) = (0.0, 0.0);
            let (mut x0, mut y0, mut x1, mut y1) = (VILLAGE, VILLAGE, 0, 0);
            for &(x, y) in &tiles {
                sx += x as f64 + 0.5;
                sy += y as f64 + 0.5;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
            Compartment {
                id,
                area,
                centroid: (sx / area.max(1) as f64, sy / area.max(1) as f64),
                bbox: (x0, y0, x1, y1),
                building_indices: Vec::new(),
                key_defense_count: 0,
                total_value: 0.0,
                has_th: false,
                has_cc: false,
                is_dead_zone: false,
                is_island: false,
                adjacent_compartments: Vec::new(),
            }
        })
        .collect();

    // Detect 1-tile and 2-tile open wall channels / doorways.
    let mut open_channels = Vec::new();
    let is_w = |x: i32, y: i32| -> bool {
        (0..VILLAGE).contains(&x)
            && (0..VILLAGE).contains(&y)
            && wall_mask[(y * VILLAGE + x) as usize]
    };
    let is_free_nonwall = |x: i32, y: i32| -> bool {
        (0..VILLAGE).contains(&x)
            && (0..VILLAGE).contains(&y)
            && !wall_mask[(y * VILLAGE + x) as usize]
    };
    for y in 1..VILLAGE - 1 {
        for x in 1..VILLAGE - 1 {
            if wall_mask[(y * VILLAGE + x) as usize] {
                continue;
            }
            // 1-tile horizontal wall doorway (walls left and right, open top/bottom).
            if is_w(x - 1, y)
                && is_w(x + 1, y)
                && is_free_nonwall(x, y - 1)
                && is_free_nonwall(x, y + 1)
            {
                let ext = wall_depth[((y - 1) * VILLAGE + x) as usize] == 0
                    || wall_depth[((y + 1) * VILLAGE + x) as usize] == 0;
                open_channels.push(OpenChannel {
                    pos: (x, y),
                    width: 1,
                    horizontal: true,
                    touches_exterior: ext,
                });
            }
            // 1-tile vertical wall doorway (walls top and bottom, open left/right).
            if is_w(x, y - 1)
                && is_w(x, y + 1)
                && is_free_nonwall(x - 1, y)
                && is_free_nonwall(x + 1, y)
            {
                let ext = wall_depth[(y * VILLAGE + (x - 1)) as usize] == 0
                    || wall_depth[(y * VILLAGE + (x + 1)) as usize] == 0;
                open_channels.push(OpenChannel {
                    pos: (x, y),
                    width: 1,
                    horizontal: false,
                    touches_exterior: ext,
                });
            }
            // 2-tile horizontal wall doorway: wall at x-1 and x+2, open at x and x+1.
            if x + 2 < VILLAGE
                && is_w(x - 1, y)
                && is_free_nonwall(x + 1, y)
                && is_w(x + 2, y)
                && is_free_nonwall(x, y - 1)
                && is_free_nonwall(x, y + 1)
                && is_free_nonwall(x + 1, y - 1)
                && is_free_nonwall(x + 1, y + 1)
            {
                let ext = wall_depth[((y - 1) * VILLAGE + x) as usize] == 0
                    || wall_depth[((y + 1) * VILLAGE + x) as usize] == 0;
                open_channels.push(OpenChannel {
                    pos: (x, y),
                    width: 2,
                    horizontal: true,
                    touches_exterior: ext,
                });
            }
            // 2-tile vertical wall doorway: wall at y-1 and y+2, open at y and y+1.
            if y + 2 < VILLAGE
                && is_w(x, y - 1)
                && is_free_nonwall(x, y + 1)
                && is_w(x, y + 2)
                && is_free_nonwall(x - 1, y)
                && is_free_nonwall(x + 1, y)
                && is_free_nonwall(x - 1, y + 1)
                && is_free_nonwall(x + 1, y + 1)
            {
                let ext = wall_depth[(y * VILLAGE + (x - 1)) as usize] == 0
                    || wall_depth[(y * VILLAGE + (x + 1)) as usize] == 0;
                open_channels.push(OpenChannel {
                    pos: (x, y),
                    width: 2,
                    horizontal: false,
                    touches_exterior: ext,
                });
            }
        }
    }

    // Detect visible interior 2x2 unoccupied gaps (suspect Tesla / Giga / GB pockets)
    // using non-overlapping greedy tiling inside the base's deploy-blocked region.
    let mut gap_taken = vec![false; VILLAGE_CELLS];
    let mut suspect_2x2_gaps = Vec::new();
    for y in 2..VILLAGE - 3 {
        for x in 2..VILLAGE - 3 {
            let fits = (0..2).all(|dy| {
                (0..2).all(|dx| {
                    let tx = x + dx;
                    let ty = y + dy;
                    let vidx = (ty * VILLAGE + tx) as usize;
                    let widx = Topology::world_idx(tx, ty).unwrap();
                    !occupied_mask[vidx]
                        && !gap_taken[vidx]
                        && deploy_blocked[widx]
                        && !exterior_deployable[widx]
                })
            });
            if fits {
                for dy in 0..2 {
                    for dx in 0..2 {
                        gap_taken[((y + dy) * VILLAGE + (x + dx)) as usize] = true;
                    }
                }
                suspect_2x2_gaps.push((x, y));
            }
        }
    }

    // Shannon entropy of suspected 2x2 gaps across 8 angular sectors (0..=1).
    let gap_entropy = if suspect_2x2_gaps.is_empty() {
        0.0
    } else {
        let mut bins = [0usize; 8];
        for &(gx, gy) in &suspect_2x2_gaps {
            let angle = ((gy as f64 + 1.0 - 22.0).atan2(gx as f64 + 1.0 - 22.0))
                .rem_euclid(std::f64::consts::TAU);
            let sector = ((angle / std::f64::consts::TAU) * 8.0).floor() as usize % 8;
            bins[sector] += 1;
        }
        let n = suspect_2x2_gaps.len() as f64;
        let h: f64 = bins
            .iter()
            .filter(|&&c| c > 0)
            .map(|&c| {
                let p = c as f64 / n;
                -p * p.ln()
            })
            .sum();
        h / (8.0_f64).ln()
    };

    Topology {
        wall_mask,
        occupied_mask,
        deploy_blocked,
        exterior_deployable,
        perimeter_deploy_tiles,
        hole_tiles,
        wall_depth,
        tile_compartment,
        compartments,
        open_channels,
        suspect_2x2_gaps,
        gap_entropy,
        breach_nodes: Vec::new(),
    }
}

/// Populate compartment building lists, adjacency graph, dead-zone/island flags,
/// and Wall Breaker breach nodes.
pub(crate) fn finalize(mut topo: Topology, scene: &VisibleScene) -> Topology {
    let mut comp_by_id: BTreeMap<usize, usize> = BTreeMap::new();
    for (idx, c) in topo.compartments.iter().enumerate() {
        comp_by_id.insert(c.id, idx);
    }

    for b in &scene.buildings {
        if b.is_banner || b.compartment_id == 0 || b.compartment_id == usize::MAX {
            continue;
        }
        if let Some(&ci) = comp_by_id.get(&b.compartment_id) {
            let c = &mut topo.compartments[ci];
            c.building_indices.push(b.index);
            if b.is_key_defense {
                c.key_defense_count += 1;
            }
            c.total_value += b.value_weight;
            c.has_th |= b.is_th;
            c.has_cc |= b.is_cc;
        }
    }

    // Build compartment adjacency across shared 1-tile walls.
    let mut adj: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for &(wx, wy) in &scene.walls {
        let mut touching = BTreeSet::new();
        for (nx, ny) in [(wx - 1, wy), (wx + 1, wy), (wx, wy - 1), (wx, wy + 1)] {
            if (0..VILLAGE).contains(&nx) && (0..VILLAGE).contains(&ny) {
                let cid = topo.tile_compartment[(ny * VILLAGE + nx) as usize];
                if cid != usize::MAX {
                    touching.insert(cid);
                }
            }
        }
        for &a in &touching {
            if a == 0 {
                continue;
            }
            for &b in &touching {
                if b != a {
                    adj.entry(a).or_default().insert(b);
                }
            }
        }
    }

    for c in &mut topo.compartments {
        if let Some(nbrs) = adj.get(&c.id) {
            c.adjacent_compartments = nbrs.iter().copied().collect();
        }
        c.is_dead_zone = c.area >= 4 && c.building_indices.is_empty();
    }

    // Mark islands: non-empty compartments containing TH or >=1 key defense that
    // are either enclosed entirely by dead zones / non-exterior rooms (never
    // directly bordering exterior 0) or surrounded by a >=2-tile building-free buffer.
    let dead_ids: BTreeSet<usize> = topo
        .compartments
        .iter()
        .filter(|c| c.is_dead_zone)
        .map(|c| c.id)
        .collect();
    for c in &mut topo.compartments {
        if c.building_indices.is_empty() || (!c.has_th && c.key_defense_count == 0) {
            continue;
        }
        let borders_exterior = c.adjacent_compartments.contains(&0);
        let surrounded_by_dead_zone = !c.adjacent_compartments.is_empty()
            && c.adjacent_compartments
                .iter()
                .all(|id| dead_ids.contains(id));
        if surrounded_by_dead_zone {
            c.is_island = true;
        } else if !borders_exterior && !c.adjacent_compartments.is_empty() {
            // Check whether buildings inside this compartment sit >= 3 tiles from
            // every building outside this compartment (moat/island isolation).
            let cid = c.id;
            let min_gap = c
                .building_indices
                .iter()
                .flat_map(|&bi| {
                    let b = &scene.buildings[bi];
                    scene
                        .buildings
                        .iter()
                        .filter(move |o| !o.is_banner && o.compartment_id != cid)
                        .map(move |o| b.tile_gap(o))
                })
                .min()
                .unwrap_or(0);
            if min_gap >= 3 {
                c.is_island = true;
            }
        }
    }

    // Compute Wall Breaker breach nodes for outermost (depth 0) and second-layer (depth 1) walls.
    let mut raw_nodes: Vec<BreachNode> = Vec::new();
    for &(wx, wy) in &scene.walls {
        let min_adj_depth = [(wx - 1, wy), (wx + 1, wy), (wx, wy - 1), (wx, wy + 1)]
            .into_iter()
            .map(|(nx, ny)| topo.depth_at(nx, ny))
            .min()
            .unwrap_or(u8::MAX);
        if min_adj_depth > 1 {
            continue;
        }
        let orth_walls = [(wx - 1, wy), (wx + 1, wy), (wx, wy - 1), (wx, wy + 1)]
            .into_iter()
            .filter(|&(nx, ny)| topo.is_wall(nx, ny))
            .count();
        let is_junction = orth_walls >= 3;

        // Super Wall Breaker blast radius (~1.6–2.0 tiles) opens walls within Chebyshev 1,
        // unlocking all enclosed compartments adjacent to destroyed walls.
        let mut opened = BTreeSet::new();
        for dy in -1..=1 {
            for dx in -1..=1 {
                let bx = wx + dx;
                let by = wy + dy;
                if !topo.is_wall(bx, by) {
                    continue;
                }
                for (nx, ny) in [(bx - 1, by), (bx + 1, by), (bx, by - 1), (bx, by + 1)] {
                    if (0..VILLAGE).contains(&nx) && (0..VILLAGE).contains(&ny) {
                        let cid = topo.tile_compartment[(ny * VILLAGE + nx) as usize];
                        if cid != 0 && cid != usize::MAX {
                            opened.insert(cid);
                        }
                    }
                }
            }
        }
        if opened.is_empty() {
            continue;
        }
        let mut unlocked_key_defenses = Vec::new();
        let mut unlocked_value = 0.0;
        for &cid in &opened {
            if let Some(&ci) = comp_by_id.get(&cid) {
                let comp = &topo.compartments[ci];
                if comp.total_value > 0.0 {
                    unlocked_value += comp.total_value;
                } else if comp.is_dead_zone {
                    // Breaching into a dead-zone moat gives partial progress toward adjacent islands.
                    let adj_val = comp
                        .adjacent_compartments
                        .iter()
                        .filter_map(|aid| comp_by_id.get(aid))
                        .map(|&aci| topo.compartments[aci].total_value)
                        .fold(0.0_f64, f64::max);
                    unlocked_value += 0.25 * adj_val;
                }
                for &bi in &comp.building_indices {
                    if scene.buildings[bi].is_key_defense {
                        unlocked_key_defenses.push(bi);
                    }
                }
            }
        }
        if unlocked_value <= 0.0 {
            continue;
        }
        if min_adj_depth == 1 {
            unlocked_value *= 0.75;
        }
        if is_junction {
            unlocked_value *= 1.15;
        }
        raw_nodes.push(BreachNode {
            pos: (wx, wy),
            is_junction,
            compartments_opened: opened.into_iter().collect(),
            unlocked_key_defenses,
            unlocked_value,
        });
    }

    // Deduplicate nearby breach nodes within 3 tiles, keeping the highest-value node per locus.
    raw_nodes.sort_by(|a, b| {
        b.unlocked_value
            .total_cmp(&a.unlocked_value)
            .then(b.is_junction.cmp(&a.is_junction))
            .then(a.pos.cmp(&b.pos))
    });
    let mut breach_nodes: Vec<BreachNode> = Vec::new();
    for node in raw_nodes {
        let too_close = breach_nodes.iter().any(|kept: &BreachNode| {
            (kept.pos.0 - node.pos.0)
                .abs()
                .max((kept.pos.1 - node.pos.1).abs())
                <= 3
                && kept.compartments_opened == node.compartments_opened
        });
        if !too_close {
            breach_nodes.push(node);
            if breach_nodes.len() >= 16 {
                break;
            }
        }
    }
    topo.breach_nodes = breach_nodes;
    topo
}
