//! Tier-1 physics, architecture, and ReplayTrace v1 invariant tests for Clash Lab v2.

use std::sync::{Arc, OnceLock};

use clash_engine::battle::SpawnOptions;
use clash_engine::catalog::Catalog;
use clash_engine::json::{self, Json};
use clash_engine::labels::Tag;
use clash_engine::params::{ExecutionProfile, ModelParams, Params};
use clash_engine::setup;
use clash_engine::state::{Battle, BuildingId, EntityRef, Field, Plan, Team, TrapId};
use clash_engine::stats::Level;
use clash_engine::{defense, heroes, plans, playbook, replay, spells, traps, units};

fn catalog() -> Arc<Catalog> {
    static CATALOG: OnceLock<Arc<Catalog>> = OnceLock::new();
    Arc::clone(CATALOG.get_or_init(|| {
        let path = clash_data::catalog::path(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        );
        Arc::new(Catalog::load(&path).expect("v2 invariants catalog"))
    }))
}

fn empty_stage(th: i64) -> Json {
    json::parse(&format!(
        r#"{{"$type":"Stage","drops":[],"ticks":[],"town_hall":{th},"strength":1,"loadouts":{{}},"revives_left":0}}"#
    ))
    .unwrap()
}

fn build_battle(layout_json: &str, th: i64, extra_options: &str) -> Battle {
    let layout = json::parse(layout_json).unwrap();
    let plan = empty_stage(th);
    let options = if extra_options.is_empty() {
        json::parse(&format!(r#"{{"seed":7,"town_hall":{th}}}"#)).unwrap()
    } else {
        json::parse(&format!(r#"{{"seed":7,"town_hall":{th},{extra_options}}}"#)).unwrap()
    };
    setup::build(&layout, &plan, &options, catalog()).unwrap()
}

#[test]
fn realism_defaults_on_and_legacy_v29_preset() {
    let params = ModelParams::default();
    assert!(params.target_list);
    assert!(params.hidden_information);
    assert!(params.warden_spatial);
    assert!(params.defender_separation);

    let legacy = Params::legacy_v29();
    assert!(!legacy.target_list);
    assert!(!legacy.hidden_information);
    assert!(!legacy.warden_spatial);
    assert!(!legacy.defender_separation);
}

#[test]
fn diagonal_wall_seam_matches_coc_and_closed_staircase_blocks() {
    // In Clash of Clans, walls only connect orthogonally: a corner-only diagonal
    // (k, k) leaves passable seams, whereas a 4-connected 45-degree staircase
    // (k, k) + (k+1, k) seals the barrier.
    let mut open_diag = clash_engine::grid::Grid::new(30);
    for k in 8..=14 {
        open_diag.set_wall(k, k, true);
    }
    let wall_extra = 5.0; // 10 tiles per 1x1 wall (2 half-tile cells)
    let cost_open =
        open_diag.exact_building_costs(9.25, 12.25, wall_extra, &[(12.25, 9.25, 0.5)], 0.5)[0];
    assert!(
        cost_open < 6.0,
        "corner-only diagonal walls are passable in CoC (got {cost_open})"
    );

    let mut sealed_staircase = clash_engine::grid::Grid::new(30);
    for k in 8..=14 {
        sealed_staircase.set_wall(k, k, true);
        sealed_staircase.set_wall(k + 1, k, true);
    }
    let cost_sealed =
        sealed_staircase.exact_building_costs(9.25, 12.25, wall_extra, &[(12.25, 9.25, 0.5)], 0.5)
            [0];
    assert!(
        cost_sealed >= 8.0,
        "4-connected 45-degree staircase wall must seal the barrier (got {cost_sealed})"
    );

    // Full closed 1-tile-thick wall line: crossing diagonally must NOT be cheaper
    // in wall penalty than crossing perpendicularly (~2*wall_extra = 10.0).
    let mut wall_line = clash_engine::grid::Grid::new(30);
    for y in 0..30 {
        wall_line.set_wall(15, y, true);
    }
    let perp =
        wall_line.exact_building_costs(14.25, 15.25, wall_extra, &[(16.75, 15.25, 0.5)], 0.5)[0];
    let diag =
        wall_line.exact_building_costs(14.25, 14.25, wall_extra, &[(16.75, 16.75, 0.5)], 0.5)[0];
    assert!(
        diag >= perp - 0.1,
        "diagonal crossing ({diag}) must not undercut perpendicular wall crossing ({perp})"
    );
}

#[test]
fn localized_tesla_reveal_preserves_distant_attacker_target() {
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"gs","x":5,"y":20},
            {"key":"gs","x":30,"y":20},
            {"key":"tesla","x":35,"y":20}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"gs":1,"tesla":14}}"#,
        16,
        "",
    );
    let far = battle.spawn("Barbarian", Team::Atk, 7.0, 23.0, SpawnOptions::default());
    let near = battle.spawn("Barbarian", Team::Atk, 34.0, 23.0, SpawnOptions::default());
    battle.unit_mut(far).target = Some(EntityRef::Building(BuildingId(0)));
    battle.unit_mut(near).target = Some(EntityRef::Building(BuildingId(1)));
    battle.rebuild_buckets();

    defense::reveal_tesla(&mut battle, BuildingId(2));
    assert_eq!(
        battle.unit(far).target,
        Some(EntityRef::Building(BuildingId(0))),
        "distant attacker must keep its target when a far-side Tesla pops"
    );
    assert_eq!(
        battle.unit(near).target,
        None,
        "nearby attacker must retarget when an adjacent Tesla pops"
    );
}

#[test]
fn inferno_artillery_arming_delay_and_projectile_flight_before_lava() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        17,
        "",
    );
    let th = BuildingId(0);
    let dragon = battle.spawn("Dragon", Team::Atk, 28.0, 22.0, SpawnOptions::default());
    battle.rebuild_buckets();

    // During arming window (t < 2.0s), Inferno Artillery does not fire or count as active defense.
    assert!(!battle.th_active());
    assert!(!battle.building(th).defense_target(battle.th_active()));
    let hp0 = battle.unit(dragon).hp;
    defense::act(&mut battle, th);
    assert_eq!(battle.unit(dragon).hp, hp0);
    assert!(battle.pending.is_empty());

    // After arming (t = 2.1s), firing launches 4 homing projectiles in flight (not instant hitscan!).
    battle.t = 2.1;
    assert!(battle.th_active());
    defense::act(&mut battle, th);
    assert_eq!(
        battle.pending.len(),
        4,
        "must launch 4 Inferno Artillery shells"
    );
    assert_eq!(
        battle.unit(dragon).hp,
        hp0,
        "damage must wait for projectile flight, not instant hitscan"
    );
    assert!(
        battle.fields.is_empty(),
        "lava pools must spawn on impact, not on launch tick"
    );

    // Advance past projectile impact: damage dealt and 4 lava pools spawned.
    battle.t = 4.0;
    battle.resolve_pending();
    assert!(battle.unit(dragon).hp < hp0);
    assert_eq!(
        battle
            .fields
            .iter()
            .filter(|f| f.kind == Tag::DefBurn)
            .count(),
        4
    );
}

#[test]
fn monolith_ricochet_and_super_wizard_use_projectile_flight() {
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"mono","x":10,"y":10},
            {"key":"ric","x":20,"y":10},
            {"key":"swt","x":30,"y":10}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"ric":4,"swt":2}}"#,
        18,
        "",
    );
    let t_mono = battle.spawn("Golem", Team::Atk, 17.0, 14.0, SpawnOptions::default());
    let t_ric1 = battle.spawn("Golem", Team::Atk, 27.0, 14.0, SpawnOptions::default());
    let t_ric2 = battle.spawn("Golem", Team::Atk, 29.0, 14.0, SpawnOptions::default());
    let t_swt1 = battle.spawn("Golem", Team::Atk, 37.0, 14.0, SpawnOptions::default());
    let t_swt2 = battle.spawn("Golem", Team::Atk, 39.0, 14.0, SpawnOptions::default());
    battle.rebuild_buckets();

    let (hm, hr1, hr2, hs1, hs2) = (
        battle.unit(t_mono).hp,
        battle.unit(t_ric1).hp,
        battle.unit(t_ric2).hp,
        battle.unit(t_swt1).hp,
        battle.unit(t_swt2).hp,
    );
    defense::act(&mut battle, BuildingId(0));
    defense::act(&mut battle, BuildingId(1));
    defense::act(&mut battle, BuildingId(2));

    // Zero instant hitscan damage on launch tick
    assert_eq!(battle.unit(t_mono).hp, hm);
    assert_eq!(battle.unit(t_ric1).hp, hr1);
    assert_eq!(battle.unit(t_swt1).hp, hs1);
    assert_eq!(battle.pending.len(), 3);

    // Advance past primary + Ricochet bounce flight
    battle.t = 2.0;
    battle.resolve_pending();
    battle.t = 3.0;
    battle.resolve_pending();
    assert!(battle.unit(t_mono).hp < hm, "Monolith projectile must land");
    assert!(battle.unit(t_ric1).hp < hr1, "Ricochet primary must land");
    assert!(battle.unit(t_ric2).hp < hr2, "Ricochet bounce must land");
    assert!(
        battle.unit(t_swt1).hp < hs1,
        "Super Wizard primary must land"
    );
    assert!(battle.unit(t_swt2).hp < hs2, "Super Wizard chain must land");
}

#[test]
fn firespitter_non_tracking_ray_misses_dodging_target() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"firespitter","x":20,"y":20,"facing":0}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"firespitter":3}}"#,
        18,
        "",
    );
    let fsp = BuildingId(0);
    let (bx, by) = (battle.building(fsp).x, battle.building(fsp).y);
    let dragon = battle.spawn("Dragon", Team::Atk, bx + 8.0, by, SpawnOptions::default());
    battle.rebuild_buckets();

    let hp0 = battle.unit(dragon).hp;
    defense::act(&mut battle, fsp);
    assert!(
        !battle.pending.is_empty(),
        "Firespitter must emit non-tracking shots"
    );
    // Dodge 2 tiles sideways before the non-tracking bullet arrives
    battle.unit_mut(dragon).y += 2.0;
    battle.buckets_dirty = true;
    battle.refresh_buckets();
    battle.t = 1.0;
    battle.resolve_pending();
    assert_eq!(
        battle.unit(dragon).hp,
        hp0,
        "non-tracking Firespitter bullet must miss a target that sidestepped out of the ray"
    );
}

#[test]
fn homing_airbomb_chases_fast_moving_air_troop() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"gs","x":35,"y":35}],"walls":[],"traps":[{"key":"airbomb","x":15,"y":15}],"heroes":[],"cc_troops":[],"levels":{"gs":1,"airbomb":12}}"#,
        17,
        "",
    );
    let loon = battle.spawn("Balloon", Team::Atk, 18.0, 18.0, SpawnOptions::default());
    battle.rebuild_buckets();
    let hp0 = battle.unit(loon).hp;

    traps::fire(&mut battle, TrapId(0));
    assert_eq!(battle.pending.len(), 1);
    // Move Balloon 5 tiles away (far outside Air Bomb splash radius 3.0 from original spot)
    battle.unit_mut(loon).x += 5.0;
    battle.buckets_dirty = true;
    battle.refresh_buckets();

    for _ in 0..40 {
        battle.t += 0.1;
        battle.resolve_pending();
        if battle.unit(loon).hp < hp0 {
            break;
        }
    }
    assert!(
        battle.unit(loon).hp < hp0,
        "homing Air Bomb must chase and hit moving air target"
    );
}

#[test]
fn airbomb_does_not_lock_onto_ground_totem() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"gs","x":35,"y":35}],"walls":[],"traps":[{"key":"airbomb","x":15,"y":15}],"heroes":[],"cc_troops":[],"levels":{"gs":1,"airbomb":12}}"#,
        17,
        "",
    );
    let (tx, ty) = (battle.traps[0].x, battle.traps[0].y);
    // Drop a Totem right on top of the Air Bomb (distance ~0) and a Dragon 2.5 tiles away.
    let mut totem_field = clash_engine::state::Field::new("totem", tx, ty, 5.0, battle.t + 0.1);
    totem_field.value = 12_000.0;
    totem_field.started = battle.t;
    clash_engine::spells::apply(&mut battle, &mut totem_field);
    let dragon = battle.spawn("Dragon", Team::Atk, tx + 2.5, ty, SpawnOptions::default());
    battle.rebuild_buckets();

    battle.traps[0].extra.trigger_unit = Some(dragon);
    traps::fire(&mut battle, TrapId(0));
    assert_eq!(battle.pending.len(), 1);
    assert_eq!(
        battle.pending[0].target,
        Some(EntityRef::Unit(dragon)),
        "Air Bomb must lock onto the flying Dragon, never onto a closer ground Totem"
    );
}

#[test]
fn meteor_staff_uses_csv_two_second_fixed_travel_time() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"ad","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"ad":15}}"#,
        17,
        "",
    );
    let mp = battle.spawn(
        "Minion Prince",
        Team::Atk,
        10.0,
        20.0,
        SpawnOptions {
            level: Some(Level::Int(90)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    heroes::equip(&mut battle, mp);
    assert!(battle
        .unit(mp)
        .kit
        .as_ref()
        .is_some_and(|k| k.has("Meteor Staff")));
    battle.t = battle.unit(mp).kit.as_ref().unwrap().next_meteor;
    heroes::tick(&mut battle, mp);
    assert_eq!(
        battle.pending.len(),
        1,
        "Meteor Staff should launch one meteor"
    );
    let flight = battle.pending[0].at - battle.t;
    assert!(
        (flight - 2.0).abs() < 1e-6,
        "Meteor Staff FixedTravelTime must match projectiles.csv (2.0s), got {flight}"
    );
}

#[test]
fn hook_tower_pulls_heroes_stuns_siege_and_all_crafting_modes_work() {
    // Verify Hero Bell builds cleanly without crafting_phase == 4 assert!
    let bell_battle = build_battle(
        r#"{"buildings":[{"key":"crafting","x":20,"y":20,"mode":"bell"},{"key":"banner","x":15,"y":15}],"walls":[],"traps":[],"heroes":["Archer Queen"],"cc_troops":[]}"#,
        17,
        r#""crafting_phase":1"#,
    );
    assert!(bell_battle.buildings.iter().any(|b| b.name == "Hero Bell"));

    // Hook Tower pulls Archer Queen into blind spot, but only stuns Battle Blimp (no pull).
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"crafting","x":20,"y":20,"mode":"hook"}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        17,
        r#""crafting_phase":1"#,
    );
    let hook = BuildingId(0);
    let (bx, by) = (battle.building(hook).x, battle.building(hook).y);
    let queen = battle.spawn(
        "Archer Queen",
        Team::Atk,
        bx + 12.0,
        by,
        SpawnOptions {
            level: Some(Level::Int(95)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    battle.rebuild_buckets();

    defense::act(&mut battle, hook);
    assert_eq!(
        battle.pending.len(),
        1,
        "Hook Tower must fire anchor projectile"
    );
    assert!(
        (battle.unit(queen).x - (bx + 12.0)).abs() < 1e-6,
        "Queen must not teleport before anchor lands"
    );
    battle.t = 3.0;
    battle.resolve_pending();
    let pulled_dist = battle.unit(queen).dist(bx, by);
    assert!(
        pulled_dist <= 4.2,
        "Hook Tower must pull Queen into blind spot (got distance {pulled_dist})"
    );
    assert!(battle.unit(queen).stun_until > battle.t);

    // Siege Machines cannot be pulled, only stunned.
    battle.kill(queen);
    let blimp = battle.spawn(
        "Battle Blimp",
        Team::Atk,
        bx + 10.0,
        by,
        SpawnOptions {
            level: Some(Level::Int(4)),
            kind: Tag::Siege,
            ..Default::default()
        },
    );
    battle.rebuild_buckets();
    battle.building_mut(hook).weapon.as_mut().unwrap().cooldown = 0.0;
    defense::act(&mut battle, hook);
    battle.t = 6.0;
    battle.resolve_pending();
    assert!(
        (battle.unit(blimp).x - (bx + 10.0)).abs() < 1e-6,
        "Siege Machine must NOT be pulled by Hook Tower"
    );
    assert!(battle.unit(blimp).stun_until > battle.t);
}

#[test]
fn tornado_trap_slides_along_wall_without_permanent_freeze() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"gs","x":35,"y":35}],"walls":[[20,19],[20,20],[20,21]],"traps":[],"heroes":[],"cc_troops":[],"levels":{"gs":1}}"#,
        17,
        "",
    );
    // Place unit right beside the wall on the right side, vortex on the left side.
    let unit = battle.spawn("Barbarian", Team::Atk, 24.1, 23.5, SpawnOptions::default());
    battle.rebuild_buckets();
    let mut field = clash_engine::state::Field::new("tornado", 22.0, 23.5, 4.0, 7.0);
    field.started = 0.0;
    field.extra.pulses = 54;
    let start_pos = (battle.unit(unit).x, battle.unit(unit).y);
    for step in 1..=10 {
        battle.t = step as f64 * 0.1;
        traps::tornado_tick(&mut battle, &mut field);
    }
    assert_eq!(
        battle.unit(unit).extra.tornado_wall_until,
        0.0,
        "Tornado Trap must never permanently lock tornado_wall_until"
    );
    let end_pos = (battle.unit(unit).x, battle.unit(unit).y);
    assert!(
        (end_pos.0 - start_pos.0).abs() + (end_pos.1 - start_pos.1).abs() > 0.05,
        "ground unit must slide smoothly along wall instead of freezing"
    );
}

#[test]
fn battle_blimp_cc_cargo_emerges_after_death_blast() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        17,
        "",
    );
    battle.onboard_cargo.push(clash_engine::state::CargoEntry {
        name: "Yeti".to_owned(),
        level: Level::Int(6),
        source: "cc".to_owned(),
        unknown: Vec::new(),
    });
    let blimp = battle.spawn(
        "Battle Blimp",
        Team::Atk,
        20.0,
        20.0,
        SpawnOptions {
            level: Some(Level::Int(4)),
            kind: Tag::Siege,
            ..Default::default()
        },
    );
    battle.rebuild_buckets();
    battle.kill(blimp);

    // Immediately after destruction: cargo NOT yet spawned, offense NOT prematurely finished!
    assert!(
        !battle.attackers.iter().any(|u| u.name == "Yeti"),
        "Blimp CC cargo must not spawn before death blast"
    );
    assert!(
        !battle.offense_finished(),
        "Battle must not end while Blimp CC cargo is pending emergence"
    );
    // At death blast (t = 0.7s): still waiting ~1.15s post-blast.
    battle.t = 0.8;
    battle.resolve_pending();
    assert!(
        !battle.attackers.iter().any(|u| u.name == "Yeti"),
        "Blimp CC cargo must wait ~1.15s after the 0.7s death blast"
    );
    // At t = 2.0s (> 0.7 + 1.15 = 1.85s): cargo emerges cleanly!
    battle.t = 2.0;
    battle.resolve_pending();
    assert!(
        battle.attackers.iter().any(|u| u.name == "Yeti" && u.alive),
        "Blimp CC cargo must emerge after death blast + 1.15s delay"
    );
}

#[test]
fn freeze_spell_and_ice_golem_outer_ring_0_9x_duration() {
    // 1. Freeze Spell: inner defense vs outer-ring defense
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"cannon","x":18,"y":18},
            {"key":"cannon","x":24,"y":18}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
        16,
        "",
    );
    let inner_b = BuildingId(0);
    let outer_b = BuildingId(1);
    let cx = battle.building(inner_b).x;
    let cy = battle.building(inner_b).y;
    // Radius = 5.0 -> inner core <= 3.75, outer building edge at ~4.5 tiles -> outer ring 0.9x!
    let mut f = clash_engine::state::Field::new("freeze", cx, cy, 5.0, 0.0);
    f.value = 5.0;
    f.started = 0.0;
    battle.fields.push(f);
    spells::tick(&mut battle);
    assert!((battle.building(inner_b).frozen_until - 5.0).abs() < 1e-6);
    assert!(
        (battle.building(outer_b).frozen_until - 4.5).abs() < 1e-6,
        "outer ring must freeze for 0.9x (4.5s), got {}",
        battle.building(outer_b).frozen_until
    );

    // 2. Ice Golem death freeze: inner vs outer ring
    let mut ig_battle = build_battle(
        r#"{"buildings":[
            {"key":"cannon","x":18,"y":18},
            {"key":"cannon","x":26,"y":18}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
        16,
        "",
    );
    let cx = ig_battle.building(BuildingId(0)).x;
    let cy = ig_battle.building(BuildingId(0)).y;
    // Keep one live ally so offense_finished() stays false during Ice Golem death freeze.
    let _ally = ig_battle.spawn("Barbarian", Team::Atk, 5.0, 5.0, SpawnOptions::default());
    let ig = ig_battle.spawn(
        "Ice Golem",
        Team::Atk,
        cx,
        cy,
        SpawnOptions {
            level: Some(Level::Int(8)),
            ..Default::default()
        },
    );
    ig_battle.rebuild_buckets();
    ig_battle.kill(ig);
    let inner_dur = ig_battle.building(BuildingId(0)).frozen_until;
    let outer_dur = ig_battle.building(BuildingId(1)).frozen_until;
    assert!(inner_dur > 0.0);
    assert!(
        (outer_dur / inner_dur - 0.9).abs() < 1e-6,
        "Ice Golem outer ring must be 0.9x inner duration (inner={inner_dur}, outer={outer_dur})"
    );
}

#[test]
fn revenge_tower_4_5_tile_bounce_and_eagle_580ms_delay() {
    // Revenge Tower stage 2 bounces up to 4.5 tiles (previously clamped to 2.0 tiles)
    let mut rev = build_battle(
        r#"{"buildings":[{"key":"revenge","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"revenge":2}}"#,
        18,
        "",
    );
    rev.destroyed_counted = 50;
    rev.total_counted = 100; // 50 buildings destroyed -> stage 3 (up to 3 targets)
    let (bx, by) = (rev.building(BuildingId(0)).x, rev.building(BuildingId(0)).y);
    let g1 = rev.spawn("Golem", Team::Atk, bx + 4.0, by, SpawnOptions::default());
    let g2 = rev.spawn("Golem", Team::Atk, bx + 8.0, by, SpawnOptions::default()); // 4.0 tiles from g1!
    rev.rebuild_buckets();
    let hp2 = rev.unit(g2).hp;
    defense::act(&mut rev, BuildingId(0));
    for _ in 0..30 {
        rev.t += 0.1;
        rev.resolve_pending();
    }
    assert!(
        rev.unit(g2).hp < hp2,
        "Revenge Tower must bounce across 4.0 tiles (MaxBounceDistance=4.5)"
    );
    let _ = g1;

    // Eagle Artillery: 5.0s flight + 0.58s DamageDelay = impact at ~5.58s
    let mut eagle = build_battle(
        r#"{"buildings":[{"key":"eagle","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"eagle":7}}"#,
        16,
        "",
    );
    eagle.deployed_housing = 250; // activate Eagle
    let g = eagle.spawn("Golem", Team::Atk, 32.0, 20.0, SpawnOptions::default());
    eagle.rebuild_buckets();
    let hp0 = eagle.unit(g).hp;
    defense::act(&mut eagle, BuildingId(0)); // starts 1.125s wake-up
    eagle.t = 1.2;
    defense::act(&mut eagle, BuildingId(0)); // launches shell (5.0s flight -> lands at 6.2s)
    eagle.t = 6.3;
    eagle.resolve_pending();
    assert_eq!(
        eagle.unit(g).hp,
        hp0,
        "Eagle shell must wait 580ms DamageDelay after landing at t=6.2s"
    );
    eagle.t = 6.9;
    eagle.resolve_pending();
    assert!(
        eagle.unit(g).hp < hp0,
        "Eagle shell must deal damage after 580ms DamageDelay (t=6.78s)"
    );
}

#[test]
fn defending_hero_patrols_around_banner() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"banner","x":20,"y":20}],"walls":[],"traps":[],"heroes":["Barbarian King"],"cc_troops":[]}"#,
        16,
        "",
    );
    let king = battle.defenders[0].reference();
    let home = battle.unit(king).home.expect("King home");
    assert!(battle.unit(king).extra.patrol_radius >= 2.5);
    assert!(battle.unit(king).leash >= 9.0);
    for _ in 0..20 {
        battle.t += battle.dt;
        battle.act_defender(king);
    }
    let pos = (battle.unit(king).x, battle.unit(king).y);
    let moved = clash_engine::geom::dist(pos.0, pos.1, home.0, home.1);
    assert!(
        moved > 0.5 && moved <= battle.unit(king).extra.patrol_radius + 0.5,
        "defending hero must patrol smoothly around banner (moved {moved} tiles)"
    );
}

#[test]
fn wall_breaker_smart_enclosure_and_stick_horse_open_path() {
    // Wall Breaker ignores a closer isolated 1-wall stub and targets a connected compartment wall shielding a defense.
    let mut wb_battle = build_battle(
        r#"{"buildings":[{"key":"cannon","x":20,"y":20}],"walls":[
            [14,21],
            [18,19],[18,20],[18,21],[18,22],[18,23]
        ],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
        16,
        "",
    );
    let wb = wb_battle.spawn(
        "Wall Breaker",
        Team::Atk,
        13.0,
        24.5,
        SpawnOptions::default(),
    );
    wb_battle.rebuild_buckets();
    let chosen = units::wall_breaker_target(&mut wb_battle, wb).expect("WB wall target");
    assert_eq!(
        wb_battle.walls[chosen.0].tx,
        18 + wb_battle.catalog.margin as i32,
        "Wall Breaker must target the compartment wall enclosing the Cannon, not the isolated stub"
    );

    // Stick Horse BK prefers a short open route around a 2-tile wall stub rather than jumping it,
    // while still jumping over a fully enclosed wall compartment without attacking walls.
    let mut bk_battle = build_battle(
        r#"{"buildings":[{"key":"cannon","x":20,"y":20}],"walls":[[18,20],[18,21]],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
        16,
        "",
    );
    let bk = bk_battle.spawn(
        "Barbarian King",
        Team::Atk,
        19.5,
        24.5,
        SpawnOptions {
            level: Some(Level::Int(95)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    bk_battle.unit_mut(bk).extra.horse_until = 20.0;
    assert!(
        bk_battle.effective_wall_extra(bk) > 0.0,
        "Stick Horse BK must apply an open-path preference wall surcharge"
    );
    assert_eq!(
        bk_battle.wall_mode(bk),
        Tag::Ignore,
        "Stick Horse BK still jumps walls instead of stopping to attack them"
    );
}

#[test]
fn th13_to_th16_giga_inferno_have_distinct_official_stats() {
    let th13 = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        13,
        "",
    );
    let th14 = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        14,
        "",
    );
    let th15 = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        15,
        "",
    );
    let th16 = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        16,
        "",
    );

    let w13 = th13.building(BuildingId(0)).weapon.as_ref().unwrap();
    let w14 = th14.building(BuildingId(0)).weapon.as_ref().unwrap();
    let w15 = th15.building(BuildingId(0)).weapon.as_ref().unwrap();
    let w16 = th16.building(BuildingId(0)).weapon.as_ref().unwrap();

    assert!((w13.damage / 0.128 - 220.0).abs() < 1e-6);
    assert_eq!(w13.extra.death, 700.0);
    assert_eq!(w13.extra.poison_dps, 0.0);

    assert!((w14.damage / 0.128 - 280.0).abs() < 1e-6);
    assert_eq!(w14.extra.death, 900.0);
    assert_eq!(w14.extra.poison_dps, 180.0);

    assert!((w15.damage / 0.128 - 300.0).abs() < 1e-6);
    assert_eq!(w15.extra.death, 1000.0);

    assert!((w16.damage / 0.128 - 300.0).abs() < 1e-6);
    assert_eq!(w16.extra.death, 1100.0);
}

#[test]
fn execution_profile_varies_placement_without_stat_fudging() {
    let mut perfect = build_battle(
        r#"{"buildings":[{"key":"cannon","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
        16,
        r#""params":{"execution_tier":"perfect"}"#,
    );
    let mut casual = build_battle(
        r#"{"buildings":[{"key":"cannon","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
        16,
        r#""params":{"execution_tier":"casual"}"#,
    );
    assert_eq!(perfect.params.execution, ExecutionProfile::perfect());
    assert_eq!(casual.params.execution, ExecutionProfile::casual());

    let u1 = perfect.spawn("Dragon", Team::Atk, 10.0, 10.0, SpawnOptions::default());
    let u2 = casual.spawn("Dragon", Team::Atk, 10.0, 10.0, SpawnOptions::default());
    assert_eq!(perfect.unit(u1).hp, casual.unit(u2).hp);
    assert_eq!(perfect.unit(u1).dmg, casual.unit(u2).dmg);

    spells::cast_effect(&mut perfect, "Rage Spell", 20.0, 20.0, Some(Level::Int(6)));
    spells::cast_effect(&mut casual, "Rage Spell", 20.0, 20.0, Some(Level::Int(6)));
    let f1 = &perfect.fields[0];
    let f2 = &casual.fields[0];
    assert_eq!((f1.x, f1.y), (20.0, 20.0));
    assert!(
        (f2.x - 20.0).abs() > 1e-6 || (f2.y - 20.0).abs() > 1e-6,
        "ExecutionProfile::casual must apply seeded spell placement jitter"
    );
}

#[test]
fn compiled_layout_matches_direct_build_and_replay_trace_v1_validates() {
    let first_line = include_str!("../../../fixtures/golden/cases.jsonl")
        .lines()
        .next()
        .unwrap();
    let case = json::parse(first_line).unwrap();
    let layout = case.at("layout");
    let plan = case.at("plan");
    let options = case.at("options");

    let mut direct = setup::build(layout, plan, options, catalog()).unwrap();
    let direct_res = direct.run();

    let compiled = setup::compile_layout(layout, options, catalog()).unwrap();
    let mut fast = setup::build_compiled(&compiled, plan, options).unwrap();
    let (fast_res, trace) = fast.run_with_replay("Stage-1 Army", "Stage-1 Base");

    assert_eq!(direct_res.stars, fast_res.stars);
    assert_eq!(direct_res.destruction, fast_res.destruction);
    assert_eq!(direct_res.time, fast_res.time);
    assert_eq!(direct_res.units_left, fast_res.units_left);

    let encoded = trace.to_json();
    let parsed = json::parse(&encoded).expect("ReplayTrace JSON must parse cleanly");
    assert_eq!(parsed.at("version"), &Json::Num(1.0));
    assert_eq!(parsed.at("th"), &Json::Num(16.0));
    assert_eq!(parsed.at("attacker_label").str(), "Stage-1 Army");
    assert_eq!(parsed.at("base_label").str(), "Stage-1 Base");
    assert!(!parsed.at("buildings").arr().is_empty());
    assert!(!parsed.at("walls").arr().is_empty());
    assert!(!parsed.at("traps").arr().is_empty());
    let frames = parsed.at("frames").arr();
    assert!(
        frames.len() >= 10,
        "expected sampled frames (got {})",
        frames.len()
    );
    // Verify monotonic timestamps and top-left building coords inside [0..44]
    let mut prev_t = -1.0;
    for f in frames {
        let t = f.at("t").f64();
        assert!(t >= prev_t, "frame timestamps must be non-decreasing");
        prev_t = t;
    }
    for b in parsed.at("buildings").arr() {
        let x = b.at("x").f64();
        let y = b.at("y").f64();
        assert!((0.0..=44.0).contains(&x) && (0.0..=44.0).contains(&y));
    }

    // Verify top-level convenience APIs (`run_battle_with_replay` & `run_compiled_with_replay`).
    let (res_direct_api, trace_direct_api) = replay::run_battle_with_replay(
        layout,
        plan,
        options,
        catalog(),
        "Stage-1 Army",
        "Stage-1 Base",
    )
    .expect("run_battle_with_replay");
    let (res_compiled_api, trace_compiled_api) =
        replay::run_compiled_with_replay(&compiled, plan, options, "Stage-1 Army", "Stage-1 Base")
            .expect("run_compiled_with_replay");
    assert_eq!(res_direct_api.stars, direct_res.stars);
    assert_eq!(res_compiled_api.stars, direct_res.stars);
    assert_eq!(res_direct_api.destruction, direct_res.destruction);
    assert_eq!(res_compiled_api.destruction, direct_res.destruction);
    assert_eq!(trace_direct_api.to_json(), trace_compiled_api.to_json());
    // Ensure trap events are not duplicated between `traps_triggered` and `events`.
    for frame in &trace_direct_api.frames {
        assert!(
            !frame.events.iter().any(|ev| ev.kind == "trap"),
            "trap events belong solely in traps_triggered so replay_viewer.html does not duplicate them"
        );
    }
}

#[test]
fn default_loadouts_assign_spirit_fox_to_rc_and_frosty_to_bk() {
    let battle = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        17,
        "",
    );
    let rc = heroes::default_loadout(&battle, "Royal Champion").expect("RC default loadout");
    let bk = heroes::default_loadout(&battle, "Barbarian King").expect("BK default loadout");
    assert_eq!(rc.pet.as_deref(), Some("Spirit Fox"));
    assert_eq!(bk.pet.as_deref(), Some("Frosty"));

    let mut pets = std::collections::BTreeSet::new();
    for hero in [
        "Archer Queen",
        "Barbarian King",
        "Grand Warden",
        "Royal Champion",
        "Minion Prince",
        "Dragon Duke",
    ] {
        let pet = heroes::default_loadout(&battle, hero)
            .expect("known hero")
            .pet
            .expect("default pet");
        assert!(
            pets.insert(pet.clone()),
            "duplicate default pet {pet} assigned to {hero}"
        );
    }
}

#[test]
fn reactive_rc_invis_micro_tracks_spirit_fox_offsets_behind_target_and_auto_recalls() {
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"mono","x":20,"y":20},
            {"key":"scatter","x":24,"y":20},
            {"key":"inferno","x":20,"y":25,"mode":"single"}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"inferno":10}}"#,
        17,
        "",
    );
    let mono_id = BuildingId(0);
    let (mx, my) = (battle.building(mono_id).x, battle.building(mono_id).y);
    let rc = battle.spawn(
        "Royal Champion",
        Team::Atk,
        mx - 4.5,
        my,
        SpawnOptions {
            level: Some(Level::Int(45)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    heroes::equip(&mut battle, rc);
    let pet = battle
        .unit(rc)
        .kit
        .as_ref()
        .unwrap()
        .pet_unit
        .expect("Spirit Fox pet");
    assert_eq!(battle.unit(pet).name, "Spirit Fox");
    battle.unit_mut(rc).target = Some(EntityRef::Building(mono_id));
    battle.rebuild_buckets();

    // 1. Spirit Fox cycle synchronization: skip Invis while cloaked or when Fox cloak is imminent.
    battle.t = 5.0;
    battle.unit_mut(rc).invisible_until = 8.0;
    battle.unit_mut(pet).extra.fox_next = 14.0;
    let st_cloaked = plans::rc_cloak_status(&battle, rc);
    assert!(
        !st_cloaked.needs_invis_now,
        "must not waste Invis while RC is cloaked"
    );

    battle.unit_mut(rc).invisible_until = 4.0;
    battle.unit_mut(pet).extra.fox_next = 5.5; // Fox cloak imminent within landing lead!
    let st_fox_soon = plans::rc_cloak_status(&battle, rc);
    assert!(st_fox_soon.wait_for_fox);
    assert!(
        !st_fox_soon.needs_invis_now,
        "must wait for imminent Spirit Fox cloak"
    );

    battle.unit_mut(pet).extra.fox_next = 10.0;
    let st_due = plans::rc_cloak_status(&battle, rc);
    assert!(
        st_due.needs_invis_now,
        "must request Invis when cloak expired and Fox is on cooldown"
    );

    // 2. Behind-target Invis placement: keeps RC cloaked while Monolith stays strictly visible!
    let invis_r = plans::invis_spell_radius(&battle);
    let (ix, iy) = plans::invis_behind_target_point(&battle, rc, invis_r);
    let rc_dist = battle.unit(rc).dist(ix, iy);
    let mono_edge = battle.building(mono_id).edge_distance(ix, iy);
    assert!(
        ix < battle.unit(rc).x,
        "Invis center ({ix}, {iy}) must be placed BEHIND RC ({}, {}) relative to Monolith ({mx}, {my})",
        battle.unit(rc).x,
        battle.unit(rc).y
    );
    assert!(
        rc_dist <= invis_r - 2.0,
        "RC must stay safely inside Invis circle (dist={rc_dist}, r={invis_r})"
    );
    assert!(
        mono_edge > invis_r,
        "Target Monolith must remain strictly visible outside Invis circle (edge={mono_edge}, r={invis_r})"
    );

    // 3. Auto-Recall triggers on low HP, unexpected CC overwhelm, core overwhelm, and Tornado stall.
    assert!(
        !plans::should_auto_recall_charge(&battle, rc, 0.0, 25.0, 0.35, 3),
        "healthy unthreatened RC must not prematurely Recall"
    );
    // Low HP danger
    let max_hp = battle.unit(rc).max_hp;
    battle.unit_mut(rc).hp = max_hp * 0.30;
    assert!(plans::should_auto_recall_charge(
        &battle, rc, 0.0, 25.0, 0.35, 3
    ));
    battle.unit_mut(rc).hp = max_hp * 0.80;

    // Unexpected emerged high-burst CC overwhelm with no Invis left
    let sm = battle.spawn(
        "Super Minion",
        Team::Def,
        battle.unit(rc).x + 2.0,
        battle.unit(rc).y,
        SpawnOptions {
            kind: Tag::Cc,
            ..Default::default()
        },
    );
    battle.unit_mut(sm).active_at = 0.0;
    assert!(
        plans::should_auto_recall_charge(&battle, rc, 0.0, 25.0, 0.35, 0),
        "RC must auto-Recall on unexpected high-burst CC with 0 Invis left"
    );
    battle.kill(sm);

    // Active visible Tornado Trap stall under visible defense fire
    battle.building_mut(mono_id).weapon.as_mut().unwrap().target = Some(rc);
    let mut torn = Field::new("tornado", battle.unit(rc).x, battle.unit(rc).y, 3.0, 12.0);
    torn.started = 4.0;
    battle.fields.push(torn);
    battle.unit_mut(rc).hp = max_hp * 0.60;
    assert!(
        plans::should_auto_recall_charge(&battle, rc, 0.0, 25.0, 0.35, 2),
        "RC caught in active Tornado under defense fire at <68% HP must trigger early Recall"
    );
}

#[test]
fn reactive_weighted_set_cover_freeze_covers_defense_cluster_and_high_burst_cc() {
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"mono","x":18,"y":20},
            {"key":"scatter","x":24,"y":20},
            {"key":"tesla","x":10,"y":10}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"tesla":14}}"#,
        17,
        "",
    );
    let b0 = BuildingId(0);
    let b1 = BuildingId(1);
    let (b0x, b0y) = (battle.building(b0).x, battle.building(b0).y);
    let u = battle.spawn(
        "Root Rider",
        Team::Atk,
        b0x + 3.0,
        b0y - 6.0,
        SpawnOptions::default(),
    );
    battle.building_mut(b0).weapon.as_mut().unwrap().target = Some(u);
    battle.building_mut(b1).weapon.as_mut().unwrap().target = Some(u);
    battle.rebuild_buckets();

    // Two defenses 6 tiles center-to-center (3x3 hitboxes -> edge-to-edge gap = 3 tiles):
    // a single 3.5-tile Freeze at their midpoint covers BOTH!
    let focus = (battle.unit(u).x, battle.unit(u).y);
    let cand = plans::best_freeze_cluster(&battle, &[u], focus, &[], 5.0, 1.5, 0.0)
        .expect("set-cover freeze candidate");
    assert_eq!(
        cand.buildings_covered, 2,
        "Weighted set-cover Freeze must cover both Monolith and Scattershot simultaneously"
    );
    assert!(battle.building(b0).edge_distance(cand.x, cand.y) <= 3.5);
    assert!(battle.building(b1).edge_distance(cand.x, cand.y) <= 3.5);

    // High-burst emerged CC (Inferno Dragon + Super Minion) next to Scattershot gets frozen together!
    let sc_pos = (battle.building(b1).x, battle.building(b1).y);
    let idrag = battle.spawn(
        "Inferno Dragon",
        Team::Def,
        sc_pos.0 + 1.5,
        sc_pos.1,
        SpawnOptions {
            kind: Tag::Cc,
            ..Default::default()
        },
    );
    battle.unit_mut(idrag).active_at = 0.0;
    battle.unit_mut(idrag).target = Some(EntityRef::Unit(u));
    let cand_cc = plans::best_freeze_cluster(&battle, &[u], focus, &[], 5.0, 1.5, 0.0)
        .expect("set-cover freeze with CC");
    assert!(
        cand_cc.defenders_covered >= 1 && cand_cc.buildings_covered >= 1,
        "Freeze set-cover must include high-burst CC Inferno Dragon alongside active defenses"
    );
}

#[test]
fn reactive_cluster_centered_rage_heal_totem_avoids_split_dead_space() {
    let mut battle = build_battle(
        r#"{"buildings":[{"key":"mono","x":20,"y":26}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4}}"#,
        17,
        "",
    );
    let mono = EntityRef::Building(BuildingId(0));
    // Large cluster (5 Root Riders = 100 housing) on the left at x=12, y=20 heading east toward Mono (21.5, 27.5)
    let mut units = Vec::new();
    for i in 0..5 {
        let r = battle.spawn(
            "Root Rider",
            Team::Atk,
            12.0 + (i as f64) * 0.2,
            20.0,
            SpawnOptions::default(),
        );
        battle.unit_mut(r).target = Some(mono);
        units.push(r);
    }
    // Smaller split flank (3 Balloons = 15 housing) far on the right at x=36, y=20
    for i in 0..3 {
        let b = battle.spawn(
            "Balloon",
            Team::Atk,
            36.0 + (i as f64) * 0.2,
            20.0,
            SpawnOptions::default(),
        );
        battle.unit_mut(b).target = Some(mono);
        units.push(b);
    }
    battle.rebuild_buckets();

    let cluster = plans::dominant_unit_cluster(&battle, &units, 5.5, 2.0, false)
        .expect("dominant high-housing cluster");
    assert_eq!(cluster.members.len(), 5);
    assert!(
        (cluster.cx - 12.4).abs() < 1.0,
        "Dominant cluster must center on the 100-housing group, not split dead space (cx={})",
        cluster.cx
    );
    assert!(
        cluster.lead_x > cluster.cx + 0.5 && cluster.lead_y > cluster.cy + 0.5,
        "Cluster lead ({}, {}) must project ahead of ({}, {}) toward target",
        cluster.lead_x,
        cluster.lead_y,
        cluster.cx,
        cluster.cy
    );

    // Injured-cluster priority for Heal: hurt 60-housing cluster beats full-HP 40-housing cluster.
    let mut heal_units = Vec::new();
    for i in 0..2 {
        let r = battle.spawn(
            "Root Rider",
            Team::Atk,
            10.0 + i as f64 * 0.2,
            10.0,
            SpawnOptions::default(),
        );
        heal_units.push(r); // 40 housing, 100% HP
    }
    for i in 0..3 {
        let r = battle.spawn(
            "Root Rider",
            Team::Atk,
            34.0 + i as f64 * 0.2,
            10.0,
            SpawnOptions::default(),
        );
        let max_hp = battle.unit(r).max_hp;
        battle.unit_mut(r).hp = max_hp * 0.35; // 60 housing, 35% HP
        heal_units.push(r);
    }
    let hurt_cluster =
        plans::dominant_unit_cluster(&battle, &heal_units, 5.5, 1.5, true).expect("hurt cluster");
    assert!(
        (hurt_cluster.cx - 34.2).abs() < 1.0,
        "Heal cluster must lock onto the injured high-housing cluster (cx={})",
        hurt_cluster.cx
    );
}

#[test]
fn reactive_predictive_warden_eternal_tome_triggers_for_giga_th_burst_and_blimp() {
    // 1. Armed Giga Bomb fuse vs hidden untriggered Giga Bomb (zero hidden-info leakage!)
    let mut b_giga = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[{"key":"giga","x":18,"y":20}],"heroes":[],"cc_troops":[]}"#,
        17,
        "",
    );
    let gx = b_giga.traps[0].x;
    let gy = b_giga.traps[0].y;
    let gw = b_giga.spawn(
        "Grand Warden",
        Team::Atk,
        gx - 2.0,
        gy,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    heroes::equip(&mut b_giga, gw);
    for i in 0..3 {
        b_giga.spawn(
            "Root Rider",
            Team::Atk,
            gx + (i as f64) * 0.3,
            gy,
            SpawnOptions::default(),
        );
    }
    b_giga.rebuild_buckets();
    // Untriggered Giga Bomb (`fuse_at < 0.0`): MUST NOT leak hidden info!
    assert_eq!(
        plans::predictive_warden_tome_reason(&b_giga, gw),
        None,
        "Warden must NEVER trigger on an untriggered hidden Giga Bomb"
    );
    // Armed Giga Bomb counting down (`fuse_at >= 0.0`): triggers predictively before blast!
    b_giga.t = 10.0;
    b_giga.traps[0].fuse_at = 10.9;
    assert_eq!(
        plans::predictive_warden_tome_reason(&b_giga, gw),
        Some("giga_bomb_fuse")
    );

    // 2. A TH17 at low health cannot set off the separate Giga Bomb.
    b_giga.traps[0].armed = false;
    let th_id = b_giga.th.unwrap();
    let th_pos = (b_giga.building(th_id).x, b_giga.building(th_id).y);
    b_giga.building_mut(th_id).hp = b_giga.building(th_id).max_hp * 0.15;
    for u in &mut b_giga.attackers {
        if u.name == "Root Rider" {
            u.x = th_pos.0 - 2.0;
            u.y = th_pos.1;
            u.target = Some(EntityRef::Building(th_id));
        }
    }
    b_giga.unit_mut(gw).x = th_pos.0 - 4.0;
    b_giga.unit_mut(gw).y = th_pos.1;
    b_giga.buckets_dirty = true;
    b_giga.refresh_buckets();
    assert_ne!(
        plans::predictive_warden_tome_reason(&b_giga, gw),
        Some("imminent_th_bomb")
    );
    let mut th16 = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        16,
        "",
    );
    let id = th16.th.unwrap();
    th16.building_mut(id).hp = 500.;
    let gw16 = th16.spawn(
        "Grand Warden",
        Team::Atk,
        th_pos.0 - 4.,
        th_pos.1,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    heroes::equip(&mut th16, gw16);
    for _ in 0..3 {
        let unit = th16.spawn(
            "Root Rider",
            Team::Atk,
            th_pos.0 - 2.,
            th_pos.1,
            Default::default(),
        );
        th16.unit_mut(unit).target = Some(EntityRef::Building(id));
    }
    th16.rebuild_buckets();
    assert_eq!(
        plans::predictive_warden_tome_reason(&th16, gw16),
        Some("imminent_th_bomb")
    );

    // 3. Battle Blimp crossing core / Air Defense zone
    let mut b_blimp = build_battle(
        r#"{"buildings":[{"key":"th","x":22,"y":22},{"key":"ad","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"ad":14}}"#,
        17,
        "",
    );
    let gw_b = b_blimp.spawn(
        "Grand Warden",
        Team::Atk,
        14.0,
        22.0,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    heroes::equip(&mut b_blimp, gw_b);
    let blimp = b_blimp.spawn(
        "Battle Blimp",
        Team::Atk,
        21.2,
        22.0,
        SpawnOptions {
            level: Some(Level::Int(4)),
            kind: Tag::Siege,
            ..Default::default()
        },
    );
    b_blimp
        .building_mut(BuildingId(1))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(blimp);
    b_blimp.rebuild_buckets();
    assert_eq!(
        plans::predictive_warden_tome_reason(&b_blimp, gw_b),
        Some("blimp_core_escort")
    );

    // 4. High-burst Monolith + Scatter + Single-Inferno lock on major housing cluster
    let mut b_burst = build_battle(
        r#"{"buildings":[
            {"key":"mono","x":20,"y":20},
            {"key":"scatter","x":24,"y":20},
            {"key":"inferno","x":22,"y":24,"mode":"single"}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"inferno":10}}"#,
        17,
        "",
    );
    let gw_h = b_burst.spawn(
        "Grand Warden",
        Team::Atk,
        17.0,
        20.0,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            ..Default::default()
        },
    );
    heroes::equip(&mut b_burst, gw_h);
    let rr1 = b_burst.spawn("Root Rider", Team::Atk, 19.0, 20.0, SpawnOptions::default());
    let rr2 = b_burst.spawn("Root Rider", Team::Atk, 19.5, 20.0, SpawnOptions::default());
    let rr3 = b_burst.spawn("Root Rider", Team::Atk, 19.2, 20.5, SpawnOptions::default());
    b_burst
        .building_mut(BuildingId(0))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(rr1);
    b_burst
        .building_mut(BuildingId(1))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(rr2);
    b_burst
        .building_mut(BuildingId(2))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(rr3);
    b_burst
        .building_mut(BuildingId(2))
        .weapon
        .as_mut()
        .unwrap()
        .lock_time = 2.0;
    b_burst.t = 4.0;
    b_burst.rebuild_buckets();
    assert_eq!(
        plans::predictive_warden_tome_reason(&b_burst, gw_h),
        Some("high_burst_lock")
    );
}

#[test]
fn reactive_hidden_info_handlers_lead_poison_drop_headhunters_and_react_to_teslas_and_tornado() {
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"tesla","x":20,"y":20},
            {"key":"tesla","x":22,"y":20},
            {"key":"tesla","x":20,"y":22},
            {"key":"banner","x":25,"y":25}
        ],"walls":[],"traps":[],"heroes":["Royal Champion"],"cc_troops":[],"levels":{"tesla":14}}"#,
        17,
        "",
    );
    let rr = battle.spawn("Root Rider", Team::Atk, 14.0, 23.0, SpawnOptions::default());
    battle.rebuild_buckets();

    // 1. Unrevealed Hidden Tesla farm: ZERO hidden-info leakage!
    let focus = (battle.unit(rr).x, battle.unit(rr).y);
    assert!(
        plans::best_freeze_cluster(&battle, &[rr], focus, &[], 5.0, 1.5, 0.0).is_none(),
        "Unrevealed Hidden Teslas must NEVER be seen by reactive Freeze"
    );

    // Reveal the Tesla farm and have them target our attacker: reactive Freeze now triggers!
    for id in [BuildingId(0), BuildingId(1), BuildingId(2)] {
        defense::reveal_tesla(&mut battle, id);
        battle.building_mut(id).weapon.as_mut().unwrap().target = Some(rr);
    }
    let tesla_freeze = plans::best_freeze_cluster(&battle, &[rr], focus, &[], 5.0, 1.5, 0.0)
        .expect("Revealed Tesla farm must trigger weighted set-cover Freeze");
    assert!(
        tesla_freeze.buildings_covered >= 2,
        "Freeze must cover the revealed Tesla farm cluster"
    );

    // 2. Lead Poison along emerged CC troop velocity toward attacker cluster
    let sm = battle.spawn(
        "Super Minion",
        Team::Def,
        22.0,
        23.0,
        SpawnOptions {
            kind: Tag::Cc,
            ..Default::default()
        },
    );
    battle.unit_mut(sm).active_at = 0.0;
    battle.unit_mut(sm).target = Some(EntityRef::Unit(rr));
    let (px, py) = plans::lead_poison_point(&battle, focus, 3.0)
        .expect("high-burst CC Super Minion must trigger velocity-led Poison");
    assert!(
        px < 22.0 && (py - 23.0).abs() < 0.5,
        "Poison ({px}, {py}) must lead AHEAD of moving Super Minion (22, 23) toward attacker (14, 23)"
    );

    // 3. Reactive Headhunter deployment when defending hero engages
    let def_hero = battle.defenders[0].reference();
    battle.unit_mut(def_hero).x = 18.0;
    battle.unit_mut(def_hero).y = 23.0;
    battle.unit_mut(def_hero).active_at = 0.0;
    battle.unit_mut(def_hero).target = Some(EntityRef::Unit(rr));
    let (hx, hy, count) = plans::reactive_headhunter_drop(&mut battle, focus, 3, -100.0)
        .expect("engaging defending hero must trigger reactive Headhunter drop");
    assert_eq!(count, 2);
    assert!(
        battle.can_deploy(hx, hy),
        "reactive Headhunter drop ({hx}, {hy}) must be a legal deploy tile"
    );

    // 4. ExecutionProfile human reaction cadence & action timing scale cleanly (zero stat fudging)
    let mut b_pro = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        17,
        r#""params":{"execution_tier":"war_pro"}"#,
    );
    let mut b_cas = build_battle(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
        17,
        r#""params":{"execution_tier":"casual"}"#,
    );
    b_pro.t = 5.0;
    b_cas.t = 5.0;
    assert!(plans::effective_reaction_delay(&battle) < plans::effective_reaction_delay(&b_pro));
    assert!(plans::effective_reaction_delay(&b_pro) < plans::effective_reaction_delay(&b_cas));
    assert!(
        playbook::action_time(&battle, playbook::Action::Spell, 1)
            <= playbook::action_time(&b_cas, playbook::Action::Spell, 1)
    );
}

#[test]
fn live_attack_plan_executes_closed_loop_rc_invis_tome_and_headhunter_reactions() {
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"mono","x":20,"y":20},
            {"key":"banner","x":24,"y":20}
        ],"walls":[],"traps":[{"key":"giga","x":14,"y":20}],"heroes":["Barbarian King"],"cc_troops":[],"levels":{"mono":4}}"#,
    )
    .unwrap();
    let plan_json = json::parse(
        r#"{
            "$type":"PlaybookPlan",
            "steps":[
                {"$type":"PlayStep","id":"rc_drop","action":"deploy","group":"charge","what":"Royal Champion","count":1,"at":"entry"},
                {"$type":"PlayStep","id":"gw_drop","action":"deploy","group":"main","what":"Grand Warden","count":1,"at":"entry","primary":true},
                {"$type":"PlayStep","id":"rc_invis","action":"spell","group":"charge","what":"Invisibility Spell","at":"unit:Royal Champion","every":3.5,"when":{"t":3.5}},
                {"$type":"PlayStep","id":"hh_cleanup","action":"deploy","group":"cleanup","what":"Headhunter","count":2,"at":"edge:main","uncited":true,"when":{"t":90.0}}
            ],
            "inventory":{"Headhunter":2},
            "flank_offset":0.45,
            "charge_side":"left",
            "_done":{"rc_drop":0.0,"gw_drop":0.0},
            "_next":{},
            "_no_target":{},
            "_aim_t":{},
            "_hurt":{},
            "log_steps":[],
            "cleanup":[["Headhunter",2]],
            "breakers":[],
            "spells":{"invis":2,"rage":1,"poison":1},
            "cc_troops":[],
            "cc_spells":{},
            "_spell_stock":[
                {"$type":"SpellStock","name":"Invisibility Spell","origin":"brewed","remaining":2,"level":4},
                {"$type":"SpellStock","name":"Rage Spell","origin":"brewed","remaining":1,"level":6},
                {"$type":"SpellStock","name":"Poison Spell","origin":"brewed","remaining":1,"level":10}
            ],
            "_cast_log":[],
            "pol":{},
            "freeze_first":[],
            "zap_ad":[0,0],
            "troop_levels":{},
            "hero_levels":{"Royal Champion":45,"Grand Warden":70},
            "pet_levels":{"Spirit Fox":10},
            "spell_levels":{"Invisibility Spell":4,"Rage Spell":6,"Poison Spell":10},
            "auto_ability_on_ko":true,
            "ground":true,
            "loadouts":{
                "Royal Champion":{"$type":"HeroLoadout","hero":"Royal Champion","equipment":["Electro Boots","Rocket Spear"],"pet":"Spirit Fox"},
                "Grand Warden":{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Eternal Tome","Rage Gem"],"pet":null}
            },
            "equipment_levels":{"Electro Boots":18,"Rocket Spear":18,"Eternal Tome":18,"Rage Gem":18},
            "angle":3.141592653589793,
            "town_hall":17,
            "strength":1.0,
            "snipe_exposed":false,
            "snipe_mode":"off",
            "charge_recall_hp":0.35
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan_json, &options, catalog()).unwrap();
    // Clear opening scheduled drops since this test places the live combat scene directly.
    battle.deployments.clear();

    // Place live RC attacking Monolith + Warden with 3 Root Riders over armed Giga Bomb + engaging Defending BK.
    let mono_id = BuildingId(0);
    let (mx, my) = (battle.building(mono_id).x, battle.building(mono_id).y);
    let rc = battle.spawn(
        "Royal Champion",
        Team::Atk,
        mx - 4.5,
        my,
        SpawnOptions {
            level: Some(Level::Int(45)),
            kind: Tag::Hero,
            group: "charge".to_owned(),
            ..Default::default()
        },
    );
    if battle.unit(rc).kit.is_none() {
        heroes::equip(&mut battle, rc);
    }
    let pet = battle.unit(rc).kit.as_ref().unwrap().pet_unit.unwrap();
    battle.unit_mut(pet).extra.fox_next = 20.0;
    battle.unit_mut(rc).invisible_until = 0.0;
    battle.unit_mut(rc).target = Some(EntityRef::Building(mono_id));
    battle.building_mut(mono_id).weapon.as_mut().unwrap().target = Some(rc);

    let (gx, gy) = (battle.traps[0].x, battle.traps[0].y);
    let gw = battle.spawn(
        "Grand Warden",
        Team::Atk,
        gx - 2.0,
        gy,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    if battle.unit(gw).kit.is_none() {
        heroes::equip(&mut battle, gw);
    }
    for i in 0..3 {
        let r = battle.spawn(
            "Root Rider",
            Team::Atk,
            gx + (i as f64) * 0.2,
            gy,
            SpawnOptions {
                group: "main".to_owned(),
                ..Default::default()
            },
        );
        battle.unit_mut(r).target = Some(EntityRef::Building(mono_id));
    }
    let def_bk = battle.defenders[0].reference();
    battle.unit_mut(def_bk).x = gx + 3.0;
    battle.unit_mut(def_bk).y = gy;
    battle.unit_mut(def_bk).active_at = 0.0;
    battle.unit_mut(def_bk).target = Some(EntityRef::Unit(gw));

    battle.t = 3.0;
    battle.traps[0].fuse_at = 3.8; // Armed Giga Bomb!
    battle.rebuild_buckets();

    // Run brain ticks (spaced by reaction_delay + action_time) through real Battle::step()!
    for _ in 0..45 {
        battle.step();
    }

    assert!(
        battle.unit(gw).ability_used,
        "Live AttackPlan must predictively fire Grand Warden Eternal Tome for armed Giga Bomb"
    );
    let invis_field = battle
        .fields
        .iter()
        .find(|f| f.kind == Tag::Invis && f.team == Team::Atk)
        .expect("Live AttackPlan must cast behind-target Invis for RC");
    assert!(
        invis_field.x < mx - 4.5,
        "Live RC Invis ({}, {}) must be cast BEHIND RC relative to Monolith ({mx}, {my})",
        invis_field.x,
        invis_field.y
    );
    assert!(
        battle.attackers.iter().any(|u| u.name == "Headhunter"),
        "Live AttackPlan must reactively deploy Headhunters against engaging defending hero"
    );
    let Plan::Playbook(plan) = &battle.plan else {
        panic!("expected PlaybookPlan");
    };
    assert!(
        plan.attack.cast_log.iter().any(|(_, k)| k == "hh_react"),
        "cast_log must record reactive Headhunter drop"
    );
}

#[test]
#[ignore]
fn bench_throughput_and_profile() {
    use clash_engine::runner::{Job, PreparedInputs, Runner};
    use std::time::Instant;

    let cat = catalog();
    let cases_text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden/cases.jsonl"),
    )
    .unwrap();
    let all_cases: Vec<Json> = cases_text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| json::parse(l).unwrap())
        .collect();
    let stage1: Vec<&Json> = all_cases.iter().take(60).collect();
    let meta100: Vec<&Json> = all_cases.iter().skip(400).take(100).collect();

    let with_legacy = |opts: &Json| -> Json {
        let mut pairs = opts.obj().to_vec();
        pairs.retain(|(k, _)| k != "params");
        pairs.push((
            "params".to_owned(),
            json::parse(
                r#"{"target_list":false,"warden_spatial":false,"defender_separation":false,"hidden_information":false}"#,
            )
            .unwrap(),
        ));
        Json::Obj(pairs)
    };

    // 1. 60 Stage-1 (1T): legacy_v29 vs v2 realism-ON
    for (label, legacy) in [
        ("60 Stage-1 legacy_v29 (1T)", true),
        ("60 Stage-1 v2-default (1T)", false),
    ] {
        let mut build_ns = 0_u128;
        let mut run_ns = 0_u128;
        let t0 = Instant::now();
        for case in &stage1 {
            let opts = if legacy {
                with_legacy(case.at("options"))
            } else {
                case.at("options").clone()
            };
            let tb = Instant::now();
            let mut b =
                setup::build(case.at("layout"), case.at("plan"), &opts, Arc::clone(&cat)).unwrap();
            build_ns += tb.elapsed().as_nanos();
            let tr = Instant::now();
            let _ = b.run();
            run_ns += tr.elapsed().as_nanos();
        }
        let sec = t0.elapsed().as_secs_f64();
        eprintln!(
            "{label}: {sec:.3}s ({:.1} battles/s) [build={:.3}s run={:.3}s]",
            stage1.len() as f64 / sec,
            build_ns as f64 / 1e9,
            run_ns as f64 / 1e9
        );
    }

    // 2. 100 Meta (1T): legacy_v29 vs v2 realism-ON
    for (label, legacy) in [
        ("100 Meta legacy_v29 (1T)", true),
        ("100 Meta v2-default (1T)", false),
    ] {
        let mut build_ns = 0_u128;
        let mut run_ns = 0_u128;
        let t0 = Instant::now();
        for case in &meta100 {
            let opts = if legacy {
                with_legacy(case.at("options"))
            } else {
                case.at("options").clone()
            };
            let tb = Instant::now();
            let mut b =
                setup::build(case.at("layout"), case.at("plan"), &opts, Arc::clone(&cat)).unwrap();
            build_ns += tb.elapsed().as_nanos();
            let tr = Instant::now();
            let _ = b.run();
            run_ns += tr.elapsed().as_nanos();
        }
        let sec = t0.elapsed().as_secs_f64();
        eprintln!(
            "{label}: {sec:.3}s ({:.1} battles/s) [build={:.3}s run={:.3}s]",
            meta100.len() as f64 / sec,
            build_ns as f64 / 1e9,
            run_ns as f64 / 1e9
        );
    }

    // 3. 100 attacks vs 1 shared TH18 base: Runner with CompiledLayout caching (1T & 4T)
    let base_layout = meta100[0].at("layout").clone();
    let plans: Vec<Json> = meta100.iter().map(|c| c.at("plan").clone()).collect();
    let mut prepared = PreparedInputs::new(vec![base_layout], plans);
    for (i, c) in meta100.iter().enumerate() {
        let opts = c.at("options");
        let seed = opts.get("seed").map_or(i as i64, Json::i64);
        let th = opts.get("town_hall").map_or(18, Json::i64);
        prepared.jobs.push(Job::new(0, i, seed, th, None));
    }
    for threads in [1_usize, 4] {
        let runner = Runner::new(Arc::clone(&cat), prepared.clone());
        let t0 = Instant::now();
        let out = runner.run(&prepared.jobs, threads).unwrap();
        let sec = t0.elapsed().as_secs_f64();
        assert_eq!(out.len(), 100);
        eprintln!(
            "100 Shared-Base Runner CompiledLayout ({threads}T): {sec:.3}s ({:.1} battles/s)",
            100.0 / sec
        );
    }
}

fn minimal_playbook(steps: &str, inventory: &str, spells: &str, stock: &str, extra: &str) -> Json {
    let extra_comma = if extra.is_empty() {
        String::new()
    } else {
        format!(",{extra}")
    };
    json::parse(&format!(
        r#"{{
            "$type":"PlaybookPlan",
            "steps":{steps},
            "inventory":{inventory},
            "flank_offset":0.0,
            "charge_side":"left",
            "_done":{{}},
            "_next":{{}},
            "_hurt":{{}},
            "_no_target":{{}},
            "log_steps":[],
            "_aim_t":{{}},
            "main":[],
            "funnel_heroes":[],
            "flank":[],
            "support":[],
            "push_heroes":[],
            "cleanup":[],
            "breakers":[],
            "spells":{spells},
            "cc_troops":[],
            "cc_spells":{{}},
            "_spell_stock":{stock},
            "_cast_log":[],
            "pol":{{}},
            "freeze_first":[],
            "zap_ad":[0,0],
            "recalled":[],
            "troop_levels":{{}},
            "hero_levels":{{"Grand Warden":70,"Royal Champion":45,"Barbarian King":95,"Archer Queen":95}},
            "pet_levels":{{"Spirit Fox":10}},
            "spell_levels":{{"Invisibility Spell":4,"Earthquake Spell":5,"Revive Spell":4,"Ice Block Spell":5}},
            "auto_ability_on_ko":true,
            "ground":true,
            "loadouts":{{
                "Grand Warden":{{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Fireball","Rage Gem"],"pet":null}},
                "Royal Champion":{{"$type":"HeroLoadout","hero":"Royal Champion","equipment":["Electro Boots","Rocket Spear"],"pet":"Spirit Fox"}}
            }},
            "equipment_levels":{{"Fireball":27,"Rage Gem":18,"Electro Boots":18,"Rocket Spear":18,"Eternal Tome":18}},
            "angle":3.141592653589793,
            "town_hall":17,
            "strength":1.0,
            "snipe_exposed":false,
            "snipe_mode":"off",
            "_phase":"funnel"
            {extra_comma}
        }}"#
    ))
    .expect("minimal playbook json")
}

#[test]
fn e1_exact_point_and_deploy_point_anchors_and_fireball_point_aim() {
    // Two distant defenses at y=28..32 would lure charge_point() away from (-0.5, 15.5) if edge:charge
    // were still overridden, while outer cannon at (5,15) sits in front of target mono at (11,15).
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"cannon","x":5,"y":15},
            {"key":"mono","x":11,"y":15},
            {"key":"scatter","x":5,"y":28},
            {"key":"inferno","x":5,"y":32,"mode":"single"},
            {"key":"bh","x":35,"y":35}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21,"mono":4,"scatter":5,"inferno":10,"bh":6}}"#,
    )
    .unwrap();
    let plan = minimal_playbook(
        r#"[
            {"id":"opener_warden","action":"deploy","what":"Grand Warden","at":"deploy_point:-0.5,15.5","group":"charge","count":1,"when":{"t":0.0}},
            {"id":"opener_healers","action":"deploy","what":"Healer","at":"edge:charge","group":"charge","count":2,"when":{"after":"opener_warden","delay":0.4}},
            {"id":"opener_mask","action":"spell","what":"Invisibility Spell","at":"point:6.5,16.5","group":"charge","count":1,"when":{"after":"opener_warden","delay":0.8}},
            {"id":"opener_fb","action":"ability","what":"Grand Warden","at":"unit:Grand Warden","group":"charge","equipment":["Fireball"],"aim":"point:12.5,16.5","when":{"after":"opener_mask","delay":0.6}}
        ]"#,
        r#"{"Healer":2}"#,
        r#"{"invis":1}"#,
        r#"[{"$type":"SpellStock","name":"Invisibility Spell","origin":"brewed","remaining":1,"level":4}]"#,
        "",
    );
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    let margin = battle.catalog.margin;
    let expected_w = (-0.5 + margin, 15.5 + margin);
    let expected_invis = (6.5 + margin, 16.5 + margin);

    let mut seen_invis: Option<(f64, f64)> = None;
    for _ in 0..80 {
        battle.step();
        if seen_invis.is_none() {
            if let Some(f) = battle
                .fields
                .iter()
                .find(|f| f.kind == Tag::Invis && f.team == Team::Atk)
            {
                seen_invis = Some((f.x, f.y));
            }
        }
    }

    let gw = battle
        .attackers
        .iter()
        .find(|u| u.name == "Grand Warden")
        .expect("Grand Warden deployed");
    // Deploy point (-0.5, 15.5) -> world (2.5, 18.5), NOT dragged 10+ tiles south by charge_point.
    assert!(
        (gw.y - expected_w.1).abs() <= 2.5,
        "Grand Warden must spawn at deploy_point ({:?}), not shifted by charge_point (got ({}, {}))",
        expected_w,
        gw.x,
        gw.y
    );
    assert!(
        gw.ability_used,
        "Grand Warden must fire Fireball aimed at point:12.5,16.5 once outer cannon is masked"
    );

    let (invis_x, invis_y) = seen_invis.expect("exact point Invis cast");
    assert!(
        (invis_x - expected_invis.0).abs() < 1e-6 && (invis_y - expected_invis.1).abs() < 1e-6,
        "point:6.5,16.5 Invis must land at exact world ({:?}), got ({}, {})",
        expected_invis,
        invis_x,
        invis_y
    );

    let mono = battle.building(BuildingId(1));
    assert!(
        mono.hp < mono.max_hp || !mono.alive,
        "Fireball aimed at point:12.5,16.5 must damage the Monolith cluster"
    );
}

#[test]
fn e2_spell_step_count_reservations_and_multi_cast_execution() {
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"mono","x":20,"y":20},
            {"key":"scatter","x":23,"y":20},
            {"key":"inferno","x":20,"y":23,"mode":"single"}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"inferno":10}}"#,
    )
    .unwrap();
    let plan = minimal_playbook(
        r#"[
            {"id":"hero","action":"deploy","what":"Barbarian King","at":"deploy_point:1.5,21.5","group":"main","count":1,"when":{"t":0.0}},
            {"id":"opener_fb_eq","action":"spell","what":"Earthquake Spell","at":"point:21.5,21.5","group":"charge","count":2,"when":{"t":4.0}}
        ]"#,
        r#"{}"#,
        r#"{"eq":2}"#,
        r#"[{"$type":"SpellStock","name":"Earthquake Spell","origin":"brewed","remaining":2,"level":5}]"#,
        "",
    );
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    let margin = battle.catalog.margin;

    // Advance to t=3.5s: fallback spare_quake MUST NOT steal either of the 2 reserved Earthquakes.
    while battle.t < 3.5 {
        battle.step();
    }
    {
        let Plan::Playbook(pb) = &battle.plan else {
            panic!("expected PlaybookPlan");
        };
        assert_eq!(
            plans::count(&pb.attack.spells, "eq"),
            2,
            "fallback spare_quake must never steal reserved count:2 Earthquakes before t=4.0s"
        );
    }

    // Advance past t=4.0s and record every Quake field spawned by opener_fb_eq.
    let mut seen_quakes: Vec<(usize, f64, f64)> = Vec::new();
    while battle.t < 6.0 {
        battle.step();
        for f in battle.fields.iter().filter(|f| f.kind == Tag::Quake) {
            if !seen_quakes.iter().any(|(id, _, _)| *id == f.identity) {
                seen_quakes.push((f.identity, f.x, f.y));
            }
        }
    }
    assert_eq!(
        seen_quakes.len(),
        2,
        "Action::Spell with count:2 must cast both reserved Earthquakes"
    );
    for &(_, qx, qy) in &seen_quakes {
        assert!((qx - (21.5 + margin)).abs() < 1e-6 && (qy - (21.5 + margin)).abs() < 1e-6);
    }
    assert_eq!(
        battle.building(BuildingId(0)).eq_hits,
        2,
        "Monolith at (21.5,21.5) must take both Earthquake hits"
    );
    let Plan::Playbook(pb) = &battle.plan else {
        panic!("expected PlaybookPlan");
    };
    assert_eq!(plans::count(&pb.attack.spells, "eq"), 0);
}

#[test]
fn e3_predictive_warden_tome_ignores_unramped_inferno_and_early_edge_spawn() {
    let mut battle = build_battle(
        r#"{"buildings":[
            {"key":"mono","x":20,"y":20},
            {"key":"scatter","x":24,"y":20},
            {"key":"inferno","x":22,"y":24,"mode":"single"}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"inferno":10}}"#,
        17,
        "",
    );
    let gw = battle.spawn(
        "Grand Warden",
        Team::Atk,
        17.0,
        20.0,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    heroes::equip(&mut battle, gw);
    let rr1 = battle.spawn(
        "Root Rider",
        Team::Atk,
        19.0,
        20.0,
        SpawnOptions {
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    let rr2 = battle.spawn(
        "Root Rider",
        Team::Atk,
        19.5,
        20.0,
        SpawnOptions {
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    let rr3 = battle.spawn(
        "Root Rider",
        Team::Atk,
        19.2,
        20.5,
        SpawnOptions {
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    battle.rebuild_buckets();

    // 1. Just spawned (0.8s elapsed < 3.0s): must NOT pop Tome on high_burst_lock.
    battle.t = 0.8;
    battle
        .building_mut(BuildingId(0))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(rr1);
    battle
        .building_mut(BuildingId(1))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(rr2);
    battle
        .building_mut(BuildingId(2))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(rr3);
    battle
        .building_mut(BuildingId(2))
        .weapon
        .as_mut()
        .unwrap()
        .lock_time = 2.0;
    assert_eq!(
        plans::predictive_warden_tome_reason(&battle, gw),
        None,
        "predictive Tome must wait at least 3.0s after GW spawn for non-imminent locks"
    );

    // 2. Past 3.0s, ONLY an un-ramped Stage-1 Single Inferno (lock_time=0.3s) + hurt troop (68% HP):
    // must NOT trigger due to the old redundant `single_inferno_lock && heavy_locks >= 1` bug.
    battle.t = 4.0;
    battle
        .building_mut(BuildingId(0))
        .weapon
        .as_mut()
        .unwrap()
        .target = None;
    battle
        .building_mut(BuildingId(1))
        .weapon
        .as_mut()
        .unwrap()
        .target = None;
    battle
        .building_mut(BuildingId(2))
        .weapon
        .as_mut()
        .unwrap()
        .lock_time = 0.3;
    let rr3_max = battle.unit(rr3).max_hp;
    battle.unit_mut(rr3).hp = rr3_max * 0.68;
    let rr2_max = battle.unit(rr2).max_hp;
    battle.unit_mut(rr2).hp = rr2_max * 0.68;
    assert_eq!(
        plans::predictive_warden_tome_reason(&battle, gw),
        None,
        "un-ramped Stage-1 Single Inferno must not trigger predictive Tome"
    );

    // 3. Once Single Inferno ramps (lock_time >= 1.5s) with hurt housing >= 25: triggers cleanly!
    battle
        .building_mut(BuildingId(2))
        .weapon
        .as_mut()
        .unwrap()
        .lock_time = 1.6;
    assert_eq!(
        plans::predictive_warden_tome_reason(&battle, gw),
        Some("high_burst_lock")
    );
}

#[test]
fn e4_snipe_exposed_never_hijacks_playbook_deployed_heroes() {
    // Exposed outer Monolith right next to map edge that aggressive snipe_exposed would normally
    // assign to RC Rocket Spear at t=0.0s.
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"mono","x":2,"y":20},
            {"key":"th","x":22,"y":22}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4}}"#,
    )
    .unwrap();
    let plan = minimal_playbook(
        r#"[
            {"id":"main_rc","action":"deploy","what":"Royal Champion","at":"edge:main","group":"main","count":1,"when":{"t":20.0}}
        ]"#,
        r#"{"Root Rider":4}"#,
        r#"{}"#,
        r#"[]"#,
        r#""snipe_exposed":true,"snipe_mode":"aggressive","push_heroes":["Royal Champion"]"#,
    );
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let battle = setup::build(&layout, &plan, &options, catalog()).unwrap();

    assert!(
        !battle
            .deployments
            .iter()
            .any(|d| d.name == "Royal Champion"),
        "opening_deployments must NOT hijack Royal Champion when she has a PlaybookPlan Action::Deploy step"
    );
    let Plan::Playbook(pb) = &battle.plan else {
        panic!("expected PlaybookPlan");
    };
    assert!(!pb
        .attack
        .snipe_deployed
        .iter()
        .any(|n| n == "Royal Champion"));
}

#[test]
fn e5_revive_knocked_out_respects_reservations_and_requires_nearby_support() {
    let layout = json::parse(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
    )
    .unwrap();
    // Case A: Explicit pending core_revive step reserves the 1 Revive Spell -> fallback must NOT steal it.
    let reserved_plan = minimal_playbook(
        r#"[
            {"id":"main_rr","action":"deploy","what":"Root Rider","at":"deploy_point:10.0,10.0","group":"main","count":2,"primary":true,"when":{"t":0.0}},
            {"id":"core_revive","action":"spell","what":"Revive Spell","at":"unit:Barbarian King","group":"main","count":1,"when":{"t":60.0}}
        ]"#,
        r#"{"Root Rider":2}"#,
        r#"{"revive":1}"#,
        r#"[{"$type":"SpellStock","name":"Revive Spell","origin":"brewed","remaining":1,"level":4}]"#,
        r#""auto_revive":true"#,
    );
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut b_res = setup::build(&layout, &reserved_plan, &options, catalog()).unwrap();
    b_res.step(); // deploy main_rr so main_started() is true
    let bk = b_res.spawn(
        "Barbarian King",
        Team::Atk,
        13.5,
        13.5,
        SpawnOptions {
            level: Some(Level::Int(95)),
            kind: Tag::Hero,
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    b_res.unit_mut(bk).alive = false;
    b_res.unit_mut(bk).extra.revivable = true;
    b_res.unit_mut(bk).extra.ko_at = Some(0.0);
    b_res.t = 5.0;
    for _ in 0..10 {
        b_res.step();
    }
    let Plan::Playbook(pb_res) = &b_res.plan else {
        panic!("expected PlaybookPlan");
    };
    assert_eq!(
        plans::count(&pb_res.attack.spells, "revive"),
        1,
        "fallback revive must respect reserved Revive Spell steps"
    );

    // Case B: Unreserved Revive Spell, dead RC isolated far from friendly units (> 10 tiles) -> must NOT revive.
    // Once a friendly Root Rider moves within 10 tiles -> fallback revives RC cleanly.
    let unreserved_plan = minimal_playbook(
        r#"[
            {"id":"main_rr","action":"deploy","what":"Root Rider","at":"deploy_point:2.0,2.0","group":"main","count":1,"primary":true,"when":{"t":0.0}}
        ]"#,
        r#"{"Root Rider":1}"#,
        r#"{"revive":1}"#,
        r#"[{"$type":"SpellStock","name":"Revive Spell","origin":"brewed","remaining":1,"level":4}]"#,
        r#""auto_revive":true"#,
    );
    let mut b_iso = setup::build(&layout, &unreserved_plan, &options, catalog()).unwrap();
    b_iso.step(); // deploy Root Rider near (5, 5)
    let rc = b_iso.spawn(
        "Royal Champion",
        Team::Atk,
        44.0,
        44.0,
        SpawnOptions {
            level: Some(Level::Int(45)),
            kind: Tag::Hero,
            group: "charge".to_owned(),
            ..Default::default()
        },
    );
    b_iso.unit_mut(rc).alive = false;
    b_iso.unit_mut(rc).extra.revivable = true;
    b_iso.unit_mut(rc).extra.ko_at = Some(0.0);
    b_iso.t = 5.0;
    for _ in 0..10 {
        b_iso.step();
    }
    let Plan::Playbook(pb_iso) = &b_iso.plan else {
        panic!("expected PlaybookPlan");
    };
    assert_eq!(
        plans::count(&pb_iso.attack.spells, "revive"),
        1,
        "fallback revive must NOT waste Revive on an isolated hero with no nearby friendly support"
    );

    // Bring a friendly Root Rider within 4 tiles of dead RC -> fallback now revives RC!
    b_iso.spawn(
        "Root Rider",
        Team::Atk,
        40.0,
        44.0,
        SpawnOptions {
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    b_iso.rebuild_buckets();
    for _ in 0..15 {
        b_iso.step();
    }
    let Plan::Playbook(pb_iso2) = &b_iso.plan else {
        panic!("expected PlaybookPlan");
    };
    assert_eq!(
        plans::count(&pb_iso2.attack.spells, "revive"),
        0,
        "fallback revive must cast once live friendly units support the fallen hero within 10 tiles"
    );
}

#[test]
fn e6_fallback_invis_never_cloaks_enemy_core_defenses() {
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"scatter","x":20,"y":20},
            {"key":"mono","x":23,"y":20}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"scatter":5,"mono":4}}"#,
    )
    .unwrap();
    let plan_json = json::parse(
        r#"{
            "$type":"PlaybookPlan",
            "steps":[],"inventory":{},"flank_offset":0.45,"charge_side":"left",
            "_done":{},"_next":{},"_no_target":{},"_aim_t":{},"_hurt":{},"log_steps":[],
            "cleanup":[],"breakers":[],
            "spells":{"invis":2},"cc_troops":[],"cc_spells":{},
            "_spell_stock":[{"$type":"SpellStock","name":"Invisibility Spell","origin":"brewed","remaining":2,"level":4}],
            "_cast_log":[],"pol":{},"freeze_first":[],"zap_ad":[0,0],
            "troop_levels":{},"hero_levels":{},"pet_levels":{},"spell_levels":{"Invisibility Spell":4},
            "auto_ability_on_ko":true,"ground":true,"loadouts":{},"equipment_levels":{},
            "angle":3.141592653589793,"town_hall":17,"strength":1.0,"snipe_exposed":false,"snipe_mode":"off"
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan_json, &options, catalog()).unwrap();
    let sc = battle.building(BuildingId(0));
    let (sx, sy) = (sc.x, sc.y);
    let mut units = Vec::new();
    for i in 0..4 {
        let r = battle.spawn(
            "Root Rider",
            Team::Atk,
            sx - 1.5,
            sy + (i as f64 - 1.5) * 0.3,
            SpawnOptions {
                group: "main".to_owned(),
                ..Default::default()
            },
        );
        let max_hp = battle.unit(r).max_hp;
        battle.unit_mut(r).hp = max_hp * 0.40;
        battle.unit_mut(r).target = Some(EntityRef::Building(BuildingId(0)));
        units.push(r);
    }
    battle
        .building_mut(BuildingId(0))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(units[0]);
    battle
        .building_mut(BuildingId(1))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(units[1]);
    battle.rebuild_buckets();
    battle.t = 20.0;

    let mut attack = plans::AttackPlan::load(&plan_json);
    attack.generic_spells(
        &mut battle,
        &units,
        &|a, k| plans::count(&a.spells, k) > 0,
        None,
        true,
        0,
    );
    assert_eq!(
        plans::count(&attack.spells, "invis"),
        2,
        "fallback Invis must NOT cloak enemy core defenses standing adjacent to melee Root Riders"
    );
    assert!(
        !battle.fields.iter().any(|f| f.kind == Tag::Invis),
        "no Invis field may be dropped on enemy defenses"
    );
}

#[test]
fn e7_rc_charge_suppresses_rocket_spear_tightens_recall_and_preserves_transient_skip_steps() {
    // 1. Suppress automatic Rocket Spear pop during active RC Invis charge until HP < 0.35.
    let layout = json::parse(
        r#"{"buildings":[{"key":"mono","x":20,"y":20},{"key":"scatter","x":24,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5}}"#,
    )
    .unwrap();
    let plan_json = json::parse(
        r#"{
            "$type":"PlaybookPlan",
            "steps":[],"inventory":{},"flank_offset":0.45,"charge_side":"left",
            "_done":{},"_next":{},"_no_target":{},"_aim_t":{},"_hurt":{},"log_steps":[],
            "cleanup":[],"breakers":[],
            "spells":{"invis":3},"cc_troops":[],"cc_spells":{},
            "_spell_stock":[{"$type":"SpellStock","name":"Invisibility Spell","origin":"brewed","remaining":3,"level":4}],
            "_cast_log":[],"pol":{"hero_hp":0.65},"freeze_first":[],"zap_ad":[0,0],
            "troop_levels":{},"hero_levels":{"Royal Champion":45},"pet_levels":{"Spirit Fox":10},"spell_levels":{"Invisibility Spell":4},
            "auto_ability_on_ko":true,"ground":true,
            "loadouts":{"Royal Champion":{"$type":"HeroLoadout","hero":"Royal Champion","equipment":["Electro Boots","Rocket Spear"],"pet":"Spirit Fox"}},
            "equipment_levels":{"Electro Boots":18,"Rocket Spear":18},
            "angle":3.141592653589793,"town_hall":17,"strength":1.0,"snipe_exposed":false,"snipe_mode":"off"
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan_json, &options, catalog()).unwrap();
    let rc = battle.spawn(
        "Royal Champion",
        Team::Atk,
        18.0,
        23.0,
        SpawnOptions {
            level: Some(Level::Int(45)),
            kind: Tag::Hero,
            group: "charge".to_owned(),
            ..Default::default()
        },
    );
    heroes::equip(&mut battle, rc);
    let max_hp = battle.unit(rc).max_hp;
    battle.unit_mut(rc).hp = max_hp * 0.55; // < hero_hp (0.65), >= 0.35
    battle.unit_mut(rc).target = Some(EntityRef::Building(BuildingId(0)));
    battle.t = 12.0; // past cluster_ability 10s timeout
    battle.rebuild_buckets();

    let mut attack = plans::AttackPlan::load(&plan_json);
    attack.hero_abilities(&mut battle);
    assert!(
        !battle.unit(rc).ability_used,
        "Rocket Spear must NOT auto-pop at 55% HP while RC is in charge group with Invis remaining"
    );

    // 2. Tightened should_auto_recall_charge: do NOT panic-recall at 61.4% HP with 3 Invis unused!
    let sm = battle.spawn(
        "Super Minion",
        Team::Def,
        19.5,
        23.0,
        SpawnOptions {
            kind: Tag::Cc,
            ..Default::default()
        },
    );
    battle.unit_mut(sm).active_at = 0.0;
    battle.unit_mut(rc).hp = max_hp * 0.614;
    assert!(
        !plans::should_auto_recall_charge(&battle, rc, 0.0, 30.0, 0.35, 3),
        "RC at 61.4% HP with 3 Invis spells remaining must NOT panic-recall on CC emergence"
    );
    battle.unit_mut(rc).hp = max_hp * 0.40;
    assert!(
        plans::should_auto_recall_charge(&battle, rc, 0.0, 30.0, 0.35, 3),
        "RC below 42% HP under CC pressure must auto-recall safely"
    );

    // Low emergency HP (< 0.35) DOES allow Rocket Spear emergency pop even in charge group.
    battle.unit_mut(rc).hp = max_hp * 0.30;
    attack.hero_abilities(&mut battle);
    assert!(
        battle.unit(rc).ability_used,
        "RC below 35% emergency HP must still be allowed to pop Rocket Spear"
    );

    // 3. skip_if_impossible must NEVER silently drop a Redeploy step waiting on Recall portal cooldown!
    let redeploy_plan = minimal_playbook(
        r#"[
            {"id":"main_rc_redeploy","action":"redeploy","what":"Royal Champion","at":"edge:main","group":"main","skip_if_impossible":true,"when":{"t":10.0}}
        ]"#,
        r#"{}"#,
        r#"{}"#,
        r#"[]"#,
        "",
    );
    let mut b_red = setup::build(&layout, &redeploy_plan, &options, catalog()).unwrap();
    let rc2 = b_red.spawn(
        "Royal Champion",
        Team::Atk,
        15.0,
        15.0,
        SpawnOptions {
            level: Some(Level::Int(45)),
            kind: Tag::Hero,
            group: "charge".to_owned(),
            ..Default::default()
        },
    );
    heroes::stash(&mut b_red, vec![rc2], (15.0, 15.0, 10.0));
    b_red.portal_ready_at = 11.0;
    b_red.t = 10.2;
    b_red.step();
    assert!(
        !b_red.portal_stash.is_empty(),
        "RC must remain stashed while t < portal_ready_at"
    );
    // Advance past portal_ready_at: step must still be alive and execute the redeploy!
    b_red.t = 11.2;
    b_red.step();
    assert!(
        b_red.portal_stash.is_empty(),
        "skip_if_impossible must not drop main_rc_redeploy during transient portal cooldown"
    );
    assert!(
        b_red.unit(rc2).alive && b_red.unit(rc2).group == "main",
        "redeployed RC must join main group once portal_ready_at is reached"
    );
}

#[test]
fn e8_fallback_iceblock_protects_frontline_tank_never_freezes_final_dps() {
    let layout = json::parse(
        r#"{"buildings":[{"key":"inferno","x":21,"y":20,"mode":"single"}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"inferno":10}}"#,
    )
    .unwrap();
    let plan_json = json::parse(
        r#"{
            "$type":"PlaybookPlan",
            "steps":[],"inventory":{},"flank_offset":0.45,"charge_side":"left",
            "_done":{},"_next":{},"_no_target":{},"_aim_t":{},"_hurt":{},"log_steps":[],
            "cleanup":[],"breakers":[],
            "spells":{"iceblock":1},"cc_troops":[],"cc_spells":{},
            "_spell_stock":[{"$type":"SpellStock","name":"Ice Block Spell","origin":"brewed","remaining":1,"level":5}],
            "_cast_log":[],"pol":{},"freeze_first":[],"zap_ad":[0,0],
            "troop_levels":{},"hero_levels":{"Barbarian King":95},"pet_levels":{},"spell_levels":{"Ice Block Spell":5},
            "auto_ability_on_ko":true,"ground":true,"loadouts":{},"equipment_levels":{},
            "angle":3.141592653589793,"town_hall":17,"strength":1.0,"snipe_exposed":false,"snipe_mode":"off"
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();

    // Case A: Only 3 hurt Throwers clustered together (no other unfrozen DPS outside 5 tiles) -> MUST NOT freeze!
    let mut b_dps = setup::build(&layout, &plan_json, &options, catalog()).unwrap();
    let mut throwers = Vec::new();
    for i in 0..3 {
        let thw = b_dps.spawn(
            "Thrower",
            Team::Atk,
            19.0 + i as f64 * 0.3,
            21.5,
            SpawnOptions {
                group: "main".to_owned(),
                ..Default::default()
            },
        );
        let max_hp = b_dps.unit(thw).max_hp;
        b_dps.unit_mut(thw).hp = max_hp * 0.35;
        throwers.push(thw);
    }
    b_dps
        .building_mut(BuildingId(0))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(throwers[0]);
    b_dps.t = 20.0;
    b_dps.rebuild_buckets();
    let mut atk_dps = plans::AttackPlan::load(&plan_json);
    atk_dps.generic_spells(
        &mut b_dps,
        &throwers,
        &|a, k| plans::count(&a.spells, k) > 0,
        None,
        true,
        0,
    );
    assert_eq!(
        plans::count(&atk_dps.spells, "iceblock"),
        1,
        "fallback Ice Block must NEVER freeze the last surviving DPS cluster"
    );

    // Case B: Hurt frontline Barbarian King under Single Inferno lock + 3 unfrozen Throwers 6.5 tiles behind -> DOES cast!
    let mut b_tank = setup::build(&layout, &plan_json, &options, catalog()).unwrap();
    let bk = b_tank.spawn(
        "Barbarian King",
        Team::Atk,
        20.0,
        21.5,
        SpawnOptions {
            level: Some(Level::Int(95)),
            kind: Tag::Hero,
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    let bk_max = b_tank.unit(bk).max_hp;
    b_tank.unit_mut(bk).hp = bk_max * 0.35;
    let mut units = vec![bk];
    for i in 0..3 {
        let thw = b_tank.spawn(
            "Thrower",
            Team::Atk,
            13.0,
            21.0 + i as f64 * 0.4,
            SpawnOptions {
                group: "main".to_owned(),
                ..Default::default()
            },
        );
        units.push(thw);
    }
    b_tank
        .building_mut(BuildingId(0))
        .weapon
        .as_mut()
        .unwrap()
        .target = Some(bk);
    b_tank.t = 20.0;
    b_tank.rebuild_buckets();
    let mut atk_tank = plans::AttackPlan::load(&plan_json);
    atk_tank.generic_spells(
        &mut b_tank,
        &units,
        &|a, k| plans::count(&a.spells, k) > 0,
        None,
        true,
        0,
    );
    assert_eq!(
        plans::count(&atk_tank.spells, "iceblock"),
        0,
        "fallback Ice Block must protect a hurt frontline tank under heavy lock when backline DPS remains unfrozen"
    );
    let ib = b_tank
        .fields
        .iter()
        .find(|f| f.kind == Tag::Iceblock)
        .expect("Ice Block field spawned");
    assert!(
        b_tank.unit(bk).dist(ib.x, ib.y) <= 5.0,
        "Ice Block must cover the frontline tank"
    );
    for &thw in &units[1..] {
        assert!(
            b_tank.unit(thw).dist(ib.x, ib.y) > 5.0,
            "backline Throwers must remain strictly outside the 5.0-tile Ice Block freeze radius"
        );
    }
}

#[test]
fn r1_predictive_warden_tome_respects_6s_and_interior_when_planned() {
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"th","x":22,"y":22},
            {"key":"mono","x":20,"y":22},
            {"key":"scatter","x":24,"y":22},
            {"key":"inferno","x":22,"y":25,"mode":"single"}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"inferno":10}}"#,
    )
    .unwrap();
    let plan = json::parse(
        r#"{
            "$type":"PlaybookPlan",
            "steps":[
                {"id":"main_rr","action":"deploy","what":"Root Rider","at":"deploy_point:1.0,22.0","group":"main","count":1,"primary":true,"when":{"t":0.0}},
                {"id":"core_warden_tome","action":"ability","what":"Grand Warden","at":"group:main","group":"main","equipment":["Eternal Tome"],"when":{"t":30.0}}
            ],
            "inventory":{"Root Rider":1},
            "flank_offset":0.0,"charge_side":"left",
            "_done":{},"_next":{},"_hurt":{},"_no_target":{},"log_steps":[],"_aim_t":{},
            "main":[],"funnel_heroes":[],"flank":[],"support":[],"push_heroes":[],"cleanup":[],"breakers":[],
            "spells":{},"cc_troops":[],"cc_spells":{},"_spell_stock":[],"_cast_log":[],
            "pol":{},"freeze_first":[],"zap_ad":[0,0],"recalled":[],
            "troop_levels":{},"hero_levels":{"Grand Warden":70},"pet_levels":{},"spell_levels":{},
            "auto_ability_on_ko":true,"ground":true,
            "loadouts":{"Grand Warden":{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Eternal Tome","Healing Tome"],"pet":null}},
            "equipment_levels":{"Eternal Tome":18,"Healing Tome":18},
            "angle":3.141592653589793,"town_hall":17,"strength":1.0,"snipe_exposed":false,"snipe_mode":"off","_phase":"funnel"
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    battle.step(); // deploy main_rr so main_started() is true

    let gw = battle.spawn(
        "Grand Warden",
        Team::Atk,
        22.0,
        22.0,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    heroes::equip(&mut battle, gw);
    assert!(
        battle
            .unit(gw)
            .kit
            .as_ref()
            .is_some_and(|k| k.has("Eternal Tome")),
        "GW must equip Eternal Tome"
    );
    let mut rrs = Vec::new();
    for i in 0..4 {
        let rr = battle.spawn(
            "Root Rider",
            Team::Atk,
            21.0 + i as f64 * 0.4,
            22.0,
            SpawnOptions {
                group: "main".to_owned(),
                ..Default::default()
            },
        );
        let max_hp = battle.unit(rr).max_hp;
        battle.unit_mut(rr).hp = max_hp * 0.55;
        rrs.push(rr);
    }
    battle.rebuild_buckets();

    let lock_all = |b: &mut clash_engine::state::Battle,
                    targets: &[clash_engine::state::UnitRef]| {
        b.building_mut(BuildingId(1))
            .weapon
            .as_mut()
            .unwrap()
            .target = Some(targets[0]);
        b.building_mut(BuildingId(2))
            .weapon
            .as_mut()
            .unwrap()
            .target = Some(targets[1]);
        let inf = b.building_mut(BuildingId(3)).weapon.as_mut().unwrap();
        inf.target = Some(targets[2]);
        inf.lock_time = 2.0;
    };

    // 1. At t=4.5s (< 6.0s post-spawn), even in interior under heavy locks: must NOT override planned Tome.
    battle.t = 4.5;
    lock_all(&mut battle, &rrs);
    battle.step();
    assert!(
        !battle.unit(gw).ability_used,
        "predictive Tome must not override pending core_warden_tome before 6.0s post-spawn"
    );

    // 2. At t=7.0s (>= 6.0s) but on outer trash ring (x=4.0, y=25.0): must NOT override planned Tome.
    battle.unit_mut(gw).x = 4.0;
    battle.unit_mut(gw).y = 25.0;
    for (i, &rr) in rrs.iter().enumerate() {
        battle.unit_mut(rr).x = 4.5 + i as f64 * 0.3;
        battle.unit_mut(rr).y = 25.0;
    }
    battle.rebuild_buckets();
    battle.t = 7.0;
    lock_all(&mut battle, &rrs);
    battle.step();
    assert!(
        !battle.unit(gw).ability_used,
        "predictive Tome must not override pending core_warden_tome on the outer trash ring"
    );

    // 3. At t=8.0s inside interior near TH under heavy locks: DOES override cleanly.
    battle.unit_mut(gw).x = 22.0;
    battle.unit_mut(gw).y = 22.0;
    for (i, &rr) in rrs.iter().enumerate() {
        battle.unit_mut(rr).x = 21.0 + i as f64 * 0.4;
        battle.unit_mut(rr).y = 22.0;
        let max_hp = battle.unit(rr).max_hp;
        battle.unit_mut(rr).hp = max_hp * 0.55;
    }
    battle.rebuild_buckets();
    battle.t = 8.0;
    lock_all(&mut battle, &rrs);
    for _ in 0..8 {
        battle.step();
        if battle.unit(gw).ability_used {
            break;
        }
    }
    assert!(
        battle.unit(gw).ability_used,
        "predictive Tome must activate once >= 6.0s post-spawn and pushed into interior under heavy locks"
    );
}

#[test]
fn r2_emergency_rescue_never_steals_planned_opener_fireball_or_giant_arrow() {
    let layout = json::parse(
        r#"{"buildings":[{"key":"th","x":22,"y":22},{"key":"ad","x":16,"y":22}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"ad":13}}"#,
    )
    .unwrap();
    let plan = json::parse(
        r#"{
            "$type":"PlaybookPlan",
            "steps":[
                {"id":"main_rr","action":"deploy","what":"Root Rider","at":"deploy_point:1.0,22.0","group":"main","count":1,"primary":true,"when":{"t":0.0}},
                {"id":"opener_fireball","action":"ability","what":"Grand Warden","at":"unit:Grand Warden","group":"charge","equipment":["Fireball"],"aim":"point:17.5,23.5","when":{"t":15.0}},
                {"id":"opener_giant_arrow","action":"ability","what":"Archer Queen","at":"unit:Archer Queen","group":"charge","equipment":["Giant Arrow"],"aim":"arrow","when":{"t":15.0}}
            ],
            "inventory":{"Root Rider":1},
            "flank_offset":0.0,"charge_side":"left",
            "_done":{},"_next":{},"_hurt":{},"_no_target":{},"log_steps":[],"_aim_t":{},
            "main":[],"funnel_heroes":[],"flank":[],"support":[],"push_heroes":[],"cleanup":[],"breakers":[],
            "spells":{},"cc_troops":[],"cc_spells":{},"_spell_stock":[],"_cast_log":[],
            "pol":{"warden_hp":0.62,"hero_hp":0.60},"freeze_first":[],"zap_ad":[0,0],"recalled":[],
            "troop_levels":{},"hero_levels":{"Grand Warden":70,"Archer Queen":95},"pet_levels":{},"spell_levels":{},
            "auto_ability_on_ko":true,"ground":true,
            "loadouts":{
                "Grand Warden":{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Fireball","Rage Gem"],"pet":null},
                "Archer Queen":{"$type":"HeroLoadout","hero":"Archer Queen","equipment":["Giant Arrow","Healer Puppet"],"pet":null}
            },
            "equipment_levels":{"Fireball":27,"Rage Gem":18,"Giant Arrow":18,"Healer Puppet":18},
            "angle":3.141592653589793,"town_hall":17,"strength":1.0,"snipe_exposed":false,"snipe_mode":"off","_phase":"funnel"
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    battle.step(); // deploy main_rr so opening == false

    let gw = battle.spawn(
        "Grand Warden",
        Team::Atk,
        4.0,
        22.0,
        SpawnOptions {
            level: Some(Level::Int(70)),
            kind: Tag::Hero,
            group: "charge".to_owned(),
            ..Default::default()
        },
    );
    let aq = battle.spawn(
        "Archer Queen",
        Team::Atk,
        4.0,
        24.0,
        SpawnOptions {
            level: Some(Level::Int(95)),
            kind: Tag::Hero,
            group: "charge".to_owned(),
            ..Default::default()
        },
    );
    heroes::equip(&mut battle, gw);
    heroes::equip(&mut battle, aq);
    assert!(battle
        .unit(gw)
        .kit
        .as_ref()
        .is_some_and(|k| k.has("Fireball")));
    assert!(battle
        .unit(aq)
        .kit
        .as_ref()
        .is_some_and(|k| k.has("Giant Arrow")));
    let gw_max = battle.unit(gw).max_hp;
    let aq_max = battle.unit(aq).max_hp;
    battle.unit_mut(gw).hp = gw_max * 0.45;
    battle.unit_mut(aq).hp = aq_max * 0.45;
    battle.rebuild_buckets();

    battle.t = 4.0;
    for _ in 0..10 {
        battle.step();
    }
    assert!(
        !battle.unit(gw).ability_used,
        "emergency low-HP rescue must never steal Grand Warden's pending opener_fireball"
    );
    assert!(
        !battle.unit(aq).ability_used,
        "emergency low-HP rescue must never steal Archer Queen's pending opener_giant_arrow"
    );
}

#[test]
fn r3_unplanned_spare_quake_waits_for_main_started() {
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"mono","x":20,"y":20},
            {"key":"scatter","x":23,"y":20},
            {"key":"inferno","x":20,"y":23,"mode":"single"}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4,"scatter":5,"inferno":10}}"#,
    )
    .unwrap();
    let plan = minimal_playbook(
        r#"[
            {"id":"funnel_hero","action":"deploy","what":"Barbarian King","at":"deploy_point:1.5,1.5","group":"funnel","count":1,"when":{"t":0.0}},
            {"id":"main_lead","action":"deploy","what":"Root Rider","at":"deploy_point:1.5,21.5","group":"main","count":2,"primary":true,"when":{"t":10.0}}
        ]"#,
        r#"{"Root Rider":2}"#,
        r#"{"eq":1}"#,
        r#"[{"$type":"SpellStock","name":"Earthquake Spell","origin":"brewed","remaining":1,"level":5}]"#,
        "",
    );
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();

    while battle.t < 5.0 {
        battle.step();
    }
    {
        let Plan::Playbook(pb) = &battle.plan else {
            panic!("expected PlaybookPlan");
        };
        assert_eq!(
            plans::count(&pb.attack.spells, "eq"),
            1,
            "unplanned spare_quake must not cast before main push starts"
        );
    }

    while battle.t < 12.0 {
        battle.step();
    }
    let Plan::Playbook(pb) = &battle.plan else {
        panic!("expected PlaybookPlan");
    };
    assert_eq!(
        plans::count(&pb.attack.spells, "eq"),
        0,
        "unplanned spare_quake may cast once main_started(battle) is true"
    );
}

#[test]
fn r6_fallback_revive_enforces_6s_cooldown_between_revives() {
    let layout = json::parse(
        r#"{"buildings":[{"key":"th","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[]}"#,
    )
    .unwrap();
    let plan = minimal_playbook(
        r#"[
            {"id":"main_rr","action":"deploy","what":"Root Rider","at":"deploy_point:10.0,10.0","group":"main","count":2,"primary":true,"when":{"t":0.0}}
        ]"#,
        r#"{"Root Rider":2}"#,
        r#"{"revive":2}"#,
        r#"[{"$type":"SpellStock","name":"Revive Spell","origin":"brewed","remaining":2,"level":4}]"#,
        r#""auto_revive":true"#,
    );
    let options = json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    battle.step(); // deploy main_rr so main_started() is true

    for (name, x, y) in [
        ("Barbarian King", 12.0, 12.0),
        ("Royal Champion", 13.0, 12.0),
    ] {
        let hero = battle.spawn(
            name,
            Team::Atk,
            x,
            y,
            SpawnOptions {
                level: Some(Level::Int(45)),
                kind: Tag::Hero,
                group: "main".to_owned(),
                ..Default::default()
            },
        );
        battle.unit_mut(hero).alive = false;
        battle.unit_mut(hero).extra.revivable = true;
        battle.unit_mut(hero).extra.ko_at = Some(0.0);
    }
    battle.spawn(
        "Root Rider",
        Team::Atk,
        12.5,
        12.5,
        SpawnOptions {
            group: "main".to_owned(),
            ..Default::default()
        },
    );
    battle.rebuild_buckets();

    // Advance from t=5.0 to t=8.0: only ONE Revive may cast (no 0.6s back-to-back double-cast).
    battle.t = 5.0;
    while battle.t < 8.0 {
        battle.step();
    }
    {
        let Plan::Playbook(pb) = &battle.plan else {
            panic!("expected PlaybookPlan");
        };
        assert_eq!(
            plans::count(&pb.attack.spells, "revive"),
            1,
            "fallback revive must enforce >= 6.0s cooldown and never double-cast 0.6s apart"
        );
    }

    // Advance past t=13.0 (>= 6.0s after first Revive): second Revive casts cleanly.
    while battle.t < 13.5 {
        battle.step();
    }
    let Plan::Playbook(pb) = &battle.plan else {
        panic!("expected PlaybookPlan");
    };
    assert_eq!(
        plans::count(&pb.attack.spells, "revive"),
        0,
        "second fallback revive must cast once >= 6.0s cooldown has elapsed"
    );
    let revive_times: Vec<f64> = pb
        .attack
        .cast_log
        .iter()
        .filter(|(_, k)| k == "revive")
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(revive_times.len(), 2);
    assert!(
        revive_times[1] - revive_times[0] >= 6.0 - 1e-6,
        "two fallback revives must be spaced >= 6.0s apart (got {:?})",
        revive_times
    );
}

#[test]
fn defending_grand_warden_statue_physics_stationary_defense_target_beam_and_life_aura() {
    // Banner at (20,20) for Grand Warden, banner at (24,20) for Archer Queen (within 9t Life Aura),
    // and a far-off Cannon at (36,36) so defense-targeting attackers near (20,20) must choose GW statue.
    let layout_str = r#"{"buildings":[
        {"key":"banner","x":20,"y":20},
        {"key":"banner","x":24,"y":20},
        {"key":"cannon","x":36,"y":36},
        {"key":"th","x":36,"y":8}
    ],"walls":[],"traps":[],"heroes":["Grand Warden","Archer Queen"],"cc_troops":[],"levels":{"cannon":21}}"#;
    let mut battle = build_battle(layout_str, 17, "");
    let gw = battle
        .defenders
        .iter()
        .find(|u| u.name == "Grand Warden")
        .expect("defending Grand Warden")
        .reference();
    let aq = battle
        .defenders
        .iter()
        .find(|u| u.name == "Archer Queen")
        .expect("defending Archer Queen")
        .reference();

    // 1. Stationary statue attributes
    let gw_unit = battle.unit(gw);
    let home = gw_unit.home.expect("GW banner home");
    assert_eq!(gw_unit.speed, 0.0, "defending GW statue must have speed 0");
    assert_eq!(
        gw_unit.extra.patrol_radius, 0.0,
        "defending GW statue must have patrol_radius 0"
    );
    assert_eq!(gw_unit.leash, 0.0, "defending GW statue must have leash 0");
    assert!(!gw_unit.flying, "defending GW statue is ground-anchored");
    assert!(gw_unit.hits_air && gw_unit.hits_ground);
    assert!((gw_unit.range - 7.0).abs() < 1e-6);

    // 2. Post-TH16 Hero Equipment: defending GW statue has NO passive Life Aura
    let cc_troop = battle.spawn(
        "Dragon",
        Team::Def,
        home.0 + 3.0,
        home.1,
        SpawnOptions {
            kind: Tag::Cc,
            ..Default::default()
        },
    );
    battle.rebuild_buckets();
    assert_eq!(
        battle.unit(aq).max_hp,
        battle.unit(aq).base_max_hp,
        "post-TH16 defending GW statue must not grant offensive Life Gem aura to defending heroes"
    );
    assert_eq!(
        battle.unit(cc_troop).max_hp,
        battle.unit(cc_troop).base_max_hp,
        "post-TH16 defending GW statue must not grant offensive Life Gem aura to CC troops"
    );

    // 3. Never moves even under defensive Rage or with troops outside/inside 7t range;
    // fires 7-tile beam at both ground and air attackers inside 7t, ignores >7t.
    let mut def_rage = Field::new("def_rage", home.0, home.1, 5.0, 20.0);
    def_rage.team = Team::Def;
    def_rage.value = 1.6;
    battle.fields.push(def_rage);

    let far_giant = battle.spawn(
        "Giant",
        Team::Atk,
        home.0 - 8.5,
        home.1,
        SpawnOptions::default(),
    );
    let far_hp0 = battle.unit(far_giant).hp;
    battle.rebuild_buckets();
    for _ in 0..25 {
        battle.t += battle.dt;
        battle.act_defender(gw);
    }
    assert_eq!(
        (battle.unit(gw).x, battle.unit(gw).y),
        home,
        "defending GW statue must never move from banner even under Rage"
    );
    assert_eq!(
        battle.unit(far_giant).hp,
        far_hp0,
        "defending GW statue must not chase or hit targets beyond 7 tiles"
    );
    assert_eq!(
        battle.unit(gw).target,
        None,
        "defending GW statue must ignore targets outside its 7-tile beam range"
    );
    battle.kill(far_giant);

    // Bring ground (Giant) and air (Dragon) attackers within 5 tiles of GW statue
    let near_giant = battle.spawn(
        "Giant",
        Team::Atk,
        home.0 - 5.0,
        home.1,
        SpawnOptions::default(),
    );
    let giant_hp0 = battle.unit(near_giant).hp;
    battle.rebuild_buckets();
    for _ in 0..25 {
        battle.t += battle.dt;
        battle.act_defender(gw);
    }
    assert!(
        battle.unit(near_giant).hp < giant_hp0,
        "defending GW statue must fire 7-tile beam at ground attackers"
    );
    assert_eq!(
        (battle.unit(gw).x, battle.unit(gw).y),
        home,
        "defending GW statue must remain strictly stationary while firing"
    );
    battle.kill(near_giant);

    let near_dragon = battle.spawn(
        "Dragon",
        Team::Atk,
        home.0,
        home.1 - 5.0,
        SpawnOptions::default(),
    );
    let dragon_hp0 = battle.unit(near_dragon).hp;
    battle.rebuild_buckets();
    for _ in 0..25 {
        battle.t += battle.dt;
        battle.act_defender(gw);
    }
    assert!(
        battle.unit(near_dragon).hp < dragon_hp0,
        "defending GW statue must fire 7-tile beam at air attackers"
    );
    assert_eq!((battle.unit(gw).x, battle.unit(gw).y), home);

    // 4. Counts as a defense target for defense-targeting attackers (Balloon, Hog Rider, Root Rider, RC)
    for preset_opts in ["", r#""params":{"target_list":false}"#] {
        let mut target_battle = build_battle(layout_str, 17, preset_opts);
        let statue = target_battle
            .defenders
            .iter()
            .find(|u| u.name == "Grand Warden")
            .expect("GW statue")
            .reference();
        let (sx, sy) = (target_battle.unit(statue).x, target_battle.unit(statue).y);
        for (unit_name, kind) in [
            ("Balloon", Tag::Troop),
            ("Hog Rider", Tag::Troop),
            ("Root Rider", Tag::Troop),
            ("Royal Champion", Tag::Hero),
        ] {
            let attacker = target_battle.spawn(
                unit_name,
                Team::Atk,
                sx - 3.0,
                sy,
                SpawnOptions {
                    kind,
                    ..Default::default()
                },
            );
            target_battle.rebuild_buckets();
            let (chosen, chosen_kind) = target_battle.choose_target(attacker);
            assert_eq!(
                chosen,
                Some(EntityRef::Unit(statue)),
                "{unit_name} (opts={preset_opts}) must target nearby defending GW statue as a defense"
            );
            assert_eq!(chosen_kind, Some(Tag::Unit));
        }

        // Verify a Balloon actively flies to the GW statue and damages it across ticks
        let loon = target_battle.spawn("Balloon", Team::Atk, sx - 2.0, sy, SpawnOptions::default());
        target_battle.rebuild_buckets();
        let gw_hp0 = target_battle.unit(statue).hp;
        for _ in 0..40 {
            target_battle.t += target_battle.dt;
            target_battle.act_attacker(loon);
            target_battle.resolve_pending();
        }
        assert!(
            target_battle.unit(statue).hp < gw_hp0,
            "Balloon must actively damage defending GW statue (opts={preset_opts})"
        );
    }
}

#[test]
fn all_defending_heroes_defend_cleanly_at_th17_th18_and_forward_th19() {
    // TH17 4-hero defense roster (AQ, BK, RC, MP)
    let layout_th17 = r#"{"buildings":[
        {"key":"th","x":20,"y":20},
        {"key":"banner","x":14,"y":14},
        {"key":"banner","x":26,"y":14},
        {"key":"banner","x":14,"y":26},
        {"key":"banner","x":26,"y":26}
    ],"walls":[],"traps":[],"heroes":["Archer Queen","Barbarian King","Royal Champion","Minion Prince"],"cc_troops":[]}"#;
    let mut b17 = build_battle(layout_th17, 17, "");
    assert_eq!(b17.defenders.len(), 4);
    let mp17 = b17
        .defenders
        .iter()
        .find(|u| u.name == "Minion Prince")
        .unwrap();
    assert!(mp17.flying && mp17.hits_air && mp17.hits_ground && mp17.hp > 0.0 && mp17.dmg > 0.0);

    // TH18 4-hero defense roster including Dragon Duke
    let layout_th18 = r#"{"buildings":[
        {"key":"th","x":20,"y":20},
        {"key":"banner","x":14,"y":14},
        {"key":"banner","x":26,"y":14},
        {"key":"banner","x":14,"y":26},
        {"key":"banner","x":26,"y":26}
    ],"walls":[],"traps":[],"heroes":["Archer Queen","Barbarian King","Royal Champion","Dragon Duke"],"cc_troops":[]}"#;
    let mut b18 = build_battle(layout_th18, 18, "");
    assert_eq!(b18.defenders.len(), 4);
    let dd18 = b18
        .defenders
        .iter()
        .find(|u| u.name == "Dragon Duke")
        .unwrap()
        .reference();
    assert!(b18.unit(dd18).flying);
    assert!(b18.unit(dd18).hits_air && b18.unit(dd18).hits_ground);
    assert!(b18.unit(dd18).hp > 0.0 && b18.unit(dd18).dmg > 0.0);
    assert!(b18.unit(dd18).speed > 0.0 && b18.unit(dd18).leash >= 9.0);

    // Verify Dragon Duke engages an intruder within leash on Team::Def
    let dd_pos = (b18.unit(dd18).x, b18.unit(dd18).y);
    let intruder = b18.spawn(
        "Dragon",
        Team::Atk,
        dd_pos.0 + 3.0,
        dd_pos.1,
        SpawnOptions::default(),
    );
    let intruder_hp0 = b18.unit(intruder).hp;
    b18.rebuild_buckets();
    for _ in 0..30 {
        b18.step();
    }
    assert!(
        b18.unit(intruder).hp < intruder_hp0,
        "defending Dragon Duke must engage and damage attacking troops"
    );

    // Forward-compatible TH19 hero level resolution (never panics or returns None)
    let cat = catalog();
    for hero in [
        "Archer Queen",
        "Barbarian King",
        "Royal Champion",
        "Minion Prince",
        "Dragon Duke",
        "Grand Warden",
    ] {
        let lv17 = cat.stats.max_level(hero, 17).expect("TH17 hero max level");
        let lv18 = cat.stats.max_level(hero, 18).expect("TH18 hero max level");
        let lv19 = cat.stats.max_level(hero, 19).expect("TH19 hero max level");
        assert!(lv18 >= lv17 && lv19 >= lv18);
    }

    // Step TH17 defenders cleanly without panic
    for _ in 0..10 {
        b17.step();
    }
}

#[test]
fn battle_telemetry_populates_all_channels_and_metrics_on_real_th17_th18_battles() {
    use clash_engine::telemetry::{
        run_compiled_with_telemetry, village_index, world_to_village_tile, BattleTelemetry,
        GRID_LEN,
    };

    // 1. Coordinate conversion sanity: world -> village [0..44) row-major y*44 + x
    assert_eq!(world_to_village_tile(3.0, 3.0, 3.0), (0, 0));
    assert_eq!(world_to_village_tile(23.4, 15.9, 3.0), (20, 12));
    assert_eq!(world_to_village_tile(0.0, 99.0, 3.0), (0, 43));
    assert_eq!(village_index(20, 12), 12 * 44 + 20);

    // 2. Real TH17 battle via CompiledLayout + run_compiled_with_telemetry:
    //    exercises RC charge, Root Rider ground core, Dragons, Healers, Super Wall Breakers,
    //    Eternal Tome + Tome expiry window, Recall Spell, traps, Springs, CC emergence,
    //    defending hero damage dealt & tanked, and building damage dealt!
    let target17: Json =
        json::parse(include_str!("../../../data/generated/target17.json")).unwrap();
    let mut plan17 = minimal_playbook(
        r#"[
            {"id":"rc_drop","action":"deploy","what":"Royal Champion","at":"deploy_point:5.5,22.5","group":"rc","count":1,"when":{"t":0.0}},
            {"id":"swb_drop","action":"deploy","what":"Super Wall Breaker","at":"deploy_point:5.5,24.5","group":"main","count":2,"when":{"t":0.5}},
            {"id":"rage_early","action":"spell","what":"Rage Spell","at":"point:14.5,22.5","when":{"t":1.0}},
            {"id":"rc_recall","action":"spell","what":"Recall Spell","at":"unit:Royal Champion","when":{"t":4.0}},
            {"id":"core_rr","action":"deploy","what":"Root Rider","at":"deploy_point:6.5,24.5","group":"main","count":4,"primary":true,"when":{"t":5.0}},
            {"id":"core_hogs","action":"deploy","what":"Hog Rider","at":"deploy_point:6.5,26.5","group":"main","count":8,"when":{"t":5.2}},
            {"id":"core_healers","action":"deploy","what":"Healer","at":"deploy_point:4.5,24.5","group":"main","count":4,"when":{"t":5.4}},
            {"id":"core_gw","action":"deploy","what":"Grand Warden","at":"deploy_point:5.5,24.5","group":"main","count":1,"when":{"t":5.5}},
            {"id":"air_dragons","action":"deploy","what":"Dragon","at":"deploy_point:38.5,22.5","group":"air","count":6,"when":{"t":6.0}},
            {"id":"core_tome","action":"ability","what":"Grand Warden","at":"unit:Grand Warden","when":{"t":10.0}}
        ]"#,
        r#"{"Royal Champion":1,"Super Wall Breaker":2,"Root Rider":4,"Hog Rider":8,"Healer":4,"Grand Warden":1,"Dragon":6}"#,
        r#"{"rage":1,"recall":1}"#,
        r#"[{"$type":"SpellStock","name":"Rage Spell","origin":"brewed","remaining":1,"level":6},{"$type":"SpellStock","name":"Recall Spell","origin":"brewed","remaining":1,"level":5}]"#,
        "",
    );
    if let Json::Obj(fields) = &mut plan17 {
        for (k, v) in fields {
            if k == "loadouts" {
                *v = json::parse(
                    r#"{
                        "Grand Warden":{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Eternal Tome","Rage Gem"],"pet":"Electro Owl"},
                        "Royal Champion":{"$type":"HeroLoadout","hero":"Royal Champion","equipment":["Electro Boots","Rocket Spear"],"pet":"Spirit Fox"}
                    }"#,
                )
                .unwrap();
            }
        }
    }
    let options17 = json::parse(r#"{"seed":42,"town_hall":17,"max_time":45.0}"#).unwrap();

    let compiled17 = setup::compile_layout(&target17, &options17, catalog()).unwrap();
    let mut baseline = setup::build_compiled(&compiled17, &plan17, &options17).unwrap();
    let baseline_res = baseline.run();

    let (tel_res, tel17) = run_compiled_with_telemetry(&compiled17, &plan17, &options17).unwrap();

    // Determinism parity: telemetry OFF vs ON produces identical BattleResult
    assert_eq!(tel_res.stars, baseline_res.stars);
    assert_eq!(tel_res.destruction, baseline_res.destruction);
    assert_eq!(tel_res.time, baseline_res.time);
    assert_eq!(tel_res.units_left, baseline_res.units_left);

    // Heatmap dimensions and active channels
    assert_eq!(tel17.rc_charge_heat.len(), GRID_LEN);
    assert_eq!(tel17.ground_core_heat.len(), GRID_LEN);
    assert_eq!(tel17.blimp_flight_heat.len(), GRID_LEN);
    assert_eq!(tel17.dragon_air_heat.len(), GRID_LEN);
    assert_eq!(tel17.healer_heat.len(), GRID_LEN);
    assert_eq!(tel17.tome_expiry_heat.len(), GRID_LEN);

    assert!(
        tel17.rc_charge_heat.iter().sum::<f64>() > 0.5,
        "rc_charge_heat must record RC trajectory"
    );
    assert!(
        tel17.ground_core_heat.iter().sum::<f64>() > 5.0,
        "ground_core_heat must record Root Riders & Hogs"
    );
    assert!(
        tel17.dragon_air_heat.iter().sum::<f64>() > 5.0,
        "dragon_air_heat must record Dragons"
    );
    assert!(
        tel17.healer_heat.iter().sum::<f64>() > 1.0,
        "healer_heat must record Healers"
    );
    assert!(
        !tel17.wb_target_walls.is_empty(),
        "wb_target_walls must record Super Wall Breaker targeted/hit walls"
    );
    for &(tx, ty) in &tel17.wb_target_walls {
        assert!((0..44).contains(&tx) && (0..44).contains(&ty));
    }
    assert!(
        tel17.tome_cast_time_s.is_some(),
        "tome_cast_time_s must be recorded when Eternal Tome fires"
    );
    assert!(tel17.tome_destruction_at_cast.is_some());
    assert!(
        tel17.tome_expiry_heat.iter().sum::<f64>() > 0.0,
        "tome_expiry_heat must record live attackers 0..5s after Tome ends"
    );
    assert!(
        tel17.remaining_core_dps_after_tome > 0.0,
        "remaining_core_dps_after_tome must measure surviving defense firepower"
    );
    assert!(
        tel17.spells_burned_before_50pct >= 1,
        "spells_burned_before_50pct must count spells cast before 50% destruction"
    );
    assert!(
        tel17.rc_recall_or_death_time_s.is_some(),
        "rc_recall_or_death_time_s must record RC recall or death"
    );
    assert!(
        tel17.total_trap_damage > 0.0,
        "total_trap_damage must accumulate trap damage on real TH17 base"
    );
    assert!(
        tel17.cc_emerge_time_s.is_some(),
        "cc_emerge_time_s must record defending CC emergence"
    );
    assert!(
        tel17.def_hero_damage_dealt.iter().any(|(_, d)| *d > 0.0),
        "def_hero_damage_dealt must record defending hero damage"
    );
    assert!(
        tel17.def_hero_damage_tanked.iter().any(|(_, d)| *d > 0.0),
        "def_hero_damage_tanked must record defending hero damage absorbed"
    );
    assert!(
        !tel17.building_damage_dealt.is_empty(),
        "building_damage_dealt must record per-building defense damage"
    );

    // 3. Dedicated TH18 telemetry test for blimp_flight_heat, blimp_killed_before_drop,
    //    units_sprung, and cc_damage_dealt + BattleTelemetry::merge_from!
    let trap_layout = json::parse(
        r#"{"buildings":[
            {"key":"th","x":22,"y":22},
            {"key":"cc","x":22,"y":16},
            {"key":"banner","x":18,"y":22}
        ],"walls":[],"traps":[
            {"key":"seeking","x":12,"y":22},
            {"key":"seeking","x":13,"y":22},
            {"key":"seeking","x":14,"y":22},
            {"key":"spring","x":15,"y":18},
            {"key":"giant","x":16,"y":18}
        ],"heroes":["Dragon Duke"],"cc_troops":["Dragon"]}"#,
    )
    .unwrap();
    let trap_plan = json::parse(
        r#"{
            "$type":"Stage",
            "drops":[
                [0.0,"Battle Blimp",8.5,23.5,4],
                [0.0,"Hog Rider",13.5,18.5,14],
                [0.0,"Hog Rider",14.0,18.5,14],
                [0.2,"Barbarian",22.5,14.5,12],
                [0.2,"Barbarian",22.5,14.5,12],
                [0.2,"Barbarian",22.5,14.5,12]
            ],
            "ticks":[],
            "town_hall":18,
            "strength":1,
            "loadouts":{},
            "revives_left":0
        }"#,
    )
    .unwrap();
    let opts18 = json::parse(r#"{"seed":11,"town_hall":18,"max_time":25.0}"#).unwrap();
    let mut b_trap = setup::build(&trap_layout, &trap_plan, &opts18, catalog()).unwrap();
    let (_res_trap, tel_trap) = b_trap.run_with_telemetry();

    assert!(
        tel_trap.blimp_flight_heat.iter().sum::<f64>() > 0.0,
        "blimp_flight_heat must record Battle Blimp trajectory"
    );
    assert!(
        tel_trap.blimp_killed_before_drop,
        "blimp_killed_before_drop must be true when SAMs shoot down Blimp before TH"
    );
    assert!(
        tel_trap.units_sprung >= 1,
        "units_sprung must count troops ejected by Spring Traps"
    );
    assert!(tel_trap.total_trap_damage > 0.0);
    assert!(tel_trap.cc_emerge_time_s.is_some());
    assert!(
        tel_trap.cc_damage_dealt > 0.0,
        "cc_damage_dealt must accumulate defending CC troop damage"
    );

    // 4. Verify BattleTelemetry::merge_from aggregates cleanly across a wave
    let mut merged = BattleTelemetry::default();
    merged.merge_from(&tel17);
    merged.merge_from(&tel_trap);
    assert_eq!(merged.rc_charge_heat.len(), GRID_LEN);
    assert!(
        (merged.total_trap_damage - (tel17.total_trap_damage + tel_trap.total_trap_damage)).abs()
            < 1e-9
    );
    assert_eq!(
        merged.units_sprung,
        tel17.units_sprung + tel_trap.units_sprung
    );
    assert!(merged.blimp_killed_before_drop);
    assert!(merged.blimp_flight_heat.iter().sum::<f64>() > 0.0);
    assert!(merged.rc_charge_heat.iter().sum::<f64>() > 0.0);
}

#[test]
fn scattershot_and_wizard_tower_splash_air_troops_through_totem() {
    // Scattershot & Wizard Tower locked onto a Totem (flying=false, TargetableByGroundAndAir=TRUE)
    // must still splash nearby flying Dragons via HitSpellInheritAffectType semantics.
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"scatter","x":22,"y":22},
            {"key":"wt","x":18,"y":22}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"scatter":5,"wt":16}}"#,
    )
    .unwrap();
    let plan = json::parse(
        r#"{
            "$type":"Stage",
            "drops":[
                [0.0,"Dragon",14.5,23.5,12]
            ],
            "ticks":[],
            "town_hall":17,
            "strength":1,
            "loadouts":{},
            "revives_left":0
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":42,"town_hall":17,"max_time":12.0}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    battle.step();
    spells::cast_effect(
        &mut battle,
        "Totem Spell",
        15.0,
        23.5,
        Some(clash_data::stats::Level::Int(4)),
    );
    for _ in 0..80 {
        battle.step();
    }
    let dragon = battle
        .attackers_pool()
        .find(|u| u.name == "Dragon")
        .expect("Dragon spawned");
    let totem = battle
        .attackers_pool()
        .find(|u| u.name == "Totem")
        .expect("Totem spawned");
    assert!(
        totem.hp < totem.max_hp,
        "defenses should target the closer Totem tank"
    );
    assert!(
        dragon.hp < dragon.max_hp - 150.0,
        "Scattershot/Wizard Tower splash on Totem must damage nearby flying Dragon (hp={:.1}/{:.1})",
        dragon.hp,
        dragon.max_hp
    );
}

#[test]
fn air_sweeper_smooth_pushback_pauses_cooldown_and_resets_dragon_windup() {
    // Air Sweeper must displace Dragons smoothly over multiple ticks (not a 1-tick teleport),
    // pause cooldown during pushback, and reset Dragon attack windup when pushed out of range.
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"sweeper","x":22,"y":22,"mode":"W"},
            {"key":"cannon","x":18,"y":22}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"sweeper":7,"cannon":21}}"#,
    )
    .unwrap();
    let plan = json::parse(
        r#"{
            "$type":"Stage",
            "drops":[
                [0.0,"Dragon",15.5,23.0,12]
            ],
            "ticks":[],
            "town_hall":17,
            "strength":1,
            "loadouts":{},
            "revives_left":0
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":7,"town_hall":17,"max_time":10.0}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();

    let mut max_single_tick_dx = 0.0_f64;
    let mut saw_push_window = false;
    let mut prev_x: Option<f64> = None;
    let mut post_push_cooldown = 0.0_f64;

    for _ in 0..80 {
        battle.step();
        if let Some(d) = battle.attackers_pool().find(|u| u.name == "Dragon") {
            if let Some(px) = prev_x {
                max_single_tick_dx = max_single_tick_dx.max((d.x - px).abs());
            }
            prev_x = Some(d.x);
            if battle.t < d.extra.pushed_until {
                saw_push_window = true;
                post_push_cooldown = post_push_cooldown.max(d.cooldown);
            }
        }
    }
    assert!(saw_push_window, "Air Sweeper must push the Dragon");
    assert!(
        max_single_tick_dx < 1.2,
        "Air Sweeper push must be smooth per-tick displacement, not a 4-tile teleport (max_dx={max_single_tick_dx:.2})"
    );
    assert!(
        post_push_cooldown >= 0.75 - 1e-6,
        "Air Sweeper push must reset Dragon attack windup (cooldown={post_push_cooldown:.2})"
    );
}

#[test]
fn defending_hero_stays_locked_in_range_without_retarget_stunlock() {
    // A defending Archer Queen with two overlapping attacking Dragons in range must stay locked
    // on her valid target instead of resetting attack windup every 0.5s.
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"banner","x":22,"y":22},
            {"key":"cannon","x":22,"y":18}
        ],"walls":[],"traps":[],"heroes":["Archer Queen"],"cc_troops":[],"levels":{"cannon":21}}"#,
    )
    .unwrap();
    let plan = json::parse(
        r#"{
            "$type":"Stage",
            "drops":[
                [0.0,"Dragon",22.0,21.0,12],
                [0.0,"Dragon",22.1,21.0,12]
            ],
            "ticks":[],
            "town_hall":17,
            "strength":1,
            "loadouts":{},
            "revives_left":0
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":9,"town_hall":17,"max_time":10.0}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    let (_res, tel) = battle.run_with_telemetry();
    let aq_dmg = tel
        .def_hero_damage_dealt
        .iter()
        .find(|(name, _)| name == "Archer Queen")
        .map_or(0.0, |(_, d)| *d);
    assert!(
        aq_dmg >= 1500.0,
        "defending Archer Queen must deal sustained DPS to overlapping Dragons without retarget stunlock (aq_dmg={aq_dmg:.1})"
    );
}

#[test]
fn dragon_flame_breath_uses_flight_delay_not_instant_zero_overkill() {
    // Stacked Dragons attacking a weak building must schedule flame-breath projectiles with
    // non-zero flight time so all simultaneous attackers commit to the volley instead of
    // zero-ms same-tick telepathic retargeting onto the next building.
    let layout = json::parse(
        r#"{"buildings":[
            {"key":"bh","x":20,"y":22},
            {"key":"cannon","x":23,"y":22}
        ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"bh":1,"cannon":21}}"#,
    )
    .unwrap();
    let plan = json::parse(
        r#"{
            "$type":"Stage",
            "drops":[
                [0.0,"Dragon",17.0,22.5,12],
                [0.0,"Dragon",17.0,22.5,12],
                [0.0,"Dragon",17.0,22.5,12]
            ],
            "ticks":[],
            "town_hall":17,
            "strength":1,
            "loadouts":{},
            "revives_left":0
        }"#,
    )
    .unwrap();
    let options = json::parse(r#"{"seed":5,"town_hall":17,"max_time":5.0}"#).unwrap();
    let mut battle = setup::build(&layout, &plan, &options, catalog()).unwrap();
    let mut saw_pending_while_hut_alive = false;
    for _ in 0..30 {
        battle.step();
        let hut_alive = battle.buildings[0].alive;
        let has_dragon_pending = !battle.pending.is_empty();
        if hut_alive && has_dragon_pending {
            saw_pending_while_hut_alive = true;
            break;
        }
    }
    assert!(
        saw_pending_while_hut_alive,
        "Dragon flame breath must travel in-flight before applying damage"
    );
    // Advance past the first volley landing (~0.45s) and confirm cannon was NOT
    // telepathically damaged on the very first volley.
    let cannon_max = battle.buildings[1].max_hp;
    for _ in 0..5 {
        battle.step();
    }
    assert!(
        !battle.buildings[0].alive,
        "first volley should destroy the low-HP builder hut once flame breath lands"
    );
    assert!(
        (battle.buildings[1].hp - cannon_max).abs() < 1e-6,
        "clumped Dragons should overkill the hut on volley 1 instead of same-tick retargeting cannon (cannon hp={:.1}/{:.1})",
        battle.buildings[1].hp,
        cannon_max
    );
}
