//! Run the detector over a whole image and draw what it found.

use std::path::Path;

use burn::prelude::*;
use image::{Rgb, RgbImage};
use serde_json::{json, Value};

use crate::dataset::{crop, Image, STRIDE};
use crate::model::Detector;
use crate::train::{decode, DEFENSES};

pub struct Detection {
    pub class: usize,
    /// Centre in source-image pixels.
    pub x: f64,
    pub y: f64,
    pub score: f32,
}

/// Tiled inference over the full image. `zoom` rescales the image first
/// (output px per source px); detections from overlapping tiles are merged.
pub fn run(
    model: &Detector,
    image: &Image,
    classes: usize,
    zoom: f64,
    threshold: f32,
) -> Vec<Detection> {
    let device = Device::cuda(0);
    let (width, height) = (512usize, 288usize);
    let (ow, oh) = (width / STRIDE, height / STRIDE);
    let tile_px = image.tile_px * zoom;
    let (cw, ch) = (width as f64 / zoom, height as f64 / zoom);
    let margin = 6.0; // output cells ignored at tile edges, covered by overlap
    let mut found: Vec<Detection> = Vec::new();
    let mut cy = ch / 2.0 - ch * 0.1;
    while cy - ch / 2.0 < image.height as f64 {
        let mut cx = cw / 2.0 - cw * 0.1;
        while cx - cw / 2.0 < image.width as f64 {
            let sample = crop(image, width, height, tile_px, cx, cy);
            let x = Tensor::<1>::from_floats(sample.image.as_slice(), &device)
                .reshape([1, 3, height, width]);
            let (heat, off) = model.forward(x);
            let heat: Vec<f32> = heat.into_data().try_to_vec::<f32>().unwrap_or_default();
            let off: Vec<f32> = off.into_data().try_to_vec::<f32>().unwrap_or_default();
            let (x0, y0) = (cx - cw / 2.0, cy - ch / 2.0);
            for (class, px, py, score) in decode(&heat, &off, classes, oh, ow, threshold) {
                if px < margin || py < margin || px > ow as f64 - margin || py > oh as f64 - margin
                {
                    continue;
                }
                let (sx, sy) = (
                    x0 + px * STRIDE as f64 / zoom,
                    y0 + py * STRIDE as f64 / zoom,
                );
                // Merge with an existing same-class detection within half a tile.
                let near = found.iter_mut().find(|d| {
                    d.class == class
                        && ((d.x - sx).powi(2) + (d.y - sy).powi(2)).sqrt() < image.tile_px * 0.5
                });
                match near {
                    Some(d) if d.score >= score => {}
                    Some(d) => {
                        *d = Detection {
                            class,
                            x: sx,
                            y: sy,
                            score,
                        }
                    }
                    None => found.push(Detection {
                        class,
                        x: sx,
                        y: sy,
                        score,
                    }),
                }
            }
            cx += cw * 0.8;
        }
        cy += ch * 0.8;
    }
    found
}

fn mark(canvas: &mut RgbImage, x: f64, y: f64, radius: i64, color: Rgb<u8>, cross: bool) {
    let (cx, cy) = (x.round() as i64, y.round() as i64);
    for d in -radius..=radius {
        let points = if cross {
            vec![(cx + d, cy), (cx, cy + d)]
        } else {
            vec![
                (cx + d, cy - radius),
                (cx + d, cy + radius),
                (cx - radius, cy + d),
                (cx + radius, cy + d),
            ]
        };
        for (px, py) in points {
            if px >= 0 && py >= 0 && (px as u32) < canvas.width() && (py as u32) < canvas.height() {
                canvas.put_pixel(px as u32, py as u32, color);
            }
        }
    }
}

/// Draw detections (squares) and, when known, ground truth (crosses).
/// Red: defense, cyan: other building, yellow: wall, magenta: Town Hall.
pub fn draw(
    image: &Image,
    classes: &[String],
    found: &[Detection],
    out: &Path,
) -> Result<Value, String> {
    let mut canvas = RgbImage::from_raw(
        image.width as u32,
        image.height as u32,
        image.pixels.clone(),
    )
    .ok_or("bad image buffer")?;
    let color = |key: &str| match key {
        "th" => Rgb([255, 0, 255]),
        "wall" => Rgb([255, 255, 0]),
        k if DEFENSES.contains(&k) => Rgb([255, 30, 30]),
        _ => Rgb([0, 220, 255]),
    };
    for instance in &image.instances {
        mark(
            &mut canvas,
            instance.x,
            instance.y,
            4,
            color(&classes[instance.class]),
            true,
        );
    }
    for d in found {
        let key = classes[d.class].as_str();
        let radius = if key == "wall" { 3 } else { 7 };
        mark(&mut canvas, d.x, d.y, radius, color(key), false);
    }
    canvas
        .save(out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(json!(found
        .iter()
        .map(|d| json!({"key": classes[d.class], "x": d.x, "y": d.y, "score": d.score}))
        .collect::<Vec<_>>()))
}
