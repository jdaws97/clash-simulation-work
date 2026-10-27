//! clash-vision: trained detectors for attack-video frames (see docs/VISION_PLAN.md).

mod assist;
mod candidates;
mod dataset;
mod detect;
mod gallery;
mod geometry;
mod labels;
mod model;
mod overlay;
mod smoke;
mod sprites;
mod synth;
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

/// Evaluate the held-out images at three zoom levels; print a summary and save JSON.
fn evaluate_report(
    model: &model::Detector,
    dataset: &dataset::Dataset,
    holdout: &[String],
    weights: &Path,
) -> Result<(), String> {
    let mut report = serde_json::Map::new();
    for tile_px in [28.0, 36.0, 44.0] {
        let result = train::evaluate(model, dataset, holdout, tile_px);
        for row in result["by_threshold"].as_array().into_iter().flatten() {
            println!("{tile_px} px/tile, threshold {}:", row["threshold"]);
            for (name, g) in row["groups"].as_object().into_iter().flatten() {
                println!(
                    "  {name:9} gt {:4} recall@1 {:.3} located-any {:.3} precision {:.3}",
                    g["gt"],
                    g["recall_1.0"].as_f64().unwrap_or(0.0),
                    g["located_any_class_1.0"].as_f64().unwrap_or(0.0),
                    g["precision_1.0"].as_f64().unwrap_or(0.0)
                );
            }
        }
        if tile_px == 36.0 {
            println!(
                "  top confusions at 0.3: {}",
                result["by_threshold"][0]["top_confusions"]
            );
        }
        report.insert(format!("tile_px_{tile_px}"), result);
    }
    std::fs::write(
        weights.with_extension("eval.json"),
        serde_json::Value::Object(report).to_string(),
    )
    .map_err(|e| e.to_string())
}

/// Optional sprite bank: --sprites DIR --calibration FILE --rules FILE.
fn sprite_bank(args: &[String], dataset: &dataset::Dataset) -> Result<Option<synth::Bank>, String> {
    if !args.iter().any(|a| a == "--sprites") {
        return Ok(None);
    }
    synth::Bank::load(
        &flag(args, "--sprites")?,
        &flag(args, "--calibration")?,
        dataset,
        &flag(args, "--rules")?,
    )
    .map(Some)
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
            let bank = sprite_bank(args, &dataset)?;
            if let Some(bank) = &bank {
                println!("sprite bank: {} sprites", bank.entries.len());
            }
            let model = train::train(&dataset, &holdout, &config, bank.as_ref(), &out)?;
            evaluate_report(&model, &dataset, &holdout, &out)
        }
        Some("detect") => {
            // Either a labelled screenshot (--labels L --name N, draws ground truth)
            // or any image with its approximate native scale (--tile-px T).
            let weights = flag(args, "--weights")?;
            let (model, classes) = train::load(&weights)?;
            let value = |name: &str| {
                args.iter()
                    .position(|arg| arg == name)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            };
            let threshold: f32 = value("--threshold")
                .unwrap_or_else(|| "0.3".into())
                .parse()
                .map_err(|_| "--threshold must be a number")?;
            let image = match value("--name") {
                Some(name) => {
                    let dataset =
                        dataset::Dataset::load(&flag(args, "--labels")?, Some(classes.clone()))?;
                    dataset
                        .images
                        .into_iter()
                        .find(|i| i.name == name)
                        .ok_or_else(|| format!("no labelled image {name}"))?
                }
                None => {
                    let path = flag(args, "--image")?;
                    let rgb = image::open(&path)
                        .map_err(|e| format!("{}: {e}", path.display()))?
                        .to_rgb8();
                    let tile_px: f64 = value("--tile-px")
                        .ok_or("--tile-px is required for an unlabelled image")?
                        .parse()
                        .map_err(|_| "--tile-px must be a number")?;
                    dataset::Image {
                        name: path.to_string_lossy().into_owned(),
                        width: rgb.width() as usize,
                        height: rgb.height() as usize,
                        tile_px,
                        village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
                        grid: None,
                        pixels: rgb.into_raw(),
                        instances: Vec::new(),
                    }
                }
            };
            // Run at 36 px per tile, the middle of the training range.
            let zoom = 36.0 / image.tile_px;
            let found = detect::run(&model, &image, classes.len(), zoom, threshold);
            let out = flag(args, "--out")?;
            let list = detect::draw(&image, &classes, &found, &out)?;
            println!("{} detections", found.len());
            std::fs::write(out.with_extension("json"), list.to_string()).map_err(|e| e.to_string())
        }
        Some("candidates") => {
            // Crops of class-agnostic building peaks in Patman keyframes, clustered.
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let root = flag(args, "--root")?;
            let ids =
                std::fs::read_to_string(root.join("local/evidence/web-videos/patman-th16.tsv"))
                    .map_err(|e| e.to_string())?;
            let mut frames = Vec::new();
            for id in ids.lines().filter_map(|l| l.split('\t').next()) {
                let dir = root.join("local/web-videos").join(id);
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                let mut paths: Vec<_> = entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.to_string_lossy().ends_with("-keyframe.jpg"))
                    .collect();
                paths.sort();
                for path in paths {
                    let stem = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .replace("-keyframe", "");
                    frames.push((format!("{id}-{stem}"), path));
                }
            }
            let out = flag(args, "--out")?;
            let found = candidates::extract(&model, &classes, &frames, 37.0, 0.2, &out)?;
            let assign = candidates::cluster(&found, 160, 11);
            let summary = candidates::write_sheets(&found, &assign, &out)?;
            println!(
                "{} frames, {} candidates, {} clusters",
                frames.len(),
                found.len(),
                summary["clusters"].as_array().map_or(0, Vec::len)
            );
            Ok(())
        }
        Some("wall-offsets") => {
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, None)?;
            let report = sprites::wall_offsets(&dataset, &flag(args, "--sprites")?, 35.3)?;
            let out = flag(args, "--out")?;
            std::fs::write(&out, report.to_string()).map_err(|e| format!("{}: {e}", out.display()))
        }
        Some("calibrate") => {
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, None)?;
            let report = sprites::calibrate(&dataset, &flag(args, "--sprites")?, 2)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&report["images"]).unwrap_or_default()
            );
            println!("residual {}", report["residual_rms_tiles"]);
            let out = flag(args, "--out")?;
            std::fs::write(&out, report.to_string()).map_err(|e| format!("{}: {e}", out.display()))
        }
        Some("assist") => {
            // Sprite-assisted labels for one real frame: candidates from the
            // detector, type/level/centre from sprite matching, review sheet.
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let shell = dataset::Dataset {
                classes: classes.clone(),
                images: Vec::new(),
            };
            let bank = sprite_bank(args, &shell)?.ok_or("--sprites is required")?;
            let path = flag(args, "--image")?;
            let rgb = image::open(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .to_rgb8();
            let image = dataset::Image {
                name: path.to_string_lossy().into_owned(),
                width: rgb.width() as usize,
                height: rgb.height() as usize,
                tile_px: 37.0,
                village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
                grid: None,
                pixels: rgb.into_raw(),
                instances: Vec::new(),
            };
            // Detector candidates at a mid-range zoom; positions are only seeds for
            // the sprite search, which also estimates the true frame scale.
            let candidates = candidates::points(&model, &classes, &image, 22.0, 0.2);
            // Frame scale: the tile size whose sprite matches score best on the
            // strongest candidates.
            let probe: Vec<_> = candidates.iter().take(6).collect();
            let mut scale_scores = Vec::new();
            let mut tile_px = 16.0;
            while tile_px <= 48.0 {
                let mean = probe
                    .iter()
                    .filter_map(|p| assist::best_match(&image, &bank, p.0, p.1, tile_px, 2, 0.3))
                    .map(|m| m.score)
                    .sum::<f64>()
                    / probe.len().max(1) as f64;
                scale_scores.push((tile_px, mean));
                tile_px += 2.0;
            }
            let tile_px = scale_scores
                .iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|s| s.0)
                .unwrap_or(37.0);
            println!("frame scale {tile_px} px per tile (probe scores {scale_scores:?})");
            let matches: Vec<assist::Match> = std::thread::scope(|scope| {
                let handles: Vec<_> = candidates
                    .iter()
                    .map(|p| {
                        let (image, bank) = (&image, &bank);
                        scope.spawn(move || {
                            assist::best_match(image, bank, p.0, p.1, tile_px, 3, 0.4)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .filter_map(|h| h.join().ok().flatten())
                    .collect()
            });
            let out = flag(args, "--out")?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            assist::sheet(&image, &bank, &matches, tile_px, &out.join("review.png"))?;
            let list = assist::to_json(&bank, &classes, &matches);
            std::fs::write(
                out.join("matches.json"),
                serde_json::json!({"image": image.name, "tile_px": tile_px, "matches": list})
                    .to_string(),
            )
            .map_err(|e| e.to_string())?;
            println!("{} candidates matched", matches.len());
            Ok(())
        }
        Some("gallery") => {
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, None)?;
            let written = gallery::sheets(&dataset, &flag(args, "--out")?)?;
            println!("{written} class sheets");
            Ok(())
        }
        Some("render-labels") => {
            let count = gallery::render_labels(
                &flag(args, "--image")?,
                &flag(args, "--labels")?,
                &flag(args, "--out")?,
            )?;
            println!("{count} labels drawn");
            Ok(())
        }
        Some("eval") => {
            let weights = flag(args, "--weights")?;
            let (model, classes) = train::load(&weights)?;
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, Some(classes))?;
            let meta = overlay::read_json(&weights.with_extension("json"))?;
            let holdout: Vec<String> = meta["holdout"]
                .as_array()
                .ok_or("model metadata has no holdout")?
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            evaluate_report(&model, &dataset, &holdout, &weights)
        }
        Some("samples") => {
            // Render random training crops with their target centres, for review.
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, None)?;
            let out = flag(args, "--out")?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let train: Vec<usize> = (0..dataset.images.len()).collect();
            let mut rng = dataset::Rng::new(7);
            let (w, h) = (384usize, 256usize);
            let bank = sprite_bank(args, &dataset)?;
            for n in 0..8 {
                let sample = match &bank {
                    Some(bank) => synth::sample(&dataset, &train, bank, w, h, &mut rng),
                    None => dataset::random_sample(&dataset, &train, w, h, &mut rng),
                };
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
            // Optional per-screenshot grid corrections from `calibrate`.
            let offsets = match args.iter().position(|a| a == "--offsets") {
                Some(_) => overlay::read_json(&flag(args, "--offsets")?)?,
                None => serde_json::Value::Null,
            };
            let mut records = Vec::new();
            for source in real_sources(&root)? {
                let o = &offsets["images"][&source.name];
                let offset = (
                    o["dx"].as_f64().unwrap_or(0.0),
                    o["dy"].as_f64().unwrap_or(0.0),
                );
                let record = labels::record(&source, &rules, offset)?;
                if let Some(dir) = out.parent() {
                    let grids = dir.join("grids");
                    std::fs::create_dir_all(&grids).map_err(|e| e.to_string())?;
                    std::fs::write(
                        grids.join(format!("{}.json", source.name)),
                        record["grid"].to_string(),
                    )
                    .map_err(|e| e.to_string())?;
                }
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
