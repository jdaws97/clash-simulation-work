//! Structural, Tactical, Mode, Setup & Heatmap-Guided Mutation Operators for TH17 Bases.

use clash_layout::model::Mode;

use crate::genome::{
    ArchStyle, BaseGenome, CcPreset, CraftingChoice, HeroQuartet, SpellTowerPair, TrapStrategy,
};
use crate::Rng64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MutationKind {
    SkeletonShape,
    OpenMouths,
    BuildingSlots,
    DefenseModes,
    DirectionalAim,
    HeroesAndCc,
    TrapStrategy,
    StyleJump,
}

impl BaseGenome {
    /// Apply a focused, domain-meaningful mutation to produce a child base candidate.
    pub fn mutate(&self, rng: &mut Rng64) -> (Self, MutationKind) {
        let mut child = self.clone();
        child.separate_openings();
        let roll = rng.next_usize(100);
        let kind = match roll {
            0..=17 => {
                // Adjust compartment widths/heights, channel width, or global core shift
                match rng.next_usize(4) {
                    0 => child.core_w_delta = rng.range_i32(-1, 1),
                    1 => child.core_h_delta = rng.range_i32(-1, 1),
                    2 if child.style == ArchStyle::Procedural && child.open_mouth_mask != 0 => {
                        child.channel_width = 5 - child.channel_width;
                    }
                    2 => child.divider_mask ^= 1 << rng.next_usize(3),
                    _ => {
                        child.shift_x = rng.range_i32(-1, 1);
                        child.shift_y = rng.range_i32(-1, 1);
                    }
                }
                if rng.chance(0.4) {
                    let bit = 1_u16 << rng.next_usize(4);
                    child.divider_mask ^= bit;
                }
                MutationKind::SkeletonShape
            }
            18..=32 => {
                // Toggle 1-2 open C-compartment mouths (alters SWB & Rule-of-3 pathing!)
                let bit = 1_u16 << rng.next_usize(5);
                child.open_mouth_mask ^= bit;
                if child.style != ArchStyle::Procedural && rng.chance(0.35) {
                    child.rotation = (child.rotation + rng.range_i32(1, 3) as u8) & 3;
                }
                MutationKind::OpenMouths
            }
            33..=54 => {
                // Re-pack building slots / storage-interior balance / minor-defense integration
                child.slot_seed = rng.next_u64();
                if rng.chance(0.45) {
                    child.interior_storages = rng.range_i32(5, 9) as usize;
                }
                if rng.chance(0.45) {
                    child.interior_minor_defs = rng.range_i32(5, 9) as usize;
                }
                MutationKind::BuildingSlots
            }
            55..=69 => {
                // Mutate Spell Tower modes, Inferno single/multi split, X-Bow air/ground, MGT/Crafting
                match rng.next_usize(5) {
                    0 => {
                        child.spell_towers = SpellTowerPair::pick(child.allow_eq_tower, rng);
                    }
                    1 => {
                        child.inferno_singles = rng.range_i32(0, 3) as u8;
                    }
                    2 => {
                        child.xbow_air_count = rng.range_i32(1, 4) as u8;
                    }
                    3 => {
                        child.mgt_short = !child.mgt_short;
                    }
                    _ => {
                        if child.include_crafting {
                            child.crafting = match rng.next_usize(3) {
                                0 => CraftingChoice::Hunter,
                                1 => CraftingChoice::Candle,
                                _ => CraftingChoice::Cake,
                            };
                        } else {
                            child.spell_towers = SpellTowerPair::pick(child.allow_eq_tower, rng);
                        }
                    }
                }
                MutationKind::DefenseModes
            }
            70..=79 => {
                // Re-aim Firespitters or Air Sweepers
                let fs_dirs = [Mode::N, Mode::E, Mode::S, Mode::W];
                let sw_dirs = [
                    Mode::N,
                    Mode::NE,
                    Mode::E,
                    Mode::SE,
                    Mode::S,
                    Mode::SW,
                    Mode::W,
                    Mode::NW,
                ];
                if rng.chance(0.5) {
                    let i = rng.next_usize(2);
                    child.firespitter_dirs[i] = if rng.chance(0.25) {
                        None
                    } else {
                        Some(fs_dirs[rng.next_usize(4)])
                    };
                } else {
                    let i = rng.next_usize(2);
                    child.sweeper_dirs[i] = if rng.chance(0.25) {
                        None
                    } else {
                        Some(sw_dirs[rng.next_usize(8)])
                    };
                }
                MutationKind::DirectionalAim
            }
            80..=88 => {
                // Swap Defending Heroes or CC Preset
                if rng.chance(0.5) {
                    child.cc = CcPreset::ALL[rng.next_usize(CcPreset::ALL.len())];
                } else {
                    child.heroes = HeroQuartet::ALL[rng.next_usize(HeroQuartet::ALL.len())];
                }
                MutationKind::HeroesAndCc
            }
            89..=96 => {
                // Mutate Trap Strategy & Trap Seed (hidden-info deception surgery!)
                child.trap_seed = rng.next_u64();
                if rng.chance(0.55) {
                    child.trap_strategy =
                        TrapStrategy::ALL[rng.next_usize(TrapStrategy::ALL.len())];
                }
                MutationKind::TrapStrategy
            }
            _ => {
                // Style exploration jump preserving defensive setup preferences
                if child.style == ArchStyle::Procedural {
                    child.divider_mask = rng.next_u64() as u16;
                    child.partition_salt = Some(rng.next_u64() as u16);
                    child.open_mouth_mask = 1 << rng.next_usize(5);
                } else {
                    child.style = ArchStyle::ALL[rng.next_usize(ArchStyle::ALL.len())];
                }
                child.slot_seed = rng.next_u64();
                child.trap_seed = rng.next_u64();
                MutationKind::StyleJump
            }
        };
        child.enforce_eq_anti_air_balance();
        (child, kind)
    }

    /// Targeted counter-mutation driven by which archetype broke the base!
    /// E.g., if Dragons tripled the base -> tighten air/Sweeper/SAM/AirBomb setup;
    /// if Fireball tripled -> re-pack core spread; if Root Riders/Throwers tripled ->
    /// adjust C-mouths, Inferno/Spell Towers, and Ground Smash traps!
    pub fn mutate_counter_archetype(&self, worst_archetype: &str, rng: &mut Rng64) -> Self {
        let mut child = self.clone();
        child.separate_openings();
        let lower = worst_archetype.to_ascii_lowercase();
        if lower.contains("dragon")
            || lower.contains("totem")
            || lower.contains("hydra")
            || lower.contains("lalo")
            || lower.contains("blimp")
        {
            child.trap_strategy = TrapStrategy::AntiAirBlimp;
            child.trap_seed = rng.next_u64();
            if rng.chance(0.75) {
                // Multi-Infernos shred Sky Wagon Minions, Cloned Balloons, Boogers & Dragons
                // simultaneously even while Totems absorb single-target locks!
                child.inferno_singles = if rng.chance(0.80) { 0 } else { 1 };
            }
            if rng.chance(0.75) {
                child.xbow_air_count = 4;
            }
            if child.include_crafting && rng.chance(0.5) {
                child.crafting = CraftingChoice::Cake;
            }
            // Actively re-aim Air Sweepers and Firespitters against air corridors
            let fs_dirs = [Mode::N, Mode::E, Mode::S, Mode::W];
            let sw_dirs = [
                Mode::N,
                Mode::NE,
                Mode::E,
                Mode::SE,
                Mode::S,
                Mode::SW,
                Mode::W,
                Mode::NW,
            ];
            if rng.chance(0.6) {
                let si = rng.next_usize(2);
                child.sweeper_dirs[si] = Some(sw_dirs[rng.next_usize(8)]);
            }
            if rng.chance(0.5) {
                let fi = rng.next_usize(2);
                child.firespitter_dirs[fi] = Some(fs_dirs[rng.next_usize(4)]);
            }
            if rng.chance(0.70) {
                // Poison & Rage Spell Towers ignore Totems and cripple Dragons / Cloned Balloons!
                child.spell_towers = match rng.next_usize(5) {
                    0 => SpellTowerPair::DoublePoison,
                    1 => SpellTowerPair::RagePoison,
                    2 => SpellTowerPair::PoisonRage,
                    3 => SpellTowerPair::DoubleRage,
                    _ => SpellTowerPair::InvisPoison,
                };
            }
            if rng.chance(0.70) {
                // True air-killing CCs (Super Minions, Super Dragon, Lava Hound) instead of ground stalls
                child.cc = match rng.next_usize(5) {
                    0 => CcPreset::TripleSuperMinionHh,
                    1 => CcPreset::IceSuperMinionHh,
                    2 => CcPreset::SuperMinionDragonHh,
                    3 => CcPreset::SuperDragonIce,
                    _ => CcPreset::HoundHeadhunter,
                };
            }
            if rng.chance(0.4) {
                child.heroes = if rng.chance(0.5) {
                    HeroQuartet::AqMpRcDd
                } else {
                    HeroQuartet::AqBkMpDd
                };
            }
            if rng.chance(0.55) {
                child.slot_seed = rng.next_u64();
            }
        } else if lower.contains("fireball") {
            child.slot_seed = rng.next_u64();
            child.core_w_delta = rng.range_i32(-1, 1);
            child.core_h_delta = rng.range_i32(-1, 1);
            if rng.chance(0.5) {
                child.spell_towers = if rng.chance(0.5) {
                    SpellTowerPair::InvisPoison
                } else {
                    SpellTowerPair::DoubleInvis
                };
            }
        } else if lower.contains("meteor")
            || lower.contains("root")
            || lower.contains("thrower")
            || lower.contains("yeti")
            || lower.contains("bowler")
            || lower.contains("witch")
        {
            child.trap_strategy = if rng.chance(0.55) {
                TrapStrategy::AntiGroundSmash
            } else {
                TrapStrategy::BaitedThAmbush
            };
            child.trap_seed = rng.next_u64();
            child.open_mouth_mask ^= 1_u16 << rng.next_usize(4);
            // Against high-HP Meteor Golems, mix in 1-2 Single Infernos & Ground X-Bows!
            if lower.contains("meteor") && rng.chance(0.6) {
                child.inferno_singles = rng.range_i32(1, 2) as u8;
                child.xbow_air_count = rng.range_i32(1, 2) as u8;
            }
            if rng.chance(0.5) {
                child.cc = if rng.chance(0.5) {
                    CcPreset::TripleIceGolemHh
                } else {
                    CcPreset::DoubleFurnaceIce
                };
            }
            if rng.chance(0.55) {
                child.spell_towers = if child.allow_eq_tower {
                    match rng.next_usize(4) {
                        0 => SpellTowerPair::RageEq,
                        1 => SpellTowerPair::EqRage,
                        2 => SpellTowerPair::InvisEq,
                        _ => SpellTowerPair::PoisonEq,
                    }
                } else if rng.chance(0.5) {
                    SpellTowerPair::RagePoison
                } else {
                    SpellTowerPair::InvisRage
                };
            }
        } else {
            let (m, _) = self.mutate(rng);
            return m;
        }
        child.enforce_eq_anti_air_balance();
        child
    }
}
