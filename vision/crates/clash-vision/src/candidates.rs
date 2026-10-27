//! Building candidates from unlabelled video frames, for cluster labelling.
//!
//! The detector localises most buildings even where it misnames them, so its
//! class-agnostic peaks give crops that can be clustered by appearance and
//! labelled a cluster at a time.

use std::path::{Path, PathBuf};

use image::{imageops, RgbImage};
use serde_json::{json, Value};

use crate::dataset::{Image, Rng};
use crate::detect;
use crate::model::Detector;

pub struct Candidate {
    pub frame: String,
    pub x: f64,
    pub y: f64,
    pub predicted: String,
    pub score: f32,
    pub crop: PathBuf,
    /// Appearance feature: 12x12 RGB of the crop's central sprite area, centred
    /// per channel.
    pub feature: Vec<f32>,
}

/// The detector's 64-d feature at a candidate's footprint centre (3x3 cell
/// average at 36 px per tile), L2-normalised. The detector was trained to tell
/// building types apart, so these group the same type better than raw pixels.
fn embed(model: &Detector, image: &Image, x: f64, y: f64) -> Vec<f32> {
    use burn::prelude::*;
    let device = Device::cuda(0);
    let size = 96usize; // 96 px = 2.7 tiles at 36 px per tile; output 24x24 cells
    let sample = crate::dataset::crop(image, size, size, 36.0, x, y);
    let input =
        Tensor::<1>::from_floats(sample.image.as_slice(), &device).reshape([1, 3, size, size]);
    let features: Vec<f32> = model
        .features(input)
        .into_data()
        .try_to_vec::<f32>()
        .unwrap_or_default();
    let cells = size / crate::dataset::STRIDE;
    let channels = features.len() / (cells * cells);
    let mut v = vec![0.0f32; channels];
    for (c, slot) in v.iter_mut().enumerate() {
        for dy in 0..3 {
            for dx in 0..3 {
                *slot += features[(c * cells + cells / 2 - 1 + dy) * cells + cells / 2 - 1 + dx];
            }
        }
    }
    let norm = v.iter().map(|a| a * a).sum::<f32>().sqrt().max(1e-6);
    v.iter().map(|a| a / norm).collect()
}

/// Frame regions covered by Patman's HUD (1280x720 frames): army bar, loot and
/// player panels, damage counter. Candidates there are UI, not buildings.
pub fn in_hud(x: f64, y: f64, width: usize, height: usize) -> bool {
    let (fx, fy) = (x / width as f64, y / height as f64);
    fy > 0.74
        || fy < 0.10
        || (fx < 0.20 && fy < 0.40)
        || (fx > 0.80 && fy < 0.28)
        || (fx > 0.80 && fy > 0.62)
}

/// Detect class-agnostic building peaks (walls excluded) in each frame and
/// save a crop per candidate. `frames` are (name, path) pairs.
pub fn extract(
    model: &Detector,
    classes: &[String],
    frames: &[(String, PathBuf)],
    tile_px: f64,
    threshold: f32,
    out: &Path,
) -> Result<Vec<Candidate>, String> {
    std::fs::create_dir_all(out.join("crops")).map_err(|e| e.to_string())?;
    let wall = classes.iter().position(|c| c == "wall");
    let mut all = Vec::new();
    for (name, path) in frames {
        let rgb = image::open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .to_rgb8();
        let image = Image {
            name: name.clone(),
            width: rgb.width() as usize,
            height: rgb.height() as usize,
            tile_px,
            village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
            grid: None,
            pixels: rgb.as_raw().clone(),
            instances: Vec::new(),
        };
        let found = detect::run(model, &image, classes.len(), 36.0 / tile_px, threshold);
        // Class-agnostic merge: keep the strongest peak within 1.2 tiles.
        let mut kept: Vec<&detect::Detection> = Vec::new();
        let mut order: Vec<&detect::Detection> = found
            .iter()
            .filter(|d| Some(d.class) != wall && !in_hud(d.x, d.y, image.width, image.height))
            .collect();
        order.sort_by(|a, b| b.score.total_cmp(&a.score));
        for d in order {
            if kept
                .iter()
                .all(|k| ((k.x - d.x).powi(2) + (k.y - d.y).powi(2)).sqrt() > tile_px * 1.2)
            {
                kept.push(d);
            }
        }
        for (i, d) in kept.iter().enumerate() {
            // Square crop, 4 tiles wide, shifted up: sprites rise above the footprint.
            let half = tile_px * 2.0;
            let x0 = (d.x - half).clamp(0.0, (image.width as f64 - 2.0 * half).max(0.0)) as u32;
            let y0 =
                (d.y - half * 1.4).clamp(0.0, (image.height as f64 - 2.0 * half).max(0.0)) as u32;
            let size = (2.0 * half) as u32;
            let size_w = size.min(image.width as u32 - x0);
            let size_h = size.min(image.height as u32 - y0);
            let piece = imageops::crop_imm(&rgb, x0, y0, size_w, size_h).to_image();
            let piece = imageops::resize(&piece, 96, 96, imageops::FilterType::Triangle);
            let crop = out.join("crops").join(format!("{name}-{i:03}.png"));
            piece.save(&crop).map_err(|e| e.to_string())?;
            let feature = embed(model, &image, d.x, d.y);
            all.push(Candidate {
                frame: name.clone(),
                x: d.x,
                y: d.y,
                predicted: classes[d.class].clone(),
                score: d.score,
                crop,
                feature,
            });
        }
    }
    Ok(all)
}

/// K-means (deterministic seed) on candidate features; returns cluster per candidate.
pub fn cluster(candidates: &[Candidate], k: usize, seed: u64) -> Vec<usize> {
    let n = candidates.len();
    if n == 0 {
        return Vec::new();
    }
    let dim = candidates[0].feature.len();
    let mut rng = Rng::new(seed);
    // k-means++ initialisation.
    let mut centres: Vec<Vec<f32>> = vec![candidates[rng.below(n)].feature.clone()];
    let dist = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>();
    while centres.len() < k.min(n) {
        let d: Vec<f32> = candidates
            .iter()
            .map(|c| {
                centres
                    .iter()
                    .map(|m| dist(&c.feature, m))
                    .fold(f32::MAX, f32::min)
            })
            .collect();
        let total: f32 = d.iter().sum();
        let mut pick = rng.unit() as f32 * total;
        let mut chosen = n - 1;
        for (i, v) in d.iter().enumerate() {
            pick -= v;
            if pick <= 0.0 {
                chosen = i;
                break;
            }
        }
        centres.push(candidates[chosen].feature.clone());
    }
    let mut assign = vec![0usize; n];
    for _ in 0..30 {
        for (i, c) in candidates.iter().enumerate() {
            assign[i] = (0..centres.len())
                .min_by(|&a, &b| {
                    dist(&c.feature, &centres[a]).total_cmp(&dist(&c.feature, &centres[b]))
                })
                .unwrap_or(0);
        }
        let mut sums = vec![vec![0.0f32; dim]; centres.len()];
        let mut counts = vec![0usize; centres.len()];
        for (i, c) in candidates.iter().enumerate() {
            counts[assign[i]] += 1;
            for (s, v) in sums[assign[i]].iter_mut().zip(&c.feature) {
                *s += v;
            }
        }
        for (j, centre) in centres.iter_mut().enumerate() {
            if counts[j] > 0 {
                for (m, s) in centre.iter_mut().zip(&sums[j]) {
                    *m = s / counts[j] as f32;
                }
            }
        }
    }
    assign
}

/// One contact sheet per cluster (up to 24 crops, 6x4) plus a manifest.
pub fn write_sheets(
    candidates: &[Candidate],
    assign: &[usize],
    out: &Path,
) -> Result<Value, String> {
    let sheets = out.join("clusters");
    std::fs::create_dir_all(&sheets).map_err(|e| e.to_string())?;
    let k = assign.iter().copied().max().map_or(0, |m| m + 1);
    let mut manifest = Vec::new();
    for j in 0..k {
        let members: Vec<usize> = (0..candidates.len()).filter(|&i| assign[i] == j).collect();
        if members.is_empty() {
            continue;
        }
        let mut sheet = RgbImage::new(96 * 6, 96 * 4);
        for (slot, &i) in members.iter().take(24).enumerate() {
            let piece = image::open(&candidates[i].crop)
                .map_err(|e| e.to_string())?
                .to_rgb8();
            imageops::replace(
                &mut sheet,
                &piece,
                (slot % 6 * 96) as i64,
                (slot / 6 * 96) as i64,
            );
        }
        sheet
            .save(sheets.join(format!("c{j:03}.png")))
            .map_err(|e| e.to_string())?;
        let mut predicted: Vec<(String, usize)> = Vec::new();
        for &i in &members {
            match predicted
                .iter_mut()
                .find(|(p, _)| *p == candidates[i].predicted)
            {
                Some(entry) => entry.1 += 1,
                None => predicted.push((candidates[i].predicted.clone(), 1)),
            }
        }
        predicted.sort_by_key(|p| std::cmp::Reverse(p.1));
        manifest.push(
            json!({"cluster": j, "size": members.len(), "predicted": predicted,
            "label": Value::Null}),
        );
    }
    let candidates_json: Vec<Value> = candidates
        .iter()
        .zip(assign)
        .map(|(c, a)| {
            json!({"frame": c.frame, "x": c.x, "y": c.y, "predicted": c.predicted,
            "score": c.score, "crop": c.crop.to_string_lossy(), "cluster": a})
        })
        .collect();
    let all = json!({"clusters": manifest, "candidates": candidates_json});
    std::fs::write(out.join("candidates.json"), all.to_string()).map_err(|e| e.to_string())?;
    Ok(all)
}

/// Class-agnostic building points (x, y, score) in a frame, strongest first:
/// detector peaks outside the screen overlay, walls excluded, merged within 1.2 tiles.
pub fn points(
    model: &Detector,
    classes: &[String],
    image: &Image,
    tile_px: f64,
    threshold: f32,
    mask: Option<&image::GrayImage>,
) -> Vec<(f64, f64, f32)> {
    let wall = classes.iter().position(|c| c == "wall");
    let found = detect::run(model, image, classes.len(), 36.0 / tile_px, threshold);
    let mut order: Vec<&detect::Detection> = found
        .iter()
        .filter(|d| {
            Some(d.class) != wall
                && !crate::hud::excluded(mask, d.x, d.y, image.width, image.height)
        })
        .collect();
    order.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<(f64, f64, f32)> = Vec::new();
    for d in order {
        if kept
            .iter()
            .all(|k| ((k.0 - d.x).powi(2) + (k.1 - d.y).powi(2)).sqrt() > tile_px * 1.2)
        {
            kept.push((d.x, d.y, d.score));
        }
    }
    kept
}
