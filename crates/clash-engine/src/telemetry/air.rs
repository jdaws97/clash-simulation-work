//! Per-battle accounting enabled only by the air investigation. Damage to walls,
//! damage to defending troops, and building overkill never enter building_hp.
use crate::labels::{Name, Tag};
use crate::state::BuildingId;
use crate::state::{Battle, EntityRef, Team, UnitRef};
use std::collections::BTreeMap;

#[derive(Default, Clone, Debug)]
pub struct AirCombat {
    pub building_hp: BTreeMap<String, f64>,
    pub ad_hp: BTreeMap<String, f64>,
    pub opening_hp: BTreeMap<String, f64>,
    pub building_excess: f64,
    pub defense_excess: f64,
    pub missed_direct: f64,
    pub direct_resolved_raw: f64,
    pub main_incoming: BTreeMap<String, f64>,
    pub main_tome_raw: f64,
    pub cadence: BTreeMap<String, Cadence>,
    last_shot: BTreeMap<usize, (f64, EntityRef)>,
}

#[derive(Default, Clone, Debug)]
pub struct Cadence {
    pub shots: usize,
    pub repeats: usize,
    pub repeat_seconds: f64,
    pub fastest: Option<f64>,
    pub base_interval: f64,
    pub min_base_hit: f64,
    pub max_base_hit: f64,
}

impl AirCombat {
    pub(crate) fn building_hit(b: &mut Battle, id: BuildingId, amount: f64) {
        if b.telemetry.as_ref().is_none_or(|r| r.air.is_none()) {
            return;
        }
        let hp = b.building(id).hp;
        let ad = b.building(id).key == "ad";
        let label = match b.src_obj {
            Some(EntityRef::Unit(r)) if r.team == Team::Atk => {
                let u = b.unit(r);
                if u.extra.clone {
                    format!("clone/{}", u.name)
                } else {
                    match (&b.effect, u.name_id) {
                        (Tag::Death, Name::DragonDuke) => "Dragon Duke / Fire Heart".into(),
                        (_, Name::DragonDuke) if u.dash.is_some() => {
                            "Dragon Duke / Rocket Backpack".into()
                        }
                        (Tag::Ability, Name::ArcherQueen) => "Archer Queen / ability".into(),
                        (Tag::Ability, Name::MinionPrince) => "Minion Prince / ability".into(),
                        (Tag::Meteor, _) => format!("{} / meteor", u.name),
                        _ => u.name.clone(),
                    }
                }
            }
            _ => format!("effect/{}", b.effect.as_str()),
        };
        let air = b.telemetry.as_mut().unwrap().air.as_mut().unwrap();
        let applied = amount.min(hp.max(0.));
        if ad {
            *air.ad_hp.entry(label.clone()).or_default() += applied;
        }
        if b.t < 20. {
            *air.opening_hp.entry(label.clone()).or_default() += applied;
        }
        *air.building_hp.entry(label).or_default() += applied;
        air.building_excess += amount - applied;
    }

    pub(crate) fn strike(b: &mut Battle, r: UnitRef, target: EntityRef) {
        if r.team != Team::Atk || b.telemetry.as_ref().is_none_or(|tel| tel.air.is_none()) {
            return;
        }
        let u = b.unit(r);
        if u.extra.clone || !matches!(u.name_id, Name::Dragon | Name::DragonRider) {
            return;
        }
        let (name, interval, damage) = (u.name.clone(), u.interval, u.dmg);
        let air = b.telemetry.as_mut().unwrap().air.as_mut().unwrap();
        let c = air.cadence.entry(name).or_default();
        c.min_base_hit = if c.shots == 0 {
            damage
        } else {
            c.min_base_hit.min(damage)
        };
        c.max_base_hit = c.max_base_hit.max(damage);
        c.shots += 1;
        c.base_interval = interval;
        if let Some((last, old)) = air.last_shot.insert(r.id.0, (b.t, target)) {
            if old == target {
                let delta = b.t - last;
                c.repeats += 1;
                c.repeat_seconds += delta;
                c.fastest = Some(c.fastest.map_or(delta, |d| d.min(delta)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{telemetry::TelemetryRecorder, test_support};

    fn recording() -> Battle {
        let mut b = test_support::battle();
        let mut tel = TelemetryRecorder::new(&b);
        tel.air = Some(Box::default());
        b.telemetry = Some(tel);
        b
    }

    #[test]
    fn building_damage_caps_overkill_and_cadence_separates_attackers() {
        let mut b = recording();
        let a = b.spawn("Dragon", Team::Atk, 10., 10., Default::default());
        let other = b.spawn("Dragon", Team::Atk, 12., 12., Default::default());
        let id = BuildingId(0);
        let target = EntityRef::Building(id);
        b.building_mut(id).hp = 100.;
        b.src_obj = Some(EntityRef::Unit(a));
        AirCombat::strike(&mut b, a, target);
        AirCombat::strike(&mut b, other, target);
        b.t = 1.3;
        AirCombat::strike(&mut b, a, target);
        b.hit_building(target, 512.5, None, "normal");
        b.hit_building(target, 512.5, None, "normal");
        let air = b.telemetry.unwrap().air.unwrap();
        assert_eq!(air.building_hp["Dragon"], 100.);
        assert_eq!(air.opening_hp, air.building_hp);
        assert!(air.ad_hp.is_empty());
        assert_eq!(air.building_excess, 412.5);
        let c = &air.cadence["Dragon"];
        assert_eq!((c.shots, c.repeats, c.fastest), (3, 1, Some(1.3)));
    }

    #[test]
    fn fire_heart_belongs_to_duke_and_restores_outer_source() {
        let mut b = recording();
        let target = b.building(BuildingId(0));
        let (x, y) = (target.x, target.y);
        let duke = b.spawn("Dragon Duke", Team::Atk, x, y, Default::default());
        if b.unit(duke).kit.is_none() {
            crate::heroes::equip(&mut b, duke);
        }
        let outer = Some(EntityRef::Building(BuildingId(0)));
        b.src_obj = outer;
        b.t = 21.;
        b.kill(duke);
        assert_eq!(b.src_obj, outer);
        let air = b.telemetry.unwrap().air.unwrap();
        assert!(air.building_hp["Dragon Duke / Fire Heart"] > 0.);
        assert!(air.opening_hp.is_empty());
    }
}
