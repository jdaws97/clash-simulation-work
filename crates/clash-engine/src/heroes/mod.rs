//! Ports heroes.py, including TH18 Guardians. setup.rs constructs defenders.

use std::cell::RefCell;
use std::rc::Rc;

use crate::battle::SpawnOptions;
use crate::catalog::{game_float, game_int, game_required_int, UnitSpec};
use crate::combat::{SplashBuildingsOptions, SplashUnitsOptions};
use crate::geom::{dist, py_hypot};
use crate::labels::{Name, Special, Specials, Tag};
use crate::state::*;
use crate::stats::{self, Level};
use crate::trace::round_decimal;
use crate::{effects, pets, spells, units};

#[derive(Clone, Debug)]
pub struct HeroLoadout {
    pub hero: String,
    pub equipment: Vec<String>,
    pub pet: Option<String>,
}

// heroes.py:33-64: retain every slot, with Python's initial values.
#[derive(Clone, Debug)]
pub struct Kit {
    pub hero: String,
    pub equip: Vec<String>,
    pub levels: Vec<(String, Level)>,
    pub pet_name: Option<String>,
    pub pet_level: Option<Level>,
    pub pet_unit: Option<UnitRef>,
    pub regen: f64,
    pub hp_recovery: f64,
    pub phoenix: bool,
    pub doomed_at: Option<f64>,
    pub spear_shots: i64,
    pub spear_bonus: f64,
    pub reduction_until: f64,
    pub reduction: f64,
    pub heal_until: f64,
    pub heal_rate: f64,
    pub next_meteor: f64,
    pub crown_stage: usize,
    pub vamp: f64,
    pub frozen_arrow: Option<(f64, f64)>,
    pub mono_arrow: Option<[f64; 3]>,
    pub life_gem_pct: f64,
    pub life_gem_cap: f64,
    pub rage_gem: f64,
    next_rage_pulse: f64,
    pub has_dark_crown: bool,
    pub crown_buffs: [f64; 3],
    pub electro_boots_dmg: f64,
    pub snake_cap: i64,
    pub snake_level: i64,
    pub revenge_range: f64,
    pub meteor_damage: f64,
    pub meteor_radius: f64,
    pub meteor_cooldown: f64,
}

impl Kit {
    pub fn new(hero: &str) -> Self {
        Self {
            hero: hero.to_owned(),
            equip: Vec::new(),
            levels: Vec::new(),
            pet_name: None,
            pet_level: None,
            pet_unit: None,
            regen: 0.0,
            hp_recovery: 0.0,
            phoenix: false,
            doomed_at: None,
            spear_shots: 0,
            spear_bonus: 0.0,
            reduction_until: 0.0,
            reduction: 0.0,
            heal_until: 0.0,
            heal_rate: 0.0,
            next_meteor: 0.0,
            crown_stage: 0,
            vamp: 0.0,
            frozen_arrow: None,
            mono_arrow: None,
            life_gem_pct: 0.0,
            life_gem_cap: 0.0,
            rage_gem: 0.0,
            next_rage_pulse: 0.0,
            has_dark_crown: false,
            crown_buffs: [0.0; 3],
            electro_boots_dmg: 0.0,
            snake_cap: 54,
            snake_level: 10,
            revenge_range: 0.0,
            meteor_damage: 0.0,
            meteor_radius: 0.0,
            meteor_cooldown: 0.0,
        }
    }

    pub fn populate_cache(&mut self, catalog: &crate::catalog::Catalog) {
        self.life_gem_pct = 0.0;
        self.life_gem_cap = 0.0;
        self.rage_gem = 0.0;
        self.has_dark_crown = false;
        self.crown_buffs = [0.0; 3];
        self.electro_boots_dmg = 0.0;
        self.snake_cap = 54;
        self.snake_level = 10;
        self.revenge_range = 0.0;
        self.meteor_damage = 0.0;
        self.meteor_radius = 0.0;
        self.meteor_cooldown = 0.0;
        if self.has("Meteor Staff") {
            let lv = self.lv("Meteor Staff").clone();
            self.meteor_radius = catalog.stats.attrs("Meteor Staff").at("radius").f64();
            self.meteor_damage = catalog
                .stats
                .get_fragments("Meteor Staff", &lv, &["damage per hit"], Some(0.0))
                .expect("numeric default");
            self.meteor_cooldown = catalog
                .stats
                .get_fragments("Meteor Staff", &lv, &["cooldown time"], Some(0.0))
                .expect("numeric default");
        }
        if self.has("Electro Boots") {
            let lv = self.lv("Electro Boots").clone();
            self.electro_boots_dmg = catalog
                .stats
                .get_fragments("Electro Boots", &lv, &["aura damage per hit"], Some(0.0))
                .expect("numeric default");
        }
        if self.has("Snake Bracelet") {
            let lv = self.lv("Snake Bracelet").clone();
            self.snake_cap = catalog
                .stats
                .get_fragments("Snake Bracelet", &lv, &["max summoned snakes"], Some(54.0))
                .expect("numeric default") as i64;
            self.snake_level = catalog
                .stats
                .get_fragments("Snake Bracelet", &lv, &["snake level"], Some(10.0))
                .expect("numeric default") as i64;
        }
        if self.has("Revenge Deck") {
            let lv = self.lv("Revenge Deck").clone();
            self.revenge_range = catalog
                .resolved
                .at("revenge_ranges")
                .at(&lv.to_string())
                .f64();
        }
        if self.has("Life Gem") {
            let lv = self.lv("Life Gem").clone();
            self.life_gem_pct = catalog
                .stats
                .get_fragments("Life Gem", &lv, &["% hp increase"], Some(0.0))
                .expect("numeric default")
                / 100.0;
            self.life_gem_cap = catalog
                .stats
                .get_fragments("Life Gem", &lv, &["max hp increase"], Some(0.0))
                .expect("numeric default");
        }
        if self.has("Rage Gem") {
            let lv = self.lv("Rage Gem").clone();
            self.rage_gem = catalog
                .stats
                .get_fragments("Rage Gem", &lv, &["% damage increase"], Some(0.0))
                .expect("numeric default")
                / 100.0;
        }
        if self.has("Dark Crown") {
            let lv = self.lv("Dark Crown").clone();
            self.has_dark_crown = true;
            self.crown_buffs = [
                catalog
                    .stats
                    .get_fragments("Dark Crown", &lv, &["first health & damage increase"], None)
                    .expect("Dark Crown stage buff")
                    / 100.0,
                catalog
                    .stats
                    .get_fragments(
                        "Dark Crown",
                        &lv,
                        &["second health & damage increase"],
                        None,
                    )
                    .expect("Dark Crown stage buff")
                    / 100.0,
                catalog
                    .stats
                    .get_fragments("Dark Crown", &lv, &["max health increase"], None)
                    .expect("Dark Crown stage buff")
                    / 100.0,
            ];
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.equip.iter().any(|equipment| equipment == name)
    }

    pub fn lv(&self, name: &str) -> &Level {
        let (_, level) = self
            .levels
            .iter()
            .find(|(equipment, _)| equipment == name)
            .expect("equipped item level");
        level
    }
}

#[derive(Clone, Debug)]
pub struct Dash {
    pub direction: (f64, f64),
    pub until: f64,
    pub end: (f64, f64),
    pub hit: Vec<EntityRef>,
    pub damage: f64,
    pub pet: Option<UnitRef>,
}

// heroes.py:28-30.
pub fn col(battle: &Battle, name: &str, level: &Level, fragments: &[&str], default: f64) -> f64 {
    battle
        .catalog
        .stats
        .get_fragments(name, level, fragments, Some(default))
        .expect("numeric default")
}

// heroes.py:574-578: use the same CSV range for scouting and activation.
pub fn spear_range(battle: &Battle) -> f64 {
    game_float(
        battle
            .catalog
            .game_data("special_abilities", "RocketSpears", None),
        "AttackRange",
    ) / 100.0
}

// heroes.py:1504-1518: the current target determines the forward arrow band.
pub fn arrow_geometry(
    battle: &Battle,
    hero: UnitRef,
    target: Option<EntityRef>,
) -> (f64, f64, f64, f64) {
    let u = battle.unit(hero);
    let (dx, dy) = target.map_or(u.extra.facing, |target| {
        let (x, y) = battle.entity_position(target);
        (x - u.x, y - u.y)
    });
    let distance = py_hypot(dx, dy);
    let distance = if distance == 0.0 { 1.0 } else { distance };
    let data = battle.catalog.game_data(
        "special_abilities",
        "ArcherQueenPierceProjectile",
        Some(&Level::Int(1)),
    );
    (
        dx / distance,
        dy / distance,
        distance + game_float(data, "PenetratingExtraRange") / 100.0,
        clash_layout::tactical::air_opening::ARROW_RADIUS,
    )
}

// heroes.py:1521-1540: center-facing dash, bounded by the world edge.
pub fn dash_geometry(battle: &Battle, x: f64, y: f64, facing: (f64, f64)) -> (f64, f64, f64, f64) {
    let world = battle.catalog.world as f64;
    let data = battle.catalog.game_data(
        "special_abilities",
        "DragonDukeDeadlyDashMapCenter",
        Some(&Level::Int(1)),
    );
    let (mut dx, mut dy) = (world / 2.0 - x, world / 2.0 - y);
    let mut distance = py_hypot(dx, dy);
    if distance == 0.0 {
        (dx, dy) = facing;
        distance = py_hypot(dx, dy);
        if distance == 0.0 {
            distance = 1.0;
        }
    }
    (dx, dy) = (dx / distance, dy / distance);
    let mut travel = game_float(data, "MovementOverrideDistance");
    for (position, direction) in [(x, dx), (y, dy)] {
        if direction > 0.0 {
            travel = travel.min((world - 0.5 - position) / direction);
        } else if direction < 0.0 {
            travel = travel.min((0.5 - position) / direction);
        }
    }
    (
        dx,
        dy,
        0.0_f64.max(travel),
        clash_layout::tactical::air_opening::BACKPACK_RADIUS,
    )
}

// heroes.py:153,575,623,864: equipment levels map to ability/spell levels.
fn equipment_ability_level(level: &Level) -> Level {
    let Level::Int(level) = level else {
        panic!("integer equipment level");
    };
    Level::Int(level.div_euclid(3) + 1)
}

pub fn default_loadout(battle: &Battle, hero: &str) -> Option<HeroLoadout> {
    if let Some(loadouts) = battle.catalog.setup.get("default_loadouts") {
        let loadout = loadouts.get(hero)?;
        let pet = match (hero, loadout.at("pet").opt_str()) {
            ("Royal Champion", Some("L.A.S.S.I")) => Some("Spirit Fox".to_owned()),
            ("Barbarian King", Some("Spirit Fox")) => Some("Frosty".to_owned()),
            (_, other) => other.map(str::to_owned),
        };
        return Some(HeroLoadout {
            hero: loadout.at("hero").str().to_owned(),
            equipment: loadout
                .at("equipment")
                .arr()
                .iter()
                .map(|v| v.str().to_owned())
                .collect(),
            pet,
        });
    }
    // Compatibility with catalogs exported before setup tables were added.
    let (equipment, pet) = match hero {
        "Archer Queen" => (["Giant Arrow", "Action Figure"], "Unicorn"),
        "Barbarian King" => (["Spiky Ball", "Earthquake Boots"], "Frosty"),
        "Grand Warden" => (["Eternal Tome", "Rage Gem"], "Electro Owl"),
        "Royal Champion" => (["Rocket Spear", "Electro Boots"], "Spirit Fox"),
        "Minion Prince" => (["Dark Orb", "Meteor Staff"], "Angry Jelly"),
        "Dragon Duke" => (["Rocket Backpack", "Fire Heart"], "Phoenix"),
        _ => return None,
    };
    Some(HeroLoadout {
        hero: hero.to_owned(),
        equipment: equipment.iter().map(|name| (*name).to_owned()).collect(),
        pet: Some(pet.to_owned()),
    })
}

// heroes.py:67-100: setup validation occurs before applying any equipment.
fn pet_level(
    battle: &Battle,
    hero: UnitRef,
    loadout: &HeroLoadout,
    town_hall: i64,
) -> Option<Level> {
    let name = loadout.pet.as_deref().filter(|name| !name.is_empty())?;
    let stats = &battle.catalog.stats;
    assert!(
        stats.registry.get(name).is_some() && stats.record(name).at("kind").str() == "pet",
        "{name} is not a pet"
    );
    let maximum = stats
        .max_level(name, town_hall)
        .unwrap_or_else(|| panic!("{name} is unavailable at Town Hall {town_hall}"));
    let level = battle
        .plan
        .pet_level(name)
        .cloned()
        .unwrap_or(Level::Int(maximum));
    assert!(
        matches!(&level, Level::Int(value) if 1 <= *value && *value <= maximum),
        "Illegal {name} level {level} at Town Hall {town_hall}"
    );
    let _ = stats.row(name, &level);
    let stashed = battle.portal_stash.iter().map(|value| match value {
        Value::Ref(EntityRef::Unit(unit)) => *unit,
        _ => panic!("Portal stash member must be a unit reference"),
    });
    for reference in battle.attackers_pool().map(Unit::reference).chain(stashed) {
        let unit = battle.unit(reference);
        if unit.reference() == hero {
            continue;
        }
        assert!(
            !unit
                .kit
                .as_ref()
                .is_some_and(|kit| kit.pet_name.as_deref() == Some(name)),
            "{name} is already assigned to {}",
            unit.name
        );
        assert!(
            !(unit.kind == Tag::Pet && unit.name == name && unit.owner != Some(hero)),
            "{name} is already assigned to another Hero"
        );
    }
    assert!(battle.unit(hero).pet.is_none(), "hero already has a pet");
    Some(level)
}

// heroes.py:103-182: equip is called after strength, before league scaling.
pub fn equip(battle: &mut Battle, hero: UnitRef) {
    let name = battle.unit(hero).name.clone();
    let Some(mut loadout) = battle
        .plan
        .loadout(&name)
        .cloned()
        .or_else(|| default_loadout(battle, &name))
    else {
        return;
    };
    // heroes.py:108-126: validate every slot before applying any boosts.
    assert_eq!(
        loadout.hero, name,
        "Loadout for {} cannot be applied to {name}",
        loadout.hero
    );
    assert!(
        loadout.equipment.len() <= 2,
        "{name} can equip at most 2 equipment items"
    );
    let mut equipped = Vec::new();
    for equipment in &loadout.equipment {
        assert!(
            !equipped.contains(&equipment),
            "Duplicate equipment for {name}: {equipment}"
        );
        equipped.push(equipment);
        let stats = &battle.catalog.stats;
        assert!(
            stats.registry.get(equipment).is_some()
                && stats.record(equipment).at("kind").str() == "equipment",
            "{equipment} is not hero equipment"
        );
        let owner = stats
            .attrs(equipment)
            .get("raw")
            .and_then(|raw| raw.get("User"))
            .and_then(crate::json::Json::opt_str);
        assert!(
            owner == Some(name.as_str()),
            "{equipment} belongs to {owner:?}, not {name}"
        );
    }
    let th = battle.plan.town_hall();
    if loadout.pet.as_deref().is_some_and(|pet| {
        !pet.is_empty()
            && battle.catalog.stats.registry.get(pet).is_some()
            && battle.catalog.stats.record(pet).at("kind").str() == "pet"
            && battle.plan.observed()
            && battle.catalog.stats.max_level(pet, th).is_none()
    }) {
        // heroes.py:176-215: reserve explicit assignments and live replacements.
        let loadouts = battle.plan.loadouts_slice();
        let mut assigned: Vec<String> = loadouts
            .iter()
            .filter(|(_, other)| other.hero != name)
            .filter_map(|(_, other)| other.pet.clone())
            .collect();
        for reference in battle
            .attackers_pool()
            .map(Unit::reference)
            .chain(battle.portal_units())
        {
            if reference == hero {
                continue;
            }
            let unit = battle.unit(reference);
            if let Some(pet) = unit.kit.as_ref().and_then(|kit| kit.pet_name.as_ref()) {
                assigned.push(pet.clone());
            }
            if unit.kind == Tag::Pet {
                assigned.push(unit.name.clone());
            }
        }
        let stats = &battle.catalog.stats;
        let mut pets: Vec<_> = stats
            .registry
            .obj()
            .iter()
            .filter(|(_, record)| record.at("kind").str() == "pet")
            .map(|(name, _)| name.clone())
            .collect();
        pets.sort_by(|a, b| {
            let unlock = |name: &str| {
                stats::num(
                    stats.attrs(name).at("raw").at("Pet House Level Required"),
                    None,
                )
                .expect("pet unlock level")
            };
            unlock(a).total_cmp(&unlock(b)).then_with(|| a.cmp(b))
        });
        let preferred = default_loadout(battle, &name)
            .expect("default hero loadout")
            .pet;
        loadout.pet = preferred
            .into_iter()
            .chain(pets)
            .find(|pet| !assigned.contains(pet) && stats.max_level(pet, th).is_some());
    }
    let pet_level = pet_level(battle, hero, &loadout, th);
    let mut kit = Kit::new(&name);
    let base_interval = battle.unit(hero).interval;
    let (mut passive_dps, mut passive_speed) = (0.0, 0.0);
    for equipment in &loadout.equipment {
        // heroes.py:137-141: account inventories leave unowned slots empty.
        if !battle.plan.equipment_owned(equipment) {
            continue;
        }
        if battle.catalog.stats.registry.get(equipment).is_none() {
            continue;
        }
        let level = battle
            .plan
            .equipment_level(equipment)
            .cloned()
            .filter(|level| !matches!(level, Level::Int(0)))
            .or_else(|| {
                battle
                    .catalog
                    .stats
                    .max_level(equipment, th)
                    .map(Level::Int)
            })
            .expect("equipment available at Town Hall");
        kit.equip.push(equipment.clone());
        if let Some((_, previous)) = kit.levels.iter_mut().find(|(name, _)| name == equipment) {
            *previous = level.clone();
        } else {
            kit.levels.push((equipment.clone(), level.clone()));
        }
        // stats.py:21-28,76-81: equipment boosts use the balance-adjusted catalog registry.
        let hp = col(
            battle,
            equipment,
            &level,
            &["hitpoint increase", "hp increase"],
            0.0,
        );
        let dps = col(
            battle,
            equipment,
            &level,
            &["damage per second increase", "dps increase"],
            0.0,
        );
        let attack_speed = col(
            battle,
            equipment,
            &level,
            &[
                "hero boosts / attack speed increase",
                "hero boost / attack speed increase",
            ],
            0.0,
        );
        let unit = battle.unit_mut(hero);
        unit.max_hp += hp;
        unit.base_max_hp += hp;
        unit.hp += hp;
        passive_dps += dps;
        passive_speed += attack_speed / 100.0;
        if equipment == "Fire Heart" {
            // stats.py:82-84: resolved abilities also include balance replacements.
            let ability = battle.catalog.equipment_ability(equipment, &level);
            kit.regen += game_float(ability, "Regeneration") * 1000.0
                / game_float(ability, "RegenerationTimeBetweenHitsMS");
        } else {
            kit.regen += col(battle, equipment, &level, &["self healing per second"], 0.0);
        }
        kit.hp_recovery += col(
            battle,
            equipment,
            &level,
            &["hp recovery increase", "health recovery increase"],
            0.0,
        );
        if matches!(equipment.as_str(), "Royal Gem" | "Stun Blaster") {
            kit.hp_recovery += col(battle, equipment, &level, &["health recovery"], 0.0);
        }
        // heroes.py:166-192: equipment-specific passive state.
        match equipment.as_str() {
            "Vampstache" => {
                kit.vamp = col(battle, equipment, &level, &["heal per hit"], 0.0);
            }
            "Electro Boots" => battle.unit_mut(hero).extra.boots_next = Some(battle.t + 0.4),
            "Frozen Arrow" => {
                kit.frozen_arrow = Some((
                    col(battle, equipment, &level, &["slow down"], 0.0) / 100.0,
                    col(battle, equipment, &level, &["slow down duration"], 0.0),
                ));
            }
            "Stick Horse" => {
                // ClashKing / special_abilities.csv StickHorseBoost: exact
                // ability values, rather than rounded display percentages.
                let Level::Int(equipment_level) = &level else {
                    panic!("Stick Horse needs an integer level");
                };
                let ability_level = Level::Int(equipment_level / 3 + 1);
                let ability = battle.catalog.game_data(
                    "special_abilities",
                    "StickHorseBoost",
                    Some(&ability_level),
                );
                let until = battle.t + game_float(ability, "DeactivateAfterTime") / 1000.0;
                let speed = game_float(ability, "SpeedBoost") / 100.0;
                let attack_interval = game_float(ability, "AttackSpeed") / 1000.0;
                let attack = base_interval / attack_interval - 1.0;
                let unit = battle.unit_mut(hero);
                unit.extra.horse_until = until;
                unit.extra.paused_timers.horse_until = true;
                unit.extra.horse_speed = speed;
                unit.extra.horse_attack = attack;
                unit.extra.horse_interval = base_interval;
            }
            "Monolith Arrow" => {
                kit.mono_arrow = Some([
                    col(battle, equipment, &level, &["highest extra damage"], 0.0) / 100.0,
                    col(battle, equipment, &level, &["extra damage (181-250"], 0.0) / 100.0,
                    col(battle, equipment, &level, &["extra damage (251+"], 0.0) / 100.0,
                ]);
                kit.reduction = col(
                    battle,
                    equipment,
                    &level,
                    &["incoming damage reduction"],
                    0.0,
                ) / 100.0;
                kit.reduction_until = 1e9;
            }
            "Rocket Spear" | "Revenge Deck" | "Fire Heart" | "Action Figure" | "Giant Arrow"
            | "Eternal Tome" | "Rage Gem" | "Fireball" | "Rocket Backpack" | "Spiky Ball"
            | "Earthquake Boots" | "Dark Orb" | "Meteor Staff" | "Barbarian Puppet"
            | "Archer Puppet" | "Hog Rider Puppet" | "Healer Puppet" | "Lavaloon Puppet"
            | "Seeking Shield" | "Haste Vial" | "Heroic Torch" | "Magic Mirror"
            | "Henchmen Puppet" | "Stun Blaster" | "Noble Iron" | "Rage Vial"
            | "Giant Gauntlet" | "Snake Bracelet" | "Invisibility Vial" | "Life Gem"
            | "Healing Tome" | "Royal Gem" | "Frost Flake" | "Dark Crown" | "Metal Pants"
            | "Portal Pendant" | "Flame Blower" | "Electro Fangs" => {}
            _ => panic!("unsupported hero equipment {equipment}"),
        }
    }
    let unit = battle.unit_mut(hero);
    unit.dmg += passive_dps * base_interval;
    unit.interval = base_interval / (1.0 + passive_speed);
    if kit.has("Noble Iron") {
        let level = kit.lv("Noble Iron");
        let ability = battle.catalog.equipment_ability("Noble Iron", level);
        let shots = game_required_int(ability, "DeactivateAfterNumberOfHits");
        let bonus = col(
            battle,
            "Noble Iron",
            level,
            &["damage per shot increase"],
            0.0,
        );
        let range = col(battle, "Noble Iron", level, &["attack range"], 0.0);
        kit.spear_shots = shots;
        kit.spear_bonus = bonus;
        let unit = battle.unit_mut(hero);
        unit.extra.spear_base_range = Some(unit.range);
        unit.range = range;
    }
    kit.hp_recovery += battle
        .catalog
        .stats
        .get(
            &name,
            battle.unit(hero).level.as_ref().expect("hero level"),
            &["Health Recovery"],
            Some(0.0),
        )
        .expect("numeric default");
    if let Some(pet) = loadout.pet.filter(|name| !name.is_empty()) {
        kit.phoenix = pet == "Phoenix";
        kit.pet_name = Some(pet);
        kit.pet_level = pet_level;
        spawn_pet(battle, hero, &mut kit);
    }
    if kit.has("Meteor Staff") {
        kit.next_meteor = battle.t
            + col(
                battle,
                "Meteor Staff",
                kit.lv("Meteor Staff"),
                &["cooldown time"],
                0.0,
            );
    }
    kit.populate_cache(&battle.catalog);
    if kit.has_dark_crown {
        battle.has_crown = true;
        battle.any_active_aura = true;
    }
    let tracks_summons = [
        "Action Figure",
        "Magic Mirror",
        "Henchmen Puppet",
        "Healer Puppet",
    ]
    .iter()
    .any(|name| kit.has(name));
    let unit = battle.unit_mut(hero);
    unit.kit = Some(kit);
    if tracks_summons {
        unit.extra.summon_position = Some((unit.x, unit.y));
        unit.extra.summon_facing = Some(unit.extra.facing);
    }
}

// heroes.py:188-266: pets use a fresh owner-following specification and Unit
// constructor, bypassing spawn/on_spawn and preserving the shared ID counter.
fn spawn_pet(battle: &mut Battle, hero: UnitRef, kit: &mut Kit) {
    let name = kit.pet_name.as_deref().expect("pet name").to_owned();
    let level = kit.pet_level.clone().expect("pet level");
    assert!(
        matches!(
            name.as_str(),
            "Unicorn"
                | "Phoenix"
                | "Frosty"
                | "Poison Lizard"
                | "Spirit Fox"
                | "Electro Owl"
                | "Angry Jelly"
                | "L.A.S.S.I"
                | "Diggy"
                | "Mighty Yak"
                | "Sneezy"
                | "Greedy Raven"
        ),
        "unsupported attacking pet {name}"
    );
    let stats = &battle.catalog.stats;
    let attrs = stats.attrs(&name);
    let hp = stats
        .get(&name, &level, &["hitpoints", "Hitpoints"], Some(2000.0))
        .expect("pet HP");
    let mut dps = stats
        .get(
            &name,
            &level,
            &["dps", "Damage per Second", "~damage per second"],
            Some(0.0),
        )
        .expect("pet DPS");
    if name == "Unicorn" {
        dps = 0.0;
    }
    let interval = attrs
        .get("attack_interval")
        .and_then(|v| v.opt_f64())
        .filter(|v| *v != 0.0)
        .or_else(|| {
            attrs
                .get("attack_interval_ck")
                .and_then(|v| v.opt_f64())
                .filter(|v| *v != 0.0)
        })
        .unwrap_or(1.0);
    // heroes.py:232-234: pet construction bypasses unit_numbers' range override.
    let range = *battle
        .catalog
        .pet_spawn_ranges
        .get(&name)
        .expect("pet spawn range");
    let speed = battle
        .catalog
        .resolved
        .at("pet_spawn_speeds")
        .at(&name)
        .f64();
    let flying = attrs.get("is_flying").is_some_and(|v| v.bool());
    let hits_air = attrs.get("is_air_targeting").is_none_or(|v| v.bool());
    // heroes.py:204 constructs UnitSpec directly, rather than spec(name).
    let mut spec = UnitSpec {
        name: name.clone(),
        prefer: Tag::Owner,
        walls: if flying { Tag::Fly } else { Tag::Ignore },
        attack: Tag::Single,
        splash: 0.0,
        splash_ground_only: false,
        chain: 0,
        chain_range: 3.0,
        chain_decay: 0.8,
        chain_from_primary: false,
        bounces: 0,
        bounce_gap: 3.0,
        pierce: 0.0,
        vs_walls: 1.0,
        vs_resources: 1.0,
        vs_defenses: 1.0,
        vs_heroes: 1.0,
        vs_buildings: 1.0,
        engages_units: true,
        death_damage: None,
        death_radius: 0.0,
        death_delay: 0.0,
        death_freeze: None,
        death_freeze_radius: 0.0,
        death_spawn: Vec::new(),
        special: Specials::default(),
        heal_air: false,
        flying_override: None,
        notes: String::new(),
    };
    if name == "Phoenix" {
        spec.attack = Tag::Splash;
        spec.splash = 0.3;
    }
    // heroes.py:289-297: wall ramming and resource damage multipliers.
    if name == "Mighty Yak" {
        spec.walls = Tag::Normal;
        spec.vs_walls = 20.0;
    }
    if name == "Greedy Raven" {
        spec.vs_resources = 5.0;
    }
    battle.uid += 1;
    let owner = battle.unit(hero);
    let mut pet = Unit {
        source: format!("unit:{name}").into(),
        name_id: Name::from_str(&name),
        id: UnitId(battle.uid),
        name: name.clone(),
        kind: Tag::Pet,
        team: Team::Atk,
        level: Some(level.clone()),
        x: owner.x + 0.5,
        y: owner.y + 0.5,
        hp,
        max_hp: hp,
        base_max_hp: hp,
        dmg: dps * interval,
        interval,
        range,
        speed,
        housing: 0,
        flying,
        hits_air,
        hits_ground: true,
        spec: std::sync::Arc::new(spec),
        alive: true,
        cooldown: 0.0,
        target: None,
        target_kind: None,
        wall_target: None,
        group: owner.group.clone(),
        spawned_at: battle.t,
        active_at: 0.0,
        stuck: 0.0,
        frozen_until: 0.0,
        stun_until: 0.0,
        held_until: 0.0,
        invisible_until: 0.0,
        invuln_until: 0.0,
        move_slow: 1.0,
        move_slow_until: 0.0,
        atk_slow: 1.0,
        atk_slow_until: 0.0,
        rage_dmg: 1.0,
        rage_spd: 0.0,
        rage_until: 0.0,
        haste_spd: 0.0,
        haste_until: 0.0,
        iceblock_red: 0.0,
        iceblock_until: 0.0,
        dmg_taken_mult: 1.0,
        dmg_taken_until: 0.0,
        aura_bonus: 0.0,
        aura_dmg: 1.0,
        underground: false,
        aware_until: 0.0,
        last_hit: -100.0,
        poison_stack: 0,
        is_hero: false,
        kit: None,
        pet: None,
        owner: Some(hero),
        follow: None,
        home: None,
        leash: 0.0,
        ability_used: false,
        decay: 0.0,
        dash: None,
        extra: UnitExtra::default(),
        damage_dealt: 0.0,
        in_pool: true,
        cache: UnitCache::default(),
    };
    pet.populate_cache(&battle.catalog);
    if name == "Angry Jelly" {
        pet.range = 5.0;
        let owner = battle.unit(hero);
        pet.x = owner.x;
        pet.y = owner.y;
        pet.extra.brainwash_until = battle.t
            + battle
                .catalog
                .stats
                .get(&name, &level, &["Brainwash Duration"], None)
                .expect("Brainwash duration");
        pet.extra.paused_timers.brainwash_until = true;
    }
    if name == "Spirit Fox" {
        let duration = battle
            .catalog
            .stats
            .get(&name, &level, &["Invisibility Duration"], None)
            .expect("Fox invisibility duration");
        pet.invisible_until = pet.invisible_until.max(battle.t + duration);
        let until = battle.t + duration;
        let hero = battle.unit_mut(hero);
        hero.invisible_until = hero.invisible_until.max(until);
        pet.extra.fox_next = battle.t + duration + 6.0;
    }
    if name == "Diggy" {
        pet.underground = true;
    }
    if name == "Phoenix" {
        pet.extra.egg = true;
        pet.invisible_until = 1e9;
        pet.invuln_until = 1e9;
    }
    if name == "Frosty" {
        pet.extra.next_summon = battle.t
            + stats::num(
                battle
                    .catalog
                    .stats
                    .attrs(&name)
                    .at("raw")
                    .at("Summon Cooldown"),
                None,
            )
            .expect("Frosty summon cooldown");
    }
    if name == "Sneezy" {
        pet.extra.next_summon = battle.t + 10.0;
    }
    let reference = pet.reference();
    battle.register_unit(pet.id, Team::Atk, battle.attackers.len());
    battle.attackers.push(pet);
    battle.attacker_order.push(reference);
    battle.buckets_dirty = true;
    new_member(battle, reference);
    kit.pet_unit = Some(reference);
    battle.unit_mut(hero).pet = Some(reference);
}

// heroes.py:275-345: called inside units.pre_tick's aura provenance.
pub fn tick(battle: &mut Battle, hero: UnitRef) {
    let t = battle.t;
    if battle.unit(hero).extra.summon_position.is_some() {
        summon_facing(battle, hero, None);
    }
    // Official patch rule: Dragon Duke completes an active Rocket Backpack dash
    // before Phoenix's expiration can defeat him.
    let dashing = battle.unit(hero).dash.is_some();
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if !dashing && kit.doomed_at.is_some_and(|until| t >= until) {
        let unit = battle.unit_mut(hero);
        unit.kit.as_mut().expect("hero kit").doomed_at = None;
        unit.invuln_until = 0.0;
        unit.alive = false;
        unit.hp = 0.0;
        if hero.team == Team::Atk {
            if battle.unit(hero).name_id == Name::RoyalChampion {
                if let Some(tel) = &mut battle.telemetry {
                    tel.on_rc_recall_or_death(t);
                }
            }
            battle.buckets_dirty = true;
        }
        spells::maybe_revive(battle, hero);
        let name = battle.unit(hero).name.clone();
        battle.log_event(vec![
            round_decimal(t, 1).into(),
            "dies".into(),
            name.into(),
            hero.team.as_str().into(),
        ]);
        return;
    }
    let regen = kit.regen;
    if regen != 0.0 {
        let amount = regen * battle.dt;
        battle.unit_mut(hero).heal(amount);
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if kit.has("Meteor Staff") && t >= kit.next_meteor {
        let (meteor_radius, meteor_damage, meteor_cooldown) =
            (kit.meteor_radius, kit.meteor_damage, kit.meteor_cooldown);
        let mut candidates = targets(battle, true);
        if candidates.is_empty() {
            candidates = battle
                .buildings
                .iter()
                .filter(|b| battle.building_targetable(b.id))
                .map(|b| EntityRef::Building(b.id))
                .collect();
        }
        let u = battle.unit(hero);
        let mut best = None;
        let mut closest = f64::INFINITY;
        for target in candidates {
            let (x, y) = battle.entity_position(target);
            let distance = dist(x, y, u.x, u.y);
            if best.is_none() || distance < closest {
                best = Some(target);
                closest = distance;
            }
        }
        if let Some(target) = best {
            let (x, y) = battle.entity_position(target);
            // projectiles.csv (MPMeteorStaffProjectile): FixedTravelTime = 2000 ms.
            let proj = battle
                .catalog
                .game_data("projectiles", "MPMeteorStaffProjectile", None);
            let flight = game_int(proj, "FixedTravelTime", 2000) as f64 / 1000.0;
            let mut pending = Pending::new(
                t + flight,
                x,
                y,
                meteor_radius,
                meteor_damage,
                true,
                true,
                &battle.unit(hero).name,
            );
            pending.extra.hero_impact = Some("blast".to_owned());
            pending.actor = Some(EntityRef::Unit(hero));
            pending.effect = Some(Tag::Meteor);
            effects::damage_source(battle, Some(EntityRef::Unit(hero)), Tag::Meteor, |battle| {
                battle.add_pending(pending);
            });
        }
        let next = t + meteor_cooldown;
        battle
            .unit_mut(hero)
            .kit
            .as_mut()
            .expect("hero kit")
            .next_meteor = next;
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if kit.has("Electro Boots") {
        let due = battle.unit(hero).extra.boots_next.unwrap_or(t);
        if t >= due || units::isclose(t, due) {
            let damage = kit.electro_boots_dmg;
            let unit = battle.unit(hero);
            let (x, y) = (unit.x, unit.y);
            blast(battle, x, y, 4.5, damage, None, 0.25, false);
            battle.unit_mut(hero).extra.boots_next = Some(t + 0.4);
        }
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if t < kit.heal_until {
        let amount = kit.heal_rate * battle.dt;
        let unit = battle.unit(hero);
        for ally in battle.attackers_near(unit.x, unit.y, 9.0) {
            if !matches!(battle.unit(ally).kind, Tag::Siege | Tag::SiegeIdle)
                && battle.unit(ally).name_id != Name::Totem
            {
                battle.unit_mut(ally).heal(amount);
            }
        }
    }
}

// heroes.py:348-402: cooldowns are keyed by typed source identity.
pub fn on_damaged(
    battle: &mut Battle,
    hero: UnitRef,
    amount: f64,
    source: Option<EntityRef>,
    effect: &str,
) {
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if kit.has("Snake Bracelet") {
        // heroes.py:398-408: every 300 damage, up to the lifetime summon cap.
        let cap = kit.snake_cap;
        let snake_level = kit.snake_level;
        let unit = battle.unit(hero);
        let mut accumulated = unit.extra.snake_dmg + amount;
        let mut made = unit.extra.snakes;
        while accumulated >= 300.0 && made < cap {
            accumulated -= 300.0;
            made += 1;
            let unit = battle.unit(hero);
            battle.spawn(
                "Snake",
                hero.team,
                unit.x + 0.4,
                unit.y + 0.4,
                SpawnOptions {
                    level: Some(Level::Int(snake_level)),
                    kind: Tag::Summon,
                    group: unit.group.clone(),
                    ..Default::default()
                },
            );
        }
        let unit = battle.unit_mut(hero);
        unit.extra.snake_dmg = accumulated;
        unit.extra.snakes = made;
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    let Some(source) = source else {
        return;
    };
    if !kit.has("Revenge Deck")
        || !battle.entity_alive(source)
        || matches!(effect, "trap" | "spell" | "death" | "aura" | "counter")
    {
        return;
    }
    if let EntityRef::Unit(unit) = source {
        let unit = battle.unit(unit);
        if unit.name_id == Name::Firemite && effect == "secondary"
            || unit.name_id == Name::ElectroDragon && effect == "chain"
            || unit.spec.attack == Tag::Suicide
            || matches!(unit.name_id, Name::Yetimite | Name::Electromite)
        {
            return;
        }
    }
    let (x, y) = battle.entity_position(source);
    let unit = battle.unit(hero);
    let counter_range = kit.revenge_range;
    if !crate::geom::within(x, y, unit.x, unit.y, counter_range) {
        return;
    }
    let due = unit
        .extra
        .revenge_cd
        .iter()
        .find(|(key, _)| *key == source)
        .map_or(-1.0, |(_, at)| *at);
    if battle.t < due {
        return;
    }
    let t = battle.t;
    let cds = &mut battle.unit_mut(hero).extra.revenge_cd;
    if let Some((_, at)) = cds.iter_mut().find(|(key, _)| *key == source) {
        *at = t + 0.8;
    } else {
        cds.push((source, t + 0.8));
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    let damage = col(
        battle,
        "Revenge Deck",
        kit.lv("Revenge Deck"),
        &["counter damage"],
        225.0,
    );
    let heal = col(
        battle,
        "Revenge Deck",
        kit.lv("Revenge Deck"),
        &["heal per counter"],
        0.0,
    );
    battle.unit_mut(hero).heal(heal);
    effects::damage_source(
        battle,
        Some(EntityRef::Unit(hero)),
        Tag::Counter,
        |battle| {
            damage_target(battle, source, damage);
        },
    );
}

// heroes.py:408-440.
pub fn damage_taken_mult(battle: &Battle, hero: UnitRef) -> f64 {
    let unit = battle.unit(hero);
    let kit = unit.kit.as_ref().expect("hero kit");
    let reduction = if battle.t < kit.reduction_until {
        kit.reduction
    } else {
        0.0
    };
    1.0 - reduction.max(effects::torch_stats(unit, battle.t).1)
}

pub fn strike_bonus(battle: &mut Battle, hero: UnitRef) -> f64 {
    let multiplier = battle.atk_hero_mult;
    let unit = battle.unit_mut(hero);
    let kit = unit.kit.as_mut().expect("hero kit");
    let mut bonus = 0.0;
    if kit.spear_shots > 0 {
        kit.spear_shots -= 1;
        bonus += kit.spear_bonus * multiplier;
        if kit.spear_shots == 0 {
            if let Some(range) = unit.extra.spear_base_range.take() {
                unit.range = range;
            }
        }
    }
    let vamp = if kit.doomed_at.is_none() {
        kit.vamp
    } else {
        0.0
    };
    if vamp != 0.0 {
        unit.heal(vamp);
    }
    bonus
}

pub fn monolith_bonus(battle: &Battle, hero: UnitRef, target: EntityRef) -> f64 {
    let Some(tiers) = battle.unit(hero).kit.as_ref().expect("hero kit").mono_arrow else {
        return 0.0;
    };
    let stage = if battle.monolith_housing <= 180 {
        0
    } else if battle.monolith_housing <= 250 {
        1
    } else {
        2
    };
    let hp = match target {
        EntityRef::Building(id) => battle.building(id).max_hp,
        EntityRef::Wall(id) => battle.walls[id.0].max_hp,
        EntityRef::Unit(id) => battle.unit(id).max_hp,
        EntityRef::Trap(_) => panic!("Monolith Arrow trap target"),
    };
    tiers[stage] * hp
}

// heroes.py:484-512: stable chain selection, then the primary target's slow.
pub fn on_hit_extra(battle: &mut Battle, hero: UnitRef, target: EntityRef) {
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if kit.has("Electro Fangs") {
        let level = kit.lv("Electro Fangs");
        let mut damage = col(battle, "Electro Fangs", level, &["damage per hit"], 0.0);
        let count = col(battle, "Electro Fangs", level, &["number of targets"], 0.0) as i64;
        let mut previous = target;
        let mut visited = vec![target];
        for _ in 0..count {
            let (x, y) = battle.entity_position(previous);
            let mut best = None;
            let mut closest = f64::INFINITY;
            for candidate in target_candidates(battle, false, true) {
                if visited.contains(&candidate) {
                    continue;
                }
                let distance = distance(battle, candidate, x, y);
                if distance <= 3.0 && (best.is_none() || distance < closest) {
                    best = Some(candidate);
                    closest = distance;
                }
            }
            let Some(next) = best else {
                break;
            };
            visited.push(next);
            damage_target(battle, next, damage);
            previous = next;
            damage *= 0.8;
        }
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if let Some((slow, duration)) = kit.frozen_arrow {
        if matches!(target, EntityRef::Building(_) | EntityRef::Unit(_)) {
            let until = battle.t + duration;
            add_target_slow(
                battle,
                target,
                StatusSource::Actor("Frozen Arrow".to_owned(), hero.id),
                1.0 - slow,
                1.0 - slow,
                until,
            );
        }
    }
}

// heroes.py:474-504: owner loss precedes dash completion and the defeat blast.
pub fn on_death(battle: &mut Battle, hero: UnitRef) -> bool {
    if let Some(pet) = battle.unit(hero).pet {
        pets::owner_defeated(battle, pet);
        let t = battle.t;
        let pet = battle.unit_mut(pet);
        pet.extra.rampage_detached = true;
        if pet.name_id == Name::AngryJelly {
            pet.extra.brainwash_until = t;
            pet.extra.paused_timers.brainwash_until = true;
        }
    }
    if battle.unit(hero).dash.is_some() {
        end_dash(battle, hero);
    }
    let unit = battle.unit(hero);
    let kit = unit.kit.as_ref().expect("hero kit");
    if kit.has("Fire Heart") && !unit.extra.fire_heart_done {
        let damage = col(
            battle,
            "Fire Heart",
            kit.lv("Fire Heart"),
            &["damage on defeat"],
            0.0,
        );
        let (x, y) = (unit.x, unit.y);
        battle.unit_mut(hero).extra.fire_heart_done = true;
        // Attribute Fire Heart to its wearer, even during a defensive impact.
        effects::damage_source(battle, Some(EntityRef::Unit(hero)), Tag::Death, |battle| {
            battle.splash_buildings(
                x,
                y,
                4.0,
                damage,
                SplashBuildingsOptions {
                    walls: true,
                    ..Default::default()
                },
            );
            battle.splash_units(
                x,
                y,
                4.0,
                damage,
                true,
                true,
                SplashUnitsOptions {
                    team: Team::Def,
                    ..Default::default()
                },
            );
        });
    }
    let kit = battle.unit(hero).kit.as_ref().expect("hero kit");
    if kit.phoenix && kit.pet_unit.is_some_and(|pet| battle.unit(pet).alive) {
        let egg = kit.pet_unit.expect("Phoenix egg");
        let duration = battle
            .catalog
            .stats
            .get(
                "Phoenix",
                kit.pet_level.as_ref().expect("pet level"),
                &["Revive Duration"],
                Some(8.5),
            )
            .expect("Phoenix revive duration");
        let until = battle.t + duration;
        let unit = battle.unit_mut(hero);
        let kit = unit.kit.as_mut().expect("hero kit");
        kit.phoenix = false;
        kit.doomed_at = Some(until);
        unit.hp = 1.0;
        unit.invuln_until = until;
        let pet = battle.unit_mut(egg);
        pet.extra.egg = false;
        pet.invisible_until = 0.0;
        pet.invuln_until = until;
        pet.extra.phoenix_until = until;
        pet.extra.paused_timers.phoenix_until = true;
        return true;
    }
    false
}

// heroes.py:508-803: stable equipment priority, under ability provenance.
pub fn activate(battle: &mut Battle, hero: UnitRef, on_ko: bool) {
    effects::damage_source(
        battle,
        Some(EntityRef::Unit(hero)),
        Tag::Ability,
        |battle| {
            activate_effect(battle, hero, on_ko);
        },
    );
}

fn activate_effect(battle: &mut Battle, hero: UnitRef, on_ko: bool) {
    let unit = battle.unit(hero);
    if unit.kit.is_none() || unit.ability_used || !unit.alive {
        return;
    }
    let recovery = unit.kit.as_ref().expect("hero kit").hp_recovery;
    let unit = battle.unit_mut(hero);
    unit.ability_used = true;
    // heroes.py:566-570: a KO leaves 1 HP before applying activation healing.
    if on_ko {
        unit.hp = 1.0;
    }
    unit.heal(recovery);
    let t = battle.t;
    let mut target = battle.unit(hero).target;
    if target.is_some_and(|target| match target {
        EntityRef::Building(id) => !battle.building_targetable(id),
        EntityRef::Unit(id) => !battle.unit(id).targetable(battle),
        _ => false,
    }) {
        target = None;
    }
    let mut equipment = battle
        .unit(hero)
        .kit
        .as_ref()
        .expect("hero kit")
        .equip
        .clone();
    equipment.sort_by_key(|name| match name.as_str() {
        "Fireball" => 0,
        "Rocket Backpack" => 1,
        "Lavaloon Puppet" => 3,
        _ => 2,
    });
    if battle.replay.is_some() {
        let u = battle.unit(hero);
        let (hx, hy) = (u.x, u.y);
        let label = format!("{} ({})", u.name, equipment.join(" + "));
        battle.record_replay_event("ability", hx, hy, label);
    }
    let pre_dash_facing = battle.unit(hero).extra.facing;
    for name in equipment {
        let level = battle
            .unit(hero)
            .kit
            .as_ref()
            .expect("hero kit")
            .lv(&name)
            .clone();
        match name.as_str() {
            "Giant Arrow" => {
                let ability = battle.catalog.equipment_ability(&name, &level);
                let damage = game_float(ability, "Damage");
                line(
                    battle,
                    hero,
                    target,
                    75.0,
                    clash_layout::tactical::air_opening::ARROW_RADIUS,
                    damage,
                );
            }
            "Spiky Ball" => {
                let damage = col(battle, &name, &level, &["projectile damage"], 0.0);
                let count = col(battle, &name, &level, &["number of targets"], 0.0) as i64;
                let mut hit = Vec::new();
                let candidates = ball_targets(battle, &hit);
                let u = battle.unit(hero);
                let current = if target.is_some_and(|target| candidates.contains(&target)) {
                    target
                } else {
                    // local/research/usage/barbarian-king.md:19; initial targeting includes size.
                    // https://supercell.com/en/games/clashofclans/blog/release-notes/june-update-full-patch-notes/
                    candidates.iter().copied().min_by(|left, right| {
                        distance(battle, *left, u.x, u.y)
                            .total_cmp(&distance(battle, *right, u.x, u.y))
                    })
                };
                if let Some(victim) = current.filter(|_| count > 0) {
                    hit.push(victim);
                    let (x, y) = battle.entity_position(victim);
                    let row =
                        battle
                            .catalog
                            .game_data("projectiles", "BarbarianKingGearFootball", None);
                    let speed = game_int(row, "Speed", 0) as f64 / 100.0;
                    let u = battle.unit(hero);
                    let mut pending = Pending::new(
                        t + dist(u.x, u.y, x, y) / speed,
                        u.x,
                        u.y,
                        0.0,
                        damage,
                        false,
                        true,
                        &u.name,
                    );
                    pending.extra.hero_impact = Some("ball".to_owned());
                    pending.extra.remaining = count as usize;
                    pending.extra.visited = hit;
                    pending.actor = Some(EntityRef::Unit(hero));
                    pending.target = Some(victim);
                    battle.add_pending(pending);
                }
            }
            "Earthquake Boots" => {
                let spell_level = equipment_ability_level(&level);
                let spell = battle.catalog.game_data(
                    "spells",
                    "Earthquake Boots Spell",
                    Some(&spell_level),
                );
                let count = game_required_int(spell, "NumberOfHits");
                let gap = game_required_int(spell, "TimeBetweenHitsMS") as f64 / 1000.0;
                let u = battle.unit(hero);
                let mut field =
                    Field::new("boots_quake", u.x, u.y, 8.0, t + (count - 1) as f64 * gap);
                field.value = game_float(spell, "BuildingDamagePermil") / 1000.0;
                field.extra.troop = game_float(spell, "TroopDamagePermil") / 1000.0;
                field.started = t;
                let field = Rc::new(RefCell::new(field));
                for index in 0..count {
                    let u = battle.unit(hero);
                    let mut pending = Pending::new(
                        crate::geom::round6(t + index as f64 * gap),
                        u.x,
                        u.y,
                        8.0,
                        0.0,
                        false,
                        true,
                        &u.name,
                    );
                    pending.team = Team::Def;
                    pending.extra.hero_impact = Some("boots_quake".to_owned());
                    pending.extra.field = Some(Rc::clone(&field));
                    pending.actor = Some(EntityRef::Unit(hero));
                    battle.add_pending(pending);
                }
                for index in 0..battle.walls.len() {
                    let wall = &battle.walls[index];
                    let u = battle.unit(hero);
                    if wall.alive && dist(wall.x, wall.y, u.x, u.y) <= 8.0 {
                        battle.hit_building(EntityRef::Wall(wall.id), 1e9, None, "normal");
                    }
                }
            }
            // heroes.py:654-677: active reduction, independent Rage, and shot bonus.
            "Giant Gauntlet" => {
                let reduction =
                    col(battle, &name, &level, &["incoming damage reduction"], 0.0) / 100.0;
                let until = t + col(battle, &name, &level, &["ability duration"], 0.0);
                let unit = battle.unit_mut(hero);
                let kit = unit.kit.as_mut().expect("hero kit");
                kit.reduction = reduction;
                kit.reduction_until = until;
                unit.extra.gauntlet_until = until;
                unit.extra.paused_timers.gauntlet_until = true;
                unit.extra.gauntlet_radius = 2.5;
            }
            "Rage Vial" => {
                let damage = 1.0 + col(battle, &name, &level, &["damage increase"], 0.0) / 100.0;
                let ability = battle.catalog.equipment_ability(&name, &level);
                let speed = game_float(ability, "SpeedBoost") / 100.0;
                units::add_rage(
                    battle.unit_mut(hero),
                    StatusSource::Name(name.clone()),
                    damage,
                    speed,
                    t + 10.0,
                );
            }
            "Invisibility Vial" => {
                let until = t + col(battle, &name, &level, &["ability duration"], 0.0);
                let bonus = col(battle, &name, &level, &["damage per shot increase"], 0.0);
                let unit = battle.unit_mut(hero);
                invisible(unit, until);
                unit.extra.vial_until = until;
                unit.extra.paused_timers.vial_until = true;
                unit.extra.vial_bonus = bonus;
            }
            "Dark Orb" => {
                let u = battle.unit(hero);
                let (dx, dy) = u.extra.facing;
                let length = py_hypot(dx, dy);
                let length = if length == 0.0 { 1.0 } else { length };
                let mut pending = Pending::new(
                    t,
                    u.x,
                    u.y,
                    5.0,
                    col(battle, &name, &level, &["projectile damage"], 0.0),
                    true,
                    true,
                    &u.name,
                );
                pending.extra.hero_impact = Some("orb".to_owned());
                pending.extra.direction = Some((dx / length, dy / length));
                pending.extra.speed = 12.5;
                pending.extra.until = t + 1.25;
                pending.extra.last_at = t;
                pending.extra.slow = col(battle, &name, &level, &["slow down"], 0.0) / 100.0;
                pending.extra.duration = col(battle, &name, &level, &["slow down duration"], 0.0);
                battle.add_pending(pending);
            }
            "Action Figure" => {
                let level = col(battle, &name, &level, &["giant giant level"], 10.0) as i64;
                let (x, y) = summon_position(battle, hero, target, 0, 1, false, py_hypot(0.5, 0.5));
                let unit = battle.unit(hero);
                battle.spawn(
                    "Giant Giant",
                    Team::Atk,
                    x,
                    y,
                    SpawnOptions {
                        level: Some(Level::Int(level)),
                        kind: Tag::Summon,
                        group: unit.group.clone(),
                        ..Default::default()
                    },
                );
                invisible(battle.unit_mut(hero), t + 1.0);
            }
            "Magic Mirror" => {
                let count = col(battle, &name, &level, &["clones"], 2.0) as i64;
                for index in 0..count {
                    let (x, y) = summon_position(battle, hero, target, index, count, true, 0.5);
                    let unit = battle.unit(hero);
                    let child = battle.spawn(
                        "Archer Queen",
                        Team::Atk,
                        x,
                        y,
                        SpawnOptions {
                            level: unit.level.clone(),
                            kind: Tag::HeroClone,
                            group: unit.group.clone(),
                            ..Default::default()
                        },
                    );
                    let health = col(battle, &name, &level, &["clone health"], 0.0);
                    let dps = col(battle, &name, &level, &["clone dps"], 0.0);
                    let duration = col(battle, &name, &level, &["clone duration"], 0.0);
                    let multiplier = battle.atk_hero_mult;
                    let child = battle.unit_mut(child);
                    child.hp = health;
                    child.max_hp = health;
                    child.base_max_hp = health;
                    child.dmg = dps * child.interval;
                    child.hp *= multiplier;
                    child.max_hp *= multiplier;
                    child.base_max_hp *= multiplier;
                    child.dmg *= multiplier;
                    child.extra.mirror_clone = true;
                    child.extra.expire_at = t + duration;
                    child.ability_used = true;
                }
                invisible(battle.unit_mut(hero), t + 1.0);
            }
            "Henchmen Puppet" => {
                for index in 0..2 {
                    let (x, y) = summon_position(battle, hero, target, index, 2, false, 0.5);
                    let level = col(battle, &name, &level, &["henchmen level"], 7.0) as i64;
                    let group = battle.unit(hero).group.clone();
                    battle.spawn(
                        "Henchman",
                        Team::Atk,
                        x,
                        y,
                        SpawnOptions {
                            level: Some(Level::Int(level)),
                            kind: Tag::Summon,
                            group,
                            ..Default::default()
                        },
                    );
                }
                invisible(battle.unit_mut(hero), t + 1.0);
            }
            "Stun Blaster" => {
                let duration = col(battle, &name, &level, &["stun duration"], 7.5);
                let radius = battle.catalog.stats.attrs(&name).at("radius").f64();
                for target in target_candidates(battle, false, true) {
                    if let EntityRef::Building(id) = target {
                        if matches!(battle.building(id).key.as_str(), "gs" | "es" | "ds") {
                            continue;
                        }
                    }
                    let u = battle.unit(hero);
                    if distance(battle, target, u.x, u.y) <= radius {
                        match target {
                            EntityRef::Building(id) => {
                                let building = battle.building_mut(id);
                                building.stun_until = building.stun_until.max(t + duration);
                            }
                            EntityRef::Unit(id) => {
                                let unit = battle.unit_mut(id);
                                unit.stun_until = unit.stun_until.max(t + duration);
                            }
                            _ => panic!("Stun Blaster target"),
                        }
                        let damage = col(battle, &name, &level, &["ability total damage"], 0.0);
                        damage_target(battle, target, damage);
                    }
                }
            }
            "Barbarian Puppet" | "Archer Puppet" | "Hog Rider Puppet" | "Healer Puppet"
            | "Lavaloon Puppet" => puppet(battle, hero, &name, &level, 0, None),
            "Eternal Tome" => {
                // heroes.py:678-682: emission excludes the recipient's shield tail.
                let ability = battle.catalog.equipment_ability(&name, &level);
                let duration = game_float(ability, "DeactivateAfterTime") / 1000.0;
                battle.unit_mut(hero).extra.tome_until = t + duration;
                battle.unit_mut(hero).extra.paused_timers.tome_until = true;
                if battle.telemetry.is_some() {
                    let destruction = battle.raw_destruction();
                    if let Some(tel) = &mut battle.telemetry {
                        tel.on_tome_cast(t, duration, destruction);
                    }
                }
                moving_auras(battle, hero, None);
            }
            // heroes.py:719-721.
            "Healing Tome" => {
                let rate = col(battle, &name, &level, &["healing per second"], 0.0);
                let until = t + col(battle, &name, &level, &["ability duration"], 20.0);
                let kit = battle.unit_mut(hero).kit.as_mut().expect("hero kit");
                kit.heal_rate = rate;
                kit.heal_until = until;
            }
            "Fireball" => {
                let mut candidates = targets(battle, true);
                if candidates.is_empty() {
                    candidates = targets(battle, false);
                }
                let unit = battle.unit(hero);
                let mut best = None;
                let mut closest = f64::INFINITY;
                for candidate in candidates {
                    let distance = distance(battle, candidate, unit.x, unit.y);
                    if best.is_none() || distance < closest {
                        best = Some(candidate);
                        closest = distance;
                    }
                }
                let Some(target) = best else {
                    continue;
                };
                let (x, y) = battle.entity_position(target);
                let mut pending = Pending::new(
                    t + 1.5,
                    x,
                    y,
                    col(battle, &name, &level, &["damage radius"], 0.0),
                    col(battle, &name, &level, &["projectile damage"], 0.0),
                    true,
                    true,
                    &unit.name,
                );
                pending.extra.hero_impact = Some("blast".to_owned());
                battle.add_pending(pending);
            }
            "Heroic Torch" => {
                let ability = battle.catalog.equipment_ability(&name, &level);
                let duration = game_float(ability, "DeactivateAfterTime") / 1000.0;
                let reduction =
                    col(battle, &name, &level, &["incoming damage reduction"], 0.0) / 100.0;
                let speed = col(
                    battle,
                    &name,
                    &level,
                    &["ability attributes / speed increase"],
                    0.0,
                ) / 8.0;
                let unit = battle.unit_mut(hero);
                unit.extra.torch_until = t + duration;
                unit.extra.paused_timers.torch_until = true;
                unit.extra.torch_reduction = reduction;
                unit.extra.torch_speed = speed;
                moving_auras(battle, hero, None);
            }
            "Seeking Shield" => {
                let unit = battle.unit_mut(hero);
                unit.extra.attack_lock_until = t + 1.2;
                unit.extra.paused_timers.attack_lock_until = true;
                let unit = battle.unit(hero);
                // heroes.py:761-765: automatic KO activation releases instantly.
                let delay = if on_ko { 0.0 } else { 0.933 };
                let mut pending = Pending::new(
                    t + delay,
                    unit.x,
                    unit.y,
                    0.0,
                    col(battle, &name, &level, &["projectile damage"], 0.0),
                    true,
                    true,
                    &unit.name,
                );
                pending.extra.hero_impact = Some("shield".to_owned());
                pending.extra.remaining = 4;
                battle.add_pending(pending);
            }
            "Rocket Spear" => {
                let spear_range = spear_range(battle);
                let shots = col(battle, &name, &level, &["number of attacks"], 9.0) as i64;
                let bonus = col(battle, &name, &level, &["damage per shot increase"], 0.0);
                let unit = battle.unit_mut(hero);
                let kit = unit.kit.as_mut().expect("hero kit");
                kit.spear_shots = shots;
                kit.spear_bonus = bonus;
                if unit.extra.spear_base_range.is_none() {
                    unit.extra.spear_base_range = Some(unit.range);
                }
                unit.range = spear_range;
            }
            "Haste Vial" => {
                let duration = col(battle, &name, &level, &["ability duration"], 10.0);
                let speed = col(battle, &name, &level, &["speed increase"], 0.0) / 8.0;
                let attack = 1.0
                    + col(
                        battle,
                        &name,
                        &level,
                        &["ability attributes / attack speed increase"],
                        0.0,
                    ) / 100.0;
                let source = StatusSource::Name(name.clone());
                let unit = battle.unit_mut(hero);
                let value = (speed, t + duration);
                if let Some((_, previous)) = unit
                    .extra
                    .haste_effects
                    .iter_mut()
                    .find(|(key, _)| *key == source)
                {
                    *previous = value;
                } else {
                    unit.extra.haste_effects.push((source, value));
                }
                unit.extra.haste_attack_until = t + duration;
                unit.extra.haste_attack = attack;
                unit.extra.paused_timers.haste_attack_until = true;
                // heroes.py:721-722: preserve the current ordinary attack cooldown.
            }
            // heroes.py:944-973: target selection precedes delayed damage and freeze.
            "Frost Flake" => {
                let count = col(battle, &name, &level, &["number of targets"], 7.0) as i64;
                let mut visited = Vec::new();
                for _ in 0..count {
                    let mut candidates = targets(battle, true);
                    candidates.retain(|target| !visited.contains(target));
                    if candidates.is_empty() {
                        candidates = targets(battle, false);
                        candidates.retain(|target| !visited.contains(target));
                    }
                    let unit = battle.unit(hero);
                    let mut best = None;
                    let mut closest = f64::INFINITY;
                    for candidate in candidates {
                        let distance = distance(battle, candidate, unit.x, unit.y);
                        if best.is_none() || distance < closest {
                            best = Some(candidate);
                            closest = distance;
                        }
                    }
                    let Some(target) = best else {
                        break;
                    };
                    visited.push(target);
                    let damage = col(battle, &name, &level, &["projectile damage"], 0.0);
                    let (x, y) = battle.entity_position(target);
                    let unit = battle.unit(hero);
                    let mut pending = Pending::new(
                        t + dist(unit.x, unit.y, x, y) / 15.0,
                        x,
                        y,
                        0.0,
                        damage,
                        true,
                        true,
                        &unit.name,
                    );
                    pending.extra.hero_impact = Some("frost".to_owned());
                    pending.extra.duration =
                        col(battle, &name, &level, &["slow down duration"], 0.0);
                    pending.actor = Some(EntityRef::Unit(hero));
                    pending.target = Some(target);
                    battle.add_pending(pending);
                }
            }
            // heroes.py:840-842.
            "Metal Pants" => {
                let reduction =
                    col(battle, &name, &level, &["incoming damage reduction"], 0.0) / 100.0;
                let until = t + col(battle, &name, &level, &["ability duration"], 15.0);
                let kit = battle.unit_mut(hero).kit.as_mut().expect("hero kit");
                kit.reduction = reduction;
                kit.reduction_until = until;
            }
            "Portal Pendant" => portal(battle, hero, &level),
            "Rocket Backpack" => {
                let ability = battle.catalog.equipment_ability(&name, &level);
                let damage = game_float(ability, "ActAsPenetratingDamage");
                start_dash(battle, hero, damage);
            }
            // Official August patch: Flame Blower always fires in Dragon Duke's
            // pre-activation facing direction, even when paired with Rocket Backpack.
            "Flame Blower" => {
                let damage = col(battle, &name, &level, &["ability damage"], 0.0);
                let direction = pre_dash_facing;
                battle.unit_mut(hero).extra.flame_direction = Some(direction);
                let facing = crate::geom::py_atan2(direction.1, direction.0);
                let half_angle = (60.0 * (std::f64::consts::PI / 180.0)) / 2.0;
                let radius = battle.catalog.stats.attrs(&name).at("radius").f64();
                let mut targets = target_candidates(battle, false, true);
                targets.extend(
                    battle
                        .walls
                        .iter()
                        .filter(|wall| wall.alive)
                        .map(|wall| EntityRef::Wall(wall.id)),
                );
                for target in targets {
                    let (x, y) = battle.entity_position(target);
                    let unit = battle.unit(hero);
                    let angle = crate::geom::py_atan2(y - unit.y, x - unit.x);
                    let offset = ((angle - facing + std::f64::consts::PI)
                        .rem_euclid(2.0 * std::f64::consts::PI)
                        - std::f64::consts::PI)
                        .abs();
                    if offset <= half_angle && distance(battle, target, unit.x, unit.y) <= radius {
                        damage_target(battle, target, damage);
                    }
                }
            }
            // These pieces have passive effects only in Python's activate.
            "Electro Boots" | "Revenge Deck" | "Fire Heart" | "Rage Gem" | "Meteor Staff"
            | "Noble Iron" | "Vampstache" | "Snake Bracelet" | "Frozen Arrow"
            | "Monolith Arrow" | "Life Gem" | "Stick Horse" | "Royal Gem" | "Dark Crown"
            | "Electro Fangs" => {}
            _ => panic!("unsupported hero ability equipment {name}"),
        }
    }
    let name = battle.unit(hero).name.clone();
    battle.log_event(vec![
        round_decimal(t, 1).into(),
        "ability".into(),
        name.into(),
    ]);
}

// heroes.py:898-921: movement updates the fallback facing even without a target.
fn summon_facing(battle: &mut Battle, hero: UnitRef, target: Option<EntityRef>) -> f64 {
    let target_position = target.map(|target| battle.entity_position(target));
    let unit = battle.unit_mut(hero);
    let previous = unit.extra.summon_position.unwrap_or((unit.x, unit.y));
    if (unit.x, unit.y) != previous {
        unit.extra.summon_facing = Some((unit.x - previous.0, unit.y - previous.1));
    }
    unit.extra.summon_position = Some((unit.x, unit.y));
    let (mut dx, mut dy) = unit.extra.summon_facing.unwrap_or(unit.extra.facing);
    if let Some((x, y)) = target_position.filter(|position| *position != (unit.x, unit.y)) {
        dx = x - unit.x;
        dy = y - unit.y;
    }
    crate::geom::py_atan2(dy, dx)
}

fn summon_position(
    battle: &mut Battle,
    hero: UnitRef,
    target: Option<EntityRef>,
    index: i64,
    count: i64,
    behind: bool,
    radius: f64,
) -> (f64, f64) {
    let mut angle = summon_facing(battle, hero, target);
    if behind {
        angle += std::f64::consts::PI;
    }
    angle += std::f64::consts::PI * ((index as f64 + 0.5) / count as f64 - 0.5);
    let unit = battle.unit(hero);
    (
        unit.x + radius * crate::geom::py_cos(angle),
        unit.y + radius * crate::geom::py_sin(angle),
    )
}

// heroes.py:924-953: all pending impacts share this cast's diminishing counts.
fn boots_quake_hit(battle: &mut Battle, field: &mut Field) {
    for index in 0..battle.buildings.len() {
        let building = &battle.buildings[index];
        if !(building.alive
            && building.counted
            && (!building.hidden_tesla || building.revealed)
            && battle.t >= building.overgrown_until
            && building.edge_distance(field.x, field.y) <= field.radius)
        {
            continue;
        }
        let id = building.id;
        let target = EntityRef::Building(id);
        let cached = field
            .extra
            .quake_hits
            .iter()
            .find(|(key, _)| *key == target);
        let count = if let Some((_, count)) = cached {
            *count
        } else {
            battle.building_mut(id).eq_hits += 1;
            let count = battle.building(id).eq_hits;
            field.extra.quake_hits.push((target, count));
            count
        };
        let damage = battle.building(id).max_hp * field.value / (2 * count - 1) as f64;
        battle.hit_building(target, damage, None, "normal");
    }
    for defender in battle.defenders_near(field.x, field.y, field.radius) {
        let unit = battle.unit(defender);
        if unit.flying
            || unit.kind == Tag::TrapSkeleton
            || !unit.indirect_targetable(battle)
            || crate::effects::invulnerable(unit, battle.t)
        {
            continue;
        }
        let target = EntityRef::Unit(defender);
        let cached = field
            .extra
            .quake_hits
            .iter()
            .find(|(key, _)| *key == target);
        let count = if let Some((_, count)) = cached {
            *count
        } else {
            battle.unit_mut(defender).extra.eq_n += 1;
            let count = battle.unit(defender).extra.eq_n;
            field.extra.quake_hits.push((target, count));
            count
        };
        let damage = battle.unit(defender).max_hp * field.extra.troop / (2 * count - 1) as f64;
        battle.hit_unit(defender, damage, None, "normal", None);
    }
}

// heroes.py:956-1147: delayed blasts and Dark Orb's swept path.
pub fn projectile_impact(battle: &mut Battle, mut pending: Pending) {
    match pending
        .extra
        .hero_impact
        .as_deref()
        .expect("hero impact mode")
    {
        "boots_quake" => {
            let field = pending
                .extra
                .field
                .as_ref()
                .expect("Earthquake Boots field");
            boots_quake_hit(battle, &mut field.borrow_mut());
        }
        "lizard" => {
            let Some(EntityRef::Unit(actor)) = pending.actor else {
                panic!("Poison Lizard actor");
            };
            let Some(EntityRef::Unit(target)) = pending.target else {
                panic!("Poison Lizard target");
            };
            units::projectile_impact(battle, pending);
            if battle.unit(target).indirect_targetable(battle) {
                pets::poison_hit(battle, actor, target);
            }
        }
        "blast" => blast(
            battle,
            pending.x,
            pending.y,
            pending.radius,
            pending.damage,
            None,
            1.0,
            pending.effect == Some(Tag::Meteor),
        ),
        // heroes.py:845-855: subsequent puppet batches retain the scheduled clock.
        "puppet" => {
            let Some(EntityRef::Unit(hero)) = pending.actor else {
                panic!("puppet hero actor");
            };
            puppet(
                battle,
                hero,
                pending
                    .extra
                    .equipment
                    .as_deref()
                    .expect("puppet equipment"),
                pending.extra.level.as_ref().expect("puppet level"),
                pending.extra.first,
                Some(pending.at),
            );
        }
        "frost" => {
            let target = pending.target.expect("Frost Flake target");
            let targetable = battle.entity_alive(target)
                && match target {
                    EntityRef::Unit(unit) => battle.unit(unit).indirect_targetable(battle),
                    _ => true,
                };
            if targetable {
                damage_target(battle, target, pending.damage);
                let until = battle.t + pending.extra.duration;
                match target {
                    EntityRef::Building(id) => {
                        let building = battle.building_mut(id);
                        building.frozen_until = building.frozen_until.max(until);
                    }
                    EntityRef::Unit(id) => {
                        let unit = battle.unit_mut(id);
                        unit.frozen_until = unit.frozen_until.max(until);
                    }
                    _ => unreachable!("Frost Flake target"),
                }
            }
        }
        // heroes.py:1161-1180: continue bounces from the exact arrival deadline.
        "ball" => {
            let target = pending.target.expect("Spiky Ball target");
            (pending.x, pending.y) = battle.entity_position(target);
            if battle.entity_alive(target)
                && match target {
                    EntityRef::Unit(unit) => battle.unit(unit).indirect_targetable(battle),
                    _ => true,
                }
            {
                damage_target(battle, target, pending.damage);
            }
            pending.extra.remaining -= 1;
            if pending.extra.remaining == 0 {
                return;
            }
            let candidates = ball_targets(battle, &pending.extra.visited);
            let Some(target) = nearest_center(battle, &candidates, pending.x, pending.y) else {
                return;
            };
            pending.extra.visited.push(target);
            let (x, y) = battle.entity_position(target);
            let row = battle
                .catalog
                .game_data("projectiles", "BarbarianKingGearFootball", None);
            let speed = game_int(row, "Speed", 0) as f64 / 100.0;
            pending.at += dist(pending.x, pending.y, x, y) / speed;
            pending.target = Some(target);
            battle.add_pending(pending);
        }
        // heroes.py:883-917: sweep only the newly travelled segment each tick.
        "arrow" => {
            let (dx, dy) = pending.extra.direction.expect("Giant Arrow direction");
            let previous = pending.extra.travel;
            let speed = if pending.extra.speed > 0.0 {
                pending.extra.speed
            } else {
                let row = battle
                    .catalog
                    .game_data("projectiles", "QueenPierceProjectile", None);
                game_int(row, "Speed", 0) as f64 / 100.0
            };
            let travel = pending
                .extra
                .length
                .min((battle.t - pending.released_at.expect("Giant Arrow release")) * speed);
            let n_buildings = battle.buildings.len();
            let n_walls = battle.walls.len();
            let n_defenders = battle.defenders.len();
            let total = n_buildings + n_walls + n_defenders;
            for idx in 0..total {
                let target = if idx < n_buildings {
                    EntityRef::Building(battle.buildings[idx].id)
                } else if idx < n_buildings + n_walls {
                    EntityRef::Wall(battle.walls[idx - n_buildings].id)
                } else {
                    EntityRef::Unit(battle.defenders[idx - n_buildings - n_walls].reference())
                };
                if !battle.entity_alive(target) || pending.extra.visited.contains(&target) {
                    continue;
                }
                let half = match target {
                    EntityRef::Building(id) => {
                        let building = battle.building(id);
                        if !building.counted {
                            continue;
                        }
                        building.half_hit
                    }
                    EntityRef::Wall(id) => battle.walls[id.0].half_hit,
                    EntityRef::Unit(unit) => {
                        if !battle.unit(unit).indirect_targetable(battle) {
                            continue;
                        }
                        0.0
                    }
                    EntityRef::Trap(_) => unreachable!(),
                };
                let (x, y) = battle.entity_position(target);
                let (px, py) = (x - pending.x, y - pending.y);
                let along = px * dx + py * dy;
                if along + half >= previous
                    && along - half <= travel
                    && 0.0 < along
                    && along < pending.extra.length
                    && (px * dy - py * dx).abs() <= half + pending.radius
                {
                    pending.extra.visited.push(target);
                    if battle.params.arrow_building_damage
                        || !matches!(target, EntityRef::Building(_))
                    {
                        let ad = matches!(target, EntityRef::Building(id) if battle.building(id).key == "ad");
                        let amount =
                            clash_layout::tactical::air_opening::arrow_damage(pending.damage, ad);
                        damage_target(battle, target, amount);
                    }
                    if let EntityRef::Building(id) = target {
                        let b = battle.building(id);
                        let ad = !b.alive && b.key == "ad";
                        let sweeper = !b.alive && b.key == "sweeper";
                        if let Some(tel) = &mut battle.telemetry {
                            tel.data.arrow_air_defense_kills += u32::from(ad);
                            tel.data.arrow_sweeper_kills += u32::from(sweeper);
                        }
                    }
                }
            }
            if travel < pending.extra.length {
                pending.extra.travel = travel;
                pending.at = crate::geom::round6(battle.t + battle.dt);
                battle.add_pending(pending);
            }
        }
        "shield" => {
            if let Some(target) = pending.target {
                (pending.x, pending.y) = battle.entity_position(target);
                if battle.entity_alive(target) {
                    damage_target(battle, target, pending.damage);
                }
                pending.extra.remaining -= 1;
            }
            if pending.extra.remaining == 0 {
                return;
            }
            let mut candidates = targets(battle, true);
            candidates.retain(|target| !pending.extra.visited.contains(target));
            if candidates.is_empty() {
                candidates = targets(battle, false);
                candidates.retain(|target| !pending.extra.visited.contains(target));
            }
            let mut best = None;
            let mut closest = f64::INFINITY;
            for target in candidates {
                let distance = distance(battle, target, pending.x, pending.y);
                if best.is_none() || distance < closest {
                    best = Some(target);
                    closest = distance;
                }
            }
            let Some(target) = best else {
                let Some(EntityRef::Unit(hero)) = pending.actor else {
                    panic!("Seeking Shield actor must be a hero");
                };
                battle.unit_mut(hero).extra.shield_destination = Some((0.0, 0.0));
                return;
            };
            pending.extra.visited.push(target);
            let (x, y) = battle.entity_position(target);
            pending.at += dist(pending.x, pending.y, x, y) / 20.0;
            pending.target = Some(target);
            battle.add_pending(pending);
        }
        "orb" => {
            let at = battle.t.min(pending.extra.until);
            let travel = 0.0_f64.max(at - pending.extra.last_at) * pending.extra.speed;
            let (dx, dy) = pending.extra.direction.expect("Dark Orb direction");
            // heroes.py:1076-1094: indirect hits include invisible targets.
            let n_buildings = battle.buildings.len();
            let n_defenders = battle.defenders.len();
            for idx in 0..(n_buildings + n_defenders) {
                let target = if idx < n_buildings {
                    EntityRef::Building(battle.buildings[idx].id)
                } else {
                    EntityRef::Unit(battle.defenders[idx - n_buildings].reference())
                };
                if pending.extra.visited.contains(&target) {
                    continue;
                }
                match target {
                    EntityRef::Building(id) => {
                        let b = battle.building(id);
                        if !b.alive
                            || !b.counted && b.key != "th"
                            || battle.t < b.overgrown_until
                            || battle.t < b.extra.yellow_until
                            || b.key == "tesla" && !b.revealed
                        {
                            continue;
                        }
                    }
                    EntityRef::Unit(id) => {
                        let u = battle.unit(id);
                        if !u.indirect_targetable(battle)
                            || u.dash.is_some()
                            || battle.t < u.extra.yellow_until
                        {
                            continue;
                        }
                    }
                    _ => unreachable!("Dark Orb target"),
                }
                let (tx, ty) = battle.entity_position(target);
                let along = (tx - pending.x) * dx + (ty - pending.y) * dy;
                let along = travel.min(0.0_f64.max(along));
                let (x, y) = (pending.x + dx * along, pending.y + dy * along);
                if distance(battle, target, x, y) > pending.radius {
                    continue;
                }
                pending.extra.visited.push(target);
                damage_target(battle, target, pending.damage);
                let slow = 1.0 - pending.extra.slow;
                let Some(EntityRef::Unit(actor)) = pending.actor else {
                    panic!("Dark Orb actor must be a hero");
                };
                add_target_slow(
                    battle,
                    target,
                    StatusSource::Actor("Dark Orb".to_owned(), actor.id),
                    slow,
                    slow,
                    battle.t + pending.extra.duration,
                );
            }
            pending.x += dx * travel;
            pending.y += dy * travel;
            pending.extra.last_at = at;
            if at < pending.extra.until {
                pending.at = (battle.t + battle.dt).min(pending.extra.until);
                battle.add_pending(pending);
            }
        }
        // heroes.py:951-1097 defines all equipment/pet modes above.
        mode => panic!("unsupported hero projectile mode {mode}"),
    }
}

// heroes.py:873-884: all buildings precede targetable ground defenders.
fn ball_targets(battle: &Battle, hit: &[EntityRef]) -> Vec<EntityRef> {
    let buildings: Vec<_> = battle
        .buildings
        .iter()
        .map(|b| EntityRef::Building(b.id))
        .filter(|target| !hit.contains(target))
        .filter(
            |target| matches!(target, EntityRef::Building(id) if battle.building_targetable(*id)),
        )
        .collect();
    if !buildings.is_empty() {
        return buildings;
    }
    battle
        .defenders_pool()
        .filter(|u| {
            !hit.contains(&EntityRef::Unit(u.reference())) && !u.flying && u.targetable(battle)
        })
        .map(|u| EntityRef::Unit(u.reference()))
        .collect()
}

fn nearest_center(battle: &Battle, candidates: &[EntityRef], x: f64, y: f64) -> Option<EntityRef> {
    let mut best = None;
    let mut closest = f64::INFINITY;
    for &target in candidates {
        let (tx, ty) = battle.entity_position(target);
        let distance = dist(tx, ty, x, y);
        if best.is_none() || distance < closest {
            best = Some(target);
            closest = distance;
        }
    }
    best
}

fn add_target_slow(
    battle: &mut Battle,
    target: EntityRef,
    source: StatusSource,
    movement: f64,
    attack: f64,
    until: f64,
) {
    match target {
        EntityRef::Unit(unit) => {
            effects::add_slow(battle.unit_mut(unit), source, movement, attack, until);
        }
        EntityRef::Building(id) => {
            let slows = &mut battle.building_mut(id).extra.slows;
            let value = (movement, attack, until);
            if let Some((_, previous)) = slows.iter_mut().find(|(key, _)| *key == source) {
                *previous = value;
            } else {
                slows.push((source, value));
            }
        }
        _ => panic!("equipment slow requires a building or unit"),
    }
}

// heroes.py:887-911: building, wall, defender order; no visibility filter.
fn line(
    battle: &mut Battle,
    hero: UnitRef,
    target: Option<EntityRef>,
    length: f64,
    width: f64,
    damage: f64,
) {
    let unit = battle.unit(hero);
    let (x, y) = (unit.x, unit.y);
    let (dx, dy) = target.map_or(unit.extra.facing, |target| {
        let (tx, ty) = battle.entity_position(target);
        (tx - x, ty - y)
    });
    let magnitude = py_hypot(dx, dy);
    let magnitude = if magnitude == 0.0 { 1.0 } else { magnitude };
    // heroes.py:992-1022: normalize before multiplying along/cross distances.
    let mut pending = Pending::new(
        battle.t + battle.dt,
        x,
        y,
        width,
        damage,
        true,
        true,
        &unit.name,
    );
    let row = battle
        .catalog
        .game_data("projectiles", "QueenPierceProjectile", None);
    let speed = game_int(row, "Speed", 0) as f64 / 100.0;
    pending.extra.hero_impact = Some("arrow".to_owned());
    pending.extra.direction = Some((dx / magnitude, dy / magnitude));
    pending.extra.length = length;
    pending.extra.speed = speed;
    pending.actor = Some(EntityRef::Unit(hero));
    battle.add_pending(pending);
}

// heroes.py:1025-1083: preserve batch indices, spawn order and the scheduled clock.
fn puppet(
    battle: &mut Battle,
    hero: UnitRef,
    equipment: &str,
    equipment_level: &Level,
    first: i64,
    at: Option<f64>,
) {
    let (troop, count_column, level_column) = match equipment {
        "Barbarian Puppet" => ("Barbarian", "summoned barbarians", None),
        "Archer Puppet" => ("Archer", "summoned archers", None),
        "Hog Rider Puppet" => ("Hog Rider", "summoned hog riders", Some("hog rider level")),
        "Healer Puppet" => ("Healer", "summoned healers", Some("healer level")),
        "Lavaloon Puppet" => ("Lavaloon", "summoned lavaloons", Some("lavaloon level")),
        _ => unreachable!("puppet equipment"),
    };
    let t = battle.t;
    if equipment == "Hog Rider Puppet" && first == 0 {
        invisible(battle.unit_mut(hero), t + 1.0);
    }
    let count = col(battle, equipment, equipment_level, &[count_column], 1.0) as i64;
    let level = match level_column {
        Some(column) => Some(Level::Int(
            col(battle, equipment, equipment_level, &[column], 0.0) as i64,
        )),
        None => battle.plan.researched_level(troop).cloned().flatten(),
    };
    // heroes.py:1188-1200: Hog/Healer Puppets also use three-unit batches.
    let ability = match equipment {
        "Barbarian Puppet" => Some("BarbarianKingSpawnBarbarians"),
        "Archer Puppet" => Some("ArcherQueenSpawnArchers"),
        "Hog Rider Puppet" => Some("RCEquipSpawnHogs"),
        "Healer Puppet" => Some("ArcherQueenSpawnHealers"),
        "Lavaloon Puppet" => Some("GrandWardenSummonLavaloon"),
        _ => None,
    };
    let (batch, delay) = ability.map_or((count, 0.0), |name| {
        let row = battle.catalog.game_data("special_abilities", name, None);
        let batch = game_int(row, "SpawnnedTroopsPerHit", count);
        let delay = game_int(row, "SpawnDelayBetweenHitsMS", 0) as f64 / 1000.0;
        (batch, delay)
    });
    for index in first..(first + batch).min(count) {
        let (x, y) = if equipment == "Healer Puppet" {
            let target = battle.unit(hero).target;
            summon_position(battle, hero, target, index, count, true, 0.6)
        } else {
            let angle = 2.0 * std::f64::consts::PI * index as f64 / count.max(1) as f64;
            let unit = battle.unit(hero);
            (
                unit.x + 0.6 * crate::geom::py_cos(angle),
                unit.y + 0.6 * crate::geom::py_sin(angle),
            )
        };
        let unit = battle.unit(hero);
        let summon = battle.spawn(
            troop,
            Team::Atk,
            x,
            y,
            SpawnOptions {
                level: level.clone(),
                kind: Tag::Summon,
                group: unit.group.clone(),
                town_hall: Some(battle.plan.town_hall()),
                ..Default::default()
            },
        );
        if equipment == "Archer Puppet" {
            let duration = col(
                battle,
                equipment,
                equipment_level,
                &["archer invisibility duration"],
                6.0,
            );
            invisible(battle.unit_mut(summon), t + duration);
        }
        if equipment == "Barbarian Puppet" {
            let damage = 1.0
                + col(
                    battle,
                    equipment,
                    equipment_level,
                    &["barbarian damage increase"],
                    0.0,
                ) / 100.0;
            let speed = col(
                battle,
                equipment,
                equipment_level,
                &["barbarian speed increase"],
                0.0,
            ) / 8.0;
            units::add_rage(
                battle.unit_mut(summon),
                StatusSource::Name(equipment.to_owned()),
                damage,
                speed,
                t + 20.0,
            );
        }
    }
    if first + batch < count {
        let u = battle.unit(hero);
        let mut pending = Pending::new(
            at.unwrap_or(battle.t) + delay,
            u.x,
            u.y,
            0.0,
            0.0,
            false,
            false,
            &u.name,
        );
        pending.extra.hero_impact = Some("puppet".to_owned());
        pending.extra.equipment = Some(equipment.to_owned());
        pending.extra.level = Some(equipment_level.clone());
        pending.extra.first = first + batch;
        pending.actor = Some(EntityRef::Unit(hero));
        battle.add_pending(pending);
    }
}

// heroes.py:947-977: suspend the pet without changing its identity.
pub fn start_dash(battle: &mut Battle, hero: UnitRef, damage: f64) {
    // heroes.py:1231-1232: end Ice Block's freeze while retaining its reduction.
    let t = battle.t;
    let unit = battle.unit_mut(hero);
    unit.frozen_until = unit.frozen_until.min(t);
    let world = battle.catalog.world as f64;
    let unit = battle.unit(hero);
    let (mut dx, mut dy) = (world / 2.0 - unit.x, world / 2.0 - unit.y);
    let mut distance = py_hypot(dx, dy);
    if distance == 0.0 {
        (dx, dy) = unit.extra.facing;
        distance = py_hypot(dx, dy);
    }
    dx /= distance;
    dy /= distance;
    let mut limits = Vec::new();
    for (position, direction) in [(unit.x, dx), (unit.y, dy)] {
        if direction > 0.0 {
            limits.push((world - 0.5 - position) / direction);
        } else if direction < 0.0 {
            limits.push((0.5 - position) / direction);
        }
    }
    let travel = 0.0_f64.max(limits.into_iter().reduce(f64::min).expect("dash direction"));
    let pet = unit.pet.filter(|pet| battle.unit(*pet).alive);
    let dash = Dash {
        direction: (dx, dy),
        until: battle.t + travel / 15.0,
        end: (unit.x + dx * travel, unit.y + dy * travel),
        hit: Vec::new(),
        damage,
        pet,
    };
    let unit = battle.unit_mut(hero);
    unit.extra.facing = (dx, dy);
    unit.dash = Some(dash);
    if let Some(pet) = pet {
        let pet_team = pet.team;
        let pet = battle.unit_mut(pet);
        pet.extra.suspended = true;
        pet.in_pool = false;
        if pet_team == Team::Atk {
            battle.buckets_dirty = true;
        }
    }
}

// heroes.py:980-988: Python appends the returning pet at the list tail.
pub fn end_dash(battle: &mut Battle, hero: UnitRef) {
    let pet = battle.unit_mut(hero).dash.take().expect("active dash").pet;
    if let Some(pet) = pet {
        let (x, y) = (battle.unit(hero).x, battle.unit(hero).y);
        let unit = battle.unit_mut(pet);
        unit.extra.suspended = false;
        if unit.alive {
            unit.x = x;
            unit.y = y;
            if !unit.in_pool {
                unit.in_pool = true;
                battle.attacker_order.retain(|reference| *reference != pet);
                battle.attacker_order.push(pet);
            }
            if pet.team == Team::Atk {
                battle.insert_into_bucket(pet);
                battle.buckets_dirty = true;
            }
        }
    }
}

// heroes.py:991-1011.
pub fn dash_step(battle: &mut Battle, hero: UnitRef) {
    let t = battle.t;
    let dt = battle.dt;
    if t < battle.unit(hero).extra.pushed_until {
        if let Some(dash) = battle.unit_mut(hero).dash.as_mut() {
            dash.until += dt;
        }
        return;
    }
    let prev_bucket = battle.bucket_of(hero);
    let dash = battle.unit(hero).dash.as_ref().expect("active dash");
    let remaining = 0.0_f64.max(dash.until - t);
    let step = 15.0 * battle.dt.min(remaining);
    let (dx, dy) = dash.direction;
    let unit = battle.unit_mut(hero);
    unit.x += dx * step;
    unit.y += dy * step;
    if hero.team == Team::Atk {
        battle.update_bucket(hero, prev_bucket);
        battle.buckets_dirty = true;
    }
    for index in 0..battle.buildings.len() {
        let building = &battle.buildings[index];
        let unit = battle.unit(hero);
        let dash = unit.dash.as_ref().expect("active dash");
        let target = EntityRef::Building(building.id);
        if building.alive
            && (!building.hidden_tesla || building.revealed)
            && !dash.hit.contains(&target)
            && building.edge_distance(unit.x, unit.y)
                <= clash_layout::tactical::air_opening::BACKPACK_RADIUS
        {
            let damage = dash.damage;
            battle
                .unit_mut(hero)
                .dash
                .as_mut()
                .expect("active dash")
                .hit
                .push(target);
            if battle.params.backpack_building_damage {
                battle.hit_building(target, damage, None, "normal");
            }
        }
    }
    let unit = battle.unit(hero);
    for defender in battle.defenders_near(unit.x, unit.y, 1.0) {
        let dash = battle.unit(hero).dash.as_ref().expect("active dash");
        let target = EntityRef::Unit(defender);
        let unit = battle.unit(defender);
        if !dash.hit.contains(&target) && unit.alive && !unit.underground {
            let damage = dash.damage;
            battle
                .unit_mut(hero)
                .dash
                .as_mut()
                .expect("active dash")
                .hit
                .push(target);
            battle.hit_unit(
                defender,
                damage,
                None,
                "normal",
                Some(EntityRef::Unit(hero)),
            );
        }
    }
    let dash = battle.unit(hero).dash.as_ref().expect("active dash");
    if t + battle.dt >= dash.until {
        let prev_bucket = battle.bucket_of(hero);
        let (x, y) = dash.end;
        let unit = battle.unit_mut(hero);
        unit.x = x;
        unit.y = y;
        if hero.team == Team::Atk {
            battle.update_bucket(hero, prev_bucket);
            battle.buckets_dirty = true;
        }
        end_dash(battle, hero);
    }
}

// heroes.py:1014-1053.
pub fn distance(battle: &Battle, target: EntityRef, x: f64, y: f64) -> f64 {
    match target {
        EntityRef::Unit(unit) => battle.unit(unit).dist(x, y),
        EntityRef::Building(id) => battle.building(id).edge_distance(x, y),
        EntityRef::Wall(id) => battle.walls[id.0].edge_distance(x, y),
        EntityRef::Trap(_) => panic!("hero distance to trap"),
    }
}

pub fn targets(battle: &Battle, defenses: bool) -> Vec<EntityRef> {
    target_candidates(battle, defenses, false)
}

// heroes.py:_targets: indirect equipment damage may reach invisible targets.
fn target_candidates(battle: &Battle, defenses: bool, indirect: bool) -> Vec<EntityRef> {
    let mut result: Vec<_> = battle
        .buildings
        .iter()
        .filter(|building| {
            let targetable = if indirect {
                building.alive
                    && (building.counted || building.key == "th")
                    && battle.t >= building.overgrown_until
                    && battle.t >= building.extra.yellow_until
                    && (building.key != "tesla" || building.revealed)
            } else {
                battle.building_targetable(building.id)
            };
            targetable && (!defenses || battle.is_defense_target(building.id))
        })
        .map(|building| EntityRef::Building(building.id))
        .collect();
    result.extend(
        battle
            .defenders_pool()
            .filter(|u| {
                if defenses && !Battle::is_defending_warden_statue(u) {
                    return false;
                }
                if indirect {
                    u.indirect_targetable(battle)
                        && u.dash.is_none()
                        && battle.t >= u.extra.yellow_until
                } else {
                    u.targetable(battle)
                }
            })
            .map(|u| EntityRef::Unit(u.reference())),
    );
    result
}

pub fn damage_target(battle: &mut Battle, target: EntityRef, damage: f64) {
    if let EntityRef::Unit(unit) = target {
        battle.hit_unit(unit, damage, None, "normal", None);
    } else {
        battle.hit_building(target, damage, None, "normal");
    }
}

pub fn blast(
    battle: &mut Battle,
    x: f64,
    y: f64,
    radius: f64,
    damage: f64,
    exclude: Option<EntityRef>,
    hero_mult: f64,
    walls: bool,
) {
    let targets: Vec<_> = battle
        .buildings
        .iter()
        .map(|b| EntityRef::Building(b.id))
        .chain(
            battle
                .defenders_pool()
                .map(|u| EntityRef::Unit(u.reference())),
        )
        .collect();
    for target in targets {
        if Some(target) == exclude || !battle.entity_alive(target) {
            continue;
        }
        let hero = match target {
            EntityRef::Unit(unit) => {
                let unit = battle.unit(unit);
                if unit.underground {
                    continue;
                }
                unit.is_hero
            }
            EntityRef::Building(id) => {
                if !battle.building(id).counted {
                    continue;
                }
                false
            }
            _ => unreachable!(),
        };
        if distance(battle, target, x, y) <= radius {
            damage_target(
                battle,
                target,
                if hero { damage * hero_mult } else { damage },
            );
        }
    }
    if walls {
        for index in 0..battle.walls.len() {
            let wall = &battle.walls[index];
            if wall.alive && wall.edge_distance(x, y) <= radius {
                let id = wall.id;
                damage_target(battle, EntityRef::Wall(id), damage);
            }
        }
    }
}

mod auras_portal;
pub use auras_portal::*;
