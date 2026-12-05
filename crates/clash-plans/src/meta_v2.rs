//! Catalog-validated TH16/TH17/TH18 meta army archetypes (Clash Lab v2).
//!
//! Covers all top Legends and War meta families with authentic troops, spells,
//! Clan Castle compositions, siege machines, 4-hero rosters, hero equipment,
//! distinct pets, and Grand Warden ground/air modes. Every build converts
//! directly into a compiler-ready `Json` build object validated against the
//! pinned game catalog (`Compiler::compile` + `Compiler::require_legal`).

use crate::armies::{array, object, put, string};
use crate::json::Json;

/// Canonical v2 meta archetype families spanning TH16, TH17, and TH18.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum MetaArchetype {
    RcChargeRootRider,
    FireballWarden,
    CloneBlimpHydra,
    ZapTotemDragons,
    ThrowerSuperYetiSmash,
    MeteorGolemSmash,
    QueenChargeLaloHybrid,
    ElectroDragon,
}

impl MetaArchetype {
    pub const ALL: [Self; 8] = [
        Self::RcChargeRootRider,
        Self::FireballWarden,
        Self::CloneBlimpHydra,
        Self::ZapTotemDragons,
        Self::ThrowerSuperYetiSmash,
        Self::MeteorGolemSmash,
        Self::QueenChargeLaloHybrid,
        Self::ElectroDragon,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::RcChargeRootRider => "rc-charge-root-rider",
            Self::FireballWarden => "fireball-warden",
            Self::CloneBlimpHydra => "clone-blimp-hydra",
            Self::ZapTotemDragons => "zap-totem-dragons",
            Self::ThrowerSuperYetiSmash => "thrower-super-yeti-smash",
            Self::MeteorGolemSmash => "meteor-golem-smash",
            Self::QueenChargeLaloHybrid => "queen-charge-lalo-hybrid",
            Self::ElectroDragon => "electro-dragon",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::RcChargeRootRider => "RC-Invis-Charge Root Riders",
            Self::FireballWarden => "Fireball Warden Smash / Rocket Loons",
            Self::CloneBlimpHydra => "Clone-Blimp Hydra / Dragons",
            Self::ZapTotemDragons => "Zap / Totem Dragons",
            Self::ThrowerSuperYetiSmash => "Thrower / Super Yeti Smash",
            Self::MeteorGolemSmash => "Meteor Golem Smash",
            Self::QueenChargeLaloHybrid => "Queen Charge LaLo / Hybrid",
            Self::ElectroDragon => "Electro Dragons",
        }
    }

    pub const fn is_air(self) -> bool {
        matches!(
            self,
            Self::CloneBlimpHydra | Self::ZapTotemDragons | Self::ElectroDragon
        )
    }

    /// Parse either a canonical `MetaArchetype` slug or a variant archetype slug.
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "rc-charge-root-rider" | "root-rider" | "user-rr" => Some(Self::RcChargeRootRider),
            "fireball-warden" | "user-fireball-warden" | "fireball-thrower" => {
                Some(Self::FireballWarden)
            }
            "clone-blimp-hydra" => Some(Self::CloneBlimpHydra),
            "zap-totem-dragons"
            | "totem-sky-wagon-dragons"
            | "rc-charge-dragons"
            | "mass-dragons"
            | "mass-dragon-rider" => Some(Self::ZapTotemDragons),
            "thrower-super-yeti-smash"
            | "thrower-ruin-smash"
            | "thrower-smash"
            | "rc-charge-thrower"
            | "druid-thrower"
            | "super-yeti-smash"
            | "super-bowler-torch"
            | "super-bowler-smash"
            | "mass-thrower"
            | "mass-super-yeti" => Some(Self::ThrowerSuperYetiSmash),
            "meteor-golem-smash" | "mass-meteor-golem" => Some(Self::MeteorGolemSmash),
            "queen-charge-lalo-hybrid" | "queen-charge-lalo" | "queen-charge-hybrid" => {
                Some(Self::QueenChargeLaloHybrid)
            }
            "electro-dragon" | "e-drag-spam" => Some(Self::ElectroDragon),
            _ => None,
        }
    }
}

/// Evaluation mode for weighting meta builds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetaPoolMode {
    Ranked,
    War,
}

impl MetaPoolMode {
    pub fn from_mode(mode: &str) -> Self {
        if mode == "ranked" || mode == "ranked-th" {
            Self::Ranked
        } else {
            Self::War
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HeroKit {
    pub hero: &'static str,
    pub equipment: [&'static str; 2],
    pub pet: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct MetaBuildSpec {
    pub th: i64,
    pub archetype: MetaArchetype,
    /// Compiler archetype slug (drives `armies::family_of` and build IDs).
    pub build_archetype: &'static str,
    pub build: i64,
    pub name: &'static str,
    pub ranked_weight: f64,
    pub war_weight: f64,
    pub warden_mode: &'static str,
    pub troops: &'static [(&'static str, i64)],
    pub spells: &'static [(&'static str, i64)],
    pub cc: &'static [(&'static str, i64)],
    pub loadouts: &'static [HeroKit; 4],
    pub charge_hero: Option<&'static str>,
}

impl MetaBuildSpec {
    pub fn id(&self) -> String {
        format!("{}-{}-{}", self.build_archetype, self.th, self.build)
    }

    pub fn army_key(&self) -> String {
        format!("meta_v2:{}", self.id())
    }

    pub fn weight(&self, mode: MetaPoolMode) -> f64 {
        match mode {
            MetaPoolMode::Ranked => self.ranked_weight,
            MetaPoolMode::War => self.war_weight,
        }
    }

    /// Materialize a compiler-ready JSON build object accepted by
    /// `armies::compose` and `compile::Compiler::compile`.
    pub fn to_build_json(&self) -> Json {
        let mut build = object();
        put(&mut build, "th", Json::Num(self.th as f64));
        put(&mut build, "archetype", string(self.build_archetype));
        put(&mut build, "meta_archetype", string(self.archetype.slug()));
        put(&mut build, "build", Json::Num(self.build as f64));
        put(&mut build, "name", string(self.name));
        put(&mut build, "share", Json::Num(self.ranked_weight));
        put(&mut build, "war_share", Json::Num(self.war_weight));
        put(&mut build, "warden_mode", string(self.warden_mode));

        let mut troops = object();
        for &(name, count) in self.troops {
            put(&mut troops, name, Json::Num(count as f64));
        }
        put(&mut build, "troops", troops);

        let mut spells = object();
        for &(name, count) in self.spells {
            put(&mut spells, name, Json::Num(count as f64));
        }
        put(&mut build, "spells", spells);

        let mut cc = object();
        for &(name, count) in self.cc {
            put(&mut cc, name, Json::Num(count as f64));
        }
        put(&mut build, "cc", cc);

        let heroes = array(self.loadouts.iter().map(|kit| string(kit.hero)));
        put(&mut build, "heroes", heroes);

        let mut loadouts = object();
        let mut pets = object();
        for kit in self.loadouts {
            put(
                &mut loadouts,
                kit.hero,
                array([
                    string(kit.equipment[0]),
                    string(kit.equipment[1]),
                    string(kit.pet),
                ]),
            );
            put(&mut pets, kit.hero, string(kit.pet));
        }
        put(&mut build, "loadouts", loadouts);
        put(&mut build, "pets", pets);

        if let Some(hero) = self.charge_hero {
            put(&mut build, "charge_hero", string(hero));
        }
        build
    }
}

/// Complete catalog-validated v2 meta pool across TH16, TH17, and TH18.
pub const META_BUILDS: &[MetaBuildSpec] = &[
    // =========================================================================
    // TH16 (320 camp, 11 brewed spells, 50 CC troops, 3 CC spells, 4 heroes)
    // =========================================================================
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::RcChargeRootRider,
        build_archetype: "rc-charge-root-rider",
        build: 1,
        name: "TH16 RC-Invis-Charge Root Riders",
        ranked_weight: 0.22,
        war_weight: 0.28,
        warden_mode: "ground",
        troops: &[
            ("Root Rider", 6),
            ("Valkyrie", 6),
            ("Healer", 5),
            ("Apprentice Warden", 1),
            ("Ice Golem", 1),
            ("Super Barbarian", 3),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
        ],
        spells: &[
            ("Invisibility Spell", 6),
            ("Recall Spell", 1),
            ("Overgrowth Spell", 1),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Siege Barracks", 1),
            ("Root Rider", 2),
            ("Baby Dragon", 1),
            ("Rage Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::FireballWarden,
        build_archetype: "fireball-warden",
        build: 1,
        name: "TH16 Fireball Warden Rocket Loons",
        ranked_weight: 0.12,
        war_weight: 0.18,
        warden_mode: "ground",
        troops: &[
            ("Rocket Balloon", 14),
            ("Healer", 5),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 2),
            ("Electro Titan", 1),
            ("Apprentice Warden", 1),
            ("Baby Dragon", 1),
            ("Balloon", 2),
            ("Headhunter", 2),
        ],
        spells: &[
            ("Invisibility Spell", 4),
            ("Earthquake Spell", 2),
            ("Rage Spell", 2),
            ("Ice Block Spell", 1),
        ],
        cc: &[
            ("Flame Flinger", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Recall Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Fireball", "Rage Gem"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Healer Puppet"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::CloneBlimpHydra,
        build_archetype: "clone-blimp-hydra",
        build: 1,
        name: "TH16 Super Yeti Clone-Blimp Hydra",
        ranked_weight: 0.16,
        war_weight: 0.16,
        warden_mode: "air",
        troops: &[
            ("Dragon", 8),
            ("Dragon Rider", 4),
            ("Balloon", 8),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Minion", 2),
        ],
        spells: &[
            ("Clone Spell", 2),
            ("Rage Spell", 1),
            ("Invisibility Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Battle Blimp", 1),
            ("Super Yeti", 1),
            ("Balloon", 3),
            ("Clone Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Electro Owl",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "zap-totem-dragons",
        build: 1,
        name: "TH16 Giant Arrow Zap Dragons",
        ranked_weight: 0.15,
        war_weight: 0.08,
        warden_mode: "air",
        troops: &[("Dragon", 10), ("Dragon Rider", 4), ("Balloon", 4)],
        spells: &[
            ("Lightning Spell", 6),
            ("Rage Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Stone Slammer", 1),
            ("Dragon", 2),
            ("Balloon", 2),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Healer Puppet"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Electro Owl",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "thrower-smash",
        build: 1,
        name: "TH16 Thrower Smash",
        ranked_weight: 0.12,
        war_weight: 0.12,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 11),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Balloon", 2),
            ("Headhunter", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Overgrowth Spell", 1),
            ("Revive Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Root Rider", 2),
            ("Baby Dragon", 1),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::QueenChargeLaloHybrid,
        build_archetype: "queen-charge-lalo",
        build: 1,
        name: "TH16 Queen Charge LaLo",
        ranked_weight: 0.06,
        war_weight: 0.09,
        warden_mode: "air",
        troops: &[
            ("Healer", 5),
            ("Lava Hound", 2),
            ("Balloon", 24),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 1),
            ("Baby Dragon", 1),
            ("Headhunter", 2),
            ("Minion", 4),
            ("Archer", 1),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Freeze Spell", 3),
            ("Haste Spell", 2),
            ("Invisibility Spell", 1),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Stone Slammer", 1),
            ("Balloon", 10),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Frozen Arrow", "Magic Mirror"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Electro Owl",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Haste Vial"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: Some("Archer Queen"),
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::QueenChargeLaloHybrid,
        build_archetype: "queen-charge-hybrid",
        build: 1,
        name: "TH16 Queen Charge Hybrid",
        ranked_weight: 0.05,
        war_weight: 0.05,
        warden_mode: "ground",
        troops: &[
            ("Healer", 5),
            ("Miner", 15),
            ("Hog Rider", 16),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 1),
            ("Balloon", 3),
            ("Baby Dragon", 1),
            ("Wizard", 2),
            ("Headhunter", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Healing Spell", 2),
            ("Rage Spell", 2),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Siege Barracks", 1),
            ("Hog Rider", 10),
            ("Healing Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Frozen Arrow", "Magic Mirror"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Life Gem"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Haste Vial"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: Some("Archer Queen"),
    },
    MetaBuildSpec {
        th: 16,
        archetype: MetaArchetype::ElectroDragon,
        build_archetype: "electro-dragon",
        build: 1,
        name: "TH16 Rage Freeze Electro Dragons",
        ranked_weight: 0.12,
        war_weight: 0.04,
        warden_mode: "air",
        troops: &[("Electro Dragon", 8), ("Balloon", 14), ("Baby Dragon", 1)],
        spells: &[("Rage Spell", 3), ("Freeze Spell", 5)],
        cc: &[
            ("Battle Blimp", 1),
            ("Balloon", 10),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Electro Owl",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Healer Puppet"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
        ],
        charge_hero: None,
    },
    // =========================================================================
    // TH17 (340 camp, 11 brewed spells, 55 CC troops, 3 CC spells, 4 heroes)
    // =========================================================================
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "thrower-ruin-smash",
        build: 1,
        name: "TH17 Thrower Ruin-Witch Smash",
        ranked_weight: 0.13,
        war_weight: 0.14,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 10),
            ("Ruin Witch", 2),
            ("Healer", 5),
            ("Ice Golem", 1),
            ("Super Wall Breaker", 2),
            ("Balloon", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 1),
        ],
        spells: &[
            ("Totem Spell", 4),
            ("Ice Block Spell", 2),
            ("Revive Spell", 1),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Overgrowth Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Electro Fangs", "Fire Heart"],
                pet: "Frosty",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "totem-sky-wagon-dragons",
        build: 1,
        name: "TH17 Mass Totem Sky-Wagon Dragons",
        ranked_weight: 0.14,
        war_weight: 0.14,
        warden_mode: "air",
        troops: &[
            ("Dragon", 10),
            ("Dragon Rider", 5),
            ("Balloon", 2),
            ("Minion", 2),
            ("Archer", 1),
        ],
        spells: &[
            ("Totem Spell", 7),
            ("Overgrowth Spell", 1),
            ("Freeze Spell", 1),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Totem Spell", 3),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Rocket Backpack", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "rc-charge-dragons",
        build: 1,
        name: "TH17 RC-Invis-Charge Dragons",
        ranked_weight: 0.11,
        war_weight: 0.12,
        warden_mode: "air",
        troops: &[
            ("Dragon", 11),
            ("Dragon Rider", 4),
            ("Balloon", 3),
            ("Minion", 2),
            ("Archer", 1),
        ],
        spells: &[
            ("Invisibility Spell", 6),
            ("Recall Spell", 1),
            ("Totem Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Poison Spell", 1),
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
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::RcChargeRootRider,
        build_archetype: "rc-charge-root-rider",
        build: 1,
        name: "TH17 RC-Invis-Charge Root Riders",
        ranked_weight: 0.11,
        war_weight: 0.11,
        warden_mode: "ground",
        troops: &[
            ("Root Rider", 7),
            ("Valkyrie", 6),
            ("Healer", 5),
            ("Apprentice Warden", 1),
            ("Ice Golem", 1),
            ("Super Barbarian", 3),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
        ],
        spells: &[
            ("Invisibility Spell", 6),
            ("Recall Spell", 1),
            ("Overgrowth Spell", 1),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Siege Barracks", 1),
            ("Root Rider", 2),
            ("Ice Golem", 1),
            ("Rage Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::FireballWarden,
        build_archetype: "fireball-thrower",
        build: 1,
        name: "TH17 Fireball Warden-Walk Throwers",
        ranked_weight: 0.07,
        war_weight: 0.09,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 11),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 3),
            ("Balloon", 4),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 4),
        ],
        spells: &[
            ("Earthquake Spell", 2),
            ("Invisibility Spell", 3),
            ("Rage Spell", 2),
            ("Freeze Spell", 2),
        ],
        cc: &[
            ("Siege Barracks", 1),
            ("Thrower", 2),
            ("Ice Golem", 1),
            ("Super Wall Breaker", 1),
            ("Overgrowth Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Fireball", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: Some("Grand Warden"),
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "super-bowler-torch",
        build: 1,
        name: "TH17 Super Bowler Torch Smash",
        ranked_weight: 0.06,
        war_weight: 0.08,
        warden_mode: "ground",
        troops: &[
            ("Super Bowler", 5),
            ("Healer", 5),
            ("Electro Titan", 1),
            ("Ice Golem", 2),
            ("Apprentice Warden", 1),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Balloon", 1),
            ("Archer", 1),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Invisibility Spell", 3),
            ("Recall Spell", 1),
            ("Totem Spell", 1),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Super Yeti", 1),
            ("Super Valkyrie", 1),
            ("Revive Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Heroic Torch"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Electro Fangs", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::FireballWarden,
        build_archetype: "fireball-warden",
        build: 1,
        name: "TH17 Fireball Warden Rocket Loons",
        ranked_weight: 0.05,
        war_weight: 0.06,
        warden_mode: "ground",
        troops: &[
            ("Rocket Balloon", 16),
            ("Healer", 5),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 2),
            ("Electro Titan", 1),
            ("Apprentice Warden", 1),
            ("Baby Dragon", 1),
            ("Balloon", 2),
            ("Headhunter", 2),
            ("Archer", 4),
        ],
        spells: &[
            ("Invisibility Spell", 4),
            ("Earthquake Spell", 2),
            ("Rage Spell", 2),
            ("Ice Block Spell", 1),
        ],
        cc: &[
            ("Flame Flinger", 1),
            ("Super Yeti", 1),
            ("Balloon", 4),
            ("Recall Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Fireball", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::CloneBlimpHydra,
        build_archetype: "clone-blimp-hydra",
        build: 1,
        name: "TH17 Super Yeti Clone-Blimp Hydra",
        ranked_weight: 0.08,
        war_weight: 0.07,
        warden_mode: "air",
        troops: &[
            ("Dragon", 9),
            ("Dragon Rider", 4),
            ("Balloon", 8),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Minion", 2),
        ],
        spells: &[
            ("Clone Spell", 2),
            ("Rage Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Battle Blimp", 1),
            ("Super Yeti", 1),
            ("Balloon", 4),
            ("Clone Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "zap-totem-dragons",
        build: 1,
        name: "TH17 Totem Dragons",
        ranked_weight: 0.06,
        war_weight: 0.04,
        warden_mode: "air",
        troops: &[("Dragon", 11), ("Dragon Rider", 4), ("Balloon", 4)],
        spells: &[
            ("Totem Spell", 6),
            ("Rage Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Stone Slammer", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Rocket Backpack", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "thrower-smash",
        build: 1,
        name: "TH17 Thrower Smash",
        ranked_weight: 0.06,
        war_weight: 0.06,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 12),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 2),
            ("Balloon", 3),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 1),
        ],
        spells: &[
            ("Totem Spell", 4),
            ("Revive Spell", 2),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Overgrowth Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "super-yeti-smash",
        build: 1,
        name: "TH17 Super Yeti Druid Smash",
        ranked_weight: 0.05,
        war_weight: 0.05,
        warden_mode: "ground",
        troops: &[
            ("Super Yeti", 6),
            ("Druid", 3),
            ("Ice Golem", 2),
            ("Apprentice Warden", 1),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Revive Spell", 2),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Troop Launcher", 1),
            ("Super Yeti", 1),
            ("Balloon", 4),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::QueenChargeLaloHybrid,
        build_archetype: "queen-charge-lalo",
        build: 1,
        name: "TH17 Queen Charge LaLo",
        ranked_weight: 0.03,
        war_weight: 0.02,
        warden_mode: "air",
        troops: &[
            ("Healer", 5),
            ("Lava Hound", 2),
            ("Balloon", 28),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 1),
            ("Baby Dragon", 1),
            ("Headhunter", 2),
            ("Minion", 4),
            ("Archer", 1),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Freeze Spell", 3),
            ("Haste Spell", 2),
            ("Invisibility Spell", 1),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Stone Slammer", 1),
            ("Balloon", 11),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Haste Vial"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: Some("Archer Queen"),
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ElectroDragon,
        build_archetype: "electro-dragon",
        build: 1,
        name: "TH17 Rage Freeze Electro Dragons",
        ranked_weight: 0.05,
        war_weight: 0.02,
        warden_mode: "air",
        troops: &[("Electro Dragon", 9), ("Balloon", 14)],
        spells: &[("Rage Spell", 3), ("Freeze Spell", 4), ("Poison Spell", 1)],
        cc: &[
            ("Battle Blimp", 1),
            ("Balloon", 11),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
        ],
        charge_hero: None,
    },
    // =========================================================================
    // TH18 (352 camp, 11 brewed spells, 55 CC troops, 4 CC spells, 4 heroes)
    // =========================================================================
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "thrower-ruin-smash",
        build: 1,
        name: "TH18 Thrower Ruin-Witch Smash",
        ranked_weight: 0.13,
        war_weight: 0.14,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 10),
            ("Ruin Witch", 2),
            ("Healer", 5),
            ("Ice Golem", 1),
            ("Super Wall Breaker", 2),
            ("Balloon", 2),
            ("Super Barbarian", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 3),
        ],
        spells: &[
            ("Totem Spell", 4),
            ("Ice Block Spell", 2),
            ("Revive Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Overgrowth Spell", 1),
            ("Rage Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Electro Fangs", "Fire Heart"],
                pet: "Greedy Raven",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "totem-sky-wagon-dragons",
        build: 1,
        name: "TH18 Mass Totem Sky-Wagon Dragons",
        ranked_weight: 0.14,
        war_weight: 0.14,
        warden_mode: "air",
        troops: &[("Dragon", 10), ("Dragon Rider", 6), ("Minion", 1)],
        spells: &[("Totem Spell", 9), ("Overgrowth Spell", 1)],
        cc: &[
            ("Sky Wagon", 1),
            ("Super Minion", 4),
            ("Minion", 3),
            ("Archer", 1),
            ("Totem Spell", 4),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Rocket Backpack", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "rc-charge-dragons",
        build: 1,
        name: "TH18 RC-Invis-Charge Dragons",
        ranked_weight: 0.10,
        war_weight: 0.11,
        warden_mode: "air",
        troops: &[
            ("Dragon", 11),
            ("Dragon Rider", 4),
            ("Balloon", 5),
            ("Minion", 3),
            ("Archer", 1),
        ],
        spells: &[
            ("Invisibility Spell", 6),
            ("Recall Spell", 1),
            ("Totem Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Revive Spell", 1),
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
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::RcChargeRootRider,
        build_archetype: "rc-charge-root-rider",
        build: 1,
        name: "TH18 RC-Invis-Charge Root Riders",
        ranked_weight: 0.10,
        war_weight: 0.10,
        warden_mode: "ground",
        troops: &[
            ("Root Rider", 7),
            ("Valkyrie", 7),
            ("Healer", 5),
            ("Apprentice Warden", 1),
            ("Ice Golem", 1),
            ("Super Barbarian", 3),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 4),
        ],
        spells: &[
            ("Invisibility Spell", 6),
            ("Recall Spell", 1),
            ("Overgrowth Spell", 1),
            ("Totem Spell", 1),
        ],
        cc: &[
            ("Troop Launcher", 1),
            ("Root Rider", 2),
            ("Ice Golem", 1),
            ("Rage Spell", 1),
            ("Revive Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::FireballWarden,
        build_archetype: "fireball-thrower",
        build: 1,
        name: "TH18 Fireball Warden-Walk Throwers",
        ranked_weight: 0.06,
        war_weight: 0.08,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 12),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 3),
            ("Balloon", 4),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
        ],
        spells: &[
            ("Earthquake Spell", 2),
            ("Invisibility Spell", 3),
            ("Rage Spell", 2),
            ("Freeze Spell", 2),
        ],
        cc: &[
            ("Siege Barracks", 1),
            ("Thrower", 2),
            ("Ice Golem", 1),
            ("Super Wall Breaker", 1),
            ("Overgrowth Spell", 1),
            ("Rage Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Fireball", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: Some("Grand Warden"),
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "super-bowler-torch",
        build: 1,
        name: "TH18 Super Bowler Torch Smash",
        ranked_weight: 0.06,
        war_weight: 0.08,
        warden_mode: "ground",
        troops: &[
            ("Super Bowler", 5),
            ("Healer", 5),
            ("Electro Titan", 1),
            ("Ice Golem", 2),
            ("Apprentice Warden", 1),
            ("Super Wall Breaker", 2),
            ("Headhunter", 2),
            ("Balloon", 2),
            ("Baby Dragon", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Invisibility Spell", 3),
            ("Recall Spell", 1),
            ("Rage Spell", 2),
            ("Totem Spell", 1),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Sky Wagon", 1),
            ("Super Yeti", 1),
            ("Super Valkyrie", 1),
            ("Revive Spell", 1),
            ("Rage Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Frosty",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Heroic Torch"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Electro Fangs", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::FireballWarden,
        build_archetype: "fireball-warden",
        build: 1,
        name: "TH18 Fireball Warden Rocket Loons",
        ranked_weight: 0.05,
        war_weight: 0.05,
        warden_mode: "ground",
        troops: &[
            ("Rocket Balloon", 17),
            ("Healer", 5),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 2),
            ("Electro Titan", 1),
            ("Apprentice Warden", 1),
            ("Baby Dragon", 1),
            ("Balloon", 3),
            ("Headhunter", 2),
            ("Archer", 3),
        ],
        spells: &[
            ("Invisibility Spell", 4),
            ("Earthquake Spell", 2),
            ("Rage Spell", 2),
            ("Ice Block Spell", 1),
        ],
        cc: &[
            ("Flame Flinger", 1),
            ("Super Yeti", 1),
            ("Balloon", 4),
            ("Recall Spell", 1),
            ("Revive Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Fireball", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::CloneBlimpHydra,
        build_archetype: "clone-blimp-hydra",
        build: 1,
        name: "TH18 Super Yeti Clone-Blimp Hydra",
        ranked_weight: 0.07,
        war_weight: 0.07,
        warden_mode: "air",
        troops: &[
            ("Dragon", 9),
            ("Dragon Rider", 4),
            ("Balloon", 10),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Minion", 3),
        ],
        spells: &[
            ("Clone Spell", 2),
            ("Rage Spell", 1),
            ("Totem Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Battle Blimp", 1),
            ("Super Yeti", 1),
            ("Balloon", 4),
            ("Clone Spell", 1),
            ("Totem Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Rocket Backpack", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ZapTotemDragons,
        build_archetype: "zap-totem-dragons",
        build: 1,
        name: "TH18 Totem Sky-Wagon Dragons",
        ranked_weight: 0.06,
        war_weight: 0.04,
        warden_mode: "air",
        troops: &[("Dragon", 10), ("Dragon Rider", 6), ("Minion", 1)],
        spells: &[("Totem Spell", 8), ("Freeze Spell", 2), ("Poison Spell", 1)],
        cc: &[
            ("Sky Wagon", 1),
            ("Dragon", 2),
            ("Balloon", 3),
            ("Rage Spell", 1),
            ("Revive Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Rocket Backpack", "Fire Heart"],
                pet: "Phoenix",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "thrower-smash",
        build: 1,
        name: "TH18 Thrower Smash",
        ranked_weight: 0.06,
        war_weight: 0.06,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 13),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 2),
            ("Balloon", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Totem Spell", 4),
            ("Revive Spell", 2),
            ("Ice Block Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Overgrowth Spell", 1),
            ("Rage Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Electro Fangs", "Fire Heart"],
                pet: "Greedy Raven",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "super-yeti-smash",
        build: 1,
        name: "TH18 Super Yeti Druid Smash",
        ranked_weight: 0.05,
        war_weight: 0.05,
        warden_mode: "ground",
        troops: &[
            ("Super Yeti", 6),
            ("Druid", 4),
            ("Ice Golem", 2),
            ("Apprentice Warden", 1),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Revive Spell", 2),
            ("Totem Spell", 2),
            ("Freeze Spell", 1),
        ],
        cc: &[
            ("Troop Launcher", 1),
            ("Super Yeti", 1),
            ("Balloon", 4),
            ("Ice Block Spell", 2),
            ("Rage Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Dragon Duke",
                equipment: ["Electro Fangs", "Fire Heart"],
                pet: "Greedy Raven",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::MeteorGolemSmash,
        build_archetype: "meteor-golem-smash",
        build: 1,
        name: "TH18 Meteor Golem Smash",
        ranked_weight: 0.05,
        war_weight: 0.04,
        warden_mode: "ground",
        troops: &[
            ("Meteor Golem", 6),
            ("Thrower", 3),
            ("Healer", 2),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Wizard", 1),
        ],
        spells: &[
            ("Totem Spell", 3),
            ("Rage Spell", 2),
            ("Revive Spell", 1),
            ("Earthquake Spell", 1),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Overgrowth Spell", 1),
            ("Revive Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::QueenChargeLaloHybrid,
        build_archetype: "queen-charge-lalo",
        build: 1,
        name: "TH18 Queen Charge LaLo",
        ranked_weight: 0.02,
        war_weight: 0.02,
        warden_mode: "air",
        troops: &[
            ("Healer", 5),
            ("Lava Hound", 2),
            ("Balloon", 30),
            ("Super Wall Breaker", 3),
            ("Ice Golem", 1),
            ("Baby Dragon", 1),
            ("Headhunter", 2),
            ("Minion", 5),
            ("Archer", 1),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Freeze Spell", 3),
            ("Haste Spell", 2),
            ("Invisibility Spell", 1),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Stone Slammer", 1),
            ("Balloon", 11),
            ("Rage Spell", 1),
            ("Freeze Spell", 2),
        ],
        loadouts: &[
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Haste Vial"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: Some("Archer Queen"),
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ElectroDragon,
        build_archetype: "electro-dragon",
        build: 1,
        name: "TH18 Totem Electro Dragons",
        ranked_weight: 0.05,
        war_weight: 0.02,
        warden_mode: "air",
        troops: &[("Electro Dragon", 9), ("Balloon", 16), ("Minion", 1)],
        spells: &[("Rage Spell", 3), ("Freeze Spell", 3), ("Totem Spell", 2)],
        cc: &[
            ("Battle Blimp", 1),
            ("Balloon", 11),
            ("Rage Spell", 1),
            ("Freeze Spell", 2),
        ],
        loadouts: &[
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Giant Arrow", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Minion Prince",
                equipment: ["Dark Orb", "Meteor Staff"],
                pet: "Angry Jelly",
            },
        ],
        charge_hero: None,
    },
];

/// Dedicated CWL Anti-Thrower red-team gauntlet extras (paired with `thrower-ruin-smash`,
/// `thrower-smash`, and `fireball-thrower` in [`META_BUILDS`]) covering ALL major pro Thrower
/// openers & sustain engines:
/// 1. Thrower + Ruin Witch Smash (`thrower-ruin-smash-{th}-1` in `META_BUILDS`)
/// 2. Totem / Revive Healer Thrower Smash (`thrower-smash-{th}-1` in `META_BUILDS`)
/// 3. Fireball Warden-Walk Throwers (`fireball-thrower-{th}-1` in `META_BUILDS`)
/// 4. RC-Invis-Charge Throwers (`rc-charge-thrower-{th}-1`, Troop Launcher)
/// 5. Druid + Apprentice Warden Mass Throwers (`druid-thrower-{th}-1`, Log Launcher)
pub const ANTI_THROWER_GAUNTLET_BUILDS: &[MetaBuildSpec] = &[
    // TH17 (340 camp, 11 brewed spells, 55 CC troops, 3 CC spells, 4 heroes)
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "rc-charge-thrower",
        build: 1,
        name: "TH17 RC-Invis-Charge Throwers",
        ranked_weight: 0.25,
        war_weight: 0.25,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 12),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 2),
            ("Balloon", 3),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 1),
        ],
        spells: &[
            ("Invisibility Spell", 5),
            ("Recall Spell", 1),
            ("Overgrowth Spell", 1),
            ("Rage Spell", 1),
        ],
        cc: &[
            ("Troop Launcher", 1),
            ("Thrower", 2),
            ("Ice Golem", 1),
            ("Super Wall Breaker", 1),
            ("Rage Spell", 1),
            ("Poison Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 17,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "druid-thrower",
        build: 1,
        name: "TH17 Druid Apprentice-Warden Throwers",
        ranked_weight: 0.25,
        war_weight: 0.25,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 13),
            ("Druid", 3),
            ("Ice Golem", 2),
            ("Apprentice Warden", 1),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Overgrowth Spell", 1),
            ("Revive Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Rage Spell", 1),
            ("Freeze Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Haste Vial"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
    // TH18 (352 camp, 11 brewed spells, 55 CC troops, 4 CC spells, 4 heroes)
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "rc-charge-thrower",
        build: 1,
        name: "TH18 RC-Invis-Charge Throwers",
        ranked_weight: 0.25,
        war_weight: 0.25,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 13),
            ("Healer", 5),
            ("Ice Golem", 2),
            ("Super Wall Breaker", 2),
            ("Balloon", 2),
            ("Baby Dragon", 1),
            ("Headhunter", 1),
            ("Archer", 2),
        ],
        spells: &[
            ("Invisibility Spell", 5),
            ("Recall Spell", 1),
            ("Overgrowth Spell", 1),
            ("Rage Spell", 1),
        ],
        cc: &[
            ("Troop Launcher", 1),
            ("Thrower", 2),
            ("Ice Golem", 1),
            ("Super Wall Breaker", 1),
            ("Rage Spell", 1),
            ("Overgrowth Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Rocket Spear"],
                pet: "Spirit Fox",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Healing Tome"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
        ],
        charge_hero: Some("Royal Champion"),
    },
    MetaBuildSpec {
        th: 18,
        archetype: MetaArchetype::ThrowerSuperYetiSmash,
        build_archetype: "druid-thrower",
        build: 1,
        name: "TH18 Druid Apprentice-Warden Throwers",
        ranked_weight: 0.25,
        war_weight: 0.25,
        warden_mode: "ground",
        troops: &[
            ("Thrower", 13),
            ("Druid", 3),
            ("Ice Golem", 2),
            ("Apprentice Warden", 1),
            ("Super Wall Breaker", 2),
            ("Baby Dragon", 1),
            ("Balloon", 2),
            ("Headhunter", 1),
            ("Archer", 4),
        ],
        spells: &[
            ("Rage Spell", 2),
            ("Overgrowth Spell", 1),
            ("Revive Spell", 1),
            ("Freeze Spell", 2),
            ("Poison Spell", 1),
        ],
        cc: &[
            ("Log Launcher", 1),
            ("Super Yeti", 1),
            ("Ice Golem", 1),
            ("Balloon", 1),
            ("Rage Spell", 1),
            ("Overgrowth Spell", 1),
        ],
        loadouts: &[
            HeroKit {
                hero: "Barbarian King",
                equipment: ["Spiky Ball", "Earthquake Boots"],
                pet: "Phoenix",
            },
            HeroKit {
                hero: "Archer Queen",
                equipment: ["Magic Mirror", "Action Figure"],
                pet: "Unicorn",
            },
            HeroKit {
                hero: "Grand Warden",
                equipment: ["Eternal Tome", "Rage Gem"],
                pet: "Sneezy",
            },
            HeroKit {
                hero: "Royal Champion",
                equipment: ["Electro Boots", "Haste Vial"],
                pet: "Spirit Fox",
            },
        ],
        charge_hero: None,
    },
];

/// Clamp TH19 safely to TH18 pinned catalog builds until an official v19 CSV snapshot lands.
#[inline]
fn pinned_catalog_th(th: i64) -> i64 {
    if th >= 19 {
        18
    } else {
        th
    }
}

/// Return all v2 meta builds defined for the given Town Hall (`16..=19`, clamping `19` -> `18`).
pub fn builds_for_th(th: i64) -> Vec<&'static MetaBuildSpec> {
    let resolved = pinned_catalog_th(th);
    META_BUILDS
        .iter()
        .filter(|spec| spec.th == resolved)
        .collect()
}

/// Return all TH-matched Thrower CWL gauntlet builds (`thrower-ruin-smash`,
/// `thrower-smash`, `fireball-thrower`, `rc-charge-thrower`, and `druid-thrower`).
pub fn thrower_gauntlet_builds(th: i64) -> Vec<&'static MetaBuildSpec> {
    let resolved = pinned_catalog_th(th);
    let mut out: Vec<&'static MetaBuildSpec> = META_BUILDS
        .iter()
        .filter(|spec| spec.th == resolved && spec.build_archetype.contains("thrower"))
        .collect();
    out.extend(
        ANTI_THROWER_GAUNTLET_BUILDS
            .iter()
            .filter(|spec| spec.th == resolved),
    );
    out
}

/// Normalize an `--anti <target>` CLI string into a canonical anti-target token.
pub fn normalize_anti_target(raw: &str) -> Result<String, String> {
    let norm = raw.trim().to_ascii_lowercase();
    if matches!(
        norm.as_str(),
        "thrower" | "throwers" | "thrower-smash" | "mass-thrower"
    ) {
        return Ok("thrower".to_owned());
    }
    if matches!(
        norm.as_str(),
        "cwl-dip" | "cwl" | "dip" | "anti-dip" | "up-hit"
    ) {
        return Ok("cwl-dip".to_owned());
    }
    if matches!(norm.as_str(), "th18-dip" | "th18" | "th18-dips") {
        return Ok("th18-dip".to_owned());
    }
    if matches!(norm.as_str(), "th19-dip" | "th19" | "th19-dips") {
        return Ok("th19-dip".to_owned());
    }
    if let Some(arch) = MetaArchetype::from_slug(&norm) {
        return Ok(arch.slug().to_owned());
    }
    Err(format!(
        "unknown --anti target `{raw}` (expected `cwl-dip`, `th18-dip`, `th19-dip`, `thrower`, or a meta archetype slug such as `rc-charge-root-rider`, `zap-totem-dragons`, `fireball-warden`, `clone-blimp-hydra`)"
    ))
}

/// Resolve weighted `meta_v2` builds for `defender_th` (`16..=19`, clamping `19` -> `18`
/// pinned catalog builds), `mode: MetaPoolMode`, and optional `anti_target`:
/// - `None`: TH-matched `weighted_builds(defender_th, mode)`.
/// - `Some("cwl-dip")`: TH17 -> **20% TH17 + 80% TH18** max late-2026 CWL meta;
///   TH16 -> 20% TH16 + 80% TH17; TH18/19 -> 100% TH18 max late-2026 CWL meta.
/// - `Some("th18-dip")`: 100% maxed TH18 meta war builds (`352` camp, `4` CC spells).
/// - `Some("th19-dip")`: 100% maxed TH18 late-2026 CWL meta (highest-pressure dip tier;
///   catalog-exact `1.0x`, honestly badged as TH19-overmatch proxy pending pinned v19 CSV).
/// - `Some("thrower")`: 75% across ALL 5 pro Thrower CWL variants + 25% CWL anti-swap guard.
/// - Any canonical `MetaArchetype` slug: 70% matching builds + 30% guard.
pub fn weighted_builds_for_anti(
    defender_th: i64,
    mode: MetaPoolMode,
    anti_target: Option<&str>,
) -> Result<Vec<(&'static MetaBuildSpec, f64)>, String> {
    let resolved_th = pinned_catalog_th(defender_th);
    let Some(raw_target) = anti_target else {
        let base = weighted_builds(resolved_th, mode);
        if base.is_empty() {
            return Err(format!("no meta_v2 builds defined for TH{defender_th}"));
        }
        return Ok(base);
    };

    let target = normalize_anti_target(raw_target)?;
    if target == "cwl-dip" {
        let mut out = Vec::new();
        if defender_th == 17 {
            for (spec, w) in weighted_builds(18, mode) {
                out.push((spec, 0.80 * w));
            }
            for (spec, w) in weighted_builds(17, mode) {
                out.push((spec, 0.20 * w));
            }
        } else if defender_th == 16 {
            for (spec, w) in weighted_builds(17, mode) {
                out.push((spec, 0.80 * w));
            }
            for (spec, w) in weighted_builds(16, mode) {
                out.push((spec, 0.20 * w));
            }
        } else {
            out = weighted_builds(18, mode);
        }
        if out.is_empty() {
            return Err(format!(
                "no meta_v2 builds defined for cwl-dip on TH{defender_th}"
            ));
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.id().cmp(&b.0.id())));
        let total: f64 = out.iter().map(|(_, w)| *w).sum();
        if total > 0.0 {
            for (_, w) in &mut out {
                *w /= total;
            }
        }
        return Ok(out);
    }
    if target == "th18-dip" || target == "th19-dip" {
        let dips = weighted_builds(18, mode);
        if dips.is_empty() {
            return Err(format!("no TH18 meta_v2 builds defined for {target} pool"));
        }
        return Ok(dips);
    }

    let base_meta = builds_for_th(resolved_th);
    if base_meta.is_empty() {
        return Err(format!("no meta_v2 builds defined for TH{defender_th}"));
    }

    if target == "thrower" {
        let primary = thrower_gauntlet_builds(resolved_th);
        if primary.is_empty() {
            return Err(format!(
                "no Thrower gauntlet builds defined for TH{defender_th}"
            ));
        }
        let guard: Vec<&'static MetaBuildSpec> = base_meta
            .into_iter()
            .filter(|spec| !spec.build_archetype.contains("thrower"))
            .collect();
        let primary_share = if guard.is_empty() { 1.0 } else { 0.75 };
        let guard_share = 1.0 - primary_share;

        let mut out = Vec::with_capacity(primary.len() + guard.len());
        let pw = primary_share / (primary.len() as f64);
        for spec in primary {
            out.push((spec, pw));
        }
        let guard_w_sum: f64 = guard.iter().map(|s| s.weight(mode)).sum();
        if guard_w_sum > 0.0 && guard_share > 0.0 {
            for spec in guard {
                out.push((spec, guard_share * (spec.weight(mode) / guard_w_sum)));
            }
        }
        return Ok(out);
    }

    let arch = MetaArchetype::from_slug(&target)
        .ok_or_else(|| format!("unsupported --anti target `{raw_target}`"))?;
    let primary: Vec<&'static MetaBuildSpec> = base_meta
        .iter()
        .copied()
        .filter(|spec| spec.archetype == arch)
        .collect();
    if primary.is_empty() {
        return Err(format!("no `{target}` builds defined for TH{defender_th}"));
    }
    let guard: Vec<&'static MetaBuildSpec> = base_meta
        .into_iter()
        .filter(|spec| spec.archetype != arch)
        .collect();
    let primary_share = if guard.is_empty() { 1.0 } else { 0.70 };
    let guard_share = 1.0 - primary_share;

    let mut out = Vec::with_capacity(primary.len() + guard.len());
    let pw = primary_share / (primary.len() as f64);
    for spec in primary {
        out.push((spec, pw));
    }
    let guard_w_sum: f64 = guard.iter().map(|s| s.weight(mode)).sum();
    if guard_w_sum > 0.0 && guard_share > 0.0 {
        for spec in guard {
            out.push((spec, guard_share * (spec.weight(mode) / guard_w_sum)));
        }
    }
    Ok(out)
}

/// Return weighted builds specialized against an explicit `--anti <target>` threat.
pub fn anti_target_weighted_builds(
    th: i64,
    mode: MetaPoolMode,
    anti_target: &str,
) -> Result<Vec<(&'static MetaBuildSpec, f64)>, String> {
    weighted_builds_for_anti(th, mode, Some(anti_target))
}

/// Return TH-filtered v2 builds with weights normalized to sum to 1.0 for the
/// requested evaluation mode (`Ranked` or `War`).
pub fn weighted_builds(th: i64, mode: MetaPoolMode) -> Vec<(&'static MetaBuildSpec, f64)> {
    let builds = builds_for_th(th);
    let total: f64 = builds.iter().map(|spec| spec.weight(mode)).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    builds
        .into_iter()
        .map(|spec| (spec, spec.weight(mode) / total))
        .collect()
}

/// Lookup a v2 build by either its `id()` (`"rc-charge-root-rider-18-1"`) or
/// its `army_key()` (`"meta_v2:rc-charge-root-rider-18-1"`).
pub fn by_id(id: &str) -> Option<&'static MetaBuildSpec> {
    let stripped = id.strip_prefix("meta_v2:").unwrap_or(id);
    META_BUILDS
        .iter()
        .chain(ANTI_THROWER_GAUNTLET_BUILDS.iter())
        .find(|spec| spec.id() == stripped)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::armies;
    use crate::test_support::with_compiler;

    #[test]
    fn default_loadout_assigns_distinct_th16_legal_pets_and_fixes_rc_king() {
        let rc = armies::default_loadout("Royal Champion").expect("RC loadout");
        assert_eq!(rc.at("pet").str(), "Spirit Fox");
        let bk = armies::default_loadout("Barbarian King").expect("BK loadout");
        assert_eq!(bk.at("pet").str(), "Frosty");

        let mut pets = BTreeSet::new();
        for hero in [
            "Archer Queen",
            "Barbarian King",
            "Grand Warden",
            "Royal Champion",
            "Minion Prince",
            "Dragon Duke",
        ] {
            let loadout = armies::default_loadout(hero).expect("known hero");
            let pet = loadout.at("pet").str().to_owned();
            assert!(
                pets.insert(pet.clone()),
                "duplicate default pet {pet} on {hero}"
            );
        }
        assert_eq!(pets.len(), 6);
    }

    #[test]
    fn loadouts_honors_build_pets_and_explicit_loadout_precedence() {
        let heroes = vec![
            string("Barbarian King"),
            string("Royal Champion"),
            string("Grand Warden"),
        ];
        let mut build = object();
        let mut pets = object();
        put(&mut pets, "Barbarian King", string("Phoenix"));
        put(&mut pets, "Grand Warden", string("Frosty"));
        put(&mut build, "pets", pets);

        let mut explicit = object();
        put(
            &mut explicit,
            "Grand Warden",
            array([string("Fireball"), string("Rage Gem")]),
        );
        put(
            &mut explicit,
            "Royal Champion",
            array([
                string("Electro Boots"),
                string("Haste Vial"),
                string("Diggy"),
            ]),
        );
        put(&mut build, "loadouts", explicit);

        let resolved = armies::loadouts(&build, &heroes).expect("resolved loadouts");
        assert_eq!(
            resolved.at("Barbarian King").at("pet").str(),
            "Phoenix",
            "pets key should override default pet"
        );
        assert_eq!(
            resolved.at("Grand Warden").at("pet").str(),
            "Frosty",
            "pets key should fill omitted pet in 2-element loadout"
        );
        assert_eq!(
            resolved.at("Royal Champion").at("pet").str(),
            "Diggy",
            "explicit 3rd loadout element must take precedence"
        );
    }

    #[test]
    fn all_meta_v2_builds_are_catalog_legal_and_compile_cleanly() {
        with_compiler(|compiler| {
            let mut ids = BTreeSet::new();
            for spec in META_BUILDS {
                assert!(
                    ids.insert(spec.id()),
                    "duplicate meta_v2 build id {}",
                    spec.id()
                );
                let build = spec.to_build_json();
                let mut plan = compiler
                    .plan_for_build(&build, 0.0, 1, &Default::default())
                    .unwrap_or_else(|err| panic!("{} failed to compile: {err}", spec.id()));
                compiler
                    .require_legal(&mut plan)
                    .unwrap_or_else(|err| panic!("{} failed legality check: {err}", spec.id()));
                crate::content::validate_plan(&plan)
                    .unwrap_or_else(|err| panic!("{} failed content validation: {err}", spec.id()));
            }
        });
    }

    #[test]
    fn meta_v2_covers_every_required_archetype_and_normalizes_weights() {
        for th in [16, 17, 18] {
            let builds = builds_for_th(th);
            assert!(
                builds.len() >= 8,
                "TH{th} should have at least 8 meta builds"
            );
            let archetypes: BTreeSet<MetaArchetype> = builds.iter().map(|b| b.archetype).collect();
            for expected in [
                MetaArchetype::RcChargeRootRider,
                MetaArchetype::FireballWarden,
                MetaArchetype::CloneBlimpHydra,
                MetaArchetype::ZapTotemDragons,
                MetaArchetype::ThrowerSuperYetiSmash,
                MetaArchetype::QueenChargeLaloHybrid,
                MetaArchetype::ElectroDragon,
            ] {
                assert!(
                    archetypes.contains(&expected),
                    "TH{th} missing archetype {expected:?}"
                );
            }
            if th == 18 {
                assert!(archetypes.contains(&MetaArchetype::MeteorGolemSmash));
            } else {
                assert!(!archetypes.contains(&MetaArchetype::MeteorGolemSmash));
            }
            for mode in [MetaPoolMode::Ranked, MetaPoolMode::War] {
                let weighted = weighted_builds(th, mode);
                let total: f64 = weighted.iter().map(|(_, w)| *w).sum();
                assert!(
                    (total - 1.0).abs() < 1e-12,
                    "TH{th} {mode:?} weights sum to {total}"
                );
            }
        }
    }

    #[test]
    fn anti_thrower_gauntlet_builds_are_catalog_legal_and_compile_cleanly() {
        with_compiler(|compiler| {
            let mut ids = BTreeSet::new();
            for spec in ANTI_THROWER_GAUNTLET_BUILDS {
                assert!(
                    ids.insert(spec.id()),
                    "duplicate gauntlet build id {}",
                    spec.id()
                );
                let build = spec.to_build_json();
                let mut plan = compiler
                    .plan_for_build(&build, 0.0, 1, &Default::default())
                    .unwrap_or_else(|err| panic!("{} failed to compile: {err}", spec.id()));
                compiler
                    .require_legal(&mut plan)
                    .unwrap_or_else(|err| panic!("{} failed legality check: {err}", spec.id()));
                crate::content::validate_plan(&plan)
                    .unwrap_or_else(|err| panic!("{} failed content validation: {err}", spec.id()));
            }
        });
        for th in [17, 18] {
            let gauntlet = thrower_gauntlet_builds(th);
            assert!(
                gauntlet.len() >= 5,
                "TH{th} should have >= 5 Thrower variants, got {}",
                gauntlet.len()
            );
            let weighted = anti_target_weighted_builds(th, MetaPoolMode::War, "thrower")
                .expect("anti-thrower weighted pool");
            let total: f64 = weighted.iter().map(|(_, w)| *w).sum();
            assert!((total - 1.0).abs() < 1e-12, "weights must sum to 1.0");
            let thrower_w: f64 = weighted
                .iter()
                .filter(|(s, _)| s.build_archetype.contains("thrower"))
                .map(|(_, w)| *w)
                .sum();
            assert!(
                (thrower_w - 0.75).abs() < 1e-9,
                "TH{th} Thrower gauntlet share should be 75% (got {thrower_w})"
            );
        }
        // Verify CWL dip-up matrix & TH19 safe clamping.
        let cwl17 =
            weighted_builds_for_anti(17, MetaPoolMode::War, Some("cwl-dip")).expect("TH17 cwl-dip");
        let th18_share: f64 = cwl17
            .iter()
            .filter(|(s, _)| s.th == 18)
            .map(|(_, w)| *w)
            .sum();
        let th17_share: f64 = cwl17
            .iter()
            .filter(|(s, _)| s.th == 17)
            .map(|(_, w)| *w)
            .sum();
        assert!((th18_share - 0.80).abs() < 1e-9, "got {th18_share}");
        assert!((th17_share - 0.20).abs() < 1e-9, "got {th17_share}");
        let th19_dip = weighted_builds_for_anti(19, MetaPoolMode::War, Some("th19-dip"))
            .expect("TH19 th19-dip");
        assert!(!th19_dip.is_empty());
        assert!(th19_dip.iter().all(|(s, _)| s.th == 18));
        assert_eq!(normalize_anti_target("dip").as_deref(), Ok("cwl-dip"));
        assert_eq!(normalize_anti_target("th19").as_deref(), Ok("th19-dip"));
    }
}
