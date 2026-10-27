//! How far a layout is from known bases, up to the board's 8 symmetries, so a
//! mirrored or lightly edited public base does not count as new. Traps are
//! left out: attackers cannot see them.
use crate::layout::model::Layout;

use super::spatial::size;
use super::{Context, Rejection};

type Point = (f64, f64);

/// Building centres by key, and wall tile centres.
pub struct Shape {
    buildings: Vec<(String, Vec<Point>)>,
    walls: Vec<Point>,
}

impl Shape {
    pub fn of(context: &Context, layout: &Layout) -> Result<Self, Rejection> {
        let mut buildings: Vec<(String, Vec<Point>)> = Vec::new();
        for b in &layout.buildings {
            let half = size(context, &b.key, false)? as f64 / 2.0;
            let centre = (b.position.0 as f64 + half, b.position.1 as f64 + half);
            match buildings.iter_mut().find(|(key, _)| *key == b.key) {
                Some((_, points)) => points.push(centre),
                None => buildings.push((b.key.clone(), vec![centre])),
            }
        }
        let walls = layout
            .walls
            .iter()
            .map(|w| (w.position.0 as f64 + 0.5, w.position.1 as f64 + 0.5))
            .collect();
        Ok(Self { buildings, walls })
    }
}

fn transform(p: Point, t: usize) -> Point {
    let (mut x, mut y) = if t & 4 != 0 { (p.1, p.0) } else { p };
    if t & 1 != 0 {
        x = 44.0 - x;
    }
    if t & 2 != 0 {
        y = 44.0 - y;
    }
    (x, y)
}

/// Mean building displacement in tiles (greedy nearest matching per key) and
/// the fraction of `a`'s walls with no wall of `b` on the same tile.
fn under(a: &Shape, b: &Shape, t: usize) -> (f64, f64) {
    let (mut total, mut matched) = (0.0, 0usize);
    for (key, points) in &a.buildings {
        let Some((_, others)) = b.buildings.iter().find(|(k, _)| k == key) else {
            continue;
        };
        let others: Vec<Point> = others.iter().map(|&p| transform(p, t)).collect();
        let mut pairs = Vec::new();
        for (i, p) in points.iter().enumerate() {
            for (j, q) in others.iter().enumerate() {
                pairs.push(((p.0 - q.0).hypot(p.1 - q.1), i, j));
            }
        }
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
        let (mut used_a, mut used_b) = (vec![false; points.len()], vec![false; others.len()]);
        for (d, i, j) in pairs {
            if !used_a[i] && !used_b[j] {
                used_a[i] = true;
                used_b[j] = true;
                total += d;
                matched += 1;
            }
        }
    }
    let theirs: std::collections::BTreeSet<(i64, i64)> = b
        .walls
        .iter()
        .map(|&p| {
            let q = transform(p, t);
            (q.0.floor() as i64, q.1.floor() as i64)
        })
        .collect();
    let missing = a
        .walls
        .iter()
        .filter(|p| !theirs.contains(&(p.0.floor() as i64, p.1.floor() as i64)))
        .count();
    (
        total / matched.max(1) as f64,
        missing as f64 / a.walls.len().max(1) as f64,
    )
}

/// Closest symmetry of `b` to `a`: (building displacement, wall mismatch).
pub fn distance(a: &Shape, b: &Shape) -> (f64, f64) {
    (0..8)
        .map(|t| under(a, b, t))
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .unwrap()
}
