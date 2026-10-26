//! Train and evaluate the building detector on labelled screenshots.

use std::path::Path;
use std::time::Instant;

use burn::optim::{AdamConfig, GradientsParams};
use burn::prelude::*;
use burn::store::{BurnpackStore, ModuleSnapshot};
use serde_json::json;

use crate::dataset::{crop, random_sample, Dataset, Rng, Sample, STRIDE};
use crate::model::Detector;

pub struct Config {
    pub steps: usize,
    pub batch: usize,
    pub width: usize,
    pub height: usize,
    pub lr: f64,
    pub seed: u64,
}

/// Tensors for one batch: images, target heatmaps, peak masks, offsets, offset mask.
fn batch_tensors(
    samples: &[Sample],
    classes: usize,
    width: usize,
    height: usize,
    device: &Device,
) -> [Tensor<4>; 5] {
    let (ow, oh) = (width / STRIDE, height / STRIDE);
    let n = samples.len();
    let mut images = Vec::with_capacity(n * 3 * width * height);
    let mut heat = vec![0.0f32; n * classes * oh * ow];
    let mut peak = vec![0.0f32; n * classes * oh * ow];
    let mut offset = vec![0.0f32; n * 2 * oh * ow];
    let mut mask = vec![0.0f32; n * oh * ow];
    for (i, sample) in samples.iter().enumerate() {
        images.extend_from_slice(&sample.image);
        for &(class, ox, oy, extent) in &sample.targets {
            let (px, py) = (ox.floor() as usize, oy.floor() as usize);
            let sigma = (extent / 6.0).max(0.7);
            let radius = (3.0 * sigma).ceil() as i64;
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let (x, y) = (px as i64 + dx, py as i64 + dy);
                    if x < 0 || y < 0 || x >= ow as i64 || y >= oh as i64 {
                        continue;
                    }
                    let g = (-((dx * dx + dy * dy) as f64) / (2.0 * sigma * sigma)).exp() as f32;
                    let at = ((i * classes + class) * oh + y as usize) * ow + x as usize;
                    heat[at] = heat[at].max(g);
                }
            }
            let at = ((i * classes + class) * oh + py) * ow + px;
            heat[at] = 1.0;
            peak[at] = 1.0;
            offset[((i * 2) * oh + py) * ow + px] = (ox - px as f64) as f32;
            offset[((i * 2 + 1) * oh + py) * ow + px] = (oy - py as f64) as f32;
            mask[(i * oh + py) * ow + px] = 1.0;
        }
    }
    let t = |data: &[f32], shape: [usize; 4]| Tensor::<1>::from_floats(data, device).reshape(shape);
    [
        t(&images, [n, 3, height, width]),
        t(&heat, [n, classes, oh, ow]),
        t(&peak, [n, classes, oh, ow]),
        t(&offset, [n, 2, oh, ow]),
        t(&mask, [n, 1, oh, ow]),
    ]
}

/// CenterNet focal loss plus masked L1 offset loss.
fn loss(model: &Detector, batch: [Tensor<4>; 5]) -> Tensor<1> {
    let [images, heat, peak, offset, mask] = batch;
    let (p, off) = model.forward(images);
    let p = p.clamp(1e-4, 1.0 - 1e-4);
    let one = p.ones_like();
    let pos = p.clone().log() * (one.clone() - p.clone()).powf_scalar(2.0) * peak.clone();
    let neg = (one.clone() - p.clone()).log()
        * p.powf_scalar(2.0)
        * (one.clone() - heat).powf_scalar(4.0)
        * (one - peak.clone());
    let count = peak.sum().clamp_min(1.0);
    let focal = (pos.sum() + neg.sum()).neg() / count.clone();
    let l1 = ((off - offset).abs() * mask).sum() / count;
    focal + l1
}

fn samples_parallel(
    dataset: &Dataset,
    train: &[usize],
    config: &Config,
    seeds: Vec<u64>,
) -> Vec<Sample> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = seeds
            .into_iter()
            .map(|seed| {
                scope.spawn(move || {
                    let mut rng = Rng::new(seed);
                    random_sample(dataset, train, config.width, config.height, &mut rng)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("sample thread"))
            .collect()
    })
}

pub fn train(
    dataset: &Dataset,
    holdout: &[String],
    config: &Config,
    out: &Path,
) -> Result<Detector, String> {
    let train: Vec<usize> = (0..dataset.images.len())
        .filter(|&i| !holdout.contains(&dataset.images[i].name))
        .collect();
    if train.is_empty() {
        return Err("no training images after holdout".to_owned());
    }
    let device = Device::cuda(0).autodiff();
    let classes = dataset.classes.len();
    let mut model = Detector::new(classes, &device);
    let mut optim = AdamConfig::new().init();
    let mut seed = Rng::new(config.seed);
    let start = Instant::now();
    let mut window = 0.0;
    for step in 0..config.steps {
        let seeds = (0..config.batch).map(|_| seed.next_u64()).collect();
        let samples = samples_parallel(dataset, &train, config, seeds);
        let batch = batch_tensors(&samples, classes, config.width, config.height, &device);
        let loss = loss(&model, batch);
        window += loss.clone().into_scalar::<f32>() as f64;
        let grads = GradientsParams::from_grads(loss.backward(), &model);
        // Cosine decay to 5% of the base rate.
        let progress = step as f64 / config.steps as f64;
        let lr = config.lr * (0.05 + 0.95 * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos()));
        model = optim.step(lr, model, grads);
        if (step + 1) % 200 == 0 {
            println!(
                "step {}: loss {:.4} lr {:.2e} ({:.0} s)",
                step + 1,
                window / 200.0,
                lr,
                start.elapsed().as_secs_f64()
            );
            window = 0.0;
        }
    }
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut store = BurnpackStore::from_file(out);
    model
        .save_into(&mut store)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    let meta = json!({"classes": dataset.classes, "stride": STRIDE, "holdout": holdout,
        "steps": config.steps, "batch": config.batch, "crop": [config.width, config.height],
        "lr": config.lr, "seed": config.seed});
    std::fs::write(out.with_extension("json"), meta.to_string()).map_err(|e| e.to_string())?;
    Ok(model.valid())
}

/// Peaks above `threshold` that are 3x3 local maxima: (class, x, y, score) in output cells.
pub fn decode(
    heat: &[f32],
    offset: &[f32],
    classes: usize,
    oh: usize,
    ow: usize,
    threshold: f32,
) -> Vec<(usize, f64, f64, f32)> {
    let mut peaks = Vec::new();
    for c in 0..classes {
        for y in 0..oh {
            for x in 0..ow {
                let v = heat[(c * oh + y) * ow + x];
                if v < threshold {
                    continue;
                }
                let mut is_max = true;
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if (dx != 0 || dy != 0)
                            && nx >= 0
                            && ny >= 0
                            && (nx as usize) < ow
                            && (ny as usize) < oh
                            && heat[(c * oh + ny as usize) * ow + nx as usize] > v
                        {
                            is_max = false;
                        }
                    }
                }
                if is_max {
                    let ox = offset[y * ow + x] as f64;
                    let oy = offset[(oh + y) * ow + x] as f64;
                    peaks.push((c, x as f64 + ox, y as f64 + oy, v));
                }
            }
        }
    }
    peaks
}

pub const DEFENSES: &[&str] = &[
    "ad",
    "sweeper",
    "at",
    "mat",
    "cannon",
    "ric",
    "bt",
    "eagle",
    "tesla",
    "inferno",
    "mono",
    "mortar",
    "scatter",
    "st",
    "wt",
    "xbow",
    "mgt",
    "firespitter",
    "swt",
    "revenge",
    "crafting",
];

fn group(key: &str) -> &'static str {
    if key == "th" {
        "town_hall"
    } else if key == "wall" {
        "walls"
    } else if DEFENSES.contains(&key) {
        "defenses"
    } else {
        "other"
    }
}

/// Evaluate on whole held-out images with a tiled sweep at a fixed zoom.
pub fn evaluate(
    model: &Detector,
    dataset: &Dataset,
    names: &[String],
    tile_px: f64,
) -> serde_json::Value {
    let device = Device::cuda(0);
    let model = model.clone().to_device(&device);
    let (width, height) = (512usize, 288usize);
    let (ow, oh) = (width / STRIDE, height / STRIDE);
    let classes = dataset.classes.len();
    // group -> [gt, matched@0.5, matched@1.0, predicted, correct@1.0]
    let mut totals: std::collections::BTreeMap<&str, [usize; 5]> = Default::default();
    let mut per_class: std::collections::BTreeMap<String, [usize; 3]> = Default::default();
    for image in dataset.images.iter().filter(|i| names.contains(&i.name)) {
        let scale = tile_px / image.tile_px;
        let [vx0, vy0, vx1, vy1] = image.village;
        let (cw, ch) = (width as f64 / scale, height as f64 / scale);
        let mut cy = vy0 + ch / 2.0;
        while cy - ch / 2.0 < vy1 {
            let mut cx = vx0 + cw / 2.0;
            while cx - cw / 2.0 < vx1 {
                let sample = crop(image, width, height, tile_px, cx, cy);
                let x = Tensor::<1>::from_floats(sample.image.as_slice(), &device)
                    .reshape([1, 3, height, width]);
                let (heat, off) = model.forward(x);
                let heat: Vec<f32> = heat.into_data().try_to_vec::<f32>().unwrap_or_default();
                let off: Vec<f32> = off.into_data().try_to_vec::<f32>().unwrap_or_default();
                let peaks = decode(&heat, &off, classes, oh, ow, 0.3);
                // Score only the interior: one tile from each crop edge.
                let margin = tile_px / STRIDE as f64;
                let inside = |x: f64, y: f64| {
                    x >= margin && y >= margin && x < ow as f64 - margin && y < oh as f64 - margin
                };
                let cell = tile_px / STRIDE as f64; // one tile edge in output cells
                let mut used = vec![false; peaks.len()];
                for &(class, gx, gy, _) in sample.targets.iter().filter(|t| inside(t.1, t.2)) {
                    let key = dataset.classes[class].as_str();
                    let entry = totals.entry(group(key)).or_default();
                    entry[0] += 1;
                    let pc = per_class.entry(key.to_owned()).or_default();
                    pc[0] += 1;
                    let best = peaks
                        .iter()
                        .enumerate()
                        .filter(|(i, p)| !used[*i] && p.0 == class)
                        .map(|(i, p)| (i, ((p.1 - gx).powi(2) + (p.2 - gy).powi(2)).sqrt()))
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((i, d)) = best {
                        if d <= cell {
                            used[i] = true;
                            entry[2] += 1;
                            pc[1] += 1;
                            if d <= 0.5 * cell {
                                entry[1] += 1;
                            }
                        }
                    }
                }
                for (i, p) in peaks.iter().enumerate() {
                    if inside(p.1, p.2) {
                        let entry = totals.entry(group(&dataset.classes[p.0])).or_default();
                        entry[3] += 1;
                        if used[i] {
                            entry[4] += 1;
                        }
                        per_class.entry(dataset.classes[p.0].clone()).or_default()[2] += 1;
                    }
                }
                cx += cw * 0.75;
            }
            cy += ch * 0.75;
        }
    }
    let groups: serde_json::Map<String, serde_json::Value> = totals
        .iter()
        .map(|(name, [gt, m05, m10, pred, ok])| {
            (
                name.to_string(),
                json!({"gt": gt, "recall_0.5": *m05 as f64 / (*gt).max(1) as f64,
                       "recall_1.0": *m10 as f64 / (*gt).max(1) as f64,
                       "predicted": pred, "precision_1.0": *ok as f64 / (*pred).max(1) as f64}),
            )
        })
        .collect();
    let classes: serde_json::Map<String, serde_json::Value> = per_class
        .iter()
        .map(|(name, [gt, hit, pred])| {
            (name.clone(), json!({"gt": gt, "recall_1.0": *hit as f64 / (*gt).max(1) as f64, "predicted": pred}))
        })
        .collect();
    json!({"images": names, "tile_px": tile_px, "groups": groups, "classes": classes})
}
