//! Base reading against human choices: for each labelled attack (the output of
//! `fidelity decisions`), build its base, read all eight sides
//! (`clash_engine::reading`), and rank the side the human charged from under
//! each reading measure. Random choice puts it in the top two 25% of the time.

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_engine::reading::{read as read_base, SideReading};
use clash_engine::runner::{Job, PreparedInputs, Runner};
use clash_plans::compile::Compiler;

use super::io::*;
use super::Arguments;

/// Rank (1 = first) of `side` when sides are ordered by `key`, best first.
fn rank(sides: &[SideReading], side: usize, key: impl Fn(&SideReading) -> f64) -> usize {
    let target = key(&sides[side]);
    1 + sides.iter().filter(|s| key(s) > target).count()
}

pub fn command(
    args: &Arguments,
    _compiler: &Compiler<'_>,
    catalog: Arc<Catalog>,
) -> Result<Json, String> {
    let decisions = read(&resolve(
        &args.root,
        args.positional
            .first()
            .ok_or("reading requires the decisions JSON (from fidelity decisions)")?,
    ))?;
    let empty_plan = obj([
        ("$type", string("Stage")),
        ("drops", arr([])),
        ("ticks", arr([])),
        ("town_hall", num(16.0)),
        ("strength", num(1.0)),
        ("loadouts", obj([] as [(&str, Json); 0])),
        ("revives_left", num(0.0)),
    ]);
    let measures: [(&str, fn(&SideReading) -> f64); 4] = [
        ("value", |s| s.value),
        ("low air exposure", |s| -s.air_exposure),
        ("low ground exposure", |s| -s.ground_exposure),
        ("value per air exposure", |s| {
            s.value / (1.0 + s.air_exposure / 100.0)
        }),
    ];
    let mut ranks: Vec<Vec<usize>> = vec![Vec::new(); measures.len()];
    let mut rows = Vec::new();
    for attack in list(&decisions, "attacks") {
        let Some(charge) = attack.get("charge_phase").filter(|c| !c.is_null()) else {
            continue;
        };
        let phase = &list(attack, "phases")[charge.f64() as usize];
        let layout = read(&resolve(&args.root, text(attack, "layout", "")))?;
        let runner = Runner::new(
            Arc::clone(&catalog),
            PreparedInputs::new(vec![layout.clone()], vec![empty_plan.clone()]),
        );
        let town_hall = number(&layout, "town_hall", 16.0) as i64;
        let battle = runner
            .build(&Job::new(0, 0, 1, town_hall, None))
            .map_err(|error| error.to_string())?;
        let reading = read_base(&battle);
        let centroid = list(phase, "centroid");
        let (x, y) = (
            centroid[0].f64() + catalog.margin,
            centroid[1].f64() + catalog.margin,
        );
        let angle = (y - reading.centre.1)
            .atan2(x - reading.centre.0)
            .rem_euclid(std::f64::consts::TAU);
        let side = ((angle / (std::f64::consts::TAU / 8.0)).round() as usize) % 8;
        let mut row = vec![("replay".to_owned(), string(text(attack, "replay", "")))];
        row.push(("charge_side".to_owned(), num(side as f64)));
        for (index, (name, key)) in measures.iter().enumerate() {
            let r = rank(&reading.sides, side, key);
            ranks[index].push(r);
            row.push(((*name).to_owned(), num(r as f64)));
        }
        row.push((
            "sides".to_owned(),
            arr(reading.sides.iter().map(|s| {
                obj([
                    ("side", num(s.side as f64)),
                    ("value", num(s.value)),
                    ("air_exposure", num(s.air_exposure)),
                    ("ground_exposure", num(s.ground_exposure)),
                ])
            })),
        ));
        println!(
            "{}: charge side {side}; ranks {}",
            text(attack, "replay", ""),
            measures
                .iter()
                .enumerate()
                .map(|(i, (name, _))| format!("{name} {}", ranks[i].last().unwrap()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        rows.push(Json::Obj(row));
    }
    let mut summary = Vec::new();
    for (index, (name, _)) in measures.iter().enumerate() {
        let n = ranks[index].len().max(1) as f64;
        let mean = ranks[index].iter().sum::<usize>() as f64 / n;
        let top2 = ranks[index].iter().filter(|&&r| r <= 2).count() as f64 / n;
        println!(
            "{name}: mean rank {mean:.2} of 8 (random 4.5), top-2 {:.0}% (random 25%)",
            top2 * 100.0
        );
        summary.push(obj([
            ("measure", string(*name)),
            ("mean_rank", num(mean)),
            ("top2", num(top2)),
            ("attacks", num(n)),
        ]));
    }
    Ok(obj([("summary", arr(summary)), ("attacks", arr(rows))]))
}
