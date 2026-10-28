//! Decisions in recorded attacks: what a human attacker chose on each base.
//! Drops are grouped into phases by time gaps; each phase has its side (one
//! of the planner's eight, by angle from the base centre), its weight
//! (housing; heroes count 25) and the building it landed next to. The main
//! entry is the heaviest phase. Spells are read by what they landed on, hero
//! deploys and abilities by time and place, and small early packets as
//! snipes on the nearest defense. These labels are what base reading is
//! tested against.

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_plans::compile::Compiler;

use super::io::*;
use super::Arguments;

const HEROES: [&str; 6] = [
    "Barbarian King",
    "Archer Queen",
    "Grand Warden",
    "Royal Champion",
    "Minion Prince",
    "Dragon Duke",
];

fn is_defense(key: &str) -> bool {
    matches!(
        key,
        "th" | "mono"
            | "inferno"
            | "eagle"
            | "revenge"
            | "st"
            | "scatter"
            | "firespitter"
            | "swt"
            | "mgt"
            | "mat"
            | "ric"
            | "xbow"
            | "ad"
            | "wt"
            | "at"
            | "mortar"
            | "cannon"
            | "bt"
            | "sweeper"
            | "tesla"
            | "crafting"
            | "cc"
    )
}

struct Building {
    key: String,
    centre: (f64, f64),
    half: f64,
}

impl Building {
    /// Distance from a point to the footprint's edge (0 inside).
    fn reach(&self, x: f64, y: f64) -> f64 {
        let dx = ((x - self.centre.0).abs() - self.half).max(0.0);
        let dy = ((y - self.centre.1).abs() - self.half).max(0.0);
        dx.hypot(dy)
    }
}

/// The planner's side index (0-7) of a point: its angle from the centre.
fn side(centre: (f64, f64), x: f64, y: f64) -> usize {
    let angle = (y - centre.1)
        .atan2(x - centre.0)
        .rem_euclid(std::f64::consts::TAU);
    ((angle / (std::f64::consts::TAU / 8.0)).round() as usize) % 8
}

fn nearest<'a>(buildings: &'a [Building], x: f64, y: f64, defense: bool) -> Option<&'a Building> {
    buildings
        .iter()
        .filter(|b| !defense || is_defense(&b.key))
        .min_by(|a, b| a.reach(x, y).total_cmp(&b.reach(x, y)))
}

pub fn command(
    args: &Arguments,
    _compiler: &Compiler<'_>,
    catalog: Arc<Catalog>,
) -> Result<Json, String> {
    if args.positional.is_empty() {
        return Err("decisions requires one or more replay JSON paths".to_owned());
    }
    let gap: f64 = args
        .value("--gap", "5")
        .parse()
        .map_err(|_| "--gap is seconds between phases".to_owned())?;
    let mut attacks = Vec::new();
    for path in &args.positional {
        let replay = read(&resolve(&args.root, path))?;
        let layout_path = text(replay.at("source"), "layout", "");
        let layout = read(&resolve(&args.root, layout_path))?;
        let size = |key: &str| {
            catalog
                .building_types
                .iter()
                .find(|(k, _)| k == key)
                .map_or(1, |(_, b)| b.size) as f64
        };
        let buildings: Vec<Building> = list(&layout, "buildings")
            .iter()
            .map(|b| {
                let s = size(text(b, "key", ""));
                Building {
                    key: text(b, "key", "").to_owned(),
                    centre: (number(b, "x", 0.0) + s / 2.0, number(b, "y", 0.0) + s / 2.0),
                    half: s / 2.0,
                }
            })
            .collect();
        let n = buildings.len().max(1) as f64;
        let centre = (
            buildings.iter().map(|b| b.centre.0).sum::<f64>() / n,
            buildings.iter().map(|b| b.centre.1).sum::<f64>() / n,
        );
        let housing = |unit: &str| -> f64 {
            if HEROES.contains(&unit) {
                25.0
            } else {
                catalog
                    .unit_numbers
                    .get(unit)
                    .map_or(1.0, |u| u.housing.max(1) as f64)
            }
        };
        let mut drops: Vec<&Json> = list(&replay, "deployments").iter().collect();
        drops.sort_by(|a, b| number(a, "t", 0.0).total_cmp(&number(b, "t", 0.0)));
        // Phases: consecutive drops closer than `gap` seconds.
        let mut phases: Vec<Vec<&Json>> = Vec::new();
        let mut last = f64::NEG_INFINITY;
        for drop in drops {
            let t = number(drop, "t", 0.0);
            if t - last > gap || phases.is_empty() {
                phases.push(Vec::new());
            }
            phases.last_mut().unwrap().push(drop);
            last = t;
        }
        let mut phase_rows = Vec::new();
        let mut heaviest = (0.0, 0usize);
        let mut charge: Option<usize> = None;
        for (index, phase) in phases.iter().enumerate() {
            let mut weight = 0.0;
            let (mut sx, mut sy) = (0.0, 0.0);
            let mut units: Vec<(String, f64)> = Vec::new();
            for drop in phase {
                let unit = text(drop, "unit", "");
                let count = number(drop, "count", 1.0);
                let w = housing(unit) * count;
                weight += w;
                sx += w * number(drop, "x", 0.0);
                sy += w * number(drop, "y", 0.0);
                match units.iter_mut().find(|(u, _)| u == unit) {
                    Some((_, c)) => *c += count,
                    None => units.push((unit.to_owned(), count)),
                }
            }
            let (cx, cy) = (sx / weight.max(1.0), sy / weight.max(1.0));
            // Main push: most non-hero housing (heroes would swamp late phases).
            let army: f64 = units
                .iter()
                .filter(|(u, _)| !HEROES.contains(&u.as_str()))
                .map(|(u, c)| housing(u) * c)
                .sum();
            if army > heaviest.0 {
                heaviest = (army, index);
            }
            // Charge: a Warden, Champion or Queen sent with two or more Healers.
            let healers: f64 = units
                .iter()
                .filter(|(u, _)| u == "Healer")
                .map(|(_, c)| c)
                .sum();
            if charge.is_none()
                && healers >= 2.0
                && units.iter().any(|(u, _)| {
                    matches!(
                        u.as_str(),
                        "Grand Warden" | "Royal Champion" | "Archer Queen"
                    )
                })
            {
                charge = Some(index);
            }
            let snipe = weight <= 20.0 && !units.iter().any(|(u, _)| HEROES.contains(&u.as_str()));
            phase_rows.push(obj([
                ("start", num(number(phase[0], "t", 0.0))),
                ("end", num(number(phase[phase.len() - 1], "t", 0.0))),
                ("weight", num(weight)),
                ("side", num(side(centre, cx, cy) as f64)),
                ("centroid", arr([num(cx), num(cy)])),
                (
                    "next_to",
                    string(nearest(&buildings, cx, cy, false).map_or("", |b| b.key.as_str())),
                ),
                (
                    "nearest_defense",
                    string(nearest(&buildings, cx, cy, true).map_or("", |b| b.key.as_str())),
                ),
                ("snipe", Json::Bool(snipe)),
                (
                    "units",
                    arr(units.iter().map(|(u, c)| string(format!("{c} {u}")))),
                ),
            ]));
        }
        let spells: Vec<Json> = list(&replay, "spells")
            .iter()
            .map(|s| {
                let (x, y) = (number(s, "x", 0.0), number(s, "y", 0.0));
                let mut hit: Vec<&Building> =
                    buildings.iter().filter(|b| b.reach(x, y) <= 3.0).collect();
                hit.sort_by(|a, b| a.reach(x, y).total_cmp(&b.reach(x, y)));
                obj([
                    ("t", num(number(s, "t", 0.0))),
                    ("spell", string(text(s, "spell", ""))),
                    ("side", num(side(centre, x, y) as f64)),
                    (
                        "on",
                        arr(hit
                            .iter()
                            .filter(|b| is_defense(&b.key))
                            .take(4)
                            .map(|b| string(&b.key))),
                    ),
                ])
            })
            .collect();
        let heroes: Vec<Json> = list(&replay, "deployments")
            .iter()
            .filter(|d| HEROES.contains(&text(d, "unit", "")))
            .map(|d| {
                let (x, y) = (number(d, "x", 0.0), number(d, "y", 0.0));
                obj([
                    ("hero", string(text(d, "unit", ""))),
                    ("t", num(number(d, "t", 0.0))),
                    ("side", num(side(centre, x, y) as f64)),
                    (
                        "nearest_defense",
                        string(nearest(&buildings, x, y, true).map_or("", |b| b.key.as_str())),
                    ),
                ])
            })
            .collect();
        let main = &phase_rows[heaviest.1];
        println!(
            "{path}: charge side {} | main push side {} at {:.0}s ({} next to {}); {} phases, {} snipes, {} spells",
            charge.map_or("none".to_owned(), |c| format!("{} at {:.0}s", number(&phase_rows[c], "side", 0.0), number(&phase_rows[c], "start", 0.0))),
            number(main, "side", 0.0),
            number(main, "start", 0.0),
            list(main, "units")
                .iter()
                .map(Json::str)
                .collect::<Vec<_>>()
                .join(", "),
            text(main, "next_to", ""),
            phase_rows.len(),
            phase_rows.iter().filter(|p| p.at("snipe").bool()).count(),
            spells.len()
        );
        attacks.push(obj([
            ("replay", string(path.as_str())),
            ("layout", string(layout_path)),
            ("base_centre", arr([num(centre.0), num(centre.1)])),
            ("main_phase", num(heaviest.1 as f64)),
            ("main_side", main.at("side").clone()),
            ("charge_phase", charge.map_or(Json::Null, |c| num(c as f64))),
            (
                "charge_side",
                charge.map_or(Json::Null, |c| phase_rows[c].at("side").clone()),
            ),
            ("phases", arr(phase_rows)),
            ("spells", arr(spells)),
            ("heroes", arr(heroes)),
            (
                "hero_abilities",
                replay
                    .get("hero_abilities")
                    .cloned()
                    .unwrap_or(Json::Arr(Vec::new())),
            ),
            (
                "real",
                replay
                    .get("battle")
                    .and_then(|b| b.get("result"))
                    .cloned()
                    .unwrap_or(Json::Null),
            ),
        ]));
    }
    Ok(obj([("attacks", arr(attacks))]))
}
