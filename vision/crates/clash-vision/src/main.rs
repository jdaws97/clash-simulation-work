//! clash-vision: trained detectors for attack-video frames (see docs/VISION_PLAN.md).

mod dataset;
mod geometry;
mod labels;
mod model;
mod overlay;
mod smoke;
mod train;

use std::path::{Path, PathBuf};

/// The 14 digitized screenshots under a repository root.
fn real_sources(root: &Path) -> Result<Vec<labels::Source>, String> {
    let mut sources = Vec::new();
    let ranked = root.join("local/digitize/ranked-bases-2026-10-24");
    for n in 1..=10 {
        let name = format!("rb{n:02}");
        // The pinned reference file names its source screenshot.
        let reference = root.join(format!(
            "data/source/reference-bases/ranked-2026-10-24/{name}.json"
        ));
        let text = std::fs::read_to_string(&reference)
            .map_err(|e| format!("{}: {e}", reference.display()))?;
        let start = text
            .find("Screenshot 2026-10-")
            .ok_or_else(|| format!("{name}: no source screenshot named"))?;
        let end = start
            + text[start..]
                .find(".png")
                .ok_or_else(|| format!("{name}: bad screenshot name"))?
            + 4;
        sources.push(labels::Source {
            image: ranked.join(&text[start..end]),
            layout: ranked.join(&name).join("layout.json"),
            grid: ranked.join(&name).join("grid.json"),
            name,
        });
    }
    let th18 = root.join("local/digitize/ranked-bases-2026-10-25-th18");
    for name in ["t18a", "t18b", "t18c", "t18d"] {
        let image = std::fs::read_dir(&th18)
            .map_err(|e| format!("{}: {e}", th18.display()))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                file.starts_with(&format!("{name}-")) && file.ends_with(".png")
            })
            .ok_or_else(|| format!("{name}: screenshot not found"))?;
        sources.push(labels::Source {
            image,
            layout: th18.join(name).join("layout.json"),
            grid: th18.join(name).join("grid.json"),
            name: name.to_owned(),
        });
    }
    Ok(sources)
}

fn flag(args: &[String], name: &str) -> Result<PathBuf, String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .ok_or_else(|| format!("missing {name} PATH"))
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("smoke") => smoke::run(args.get(1).map(String::as_str).unwrap_or("gpu")),
        Some("overlay") => {
            let (buildings, walls, unknown) = overlay::draw(
                &flag(args, "--image")?,
                &flag(args, "--layout")?,
                &flag(args, "--grid")?,
                &flag(args, "--rules")?,
                &flag(args, "--out")?,
            )?;
            println!("overlay: {buildings} buildings, {walls} walls, unknown keys {unknown:?}");
            Ok(())
        }
        Some("train") => {
            let value = |name: &str, default: &str| -> String {
                args.iter()
                    .position(|arg| arg == name)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
                    .unwrap_or_else(|| default.to_owned())
            };
            let number = |name: &str, default: &str| -> Result<usize, String> {
                value(name, default)
                    .parse()
                    .map_err(|_| format!("{name} must be an integer"))
            };
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, None)?;
            let holdout: Vec<String> = value("--holdout", "rb10,t18d")
                .split(',')
                .map(str::to_owned)
                .collect();
            let config = train::Config {
                steps: number("--steps", "6000")?,
                batch: number("--batch", "16")?,
                width: number("--width", "384")?,
                height: number("--height", "256")?,
                lr: value("--lr", "0.001")
                    .parse()
                    .map_err(|_| "--lr must be a number")?,
                seed: number("--seed", "1")? as u64,
            };
            let out = flag(args, "--out")?;
            println!(
                "classes {} ({}), train images {}, holdout {:?}",
                dataset.classes.len(),
                dataset.classes.join(","),
                dataset.images.len() - holdout.len(),
                holdout
            );
            let model = train::train(&dataset, &holdout, &config, &out)?;
            let mut report = serde_json::Map::new();
            for tile_px in [28.0, 36.0, 44.0] {
                let result = train::evaluate(&model, &dataset, &holdout, tile_px);
                println!("eval at {tile_px} px/tile: {}", result["groups"]);
                report.insert(format!("tile_px_{tile_px}"), result);
            }
            std::fs::write(
                out.with_extension("eval.json"),
                serde_json::Value::Object(report).to_string(),
            )
            .map_err(|e| e.to_string())
        }
        Some("samples") => {
            // Render random training crops with their target centres, for review.
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, None)?;
            let out = flag(args, "--out")?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let train: Vec<usize> = (0..dataset.images.len()).collect();
            let mut rng = dataset::Rng::new(7);
            let (w, h) = (384usize, 256usize);
            for n in 0..8 {
                let sample = dataset::random_sample(&dataset, &train, w, h, &mut rng);
                let mut canvas = image::RgbImage::new(w as u32, h as u32);
                for y in 0..h {
                    for x in 0..w {
                        let px = |c: usize| (sample.image[(c * h + y) * w + x] * 255.0) as u8;
                        canvas.put_pixel(x as u32, y as u32, image::Rgb([px(0), px(1), px(2)]));
                    }
                }
                for &(class, ox, oy, _) in &sample.targets {
                    let color = if dataset.classes[class] == "wall" {
                        image::Rgb([255, 255, 0])
                    } else {
                        image::Rgb([255, 0, 255])
                    };
                    let (cx, cy) = ((ox * 4.0) as i64, (oy * 4.0) as i64);
                    for d in -3i64..=3 {
                        for (x, y) in [(cx + d, cy), (cx, cy + d)] {
                            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                                canvas.put_pixel(x as u32, y as u32, color);
                            }
                        }
                    }
                }
                canvas
                    .save(out.join(format!("sample-{n}.png")))
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Some("labels") => {
            let root = flag(args, "--root")?;
            let out = flag(args, "--out")?;
            let rules = root.join("data/generated/base_rules.json");
            let mut records = Vec::new();
            for source in real_sources(&root)? {
                let record = labels::record(&source, &rules)?;
                println!(
                    "{}: {} buildings, {} walls, {:.1} px/tile",
                    source.name,
                    record["buildings"].as_array().map_or(0, Vec::len),
                    record["walls"].as_array().map_or(0, Vec::len),
                    record["tile_px"].as_f64().unwrap_or(0.0)
                );
                records.push(record);
            }
            let text = serde_json::to_string(&serde_json::json!({
                "schema": "clash-vision-labels-v1",
                "convention": "footprint centre = grid point (x+s/2, y+s/2); screen = (cx+(x-y)a, top+(x+y)b)",
                "records": records,
            }))
            .map_err(|e| e.to_string())?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))
        }
        _ => Err(
            "usage: clash-vision smoke [gpu|cpu] | labels --root REPO --out FILE | \
                  overlay --image P --layout P --grid P --rules P --out P"
                .to_owned(),
        ),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Exit directly: Burn 0.22.1 CUDA worker threads panic if the context is
    // torn down by normal shutdown after the work has finished.
    match run(&args) {
        Ok(()) => std::process::exit(0),
        Err(error) => {
            eprintln!("clash-vision: {error}");
            std::process::exit(1);
        }
    }
}
