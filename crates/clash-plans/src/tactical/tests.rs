use std::f64::consts::{FRAC_PI_2, TAU};

use super::opener::{angle_dist, angle_from_center};
use super::*;
use crate::armies::{object, put, string};
use crate::meta_v2;
use crate::test_support::{catalog, with_compiler};

fn rotate_facing_90(mode: &str) -> &'static str {
    match mode {
        "E" => "S",
        "S" => "W",
        "W" => "N",
        "N" => "E",
        "NE" => "SE",
        "SE" => "SW",
        "SW" => "NW",
        "NW" => "NE",
        "ground" => "ground",
        "air" => "air",
        "both" => "both",
        "multi" => "multi",
        "single" => "single",
        "rage" => "rage",
        "poison" => "poison",
        "invis" => "invis",
        _ => "N",
    }
}

fn b_entry(key: &str, x: i64, y: i64, mode: Option<&str>) -> Json {
    let mut obj = object();
    put(&mut obj, "key", string(key));
    put(&mut obj, "x", Json::Num(x as f64));
    put(&mut obj, "y", Json::Num(y as f64));
    if let Some(m) = mode {
        put(&mut obj, "mode", string(m));
    }
    obj
}

/// Asymmetric TH17 layout with concentrated East/Southeast core value,
/// aligned North-East Air Defenses, and West-pointing Air Sweeper.
fn asymmetric_th17_layout() -> Json {
    let mut walls = Vec::new();
    for x in 10..=34 {
        walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(10.0)]));
        walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(34.0)]));
    }
    for y in 11..34 {
        walls.push(Json::Arr(vec![Json::Num(10.0), Json::Num(y as f64)]));
        walls.push(Json::Arr(vec![Json::Num(34.0), Json::Num(y as f64)]));
    }
    for y in 11..34 {
        if !(19..=23).contains(&y) {
            walls.push(Json::Arr(vec![Json::Num(24.0), Json::Num(y as f64)]));
        }
    }
    let buildings = vec![
        // Heavy East Fireball / Core killbox (x = 26..33, y = 17..27)
        b_entry("th", 26, 20, None),
        b_entry("cc", 26, 16, None),
        b_entry("mono", 30, 20, None),
        b_entry("scatter", 30, 16, None),
        b_entry("scatter", 30, 24, None),
        b_entry("inferno", 26, 25, Some("multi")),
        b_entry("inferno", 31, 28, Some("single")),
        b_entry("st", 28, 25, Some("rage")),
        b_entry("xbow", 25, 12, Some("both")),
        // Aligned Air Defenses along y = 12 (horizontal line across North)
        b_entry("ad", 12, 12, None),
        b_entry("ad", 19, 12, None),
        b_entry("ad", 30, 12, None),
        b_entry("ad", 14, 28, None),
        // Sweeper pointing West so East Blimp approaches safely from behind
        b_entry("sweeper", 22, 20, Some("W")),
        b_entry("sweeper", 18, 24, Some("W")),
        // Sparse West defenses
        b_entry("cannon", 12, 20, None),
        b_entry("at", 13, 24, None),
        b_entry("wt", 17, 17, None),
        b_entry("bt", 20, 29, None),
        // Outer trash buildings
        b_entry("camp", 5, 12, None),
        b_entry("camp", 36, 12, None),
        b_entry("gm", 5, 28, None),
        b_entry("ec", 36, 28, None),
    ];
    let mut layout = object();
    put(&mut layout, "town_hall", Json::Num(17.0));
    put(&mut layout, "walls", Json::Arr(walls));
    put(&mut layout, "buildings", Json::Arr(buildings));
    put(&mut layout, "heroes", Json::Arr(Vec::new()));
    put(&mut layout, "traps", Json::Arr(Vec::new()));
    put(&mut layout, "cc_troops", Json::Arr(Vec::new()));
    layout
}

/// Exact +90° rotation in village coordinates `(x, y) -> (44 - y - size, x)`.
fn rotate_layout_90(layout: &Json, cat: &Catalog) -> Json {
    let mut out = layout.clone();
    let rotated_walls: Vec<Json> = list(layout, "walls")
        .iter()
        .map(|w| {
            let x = w.arr()[0].i64();
            let y = w.arr()[1].i64();
            Json::Arr(vec![Json::Num((44 - y - 1) as f64), Json::Num(x as f64)])
        })
        .collect();
    put(&mut out, "walls", Json::Arr(rotated_walls));

    let rotated_buildings: Vec<Json> = list(layout, "buildings")
        .iter()
        .map(|b| {
            let key = b.at("key").str();
            let size = cat
                .building_types
                .iter()
                .find(|(k, _)| k == key)
                .map_or(3, |(_, kind)| kind.size as i64);
            let x = b.at("x").i64();
            let y = b.at("y").i64();
            let mut copy = b.clone();
            put(&mut copy, "x", Json::Num((44 - y - size) as f64));
            put(&mut copy, "y", Json::Num(x as f64));
            if let Some(m) = b.get("mode").and_then(Json::opt_str) {
                put(&mut copy, "mode", string(rotate_facing_90(m)));
            }
            copy
        })
        .collect();
    put(&mut out, "buildings", Json::Arr(rotated_buildings));
    out
}

#[test]
fn base_adaptive_openers_rotate_with_90_degree_base_rotation() {
    let cat = catalog();
    let base0 = asymmetric_th17_layout();
    let base90 = rotate_layout_90(&base0, &cat);
    let map0 = analyze_layout_json(&base0, &cat).expect("tactical map 0");
    let map90 = analyze_layout_json(&base90, &cat).expect("tactical map 90");

    with_compiler(|compiler| {
        for (build_id, expected_opener) in [
            ("fireball-warden-17-1", OpenerKind::FireballWarden),
            ("rc-charge-root-rider-17-1", OpenerKind::RcInvisCharge),
            ("clone-blimp-hydra-17-1", OpenerKind::CloneBlimp),
            ("zap-totem-dragons-17-1", OpenerKind::GiantArrowQueen),
        ] {
            let build = meta_v2::by_id(build_id)
                .expect("meta build")
                .to_build_json();
            let cands0 =
                synthesize_tactical_plans(&compiler, &build, &map0, TacticalSkillTier::WarPro, 5)
                    .expect("synth 0");
            let cands90 =
                synthesize_tactical_plans(&compiler, &build, &map90, TacticalSkillTier::WarPro, 5)
                    .expect("synth 90");

            let top0 = cands0
                .iter()
                .find(|c| c.blueprint.opener_kind == expected_opener)
                .unwrap_or_else(|| panic!("{build_id} missing {expected_opener:?} on base0"));
            let top90 = cands90
                .iter()
                .find(|c| c.blueprint.opener_kind == expected_opener)
                .unwrap_or_else(|| panic!("{build_id} missing {expected_opener:?} on base90"));

            let ang0 = angle_from_center(top0.blueprint.opener.deploy_pos);
            let ang90 = angle_from_center(top90.blueprint.opener.deploy_pos);
            let expected = (ang0 + FRAC_PI_2).rem_euclid(TAU);
            let err_deg = angle_dist(ang90, expected).to_degrees();
            assert!(
                err_deg <= 15.0,
                "{build_id} ({expected_opener:?}) failed 90° rotation adaptation: base0={:.1}°, expected={:.1}°, base90={:.1}° (err={:.1}°)",
                ang0.to_degrees(),
                expected.to_degrees(),
                ang90.to_degrees(),
                err_deg,
            );
        }
    });
}

#[test]
fn all_meta_v2_archetypes_synthesize_legal_runnable_plans_with_cleanup_and_flank_overgrowth() {
    let cat = catalog();
    let base = asymmetric_th17_layout();
    let mut base18 = base.clone();
    put(&mut base18, "town_hall", Json::Num(18.0));
    let map = analyze_layout_json(&base18, &cat).expect("tactical map 18");

    with_compiler(|compiler| {
        for spec in meta_v2::builds_for_th(18) {
            let build = spec.to_build_json();
            let cands =
                synthesize_tactical_plans(&compiler, &build, &map, TacticalSkillTier::Legends, 5)
                    .unwrap_or_else(|e| panic!("{} synthesis failed: {e}", spec.id()));
            assert!(
                cands.len() >= 4,
                "{} should synthesize >= 4 distinct candidates, got {}",
                spec.id(),
                cands.len()
            );
            for cand in &cands {
                assert_eq!(cand.plan.at("strength").f64(), 1.0);
                assert_eq!(cand.plan.at("$type").str(), "PlaybookPlan");
                crate::content::validate_plan(&cand.plan)
                    .unwrap_or_else(|e| panic!("{} invalid plan: {e}", spec.id()));
                // Overgrowth must NEVER target Town Hall.
                for step in list(&cand.plan, "steps") {
                    if step.get("what").and_then(Json::opt_str) == Some("Overgrowth Spell") {
                        assert_ne!(
                            step.get("at").and_then(Json::opt_str),
                            Some("th"),
                            "{} Overgrowth must never target TH",
                            spec.id()
                        );
                    }
                }
                // ALL main combat waves (both lead tanks and follow-up core
                // troops) must be in the primary cohort so `group:main` never
                // vanishes when 1-2 lead Ice Golems / Lava Hounds die.
                let main_deploy_steps: Vec<&Json> = list(&cand.plan, "steps")
                    .iter()
                    .filter(|s| {
                        s.get("id").and_then(Json::opt_str).is_some_and(|id| {
                            id.starts_with("main_lead_") || id.starts_with("main_wave_")
                        })
                    })
                    .collect();
                assert!(!main_deploy_steps.is_empty());
                assert!(
                    main_deploy_steps
                        .iter()
                        .all(|s| s.get("primary") == Some(&Json::Bool(true))),
                    "{} must mark all main_lead_* and main_wave_* steps primary:true",
                    spec.id()
                );
                // Cleanup reserve timing prevents early 42s army dump.
                if cand.blueprint.cleanup.reserved_housing > 0 {
                    assert!(cand.blueprint.cleanup.min_delay_after_main_s >= 30.0);
                    assert!(list(&cand.plan, "steps")
                        .iter()
                        .any(|s| s.get("completion") == Some(&Json::Bool(true))));
                }
            }
            // Actually run candidate #0 in the battle engine!
            let runner = Runner::new(
                cat.clone(),
                PreparedInputs::new(vec![base18.clone()], vec![cands[0].plan.clone()]),
            );
            let rows = runner
                .run(&[Job::new(0, 0, 7, 18, None)], 1)
                .unwrap_or_else(|e| panic!("{} battle failed: {e:?}", spec.id()));
            assert_eq!(rows.len(), 1);
            assert!(rows[0].destruction <= 100);
        }
    });
}

#[test]
fn visible_selection_has_zero_oracle_leakage() {
    let cat = catalog();
    let base = asymmetric_th17_layout();
    let mut mutated = base.clone();
    let mut bld = list(&mutated, "buildings").to_vec();
    bld.push(b_entry("tesla", 20, 20, None));
    put(&mut mutated, "buildings", Json::Arr(bld));
    put(
        &mut mutated,
        "traps",
        Json::Arr(vec![b_entry("giga", 21, 21, None)]),
    );
    put(
        &mut mutated,
        "cc_troops",
        Json::Arr(vec![
            string("Ice Golem"),
            string("Ice Golem"),
            string("Furnace"),
        ]),
    );
    let mut leaked_levels = object();
    put(&mut leaked_levels, "th", Json::Num(17.0));
    put(&mut leaked_levels, "tesla", Json::Num(15.0));
    put(&mut leaked_levels, "giga", Json::Num(3.0));
    put(&mut leaked_levels, "giant", Json::Num(10.0));
    put(&mut mutated, "levels", leaked_levels);

    let stripped = strip_hidden_visible_only(&mutated, &cat, 0).expect("strip visible");
    let stripped_levels = stripped
        .get("levels")
        .expect("visible building levels kept");
    assert!(stripped_levels.get("th").is_some());
    assert!(stripped_levels.get("tesla").is_none());
    assert!(stripped_levels.get("giga").is_none());
    assert!(stripped_levels.get("giant").is_none());

    let map_a = analyze_layout_json(&base, &cat).expect("map a");
    let map_b = analyze_layout_json(&mutated, &cat).expect("map b");
    let build = meta_v2::by_id("rc-charge-root-rider-17-1")
        .expect("rc rr")
        .to_build_json();

    with_compiler(|compiler| {
        let cands_a =
            synthesize_tactical_plans(&compiler, &build, &map_a, TacticalSkillTier::Casual, 4)
                .expect("cands a");
        let cands_b =
            synthesize_tactical_plans(&compiler, &build, &map_b, TacticalSkillTier::Casual, 4)
                .expect("cands b");
        let sel_a = select_best_visible_plan(
            cat.clone(),
            &base,
            &cands_a,
            TacticalSkillTier::Casual,
            99,
            1,
            None,
        )
        .expect("sel a");
        let sel_b = select_best_visible_plan(
            cat.clone(),
            &mutated,
            &cands_b,
            TacticalSkillTier::Casual,
            99,
            1,
            None,
        )
        .expect("sel b");
        assert_eq!(sel_a.winner_index, sel_b.winner_index);
        assert_eq!(sel_a.per_candidate_scores, sel_b.per_candidate_scores);
    });
}

fn find_step<'a>(plan: &'a Json, id: &str) -> Option<&'a Json> {
    list(plan, "steps")
        .iter()
        .find(|s| s.get("id").and_then(Json::opt_str) == Some(id))
}

fn parse_point_anchor(at: &str) -> Option<(f64, f64)> {
    let coords = at.strip_prefix("point:")?;
    let (xs, ys) = coords.split_once(',')?;
    Some((xs.parse().ok()?, ys.parse().ok()?))
}

#[test]
fn l1_fireball_rejects_builder_hut_hijack_and_avoids_lethal_warden_tiles() {
    let cat = catalog();

    // Case 1: Armed Builder's Hut centered inside a high-value cluster must NOT
    // hijack primary Fireball center when key defenses are in the cluster.
    let mut bh_layout = object();
    put(&mut bh_layout, "town_hall", Json::Num(18.0));
    put(&mut bh_layout, "walls", Json::Arr(Vec::new()));
    put(
        &mut bh_layout,
        "buildings",
        Json::Arr(vec![
            b_entry("bh", 20, 20, None),
            b_entry("mono", 17, 19, None),
            b_entry("scatter", 22, 19, None),
            b_entry("inferno", 20, 22, Some("multi")),
            b_entry("xbow", 17, 22, Some("both")),
        ]),
    );
    put(&mut bh_layout, "heroes", Json::Arr(Vec::new()));
    put(&mut bh_layout, "traps", Json::Arr(Vec::new()));
    put(&mut bh_layout, "cc_troops", Json::Arr(Vec::new()));

    let bh_map = analyze_layout_json(&bh_layout, &cat).expect("analyze bh layout");
    assert!(!bh_map.fireball_candidates.is_empty());
    assert!(
        bh_map
            .fireball_candidates
            .iter()
            .all(|c| c.target_key != "bh"),
        "Builder's Hut must not hijack primary Fireball centers when high-value defenses are in cluster: {:?}",
        bh_map.fireball_candidates
    );

    // Case 2: Lethal West perimeter (>1200 ground DPS from Ricochet + Multi-Gear)
    // vs survivable East trash-buffered perimeter (<=450 DPS) must pick survivable tile.
    let mut dps_layout = object();
    put(&mut dps_layout, "town_hall", Json::Num(18.0));
    put(&mut dps_layout, "walls", Json::Arr(Vec::new()));
    put(
        &mut dps_layout,
        "buildings",
        Json::Arr(vec![
            // High-value Fireball cluster in center
            b_entry("mono", 20, 20, None),
            b_entry("scatter", 23, 20, None),
            b_entry("inferno", 20, 23, Some("multi")),
            b_entry("inferno", 23, 23, Some("multi")),
            // Heavy outer ground DPS battery covering West edge (x ~ 8..13)
            b_entry("ric", 14, 17, None),
            b_entry("ric", 14, 21, None),
            b_entry("mgt", 14, 25, Some("long")),
            // Safe outer trash buffer on the East so East perimeter is out of lethal DPS
            b_entry("camp", 29, 17, None),
            b_entry("camp", 29, 23, None),
            b_entry("gs", 33, 20, None),
        ]),
    );
    put(&mut dps_layout, "heroes", Json::Arr(Vec::new()));
    put(&mut dps_layout, "traps", Json::Arr(Vec::new()));
    put(&mut dps_layout, "cc_troops", Json::Arr(Vec::new()));

    let dps_map = analyze_layout_json(&dps_layout, &cat).expect("analyze dps layout");
    let top = dps_map
        .fireball_candidates
        .first()
        .expect("fireball candidate");
    assert!(
        top.warden_dps_exposure <= 450.0,
        "expected survivable Warden walk-in tile (<= 450 DPS), got {:.0} DPS at {:?}",
        top.warden_dps_exposure,
        top.warden_pos
    );
}

#[test]
fn p1_through_p6_tactical_plan_invariants() {
    let cat = catalog();
    let mut base18 = asymmetric_th17_layout();
    put(&mut base18, "town_hall", Json::Num(18.0));
    let map = analyze_layout_json(&base18, &cat).expect("tactical map 18");
    let th_pos = map.buildings.iter().find(|b| b.is_th).map(|b| (b.cx, b.cy));

    with_compiler(|compiler| {
        // P1, P3, P4: RC Charge Root Riders (TH18)
        let rr_build = meta_v2::by_id("rc-charge-root-rider-18-1")
            .expect("rr build")
            .to_build_json();
        let rr_cands =
            synthesize_tactical_plans(&compiler, &rr_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("rr synth");
        let rr = rr_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::RcInvisCharge)
            .expect("rc opener candidate");

        // P1: `main_rc_redeploy` waits on `main_lead_*` (not just `opener_rc_recall + 5s`).
        let redep = find_step(&rr.plan, "main_rc_redeploy").expect("main_rc_redeploy");
        let redep_when = format!("{:?}", redep.at("when"));
        assert!(
            redep_when.contains("main_lead_") && redep_when.contains("opener_rc_recall"),
            "main_rc_redeploy must wait for main_lead_* + opener_rc_recall, got {redep_when}"
        );

        // P3: Ground main push order — tanks at t0, SWB at +0.6s, GW at +1.2s,
        // Healers at +1.4s, AQ at +2.0..2.8s, Valkyrie at +2.8..3.5s, Headhunter reactive.
        let swb = find_step(&rr.plan, "breach_swb").expect("breach_swb");
        assert_eq!(swb.at("when").at("after").str(), "main_lead_ice_golem");
        assert!((swb.at("when").at("delay").f64() - 0.6).abs() < 1e-6);

        let gw = find_step(&rr.plan, "main_hero_warden").expect("main_hero_warden");
        assert_eq!(gw.at("when").at("after").str(), "main_lead_ice_golem");
        assert!(gw.at("when").at("delay").f64() <= 1.5);

        let healers = find_step(&rr.plan, "main_healers").expect("main_healers");
        assert_eq!(healers.at("when").at("after").str(), "main_lead_ice_golem");
        assert!(healers.at("when").at("delay").f64() <= 2.0);

        let valk = list(&rr.plan, "steps")
            .iter()
            .find(|s| s.get("what").and_then(Json::opt_str) == Some("Valkyrie"))
            .expect("Valkyrie step");
        assert_eq!(valk.at("when").at("after").str(), "main_lead_ice_golem");
        let valk_delay = valk.at("when").at("delay").f64();
        assert!(
            (2.8..=3.5).contains(&valk_delay),
            "Valkyrie must deploy at t0+2.8..3.5s after tanks absorb aggro, got {valk_delay}"
        );

        let hh = find_step(&rr.plan, "main_headhunters").expect("main_headhunters");
        let hh_when = format!("{:?}", hh.at("when"));
        assert!(
            hh_when.contains("defenders_near"),
            "Headhunter must wait for reactive hero/CC contact, got {hh_when}"
        );

        // P4: Flank Overgrowth emits exact `point:<ox>,<oy>` with >= 7.5t corridor clearance & TH clearance.
        let entry_pt = map
            .sector_flows
            .iter()
            .min_by(|a, b| {
                angle_dist(rr.blueprint.entry_angle_rad, angle_from_center(a.entry_pos)).total_cmp(
                    &angle_dist(rr.blueprint.entry_angle_rad, angle_from_center(b.entry_pos)),
                )
            })
            .map(|f| f.entry_pos)
            .expect("sector flow");
        for step in list(&rr.plan, "steps") {
            if step.get("what").and_then(Json::opt_str) == Some("Overgrowth Spell") {
                let at = step.at("at").str();
                let pos = parse_point_anchor(at)
                    .unwrap_or_else(|| panic!("Overgrowth must use point: anchor, got {at}"));
                let perp = super::opener::corridor_perp_distance(
                    pos,
                    rr.blueprint.entry_angle_rad,
                    entry_pt,
                    th_pos,
                );
                assert!(
                    perp >= super::opener::FLANK_OVERGROWTH_MIN_PERP - 0.05,
                    "Overgrowth {at} too close to main corridor: perp={perp:.2}"
                );
                if let Some((tx, ty)) = th_pos {
                    let d_th = (pos.0 - tx).hypot(pos.1 - ty);
                    assert!(
                        d_th >= 6.4,
                        "Overgrowth {at} too close to TH: d_th={d_th:.2}"
                    );
                }
            }
        }

        // P2 & P6: Fireball Warden (TH18)
        let fb_build = meta_v2::by_id("fireball-warden-18-1")
            .expect("fb build")
            .to_build_json();
        let fb_cands =
            synthesize_tactical_plans(&compiler, &fb_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("fb synth");
        let fb = fb_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::FireballWarden)
            .expect("fireball candidate");

        // P2: exact deploy_point Warden + Coco Loon + Healers, NO pre-FB Ice Block,
        // exact point Invis BEFORE Fireball, exact point Fireball + individual EQ steps.
        let gw_open = find_step(&fb.plan, "opener_warden").expect("opener_warden");
        assert!(gw_open.at("at").str().starts_with("deploy_point:"));
        let coco = find_step(&fb.plan, "opener_coco_loon").expect("opener_coco_loon");
        assert_eq!(coco.at("at").str(), gw_open.at("at").str());
        let open_h = find_step(&fb.plan, "opener_healers").expect("opener_healers");
        assert_eq!(open_h.at("at").str(), gw_open.at("at").str());
        assert!(
            find_step(&fb.plan, "opener_ice_block").is_none(),
            "suicidal pre-Fireball opener_ice_block must be removed"
        );
        let fb_step = find_step(&fb.plan, "opener_fireball").expect("opener_fireball");
        assert!(fb_step.at("aim").str().starts_with("point:"));
        if let Some(inv0) = find_step(&fb.plan, "opener_fb_invis_0") {
            assert!(
                inv0.at("at").str().starts_with("point:"),
                "Fireball Invis must target exact point:, got {}",
                inv0.at("at").str()
            );
            assert!(
                fb_step
                    .at("when")
                    .at("after")
                    .str()
                    .starts_with("opener_fb_invis_"),
                "opener_fireball must trigger AFTER Invis masks"
            );
        }
        let eq0 = find_step(&fb.plan, "opener_fb_eq_0").expect("opener_fb_eq_0");
        let eq1 = find_step(&fb.plan, "opener_fb_eq_1").expect("opener_fb_eq_1");
        assert_eq!(eq0.at("at").str(), fb_step.at("aim").str());
        assert_eq!(eq1.at("at").str(), fb_step.at("aim").str());
        assert_eq!(eq0.at("count").i64(), 1);
        assert_eq!(eq1.at("count").i64(), 1);
        assert_eq!(eq0.at("when").at("after").str(), "opener_fireball");
        assert!((eq0.at("when").at("delay").f64() - 0.8).abs() < 1e-6);

        // P6: Early Flame Flinger (t <= 8s) at deploy_point + staged Rocket Balloon waves.
        let ff = find_step(&fb.plan, "early_flame_flinger").expect("early_flame_flinger");
        assert!(ff.at("at").str().starts_with("deploy_point:"));
        assert!(ff.at("when").at("t").f64() <= 8.0);
        assert!(find_step(&fb.plan, "early_flinger_test").is_some());

        let rloon_waves: Vec<&Json> = list(&fb.plan, "steps")
            .iter()
            .filter(|s| s.get("what").and_then(Json::opt_str) == Some("Rocket Balloon"))
            .collect();
        assert!(
            rloon_waves.len() >= 4,
            "17 Rocket Balloons must split into staged waves, got {}",
            rloon_waves.len()
        );
        let mut rloon_sum = 0i64;
        for w in &rloon_waves {
            let c = w.at("count").i64();
            assert!(
                (3..=4).contains(&c),
                "each Rocket Balloon wave should be 3-4 loons, got {c}"
            );
            assert_eq!(w.get("primary"), Some(&Json::Bool(true)));
            rloon_sum += c;
        }
        assert_eq!(rloon_sum, 17);

        // P5: Queen Charge spell support & DirectSmash LaLo hero kill-squad ordering.
        let qc_build = meta_v2::by_id("queen-charge-lalo-18-1")
            .expect("qc lalo build")
            .to_build_json();
        let qc_cands =
            synthesize_tactical_plans(&compiler, &qc_build, &map, TacticalSkillTier::WarPro, 8)
                .expect("qc lalo synth");
        let qc = qc_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::QueenCharge)
            .expect("QueenCharge candidate");
        assert!(find_step(&qc.plan, "opener_qc_rage_0").is_some());
        assert!(find_step(&qc.plan, "opener_qc_freeze_0").is_some());
        assert!(find_step(&qc.plan, "opener_qc_poison").is_some());
        assert!(find_step(&qc.plan, "opener_qc_invis").is_some());

        if let Some(ds) = qc_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::DirectSmash)
        {
            let steps = list(&ds.plan, "steps");
            let pos_of = |id: &str| {
                steps
                    .iter()
                    .position(|s| s.get("id").and_then(Json::opt_str) == Some(id))
            };
            let queen_idx = pos_of("funnel_lalo_queen").expect("funnel_lalo_queen");
            let hound_idx = pos_of("main_lead_lava_hound").expect("main_lead_lava_hound");
            assert!(
                queen_idx < hound_idx,
                "DirectSmash LaLo must deploy hero kill-squad before Lava Hounds + Balloons"
            );
        }
    });
}

/// Extract all `after` delays referencing `target_id` inside a nested trigger JSON.
fn collect_after_delays(trigger: &Json, target_id: &str, out: &mut Vec<f64>) {
    if let Some(after) = trigger.get("after").and_then(Json::opt_str) {
        if after == target_id {
            out.push(trigger.get("delay").map_or(0.0, Json::f64));
        }
    }
    for key in ["all", "any"] {
        if let Some(Json::Arr(parts)) = trigger.get(key) {
            for part in parts {
                collect_after_delays(part, target_id, out);
            }
        }
    }
}

fn trigger_has_key_str(trigger: &Json, key: &str, expected: &str) -> bool {
    if trigger.get(key).and_then(Json::opt_str) == Some(expected) {
        return true;
    }
    for comb in ["all", "any"] {
        if let Some(Json::Arr(parts)) = trigger.get(comb) {
            if parts.iter().any(|p| trigger_has_key_str(p, key, expected)) {
                return true;
            }
        }
    }
    false
}

fn trigger_has_destruction_at_least(trigger: &Json, min_pct: f64) -> bool {
    if let Some(v) = trigger.get("destruction") {
        if v.f64() >= min_pct {
            return true;
        }
    }
    for comb in ["all", "any"] {
        if let Some(Json::Arr(parts)) = trigger.get(comb) {
            if parts
                .iter()
                .any(|p| trigger_has_destruction_at_least(p, min_pct))
            {
                return true;
            }
        }
    }
    false
}

#[test]
fn r1_r4_r5_r6_core_spells_rc_recall_cleanup_and_revive_invariants() {
    let cat = catalog();
    let mut base18 = asymmetric_th17_layout();
    put(&mut base18, "town_hall", Json::Num(18.0));
    let map = analyze_layout_json(&base18, &cat).expect("tactical map 18");

    with_compiler(|compiler| {
        // R1 & R4: RC Charge Root Riders (TH18, WarPro)
        let rr_build = meta_v2::by_id("rc-charge-root-rider-18-1")
            .expect("rr build")
            .to_build_json();
        let rr_cands =
            synthesize_tactical_plans(&compiler, &rr_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("rr synth");
        let rr = rr_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::RcInvisCharge)
            .expect("rc opener candidate");

        // R1: Core spells held past outer trash ring (group_inside("main") + >=9.5-14s / 28% dest)
        let main_ref = "main_lead_ice_golem";
        let tome = find_step(&rr.plan, "core_warden_tome").expect("core_warden_tome");
        assert!(trigger_has_key_str(tome.at("when"), "group_inside", "main"));
        assert!(trigger_has_destruction_at_least(tome.at("when"), 28.0));
        let mut tome_delays = Vec::new();
        collect_after_delays(tome.at("when"), main_ref, &mut tome_delays);
        assert!(
            tome_delays.iter().any(|&d| d >= 11.0) && tome_delays.iter().all(|&d| d >= 11.0),
            "core_warden_tome must wait >= 11s after main_ref, got {tome_delays:?}"
        );

        let rage = find_step(&rr.plan, "core_rage").expect("core_rage");
        assert!(trigger_has_key_str(rage.at("when"), "group_inside", "main"));
        let mut rage_delays = Vec::new();
        collect_after_delays(rage.at("when"), main_ref, &mut rage_delays);
        assert!(
            !rage_delays.is_empty() && rage_delays.iter().all(|&d| d >= 9.5),
            "core_rage must wait >= 9.5s after main_ref, got {rage_delays:?}"
        );

        let og = find_step(&rr.plan, "flank_overgrowth_0").expect("flank_overgrowth_0");
        assert!(trigger_has_key_str(og.at("when"), "group_inside", "main"));
        let mut og_delays = Vec::new();
        collect_after_delays(og.at("when"), main_ref, &mut og_delays);
        assert!(
            !og_delays.is_empty() && og_delays.iter().all(|&d| d >= 10.5),
            "flank_overgrowth_0 must wait >= 10.5s after main_ref, got {og_delays:?}"
        );

        // R4: Tight RC Invis cadence (3.9-4.0s) & no early 0.36 HP recall before 3 Invis casts
        let rc_invis = find_step(&rr.plan, "opener_rc_invis").expect("opener_rc_invis");
        let cadence = rc_invis.at("every").f64();
        assert!(
            (3.85..=4.05).contains(&cadence),
            "Spirit Fox RC Invis cadence should be 3.9-4.0s, got {cadence}"
        );
        let rc_recall = find_step(&rr.plan, "opener_rc_recall").expect("opener_rc_recall");
        let recall_parts = rc_recall.at("when").at("any").arr();
        for part in recall_parts {
            if part.get("hp_below").is_some() {
                let frac = part.at("frac").f64();
                assert!(
                    frac <= 0.25,
                    "unconditional early RC recall HP threshold must be <= 0.25, got {frac}"
                );
            }
        }
        let has_gated_28 = recall_parts.iter().any(|part| {
            part.get("all").is_some_and(|all| {
                let arr = all.arr();
                arr.iter().any(|p| p.get("spells_left").is_some())
                    && arr
                        .iter()
                        .any(|p| p.get("hp_below").is_some() && p.at("frac").f64() <= 0.28 + 1e-6)
            })
        });
        assert!(
            has_gated_28,
            "RC recall should gate 0.28 HP trigger behind >=3 Invis casts: {:?}",
            rc_recall.at("when")
        );

        // R1 (Totem), R5 (Cleanup >=70% / +52s on safe deploy_point flanks), R6 (2 Revives spaced >=8s)
        let thrower_build = meta_v2::by_id("thrower-smash-18-1")
            .expect("thrower build")
            .to_build_json();
        let thrower_cands = synthesize_tactical_plans(
            &compiler,
            &thrower_build,
            &map,
            TacticalSkillTier::WarPro,
            5,
        )
        .expect("thrower synth");
        let thw = &thrower_cands[0];

        // R1: core_totem & core_freeze wait >= 9.5s / >= 11.0s after main_ref + group_inside("main")
        let totem = find_step(&thw.plan, "core_totem").expect("core_totem");
        assert!(trigger_has_key_str(
            totem.at("when"),
            "group_inside",
            "main"
        ));
        let mut totem_delays = Vec::new();
        collect_after_delays(totem.at("when"), "main_lead_ice_golem", &mut totem_delays);
        assert!(
            !totem_delays.is_empty() && totem_delays.iter().all(|&d| d >= 9.5),
            "core_totem must wait >= 9.5s after main_ref, got {totem_delays:?}"
        );

        let freeze = find_step(&thw.plan, "core_freeze").expect("core_freeze");
        assert!(trigger_has_key_str(
            freeze.at("when"),
            "group_inside",
            "main"
        ));
        assert!(trigger_has_destruction_at_least(freeze.at("when"), 28.0));
        let mut freeze_delays = Vec::new();
        collect_after_delays(freeze.at("when"), "main_lead_ice_golem", &mut freeze_delays);
        assert!(
            !freeze_delays.is_empty() && freeze_delays.iter().all(|&d| d >= 11.0),
            "core_freeze must wait >= 11s after main_ref, got {freeze_delays:?}"
        );

        // R5: Cleanup held until destruction >= 70% || main_ref + 52s on safe deploy_point flanks
        assert!(thw.blueprint.cleanup.trigger_destruction_pct >= 70.0);
        assert!(thw.blueprint.cleanup.min_delay_after_main_s >= 52.0);
        let cu0 = find_step(&thw.plan, "cleanup_0").expect("cleanup_0");
        let cu1 = find_step(&thw.plan, "cleanup_1").expect("cleanup_1");
        assert!(
            cu0.at("at").str().starts_with("deploy_point:")
                && cu1.at("at").str().starts_with("deploy_point:"),
            "cleanup_0/1 must deploy on safe computed deploy_point flanks, got {} / {}",
            cu0.at("at").str(),
            cu1.at("at").str()
        );
        assert!(trigger_has_destruction_at_least(cu0.at("when"), 70.0));
        let mut cu_delays = Vec::new();
        collect_after_delays(cu0.at("when"), "main_lead_ice_golem", &mut cu_delays);
        assert!(
            cu_delays.iter().any(|&d| d >= 52.0),
            "cleanup must wait >= 52s after main_ref, got {cu_delays:?}"
        );

        // R6: 2 Revives emitted as separate reserved steps gated >=14s after main_ref & spaced >=8s
        let rev0 = find_step(&thw.plan, "core_revive").expect("core_revive");
        let rev1 = find_step(&thw.plan, "core_revive_1").expect("core_revive_1");
        assert_eq!(rev0.at("count").i64(), 1);
        assert_eq!(rev1.at("count").i64(), 1);
        let mut rev0_delays = Vec::new();
        collect_after_delays(rev0.at("when"), "main_lead_ice_golem", &mut rev0_delays);
        assert!(
            rev0_delays.iter().any(|&d| d >= 14.0),
            "core_revive must wait >= 14s after main_ref, got {rev0_delays:?}"
        );
        let mut rev1_spacing = Vec::new();
        collect_after_delays(rev1.at("when"), "core_revive", &mut rev1_spacing);
        assert!(
            rev1_spacing.iter().any(|&d| d >= 8.0),
            "core_revive_1 must space >= 8s after core_revive, got {rev1_spacing:?}"
        );
    });
}

#[test]
fn r2_fireball_value_gate_exact_eq_count_and_warden_recall() {
    let cat = catalog();
    let fb_build = meta_v2::by_id("fireball-warden-18-1")
        .expect("fb build")
        .to_build_json();

    with_compiler(|compiler| {
        // 1. Low-value outer Mortar layout (total_value < 7.5, 0 key defenses) must NOT emit FireballWarden.
        let mut low_val = object();
        put(&mut low_val, "town_hall", Json::Num(18.0));
        put(&mut low_val, "walls", Json::Arr(Vec::new()));
        put(
            &mut low_val,
            "buildings",
            Json::Arr(vec![
                b_entry("mortar", 12, 12, None),
                b_entry("cannon", 30, 12, None),
                b_entry("at", 12, 30, None),
                b_entry("camp", 30, 30, None),
                b_entry("gm", 20, 20, None),
            ]),
        );
        put(&mut low_val, "heroes", Json::Arr(Vec::new()));
        put(&mut low_val, "traps", Json::Arr(Vec::new()));
        put(&mut low_val, "cc_troops", Json::Arr(Vec::new()));
        let low_map = analyze_layout_json(&low_val, &cat).expect("low_val map");
        let low_cands =
            synthesize_tactical_plans(&compiler, &fb_build, &low_map, TacticalSkillTier::WarPro, 5)
                .expect("low_val synth");
        assert!(
            low_cands
                .iter()
                .all(|c| c.blueprint.opener_kind != OpenerKind::FireballWarden),
            "FireballWarden must reject low-value non-key Mortar targets"
        );

        // 2. High-value 0-EQ cluster (Fireball one-shots all clustered ADs/Spell Tower) must emit 0 EQ steps.
        let mut zero_eq = object();
        put(&mut zero_eq, "town_hall", Json::Num(18.0));
        put(&mut zero_eq, "walls", Json::Arr(Vec::new()));
        put(
            &mut zero_eq,
            "buildings",
            Json::Arr(vec![
                b_entry("st", 20, 20, Some("rage")),
                b_entry("ad", 17, 20, None),
                b_entry("ad", 23, 20, None),
                b_entry("ad", 20, 17, None),
                b_entry("ad", 20, 23, None),
                b_entry("th", 32, 32, None),
                b_entry("camp", 8, 20, None),
            ]),
        );
        put(&mut zero_eq, "heroes", Json::Arr(Vec::new()));
        put(&mut zero_eq, "traps", Json::Arr(Vec::new()));
        put(&mut zero_eq, "cc_troops", Json::Arr(Vec::new()));
        let zero_eq_map = analyze_layout_json(&zero_eq, &cat).expect("zero_eq map");
        let top_fb = zero_eq_map
            .fireball_candidates
            .iter()
            .find(|c| c.total_value >= super::opener::FIREBALL_MIN_VALUE)
            .expect("high-value 0-EQ candidate");
        assert_eq!(top_fb.eq_needed, 0, "expected 0 EQ needed on AD+ST cluster");
        let zero_eq_cands = synthesize_tactical_plans(
            &compiler,
            &fb_build,
            &zero_eq_map,
            TacticalSkillTier::WarPro,
            5,
        )
        .expect("zero_eq synth");
        let zero_eq_fb = zero_eq_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::FireballWarden)
            .expect("FireballWarden candidate on 0-EQ high-value cluster");
        let eq_steps: Vec<&Json> = list(&zero_eq_fb.plan, "steps")
            .iter()
            .filter(|s| {
                s.get("id")
                    .and_then(Json::opt_str)
                    .is_some_and(|id| id.starts_with("opener_fb_eq_"))
            })
            .collect();
        assert!(
            eq_steps.is_empty(),
            "FireballWarden must emit 0 EQ steps when eq_needed == 0, got {}",
            eq_steps.len()
        );

        // 3. FireballWarden with Recall Spell in stock emits `opener_fb_recall` + `main_fb_redeploy`.
        let mut base18 = asymmetric_th17_layout();
        put(&mut base18, "town_hall", Json::Num(18.0));
        let map = analyze_layout_json(&base18, &cat).expect("tactical map 18");
        let cands =
            synthesize_tactical_plans(&compiler, &fb_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("fb synth");
        let fb = cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::FireballWarden)
            .expect("fireball candidate");
        let recall = find_step(&fb.plan, "opener_fb_recall").expect("opener_fb_recall");
        assert_eq!(recall.at("action").str(), "recall");
        assert_eq!(recall.at("what").str(), "Grand Warden");
        assert_eq!(recall.at("at").str(), "unit:Grand Warden");
        let redep = find_step(&fb.plan, "main_fb_redeploy").expect("main_fb_redeploy");
        assert_eq!(redep.at("action").str(), "redeploy");
        assert_eq!(redep.at("what").str(), "Grand Warden");
        assert_eq!(redep.at("recall_from").str(), "opener_fb_recall");
        let redep_when = format!("{:?}", redep.at("when"));
        assert!(
            redep_when.contains("opener_fb_recall") && redep_when.contains("main_lead_"),
            "main_fb_redeploy must sync to opener_fb_recall and main_lead_*, got {redep_when}"
        );
    });
}

#[test]
fn r7_queen_charge_dps_penalty_and_lalo_sync() {
    let cat = catalog();
    let qc_build = meta_v2::by_id("queen-charge-lalo-18-1")
        .expect("qc lalo build")
        .to_build_json();

    with_compiler(|compiler| {
        // 1. High-DPS East suicide corner (>2000 DPS) vs calm West entry (<900 DPS).
        let mut asym_dps = object();
        put(&mut asym_dps, "town_hall", Json::Num(18.0));
        put(&mut asym_dps, "walls", Json::Arr(Vec::new()));
        put(
            &mut asym_dps,
            "buildings",
            Json::Arr(vec![
                b_entry("th", 20, 20, None),
                b_entry("cc", 20, 16, None),
                // Lethal East killbox (>2400 DPS within 12 tiles of East perimeter)
                b_entry("mono", 29, 20, None),
                b_entry("scatter", 29, 16, None),
                b_entry("scatter", 29, 24, None),
                b_entry("inferno", 33, 18, Some("single")),
                b_entry("inferno", 33, 22, Some("multi")),
                b_entry("ric", 33, 14, None),
                b_entry("ric", 33, 26, None),
                b_entry("mgt", 30, 28, Some("long")),
                b_entry("xbow", 28, 12, Some("both")),
                // Calm West perimeter
                b_entry("cannon", 13, 20, None),
                b_entry("at", 13, 24, None),
                b_entry("camp", 7, 18, None),
                b_entry("gm", 7, 24, None),
            ]),
        );
        put(&mut asym_dps, "heroes", Json::Arr(Vec::new()));
        put(&mut asym_dps, "traps", Json::Arr(Vec::new()));
        put(&mut asym_dps, "cc_troops", Json::Arr(Vec::new()));
        let dps_map = analyze_layout_json(&asym_dps, &cat).expect("asym_dps map");
        let dps_cands =
            synthesize_tactical_plans(&compiler, &qc_build, &dps_map, TacticalSkillTier::WarPro, 6)
                .expect("qc dps synth");
        let top_qc = dps_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::QueenCharge)
            .expect("top QueenCharge candidate");
        // Find matching sector flow for the chosen QueenCharge deploy_pos.
        let chosen_flow = dps_map
            .sector_flows
            .iter()
            .min_by(|a, b| {
                let da = (a.entry_pos.0 - top_qc.blueprint.opener.deploy_pos.0)
                    .hypot(a.entry_pos.1 - top_qc.blueprint.opener.deploy_pos.1);
                let db = (b.entry_pos.0 - top_qc.blueprint.opener.deploy_pos.0)
                    .hypot(b.entry_pos.1 - top_qc.blueprint.opener.deploy_pos.1);
                da.total_cmp(&db)
            })
            .expect("matching flow");
        assert!(
            chosen_flow.entry_dps_12 <= super::opener::QC_ENTRY_DPS_SOFT_CAP,
            "QueenCharge must avoid >1200 DPS suicide corners, picked {:.0} DPS at {:?}",
            chosen_flow.entry_dps_12,
            chosen_flow.entry_pos
        );

        // 2. QC main_delay >= 18s, Ice Golem before Lava Hound, GW immediately after 1st Loon wave.
        let mut base18 = asymmetric_th17_layout();
        put(&mut base18, "town_hall", Json::Num(18.0));
        let map = analyze_layout_json(&base18, &cat).expect("map 18");
        let cands =
            synthesize_tactical_plans(&compiler, &qc_build, &map, TacticalSkillTier::WarPro, 8)
                .expect("qc synth");
        let qc = cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::QueenCharge)
            .expect("QueenCharge candidate");
        let steps = list(&qc.plan, "steps");
        let pos_of = |id: &str| {
            steps
                .iter()
                .position(|s| s.get("id").and_then(Json::opt_str) == Some(id))
        };
        let ig_idx = pos_of("main_lead_ice_golem").expect("main_lead_ice_golem");
        let hound_idx = pos_of("main_lead_lava_hound").expect("main_lead_lava_hound");
        let loon0_idx = pos_of("main_wave_0").expect("main_wave_0");
        let gw_idx = pos_of("main_hero_warden").expect("main_hero_warden");
        let loon1_idx = pos_of("main_wave_1").expect("main_wave_1");

        assert!(
            ig_idx < hound_idx,
            "Ice Golem must deploy before Lava Hound"
        );
        let main_delay = steps[ig_idx].at("when").at("delay").f64();
        assert!(
            main_delay >= 18.0 - 1e-6,
            "QueenCharge main_delay must be >= 18.0s, got {main_delay}"
        );
        assert_eq!(steps[loon0_idx].at("what").str(), "Balloon");
        assert_eq!(steps[loon1_idx].at("what").str(), "Balloon");
        assert!(
            steps[loon0_idx].at("count").i64() <= 10,
            "first Loon wave should be <= 10 loons so GW isn't stuck behind 28-Loon tap pacing, got {}",
            steps[loon0_idx].at("count").i64()
        );
        assert!(
            loon0_idx < gw_idx && gw_idx < loon1_idx,
            "Grand Warden must launch immediately after 1st Loon wave and before 2nd Loon wave"
        );
    });
}

#[test]
fn r8_blimp_rejects_suicidal_paths_and_triggers_early_tome() {
    let cat = catalog();

    with_compiler(|compiler| {
        // 1. All-angle sweeper/firespitter killbox (every Blimp path safety_score <= 0.1) ->
        //    electro-dragon must NOT pick CloneBlimp opener.
        let mut hostile = object();
        put(&mut hostile, "town_hall", Json::Num(18.0));
        put(&mut hostile, "walls", Json::Arr(Vec::new()));
        put(
            &mut hostile,
            "buildings",
            Json::Arr(vec![
                b_entry("th", 20, 20, None),
                b_entry("sweeper", 19, 20, Some("W")),
                b_entry("sweeper", 23, 20, Some("E")),
                b_entry("firespitter", 20, 17, Some("N")),
                b_entry("firespitter", 20, 23, Some("S")),
                b_entry("ad", 15, 15, None),
                b_entry("ad", 26, 15, None),
                b_entry("ad", 15, 26, None),
                b_entry("ad", 26, 26, None),
                b_entry("camp", 6, 20, None),
                b_entry("camp", 35, 20, None),
            ]),
        );
        put(&mut hostile, "heroes", Json::Arr(Vec::new()));
        put(&mut hostile, "traps", Json::Arr(Vec::new()));
        put(&mut hostile, "cc_troops", Json::Arr(Vec::new()));
        let hostile_map = analyze_layout_json(&hostile, &cat).expect("hostile map");
        let max_safety = hostile_map
            .blimp_paths
            .iter()
            .map(|p| p.safety_score)
            .fold(0.0_f64, f64::max);
        assert!(
            max_safety <= super::opener::BLIMP_MIN_SAFETY,
            "test fixture should have all Blimp paths <= 0.1 safety, got {max_safety:.3}"
        );
        let edrag_build = meta_v2::by_id("electro-dragon-18-1")
            .expect("edrag build")
            .to_build_json();
        let edrag_cands = synthesize_tactical_plans(
            &compiler,
            &edrag_build,
            &hostile_map,
            TacticalSkillTier::WarPro,
            5,
        )
        .expect("edrag synth");
        assert!(
            edrag_cands
                .iter()
                .all(|c| c.blueprint.opener_kind != OpenerKind::CloneBlimp),
            "suicidal safety_score <= 0.1 Blimp paths must be rejected"
        );

        // 2. Safe Blimp lane triggers core_warden_tome early (blimp_id + ~2.5s) and deploys GW before Blimp.
        let mut base18 = asymmetric_th17_layout();
        put(&mut base18, "town_hall", Json::Num(18.0));
        let map = analyze_layout_json(&base18, &cat).expect("map 18");
        let hydra_build = meta_v2::by_id("clone-blimp-hydra-18-1")
            .expect("hydra build")
            .to_build_json();
        let hydra_cands =
            synthesize_tactical_plans(&compiler, &hydra_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("hydra synth");
        let hydra = hydra_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::CloneBlimp)
            .expect("CloneBlimp candidate");
        let tome = find_step(&hydra.plan, "core_warden_tome").expect("core_warden_tome");
        let mut blimp_delays = Vec::new();
        collect_after_delays(tome.at("when"), "main_siege", &mut blimp_delays);
        assert!(
            blimp_delays.iter().any(|&d| (2.4..=3.0).contains(&d)),
            "Blimp core_warden_tome must trigger around blimp_id + 2.5s, got {blimp_delays:?}"
        );
        let steps = list(&hydra.plan, "steps");
        let gw_idx = steps
            .iter()
            .position(|s| s.get("id").and_then(Json::opt_str) == Some("main_hero_warden"))
            .expect("main_hero_warden");
        let blimp_idx = steps
            .iter()
            .position(|s| s.get("id").and_then(Json::opt_str) == Some("main_siege"))
            .expect("main_siege");
        assert!(
            gw_idx < blimp_idx,
            "Grand Warden must deploy before Battle Blimp so Tome aura covers Blimp"
        );
    });
}

#[test]
fn late_2026_cwl_tactical_planner_fixes_and_war_mode_selection() {
    let cat = catalog();
    let mut base18 = asymmetric_th17_layout();
    put(&mut base18, "town_hall", Json::Num(18.0));
    let map = analyze_layout_json(&base18, &cat).expect("tactical map 18");

    with_compiler(|compiler| {
        // 1. Ice Block Spell wired in Phase 4 on Thrower Ruin-Witch Smash (never pre-Fireball).
        let trw_build = meta_v2::by_id("thrower-ruin-smash-18-1")
            .expect("thrower-ruin-smash-18-1")
            .to_build_json();
        let trw_cands =
            synthesize_tactical_plans(&compiler, &trw_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("trw synth");
        assert!(find_step(&trw_cands[0].plan, "core_ice_block_0").is_some());
        assert!(find_step(&trw_cands[0].plan, "core_ice_block_1").is_some());
        assert!(find_step(&trw_cands[0].plan, "core_bk_ability").is_some());
        // SWB uses exact breach deploy_point anchor facing `decision.breach.tile`.
        let swb = find_step(&trw_cands[0].plan, "breach_swb").expect("breach_swb");
        assert!(
            swb.at("at").str().starts_with("deploy_point:"),
            "breach_swb must use exact breach deploy_point:, got {}",
            swb.at("at").str()
        );

        // 2. GiantArrowQueen deploys AQ at exact ray-cast `deploy_point:`.
        let drag_build = meta_v2::by_id("totem-sky-wagon-dragons-18-1")
            .expect("totem-sky-wagon-dragons-18-1")
            .to_build_json();
        let drag_cands =
            synthesize_tactical_plans(&compiler, &drag_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("drag synth");
        let ga = drag_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::GiantArrowQueen)
            .expect("GiantArrowQueen candidate");
        let open_q = find_step(&ga.plan, "opener_queen").expect("opener_queen");
        assert!(
            open_q.at("at").str().starts_with("deploy_point:"),
            "GiantArrowQueen must deploy AQ at exact ray deploy_point:, got {}",
            open_q.at("at").str()
        );
        assert!(find_step(&ga.plan, "core_mp_dark_orb").is_some());

        // 3. Blimp Clone Spell targets actual Super Yeti payload (`unit:Super Yeti`), not `"th"`.
        let hydra_build = meta_v2::by_id("clone-blimp-hydra-18-1")
            .expect("hydra build")
            .to_build_json();
        let hydra_cands =
            synthesize_tactical_plans(&compiler, &hydra_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("hydra synth");
        let blimp = hydra_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::CloneBlimp)
            .expect("CloneBlimp candidate");
        let cl0 = find_step(&blimp.plan, "core_clone_0").expect("core_clone_0");
        assert_eq!(cl0.at("at").str(), "unit:Super Yeti");

        // 4. Super Bowler Torch pairs Heroic Torch with Eternal Tome.
        let sbow_build = meta_v2::by_id("super-bowler-torch-18-1")
            .expect("super-bowler-torch-18-1")
            .to_build_json();
        let sbow_cands =
            synthesize_tactical_plans(&compiler, &sbow_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("sbow synth");
        let tome = find_step(&sbow_cands[0].plan, "core_warden_tome").expect("core_warden_tome");
        let equip_str = format!("{:?}", tome.at("equipment"));
        assert!(
            equip_str.contains("Eternal Tome") && equip_str.contains("Heroic Torch"),
            "Super Bowler Torch must activate Eternal Tome + Heroic Torch, got {equip_str}"
        );

        // 5. RC-Charge Dragons leads with RcInvisCharge and activates Rocket Spear.
        let rcd_build = meta_v2::by_id("rc-charge-dragons-18-1")
            .expect("rc-charge-dragons-18-1")
            .to_build_json();
        let rcd_cands =
            synthesize_tactical_plans(&compiler, &rcd_build, &map, TacticalSkillTier::WarPro, 5)
                .expect("rcd synth");
        assert!(
            rcd_cands
                .iter()
                .any(|c| c.blueprint.opener_kind == OpenerKind::RcInvisCharge),
            "rc-charge-dragons must generate RcInvisCharge opener"
        );
        assert!(find_step(&rcd_cands[0].plan, "core_rc_spear").is_some());

        // 6. Split-Zap on 6-Lightning TH16 Zap Dragons emits >= 2 distinct point: zap steps.
        let zap_build = meta_v2::by_id("zap-totem-dragons-16-1")
            .expect("zap-totem-dragons-16-1")
            .to_build_json();
        let zap_cands =
            synthesize_tactical_plans(&compiler, &zap_build, &map, TacticalSkillTier::WarPro, 8)
                .expect("zap synth");
        if let Some(zap_cand) = zap_cands
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::ZapOpen)
        {
            let z0 = find_step(&zap_cand.plan, "opener_zap_0").expect("opener_zap_0");
            let z1 = find_step(&zap_cand.plan, "opener_zap_1").expect("opener_zap_1");
            assert!(z0.at("at").str().starts_with("point:"));
            assert!(z1.at("at").str().starts_with("point:"));
            assert_ne!(z0.at("at").str(), z1.at("at").str());
        }

        // 7. War/CWL mode visible plan selection runs cleanly with zero oracle leakage.
        let sel = select_best_visible_plan_with_mode(
            cat.clone(),
            &base18,
            &trw_cands[..2],
            TacticalSkillTier::Casual,
            42,
            1,
            None,
            true,
            strip_hidden_visible_only,
        )
        .expect("war mode visible selection");
        assert!(sel.winner_index < 2);
        assert_eq!(sel.per_candidate_scores.len(), 2);
    });
}

#[test]
fn long_rc_charge_without_recall_waits_for_release() {
    let cat = catalog();
    let map = analyze_layout_json(&asymmetric_th17_layout(), &cat).unwrap();
    with_compiler(|compiler| {
        let mut build = meta_v2::by_id("rc-charge-dragons-17-1")
            .unwrap()
            .to_build_json();
        let mut spells = object();
        put(&mut spells, "Invisibility Spell", Json::Num(11.0));
        put(&mut build, "spells", spells);
        let candidates =
            synthesize_tactical_plans(&compiler, &build, &map, TacticalSkillTier::WarPro, 6)
                .unwrap();
        let p = &candidates
            .iter()
            .find(|c| c.blueprint.opener_kind == OpenerKind::RcInvisCharge)
            .unwrap()
            .plan;
        assert!(find_step(p, "opener_rc_recall").is_none());
        let lead = list(p, "steps")
            .iter()
            .find(|s| s.get("what").and_then(Json::opt_str) == Some("Dragon"))
            .unwrap();
        let release = lead.at("when").at("all").arr()[1].at("any").arr();
        assert!(release
            .iter()
            .any(|s| s.get("spells_left").and_then(Json::opt_str) == Some("Invisibility Spell")));
        assert!(release
            .iter()
            .any(|s| s.get("dead").and_then(Json::opt_str) == Some("Royal Champion")));
        assert!(release.iter().any(|s| s
            .get("delay")
            .and_then(Json::opt_f64)
            .is_some_and(|t| t > 44.0)));
    });
}

#[test]
fn paired_funnel_uses_two_explicit_deployments_and_respects_the_kit() {
    let cat = catalog();
    let map = analyze_layout_json(&asymmetric_th17_layout(), &cat).unwrap();
    with_compiler(|compiler| {
        let build = meta_v2::by_id("totem-sky-wagon-dragons-18-1")
            .unwrap()
            .to_build_json();
        let candidate = paired_funnel_plan(&compiler, &build, &map, TacticalSkillTier::WarPro)
            .unwrap()
            .unwrap();
        let get_point = |id: &str, hero: &str| {
            let step = find_step(&candidate.plan, id).expect("hero step");
            assert_eq!(step.at("what").str(), hero);
            let anchor = step.at("at").str();
            let (x, y) = anchor
                .strip_prefix("deploy_point:")
                .unwrap()
                .split_once(',')
                .unwrap();
            let p = (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap());
            assert!(map
                .topology
                .is_exterior_deployable(p.0.floor() as i32, p.1.floor() as i32));
            p
        };
        let queen = get_point("opener_queen", "Archer Queen");
        let duke = get_point("funnel_hero", "Dragon Duke");
        let when = |id| find_step(&candidate.plan, id).unwrap().at("when");
        assert_eq!(when("funnel_hero").at("t").f64(), 0.);
        assert_eq!(when("opener_queen").at("after").str(), "funnel_hero");
        assert!(
            when("opener_queen").at("delay").f64()
                >= when("funnel_duke_backpack").at("delay").f64()
        );
        let entry = candidate.blueprint.entry_angle_rad;
        let side = |point| (angle_from_center(point) - entry).sin();
        assert!(side(queen) * side(duke) < 0.);
        assert!(find_step(&candidate.plan, "funnel_duke_backpack").is_some());
        assert!(find_step(&candidate.plan, "core_duke_backpack").is_none());
        let no_duke = meta_v2::by_id("clone-blimp-hydra-17-1")
            .unwrap()
            .to_build_json();
        assert!(
            paired_funnel_plan(&compiler, &no_duke, &map, TacticalSkillTier::WarPro)
                .unwrap()
                .is_none()
        );
    });
}
