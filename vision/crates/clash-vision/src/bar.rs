//! Every card's count over time from the army bar.
//!
//! Each card (troop, siege machine, hero, spell) is found per frame by its
//! portrait (grayscale normalised cross-correlation, so a greyed card still
//! matches; the bar scrolls, so every frame is searched). Its count ("x3" at
//! the card's top right, white glyphs with a dark outline) is read by
//! splitting the white pixels into glyphs and matching each digit against
//! glyphs cut from labelled examples. Cards are about 72x92 px at 1280x576.

use std::path::Path;
use std::process::Command;

use image::RgbImage;
use serde_json::{json, Value};

pub const CARD_W: u32 = 72;
pub const CARD_H: u32 = 92;
/// Portrait inside a card (x, y, w, h): below the count, above the level badge.
const PORTRAIT: (u32, u32, u32, u32) = (8, 22, 56, 42);
/// Count text region inside a card.
const COUNT: (u32, u32, u32, u32) = (22, 1, 46, 21);
/// Decoded band: from this frame row to the bottom (cards sit near 475; raised
/// ones up to about 20 px higher).
pub const BAND_TOP: u32 = 440;
const BAND: u32 = 576 - BAND_TOP;
/// Normalised digit glyph size.
const GW: usize = 10;
const GH: usize = 14;

pub struct Card {
    pub name: String,
    portrait: Vec<f32>,
}

impl Card {
    /// From a 72x92 card crop.
    pub fn from_crop(name: &str, crop: &RgbImage) -> Self {
        let (x0, y0, w, h) = PORTRAIT;
        let mut portrait = Vec::with_capacity((w * h) as usize);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let p = crop.get_pixel(x, y).0;
                portrait.push(gray(p[0], p[1], p[2]));
            }
        }
        Self {
            name: name.to_owned(),
            portrait,
        }
    }
}

fn gray(r: u8, g: u8, b: u8) -> f32 {
    0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32
}

/// Glyphs of a count region: white pixels (all channels high), split into
/// column runs; each glyph normalised to GWxGH coverage values.
fn glyphs(band: &[u8], width: u32, x: u32, y: u32) -> Vec<Vec<f32>> {
    let (cx, cy, cw, ch) = COUNT;
    let white = |col: u32, row: u32| {
        let (c, r) = (x + cx + col, y + cy + row);
        if c >= width || r >= BAND {
            return false;
        }
        let at = ((r * width + c) * 3) as usize;
        band[at].min(band[at + 1]).min(band[at + 2]) > 185
    };
    // A selected card's white border crosses the region: rows that are mostly
    // white and columns white over most of their height are not glyph.
    let border_row: Vec<bool> = (0..ch)
        .map(|r| (0..cw).filter(|&c| white(c, r)).count() * 2 > cw as usize)
        .collect();
    let border_col: Vec<bool> = (0..cw)
        .map(|c| (0..ch).filter(|&r| white(c, r)).count() * 10 > ch as usize * 8)
        .collect();
    let white = |c: u32, r: u32| !border_row[r as usize] && !border_col[c as usize] && white(c, r);
    let cols: Vec<bool> = (0..cw).map(|c| (0..ch).any(|r| white(c, r))).collect();
    let mut runs = Vec::new();
    let mut c = 0;
    while c < cw as usize {
        if cols[c] {
            let start = c;
            while c < cw as usize && cols[c] {
                c += 1;
            }
            if c - start >= 2 {
                runs.push((start as u32, c as u32));
            }
        } else {
            c += 1;
        }
    }
    runs.into_iter()
        .map(|(c0, c1)| {
            let rows: Vec<u32> = (0..ch).filter(|&r| (c0..c1).any(|c| white(c, r))).collect();
            let (r0, r1) = (rows[0], rows[rows.len() - 1] + 1);
            // Soft whiteness averaged over each cell of a GWxGH grid on the glyph box.
            let soft = |col: u32, row: u32| {
                let at = (((y + cy + row) * width + x + cx + col) * 3) as usize;
                let v = band[at].min(band[at + 1]).min(band[at + 2]) as f32;
                ((v - 120.0) / 100.0).clamp(0.0, 1.0)
            };
            let (bw, bh) = ((c1 - c0) as f32, (r1 - r0) as f32);
            let mut g = vec![0.0f32; GW * GH];
            for gy in 0..GH {
                for gx in 0..GW {
                    let (ca, cb) = (gx as f32 * bw / GW as f32, (gx + 1) as f32 * bw / GW as f32);
                    let (ra, rb) = (gy as f32 * bh / GH as f32, (gy + 1) as f32 * bh / GH as f32);
                    let (mut sum, mut n) = (0.0, 0.0);
                    for r in ra as u32..(rb.ceil() as u32).max(ra as u32 + 1) {
                        for c in ca as u32..(cb.ceil() as u32).max(ca as u32 + 1) {
                            sum += soft(c0 + c.min(c1 - c0 - 1), r0 + r.min(r1 - r0 - 1));
                            n += 1.0;
                        }
                    }
                    g[gy * GW + gx] = sum / n;
                }
            }
            g
        })
        .collect()
}

/// Digit glyphs 0-9 (mean of the labelled examples; missing digits are None).
pub struct Digits {
    pub glyphs: Vec<Option<Vec<f32>>>,
}

impl Digits {
    /// From (count, band, x, y) examples: the glyphs after the "x".
    pub fn learn(examples: &[(u32, Vec<u8>, u32, u32)]) -> Self {
        let mut sums: Vec<(Vec<f32>, u32)> = vec![(vec![0.0; GW * GH], 0); 10];
        for (n, band, x, y) in examples {
            let g = glyphs(band, 1280, *x, *y);
            let digits: Vec<u32> = n
                .to_string()
                .chars()
                .filter_map(|c| c.to_digit(10))
                .collect();
            if g.len() != digits.len() + 1 {
                continue;
            }
            for (d, glyph) in digits.iter().zip(&g[1..]) {
                let s = &mut sums[*d as usize];
                for (a, b) in s.0.iter_mut().zip(glyph) {
                    *a += b;
                }
                s.1 += 1;
            }
        }
        Self {
            glyphs: sums
                .into_iter()
                .map(|(s, k)| (k > 0).then(|| s.into_iter().map(|v| v / k as f32).collect()))
                .collect(),
        }
    }

    fn to_json(&self) -> Value {
        json!(self.glyphs)
    }

    pub fn from_json(v: &Value) -> Self {
        Self {
            glyphs: v
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| {
                    g.as_array()
                        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                })
                .collect(),
        }
    }

    /// The count shown on a card at (x, y) of the band, with the worst digit's
    /// match (1 = identical); None when the glyphs do not parse as "x" + digits.
    fn read(&self, band: &[u8], x: u32, y: u32) -> Option<(u32, f64)> {
        let g = glyphs(band, 1280, x, y);
        if g.len() < 2 || g.len() > 3 {
            return None;
        }
        let mut n = 0;
        let mut worst = 1.0f64;
        for glyph in &g[1..] {
            let (d, score) = self
                .glyphs
                .iter()
                .enumerate()
                .filter_map(|(d, t)| t.as_ref().map(|t| (d, similarity(glyph, t))))
                .max_by(|a, b| a.1.total_cmp(&b.1))?;
            n = n * 10 + d as u32;
            worst = worst.min(score);
        }
        Some((n, worst))
    }
}

/// The count region's white mask and glyph splits as text (for checking).
pub fn glyph_text(band: &[u8], x: u32, y: u32) -> String {
    let (cx, cy, cw, ch) = COUNT;
    let mut s = String::new();
    for r in 0..ch {
        for c in 0..cw {
            let at = (((y + cy + r) * 1280 + x + cx + c) * 3) as usize;
            let v = band[at].min(band[at + 1]).min(band[at + 2]);
            s.push(match v {
                0..=120 => ' ',
                121..=185 => '.',
                _ => '#',
            });
        }
        s.push('\n');
    }
    for g in glyphs(band, 1280, x, y) {
        for gy in 0..GH {
            for gx in 0..GW {
                s.push(if g[gy * GW + gx] > 0.5 { '#' } else { '.' });
            }
            s.push(' ');
        }
        s.push('\n');
    }
    s
}

/// Pearson correlation of two glyphs.
fn similarity(a: &[f32], b: &[f32]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (
        a.iter().map(|&v| v as f64).sum::<f64>() / n,
        b.iter().map(|&v| v as f64).sum::<f64>() / n,
    );
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.iter().zip(b) {
        let (dx, dy) = (x as f64 - ma, y as f64 - mb);
        sab += dx * dy;
        saa += dx * dx;
        sbb += dy * dy;
    }
    sab / (saa * sbb).sqrt().max(1e-9)
}

/// One card in one frame.
pub struct Seen {
    pub x: u32,
    pub y: u32,
    pub score: f64,
    pub count: Option<(u32, f64)>,
    /// Mean colour spread of the portrait: greyed (used-up) cards are near 0.
    pub colour: f64,
}

pub struct Sample {
    pub t: f64,
    pub cards: Vec<Seen>,
}

/// Best card position (top-left) in the band with its left edge in `xs`:
/// coarse search (step 3) then refine.
fn locate(gray: &[f32], card: &Card, xs: (u32, u32)) -> (u32, u32, f64) {
    let (px, py, w, h) = PORTRAIT;
    let picked: Vec<(u32, u32, f64)> = card
        .portrait
        .iter()
        .enumerate()
        .step_by(3)
        .map(|(k, &v)| (px + k as u32 % w, py + k as u32 / w, v as f64))
        .collect();
    let m = picked.len() as f64;
    let mean_t = picked.iter().map(|s| s.2).sum::<f64>() / m;
    let var_t: f64 = picked.iter().map(|s| (s.2 - mean_t).powi(2)).sum();
    // A selected card is drawn about 5.5% larger.
    let best_at = |scale: f64| {
        let offsets: Vec<(u32, u32, f64)> = picked
            .iter()
            .map(|&(x, y, v)| {
                (
                    (x as f64 * scale).round() as u32,
                    (y as f64 * scale).round() as u32,
                    v - mean_t,
                )
            })
            .collect();
        let score = |cx: u32, cy: u32| {
            let (mut s, mut ss, mut st) = (0.0, 0.0, 0.0);
            for &(dx, dy, tv) in &offsets {
                let v = gray[((cy + dy) * 1280 + cx + dx) as usize] as f64;
                s += v;
                ss += v * v;
                st += v * tv;
            }
            st / ((ss - s * s / m) * var_t).sqrt().max(1e-6)
        };
        let max_y = BAND - ((py + h) as f64 * scale).ceil() as u32;
        let max_x = 1280 - ((px + w) as f64 * scale).ceil() as u32;
        let mut best = (0, 0, f64::MIN);
        for cy in (0..=max_y.min(44)).step_by(3) {
            for cx in (xs.0..=max_x.min(xs.1)).step_by(3) {
                let s = score(cx, cy);
                if s > best.2 {
                    best = (cx, cy, s);
                }
            }
        }
        let (bx, by) = (best.0, best.1);
        for cy in by.saturating_sub(2)..=(by + 2).min(max_y) {
            for cx in bx.saturating_sub(2)..=(bx + 2).min(max_x) {
                let s = score(cx, cy);
                if s > best.2 {
                    best = (cx, cy, s);
                }
            }
        }
        best
    };
    let (a, b) = (best_at(1.0), best_at(1.055));
    if b.2 > a.2 {
        b
    } else {
        a
    }
}

fn colour(band: &[u8], x: u32, y: u32) -> f64 {
    let (px, py, w, h) = PORTRAIT;
    let mut sum = 0.0;
    for r in (py..py + h).step_by(2) {
        for c in (px..px + w).step_by(2) {
            let at = (((y + r) * 1280 + x + c) * 3) as usize;
            let (a, b, d) = (band[at], band[at + 1], band[at + 2]);
            sum += (a.max(b).max(d) - a.min(b).min(d)) as f64;
        }
    }
    sum / ((w / 2) * (h / 2)) as f64
}

/// Decode the band between `start` and `end` at `fps` and read every card.
pub fn read(
    video: &Path,
    start: f64,
    end: f64,
    fps: f64,
    cards: &[Card],
    digits: &Digits,
) -> Result<Vec<Sample>, String> {
    let bands = decode(video, start, end, fps)?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = bands.len().div_ceil(threads).max(1);
    let mut out: Vec<Sample> = Vec::with_capacity(bands.len());
    std::thread::scope(|s| {
        let handles: Vec<_> = bands
            .chunks(chunk)
            .enumerate()
            .map(|(c, part)| {
                s.spawn(move || {
                    part.iter()
                        .enumerate()
                        .map(|(i, band)| {
                            let gray: Vec<f32> = band
                                .as_chunks::<3>()
                                .0
                                .iter()
                                .map(|p| gray(p[0], p[1], p[2]))
                                .collect();
                            let mut seen: Vec<Seen> = cards
                                .iter()
                                .map(|card| {
                                    let (x, y, score) = locate(&gray, card, (0, 1280));
                                    Seen {
                                        x,
                                        y,
                                        score,
                                        count: digits.read(band, x, y).or_else(|| {
                                            // A used-up card is greyed and its "x0" is not white.
                                            (colour(band, x, y) < 12.0).then_some((0, 1.0))
                                        }),
                                        colour: colour(band, x, y),
                                    }
                                })
                                .collect();
                            exclusive(&mut seen);
                            Sample {
                                t: start + (c * chunk + i) as f64 / fps,
                                cards: seen,
                            }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            out.extend(h.join().expect("bar reader thread"));
        }
    });
    Ok(out)
}

/// Bands (1280 x BAND RGB) at `fps`.
pub fn decode(video: &Path, start: f64, end: f64, fps: f64) -> Result<Vec<Vec<u8>>, String> {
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
            &format!("fps={fps},scale=1280:576,crop=1280:{BAND}:0:{BAND_TOP}"),
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let size = (1280 * BAND * 3) as usize;
    Ok(output
        .stdout
        .chunks_exact(size)
        .map(<[u8]>::to_vec)
        .collect())
}

/// One band at time t.
pub fn band_at(video: &Path, t: f64) -> Result<Vec<u8>, String> {
    decode(video, t, t + 0.02, 50.0)?
        .into_iter()
        .next()
        .ok_or_else(|| format!("no frame at {t}"))
}

/// Card templates and digit glyphs from a spec:
/// {"cards": [{"name", "t", "x", "y"}], "counts": [{"n", "t", "x", "y"}]}
/// with x, y the card's top-left corner in 1280x576 frame pixels. Writes each
/// card crop as NAME.png and returns the bank (card crops by file, digits).
pub fn build_bank(video: &Path, spec: &Value, out: &Path) -> Result<Value, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut templates = Vec::new();
    let mut cards = Vec::new();
    for c in spec["cards"].as_array().into_iter().flatten() {
        let name = c["name"].as_str().ok_or("card without name")?;
        let (t, x, y) = (
            c["t"].as_f64().ok_or("card t")?,
            c["x"].as_u64().ok_or("card x")? as u32,
            c["y"].as_u64().ok_or("card y")? as u32,
        );
        let frame = crate::video::frame_at(video, t, 1280, 576)?;
        let crop = image::imageops::crop_imm(&frame, x, y, CARD_W, CARD_H).to_image();
        let file = format!("{}.png", name.replace(' ', "_"));
        crop.save(out.join(&file)).map_err(|e| e.to_string())?;
        templates.push(Card::from_crop(name, &crop));
        cards.push(json!({"name": name, "file": file}));
    }
    let mut examples = Vec::new();
    for c in spec["counts"].as_array().into_iter().flatten() {
        let (n, t, x) = (
            c["n"].as_u64().ok_or("count n")? as u32,
            c["t"].as_f64().ok_or("count t")?,
            c["x"].as_u64().ok_or("count x")? as u32,
        );
        // The card at about x, placed exactly by its template (selected cards
        // sit a few pixels higher).
        let band = band_at(video, t)?;
        let gray: Vec<f32> = band
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| gray(p[0], p[1], p[2]))
            .collect();
        let (bx, by, _) = templates
            .iter()
            .map(|card| locate(&gray, card, (x.saturating_sub(10), x + 10)))
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .ok_or("no card templates")?;
        examples.push((n, band, bx, by));
    }
    let digits = Digits::learn(&examples);
    let known: Vec<usize> = (0..10).filter(|&d| digits.glyphs[d].is_some()).collect();
    Ok(json!({"cards": cards, "digits": digits.to_json(), "digits_known": known}))
}

/// Load a bank written by `build_bank` (card crops next to the bank file).
pub fn load_bank(path: &Path) -> Result<(Vec<Card>, Digits), String> {
    let bank = crate::overlay::read_json(path)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut cards = Vec::new();
    for c in bank["cards"].as_array().into_iter().flatten() {
        let file = dir.join(c["file"].as_str().ok_or("card file")?);
        let crop = image::open(&file)
            .map_err(|e| format!("{}: {e}", file.display()))?
            .to_rgb8();
        cards.push(Card::from_crop(c["name"].as_str().unwrap_or(""), &crop));
    }
    Ok((cards, Digits::from_json(&bank["digits"])))
}

/// A card's name, first count read, and its drops (t, from, to).
pub type CardDrops = (String, Option<(u32, f64)>, Vec<Drop>);

/// A count change: midpoint time, counts before and after, and the interval
/// it happened in (last reading of the old count, first of the new).
pub struct Drop {
    pub t: f64,
    pub from: u32,
    pub to: u32,
    pub after: f64,
    pub before: f64,
}

/// Count changes per card. A reading counts when the card matches well and
/// the count parses; the first reading is the starting count. A lower value
/// is accepted when it is the majority of the next five readings, and counts
/// never rise (a higher reading is a misread). Returns per card (name,
/// starting count, [(t, from, to)]) with t the midpoint between the last
/// reading of the old value and the first of the new.
pub fn drops(samples: &[Sample], cards: &[Card], min_score: f64) -> Vec<CardDrops> {
    cards
        .iter()
        .enumerate()
        .map(|(k, card)| {
            let reads: Vec<(f64, u32)> = samples
                .iter()
                .filter(|s| s.cards[k].score >= min_score)
                .filter_map(|s| s.cards[k].count.filter(|c| c.1 >= 0.6).map(|c| (s.t, c.0)))
                .collect();
            let mut events = Vec::new();
            let first = reads.first().map(|r| (r.1, r.0));
            let Some((mut cur, _)) = first else {
                return (card.name.clone(), None, events);
            };
            let mut last = reads[0].0;
            for i in 1..reads.len() {
                let (t, v) = reads[i];
                if v == cur {
                    last = t;
                } else if v < cur {
                    let window = &reads[i..(i + 5).min(reads.len())];
                    let agree = window.iter().filter(|r| r.1 == v).count();
                    if agree * 2 > window.len() || window.len() == 1 {
                        events.push(Drop {
                            t: (last + t) / 2.0,
                            from: cur,
                            to: v,
                            after: last,
                            before: t,
                        });
                        cur = v;
                        last = t;
                    }
                }
            }
            (card.name.clone(), first, events)
        })
        .collect()
}

/// One card per place: where two cards claim positions closer than half a
/// card, the weaker match is dropped (an off-screen card's best match is
/// often a similar visible one).
fn exclusive(seen: &mut [Seen]) {
    for i in 0..seen.len() {
        for j in 0..seen.len() {
            if i != j
                && seen[i].x.abs_diff(seen[j].x) < CARD_W / 2
                && (seen[i].score < seen[j].score || seen[i].score == seen[j].score && i > j)
            {
                seen[i].score = seen[i].score.min(0.0);
            }
        }
    }
}

/// Bar geometry check. Cards keep their order and spacing along the bar, so
/// each frame has one scroll offset. A card's bar position is learned from its
/// first confident match (score >= 0.93) in a frame whose offset is known
/// (the first frame defines offset 0); a frame's offset is the median over its
/// confident cards with known positions. Matches more than 8 px from where
/// the offset puts them, or of cards with no known position, are dropped
/// (score set to 0).
pub fn consistent(samples: &mut [Sample]) -> Geometry {
    let mut geometry = Geometry {
        place: Vec::new(),
        offset: vec![None; samples.len()],
    };
    let Some(first) = samples.first() else {
        return geometry;
    };
    let mut place: Vec<Option<i64>> = vec![None; first.cards.len()];
    for (i, s) in samples.iter_mut().enumerate() {
        let confident: Vec<usize> = (0..s.cards.len())
            .filter(|&k| s.cards[k].score >= 0.93)
            .collect();
        let mut shifts: Vec<i64> = confident
            .iter()
            .filter_map(|&k| place[k].map(|p| s.cards[k].x as i64 - p))
            .collect();
        shifts.sort_unstable();
        let offset = if shifts.is_empty() {
            (i == 0).then_some(0)
        } else {
            Some(shifts[shifts.len() / 2])
        };
        let Some(offset) = offset else {
            for c in &mut s.cards {
                c.score = c.score.min(0.0);
            }
            continue;
        };
        geometry.offset[i] = Some(offset);
        for &k in &confident {
            if place[k].is_none() {
                place[k] = Some(s.cards[k].x as i64 - offset);
            }
        }
        for (k, c) in s.cards.iter_mut().enumerate() {
            let fits = place[k].is_some_and(|p| (c.x as i64 - p - offset).abs() <= 8);
            if !fits {
                c.score = c.score.min(0.0);
            }
        }
    }
    geometry.place = place;
    geometry
}

/// Where each card sits on the bar (None: never confidently seen) and each
/// frame's scroll offset (None: no confident card with a known place).
pub struct Geometry {
    pub place: Vec<Option<i64>>,
    pub offset: Vec<Option<i64>>,
}

/// When a once-only card (hero, siege machine) was deployed: it matches its
/// undeployed template until then and looks different after (raised, health
/// bar, greyed). The time is the midpoint between its last good match (score at
/// least 0.85 at its place) and the first of two consecutive frames where its
/// place is in view but it does not match there.
pub fn deploy_times(samples: &[Sample], geometry: &Geometry) -> Vec<Option<f64>> {
    (0..geometry.place.len())
        .map(|k| {
            let place = geometry.place[k]?;
            let mut last_good = None;
            let mut misses = 0;
            for (i, s) in samples.iter().enumerate() {
                let Some(offset) = geometry.offset[i] else {
                    continue;
                };
                let x = place + offset;
                if !(5..=1200).contains(&x) {
                    continue;
                }
                let c = &s.cards[k];
                if c.score >= 0.85 && (c.x as i64 - x).abs() <= 8 {
                    last_good = Some(s.t);
                    misses = 0;
                } else if let Some(good) = last_good {
                    misses += 1;
                    if misses == 2 {
                        return Some((good + s.t) / 2.0 - 0.25);
                    }
                }
            }
            None
        })
        .collect()
}
