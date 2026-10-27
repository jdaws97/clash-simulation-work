//! Hero deploy times from the army bar.
//!
//! A deployed hero's card is raised a little and shows a health bar along its
//! top edge (green, turning yellow and red as the hero is hurt); an undeployed
//! card has none. The bar scrolls, so each hero's card is found per frame by
//! matching its portrait (grayscale, so a greyed card during an ability still
//! matches), then the strip at its top edge is checked for bar colours.

use std::path::Path;
use std::process::Command;

/// Band height decoded above and through the cards.
const BAND: u32 = 110;
/// Card templates are matched on their portrait (inside the frame and above
/// the level/count labels).
const PORTRAIT: (u32, u32, u32, u32) = (8, 12, 56, 52); // x, y, w, h within the card

pub struct Template {
    pub hero: String,
    pixels: Vec<f32>,
}

impl Template {
    /// From a card crop (PPM/PNG, about 72x90).
    pub fn load(hero: &str, path: &Path) -> Result<Self, String> {
        let img = image::open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .to_luma8();
        let img = image::imageops::resize(&img, 72, 90, image::imageops::FilterType::Triangle);
        let (x0, y0, w, h) = PORTRAIT;
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                pixels.push(img.get_pixel(x, y)[0] as f32);
            }
        }
        Ok(Self {
            hero: hero.to_owned(),
            pixels,
        })
    }
}

/// One sample: per hero, the matched card (x, top y in the band, score) and
/// whether a health bar shows along its top.
pub struct Sample {
    pub t: f64,
    pub cards: Vec<(String, u32, u32, f64, bool)>,
}

/// Decode the band from `bar_top - 22` down, at `fps`, between `start` and `end`.
pub fn read(
    video: &Path,
    start: f64,
    end: f64,
    fps: f64,
    bar_top: u32,
    templates: &[Template],
) -> Result<Vec<Sample>, String> {
    let top = bar_top.saturating_sub(22);
    let output = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-ss",
            &format!("{start:.3}"),
            "-i",
        ])
        .arg(video)
        .args(["-t", &format!("{:.3}", end - start)])
        .args([
            "-vf",
            &format!("fps={fps},scale=1280:576,crop=1280:{BAND}:0:{top}"),
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let size = (1280 * BAND * 3) as usize;
    let heroes: Vec<String> = {
        let mut h: Vec<String> = templates.iter().map(|t| t.hero.clone()).collect();
        h.sort();
        h.dedup();
        h
    };
    Ok(output
        .stdout
        .chunks_exact(size)
        .enumerate()
        .map(|(i, frame)| {
            let gray: Vec<f32> = frame
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
                .collect();
            let cards = heroes
                .iter()
                .map(|hero| {
                    let (x, y, score) = templates
                        .iter()
                        .filter(|t| &t.hero == hero)
                        .map(|t| locate(&gray, t))
                        .max_by(|a, b| a.2.total_cmp(&b.2))
                        .unwrap_or((0, 0, -1.0));
                    (hero.clone(), x, y, score, health_bar(frame, x, y))
                })
                .collect();
            Sample {
                t: start + i as f64 / fps,
                cards,
            }
        })
        .collect())
}

/// Best card position (x, card top y) for a template in the band: normalised
/// cross-correlation over every third portrait pixel.
fn locate(gray: &[f32], t: &Template) -> (u32, u32, f64) {
    let (px, py, w, _) = PORTRAIT;
    let samples: Vec<(u32, u32, f64)> = t
        .pixels
        .iter()
        .enumerate()
        .step_by(3)
        .map(|(k, &v)| (k as u32 % w, k as u32 / w, v as f64))
        .collect();
    let m = samples.len() as f64;
    let mean_t = samples.iter().map(|s| s.2).sum::<f64>() / m;
    let var_t: f64 = samples.iter().map(|s| (s.2 - mean_t).powi(2)).sum();
    let mut best = (0, 0, f64::MIN);
    // The template's top sits 10 px above the card's: unraised cards match at
    // about 24, deployed ones (raised about 20 px) near 4.
    for card_y in (0..=40).step_by(2) {
        for card_x in (0..1280 - 72).step_by(3) {
            let (mut s, mut ss, mut st) = (0.0, 0.0, 0.0);
            for &(dx, dy, tv) in &samples {
                let v = gray[((card_y + py + dy) * 1280 + card_x + px + dx) as usize] as f64;
                s += v;
                ss += v * v;
                st += v * (tv - mean_t);
            }
            let var_v = ss - s * s / m;
            let score = st / (var_v * var_t).sqrt().max(1e-6);
            if score > best.2 {
                best = (card_x, card_y, score);
            }
        }
    }
    best
}

/// A health bar near the card's top edge: a thin band (at most 7 rows, with
/// clear rows within 8 px above and below it) whose rows have saturated green,
/// yellow or red pixels across at least 60% of the card's inner width. Where
/// the card sits depends on its state, so the band is searched for within
/// 14 px of the matched template top; thinness rules out grass behind it.
fn health_bar(frame: &[u8], x: u32, y: u32) -> bool {
    let (left, right) = (x + 8, (x + 64).min(1280));
    let fraction = |row: u32| {
        let hits = (left..right)
            .filter(|&col| {
                let at = ((row * 1280 + col) * 3) as usize;
                let (r, g, b) = (frame[at] as i32, frame[at + 1] as i32, frame[at + 2] as i32);
                let green = g > 140 && g > r + 30 && g > b + 60;
                let warm = r > 170 && b < 80 && g > 60;
                green || warm
            })
            .count();
        hits as f64 / (right - left) as f64
    };
    let rows: Vec<f64> = (0..BAND).map(fraction).collect();
    let clear = |r: i64| r < 0 || r >= BAND as i64 || rows[r as usize] <= 0.1;
    (y.saturating_sub(14)..(y + 15).min(BAND)).any(|row| {
        if rows[row as usize] < 0.6 {
            return false;
        }
        let r = row as i64;
        (1..=8).any(|d| clear(r - d)) && (1..=8).any(|d| clear(r + d))
    })
}

/// When each hero was deployed: the first sample (after `from`) that shows a
/// bar on a well-matched card and the next one does too.
pub fn deploy_times(samples: &[Sample], from: f64) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    let Some(first) = samples.first() else {
        return out;
    };
    for (h, (hero, ..)) in first.cards.iter().enumerate() {
        let shown = |s: &Sample| s.cards[h].3 > 0.5 && s.cards[h].4;
        if let Some(i) = (0..samples.len().saturating_sub(1))
            .find(|&i| samples[i].t >= from && shown(&samples[i]) && shown(&samples[i + 1]))
        {
            out.push((hero.clone(), samples[i].t));
        }
    }
    out
}
