//! Single frames from a video file through `ffmpeg` (input-side seek, which
//! decodes from the previous keyframe, so the frame is exact).

use std::path::Path;
use std::process::Command;

use image::RgbImage;

/// The frame shown at `t` seconds, as RGB.
pub fn frame_at(video: &Path, t: f64, width: u32, height: u32) -> Result<RgbImage, String> {
    let output = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-ss",
            &format!("{t:.3}"),
            "-i",
        ])
        .arg(video)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-s", &format!("{width}x{height}"), "-"])
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg at {t}s: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    RgbImage::from_raw(width, height, output.stdout)
        .ok_or_else(|| format!("ffmpeg at {t}s: short frame"))
}
