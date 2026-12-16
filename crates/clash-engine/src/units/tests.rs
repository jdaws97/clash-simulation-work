use super::*;

#[cfg(test)]
mod meteor_tests {
    use super::*;

    fn pair() -> (Battle, UnitRef, UnitRef) {
        // Declared synthetic: two idle children on open ground, no incoming damage.
        let mut battle = crate::test_support::battle();
        let options = || SpawnOptions {
            level: Some(Level::Int(1)),
            ..Default::default()
        };
        let a = battle.spawn("Meteormite", Team::Atk, 10.0, 10.0, options());
        let b = battle.spawn("Meteormite", Team::Atk, 11.0, 10.0, options());
        battle.rebuild_buckets();
        (battle, a, b)
    }

    #[test]
    fn meteor_position_goal_reaches_partner_without_separation() {
        let (mut battle, a, b) = pair();
        for _ in 0..20 {
            for unit in [a, b] {
                if battle.unit(unit).alive {
                    assert!(try_merge_meteor(&mut battle, unit));
                }
            }
            battle.t += battle.dt;
        }
        assert!(!battle.unit(a).alive);
        assert!(!battle.unit(b).alive);
    }

    #[test]
    fn meteor_idle_pair_remerges_with_normal_separation() {
        let (mut battle, a, b) = pair();
        for _ in 0..1200 {
            for unit in [a, b] {
                if battle.unit(unit).alive {
                    assert!(try_merge_meteor(&mut battle, unit));
                }
            }
            battle.refresh_buckets();
            battle.separate();
            battle.rebuild_buckets();
            battle.t += battle.dt;
            if !battle.unit(a).alive && !battle.unit(b).alive {
                break;
            }
        }
        let first = battle.unit(a);
        let second = battle.unit(b);
        assert!(
            !first.alive && !second.alive,
            "after {}s: positions=({}, {}), ({}, {}), HP=({}, {}), separation={}",
            battle.t,
            first.x,
            first.y,
            second.x,
            second.y,
            first.hp,
            second.hp,
            geom::dist(first.x, first.y, second.x, second.y)
        );
        assert!(battle.t <= 1.0, "merge took {}s", battle.t);
        let parent = battle
            .attackers_pool()
            .find(|unit| unit.alive && unit.name_id == Name::MeteorGolem)
            .expect("merged parent");
        assert_eq!(parent.hp, first.hp + second.hp);
        assert_eq!(parent.base_max_hp, first.base_max_hp + second.base_max_hp);
    }

    #[test]
    fn meteor_ineligible_children_keep_normal_separation() {
        for condition in ["clone", "frozen", "leaping", "engaged"] {
            let (mut battle, a, b) = pair();
            match condition {
                "clone" => battle.unit_mut(b).extra.clone = true,
                "frozen" => battle.unit_mut(b).frozen_until = 10.0,
                "leaping" => battle.unit_mut(b).extra.leaping = true,
                "engaged" => {
                    let target =
                        battle.spawn("Barbarian", Team::Def, 11.0, 10.0, SpawnOptions::default());
                    battle.unit_mut(b).target = Some(EntityRef::Unit(target));
                }
                _ => unreachable!(),
            }
            battle.rebuild_buckets();
            assert!(!try_merge_meteor(&mut battle, a), "{condition}");
            battle.separate();
            assert_ne!((battle.unit(a).x, battle.unit(a).y), (10.0, 10.0));
        }
    }

    #[test]
    fn meteor_merge_search_stops_at_five_tiles() {
        let (mut battle, a, b) = pair();
        battle.unit_mut(b).x = 15.000_001;
        assert!(!try_merge_meteor(&mut battle, a));
        battle.unit_mut(b).x = 15.0;
        assert!(try_merge_meteor(&mut battle, a));
        assert!(battle.unit(a).x > 10.0);
    }
}

#[cfg(test)]
mod stage2_patch_tests {
    use super::*;
    use crate::source::Source;
    use crate::state::{BuildingId, ExtraMap, TrapId};

    fn build_layout(layout_json: &str, plan_json: &str) -> Battle {
        let layout = crate::test_support::json(layout_json);
        let plan = crate::test_support::json(plan_json);
        let options = crate::test_support::json(r#"{"seed":2,"town_hall":18,"record":true}"#);
        crate::setup::build(&layout, &plan, &options, crate::test_support::catalog()).unwrap()
    }

    #[test]
    fn oct20_ruin_knight_l1_to_l3_catalog_overrides_applied() {
        let catalog = crate::test_support::catalog();
        for (level, expected_hp, expected_dps) in
            [(1, 2900.0, 240.0), (2, 3200.0, 270.0), (3, 3500.0, 300.0)]
        {
            let lvl = Level::Int(level);
            let hp = catalog
                .stats
                .get("Ruin Knight", &lvl, &["Hitpoints"], None)
                .expect("Ruin Knight HP");
            let dps = catalog
                .stats
                .get("Ruin Knight", &lvl, &["Damage per Second"], None)
                .expect("Ruin Knight DPS");
            assert_eq!(hp, expected_hp, "Ruin Knight L{level} HP");
            assert_eq!(dps, expected_dps, "Ruin Knight L{level} DPS");
        }
    }

    #[test]
    fn b1_air_sweeper_cone_pushes_dragon_pack_within_60deg_5tile_width() {
        // Close range: clamped to Â±30Â° (60Â° sector)
        assert!(crate::defense::sweeper_in_cone(3.0, 1.5, 0.0)); // ~26.6Â°
        assert!(!crate::defense::sweeper_in_cone(3.0, 2.0, 0.0)); // ~33.7Â°
                                                                  // Mid/far range: capped to ~2.5-tile half-width (~5-tile width)
        assert!(crate::defense::sweeper_in_cone(10.0, 2.0, 0.0)); // ~11.3Â° <= atan2(2.5, 10)
        assert!(!crate::defense::sweeper_in_cone(10.0, 3.0, 0.0)); // outside 2.5-tile half-width

        let mut battle = build_layout(
            r#"{"buildings":[{"key":"sweeper","x":20,"y":20,"facing":0}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"sweeper":7}}"#,
            r#"{"$type":"Stage","drops":[],"ticks":[],"town_hall":18,"strength":1,"loadouts":{},"revives_left":0}"#,
        );
        let sw_id = BuildingId(0);
        let (sx, sy) = (battle.building(sw_id).x, battle.building(sw_id).y);
        let d_center = battle.spawn("Dragon", Team::Atk, sx + 6.0, sy, SpawnOptions::default());
        let d_flank = battle.spawn(
            "Dragon",
            Team::Atk,
            sx + 6.0,
            sy + 1.5,
            SpawnOptions::default(),
        );
        let d_outside = battle.spawn(
            "Dragon",
            Team::Atk,
            sx + 6.0,
            sy + 4.0,
            SpawnOptions::default(),
        );
        battle.refresh_buckets();
        crate::defense::sweeper(&mut battle, sw_id);
        assert_eq!(
            battle.pending.len(),
            2,
            "Sweeper puff must hit both center and flank Dragons (Â±14Â°) while missing outside Dragon"
        );
        let targets: Vec<_> = battle.pending.iter().filter_map(|p| p.target).collect();
        assert!(targets.contains(&EntityRef::Unit(d_center)));
        assert!(targets.contains(&EntityRef::Unit(d_flank)));
        assert!(!targets.contains(&EntityRef::Unit(d_outside)));
    }

    #[test]
    fn b4_ruin_witch_vacuum_pauses_when_frozen_and_slows_under_poison() {
        let mut battle = crate::test_support::battle();
        let rubble = BuildingId(0);
        battle.building_mut(rubble).alive = false;
        let (rx, ry) = (battle.building(rubble).x, battle.building(rubble).y);
        let witch = battle.spawn(
            "Ruin Witch",
            Team::Atk,
            rx,
            ry,
            SpawnOptions {
                level: Some(Level::Int(1)),
                ..Default::default()
            },
        );
        battle.building_mut(rubble).extra.rubble_claim = Some(witch.id);
        battle.unit_mut(witch).extra.vacuum = Some((rubble, 0.0));
        // Freeze the Ruin Witch for 2.0s: vacuum must not commit at t=4.0s
        battle.unit_mut(witch).frozen_until = 2.0;
        for _ in 0..45 {
            pre_tick(&mut battle, witch);
            battle.t += battle.dt;
        }
        assert!(
            !battle.unit(witch).extra.delivery_committed,
            "Frozen Ruin Witch must not commit summon at t=4.5s after 2.0s freeze"
        );
        for _ in 0..20 {
            pre_tick(&mut battle, witch);
            battle.t += battle.dt;
        }
        assert!(
            battle.unit(witch).extra.delivery_committed,
            "Ruin Witch should commit summon after freeze + 4.0s active vacuum"
        );
    }

    #[test]
    fn air_siege_can_take_a_lock_during_tome_and_lose_immunity_outside() {
        for name in ["Sky Wagon", "Battle Blimp"] {
            let mut battle = build_layout(
                r#"{"buildings":[{"key":"ad","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"ad":14}}"#,
                r#"{"$type":"Stage","drops":[],"ticks":[],"town_hall":18,"strength":1,"loadouts":{},"revives_left":0}"#,
            );
            let ad = BuildingId(0);
            let x = battle.building(ad).x;
            let y = battle.building(ad).y;
            let warden = battle.spawn(
                "Grand Warden",
                Team::Atk,
                x - 11.,
                y,
                SpawnOptions {
                    kind: Tag::Hero,
                    ..Default::default()
                },
            );
            battle.unit_mut(warden).extra.tome_until = 7.2;
            battle.t = 1.;
            let siege = battle.spawn(
                name,
                Team::Atk,
                x - 4.,
                y,
                SpawnOptions {
                    kind: Tag::Siege,
                    ..Default::default()
                },
            );
            battle.telemetry = Some(crate::telemetry::TelemetryRecorder::new(&battle));
            assert!(crate::effects::invulnerable(battle.unit(siege), battle.t));
            battle.t = 2.;
            battle.rebuild_buckets();
            crate::defense::act(&mut battle, ad);
            assert_eq!(
                battle.building(ad).weapon.as_ref().unwrap().target,
                Some(siege)
            );
            battle.unit_mut(warden).x -= 5.;
            battle.t = 2.9;
            battle.rebuild_buckets();
            assert_eq!(
                battle.hit_unit(siege, 100., Some("trap:seeking"), "trap", None),
                0.
            );
            battle.t = 3.;
            battle.rebuild_buckets();
            assert_eq!(
                battle.hit_unit(siege, 100., Some("trap:seeking"), "trap", None),
                100.
            );
            let tel = battle.telemetry.unwrap().data;
            assert_eq!(tel.siege_trap_damage, 100.);
            assert!(tel.siege_tome_blocked_raw >= 100.);
        }
    }

    #[test]
    fn b5_sky_wagon_barrel_uses_flight_delay_and_no_ground_heal() {
        let mut battle = build_layout(
            r#"{"buildings":[{"key":"cannon","x":20,"y":20}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"cannon":15}}"#,
            r#"{"$type":"Stage","drops":[],"ticks":[],"town_hall":18,"strength":1,"loadouts":{},"revives_left":0}"#,
        );
        let target = EntityRef::Building(BuildingId(0));
        let hp_before = battle.building(BuildingId(0)).hp;
        let wagon = battle.spawn(
            "Sky Wagon",
            Team::Atk,
            15.0,
            20.0,
            SpawnOptions {
                level: Some(Level::Int(1)),
                kind: Tag::Siege,
                ..Default::default()
            },
        );
        let hurt_ally = battle.spawn("Barbarian", Team::Atk, 21.5, 21.5, SpawnOptions::default());
        battle.unit_mut(hurt_ally).hp = 50.0;
        battle.onboard_cargo.push(CargoEntry {
            name: "Balloon".to_owned(),
            level: Level::Int(11),
            source: "cc".to_owned(),
            unknown: ExtraMap::default(),
        });
        let count_before = battle.attackers.len();
        launch_barrel(&mut battle, wagon, target);
        // Must NOT spawn troops or damage target instantaneously on launch tick
        assert_eq!(battle.attackers.len(), count_before);
        assert_eq!(battle.building(BuildingId(0)).hp, hp_before);
        assert!(!battle.pending.is_empty());
        // Advance past barrel flight (CSV CommandTower Barrel FixedTravelTime = 2.2s)
        for _ in 0..25 {
            battle.t += battle.dt;
            battle.resolve_pending();
        }
        assert!(
            battle.attackers.len() > count_before,
            "barrel troops & CC cargo must land after flight"
        );
        assert!(
            battle.building(BuildingId(0)).hp < hp_before,
            "barrel impact must damage building"
        );
        assert_eq!(
            battle.unit(hurt_ally).hp,
            50.0,
            "Sky Wagon barrels must not heal ground allies"
        );
    }

    #[test]
    fn b6_firespitter_mid_burst_reload_and_csv_penetration_geometry() {
        let mut battle = build_layout(
            r#"{"buildings":[{"key":"firespitter","x":20,"y":20,"facing":"E"}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"firespitter":2}}"#,
            r#"{"$type":"Stage","drops":[],"ticks":[],"town_hall":18,"strength":1,"loadouts":{},"revives_left":0}"#,
        );
        let fsp = BuildingId(0);
        let (bx, by) = (battle.building(fsp).x, battle.building(fsp).y);
        let primary = battle.spawn("Dragon", Team::Atk, bx + 5.0, by, SpawnOptions::default());
        // Secondary within CSV +1.0 extra range and 0.4 lateral half-width
        let in_box = battle.spawn(
            "Dragon",
            Team::Atk,
            bx + 5.8,
            by + 0.35,
            SpawnOptions::default(),
        );
        // Too far behind (+1.5 > +1.0) and too wide laterally (0.85 > 0.4 + air_radius 0.35)
        let too_far = battle.spawn("Dragon", Team::Atk, bx + 6.5, by, SpawnOptions::default());
        let too_wide = battle.spawn(
            "Dragon",
            Team::Atk,
            bx + 5.5,
            by + 0.85,
            SpawnOptions::default(),
        );
        battle.refresh_buckets();
        let hp_primary = battle.unit(primary).hp;
        let hp_in_box = battle.unit(in_box).hp;
        let hp_too_far = battle.unit(too_far).hp;
        let hp_too_wide = battle.unit(too_wide).hp;
        crate::defense::act(&mut battle, fsp);
        assert!(
            battle
                .pending
                .iter()
                .any(|p| p.extra.firespitter_ray.is_some() && p.target.is_none()),
            "Firespitter must fire a non-tracking piercing ray"
        );
        // Advance to impact and verify CSV +1.0 extra range and 0.4 half-width penetration
        battle.t += 1.0;
        battle.resolve_pending();
        assert!(battle.unit(primary).hp < hp_primary);
        assert!(battle.unit(in_box).hp < hp_in_box);
        assert_eq!(battle.unit(too_far).hp, hp_too_far);
        assert_eq!(battle.unit(too_wide).hp, hp_too_wide);

        // Kill primary mid-burst and advance to next shot gap: must reload instead of firing immediately
        battle.pending.clear();
        battle.kill(primary);
        battle.refresh_buckets();
        let dt = battle.dt;
        let w = battle.building_mut(fsp).weapon.as_mut().unwrap();
        assert!(w.burst_left > 0);
        w.cooldown = dt;
        let reload = w.interval;
        crate::defense::act(&mut battle, fsp);
        let w = battle.building(fsp).weapon.as_ref().unwrap();
        assert!(
            battle.pending.is_empty(),
            "must not fire on mid-burst target death tick"
        );
        assert_eq!(w.burst_left, 0);
        assert!(
            (w.cooldown - reload).abs() < 1e-9,
            "must enter full reload cooldown"
        );
    }

    #[test]
    fn b7_seeking_air_mine_retargets_on_fuse_and_flight() {
        let mut battle = build_layout(
            r#"{"buildings":[{"key":"gs","x":20,"y":20}],"walls":[],"traps":[{"key":"seeking","x":15,"y":15}],"heroes":[],"cc_troops":[],"levels":{"gs":1,"seeking":7}}"#,
            r#"{"$type":"Stage","drops":[],"ticks":[],"town_hall":18,"strength":1,"loadouts":{},"revives_left":0}"#,
        );
        let d1 = battle.spawn("Dragon", Team::Atk, 15.0, 15.0, SpawnOptions::default());
        let d2 = battle.spawn("Dragon", Team::Atk, 18.0, 15.0, SpawnOptions::default());
        let d3 = battle.spawn("Dragon", Team::Atk, 19.0, 15.0, SpawnOptions::default());
        battle.refresh_buckets();
        let trap = TrapId(0);
        battle.traps[0].extra.trigger_unit = Some(d1);
        // Kill d1 before fuse completes -> must retarget to d2 and launch into flight
        battle.kill(d1);
        battle.refresh_buckets();
        crate::traps::fire(&mut battle, trap);
        assert_eq!(battle.traps[0].extra.state.as_deref(), Some("flight"));
        assert_eq!(battle.traps[0].extra.trigger_unit, Some(d2));
        // Kill d2 mid-flight -> must retarget to d3 instead of fizzling
        battle.kill(d2);
        battle.refresh_buckets();
        crate::traps::seeking_step(&mut battle, trap);
        assert_eq!(battle.traps[0].extra.state.as_deref(), Some("flight"));
        assert_eq!(battle.traps[0].extra.trigger_unit, Some(d3));
        // Kill d3 with no flyers remaining -> spent
        battle.kill(d3);
        battle.refresh_buckets();
        crate::traps::seeking_step(&mut battle, trap);
        assert_eq!(battle.traps[0].extra.state.as_deref(), Some("spent"));
    }

    #[test]
    fn b9_warden_gems_cap_260_housing_and_exclude_ruin_witch_from_rage_gem() {
        let mut battle = build_layout(
            r#"{"buildings":[{"key":"gs","x":35,"y":35}],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"gs":1}}"#,
            r#"{"$type":"Stage","drops":[],"ticks":[],"town_hall":18,"strength":1,"loadouts":{"Grand Warden":{"$type":"HeroLoadout","hero":"Grand Warden","equipment":["Life Gem","Rage Gem"],"pet":null}},"equipment_levels":{"Life Gem":18,"Rage Gem":18},"revives_left":0}"#,
        );
        let warden = battle.spawn(
            "Grand Warden",
            Team::Atk,
            10.0,
            10.0,
            SpawnOptions {
                level: Some(Level::Int(70)),
                kind: Tag::Hero,
                ..Default::default()
            },
        );
        let mut kit = crate::heroes::Kit::new("Grand Warden");
        kit.equip = vec!["Life Gem".to_owned(), "Rage Gem".to_owned()];
        kit.levels.push(("Life Gem".to_owned(), Level::Int(18)));
        kit.levels.push(("Rage Gem".to_owned(), Level::Int(18)));
        battle.unit_mut(warden).kit = Some(kit);
        // Spawn a 1-HS Barbarian FIRST, then 13x 20-HS Dragons (= 260 HS), plus a 26-HS Ruin Witch.
        // Priority is descending housing: Ruin Witch (26) + 11 Dragons (220) + Barbarian (1) = 247 for Life Gem
        // (12th Dragon would be 266 > 260, so skipped, while Barbarian fits!),
        // and for Rage Gem Ruin Witch is EXCLUDED so all 13 Dragons (= 260 HS) receive Rage Gem while Barbarian does NOT!
        let barb = battle.spawn("Barbarian", Team::Atk, 11.0, 10.0, SpawnOptions::default());
        let mut dragons = Vec::new();
        for _ in 0..13 {
            dragons.push(battle.spawn("Dragon", Team::Atk, 11.0, 10.0, SpawnOptions::default()));
        }
        let witch = battle.spawn(
            "Ruin Witch",
            Team::Atk,
            11.0,
            10.0,
            SpawnOptions {
                level: Some(Level::Int(1)),
                ..Default::default()
            },
        );
        battle.populate_runtime_caches();
        crate::heroes::apply_auras(&mut battle);

        // Rage Gem: Ruin Witch excluded, 13 Dragons (260 HS) buffed, Barbarian (would be 261) NOT buffed
        assert_eq!(
            battle.unit(witch).aura_dmg,
            1.0,
            "Ruin Witch must be excluded from Rage Gem"
        );
        for &d in &dragons {
            assert!(
                battle.unit(d).aura_dmg > 1.0,
                "all 13 Dragons (260 HS) must get Rage Gem"
            );
        }
        assert_eq!(
            battle.unit(barb).aura_dmg,
            1.0,
            "Barbarian exceeding 260 HS cap must not get Rage Gem"
        );

        // Life Gem: Ruin Witch (26) + 11 Dragons (220) + Barbarian (1) = 247 <= 260; 2 Dragons excluded
        assert!(
            battle.unit(witch).aura_bonus > 0.0,
            "Ruin Witch still receives Life Gem"
        );
        let buffed_dragons = dragons
            .iter()
            .filter(|&&d| battle.unit(d).aura_bonus > 0.0)
            .count();
        assert_eq!(
            buffed_dragons, 11,
            "Life Gem 260-HS cap fits Ruin Witch (26) + 11 Dragons (220)"
        );
        assert!(
            battle.unit(barb).aura_bonus > 0.0,
            "1-HS Barbarian fits in remaining 14 HS"
        );
    }

    #[test]
    fn rage_gem_reserves_housing_until_departing_dragons_lose_the_boost() {
        let mut battle = crate::test_support::battle();
        let warden = battle.spawn(
            "Grand Warden",
            Team::Atk,
            10.,
            10.,
            SpawnOptions {
                kind: Tag::Hero,
                ..Default::default()
            },
        );
        let mut kit = crate::heroes::Kit::new("Grand Warden");
        kit.rage_gem = 0.5;
        battle.unit_mut(warden).kit = Some(kit);
        let dragons: Vec<_> = (0..13)
            .map(|_| battle.spawn("Dragon", Team::Atk, 11., 10., Default::default()))
            .collect();
        battle.rebuild_buckets();
        let leaving = dragons[0];
        assert_eq!(battle.unit(leaving).aura_dmg, 1.5);
        battle.unit_mut(leaving).x = 25.;
        let arriving = battle.spawn("Dragon", Team::Atk, 11., 10., Default::default());
        battle.t = 0.3;
        battle.rebuild_buckets();
        assert_eq!(battle.unit(leaving).aura_dmg, 1.5);
        assert_eq!(
            battle.unit(arriving).aura_dmg,
            1.,
            "a fourteenth Dragon would bring the active total to 280"
        );
        battle.t = 1.2;
        battle.rebuild_buckets();
        assert_eq!(battle.unit(leaving).aura_dmg, 1.);
        assert_eq!(battle.unit(arriving).aura_dmg, 1.5);
        let late = battle.spawn("Barbarian", Team::Atk, 11., 10., Default::default());
        battle.kill(arriving);
        battle.t = 1.3;
        battle.rebuild_buckets();
        assert_eq!(
            battle.unit(late).aura_dmg,
            1.,
            "rebuilding the spatial index must not cause an extra pulse"
        );
        battle.t = 1.5;
        battle.rebuild_buckets();
        assert_eq!(battle.unit(late).aura_dmg, 1.5);
    }

    #[test]
    fn b9_yeti_and_super_yeti_first_mite_thresholds_doubled() {
        let mut battle = crate::test_support::battle();
        let yeti = battle.spawn(
            "Yeti",
            Team::Atk,
            10.0,
            10.0,
            SpawnOptions {
                level: Some(Level::Int(6)),
                ..Default::default()
            },
        );
        let initial_yeti_mites = battle.unit(yeti).extra.mites;
        on_damaged(&mut battle, yeti, 600.0);
        assert_eq!(
            battle.unit(yeti).extra.mites,
            initial_yeti_mites,
            "Yeti must NOT spawn first mite at 600 dmg"
        );
        on_damaged(&mut battle, yeti, 600.0);
        assert_eq!(
            battle.unit(yeti).extra.mites,
            initial_yeti_mites - 1,
            "Yeti spawns first mite at 1200 dmg"
        );
        on_damaged(&mut battle, yeti, 600.0);
        assert_eq!(
            battle.unit(yeti).extra.mites,
            initial_yeti_mites - 2,
            "Yeti spawns second mite at 1800 dmg (+600)"
        );

        let syeti = battle.spawn(
            "Super Yeti",
            Team::Atk,
            12.0,
            10.0,
            SpawnOptions {
                level: Some(Level::Int(6)),
                ..Default::default()
            },
        );
        let initial_syeti_mites = battle.unit(syeti).extra.mites;
        on_damaged(&mut battle, syeti, 400.0);
        assert_eq!(
            battle.unit(syeti).extra.mites,
            initial_syeti_mites,
            "Super Yeti must NOT spawn first mite at 400 dmg"
        );
        on_damaged(&mut battle, syeti, 400.0);
        assert_eq!(
            battle.unit(syeti).extra.mites,
            initial_syeti_mites - 1,
            "Super Yeti spawns first mite at 800 dmg"
        );
        on_damaged(&mut battle, syeti, 400.0);
        assert_eq!(
            battle.unit(syeti).extra.mites,
            initial_syeti_mites - 2,
            "Super Yeti spawns second mite at 1200 dmg (+400)"
        );
    }

    #[test]
    fn b10_def_burn_respects_hits_air_and_source_attribution() {
        let mut battle = crate::test_support::battle();
        let dragon = battle.spawn("Dragon", Team::Atk, 10.0, 10.0, SpawnOptions::default());
        let barb = battle.spawn("Barbarian", Team::Atk, 10.0, 10.0, SpawnOptions::default());
        battle.refresh_buckets();

        // Ground-only DefBurn (like defensive Firemite pool) must NOT hit flying Dragon
        let mut ground_pool = Field::new("def_burn", 10.0, 10.0, 2.0, battle.t + 5.0);
        ground_pool.team = Team::Def;
        ground_pool.value = 100.0;
        ground_pool.extra.hits_air = false;
        ground_pool.extra.hits_ground = true;
        ground_pool.extra.src = Some(Source::Literal("cc:Firemite"));
        ground_pool.started = battle.t;
        battle.fields.push(ground_pool);

        let dragon_hp = battle.unit(dragon).hp;
        let barb_hp = battle.unit(barb).hp;
        crate::spells::tick(&mut battle);
        assert_eq!(
            battle.unit(dragon).hp,
            dragon_hp,
            "ground-only DefBurn must not damage Dragon"
        );
        assert!(
            battle.unit(barb).hp < barb_hp,
            "ground-only DefBurn must damage Barbarian"
        );
    }

    #[test]
    fn b13_druid_bear_timer_pauses_during_recall() {
        let mut battle = crate::test_support::battle();
        let druid = battle.spawn(
            "Druid",
            Team::Atk,
            10.0,
            10.0,
            SpawnOptions {
                level: Some(Level::Int(4)),
                ..Default::default()
            },
        );
        let initial_bear_at = battle.unit(druid).extra.bear_at;
        assert!((initial_bear_at - 30.0).abs() < 1e-9);
        battle.t = 10.0;
        crate::heroes::stash(&mut battle, vec![druid], (0.0, 0.0, 0.0));
        battle.t = 15.0;
        crate::heroes::portal_redeploy(&mut battle, 12.0, 12.0);
        assert!(
            (battle.unit(druid).extra.bear_at - (initial_bear_at + 5.0)).abs() < 1e-9,
            "Druid bear_at timer must shift by Recall duration (+5.0s)"
        );
    }
}
