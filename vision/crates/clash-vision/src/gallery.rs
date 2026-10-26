//! Labelling aids: per-class reference sheets and label overlays.

use std::path::Path;

use image::{imageops, Rgb, RgbImage};
use serde_json::Value;

use crate::dataset::Dataset;

/// One sheet per class: up to 12 crops (3 tiles + sprite height around each
/// footprint centre), from the labelled screenshots. Walls are skipped.
pub fn sheets(dataset: &Dataset, out: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let cell = 96u32;
    let mut written = 0;
    for (class, key) in dataset.classes.iter().enumerate() {
        if key == "wall" {
            continue;
        }
        let mut crops = Vec::new();
        for image in &dataset.images {
            let rgb = RgbImage::from_raw(
                image.width as u32,
                image.height as u32,
                image.pixels.clone(),
            )
            .ok_or("bad image buffer")?;
            for instance in image.instances.iter().filter(|i| i.class == class) {
                if crops.len() >= 12 {
                    break;
                }
                // The footprint centre sits low on the sprite: take more above it.
                let half = (instance.size + 1.0) * image.tile_px * 0.8;
                let x0 = (instance.x - half).max(0.0) as u32;
                let y0 = (instance.y - half * 1.6).max(0.0) as u32;
                let w = ((half * 2.0) as u32).min(image.width as u32 - x0);
                let h = ((half * 2.2) as u32).min(image.height as u32 - y0);
                let piece = imageops::crop_imm(&rgb, x0, y0, w, h).to_image();
                crops.push(imageops::resize(
                    &piece,
                    cell,
                    cell,
                    imageops::FilterType::Triangle,
                ));
            }
        }
        if crops.is_empty() {
            continue;
        }
        let mut sheet = RgbImage::from_pixel(cell * 6, cell * 2, Rgb([0, 0, 0]));
        for (i, piece) in crops.iter().enumerate() {
            imageops::replace(
                &mut sheet,
                piece,
                (i as u32 % 6 * cell) as i64,
                (i as u32 / 6 * cell) as i64,
            );
        }
        sheet
            .save(out.join(format!("{key}.png")))
            .map_err(|e| e.to_string())?;
        written += 1;
    }
    Ok(written)
}

/// Draw hand labels ({"buildings": [{"key", "x", "y"}], ...}) on their image
/// with a numbered-free marker per group, for visual review.
pub fn render_labels(image: &Path, labels: &Path, out: &Path) -> Result<usize, String> {
    let mut canvas = image::open(image)
        .map_err(|e| format!("{}: {e}", image.display()))?
        .to_rgb8();
    let labels = crate::overlay::read_json(labels)?;
    let mut count = 0;
    for item in labels
        .get("buildings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = item.get("key").and_then(Value::as_str).unwrap_or("");
        let (Some(x), Some(y)) = (
            item.get("x").and_then(Value::as_f64),
            item.get("y").and_then(Value::as_f64),
        ) else {
            return Err(format!("label without numeric x/y: {item}"));
        };
        let color = match key {
            "th" => Rgb([255, 0, 255]),
            k if crate::train::DEFENSES.contains(&k) => Rgb([255, 30, 30]),
            _ => Rgb([0, 220, 255]),
        };
        let (cx, cy) = (x.round() as i64, y.round() as i64);
        for d in -8i64..=8 {
            for (px, py) in [
                (cx + d, cy),
                (cx, cy + d),
                (cx + d, cy + 1),
                (cx + 1, cy + d),
            ] {
                if px >= 0
                    && py >= 0
                    && (px as u32) < canvas.width()
                    && (py as u32) < canvas.height()
                {
                    canvas.put_pixel(px as u32, py as u32, color);
                }
            }
        }
        count += 1;
    }
    canvas
        .save(out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(count)
}
