//! Score a detector on hand-reviewed real video frames (`gold.json`).
//!
//! Gold frames are incomplete (reviewers confirm what the labeller proposed),
//! so detections away from every gold building are counted as "unlabelled",
//! not as false positives. Recall and class accuracy are exact.

use std::path::Path;

use serde_json::{json, Value};

use crate::dataset::Image;
use crate::detect;
use crate::model::Detector;
use crate::overlay::read_json;

pub fn evaluate(
    model: &Detector,
    classes: &[String],
    golds: &[&Path],
    threshold: f32,
) -> Result<Value, String> {
    let wall = classes.iter().position(|c| c == "wall");
    let (mut gold_total, mut found, mut named, mut unlabelled) = (0usize, 0usize, 0usize, 0usize);
    let mut frames = Vec::new();
    for path in golds {
        let gold = read_json(path)?;
        let image_path = gold["image"].as_str().ok_or("gold without image")?;
        // Gold files written in WSL carry /mnt/c paths.
        let local = match image_path.strip_prefix("/mnt/c/") {
            Some(rest) if cfg!(windows) => format!("C:/{rest}"),
            _ => image_path.to_string(),
        };
        let rgb = image::open(&local)
            .map_err(|e| format!("{local}: {e}"))?
            .to_rgb8();
        let mask = crate::hud::load_for(Path::new(&local));
        let tile_px = gold["tile_px"].as_f64().ok_or("gold without tile_px")?;
        let image = Image {
            name: local.clone(),
            width: rgb.width() as usize,
            height: rgb.height() as usize,
            tile_px,
            village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
            grid: None,
            pixels: rgb.into_raw(),
            instances: Vec::new(),
        };
        let detections: Vec<detect::Detection> =
            detect::run(model, &image, classes.len(), 36.0 / tile_px, threshold)
                .into_iter()
                .filter(|d| {
                    Some(d.class) != wall
                        && !crate::hud::excluded(mask.as_ref(), d.x, d.y, image.width, image.height)
                })
                .collect();
        let buildings = gold["buildings"]
            .as_array()
            .ok_or("gold without buildings")?;
        let near = |d: &detect::Detection, b: &Value| {
            let (bx, by) = (
                b["x"].as_f64().unwrap_or(-1e9),
                b["y"].as_f64().unwrap_or(-1e9),
            );
            ((d.x - bx).powi(2) + (d.y - by).powi(2)).sqrt() <= tile_px
        };
        let (mut f_found, mut f_named) = (0usize, 0usize);
        for b in buildings {
            // The strongest detection within one tile of the gold centre.
            let best = detections
                .iter()
                .filter(|d| near(d, b))
                .max_by(|a, c| a.score.total_cmp(&c.score));
            if let Some(d) = best {
                f_found += 1;
                if b["key"].as_str() == Some(classes[d.class].as_str()) {
                    f_named += 1;
                }
            }
        }
        let f_unlabelled = detections
            .iter()
            .filter(|d| !buildings.iter().any(|b| near(d, b)))
            .count();
        gold_total += buildings.len();
        found += f_found;
        named += f_named;
        unlabelled += f_unlabelled;
        frames.push(
            json!({"gold": path.to_string_lossy(), "buildings": buildings.len(),
            "found": f_found, "named": f_named, "detections": detections.len(),
            "unlabelled": f_unlabelled}),
        );
    }
    let ratio = |a: usize, b: usize| a as f64 / b.max(1) as f64;
    Ok(json!({"threshold": threshold, "buildings": gold_total,
        "recall": ratio(found, gold_total), "class_accuracy_of_found": ratio(named, found),
        "unlabelled_detections": unlabelled, "frames": frames}))
}
