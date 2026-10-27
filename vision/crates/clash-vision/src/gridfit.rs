//! The village grid behind detected objects.
//!
//! Buildings and walls sit on whole tiles, so every footprint corner
//! unprojects to integer tile coordinates. The fit searches the scale near a
//! guess and the sub-tile offset for the most coherent corner phases. Village
//! tiles project with a 4:3 a:b ratio (a = 0.8, b = 0.6 tile edge). The result
//! fixes the grid up to a whole-tile shift.

use std::f64::consts::TAU;

use crate::geometry::Grid;

/// A detected footprint centre in screen pixels, its size in tiles and weight.
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub weight: f64,
}

pub struct Lattice {
    pub grid: Grid,
    pub tile_px: f64,
    /// Product of the two axes' mean resultant lengths (1 = every corner on
    /// an integer).
    pub coherence: f64,
}

/// Footprint corner of an anchor in tile coordinates under `grid`.
pub fn corner(grid: &Grid, x: f64, y: f64, size: f64) -> (f64, f64) {
    let (u, v) = grid.unproject(x, y);
    (u - size / 2.0, v - size / 2.0)
}

/// Scale searched over `tile_px * (1 ± range)` in 0.25% steps.
pub fn fit(anchors: &[Anchor], tile_px: f64, range: f64) -> Option<Lattice> {
    if anchors.len() < 4 {
        return None;
    }
    let mut best: Option<Lattice> = None;
    let mut t = tile_px * (1.0 - range);
    while t <= tile_px * (1.0 + range) {
        let origin = Grid {
            cx: 0.0,
            top: 0.0,
            a: 0.8 * t,
            b: 0.6 * t,
        };
        let (mut sx, mut cx, mut sy, mut cy, mut w) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for anchor in anchors {
            let (x, y) = corner(&origin, anchor.x, anchor.y, anchor.size);
            sx += anchor.weight * (TAU * x).sin();
            cx += anchor.weight * (TAU * x).cos();
            sy += anchor.weight * (TAU * y).sin();
            cy += anchor.weight * (TAU * y).cos();
            w += anchor.weight;
        }
        let coherence = ((sx * sx + cx * cx).sqrt() / w) * ((sy * sy + cy * cy).sqrt() / w);
        if best.as_ref().is_none_or(|b| coherence > b.coherence) {
            // Move the mean phase (fx, fy) in tiles to 0 so corners land on
            // integers.
            let (fx, fy) = (sx.atan2(cx) / TAU, sy.atan2(cy) / TAU);
            let (ox, oy) = origin.project(fx, fy);
            best = Some(Lattice {
                grid: Grid {
                    cx: ox,
                    top: oy,
                    ..origin
                },
                tile_px: t,
                coherence,
            });
        }
        t += tile_px * 0.0025;
    }
    best
}

/// An anchor's corner on the lattice: (rounded tile, off-grid error in tiles).
pub fn snap(lattice: &Lattice, x: f64, y: f64, size: f64) -> ((i64, i64), f64) {
    let (u, v) = corner(&lattice.grid, x, y, size);
    let (ru, rv) = (u.round(), v.round());
    ((ru as i64, rv as i64), (u - ru).abs().max((v - rv).abs()))
}

/// How far `fitted` is from `truth` up to a whole-tile shift: the sub-tile
/// offset (tiles) of the village centre and the scale ratio.
pub fn compare(fitted: &Grid, truth: &Grid) -> (f64, f64) {
    let (sx, sy) = truth.project(22.0, 22.0);
    let (u, v) = fitted.unproject(sx, sy);
    let offset = (u - u.round()).abs().max((v - v.round()).abs());
    let scale =
        (fitted.a.powi(2) + fitted.b.powi(2)).sqrt() / (truth.a.powi(2) + truth.b.powi(2)).sqrt();
    (offset, scale)
}
