//! clash-vision: trained detectors for attack-video frames (see docs/VISION_PLAN.md).

mod assist;
mod badges;
mod bar;
mod candidates;
mod dataset;
mod deploy;
mod detect;
mod export;
mod falls;
mod gallery;
mod geometry;
mod goldeval;
mod gridfit;
mod heroes;
mod hud;
mod labels;
mod layout;
mod model;
mod overlay;
mod smoke;
mod sprites;
mod synth;
mod track;
mod train;
mod video;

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

/// Hero and siege card templates from the card reader's crops: every card it
/// named as a hero (or as any siege machine, filed under `siege`); its names
/// are noisy, so the best-matching template wins per frame. With `heroes`
/// (the army's own, from its inventory) other hero names are ignored. A
/// deployed siege machine's card shows a health bar like a hero's.
fn hero_templates(
    cards: &serde_json::Value,
    dir: &Path,
    heroes: Option<&[String]>,
    siege: Option<&str>,
) -> Result<Vec<heroes::Template>, String> {
    const SIEGES: [&str; 8] = [
        "Wall Wrecker",
        "Battle Blimp",
        "Stone Slammer",
        "Siege Barracks",
        "Log Launcher",
        "Flame Flinger",
        "Battle Drill",
        "Troop Launcher",
    ];
    const HEROES: [&str; 6] = [
        "Barbarian King",
        "Archer Queen",
        "Grand Warden",
        "Royal Champion",
        "Minion Prince",
        "Dragon Duke",
    ];
    let mut out = Vec::new();
    for card in cards["army_cards"].as_array().into_iter().flatten() {
        if let (Some(name), Some(icon)) = (card["name"].as_str(), card["icon"].as_str()) {
            let own = heroes.is_none_or(|list| list.iter().any(|h| h == name));
            if HEROES.contains(&name) && own {
                out.push(heroes::Template::load(name, &dir.join(icon))?);
            } else if let Some(siege) = siege.filter(|_| SIEGES.contains(&name)) {
                out.push(heroes::Template::load(siege, &dir.join(icon))?);
            }
        }
    }
    Ok(out)
}

/// The value after an optional flag.
fn optional<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// A frame's grid and its whole-tile shift onto the stitched base: the
/// detector at zooms 14-34 px per tile, the guess whose layout lands the most
/// base objects kept when it clearly beats the next shift (6+ hits, 3 ahead).
fn align_frame(
    model: &model::Detector,
    classes: &[String],
    sizes: &[(String, f64)],
    rgb: &image::RgbImage,
    options: &layout::Options<'_>,
    base_tiles: &std::collections::HashSet<(String, i64, i64)>,
) -> Result<Option<(geometry::Grid, i64, i64)>, String> {
    let mut best: Option<(usize, usize, f64, serde_json::Value)> = None;
    for guess in (14..=34).step_by(2) {
        let image = dataset::Image {
            name: "frame".to_owned(),
            width: rgb.width() as usize,
            height: rgb.height() as usize,
            tile_px: guess as f64,
            village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
            grid: None,
            pixels: rgb.clone().into_raw(),
            instances: Vec::new(),
        };
        if let Ok(l) = layout::build(model, classes, sizes, &image, options) {
            let (_, _, hits, second) = deploy::align(&deploy::layout_tiles(&l), base_tiles);
            let c = l["coherence"].as_f64().unwrap_or(0.0);
            if best.as_ref().is_none_or(|b| (hits, c) > (b.0, b.2)) {
                best = Some((hits, second, c, l));
            }
        }
    }
    let Some((_, _, _, l)) = best.filter(|b| b.0 >= 6 && b.0 >= b.1 + 3) else {
        return Ok(None);
    };
    let (dx, dy, _, _) = deploy::align(&deploy::layout_tiles(&l), base_tiles);
    Ok(Some((geometry::Grid::from_json(&l["grid"])?, dx, dy)))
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
        Some("deploys") => {
            // Deploy tiles for timed actions: --video V --actions selected-actions.json
            // --keyframes DIR --weights W --rules R --out FILE. Each attack's
            // base layout comes from its keyframe; each action's frame gets
            // its own grid, aligned to that layout by a whole-tile shift.
            let video = flag(args, "--video")?;
            let actions = overlay::read_json(&flag(args, "--actions")?)?;
            let keyframes = flag(args, "--keyframes")?;
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let sizes = overlay::sizes(&flag(args, "--rules")?)?;
            let video_mask = hud::load_for(&keyframes.join("x"));
            let (w, h) = (1280u32, 576u32);
            // The battle HUD (resources, damage, hero cards) sits elsewhere than
            // the scouting one: mask what stays static across the frames at
            // every action time of the video.
            let mut battle_frames = Vec::new();
            for attack in actions["attacks"].as_array().into_iter().flatten() {
                for action in attack["actions"].as_array().into_iter().flatten() {
                    if let Some(t) = action["video_interval"][0].as_f64() {
                        battle_frames.push(video::frame_at(&video, t, w, h)?);
                    }
                }
            }
            let battle_mask = hud::build_images(&battle_frames, 6.0, 4)?;
            drop(battle_frames);
            let covered = battle_mask.pixels().filter(|p| p[0] > 0).count() as f64 / (w * h) as f64;
            println!("battle overlay covers {:.1}%", covered * 100.0);
            let as_image = |name: String, rgb: image::RgbImage, tile_px: f64| dataset::Image {
                name,
                width: rgb.width() as usize,
                height: rgb.height() as usize,
                tile_px,
                village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
                grid: None,
                pixels: rgb.into_raw(),
                instances: Vec::new(),
            };
            let mut report = Vec::new();
            for attack in actions["attacks"]
                .as_array()
                .ok_or("actions without attacks")?
            {
                let n = attack["attack"].as_i64().ok_or("attack without number")?;
                if optional(args, "--attacks")
                    .is_some_and(|list| !list.split(',').any(|a| a == n.to_string()))
                {
                    continue;
                }
                // The army bar: everything from the top of the attack's card
                // boxes (read earlier by the card reader) down is overlay.
                let cards = overlay::read_json(&keyframes.join(format!("attack-{n:02}.json")))?;
                let bar_top = cards["army_cards"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c["box"][1].as_u64())
                    .min()
                    .map_or(h, |y| (y as u32).saturating_sub(6));
                let mut mask = battle_mask.clone();
                if let Some(v) = &video_mask {
                    for (m, p) in mask.pixels_mut().zip(v.pixels()) {
                        m.0[0] = m.0[0].max(p.0[0]);
                    }
                }
                for y in bar_top..h {
                    for x in 0..w {
                        mask.put_pixel(x, y, image::Luma([255]));
                    }
                }
                let options = layout::Options {
                    threshold: 0.3,
                    mask: Some(&mask),
                    bank: None,
                    caps_dir: None,
                };
                // A frame's layout at the scale guess whose grid fit is most
                // coherent (the camera zooms between scouting and battle).
                let best_layout = |name: String, rgb: &image::RgbImage| {
                    let mut best: Option<serde_json::Value> = None;
                    for guess in (14..=34).step_by(3) {
                        let image = as_image(name.clone(), rgb.clone(), guess as f64);
                        if let Ok(l) = layout::build(&model, &classes, &sizes, &image, &options) {
                            let c = l["coherence"].as_f64().unwrap_or(0.0);
                            if best
                                .as_ref()
                                .is_none_or(|b| c > b["coherence"].as_f64().unwrap_or(0.0))
                            {
                                best = Some(l);
                            }
                        }
                    }
                    best
                };
                let key_path = keyframes.join(format!("attack-{n:02}-keyframe.jpg"));
                let key_rgb = image::open(&key_path)
                    .map_err(|e| format!("{}: {e}", key_path.display()))?
                    .to_rgb8();
                let base =
                    best_layout(n.to_string(), &key_rgb).ok_or("no grid fit on the keyframe")?;
                let tile_px = base["tile_px"].as_f64().unwrap_or(22.0);
                let base_tiles = deploy::layout_tiles(&base);
                // A battle frame's layout at the scale that matches the most base
                // buildings: a grid a few percent off scale can still look
                // coherent, but its buildings do not line up with the base.
                let matched_layout =
                    |name: String,
                     rgb: &image::RgbImage,
                     against: &std::collections::HashSet<(String, i64, i64)>| {
                        let mut best: Option<(usize, f64, serde_json::Value)> = None;
                        for guess in (14..=34).step_by(3) {
                            let image = as_image(name.clone(), rgb.clone(), guess as f64);
                            if let Ok(l) = layout::build(&model, &classes, &sizes, &image, &options)
                            {
                                let (_, _, hits, _) =
                                    deploy::align(&deploy::layout_tiles(&l), against);
                                let c = l["coherence"].as_f64().unwrap_or(0.0);
                                if best.as_ref().is_none_or(|b| (hits, c) > (b.0, b.1)) {
                                    best = Some((hits, c, l));
                                }
                            }
                        }
                        best.map(|b| b.2)
                    };
                println!(
                    "attack {n}: keyframe {:.1} px per tile, coherence {:.2}, {} objects, army bar from y {bar_top}",
                    tile_px,
                    base["coherence"].as_f64().unwrap_or(0.0),
                    base_tiles.len()
                );
                // Camera tracking from the keyframe through the attack (8 fps,
                // quarter resolution); grids at action times follow from it.
                let key_t = cards["keyframe"]["video_t"]
                    .as_f64()
                    .ok_or("keyframe without video_t")?;
                let last_t = attack["actions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a["video_interval"][0].as_f64())
                    .fold(key_t, f64::max)
                    + 1.0;
                // Stitch the base: frames every 2 s from the scouting phase (25 s
                // before the keyframe) to the last action add the objects they
                // show, when they align clearly (12+ shared buildings and a margin
                // of 5 over any other shift). New objects need three sightings.
                let mut votes: std::collections::HashMap<(String, i64, i64), u32> =
                    base_tiles.iter().map(|k| (k.clone(), 3)).collect();
                let mut stitched = base_tiles.clone();
                let (mut used, mut tried) = (0, 0);
                let mut t = (key_t - 25.0).max(0.0);
                while t < last_t {
                    let rgb = video::frame_at(&video, t, w, h)?;
                    tried += 1;
                    if let Some(l) = matched_layout(format!("{n}@{t}"), &rgb, &stitched) {
                        let tiles = deploy::layout_tiles(&l);
                        let (dx, dy, hits, second) = deploy::align(&tiles, &stitched);
                        if hits >= 12 && hits >= second + 5 {
                            used += 1;
                            for (k, x, y) in tiles {
                                *votes.entry((k, x + dx, y + dy)).or_insert(0) += 1;
                            }
                            stitched = votes
                                .iter()
                                .filter(|(_, &v)| v >= 3)
                                .map(|(k, _)| k.clone())
                                .collect();
                        }
                    }
                    t += 2.0;
                }
                println!(
                    "  stitched base: {} objects (keyframe {}) from {used}/{tried} frames",
                    stitched.len(),
                    base_tiles.len()
                );
                // Re-centre: the keyframe saw only part of the base, so its 44x44
                // placement is provisional; centre the stitched base instead.
                // Output tiles and grids carry the same whole-tile shift.
                let size_of = |k: &str| -> i64 {
                    if k == "wall" {
                        1
                    } else {
                        sizes.iter().find(|(n, _)| n == k).map_or(1.0, |s| s.1) as i64
                    }
                };
                let span = |axis: usize| {
                    let lo = stitched
                        .iter()
                        .map(|o| if axis == 0 { o.1 } else { o.2 })
                        .min()
                        .unwrap_or(0);
                    let hi = stitched
                        .iter()
                        .map(|o| (if axis == 0 { o.1 } else { o.2 }) + size_of(&o.0))
                        .max()
                        .unwrap_or(44);
                    (lo, hi)
                };
                let ((x0, x1), (y0, y1)) = (span(0), span(1));
                let recentre = ((44 - (x1 - x0)) / 2 - x0, (44 - (y1 - y0)) / 2 - y0);
                println!(
                    "  stitched base spans {}x{} tiles; shift {recentre:?}",
                    x1 - x0,
                    y1 - y0
                );
                let shifted = |g: &geometry::Grid| {
                    let (ox, oy) = g.project(-recentre.0 as f64, -recentre.1 as f64);
                    geometry::Grid {
                        cx: ox,
                        top: oy,
                        ..*g
                    }
                };
                // Most-sighted first: where two stitched objects overlap, the
                // exporter keeps the first, so this keeps the better-supported
                // one (and the output no longer depends on hash order).
                let stitched_json = {
                    let mut buildings = Vec::new();
                    let mut walls = Vec::new();
                    let mut ordered: Vec<&(String, i64, i64)> = stitched.iter().collect();
                    ordered
                        .sort_by(|a, b| votes.get(*b).cmp(&votes.get(*a)).then_with(|| a.cmp(b)));
                    for (k, x, y) in ordered {
                        let (x, y) = (x + recentre.0, y + recentre.1);
                        if k == "wall" {
                            walls.push(serde_json::json!([x, y]));
                        } else {
                            buildings.push(serde_json::json!({"key": k, "x": x, "y": y}));
                        }
                    }
                    serde_json::json!({"buildings": buildings, "walls": walls})
                };
                let fps = 8.0;
                let small = track::decode(&video, key_t, last_t, fps, 320, 144, &mask)?;
                let motions = track::track(&small, 4.0);
                let weak = motions.iter().filter(|m| m.1 < 0.6).count();
                println!(
                    "  tracked {} frames from {key_t}s, {weak} weak matches",
                    motions.len()
                );
                let base_grid = geometry::Grid::from_json(&base["grid"])?;
                // Ground no troop or hero can be dropped on (stitched-base tiles):
                // every building and its 1-tile border, and every wall.
                let mut forbidden: std::collections::HashSet<(i64, i64)> = Default::default();
                for (k, x, y) in &stitched {
                    let (s, border) = if k == "wall" { (1, 0) } else { (size_of(k), 1) };
                    for i in -border..s + border {
                        for j in -border..s + border {
                            forbidden.insert((x + i, y + j));
                        }
                    }
                }
                let deployable =
                    |aligned: Option<(geometry::Grid, usize)>, x: f64, y: f64| match aligned {
                        Some((grid, hits)) if hits >= 8 => {
                            let (u, v) = grid.unproject(x, y);
                            !forbidden.contains(&(u.floor() as i64, v.floor() as i64))
                        }
                        _ => true,
                    };
                // Pass 1: the tap point of every action and, where the frame's
                // own layout matches the base, that frame's grid in base tile
                // coordinates.
                struct Tap {
                    card: String,
                    start: f64,
                    count: serde_json::Value,
                    point: (f64, f64),
                    radius: f64,
                    score: f64,
                    repeat: bool,
                    aligned: Option<(geometry::Grid, usize)>,
                    frame: image::RgbImage,
                    frame_scale: (f64, f64),
                }
                let mut recent: Vec<(f64, f64, f64)> = Vec::new(); // (t, x, y)
                let mut taps: Vec<Tap> = Vec::new();
                for action in attack["actions"].as_array().into_iter().flatten() {
                    let start = action["video_interval"][0].as_f64().unwrap_or(0.0);
                    let card = action["card"].as_str().unwrap_or("?");
                    // The disc appears about 0.1 s before the count drops and
                    // is gone about 0.45 s after.
                    let before = video::frame_at(&video, start - 0.3, w, h)?;
                    let after = [-0.1, -0.03, 0.05]
                        .iter()
                        .map(|d| video::frame_at(&video, start + d, w, h))
                        .collect::<Result<Vec<_>, _>>()?;
                    let gone = video::frame_at(&video, start + 0.45, w, h)?;
                    // This frame's grid first: its scale sets the disc size
                    // (radius about 0.65 tile).
                    let frame_layout = matched_layout(format!("{n}@{start}"), &after[2], &stitched);
                    let frame_tile = frame_layout
                        .as_ref()
                        .and_then(|l| l["tile_px"].as_f64())
                        .unwrap_or(tile_px);
                    let radii: Vec<f64> = [0.45, 0.55, 0.65, 0.75]
                        .iter()
                        .map(|f| f * frame_tile)
                        .collect();
                    recent.retain(|r| start - r.0 < 0.5);
                    let exclude: Vec<(f64, f64)> = recent.iter().map(|r| (r.1, r.2)).collect();
                    let aligned = frame_layout.as_ref().and_then(|fl| {
                        let grid = geometry::Grid::from_json(&fl["grid"]).ok()?;
                        let (dx, dy, hits, second) =
                            deploy::align(&deploy::layout_tiles(fl), &stitched);
                        // An ambiguous shift counts as no alignment.
                        let hits = if hits >= second + 3 { hits } else { 0 };
                        // Shift the frame grid so base tiles map onto the frame.
                        let (ox, oy) = grid.project(-dx as f64, -dy as f64);
                        Some((
                            geometry::Grid {
                                cx: ox,
                                top: oy,
                                ..grid
                            },
                            hits,
                        ))
                    });
                    // Troops land only on deployable ground; spells anywhere.
                    let spell = card.ends_with("Spell");
                    // With no candidate on legal ground the strongest one stands;
                    // its tile is snapped to the nearest deployable one later.
                    let pick = |exclude: &[(f64, f64)]| {
                        let all = deploy::locate_all(
                            &before,
                            &after,
                            &radii,
                            Some(&mask),
                            exclude,
                            Some(&gone),
                        );
                        all.iter()
                            .find(|c| spell || deployable(aligned, c.0, c.1))
                            .or(all.first())
                            .copied()
                    };
                    let any = pick(&[]);
                    let away = pick(&exclude);
                    // A tap repeated on the previous spot shows no new disc
                    // elsewhere: when the best disc away from earlier taps is
                    // much weaker than the best overall, the tap repeats it.
                    let (x, y, r, score, repeat) = match (any, away, recent.last()) {
                        (Some(a), Some(b), Some(last)) if b.3 < 0.6 * a.3 => {
                            (last.1, last.2, a.2, a.3, true)
                        }
                        (Some(a), None, Some(last)) if !exclude.is_empty() => {
                            (last.1, last.2, a.2, a.3, true)
                        }
                        (_, Some(b), _) if b.3 >= 40.0 => (b.0, b.1, b.2, b.3, false),
                        _ => {
                            println!("  {start:7.2} {card}: no disc");
                            continue;
                        }
                    };
                    recent.push((start, x, y));
                    taps.push(Tap {
                        card: card.to_owned(),
                        start,
                        count: action["count"].clone(),
                        point: (x, y),
                        radius: r,
                        score,
                        repeat,
                        aligned,
                        frame: after[1].clone(),
                        frame_scale: (
                            frame_tile,
                            frame_layout
                                .as_ref()
                                .and_then(|l| l["coherence"].as_f64())
                                .unwrap_or(0.0),
                        ),
                    });
                }
                // Heroes: deploy times from the health bar on each hero's card
                // (clash-vision heroes); the card reader's grey-card times after
                // a deploy are the ability (or death: the card cannot tell).
                let origin = attack["origin_video_t"].as_f64().unwrap_or(key_t);
                // The army's own heroes and siege machine, from the card reader's
                // inventory draft when given.
                let inventory = match optional(args, "--drafts") {
                    Some(d) => overlay::read_json(
                        &Path::new(d).join(format!("attack-{n:02}.blocked.json")),
                    )?["battle"]["inventory"]
                        .clone(),
                    None => serde_json::Value::Null,
                };
                let own_heroes: Option<Vec<String>> = inventory["heroes"].as_array().map(|a| {
                    a.iter()
                        .filter_map(|h| h.as_str().map(str::to_owned))
                        .collect()
                });
                let siege = inventory["siege"]
                    .as_object()
                    .and_then(|s| s.keys().next().cloned());
                let templates =
                    hero_templates(&cards, &keyframes, own_heroes.as_deref(), siege.as_deref())?;
                let hero_samples = heroes::read(
                    &video,
                    origin - 3.0,
                    last_t + 60.0,
                    4.0,
                    bar_top + 6,
                    &templates,
                )?;
                let hero_deploys = heroes::deploy_times(&hero_samples, origin - 3.0);
                println!("  hero deploys from health bars: {hero_deploys:?}");
                let mut abilities: Vec<(String, f64)> = Vec::new();
                for (hero, deploy_t) in hero_deploys {
                    if let Some(t) = attack["hero_transitions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|tr| {
                            tr["card"].as_str() == Some(hero.as_str())
                                && tr["state"].as_str() == Some("grey_ability_or_death")
                        })
                        .filter_map(|tr| tr["video_t"].as_f64())
                        .find(|&t| t > deploy_t + 1.0)
                    {
                        abilities.push((hero.clone(), t));
                    }
                    // The card changes after the tap: search the 1.4 s before.
                    let before = video::frame_at(&video, deploy_t - 1.6, w, h)?;
                    let after = (0..8)
                        .map(|k| video::frame_at(&video, deploy_t - 1.4 + 0.2 * k as f64, w, h))
                        .collect::<Result<Vec<_>, _>>()?;
                    let gone = video::frame_at(&video, deploy_t + 0.8, w, h)?;
                    let frame_layout =
                        matched_layout(format!("{n}@{deploy_t}"), &after[7], &stitched);
                    let frame_tile = frame_layout
                        .as_ref()
                        .and_then(|l| l["tile_px"].as_f64())
                        .unwrap_or(tile_px);
                    let radii: Vec<f64> = [0.45, 0.55, 0.65, 0.75]
                        .iter()
                        .map(|f| f * frame_tile)
                        .collect();
                    let aligned = frame_layout.as_ref().and_then(|fl| {
                        let grid = geometry::Grid::from_json(&fl["grid"]).ok()?;
                        let (dx, dy, hits, second) =
                            deploy::align(&deploy::layout_tiles(fl), &stitched);
                        let hits = if hits >= second + 3 { hits } else { 0 };
                        let (ox, oy) = grid.project(-dx as f64, -dy as f64);
                        Some((
                            geometry::Grid {
                                cx: ox,
                                top: oy,
                                ..grid
                            },
                            hits,
                        ))
                    });
                    // As for troops: the strongest disc on deployable ground, or
                    // else the strongest one (snapped to legal ground later).
                    let found: Vec<_> =
                        deploy::locate_all(&before, &after, &radii, Some(&mask), &[], Some(&gone))
                            .into_iter()
                            .filter(|d| d.3 >= 40.0)
                            .collect();
                    let Some((x, y, r, score)) = found
                        .iter()
                        .find(|d| deployable(aligned, d.0, d.1))
                        .or(found.first())
                        .copied()
                    else {
                        println!("  {deploy_t:7.2} {hero}: hero deployed, no disc");
                        continue;
                    };
                    taps.push(Tap {
                        card: hero,
                        start: deploy_t,
                        count: serde_json::json!(1),
                        point: (x, y),
                        radius: r,
                        score,
                        repeat: false,
                        aligned,
                        frame: after[7].clone(),
                        frame_scale: (
                            frame_tile,
                            frame_layout
                                .as_ref()
                                .and_then(|l| l["coherence"].as_f64())
                                .unwrap_or(0.0),
                        ),
                    });
                }
                taps.sort_by(|a, b| a.start.total_cmp(&b.start));
                // Pass 2: a frame aligned on at least 8 shared buildings gives its
                // grid directly (checked by eye against camera tracking, which
                // drifts over a whole attack). Other frames take the nearest such
                // moment, or the keyframe, plus the camera motion tracked since.
                let centre = (w as f64 / 2.0, h as f64 / 2.0);
                let frame_index = |t: f64| {
                    (((t - 0.03 - key_t) * fps).round().max(0.0) as usize).min(motions.len() - 1)
                };
                let mut anchors: Vec<(f64, geometry::Grid)> = vec![(key_t, base_grid)];
                for tap in &taps {
                    if let Some((grid, hits)) = tap.aligned {
                        if hits >= 8 {
                            anchors.push((tap.start, grid));
                        }
                    }
                }
                let mut out_actions = Vec::new();
                let mut checks: Vec<image::RgbImage> = Vec::new();
                let mut crops: Vec<image::RgbImage> = Vec::new();
                for tap in &taps {
                    let (grid, source) = match tap.aligned {
                        Some((grid, hits)) if hits >= 8 => {
                            (grid, format!("aligned on {hits} buildings"))
                        }
                        _ => {
                            let (t0, g0) = anchors
                                .iter()
                                .min_by(|a, b| {
                                    (a.0 - tap.start).abs().total_cmp(&(b.0 - tap.start).abs())
                                })
                                .copied()
                                .unwrap_or((key_t, base_grid));
                            let from = motions[frame_index(t0 + 0.03)].0;
                            let to = motions[frame_index(tap.start)].0;
                            let relative = from.inverse().then(to);
                            (
                                relative.grid(&g0, centre),
                                format!("tracked {:.1} s from {t0:.1}", (tap.start - t0).abs()),
                            )
                        }
                    };
                    // Troops and heroes on blocked ground (a misread disc or a
                    // tile off) move to the nearest deployable tile centre.
                    let (mut u, mut v) = grid.unproject(tap.point.0, tap.point.1);
                    let cell = |u: f64, v: f64| (u.floor() as i64, v.floor() as i64);
                    let mut source = source;
                    if !tap.card.ends_with("Spell") && forbidden.contains(&cell(u, v)) {
                        let (cu, cv) = cell(u, v);
                        if let Some((du, dv)) = (1..=8i64)
                            .flat_map(|r| {
                                (-r..=r)
                                    .flat_map(move |i| (-r..=r).map(move |j| (i, j)))
                                    .filter(move |(i, j)| i.abs().max(j.abs()) == r)
                            })
                            .filter(|(i, j)| !forbidden.contains(&(cu + i, cv + j)))
                            .min_by(|a, b| {
                                let d = |p: &(i64, i64)| {
                                    ((cu + p.0) as f64 + 0.5 - u).powi(2)
                                        + ((cv + p.1) as f64 + 0.5 - v).powi(2)
                                };
                                d(a).total_cmp(&d(b))
                            })
                        {
                            u = (cu + du) as f64 + 0.5;
                            v = (cv + dv) as f64 + 0.5;
                            source += "; snapped off blocked ground";
                        }
                    }
                    let (u, v) = (u + recentre.0 as f64, v + recentre.1 as f64);
                    let grid = shifted(&grid);
                    println!(
                        "  {:7.2} {:20} disc ({:4.0}, {:4.0}) r {:4.1} score {:5.1}{} -> tile ({u:5.1}, {v:5.1}) {source}; frame {:.1} px/tile coh {:.2}, tracking predicts {:.1}",
                        tap.start,
                        tap.card,
                        tap.point.0,
                        tap.point.1,
                        tap.radius,
                        tap.score,
                        if tap.repeat { " repeat" } else { "" },
                        tap.frame_scale.0,
                        tap.frame_scale.1
                        , tile_px * motions[frame_index(tap.start)].0.s
                    );
                    if let Ok(debug) = std::env::var("CLASH_DEPLOY_DEBUG") {
                        // The base drawn through the chosen grid on the tap frame.
                        let d = std::path::Path::new(&debug);
                        let _ = std::fs::create_dir_all(d);
                        let frame_path = d.join(format!("a{n:02}-{:08.2}.png", tap.start));
                        let _ = tap.frame.save(&frame_path);
                        let layout_path = d.join(format!("base-{n:02}.json"));
                        let _ = std::fs::write(&layout_path, stitched_json.to_string());
                        let grid_path = d.join("grid-chosen.json");
                        let grid_json = serde_json::json!({"cx": grid.cx, "top": grid.top,
                            "a": grid.a, "b": grid.b});
                        let _ = std::fs::write(&grid_path, grid_json.to_string());
                        let drawn = d.join(format!("a{n:02}-{:08.2}-grid.png", tap.start));
                        let _ = overlay::draw(
                            &frame_path,
                            &layout_path,
                            &grid_path,
                            &flag(args, "--rules")?,
                            &drawn,
                        );
                        // Review crop: the tap with the base drawn around it.
                        if let Ok(img) = image::open(&drawn) {
                            checks.push(deploy::crop_marked(
                                &img.to_rgb8(),
                                tap.point.0,
                                tap.point.1,
                                100,
                            ));
                        }
                    }
                    crops.push(deploy::crop_marked(
                        &tap.frame,
                        tap.point.0,
                        tap.point.1,
                        64,
                    ));
                    out_actions.push(serde_json::json!({"card": tap.card, "video_t": tap.start,
                        "count": tap.count, "screen": [tap.point.0, tap.point.1],
                        "disc_radius": tap.radius, "disc_score": tap.score, "repeat": tap.repeat,
                        "tile": [u, v], "grid_source": source}));
                }
                // Review image: the keyframe with its base layout and every
                // located deploy (troops red, spells cyan).
                let out = flag(args, "--out")?;
                let dir = out.with_extension("");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let write = |name: &str, value: &serde_json::Value| {
                    std::fs::write(dir.join(name), value.to_string()).map_err(|e| e.to_string())
                };
                write("layout.json", &stitched_json)?;
                write("grid.json", &base["grid"])?;
                let review = dir.join(format!("attack-{n:02}.png"));
                overlay::draw(
                    &key_path,
                    &dir.join("layout.json"),
                    &dir.join("grid.json"),
                    &flag(args, "--rules")?,
                    &review,
                )?;
                let grid = shifted(&geometry::Grid::from_json(&base["grid"])?);
                let mut canvas = image::open(&review).map_err(|e| e.to_string())?.to_rgb8();
                for a in &out_actions {
                    let (u, v) = (a["tile"][0].as_f64(), a["tile"][1].as_f64());
                    if let (Some(u), Some(v)) = (u, v) {
                        let spell = a["card"].as_str().is_some_and(|c| c.ends_with("Spell"));
                        let color = if spell {
                            image::Rgb([0, 230, 255])
                        } else {
                            image::Rgb([255, 40, 40])
                        };
                        deploy::mark(&mut canvas, &grid, (u, v), color);
                    }
                }
                canvas.save(&review).map_err(|e| e.to_string())?;
                deploy::sheet(&crops, 8)
                    .save(dir.join(format!("attack-{n:02}-taps.png")))
                    .map_err(|e| e.to_string())?;
                if !checks.is_empty() {
                    deploy::sheet(&checks, 5)
                        .save(dir.join(format!("attack-{n:02}-check.png")))
                        .map_err(|e| e.to_string())?;
                }
                report.push(serde_json::json!({"attack": n, "tile_px": tile_px,
                    "base": stitched_json, "keyframe_layout": base, "actions": out_actions,
                    "hero_abilities": abilities.iter().map(|(hero, t)| serde_json::json!({"hero": hero, "video_t": t})).collect::<Vec<_>>()}));
            }
            let out = flag(args, "--out")?;
            std::fs::write(&out, serde_json::json!({"attacks": report}).to_string())
                .map_err(|e| format!("{}: {e}", out.display()))
        }
        Some("export-replay") => {
            // Observed replays from deploys: --deploys D --actions A --drafts DIR
            // --cards DIR --caps DIR --rules R --th N --out DIR --out-rel PATH
            // (the out dir relative to the repo, as the replay references it)
            // [--hero-lives FILE] (clash-vision hero-lives: adds icon-cast Revives)
            // [--bar DIR] (clash-vision bar files attack-NN.json: counts from the army bar).
            let th: u32 = optional(args, "--th")
                .unwrap_or("18")
                .parse()
                .map_err(|e| format!("--th: {e}"))?;
            let written = export::run(
                &flag(args, "--deploys")?,
                &flag(args, "--actions")?,
                &flag(args, "--drafts")?,
                &flag(args, "--cards")?,
                &flag(args, "--caps")?,
                &flag(args, "--rules")?,
                th,
                &flag(args, "--out")?,
                optional(args, "--out-rel").ok_or("missing --out-rel")?,
                optional(args, "--hero-lives")
                    .map(|p| overlay::read_json(Path::new(p)))
                    .transpose()?
                    .as_ref(),
                optional(args, "--bar").map(Path::new),
            )?;
            for path in written {
                println!("{path}");
            }
            Ok(())
        }
        Some("falls") => {
            // When each base building falls: --video V --actions A --keyframes DIR
            // --deploys D (stitched bases) --weights W --rules R --out FILE
            // [--attacks 1,2] [--step S]. Frames every S seconds (default 1)
            // from the attack's origin to the end of its damage counter.
            let video = flag(args, "--video")?;
            let actions = overlay::read_json(&flag(args, "--actions")?)?;
            let keyframes = flag(args, "--keyframes")?;
            let deploys = overlay::read_json(&flag(args, "--deploys")?)?;
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let sizes = overlay::sizes(&flag(args, "--rules")?)?;
            let step: f64 = optional(args, "--step")
                .unwrap_or("1")
                .parse()
                .map_err(|e| format!("--step: {e}"))?;
            let video_mask = hud::load_for(&keyframes.join("x"));
            let (w, h) = (1280u32, 576u32);
            let as_image = |name: String, rgb: image::RgbImage, tile_px: f64| dataset::Image {
                name,
                width: rgb.width() as usize,
                height: rgb.height() as usize,
                tile_px,
                village: [0.0, 0.0, rgb.width() as f64, rgb.height() as f64],
                grid: None,
                pixels: rgb.into_raw(),
                instances: Vec::new(),
            };
            let mut report = Vec::new();
            for attack in deploys["attacks"]
                .as_array()
                .ok_or("deploys without attacks")?
            {
                let n = attack["attack"].as_i64().ok_or("attack without number")?;
                if optional(args, "--attacks")
                    .is_some_and(|list| !list.split(',').any(|a| a == n.to_string()))
                {
                    continue;
                }
                let origin = actions["attacks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|a| a["attack"].as_i64() == Some(n))
                    .and_then(|a| a["origin_video_t"].as_f64())
                    .ok_or_else(|| format!("no origin for attack {n}"))?;
                let cards = overlay::read_json(&keyframes.join(format!("attack-{n:02}.json")))?;
                let series: Vec<(f64, f64)> = cards["damage_series"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| Some((p["video_t"].as_f64()?, p["percent"].as_f64()?)))
                    .collect();
                let end = series.last().map_or(origin + 180.0, |s| s.0) + 2.0;
                let bar_top = cards["army_cards"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c["box"][1].as_u64())
                    .min()
                    .map_or(h, |y| (y as u32).saturating_sub(6));
                // Battle HUD: pixels static across this attack's frames (every
                // 5 s), plus the scouting mask and everything below the bar top.
                let mut mask_frames = Vec::new();
                let mut t = origin;
                while t < end {
                    mask_frames.push(video::frame_at(&video, t, w, h)?);
                    t += 5.0;
                }
                let mut mask = hud::build_images(&mask_frames, 6.0, 4)?;
                drop(mask_frames);
                if let Some(v) = &video_mask {
                    for (m, p) in mask.pixels_mut().zip(v.pixels()) {
                        m.0[0] = m.0[0].max(p.0[0]);
                    }
                }
                for y in bar_top..h {
                    for x in 0..w {
                        mask.put_pixel(x, y, image::Luma([255]));
                    }
                }
                let options = layout::Options {
                    threshold: 0.3,
                    mask: Some(&mask),
                    bank: None,
                    caps_dir: None,
                };
                let base = &attack["base"];
                let base_tiles = deploy::layout_tiles(base);
                let size_of = |k: &str| -> i64 {
                    sizes.iter().find(|(n, _)| n == k).map_or(1.0, |s| s.1) as i64
                };
                let mut tracks: Vec<falls::Track> = base["buildings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| {
                        Some(falls::Track {
                            key: b["key"].as_str()?.to_owned(),
                            x: b["x"].as_i64()?,
                            y: b["y"].as_i64()?,
                            seen: Vec::new(),
                        })
                    })
                    .collect();
                // Scale: full search every 10 s or after a failed frame,
                // otherwise near the last good scale.
                let mut last_tile: Option<f64> = None;
                let (mut aligned, mut sampled) = (0, 0);
                let mut t = origin;
                let mut since_full = f64::INFINITY;
                while t <= end {
                    let rgb = video::frame_at(&video, t, w, h)?;
                    sampled += 1;
                    let guesses: Vec<f64> = match last_tile {
                        Some(tile) if since_full < 10.0 => {
                            vec![tile * 0.94, tile * 0.97, tile, tile * 1.03, tile * 1.06]
                        }
                        _ => {
                            since_full = 0.0;
                            (14..=34).step_by(2).map(|g| g as f64).collect()
                        }
                    };
                    let mut best: Option<(usize, usize, f64, serde_json::Value)> = None;
                    for guess in guesses {
                        let image = as_image(format!("{n}@{t}"), rgb.clone(), guess);
                        if let Ok(l) = layout::build(&model, &classes, &sizes, &image, &options) {
                            let (_, _, hits, second) =
                                deploy::align(&deploy::layout_tiles(&l), &base_tiles);
                            let c = l["coherence"].as_f64().unwrap_or(0.0);
                            if best.as_ref().is_none_or(|b| (hits, c) > (b.0, b.2)) {
                                best = Some((hits, second, c, l));
                            }
                        }
                    }
                    let good = best.filter(|b| b.0 >= 6 && b.0 >= b.1 + 3);
                    if let Some((_, _, _, l)) = &good {
                        aligned += 1;
                        last_tile = l["tile_px"].as_f64();
                        let frame_tiles = deploy::layout_tiles(l);
                        let (dx, dy, _, _) = deploy::align(&frame_tiles, &base_tiles);
                        let grid = geometry::Grid::from_json(&l["grid"])?;
                        let frame_buildings: Vec<(i64, i64)> = frame_tiles
                            .iter()
                            .filter(|o| o.0 != "wall")
                            .map(|o| (o.1, o.2))
                            .collect();
                        for track in &mut tracks {
                            let s = size_of(&track.key);
                            let (fx, fy) = (track.x - dx, track.y - dy);
                            let (px, py) = grid
                                .project(fx as f64 + s as f64 / 2.0, fy as f64 + s as f64 / 2.0);
                            let inside = px >= 20.0
                                && px < w as f64 - 20.0
                                && py >= 20.0
                                && py < bar_top as f64 - 10.0;
                            if !inside || hud::excluded(Some(&mask), px, py) {
                                continue;
                            }
                            let found = frame_buildings
                                .iter()
                                .any(|&(x, y)| (x - fx).abs() <= 1 && (y - fy).abs() <= 1);
                            track.seen.push((t, found));
                        }
                    } else {
                        last_tile = None;
                    }
                    since_full += step;
                    t += step;
                }
                println!("attack {n}: {aligned}/{sampled} frames aligned");
                let rel = |t: f64| ((t - origin) * 100.0).round() / 100.0;
                let mut out = Vec::new();
                for track in &tracks {
                    let fall = falls::fall_time(track, 2);
                    let detections = track.seen.iter().filter(|s| s.1).count();
                    out.push(serde_json::json!({
                        "key": track.key, "x": track.x, "y": track.y,
                        "views": track.seen.len(), "detections": detections,
                        "fall_t": fall.map(|f| rel(f.0)),
                        "last_seen_t": fall.map(|f| rel(f.1)),
                        "first_missing_t": fall.map(|f| rel(f.2)),
                    }));
                }
                let fallen = out.iter().filter(|o| !o["fall_t"].is_null()).count();
                println!(
                    "  {} buildings, {fallen} with a fall time, {} never in an aligned view",
                    out.len(),
                    out.iter().filter(|o| o["views"] == 0).count()
                );
                report.push(serde_json::json!({"attack": n, "origin_video_t": origin,
                    "times": "seconds from origin", "step_s": step,
                    "aligned_frames": aligned, "sampled_frames": sampled,
                    "damage": series.iter().map(|s| serde_json::json!([rel(s.0), s.1])).collect::<Vec<_>>(),
                    "buildings": out}));
            }
            let out = flag(args, "--out")?;
            std::fs::write(&out, serde_json::json!({"attacks": report}).to_string())
                .map_err(|e| format!("{}: {e}", out.display()))
        }
        Some("bar-bank") => {
            // Card templates and count digits from a hand-made spec:
            // --video V --spec SPEC.json --out DIR (writes DIR/bank.json).
            let video = flag(args, "--video")?;
            let spec = overlay::read_json(&flag(args, "--spec")?)?;
            let out = flag(args, "--out")?;
            let bank = bar::build_bank(&video, &spec, &out)?;
            println!("digits known: {}", bank["digits_known"]);
            std::fs::write(out.join("bank.json"), bank.to_string()).map_err(|e| e.to_string())
        }
        Some("bar-glyphs") => {
            // Count region as text: --video V --at "T:X,Y;..." (card top-left).
            let video = flag(args, "--video")?;
            for item in optional(args, "--at").ok_or("--at")?.split(';') {
                let (t, xy) = item.split_once(':').ok_or("T:X,Y")?;
                let (x, y) = xy.split_once(',').ok_or("T:X,Y")?;
                let p = |s: &str| s.trim().parse::<f64>().map_err(|e| e.to_string());
                let band = bar::band_at(&video, p(t)?)?;
                println!("{item}");
                print!(
                    "{}",
                    bar::glyph_text(&band, p(x)? as u32, p(y)? as u32 - bar::BAND_TOP)
                );
            }
            Ok(())
        }
        Some("bar") => {
            // Every card's count over time: --video V --bank BANK --start S
            // --end E (video seconds) [--origin O] [--fps F] [--out FILE].
            let video = flag(args, "--video")?;
            let (cards, digits) = bar::load_bank(&flag(args, "--bank")?)?;
            let num = |name: &str, default: Option<f64>| -> Result<f64, String> {
                match optional(args, name) {
                    Some(v) => v.parse().map_err(|e| format!("{name}: {e}")),
                    None => default.ok_or(format!("{name} required")),
                }
            };
            let (start, end) = (num("--start", None)?, num("--end", None)?);
            let origin = num("--origin", Some(start))?;
            let fps = num("--fps", Some(2.0))?;
            let mut samples = bar::read(&video, start, end, fps, &cards, &digits)?;
            let geometry = bar::consistent(&mut samples);
            let deployed = bar::deploy_times(&samples, &geometry);
            let rel = |t: f64| ((t - origin) * 100.0).round() / 100.0;
            let mut drops_json = Vec::new();
            for (k, (name, first, events)) in
                bar::drops(&samples, &cards, 0.8).into_iter().enumerate()
            {
                let list: Vec<String> = events
                    .iter()
                    .map(|d| format!("{:.1}: {}->{}", rel(d.t), d.from, d.to))
                    .collect();
                println!(
                    "{name:<20} start {:?}  {}",
                    first.map(|f| f.0),
                    list.join(", ")
                );
                drops_json.push(serde_json::json!({"card": name, "start": first.map(|f| f.0),
                    "first_t": first.map(|f| rel(f.1)),
                    "deployed_t": deployed[k].map(rel),
                    "drops": events.iter().map(|d| serde_json::json!({"t": rel(d.t),
                        "from": d.from, "to": d.to, "after": rel(d.after), "before": rel(d.before)}))
                        .collect::<Vec<_>>()}));
            }
            if let Some(out) = optional(args, "--out") {
                let rows: Vec<serde_json::Value> = samples
                    .iter()
                    .map(|s| {
                        serde_json::json!({"t": rel(s.t), "cards": s.cards.iter().map(|c| serde_json::json!([
                            c.x, c.y, (c.score * 1000.0).round() / 1000.0,
                            c.count.map(|n| n.0), c.count.map(|n| (n.1 * 100.0).round() / 100.0),
                            c.colour.round()])).collect::<Vec<_>>()})
                    })
                    .collect();
                let names: Vec<&str> = cards.iter().map(|c| c.name.as_str()).collect();
                let doc = serde_json::json!({"origin_video_t": origin, "fps": fps,
                    "cards": names, "counts": drops_json,
                    "row": "[x, y, match, count, count_match, colour]", "samples": rows});
                std::fs::write(out, doc.to_string()).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Some("badges") => {
            // Debug: attacking-unit bars and their badge glyphs in one image:
            // --image PNG [--bottom Y].
            let image = image::open(flag(args, "--image")?)
                .map_err(|e| e.to_string())?
                .to_rgb8();
            let bottom = optional(args, "--bottom")
                .map_or(Ok(460), str::parse)
                .map_err(|e| format!("--bottom: {e}"))?;
            for badge in badges::find(&image, bottom) {
                println!(
                    "bar at ({}, {}) {} fill {:.2} ({} of {} px), {} glyphs",
                    badge.bar_x,
                    badge.bar_y,
                    badge.colour,
                    badge.fill(),
                    badge.filled,
                    badge.slot,
                    badge.glyphs.len()
                );
                for glyph in &badge.glyphs {
                    println!(
                        "{}
",
                        badges::glyph_string(glyph)
                    );
                }
            }
            Ok(())
        }
        Some("hero-track") => {
            // Attacking heroes' paths from their level badges: every --every
            // seconds (default 2), green bars whose badge reads the level of
            // exactly one hero of the army are that hero; the frame is aligned
            // to the attack's stitched base (as `locate`) and the hero's feet,
            // about 28 px below the bar, become a base tile.
            // --video V --actions A --keyframes DIR --drafts DIR --deploys D
            // --weights W --rules R --examples "VIDEO_T:BX,BY=LEVEL;..."
            // --out FILE [--attacks 1,2] [--every S].
            let video = flag(args, "--video")?;
            let actions = overlay::read_json(&flag(args, "--actions")?)?;
            let keyframes = flag(args, "--keyframes")?;
            let drafts = flag(args, "--drafts")?;
            let deploys = overlay::read_json(&flag(args, "--deploys")?)?;
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let sizes = overlay::sizes(&flag(args, "--rules")?)?;
            let every: f64 = optional(args, "--every")
                .map_or(Ok(2.0), str::parse)
                .map_err(|e| format!("--every: {e}"))?;
            let parse = |s: &str| s.trim().parse::<f64>().map_err(|e| format!("{s}: {e}"));
            // Digit templates from known badges.
            let mut examples = Vec::new();
            for example in optional(args, "--examples").ok_or("--examples")?.split(';') {
                let (at, level) = example.split_once('=').ok_or("example is T:BX,BY=LEVEL")?;
                let (t, xy) = at.split_once(':').ok_or("example is T:BX,BY=LEVEL")?;
                let (bx, by) = xy.split_once(',').ok_or("example is T:BX,BY=LEVEL")?;
                let (t, bx, by) = (parse(t)?, parse(bx)?, parse(by)?);
                let rgb = video::frame_at(&video, t, 1280, 576)?;
                let badge = badges::find(&rgb, 460)
                    .into_iter()
                    .min_by_key(|b| {
                        (b.bar_x as i64 - bx as i64).abs() + (b.bar_y as i64 - by as i64).abs()
                    })
                    .ok_or_else(|| format!("no badge in the frame at {t}"))?;
                examples.push((badge, level.trim().to_owned()));
            }
            let min_similarity: f64 = optional(args, "--min-similarity")
                .map_or(Ok(0.8), str::parse)
                .map_err(|e| format!("--min-similarity: {e}"))?;
            let mut mask = hud::load_for(&keyframes.join("x"))
                .unwrap_or_else(|| image::GrayImage::new(1280, 576));
            for y in 460..576 {
                for x in 0..1280 {
                    mask.put_pixel(x, y, image::Luma([255]));
                }
            }
            let options = layout::Options {
                threshold: 0.3,
                mask: Some(&mask),
                bank: None,
                caps_dir: None,
            };
            let mut report = Vec::new();
            for attack in actions["attacks"]
                .as_array()
                .ok_or("actions without attacks")?
            {
                let n = attack["attack"].as_i64().ok_or("attack without number")?;
                if optional(args, "--attacks")
                    .is_some_and(|list| !list.split(',').any(|a| a == n.to_string()))
                {
                    continue;
                }
                let Some(stitched) = deploys["attacks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|a| a["attack"].as_i64() == Some(n))
                else {
                    continue;
                };
                let base_tiles = deploy::layout_tiles(&stitched["base"]);
                let inventory =
                    overlay::read_json(&drafts.join(format!("attack-{n:02}.blocked.json")))?
                        ["battle"]["inventory"]
                        .clone();
                // Heroes whose level no other hero of the army shares.
                let levels: Vec<(String, String)> = inventory["heroes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|h| h.as_str())
                    .filter_map(|h| {
                        inventory["read_levels"][h]
                            .as_i64()
                            .map(|l| (h.to_owned(), l.to_string()))
                    })
                    .collect();
                let unique: Vec<(String, String)> = levels
                    .iter()
                    .filter(|(_, l)| levels.iter().filter(|(_, m)| m == l).count() == 1)
                    .cloned()
                    .collect();
                let origin = attack["origin_video_t"].as_f64().unwrap_or(0.0);
                let end = attack["video_t_end"].as_f64().unwrap_or(origin + 180.0);
                println!(
                    "attack {n}: tracking {}",
                    unique
                        .iter()
                        .map(|(h, l)| format!("{h} ({l})"))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                let mut tracks: Vec<(String, Vec<serde_json::Value>)> = unique
                    .iter()
                    .map(|(h, _)| (h.clone(), Vec::new()))
                    .collect();
                let mut t = origin;
                while t <= end {
                    let rgb = video::frame_at(&video, t, 1280, 576)?;
                    if std::env::var_os("TRACK_DEBUG").is_some() {
                        for b in badges::find(&rgb, 460) {
                            eprintln!(
                                "{t:.1} bar ({}, {}) {} masked {} read {:?}",
                                b.bar_x,
                                b.bar_y,
                                b.colour,
                                mask.get_pixel(b.bar_x, b.bar_y).0[0],
                                examples
                                    .iter()
                                    .map(|(e, level)| format!(
                                        "{level}:{:.2}",
                                        badges::similarity(e, &b)
                                    ))
                                    .collect::<Vec<_>>()
                            );
                        }
                    }
                    let seen: Vec<(String, badges::Badge)> = badges::find(&rgb, 460)
                        .into_iter()
                        .filter(|b| b.colour != 'r' || b.fill() < 0.35)
                        .filter(|b| mask.get_pixel(b.bar_x, b.bar_y).0[0] == 0)
                        .filter_map(|b| {
                            // The example badge it matches best, if that level is
                            // one hero's alone and the match is close.
                            let (level, score) = examples
                                .iter()
                                .map(|(e, level)| (level, badges::similarity(e, &b)))
                                .max_by(|a, c| a.1.total_cmp(&c.1))?;
                            let hero = unique.iter().find(|(_, l)| l == level)?;
                            (score >= min_similarity).then(|| (hero.0.clone(), b))
                        })
                        .collect();
                    if !seen.is_empty() {
                        if let Some((grid, dx, dy)) =
                            align_frame(&model, &classes, &sizes, &rgb, &options, &base_tiles)?
                        {
                            for (hero, badge) in seen {
                                let px = badge.bar_x as f64 + badge.slot as f64 / 2.0;
                                let py = badge.bar_y as f64 + 28.0;
                                let (gx, gy) = grid.unproject(px, py);
                                let rel = ((t - origin) * 100.0).round() / 100.0;
                                if let Some((_, track)) =
                                    tracks.iter_mut().find(|(h, _)| *h == hero)
                                {
                                    track.push(serde_json::json!([
                                        rel,
                                        ((gx + dx as f64) * 10.0).round() / 10.0,
                                        ((gy + dy as f64) * 10.0).round() / 10.0,
                                        (badge.fill() * 100.0).round() / 100.0
                                    ]));
                                }
                            }
                        }
                    }
                    t += every;
                }
                for (hero, track) in &tracks {
                    println!("  {hero}: {} positions", track.len());
                }
                report.push(serde_json::json!({"attack": n, "origin_video_t": origin,
                    "times": "seconds from origin; [t, tile x, tile y, bar fill]",
                    "heroes": tracks.iter().map(|(h, track)| serde_json::json!({"hero": h, "track": track})).collect::<Vec<_>>()}));
            }
            std::fs::write(
                flag(args, "--out")?,
                serde_json::to_string_pretty(&serde_json::json!({"attacks": report}))
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())
        }
        Some("locate") => {
            // Base tile under screen points, for hand-checked ledgers:
            // --video V --keyframes DIR --deploys D --weights W --rules R
            // --attack N --points "VIDEO_T:PX,PY;..." (1280x576 pixels).
            let video = flag(args, "--video")?;
            let keyframes = flag(args, "--keyframes")?;
            let deploys = overlay::read_json(&flag(args, "--deploys")?)?;
            let (model, classes) = train::load(&flag(args, "--weights")?)?;
            let sizes = overlay::sizes(&flag(args, "--rules")?)?;
            let n: i64 = optional(args, "--attack")
                .ok_or("--attack N")?
                .parse()
                .map_err(|e| format!("--attack: {e}"))?;
            let attack = deploys["attacks"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|a| a["attack"].as_i64() == Some(n))
                .ok_or_else(|| format!("no attack {n} in deploys"))?;
            let base_tiles = deploy::layout_tiles(&attack["base"]);
            let mut mask = hud::load_for(&keyframes.join("x"))
                .unwrap_or_else(|| image::GrayImage::new(1280, 576));
            for y in 460..576 {
                for x in 0..1280 {
                    mask.put_pixel(x, y, image::Luma([255]));
                }
            }
            let options = layout::Options {
                threshold: 0.3,
                mask: Some(&mask),
                bank: None,
                caps_dir: None,
            };
            for point in optional(args, "--points").ok_or("--points")?.split(';') {
                let parse = |s: &str| s.trim().parse::<f64>().map_err(|e| format!("{s}: {e}"));
                let (t, xy) = point.split_once(':').ok_or("point is T:PX,PY")?;
                let (px, py) = xy.split_once(',').ok_or("point is T:PX,PY")?;
                let (t, px, py) = (parse(t)?, parse(px)?, parse(py)?);
                let rgb = video::frame_at(&video, t, 1280, 576)?;
                match align_frame(&model, &classes, &sizes, &rgb, &options, &base_tiles)? {
                    Some((grid, dx, dy)) => {
                        let (gx, gy) = grid.unproject(px, py);
                        println!(
                            "{t} ({px},{py}) -> base tile ({:.1}, {:.1})",
                            gx + dx as f64,
                            gy + dy as f64
                        );
                        // --tiles "X,Y;...": where base tiles appear in this frame.
                        for tile in optional(args, "--tiles")
                            .into_iter()
                            .flat_map(|s| s.split(';'))
                        {
                            let (x, y) = tile.split_once(',').ok_or("tile is X,Y")?;
                            let (x, y) = (parse(x)? - dx as f64, parse(y)? - dy as f64);
                            let (sx, sy) = grid.project(x, y);
                            println!("    tile {tile} -> pixel ({sx:.0}, {sy:.0})");
                        }
                    }
                    None => println!("{t} ({px},{py}) -> frame not aligned"),
                }
            }
            Ok(())
        }
        Some("hero-lives") => {
            // Real hero (and siege machine) deploy and death times from the
            // army-bar health bars, every attack: --video V --actions A
            // --keyframes DIR --drafts DIR --out FILE [--attacks 1,2].
            let video = flag(args, "--video")?;
            let actions = overlay::read_json(&flag(args, "--actions")?)?;
            let keyframes = flag(args, "--keyframes")?;
            let drafts = flag(args, "--drafts")?;
            let mut report = Vec::new();
            for attack in actions["attacks"]
                .as_array()
                .ok_or("actions without attacks")?
            {
                let n = attack["attack"].as_i64().ok_or("attack without number")?;
                if optional(args, "--attacks")
                    .is_some_and(|list| !list.split(',').any(|a| a == n.to_string()))
                {
                    continue;
                }
                let cards = overlay::read_json(&keyframes.join(format!("attack-{n:02}.json")))?;
                let bar_top = cards["army_cards"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c["box"][1].as_u64())
                    .min()
                    .ok_or("no card boxes")? as u32;
                let key_t = cards["keyframe"]["video_t"]
                    .as_f64()
                    .ok_or("keyframe without video_t")?;
                let origin = attack["origin_video_t"].as_f64().unwrap_or(key_t);
                let last_t = attack["actions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a["video_interval"][0].as_f64())
                    .fold(key_t, f64::max)
                    + 1.0;
                let inventory =
                    overlay::read_json(&drafts.join(format!("attack-{n:02}.blocked.json")))?
                        ["battle"]["inventory"]
                        .clone();
                let own_heroes: Option<Vec<String>> = inventory["heroes"].as_array().map(|a| {
                    a.iter()
                        .filter_map(|h| h.as_str().map(str::to_owned))
                        .collect()
                });
                let siege = inventory["siege"]
                    .as_object()
                    .and_then(|s| s.keys().next().cloned());
                let templates =
                    hero_templates(&cards, &keyframes, own_heroes.as_deref(), siege.as_deref())?;
                let samples = heroes::read(
                    &video,
                    origin - 3.0,
                    last_t + 60.0,
                    4.0,
                    bar_top,
                    &templates,
                )?;
                let lives = heroes::lives(&samples, &heroes::deploy_times(&samples, origin - 3.0));
                println!("attack {n}:");
                let mut out = Vec::new();
                let rel = |t: f64| ((t - origin) * 100.0).round() / 100.0;
                for life in lives {
                    let spans: Vec<String> = life
                        .alive
                        .iter()
                        .map(|a| {
                            format!(
                                "{:.2}-{:.2} (start {:.2}, min {:.2})",
                                rel(a.0),
                                rel(a.1),
                                a.3,
                                a.2
                            )
                        })
                        .collect();
                    println!(
                        "  {:16} deployed {:7.2}  bar {}{}",
                        life.hero,
                        rel(life.deployed),
                        spans.join(", "),
                        if life.dead_at_end {
                            ", dead at end"
                        } else {
                            ""
                        }
                    );
                    // The health-bar fill at every well-matched sample after
                    // deploying (null: no bar), for comparing health over time.
                    let index = samples
                        .first()
                        .and_then(|s| s.cards.iter().position(|c| c.0 == life.hero));
                    let trace: Vec<serde_json::Value> = index
                        .map(|h| {
                            samples
                                .iter()
                                .filter(|s| s.t >= life.deployed && s.cards[h].3 > 0.5)
                                .map(|s| {
                                    serde_json::json!([
                                        rel(s.t),
                                        s.cards[h].4.map(|f| (f * 100.0).round() / 100.0)
                                    ])
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(serde_json::json!({"hero": life.hero, "deployed": rel(life.deployed),
                        "trace": trace,
                        "alive": life.alive.iter().map(|a| serde_json::json!(
                            {"from": rel(a.0), "to": rel(a.1), "min_fill": (a.2 * 100.0).round() / 100.0, "start_fill": (a.3 * 100.0).round() / 100.0}))
                            .collect::<Vec<_>>(),
                        "dead_at_end": life.dead_at_end}));
                }
                report.push(serde_json::json!({"attack": n, "origin_video_t": origin,
                    "times": "seconds from origin", "heroes": out}));
            }
            let out = flag(args, "--out")?;
            std::fs::write(&out, serde_json::json!({"attacks": report}).to_string())
                .map_err(|e| format!("{}: {e}", out.display()))
        }
        Some("hero-check") => {
            // Hero health-bar timeline for one attack: --video V --cards attack-NN.json
            // --start S --end E.
            let video = flag(args, "--video")?;
            let cards_path = flag(args, "--cards")?;
            let cards = overlay::read_json(&cards_path)?;
            let dir = cards_path.parent().ok_or("cards file without folder")?;
            let number = |name: &str| -> Result<f64, String> {
                optional(args, name)
                    .ok_or_else(|| format!("missing {name}"))?
                    .parse()
                    .map_err(|e| format!("{name}: {e}"))
            };
            let templates = hero_templates(&cards, dir, None, None)?;
            let bar_top = cards["army_cards"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["box"][1].as_u64())
                .min()
                .ok_or("no card boxes")? as u32;
            let samples = heroes::read(
                &video,
                number("--start")?,
                number("--end")?,
                4.0,
                bar_top,
                &templates,
            )?;
            for s in &samples {
                let line: Vec<String> = s
                    .cards
                    .iter()
                    .map(|c| {
                        format!(
                            "{}:{:.2}{}@{},{}",
                            &c.0[..4],
                            c.3,
                            c.4.map_or("-".to_owned(), |f| format!("+{:.2}", f)),
                            c.1,
                            c.2
                        )
                    })
                    .collect();
                println!("{:8.2} {}", s.t, line.join("  "));
            }
            println!(
                "deploys {:?}",
                heroes::deploy_times(&samples, number("--start")?)
            );
            Ok(())
        }
        Some("deploy-check") => {
            // Tap-disc locator against hand-placed deploy points:
            // --video V --truth position-truth.json [--mask M].
            let video = flag(args, "--video")?;
            let truth = overlay::read_json(&flag(args, "--truth")?)?;
            let mask = optional(args, "--mask")
                .map(|m| {
                    image::open(m)
                        .map(|i| i.to_luma8())
                        .map_err(|e| format!("{m}: {e}"))
                })
                .transpose()?;
            let (w, h) = (1280, 576);
            let mut errors = Vec::new();
            for p in truth["positions"]
                .as_array()
                .ok_or("truth without positions")?
            {
                let t = p["video_t"].as_f64().ok_or("position without video_t")?;
                let (tx, ty) = (
                    p["screen"][0].as_f64().unwrap_or(0.0),
                    p["screen"][1].as_f64().unwrap_or(0.0),
                );
                let before = video::frame_at(&video, t - 0.25, w, h)?;
                let after = [0.0, 0.1, 0.2]
                    .iter()
                    .map(|d| video::frame_at(&video, t + d, w, h))
                    .collect::<Result<Vec<_>, _>>()?;
                let gone = video::frame_at(&video, t + 0.65, w, h)?;
                let found = deploy::locate(
                    &before,
                    &after,
                    &[9.0, 11.0, 13.0, 15.0],
                    mask.as_ref(),
                    &[],
                    Some(&gone),
                );
                match found {
                    Some((x, y, r, score)) => {
                        let error = ((x - tx).powi(2) + (y - ty).powi(2)).sqrt();
                        errors.push(error);
                        println!(
                            "attack {} {} t={t}: found ({x:.0}, {y:.0}) r {r} score {score:.1}; truth ({tx:.0}, {ty:.0}) +-{}; error {error:.0} px",
                            p["attack"], p["card"], p["uncertainty_pixels"]
                        );
                    }
                    None => println!("attack {} {} t={t}: nothing found", p["attack"], p["card"]),
                }
            }
            errors.sort_by(f64::total_cmp);
            if let Some(median) = errors.get(errors.len() / 2) {
                println!("median error {median:.0} px over {}", errors.len());
            }
            Ok(())
        }
        Some("frames") => {
            // Dump frames for inspection: --video V --times t1,t2,... --size WxH --out DIR.
            let video = flag(args, "--video")?;
            let out = flag(args, "--out")?;
            let (w, h) = optional(args, "--size")
                .unwrap_or("1280x576")
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
                .ok_or("--size must be WxH")?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            for t in optional(args, "--times")
                .ok_or("missing --times")?
                .split(',')
            {
                let t: f64 = t.parse().map_err(|e| format!("--times: {e}"))?;
                let frame = video::frame_at(&video, t, w, h)?;
                let path = out.join(format!("t{t:08.2}.png"));
                frame
                    .save(&path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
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
