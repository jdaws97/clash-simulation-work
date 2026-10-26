//! clash-vision: trained detectors for attack-video frames (see docs/VISION_PLAN.md).

mod geometry;
mod labels;
mod overlay;
mod smoke;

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
