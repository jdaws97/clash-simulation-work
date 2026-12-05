use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use crate::armies::{list, object, put, string};
use crate::catalog::Catalog;
use crate::compile::Compiler;
use crate::json::Json;
use crate::scoring::{
    self, defender_trophies, meta_th_mix, meta_th_mix_for_defender, meta_v2_scenarios,
    objective_v2, prepare_meta_v2_plan, summarise_preselected_v2, summarise_v2, MetaOptions,
    Observations, Outcome, Scenario, Scorer, SkillTier, BATTLE_TIME_LIMIT_S,
};
use crate::scouting::{
    analyze_visible_geometry, hidden_sample, ScoutMode, ScoutPolicy, HIDDEN_SAMPLES,
    WAR_HIDDEN_SAMPLES,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn load_catalog() -> Arc<Catalog> {
    let path = repo_root().join("data/generated/catalog.json");
    Arc::new(Catalog::load(&path).expect("load pinned catalog"))
}

/// Build a realistic compartmentalized base layout surrounded by outer grass
/// (`village = 44`, walled compartments in `10..=34`, leaving wide exterior
/// grass rings `0..10` and `35..44` plus open interior 2x2 gaps).
fn compartmentalized_layout(th: i64) -> Json {
    let mut walls = Vec::new();
    for x in 10..=34 {
        walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(10.0)]));
        walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(34.0)]));
    }
    for y in 11..34 {
        walls.push(Json::Arr(vec![Json::Num(10.0), Json::Num(y as f64)]));
        walls.push(Json::Arr(vec![Json::Num(34.0), Json::Num(y as f64)]));
    }
    // Inner cross dividers leaving clean interior 2x2 gaps around the core.
    for x in 11..34 {
        if !(20..=24).contains(&x) {
            walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(22.0)]));
        }
    }
    let b = |key: &str, x: i64, y: i64| {
        scoring::object(vec![
            ("key", string(key)),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ])
    };
    let buildings = vec![
        b("th", 20, 20),
        b("cc", 20, 14),
        b("mono", 20, 26),
        b("scatter", 13, 14),
        b("scatter", 28, 26),
        b("inferno", 14, 26),
        b("inferno", 28, 14),
        b("xbow", 13, 18),
        b("xbow", 28, 18),
        b("ad", 12, 11),
        b("ad", 29, 11),
        b("ad", 12, 30),
        b("ad", 29, 30),
        b("wt", 16, 11),
        b("wt", 25, 30),
        b("bt", 25, 11),
        b("cannon", 16, 30),
        // Outer trash ring
        b("camp", 5, 18),
        b("camp", 36, 18),
        b("gm", 6, 12),
        b("ec", 36, 28),
    ];
    let mut layout = object();
    put(&mut layout, "town_hall", Json::Num(th as f64));
    put(&mut layout, "walls", Json::Arr(walls));
    put(&mut layout, "buildings", Json::Arr(buildings));
    put(&mut layout, "heroes", Json::Arr(Vec::new()));
    put(&mut layout, "traps", Json::Arr(Vec::new()));
    put(&mut layout, "cc_troops", Json::Arr(Vec::new()));
    layout
}

#[test]
fn war_mode_matches_defender_th_16_17_18() {
    let obs = Observations::default();
    for th in [16, 17, 18] {
        let mut opts = MetaOptions {
            mode: "war".to_owned(),
            defender_th: Some(th),
            ..MetaOptions::default()
        };
        let (mix, source) = meta_th_mix(&opts, &obs).expect("war mix");
        assert_eq!(source, "same-TH war");
        assert_eq!(mix, vec![(th, 1.0)]);

        opts.defender_th = None;
        let (auto_mix, auto_source) =
            meta_th_mix_for_defender(&opts, &obs, th).expect("auto war mix");
        assert_eq!(auto_source, "same-TH war");
        assert_eq!(auto_mix, vec![(th, 1.0)]);

        let v2 = meta_v2_scenarios(th, "war", SkillTier::WarPro, &[0], None, None)
            .expect("v2 war scenarios");
        assert_eq!(v2.th_mix, vec![(th, 1.0)]);
        assert!(v2.scenarios.iter().all(|s| s.town_hall == th));
        assert!(v2.scenarios.iter().all(|s| s.full_scout));
    }
}

#[test]
fn skill_tiers_abolish_stat_fudging_and_control_scout_depth() {
    let casual = SkillTier::Casual.profile();
    let legends = SkillTier::Legends.profile();
    let war_pro = SkillTier::WarPro.profile();

    for profile in [casual, legends, war_pro] {
        assert_eq!(profile.stat_multiplier, 1.0);
        assert_eq!(profile.tier.stat_multiplier(), 1.0);
    }
    assert!(casual.scout_sides < legends.scout_sides);
    assert!(legends.scout_sides < war_pro.scout_sides);
    assert!(casual.hidden_samples < legends.hidden_samples);
    assert!(legends.hidden_samples < war_pro.hidden_samples);
    assert!(casual.reaction_delay_s > legends.reaction_delay_s);
    assert!(legends.reaction_delay_s > war_pro.reaction_delay_s);
    assert!(!casual.full_scout && legends.full_scout && war_pro.full_scout);

    // Prepare a real meta_v2 plan at TH18 and verify strength is strictly 1.0.
    let catalog = load_catalog();
    let compiler = Compiler::load(&repo_root(), &catalog.stats).expect("compiler");
    let v2 = meta_v2_scenarios(18, "war", SkillTier::Legends, &[0], None, None).expect("v2");
    let first = &v2.scenarios[0];
    let plan = prepare_meta_v2_plan(&compiler, first).expect("prepare meta_v2 plan");
    assert_eq!(plan.at("strength").f64(), 1.0);
}

#[test]
fn hidden_sample_is_strictly_visible_only_and_avoids_outer_grass_for_heavy_traps() {
    let catalog = load_catalog();
    for th in [16, 17, 18] {
        let base = compartmentalized_layout(th);
        let geom = analyze_visible_geometry(&base, &catalog).expect("analyze visible geometry");

        // Strict visible-only isolation: mutate real hidden traps, teslas, and CC.
        let mut mutated = base.clone();
        let mut mutated_buildings = list(&mutated, "buildings").to_vec();
        mutated_buildings.push(scoring::object(vec![
            ("key", string("tesla")),
            ("x", Json::Num(2.0)),
            ("y", Json::Num(2.0)),
        ]));
        put(&mut mutated, "buildings", Json::Arr(mutated_buildings));
        put(
            &mut mutated,
            "traps",
            Json::Arr(vec![scoring::object(vec![
                ("key", string("giant")),
                ("x", Json::Num(1.0)),
                ("y", Json::Num(1.0)),
            ])]),
        );
        put(
            &mut mutated,
            "cc_troops",
            Json::Arr(vec![string("Dragon"), string("Dragon")]),
        );

        assert_eq!(
            hidden_sample(&base, &catalog, 42).expect("base sample"),
            hidden_sample(&mutated, &catalog, 42).expect("mutated sample"),
            "hidden_sample must never depend on actual traps, teslas, or CC"
        );

        let mut giga_total = 0usize;
        let mut giga_interior = 0usize;
        let mut giant_total = 0usize;
        let mut giant_interior = 0usize;
        let mut interior_teslas = 0usize;
        let mut total_teslas = 0usize;
        let mut tornado_near_th = 0usize;
        let mut tornado_total = 0usize;
        let mut seen_cc_troops = BTreeSet::new();

        for seed in 0..40 {
            let sample = hidden_sample(&base, &catalog, 1000 + seed).expect("sample");
            for trap in list(&sample, "traps") {
                let key = trap.at("key").str();
                let x = trap.at("x").i64();
                let y = trap.at("y").i64();
                match key {
                    "giga" => {
                        giga_total += 1;
                        if geom.interior_coverage(x, y, 2) == 4 {
                            giga_interior += 1;
                        }
                    }
                    "giant" => {
                        giant_total += 1;
                        if geom.interior_coverage(x, y, 2) == 4 {
                            giant_interior += 1;
                        }
                    }
                    "tornado" => {
                        tornado_total += 1;
                        let dist = (x as f64 + 0.5 - geom.th_center.0)
                            .hypot(y as f64 + 0.5 - geom.th_center.1);
                        if dist <= 10.0 {
                            tornado_near_th += 1;
                        }
                    }
                    _ => {}
                }
            }
            for b in list(&sample, "buildings") {
                if b.at("key").str() == "tesla" {
                    total_teslas += 1;
                    if geom.interior_coverage(b.at("x").i64(), b.at("y").i64(), 2) == 4 {
                        interior_teslas += 1;
                    }
                }
            }
            for troop in list(&sample, "cc_troops") {
                seen_cc_troops.insert(troop.str().to_owned());
            }
        }

        if th >= 17 {
            assert_eq!(giga_total, 40);
            assert_eq!(
                giga_interior, giga_total,
                "TH{th} Giga Bomb must never scatter onto outer grass when interior 2x2 gaps exist"
            );
        } else {
            assert_eq!(giga_total, 0);
        }
        assert_eq!(
            giant_interior, giant_total,
            "TH{th} Giant Bombs must never scatter onto outer grass when interior 2x2 gaps exist"
        );
        assert!(
            interior_teslas * 5 >= total_teslas * 3,
            "TH{th} majority of Hidden Teslas should sit in interior pockets ({interior_teslas}/{total_teslas})"
        );
        assert!(
            tornado_near_th * 5 >= tornado_total * 4,
            "TH{th} Tornado Trap should guard the TH/blimp corridor ({tornado_near_th}/{tornado_total})"
        );
        assert!(
            seen_cc_troops.contains("Ice Golem")
                && seen_cc_troops.contains("Furnace")
                && seen_cc_troops.contains("Super Minion")
                && seen_cc_troops.contains("Headhunter"),
            "TH{th} defensive CC pool should draw realistic meta troops, got {seen_cc_troops:?}"
        );
    }
}

#[test]
fn visible_scouting_defaults_to_full_base_and_supports_war_deep_mode() {
    let catalog = load_catalog();
    let compiler = Compiler::load(&repo_root(), &catalog.stats).expect("compiler");
    let layout = compartmentalized_layout(17);

    let mut scenarios = Vec::new();
    let mut plans = Vec::new();
    for (k, angle) in scoring::angles(4, 0.0).into_iter().enumerate() {
        let scenario = Scenario {
            army: "meta_v2:zap-totem-dragons-17-1".to_owned(),
            town_hall: 17,
            angle,
            seed: k as i64,
            weight: 0.25,
            modifier: None,
            group: 0,
            tactic: Json::Null,
            charge: None,
            full_scout: false,
        };
        let plan = prepare_meta_v2_plan(&compiler, &scenario).expect("compile legal v2 plan");
        scenarios.push(scenario);
        plans.push(plan);
    }
    let indices: Vec<usize> = (0..plans.len()).collect();
    let scorer = Scorer::new(catalog.clone(), vec![layout], scenarios, plans, indices)
        .expect("construct scorer");

    // Default scout = None under ScoutPolicy::Visible must do full-base
    // visible scouting across all 4 sides -> 1 committed side, 4*3 planning
    // battles, 1 evaluation battle.
    let legends_run = scorer
        .scout(catalog.clone(), 0, 1, ScoutPolicy::Visible, None)
        .expect("legends full-base visible scout");
    assert_eq!(legends_run.planning_battles, 4 * HIDDEN_SAMPLES);
    assert_eq!(legends_run.evaluation_battles, 1);
    assert_eq!(legends_run.outcomes.len(), 1);
    assert!((legends_run.scenarios[0].weight - 1.0).abs() < 1e-12);

    // Explicit WarDeep uses the deeper 5-sample hidden-state ensemble.
    let war_run = scorer
        .scout_with_mode(catalog, 0, 1, ScoutPolicy::Visible, ScoutMode::WarDeep)
        .expect("war deep visible scout");
    assert_eq!(war_run.planning_battles, 4 * WAR_HIDDEN_SAMPLES);
    assert_eq!(war_run.evaluation_battles, 1);
    assert_eq!(war_run.outcomes.len(), 1);
}

#[test]
fn evaluation_v2_computes_timefail_cvar_worst_archetype_and_cis() {
    let make_sc = |army: &str, weight: f64, group: i64| Scenario {
        army: army.to_owned(),
        town_hall: 18,
        angle: 0.0,
        seed: group,
        weight,
        modifier: None,
        group,
        tactic: Json::Null,
        charge: None,
        full_scout: true,
    };
    let scenarios = vec![
        // Archetype A: 3-star crush (0 defender trophies)
        make_sc("meta_v2:rc-charge-root-rider-18-1", 0.05, 0),
        // Archetype A: 2-star 92% timefail at 180s
        make_sc("meta_v2:rc-charge-root-rider-18-1", 0.15, 1),
        // Archetype B: 2-star 74% fast fail (140s, NOT timefail)
        make_sc("meta_v2:fireball-warden-18-1", 0.40, 2),
        // Archetype C: 1-star 64% defense (180s timefail)
        make_sc("meta_v2:electro-dragon-18-1", 0.40, 3),
    ];
    let outcomes = vec![
        Outcome {
            stars: 3,
            destruction: 100.0,
            th_destroyed: true,
            time: 132.0,
        },
        Outcome {
            stars: 2,
            destruction: 92.0,
            th_destroyed: true,
            time: BATTLE_TIME_LIMIT_S,
        },
        Outcome {
            stars: 2,
            destruction: 74.0,
            th_destroyed: true,
            time: 140.0,
        },
        Outcome {
            stars: 1,
            destruction: 64.0,
            th_destroyed: false,
            time: BATTLE_TIME_LIMIT_S,
        },
    ];

    let ev = summarise_preselected_v2(&scenarios, &outcomes, SkillTier::Legends)
        .expect("summarise_preselected_v2");
    let ev_via_v2 =
        summarise_v2(&scenarios, &outcomes, Some(1), SkillTier::Legends).expect("summarise_v2");
    assert!((ev.base.ranked_trophies - ev_via_v2.base.ranked_trophies).abs() < 1e-12);

    // Timefails: 0.15 (2* at 180s) + 0.40 (1* at 180s) = 0.55.
    assert!((ev.timefail_rate - 0.55).abs() < 1e-12);

    // Defender trophies:
    // 3* 100% -> 0 (w=0.05)
    // 2* 92%  -> 40 - (16 + floor(42/3)=14) = 10 (w=0.15)
    // 2* 74%  -> 40 - (16 + floor(24/3)=8)  = 16 (w=0.40)
    // 1* 64%  -> 40 - (5 + floor(63/9)=7)   = 28 (w=0.40)
    assert_eq!(defender_trophies(3, 100.0), 0);
    assert_eq!(defender_trophies(2, 92.0), 10);
    assert_eq!(defender_trophies(2, 74.0), 16);
    assert_eq!(defender_trophies(1, 64.0), 28);

    // Bottom 10% tail: 0.05 at 0 + 0.05 at 10 -> p10 = 10.0, cvar10 = 5.0!
    assert!((ev.p10_trophies - 10.0).abs() < 1e-12);
    assert!((ev.cvar10_trophies - 5.0).abs() < 1e-12);
    assert!(ev.cvar10_trophies <= ev.p10_trophies);
    assert!(ev.p10_trophies <= ev.base.ranked_trophies);

    // Worst archetype: rc-charge-root-rider has 0.05 / 0.20 = 0.25 3-star rate.
    assert_eq!(
        ev.worst_archetype.as_deref(),
        Some("meta_v2:rc-charge-root-rider-18-1@TH18")
    );
    assert!((ev.worst_archetype_rate - 0.25).abs() < 1e-12);

    // Confidence intervals contain point estimates and stay in legal ranges.
    assert!(ev.trophy_ci95.low <= ev.base.ranked_trophies);
    assert!(ev.base.ranked_trophies <= ev.trophy_ci95.high);
    assert!(ev.trophy_ci95.low >= 0.0 && ev.trophy_ci95.high <= 40.0);
    assert!(ev.three_star_ci95.low <= ev.base.three_star_rate);
    assert!(ev.base.three_star_rate <= ev.three_star_ci95.high);
    assert!(ev.three_star_ci95.low >= 0.0 && ev.three_star_ci95.high <= 1.0);
    assert!(ev.destruction_ci95.low <= ev.base.avg_destruction);
    assert!(ev.base.avg_destruction <= ev.destruction_ci95.high);
    assert!(ev.effective_samples > 1.0);

    // Risk-aware objective_v2 penalizes single-archetype vulnerability when
    // base metrics are otherwise equal.
    let mut vulnerable = ev.clone();
    vulnerable.worst_archetype_rate = 1.0;
    assert!(
        objective_v2(&ev, "war", 0, None) > objective_v2(&vulnerable, "war", 0, None),
        "objective_v2 must penalize high worst_archetype_rate"
    );

    // JSON serialization includes all new v2 fields cleanly.
    let json = ev.to_json();
    assert!((json.at("timefail_rate").f64() - 0.55).abs() < 1e-12);
    assert!((json.at("cvar10_trophies").f64() - 5.0).abs() < 1e-12);
    assert_eq!(json.at("skill_tier").str(), "legends");
}

#[test]
fn prepare_meta_v2_plan_wires_queen_charge_and_subset_pairs_dedupes_effective_samples() {
    let catalog = load_catalog();
    let compiler = Compiler::load(&repo_root(), &catalog.stats).expect("compiler");
    let v2 = meta_v2_scenarios(16, "war", SkillTier::Legends, &[0], None, None).expect("v2 th16");
    let qc_lalo = v2
        .scenarios
        .iter()
        .find(|s| s.army == "meta_v2:queen-charge-lalo-16-1")
        .expect("TH16 queen-charge-lalo scenario");
    let plan = prepare_meta_v2_plan(&compiler, qc_lalo).expect("compile qc lalo");
    assert_eq!(plan.at("$type").str(), "AttackPlan");
    assert_eq!(plan.at("charge_hero").str(), "Archer Queen");
    assert_eq!(plan.at("_charge_n").i64(), 5);
    assert!(list(&plan, "push_heroes")
        .iter()
        .all(|h| h.opt_str() != Some("Archer Queen")));
    assert!(list(&plan, "funnel_heroes")
        .iter()
        .all(|e| e.arr()[0].opt_str() != Some("Archer Queen")));
    assert!(list(&plan, "support").is_empty());

    // PreparedPlans accepts raw 1.0 strength on v2 ExecutionProfile scenarios
    // even when legacy skill(seed) != 1.0 (e.g., seed = 0 -> skill = exp(-0.192)).
    let mut provider = scoring::PreparedPlans {
        scenarios: vec![qc_lalo.clone()],
        plans: vec![plan.clone()],
        indices: vec![0],
    };
    let prepared = scoring::PlanProvider::prepare(&mut provider, qc_lalo, 1.0)
        .expect("v2 PreparedPlans accepts raw 1.0 strength");
    assert_eq!(prepared.at("strength").f64(), 1.0);

    // SubsetPairs (scout = Some(2) over 4 sides in 1 group) emits C(4,2)=6
    // Selection rows across at most 3 distinct winning sides; effective_samples
    // must reflect unique aggregated scenarios (<= 3.0), NEVER inflated to 6.0.
    let scenarios: Vec<Scenario> = (0..4)
        .map(|k| Scenario {
            army: "meta_v2:zap-totem-dragons-18-1".to_owned(),
            town_hall: 18,
            angle: k as f64 * 1.5,
            seed: k,
            weight: 0.25,
            modifier: None,
            group: 0,
            tactic: Json::Null,
            charge: None,
            full_scout: false,
        })
        .collect();
    let outcomes = vec![
        Outcome {
            stars: 3,
            destruction: 100.0,
            th_destroyed: true,
            time: 120.0,
        },
        Outcome {
            stars: 2,
            destruction: 80.0,
            th_destroyed: true,
            time: 150.0,
        },
        Outcome {
            stars: 2,
            destruction: 70.0,
            th_destroyed: true,
            time: 160.0,
        },
        Outcome {
            stars: 1,
            destruction: 60.0,
            th_destroyed: false,
            time: 180.0,
        },
    ];
    let ev_pairs =
        summarise_v2(&scenarios, &outcomes, Some(2), SkillTier::Legends).expect("pairs summary");
    // Exact weights: side 0 wins 3/6 pairs (0.5), side 1 wins 2/6 (1/3), side 2 wins 1/6 (1/6).
    // sum(w^2) = 9/36 + 4/36 + 1/36 = 14/36 -> n_eff = 36/14 = 2.57142857...
    assert!(
        (ev_pairs.effective_samples - (36.0 / 14.0)).abs() < 1e-9,
        "expected aggregated n_eff = 36/14, got {}",
        ev_pairs.effective_samples
    );
}
