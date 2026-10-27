//! Observed-replay files for `clash fidelity observed` from a video's deploys.
//!
//! The layout is the stitched base (overlapping footprints keep the first
//! object), with the Town Hall's cap levels, no traps and an empty Clan Castle:
//! the video shows none of those, so they are declared assumptions in the
//! file. Deployments and spells come from located taps; times are seconds from
//! the attack's origin (the card reader's battle start); the real destruction
//! curve is the damage counter sampled every 2 s.

use std::collections::HashSet;
use std::path::Path;

use serde_json::{json, Value};

use crate::overlay::read_json;

/// Heroes assumed on defense (four defend from the Hero Hall at TH16+).
const DEFENDING_HEROES: [&str; 4] = [
    "Barbarian King",
    "Archer Queen",
    "Grand Warden",
    "Royal Champion",
];

fn layout(
    stitched: &Value,
    sizes: &[(String, f64)],
    caps: &Value,
    town_hall: u32,
    name: &str,
) -> Value {
    let mut occupied: HashSet<(i64, i64)> = HashSet::new();
    let mut buildings = Vec::new();
    let mut dropped = 0;
    for b in stitched["buildings"].as_array().into_iter().flatten() {
        let key = b["key"].as_str().unwrap_or("");
        let (x, y) = (b["x"].as_i64().unwrap_or(0), b["y"].as_i64().unwrap_or(0));
        let s = sizes.iter().find(|(k, _)| k == key).map_or(1.0, |s| s.1) as i64;
        let cells: Vec<(i64, i64)> = (0..s)
            .flat_map(|i| (0..s).map(move |j| (x + i, y + j)))
            .collect();
        if cells
            .iter()
            .any(|c| occupied.contains(c) || c.0 < 0 || c.1 < 0 || c.0 >= 44 || c.1 >= 44)
        {
            dropped += 1;
            continue;
        }
        occupied.extend(cells);
        buildings.push(json!({"key": key, "x": x, "y": y}));
    }
    let walls: Vec<Value> = stitched["walls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| {
            let (x, y) = (w[0].as_i64().unwrap_or(-1), w[1].as_i64().unwrap_or(-1));
            (0..44).contains(&x) && (0..44).contains(&y) && occupied.insert((x, y))
        })
        .cloned()
        .collect();
    json!({
        "name": name,
        "notes": format!(
            "Stitched from video frames by clash-vision deploys (detector det-v3, grid fit, \
             whole-tile alignment across frames). {dropped} overlapping or out-of-village \
             buildings dropped. ASSUMED, not observed: Town Hall {town_hall} cap levels for every \
             building, wall and hero; defending heroes {DEFENDING_HEROES:?}; no traps; empty \
             Clan Castle."),
        "town_hall": town_hall,
        "levels": caps["levels"],
        "wall_level": caps["wall_level"],
        "heroes": DEFENDING_HEROES,
        "hero_levels": caps["hero_levels"],
        "cc_troops": [],
        "traps": [],
        "buildings": buildings,
        "walls": walls,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    deploys: &Path,
    actions: &Path,
    drafts: &Path,
    cards: &Path,
    caps_dir: &Path,
    rules: &Path,
    town_hall: u32,
    out: &Path,
    out_rel: &str,
    hero_lives: Option<&Value>,
) -> Result<Vec<String>, String> {
    let deploys = read_json(deploys)?;
    let actions = read_json(actions)?;
    let sizes = crate::overlay::sizes(rules)?;
    let caps = read_json(&caps_dir.join(format!("th{town_hall}.json")))?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut written = Vec::new();
    for attack in deploys["attacks"].as_array().into_iter().flatten() {
        let n = attack["attack"]
            .as_i64()
            .ok_or("deploys attack without number")?;
        let origin = actions["attacks"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["attack"].as_i64() == Some(n))
            .and_then(|a| a["origin_video_t"].as_f64())
            .ok_or_else(|| format!("no origin for attack {n}"))?;
        let draft = read_json(&drafts.join(format!("attack-{n:02}.blocked.json")))?;
        let card_file = read_json(&cards.join(format!("attack-{n:02}.json")))?;
        let name = format!("video-attack-{n:02}");
        let layout_name = format!("{name}-layout.json");
        let layout = layout(&attack["base"], &sizes, &caps, town_hall, &name);
        std::fs::write(
            out.join(&layout_name),
            serde_json::to_string_pretty(&layout).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        let inventory = &draft["battle"]["inventory"];
        let cc_only = |spell: &str| {
            inventory["cc_spells"].get(spell).is_some() && inventory["spells"].get(spell).is_none()
        };
        let (mut deployments, mut spells) = (Vec::new(), Vec::new());
        for tap in attack["actions"].as_array().into_iter().flatten() {
            let (Some(u), Some(v)) = (tap["tile"][0].as_f64(), tap["tile"][1].as_f64()) else {
                continue;
            };
            if !u.is_finite() || !v.is_finite() {
                continue;
            }
            let card = tap["card"].as_str().unwrap_or("");
            let t = (tap["video_t"].as_f64().unwrap_or(0.0) - origin).max(0.0);
            let t = (t * 100.0).round() / 100.0;
            let (x, y) = ((u * 10.0).round() / 10.0, (v * 10.0).round() / 10.0);
            let quality = format!(
                "tap disc {}; grid {}",
                tap["disc_score"], tap["grid_source"]
            );
            if card.ends_with("Spell") {
                // One entry per cast: a tap whose count dropped by 2-3 (quick
                // repeated taps on one spot) is that many spells there.
                for _ in 0..tap["count"].as_u64().unwrap_or(1).max(1) {
                    spells.push(json!({"spell": card, "t": t, "x": x, "y": y,
                        "origin": if cc_only(card) { "clan castle" } else { "brewed" },
                        "pos_quality": quality}));
                }
            } else {
                deployments.push(json!({"unit": card, "count": tap["count"], "t": t, "x": x,
                    "y": y, "pos_quality": quality}));
            }
        }
        // Revives cast onto a downed hero's icon leave no battlefield tap;
        // the hero's card shows them: its health bar returns at about 70%
        // (the Revive's heal) after at least 3 s without one.
        let mut lives_out = Value::Null;
        if let Some(lives) = hero_lives.and_then(|l| {
            l["attacks"]
                .as_array()?
                .iter()
                .find(|a| a["attack"].as_i64() == Some(n))
        }) {
            lives_out = lives["heroes"].clone();
            let stocked = inventory["spells"]["Revive Spell"].as_u64().unwrap_or(0) as usize;
            let tapped = spells
                .iter()
                .filter(|s| s["spell"] == "Revive Spell")
                .count();
            let mut found: Vec<(f64, String)> = Vec::new();
            for hero in lives["heroes"].as_array().into_iter().flatten() {
                let name = hero["hero"].as_str().unwrap_or("");
                let own = inventory["heroes"].as_array().into_iter().flatten();
                if !own.into_iter().any(|h| h == name) {
                    continue; // siege machines also have card bars
                }
                let alive: Vec<&Value> = hero["alive"].as_array().into_iter().flatten().collect();
                for pair in alive.windows(2) {
                    let (gap_from, from) = (pair[0]["to"].as_f64(), pair[1]["from"].as_f64());
                    let start = pair[1]["start_fill"].as_f64().unwrap_or(0.0);
                    if let (Some(a), Some(b)) = (gap_from, from) {
                        if b - a >= 3.0 && (0.55..=0.8).contains(&start) {
                            found.push((b, name.to_owned()));
                        }
                    }
                }
            }
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (t, hero) in found.into_iter().take(stocked.saturating_sub(tapped)) {
                let t = ((t - 0.25).max(0.0) * 100.0).round() / 100.0;
                spells.push(json!({"spell": "Revive Spell", "t": t, "hero": hero,
                    "origin": "brewed",
                    "pos_quality": "cast on the downed hero's icon; time from its card's \
                                    health bar returning at about 70%"}));
            }
            spells.sort_by(|a, b| {
                a["t"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .total_cmp(&b["t"].as_f64().unwrap_or(0.0))
            });
        }
        // Real destruction every 2 s from the damage counter.
        let series: Vec<(f64, f64)> = card_file["damage_series"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p["video_t"].as_f64()? - origin, p["percent"].as_f64()?)))
            .collect();
        let mut curve = Vec::new();
        let end = series.last().map_or(0.0, |s| s.0);
        let mut t = 0.0;
        while t <= end + 1e-9 {
            let pct = series
                .iter()
                .filter(|s| s.0 <= t + 1e-9)
                .map(|s| s.1)
                .fold(0.0, f64::max);
            curve.push(json!({"t": t, "pct": pct}));
            t += 2.0;
        }
        let replay = json!({
            "battle": {
                "attacker": draft["battle"]["attacker"],
                "attacker_th": draft["battle"]["attacker_th"],
                "inventory": inventory,
                "result": draft["battle"]["result"],
            },
            "source": {
                "video": "WRFPgMQfRmI (deleted after extraction)",
                "layout": format!("{out_rel}/{layout_name}"),
                "levels": "layout",
                "time_base": format!("t = video seconds - {origin} (card reader's attack origin)"),
                "tile_coords": "layout tiles 0..43; drops outside the base fall outside 0..43",
                "missing": "Clan Castle troop releases are not extracted; hero abilities \
                            are grey-card times (ability or death)",
            },
            "deployments": deployments,
            "spells": spells,
            "hero_abilities": attack["hero_abilities"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| json!({"hero": a["hero"],
                    "t": ((a["video_t"].as_f64().unwrap_or(0.0) - origin) * 100.0).round() / 100.0,
                    "evidence": "hero card turned grey: ability or death"}))
                .collect::<Vec<_>>(),
            "destruction_every_2s": curve,
            "observed_hero_lives": lives_out,
        });
        let path = out.join(format!("{name}.json"));
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&replay).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        written.push(path.display().to_string());
    }
    Ok(written)
}
