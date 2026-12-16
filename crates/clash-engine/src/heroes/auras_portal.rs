use super::*;

// heroes.py:1202-1229: recipient tails last one second after the final aura tick.
pub(super) fn moving_auras(battle: &mut Battle, warden: UnitRef, members: Option<&[UnitRef]>) {
    let t = battle.t;
    let unit = battle.unit(warden);
    let extra = &unit.extra;
    let (tome, torch, speed, reduction) = (
        extra.tome_until,
        extra.torch_until,
        extra.torch_speed,
        extra.torch_reduction,
    );
    if t >= tome && t >= torch {
        return;
    }
    let source = StatusSource::Unit(unit.id);
    let members = members.map_or_else(
        || battle.attackers_near(unit.x, unit.y, 9.0),
        |members| members.to_vec(),
    );
    for ally in members {
        let unit = battle.unit_mut(ally);
        if unit.name_id == Name::Totem {
            continue;
        }
        if t < tome {
            if let Some((_, until)) = unit.extra.tomes.iter_mut().find(|(key, _)| *key == source) {
                *until = t + 1.0;
            } else {
                unit.extra.tomes.push((source.clone(), t + 1.0));
            }
        }
        if t < torch && !matches!(unit.kind, Tag::Siege | Tag::SiegeIdle) {
            let speed = if unit.is_hero && ally != warden {
                speed / 2.0
            } else {
                speed
            };
            let value = (t + 1.0, speed, reduction);
            if let Some((_, old)) = unit
                .extra
                .torches
                .iter_mut()
                .find(|(key, _)| *key == source)
            {
                *old = value;
            } else {
                unit.extra.torches.push((source.clone(), value));
            }
        }
    }
}

// Clash of Titans balance changes cap both Warden gems. Rage Gem Aura
// has TimeBetweenHitsMS=300 and BoostTimeMS=1000 in the spell table.
pub(crate) const WARDEN_GEM_HOUSING_CAP: i64 = 260;
const RAGE_GEM_PULSE_S: f64 = 0.3;
const RAGE_GEM_DURATION_S: f64 = 1.0;

fn has_rage_from(unit: &Unit, source: &StatusSource, t: f64) -> bool {
    unit.extra
        .rage_auras
        .iter()
        .any(|(key, (until, _))| key == source && t < *until)
}

pub fn apply_auras(battle: &mut Battle) {
    if battle.aura_sources.is_empty() && !battle.has_crown && !battle.any_active_aura {
        return;
    }
    let t = battle.t;
    let mut combatants = std::mem::take(&mut battle.actor_scratch);
    combatants.clear();
    combatants.extend(
        battle
            .attackers_pool()
            .chain(battle.defenders_pool())
            .map(Unit::reference),
    );
    let mut dense = std::mem::take(&mut battle.aura_dense_scratch);
    let needed = battle.unit_indices.len();
    if dense.len() < needed {
        dense.resize(needed, (0.0, 0.0));
    }
    let mut still_active = false;
    for &reference in &combatants {
        let boost = if battle.has_crown {
            effects::crown_buff(battle, reference)
        } else {
            0.0
        };
        let unit = battle.unit_mut(reference);
        unit.aura_dmg = 1.0 + boost;
        if !unit.extra.rage_auras.is_empty() {
            for (_, (until, increase)) in &unit.extra.rage_auras {
                if t < *until {
                    unit.aura_dmg = unit.aura_dmg.max(1.0 + increase);
                    still_active = true;
                }
            }
        }
        if boost != 0.0 {
            dense[reference.id.0] = (boost, f64::INFINITY);
            still_active = true;
        } else {
            dense[reference.id.0] = (0.0, 0.0);
        }
    }
    let aura_source_count = battle.aura_sources.len();
    for source_index in 0..aura_source_count {
        let reference = battle.aura_sources[source_index];
        let unit = battle.unit(reference);
        if !unit.in_pool || !unit.alive {
            continue;
        }
        still_active = true;
        let (percentage, cap, rage, radius) = if unit.name_id == Name::ApprenticeWarden {
            (unit.cache.apprentice_aura_pct, f64::INFINITY, 0.0, 7.0)
        } else if Battle::is_defending_warden_statue(unit) {
            (
                unit.cache.defending_warden_aura_pct,
                unit.cache.defending_warden_aura_cap,
                0.0,
                9.0,
            )
        } else {
            moving_auras(battle, reference, None);
            let kit = battle.unit_mut(reference).kit.as_mut();
            let (percentage, cap, rage) = if let Some(kit) = kit {
                // Auras are evaluated before and after movement in the same tick.
                // Refresh Rage only on its own clock. Tome and Life are independent.
                let rage = if kit.rage_gem > 0.0 && t >= kit.next_rage_pulse {
                    kit.next_rage_pulse = crate::geom::round6(t + RAGE_GEM_PULSE_S);
                    kit.rage_gem
                } else {
                    0.0
                };
                (kit.life_gem_pct, kit.life_gem_cap, rage)
            } else {
                (0.0, 0.0, 0.0)
            };
            (percentage, cap, rage, 9.0)
        };
        if percentage == 0.0 && rage == 0.0 {
            continue;
        }
        let unit = battle.unit(reference);
        let is_warden = unit.name_id == Name::GrandWarden;
        let (x, y) = (unit.x, unit.y);
        let source_id = StatusSource::Unit(reference.id);
        let mut candidates: Vec<(i64, usize, UnitRef)> = Vec::new();
        if reference.team == Team::Atk && battle.buckets_initialized && !battle.buckets_dirty {
            for ally in battle.attackers_near_iter(x, y, radius) {
                if ally == reference {
                    continue;
                }
                let unit = battle.unit(ally);
                if !unit.alive
                    || unit.name_id == Name::Totem
                    || matches!(unit.kind, Tag::Siege | Tag::SiegeIdle)
                {
                    continue;
                }
                candidates.push((crate::traps::housing(unit), unit.id.0, ally));
            }
        } else {
            for &ally in &combatants {
                if ally.team != reference.team || ally == reference {
                    continue;
                }
                let unit = battle.unit(ally);
                if reference.team == Team::Def && !matches!(unit.kind, Tag::Hero | Tag::Cc) {
                    continue;
                }
                if !unit.alive
                    || unit.name_id == Name::Totem
                    || matches!(unit.kind, Tag::Siege | Tag::SiegeIdle)
                    || !crate::geom::within(unit.x, unit.y, x, y, radius)
                {
                    continue;
                }
                candidates.push((crate::traps::housing(unit), unit.id.0, ally));
            }
        }
        if is_warden && candidates.len() > 1 {
            candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        }
        if percentage != 0.0 {
            let mut used_housing = 0_i64;
            for &(housing, _, ally) in &candidates {
                if is_warden {
                    if used_housing + housing > WARDEN_GEM_HOUSING_CAP {
                        continue;
                    }
                    used_housing += housing;
                }
                let unit = battle.unit(ally);
                let slot = &mut dense[ally.id.0];
                if (percentage * unit.base_max_hp).min(cap)
                    > (slot.0 * unit.base_max_hp).min(slot.1)
                {
                    *slot = (percentage, cap);
                }
            }
        }
        if rage != 0.0 {
            // Preserve the remaining boost after exit. Reserve those slots until
            // expiry and refresh existing recipients without charging them twice.
            let mut used_housing: i64 = combatants
                .iter()
                .map(|&ally| battle.unit(ally))
                .filter(|u| u.alive && has_rage_from(u, &source_id, t))
                .map(crate::traps::housing)
                .sum();
            for &(housing, _, ally) in &candidates {
                let unit = battle.unit(ally);
                if unit.name_id == Name::RuinWitch {
                    continue;
                }
                if is_warden && !has_rage_from(unit, &source_id, t) {
                    if used_housing + housing > WARDEN_GEM_HOUSING_CAP {
                        continue;
                    }
                    used_housing += housing;
                }
                let increase = if unit.is_hero { rage / 2.0 } else { rage };
                if increase != 0.0 {
                    let unit = battle.unit_mut(ally);
                    let value = (crate::geom::round6(t + RAGE_GEM_DURATION_S), increase);
                    if let Some((_, old)) = unit
                        .extra
                        .rage_auras
                        .iter_mut()
                        .find(|(key, _)| *key == source_id)
                    {
                        *old = value;
                    } else {
                        unit.extra.rage_auras.push((source_id.clone(), value));
                    }
                    unit.aura_dmg = unit.aura_dmg.max(1.0 + increase);
                }
            }
        }
    }
    for &reference in &combatants {
        if battle.unit(reference).alive {
            let (percentage, cap) = dense[reference.id.0];
            let ally = battle.unit_mut(reference);
            let transferred = std::mem::take(&mut ally.extra.meteor_aura_transfer);
            if transferred && percentage != 0.0 {
                ally.aura_bonus = (ally.base_max_hp * percentage).min(cap);
                ally.max_hp = ally.base_max_hp + ally.aura_bonus;
            }
            effects::health_aura(ally, percentage, cap);
            if ally.aura_bonus != 0.0 {
                still_active = true;
            }
        }
    }
    battle.any_active_aura = still_active;
    combatants.clear();
    battle.actor_scratch = combatants;
    battle.aura_dense_scratch = dense;
}

// heroes.py:1826-1852: rooftop activation precedes Smasher's one-time enrage.
pub fn guardians_tick(battle: &mut Battle) {
    let Some(guardian) = battle.guardian.filter(|g| battle.unit(*g).alive) else {
        return;
    };
    let t = battle.t;
    let th_down = battle.th.is_some_and(|th| !battle.building(th).alive);
    let g = battle.unit(guardian);
    // local/research/usage/freeze-spell.md:20; frozen Guardians cannot activate.
    // https://supercell.com/en/games/clashofclans/blog/release-notes/the-sound-of-clash-update/
    if g.extra.waiting && t >= g.frozen_until {
        let trigger = g.extra.guardian_trigger.expect("Guardian trigger radius");
        let near = battle
            .attackers_near(g.x, g.y, trigger)
            .into_iter()
            .any(|attacker| {
                let a = battle.unit(attacker);
                a.name_id != Name::Totem && t >= a.invisible_until && !a.underground
            });
        if near || th_down {
            let delay = battle.params.guardian_activation_delay;
            let g = battle.unit_mut(guardian);
            g.extra.waiting = false;
            g.active_at = t + delay;
        }
    }
    let g = battle.unit(guardian);
    if g.spec.has_special(Special::Smasher) && th_down && !g.extra.enraged {
        let g = battle.unit_mut(guardian);
        g.extra.enraged = true;
        g.dmg *= 1.6;
        g.speed *= 1.6;
    }
}

// units.py:1024-1028: called at the Smasher branch of units::on_death.
// Keep this at that call site so nested deaths retain Python's field order.
// Integration: replace units.rs's Smasher TODO with heroes::guardian_death(battle, unit).
pub fn guardian_death(battle: &mut Battle, guardian: UnitRef) {
    let g = battle.unit(guardian);
    if g.team != Team::Def || !g.spec.has_special(Special::Smasher) {
        return;
    }
    let mut field = Field::new("def_rage", g.x, g.y, 5.0, battle.t + 18.0);
    field.team = Team::Def;
    field.value = 1.6;
    field.started = battle.t;
    battle.fields.push(field);
}

// units.py:2553-2578: called inside after_unit_hit's secondary source scope.
// Each pass queries the buckets anew: collateral deaths and prior nudges can
// change membership, and the primary victim's position stays live throughout.
// Integration: replace units.rs's Logger TODO with
// heroes::guardian_after_hit(battle, unit, target, damage).
pub fn guardian_after_hit(battle: &mut Battle, guardian: UnitRef, target: UnitRef, damage: f64) {
    let g = battle.unit(guardian);
    if !g.spec.has_special(Special::Logger) {
        return;
    }
    let travel = battle
        .catalog
        .stats
        .get(
            &g.name,
            g.level.as_ref().expect("Logger level"),
            &["Post-Hit Tile Range"],
            None,
        )
        .expect("Logger post-hit range");
    let raw = battle.catalog.stats.attrs(&g.name).at("raw");
    let push = stats::num(raw.at("Pushback Range"), None).expect("Logger pushback range");
    let victim = battle.unit(target);
    let (dx, dy) = (victim.x - g.x, victim.y - g.y);
    let distance = py_hypot(dx, dy);
    let distance = if distance == 0.0 { 1.0 } else { distance };
    let (dx, dy) = (dx / distance, dy / distance);
    let radius = travel + g.spec.splash;
    for other in battle.attackers_near(victim.x, victim.y, radius) {
        let v = battle.unit(other);
        if other == target || !v.alive || v.underground {
            continue;
        }
        let victim = battle.unit(target);
        let (px, py) = (v.x - victim.x, v.y - victim.y);
        let along = px * dx + py * dy;
        if 0.0 < along && along <= travel && (px * dy - py * dx).abs() <= 0.8 {
            battle.hit_unit(
                other,
                damage,
                None,
                "normal",
                Some(EntityRef::Unit(guardian)),
            );
        }
    }
    let victim = battle.unit(target);
    for other in battle.attackers_near(victim.x, victim.y, radius) {
        let v = battle.unit(other);
        let victim = battle.unit(target);
        let (px, py) = (v.x - victim.x, v.y - victim.y);
        if px * dx + py * dy >= -1.5
            && (px * dy - py * dx).abs() <= 1.5
            && v.name_id != Name::Totem
            && !matches!(v.kind, Tag::Siege | Tag::SiegeIdle)
        {
            battle.nudge(other, dx * push, dy * push);
            let v = battle.unit_mut(other);
            v.target = None;
            v.wall_target = None;
            units::reset_beam(v);
        }
    }
}

// Declared synthetic CLI fixtures for heroes.py:1806-1852 and
// units.py:839-864,1024-1028,2553-2578. No real-game calibration is implied.
// main.rs wires guardian-check to this entry point; exercise the real units
// callbacks so missing Smasher/Logger integration fails instead of passing.
pub fn guardian_check(catalog: std::sync::Arc<crate::catalog::Catalog>) -> Result<(), String> {
    use crate::json;
    use std::sync::Arc;

    let plan = json::parse(
        r#"{
        "$type": "Stage", "drops": [], "ticks": [], "town_hall": 18,
        "strength": 1.0, "loadouts": {}, "revives_left": 0
    }"#,
    )
    .map_err(|error| error.to_string())?;
    let fixture = |name: &str, level: i64, mode: &str, upgrading: &str| {
        let layout = json::parse(&format!(
            r#"{{
            "buildings": [{{"key": "th", "x": 20, "y": 20}}],
            "walls": [], "traps": [], "heroes": [], "cc_troops": [],
            "guardian": "{name}", "levels": {{"guardian": {level}}}
        }}"#
        ))
        .expect("synthetic Guardian layout");
        let options = json::parse(&format!(
            r#"{{
            "town_hall": 18, "battle_mode": "{mode}",
            "upgrading": [{upgrading}], "modifier": "legend1"
        }}"#
        ))
        .expect("synthetic Guardian options");
        crate::setup::build(&layout, &plan, &options, Arc::clone(&catalog))
            .expect("supported Guardian fixture")
    };
    let mut cases = 0;
    for name in ["Longshot", "Smasher", "Logger"] {
        for level in [0, 1, 2, 3, 4, 5] {
            let mut battle = fixture(name, level, "ranked", "");
            let guardian = battle.guardian.expect("TH18 Guardian");
            let th = battle.th.expect("fixture Town Hall");
            let expected_level = if level == 0 {
                catalog.stats.max_level(name, 18).expect("Guardian maximum")
            } else {
                level
            };
            let numbers = catalog.numbers(name, &Level::Int(expected_level));
            let g = battle.unit(guardian);
            assert_eq!(g.level, Some(Level::Int(expected_level)));
            assert_eq!(g.kind, Tag::Guardian);
            assert!(!g.is_hero);
            assert_eq!(g.home, Some((battle.building(th).x, battle.building(th).y)),);
            assert_eq!(g.y, battle.building(th).y + 1.0);
            assert_eq!(g.hp.to_bits(), (numbers.hp * 1.2).to_bits());
            assert_eq!(g.dmg.to_bits(), (numbers.dmg * 1.2).to_bits());
            assert!(battle.building(th).weapon.is_none());
            assert!(!battle.is_defense_target(th));
            assert_eq!(spells::poison_factors(g, 100.0, 0.5, 0.6), (0.0, 0.0, 0.0),);
            let (x, y) = (g.x, g.y);
            let (trigger, leash) = match name {
                "Longshot" => (19.0, 17.0),
                "Smasher" => (14.0, 12.0),
                "Logger" => (15.0, 14.0),
                _ => unreachable!(),
            };
            assert_eq!(g.extra.guardian_trigger, Some(trigger));
            assert_eq!(g.leash, leash);
            battle.t = 2.0;
            guardians_tick(&mut battle);
            assert!(battle.unit(guardian).extra.waiting);
            let intruder = battle.spawn(
                "Archer",
                Team::Atk,
                x + trigger + 0.25,
                y,
                SpawnOptions::default(),
            );
            battle.refresh_buckets();
            guardians_tick(&mut battle);
            assert!(battle.unit(guardian).extra.waiting);
            battle.unit_mut(intruder).x = x + trigger;
            battle.refresh_buckets();
            battle.unit_mut(intruder).invisible_until = 3.0;
            guardians_tick(&mut battle);
            assert!(battle.unit(guardian).extra.waiting);
            battle.unit_mut(intruder).invisible_until = 2.0;
            battle.unit_mut(intruder).underground = true;
            guardians_tick(&mut battle);
            assert!(battle.unit(guardian).extra.waiting);
            battle.unit_mut(intruder).underground = false;
            // A Totem cannot wake the Guardian, even on the trigger boundary.
            battle.unit_mut(intruder).name_id = Name::Totem;
            guardians_tick(&mut battle);
            assert!(battle.unit(guardian).extra.waiting);
            battle.unit_mut(intruder).name_id = Name::from_str("Archer");
            guardians_tick(&mut battle);
            let g = battle.unit(guardian);
            assert!(!g.extra.waiting);
            assert_eq!(g.active_at, 2.5);
            assert!(!g.targetable(&battle));
            assert_eq!(
                spells::poison_factors(g, 100.0, 0.5, 0.6),
                (30.0, 0.15, 0.18),
            );
            guardians_tick(&mut battle);
            assert_eq!(battle.unit(guardian).active_at, 2.5);
            battle.t = 2.5;
            assert!(battle.unit(guardian).targetable(&battle));
            cases += 1;

            // Town Hall destruction wakes a waiting Guardian with no attacker.
            let mut battle = fixture(name, level, "ranked", "");
            let guardian = battle.guardian.expect("TH18 Guardian");
            let th = battle.th.expect("fixture Town Hall");
            let (damage, speed) = (battle.unit(guardian).dmg, battle.unit(guardian).speed);
            battle.t = 4.0;
            battle.hit_building(EntityRef::Building(th), 1e9, None, "normal");
            guardians_tick(&mut battle);
            let g = battle.unit(guardian);
            assert!(!g.extra.waiting);
            assert_eq!(g.active_at, 4.5);
            let multiplier = if name == "Smasher" { 1.6 } else { 1.0 };
            assert_eq!(g.dmg.to_bits(), (damage * multiplier).to_bits());
            assert_eq!(g.speed.to_bits(), (speed * multiplier).to_bits());
            assert_eq!(g.extra.enraged, name == "Smasher");
            let (damage, speed) = (g.dmg, g.speed);
            guardians_tick(&mut battle);
            assert_eq!(battle.unit(guardian).dmg.to_bits(), damage.to_bits());
            assert_eq!(battle.unit(guardian).speed.to_bits(), speed.to_bits());
            battle.kill(guardian);
            if name == "Smasher" {
                let field = battle.fields.last().expect("Smasher death Rage callback");
                assert_eq!(field.kind, Tag::DefRage);
                assert_eq!(field.team, Team::Def);
                assert_eq!(field.radius, 5.0);
                assert_eq!(field.value, 1.6);
                assert_eq!(field.started, 4.0);
                assert_eq!(field.until, 22.0);
            } else if name == "Longshot" {
                let pending = battle.pending.last().expect("Longshot death bomb");
                assert_eq!(pending.at.to_bits(), (4.0_f64 + 0.2).to_bits());
                assert_eq!(pending.radius, 3.5);
                assert!(pending.hits_air && pending.hits_ground);
                assert_eq!(pending.team, Team::Atk);
                assert_eq!(pending.actor, Some(EntityRef::Unit(guardian)));
            }
            guardians_tick(&mut battle);
            cases += 1;
        }
        for upgrading in [r#""guardian""#, r#""th""#] {
            assert!(fixture(name, 1, "multiplayer", upgrading)
                .guardian
                .is_none());
            assert!(fixture(name, 1, "ranked", upgrading).guardian.is_some());
            cases += 2;
        }
    }
    for level in [1, 5] {
        let mut battle = fixture("Logger", level, "ranked", "");
        let guardian = battle.guardian.expect("Logger fixture");
        let g = battle.unit_mut(guardian);
        g.x = 10.0;
        g.y = 10.0;
        let target = battle.spawn("Giant", Team::Atk, 21.5, 10.0, SpawnOptions::default());
        let tail = battle.spawn("Giant", Team::Atk, 27.0, 10.0, SpawnOptions::default());
        let buried = battle.spawn("Giant", Team::Atk, 23.5, 10.5, SpawnOptions::default());
        battle.unit_mut(buried).underground = true;
        let siege = battle.spawn(
            "Giant",
            Team::Atk,
            23.5,
            10.0,
            SpawnOptions {
                kind: Tag::Siege,
                ..Default::default()
            },
        );
        let behind = battle.spawn("Giant", Team::Atk, 20.0, 10.0, SpawnOptions::default());
        let tail_hp = battle.unit(tail).hp;
        let buried_hp = battle.unit(buried).hp;
        let siege_hp = battle.unit(siege).hp;
        for other in [target, buried] {
            let v = battle.unit_mut(other);
            v.target = Some(EntityRef::Unit(guardian));
            v.extra.beam_target = Some(EntityRef::Unit(guardian));
            v.extra.beam_time = Some(2.0);
            v.extra.beam_tick = Some(0.0);
        }
        battle.refresh_buckets();
        units::after_unit_hit(&mut battle, guardian, target, 10.0, true);
        let tail_damage = if level == 5 { 10.0 } else { 0.0 };
        assert_eq!(battle.unit(tail).hp, tail_hp - tail_damage);
        assert_eq!(battle.unit(buried).hp, buried_hp);
        assert_eq!(battle.unit(siege).hp, siege_hp - 10.0);
        assert_eq!(battle.unit(siege).x, 23.5);
        assert_eq!(battle.unit(target).x, 23.0);
        assert_eq!(battle.unit(tail).x, 28.5);
        assert_eq!(battle.unit(buried).x, 25.0);
        for other in [target, buried] {
            let v = battle.unit(other);
            assert!(v.target.is_none() && v.wall_target.is_none());
            assert!(v.extra.beam_target.is_none());
            assert!(v.extra.beam_time.is_none() && v.extra.beam_tick.is_none());
        }
        // This bucket visits the primary first. Its push moves the origin,
        // leaving the trailing unit outside the second pass's -1.5 bound.
        assert_eq!(battle.unit(behind).x, 20.0);
        cases += 1;
    }
    println!("guardian-check: {cases} declared synthetic fixtures passed");
    Ok(())
}

// heroes.py:1532-1571: Lavaloon bombs share troop damage and attack modifiers.
pub fn summon_tick(battle: &mut Battle, unit: UnitRef) -> bool {
    if battle.unit(unit).name_id != Name::Lavaloon {
        return false;
    }
    if !battle.unit(unit).can_act(battle.t) || battle.t < battle.unit(unit).extra.pushed_until {
        return true;
    }
    let mut target = battle.unit(unit).target;
    let defenses_gone = !battle
        .buildings
        .iter()
        .any(|building| building.alive && battle.is_defense_target(building.id))
        && battle.defending_warden_statue(unit).is_none();
    let angry = battle.t < battle.unit(unit).extra.angry_until;
    match target {
        Some(EntityRef::Unit(foe)) => {
            if !battle.unit(foe).targetable(battle) || !defenses_gone || angry {
                target = None;
            }
        }
        Some(EntityRef::Building(id)) if !battle.building_targetable(id) => target = None,
        _ => {}
    }
    if defenses_gone
        && !angry
        && !matches!(target, Some(EntityRef::Unit(_)))
        && battle.t >= battle.unit(unit).extra.next_engage
    {
        battle.unit_mut(unit).extra.next_engage = battle.t + 0.5;
        if battle.t < battle.unit(unit).aware_until || battle.ally_under_attack(unit) {
            if let Some(foe) = battle.nearest_defender(unit, 7.0, false) {
                target = Some(EntityRef::Unit(foe));
                battle.unit_mut(unit).target_kind = Some(Tag::Unit);
            }
        }
    }
    if target.is_none() {
        let (chosen, kind) = battle.choose_target(unit);
        target = chosen;
        battle.unit_mut(unit).target_kind = kind;
    }
    battle.unit_mut(unit).target = target;
    let mut interval = units::attack_interval(battle, unit);
    let u = battle.unit(unit);
    if battle.t < u.extra.haste_attack_until {
        interval /= u.extra.haste_attack;
    }
    interval /= 0.05_f64.max(effects::slow_mult(u, battle.t, false));
    let due = u.extra.bomb_next.unwrap_or(u.spawned_at + interval);
    if battle.t >= due {
        let (rage, _) = units::rage_boost(u, battle.t);
        let damage = u.dmg * rage.max(u.aura_dmg).max(u.extra.bell_damage);
        let (x, y) = (u.x, u.y);
        units::area_hit(battle, unit, x, y, 1.8, damage, true, None);
        let u = battle.unit(unit);
        battle.spawn(
            "Lavaloon Pup",
            unit.team,
            u.x,
            u.y,
            SpawnOptions {
                level: u.level.clone(),
                kind: Tag::Summon,
                owner: Some(unit),
                group: u.group.clone(),
                ..Default::default()
            },
        );
        let next = battle.t + interval;
        battle.unit_mut(unit).extra.bomb_next = Some(next);
    }
    let u = battle.unit(unit);
    if let Some(target) = target {
        if distance(battle, target, u.x, u.y) > u.range {
            battle.move_towards(unit, target, None);
        }
    }
    true
}

// heroes.py:1390-1425: children precede the delayed death bomb.
pub fn summon_death(battle: &mut Battle, unit: UnitRef) {
    let u = battle.unit(unit);
    if u.name_id != Name::Lavaloon {
        return;
    }
    let count = battle
        .catalog
        .stats
        .get(
            "Lavaloon",
            u.level.as_ref().expect("Lavaloon level"),
            &["Lavaloon Pups Spawned (After Death)"],
            None,
        )
        .expect("Lavaloon death count") as usize;
    // heroes.py:1730-1746: draw one radius per pup, in evenly spaced order.
    let row = battle
        .catalog
        .game_data("characters", "GW Equipment Lavaloon", u.level.as_ref());
    let spawn_distance = game_required_int(row, "SecondarySpawnDist") as f64 / 100.0;
    let spawn_offset = game_int(row, "SecondarySpawnOffset", 0) as f64 / 100.0;
    let randomize_distance = row
        .get("RandomizeSecSpawnDist")
        .and_then(crate::json::Json::opt_str)
        == Some("TRUE");
    for index in 0..count {
        let angle = 2.0 * std::f64::consts::PI * index as f64 / count.max(1) as f64;
        let mut radius = spawn_distance;
        if randomize_distance {
            radius *= battle.rng.as_mut().expect("battle rng").random();
        }
        radius += spawn_offset;
        let u = battle.unit(unit);
        battle.spawn(
            "Lavaloon Pup",
            unit.team,
            u.x + radius * crate::geom::py_cos(angle),
            u.y + radius * crate::geom::py_sin(angle),
            SpawnOptions {
                level: u.level.clone(),
                kind: Tag::Summon,
                owner: Some(unit),
                group: u.group.clone(),
                ..Default::default()
            },
        );
    }
    let u = battle.unit(unit);
    let damage = battle
        .catalog
        .stats
        .get(
            "Lavaloon",
            u.level.as_ref().expect("Lavaloon level"),
            &["Damage when Destroyed"],
            None,
        )
        .expect("Lavaloon death damage");
    let mut pending = Pending::new(
        battle.t + 0.416,
        u.x,
        u.y,
        2.0,
        damage,
        false,
        true,
        &u.name,
    );
    pending.team = if unit.team == Team::Atk {
        Team::Def
    } else {
        Team::Atk
    };
    pending.extra.buildings = if unit.team == Team::Atk { damage } else { 0.0 };
    pending.actor = Some(EntityRef::Unit(unit));
    pending.effect = Some(Tag::Death);
    battle.add_pending(pending);
}

// heroes.py:1428-1432.
pub(super) fn invisible(unit: &mut Unit, until: f64) {
    unit.invisible_until = unit.invisible_until.max(until);
    unit.extra.equipment_invisible_until = unit.extra.equipment_invisible_until.max(until);
    unit.extra.paused_timers.equipment_invisible_until = true;
}

// heroes.py:1435-1449: also preprocessed in the exported catalog.
pub fn summon_spec(name: &str, mut specification: UnitSpec) -> UnitSpec {
    match name {
        "Henchman" | "Booger" => specification.walls = Tag::Fly,
        "Lavaloon" => specification.prefer = Tag::AirDefense,
        "Frostmite" => {
            specification.prefer = Tag::Defense;
            specification.walls = Tag::Ignore;
            specification.engages_units = false;
        }
        _ => {}
    }
    specification
}

// heroes.py:1452-1470: new members receive active moving Warden auras.
pub fn new_member(battle: &mut Battle, reference: UnitRef) {
    let unit = battle.unit_mut(reference);
    match unit.name.as_str() {
        "Frostmite" => unit.housing = 1,
        "Booger" => unit.housing = 4,
        _ => {}
    }
    battle.insert_into_bucket(reference);
    let unit = battle.unit(reference);
    let wardens: Vec<_> = battle
        .attackers_pool()
        .filter(|warden| {
            warden.alive
                && warden.name_id == Name::GrandWarden
                && dist(warden.x, warden.y, unit.x, unit.y) <= 9.0
        })
        .map(Unit::reference)
        .collect();
    for warden in wardens {
        moving_auras(battle, warden, Some(&[reference]));
    }
}

pub fn pet_passives(battle: &mut Battle, unit: UnitRef) {
    pets::passives(battle, unit);
}
pub fn act_pet(battle: &mut Battle, unit: UnitRef) {
    pets::act(battle, unit);
}

// heroes.py:1477-1508: stable hero/housing/spawn-time selection, excluding free pets.
pub(super) fn portal(battle: &mut Battle, hero: UnitRef, level: &Level) {
    let name = "Portal Pendant";
    let radius = col(battle, name, level, &["portal tile radius"], 0.0);
    let mut capacity = col(battle, name, level, &["recall capacity"], 0.0);
    let unit = battle.unit(hero);
    let mut candidates = battle.attackers_near(unit.x, unit.y, radius);
    candidates.retain(|reference| {
        let unit = battle.unit(*reference);
        *reference != hero
            && unit.name_id != Name::Totem
            && !matches!(unit.kind, Tag::Siege | Tag::SiegeIdle)
            && !free_pet(battle, *reference)
    });
    candidates.sort_by(|first, second| {
        let first = battle.unit(*first);
        let second = battle.unit(*second);
        (!first.is_hero, -spells::interaction_housing(first))
            .cmp(&(!second.is_hero, -spells::interaction_housing(second)))
            .then_with(|| {
                first
                    .spawned_at
                    .partial_cmp(&second.spawned_at)
                    .expect("spawn time")
            })
    });
    let mut taken = vec![hero];
    for candidate in candidates {
        let housing = spells::interaction_housing(battle.unit(candidate)) as f64;
        if housing <= capacity {
            capacity -= housing;
            taken.push(candidate);
        }
    }
    let heal = col(battle, name, level, &["healing on redeploy"], 0.0) / 100.0;
    let duration = col(battle, name, level, &["haste on redeploy"], 0.0);
    let speed = battle
        .catalog
        .stats
        .attrs(name)
        .at("raw")
        .get("Redeploy Speed Increase")
        .and_then(|value| stats::num(value, Some(56.0)))
        .unwrap_or(56.0)
        / 8.0;
    stash(battle, taken, (heal, duration, speed));
}

// heroes.py:1237-1245: these pets travel free with their paired hero.
pub fn free_pet(battle: &Battle, reference: UnitRef) -> bool {
    let u = battle.unit(reference);
    u.kind == Tag::Pet
        && (u.extra.egg
            || u.attached(battle)
            || u.name_id == Name::Sneezy && u.owner.is_some_and(|owner| battle.unit(owner).alive))
}

// heroes.py:1248-1268: Recall and Portal Pendant share the same stash path.
pub fn stash(battle: &mut Battle, mut taken: Vec<UnitRef>, bonuses: (f64, f64, f64)) {
    for reference in taken.clone() {
        // local/research/usage/rocket-backpack.md; cached Rocket_Backpack.txt:
        // https://clashofclans.fandom.com/wiki/Rocket_Backpack
        // The transported pet accompanies a mid-flight Recall for free.
        let transported = battle
            .unit(reference)
            .dash
            .as_ref()
            .and_then(|dash| dash.pet);
        if battle.unit(reference).dash.is_some() {
            end_dash(battle, reference);
        }
        if let Some(pet) = battle.unit(reference).pet {
            if battle.unit(pet).alive
                && (Some(pet) == transported || free_pet(battle, pet))
                && !taken.contains(&pet)
            {
                taken.push(pet);
            }
        }
    }
    let t = battle.t;
    for reference in taken {
        let u = battle.unit_mut(reference);
        if u.extra.recalled.is_some() {
            continue;
        }
        let is_atk_rc = reference.team == Team::Atk && u.name_id == Name::RoyalChampion;
        u.extra.recalled = Some(t);
        u.extra.portal = Some(bonuses);
        u.alive = false;
        if reference.team == Team::Atk {
            battle.buckets_dirty = true;
        }
        if is_atk_rc {
            if let Some(tel) = &mut battle.telemetry {
                tel.on_rc_recall_or_death(t);
            }
        }
        battle
            .portal_stash
            .push(Value::Ref(EntityRef::Unit(reference)));
    }
    battle.portal_ready_at = t;
}

// heroes.py:1429-1488: only explicitly named timers pause during Recall.
fn resume_timers(unit: &mut Unit, now: f64) {
    let recalled = unit
        .extra
        .recalled
        .take()
        .expect("recalled unit needs a recall time");
    let elapsed = now - recalled;
    let e = &mut unit.extra;
    for (present, deadline) in [
        (e.paused_timers.gauntlet_until, &mut e.gauntlet_until),
        (e.paused_timers.attack_lock_until, &mut e.attack_lock_until),
        (e.paused_timers.horse_until, &mut e.horse_until),
        (e.paused_timers.vial_until, &mut e.vial_until),
        (e.paused_timers.tome_until, &mut e.tome_until),
        (e.paused_timers.torch_until, &mut e.torch_until),
        (
            e.paused_timers.haste_attack_until,
            &mut e.haste_attack_until,
        ),
        (e.paused_timers.angry_until, &mut e.angry_until),
        // heroes.py:1419-1421: Angry Jelly's attachment clock pauses in Recall.
        (e.paused_timers.brainwash_until, &mut e.brainwash_until),
    ] {
        if present {
            *deadline += elapsed;
        }
    }
    if let Some(until) = &mut e.boots_next {
        *until += elapsed;
    }
    if unit.name_id == Name::Druid && e.bear_at.is_finite() {
        e.bear_at += elapsed;
    }
    if e.clone || e.mirror_clone {
        e.expire_at += elapsed;
    }
    for (_, until) in &mut e.tomes {
        *until += elapsed;
    }
    for (_, (until, _, _)) in &mut e.torches {
        *until += elapsed;
    }
    for (_, until) in &mut e.revenge_cd {
        *until += elapsed;
    }
    for (source, (_, _, until)) in &mut e.rage_effects {
        if matches!(source, StatusSource::Name(name) if name == "Rage Vial" || name == "Barbarian Puppet")
        {
            *until += elapsed;
        }
    }
    for (source, (_, until)) in &mut e.haste_effects {
        if matches!(source, StatusSource::Name(name) if name == "Haste Vial" || name == "Portal Pendant")
        {
            *until += elapsed;
        }
    }
    if e.paused_timers.equipment_invisible_until {
        e.equipment_invisible_until += elapsed;
        unit.invisible_until = unit.invisible_until.max(e.equipment_invisible_until);
    }
    if e.paused_timers.phoenix_until {
        e.phoenix_until += elapsed;
        unit.invuln_until = unit.invuln_until.max(e.phoenix_until);
    }
    if let Some(kit) = &mut unit.kit {
        if kit.reduction_until != 0.0 {
            kit.reduction_until += elapsed;
        }
        if kit.heal_until != 0.0 {
            kit.heal_until += elapsed;
        }
        if kit.next_rage_pulse != 0.0 {
            kit.next_rage_pulse += elapsed;
        }
        if kit.next_meteor != 0.0 {
            kit.next_meteor += elapsed;
        }
        if let Some(until) = &mut kit.doomed_at {
            *until += elapsed;
            unit.invuln_until = *until;
        }
    }
}

// heroes.py:1314-1345: stable housing/time order, reuse existing unit identities.
pub fn portal_redeploy(battle: &mut Battle, x: f64, y: f64) {
    assert!(
        battle.can_deploy(x, y),
        "Portal redeployment requires a legal deployment tile"
    );
    let t = battle.t;
    let mut ordered: Vec<_> = battle.portal_units().collect();
    ordered.sort_by(|a, b| {
        let a = battle.unit(*a);
        let b = battle.unit(*b);
        (-spells::interaction_housing(a))
            .cmp(&(-spells::interaction_housing(b)))
            .then_with(|| a.spawned_at.total_cmp(&b.spawned_at))
    });
    let n = ordered.len();
    for reference in ordered {
        let u = battle.unit_mut(reference);
        resume_timers(u, t);
        if u.extra.mirror_clone && t >= u.extra.expire_at {
            u.hp = 0.0;
            continue;
        }
        let (heal, duration, speed) = u.extra.portal.take().expect("portal bonuses");
        u.x = x;
        u.y = y;
        u.alive = true;
        let was_in_pool = u.in_pool;
        u.in_pool = true;
        u.heal(heal * u.max_hp);
        if duration > 0.0 {
            crate::plans::set(
                &mut u.extra.haste_effects,
                StatusSource::Name("Portal Pendant".to_owned()),
                (speed, t + duration),
            );
        }
        u.target = None;
        u.wall_target = None;
        let clone = u.extra.clone;
        if !was_in_pool {
            battle.attacker_order.retain(|r| *r != reference);
            battle.attacker_order.push(reference);
        }
        if clone && !battle.clones.contains(&reference) {
            battle.clones.push(reference);
        }
    }
    battle.log_event(vec![
        round_decimal(t, 1).into(),
        "portal".into(),
        crate::trace::LogValue::Int(n as i64),
        round_decimal(x, 1).into(),
        round_decimal(y, 1).into(),
    ]);
    battle.portal_stash.clear();
    battle.rebuild_buckets();
}

#[cfg(test)]
mod air_opening_tests {
    use super::*;
    use crate::state::BuildingId;

    #[test]
    fn giant_arrow_doubles_only_against_air_defense_and_only_once() {
        for (key, expected) in [("ad", 0.), ("sweeper", 450.), ("st", 450.), ("gs", 450.)] {
            let mut b = crate::test_support::battle();
            let id = BuildingId(0);
            let target = b.building_mut(id);
            target.key = key.to_owned();
            target.hp = 1950.;
            let (x, y) = (target.x, target.y);
            let queen = b.spawn("Archer Queen", Team::Atk, x - 4., y, Default::default());
            line(
                &mut b,
                queen,
                Some(EntityRef::Building(id)),
                75.,
                0.5,
                1500.,
            );
            for tick in 1..=25 {
                b.t = tick as f64 * b.dt;
                b.resolve_pending();
            }
            assert_eq!(b.building(id).hp, expected, "{key}");
        }
    }

    fn trial(arrow: bool, backpack: bool) -> (f64, f64, f64, f64) {
        let mut b = crate::test_support::battle();
        b.params.arrow_building_damage = arrow;
        b.params.backpack_building_damage = backpack;
        let id = BuildingId(0);
        let target = b.building(id);
        let (x, y) = (target.x, target.y);
        b.building_mut(id).hp = 5000.;
        let queen = b.spawn("Archer Queen", Team::Atk, x - 4., y, Default::default());
        line(&mut b, queen, Some(EntityRef::Building(id)), 75., 1., 300.);
        b.t = 1.;
        b.resolve_pending();
        let after_arrow = b.building(id).hp;
        let duke = b.spawn("Dragon Duke", Team::Atk, x - 1., y, Default::default());
        start_dash(&mut b, duke, 500.);
        dash_step(&mut b, duke);
        let u = b.unit(duke);
        (after_arrow, b.building(id).hp, u.x, u.y)
    }

    #[test]
    fn opening_probes_isolate_structure_hits_and_preserve_dash_motion() {
        let (hp, remaining, x, y) = trial(true, true);
        assert_eq!((hp, remaining), (4700., 4200.));
        assert_eq!(trial(false, true), (5000., 4500., x, y));
        assert_eq!(trial(true, false), (4700., 4700., x, y));
        assert_eq!(trial(false, false), (5000., 5000., x, y));
    }
}
