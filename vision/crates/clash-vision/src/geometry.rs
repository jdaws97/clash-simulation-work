//! Isometric village grid: village tile coordinates <-> screen pixels.
//!
//! Matches the digitizer's convention: a grid point (x, y) in village tiles
//! (0..=44) maps to screen_x = cx + (x - y) * a, screen_y = top + (x + y) * b.
//! A building recorded at (x, y) with size s covers [x, x+s] x [y, y+s].

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub cx: f64,
    pub top: f64,
    pub a: f64,
    pub b: f64,
}

impl Grid {
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let field = |name: &str| {
            value
                .get(name)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("grid field {name} missing or not a number"))
        };
        Ok(Self {
            cx: field("cx")?,
            top: field("top")?,
            a: field("a")?,
            b: field("b")?,
        })
    }

    pub fn project(&self, x: f64, y: f64) -> (f64, f64) {
        (self.cx + (x - y) * self.a, self.top + (x + y) * self.b)
    }

    /// Inverse of `project`. Used by grid fitting from detections (V2).
    #[allow(dead_code)]
    pub fn unproject(&self, sx: f64, sy: f64) -> (f64, f64) {
        let u = (sx - self.cx) / self.a; // x - y
        let v = (sy - self.top) / self.b; // x + y
        ((u + v) / 2.0, (v - u) / 2.0)
    }

    /// Screen corners of the footprint [x, x+s] x [y, y+s]: top, right, bottom, left.
    pub fn footprint(&self, x: f64, y: f64, size: f64) -> [(f64, f64); 4] {
        [
            self.project(x, y),
            self.project(x + size, y),
            self.project(x + size, y + size),
            self.project(x, y + size),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_and_unproject_round_trip() {
        let grid = Grid {
            cx: 965.4,
            top: 73.9,
            a: 16.17,
            b: 12.13,
        };
        let (sx, sy) = grid.project(17.0, 21.5);
        let (x, y) = grid.unproject(sx, sy);
        assert!((x - 17.0).abs() < 1e-9 && (y - 21.5).abs() < 1e-9);
        // The top corner of the village is the grid origin.
        assert_eq!(grid.project(0.0, 0.0), (965.4, 73.9));
    }
}
