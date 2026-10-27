//! Planner against human on recorded attacks: the sim's own attacker plays each
//! observed replay's army (its inventory or share code) on that replay's
//! layout, from every side with visible scouting, and its outcome is set
//! beside the real result. With the observed replays of the same attacks
//! (`observed`), this splits the gap to reality into the human plan the
//! planner does not reproduce and everything else (inputs, defense, engine).

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_plans::compile::Compiler;
use clash_scoring::scoring::Scenario;
use clash_scoring::scouting::ScoutPolicy;

use super::io::*;
use super::metrics::Distribution;
use super::replay::{self, Settings};
use super::Arguments;

pub fn command(
    args: &Arguments,
    compiler: &Compiler<'_>,
    catalog: Arc<Catalog>,
) -> Result<Json, String> {
    if args.positional.is_empty() {
        return Err("planner requires one or more replay JSON paths".to_owned());
    }
    let replicates = args.integer("--replicates", 1)?;
    let angles = args.integer("--angles", 8)?;
    let threads = args.integer("--threads", 8)?;
    let attacker = args.value("--attacker", "playbook").to_owned();
    let strength = match args.value("--strength", "raw") {
        "raw" => 1.0,
        value => value
            .parse::<f64>()
            .map_err(|_| "--strength is raw or a number".to_owned())?,
    };
    let mut results = Vec::new();
    for path in &args.positional {
        let file = resolve(&args.root, path);
        let replay = read(&file)?;
        let build = super::observed::replay_build(args, replay.at("battle"))?;
        let source = replay.at("source");
        if text(source, "levels", "") != "layout" {
            return Err(format!(
                "{}: planner reads the defender's levels from the layout",
                file.display()
            ));
        }
        let layout = read(&resolve(&args.root, text(source, "layout", "")))?;
        let mut scenarios = Vec::new();
        let mut plans = Vec::new();
        for repeat in 0..replicates {
            for q in 0..5 {
                for side in 0..angles {
                    let seed = (5 * (angles * repeat + side) + q) as i64;
                    let angle = 2.0 * std::f64::consts::PI * side as f64 / angles as f64;
                    scenarios.push(Scenario {
                        army: text(&build, "archetype", "observed").to_owned(),
                        town_hall: number(&build, "th", 16.0) as i64,
                        angle,
                        seed,
                        weight: 1.0 / (replicates * 5 * angles) as f64,
                        modifier: None,
                        group: (5 * repeat + q) as i64,
                        tactic: Json::Null,
                        charge: None,
                        full_scout: true,
                    });
                    plans.push(replay::plan(
                        compiler, &build, angle, seed, strength, &attacker,
                    )?);
                }
            }
        }
        let settings = Settings {
            seeds: replicates * 5,
            angles,
            threads,
            attacker: attacker.clone(),
            policy: ScoutPolicy::Visible,
            scout: angles,
            ..Settings::default()
        };
        let (samples, reasons, ..) =
            replay::run_prepared(Arc::clone(&catalog), &layout, &scenarios, plans, &settings)?;
        let dist = Distribution::samples(&samples);
        let total: f64 = samples.iter().map(|s| s.weight).sum::<f64>().max(1e-9);
        let mean = |f: &dyn Fn(&replay::Sample) -> f64| {
            samples.iter().map(|s| f(s) * s.weight).sum::<f64>() / total
        };
        let real = replay.at("battle").at("result");
        let row = obj([
            ("replay", string(path)),
            (
                "real_stars",
                real.get("stars").cloned().unwrap_or(Json::Null),
            ),
            (
                "real_destruction",
                real.get("destruction").cloned().unwrap_or(Json::Null),
            ),
            ("mean_destruction", num(mean(&|s| s.pct))),
            ("mean_stars", num(mean(&|s| s.stars as f64))),
            ("p3", num(dist.stars[3])),
            ("mean_time", num(mean(&|s| s.time))),
            ("end_reasons", count_map(&reasons)),
            ("samples", arr(samples.iter().map(replay::Sample::to_json))),
        ]);
        eprintln!(
            "{path}: planner mean {:.1}% p3 {:.2} (real {}%)",
            number(&row, "mean_destruction", 0.0),
            number(&row, "p3", 0.0),
            number(real, "destruction", -1.0)
        );
        results.push(row);
    }
    Ok(obj([
        ("engine", string("rust")),
        ("attacker", string(&attacker)),
        ("strength", num(strength)),
        (
            "protocol",
            string(concat!(
                "army from the replay's inventory; defender levels from its layout; ",
                "every side, five skill quantiles per replicate, visible scouting; no league modifier",
            )),
        ),
        ("results", arr(results)),
    ]))
}
