//! Isolated stress tests. Variant 2 shares random seeds with the baseline
//! via archetype_seed_slot, but independently scouts its own plan.
//! These are max-level adaptations, never empirical army frequencies.
use super::{evaluate_roster, ArmyTier, RedTeamArmy, RedTeamConfig, WarCwlEval};
use clash_data::{
    catalog::Catalog,
    json::Json,
    wire::{arr, num, obj, string},
};
use clash_engine::playbook::{Action, PlaybookPlan};
use clash_layout::model::Layout;
use clash_plans::meta_v2::{by_id, HeroKit, MetaBuildSpec};
use clash_plans::tactical::{OpenerKind, TacticalCandidate};
use std::sync::Arc;

// The two ground hits held the full group at 42s and 47s respectively.
// A 50s release is an experiment within both observed intervals.
const PACED: &str = "rc-charge-root-rider-17-3";

pub(super) fn matches_opener(id: &str, candidate: &TacticalCandidate) -> bool {
    match id {
        "rc-charge-root-rider-17-2" | PACED | "rc-charge-dragons-17-2" => {
            candidate.blueprint.opener_kind == OpenerKind::RcInvisCharge
        }
        _ => true,
    }
}

pub(super) fn apply_schedule(id: &str, plan: &mut Json) -> Result<(), String> {
    if id != PACED {
        return Ok(());
    }
    let Json::Obj(fields) = plan else {
        return Err("missing playbook".into());
    };
    let Some(Json::Arr(steps)) = super::obj_get_mut(fields, "steps") else {
        return Err("missing steps".into());
    };
    let mut changed = false;
    for step in steps {
        if step.get("action").and_then(Json::opt_str) != Some("deploy")
            || step.get("group").and_then(Json::opt_str) != Some("main")
        {
            continue;
        }
        let Json::Obj(fields) = step else { continue };
        let when = super::obj_get_mut(fields, "when").ok_or("missing deployment condition")?;
        *when = obj([("all", arr([when.clone(), obj([("t", num(50.0))])]))]);
        changed = true;
    }
    if !changed {
        return Err("no main group for paced probe".into());
    }
    Ok(())
}

fn roster() -> Result<Vec<RedTeamArmy>, String> {
    let roots = *by_id("rc-charge-root-rider-17-1").ok_or("missing Root Rider control")?;
    let air = *by_id("totem-sky-wagon-dragons-17-1").ok_or("missing dragon control")?;
    // Clash of gg2, AO5xIQj7r74 at 0:29. Top off the 50-space
    // reinforcement with five Archers and use model equipment.
    let valks = MetaBuildSpec {
        name: "TH17 RC Root Riders with twelve Valkyries",
        build: 2,
        troops: &[
            ("Headhunter", 2),
            ("Baby Dragon", 1),
            ("Valkyrie", 12),
            ("Healer", 5),
            ("Root Rider", 5),
            ("Wizard", 3),
            ("Yeti", 1),
            ("Ice Golem", 1),
            ("Archer", 7),
        ],
        spells: &[
            ("Invisibility Spell", 6),
            ("Recall Spell", 1),
            ("Poison Spell", 1),
            ("Overgrowth Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Archer", 7),
            ("Valkyrie", 6),
            ("Totem Spell", 3),
        ],
        loadouts: &[
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Healer Puppet"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Rocket Backpack", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        ..roots
    };
    // CorruptYT, irSl2_fharQ at 4:49. Troops and spells cross-checked
    // with the shared Hydra army code. IDs map via clashking-static-data.json.
    let hydra = MetaBuildSpec {
        name: "TH17 Ice Hound Hydra",
        build: 2,
        troops: &[
            ("Dragon", 7),
            ("Dragon Rider", 5),
            ("Ice Hound", 1),
            ("Inferno Dragon", 1),
            ("Baby Dragon", 2),
        ],
        spells: &[
            ("Revive Spell", 1),
            ("Ice Block Spell", 2),
            ("Rage Spell", 2),
            ("Freeze Spell", 2),
            ("Totem Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Ice Hound", 1),
            ("Inferno Dragon", 1),
            ("Overgrowth Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Healer Puppet"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Meteor Staff", "Dark Orb"],
                pet: "Electro Owl",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Healing Tome", "Eternal Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Revenge Deck", "Fire Heart"],
                pet: "Angry Jelly",
            },
        ],
        ..air
    };
    let rc_air = *by_id("rc-charge-dragons-17-1").ok_or("missing RC air control")?;
    // WeRHnYL2FLY at 0:17. Max camp, model CC and equipment.
    let long_charge = MetaBuildSpec {
        name: "TH17 mass Dragons with eleven Invisibilities",
        build: 2,
        troops: &[("Dragon", 17)],
        spells: &[("Invisibility Spell", 11)],
        cc: &[
            ("Log Launcher", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: valks.loadouts,
        ..rc_air
    };
    let paced = MetaBuildSpec { build: 3, ..valks };
    // Factorial sensitivity check. Keep troops and hero kits constant.
    let slammer = MetaBuildSpec {
        build: 3,
        cc: &[
            ("Stone Slammer", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Totem Spell", 3),
        ],
        ..air
    };
    let rage = MetaBuildSpec {
        build: 4,
        spells: &[
            ("Rage Spell", 3),
            ("Overgrowth Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        ..air
    };
    let both = MetaBuildSpec {
        build: 5,
        cc: &[
            ("Stone Slammer", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        ..rage
    };
    Ok([
        roots,
        valks,
        paced,
        air,
        hydra,
        rc_air,
        long_charge,
        slammer,
        rage,
        both,
    ]
    .into_iter()
    .map(|spec| RedTeamArmy {
        id: spec.id(),
        archetype: spec.archetype.slug().into(),
        tier: ArmyTier::Th17War,
        attacker_th: 17,
        build_json: spec.to_build_json(),
    })
    .collect())
}

pub fn evaluate_th17_probes(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
) -> Result<WarCwlEval, String> {
    let cfg = RedTeamConfig {
        measure_deception: false,
        ..cfg.clone()
    };
    evaluate_roster(layout, catalog, &cfg, &[], &roster()?, true)
}

/// Paired interventions on a fixed visible-scout winner. Only the baseline
/// competes. Reduced inventories are diagnostics and must never enter scoring.
pub fn evaluate_air_probes(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
) -> Result<WarCwlEval, String> {
    evaluate_air(layout, catalog, cfg, false)
}

/// Full inventories only, retaining the path and status of each Air Defense.
pub fn evaluate_air_routes(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
) -> Result<WarCwlEval, String> {
    evaluate_air(layout, catalog, cfg, true)
}

fn evaluate_air(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
    routes: bool,
) -> Result<WarCwlEval, String> {
    use clash_engine::setup;
    let mut roster = super::build_redteam_roster(13, 26, true, true);
    roster.retain(|army| {
        ["totem-sky-wagon-dragons-", "clone-blimp-hydra-"]
            .iter()
            .any(|key| army.id.starts_with(key))
            && army.id.ends_with("-1")
    });
    if roster.len() != 6
        || catalog.stats.max_level("Dragon", 19) <= catalog.stats.max_level("Dragon", 18)
    {
        return Err(
            "expected both air armies for TH17 through TH19 with the offense overlay".into(),
        );
    }
    let mut result = evaluate_roster(layout, catalog.clone(), cfg, &[], &roster, false)?;
    let compiled = setup::compile_layout(
        &layout.to_json(),
        &super::make_battle_options(cfg.seed, cfg.ranked),
        catalog,
    )
    .map_err(|e| format!("air probe layout: {e:?}"))?;
    let eval_seeds = result.eval_seeds;
    let chunk = result.per_army.len().div_ceil(cfg.threads.max(1));
    std::thread::scope(|scope| -> Result<(), String> {
        let mut handles = Vec::new();
        let compiled = &compiled;
        for rows in result.per_army.chunks_mut(chunk) {
            handles.push(scope.spawn(move || -> Result<(), String> {
                for row in rows {
                    air_trials(row, compiled, cfg, eval_seeds, routes)?;
                }
                Ok(())
            }));
        }
        for handle in handles {
            handle.join().map_err(|_| "air trial worker panicked")??;
        }
        Ok(())
    })?;
    Ok(result)
}

pub(super) fn battle_trace(
    battle: &clash_engine::state::Battle,
    tel: &clash_engine::telemetry::BattleTelemetry,
    p: &PlaybookPlan,
    index: usize,
    seconds: f64,
    stars: usize,
    damage: f64,
) -> Json {
    // done also contains skipped steps. Match exact logged step IDs to exclude diagnostic and skip messages.
    let deployments = p.log_steps.iter().filter_map(|(time, id)| {
        let step = p
            .steps
            .iter()
            .find(|s| s.id == *id && s.action == Action::Deploy)?;
        Some(obj([
            ("unit", string(step.what.as_ref()?)),
            ("seconds", num(*time)),
            ("step", string(id)),
        ]))
    });
    let mut by_defense = std::collections::BTreeMap::<String, f64>::new();
    for &(id, amount) in &tel.building_damage_dealt {
        let key = &battle.building(clash_engine::state::BuildingId(id)).key;
        *by_defense.entry(key.clone()).or_default() += amount;
    }
    let mut survivors = std::collections::BTreeMap::<String, u32>::new();
    for u in battle.attackers.iter().filter(|u| u.alive) {
        *survivors.entry(u.name.clone()).or_default() += 1;
    }
    obj([
        (
            "defense_damage",
            obj(by_defense
                .into_iter()
                .map(|(key, value)| (key, num(value.round())))),
        ),
        ("cc_damage", num(tel.cc_damage_dealt.round())),
        (
            "hero_damage",
            obj(tel
                .def_hero_damage_dealt
                .iter()
                .map(|(k, v)| (k, num(v.round())))),
        ),
        ("trap_damage", num(tel.total_trap_damage.round())),
        ("tome_at", tel.tome_cast_time_s.map_or(Json::Null, num)),
        (
            "tome_damage_pct",
            tel.tome_destruction_at_cast.map_or(Json::Null, num),
        ),
        (
            "survivors",
            obj(survivors.into_iter().map(|(k, v)| (k, num(v)))),
        ),
        ("index", num(index as f64)),
        ("seconds", num(seconds)),
        ("stars", num(stars as f64)),
        ("damage", num(damage)),
        ("deployments", arr(deployments)),
        (
            "casts",
            arr(p
                .attack
                .cast_log
                .iter()
                .map(|(t, key)| obj([("seconds", num(*t)), ("spell", string(key))]))),
        ),
    ])
}

fn air_trials(
    row: &mut super::ArmyEvalRow,
    compiled: &clash_engine::CompiledLayout,
    cfg: &RedTeamConfig,
    eval_seeds: usize,
    routes: bool,
) -> Result<(), String> {
    use clash_engine::{setup, state::Plan};
    let hydra = row.army_id.starts_with("clone");
    let mut triples = 0;
    let mut damage = 0.;
    let mut time = 0.;
    for index in 0..eval_seeds {
        let opts = super::make_battle_options(
            super::eval_battle_seed_for_army(cfg.seed, &row.army_id, index),
            cfg.ranked,
        );
        for variant in [
            "full",
            "mode_timing",
            "no_gear",
            "no_warden_gear",
            "no_tome",
            "no_rage_gem",
            "no_duke_gear",
            "no_arrow_building_damage",
            "no_backpack_building_damage",
            "no_both_building_damage",
            "no_meteor",
            "queen_adjacent",
            "no_arrow",
            "no_orb",
            "no_cc_troops",
            "yeti_only",
            "no_totem",
            "no_clone",
            "no_siege_cc",
            "no_spells",
            "no_spells_siege_cc",
        ] {
            if (routes && variant != "full")
                || (hydra
                    && row.tier == ArmyTier::Th17War
                    && matches!(
                        variant,
                        "no_backpack_building_damage" | "no_both_building_damage"
                    ))
                || (!hydra && matches!(variant, "no_clone" | "yeti_only"))
                || (variant == "no_totem" && hydra && row.tier == ArmyTier::Th17War)
            {
                continue;
            }
            let mut battle = setup::build_compiled(compiled, &row.chosen_plan, &opts)
                .map_err(|e| format!("{} {variant}: {e:?}", row.army_id))?;
            // Keep passive boosts, hero movement, defender hits and the chosen plan fixed.
            if matches!(
                variant,
                "no_arrow_building_damage" | "no_both_building_damage"
            ) {
                battle.params.arrow_building_damage = false;
            }
            if matches!(
                variant,
                "no_backpack_building_damage" | "no_both_building_damage"
            ) {
                battle.params.backpack_building_damage = false;
            }
            if variant == "mode_timing" {
                battle.params.execution = if cfg.ranked {
                    clash_engine::ExecutionProfile::legends()
                } else {
                    clash_engine::ExecutionProfile::war_pro()
                };
            }
            let Plan::Playbook(plan) = &mut battle.plan else {
                return Err("expected a playbook".into());
            };
            // Sensitivity test for the precision of a visible Giant Arrow line.
            // Move tangentially by one tile, then use normal legal deployment snapping.
            if variant == "queen_adjacent" {
                let Some(step) = std::rc::Rc::make_mut(&mut plan.steps).iter_mut().find(|s| {
                    s.action == Action::Deploy
                        && s.what.as_deref() == Some("Archer Queen")
                        && s.at.starts_with("deploy_point:")
                }) else {
                    continue;
                };
                let (x, y) = step.at["deploy_point:".len()..]
                    .split_once(',')
                    .ok_or("bad Queen anchor")?;
                let mut x = x.trim().parse::<f64>().map_err(|_| "bad x")?;
                let mut y = y.trim().parse::<f64>().map_err(|_| "bad y")?;
                let offset = if index % 2 == 0 { 1. } else { -1. };
                if (x - 22.).abs() > (y - 22.).abs() {
                    y += offset;
                } else {
                    x += offset;
                }
                step.at = format!("deploy_point:{x},{y}");
            }
            let remove = |kind: &str| {
                variant.starts_with("no_spells")
                    || (variant == "no_totem" && kind == "totem")
                    || (variant == "no_clone" && kind == "clone")
            };
            for (kind, n) in plan.attack.spells.iter_mut() {
                if remove(kind) {
                    *n = 0;
                }
            }
            for slot in plan.attack.stock.iter_mut() {
                if clash_engine::plans::spell_key(&slot.name).is_some_and(remove) {
                    slot.remaining = 0;
                }
            }
            let siege = if hydra { "Battle Blimp" } else { "Sky Wagon" };
            if variant == "no_cc_troops" {
                battle.onboard_cargo.clear();
            } else if variant == "yeti_only" {
                battle
                    .onboard_cargo
                    .retain(|entry| entry.name == "Super Yeti");
                if battle.onboard_cargo.len() != 1 {
                    return Err("missing Super Yeti".into());
                }
            }
            for (hero, kit) in plan.attack.loadouts.iter_mut() {
                kit.equipment.retain(|item| match variant {
                    "no_gear" => false,
                    "no_warden_gear" => hero != "Grand Warden",
                    "no_tome" => item != "Eternal Tome",
                    "no_rage_gem" => item != "Rage Gem",
                    "no_duke_gear" => hero != "Dragon Duke",
                    "no_meteor" => item != "Meteor Staff",
                    "no_arrow" => item != "Giant Arrow",
                    "no_orb" => item != "Dark Orb",
                    _ => true,
                });
            }
            // Heroes deployed from a playbook tick read the RunningPlan snapshot.
            Arc::make_mut(&mut plan.attack.config).loadouts = plan.attack.loadouts.to_vec();
            if variant.ends_with("siege_cc") {
                for (name, n) in plan.inventory.iter_mut() {
                    if name == siege {
                        *n = 0;
                    }
                }
                battle.onboard_cargo.clear();
            }
            let (res, tel, route) = if routes {
                let mut route = super::air_route::AirRoute::new(&battle);
                let (res, tel, combat) = battle.run_with_air_telemetry(|b, t| route.sample(b, t));
                (res, tel, Some(route.into_json(combat)))
            } else {
                let (res, tel) = battle.run_with_telemetry();
                (res, tel, None)
            };
            let Plan::Playbook(p) = &battle.plan else {
                unreachable!()
            };
            if p.attack.cast_log.iter().any(|(_, key)| remove(key))
                || (variant.ends_with("siege_cc")
                    && battle.attackers.iter().any(|u| u.name == siege))
            {
                return Err(format!("{} intervention failed: {variant}", row.army_id));
            }
            if variant == "full" {
                triples += usize::from(res.stars == 3);
                damage += res.destruction as f64;
                time += res.time.clamp(0., 180.);
            }
            if !battle.params.arrow_building_damage
                && (tel.arrow_air_defense_kills != 0 || tel.arrow_sweeper_kills != 0)
            {
                return Err("Giant Arrow destroyed a building in a disabled trial".into());
            }
            if matches!(variant, "no_tome" | "no_warden_gear") && tel.tome_cast_time_s.is_some() {
                return Err("Warden equipment was not removed".into());
            }
            let trace = battle_trace(
                &battle,
                &tel,
                p,
                index,
                res.time,
                res.stars,
                res.destruction as f64,
            );
            let mut spawned = std::collections::BTreeMap::<String, usize>::new();
            for u in &battle.attackers {
                let prefix = if u.extra.clone { "clone/" } else { "" };
                *spawned.entry(format!("{prefix}{}", u.name)).or_default() += 1;
            }
            let mut record = obj([
                ("variant", string(variant)),
                ("peak_rage_housing", num(tel.peak_rage_housing as f64)),
                ("rage_over_cap_seconds", num(tel.rage_over_cap_seconds)),
                (
                    "wagon_launches",
                    Json::Arr(tel.wagon_launches.iter().copied().map(num).collect()),
                ),
                (
                    "air_siege",
                    obj([
                        ("damage_taken", num(tel.siege_damage)),
                        (
                            "sources",
                            obj(tel
                                .siege_damage_by_source
                                .iter()
                                .map(|(k, d)| (k.as_str(), num(*d)))),
                        ),
                        ("trap_damage", num(tel.siege_trap_damage)),
                        ("tome_blocked_raw", num(tel.siege_tome_blocked_raw)),
                        ("live_s", num(tel.siege_live_seconds)),
                        ("tome_s", num(tel.siege_tome_seconds)),
                        ("ad_range_s", num(tel.siege_ad_range_seconds)),
                        ("ad_lock_s", num(tel.siege_ad_lock_seconds)),
                    ]),
                ),
                ("arrow_ad_kills", num(tel.arrow_air_defense_kills as f64)),
                ("arrow_sweeper_kills", num(tel.arrow_sweeper_kills as f64)),
                (
                    "direct_copies",
                    obj(tel.clone_copies.iter().map(|(k, n)| (k, num(*n)))),
                ),
                ("trace", trace),
                (
                    "units",
                    obj(spawned.into_iter().map(|(k, n)| (k, num(n as f64)))),
                ),
                ("totem_absorbed", num(tel.defense.totem_absorbed)),
                ("tome_blocked_raw", num(tel.defense.tome_blocked_raw)),
                ("sweeper_tiles", num(tel.defense.sweeper_tiles)),
            ]);
            if let (Some(route), Json::Obj(fields)) = (route, &mut record) {
                fields.push(("route".into(), route));
            }
            row.traces.push(record);
        }
    }
    if (row.avg_destruction - damage / eval_seeds as f64).abs() > 1e-9
        || (row.avg_time - time / eval_seeds as f64).abs() > 1e-9
        || (row.three_star_rate - triples as f64 / eval_seeds as f64).abs() > 1e-9
    {
        return Err(format!("{} baseline did not reproduce", row.army_id));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redteam::eval_battle_seed_for_army;
    #[test]
    fn probe_variants_pair_seeds_and_isolate_the_timing_change() {
        let rows = roster().unwrap();
        let a = rows
            .iter()
            .find(|r| r.id == "rc-charge-root-rider-17-2")
            .unwrap();
        let b = rows.iter().find(|r| r.id == PACED).unwrap();
        for key in ["troops", "spells", "cc", "loadouts"] {
            assert_eq!(a.build_json.at(key), b.build_json.at(key));
        }
        assert_eq!(
            eval_battle_seed_for_army(1, &a.id, 4),
            eval_battle_seed_for_army(1, &b.id, 4)
        );
        let step = |group: &str| {
            obj([
                ("action", string("deploy")),
                ("group", string(group)),
                ("when", obj([("after", string("opener_rc"))])),
            ])
        };
        let mut plan = obj([("steps", arr([step("charge"), step("main")]))]);
        let original = plan.clone();
        apply_schedule(&a.id, &mut plan).unwrap();
        assert_eq!(plan, original);
        apply_schedule(&b.id, &mut plan).unwrap();
        let steps = plan.at("steps").arr();
        assert_eq!(steps[0], step("charge"));
        let gate = steps[1].at("when").at("all").arr();
        assert_eq!(gate[0], *step("main").at("when"));
        assert_eq!(gate[1].at("t").f64(), 50.);
    }
}
