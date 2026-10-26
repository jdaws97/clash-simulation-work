//! Draw a digitized layout's footprints over its source screenshot, for review.

use std::path::Path;

use image::{Rgb, RgbImage};
use serde_json::Value;

use crate::geometry::Grid;

pub fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Building footprint sizes in tiles, keyed by layout key (data/generated/base_rules.json).
pub fn sizes(rules: &Path) -> Result<Vec<(String, f64)>, String> {
    let rules = read_json(rules)?;
    let buildings = rules
        .get("buildings")
        .and_then(Value::as_object)
        .ok_or("base_rules.json has no buildings object")?;
    Ok(buildings
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), value.get("size")?.as_f64()?)))
        .collect())
}

fn put(image: &mut RgbImage, x: i64, y: i64, color: Rgb<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < image.width() && (y as u32) < image.height() {
        image.put_pixel(x as u32, y as u32, color);
    }
}

fn line(image: &mut RgbImage, from: (f64, f64), to: (f64, f64), color: Rgb<u8>) {
    let steps = (to.0 - from.0)
        .abs()
        .max((to.1 - from.1).abs())
        .ceil()
        .max(1.0) as usize;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = (from.0 + (to.0 - from.0) * t).round() as i64;
        let y = (from.1 + (to.1 - from.1) * t).round() as i64;
        put(image, x, y, color);
    }
}

fn diamond(image: &mut RgbImage, corners: [(f64, f64); 4], color: Rgb<u8>) {
    for i in 0..4 {
        line(image, corners[i], corners[(i + 1) % 4], color);
    }
}

fn color_for(key: &str) -> Rgb<u8> {
    match key {
        "th" => Rgb([255, 0, 255]),
        "wall" => Rgb([255, 255, 0]),
        "gm" | "ec" | "dd" | "gs" | "es" | "ds" | "bh" | "camp" | "barracks" | "dbarracks"
        | "sf" | "dsf" | "lab" | "workshop" | "pethouse" | "smith" | "herohall" | "helper"
        | "bob" | "banner" | "cc" => Rgb([0, 200, 255]),
        _ => Rgb([255, 40, 40]),
    }
}

/// Returns (buildings drawn, walls drawn, unknown keys).
pub fn draw(
    image: &Path,
    layout: &Path,
    grid: &Path,
    rules: &Path,
    out: &Path,
) -> Result<(usize, usize, Vec<String>), String> {
    let mut canvas = image::open(image)
        .map_err(|e| format!("{}: {e}", image.display()))?
        .to_rgb8();
    let layout = read_json(layout)?;
    let grid = Grid::from_json(&read_json(grid)?)?;
    let sizes = sizes(rules)?;
    let mut unknown = Vec::new();
    let mut buildings = 0;
    for building in layout
        .get("buildings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = building.get("key").and_then(Value::as_str).unwrap_or("");
        let (Some(x), Some(y)) = (
            building.get("x").and_then(Value::as_f64),
            building.get("y").and_then(Value::as_f64),
        ) else {
            return Err(format!("building without numeric x/y: {building}"));
        };
        let Some(size) = sizes.iter().find(|(name, _)| name == key).map(|(_, s)| *s) else {
            unknown.push(key.to_owned());
            continue;
        };
        let color = color_for(key);
        diamond(&mut canvas, grid.footprint(x, y, size), color);
        let (sx, sy) = grid.project(x + size / 2.0, y + size / 2.0);
        for d in -2..=2 {
            put(&mut canvas, sx as i64 + d, sy as i64, color);
            put(&mut canvas, sx as i64, sy as i64 + d, color);
        }
        buildings += 1;
    }
    let mut walls = 0;
    for wall in layout
        .get("walls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(x), Some(y)) = (
            wall.get(0).and_then(Value::as_f64),
            wall.get(1).and_then(Value::as_f64),
        ) else {
            return Err(format!("wall entry is not [x, y]: {wall}"));
        };
        diamond(&mut canvas, grid.footprint(x, y, 1.0), color_for("wall"));
        walls += 1;
    }
    // Village boundary.
    diamond(
        &mut canvas,
        grid.footprint(0.0, 0.0, 44.0),
        Rgb([255, 255, 255]),
    );
    canvas
        .save(out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok((buildings, walls, unknown))
}
