//! Deploy points from the tap indicator.
//!
//! When a troop, spell or hero is released the game draws a pale translucent
//! disc at the tap point for about 0.3 s; flying units are drawn above it, so
//! the disc is the ground origin. A translucent white overlay raises every
//! colour channel, so the disc shows as a patch of raised whiteness (the
//! minimum channel) against its surroundings. Integral images make the box
//! approximation of disc and ring O(1) per position.

use image::{GrayImage, RgbImage};

struct Integral {
    width: usize,
    sums: Vec<f64>,
}

impl Integral {
    fn new(values: &[f64], width: usize, height: usize) -> Self {
        let mut sums = vec![0.0; (width + 1) * (height + 1)];
        for y in 0..height {
            let mut row = 0.0;
            for x in 0..width {
                row += values[y * width + x];
                sums[(y + 1) * (width + 1) + x + 1] = sums[y * (width + 1) + x + 1] + row;
            }
        }
        Self { width, sums }
    }

    /// Sum over [x0, x1) x [y0, y1).
    fn sum(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> f64 {
        let w = self.width + 1;
        self.sums[y1 * w + x1] - self.sums[y0 * w + x1] - self.sums[y1 * w + x0]
            + self.sums[y0 * w + x0]
    }
}

/// Per-pixel whiteness: the smallest colour channel, 0-255.
fn whiteness(frame: &RgbImage) -> Vec<f64> {
    frame
        .pixels()
        .map(|p| p.0.iter().copied().min().unwrap_or(0) as f64)
        .collect()
}

/// Disc contrast at one pixel (see `contrast`), if the ring fits in the frame.
fn contrast_at(
    integral: &Integral,
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    r: f64,
) -> Option<f64> {
    let (inner, gap, outer) = ((0.7 * r) as i64, (1.1 * r) as i64, (1.5 * r) as i64);
    if x < outer || y < outer || x + outer >= width as i64 || y + outer >= height as i64 {
        return None;
    }
    let box_sum = |h: i64| {
        integral.sum(
            (x - h) as usize,
            (y - h) as usize,
            (x + h + 1) as usize,
            (y + h + 1) as usize,
        )
    };
    let area = |h: i64| ((2 * h + 1) * (2 * h + 1)) as f64;
    let ring = (box_sum(outer) - box_sum(gap)) / (area(outer) - area(gap));
    Some(box_sum(inner) / area(inner) - ring)
}

/// Disc contrast at every `step`-th pixel for radius `r`: mean whiteness of
/// the inner square (side 1.4 r) minus that of the surrounding ring (square of
/// side 3 r without the side-2.2 r square). Row-major over the step grid.
fn contrast(integral: &Integral, width: usize, height: usize, r: f64, step: usize) -> Vec<f64> {
    let inner = (0.7 * r) as usize;
    let gap = (1.1 * r) as usize;
    let outer = (1.5 * r) as usize;
    let (gw, gh) = (width.div_ceil(step), height.div_ceil(step));
    let mut out = vec![0.0; gw * gh];
    for gy in 0..gh {
        let y = gy * step;
        if y < outer || y + outer >= height {
            continue;
        }
        for gx in 0..gw {
            let x = gx * step;
            if x < outer || x + outer >= width {
                continue;
            }
            let box_sum = |h: usize| integral.sum(x - h, y - h, x + h + 1, y + h + 1);
            let area = |h: usize| ((2 * h + 1) * (2 * h + 1)) as f64;
            let inside = box_sum(inner) / area(inner);
            let ring = (box_sum(outer) - box_sum(gap)) / (area(outer) - area(gap));
            out[gy * gw + gx] = inside - ring;
        }
    }
    out
}

/// Mark deploy points (tile coordinates) on a frame through its grid: a ring
/// of radius 6 px in `color` with a dark outline.
pub fn mark(
    canvas: &mut RgbImage,
    grid: &crate::geometry::Grid,
    tile: (f64, f64),
    color: image::Rgb<u8>,
) {
    let (cx, cy) = grid.project(tile.0, tile.1);
    for (radius, paint) in [(7.0, image::Rgb([0, 0, 0])), (6.0, color), (5.0, color)] {
        for k in 0..64 {
            let a = k as f64 / 64.0 * std::f64::consts::TAU;
            let (x, y) = (cx + radius * a.cos(), cy + radius * a.sin());
            if x >= 0.0 && y >= 0.0 && x < canvas.width() as f64 && y < canvas.height() as f64 {
                canvas.put_pixel(x as u32, y as u32, paint);
            }
        }
    }
}

/// (key, x, y) of every building and wall in a layout JSON.
pub fn layout_tiles(layout: &serde_json::Value) -> std::collections::HashSet<(String, i64, i64)> {
    let mut set = std::collections::HashSet::new();
    for b in layout["buildings"].as_array().into_iter().flatten() {
        if let (Some(k), Some(x), Some(y)) = (b["key"].as_str(), b["x"].as_i64(), b["y"].as_i64()) {
            set.insert((k.to_owned(), x, y));
        }
    }
    for w in layout["walls"].as_array().into_iter().flatten() {
        if let (Some(x), Some(y)) = (w[0].as_i64(), w[1].as_i64()) {
            set.insert(("wall".to_owned(), x, y));
        }
    }
    set
}

/// The whole-tile shift taking a frame's layout onto the base layout, and
/// how many buildings then match, and the most any other shift matches
/// (a clear margin means the shift is unambiguous). Buildings decide (walls repeat every few
/// tiles, so a shift by one wall period still matches many walls); walls only
/// break ties.
pub fn align(
    frame: &std::collections::HashSet<(String, i64, i64)>,
    base: &std::collections::HashSet<(String, i64, i64)>,
) -> (i64, i64, usize, usize) {
    let mut best = (0, 0, 0, 0);
    let mut second = 0;
    for dx in -30..=30 {
        for dy in -30..=30 {
            let (mut buildings, mut walls) = (0, 0);
            for (k, x, y) in frame {
                if base.contains(&(k.clone(), x + dx, y + dy)) {
                    if k == "wall" {
                        walls += 1;
                    } else {
                        buildings += 1;
                    }
                }
            }
            if (buildings, walls) > (best.2, best.3) {
                second = second.max(best.2);
                best = (dx, dy, buildings, walls);
            } else {
                second = second.max(buildings);
            }
        }
    }
    (best.0, best.1, best.2, second)
}

/// The best new disc: strongest contrast in any `after` frame that the
/// `before` frame (just before the tap) does not already show nearby.
/// Discs within two radii of an `exclude` point (taps already assigned in a
/// burst) are skipped. Returns (x, y, radius, score) in frame pixels.
pub fn locate(
    before: &RgbImage,
    after: &[RgbImage],
    radii: &[f64],
    mask: Option<&GrayImage>,
    exclude: &[(f64, f64)],
    gone: Option<&RgbImage>,
) -> Option<(f64, f64, f64, f64)> {
    locate_all(before, after, radii, mask, exclude, gone)
        .into_iter()
        .next()
}

/// Every candidate disc that passes the checks, strongest first (see `locate`).
pub fn locate_all(
    before: &RgbImage,
    after: &[RgbImage],
    radii: &[f64],
    mask: Option<&GrayImage>,
    exclude: &[(f64, f64)],
    gone: Option<&RgbImage>,
) -> Vec<(f64, f64, f64, f64)> {
    let (width, height) = (before.width() as usize, before.height() as usize);
    let step = 2;
    let (gw, gh) = (width.div_ceil(step), height.div_ceil(step));
    let base = Integral::new(&whiteness(before), width, height);
    let whites: Vec<Vec<f64>> = after.iter().map(whiteness).collect();
    // Strongest fresh candidates (x, y, r, score, frame), one per 2 radii.
    let mut top: Vec<(f64, f64, f64, f64, usize)> = Vec::new();
    for &r in radii {
        let old = contrast(&base, width, height, r, step);
        // Anything the frame before showed within half a radius is not new.
        let reach = ((r * 0.5) as usize / step).max(1);
        for (fi, white) in whites.iter().enumerate() {
            let now = contrast(&Integral::new(white, width, height), width, height, r, step);
            for gy in 0..gh {
                for gx in 0..gw {
                    let score = now[gy * gw + gx];
                    let floor = if top.len() >= 24 { top[23].3 } else { 8.0 };
                    if score <= floor {
                        continue;
                    }
                    let (x, y) = ((gx * step) as f64, (gy * step) as f64);
                    if crate::hud::excluded(mask, x, y) {
                        continue;
                    }
                    if exclude
                        .iter()
                        .any(|e| ((e.0 - x).powi(2) + (e.1 - y).powi(2)).sqrt() < 2.0 * r)
                    {
                        continue;
                    }
                    let mut prior = f64::MIN;
                    for oy in gy.saturating_sub(reach)..(gy + reach + 1).min(gh) {
                        for ox in gx.saturating_sub(reach)..(gx + reach + 1).min(gw) {
                            prior = prior.max(old[oy * gw + ox]);
                        }
                    }
                    let fresh = score - prior.max(0.0);
                    if fresh <= floor {
                        continue;
                    }
                    let near = |c: &(f64, f64, f64, f64, usize)| {
                        ((c.0 - x).powi(2) + (c.1 - y).powi(2)).sqrt() < 2.0 * r.max(c.2)
                    };
                    if top.iter().any(|c| near(c) && c.3 >= fresh) {
                        continue;
                    }
                    top.retain(|c| !near(c));
                    top.push((x, y, r, fresh, fi));
                    top.sort_by(|a, b| b.3.total_cmp(&a.3));
                    top.truncate(24);
                }
            }
        }
    }
    // A tap disc is round and evenly pale: in most directions a point inside
    // it is whiter than one just outside. Text and effects fail this.
    // It also lasts only about 0.3 s: a candidate still as strong in the
    // `gone` frame (anywhere within half a radius) is text, HUD or terrain.
    let late = gone.map(|g| Integral::new(&whiteness(g), width, height));
    let vanished = |c: &(f64, f64, f64, f64, usize)| {
        let Some(late) = &late else { return true };
        let reach = (c.2 * 0.5) as i64;
        let mut strongest = f64::MIN;
        for dy in (-reach..=reach).step_by(2) {
            for dx in (-reach..=reach).step_by(2) {
                let (x, y) = (c.0 as i64 + dx, c.1 as i64 + dy);
                if let Some(v) = contrast_at(late, width, height, x, y, c.2) {
                    strongest = strongest.max(v);
                }
            }
        }
        strongest < 0.5 * c.3
    };
    top.into_iter()
        .filter(|c| {
            round_disc(&whites[c.4], width, height, c.0, c.1, c.2)
                && pale(&after[c.4], c.0, c.1, c.2)
                && vanished(c)
        })
        .map(|c| (c.0, c.1, c.2, c.3))
        .collect()
}

/// The disc is a translucent grey-white: inside it the colour channels stay
/// close together (big countdown digits and spell glows are saturated).
fn pale(frame: &RgbImage, x: f64, y: f64, r: f64) -> bool {
    let mut spread = 0.0;
    let mut n = 0.0;
    for k in 0..8 {
        let a = k as f64 / 8.0 * std::f64::consts::TAU;
        let (px, py) = (x + 0.4 * r * a.cos(), y + 0.4 * r * a.sin());
        if px >= 0.0 && py >= 0.0 && px < frame.width() as f64 && py < frame.height() as f64 {
            let p = frame.get_pixel(px as u32, py as u32).0;
            let (lo, hi) = (
                p.iter().min().copied().unwrap_or(0),
                p.iter().max().copied().unwrap_or(0),
            );
            spread += (hi - lo) as f64;
            n += 1.0;
        }
    }
    n > 0.0 && spread / n < 60.0
}

fn round_disc(white: &[f64], width: usize, height: usize, x: f64, y: f64, r: f64) -> bool {
    let at = |px: f64, py: f64| -> Option<f64> {
        let (ix, iy) = (px.round() as i64, py.round() as i64);
        (ix >= 1 && iy >= 1 && (ix as usize) + 1 < width && (iy as usize) + 1 < height).then(|| {
            let mut s = 0.0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    s += white[(iy + dy) as usize * width + (ix + dx) as usize];
                }
            }
            s / 9.0
        })
    };
    let mut pass = 0;
    for k in 0..16 {
        let a = k as f64 / 16.0 * std::f64::consts::TAU;
        let (c, s) = (a.cos(), a.sin());
        if let (Some(inside), Some(outside)) = (
            at(x + 0.55 * r * c, y + 0.55 * r * s),
            at(x + 1.45 * r * c, y + 1.45 * r * s),
        ) {
            if inside - outside > 12.0 {
                pass += 1;
            }
        }
    }
    pass >= 12
}

/// A square crop of side 2 `half` centred on (x, y) with a small cross there.
pub fn crop_marked(frame: &RgbImage, x: f64, y: f64, half: u32) -> RgbImage {
    let mut out = RgbImage::new(2 * half, 2 * half);
    let (ox, oy) = (x as i64 - half as i64, y as i64 - half as i64);
    for py in 0..2 * half {
        for px in 0..2 * half {
            let (sx, sy) = (ox + px as i64, oy + py as i64);
            if sx >= 0 && sy >= 0 && (sx as u32) < frame.width() && (sy as u32) < frame.height() {
                out.put_pixel(px, py, *frame.get_pixel(sx as u32, sy as u32));
            }
        }
    }
    for d in 3..8 {
        for (px, py) in [
            (half + d, half),
            (half - d, half),
            (half, half + d),
            (half, half - d),
        ] {
            out.put_pixel(px, py, image::Rgb([255, 0, 255]));
        }
    }
    out
}

/// Equal-size tiles laid out `columns` wide.
pub fn sheet(tiles: &[RgbImage], columns: u32) -> RgbImage {
    let (w, h) = tiles.first().map_or((1, 1), |t| (t.width(), t.height()));
    let rows = (tiles.len() as u32).div_ceil(columns).max(1);
    let mut out = RgbImage::new(w * columns, h * rows);
    for (i, t) in tiles.iter().enumerate() {
        let (c, r) = (i as u32 % columns, i as u32 / columns);
        image::imageops::replace(&mut out, t, (c * w) as i64, (r * h) as i64);
    }
    out
}
