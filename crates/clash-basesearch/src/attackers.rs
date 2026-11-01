//! The attacking side, one spec for every command (score, traps, survival,
//! search): which armies attack, how they are weighted, and how an attacker
//! picks its side.
//!
//! ```json
//! "attackers": {
//!   "battlelog": {"path": "private/live/battles.jsonl", "town_halls": [17]},
//!   "families": {"electro-dragon": 0.25, "dragon": 0.25},
//!   "side_policy": "oracle"
//! }
//! ```
//!
//! With `battlelog`, the real ranked armies that attacked attack again (each
//! decoded from its share code, at its own Town Hall's levels); without it, the
//! playbook genome population of the run config does. `families` weights each
//! family (families left out are dropped). `playbooks` (`{family: weight}`,
//! with `battlelog`) adds one playbook genome per named family to the logged
//! armies, so styles absent from the log (a Queen-charge Super Bowler smash,
//! say) still attack; each is one stratum weighted like a logged army.
//! `side_policy` is `visible` (sides
//! judged on a trap-randomised copy) or `oracle` (the better of the two sides
//! played, the setting that matched the user's real 3-star rate). `sides` is
//! `drawn` (each group's pair of the eight entry sides drawn from its seed) or
//! `sweep` (`score` plays every army instance on all four opposite-side pairs
//! and keeps the attacker's best: a scouting attacker finds the weak side). The legacy
//! keys `population_battlelog`, `family_weights` and `scout_policy` still work.
use std::path::Path;

use clash_armysearch::genome::ArmyGenome;
use clash_scoring::scouting::ScoutPolicy;

use crate::eval::Manifest;
use crate::json::Json;
use crate::oracle::{self, OracleContext};
use crate::util::{num, object, string};

/// One real army from a battle log.
pub struct Observed {
    pub build: Json,
    pub family: String,
    pub weight: f64,
}

pub struct Attackers {
    pub observed: Vec<Observed>,
    pub scout: ScoutPolicy,
    /// Red-team side sweep (`"sides": "sweep"`): every army instance plays
    /// all four opposite-side pairs and keeps the attacker's best.
    pub side_sweep: bool,
    /// Playbook genomes join the logged armies (`attackers.playbooks`).
    pub mixed: bool,
    /// Chance of each careless mistake per plan (`attackers.careless`,
    /// see careless.rs); 0 plays every plan as composed.
    pub careless: f64,
}

/// The family weights, from `attackers.families` or the legacy `family_weights`.
pub fn family_weights(config: &Json) -> Option<&Json> {
    config
        .get("attackers")
        .and_then(|a| a.get("families"))
        .or_else(|| config.get("family_weights"))
}

/// Playbook families added to logged armies, from `attackers.playbooks`.
pub fn playbook_weights(config: &Json) -> Option<&Json> {
    config.get("attackers").and_then(|a| a.get("playbooks"))
}

impl Attackers {
    pub fn from_config(root: &Path, config: &Json) -> Result<Self, String> {
        let block = config.get("attackers");
        let log = block
            .and_then(|a| a.get("battlelog"))
            .or_else(|| config.get("population_battlelog"));
        let policy = block
            .and_then(|a| a.get("side_policy"))
            .or_else(|| config.get("scout_policy"))
            .and_then(Json::opt_str)
            .unwrap_or("visible");
        let weights = family_weights(config);
        let mut observed = Vec::new();
        if let Some(log) = log {
            for (build, family) in battlelog_armies(root, log)? {
                let weight = weights.map_or(1.0, |w| w.get(&family).map_or(0.0, Json::f64));
                if weight > 0.0 {
                    observed.push(Observed {
                        build,
                        family,
                        weight,
                    });
                }
            }
            if observed.is_empty() {
                return Err("no battle-log armies left after family weights".to_owned());
            }
        }
        let side_sweep = match block.and_then(|a| a.get("sides")).and_then(Json::opt_str) {
            None | Some("drawn") => false,
            Some("sweep") => true,
            Some(other) => {
                return Err(format!(
                    "attackers.sides must be drawn or sweep, not {other}"
                ))
            }
        };
        let mixed = playbook_weights(config).is_some();
        if mixed && observed.is_empty() {
            return Err("attackers.playbooks needs attackers.battlelog".to_owned());
        }
        Ok(Self {
            observed,
            scout: ScoutPolicy::parse(policy)?,
            side_sweep,
            mixed,
            careless: block.and_then(|a| a.get("careless")).map_or(0.0, Json::f64),
        })
    }

    /// A manifest of `groups` complete groups: logged armies when given, else
    /// the genome population; every army crosses all five skill bins.
    pub fn manifest(
        &self,
        context: &OracleContext<'_, '_>,
        population: &[(ArmyGenome, f64)],
        namespace: &str,
        groups: usize,
        seed: i64,
        modifier: Option<String>,
    ) -> Result<Manifest, String> {
        if self.observed.is_empty() {
            return crate::cli::manifests(context, population, namespace, groups, seed, modifier);
        }
        // Mixed runs follow the logged armies with the playbook genomes.
        let extra = if self.mixed { population } else { &[] };
        let count = self.observed.len() + extra.len();
        if groups / 5 < count {
            return Err(format!(
                "group budget must cover all five skill bins for every logged army ({count} armies)"
            ));
        }
        let stream = crate::eval::manifest_seed(namespace, seed);
        let mut rows = Vec::new();
        for index in 0..groups {
            let group_seed = (stream + index as i64).rem_euclid(1 << 48);
            let entry = index % count;
            let mut group = match self.observed.get(entry) {
                Some(army) => oracle::group_for_build(
                    context,
                    &army.build,
                    &army.family,
                    namespace,
                    group_seed,
                    army.weight,
                    modifier.clone(),
                )?,
                None => {
                    let (genome, weight) = &extra[entry - self.observed.len()];
                    oracle::group_for(
                        context,
                        genome,
                        namespace,
                        group_seed,
                        *weight,
                        modifier.clone(),
                    )?
                }
            };
            let skill_bin = (seed.rem_euclid(5) + (index / count) as i64) % 5;
            for plan in &mut group.plans {
                clash_plans::armies::put(
                    plan,
                    "strength",
                    Json::Num(if self.careless > 0.0 {
                        1.0
                    } else {
                        clash_scoring::scoring::skill(skill_bin)
                    }),
                );
                crate::careless::apply(plan, self.careless, group_seed as u64);
            }
            rows.push(group);
        }
        let manifest = Manifest {
            id: namespace.to_owned(),
            groups: rows,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    /// One line per attacking army, for run logs.
    pub fn describe(&self, population: &[(ArmyGenome, f64)]) -> Vec<String> {
        if self.observed.is_empty() {
            population
                .iter()
                .map(|(genome, weight)| {
                    format!(
                        "attacker: {} family {} weight {weight}",
                        genome.identity(),
                        genome.plan.family
                    )
                })
                .collect()
        } else {
            let logged = self.observed.iter().map(|army| {
                format!(
                    "attacker: logged {} TH{} weight {}",
                    army.family,
                    army.build.at("th").f64(),
                    army.weight
                )
            });
            let extra = if self.mixed { population } else { &[] };
            let playbooks = extra.iter().map(|(genome, weight)| {
                format!(
                    "attacker: playbook {} family {} weight {weight}",
                    genome.identity(),
                    genome.plan.family
                )
            });
            logged.chain(playbooks).collect()
        }
    }

    pub fn to_json(&self) -> Json {
        object([
            ("side_policy", string(self.scout.name())),
            (
                "sides",
                string(if self.side_sweep { "sweep" } else { "drawn" }),
            ),
            (
                "observed",
                Json::Arr(
                    self.observed
                        .iter()
                        .map(|army| {
                            object([
                                ("family", string(&army.family)),
                                ("weight", Json::Num(army.weight)),
                                ("build", army.build.clone()),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

/// The ranked defenses of a battle log (`{"path", "town_halls"}`), each
/// decoded into a build at the attacker's Town Hall with its playbook family.
fn battlelog_armies(root: &Path, log: &Json) -> Result<Vec<(Json, String)>, String> {
    let decoder = clash_data::battlelog::Decoder::load(root)?;
    let path = log.at("path").str();
    let town_halls: Vec<i64> = log.get("town_halls").map_or_else(Vec::new, |v| {
        v.arr().iter().map(|t| t.f64() as i64).collect()
    });
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let mut armies = Vec::new();
    for (index, line) in text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
    {
        let battle = crate::json::parse(line).map_err(|error| format!("{path}: {error}"))?;
        let th = battle
            .get("opponentTownHallLevel")
            .map_or(0, |v| v.f64() as i64);
        if battle.get("attack").is_some_and(Json::bool)
            || battle.get("battleType").and_then(Json::opt_str) != Some("ranked")
            || (!town_halls.is_empty() && !town_halls.contains(&th))
        {
            continue;
        }
        let code = battle
            .get("armyShareCode")
            .and_then(Json::opt_str)
            .unwrap_or("");
        let army = decoder.decode(code)?;
        let pairs = |key: &str| -> Vec<(String, Json)> {
            let mut out: Vec<(String, Json)> = Vec::new();
            for pair in army.get(key).map_or(&[][..], Json::arr) {
                let (count, name) = (pair.arr()[0].f64(), pair.arr()[1].str().to_owned());
                match out.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, total)) => *total = Json::Num(total.f64() + count),
                    None => out.push((name, Json::Num(count))),
                }
            }
            out
        };
        let mut cc = pairs("cc_troops");
        cc.extend(pairs("cc_spells"));
        let mut heroes = Vec::new();
        let mut loadouts = Vec::new();
        let mut warden_mode = None;
        for hero in army.get("heroes").map_or(&[][..], Json::arr) {
            let name = hero.at("hero").str().to_owned();
            if name == "Grand Warden" {
                // Share codes omit the default ground mode. Preserve it even
                // when the army's composition would infer an air Warden.
                warden_mode = Some(match hero.get("mode") {
                    None | Some(Json::Null) | Some(Json::Num(0.0)) => "ground",
                    Some(Json::Num(1.0)) => "air",
                    _ => return Err(format!("log-{index}: invalid Grand Warden mode")),
                });
            }
            let mut parts: Vec<Json> = hero.get("equipment").map_or(&[][..], Json::arr).to_vec();
            parts.resize(2, Json::Null);
            parts.push(hero.get("pet").cloned().unwrap_or(Json::Null));
            loadouts.push((name.clone(), Json::Arr(parts)));
            heroes.push(string(&name));
        }
        let mut build = object([
            ("archetype", string(format!("log-{index}"))),
            ("build", num(1)),
            ("th", num(th as usize)),
            ("share", num(1)),
            ("three_star", num(0)),
            ("observed", Json::Bool(true)),
            ("troops", Json::Obj(pairs("troops"))),
            ("spells", Json::Obj(pairs("spells"))),
            ("cc", Json::Obj(cc)),
            ("heroes", Json::Arr(heroes)),
            ("loadouts", Json::Obj(loadouts)),
        ]);
        if let Some(mode) = warden_mode {
            clash_plans::armies::put(&mut build, "warden_mode", string(mode));
        }
        let family = clash_plans::armies::family_of(&build)
            .unwrap_or("generic")
            .to_owned();
        armies.push((build, family));
    }
    if armies.is_empty() {
        return Err("no battle-log armies for these Town Halls".to_owned());
    }
    Ok(armies)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_LOG: AtomicU64 = AtomicU64::new(0);

    struct SyntheticLog(PathBuf);

    impl SyntheticLog {
        fn new(codes: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "clash-synthetic-warden-{}-{}.jsonl",
                std::process::id(),
                NEXT_LOG.fetch_add(1, Ordering::Relaxed)
            ));
            let rows: Vec<String> = codes
                .iter()
                .map(|code| {
                    format!(
                        r#"{{"attack":false,"battleType":"ranked","opponentTownHallLevel":17,"armyShareCode":"{code}"}}"#
                    )
                })
                .collect();
            std::fs::write(&path, rows.join("\n")).unwrap();
            Self(path)
        }

        fn spec(&self) -> Json {
            object([("path", string(self.0.to_str().unwrap()))])
        }
    }

    impl Drop for SyntheticLog {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).unwrap();
        }
    }

    #[test]
    fn logged_warden_mode_survives_opposite_army_composition() {
        // Declared synthetic armies: air Warden with a Barbarian, and
        // default/explicit ground Warden with a Balloon.
        let log = SyntheticLog::new(&["h2m1u1x0", "h2u1x5", "h2m0u1x5"]);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog =
            clash_data::catalog::Catalog::load(&root.join("data/generated/catalog.json")).unwrap();
        let compiler = clash_plans::compile::Compiler::load(&root, &catalog.stats).unwrap();
        let armies = battlelog_armies(&root, &log.spec()).unwrap();
        assert_eq!(armies.len(), 3);
        for ((build, _), (mode, ground)) in
            armies
                .iter()
                .zip([("air", true), ("ground", false), ("ground", false)])
        {
            let plan =
                clash_plans::armies::compose(&compiler.library, &catalog.stats, build, 0.0, 0)
                    .unwrap();
            assert_eq!(plan.at("ground"), &Json::Bool(ground));
            assert_eq!(plan.at("warden_mode").str(), mode);
        }
    }

    #[test]
    fn logged_unknown_warden_mode_is_rejected() {
        let log = SyntheticLog::new(&["h2m2u1x0"]);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(
            battlelog_armies(&root, &log.spec()).unwrap_err(),
            "log-0: invalid Grand Warden mode"
        );
    }
}
