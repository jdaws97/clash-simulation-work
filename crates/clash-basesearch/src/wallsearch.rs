//! Wall moves for searching a layout's wall network with its buildings fixed.
//! Walls not in use are parked on the map's edge rows (as `design.rs` leaves
//! them); a move takes walls from the network to the parking or back:
//! - remove a straight segment between junctions (merges compartments or
//!   opens a side),
//! - add a straight run from a wall across open ground to another wall (splits
//!   a compartment or closes a gap),
//! - open a one-tile gap in a straight wall (a funnel),
//! - close a one-tile gap between two walls,
//! - relocate: remove a segment and lay its walls as a new run elsewhere.
//!
//! `clash basesearch design` plays each move against the current walls on the
//! same manifests and keeps it only on a paired gain.
use crate::layout::model::Layout;

use super::spatial::size;
use super::{Context, ProposalRng, Rejection};

const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Tiles taken by buildings and traps, and where each wall piece stands.
struct Map {
    occupied: [bool; 1936],
    walls: Vec<(i32, i32)>,
    wall_at: [bool; 1936],
}

fn index(x: i32, y: i32) -> Option<usize> {
    ((0..44).contains(&x) && (0..44).contains(&y)).then(|| (y * 44 + x) as usize)
}

impl Map {
    fn new(context: &Context, layout: &Layout) -> Result<Self, Rejection> {
        let mut occupied = [false; 1936];
        for b in &layout.buildings {
            let s = size(context, &b.key, false)?;
            for y in b.position.1..b.position.1 + s {
                for x in b.position.0..b.position.0 + s {
                    if let Some(i) = index(x, y) {
                        occupied[i] = true;
                    }
                }
            }
        }
        for t in &layout.traps {
            let s = size(context, &t.key, true)?;
            for y in t.position.1..t.position.1 + s {
                for x in t.position.0..t.position.0 + s {
                    if let Some(i) = index(x, y) {
                        occupied[i] = true;
                    }
                }
            }
        }
        let walls: Vec<(i32, i32)> = layout.walls.iter().map(|w| w.position).collect();
        let mut wall_at = [false; 1936];
        for &(x, y) in &walls {
            if let Some(i) = index(x, y) {
                wall_at[i] = true;
            }
        }
        Ok(Self {
            occupied,
            walls,
            wall_at,
        })
    }

    fn wall(&self, x: i32, y: i32) -> bool {
        index(x, y).is_some_and(|i| self.wall_at[i])
    }

    fn free(&self, x: i32, y: i32) -> bool {
        index(x, y).is_some_and(|i| !self.wall_at[i] && !self.occupied[i])
    }

    fn neighbours(&self, x: i32, y: i32) -> usize {
        SIDES
            .iter()
            .filter(|&&(dx, dy)| self.wall(x + dx, y + dy))
            .count()
    }

    /// A wall on the edge rows with no wall beside it: spare, not in use.
    fn parked(&self, (x, y): (i32, i32)) -> bool {
        let edge = x <= 0 || y <= 0 || x >= 43 || y >= 43;
        edge && self.neighbours(x, y) == 0
    }

    fn spare(&self) -> Vec<usize> {
        (0..self.walls.len())
            .filter(|&k| self.parked(self.walls[k]))
            .collect()
    }

    /// A free edge-row tile with no wall or building beside it.
    fn parking(&self, taken: &[(i32, i32)], rng: &mut ProposalRng) -> Option<(i32, i32)> {
        let mut spots: Vec<(i32, i32)> = Vec::new();
        for k in 0..44 {
            for t in [(k, 0), (k, 43), (0, k), (43, k)] {
                let clear = (-1..=1).all(|dy| {
                    (-1..=1).all(|dx| {
                        let (x, y) = (t.0 + dx, t.1 + dy);
                        index(x, y).is_none_or(|i| !self.wall_at[i] && !self.occupied[i])
                            && !taken.contains(&(x, y))
                    })
                });
                if clear && !spots.contains(&t) {
                    spots.push(t);
                }
            }
        }
        (!spots.is_empty()).then(|| spots[rng.index(spots.len())])
    }

    fn set(&mut self, k: usize, to: (i32, i32)) {
        let from = self.walls[k];
        if let Some(i) = index(from.0, from.1) {
            self.wall_at[i] = false;
        }
        if let Some(i) = index(to.0, to.1) {
            self.wall_at[i] = true;
        }
        self.walls[k] = to;
    }
}

/// Straight segments of the network: runs of in-use walls along x or y, cut
/// at junctions (walls with a neighbour across the run), junctions excluded.
fn segments(map: &Map) -> Vec<Vec<(i32, i32)>> {
    let mut out = Vec::new();
    for (ax, ay) in [(1, 0), (0, 1)] {
        let mut seen = [false; 1936];
        for &start in &map.walls {
            let (x, y) = start;
            let Some(i) = index(x, y) else { continue };
            if seen[i] || map.parked(start) {
                continue;
            }
            let across = |x: i32, y: i32| map.wall(x + ay, y + ax) || map.wall(x - ay, y - ax);
            if across(x, y) || !(map.wall(x + ax, y + ay) || map.wall(x - ax, y - ay)) {
                continue;
            }
            // Walk back to the run's first non-junction tile, then forward.
            let (mut sx, mut sy) = (x, y);
            while map.wall(sx - ax, sy - ay) && !across(sx - ax, sy - ay) {
                sx -= ax;
                sy -= ay;
            }
            let mut run = Vec::new();
            let (mut cx, mut cy) = (sx, sy);
            while map.wall(cx, cy) && !across(cx, cy) {
                if let Some(j) = index(cx, cy) {
                    seen[j] = true;
                }
                run.push((cx, cy));
                cx += ax;
                cy += ay;
            }
            if !run.is_empty() {
                out.push(run);
            }
        }
    }
    out
}

/// Removes a straight segment of 1-8 walls to the parking.
fn remove_segment(map: &mut Map, rng: &mut ProposalRng) -> Option<String> {
    let runs: Vec<Vec<(i32, i32)>> = segments(map)
        .into_iter()
        .filter(|r| (1..=8).contains(&r.len()))
        .collect();
    if runs.is_empty() {
        return None;
    }
    let run = &runs[rng.index(runs.len())];
    let mut parked = Vec::new();
    for &tile in run {
        let k = (0..map.walls.len())
            .find(|&k| map.walls[k] == tile)
            .expect("segment tiles are walls");
        let spot = map.parking(&parked, rng)?;
        map.set(k, spot);
        parked.push(spot);
    }
    Some(format!(
        "remove {} walls from ({}, {})",
        run.len(),
        run[0].0,
        run[0].1
    ))
}

/// Lays parked walls as a run from a wall across free ground until it meets
/// another wall.
fn add_run(map: &mut Map, rng: &mut ProposalRng) -> Option<String> {
    let spare = map.spare();
    let in_use: Vec<usize> = (0..map.walls.len())
        .filter(|&k| !map.parked(map.walls[k]))
        .collect();
    if in_use.is_empty() {
        return None;
    }
    let k = in_use[rng.index(in_use.len())];
    let (wx, wy) = map.walls[k];
    let (dx, dy) = SIDES[rng.index(4)];
    let mut run = Vec::new();
    let (mut x, mut y) = (wx + dx, wy + dy);
    let mut closed = false;
    while run.len() < 10 && (1..43).contains(&x) && (1..43).contains(&y) {
        if map.wall(x, y) {
            closed = !run.is_empty();
            break;
        }
        if !map.free(x, y) {
            break;
        }
        run.push((x, y));
        x += dx;
        y += dy;
    }
    if !closed || run.len() > spare.len() {
        return None;
    }
    for (&tile, &k) in run.iter().zip(&spare) {
        map.set(k, tile);
    }
    Some(format!("add {} walls from ({wx}, {wy})", run.len()))
}

/// Opens a one-tile gap inside a straight wall.
fn open_gap(map: &mut Map, rng: &mut ProposalRng) -> Option<String> {
    let inner: Vec<usize> = (0..map.walls.len())
        .filter(|&k| {
            let (x, y) = map.walls[k];
            !map.parked((x, y))
                && map.neighbours(x, y) == 2
                && ((map.wall(x + 1, y) && map.wall(x - 1, y))
                    || (map.wall(x, y + 1) && map.wall(x, y - 1)))
        })
        .collect();
    if inner.is_empty() {
        return None;
    }
    let k = inner[rng.index(inner.len())];
    let (x, y) = map.walls[k];
    let spot = map.parking(&[], rng)?;
    map.set(k, spot);
    Some(format!("open gap at ({x}, {y})"))
}

/// Closes a one-tile gap between two walls with a parked wall.
fn close_gap(map: &mut Map, rng: &mut ProposalRng) -> Option<String> {
    let spare = map.spare();
    if spare.is_empty() {
        return None;
    }
    let in_use = |x: i32, y: i32| map.wall(x, y) && !map.parked((x, y));
    let mut gaps = Vec::new();
    for y in 1..43 {
        for x in 1..43 {
            if map.free(x, y)
                && ((in_use(x + 1, y) && in_use(x - 1, y))
                    || (in_use(x, y + 1) && in_use(x, y - 1)))
            {
                gaps.push((x, y));
            }
        }
    }
    if gaps.is_empty() {
        return None;
    }
    let tile = gaps[rng.index(gaps.len())];
    map.set(spare[0], tile);
    Some(format!("close gap at ({}, {})", tile.0, tile.1))
}

/// One random wall move, or None when the drawn move does not apply. A
/// relocation removes a segment and lays its walls as a new run elsewhere,
/// so the network changes even when no walls are spare.
pub fn propose(
    context: &Context,
    layout: &Layout,
    rng: &mut ProposalRng,
) -> Result<Option<(String, Layout)>, Rejection> {
    let mut map = Map::new(context, layout)?;
    let name = match rng.index(5) {
        0 => remove_segment(&mut map, rng),
        1 => add_run(&mut map, rng),
        2 => open_gap(&mut map, rng),
        3 => close_gap(&mut map, rng),
        _ => remove_segment(&mut map, rng)
            .and_then(|removed| add_run(&mut map, rng).map(|added| format!("{removed}, {added}"))),
    };
    let Some(name) = name else {
        return Ok(None);
    };
    let mut draft = layout.clone();
    for (wall, &position) in draft.walls.iter_mut().zip(&map.walls) {
        wall.position = position;
    }
    Ok(Some((name, draft)))
}

/// Share of wall tiles two layouts have in common (of the smaller set).
pub fn wall_overlap(a: &Layout, b: &Layout) -> f64 {
    let set: std::collections::BTreeSet<(i32, i32)> = a.walls.iter().map(|w| w.position).collect();
    let common = b.walls.iter().filter(|w| set.contains(&w.position)).count();
    common as f64 / a.walls.len().min(b.walls.len()).max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(walls: &[(i32, i32)]) -> Map {
        let mut wall_at = [false; 1936];
        for &(x, y) in walls {
            wall_at[(y * 44 + x) as usize] = true;
        }
        Map {
            occupied: [false; 1936],
            walls: walls.to_vec(),
            wall_at,
        }
    }

    #[test]
    fn segments_split_at_junctions_and_skip_parked_walls() {
        // A T: a run along x from (5, 5) to (11, 5) with a stem down from
        // (8, 5), plus one parked wall on the edge row.
        let mut walls: Vec<(i32, i32)> = (5..=11).map(|x| (x, 5)).collect();
        walls.extend((6..=8).map(|y| (8, y)));
        walls.push((20, 43));
        let m = map(&walls);
        assert!(m.parked((20, 43)));
        assert!(!m.parked((5, 5)));
        let mut runs: Vec<Vec<(i32, i32)>> = segments(&m);
        runs.sort();
        // (8, 5) is a junction: the x run splits into 5-7 and 9-11, and the
        // stem (8, 6)-(8, 8) is its own segment.
        assert_eq!(
            runs,
            vec![
                vec![(5, 5), (6, 5), (7, 5)],
                vec![(8, 6), (8, 7), (8, 8)],
                vec![(9, 5), (10, 5), (11, 5)],
            ]
        );
    }

    #[test]
    fn parking_keeps_clear_of_walls_and_buildings() {
        let mut m = map(&[(10, 0), (11, 0)]);
        m.occupied[30] = true;
        let mut rng = ProposalRng::new(1);
        for _ in 0..200 {
            let (x, y) = m.parking(&[], &mut rng).unwrap();
            assert!(x == 0 || y == 0 || x == 43 || y == 43);
            assert!(!((9..=12).contains(&x) && y <= 1));
            assert!(!((29..=31).contains(&x) && y <= 1));
        }
    }
}
