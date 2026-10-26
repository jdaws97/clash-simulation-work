//! Training samples: random zoomed crops of labelled base screenshots.
//!
//! Patman's attack videos show part of the base zoomed in (about 35-40 px per
//! tile at 1280 px wide), so crops at random zoom and position from the
//! digitized overview screenshots reproduce that view with real game art and
//! exact labels. Targets are footprint centres in output-grid coordinates.

use std::path::Path;

use serde_json::Value;

use crate::overlay::read_json;

/// Output stride of the detector relative to its input.
pub const STRIDE: usize = 4;

pub struct Instance {
    pub class: usize,
    /// Footprint centre in source-image pixels.
    pub x: f64,
    pub y: f64,
    /// Footprint size in tiles.
    pub size: f64,
}

pub struct Image {
    pub name: String,
    pub width: usize,
    pub height: usize,
    /// Interleaved RGB.
    pub pixels: Vec<u8>,
    /// Pixels per tile edge (length of one tile side on screen).
    pub tile_px: f64,
    /// Village bounding box in source pixels: x0, y0, x1, y1.
    pub village: [f64; 4],
    /// Isometric grid of a labelled screenshot (None for unlabelled frames).
    pub grid: Option<crate::geometry::Grid>,
    pub instances: Vec<Instance>,
}

pub struct Dataset {
    pub classes: Vec<String>,
    pub images: Vec<Image>,
}

/// One training example: CHW image in [0, 1] and its instances in output cells.
pub struct Sample {
    pub image: Vec<f32>,
    pub targets: Vec<(usize, f64, f64, f64)>,
}

/// Small deterministic generator (xorshift64*), so runs are reproducible.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

fn number(value: &Value, key: &str) -> Result<f64, String> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("label field {key} missing"))
}

impl Dataset {
    /// Loads the label file from `clash-vision labels`. `classes` fixes the class
    /// order (from a model config); `None` derives it from the labels.
    pub fn load(labels: &Path, classes: Option<Vec<String>>) -> Result<Self, String> {
        let labels = read_json(labels)?;
        let records = labels
            .get("records")
            .and_then(Value::as_array)
            .ok_or("labels file has no records")?;
        let mut classes = classes.unwrap_or_default();
        let derive = classes.is_empty();
        if derive {
            for record in records {
                for item in ["buildings", "walls"].iter().flat_map(|k| {
                    record
                        .get(*k)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                }) {
                    let key = item.get("key").and_then(Value::as_str).unwrap_or("");
                    if !classes.iter().any(|c| c == key) {
                        classes.push(key.to_owned());
                    }
                }
            }
            classes.sort();
        }
        let mut images = Vec::new();
        for record in records {
            let name = record
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let path = record
                .get("image")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{name}: no image path"))?;
            let rgb = image::open(path)
                .map_err(|e| format!("{path}: {e}"))?
                .to_rgb8();
            let grid = record
                .get("grid")
                .ok_or_else(|| format!("{name}: no grid"))?;
            let (cx, top, a, b) = (
                number(grid, "cx")?,
                number(grid, "top")?,
                number(grid, "a")?,
                number(grid, "b")?,
            );
            let mut instances = Vec::new();
            for item in ["buildings", "walls"].iter().flat_map(|k| {
                record
                    .get(*k)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            }) {
                let key = item.get("key").and_then(Value::as_str).unwrap_or("");
                let Some(class) = classes.iter().position(|c| c == key) else {
                    continue;
                };
                let center = item
                    .get("center")
                    .and_then(Value::as_array)
                    .ok_or_else(|| format!("{name}: instance without centre"))?;
                instances.push(Instance {
                    class,
                    x: center.first().and_then(Value::as_f64).unwrap_or(0.0),
                    y: center.get(1).and_then(Value::as_f64).unwrap_or(0.0),
                    size: number(item, "size")?,
                });
            }
            images.push(Image {
                name,
                width: rgb.width() as usize,
                height: rgb.height() as usize,
                pixels: rgb.into_raw(),
                tile_px: number(record, "tile_px")?,
                // The 44x44 village diamond's extreme points.
                village: [cx - 44.0 * a, top, cx + 44.0 * a, top + 88.0 * b],
                grid: Some(crate::geometry::Grid { cx, top, a, b }),
                instances,
            });
        }
        Ok(Self { classes, images })
    }
}

fn bilinear(image: &Image, x: f64, y: f64, channel: usize) -> f32 {
    let x = x.clamp(0.0, (image.width - 1) as f64);
    let y = y.clamp(0.0, (image.height - 1) as f64);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = (
        (x0 + 1).min(image.width - 1),
        (y0 + 1).min(image.height - 1),
    );
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let at = |xx: usize, yy: usize| image.pixels[(yy * image.width + xx) * 3 + channel] as f32;
    let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    (top * (1.0 - fy) + bottom * fy) / 255.0
}

/// Crop `image` so one tile spans `tile_px` output pixels, centred at (cx, cy)
/// in source pixels. Returns CHW pixels and the targets in output cells.
pub fn crop(image: &Image, width: usize, height: usize, tile_px: f64, cx: f64, cy: f64) -> Sample {
    let scale = tile_px / image.tile_px; // output px per source px
    let x0 = cx - width as f64 / scale / 2.0;
    let y0 = cy - height as f64 / scale / 2.0;
    let mut pixels = vec![0.0f32; 3 * width * height];
    for y in 0..height {
        for x in 0..width {
            let sx = x0 + (x as f64 + 0.5) / scale - 0.5;
            let sy = y0 + (y as f64 + 0.5) / scale - 0.5;
            for c in 0..3 {
                pixels[(c * height + y) * width + x] = bilinear(image, sx, sy, c);
            }
        }
    }
    let mut targets = Vec::new();
    for instance in &image.instances {
        let ox = (instance.x - x0) * scale / STRIDE as f64;
        let oy = (instance.y - y0) * scale / STRIDE as f64;
        if ox >= 0.0 && oy >= 0.0 && ox < (width / STRIDE) as f64 && oy < (height / STRIDE) as f64 {
            // Footprint width in output cells: a diamond s tiles wide spans
            // about 1.6 * s tile edges horizontally.
            let extent = instance.size * tile_px * 1.6 / STRIDE as f64;
            targets.push((instance.class, ox, oy, extent));
        }
    }
    Sample {
        image: pixels,
        targets,
    }
}

/// A random training crop with photometric jitter.
pub fn random_sample(
    dataset: &Dataset,
    train: &[usize],
    width: usize,
    height: usize,
    rng: &mut Rng,
) -> Sample {
    let image = &dataset.images[train[rng.below(train.len())]];
    let tile_px = rng.range(24.0, 52.0);
    let [vx0, vy0, vx1, vy1] = image.village;
    let cx = rng.range(vx0 + (vx1 - vx0) * 0.15, vx1 - (vx1 - vx0) * 0.15);
    let cy = rng.range(vy0 + (vy1 - vy0) * 0.15, vy1 - (vy1 - vy0) * 0.15);
    let mut sample = crop(image, width, height, tile_px, cx, cy);
    let gain = rng.range(0.8, 1.2) as f32;
    let bias = rng.range(-0.06, 0.06) as f32;
    let tint = [
        rng.range(0.92, 1.08) as f32,
        rng.range(0.92, 1.08) as f32,
        rng.range(0.92, 1.08) as f32,
    ];
    let plane = width * height;
    for (i, value) in sample.image.iter_mut().enumerate() {
        let noise = (rng.unit() as f32 - 0.5) * 0.04;
        *value = (*value * gain * tint[i / plane] + bias + noise).clamp(0.0, 1.0);
    }
    sample
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Image {
        Image {
            name: "t".into(),
            width: 200,
            height: 100,
            pixels: (0..200 * 100 * 3).map(|i| (i % 251) as u8).collect(),
            tile_px: 20.0,
            village: [0.0, 0.0, 200.0, 100.0],
            grid: None,
            instances: vec![Instance {
                class: 3,
                x: 120.0,
                y: 50.0,
                size: 3.0,
            }],
        }
    }

    #[test]
    fn crop_maps_centres_through_zoom() {
        // Same zoom, crop centred on (100, 50): the instance is 20 px right of centre.
        let sample = crop(&image(), 64, 32, 20.0, 100.0, 50.0);
        let (class, ox, oy, _) = sample.targets[0];
        assert_eq!(class, 3);
        assert!((ox - (32.0 + 20.0) / 4.0).abs() < 1e-9);
        assert!((oy - 16.0 / 4.0).abs() < 1e-9);
        // 1.5x zoom scales the offset from the crop centre by 1.5.
        let sample = crop(&image(), 64, 32, 30.0, 100.0, 50.0);
        assert!((sample.targets[0].1 - (32.0 + 30.0) / 4.0).abs() < 1e-9);
    }

    #[test]
    fn crop_drops_instances_outside() {
        let sample = crop(&image(), 16, 16, 20.0, 20.0, 50.0);
        assert!(sample.targets.is_empty());
    }
}
