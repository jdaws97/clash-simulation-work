//! General evolvable TH17 Army Genome + Legality Repair + Diversity Descriptor.
//!
//! Represents ANY legal Clash of Clans army composition (troops, brewed spells,
//! siege machine, Clan Castle troops & spells, 4 heroes with 2 equipment + 1 pet
//! each, and tactical parameters) without hardcoded meta archetype lock-in.

use std::collections::BTreeMap;

use clash_data::json::Json;
use clash_data::stats::Stats;
use serde::{Deserialize, Serialize};

use crate::armies::{array, is_siege, object, put, string};
use crate::meta_v2::MetaBuildSpec;
use crate::plans::{flag, number, text};

/// Deterministic SplitMix64 PRNG local to army evolution.
#[derive(Clone, Debug)]
pub struct ArmyRng(u64);

impl ArmyRng {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() % bound as u64) as usize
        }
    }

    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64))
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.next_f64() < p
    }

    pub fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.next_usize(slice.len())]
    }
}

pub const TH17_CAMP_CAP: i64 = 340;
pub const TH17_SPELL_CAP: i64 = 11;
pub const TH17_CC_TROOP_CAP: i64 = 55;
pub const TH17_CC_SPELL_CAP: i64 = 3;

pub const GROUND_CORE_TROOPS: &[&str] = &[
    "Root Rider",
    "Thrower",
    "Super Bowler",
    "Super Yeti",
    "Meteor Golem",
    "Electro Titan",
    "Ruin Witch",
    "Valkyrie",
    "Super Valkyrie",
    "Hog Rider",
    "Miner",
];

pub const AIR_CORE_TROOPS: &[&str] = &[
    "Dragon",
    "Dragon Rider",
    "Electro Dragon",
    "Balloon",
    "Rocket Balloon",
    "Lava Hound",
    "Super Minion",
    "Baby Dragon",
];

pub const SUPPORT_TROOPS: &[&str] = &[
    "Healer",
    "Druid",
    "Apprentice Warden",
    "Ice Golem",
    "Headhunter",
    "Super Wall Breaker",
    "Super Barbarian",
    "Wizard",
    "Baby Dragon",
    "Balloon",
    "Minion",
    "Archer",
];

pub const CC_TROOP_POOL: &[&str] = &[
    "Root Rider",
    "Super Yeti",
    "Dragon",
    "Dragon Rider",
    "Balloon",
    "Valkyrie",
    "Thrower",
    "Ice Golem",
    "Baby Dragon",
    "Headhunter",
    "Minion",
    "Archer",
];

pub const SIEGES: &[&str] = &[
    "Siege Barracks",
    "Battle Blimp",
    "Log Launcher",
    "Flame Flinger",
    "Stone Slammer",
    "Troop Launcher",
    "Sky Wagon",
    "Battle Drill",
    "Wall Wrecker",
];

pub const BREWED_SPELLS: &[&str] = &[
    "Rage Spell",
    "Freeze Spell",
    "Invisibility Spell",
    "Recall Spell",
    "Overgrowth Spell",
    "Earthquake Spell",
    "Lightning Spell",
    "Clone Spell",
    "Healing Spell",
    "Haste Spell",
    "Poison Spell",
    "Revive Spell",
    "Totem Spell",
    "Ice Block Spell",
];

pub const CC_SPELLS: &[&str] = &[
    "Rage Spell",
    "Freeze Spell",
    "Poison Spell",
    "Invisibility Spell",
    "Earthquake Spell",
    "Overgrowth Spell",
    "Clone Spell",
    "Revive Spell",
    "Totem Spell",
    "Ice Block Spell",
];

pub const HEROES: &[&str] = &[
    "Barbarian King",
    "Archer Queen",
    "Grand Warden",
    "Royal Champion",
    "Minion Prince",
    "Dragon Duke",
];

pub const PETS: &[&str] = &[
    "Spirit Fox",
    "Frosty",
    "Unicorn",
    "Phoenix",
    "Electro Owl",
    "Angry Jelly",
    "Sneezy",
    "Greedy Raven",
];

pub fn hero_equipment_pool(hero: &str) -> &'static [&'static str] {
    match hero {
        "Barbarian King" => &["Spiky Ball", "Earthquake Boots"],
        "Archer Queen" => &[
            "Magic Mirror",
            "Action Figure",
            "Giant Arrow",
            "Healer Puppet",
            "Frozen Arrow",
        ],
        "Grand Warden" => &[
            "Eternal Tome",
            "Healing Tome",
            "Rage Gem",
            "Life Gem",
            "Fireball",
            "Heroic Torch",
        ],
        "Royal Champion" => &["Electro Boots", "Rocket Spear", "Haste Vial"],
        "Minion Prince" => &["Dark Orb", "Meteor Staff"],
        "Dragon Duke" => &["Electro Fangs", "Fire Heart", "Rocket Backpack"],
        _ => &["Spiky Ball", "Earthquake Boots"],
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeroSlot {
    pub hero: String,
    pub equipment: [String; 2],
    pub pet: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmyGenome {
    pub id: String,
    pub name: String,
    pub th: i64,
    pub warden_mode: String,
    pub troops: Vec<(String, i64)>,
    pub spells: Vec<(String, i64)>,
    pub siege: String,
    pub cc_troops: Vec<(String, i64)>,
    pub cc_spells: Vec<(String, i64)>,
    pub heroes: Vec<HeroSlot>,
    #[serde(default)]
    pub charge_hero: Option<String>,
    #[serde(default = "default_tempo")]
    pub tempo_scale: f64,
    #[serde(default)]
    pub preferred_opener: Option<String>,
}

fn default_tempo() -> f64 {
    1.0
}

/// Behavioral niche descriptor for keeping a diverse army archive during co-evolution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmyDescriptor {
    pub air_ratio: f64,
    pub primary_troop: String,
    pub siege: String,
    pub opener_style: String,
}

impl ArmyDescriptor {
    pub fn niche_key(&self) -> String {
        let domain = if self.air_ratio >= 0.65 {
            "air"
        } else if self.air_ratio <= 0.35 {
            "ground"
        } else {
            "hybrid"
        };
        format!("{domain}|{}|{}", self.primary_troop, self.opener_style)
    }
}

fn is_available_at_th(stats: &Stats, name: &str, th: i64) -> bool {
    if stats.max_level(name, th).is_none() {
        return false;
    }
    let attrs = stats.attrs(name);
    for (req_field, building) in [
        ("Barracks Level Required", "Barracks"),
        ("Dark Barracks Level Required", "Dark Barracks"),
        ("Workshop Level Required", "Workshop"),
        ("Spell Factory Level Required", "Spell Factory"),
        ("Dark Spell Factory Level Required", "Dark Spell Factory"),
    ] {
        let need = number(attrs, req_field, 0.0).round() as i64;
        if need > 0 && stats.max_level(building, th).unwrap_or(0) < need {
            return false;
        }
    }
    true
}

fn is_camp_troop_kind(stats: &Stats, name: &str) -> bool {
    let rec = stats.record(name);
    matches!(text(rec, "kind", ""), "troop" | "super_troop")
}

fn is_super_troop(stats: &Stats, name: &str) -> bool {
    let rec = stats.record(name);
    flag(rec, "super") || text(rec, "kind", "") == "super_troop"
}

fn filter_pool<'a>(stats: &Stats, pool: &'a [&'a str], th: i64) -> Vec<&'a str> {
    pool.iter()
        .copied()
        .filter(|&n| is_available_at_th(stats, n, th))
        .collect()
}

fn housing_of(stats: &Stats, name: &str) -> i64 {
    number(stats.attrs(name), "housing", 0.0).round() as i64
}

fn is_flying_troop(stats: &Stats, name: &str) -> bool {
    flag(stats.attrs(name), "is_flying")
}

fn is_siege_name(name: &str) -> bool {
    is_siege(name)
}

fn is_spell_name(name: &str) -> bool {
    name.ends_with("Spell")
}

fn cc_spell_cap_for_th(th: i64) -> i64 {
    match th {
        ..=17 => TH17_CC_SPELL_CAP,
        _ => 4,
    }
}

fn camp_cap_for_th(th: i64) -> i64 {
    match th {
        ..=16 => 320,
        17 => TH17_CAMP_CAP,
        _ => 352,
    }
}

fn cc_troop_cap_for_th(th: i64) -> i64 {
    match th {
        ..=16 => 50,
        17 | 18 => TH17_CC_TROOP_CAP,
        _ => 60,
    }
}

impl ArmyGenome {
    /// Convert any pinned `MetaBuildSpec` anchor into an `ArmyGenome`.
    pub fn from_meta_spec(spec: &MetaBuildSpec) -> Self {
        let mut siege = "Siege Barracks".to_owned();
        let mut cc_troops = Vec::new();
        let mut cc_spells = Vec::new();
        for &(name, count) in spec.cc {
            if is_siege_name(name) {
                siege = name.to_owned();
            } else if is_spell_name(name) {
                cc_spells.push((name.to_owned(), count));
            } else {
                cc_troops.push((name.to_owned(), count));
            }
        }
        let heroes = spec
            .loadouts
            .iter()
            .map(|k| HeroSlot {
                hero: k.hero.to_owned(),
                equipment: [k.equipment[0].to_owned(), k.equipment[1].to_owned()],
                pet: k.pet.to_owned(),
            })
            .collect();
        Self {
            id: spec.id(),
            name: spec.name.to_owned(),
            th: spec.th,
            warden_mode: spec.warden_mode.to_owned(),
            troops: spec
                .troops
                .iter()
                .map(|&(n, c)| (n.to_owned(), c))
                .collect(),
            spells: spec
                .spells
                .iter()
                .map(|&(n, c)| (n.to_owned(), c))
                .collect(),
            siege,
            cc_troops,
            cc_spells,
            heroes,
            charge_hero: spec.charge_hero.map(str::to_owned),
            tempo_scale: 1.0,
            preferred_opener: None,
        }
    }

    /// Sample a brand-new, diverse, 100% legal TH17 `ArmyGenome`.
    pub fn random_th17(stats: &Stats, rng: &mut ArmyRng, id: impl Into<String>) -> Self {
        let id = id.into();
        let air_bias = rng.next_f64();
        let is_air = air_bias > 0.52;
        let is_hybrid = (0.42..=0.58).contains(&air_bias);

        let air_pool = filter_pool(stats, AIR_CORE_TROOPS, 17);
        let ground_pool = filter_pool(stats, GROUND_CORE_TROOPS, 17);
        let support_pool = filter_pool(stats, SUPPORT_TROOPS, 17);
        let spell_pool = filter_pool(stats, BREWED_SPELLS, 17);
        let siege_pool = filter_pool(stats, SIEGES, 17);
        let cc_pool = filter_pool(stats, CC_TROOP_POOL, 17);
        let cc_spell_pool = filter_pool(stats, CC_SPELLS, 17);
        let hero_pool = filter_pool(stats, HEROES, 17);
        let pet_pool = filter_pool(stats, PETS, 17);

        let core_pool = if is_air { &air_pool } else { &ground_pool };
        let primary = (*rng.pick(core_pool)).to_owned();
        let secondary = if is_hybrid {
            let other = if is_air { &ground_pool } else { &air_pool };
            (*rng.pick(other)).to_owned()
        } else {
            (*rng.pick(core_pool)).to_owned()
        };

        let mut troops: Vec<(String, i64)> = Vec::new();
        let mut budget = TH17_CAMP_CAP;
        // Allocate 45%-70% of camp to primary core troop.
        let p_cost = housing_of(stats, &primary).max(1);
        let p_target = (TH17_CAMP_CAP as f64 * (0.45 + rng.next_f64() * 0.25)) as i64;
        let p_cnt = (p_target / p_cost).max(1);
        troops.push((primary.clone(), p_cnt));
        budget -= p_cnt * p_cost;

        // Optional secondary core troop (15%-30%).
        if secondary != primary && rng.chance(0.75) {
            let s_cost = housing_of(stats, &secondary).max(1);
            let s_target = ((budget as f64) * (0.30 + rng.next_f64() * 0.35)) as i64;
            let s_cnt = (s_target / s_cost).min(budget / s_cost);
            if s_cnt > 0 {
                troops.push((secondary, s_cnt));
                budget -= s_cnt * s_cost;
            }
        }

        // Support + utility troops (Healers, Super WB, Ice Golem, Headhunters, cleanup).
        let n_support = 2 + rng.next_usize(4);
        for _ in 0..n_support {
            if budget < 4 || support_pool.is_empty() {
                break;
            }
            let sup = *rng.pick(&support_pool);
            let cost = housing_of(stats, sup).max(1);
            if cost > budget {
                continue;
            }
            let max_n = (budget / cost).min(if sup == "Healer" { 5 } else { 4 });
            let n = 1 + rng.next_usize(max_n as usize);
            troops.push((sup.to_owned(), n as i64));
            budget -= n as i64 * cost;
        }

        // Brewed spells up to 11 housing space with occasional coherent opener packages
        // (Invis RC-charge, Clone-Blimp, Totem push, Overgrowth/Recall, or free uniform mix).
        let mut spells = Vec::new();
        let mut s_budget = TH17_SPELL_CAP;
        let pkg_roll = rng.next_f64();
        let mut preferred_siege: Option<&str> = None;
        if pkg_roll < 0.22 {
            // RC-Invis charge package (6-8 Invis + Recall + support)
            let inv_n = 6 + rng.next_usize(3) as i64;
            spells.push(("Invisibility Spell".to_owned(), inv_n));
            s_budget -= inv_n;
            if s_budget >= 2 && rng.chance(0.75) {
                spells.push(("Recall Spell".to_owned(), 1));
                s_budget -= 2;
            }
        } else if pkg_roll < 0.37 && is_air {
            // Clone-Blimp package
            let clone_n = 2;
            spells.push(("Clone Spell".to_owned(), clone_n));
            s_budget -= clone_n * 3;
            preferred_siege = Some("Battle Blimp");
        } else if pkg_roll < 0.52 && is_available_at_th(stats, "Totem Spell", 17) {
            // Totem spam / mixed control package
            let tot_n = 4 + rng.next_usize(4) as i64;
            spells.push(("Totem Spell".to_owned(), tot_n));
            s_budget -= tot_n;
        } else if pkg_roll < 0.65 {
            // Overgrowth + Rage/Freeze funneling package
            spells.push(("Overgrowth Spell".to_owned(), 1));
            s_budget -= 2;
            spells.push(("Rage Spell".to_owned(), 2));
            s_budget -= 4;
        }
        for _ in 0..8 {
            if s_budget <= 0 || spell_pool.is_empty() {
                break;
            }
            let sp = *rng.pick(&spell_pool);
            let cost = housing_of(stats, sp).max(1);
            if cost > s_budget {
                continue;
            }
            let max_n = (s_budget / cost).min(if sp == "Invisibility Spell" { 6 } else { 3 });
            let n = 1 + rng.next_usize(max_n as usize);
            spells.push((sp.to_owned(), n as i64));
            s_budget -= n as i64 * cost;
        }

        let siege = preferred_siege
            .filter(|&s| siege_pool.contains(&s))
            .unwrap_or_else(|| *rng.pick(&siege_pool))
            .to_owned();
        let mut cc_troops = Vec::new();
        let mut cc_budget = TH17_CC_TROOP_CAP;
        for _ in 0..3 {
            if cc_budget < 5 || cc_pool.is_empty() {
                break;
            }
            let ct = *rng.pick(&cc_pool);
            let cost = housing_of(stats, ct).max(1);
            if cost <= cc_budget {
                let n = (cc_budget / cost).clamp(1, 2);
                cc_troops.push((ct.to_owned(), n));
                cc_budget -= n * cost;
            }
        }

        let mut cc_spells = Vec::new();
        let mut cs_budget = TH17_CC_SPELL_CAP;
        for _ in 0..3 {
            if cs_budget <= 0 || cc_spell_pool.is_empty() {
                break;
            }
            let cs = *rng.pick(&cc_spell_pool);
            let cost = housing_of(stats, cs).max(1);
            if cost <= cs_budget {
                cc_spells.push((cs.to_owned(), 1));
                cs_budget -= cost;
            }
        }

        // Always include Grand Warden + 3 distinct other heroes.
        let mut hero_names = vec!["Grand Warden".to_owned()];
        let others: Vec<&str> = hero_pool
            .iter()
            .copied()
            .filter(|&h| h != "Grand Warden")
            .collect();
        while hero_names.len() < 4 {
            let h = (*rng.pick(&others)).to_owned();
            if !hero_names.contains(&h) {
                hero_names.push(h);
            }
        }
        let mut used_pets: Vec<String> = Vec::new();
        let mut heroes = Vec::with_capacity(4);
        for h in hero_names {
            let eq_pool = filter_pool(stats, hero_equipment_pool(&h), 17);
            let e0 = (*rng.pick(&eq_pool)).to_owned();
            let mut e1 = (*rng.pick(&eq_pool)).to_owned();
            if eq_pool.len() > 1 {
                while e1 == e0 {
                    e1 = (*rng.pick(&eq_pool)).to_owned();
                }
            }
            let mut pet = (*rng.pick(&pet_pool)).to_owned();
            while used_pets.contains(&pet) {
                pet = (*rng.pick(&pet_pool)).to_owned();
            }
            used_pets.push(pet.clone());
            heroes.push(HeroSlot {
                hero: h,
                equipment: [e0, e1],
                pet,
            });
        }

        let mut g = Self {
            id: id.clone(),
            name: format!("Evolved {primary} ({id})"),
            th: 17,
            warden_mode: if is_air { "air" } else { "ground" }.to_owned(),
            troops,
            spells,
            siege,
            cc_troops,
            cc_spells,
            heroes,
            charge_hero: None,
            tempo_scale: 0.85 + rng.next_f64() * 0.30,
            preferred_opener: None,
        };
        g.repair(stats);
        g
    }

    /// Apply 1-2 targeted structural mutations (troops, spells, siege, equipment, pets, heroes).
    pub fn mutate(&self, stats: &Stats, rng: &mut ArmyRng, new_id: impl Into<String>) -> Self {
        let mut child = self.clone();
        child.id = new_id.into();
        let n_ops = 1 + usize::from(rng.chance(0.45));
        for _ in 0..n_ops {
            match rng.next_usize(7) {
                0 => {
                    // Swap or add a troop entry.
                    let all_air = child.warden_mode == "air";
                    let pool = if rng.chance(0.35) {
                        SUPPORT_TROOPS
                    } else if all_air ^ rng.chance(0.20) {
                        AIR_CORE_TROOPS
                    } else {
                        GROUND_CORE_TROOPS
                    };
                    let new_troop = (*rng.pick(pool)).to_owned();
                    if !child.troops.is_empty() && rng.chance(0.65) {
                        let idx = rng.next_usize(child.troops.len());
                        let old_cost =
                            housing_of(stats, &child.troops[idx].0).max(1) * child.troops[idx].1;
                        let new_cost = housing_of(stats, &new_troop).max(1);
                        let new_cnt = (old_cost / new_cost).max(1);
                        child.troops[idx] = (new_troop, new_cnt);
                    } else {
                        child.troops.push((new_troop, 2));
                    }
                }
                1 => {
                    // Rebalance troop counts.
                    if child.troops.len() >= 2 {
                        let a = rng.next_usize(child.troops.len());
                        let b = rng.next_usize(child.troops.len());
                        if a != b {
                            child.troops[a].1 += 1 + rng.next_usize(2) as i64;
                            child.troops[b].1 = (child.troops[b].1 - 1).max(0);
                        }
                    }
                }
                2 => {
                    // Mutate brewed spells.
                    let sp = (*rng.pick(BREWED_SPELLS)).to_owned();
                    if !child.spells.is_empty() && rng.chance(0.70) {
                        let idx = rng.next_usize(child.spells.len());
                        child.spells[idx] = (sp, 1 + rng.next_usize(2) as i64);
                    } else {
                        child.spells.push((sp, 1));
                    }
                }
                3 => {
                    // Swap Siege Machine & adjust CC cargo/spells.
                    child.siege = (*rng.pick(SIEGES)).to_owned();
                    if rng.chance(0.6) {
                        let ct = (*rng.pick(CC_TROOP_POOL)).to_owned();
                        child.cc_troops = vec![(ct, 2)];
                    }
                    if rng.chance(0.5) {
                        let cs = (*rng.pick(CC_SPELLS)).to_owned();
                        child.cc_spells = vec![(cs, 1)];
                    }
                }
                4 => {
                    // Mutate one hero's equipment slot.
                    if !child.heroes.is_empty() {
                        let hi = rng.next_usize(child.heroes.len());
                        let pool = hero_equipment_pool(&child.heroes[hi].hero);
                        if pool.len() >= 2 {
                            let slot = rng.next_usize(2);
                            let other = &child.heroes[hi].equipment[1 - slot];
                            let mut cand = (*rng.pick(pool)).to_owned();
                            while &cand == other {
                                cand = (*rng.pick(pool)).to_owned();
                            }
                            child.heroes[hi].equipment[slot] = cand;
                        }
                    }
                }
                5 => {
                    // Swap pets or substitute one non-Warden hero.
                    if child.heroes.len() == 4 && rng.chance(0.55) {
                        let hi = rng.next_usize(4);
                        let new_pet = (*rng.pick(PETS)).to_owned();
                        if let Some(other) = child.heroes.iter().position(|s| s.pet == new_pet) {
                            let old_pet = child.heroes[hi].pet.clone();
                            child.heroes[other].pet = old_pet;
                        }
                        child.heroes[hi].pet = new_pet;
                    } else if let Some(hi) =
                        child.heroes.iter().position(|s| s.hero != "Grand Warden")
                    {
                        let cand_hero = (*rng.pick(HEROES)).to_owned();
                        if !child.heroes.iter().any(|s| s.hero == cand_hero) {
                            let pool = hero_equipment_pool(&cand_hero);
                            let e0 = pool[0].to_owned();
                            let e1 = pool[1 % pool.len()].to_owned();
                            child.heroes[hi].hero = cand_hero;
                            child.heroes[hi].equipment = [e0, e1];
                        }
                    }
                }
                _ => {
                    // Adjust tactical tempo or toggle Warden mode.
                    child.tempo_scale =
                        (child.tempo_scale + (rng.next_f64() - 0.5) * 0.24).clamp(0.75, 1.25);
                    if rng.chance(0.35) {
                        child.warden_mode = if child.warden_mode == "air" {
                            "ground".to_owned()
                        } else {
                            "air".to_owned()
                        };
                    }
                }
            }
        }
        child.repair(stats);
        let desc = child.descriptor(stats);
        child.name = format!("Evolved {} ({})", desc.primary_troop, child.id);
        child
    }

    /// Combine troop core from `self` with spells/heroes/siege from `other`.
    pub fn crossover(
        &self,
        other: &Self,
        stats: &Stats,
        rng: &mut ArmyRng,
        new_id: impl Into<String>,
    ) -> Self {
        let mut child = self.clone();
        child.id = new_id.into();
        if rng.chance(0.5) {
            child.spells = other.spells.clone();
        }
        if rng.chance(0.5) {
            child.siege = other.siege.clone();
            child.cc_troops = other.cc_troops.clone();
            child.cc_spells = other.cc_spells.clone();
        }
        if rng.chance(0.5) {
            child.heroes = other.heroes.clone();
        }
        child.tempo_scale = 0.5 * (self.tempo_scale + other.tempo_scale);
        child.repair(stats);
        let desc = child.descriptor(stats);
        child.name = format!("Cross {} ({})", desc.primary_troop, child.id);
        child
    }

    /// Deterministically enforce exact TH housing/spell/CC/hero/equipment/pet legality.
    pub fn repair(&mut self, stats: &Stats) {
        let camp_cap = camp_cap_for_th(self.th);
        let cc_cap = cc_troop_cap_for_th(self.th);
        let cc_spell_cap = cc_spell_cap_for_th(self.th);

        let th = self.th;
        // Merge duplicate troop/spell names & drop zero/negative, non-troop, or TH-unavailable counts.
        self.troops = merge_counts(&self.troops, |n| {
            !is_siege_name(n)
                && !is_spell_name(n)
                && is_camp_troop_kind(stats, n)
                && housing_of(stats, n) > 0
                && is_available_at_th(stats, n, th)
        });
        // CoC hard cap: at most 2 distinct boosted Super Troop types in army camps.
        let mut supers: Vec<(String, i64)> = self
            .troops
            .iter()
            .filter(|(n, _)| is_super_troop(stats, n))
            .map(|(n, c)| (n.clone(), housing_of(stats, n) * *c))
            .collect();
        if supers.len() > 2 {
            supers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let keep: Vec<String> = supers.into_iter().take(2).map(|(n, _)| n).collect();
            self.troops
                .retain(|(n, _)| !is_super_troop(stats, n) || keep.iter().any(|k| k == n));
        }
        if self.troops.is_empty() {
            self.troops.push(("Dragon".to_owned(), 10));
        }
        trim_to_cap(&mut self.troops, stats, camp_cap);
        // Fill remaining camp space cleanly with primary troop or Balloons/Archers.
        let mut used: i64 = self
            .troops
            .iter()
            .map(|(n, c)| housing_of(stats, n) * *c)
            .sum();
        let primary = self.troops[0].0.clone();
        let primary_h = housing_of(stats, &primary).max(1);
        if used + primary_h <= camp_cap {
            let add = (camp_cap - used) / primary_h;
            self.troops[0].1 += add;
            used += add * primary_h;
        }
        for filler in ["Balloon", "Minion", "Archer"] {
            let h = housing_of(stats, filler).max(1);
            if used + h <= camp_cap {
                let add = (camp_cap - used) / h;
                add_count(&mut self.troops, filler, add);
                used += add * h;
            }
        }

        // Brewed spells <= 11 housing space.
        self.spells = merge_counts(&self.spells, |n| {
            is_spell_name(n) && housing_of(stats, n) > 0 && is_available_at_th(stats, n, th)
        });
        trim_to_cap(&mut self.spells, stats, TH17_SPELL_CAP);
        let mut s_used: i64 = self
            .spells
            .iter()
            .map(|(n, c)| housing_of(stats, n) * *c)
            .sum();
        if s_used + 2 <= TH17_SPELL_CAP {
            let add = (TH17_SPELL_CAP - s_used) / 2;
            add_count(&mut self.spells, "Rage Spell", add);
            s_used += add * 2;
        }
        if s_used < TH17_SPELL_CAP {
            add_count(&mut self.spells, "Freeze Spell", TH17_SPELL_CAP - s_used);
        }

        // Siege + CC troops <= cc_cap + CC spells <= 3.
        if !is_siege_name(&self.siege) || !is_available_at_th(stats, &self.siege, th) {
            self.siege = "Siege Barracks".to_owned();
        }
        self.cc_troops = merge_counts(&self.cc_troops, |n| {
            !is_siege_name(n)
                && !is_spell_name(n)
                && is_camp_troop_kind(stats, n)
                && housing_of(stats, n) > 0
                && is_available_at_th(stats, n, th)
        });
        trim_to_cap(&mut self.cc_troops, stats, cc_cap);
        let mut cc_used: i64 = self
            .cc_troops
            .iter()
            .map(|(n, c)| housing_of(stats, n) * *c)
            .sum();
        for filler in ["Root Rider", "Balloon", "Archer"] {
            let h = housing_of(stats, filler).max(1);
            if cc_used + h <= cc_cap {
                let add = (cc_cap - cc_used) / h;
                add_count(&mut self.cc_troops, filler, add);
                cc_used += add * h;
            }
        }

        self.cc_spells = merge_counts(&self.cc_spells, |n| {
            is_spell_name(n) && housing_of(stats, n) > 0 && is_available_at_th(stats, n, th)
        });
        trim_to_cap(&mut self.cc_spells, stats, cc_spell_cap);
        let cs_used: i64 = self
            .cc_spells
            .iter()
            .map(|(n, c)| housing_of(stats, n) * *c)
            .sum();
        if cs_used < cc_spell_cap {
            add_count(&mut self.cc_spells, "Freeze Spell", cc_spell_cap - cs_used);
        }

        // Ensure 4 distinct TH-legal heroes, valid per-hero equipment, and 4 distinct TH-legal pets.
        let mut seen_heroes = Vec::new();
        self.heroes.retain(|slot| {
            if HEROES.contains(&slot.hero.as_str())
                && is_available_at_th(stats, &slot.hero, th)
                && !seen_heroes.contains(&slot.hero)
            {
                seen_heroes.push(slot.hero.clone());
                true
            } else {
                false
            }
        });
        for &h in HEROES {
            if self.heroes.len() >= 4 {
                break;
            }
            if is_available_at_th(stats, h, th) && !self.heroes.iter().any(|s| s.hero == h) {
                let eq = filter_pool(stats, hero_equipment_pool(h), th);
                self.heroes.push(HeroSlot {
                    hero: h.to_owned(),
                    equipment: [eq[0].to_owned(), eq[1 % eq.len()].to_owned()],
                    pet: PETS[0].to_owned(),
                });
            }
        }
        self.heroes.truncate(4);
        let avail_pets = filter_pool(stats, PETS, th);
        let mut used_pets = Vec::new();
        for slot in &mut self.heroes {
            let pool = filter_pool(stats, hero_equipment_pool(&slot.hero), th);
            if !pool.contains(&slot.equipment[0].as_str()) {
                slot.equipment[0] = pool[0].to_owned();
            }
            if !pool.contains(&slot.equipment[1].as_str()) || slot.equipment[1] == slot.equipment[0]
            {
                slot.equipment[1] = pool
                    .iter()
                    .find(|&&e| e != slot.equipment[0])
                    .copied()
                    .unwrap_or(pool[0])
                    .to_owned();
            }
            if !avail_pets.contains(&slot.pet.as_str()) || used_pets.contains(&slot.pet) {
                slot.pet = avail_pets
                    .iter()
                    .find(|&&p| !used_pets.iter().any(|u| u == p))
                    .copied()
                    .unwrap_or(avail_pets[0])
                    .to_owned();
            }
            used_pets.push(slot.pet.clone());
        }

        // Align Warden ground/air mode with army air ratio and Fireball+Healer walk legality.
        let desc = self.descriptor(stats);
        let healers: i64 = self
            .troops
            .iter()
            .filter(|(n, _)| n == "Healer")
            .map(|(_, c)| *c)
            .sum();
        let has_fireball = self
            .heroes
            .iter()
            .any(|h| h.hero == "Grand Warden" && h.equipment.iter().any(|e| e == "Fireball"));
        if has_fireball && healers >= 3 {
            self.warden_mode = "ground".to_owned();
        } else if desc.air_ratio >= 0.70 {
            self.warden_mode = "air".to_owned();
        } else if desc.air_ratio <= 0.30 {
            self.warden_mode = "ground".to_owned();
        } else if self.warden_mode != "air" && self.warden_mode != "ground" {
            self.warden_mode = if desc.air_ratio >= 0.50 {
                "air".to_owned()
            } else {
                "ground".to_owned()
            };
        }
        // Set charge_hero automatically if RC carries Electro Boots + >=4 Invis, or Queen + >=4 Healers.
        let invis: i64 = self
            .spells
            .iter()
            .chain(self.cc_spells.iter())
            .filter(|(n, _)| n == "Invisibility Spell")
            .map(|(_, c)| *c)
            .sum();
        let rc_boots = self.heroes.iter().any(|h| {
            h.hero == "Royal Champion" && h.equipment.iter().any(|e| e == "Electro Boots")
        });
        let has_aq = self.heroes.iter().any(|h| h.hero == "Archer Queen");
        self.charge_hero = if rc_boots && invis >= 4 {
            Some("Royal Champion".to_owned())
        } else if has_aq && healers >= 4 {
            Some("Archer Queen".to_owned())
        } else {
            None
        };
    }

    pub fn descriptor(&self, stats: &Stats) -> ArmyDescriptor {
        let mut air = 0_i64;
        let mut ground = 0_i64;
        let mut primary = ("Dragon".to_owned(), 0_i64);
        for (name, count) in &self.troops {
            let h = housing_of(stats, name) * *count;
            if name != "Healer" {
                if is_flying_troop(stats, name) {
                    air += h;
                } else {
                    ground += h;
                }
                if h > primary.1 {
                    primary = (name.clone(), h);
                }
            }
        }
        let total = (air + ground).max(1) as f64;
        let has_eq = |eq: &str| {
            self.heroes
                .iter()
                .any(|h| h.equipment.iter().any(|e| e == eq))
        };
        let invis: i64 = self
            .spells
            .iter()
            .filter(|(n, _)| n == "Invisibility Spell")
            .map(|(_, c)| *c)
            .sum();
        let clone_n: i64 = self
            .spells
            .iter()
            .filter(|(n, _)| n == "Clone Spell")
            .map(|(_, c)| *c)
            .sum();
        let totem_n: i64 = self
            .spells
            .iter()
            .chain(self.cc_spells.iter())
            .filter(|(n, _)| n == "Totem Spell")
            .map(|(_, c)| *c)
            .sum();
        let opener_style = if let Some(pref) = &self.preferred_opener {
            pref.clone()
        } else if has_eq("Electro Boots") && invis >= 4 {
            "rc-charge".to_owned()
        } else if self.siege == "Battle Blimp" && clone_n >= 1 {
            "clone-blimp".to_owned()
        } else if has_eq("Fireball") {
            "fireball".to_owned()
        } else if totem_n >= 4 {
            "totem-push".to_owned()
        } else if has_eq("Giant Arrow") {
            "giant-arrow".to_owned()
        } else if self.siege == "Flame Flinger" {
            "flame-flinger".to_owned()
        } else {
            "direct-smash".to_owned()
        };
        ArmyDescriptor {
            air_ratio: air as f64 / total,
            primary_troop: primary.0,
            siege: self.siege.clone(),
            opener_style,
        }
    }

    /// Materialize a compiler-ready `Json` build object for `clash_plans::tactical`.
    pub fn to_build_json(&self) -> Json {
        let mut build = object();
        put(&mut build, "th", Json::Num(self.th as f64));
        put(&mut build, "archetype", string(&self.id));
        put(&mut build, "meta_archetype", string(&self.id));
        put(&mut build, "build", Json::Num(1.0));
        put(&mut build, "name", string(&self.name));
        put(&mut build, "share", Json::Num(1.0));
        put(&mut build, "war_share", Json::Num(1.0));
        put(&mut build, "warden_mode", string(&self.warden_mode));
        if (self.tempo_scale - 1.0).abs() > 0.02 {
            put(&mut build, "tempo_scale", Json::Num(self.tempo_scale));
        }

        let mut troops = object();
        for (name, count) in &self.troops {
            if *count > 0 {
                put(&mut troops, name, Json::Num(*count as f64));
            }
        }
        put(&mut build, "troops", troops);

        let mut spells = object();
        for (name, count) in &self.spells {
            if *count > 0 {
                put(&mut spells, name, Json::Num(*count as f64));
            }
        }
        put(&mut build, "spells", spells);

        let mut cc = object();
        put(&mut cc, &self.siege, Json::Num(1.0));
        for (name, count) in &self.cc_troops {
            if *count > 0 {
                put(&mut cc, name, Json::Num(*count as f64));
            }
        }
        for (name, count) in &self.cc_spells {
            if *count > 0 {
                put(&mut cc, name, Json::Num(*count as f64));
            }
        }
        put(&mut build, "cc", cc);

        put(
            &mut build,
            "heroes",
            array(self.heroes.iter().map(|h| string(&h.hero))),
        );
        let mut loadouts = object();
        let mut pets = object();
        for slot in &self.heroes {
            put(
                &mut loadouts,
                &slot.hero,
                array([
                    string(&slot.equipment[0]),
                    string(&slot.equipment[1]),
                    string(&slot.pet),
                ]),
            );
            put(&mut pets, &slot.hero, string(&slot.pet));
        }
        put(&mut build, "loadouts", loadouts);
        put(&mut build, "pets", pets);

        if let Some(hero) = &self.charge_hero {
            put(&mut build, "charge_hero", string(hero));
        }
        build
    }
}

fn merge_counts(items: &[(String, i64)], allow: impl Fn(&str) -> bool) -> Vec<(String, i64)> {
    let mut map: BTreeMap<String, i64> = BTreeMap::new();
    let mut order = Vec::new();
    for (name, count) in items {
        if *count > 0 && allow(name) {
            if !map.contains_key(name) {
                order.push(name.clone());
            }
            *map.entry(name.clone()).or_insert(0) += *count;
        }
    }
    order
        .into_iter()
        .filter_map(|n| map.remove(&n).map(|c| (n, c)))
        .collect()
}

fn add_count(items: &mut Vec<(String, i64)>, name: &str, delta: i64) {
    if delta <= 0 {
        return;
    }
    if let Some((_, c)) = items.iter_mut().find(|(n, _)| n == name) {
        *c += delta;
    } else {
        items.push((name.to_owned(), delta));
    }
}

fn trim_to_cap(items: &mut Vec<(String, i64)>, stats: &Stats, cap: i64) {
    let mut total: i64 = items.iter().map(|(n, c)| housing_of(stats, n) * *c).sum();
    while total > cap {
        let Some((name, count)) = items.last_mut() else {
            break;
        };
        let h = housing_of(stats, name).max(1);
        if *count > 1 {
            *count -= 1;
            total -= h;
        } else {
            total -= h;
            items.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use clash_data::catalog::Catalog;
    use clash_engine::layout::model::Layout;
    use clash_engine::layout::tactical::TacticalMap;
    use clash_engine::setup;

    use super::*;
    use crate::compile::Compiler;
    use crate::policy::AttackerPolicy;
    use crate::universal_policy::UniversalPolicy;

    #[test]
    fn random_and_mutated_th17_armies_compile_legally_and_run() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Arc::new(Catalog::load(&root.join("data/generated/catalog.json")).unwrap());
        let compiler = Compiler::load_cached(&root, &catalog.stats).unwrap();
        let layout_text =
            std::fs::read_to_string(root.join("data/generated/target17.json")).unwrap();
        let layout = Layout::parse(&layout_text).unwrap();
        let tmap = TacticalMap::analyze(&layout, &catalog).unwrap();
        let policy = UniversalPolicy::default();
        let mut rng = ArmyRng::new(2026_1215);

        let mut genomes = Vec::new();
        for i in 0..30 {
            let g = ArmyGenome::random_th17(&catalog.stats, &mut rng, format!("rand-{i:02}"));
            genomes.push(g);
        }
        for i in 0..20 {
            let m = genomes[i].mutate(&catalog.stats, &mut rng, format!("mut-{i:02}"));
            genomes.push(m);
        }
        let cross = genomes[0].crossover(&genomes[1], &catalog.stats, &mut rng, "cross-00");
        genomes.push(cross);

        // Every generated, mutated, and crossed-over genome must serialize, synthesize, and pass legality!
        for g in &genomes {
            let wire = serde_json::to_string(g).unwrap();
            let roundtrip: ArmyGenome = serde_json::from_str(&wire).unwrap();
            assert_eq!(roundtrip.id, g.id);
            let build = g.to_build_json();
            let mut cands = policy
                .propose_plans(&compiler, &build, &tmap, 2)
                .unwrap_or_else(|e| panic!("{} failed synthesis: {e}", g.id));
            assert!(!cands.is_empty(), "{} produced zero candidates", g.id);
            compiler
                .require_legal(&mut cands[0].plan)
                .unwrap_or_else(|e| panic!("{} failed legality: {e}", g.id));
        }

        // Execute 3 diverse evolved armies end-to-end in clash-engine!
        let opts = clash_data::json::parse(r#"{"seed":7,"town_hall":17}"#).unwrap();
        let compiled =
            setup::compile_layout(&layout.to_json(), &opts, Arc::clone(&catalog)).unwrap();
        for g in genomes.iter().take(3) {
            let cands = policy
                .propose_plans(&compiler, &g.to_build_json(), &tmap, 1)
                .unwrap();
            let mut b = setup::build_compiled(&compiled, &cands[0].plan, &opts).unwrap();
            let res = b.run();
            assert!(res.time > 0.0 && res.destruction <= 100);
        }
    }

    #[test]
    fn repair_enforces_super_troop_cap_siege_kinds_th18_cc_spells_and_fireball_warden_mode() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::load(&root.join("data/generated/catalog.json")).unwrap();
        let mut g = ArmyGenome {
            id: "edge-1".to_owned(),
            name: "Edge".to_owned(),
            th: 17,
            warden_mode: "air".to_owned(),
            troops: vec![
                ("Super Bowler".to_owned(), 4),
                ("Super Yeti".to_owned(), 4),
                ("Super Wall Breaker".to_owned(), 4),
                ("Super Barbarian".to_owned(), 4),
                ("Battle Drill".to_owned(), 1),
                ("Healer".to_owned(), 4),
                ("Dragon".to_owned(), 6),
            ],
            spells: vec![("Rage Spell".to_owned(), 3)],
            siege: "Battle Drill".to_owned(),
            cc_troops: vec![("Wall Wrecker".to_owned(), 1), ("Yeti".to_owned(), 2)],
            cc_spells: vec![("Freeze Spell".to_owned(), 3)],
            heroes: vec![HeroSlot {
                hero: "Grand Warden".to_owned(),
                equipment: ["Fireball".to_owned(), "Rage Gem".to_owned()],
                pet: "Unicorn".to_owned(),
            }],
            charge_hero: None,
            tempo_scale: 1.0,
            preferred_opener: None,
        };
        g.repair(&catalog.stats);
        let super_types = g
            .troops
            .iter()
            .filter(|(n, _)| is_super_troop(&catalog.stats, n))
            .count();
        assert!(super_types <= 2, "must cap boosted super troops to <= 2");
        assert_eq!(g.siege, "Battle Drill");
        assert!(!g.troops.iter().any(|(n, _)| n == "Battle Drill"));
        assert!(!g.cc_troops.iter().any(|(n, _)| n == "Wall Wrecker"));
        assert_eq!(
            g.warden_mode, "ground",
            "Fireball + Healers must keep Grand Warden on ground mode"
        );

        let mut g18 = g.clone();
        g18.th = 18;
        g18.cc_spells = vec![("Freeze Spell".to_owned(), 4)];
        g18.heroes[0].pet = "Greedy Raven".to_owned();
        g18.repair(&catalog.stats);
        let cc_sp_used: i64 = g18
            .cc_spells
            .iter()
            .map(|(n, c)| housing_of(&catalog.stats, n) * *c)
            .sum();
        assert_eq!(cc_sp_used, 4, "TH18 CC spells cap must be 4");
        assert!(g18.heroes.iter().any(|h| h.pet == "Greedy Raven"));
    }
}
