//! Ports entities.py:19-292, defense.py:17-57,1099-1111,
//! battle.py:148-210 and plans.py:128-137. Vec order is Python list/dict order.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use crate::catalog::{Catalog, UnitSpec};
use crate::fast_hash::FastMap as HashMap;
use crate::geom::{edge_distance, py_hypot};
use crate::grid::Grid;
use crate::labels::{Name, Special, Tag};
use crate::pyrandom::PyRandom;
use crate::shared::SharedVec;
use crate::source::Source;
use crate::stats::Level;
use crate::trace::LogValue;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BuildingId(pub usize);
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WallId(pub usize);
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct UnitId(pub usize);
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TrapId(pub usize);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Team {
    Atk,
    Def,
}

impl Team {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Atk => "atk",
            Self::Def => "def",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct UnitRef {
    pub id: UnitId,
    pub team: Team,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum EntityRef {
    Building(BuildingId),
    Wall(WallId),
    Unit(UnitRef),
    Trap(TrapId),
}

// Generic JSON fallback, extended with resolved references. Ordered maps retain
// every unknown extra key for later stages; no exported state is discarded.
#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
    Ref(EntityRef),
}

pub type ExtraMap = Vec<(String, Value)>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StatusSource {
    Name(String),
    Static(&'static str),
    Unit(UnitId),
    Field(i64),
    Actor(String, UnitId),
}

// defense.py:547-554: the Town Hall's delayed death-poison configuration.
#[derive(Clone, Debug)]
pub struct PoisonConfig {
    pub dps: f64,
    pub time: Option<f64>,
    pub slow: Option<f64>,
    pub radius: Option<f64>,
    pub atk: Option<f64>,
    pub ramp: bool,
    pub hero_mult: f64,
    pub unknown: ExtraMap,
}

#[derive(Clone, Debug)]
pub enum WeaponTrigger {
    Radius(f64),
    // defense.py:1201-1207: current candidate order, with each unit's start time.
    Units(SharedVec<(UnitRef, f64)>),
}

#[derive(Clone, Debug)]
pub struct SpinPosition {
    pub first: BuildingId,
    pub second: BuildingId,
    pub position: (f64, f64),
}

// entities.py:66-72; battle.py:267,543; units.py:215-220: Python extra keys and their
// absent-key defaults.
#[derive(Clone, Debug)]
pub struct BuildingExtra {
    pub unavailable: bool,
    pub yellow_until: f64,
    pub rubble_taken: bool,
    pub rubble_claim: Option<UnitId>,
    pub slows: Vec<(StatusSource, (f64, f64, f64))>,
    pub frost_effects: Vec<(f64, f64)>,
    pub unknown: ExtraMap,
}

impl Default for BuildingExtra {
    fn default() -> Self {
        Self {
            unavailable: false,
            yellow_until: 0.0,
            rubble_taken: false,
            rubble_claim: None,
            slows: Vec::new(),
            frost_effects: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

// defense.py:192-462,493-497,524-1409: Python extra keys and their absent-key defaults.
#[derive(Clone, Debug)]
pub struct WeaponExtra {
    pub splash: f64,
    pub flight: f64,
    pub death: f64,
    pub death_radius: f64,
    pub death_delay: f64,
    pub bounce: f64,
    pub bounce_range: f64,
    pub gap: f64,
    pub shock: f64,
    pub shock_radius: f64,
    pub splash_max: f64,
    pub splash_min: f64,
    // defense.py:633: Scattershot's acquisition delay overlaps its cooldown.
    pub new_target_delay: f64,
    pub pct: f64,
    pub push: f64,
    pub repair: f64,
    pub repair_range: f64,
    pub arc: f64,
    pub secondary: f64,
    pub chain_range: f64,
    pub bomb: f64,
    pub bomb_radius: f64,
    pub bomb_delay: f64,
    pub melt1: f64,
    pub melt2: f64,
    pub poison_time: f64,
    pub dps: f64,
    pub range: f64,
    pub slow: f64,
    pub poison_dps: f64,
    pub interval: f64,
    pub damage: f64,
    pub pool_dps: f64,
    pub pool_time: f64,
    pub pool_radius: f64,
    pub pool_gap: f64,
    pub stun: f64,
    pub targets: usize,
    pub activation: usize,
    pub shells: usize,
    pub shots: usize,
    pub pierce: usize,
    pub chain: usize,
    pub poison_level: usize,
    pub pool_hits: usize,
    pub same_type: bool,
    pub spare_target: Option<UnitRef>,
    pub inner_min: Option<f64>,
    pub wake_at: Option<f64>,
    // defense.py:416-425: single Inferno stages carry per-hit damage, not DPS.
    pub ramp: SharedVec<(f64, f64)>,
    pub trigger: Option<WeaponTrigger>,
    pub hit_triggers: SharedVec<(UnitRef, f64)>,
    pub unknown: SharedVec<(String, Value)>,
}

impl Default for WeaponExtra {
    fn default() -> Self {
        Self {
            splash: 0.0,
            flight: 0.0,
            death: 0.0,
            death_radius: 0.0,
            death_delay: 0.0,
            bounce: 0.0,
            bounce_range: 0.0,
            gap: 0.0,
            shock: 0.0,
            shock_radius: 0.0,
            splash_max: 0.0,
            splash_min: 0.0,
            new_target_delay: 0.0,
            pct: 0.0,
            push: 0.0,
            repair: 0.0,
            repair_range: 0.0,
            arc: 0.0,
            secondary: 0.0,
            chain_range: 0.0,
            bomb: 0.0,
            bomb_radius: 0.0,
            bomb_delay: 0.0,
            melt1: 0.0,
            melt2: 0.0,
            poison_time: 0.0,
            dps: 0.0,
            range: 0.0,
            slow: 0.0,
            poison_dps: 0.0,
            interval: 0.0,
            damage: 0.0,
            pool_dps: 0.0,
            pool_time: 0.0,
            pool_radius: 0.0,
            pool_gap: 0.0,
            stun: 0.0,
            targets: 0,
            activation: 0,
            shells: 0,
            shots: 0,
            pierce: 0,
            chain: 0,
            poison_level: 0,
            pool_hits: 0,
            same_type: false,
            spare_target: None,
            inner_min: None,
            wake_at: None,
            ramp: SharedVec::default(),
            trigger: None,
            hit_triggers: SharedVec::default(),
            unknown: SharedVec::default(),
        }
    }
}

// entities.py:182-237; battle.py:445-1737; units.py:1200-1253,2003-2037; effects.py:31-74:
// Python extra keys and their absent-key defaults.
// heroes.py:1274-1305: presence matters when pausing exported extra timers.
#[derive(Clone, Debug, Default)]
pub struct PausedTimers {
    pub gauntlet_until: bool,
    pub attack_lock_until: bool,
    pub horse_until: bool,
    pub vial_until: bool,
    pub tome_until: bool,
    pub torch_until: bool,
    pub haste_attack_until: bool,
    pub angry_until: bool,
    pub brainwash_until: bool,
    pub equipment_invisible_until: bool,
    pub phoenix_until: bool,
}

#[derive(Clone, Debug)]
pub struct UnitExtra {
    pub paused_timers: PausedTimers,
    pub yellow_until: f64,
    pub brainwash_until: f64,
    pub armor_hp: f64,
    pub aura_hp: f64,
    pub meteor_aura_transfer: bool,
    pub troop_hit_at: f64,
    pub next_engage: f64,
    pub next_retarget: f64,
    pub tornado_wall_until: f64,
    pub angry_until: f64,
    pub jump_until: f64,
    pub horse_until: f64,
    pub horse_speed: f64,
    pub horse_interval: f64,
    pub horse_attack: f64,
    pub haste_attack_until: f64,
    pub haste_attack: f64,
    pub vial_until: f64,
    pub vial_bonus: f64,
    pub gauntlet_until: f64,
    pub gauntlet_radius: f64,
    pub bell_health: f64,
    pub bell_damage: f64,
    pub bell_damage_until: f64,
    pub expire_at: f64,
    pub expires_at: f64,
    pub attack_ready_at: f64,
    // units.py:1579-1583,1657-1690: pending delays are consumed at the attack gate.
    pub arrival_windup: f64,
    pub pushback_windup: f64,
    pub attack_lock_until: f64,
    pub next_blocker_check: f64,
    pub suspended: bool,
    pub leaping: bool,
    pub sprung: bool,
    pub preferred_remaining: bool,
    pub finish_preferred: Option<BuildingId>,
    pub warden_group: bool,
    pub clone: bool,
    pub mirror_clone: bool,
    pub suicided: bool,
    pub facing: (f64, f64),
    pub summon_position: Option<(f64, f64)>,
    pub summon_facing: Option<(f64, f64)>,
    pub heading: Option<(f64, f64)>,
    pub deployment_source: Option<String>,
    pub spawn_sequence: Option<usize>,
    pub recalled: Option<f64>,
    pub portal: Option<(f64, f64, f64)>,
    pub last_damage_source: Option<EntityRef>,
    pub pushed_at: Option<f64>,
    pub pushed_until: f64,
    pub push_vel: (f64, f64),
    pub target_killed_cooldown: f64,
    pub patrol_state: Option<String>,
    pub spin_position: Option<SpinPosition>,
    pub attack_target: Option<EntityRef>,
    pub burst_target: Option<EntityRef>,
    pub beam_target: Option<EntityRef>,
    pub beam_time: Option<f64>,
    pub beam_tick: Option<f64>,
    pub long_shots: i64,
    pub burst_left: i64,
    pub eq_n: usize,
    pub burn_tick: Option<f64>,
    pub rage_effects: Vec<(StatusSource, (f64, f64, f64))>,
    pub rage_auras: Vec<(StatusSource, (f64, f64))>,
    pub haste_effects: Vec<(StatusSource, (f64, f64))>,
    pub slows: Vec<(StatusSource, (f64, f64, f64))>,
    pub frost_effects: Vec<(f64, f64)>,
    pub torches: Vec<(StatusSource, (f64, f64, f64))>,
    pub iceblocks: Vec<(StatusSource, (f64, f64))>,
    pub tomes: Vec<(StatusSource, f64)>,
    // units.py:249-568,626-847: runtime state, including later-stage branches.
    pub barrels: i64,
    pub bear_at: f64,
    pub knights: i64,
    pub mite_dmg: f64,
    pub mites: i64,
    pub next: f64,
    pub next_log: f64,
    pub next_mite: f64,
    pub next_summon: f64,
    pub queue: Vec<String>,
    pub skeletons: Vec<UnitRef>,
    pub aura_next: Option<f64>,
    pub bb: Option<UnitRef>,
    pub delivery_committed: bool,
    pub enraged: bool,
    pub rage_damage_taken: f64,
    pub next_bomb: f64,
    pub hp_loss_at: Option<f64>,
    pub vacuum: Option<(BuildingId, f64)>,
    pub wall_pulses: Vec<(WallId, f64)>,
    pub from_druid: bool,
    pub strength: f64,
    pub heal_next: Option<f64>,
    pub healing_targets: Vec<UnitRef>,
    pub healing_sources: Vec<(UnitRef, f64)>,
    pub hide_at: Option<f64>,
    pub next_mite_damage: f64,
    pub meteor_components: Option<Vec<(String, Level)>>,
    pub bouncing_frostmite: bool,
    // heroes.py:1814: absent for ordinary units; required while a Guardian waits.
    pub guardian_trigger: Option<f64>,
    pub waiting: bool,
    pub clone_casts: Vec<(String, i64)>,
    pub poison_exit: Option<(u64, Vec<u64>, (f64, f64))>,
    // heroes.py:103-1078; pets.py:147-412: absent-key defaults.
    pub boots_next: Option<f64>,
    pub spear_base_range: Option<f64>,
    pub line_ability_since: Option<f64>,
    pub line_quake_until: Option<f64>,
    pub cluster_ability_since: Option<f64>,
    pub cluster_ability_check_at: f64,
    pub shield_destination: Option<(f64, f64)>,
    pub equipment_invisible_until: f64,
    pub tome_until: f64,
    pub torch_until: f64,
    pub torch_speed: f64,
    pub torch_reduction: f64,
    pub revenge_cd: Vec<(EntityRef, f64)>,
    // heroes.py:398-408,879; effects.py:101; pets.py:119-121,167-214,331-348.
    pub snake_dmg: f64,
    pub snakes: i64,
    pub crown_housing: i64,
    pub flame_direction: Option<(f64, f64)>,
    pub hero_target: Option<EntityRef>,
    pub yak_first: bool,
    pub yak_second: bool,
    pub summon_at: Option<f64>,
    pub summon_until: f64,
    pub fire_heart_done: bool,
    pub egg: bool,
    pub phoenix_until: f64,
    pub fox_next: f64,
    pub hero_present: bool,
    pub diggy_hero: Option<UnitRef>,
    pub owner_defeated: bool,
    pub rampage_detached: bool,
    pub children: Vec<UnitRef>,
    pub bomb_next: Option<f64>,
    pub revivable: bool,
    pub ko_at: Option<f64>,
    pub patrol_radius: f64,
    pub patrol_angle: f64,
    pub unknown: ExtraMap,
}

impl Default for UnitExtra {
    fn default() -> Self {
        Self {
            paused_timers: PausedTimers::default(),
            yellow_until: 0.0,
            brainwash_until: 0.0,
            armor_hp: 0.0,
            aura_hp: 0.0,
            meteor_aura_transfer: false,
            troop_hit_at: f64::NEG_INFINITY,
            next_engage: 0.0,
            next_retarget: 0.0,
            tornado_wall_until: 0.0,
            angry_until: 0.0,
            jump_until: 0.0,
            horse_until: 0.0,
            horse_speed: 0.0,
            horse_interval: 0.0,
            horse_attack: 0.0,
            haste_attack_until: 0.0,
            haste_attack: 0.0,
            vial_until: 0.0,
            vial_bonus: 0.0,
            gauntlet_until: 0.0,
            gauntlet_radius: 0.0,
            bell_health: 1.0,
            bell_damage: 1.0,
            bell_damage_until: 0.0,
            expire_at: f64::INFINITY,
            expires_at: f64::INFINITY,
            attack_ready_at: 0.0,
            arrival_windup: 0.0,
            pushback_windup: 0.0,
            attack_lock_until: 0.0,
            next_blocker_check: 0.0,
            suspended: false,
            leaping: false,
            sprung: false,
            preferred_remaining: false,
            finish_preferred: None,
            warden_group: false,
            clone: false,
            mirror_clone: false,
            suicided: false,
            facing: (0.0, 0.0),
            summon_position: None,
            summon_facing: None,
            heading: None,
            deployment_source: None,
            spawn_sequence: None,
            recalled: None,
            portal: None,
            last_damage_source: None,
            pushed_at: None,
            pushed_until: 0.0,
            push_vel: (0.0, 0.0),
            target_killed_cooldown: 0.0,
            patrol_state: None,
            spin_position: None,
            attack_target: None,
            burst_target: None,
            beam_target: None,
            beam_time: None,
            beam_tick: None,
            long_shots: 0,
            burst_left: 0,
            eq_n: 0,
            burn_tick: None,
            rage_effects: Vec::new(),
            rage_auras: Vec::new(),
            haste_effects: Vec::new(),
            slows: Vec::new(),
            frost_effects: Vec::new(),
            torches: Vec::new(),
            iceblocks: Vec::new(),
            tomes: Vec::new(),
            barrels: 0,
            bear_at: 1e9,
            knights: 0,
            mite_dmg: 0.0,
            mites: 0,
            next: 0.0,
            next_log: 0.0,
            next_mite: 0.0,
            next_summon: 0.0,
            queue: Vec::new(),
            skeletons: Vec::new(),
            aura_next: None,
            bb: None,
            delivery_committed: false,
            enraged: false,
            rage_damage_taken: 0.0,
            next_bomb: 0.0,
            hp_loss_at: None,
            vacuum: None,
            wall_pulses: Vec::new(),
            from_druid: false,
            strength: 1.0,
            heal_next: None,
            healing_targets: Vec::new(),
            healing_sources: Vec::new(),
            hide_at: None,
            next_mite_damage: 800.0,
            meteor_components: None,
            bouncing_frostmite: false,
            guardian_trigger: None,
            waiting: false,
            clone_casts: Vec::new(),
            poison_exit: None,
            boots_next: None,
            spear_base_range: None,
            line_ability_since: None,
            line_quake_until: None,
            cluster_ability_since: None,
            cluster_ability_check_at: -1.0,
            shield_destination: None,
            equipment_invisible_until: 0.0,
            tome_until: 0.0,
            torch_until: 0.0,
            torch_speed: 0.0,
            torch_reduction: 0.0,
            revenge_cd: Vec::new(),
            snake_dmg: 0.0,
            snakes: 0,
            crown_housing: 0,
            flame_direction: None,
            hero_target: None,
            yak_first: true,
            yak_second: false,
            summon_at: None,
            summon_until: 0.0,
            fire_heart_done: false,
            egg: false,
            phoenix_until: 0.0,
            fox_next: 0.0,
            hero_present: true,
            diggy_hero: None,
            owner_defeated: false,
            rampage_detached: false,
            children: Vec::new(),
            bomb_next: None,
            revivable: false,
            ko_at: None,
            patrol_radius: 0.0,
            patrol_angle: 0.0,
            unknown: Vec::new(),
        }
    }
}

// traps.py:84-110,149-342: Python extra keys and their absent-key defaults.
#[derive(Clone, Debug)]
pub struct TrapExtra {
    pub count: usize,
    pub skel_level: i64,
    pub capacity: f64,
    pub time: f64,
    pub pulses: usize,
    pub housing: f64,
    pub trigger_unit: Option<UnitRef>,
    pub state: Option<String>,
    pub projectile: Option<(f64, f64)>,
    pub unknown: ExtraMap,
}

impl Default for TrapExtra {
    fn default() -> Self {
        Self {
            count: 0,
            skel_level: 0,
            capacity: 0.0,
            time: 0.0,
            pulses: 0,
            housing: 0.0,
            trigger_unit: None,
            state: None,
            projectile: None,
            unknown: Vec::new(),
        }
    }
}

// units.py:606-650: persistent state for a travelling Log Launcher log.
#[derive(Clone, Debug)]
pub struct RollingLog {
    pub launcher: UnitRef,
    pub dx: f64,
    pub dy: f64,
    pub damage: f64,
    pub wall_damage: f64,
    pub launched: f64,
    pub next: usize,
    pub hit_buildings: HashSet<BuildingId>,
    pub hit_walls: HashSet<(i32, i32)>,
    pub hit_units: HashSet<UnitRef>,
}

// traps.py:313-369; defense.py:1126-1140,1229: Python extra keys and their absent-key defaults.
#[derive(Clone, Debug)]
pub struct FieldExtra {
    pub pulses: usize,
    pub delivered: usize,
    pub gap: Option<f64>,
    pub atk: f64,
    pub speed: Option<f64>,
    pub slow: f64,
    pub ramp: bool,
    pub burn_tick: Option<f64>,
    pub hits_air: bool,
    pub hits_ground: bool,
    pub buildings: bool,
    pub walls: bool,
    pub wall_mult: f64,
    pub actor: Option<UnitRef>,
    pub src: Option<Source>,
    pub origin: Option<String>,
    pub hero_mult: f64,
    pub next_apply: Option<f64>,
    pub source: Option<(String, i64)>,
    pub victims: HashSet<UnitId>,
    pub boost_time: f64,
    pub defense_damage: Option<f64>,
    pub has_pulses: bool,
    pub name: Option<String>,
    pub troop: f64,
    pub time: f64,
    pub freeze: Option<f64>,
    pub town_hall: f64,
    pub unit: Option<String>,
    pub first: Option<usize>,
    pub spots: Option<Vec<(f64, f64)>>,
    pub hero: Option<UnitRef>,
    pub rolling_log: Option<RollingLog>,
    // spells.py:709-717,765-783: pending summons inherit casts in insertion order.
    pub iceblocks: Vec<(StatusSource, (f64, f64, f64, f64, f64))>,
    // spells.py:823-863: each cast remembers its own diminishing-damage count.
    pub quake_hits: Vec<(EntityRef, usize)>,
    pub unknown: ExtraMap,
}

impl Default for FieldExtra {
    fn default() -> Self {
        Self {
            pulses: 0,
            delivered: 0,
            gap: None,
            atk: 0.0,
            speed: None,
            slow: 0.0,
            ramp: false,
            burn_tick: None,
            hits_air: false,
            hits_ground: false,
            buildings: false,
            walls: false,
            wall_mult: 1.0,
            actor: None,
            src: None,
            origin: None,
            hero_mult: 1.0,
            next_apply: None,
            source: None,
            victims: HashSet::new(),
            boost_time: 1.0,
            defense_damage: None,
            has_pulses: false,
            name: None,
            troop: 0.0,
            time: 0.0,
            freeze: None,
            town_hall: 0.0,
            unit: None,
            first: None,
            spots: None,
            hero: None,
            rolling_log: None,
            iceblocks: Vec::new(),
            quake_hits: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

// battle.py:778-785,960-1075; units.py:1762-1790: Python extra keys and their absent-key defaults.
#[derive(Clone, Debug)]
pub struct PendingExtra {
    pub direct: bool,
    // battle.py:1212-1220,1251-1266: live Scattershot weapon and optional post-flight delay.
    pub scatter: Option<BuildingId>,
    pub rage: f64,
    pub damage_delay: f64,
    pub origin: Option<(f64, f64)>,
    pub min_range: f64,
    pub max_range: f64,
    pub push: f64,
    pub push_housing: f64,
    pub buildings: f64,
    pub track: Option<EntityRef>,
    pub healing: Option<f64>,
    pub poison: Option<PoisonConfig>,
    pub troop_impact: Option<String>,
    pub direction: Option<(f64, f64)>,
    pub travel: f64,
    pub speed: f64,
    pub hit: Vec<EntityRef>,
    pub summon: Option<(String, Level, String, Option<UnitRef>)>,
    pub trap_skeleton: Option<TrapId>,
    pub launcher_barrel: Option<Option<CargoEntry>>,
    pub sweeper_aim: Option<f64>,
    pub hero_impact: Option<String>,
    pub remaining: usize,
    pub until: f64,
    pub last_at: f64,
    pub visited: Vec<EntityRef>,
    pub slow: f64,
    pub duration: f64,
    pub quake: Option<Rc<RefCell<Field>>>,
    pub field: Option<Rc<RefCell<Field>>>,
    pub primary: Option<EntityRef>,
    pub base_damage: f64,
    pub monolith_bonus: f64,
    pub meteor_health: f64,
    pub meteor_small: bool,
    pub meteor_aura_bonus: f64,
    pub meteor_aura_hp: f64,
    pub length: f64,
    pub equipment: Option<String>,
    pub level: Option<Level>,
    pub first: i64,
    pub pending_seq: u64,
    /// Inferno Artillery homing shell: (owner, pool_radius, pool_time, pool_dps, pool_hits, pool_gap)
    pub inferno_artillery: Option<(BuildingId, f64, f64, f64, usize, f64)>,
    /// Ricochet Cannon primary shell: (owner, bounce_damage, bounce_range)
    pub ricochet: Option<(BuildingId, f64, f64)>,
    /// Super Wizard Tower primary bolt: (owner, chain_count, chain_range, secondary_damage)
    pub super_wizard: Option<(BuildingId, usize, f64, f64)>,
    /// Firespitter non-tracking piercing ray: (origin_x, origin_y, ux, uy, max_along)
    pub firespitter_ray: Option<(f64, f64, f64, f64, f64)>,
    /// Hook Tower anchor pull: (owner, stun_seconds, blind_spot_radius)
    pub hook_pull: Option<(BuildingId, f64, f64)>,
    /// Homing Air Bomb state: (speed, max_until)
    pub airbomb_homing: Option<(f64, f64)>,
    /// Delayed Battle Blimp CC cargo release group
    pub blimp_cc: Option<String>,
    /// Optional visual classification for ReplayTrace rendering
    pub visual_kind: Option<&'static str>,
    pub unknown: ExtraMap,
}

impl Default for PendingExtra {
    fn default() -> Self {
        Self {
            direct: false,
            scatter: None,
            rage: 0.0,
            damage_delay: 0.0,
            origin: None,
            min_range: 0.0,
            max_range: 0.0,
            push: 0.0,
            push_housing: 0.0,
            buildings: 0.0,
            track: None,
            healing: None,
            poison: None,
            troop_impact: None,
            direction: None,
            travel: 0.0,
            speed: 0.0,
            hit: Vec::new(),
            summon: None,
            trap_skeleton: None,
            launcher_barrel: None,
            sweeper_aim: None,
            hero_impact: None,
            remaining: 0,
            until: 0.0,
            last_at: 0.0,
            visited: Vec::new(),
            slow: 0.0,
            duration: 0.0,
            quake: None,
            field: None,
            primary: None,
            base_damage: 0.0,
            monolith_bonus: 0.0,
            meteor_health: 0.0,
            meteor_small: false,
            meteor_aura_bonus: 0.0,
            meteor_aura_hp: 0.0,
            length: 0.0,
            equipment: None,
            level: None,
            first: 0,
            pending_seq: 0,
            inferno_artillery: None,
            ricochet: None,
            super_wizard: None,
            firespitter_ray: None,
            hook_pull: None,
            airbomb_homing: None,
            blimp_cc: None,
            visual_kind: None,
            unknown: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Building {
    pub town_hall_target: bool,
    pub hidden_tesla: bool,
    pub resource_target: bool,
    pub source: Source,
    pub name_id: Name,
    pub id: BuildingId,
    pub key: String,
    pub name: String,
    pub kind: Tag,
    pub x: f64,
    pub y: f64,
    pub size: usize,
    pub half_hit: f64,
    pub hp: f64,
    pub max_hp: f64,
    pub alive: bool,
    pub counted: bool,
    pub is_defense: bool,
    pub weapon: Option<Weapon>,
    pub mode: Option<String>,
    pub level: Option<Level>,
    pub frozen_until: f64,
    pub stun_until: f64,
    pub overgrown_until: f64,
    pub invisible_until: f64,
    pub atk_slow_until: f64,
    pub atk_slow: f64,
    pub rage_until: f64,
    pub rage_mult: f64,
    pub eq_hits: usize,
    pub revealed: bool,
    pub active: bool,
    pub last_hit: f64,
    pub extra: BuildingExtra,
}

#[derive(Clone, Debug)]
pub struct Wall {
    pub id: WallId,
    pub tx: i32,
    pub ty: i32,
    pub x: f64,
    pub y: f64,
    pub hp: f64,
    pub max_hp: f64,
    pub alive: bool,
    pub half_hit: f64,
    pub eq_hits: usize,
    pub key: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WeaponCache {
    pub proj_speed: f64,
    pub proj_offset: f64,
    pub proj_fixed_travel: f64,
    pub hunter_move_slow: f64,
    pub hunter_atk_slow: f64,
    pub revenge_primary: f64,
    pub revenge_secondary: f64,
    pub revenge_tertiary: f64,
}

#[derive(Clone, Debug)]
pub struct Weapon {
    pub owner: BuildingId,
    pub kind: Tag,
    pub targets: Tag,
    pub range: f64,
    pub min_range: f64,
    pub interval: f64,
    pub damage: f64,
    pub cooldown: f64,
    pub target: Option<UnitRef>,
    pub multi: SharedVec<UnitRef>,
    pub lock_time: f64,
    pub idle_until: f64,
    pub facing: f64,
    pub mode: Option<Tag>,
    pub extra: WeaponExtra,
    pub burst_left: i64,
    pub ammunition: Option<i64>,
    pub ammo_time: f64,
    pub cache: WeaponCache,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnitCache {
    pub apprentice_aura_pct: f64,
    pub defending_warden_aura_pct: f64,
    pub defending_warden_aura_cap: f64,
    pub heal_rate: f64,
    pub hero_heal_rate: f64,
    pub beam_dps: [Option<f64>; 3],
    pub hp_loss_per_tick: f64,
    pub hp_loss_interval: f64,
    pub self_aoe_center: bool,
    pub proj_speed: f64,
    pub proj_start_offset: f64,
    pub target_killed_cooldown: f64,
    pub burst_shots: i64,
    pub burst_shot_gap: f64,
    pub burst_interval: f64,
    pub populated: bool,
}

#[derive(Clone, Debug)]
pub struct Unit {
    pub source: Source,
    pub name_id: Name,
    pub id: UnitId,
    pub name: String,
    pub kind: Tag,
    pub team: Team,
    pub level: Option<Level>,
    pub x: f64,
    pub y: f64,
    pub hp: f64,
    pub max_hp: f64,
    pub base_max_hp: f64,
    pub dmg: f64,
    pub interval: f64,
    pub range: f64,
    pub speed: f64,
    pub housing: i64,
    pub flying: bool,
    pub hits_air: bool,
    pub hits_ground: bool,
    // Cheap immutable snapshots survive callbacks; the one per-unit spec edit
    // uses Arc::make_mut so it cannot affect the catalog or another unit.
    pub spec: Arc<UnitSpec>,
    pub alive: bool,
    pub cooldown: f64,
    pub target: Option<EntityRef>,
    pub target_kind: Option<Tag>,
    pub wall_target: Option<WallId>,
    pub group: String,
    pub spawned_at: f64,
    pub active_at: f64,
    pub stuck: f64,
    pub frozen_until: f64,
    pub stun_until: f64,
    pub held_until: f64,
    pub invisible_until: f64,
    pub invuln_until: f64,
    pub move_slow: f64,
    pub move_slow_until: f64,
    pub atk_slow: f64,
    pub atk_slow_until: f64,
    pub rage_dmg: f64,
    pub rage_spd: f64,
    pub rage_until: f64,
    pub haste_spd: f64,
    pub haste_until: f64,
    pub iceblock_red: f64,
    pub iceblock_until: f64,
    pub dmg_taken_mult: f64,
    pub dmg_taken_until: f64,
    pub aura_bonus: f64,
    pub aura_dmg: f64,
    pub underground: bool,
    pub aware_until: f64,
    pub last_hit: f64,
    pub poison_stack: usize,
    pub is_hero: bool,
    pub kit: Option<crate::heroes::Kit>,
    pub pet: Option<UnitRef>,
    pub owner: Option<UnitRef>,
    pub follow: Option<UnitRef>,
    pub home: Option<(f64, f64)>,
    pub leash: f64,
    pub ability_used: bool,
    pub decay: f64,
    pub dash: Option<crate::heroes::Dash>,
    pub extra: UnitExtra,
    pub damage_dealt: f64,
    // battle.py:940-947: tombstones preserve references after list pruning.
    pub in_pool: bool,
    pub cache: UnitCache,
}

#[derive(Clone, Debug)]
pub struct Trap {
    pub id: TrapId,
    pub key: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub level: Level,
    pub trigger: f64,
    pub radius: f64,
    pub damage: f64,
    pub air: bool,
    pub ground: bool,
    pub armed: bool,
    pub fuse_at: f64,
    pub mode: Option<String>,
    pub extra: TrapExtra,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub identity: usize,
    pub kind: Tag,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub until: f64,
    pub team: Team,
    pub value: f64,
    pub extra: FieldExtra,
    pub started: f64,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub at: f64,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub damage: f64,
    pub hits_air: bool,
    pub hits_ground: bool,
    pub src: Source,
    pub falloff: bool,
    pub team: Team,
    pub extra: PendingExtra,
    pub actor: Option<EntityRef>,
    pub effect: Option<Tag>,
    pub target: Option<EntityRef>,
    pub released_at: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Builder {
    pub owner: BuildingId,
    pub x: f64,
    pub y: f64,
    pub target: Option<BuildingId>,
    pub cooldown: f64,
    pub frozen_until: f64,
    pub stun_until: f64,
    pub repair_slow: f64,
    pub slow_until: f64,
    pub rage_until: f64,
    pub rage_speed: f64,
    pub repair_boost: f64,
    pub speed: f64,
    pub repair_per_hit: f64,
}

impl Pending {
    // entities.py:277-292: Python dataclass defaults; add_pending fills context.
    pub fn new(
        at: f64,
        x: f64,
        y: f64,
        radius: f64,
        damage: f64,
        hits_air: bool,
        hits_ground: bool,
        src: impl Into<Source>,
    ) -> Self {
        Self {
            at,
            x,
            y,
            radius,
            damage,
            hits_air,
            hits_ground,
            src: src.into(),
            falloff: false,
            team: Team::Atk,
            extra: PendingExtra::default(),
            actor: None,
            effect: None,
            target: None,
            released_at: None,
        }
    }
}

impl Field {
    // entities.py:262-274: the default field belongs to the attacker.
    pub fn new(kind: &str, x: f64, y: f64, radius: f64, until: f64) -> Self {
        Self {
            identity: 0,
            kind: Tag::from(kind),
            x,
            y,
            radius,
            until,
            team: Team::Atk,
            value: 0.0,
            extra: FieldExtra::default(),
            started: 0.0,
        }
    }

    pub fn placeholder() -> Self {
        Self {
            identity: 0,
            kind: Tag::None,
            x: 0.0,
            y: 0.0,
            radius: 0.0,
            until: 0.0,
            team: Team::Atk,
            value: 0.0,
            extra: FieldExtra::default(),
            started: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Deployment {
    pub time: f64,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub group: String,
    pub level: Option<Level>,
    pub town_hall: Option<i64>,
    pub source: String,
    pub mode: Option<String>,
}

impl Building {
    #[inline]
    pub fn targetable(&self, t: f64) -> bool {
        if !self.alive || !self.counted && !self.town_hall_target {
            return false;
        }
        if t < self.overgrown_until || t < self.invisible_until || t < self.extra.yellow_until {
            return false;
        }
        !self.hidden_tesla || self.revealed
    }

    #[inline]
    pub fn defense_target(&self, th_active: bool) -> bool {
        if self.town_hall_target {
            self.weapon.is_some() && th_active
        } else {
            self.is_defense
        }
    }

    // entities.py:15-16.
    pub fn dist(&self, x: f64, y: f64) -> f64 {
        py_hypot(self.x - x, self.y - y)
    }

    pub fn edge_distance(&self, x: f64, y: f64) -> f64 {
        edge_distance(x, y, self.x, self.y, self.half_hit)
    }

    pub fn disabled(&self, t: f64) -> bool {
        t < self.frozen_until
            || t < self.stun_until
            || t < self.overgrown_until
            || t < self.extra.yellow_until
    }
}

impl Wall {
    // entities.py:15-16.
    pub fn dist(&self, x: f64, y: f64) -> f64 {
        py_hypot(self.x - x, self.y - y)
    }

    pub fn edge_distance(&self, x: f64, y: f64) -> f64 {
        edge_distance(x, y, self.x, self.y, 0.5)
    }
}

impl Unit {
    pub fn populate_cache(&mut self, catalog: &Catalog) {
        self.cache.populated = true;
        // Precompute hot per-tick & per-attack CSV fields once at spawn.
        let row = catalog.game_unit_data(&self.name, self.level.as_ref());
        self.cache.self_aoe_center = row
            .get("SelfAsAoeCenter")
            .is_some_and(|value| value.str() == "TRUE");
        let loss_hp = crate::catalog::game_int(row, "LoseHpPerTick", 0) as f64;
        let loss_int = crate::catalog::game_int(row, "LoseHpInterval", 0) as f64 / 1000.0;
        if loss_hp > 0.0 && loss_int > 0.0 {
            self.cache.hp_loss_per_tick = loss_hp;
            self.cache.hp_loss_interval = loss_int;
        }
        self.cache.target_killed_cooldown =
            crate::catalog::game_int(row, "TargetKilledCooldownTimer", 0) as f64 / 1000.0;
        if let Some(proj_name) = row.get("Projectile").map(crate::json::Json::str) {
            if !proj_name.is_empty() {
                let pdata = catalog.game_data("projectiles", proj_name, None);
                let spd = crate::catalog::game_int(pdata, "Speed", 0);
                if spd > 0 {
                    self.cache.proj_speed = spd as f64 / 100.0;
                    self.cache.proj_start_offset =
                        crate::catalog::game_int(pdata, "StartOffset", 0) as f64 / 100.0;
                }
            }
        }
        if self.spec.has_special(Special::Burst) {
            let raw = catalog.stats.attrs(&self.name).at("raw");
            self.cache.burst_shots =
                crate::stats::num(raw.at("Shots per Burst"), None).unwrap_or(1.0) as i64;
            self.cache.burst_shot_gap =
                crate::stats::num(raw.at("Time Between Shots"), None).unwrap_or(self.interval);
            self.cache.burst_interval =
                crate::stats::num(raw.at("Time Between Bursts"), None).unwrap_or(self.interval);
        }
        let Some(level) = self.level.as_ref() else {
            return;
        };
        if self.name_id == Name::ApprenticeWarden {
            if let Some(val) =
                catalog
                    .stats
                    .get("Apprentice Warden", level, &["Aura HP Increase"], None)
            {
                self.cache.apprentice_aura_pct = val / 100.0;
            }
        }
        // Post-TH16 Hero Equipment update: defending heroes have no equipment passives or auras
        // (Life Gem is offensive-only), so defending Grand Warden statue grants 0% Life Aura.
        if matches!(self.name_id, Name::Healer | Name::Druid) {
            let (rate_key, hero_key) = if self.name_id == Name::Healer {
                ("Healing per Pulse", "HPP on Heroes")
            } else {
                ("Healing per Hit", "Hero Healing")
            };
            if let Some(rate) = catalog.stats.get(&self.name, level, &[rate_key], None) {
                self.cache.heal_rate = rate;
            }
            if let Some(hero_rate) = catalog.stats.get(&self.name, level, &[hero_key], None) {
                self.cache.hero_heal_rate = hero_rate;
            }
        }
        if self.spec.attack == Tag::Beam {
            let cols = if self.name_id == Name::SuperMiner {
                [
                    "Damage per Second / Initial",
                    "Damage per Second / After 1.5s",
                    "Damage per Second / After 3s",
                ]
            } else {
                [
                    "Damage per Second / Initial",
                    "Damage per Second / After 1.7s",
                    "Damage per Second / After 3.2s",
                ]
            };
            self.cache.beam_dps = [
                catalog.stats.get(&self.name, level, &[cols[0]], None),
                catalog.stats.get(&self.name, level, &[cols[1]], None),
                catalog.stats.get(&self.name, level, &[cols[2]], None),
            ];
        }
    }

    // entities.py:15-16: subtract in the same direction as Python dist().
    pub fn dist(&self, x: f64, y: f64) -> f64 {
        py_hypot(self.x - x, self.y - y)
    }

    // entities.py:182-197: needed by delayed healing impacts.
    pub fn heal(&mut self, amount: f64) -> f64 {
        if !self.alive || self.extra.recalled.is_some() {
            return 0.0;
        }
        if self.kit.as_ref().is_some_and(|kit| kit.doomed_at.is_some()) {
            return 0.0;
        }
        let gained = 0.0_f64.max(amount.min(self.max_hp - self.hp));
        self.hp += gained;
        if self.aura_bonus != 0.0 {
            self.extra.aura_hp = self.extra.aura_hp.max(self.hp - self.base_max_hp);
        }
        gained
    }

    #[inline]
    pub fn reference(&self) -> UnitRef {
        UnitRef {
            id: self.id,
            team: self.team,
        }
    }

    // entities.py:199-237: targetability is distinct from the ability to act.
    #[inline]
    pub fn attached(&self, battle: &Battle) -> bool {
        self.name_id == Name::AngryJelly
            && self.owner.is_some_and(|owner| battle.unit(owner).alive)
            && battle.t < self.extra.brainwash_until
    }

    #[inline]
    pub fn can_act(&self, t: f64) -> bool {
        !self.extra.suspended
            && t >= self.extra.yellow_until
            && t >= self.frozen_until
            && t >= self.stun_until
            && t >= self.active_at
    }

    #[inline]
    pub fn indirect_targetable(&self, battle: &Battle) -> bool {
        self.alive
            && !self.extra.suspended
            && !self.underground
            && !self.extra.leaping
            && !self.attached(battle)
            && battle.t >= self.active_at
    }

    #[inline]
    pub fn targetable(&self, battle: &Battle) -> bool {
        self.indirect_targetable(battle)
            && self.dash.is_none()
            && battle.t >= self.extra.yellow_until
            && battle.t >= self.invisible_until
    }
}

#[derive(Clone, Debug)]
pub struct CargoEntry {
    pub name: String,
    pub level: Level,
    pub source: String,
    pub unknown: ExtraMap,
}

#[derive(Clone, Debug)]
pub struct PlanConfig {
    pub town_hall: i64,
    pub strength: f64,
    pub ground: bool,
    pub warden_mode: Option<String>,
    pub siege_donated: bool,
    pub loadouts: Vec<(String, crate::heroes::HeroLoadout)>,
    pub troop_levels: Vec<(String, Option<Level>)>,
    pub equipment_levels: Vec<(String, Option<Level>)>,
    pub account_equipment: bool,
    pub pet_levels: Vec<(String, Option<Level>)>,
    pub spell_levels: Vec<(String, Option<Level>)>,
    pub auto_ability_on_ko: bool,
    pub observed: bool,
}

#[derive(Clone, Debug)]
pub struct RunningPlan {
    pub config: Arc<PlanConfig>,
    pub snipe_claimed: SharedVec<BuildingId>,
    pub cc_released: bool,
}

#[derive(Clone, Debug)]
pub enum Plan {
    Attack(Box<crate::plans::AttackPlan>),
    Playbook(Box<crate::playbook::PlaybookPlan>),
    Running(RunningPlan),
    Stage {
        constructed: crate::json::Json,
        deployments: Vec<Deployment>,
        town_hall: i64,
        strength: f64,
        troop_levels: Vec<(String, Option<Level>)>,
        cc_released: bool,
        loadouts: Vec<(String, crate::heroes::HeroLoadout)>,
        hero_levels: Vec<(String, Option<Level>)>,
        equipment_levels: Vec<(String, Option<Level>)>,
        account_equipment: bool,
        pet_levels: Vec<(String, Option<Level>)>,
        auto_ability_on_ko: bool,
        observed: bool,
    },
}

impl Plan {
    pub fn attack(&self) -> Option<&crate::plans::AttackPlan> {
        match self {
            Self::Attack(p) => Some(p),
            Self::Playbook(p) => Some(&p.attack),
            Self::Running(_) | Self::Stage { .. } => None,
        }
    }

    pub fn default_warden_mode(&self) -> &str {
        match self {
            Self::Attack(p) => {
                p.warden_mode
                    .as_deref()
                    .unwrap_or(if p.ground { "ground" } else { "air" })
            }
            Self::Playbook(p) => p
                .attack
                .warden_mode
                .as_deref()
                .unwrap_or(if p.attack.ground { "ground" } else { "air" }),
            Self::Running(r) => r
                .config
                .warden_mode
                .as_deref()
                .unwrap_or(if r.config.ground { "ground" } else { "air" }),
            Self::Stage { .. } => "ground",
        }
    }

    pub fn siege_donated(&self) -> bool {
        match self {
            Self::Attack(p) => p.siege_donated,
            Self::Playbook(p) => p.attack.siege_donated,
            Self::Running(r) => r.config.siege_donated,
            Self::Stage { .. } => false,
        }
    }

    pub fn spell_level(&self, name: &str) -> Option<&Level> {
        let levels: &[(String, Option<Level>)] = match self {
            Self::Attack(p) => &p.spell_levels,
            Self::Playbook(p) => &p.attack.spell_levels,
            Self::Running(r) => &r.config.spell_levels,
            Self::Stage { .. } => return None,
        };
        levels
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, lv)| lv.as_ref())
    }

    pub fn snipe_claimed_contains(&self, id: BuildingId) -> bool {
        match self {
            Self::Attack(p) => p.snipe_claimed.contains(&id),
            Self::Playbook(p) => p.attack.snipe_claimed.contains(&id),
            Self::Running(r) => r.snipe_claimed.contains(&id),
            Self::Stage { .. } => false,
        }
    }

    pub fn loadouts_slice(&self) -> &[(String, crate::heroes::HeroLoadout)] {
        match self {
            Self::Attack(p) => &p.loadouts,
            Self::Playbook(p) => &p.attack.loadouts,
            Self::Running(r) => &r.config.loadouts,
            Self::Stage { loadouts, .. } => loadouts,
        }
    }

    // heroes.py:131-141: complete account inventories filter by key presence.
    pub fn equipment_owned(&self, name: &str) -> bool {
        match self {
            Self::Attack(p) => {
                !p.account_equipment || p.equipment_levels.iter().any(|(key, _)| key == name)
            }
            Self::Playbook(p) => {
                !p.attack.account_equipment
                    || p.attack.equipment_levels.iter().any(|(key, _)| key == name)
            }
            Self::Running(r) => {
                !r.config.account_equipment
                    || r.config.equipment_levels.iter().any(|(key, _)| key == name)
            }
            Self::Stage {
                account_equipment,
                equipment_levels,
                ..
            } => !*account_equipment || equipment_levels.iter().any(|(key, _)| key == name),
        }
    }

    pub fn loadout(&self, name: &str) -> Option<&crate::heroes::HeroLoadout> {
        self.loadouts_slice()
            .iter()
            .find(|(hero, _)| hero == name)
            .map(|(_, loadout)| loadout)
    }

    pub fn equipment_level(&self, name: &str) -> Option<&Level> {
        let levels: &[(String, Option<Level>)] = match self {
            Self::Attack(p) => &p.equipment_levels,
            Self::Playbook(p) => &p.attack.equipment_levels,
            Self::Running(r) => &r.config.equipment_levels,
            Self::Stage {
                equipment_levels, ..
            } => equipment_levels,
        };
        levels
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, level)| level.as_ref())
    }

    pub fn pet_level(&self, name: &str) -> Option<&Level> {
        let levels: &[(String, Option<Level>)] = match self {
            Self::Attack(p) => &p.pet_levels,
            Self::Playbook(p) => &p.attack.pet_levels,
            Self::Running(r) => &r.config.pet_levels,
            Self::Stage { pet_levels, .. } => pet_levels,
        };
        levels
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, level)| level.as_ref())
    }

    pub fn auto_ability_on_ko(&self) -> bool {
        match self {
            Self::Attack(p) => p.auto_ability_on_ko,
            Self::Playbook(p) => p.attack.auto_ability_on_ko,
            Self::Running(r) => r.config.auto_ability_on_ko,
            Self::Stage {
                auto_ability_on_ko, ..
            } => *auto_ability_on_ko,
        }
    }

    pub fn observed(&self) -> bool {
        match self {
            Self::Attack(p) => p.observed,
            Self::Playbook(p) => p.attack.observed,
            Self::Running(r) => r.config.observed,
            Self::Stage { observed, .. } => *observed,
        }
    }

    pub fn town_hall(&self) -> i64 {
        match self {
            Self::Attack(p) => p.town_hall,
            Self::Playbook(p) => p.attack.town_hall,
            Self::Running(r) => r.config.town_hall,
            Self::Stage { town_hall, .. } => *town_hall,
        }
    }

    pub fn researched_level(&self, name: &str) -> Option<&Option<Level>> {
        let levels: &[(String, Option<Level>)] = match self {
            Self::Attack(p) => &p.troop_levels,
            Self::Playbook(p) => &p.attack.troop_levels,
            Self::Running(r) => &r.config.troop_levels,
            Self::Stage { troop_levels, .. } => troop_levels,
        };
        levels
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, level)| level)
    }

    pub fn cc_released(&self) -> bool {
        match self {
            Self::Attack(p) => p.cc_released,
            Self::Playbook(p) => p.attack.cc_released,
            Self::Running(r) => r.cc_released,
            Self::Stage { cc_released, .. } => *cc_released,
        }
    }

    pub fn release_cc(&mut self) {
        match self {
            Self::Attack(p) => p.cc_released = true,
            Self::Playbook(p) => p.attack.cc_released = true,
            Self::Running(r) => r.cc_released = true,
            Self::Stage { cc_released, .. } => *cc_released = true,
        }
    }

    pub fn strength(&self) -> f64 {
        match self {
            Self::Attack(p) => p.strength,
            Self::Playbook(p) => p.attack.strength,
            Self::Running(r) => r.config.strength,
            Self::Stage { strength, .. } => *strength,
        }
    }

    // mechanic_tests.py:43-48: Stage has no pending work and no exported callbacks.
    pub fn has_pending(&self) -> bool {
        match self {
            Self::Attack(p) => p.has_pending(),
            Self::Playbook(p) => p.has_pending(),
            Self::Running(_) | Self::Stage { .. } => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SnapshotUnit {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub hp_fraction: f64,
    pub team: Team,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub t: f64,
    pub units: Vec<SnapshotUnit>,
    pub dead: Vec<BuildingId>,
    pub walls: Vec<(i32, i32)>,
}

#[derive(Clone, Debug)]
pub struct BattleResult {
    pub stars: usize,
    pub destruction: usize,
    pub th_destroyed: bool,
    pub time: f64,
    pub destroyed_keys: Vec<(String, usize)>,
    pub surviving_defenses: Vec<String>,
    pub units_left: usize,
    pub log: Vec<Vec<LogValue>>,
}

// spells.py:882-959: insertion-ordered poison dictionary entries.
#[derive(Clone, Debug)]
pub struct PoisonState {
    pub unit: UnitRef,
    pub origin: String,
    pub source: Option<(String, i64)>,
    pub since: f64,
    pub dps: f64,
    pub ramp: bool,
    pub until: f64,
    pub slow: f64,
    pub attack: f64,
}

#[derive(Default)]
pub struct HealerScratch {
    pub allies: Vec<UnitRef>,
    pub eligible: Vec<UnitRef>,
    pub weighted: Vec<(f64, f64, f64)>,
    pub recipients: Vec<UnitRef>,
    pub effectiveness: Vec<f64>,
}

pub struct Battle {
    pub params: crate::params::Params,
    pub target_memory: crate::fast_hash::FastMap<UnitRef, crate::targeting::TargetMemory>,
    pub cluster_cache: crate::plans::ClusterCache,
    pub opening_reachable: Option<Vec<bool>>,
    pub follow_scores_scratch: Vec<(EntityRef, f64)>,
    pub pet_buildings_scratch: Vec<EntityRef>,
    pub pet_defenders_scratch: Vec<EntityRef>,
    pub healer_scratch: HealerScratch,
    pub healing_source_scratch: Vec<(UnitRef, f64)>,
    pub aura_want_scratch: Vec<(UnitRef, (f64, f64))>,
    pub building_geometry_scratch: Vec<(f64, f64, f64)>,
    pub wall_tiles_standard: bool,
    pub target_pool_scratch: Vec<BuildingId>,
    pub actor_scratch: Vec<UnitRef>,
    pub sep_units_scratch: Vec<UnitRef>,
    pub sep_neighbors_scratch: Vec<UnitRef>,
    pub defense_scratch: Vec<UnitRef>,
    pub fields_keep_scratch: Vec<bool>,
    pub entity_scratch: Vec<EntityRef>,
    pub wall_contact_scratch: Vec<WallId>,
    pub spare_bucket_members: Vec<Vec<UnitRef>>,
    pub catalog: Arc<Catalog>,
    // battle.py:148 random.Random(seed), seeded by setup or restored from export.
    pub rng: Option<PyRandom>,
    pub dt: f64,
    pub pace: f64,
    pub pace_tap: f64,
    pub pace_switch: f64,
    pub pace_ability: f64,
    pub windup: bool,
    pub fast_end: bool,
    pub flyer_range: String,
    pub modifier: Option<String>,
    pub def_mult: f64,
    pub def_hero_mult: f64,
    pub guardian_mult: f64,
    pub atk_hero_mult: f64,
    pub portal_stash: Vec<Value>,
    pub first_destroy_t: Option<f64>,
    pub first_deploy_t: Option<f64>,
    pub defense_ammo: ExtraMap,
    pub allow_synthetic_cc: bool,
    pub battle_mode: String,
    pub upgrading: Vec<Value>,
    pub crafting_phase: i64,
    pub crafting_date: String,
    pub builders: Vec<Builder>,
    pub builder_starts: Vec<(String, (f64, f64))>,
    pub portal_ready_at: f64,
    pub t: f64,
    pub scouting: bool,
    pub scout_time: f64,
    pub ended: bool,
    pub town_hall: i64,
    pub record: bool,
    pub max_time: f64,
    pub log: Vec<Vec<LogValue>>,
    pub frames: Vec<Snapshot>,
    pub grid: Grid,
    pub jump_grid: Option<Grid>,
    pub jump_grid_key: Option<(u64, Vec<(usize, u64, u64, u64, u64)>)>,
    pub buildings: Vec<Building>,
    pub walls: Vec<Wall>,
    pub traps: Vec<Trap>,
    pub attackers: Vec<Unit>,
    // Python list order, independent of stable Unit storage during pet dashes.
    pub attacker_order: Vec<UnitRef>,
    pub defenders: Vec<Unit>,
    pub fields: Vec<Field>,
    pub pending: Vec<Pending>,
    pub deployed_housing: i64,
    pub monolith_housing: i64,
    pub uid: usize,
    pub cc_building: Option<BuildingId>,
    pub cc_queue: Vec<CargoEntry>,
    pub cc_released: bool,
    pub th: Option<BuildingId>,
    pub th_on_at: Option<f64>,
    pub defense_levels: Vec<(String, Level)>,
    pub hero_levels: Vec<(String, Level)>,
    pub wall_level: Option<Level>,
    pub cc_level: Vec<(String, Level)>,
    pub damage_by_source: Vec<(Source, f64)>,
    pub kills_by_source: Vec<(Source, i64)>,
    pub src: Source,
    pub src_obj: Option<EntityRef>,
    pub effect: Tag,
    pub poison: Vec<PoisonState>,
    pub clones: Vec<UnitRef>,
    pub total_counted: usize,
    pub destroyed_counted: usize,
    pub banner_tiles: HashSet<(i32, i32)>,
    pub nd_version: Option<u64>,
    pub no_deploy: HashSet<(i32, i32)>,
    pub initial_nd_bitmap: Vec<bool>,
    pub nd_cache: HashSet<(i32, i32)>,
    pub nd_bitmap_version: Option<u64>,
    pub nd_oob_cache: HashSet<(i32, i32)>,
    // Derived from nd_cache at nd_version; filled lazily for loaded exports.
    pub nd_bitmap: Vec<bool>,
    pub dt_version: Option<u64>,
    pub dt_cache: Vec<(f64, f64)>,
    pub onboard_cargo: Vec<CargoEntry>,
    pub deployments: Vec<Deployment>,
    pub next_deploy: usize,
    pub next_cc_exit: f64,
    pub field_serial: i64,
    pub field_identity: usize,
    pub plan: Plan,
    // Id tables and hash maps are lookup-only. Python-order iteration uses the entity Vecs.
    pub building_indices: Vec<Option<usize>>,
    pub wall_indices: HashMap<(i32, i32), WallId>,
    pub unit_indices: Vec<Option<(Team, usize)>>,
    pub buckets: Vec<((i32, i32), Vec<UnitRef>)>,
    pub bucket_grid: [usize; 169],
    pub bucket_indices: HashMap<(i32, i32), usize>,
    pub buckets_initialized: bool,
    pub buckets_dirty: bool,
    pub aura_sources: Vec<UnitRef>,
    pub has_crown: bool,
    pub any_active_aura: bool,
    pub guardian: Option<UnitRef>,
    pub spatial: Arc<crate::compiled::StaticSpatialGrid>,
    pub spatial_scratch: Vec<usize>,
    pub aura_dense_scratch: Vec<(f64, f64)>,
    pub pending_due_scratch: Vec<Pending>,
    pub min_pending_at: f64,
    pub pending_seq: u64,
    pub replay: Option<crate::replay::ReplayRecorder>,
    pub telemetry: Option<crate::telemetry::TelemetryRecorder>,
    pub unknown_scalars: ExtraMap,
}

impl Battle {
    #[inline]
    pub fn is_defending_warden_statue(unit: &Unit) -> bool {
        unit.team == Team::Def && unit.name_id == Name::GrandWarden
    }

    /// Return the live targetable defending Grand Warden statue if `attacker` can hit it.
    pub fn defending_warden_statue(&self, attacker: UnitRef) -> Option<UnitRef> {
        self.defenders_pool()
            .find(|u| {
                Self::is_defending_warden_statue(u)
                    && u.targetable(self)
                    && self.can_hit(attacker, u.reference())
            })
            .map(Unit::reference)
    }
    pub fn portal_units(&self) -> impl Iterator<Item = UnitRef> + '_ {
        self.portal_stash.iter().map(|value| {
            let Value::Ref(EntityRef::Unit(unit)) = value else {
                panic!("portal stash contains a non-unit");
            };
            *unit
        })
    }

    pub fn entity_position(&self, entity: EntityRef) -> (f64, f64) {
        match entity {
            EntityRef::Building(id) => (self.building(id).x, self.building(id).y),
            EntityRef::Wall(id) => (self.walls[id.0].x, self.walls[id.0].y),
            EntityRef::Unit(id) => (self.unit(id).x, self.unit(id).y),
            EntityRef::Trap(id) => (self.traps[id.0].x, self.traps[id.0].y),
        }
    }

    pub fn entity_alive(&self, entity: EntityRef) -> bool {
        match entity {
            EntityRef::Building(id) => self.building(id).alive,
            EntityRef::Wall(id) => self.walls[id.0].alive,
            EntityRef::Unit(id) => self.unit(id).alive,
            EntityRef::Trap(id) => self.traps[id.0].armed,
        }
    }

    pub fn entity_edge_distance(&self, entity: EntityRef, x: f64, y: f64) -> f64 {
        match entity {
            EntityRef::Building(id) => self.building(id).edge_distance(x, y),
            EntityRef::Wall(id) => self.walls[id.0].edge_distance(x, y),
            EntityRef::Unit(id) => self.unit(id).dist(x, y),
            EntityRef::Trap(id) => py_hypot(x - self.traps[id.0].x, y - self.traps[id.0].y),
        }
    }

    #[inline]
    pub fn building(&self, id: BuildingId) -> &Building {
        &self.buildings[self.building_indices[id.0].expect("building id")]
    }

    #[inline]
    pub fn building_mut(&mut self, id: BuildingId) -> &mut Building {
        let index = self.building_indices[id.0].expect("building id");
        &mut self.buildings[index]
    }

    #[inline]
    pub fn unit(&self, reference: UnitRef) -> &Unit {
        let (team, index) = self.unit_indices[reference.id.0].expect("unit id");
        assert_eq!(team, reference.team, "unit team mismatch");
        match team {
            Team::Atk => &self.attackers[index],
            Team::Def => &self.defenders[index],
        }
    }

    #[inline]
    pub fn unit_mut(&mut self, reference: UnitRef) -> &mut Unit {
        let (team, index) = self.unit_indices[reference.id.0].expect("unit id");
        assert_eq!(team, reference.team, "unit team mismatch");
        match team {
            Team::Atk => &mut self.attackers[index],
            Team::Def => &mut self.defenders[index],
        }
    }

    pub fn register_unit(&mut self, id: UnitId, team: Team, index: usize) {
        if self.unit_indices.len() <= id.0 {
            self.unit_indices.resize(id.0 + 1, None);
        }
        self.unit_indices[id.0] = Some((team, index));
    }

    pub fn attackers_pool(&self) -> impl Iterator<Item = &Unit> {
        self.attacker_order
            .iter()
            .map(move |reference| self.unit(*reference))
            .filter(|unit| unit.in_pool)
    }

    pub fn defenders_pool(&self) -> impl Iterator<Item = &Unit> {
        self.defenders.iter().filter(|unit| unit.in_pool)
    }

    pub fn rng_mut(&mut self) -> &mut PyRandom {
        self.rng
            .as_mut()
            .expect("battle export lacks rng seed/state; export it before porting random mechanics")
    }
}
