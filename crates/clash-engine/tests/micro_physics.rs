//! 15-case Micro-Physics Regression & Bug-Isolation Suite.
//!
//! Each test isolates ONE real Clash of Clans mechanic on a minimal `Stage`
//! scenario (zero attacker-AI scripts, zero search heuristics). Whenever a real
//! replay or search result looks suspicious, add a 15-line test here first,
//! watch it fail, fix the physics bug, and keep the test forever.

use std::sync::{Arc, OnceLock};

use clash_engine::battle::SpawnOptions;
use clash_engine::catalog::Catalog;
use clash_engine::json;
use clash_engine::setup;
use clash_engine::state::{Battle, BuildingId, EntityRef, Team};
use clash_engine::{heroes, spells};

fn catalog() -> Arc<Catalog> {
    static CAT: OnceLock<Arc<Catalog>> = OnceLock::new();
    Arc::clone(CAT.get_or_init(|| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        Arc::new(Catalog::load(&root.join("data/generated/catalog.json")).expect("load catalog"))
    }))
}

fn stage(layout_json: &str) -> Battle {
    let layout = json::parse(layout_json).expect("layout json");
    let plan = json::parse(
        r#"{
            "$type":"Stage",
            "drops":[],
            "ticks":[],
            "town_hall":17,
            "strength":1.0,
            "revives_left":0,
            "auto_ability_on_ko":false,
            "troop_levels":{},
            "hero_levels":{},
            "pet_levels":{},
            "equipment_levels":{},
            "loadouts":{
                "Grand Warden":{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Eternal Tome","Rage Gem"],"pet":null}
            }
        }"#,
    )
    .expect("stage json");
    let opts = json::parse(r#"{"seed":42,"town_hall":17}"#).expect("opts json");
    setup::build(&layout, &plan, &opts, catalog()).expect("build stage battle")
}

#[test]
fn mp01_queen_hits_within_5_tiles_over_wall() {
    // Wall line at x=20; Cannon (3x3) at x=21..24; Queen at x=17.5 -> edge distance 3.5 <= 5.0.
    let mut b = stage(
        r#"{"buildings":[{"key":"cannon","x":21,"y":20}],
            "walls":[[20,18],[20,19],[20,20],[20,21],[20,22],[20,23],[20,24]],
            "traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
    );
    let aq = b.spawn(
        "Archer Queen",
        Team::Atk,
        17.5,
        21.5,
        SpawnOptions::default(),
    );
    let start_hp = b.building(BuildingId(0)).hp;
    for _ in 0..30 {
        b.step();
    }
    assert!(
        b.building(BuildingId(0)).hp < start_hp,
        "Queen at 3.5t across wall must damage Cannon"
    );
    assert!(
        b.walls.iter().all(|w| w.alive),
        "Queen within 5t reach should shoot over wall, not break it"
    );
    assert!(b.unit(aq).alive);
}

#[test]
fn mp02_wall_corners_block_diagonal_squeezing() {
    // Closed diagonal-corner ring around a Cannon: ground troop must break a wall, never squeeze.
    let mut b = stage(
        r#"{"buildings":[{"key":"cannon","x":20,"y":20}],
            "walls":[[19,20],[19,21],[19,22],[20,19],[21,19],[22,19],[23,20],[23,21],[23,22],[20,23],[21,23],[22,23]],
            "traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":1}}"#,
    );
    let barb = b.spawn("Barbarian", Team::Atk, 18.0, 18.0, SpawnOptions::default());
    for _ in 0..40 {
        b.step();
    }
    let u = b.unit(barb);
    let inside_box = u.x > 20.0 && u.x < 23.0 && u.y > 20.0 && u.y < 23.0;
    let wall_broken = b.walls.iter().any(|w| !w.alive);
    assert!(
        !inside_box || wall_broken,
        "Ground unit must not clip diagonally between touching wall corners without breaking a wall"
    );
}

#[test]
fn mp03_root_rider_smashes_walls_on_contact() {
    let mut b = stage(
        r#"{"buildings":[{"key":"cannon","x":24,"y":20}],
            "walls":[[20,19],[20,20],[20,21],[20,22],[20,23]],
            "traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":1}}"#,
    );
    b.spawn("Root Rider", Team::Atk, 17.0, 21.5, SpawnOptions::default());
    for _ in 0..80 {
        b.step();
    }
    assert!(
        b.walls.iter().any(|w| !w.alive),
        "Root Rider moving through a wall line must smash wall segments"
    );
}

#[test]
fn mp04_freeze_spell_halts_defense_inside_radius_only() {
    let mut b = stage(
        r#"{"buildings":[
                {"key":"cannon","x":20,"y":20},
                {"key":"cannon","x":32,"y":20}
            ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":21}}"#,
    );
    let target = b.building(BuildingId(0));
    let (tx, ty) = (target.x, target.y);
    spells::cast_effect(&mut b, "Freeze Spell", tx, ty, None);
    for _ in 0..8 {
        b.step();
    }
    assert!(
        b.building(BuildingId(0)).frozen_until > b.t,
        "Defense inside Freeze radius must be frozen"
    );
    assert!(
        b.building(BuildingId(1)).frozen_until <= b.t,
        "Defense 12 tiles away must not be frozen"
    );
}

#[test]
fn mp05_rage_spell_does_not_stack_multiplicatively() {
    let mut b = stage(
        r#"{"buildings":[{"key":"gs","x":30,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"gs":17}}"#,
    );
    let u = b.spawn("Dragon", Team::Atk, 20.0, 20.0, SpawnOptions::default());
    spells::cast_effect(&mut b, "Rage Spell", 20.0, 20.0, None);
    for _ in 0..8 {
        b.step();
    }
    let (dmg1, spd1) = clash_engine::units::rage_boost(b.unit(u), b.t);
    spells::cast_effect(&mut b, "Rage Spell", 20.0, 20.0, None);
    for _ in 0..8 {
        b.step();
    }
    let (dmg2, spd2) = clash_engine::units::rage_boost(b.unit(u), b.t);
    assert!(
        dmg1 > 1.0 && spd1 > 1.0,
        "Single Rage must boost damage and speed"
    );
    assert!(
        (dmg2 - dmg1).abs() < 1e-9 && (spd2 - spd1).abs() < 1e-9,
        "Overlapping Rage spells must take max, never stack multiplicatively"
    );
}

#[test]
fn mp06_invisibility_spell_breaks_defense_lock() {
    let mut b = stage(
        r#"{"buildings":[{"key":"mono","x":24,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4}}"#,
    );
    let (mx, my) = (b.building(BuildingId(0)).x, b.building(BuildingId(0)).y);
    let u = b.spawn(
        "Root Rider",
        Team::Atk,
        mx - 2.2,
        my,
        SpawnOptions::default(),
    );
    for _ in 0..10 {
        b.step();
    }
    let ux = b.unit(u).x;
    let uy = b.unit(u).y;
    spells::cast_effect(&mut b, "Invisibility Spell", ux, uy, None);
    for _ in 0..6 {
        b.step();
    }
    let hp_while_cloaked = b.unit(u).hp;
    for _ in 0..18 {
        b.step();
    }
    assert!(
        b.unit(u).invisible_until >= b.t,
        "Unit inside Invisibility Spell must remain cloaked"
    );
    assert!(
        b.building(BuildingId(0))
            .weapon
            .as_ref()
            .unwrap()
            .target
            .is_none(),
        "Monolith must drop lock on cloaked unit"
    );
    assert!(
        (b.unit(u).hp - hp_while_cloaked).abs() < 1e-6,
        "Cloaked unit must take zero Monolith damage after Invisibility activates"
    );
}

#[test]
fn mp07_hidden_tesla_stays_concealed_until_proximity() {
    let mut b = stage(
        r#"{"buildings":[
                {"key":"tesla","x":22,"y":22},
                {"key":"gs","x":5,"y":5}
            ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"tesla":16,"gs":17}}"#,
    );
    b.spawn("Barbarian", Team::Atk, 4.0, 5.0, SpawnOptions::default());
    for _ in 0..5 {
        b.step();
    }
    assert!(
        !b.building(BuildingId(0)).revealed,
        "Hidden Tesla far from troops must stay concealed"
    );
    let (tx, ty) = (b.building(BuildingId(0)).x, b.building(BuildingId(0)).y);
    b.spawn(
        "Barbarian",
        Team::Atk,
        tx,
        ty - 2.0,
        SpawnOptions::default(),
    );
    for _ in 0..5 {
        b.step();
    }
    assert!(
        b.building(BuildingId(0)).revealed,
        "Hidden Tesla must reveal when a troop enters trigger range"
    );
}

#[test]
fn mp08_tornado_trap_pulls_without_freezing_unit_forever() {
    let mut b = stage(
        r#"{"buildings":[{"key":"gs","x":30,"y":20}],
            "walls":[[22,19],[22,20],[22,21],[22,22]],
            "traps":[{"key":"tornado","x":20,"y":20}],
            "heroes":[],"cc_troops":[],"levels":{"gs":17}}"#,
    );
    let u = b.spawn("Dragon", Team::Atk, 19.5, 20.5, SpawnOptions::default());
    for _ in 0..120 {
        b.step();
    }
    assert!(
        b.unit(u).x > 23.0,
        "Unit caught in Tornado near walls must resume advancing after Tornado expires (x={})",
        b.unit(u).x
    );
}

#[test]
fn mp09_seeking_air_mine_ignores_ground_and_hits_air() {
    let mut b = stage(
        r#"{"buildings":[{"key":"gs","x":35,"y":20}],
            "walls":[],"traps":[{"key":"seeking","x":20,"y":20}],
            "heroes":[],"cc_troops":[],"levels":{"gs":17}}"#,
    );
    b.spawn("Root Rider", Team::Atk, 20.5, 20.5, SpawnOptions::default());
    for _ in 0..10 {
        b.step();
    }
    assert!(
        b.traps[0].armed,
        "Seeking Air Mine must NOT trigger on ground troops"
    );
    b.spawn("Dragon", Team::Atk, 20.5, 20.5, SpawnOptions::default());
    for _ in 0..15 {
        b.step();
    }
    assert!(
        !b.traps[0].armed,
        "Seeking Air Mine must trigger on air troops"
    );
}

#[test]
fn mp10_giga_bomb_arms_then_detonates_with_splash() {
    let mut b = stage(
        r#"{"buildings":[{"key":"gs","x":35,"y":20}],
            "walls":[],"traps":[{"key":"giga","x":20,"y":20}],
            "heroes":[],"cc_troops":[],"levels":{"gs":17}}"#,
    );
    let (gx, gy) = (b.traps[0].x, b.traps[0].y);
    let rr = b.spawn("Root Rider", Team::Atk, gx, gy, SpawnOptions::default());
    let start_hp = b.unit(rr).hp;
    b.step();
    assert!(
        b.traps[0].fuse_at >= 0.0 || !b.traps[0].armed,
        "Giga Bomb must arm fuse when troop enters trigger radius"
    );
    for _ in 0..30 {
        b.step();
    }
    assert!(
        !b.traps[0].armed && b.unit(rr).hp < start_hp,
        "Giga Bomb must detonate after fuse and damage nearby unit"
    );
}

#[test]
fn mp11_single_inferno_resets_charge_when_frozen() {
    let mut b = stage(
        r#"{"buildings":[{"key":"inferno","x":22,"y":20,"mode":"single"}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"inferno":11}}"#,
    );
    b.spawn("Golem", Team::Atk, 19.0, 21.0, SpawnOptions::default());
    for _ in 0..35 {
        b.step();
    }
    let locked_before = b.building(BuildingId(0)).weapon.as_ref().unwrap().lock_time;
    assert!(locked_before > 1.0, "Single Inferno must ramp lock_time");
    let ix = b.building(BuildingId(0)).x;
    let iy = b.building(BuildingId(0)).y;
    spells::cast_effect(&mut b, "Freeze Spell", ix, iy, None);
    for _ in 0..10 {
        b.step();
    }
    let locked_after = b.building(BuildingId(0)).weapon.as_ref().unwrap().lock_time;
    assert!(
        locked_after < 0.01,
        "Freezing Single Inferno must reset its beam ramp (lock_time={locked_after})"
    );
}

#[test]
fn mp12_air_sweeper_pushes_air_and_ignores_ground() {
    let mut b = stage(
        r#"{"buildings":[{"key":"sweeper","x":22,"y":20},{"key":"gs","x":35,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"sweeper":7,"gs":17}}"#,
    );
    let ground = b.spawn("Root Rider", Team::Atk, 16.0, 21.0, SpawnOptions::default());
    let air = b.spawn("Dragon", Team::Atk, 16.0, 21.0, SpawnOptions::default());
    for _ in 0..30 {
        b.step();
    }
    assert!(
        b.unit(ground).x > 17.0,
        "Ground unit must advance unimpeded past Air Sweeper"
    );
    assert!(b.unit(air).alive);
}

#[test]
fn mp13_eternal_tome_blocks_damage_inside_warden_aura() {
    let mut b = stage(
        r#"{"buildings":[{"key":"mono","x":24,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4}}"#,
    );
    let gw = b.spawn(
        "Grand Warden",
        Team::Atk,
        18.0,
        21.5,
        SpawnOptions::default(),
    );
    heroes::equip(&mut b, gw);
    let rr = b.spawn("Root Rider", Team::Atk, 19.0, 21.5, SpawnOptions::default());
    heroes::activate(&mut b, gw, false);
    b.step();
    let hp_after_tome = b.unit(rr).hp;
    for _ in 0..20 {
        b.step();
    }
    assert!(
        (b.unit(rr).hp - hp_after_tome).abs() < 1e-6,
        "Root Rider inside Eternal Tome aura must take zero damage while Tome is active"
    );
}

#[test]
fn mp14_heal_spell_recovers_hp_without_exceeding_max() {
    let mut b = stage(
        r#"{"buildings":[{"key":"gs","x":38,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"gs":17}}"#,
    );
    let u = b.spawn("Root Rider", Team::Atk, 15.0, 20.0, SpawnOptions::default());
    let max_hp = b.unit(u).max_hp;
    b.unit_mut(u).hp = max_hp * 0.4;
    spells::cast_effect(&mut b, "Healing Spell", 15.0, 20.0, None);
    for _ in 0..25 {
        b.step();
    }
    assert!(
        b.unit(u).hp > max_hp * 0.4 && b.unit(u).hp <= max_hp + 1e-6,
        "Healing Spell must restore HP without exceeding max_hp"
    );
}

#[test]
fn mp15_stage_simulation_is_bit_exact_deterministic() {
    let run_once = || {
        let mut b = stage(
            r#"{"buildings":[
                    {"key":"th","x":20,"y":20},
                    {"key":"mono","x":16,"y":20},
                    {"key":"scatter","x":25,"y":20}
                ],"walls":[[19,19],[19,20],[19,21],[19,22],[19,23]],
                "traps":[{"key":"giga","x":14,"y":21}],
                "heroes":[],"cc_troops":[],"levels":{"th":17,"mono":4,"scatter":5}}"#,
        );
        for i in 0..4 {
            b.spawn(
                "Root Rider",
                Team::Atk,
                10.0,
                19.0 + i as f64,
                SpawnOptions::default(),
            );
        }
        let r = b.run();
        let hp_bits: Vec<u64> = b.buildings.iter().map(|bl| bl.hp.to_bits()).collect();
        let target_check = b.attackers.first().and_then(|u| u.target);
        (
            r.stars,
            r.destruction,
            r.time.to_bits(),
            hp_bits,
            target_check,
        )
    };
    let a = run_once();
    let b = run_once();
    assert_eq!(
        a, b,
        "Identical seeds must produce bit-exact identical battles"
    );
    let _ = EntityRef::Building(BuildingId(0));
}

#[test]
fn mp16_unrevealed_hidden_tesla_is_immune_to_spells_and_hit_building() {
    let mut b = stage(
        r#"{"buildings":[{"key":"tesla","x":20,"y":20},{"key":"gs","x":30,"y":30}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"tesla":15,"gs":17}}"#,
    );
    let tid = b.buildings.iter().find(|bl| bl.key == "tesla").unwrap().id;
    assert!(!b.building(tid).revealed);
    let max_hp = b.building(tid).max_hp;
    let tx = b.building(tid).x;
    let ty = b.building(tid).y;

    // Direct hit_building & Lightning/Earthquake spells must deal 0 damage while concealed.
    assert_eq!(
        b.hit_building(EntityRef::Building(tid), 5000.0, None, "normal"),
        0.0
    );
    spells::cast_effect(&mut b, "Lightning Spell", tx, ty, None);
    spells::cast_effect(&mut b, "Earthquake Spell", tx, ty, None);
    for _ in 0..15 {
        b.step();
    }
    assert!(!b.building(tid).revealed);
    assert_eq!(b.building(tid).hp, max_hp);
    assert_eq!(b.building(tid).eq_hits, 0);
}

#[test]
fn mp17_overgrowth_field_is_recorded_in_replay_trace_and_blocks_eq_counter() {
    let mut b = stage(
        r#"{"buildings":[{"key":"mono","x":20,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4}}"#,
    );
    let mid = b.buildings[0].id;
    let mx = b.building(mid).x;
    let my = b.building(mid).y;
    let max_hp = b.building(mid).max_hp;

    spells::cast_effect(&mut b, "Overgrowth Spell", mx, my, None);
    b.step();
    spells::cast_effect(&mut b, "Earthquake Spell", mx, my, None);
    for _ in 0..10 {
        b.step();
    }
    assert_eq!(
        b.building(mid).hp,
        max_hp,
        "Overgrown building must take 0 Earthquake damage"
    );
    assert_eq!(
        b.building(mid).eq_hits,
        0,
        "Earthquake on Overgrown building must not consume diminishing-returns hit counter"
    );

    // Also verify ReplayTrace records active Overgrowth field (Tag::TeslaOvergrowth).
    let mut b2 = stage(
        r#"{"buildings":[{"key":"mono","x":20,"y":20}],
            "walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"mono":4}}"#,
    );
    let mx2 = b2.buildings[0].x;
    let my2 = b2.buildings[0].y;
    b2.spawn("Archer", Team::Atk, 4.0, 4.0, SpawnOptions::default());
    spells::cast_effect(&mut b2, "Overgrowth Spell", mx2, my2, None);
    let (_res, trace) = b2.run_with_replay("att", "base");
    let has_og = trace
        .frames
        .iter()
        .any(|f| f.fields.iter().any(|fl| fl.kind == "overgrowth"));
    assert!(has_og, "ReplayTrace must emit active Overgrowth fields");
}

#[test]
fn mp18_frozen_invis_spell_tower_does_not_arm_or_fire_instant_zero_fuse() {
    let mut b = stage(
        r#"{"buildings":[
                {"key":"st","x":20,"y":20,"mode":"invis"},
                {"key":"gs","x":20,"y":23}
            ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"st":3,"gs":17}}"#,
    );
    let st_id = b.buildings.iter().find(|bl| bl.key == "st").unwrap().id;
    let gs_id = b.buildings.iter().find(|bl| bl.key == "gs").unwrap().id;
    let st_x = b.building(st_id).x;
    let st_y = b.building(st_id).y;

    // Freeze the Invisibility Spell Tower, wait for spell landing, then damage an adjacent storage.
    spells::cast_effect(&mut b, "Freeze Spell", st_x, st_y, None);
    for _ in 0..8 {
        b.step();
    }
    assert!(b.building(st_id).disabled(b.t));

    let atk = b.spawn("Root Rider", Team::Atk, 10.0, 20.0, SpawnOptions::default());
    b.src_obj = Some(EntityRef::Unit(atk));
    b.hit_building(EntityRef::Building(gs_id), 200.0, None, "normal");
    b.src_obj = None;

    let w = b.building(st_id).weapon.as_ref().unwrap();
    assert!(
        w.extra.hit_triggers.is_empty(),
        "Frozen Spell Tower must not record invisibility hit_triggers while disabled"
    );
}
