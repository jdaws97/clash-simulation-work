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

/// Units still to place for one bar count drop.
struct Need {
    card: String,
    t: f64,
    k: u64,
    window: (f64, f64),
}

/// A located tap from the deploys pipeline.
struct Tap {
    card: String,
    t: f64,
    x: f64,
    y: f64,
    units: u64,
    quality: String,
    used: bool,
}

/// Tap times are uncertain by about 2 s, so a drop claims taps this far
/// outside the interval its count changed in.
const SLACK: f64 = 2.5;

/// Deployments and spells from the army bar (`clash-vision bar`): each count
/// drop says when and how many of a card went down. Positions come from, in
/// order: taps of that card inside the drop's interval (widened by SLACK);
/// taps there labelled with another card of the same kind (troop or spell)
/// that no drop of their own claims (the pipeline mislabels cards); the
/// nearest tap in time within 10 s of the same card, then of any card; the
/// nearest tap of the same card at any time. Taps of a card the bar tracks
/// that no drop claims are dropped. Heroes, siege machines and Revives keep
/// their taps. Returns notes on what was filled, relabelled or dropped.
fn from_bar(
    bar: &Value,
    inventory: &Value,
    deployments: &mut Vec<Value>,
    spells: &mut Vec<Value>,
    cc_only: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut notes = Vec::new();
    let keep = |card: &str| {
        card == "Revive Spell"
            || inventory["siege"].get(card).is_some()
            || inventory["heroes"]
                .as_array()
                .is_some_and(|h| h.iter().any(|x| x == card))
    };
    let stock = |card: &str| {
        ["troops", "spells", "cc_spells"]
            .iter()
            .filter_map(|k| inventory[*k][card].as_u64())
            .sum::<u64>()
    };
    let tap = |v: &Value, card: &str, units: u64| Tap {
        card: card.to_owned(),
        t: v["t"].as_f64().unwrap_or(0.0),
        x: v["x"].as_f64().unwrap_or(0.0),
        y: v["y"].as_f64().unwrap_or(0.0),
        units,
        quality: v["pos_quality"].as_str().unwrap_or("").to_owned(),
        used: false,
    };
    let mut taps: Vec<Tap> = deployments
        .iter()
        .map(|d| {
            let card = d["unit"].as_str().unwrap_or("");
            tap(d, card, d["count"].as_u64().unwrap_or(1))
        })
        .chain(
            spells
                .iter()
                .map(|s| tap(s, s["spell"].as_str().unwrap_or(""), 1)),
        )
        .collect();
    let mut needs = Vec::new();
    let mut barred = Vec::new();
    for entry in bar["counts"].as_array().into_iter().flatten() {
        let card = entry["card"].as_str().unwrap_or("").to_owned();
        let total = stock(&card);
        if keep(&card) || total == 0 {
            continue;
        }
        let Some(start) = entry["start"].as_u64() else {
            continue;
        };
        barred.push(card.clone());
        if start < total {
            // Gone before the first reading (the card was selected or hidden).
            let first = entry["first_t"].as_f64().unwrap_or(1.0);
            needs.push(Need {
                card: card.clone(),
                t: (first / 2.0 * 100.0).round() / 100.0,
                k: total - start,
                window: (-SLACK, first + SLACK),
            });
        }
        for d in entry["drops"].as_array().into_iter().flatten() {
            let k = d["from"].as_u64().unwrap_or(0) - d["to"].as_u64().unwrap_or(0);
            needs.push(Need {
                card: card.clone(),
                t: d["t"].as_f64().unwrap_or(0.0),
                k,
                window: (
                    d["after"].as_f64().unwrap_or(0.0) - SLACK,
                    d["before"].as_f64().unwrap_or(0.0) + SLACK,
                ),
            });
        }
    }
    // A tap is an orphan when the bar tracks its card and no drop of that card
    // covers its time: it may be another card's, mislabelled.
    let orphan = |tp: &Tap| {
        barred.contains(&tp.card)
            && !needs
                .iter()
                .any(|n| n.card == tp.card && tp.t >= n.window.0 && tp.t <= n.window.1)
    };
    let orphans: Vec<bool> = taps.iter().map(orphan).collect();
    let is_spell = |card: &str| card.ends_with("Spell");
    let mut out_d = Vec::new();
    let mut out_s = Vec::new();
    let mut push = |card: &str, t: f64, x: f64, y: f64, units: u64, quality: String| {
        if is_spell(card) {
            for _ in 0..units {
                out_s.push(json!({"spell": card, "t": t, "x": x, "y": y,
                    "origin": if cc_only(card) { "clan castle" } else { "brewed" },
                    "pos_quality": quality}));
            }
        } else {
            out_d.push(json!({"unit": card, "count": units, "t": t, "x": x, "y": y,
                "pos_quality": quality}));
        }
    };
    // Claim taps in the window: own card first, then orphans of the same kind.
    for pass in 0..2 {
        for need in &mut needs {
            if need.k == 0 {
                continue;
            }
            let mut idx: Vec<usize> = (0..taps.len())
                .filter(|&i| {
                    let tp = &taps[i];
                    let label = if pass == 0 {
                        tp.card == need.card
                    } else {
                        orphans[i] && !keep(&tp.card) && is_spell(&tp.card) == is_spell(&need.card)
                    };
                    label && !tp.used && tp.t >= need.window.0 && tp.t <= need.window.1
                })
                .collect();
            idx.sort_by(|&a, &b| {
                (taps[a].t - need.t)
                    .abs()
                    .total_cmp(&(taps[b].t - need.t).abs())
            });
            for i in idx {
                if need.k == 0 {
                    break;
                }
                let units = taps[i].units.min(need.k);
                need.k -= units;
                taps[i].used = true;
                let quality = if pass == 0 {
                    format!("{}; bar count drop {:.1}", taps[i].quality, need.t)
                } else {
                    notes.push(format!(
                        "{} tap at {:.1} relabelled {} (bar drop {:.1})",
                        taps[i].card, taps[i].t, need.card, need.t
                    ));
                    format!(
                        "{}; tap labelled {}, relabelled by the bar count drop {:.1}",
                        taps[i].quality, taps[i].card, need.t
                    )
                };
                push(&need.card, taps[i].t, taps[i].x, taps[i].y, units, quality);
            }
        }
    }
    // Heroes and siege machines: the bar's deploy time (the card stops looking
    // undeployed) rules; the position comes from a tap of that card within 6 s
    // (tap times are off by up to about 4 s), else an unclaimed tap of another
    // card within 3 s (mislabelled), else the nearest tap in time within 5 s,
    // then 10 s, then its own tap at any time. Its other taps are dropped.
    let once = |card: &str| {
        inventory["siege"].get(card).is_some()
            || inventory["heroes"]
                .as_array()
                .is_some_and(|h| h.iter().any(|x| x == card))
    };
    let mut timed = Vec::new();
    for entry in bar["counts"].as_array().into_iter().flatten() {
        let card = entry["card"].as_str().unwrap_or("");
        let Some(t) = entry["deployed_t"].as_f64().filter(|_| once(card)) else {
            continue;
        };
        timed.push(card.to_owned());
        let pick = |pred: &dyn Fn(usize, &Tap) -> bool, within: f64| {
            (0..taps.len())
                .filter(|&i| !taps[i].used && pred(i, &taps[i]) && (taps[i].t - t).abs() <= within)
                .min_by(|&a, &b| (taps[a].t - t).abs().total_cmp(&(taps[b].t - t).abs()))
        };
        let chosen = pick(&|_, tp: &Tap| tp.card == card, 6.0)
            .map(|i| (i, "its own tap"))
            .or_else(|| {
                pick(&|i, tp: &Tap| orphans[i] && !once(&tp.card), 3.0)
                    .map(|i| (i, "an unclaimed tap of another card"))
            })
            .or_else(|| pick(&|_, tp: &Tap| !once(&tp.card), 5.0).map(|i| (i, "the nearest tap")))
            .or_else(|| {
                // Heroes often go down together; a missed tap is better placed
                // approximately than left out.
                (0..taps.len())
                    .filter(|&i| (taps[i].t - t).abs() <= 10.0 && taps[i].card != card)
                    .min_by(|&a, &b| (taps[a].t - t).abs().total_cmp(&(taps[b].t - t).abs()))
                    .map(|i| (i, "the nearest tap within 10 s (ASSUMED)"))
            })
            .or_else(|| {
                (0..taps.len())
                    .filter(|&i| taps[i].card == card)
                    .min_by(|&a, &b| (taps[a].t - t).abs().total_cmp(&(taps[b].t - t).abs()))
                    .map(|i| (i, "its own tap at another time (ASSUMED)"))
            });
        let t = (t * 100.0).round() / 100.0;
        match chosen {
            Some((i, how)) => {
                let tp = &mut taps[i];
                if tp.card == card {
                    tp.used = true;
                } else if how.starts_with("an unclaimed") {
                    tp.used = true;
                    notes.push(format!(
                        "{} tap at {:.1} relabelled {card} (bar deploy {t:.1})",
                        tp.card, tp.t
                    ));
                }
                let time = if (tp.t - t).abs() <= 1.5 { tp.t } else { t };
                let quality = format!("{}; bar deploy {t:.1}; position from {how}", tp.quality);
                let (x, y) = (tp.x, tp.y);
                push(card, time, x, y, 1, quality);
            }
            None => notes.push(format!(
                "{card} deployed at {t:.1} (bar): no tap near; left out"
            )),
        }
    }
    for tp in taps
        .iter_mut()
        .filter(|tp| !tp.used && timed.contains(&tp.card))
    {
        tp.used = true;
        notes.push(format!(
            "{} tap at {:.1}: far from the bar deploy; dropped",
            tp.card, tp.t
        ));
    }
    for need in needs.iter().filter(|n| n.k > 0) {
        let nearest = |same: bool, within: f64| {
            taps.iter()
                .filter(|tp| (!same || tp.card == need.card) && (tp.t - need.t).abs() <= within)
                .min_by(|a, b| (a.t - need.t).abs().total_cmp(&(b.t - need.t).abs()))
                .map(|tp| {
                    (
                        tp.x,
                        tp.y,
                        if same { "same card" } else { "another card" },
                        tp.t,
                    )
                })
        };
        match nearest(true, 10.0)
            .or_else(|| nearest(false, 10.0))
            .or_else(|| nearest(true, f64::INFINITY))
        {
            Some((x, y, from, at)) => {
                notes.push(format!(
                    "{} x{} at {:.1}: no tap; placed at the {from} tap at {at:.1}",
                    need.card, need.k, need.t
                ));
                push(
                    &need.card,
                    need.t,
                    x,
                    y,
                    need.k,
                    format!(
                        "bar count drop {:.1}; position from the {from} tap at {at:.1} (ASSUMED)",
                        need.t
                    ),
                );
            }
            None => notes.push(format!(
                "{} x{} at {:.1}: no tap to place it; left out",
                need.card, need.k, need.t
            )),
        }
    }
    for tp in &taps {
        if tp.used || keep(&tp.card) {
            continue;
        }
        if barred.contains(&tp.card) {
            notes.push(format!(
                "{} x{} tap at {:.1}: no bar drop; dropped",
                tp.card, tp.units, tp.t
            ));
        } else {
            push(&tp.card, tp.t, tp.x, tp.y, tp.units, tp.quality.clone());
        }
    }
    deployments.retain(|d| {
        let card = d["unit"].as_str().unwrap_or("");
        keep(card) && !timed.iter().any(|c| c == card)
    });
    spells.retain(|s| keep(s["spell"].as_str().unwrap_or("")));
    deployments.extend(out_d);
    spells.extend(out_s);
    let by_t = |a: &Value, b: &Value| {
        a["t"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&b["t"].as_f64().unwrap_or(0.0))
    };
    deployments.sort_by(by_t);
    spells.sort_by(by_t);
    notes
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
    bar_dir: Option<&Path>,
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
        let mut bar_notes = Vec::new();
        if let Some(bar) = bar_dir
            .map(|d| d.join(format!("attack-{n:02}.json")))
            .filter(|p| p.is_file())
        {
            let bar = read_json(&bar)?;
            bar_notes = from_bar(&bar, inventory, &mut deployments, &mut spells, &cc_only);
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
                "bar": if bar_dir.is_some() { json!(bar_notes) } else { Value::Null },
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
