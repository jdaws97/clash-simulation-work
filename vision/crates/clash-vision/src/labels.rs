//! Real training labels: project digitized layouts onto their screenshots.
//!
//! One record per screenshot: the image path, its isometric grid, the screen
//! scale (pixels per tile edge along x), and every building and wall with
//! its tile anchor, footprint polygon, footprint centre and bounding box.
//! Footprint centres are the detection targets; sprite art rises above them.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::geometry::Grid;
use crate::overlay::{read_json, sizes};

/// One screenshot with its digitized layout and grid.
pub struct Source {
    pub name: String,
    pub image: PathBuf,
    pub layout: PathBuf,
    pub grid: PathBuf,
}

fn instance(grid: &Grid, key: &str, x: f64, y: f64, size: f64) -> Value {
    let corners = grid.footprint(x, y, size);
    let (cx, cy) = grid.project(x + size / 2.0, y + size / 2.0);
    let xs = corners.iter().map(|c| c.0);
    let ys = corners.iter().map(|c| c.1);
    let (x0, x1) = (
        xs.clone().fold(f64::MAX, f64::min),
        xs.fold(f64::MIN, f64::max),
    );
    let (y0, y1) = (
        ys.clone().fold(f64::MAX, f64::min),
        ys.fold(f64::MIN, f64::max),
    );
    json!({
        "key": key,
        "tile": [x, y],
        "size": size,
        "center": [cx, cy],
        "footprint": corners.iter().map(|c| [c.0, c.1]).collect::<Vec<_>>(),
        "box": [x0, y0, x1, y1],
    })
}

/// `offset` (dx, dy) in tiles corrects a screenshot's grid: positive dy means
/// its labels sat too high (see `sprites::calibrate`).
pub fn record(source: &Source, rules: &Path, offset: (f64, f64)) -> Result<Value, String> {
    let layout = read_json(&source.layout)?;
    let mut grid = Grid::from_json(&read_json(&source.grid)?)?;
    let tile = (grid.a * grid.a + grid.b * grid.b).sqrt();
    grid.cx -= offset.0 * tile;
    grid.top += offset.1 * tile;
    let sizes = sizes(rules)?;
    let (width, height) = image::image_dimensions(&source.image)
        .map_err(|e| format!("{}: {e}", source.image.display()))?;
    let mut buildings = Vec::new();
    for building in layout
        .get("buildings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = building
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{}: building without key", source.name))?;
        let (Some(x), Some(y)) = (
            building.get("x").and_then(Value::as_f64),
            building.get("y").and_then(Value::as_f64),
        ) else {
            return Err(format!("{}: building without numeric x/y", source.name));
        };
        let size = sizes
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, s)| *s)
            .ok_or_else(|| format!("{}: unknown building key {key}", source.name))?;
        buildings.push(instance(&grid, key, x, y, size));
    }
    let mut walls = Vec::new();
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
            return Err(format!("{}: wall entry is not [x, y]", source.name));
        };
        walls.push(instance(&grid, "wall", x, y, 1.0));
    }
    let town_hall = layout.get("town_hall").cloned().unwrap_or(Value::Null);
    Ok(json!({
        "name": source.name,
        "image": source.image.to_string_lossy(),
        "width": width,
        "height": height,
        "grid": {"cx": grid.cx, "top": grid.top, "a": grid.a, "b": grid.b},
        "tile_px": (grid.a * grid.a + grid.b * grid.b).sqrt(),
        "town_hall": town_hall,
        "buildings": buildings,
        "walls": walls,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_centre_is_footprint_centre() {
        let grid = Grid {
            cx: 100.0,
            top: 10.0,
            a: 10.0,
            b: 7.5,
        };
        let value = instance(&grid, "th", 17.0, 17.0, 4.0);
        let center = value["center"].as_array().unwrap();
        // Centre of [17,21]x[17,21] is grid point (19,19).
        assert_eq!(center[0].as_f64(), Some(100.0));
        assert_eq!(center[1].as_f64(), Some(10.0 + 38.0 * 7.5));
        // The box spans the left and right corners horizontally.
        let bbox = value["box"].as_array().unwrap();
        assert_eq!(bbox[0].as_f64(), Some(100.0 - 4.0 * 10.0));
        assert_eq!(bbox[2].as_f64(), Some(100.0 + 4.0 * 10.0));
    }
}
