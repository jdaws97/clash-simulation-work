//! Camera tracking: how the view zooms and pans between video frames.
//!
//! Frames are compared at quarter resolution in grayscale. A camera change is
//! a zoom `s` about the screen centre plus a pan `d`:
//! next = c + s (prev - c) + d. Each frame is registered against an anchor
//! frame (normalised cross-correlation over pixels outside the overlay mask,
//! coarse at 1/8 then fine at 1/4 resolution, starting from the chained
//! estimate). When the match with the anchor degrades, the previous frame
//! becomes the anchor. Grids carry through the same transform.

use std::path::Path;
use std::process::Command;

use crate::geometry::Grid;

/// A grayscale frame at reduced resolution with an overlay mask.
#[derive(Clone)]
pub struct Small {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<f32>,
    /// True where the pixel is overlay (ignored).
    pub masked: Vec<bool>,
}

impl Small {
    fn half(&self) -> Small {
        let (w, h) = (self.width / 2, self.height / 2);
        let mut pixels = vec![0.0; w * h];
        let mut masked = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let at = |dx: usize, dy: usize| (2 * y + dy) * self.width + 2 * x + dx;
                let idx = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                pixels[y * w + x] = idx.iter().map(|&i| self.pixels[i]).sum::<f32>() / 4.0;
                masked[y * w + x] = idx.iter().any(|&i| self.masked[i]);
            }
        }
        Small {
            width: w,
            height: h,
            pixels,
            masked,
        }
    }

    fn sample(&self, x: f64, y: f64) -> Option<f32> {
        let (ix, iy) = (x.round() as i64, y.round() as i64);
        if ix < 0 || iy < 0 || ix >= self.width as i64 || iy >= self.height as i64 {
            return None;
        }
        let i = iy as usize * self.width + ix as usize;
        (!self.masked[i]).then_some(self.pixels[i])
    }
}

/// Camera change from one frame to another, in full-resolution pixels:
/// next = c + s (prev - c) + (dx, dy), with c the screen centre.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub s: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Motion {
    pub const IDENTITY: Motion = Motion {
        s: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    /// The camera change that undoes this one.
    pub fn inverse(self) -> Motion {
        Motion {
            s: 1.0 / self.s,
            dx: -self.dx / self.s,
            dy: -self.dy / self.s,
        }
    }

    /// `self` then `next`.
    pub fn then(self, next: Motion) -> Motion {
        // next(self(p)) = c + s2 (c + s1 (p - c) + d1 - c) + d2
        Motion {
            s: self.s * next.s,
            dx: next.s * self.dx + next.dx,
            dy: next.s * self.dy + next.dy,
        }
    }

    /// The grid as seen after this camera change; `centre` is the screen centre.
    pub fn grid(self, grid: &Grid, centre: (f64, f64)) -> Grid {
        Grid {
            cx: centre.0 + self.s * (grid.cx - centre.0) + self.dx,
            top: centre.1 + self.s * (grid.top - centre.1) + self.dy,
            a: self.s * grid.a,
            b: self.s * grid.b,
        }
    }
}

/// Decode `[start, end)` seconds at `fps` as grayscale frames of `width` x
/// `height` (already reduced), masking `mask` (full-resolution overlay,
/// reduced by the same factor).
pub fn decode(
    video: &Path,
    start: f64,
    end: f64,
    fps: f64,
    width: usize,
    height: usize,
    mask: &image::GrayImage,
) -> Result<Vec<Small>, String> {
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
            &format!("fps={fps},scale={width}:{height}:flags=area"),
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg decode {start}-{end}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let small_mask = image::imageops::resize(
        mask,
        width as u32,
        height as u32,
        image::imageops::FilterType::Triangle,
    );
    let masked: Vec<bool> = small_mask.pixels().map(|p| p[0] > 20).collect();
    Ok(output
        .stdout
        .chunks_exact(width * height)
        .map(|frame| Small {
            width,
            height,
            pixels: frame.iter().map(|&v| v as f32).collect(),
            masked: masked.clone(),
        })
        .collect())
}

/// NCC of `next` against `prev` mapped by `m` (in this level's pixels).
fn ncc(prev: &Small, next: &Small, m: Motion, stride: usize) -> f64 {
    let (cx, cy) = (prev.width as f64 / 2.0, prev.height as f64 / 2.0);
    let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0f64);
    for y in (0..prev.height).step_by(stride) {
        for x in (0..prev.width).step_by(stride) {
            let i = y * prev.width + x;
            if prev.masked[i] {
                continue;
            }
            let (nx, ny) = (
                cx + m.s * (x as f64 - cx) + m.dx,
                cy + m.s * (y as f64 - cy) + m.dy,
            );
            let Some(b) = next.sample(nx, ny) else {
                continue;
            };
            let a = prev.pixels[i] as f64;
            let b = b as f64;
            sa += a;
            sb += b;
            saa += a * a;
            sbb += b * b;
            sab += a * b;
            n += 1.0;
        }
    }
    // Too little overlap to trust.
    if n < (prev.width * prev.height / (stride * stride)) as f64 * 0.3 {
        return -1.0;
    }
    let cov = sab / n - sa / n * sb / n;
    let va = saa / n - (sa / n).powi(2);
    let vb = sbb / n - (sb / n).powi(2);
    cov / (va * vb).sqrt().max(1e-6)
}

/// Best motion near `guess` (full-resolution pixels; `scale` = full / this
/// level), searching zoom within `ds` in `s_steps` steps and pan within `dp`
/// level pixels.
#[allow(clippy::too_many_arguments)]
fn search(
    prev: &Small,
    next: &Small,
    guess: Motion,
    scale: f64,
    ds: f64,
    s_steps: i32,
    dp: i32,
    stride: usize,
) -> (Motion, f64) {
    let mut best = (guess, f64::MIN);
    for k in -s_steps..=s_steps {
        let s = guess.s * (1.0 + ds * k as f64 / s_steps.max(1) as f64);
        for oy in -dp..=dp {
            for ox in -dp..=dp {
                let m = Motion {
                    s,
                    dx: guess.dx / scale + ox as f64,
                    dy: guess.dy / scale + oy as f64,
                };
                let score = ncc(prev, next, m, stride);
                if score > best.1 {
                    best = (
                        Motion {
                            s,
                            dx: m.dx * scale,
                            dy: m.dy * scale,
                        },
                        score,
                    );
                }
            }
        }
    }
    best
}

/// Register `next` against `prev` (both at 1/`factor` of full resolution),
/// starting from `guess`: coarse at half this resolution, then fine.
pub fn register(prev: &Small, next: &Small, guess: Motion, factor: f64) -> (Motion, f64) {
    let (p2, n2) = (prev.half(), next.half());
    let (coarse, _) = search(&p2, &n2, guess, factor * 2.0, 0.06, 6, 10, 2);
    search(prev, next, coarse, factor, 0.01, 2, 2, 1)
}

/// Track the camera through `frames` (at 1/`factor` resolution) from frame 0.
/// Returns, per frame, the motion from frame 0 and the match score.
pub fn track(frames: &[Small], factor: f64) -> Vec<(Motion, f64)> {
    let mut out = vec![(Motion::IDENTITY, 1.0)];
    let mut anchor = 0usize;
    let mut anchor_motion = Motion::IDENTITY; // frame 0 -> anchor
    let mut last = Motion::IDENTITY; // anchor -> previous frame
    for i in 1..frames.len() {
        let (m, score) = register(&frames[anchor], &frames[i], last, factor);
        let (m, score) = if score < 0.6 && anchor != i - 1 {
            // Lost the anchor: the previous frame becomes it.
            anchor_motion = anchor_motion.then(last);
            anchor = i - 1;
            register(&frames[anchor], &frames[i], Motion::IDENTITY, factor)
        } else {
            (m, score)
        };
        last = m;
        out.push((anchor_motion.then(m), score));
    }
    out
}
