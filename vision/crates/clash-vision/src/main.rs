//! clash-vision: trained detectors for attack-video frames (see docs/VISION_PLAN.md).

mod assist;
mod candidates;
mod dataset;
mod detect;
mod gallery;
mod geometry;
mod goldeval;
mod gridfit;
mod hud;
mod labels;
mod layout;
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

/// The value after an optional flag.
fn optional<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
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
            let mask = hud::load_for(&path);
            if mask.is_some() {
                println!("using the video's overlay mask");
            }
            let mut candidates =
                candidates::points(&model, &classes, &image, 22.0, 0.2, mask.as_ref());
            // Manual seeds for buildings the detector missed: "x,y x,y ...".
            if let Some(points) = optional(args, "--points") {
                for pair in points.split_whitespace() {
                    let (x, y) = pair
                        .split_once(',')
                        .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))
                        .ok_or_else(|| format!("bad point {pair}"))?;
                    candidates.push((x, y, 0.0));
                }
            }
            // Frame scale: given, or the tile size whose sprite matches score
            // best on the strongest candidates.
            let tile_px = match optional(args, "--tile-px") {
                Some(t) => t.parse::<f64>().map_err(|e| format!("--tile-px: {e}"))?,
                None => {
                    let probe: Vec<_> = candidates.iter().take(6).collect();
                    let mut scale_scores = Vec::new();
                    let mut tile_px = 12.0;
                    while tile_px <= 48.0 {
                        let mean = probe
                            .iter()
                            .filter_map(|p| {
                                assist::best_match(
                                    &image,
                                    &bank,
                                    p.0,
                                    p.1,
                                    tile_px,
                                    0.3,
                                    &assist::Levels::top(2),
                                )
                            })
                            .map(|m| m.score)
                            .sum::<f64>()
                            / probe.len().max(1) as f64;
                        scale_scores.push((tile_px, mean));
                        tile_px += 2.0;
                    }
                    let best = scale_scores
                        .iter()
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|s| s.0)
                        .unwrap_or(37.0);
                    println!("probe scores {scale_scores:?}");
                    best
                }
            };
            println!(
                "frame scale {tile_px} px per tile, {} seeds",
                candidates.len()
            );
            let mut seeds: Vec<(f64, f64)> = candidates.iter().map(|c| (c.0, c.1)).collect();
            // Dense mode: a coarse top-level sprite scan over the whole frame
            // finds buildings the detector missed; its peaks become extra seeds.
            if let Some(spacing) = optional(args, "--dense") {
                let spacing: f64 = spacing.parse().map_err(|e| format!("--dense: {e}"))?;
                let grid =
                    assist::grid_seeds(image.width, image.height, tile_px, spacing, mask.as_ref());
                let coarse = assist::match_all(
                    &image,
                    &bank,
                    &grid,
                    tile_px,
                    spacing / 2.0,
                    &assist::Levels::top(1),
                );
                let peaks = assist::suppress(coarse, 0.4, tile_px * 1.2);
                println!(
                    "dense scan: {} grid seeds, {} peaks",
                    grid.len(),
                    peaks.len()
                );
                seeds.extend(peaks.iter().map(|m| (m.x, m.y)));
            }
            // Pass 1 tries every level of every class. The levels it reads bound
            // the Town Hall from below (a building above a hall's cap cannot be
            // there); pass 2 re-matches within that hall's caps, so impossible
            // levels and buildings stop competing.
            let mut limits = assist::Levels {
                top: usize::MAX,
                caps: None,
            };
            let mut matches = assist::match_all(&image, &bank, &seeds, tile_px, 0.4, &limits);
            let th = match (optional(args, "--th"), optional(args, "--caps")) {
                (Some(t), _) => Some(t.parse::<u32>().map_err(|e| format!("--th: {e}"))?),
                (None, Some(dir)) => {
                    assist::infer_th(&bank, &matches, std::path::Path::new(dir), &classes)?
                }
                (None, None) => None,
            };
            if let (Some(th), Some(dir)) = (th, optional(args, "--caps")) {
                println!("Town Hall {th}: matching within its level caps");
                limits.caps = Some(assist::load_caps(std::path::Path::new(dir), th, &classes)?);
                matches = assist::match_all(&image, &bank, &seeds, tile_px, 0.4, &limits);
            } else {
                println!("Town Hall unknown: no level caps applied");
            }
            let min_score: f64 = optional(args, "--min-score")
                .unwrap_or("-1")
                .parse()
                .map_err(|e| format!("--min-score: {e}"))?;
            let mut matches = assist::suppress(matches, min_score, tile_px * 1.0);
            // Drop matches with no village grass around them (scenery).
            let min_grass: f64 = optional(args, "--grass")
                .unwrap_or("0.15")
                .parse()
                .map_err(|e| format!("--grass: {e}"))?;
            let before = matches.len();
            matches.retain(|m| {
                let size = bank.entries[m.entry].size;
                let (grass, sand) = assist::grass_around(&image, m.x, m.y, size, tile_px);
                grass >= min_grass && sand <= 0.05
            });
            println!("grass filter kept {}/{before}", matches.len());
            let out = flag(args, "--out")?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let lattice = assist::fit_lattice(&bank, &matches, tile_px);
            let on_grid: Vec<bool> = matches
                .iter()
                .map(|m| {
                    lattice
                        .as_ref()
                        .is_some_and(|l| assist::on_lattice(&bank, l, m).1 <= 0.3)
                })
                .collect();
            if let Some(l) = &lattice {
                println!(
                    "lattice: {:.2} px per tile, coherence {:.3}, {}/{} on grid",
                    l.tile_px,
                    l.coherence,
                    on_grid.iter().filter(|&&g| g).count(),
                    matches.len()
                );
            }
            assist::sheet(
                &image,
                &bank,
                &matches,
                &on_grid,
                tile_px,
                &out.join("review.png"),
            )?;
            let list = assist::to_json(&bank, &classes, &matches, lattice.as_ref());
            let grid = lattice.as_ref().map(|l| {
                serde_json::json!({"cx": l.grid.cx, "top": l.grid.top, "a": l.grid.a, "b": l.grid.b,
                                   "tile_px": l.tile_px, "coherence": l.coherence})
            });
            std::fs::write(
                out.join("matches.json"),
                serde_json::json!({"image": image.name, "tile_px": tile_px, "grid": grid,
                                   "matches": list})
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
        Some("grid-fit") => {
            // Grid fit from detections on labelled screenshots, scored against
            // their true grids: --weights W --labels L --rules R [--threshold T].
            // The scale guess is the true scale rounded to an even pixel, as
            // the frame-scale probe would give.
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, Some(classes.clone()))?;
            let sizes = overlay::sizes(&flag(args, "--rules")?)?;
            let threshold: f32 = optional(args, "--threshold")
                .unwrap_or("0.3")
                .parse()
                .map_err(|e| format!("--threshold: {e}"))?;
            let wall = classes.iter().position(|c| c == "wall");
            for image in &dataset.images {
                let truth = image.grid.ok_or("labelled image without grid")?;
                let found = detect::run(
                    &model,
                    image,
                    classes.len(),
                    36.0 / image.tile_px,
                    threshold,
                );
                let guess = (image.tile_px / 2.0).round() * 2.0;
                let anchors = |walls: bool, buildings: bool| -> Vec<gridfit::Anchor> {
                    found
                        .iter()
                        .filter_map(|d| {
                            let is_wall = Some(d.class) == wall;
                            let size = if is_wall {
                                1.0
                            } else {
                                sizes.iter().find(|(k, _)| *k == classes[d.class])?.1
                            };
                            ((is_wall && walls) || (!is_wall && buildings)).then_some(
                                gridfit::Anchor {
                                    x: d.x,
                                    y: d.y,
                                    size,
                                    weight: d.score as f64,
                                },
                            )
                        })
                        .collect()
                };
                let mut line = format!(
                    "{:6} tile {:5.2} guess {guess:4.0}:",
                    image.name, image.tile_px
                );
                for (label, walls, buildings) in [
                    ("walls", true, false),
                    ("buildings", false, true),
                    ("both", true, true),
                ] {
                    let set = anchors(walls, buildings);
                    match gridfit::fit(&set, guess, 0.1) {
                        Some(l) => {
                            let (offset, scale) = gridfit::compare(&l.grid, &truth);
                            line += &format!(
                                "  {label} n={} coh {:.2} off {offset:.2} scale {scale:.3}",
                                set.len(),
                                l.coherence
                            );
                        }
                        None => line += &format!("  {label}: too few"),
                    }
                }
                println!("{line}");
            }
            Ok(())
        }
        Some("layout") => {
            // One frame -> village layout: --weights W --image I --tile-px T
            // --rules R --out DIR [--sprites S --calibration C --caps D]
            // [--threshold T]. Writes layout.json, grid.json and overlay.png.
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let path = flag(args, "--image")?;
            let rgb = image::open(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .to_rgb8();
            let tile_px: f64 = optional(args, "--tile-px")
                .ok_or("missing --tile-px")?
                .parse()
                .map_err(|e| format!("--tile-px: {e}"))?;
            let image = dataset::Image {
                name: path.to_string_lossy().into_owned(),
                width: rgb.width() as usize,
                height: rgb.height() as usize,
                tile_px,
                village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
                grid: None,
                pixels: rgb.into_raw(),
                instances: Vec::new(),
            };
            let rules = flag(args, "--rules")?;
            let sizes = overlay::sizes(&rules)?;
            let shell = dataset::Dataset {
                classes: classes.clone(),
                images: Vec::new(),
            };
            let bank = sprite_bank(args, &shell)?;
            let mask = hud::load_for(&path);
            let caps = optional(args, "--caps").map(Path::new);
            let options = layout::Options {
                threshold: optional(args, "--threshold")
                    .unwrap_or("0.3")
                    .parse()
                    .map_err(|e| format!("--threshold: {e}"))?,
                mask: mask.as_ref(),
                bank: bank.as_ref(),
                caps_dir: caps,
            };
            let result = layout::build(&model, &classes, &sizes, &image, &options)?;
            let out = flag(args, "--out")?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let write = |name: &str, value: &serde_json::Value| {
                std::fs::write(out.join(name), value.to_string()).map_err(|e| e.to_string())
            };
            write("layout.json", &result)?;
            write("grid.json", &result["grid"])?;
            let (buildings, walls, unknown) = overlay::draw(
                &path,
                &out.join("layout.json"),
                &out.join("grid.json"),
                &rules,
                &out.join("overlay.png"),
            )?;
            println!(
                "Town Hall {}, {buildings} buildings, {walls} walls, coherence {:.2}, dropped {}{}",
                result["town_hall"],
                result["coherence"].as_f64().unwrap_or(0.0),
                result["dropped"],
                if unknown.is_empty() {
                    String::new()
                } else {
                    format!(", unknown {unknown:?}")
                }
            );
            Ok(())
        }
        Some("layout-eval") => {
            // Layouts from the labelled screenshots against their true layouts
            // (type and exact tile, best whole-tile shift):
            // --weights W --labels L --rules R [--threshold T].
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let dataset = dataset::Dataset::load(&flag(args, "--labels")?, Some(classes.clone()))?;
            let bank = sprite_bank(args, &dataset)?;
            let sizes = overlay::sizes(&flag(args, "--rules")?)?;
            let options = layout::Options {
                threshold: optional(args, "--threshold")
                    .unwrap_or("0.3")
                    .parse()
                    .map_err(|e| format!("--threshold: {e}"))?,
                mask: None,
                bank: bank.as_ref(),
                caps_dir: optional(args, "--caps").map(Path::new),
            };
            let mut totals = [0usize; 6];
            for image in &dataset.images {
                let truth_grid = image.grid.ok_or("labelled image without grid")?;
                let truth: Vec<(String, i64, i64)> = image
                    .instances
                    .iter()
                    .map(|i| {
                        let (u, v) = truth_grid.unproject(i.x, i.y);
                        (
                            classes[i.class].clone(),
                            (u - i.size / 2.0).round() as i64,
                            (v - i.size / 2.0).round() as i64,
                        )
                    })
                    .collect();
                let result = layout::build(&model, &classes, &sizes, image, &options)?;
                let mut found: Vec<(String, i64, i64)> = Vec::new();
                for b in result["buildings"].as_array().into_iter().flatten() {
                    found.push((
                        b["key"].as_str().unwrap_or("").to_owned(),
                        b["x"].as_i64().unwrap_or(-99),
                        b["y"].as_i64().unwrap_or(-99),
                    ));
                }
                for w in result["walls"].as_array().into_iter().flatten() {
                    found.push((
                        "wall".to_owned(),
                        w[0].as_i64().unwrap_or(-99),
                        w[1].as_i64().unwrap_or(-99),
                    ));
                }
                let truth_set: std::collections::HashSet<&(String, i64, i64)> =
                    truth.iter().collect();
                let mut best = (0usize, 0i64, 0i64);
                for dx in -30..=30 {
                    for dy in -30..=30 {
                        let hits = found
                            .iter()
                            .filter(|(k, x, y)| truth_set.contains(&(k.clone(), x + dx, y + dy)))
                            .count();
                        if hits > best.0 {
                            best = (hits, dx, dy);
                        }
                    }
                }
                let (_, dx, dy) = best;
                let count = |walls: bool| {
                    let is = |k: &str| (k == "wall") == walls;
                    let n_truth = truth.iter().filter(|t| is(&t.0)).count();
                    let n_found = found.iter().filter(|f| is(&f.0)).count();
                    let hits = found
                        .iter()
                        .filter(|(k, x, y)| {
                            is(k) && truth_set.contains(&(k.clone(), x + dx, y + dy))
                        })
                        .count();
                    (hits, n_truth, n_found)
                };
                // Why buildings were missed: nothing there, the right type a
                // tile off, or another type on the right tile.
                let (mut none, mut off_by_one, mut wrong_type) = (0, 0, 0);
                let mut confusions: Vec<String> = Vec::new();
                let mut missing: Vec<String> = Vec::new();
                for (k, x, y) in truth.iter().filter(|t| t.0 != "wall") {
                    let at = |fx: i64, fy: i64| (fx + dx, fy + dy);
                    if found.iter().any(|f| &f.0 == k && at(f.1, f.2) == (*x, *y)) {
                        continue;
                    }
                    if let Some(f) = found
                        .iter()
                        .find(|f| f.0 != "wall" && at(f.1, f.2) == (*x, *y))
                    {
                        wrong_type += 1;
                        confusions.push(format!("{k}->{}", f.0));
                    } else if found.iter().any(|f| {
                        let (fx, fy) = at(f.1, f.2);
                        &f.0 == k && (fx - x).abs() <= 1 && (fy - y).abs() <= 1
                    }) {
                        off_by_one += 1;
                    } else {
                        none += 1;
                        // With sprites: is the spot free in the found layout,
                        // and how well does the true type's sprite score there?
                        let mut note = k.clone();
                        if let (Some(bank), Ok(grid)) =
                            (bank.as_ref(), geometry::Grid::from_json(&result["grid"]))
                        {
                            let size = sizes.iter().find(|(n, _)| n == k).map_or(1.0, |s| s.1);
                            let (fx, fy) = (x - dx, y - dy);
                            let s = size as i64;
                            let taken = found.iter().any(|f| {
                                let fs = if f.0 == "wall" {
                                    1
                                } else {
                                    sizes.iter().find(|(n, _)| *n == f.0).map_or(1.0, |s| s.1)
                                        as i64
                                };
                                f.1 < fx + s && fx < f.1 + fs && f.2 < fy + s && fy < f.2 + fs
                            });
                            let (cx, cy) =
                                grid.project(fx as f64 + size / 2.0, fy as f64 + size / 2.0);
                            let tile = result["tile_px"].as_f64().unwrap_or(image.tile_px);
                            let best = bank
                                .entries
                                .iter()
                                .enumerate()
                                .filter(|(_, e)| classes[e.class] == *k)
                                .map(|(i, _)| {
                                    assist::score_at(
                                        image,
                                        bank,
                                        i,
                                        tile / bank.px_per_tile,
                                        cx,
                                        cy,
                                    )
                                })
                                .fold(-1.0f64, f64::max);
                            note = format!("{k}({}{best:.2})", if taken { "taken " } else { "" });
                        }
                        missing.push(note);
                    }
                }
                missing.sort();
                println!(
                    "       dropped {}; missed: {none} not found {missing:?}, {off_by_one} a tile off, {wrong_type} wrong type {confusions:?}",
                    result["dropped"]
                );
                let (bh, bt, bf) = count(false);
                let (wh, wt, wf) = count(true);
                for (slot, v) in [bh, bt, bf, wh, wt, wf].into_iter().enumerate() {
                    totals[slot] += v;
                }
                println!(
                    "{:6} buildings {bh}/{bt} found, {bh}/{bf} right; walls {wh}/{wt} found, {wh}/{wf} right",
                    image.name
                );
            }
            let r = |a: usize, b: usize| a as f64 / b.max(1) as f64;
            println!(
                "total: buildings recall {:.3} precision {:.3}; walls recall {:.3} precision {:.3}",
                r(totals[0], totals[1]),
                r(totals[0], totals[2]),
                r(totals[3], totals[4]),
                r(totals[3], totals[5])
            );
            Ok(())
        }
        Some("hud-mask") => {
            // Overlay mask for one video from its attack keyframes:
            // --frames DIR [--max-std S] [--grow PX]; writes DIR/hud-mask.png.
            let dir = flag(args, "--frames")?;
            let mut frames: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| p.to_string_lossy().ends_with("-keyframe.jpg"))
                .collect();
            frames.sort();
            let number = |name: &str, default: &str| {
                optional(args, name)
                    .unwrap_or(default)
                    .parse::<f64>()
                    .map_err(|e| format!("{name}: {e}"))
            };
            let mask = hud::build(
                &frames,
                number("--max-std", "6")?,
                number("--grow", "4")? as u32,
            )?;
            let covered = mask.pixels().filter(|p| p[0] > 0).count() as f64
                / (mask.width() * mask.height()) as f64;
            let out = dir.join(hud::MASK_FILE);
            mask.save(&out)
                .map_err(|e| format!("{}: {e}", out.display()))?;
            println!(
                "{} frames, overlay covers {:.1}% -> {}",
                frames.len(),
                covered * 100.0,
                out.display()
            );
            Ok(())
        }
        Some("gold-eval") => {
            // Detector recall and class accuracy on reviewed real frames:
            // --weights W --gold a/gold.json,b/gold.json [--threshold T]
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let list = optional(args, "--gold").ok_or("missing --gold LIST")?;
            let golds: Vec<&std::path::Path> = list.split(',').map(std::path::Path::new).collect();
            let threshold: f32 = optional(args, "--threshold")
                .unwrap_or("0.3")
                .parse()
                .map_err(|e| format!("--threshold: {e}"))?;
            let report = goldeval::evaluate(&model, &classes, &golds, threshold)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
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
