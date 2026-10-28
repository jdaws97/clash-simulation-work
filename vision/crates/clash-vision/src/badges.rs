//! Unit level badges on the battlefield: a black rounded box with the unit's
//! level in white digits, left of its health bar. Attacking units' bars are
//! green (yellow and red when low); the game draws both at a fixed screen size
//! (at 1280x576: bar about 59x6 px, badge about 22x14 px ending 3 px left of
//! the bar). A badge matched against an example badge of a hero whose level no other
//! hero of the army shares lets `hero-track` follow that hero across an attack.

use image::RgbImage;

/// Glyph size digits are normalised to before matching.
const GW: usize = 6;
const GH: usize = 10;

/// A health bar with the badge to its left.
#[derive(Clone, Debug)]
pub struct Badge {
    /// Left end and centre row of the bar (pixels).
    pub bar_x: u32,
    pub bar_y: u32,
    /// Width of the filled part, and of the whole bar slot.
    pub filled: u32,
    pub slot: u32,
    /// Bar colour class: 'g' green, 'y' yellow, 'r' red.
    pub colour: char,
    /// The badge's white digit glyphs, left to right, normalised.
    pub glyphs: Vec<Vec<u8>>,
    /// Darkest-channel values of the badge box with a PAD-pixel margin
    /// (PATCH_W x PATCH_H), for matching against an example badge.
    pub patch: Vec<f32>,
}

impl Badge {
    pub fn fill(&self) -> f64 {
        self.filled as f64 / self.slot.max(1) as f64
    }
}

fn colour(p: &image::Rgb<u8>) -> Option<char> {
    let [r, g, b] = p.0.map(i32::from);
    if g > 130 && g > r + 25 && g > b + 50 {
        Some('g')
    } else if r > 180 && g > 140 && b < 90 && (r - g).abs() < 70 {
        Some('y')
    } else if r > 170 && g < 90 && b < 90 {
        Some('r')
    } else {
        None
    }
}

fn dark(p: &image::Rgb<u8>) -> bool {
    p.0.iter().all(|&c| c < 95)
}

fn white(p: &image::Rgb<u8>) -> bool {
    // Digit strokes are anti-aliased: their inner pixels are light grey.
    p.0.iter().all(|&c| c > 140)
}

/// Every attacking-unit bar with a readable badge in the frame, ignoring the
/// army bar below `bottom`.
pub fn find(image: &RgbImage, bottom: u32) -> Vec<Badge> {
    let (w, h) = image.dimensions();
    let h = h.min(bottom);
    // Horizontal coloured runs of at least 6 px, keyed by row.
    let mut runs: Vec<(u32, u32, u32, char)> = Vec::new(); // (y, x0, x1, colour)
    for y in 0..h {
        let mut x = 0;
        while x < w {
            let Some(c) = colour(image.get_pixel(x, y)) else {
                x += 1;
                continue;
            };
            let start = x;
            while x < w && colour(image.get_pixel(x, y)) == Some(c) {
                x += 1;
            }
            if x - start >= 6 && x - start <= 90 {
                runs.push((y, start, x, c));
            }
        }
    }
    // A bar: 3-8 consecutive rows of runs sharing a left end (within 1 px),
    // with a dark pixel just left of it.
    let mut used = vec![false; runs.len()];
    let mut out = Vec::new();
    for i in 0..runs.len() {
        if used[i] {
            continue;
        }
        let (y0, x0, x1, c) = runs[i];
        let mut rows = vec![i];
        let mut y = y0;
        loop {
            let next = runs
                .iter()
                .enumerate()
                .position(|(j, r)| !used[j] && r.0 == y + 1 && r.3 == c && r.1.abs_diff(x0) <= 1);
            match next {
                Some(j) => {
                    rows.push(j);
                    y += 1;
                }
                None => break,
            }
        }
        if !(3..=8).contains(&rows.len()) {
            continue;
        }
        for &j in &rows {
            used[j] = true;
        }
        let centre = (y0 + y) / 2;
        if x0 < 30 {
            continue;
        }
        let filled = rows
            .iter()
            .map(|&j| runs[j].2 - runs[j].1)
            .max()
            .unwrap_or(x1 - x0);
        // The empty part of the slot is dark; it ends at the bar's border.
        let mut end = x0 + filled;
        while end < w && end < x0 + 80 && dark(image.get_pixel(end, centre)) {
            end += 1;
        }
        let slot = (end - x0).max(filled);
        if let Some(glyphs) = badge_glyphs(image, x0, centre) {
            out.push(Badge {
                bar_x: x0,
                bar_y: centre,
                filled,
                slot,
                colour: c,
                glyphs,
                patch: patch(image, x0, centre),
            });
        }
    }
    out
}

/// The white digit glyphs of the badge ending just left of a bar at (x, y):
/// white pixels in the box, split into columns by empty columns.
fn badge_glyphs(image: &RgbImage, bar_x: u32, bar_y: u32) -> Option<Vec<Vec<u8>>> {
    let x0 = bar_x.checked_sub(28)?;
    let y0 = bar_y.checked_sub(8)?;
    let (bw, bh) = (26u32, 17u32);
    if y0 + bh >= image.height() {
        return None;
    }
    // The box must be mostly dark: a badge, not grass.
    let mut darkness = 0;
    let mut mask = vec![vec![false; bw as usize]; bh as usize];
    for dy in 0..bh {
        for dx in 0..bw {
            let p = image.get_pixel(x0 + dx, y0 + dy);
            if dark(p) {
                darkness += 1;
            }
            mask[dy as usize][dx as usize] = white(p);
        }
    }
    if darkness < (bw * bh / 4) as usize {
        return None;
    }
    let column = |x: usize| (0..bh as usize).any(|y| mask[y][x]);
    let mut glyphs = Vec::new();
    let mut x = 0;
    while x < bw as usize {
        if !column(x) {
            x += 1;
            continue;
        }
        let start = x;
        while x < bw as usize && column(x) {
            x += 1;
        }
        let (top, bottom) = {
            let rows: Vec<usize> = (0..bh as usize)
                .filter(|&y| (start..x).any(|c| mask[y][c]))
                .collect();
            (*rows.first()?, *rows.last()?)
        };
        // Digits are taller than wide; drop specks and outline slivers.
        if bottom - top < 6 || x - start > 12 {
            continue;
        }
        let mut glyph = vec![0u8; GW * GH];
        for gy in 0..GH {
            for gx in 0..GW {
                let sy = top + gy * (bottom - top + 1) / GH;
                let sx = start + gx * (x - start) / GW;
                glyph[gy * GW + gx] = u8::from(mask[sy][sx]);
            }
        }
        glyphs.push(glyph);
    }
    (!glyphs.is_empty() && glyphs.len() <= 3).then_some(glyphs)
}

pub fn glyph_string(glyph: &[u8]) -> String {
    glyph
        .chunks(GW)
        .map(|row| {
            row.iter()
                .map(|&c| if c == 1 { '#' } else { '.' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Badge box (as in `badge_glyphs`) and the margin kept around it for shifts.
const BOX_W: usize = 26;
const BOX_H: usize = 17;
const PAD: usize = 2;
const PATCH_W: usize = BOX_W + 2 * PAD;
const PATCH_H: usize = BOX_H + 2 * PAD;

fn patch(image: &RgbImage, bar_x: u32, bar_y: u32) -> Vec<f32> {
    let x0 = bar_x as i64 - 28 - PAD as i64;
    let y0 = bar_y as i64 - 8 - PAD as i64;
    let mut out = Vec::with_capacity(PATCH_W * PATCH_H);
    for dy in 0..PATCH_H as i64 {
        for dx in 0..PATCH_W as i64 {
            let (x, y) = (x0 + dx, y0 + dy);
            let value =
                if x >= 0 && y >= 0 && (x as u32) < image.width() && (y as u32) < image.height() {
                    let p = image.get_pixel(x as u32, y as u32);
                    f32::from(*p.0.iter().min().unwrap_or(&0))
                } else {
                    0.0
                };
            out.push(value);
        }
    }
    out
}

/// Best normalised cross-correlation of an example badge's box (the centre of
/// its patch) with this badge's box, over shifts of up to PAD pixels.
pub fn similarity(example: &Badge, badge: &Badge) -> f64 {
    let template: Vec<f32> = (0..BOX_H)
        .flat_map(|y| (0..BOX_W).map(move |x| (x, y)))
        .map(|(x, y)| example.patch[(y + PAD) * PATCH_W + x + PAD])
        .collect();
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let tm = mean(&template);
    let tn: f32 = template
        .iter()
        .map(|v| (v - tm).powi(2))
        .sum::<f32>()
        .sqrt();
    let mut best = -1.0f64;
    for sy in 0..=2 * PAD {
        for sx in 0..=2 * PAD {
            let window: Vec<f32> = (0..BOX_H)
                .flat_map(|y| (0..BOX_W).map(move |x| (x, y)))
                .map(|(x, y)| badge.patch[(y + sy) * PATCH_W + x + sx])
                .collect();
            let wm = mean(&window);
            let wn: f32 = window.iter().map(|v| (v - wm).powi(2)).sum::<f32>().sqrt();
            if tn == 0.0 || wn == 0.0 {
                continue;
            }
            let dot: f32 = template
                .iter()
                .zip(&window)
                .map(|(a, b)| (a - tm) * (b - wm))
                .sum();
            best = best.max(f64::from(dot / (tn * wn)));
        }
    }
    best
}
