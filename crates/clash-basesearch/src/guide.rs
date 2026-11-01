//! Build guide: one self-contained HTML page for placing a layout in the game's
//! layout editor. The page (`guide.html`) draws the base the way the editor
//! shows it (an isometric diamond, Town Hall side as in the game), walks
//! through the build in steps, and lists the hero on each banner, Clan Castle
//! troops, Guardian, Spell Tower, Inferno and X-Bow modes and the direction
//! each Air Sweeper faces. This module only collects the layout as JSON for
//! that page.
//!
//! Coordinates are layout tiles 0..43: tile (0, 0) is the top corner of the
//! in-game diamond, x runs toward the right corner and y toward the left one.
//! A building's position is its tile nearest the top corner.
use std::path::Path;

use crate::json::{self, Json};

const TEMPLATE: &str = include_str!("guide.html");
const PLACEHOLDER: &str = "/*GUIDE_DATA*/null";

/// Air Sweepers without a mode face east (+x) in the engine.
const DEFAULT_FACING: &str = "E";

fn text(value: Option<&Json>) -> String {
    match value {
        Some(Json::Num(n)) => format!("{n}"),
        Some(Json::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

fn string(value: &str) -> Json {
    Json::Str(value.to_owned())
}

/// The mode as the game's settings name it.
fn mode_label(key: &str, mode: &str) -> String {
    let label = match (key, mode) {
        (_, "") => "",
        ("st", "rage") => "Rage",
        ("st", "poison") => "Poison",
        ("st", "invis") => "Invisibility",
        ("inferno", "single") => "Single target",
        ("inferno", "multi") => "Multi target",
        ("xbow", "both") => "Ground and air",
        ("xbow", "ground") => "Ground only",
        _ => mode,
    };
    label.to_owned()
}

/// The page's data: every building and trap with name, size, level and mode,
/// the hero assigned to each banner (heroes in order, banners in layout order,
/// as the engine assigns them), walls and the defense setup.
fn guide_data(layout: &Json, rules: &Json, title: &str, note: Option<&str>, source: &str) -> Json {
    let info = |table: &str, key: &str| -> (String, f64) {
        let entry = rules.get(table).and_then(|t| t.get(key));
        (
            entry
                .and_then(|e| e.get("name"))
                .and_then(Json::opt_str)
                .unwrap_or(key)
                .to_owned(),
            entry.and_then(|e| e.get("size")).map_or(1.0, Json::f64),
        )
    };
    let levels = layout.get("levels");
    let heroes: Vec<String> = layout
        .get("heroes")
        .map_or(&[][..], Json::arr)
        .iter()
        .map(|h| text(Some(h)))
        .collect();
    let mut banner = 0;
    let mut pieces = Vec::new();
    for (table, list, kind) in [
        ("buildings", "buildings", "building"),
        ("trap_footprints", "traps", "trap"),
    ] {
        for item in layout.get(list).map_or(&[][..], Json::arr) {
            let key = item.at("key").str();
            let (name, size) = info(table, key);
            let level_key = if kind == "trap" {
                format!("trap:{key}")
            } else {
                key.to_owned()
            };
            let level = match item.get("level") {
                Some(level) => text(Some(level)),
                None => text(levels.and_then(|l| l.get(&level_key).or_else(|| l.get(key)))),
            };
            let mode = text(item.get("mode"));
            let mut fields = vec![
                ("kind".to_owned(), string(kind)),
                ("key".to_owned(), string(key)),
                ("name".to_owned(), string(&name)),
                ("size".to_owned(), Json::Num(size)),
                ("x".to_owned(), Json::Num(item.at("x").f64())),
                ("y".to_owned(), Json::Num(item.at("y").f64())),
                ("level".to_owned(), string(&level)),
                ("mode".to_owned(), string(&mode)),
                ("mode_label".to_owned(), string(&mode_label(key, &mode))),
            ];
            if key == "sweeper" {
                let facing = if mode.is_empty() {
                    DEFAULT_FACING
                } else {
                    &mode
                };
                fields.push(("facing".to_owned(), string(facing)));
            }
            if key == "banner" {
                let hero = heroes.get(banner).cloned().unwrap_or_default();
                fields.push(("hero".to_owned(), string(&hero)));
                banner += 1;
            }
            pieces.push(Json::Obj(fields));
        }
    }
    let walls: Vec<Json> = layout
        .get("walls")
        .map_or(&[][..], Json::arr)
        .iter()
        .map(|w| Json::Arr(vec![w.arr()[0].clone(), w.arr()[1].clone()]))
        .collect();
    let strings = |key: &str| -> Json {
        Json::Arr(
            layout
                .get(key)
                .map_or(&[][..], Json::arr)
                .iter()
                .map(|v| string(&text(Some(v))))
                .collect(),
        )
    };
    Json::Obj(vec![
        ("title".to_owned(), string(title)),
        ("heading".to_owned(), string(title)),
        ("note".to_owned(), note.map_or(Json::Null, string)),
        ("source".to_owned(), string(source)),
        (
            "town_hall".to_owned(),
            string(&text(layout.get("town_hall"))),
        ),
        (
            "wall_level".to_owned(),
            string(&text(layout.get("wall_level"))),
        ),
        ("pieces".to_owned(), Json::Arr(pieces)),
        ("walls".to_owned(), Json::Arr(walls)),
        ("heroes".to_owned(), strings("heroes")),
        (
            "hero_levels".to_owned(),
            layout.get("hero_levels").cloned().unwrap_or(Json::Null),
        ),
        ("cc_troops".to_owned(), strings("cc_troops")),
        ("guardian".to_owned(), string(&text(layout.get("guardian")))),
    ])
}

/// Write `guide.html` for `layout` into `out`, using the base rules for
/// names and footprint sizes. `note` is shown under the title (for example
/// how the layout scored).
pub fn write_guide(
    layout_path: &Path,
    rules_path: &Path,
    out: &Path,
    note: Option<&str>,
) -> Result<(), String> {
    let load = |path: &Path| -> Result<Json, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        json::parse(&text).map_err(|e| format!("{}: {e:?}", path.display()))
    };
    let layout = load(layout_path)?;
    let rules = load(rules_path)?;
    // The file name: generated layouts inherit their template's `name`.
    let title = layout_path
        .file_stem()
        .map_or_else(|| "layout".to_owned(), |s| s.to_string_lossy().into_owned());
    let source = layout_path.display().to_string().replace('\\', "/");
    let data = guide_data(&layout, &rules, &title, note, &source);
    // Keep "</script>" out of the inline data.
    let encoded = crate::util::encode(&data).replace("</", "<\\/");
    let page = TEMPLATE
        .replacen(
            "<title>Base Build Guide</title>",
            &format!("<title>{}</title>", escape(&title)),
            1,
        )
        .replacen(PLACEHOLDER, &encoded, 1);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(out.join("guide.html"), format!("<!doctype html>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\n{page}"))
        .map_err(|e| e.to_string())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_carries_every_building_wall_trap_and_banner_hero() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let layout_path = root.join("data/source/reference-bases/your-base.json");
        let rules = json::parse(
            &std::fs::read_to_string(root.join("data/generated/base_rules.json")).unwrap(),
        )
        .unwrap();
        let layout = json::parse(&std::fs::read_to_string(&layout_path).unwrap()).unwrap();
        let data = guide_data(&layout, &rules, "your-base", None, "your-base.json");
        let count = |key: &str| layout.get(key).map_or(0, |v| v.arr().len());
        let pieces = data.at("pieces").arr();
        let kind = |k: &str| pieces.iter().filter(|p| p.at("kind").str() == k).count();
        assert_eq!(kind("building"), count("buildings"));
        assert_eq!(kind("trap"), count("traps"));
        assert_eq!(data.at("walls").arr().len(), count("walls"));
        let heroes: Vec<&str> = pieces
            .iter()
            .filter(|p| p.at("key").str() == "banner")
            .map(|p| p.at("hero").str())
            .collect();
        let expected: Vec<&str> = layout.at("heroes").arr().iter().map(Json::str).collect();
        assert_eq!(heroes, expected[..heroes.len()]);
        assert!(pieces
            .iter()
            .filter(|p| p.at("key").str() == "sweeper")
            .all(|p| !p.at("facing").str().is_empty()));

        let out = std::env::temp_dir().join(format!("clash-guide-test-{}", std::process::id()));
        write_guide(
            &layout_path,
            &root.join("data/generated/base_rules.json"),
            &out,
            Some("note"),
        )
        .unwrap();
        let html = std::fs::read_to_string(out.join("guide.html")).unwrap();
        std::fs::remove_dir_all(&out).ok();
        assert!(html.contains("<title>your-base</title>"));
        assert!(!html.contains(PLACEHOLDER));
    }
}
