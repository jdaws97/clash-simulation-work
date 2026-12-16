//! Opt-in zero-overhead `BattleTelemetry` X-Ray recorder for first-principles
//! TH17/TH18+ trajectory, spell-forcing, trap, CC, and hero-defense diagnostics.
//!
//! When `Battle.telemetry` is `None`, simulation incurs a single branch check
//! and zero allocations. When enabled via `Battle::run_with_telemetry` or
//! `run_compiled_with_telemetry`, heatmaps are recorded in exact `[0..44)`
//! village tile coordinates (row-major `y * 44 + x`).

pub mod air;
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::compiled::CompiledLayout;
use crate::content::ContentError;
use crate::json::Json;
use crate::labels::{Name, Tag};
use crate::setup;
use crate::state::{Battle, BattleResult, Building, BuildingId, Team, UnitRef};

pub const GRID_DIM: usize = 44;
pub const GRID_LEN: usize = GRID_DIM * GRID_DIM;

#[inline]
pub fn world_to_village_tile(x: f64, y: f64, margin: f64) -> (usize, usize) {
    let vx = (x - margin).floor().clamp(0.0, (GRID_DIM - 1) as f64) as usize;
    let vy = (y - margin).floor().clamp(0.0, (GRID_DIM - 1) as f64) as usize;
    (vx, vy)
}

#[inline]
pub fn village_index(vx: usize, vy: usize) -> usize {
    vy * GRID_DIM + vx
}

/// Observations on the real layout, never inputs to attacker planning.
#[derive(Clone, Debug, Default)]
pub struct DefenseStats {
    pub totem_absorbed: f64,
    pub tome_blocked_raw: f64,
    pub sweeper_tiles: f64,
    pub th_hidden_seconds: f64,
    pub tower_casts: u32,
    pub rage_weapon_seconds: f64,
}

#[derive(Clone, Debug, Default)]
pub struct BattleTelemetry {
    /// Direct copies only. Summons produced by cloned troops inherit expiry
    /// but do not cost the original Clone spell any extra capacity.
    pub clone_copies: Vec<(String, f64)>,
    /// Live recipients including any lingering boosts after leaving the aura.
    pub peak_rage_housing: i64,
    pub rage_over_cap_seconds: f64,
    pub wagon_launches: Vec<f64>,
    /// Sky Wagon or Battle Blimp in a single-siege army.
    pub siege_damage: f64,
    pub siege_damage_by_source: Vec<(String, f64)>,
    pub siege_trap_damage: f64,
    pub siege_tome_blocked_raw: f64,
    pub siege_live_seconds: f64,
    pub siege_tome_seconds: f64,
    pub siege_ad_range_seconds: f64,
    pub siege_ad_lock_seconds: f64,
    pub arrow_air_defense_kills: u32,
    pub arrow_sweeper_kills: u32,
    pub defense: DefenseStats,
    pub rc_charge_heat: Vec<f64>, // 44*44 village grid (row-major y*44 + x)
    pub ground_core_heat: Vec<f64>, // 44*44 village grid
    pub blimp_flight_heat: Vec<f64>, // 44*44 village grid
    pub dragon_air_heat: Vec<f64>, // 44*44 village grid
    pub healer_heat: Vec<f64>,    // 44*44 village grid
    pub tome_expiry_heat: Vec<f64>, // 44*44 village grid (live attackers 0..5s after Tome ends)
    pub wb_target_walls: Vec<(i32, i32)>, // village (tx, ty) wall tiles targeted/hit by WB/SWB
    pub tome_cast_time_s: Option<f64>,
    pub tome_destruction_at_cast: Option<f64>,
    pub remaining_core_dps_after_tome: f64,
    pub spells_burned_before_50pct: u32,
    pub rc_recall_or_death_time_s: Option<f64>,
    pub blimp_killed_before_drop: bool,
    pub total_trap_damage: f64,
    pub units_sprung: u32,
    pub cc_emerge_time_s: Option<f64>,
    pub cc_damage_dealt: f64,
    pub def_hero_damage_dealt: Vec<(String, f64)>, // (hero_name, dmg_dealt)
    pub def_hero_damage_tanked: Vec<(String, f64)>, // (hero_name, dmg_absorbed)
    pub building_damage_dealt: Vec<(usize, f64)>,  // (building_idx, dmg_dealt)
    /// Per-building `(village_tx, village_ty, survived_count, total_count)` recorded at battle end.
    pub building_survival_counts: Vec<((i32, i32), u32, u32)>,
}

fn add_grid(dst: &mut Vec<f64>, src: &[f64]) {
    if src.is_empty() {
        return;
    }
    if dst.len() < GRID_LEN {
        dst.resize(GRID_LEN, 0.0);
    }
    let len = dst.len().min(src.len());
    for i in 0..len {
        dst[i] += src[i];
    }
}

fn min_opt(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

fn add_named(vec: &mut Vec<(String, f64)>, name: &str, amount: f64) {
    if let Some((_, total)) = vec.iter_mut().find(|(k, _)| k == name) {
        *total += amount;
    } else {
        vec.push((name.to_owned(), amount));
    }
}

fn add_indexed(vec: &mut Vec<(usize, f64)>, idx: usize, amount: f64) {
    if let Some((_, total)) = vec.iter_mut().find(|(k, _)| *k == idx) {
        *total += amount;
    } else {
        vec.push((idx, amount));
    }
}

impl BattleTelemetry {
    pub fn new() -> Self {
        Self {
            rc_charge_heat: vec![0.0; GRID_LEN],
            ground_core_heat: vec![0.0; GRID_LEN],
            blimp_flight_heat: vec![0.0; GRID_LEN],
            dragon_air_heat: vec![0.0; GRID_LEN],
            healer_heat: vec![0.0; GRID_LEN],
            tome_expiry_heat: vec![0.0; GRID_LEN],
            ..Self::default()
        }
    }

    /// Aggregate heatmaps and combat metrics from another battle into `self`.
    pub fn merge_from(&mut self, other: &BattleTelemetry) {
        for (name, count) in &other.clone_copies {
            add_named(&mut self.clone_copies, name, *count);
        }
        self.peak_rage_housing = self.peak_rage_housing.max(other.peak_rage_housing);
        self.rage_over_cap_seconds += other.rage_over_cap_seconds;
        self.wagon_launches.extend_from_slice(&other.wagon_launches);
        self.siege_damage += other.siege_damage;
        for (name, amount) in &other.siege_damage_by_source {
            add_named(&mut self.siege_damage_by_source, name, *amount);
        }
        self.siege_trap_damage += other.siege_trap_damage;
        self.siege_tome_blocked_raw += other.siege_tome_blocked_raw;
        self.siege_live_seconds += other.siege_live_seconds;
        self.siege_tome_seconds += other.siege_tome_seconds;
        self.siege_ad_range_seconds += other.siege_ad_range_seconds;
        self.siege_ad_lock_seconds += other.siege_ad_lock_seconds;
        self.arrow_air_defense_kills += other.arrow_air_defense_kills;
        self.arrow_sweeper_kills += other.arrow_sweeper_kills;
        add_grid(&mut self.rc_charge_heat, &other.rc_charge_heat);
        add_grid(&mut self.ground_core_heat, &other.ground_core_heat);
        add_grid(&mut self.blimp_flight_heat, &other.blimp_flight_heat);
        add_grid(&mut self.dragon_air_heat, &other.dragon_air_heat);
        add_grid(&mut self.healer_heat, &other.healer_heat);
        add_grid(&mut self.tome_expiry_heat, &other.tome_expiry_heat);
        self.wb_target_walls
            .extend_from_slice(&other.wb_target_walls);
        self.tome_cast_time_s = min_opt(self.tome_cast_time_s, other.tome_cast_time_s);
        self.tome_destruction_at_cast = min_opt(
            self.tome_destruction_at_cast,
            other.tome_destruction_at_cast,
        );
        self.remaining_core_dps_after_tome += other.remaining_core_dps_after_tome;
        self.spells_burned_before_50pct += other.spells_burned_before_50pct;
        self.rc_recall_or_death_time_s = min_opt(
            self.rc_recall_or_death_time_s,
            other.rc_recall_or_death_time_s,
        );
        self.blimp_killed_before_drop |= other.blimp_killed_before_drop;
        self.total_trap_damage += other.total_trap_damage;
        self.defense.totem_absorbed += other.defense.totem_absorbed;
        self.defense.tome_blocked_raw += other.defense.tome_blocked_raw;
        self.defense.sweeper_tiles += other.defense.sweeper_tiles;
        self.defense.th_hidden_seconds += other.defense.th_hidden_seconds;
        self.defense.tower_casts += other.defense.tower_casts;
        self.defense.rage_weapon_seconds += other.defense.rage_weapon_seconds;
        self.units_sprung += other.units_sprung;
        self.cc_emerge_time_s = min_opt(self.cc_emerge_time_s, other.cc_emerge_time_s);
        self.cc_damage_dealt += other.cc_damage_dealt;
        for (name, dmg) in &other.def_hero_damage_dealt {
            add_named(&mut self.def_hero_damage_dealt, name, *dmg);
        }
        for (name, dmg) in &other.def_hero_damage_tanked {
            add_named(&mut self.def_hero_damage_tanked, name, *dmg);
        }
        for &(idx, dmg) in &other.building_damage_dealt {
            add_indexed(&mut self.building_damage_dealt, idx, dmg);
        }
        for &(pos, alive, total) in &other.building_survival_counts {
            if let Some((_, a, t)) = self
                .building_survival_counts
                .iter_mut()
                .find(|(p, _, _)| *p == pos)
            {
                *a += alive;
                *t += total;
            } else {
                self.building_survival_counts.push((pos, alive, total));
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct TelemetryRecorder {
    pub(crate) air: Option<Box<air::AirCombat>>,
    margin: f64,
    tome_end_t: Option<f64>,
    core_dps_recorded: bool,
    pub data: BattleTelemetry,
}

fn building_effective_dps(building: &Building, def_mult: f64) -> f64 {
    if !building.alive || building.extra.unavailable {
        return 0.0;
    }
    let Some(w) = &building.weapon else {
        return 0.0;
    };
    if w.interval <= 0.0 {
        return 0.0;
    }
    let base = match w.kind.as_str() {
        "spell_tower" | "sweeper" | "hook" => 0.0,
        "inferno_single" => {
            if w.extra.ramp.len() >= 2 {
                w.extra.ramp[1].1 / w.interval
            } else if let Some(&(_, dmg)) = w.extra.ramp.first() {
                dmg / w.interval
            } else {
                w.damage / w.interval
            }
        }
        "inferno_multi" | "giga_inferno" => {
            (w.damage / w.interval) * (w.extra.targets.max(1) as f64)
        }
        "multi_archer" => (w.damage / w.interval) * 3.0,
        "ricochet" => (w.damage + w.extra.bounce) / w.interval,
        "firespitter" => {
            let shots = w.extra.shots.max(1) as f64;
            let cycle = w.interval + shots * w.extra.gap;
            if cycle > 0.0 {
                (w.damage * shots) / cycle
            } else {
                0.0
            }
        }
        "burst" | "mortar_burst" => {
            let shots = w.extra.shots.max(1) as f64;
            let cycle = w.interval + (shots - 1.0).max(0.0) * w.extra.gap;
            if cycle > 0.0 {
                (w.damage * shots) / cycle
            } else {
                0.0
            }
        }
        "inferno_artillery" => (w.damage * 4.0) / w.interval,
        "super_wizard" => (w.damage + w.extra.secondary * 2.0) / w.interval,
        "monolith" => (w.damage + 400.0) / w.interval,
        _ => w.damage / w.interval,
    };
    base * def_mult
}

fn surviving_core_dps(battle: &Battle) -> f64 {
    battle
        .buildings
        .iter()
        .map(|b| building_effective_dps(b, battle.def_mult))
        .sum()
}

impl TelemetryRecorder {
    pub fn new(battle: &Battle) -> Self {
        let mut data = BattleTelemetry::new();
        for u in &battle.defenders {
            if u.is_hero {
                add_named(&mut data.def_hero_damage_dealt, &u.name, 0.0);
                add_named(&mut data.def_hero_damage_tanked, &u.name, 0.0);
            }
        }
        Self {
            air: None,
            margin: battle.catalog.margin,
            tome_end_t: None,
            core_dps_recorded: false,
            data,
        }
    }

    pub fn on_tome_cast(&mut self, t: f64, duration: f64, destruction: f64) {
        if self.data.tome_cast_time_s.is_none() {
            self.data.tome_cast_time_s = Some(t);
            self.data.tome_destruction_at_cast = Some(destruction);
            self.tome_end_t = Some(t + duration);
        }
    }

    pub fn on_wb_wall(&mut self, world_tx: i32, world_ty: i32) {
        let margin_i = self.margin as i32;
        let vx = (world_tx - margin_i).clamp(0, (GRID_DIM - 1) as i32);
        let vy = (world_ty - margin_i).clamp(0, (GRID_DIM - 1) as i32);
        let tile = (vx, vy);
        if !self.data.wb_target_walls.contains(&tile) {
            self.data.wb_target_walls.push(tile);
        }
    }

    pub fn on_spell_cast(&mut self, destruction_pct: usize) {
        if destruction_pct < 50 {
            self.data.spells_burned_before_50pct += 1;
        }
    }

    pub fn on_rc_recall_or_death(&mut self, t: f64) {
        if self.data.rc_recall_or_death_time_s.is_none() {
            self.data.rc_recall_or_death_time_s = Some(t);
        }
    }

    pub fn on_blimp_killed(&mut self) {
        self.data.blimp_killed_before_drop = true;
    }

    pub fn on_air_siege_damage(&mut self, source: &str, amount: f64) {
        self.data.siege_damage += amount;
        add_named(&mut self.data.siege_damage_by_source, source, amount);
    }

    pub fn on_trap_damage(&mut self, amount: f64) {
        self.data.total_trap_damage += amount;
    }

    pub fn on_unit_sprung(&mut self) {
        self.data.units_sprung += 1;
    }

    pub fn on_cc_emerge(&mut self, t: f64) {
        if self.data.cc_emerge_time_s.is_none() {
            self.data.cc_emerge_time_s = Some(t);
        }
    }

    pub fn on_cc_damage(&mut self, amount: f64) {
        self.data.cc_damage_dealt += amount;
    }

    pub fn on_def_hero_damage_dealt(&mut self, hero_name: &str, amount: f64) {
        add_named(&mut self.data.def_hero_damage_dealt, hero_name, amount);
    }

    pub fn on_def_hero_damage_tanked(&mut self, hero_name: &str, amount: f64) {
        add_named(&mut self.data.def_hero_damage_tanked, hero_name, amount);
    }

    pub fn on_building_damage_dealt(&mut self, building_id: BuildingId, amount: f64) {
        add_indexed(&mut self.data.building_damage_dealt, building_id.0, amount);
    }

    pub fn sample_tick(&mut self, battle: &Battle) {
        let t = battle.t;
        let dt = battle.dt;
        let margin = self.margin;
        if battle
            .th
            .is_some_and(|id| battle.building(id).alive && t < battle.building(id).invisible_until)
        {
            self.data.defense.th_hidden_seconds += dt;
        }
        for b in &battle.buildings {
            if t < b.rage_until
                && b.alive
                && !b.disabled(t)
                && !b.extra.unavailable
                && (!b.hidden_tesla || b.revealed)
                && b.weapon
                    .as_ref()
                    .is_some_and(|w| !matches!(w.kind, Tag::Sweeper | Tag::SpellTower | Tag::Hook))
            {
                self.data.defense.rage_weapon_seconds += dt;
            }
        }

        let in_tome_expiry = if let Some(end_t) = self.tome_end_t {
            if t >= end_t {
                if !self.core_dps_recorded {
                    self.data.remaining_core_dps_after_tome = surviving_core_dps(battle);
                    self.core_dps_recorded = true;
                }
                t <= end_t + 5.0
            } else {
                false
            }
        } else {
            false
        };

        let mut rage_housing = 0;
        for u in battle.attackers_pool() {
            if !u.alive || u.extra.recalled.is_some() || u.extra.suspended {
                continue;
            }
            if u.extra
                .rage_auras
                .iter()
                .any(|(_, (until, increase))| t < *until && *increase > 0.)
            {
                rage_housing += crate::traps::housing(u);
            }
            if matches!(u.name_id, Name::SkyWagon | Name::BattleBlimp) {
                self.data.siege_live_seconds += dt;
                if u.extra.tomes.iter().any(|(_, until)| t < *until) {
                    self.data.siege_tome_seconds += dt;
                }
                // Count time in the union of active Air Defense rings once per tick.
                let mut exposed = false;
                for b in &battle.buildings {
                    if b.key != "ad" || !b.alive || b.disabled(t) || b.extra.unavailable {
                        continue;
                    }
                    let Some(w) = b.weapon.as_ref() else { continue };
                    if w.ammunition == Some(0) || b.dist(u.x, u.y) > w.range {
                        continue;
                    }
                    exposed = true;
                    if w.target == Some(u.reference()) {
                        self.data.siege_ad_lock_seconds += dt;
                        break;
                    }
                }
                if exposed {
                    self.data.siege_ad_range_seconds += dt;
                }
            }
            let (vx, vy) = world_to_village_tile(u.x, u.y, margin);
            let idx = village_index(vx, vy);
            let weight = if u.is_hero {
                2.5
            } else {
                (u.housing.max(1) as f64) / 10.0
            };

            if u.name_id == Name::RoyalChampion {
                self.data.rc_charge_heat[idx] += dt;
            } else if u.name_id == Name::BattleBlimp {
                self.data.blimp_flight_heat[idx] += dt;
            } else if u.name_id == Name::Healer {
                self.data.healer_heat[idx] += dt;
            } else if u.flying {
                if !matches!(
                    u.name_id,
                    Name::Bat | Name::LavaPup | Name::IcePup | Name::Totem | Name::PhoenixEgg
                ) && u.kind != Tag::Pet
                {
                    self.data.dragon_air_heat[idx] += weight * dt;
                }
            } else if !matches!(
                u.name_id,
                Name::WallBreaker
                    | Name::SuperWallBreaker
                    | Name::Totem
                    | Name::Skeleton
                    | Name::SpellSkeleton
                    | Name::Snake
                    | Name::Yetimite
                    | Name::Firemite
                    | Name::Frostmite
                    | Name::Electromite
                    | Name::Booger
                    | Name::PhoenixEgg
            ) && u.kind != Tag::Pet
            {
                self.data.ground_core_heat[idx] += weight * dt;
            }

            if in_tome_expiry
                && !matches!(u.name_id, Name::Healer | Name::Totem | Name::PhoenixEgg)
                && u.kind != Tag::Pet
            {
                self.data.tome_expiry_heat[idx] += weight * dt;
            }
        }
        self.data.peak_rage_housing = self.data.peak_rage_housing.max(rage_housing);
        if rage_housing > crate::heroes::WARDEN_GEM_HOUSING_CAP {
            self.data.rage_over_cap_seconds += dt;
        }
    }

    pub fn finish(mut self, battle: &Battle) -> BattleTelemetry {
        if self.tome_end_t.is_some() && !self.core_dps_recorded {
            self.data.remaining_core_dps_after_tome = surviving_core_dps(battle);
            self.core_dps_recorded = true;
        }
        let m = self.margin;
        for b in &battle.buildings {
            let tx = (b.x - m - (b.size as f64) * 0.5).round() as i32;
            let ty = (b.y - m - (b.size as f64) * 0.5).round() as i32;
            self.data
                .building_survival_counts
                .push(((tx, ty), u32::from(b.alive), 1));
        }
        self.data.building_damage_dealt.sort_by_key(|(idx, _)| *idx);
        self.data
    }
}

/// Helper to check whether a defending attacker unit belongs to the Clan Castle
/// (direct CC troop or a summon spawned by a CC troop such as Furnace Firemites or Lava Pups).
#[inline]
pub(crate) fn is_defending_cc_source(battle: &Battle, unit: UnitRef) -> bool {
    if unit.team != Team::Def {
        return false;
    }
    let u = battle.unit(unit);
    u.kind == Tag::Cc
        || u.owner
            .is_some_and(|owner| owner.team == Team::Def && battle.unit(owner).kind == Tag::Cc)
}

/// Run a battle directly from a precompiled `CompiledLayout` while collecting `BattleTelemetry`.
pub fn run_compiled_with_telemetry(
    compiled: &CompiledLayout,
    plan: &Json,
    options: &Json,
) -> Result<(BattleResult, BattleTelemetry), ContentError> {
    let mut battle = setup::build_compiled(compiled, plan, options)?;
    Ok(battle.run_with_telemetry())
}

/// Build and run a battle from layout/plan JSON while collecting `BattleTelemetry`.
pub fn run_battle_with_telemetry(
    layout: &Json,
    plan: &Json,
    options: &Json,
    catalog: Arc<Catalog>,
) -> Result<(BattleResult, BattleTelemetry), ContentError> {
    let mut battle = setup::build(layout, plan, options, catalog)?;
    Ok(battle.run_with_telemetry())
}
