//! Build guide: one self-contained HTML page for placing a layout in the game's
//! layout editor. A tile grid with numbered edges (flat or in the game's diamond
//! view), every building, wall and trap with its level, position and mode, the
//! defending heroes, Clan Castle troops and Guardian, and a step order.
//!
//! Coordinates are layout tiles 0..43: tile (0, 0) is the top corner of the
//! in-game diamond, x runs toward the right corner and y toward the left one.
//! A building's position is its tile nearest the top corner.
use std::fmt::Write as _;
use std::path::Path;

use crate::json::{self, Json};

const CELL: i64 = 18;
const EDGE: i64 = 26;

/// What a key is, for colour and build order.
fn category(key: &str) -> &'static str {
    match key {
        "th" | "cc" | "crafting" => "core",
        "ad" | "at" | "bt" | "cannon" | "eagle" | "inferno" | "mono" | "mortar" | "scatter"
        | "st" | "wt" | "xbow" | "sweeper" | "mat" | "ric" | "tesla" | "firespitter"
        | "revenge" | "swt" | "mtower" | "ms" | "bh" => "defense",
        "gm" | "ec" | "dd" | "gs" | "es" | "ds" => "resource",
        _ => "army",
    }
}

fn step(key: &str) -> usize {
    match category(key) {
        "core" => 0,
        "defense" => 1,
        "resource" => 3,
        _ => 2,
    }
}

struct Piece {
    key: String,
    name: String,
    size: i64,
    x: i64,
    y: i64,
    level: String,
    mode: String,
    trap: bool,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Short label drawn on a building: initials of its name, at most three.
fn short(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() == 1 {
        return words[0].chars().take(3).collect();
    }
    words
        .iter()
        .filter_map(|w| w.chars().next())
        .take(3)
        .collect()
}

fn text(value: Option<&Json>) -> String {
    match value {
        Some(Json::Num(n)) => format!("{n}"),
        Some(Json::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Write `guide.html` for `layout` into `out`, using the base rules for
/// names and footprint sizes.
pub fn write_guide(layout_path: &Path, rules_path: &Path, out: &Path) -> Result<(), String> {
    let load = |path: &Path| -> Result<Json, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        json::parse(&text).map_err(|e| format!("{}: {e:?}", path.display()))
    };
    let layout = load(layout_path)?;
    let rules = load(rules_path)?;
    let info = |table: &str, key: &str| -> (String, i64) {
        let entry = rules.get(table).and_then(|t| t.get(key));
        (
            entry
                .and_then(|e| e.get("name"))
                .and_then(Json::opt_str)
                .unwrap_or(key)
                .to_owned(),
            entry
                .and_then(|e| e.get("size"))
                .map_or(1, |s| s.f64() as i64),
        )
    };
    let levels = layout.get("levels");
    let mut pieces = Vec::new();
    for (table, list, trap) in [("buildings", "buildings", false), ("traps", "traps", true)] {
        for item in layout.get(list).map_or(&[][..], Json::arr) {
            let key = item.at("key").str().to_owned();
            let (name, size) = info(table, &key);
            let level = match item.get("level") {
                Some(level) => text(Some(level)),
                None => text(levels.and_then(|l| l.get(&key))),
            };
            pieces.push(Piece {
                name,
                size,
                x: item.at("x").f64() as i64,
                y: item.at("y").f64() as i64,
                level,
                mode: text(item.get("mode")),
                trap,
                key,
            });
        }
    }
    let walls: Vec<(i64, i64)> = layout
        .get("walls")
        .map_or(&[][..], Json::arr)
        .iter()
        .map(|w| (w.arr()[0].f64() as i64, w.arr()[1].f64() as i64))
        .collect();
    // The file name: generated layouts inherit their template's `name`.
    let name = layout_path
        .file_stem()
        .map_or_else(|| "layout".to_owned(), |s| s.to_string_lossy().into_owned());
    let town_hall = text(layout.get("town_hall"));

    // Grid, walls, buildings, traps.
    let side = 44 * CELL + 2 * EDGE;
    let mut svg = String::new();
    let _ = write!(
        svg,
        "<svg id=\"map\" viewBox=\"0 0 {side} {side}\" width=\"{side}\" height=\"{side}\" role=\"img\" aria-label=\"Layout grid\"><g id=\"plane\">"
    );
    for i in 0..44 {
        let at = EDGE + i * CELL + CELL / 2;
        let class = if i % 5 == 0 { "num major" } else { "num" };
        for (x, y) in [
            (at, EDGE - 8),
            (at, side - EDGE + 16),
            (EDGE - 13, at + 4),
            (side - EDGE + 13, at + 4),
        ] {
            let _ = write!(
                svg,
                "<text class=\"{class}\" x=\"{x}\" y=\"{y}\" text-anchor=\"middle\">{i}</text>"
            );
        }
    }
    for i in 0..=44 {
        let p = EDGE + i * CELL;
        let class = if i % 5 == 0 { "grid major" } else { "grid" };
        let _ = write!(
            svg,
            "<line class=\"{class}\" x1=\"{p}\" y1=\"{EDGE}\" x2=\"{p}\" y2=\"{}\"/><line class=\"{class}\" x1=\"{EDGE}\" y1=\"{p}\" x2=\"{}\" y2=\"{p}\"/>",
            side - EDGE,
            side - EDGE
        );
    }
    let _ = write!(svg, "<g class=\"layer-walls\">");
    for (x, y) in &walls {
        let _ = write!(
            svg,
            "<rect class=\"wall\" x=\"{}\" y=\"{}\" width=\"{CELL}\" height=\"{CELL}\"><title>Wall ({x}, {y})</title></rect>",
            EDGE + x * CELL,
            EDGE + y * CELL
        );
    }
    let _ = write!(svg, "</g>");
    for trap in [false, true] {
        let layer = if trap {
            "layer-traps"
        } else {
            "layer-buildings"
        };
        let _ = write!(svg, "<g class=\"{layer}\">");
        for piece in pieces.iter().filter(|p| p.trap == trap) {
            let px = EDGE + piece.x * CELL;
            let py = EDGE + piece.y * CELL;
            let w = piece.size * CELL;
            let class = if trap {
                "trap".to_owned()
            } else {
                format!("b {}", category(&piece.key))
            };
            let mut tip = format!("{} ({}, {})", piece.name, piece.x, piece.y);
            if !piece.level.is_empty() {
                let _ = write!(tip, " level {}", piece.level);
            }
            if !piece.mode.is_empty() {
                let _ = write!(tip, " mode {}", piece.mode);
            }
            let _ = write!(
                svg,
                "<g class=\"piece\"><rect class=\"{class}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\"/><title>{}</title>",
                px + 1,
                py + 1,
                w - 2,
                w - 2,
                escape(&tip)
            );
            if piece.size >= 2 || trap {
                let label = if trap {
                    short(&piece.name).to_lowercase()
                } else {
                    short(&piece.name)
                };
                let _ = write!(
                    svg,
                    "<text class=\"label{}\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
                    if trap { " small" } else { "" },
                    px + w / 2,
                    py + w / 2 + 4,
                    escape(&label)
                );
            }
            let _ = write!(svg, "</g>");
        }
        let _ = write!(svg, "</g>");
    }
    let _ = write!(svg, "</g></svg>");

    // Ledger in build order: core, defenses, army, economy, then traps.
    let mut order: Vec<&Piece> = pieces.iter().filter(|p| !p.trap).collect();
    order.sort_by_key(|p| (step(&p.key), p.name.clone(), p.y, p.x));
    let mut ledger = String::new();
    for (index, piece) in order.iter().enumerate() {
        let _ = write!(
            ledger,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>({}, {})</td><td>{}x{}</td><td>{}</td></tr>",
            index + 1,
            escape(&piece.name),
            escape(&piece.level),
            piece.x,
            piece.y,
            piece.size,
            piece.size,
            escape(&piece.mode)
        );
    }
    let mut traps = String::new();
    let mut trap_list: Vec<&Piece> = pieces.iter().filter(|p| p.trap).collect();
    trap_list.sort_by_key(|p| (p.name.clone(), p.y, p.x));
    for piece in trap_list {
        let _ = write!(
            traps,
            "<tr><td>{}</td><td>{}</td><td>({}, {})</td></tr>",
            escape(&piece.name),
            escape(&piece.level),
            piece.x,
            piece.y
        );
    }
    let list = |key: &str| -> String {
        let items: Vec<String> = layout
            .get(key)
            .map_or(&[][..], Json::arr)
            .iter()
            .map(|v| escape(&text(Some(v))))
            .collect();
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let banners: Vec<String> = pieces
        .iter()
        .filter(|p| p.key == "banner")
        .map(|p| format!("({}, {})", p.x, p.y))
        .collect();
    let modes: Vec<String> = order
        .iter()
        .filter(|p| !p.mode.is_empty())
        .map(|p| {
            format!(
                "{} ({}, {}): {}",
                escape(&p.name),
                p.x,
                p.y,
                escape(&p.mode)
            )
        })
        .collect();
    let guardian = text(layout.get("guardian"));

    let html = format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Build guide: {title}</title>
<style>
:root {{ --bg:#f7f6f2; --fg:#1d1d1b; --muted:#6b6a65; --line:#d9d6cc; --major:#b9b5a8; --wall:#5b5f66;
  --core:#c9a227; --defense:#c4473a; --army:#5a7fb8; --resource:#5f9e57; --trap:#8a5fb0; --panel:#ffffff; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg:#17181a; --fg:#ecebe6; --muted:#a3a29b; --line:#2c2e31; --major:#45484d;
  --wall:#9aa0a8; --panel:#202225; }} }}
body {{ margin:0; background:var(--bg); color:var(--fg); font:14px/1.45 system-ui, sans-serif; }}
main {{ max-width:1100px; margin:0 auto; padding:16px; }}
h1 {{ font-size:22px; margin:8px 0 4px; }} h2 {{ font-size:16px; margin:24px 0 8px; }}
.muted {{ color:var(--muted); }}
.controls {{ display:flex; flex-wrap:wrap; gap:12px; align-items:center; margin:12px 0; }}
.viewport {{ overflow:auto; background:var(--panel); border:1px solid var(--line); border-radius:8px; padding:8px; }}
#map {{ display:block; transform-origin:0 0; }}
#plane {{ transform-box:fill-box; transform-origin:center; transition:transform .25s; }}
body.game #plane {{ transform:scale(1, .72) rotate(45deg) scale(.72); }}
.grid {{ stroke:var(--line); stroke-width:1; }} .grid.major {{ stroke:var(--major); }}
.num {{ font-size:8px; fill:var(--muted); }} .num.major {{ font-weight:700; fill:var(--fg); }}
.wall {{ fill:var(--wall); }}
.b {{ stroke:rgba(0,0,0,.35); stroke-width:1; }}
.core {{ fill:var(--core); }} .defense {{ fill:var(--defense); }} .army {{ fill:var(--army); }} .resource {{ fill:var(--resource); }}
.trap {{ fill:none; stroke:var(--trap); stroke-width:2; stroke-dasharray:3 2; }}
.label {{ font-size:9px; font-weight:700; fill:#fff; pointer-events:none; }} .label.small {{ fill:var(--trap); font-size:7px; }}
.piece:hover rect {{ stroke:var(--fg); stroke-width:2; }}
body.hide-walls .layer-walls, body.hide-traps .layer-traps, body.hide-labels .label {{ display:none; }}
table {{ border-collapse:collapse; width:100%; background:var(--panel); }}
th, td {{ text-align:left; padding:4px 8px; border-bottom:1px solid var(--line); }}
.legend span {{ display:inline-block; width:12px; height:12px; border-radius:2px; vertical-align:middle; margin:0 4px 0 12px; }}
.cols {{ display:grid; grid-template-columns:repeat(auto-fit, minmax(300px, 1fr)); gap:16px; }}
</style></head>
<body><main>
<h1>{title}</h1>
<p class="muted">Town Hall {town_hall} · {buildings} buildings · {wall_count} walls · {trap_count} traps. Tiles are numbered 0-43 on every edge; tile (0, 0) is the top corner of the game's diamond, x runs toward the right corner, y toward the left. A building's position is its tile nearest the top corner. Hover a piece for its name, level and mode.</p>
<div class="legend muted"><span style="background:var(--core)"></span>Town Hall, Clan Castle, Crafting<span style="background:var(--defense)"></span>Defense<span style="background:var(--army)"></span>Army, upgrade and hero buildings<span style="background:var(--resource)"></span>Resource<span style="background:var(--wall)"></span>Wall<span style="border:2px dashed var(--trap)"></span>Trap</div>
<div class="controls">
<label><input type="checkbox" id="game"> Game view (diamond)</label>
<label><input type="checkbox" id="walls" checked> Walls</label>
<label><input type="checkbox" id="traps" checked> Traps</label>
<label><input type="checkbox" id="labels" checked> Labels</label>
<label>Zoom <input type="range" id="zoom" min="50" max="200" value="100"></label>
</div>
<div class="viewport">{svg}</div>
<div class="cols">
<section><h2>Steps</h2><ol>
<li>Start from an empty layout in the layout editor.</li>
<li>Place the Town Hall, Clan Castle and Crafting Station.</li>
<li>Lay every wall (toggle Traps and Labels off to see them clearly).</li>
<li>Place the defenses, then army, upgrade and hero buildings, then resources, in ledger order.</li>
<li>Place the traps.</li>
<li>Set the modes below, assign the heroes to their banners and request the Clan Castle troops.</li>
</ol></section>
<section><h2>Setup</h2>
<p><b>Defending heroes:</b> {heroes}</p>
<p><b>Hero banners:</b> {banners} (heroes in the order listed above)</p>
<p><b>Clan Castle:</b> {cc}</p>
<p><b>Guardian:</b> {guardian}</p>
<p><b>Modes:</b> {modes}</p>
</section>
</div>
<h2>Buildings, in build order</h2>
<table><thead><tr><th>#</th><th>Building</th><th>Level</th><th>Position</th><th>Size</th><th>Mode</th></tr></thead><tbody>{ledger}</tbody></table>
<h2>Traps</h2>
<table><thead><tr><th>Trap</th><th>Level</th><th>Position</th></tr></thead><tbody>{traps}</tbody></table>
<p class="muted">Generated by <code>clash basesearch guide</code> from {source}.</p>
</main>
<script>
const toggle = (id, cls, invert) => {{ const box = document.getElementById(id);
  const apply = () => document.body.classList.toggle(cls, invert ? !box.checked : box.checked);
  box.addEventListener('change', apply); apply(); }};
toggle('game', 'game', false); toggle('walls', 'hide-walls', true);
toggle('traps', 'hide-traps', true); toggle('labels', 'hide-labels', true);
const map = document.getElementById('map'), zoom = document.getElementById('zoom');
zoom.addEventListener('input', () => {{ const s = zoom.value / 100;
  map.setAttribute('width', {side} * s); map.setAttribute('height', {side} * s); }});
</script>
</body></html>
"#,
        title = escape(&name),
        buildings = order.len(),
        wall_count = walls.len(),
        trap_count = pieces.iter().filter(|p| p.trap).count(),
        heroes = list("heroes"),
        banners = if banners.is_empty() {
            "none".to_owned()
        } else {
            banners.join(", ")
        },
        cc = list("cc_troops"),
        guardian = if guardian.is_empty() {
            "none".to_owned()
        } else {
            escape(&guardian)
        },
        modes = if modes.is_empty() {
            "defaults".to_owned()
        } else {
            modes.join("; ")
        },
        source = escape(&layout_path.display().to_string()),
    );
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(out.join("guide.html"), html).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_lists_every_building_wall_and_trap() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let layout = root.join("data/source/reference-bases/your-base.json");
        let out = std::env::temp_dir().join(format!("clash-guide-test-{}", std::process::id()));
        write_guide(&layout, &root.join("data/generated/base_rules.json"), &out).unwrap();
        let html = std::fs::read_to_string(out.join("guide.html")).unwrap();
        std::fs::remove_dir_all(&out).ok();
        let document = json::parse(&std::fs::read_to_string(&layout).unwrap()).unwrap();
        let count = |key: &str| document.get(key).map_or(0, |v| v.arr().len());
        assert_eq!(html.matches("<rect class=\"wall\"").count(), count("walls"));
        assert_eq!(html.matches("<rect class=\"trap\"").count(), count("traps"));
        assert_eq!(html.matches("<rect class=\"b ").count(), count("buildings"));
        assert!(html.contains("<title>Build guide: your-base</title>"));
    }
}
