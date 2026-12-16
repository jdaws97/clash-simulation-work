//! Shared visible-only spatial tactical analyzer (`clash_layout::tactical`).
//!
//! Enforces a strict visible-information contract: traps, Hidden Teslas, and
//! defensive Clan Castle troops are stripped before any analysis runs, so
//! attacker planners and base evaluators operate strictly on what a human scout
//! sees on screen.
pub mod air_opening;
pub mod flow;
pub mod overlay;
pub mod threats;
pub mod topology;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_data::stats::Level;

use crate::admit::AdmittedLayout;
use crate::model::{Layout, Mode, Tile};

pub use flow::{
    BlimpPath, FlameFlingerSpot, LogLauncherRay, OvergrowthZone, RcChargeCorridor, SectorFlow,
};
pub use threats::{
    AbilityDilemma, CcLureAnalysis, ChainCluster, FireballCandidate, GiantArrowRay, SweeperCone,
    ThreatZone,
};
pub use topology::{BreachNode, Compartment, OpenChannel, Topology};

pub const VILLAGE: i32 = 44;
pub const MARGIN: i32 = 3;
pub const WORLD_SPAN: i32 = VILLAGE + 2 * MARGIN; // 50

/// Visible-only representation of a placed building (never contains Hidden Teslas).
#[derive(Clone, Debug)]
pub struct VisibleBuilding {
    pub index: usize,
    pub id: String,
    pub key: String,
    pub name: String,
    pub pos: Tile,
    pub size: i32,
    pub cx: f64,
    pub cy: f64,
    pub half_hit: f64,
    pub hp: f64,
    pub dps: f64,
    pub range: f64,
    pub min_range: f64,
    pub hits_air: bool,
    pub hits_ground: bool,
    pub is_defense: bool,
    pub is_key_defense: bool,
    pub is_th: bool,
    pub is_cc: bool,
    pub is_storage: bool,
    pub is_banner: bool,
    pub value_weight: f64,
    pub mode: Option<Mode>,
    pub compartment_id: usize,
    pub wall_depth: u8,
}

impl VisibleBuilding {
    #[inline]
    pub fn edge_dist_sq(&self, x: f64, y: f64) -> f64 {
        let dx = ((self.cx - x).abs() - self.half_hit).max(0.0);
        let dy = ((self.cy - y).abs() - self.half_hit).max(0.0);
        dx * dx + dy * dy
    }

    #[inline]
    pub fn edge_dist(&self, x: f64, y: f64) -> f64 {
        self.edge_dist_sq(x, y).sqrt()
    }

    #[inline]
    pub fn center_dist_sq(&self, other: &Self) -> f64 {
        let dx = self.cx - other.cx;
        let dy = self.cy - other.cy;
        dx * dx + dy * dy
    }

    #[inline]
    pub fn center_dist(&self, other: &Self) -> f64 {
        self.center_dist_sq(other).sqrt()
    }

    /// Chebyshev tile gap between footprints (0 if touching edge-to-edge).
    #[inline]
    pub fn tile_gap(&self, other: &Self) -> i32 {
        let gx = (other.pos.0 - (self.pos.0 + self.size))
            .max(self.pos.0 - (other.pos.0 + other.size))
            .max(0);
        let gy = (other.pos.1 - (self.pos.1 + self.size))
            .max(self.pos.1 - (other.pos.1 + other.size))
            .max(0);
        gx.max(gy)
    }
}

/// Visible-only scene extracted from a `Layout` before any analysis runs.
/// Traps, Hidden Teslas, and defensive CC troop contents are structurally absent.
#[derive(Clone, Debug)]
pub(crate) struct VisibleScene {
    pub town_hall: i64,
    pub buildings: Vec<VisibleBuilding>,
    pub walls: Vec<Tile>,
    pub defending_heroes: Vec<String>,
    pub guardian: Option<String>,
    pub fireball_radius: f64,
    pub fireball_damage: f64,
    pub eq_pct_first: f64,
    pub eq_pct_second: f64,
    pub arrow_damage: f64,
    pub arrow_radius: f64,
}

/// High-level scalar summary of base geometry, strengths, and vulnerabilities.
#[derive(Clone, Debug)]
pub struct TacticalSummary {
    pub town_hall: i64,
    pub hole_tiles: usize,
    pub compartment_count: usize,
    pub dead_zone_count: usize,
    pub island_count: usize,
    pub open_channel_count: usize,
    pub suspect_2x2_gap_count: usize,
    pub gap_entropy: f64,
    pub max_fireball_value: f64,
    pub max_fireball_kills: usize,
    pub max_fireball_0_invis_value: f64,
    pub max_arrow_ad_hits: usize,
    pub max_arrow_air_hits: usize,
    pub max_arrow_value: f64,
    pub sweeper_covered_sectors: usize,
    pub air_blind_sectors: usize,
    pub cc_deploy_dist: f64,
    pub cc_directly_lureable: bool,
    pub max_chain_cluster_size: usize,
    pub max_chain_5hop_value: f64,
    pub key_chain_edge_count: usize,
    pub lightning_rod_count: usize,
    pub mean_split_index: f64,
    pub mean_moat_deflection: f64,
    pub max_rc_corridor_value: f64,
    pub best_blimp_safety: f64,
    pub max_log_launcher_value: f64,
    pub max_flame_flinger_value: f64,
    pub max_overgrowth_key_targets: usize,
    pub best_flank_overgrowth_value: f64,
    pub ability_dilemma_ratio: f64,
    pub second_threat_zone_value: f64,
    pub outer_spear_coverage: f64,
}

/// Complete visible-only spatial tactical map for a Clash layout.
#[derive(Clone, Debug)]
pub struct TacticalMap {
    pub town_hall: i64,
    pub buildings: Vec<VisibleBuilding>,
    pub walls: Vec<Tile>,
    pub topology: Topology,
    pub sweeper_cones: Vec<SweeperCone>,
    pub fireball_candidates: Vec<FireballCandidate>,
    pub giant_arrow_rays: Vec<GiantArrowRay>,
    pub backpack_lanes: Vec<air_opening::BackpackLane>,
    pub opening_damage: (f64, f64),
    pub cc_lure: Option<CcLureAnalysis>,
    pub chain_clusters: Vec<ChainCluster>,
    pub lightning_rod_indices: Vec<usize>,
    pub ability_dilemma: AbilityDilemma,
    pub outer_spear_coverage: f64,
    pub sector_flows: Vec<SectorFlow>,
    pub rc_charge_corridors: Vec<RcChargeCorridor>,
    pub blimp_paths: Vec<BlimpPath>,
    pub log_launcher_rays: Vec<LogLauncherRay>,
    pub flame_flinger_spots: Vec<FlameFlingerSpot>,
    pub overgrowth_zones: Vec<OvergrowthZone>,
    pub max_overgrowth_key_targets: usize,
    pub summary: TacticalSummary,
}

impl TacticalMap {
    /// Analyze a raw `Layout` strictly from visible information (ignoring all
    /// traps, Hidden Teslas, and defensive CC contents).
    pub fn analyze(layout: &Layout, catalog: &Catalog) -> Result<Self, String> {
        let mut scene = extract_visible_scene(layout, catalog)?;
        let topology = topology::analyze(&scene);

        // Stamp compartment IDs and wall depths onto visible buildings.
        for b in &mut scene.buildings {
            let tx = (b.pos.0 + b.size / 2).clamp(0, VILLAGE - 1);
            let ty = (b.pos.1 + b.size / 2).clamp(0, VILLAGE - 1);
            let idx = (ty * VILLAGE + tx) as usize;
            b.compartment_id = topology.tile_compartment[idx];
            let mut min_depth = u8::MAX;
            for dy in 0..b.size {
                for dx in 0..b.size {
                    let x = (b.pos.0 + dx).clamp(0, VILLAGE - 1);
                    let y = (b.pos.1 + dy).clamp(0, VILLAGE - 1);
                    min_depth = min_depth.min(topology.wall_depth[(y * VILLAGE + x) as usize]);
                }
            }
            b.wall_depth = min_depth;
        }

        // Recompute topology with compartment building memberships and breach nodes.
        let topology = topology::finalize(topology, &scene);

        let threat_out = threats::analyze(&scene, &topology, catalog);
        let flow_out = flow::analyze(
            &scene,
            &topology,
            &threat_out.sweeper_cones,
            &threat_out.perimeter_polar,
            threat_out
                .ability_dilemma
                .primary
                .as_ref()
                .map(|z| z.center),
        );

        let max_fireball_value = threat_out
            .fireball_candidates
            .iter()
            .map(|c| c.total_value)
            .fold(0.0_f64, f64::max);
        let max_fireball_kills = threat_out
            .fireball_candidates
            .iter()
            .map(|c| c.killed_key_defenses.len())
            .max()
            .unwrap_or(0);
        let max_fireball_0_invis_value = threat_out
            .fireball_candidates
            .iter()
            .filter(|c| c.invis_needed == 0)
            .map(|c| c.total_value)
            .fold(0.0_f64, f64::max);

        let max_arrow_ad_hits = threat_out
            .giant_arrow_rays
            .iter()
            .map(|r| r.ad_hits)
            .max()
            .unwrap_or(0);
        let max_arrow_air_hits = threat_out
            .giant_arrow_rays
            .iter()
            .map(|r| r.ad_hits + r.sweeper_hits + r.spell_tower_hits)
            .max()
            .unwrap_or(0);
        let max_arrow_value = threat_out
            .giant_arrow_rays
            .first()
            .map_or(0.0, |r| r.total_value);

        let (cc_deploy_dist, cc_directly_lureable) = match &threat_out.cc_lure {
            Some(cc) => (cc.min_deploy_dist, cc.directly_lureable),
            None => (0.0, false),
        };

        let max_chain_cluster_size = threat_out
            .chain_clusters
            .iter()
            .map(|c| c.buildings.len())
            .max()
            .unwrap_or(0);
        let max_chain_5hop_value = threat_out
            .chain_clusters
            .iter()
            .map(|c| c.max_5_hop_value)
            .fold(0.0_f64, f64::max);

        let mean_split_index = if flow_out.sector_flows.is_empty() {
            0.0
        } else {
            flow_out
                .sector_flows
                .iter()
                .map(|s| s.split_index)
                .sum::<f64>()
                / flow_out.sector_flows.len() as f64
        };
        let mean_moat_deflection = if flow_out.sector_flows.is_empty() {
            0.0
        } else {
            flow_out
                .sector_flows
                .iter()
                .map(|s| s.moat_deflection)
                .sum::<f64>()
                / flow_out.sector_flows.len() as f64
        };

        let summary = TacticalSummary {
            town_hall: scene.town_hall,
            hole_tiles: topology.hole_tiles.len(),
            compartment_count: topology.compartments.len(),
            dead_zone_count: topology
                .compartments
                .iter()
                .filter(|c| c.is_dead_zone)
                .count(),
            island_count: topology.compartments.iter().filter(|c| c.is_island).count(),
            open_channel_count: topology.open_channels.len(),
            suspect_2x2_gap_count: topology.suspect_2x2_gaps.len(),
            gap_entropy: topology.gap_entropy,
            max_fireball_value,
            max_fireball_kills,
            max_fireball_0_invis_value,
            max_arrow_ad_hits,
            max_arrow_air_hits,
            max_arrow_value,
            sweeper_covered_sectors: threat_out.sweeper_covered_sectors,
            air_blind_sectors: threat_out.air_blind_sectors,
            cc_deploy_dist,
            cc_directly_lureable,
            max_chain_cluster_size,
            max_chain_5hop_value,
            key_chain_edge_count: threat_out.key_chain_edge_count,
            lightning_rod_count: threat_out.lightning_rod_indices.len(),
            mean_split_index,
            mean_moat_deflection,
            max_rc_corridor_value: flow_out
                .rc_charge_corridors
                .iter()
                .map(|c| c.weighted_value_killed)
                .fold(0.0_f64, f64::max),
            best_blimp_safety: flow_out
                .blimp_paths
                .iter()
                .map(|p| p.safety_score)
                .fold(0.0_f64, f64::max),
            max_log_launcher_value: flow_out
                .log_launcher_rays
                .first()
                .map_or(0.0, |r| r.value_score),
            max_flame_flinger_value: flow_out
                .flame_flinger_spots
                .first()
                .map_or(0.0, |s| s.safe_value),
            max_overgrowth_key_targets: flow_out.max_overgrowth_key_targets,
            best_flank_overgrowth_value: flow_out
                .overgrowth_zones
                .first()
                .map_or(0.0, |z| z.flank_score),
            ability_dilemma_ratio: threat_out.ability_dilemma.dilemma_ratio,
            second_threat_zone_value: threat_out.ability_dilemma.second_zone_value,
            outer_spear_coverage: threat_out.outer_spear_coverage,
        };

        // Max equipment for the layout tier is a planning proxy. Resolution uses
        // the actual hero loadout and level from the battle.
        let backpack = catalog
            .stats
            .max_level("Rocket Backpack", scene.town_hall.min(18))
            .and_then(|level| {
                catalog
                    .resolved
                    .at("equipment_abilities")
                    .get(&format!("Rocket Backpack|{level}"))
            })
            .and_then(|row| row.get("ActAsPenetratingDamage"))
            .map_or(0., |v| v.f64());
        let backpack_lanes = if backpack > 0. {
            air_opening::lanes(&scene.buildings, &topology.perimeter_deploy_tiles)
        } else {
            Vec::new()
        };
        Ok(Self {
            backpack_lanes,
            opening_damage: (scene.arrow_damage, backpack),
            town_hall: scene.town_hall,
            buildings: scene.buildings,
            walls: scene.walls,
            topology,
            sweeper_cones: threat_out.sweeper_cones,
            fireball_candidates: threat_out.fireball_candidates,
            giant_arrow_rays: threat_out.giant_arrow_rays,
            cc_lure: threat_out.cc_lure,
            chain_clusters: threat_out.chain_clusters,
            lightning_rod_indices: threat_out.lightning_rod_indices,
            ability_dilemma: threat_out.ability_dilemma,
            outer_spear_coverage: threat_out.outer_spear_coverage,
            sector_flows: flow_out.sector_flows,
            rc_charge_corridors: flow_out.rc_charge_corridors,
            blimp_paths: flow_out.blimp_paths,
            log_launcher_rays: flow_out.log_launcher_rays,
            flame_flinger_spots: flow_out.flame_flinger_spots,
            overgrowth_zones: flow_out.overgrowth_zones,
            max_overgrowth_key_targets: flow_out.max_overgrowth_key_targets,
            summary,
        })
    }

    /// Convenience wrapper for an already-admitted layout.
    pub fn analyze_admitted(base: &AdmittedLayout, catalog: &Catalog) -> Result<Self, String> {
        Self::analyze(base.layout(), catalog)
    }

    /// Export tactical overlays and diagnostics as JSON for Base Dossier rendering.
    pub fn to_overlay_json(&self) -> Json {
        overlay::to_overlay_json(self)
    }

    #[cfg(test)]
    pub(crate) fn profile_stages(layout: &Layout, catalog: &Catalog) -> (f64, f64, f64, f64) {
        use std::time::Instant;
        let t0 = Instant::now();
        let mut scene = extract_visible_scene(layout, catalog).expect("extract");
        let t1 = Instant::now();
        let topology = topology::analyze(&scene);
        for b in &mut scene.buildings {
            let tx = (b.pos.0 + b.size / 2).clamp(0, VILLAGE - 1);
            let ty = (b.pos.1 + b.size / 2).clamp(0, VILLAGE - 1);
            let idx = (ty * VILLAGE + tx) as usize;
            b.compartment_id = topology.tile_compartment[idx];
            let mut min_depth = u8::MAX;
            for dy in 0..b.size {
                for dx in 0..b.size {
                    let x = (b.pos.0 + dx).clamp(0, VILLAGE - 1);
                    let y = (b.pos.1 + dy).clamp(0, VILLAGE - 1);
                    min_depth = min_depth.min(topology.wall_depth[(y * VILLAGE + x) as usize]);
                }
            }
            b.wall_depth = min_depth;
        }
        let topology = topology::finalize(topology, &scene);
        let t2 = Instant::now();
        let threat_out = threats::analyze(&scene, &topology, catalog);
        let t3 = Instant::now();
        let _flow_out = flow::analyze(
            &scene,
            &topology,
            &threat_out.sweeper_cones,
            &threat_out.perimeter_polar,
            threat_out
                .ability_dilemma
                .primary
                .as_ref()
                .map(|z| z.center),
        );
        let t4 = Instant::now();
        (
            (t1 - t0).as_secs_f64() * 1000.0,
            (t2 - t1).as_secs_f64() * 1000.0,
            (t3 - t2).as_secs_f64() * 1000.0,
            (t4 - t3).as_secs_f64() * 1000.0,
        )
    }
}

pub(crate) fn is_key_defense(key: &str) -> bool {
    matches!(
        key,
        "th" | "cc"
            | "ad"
            | "sweeper"
            | "eagle"
            | "inferno"
            | "mono"
            | "scatter"
            | "st"
            | "xbow"
            | "mat"
            | "ric"
            | "mgt"
            | "swt"
            | "firespitter"
            | "revenge"
            | "crafting"
    )
}

pub(crate) fn is_storage(key: &str) -> bool {
    matches!(key, "gs" | "es" | "ds")
}

pub(crate) fn defense_value_weight(key: &str) -> f64 {
    match key {
        "mono" => 3.2,
        "th" => 2.8,
        "eagle" => 2.6,
        "inferno" | "scatter" | "firespitter" | "mgt" | "st" | "crafting" | "revenge" => 2.2,
        "swt" => 2.0,
        "cc" | "xbow" | "ad" => 1.7,
        "mat" | "ric" => 1.4,
        "sweeper" => 1.0,
        "bh" => 1.05,
        "wt" | "bt" => 0.7,
        "at" | "cannon" | "mortar" => 0.5,
        _ => 0.15,
    }
}

pub(crate) fn facing_radians(mode: Option<Mode>, catalog: &Catalog) -> f64 {
    let key = mode.map_or("E", Mode::as_str);
    if let Some(value) = catalog
        .setup
        .get("facings")
        .and_then(|f| f.get(key))
        .and_then(Json::opt_f64)
    {
        return value;
    }
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    match mode.unwrap_or(Mode::E) {
        Mode::N => -FRAC_PI_2,
        Mode::NE => -FRAC_PI_4,
        Mode::E => 0.0,
        Mode::SE => FRAC_PI_4,
        Mode::S => FRAC_PI_2,
        Mode::SW => 3.0 * FRAC_PI_4,
        Mode::W => PI,
        Mode::NW => -3.0 * FRAC_PI_4,
        _ => 0.0,
    }
}

#[inline]
pub(crate) fn dist_sq(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    dx * dx + dy * dy
}

#[inline]
pub(crate) fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    dist_sq(a, b).sqrt()
}

#[inline]
pub(crate) fn angle_diff(a: f64, b: f64) -> f64 {
    let pi = std::f64::consts::PI;
    ((a - b + pi).rem_euclid(2.0 * pi) - pi).abs()
}

fn weapon_profile(
    key: &str,
    mode: Option<Mode>,
    th: i64,
    level: Option<&Level>,
    name: &str,
    catalog: &Catalog,
) -> (f64, f64, f64, bool, bool, bool) {
    // Returns: (range, min_range, dps, hits_air, hits_ground, is_defense)
    let stat_dps = |cols: &[&str], fallback: f64| -> f64 {
        level
            .and_then(|lv| catalog.stats.get(name, lv, cols, None))
            .unwrap_or(fallback)
    };
    match key {
        "th" => {
            if th >= 18 {
                (0.0, 0.0, 0.0, false, false, false)
            } else if th >= 17 {
                (12.0, 0.0, 290.0, true, true, true)
            } else {
                (10.0, 0.0, 320.0, true, true, true)
            }
        }
        "ad" => (
            10.0,
            0.0,
            stat_dps(&["dps", "Damage per Second"], 580.0),
            true,
            false,
            true,
        ),
        "at" => {
            let geared = mode.is_some_and(Mode::geared);
            let r = if geared { 7.0 } else { 10.0 };
            let d = stat_dps(&["dps", "Damage per Second"], 150.0) * if geared { 2.0 } else { 1.0 };
            (r, 0.0, d, true, true, true)
        }
        "cannon" => {
            let geared = mode.is_some_and(Mode::geared);
            let r = if geared { 7.0 } else { 9.0 };
            let d = stat_dps(&["dps", "Damage per Second"], 160.0) * if geared { 1.5 } else { 1.0 };
            (r, 0.0, d, false, true, true)
        }
        "mat" => (
            10.0,
            0.0,
            stat_dps(&["dps", "Damage per Second"], 360.0),
            true,
            true,
            true,
        ),
        "ric" => (
            9.0,
            0.0,
            stat_dps(&["dps", "Damage per Second"], 430.0),
            false,
            true,
            true,
        ),
        "bt" => (
            6.0,
            0.0,
            stat_dps(&["dps", "Damage per Second"], 120.0),
            false,
            true,
            true,
        ),
        "wt" => (
            7.0,
            0.0,
            stat_dps(&["dps", "Damage per Second"], 110.0),
            true,
            true,
            true,
        ),
        "swt" => (
            8.0,
            0.0,
            stat_dps(&["dps", "Damage per Second"], 320.0),
            true,
            true,
            true,
        ),
        "mortar" => (
            11.0,
            4.0,
            stat_dps(&["dps", "Damage per Second"], 65.0),
            false,
            true,
            true,
        ),
        "xbow" => {
            let both = mode != Some(Mode::Ground);
            let r = if both { 11.5 } else { 14.0 };
            (
                r,
                0.0,
                stat_dps(&["dps", "Damage per Second"], 210.0),
                both,
                true,
                true,
            )
        }
        "inferno" => {
            if mode == Some(Mode::Multi) {
                let d = stat_dps(&["Damage per Second per Target"], 130.0) * 3.0;
                (10.0, 0.0, d, true, true, true)
            } else {
                (9.0, 0.0, 480.0, true, true, true)
            }
        }
        "eagle" => (50.0, 7.0, 165.0, true, true, true),
        "scatter" => (
            10.0,
            3.0,
            stat_dps(&["dps", "Damage per Second"], 210.0),
            true,
            true,
            true,
        ),
        "mono" => (11.0, 0.0, 380.0, true, true, true),
        "sweeper" => (15.0, 1.0, 40.0, true, false, true),
        "st" => match mode {
            Some(Mode::Poison) => (9.0, 0.0, 60.0, true, true, true),
            _ => (9.0, 0.0, 0.0, false, false, true),
        },
        "mgt" => {
            if mode == Some(Mode::Short) {
                (8.0, 0.0, 460.0, true, true, true)
            } else {
                (12.0, 0.0, 390.0, true, true, true)
            }
        }
        "firespitter" => (16.0, 0.0, 360.0, true, true, true),
        "revenge" => (11.0, 0.0, 420.0, true, true, true),
        "crafting" => {
            if matches!(mode, Some(Mode::None)) {
                (0.0, 0.0, 0.0, false, false, false)
            } else {
                (11.0, 0.0, 320.0, true, true, true)
            }
        }
        "bh" => {
            let armed = !matches!(level, Some(Level::Int(1)));
            if armed {
                (
                    7.0,
                    0.0,
                    stat_dps(&["dps", "Damage per Second"], 130.0),
                    true,
                    true,
                    true,
                )
            } else {
                (0.0, 0.0, 0.0, false, false, false)
            }
        }
        _ => (0.0, 0.0, 0.0, false, false, false),
    }
}

fn extract_visible_scene(layout: &Layout, catalog: &Catalog) -> Result<VisibleScene, String> {
    let th = layout.town_hall;
    let btypes: BTreeMap<&str, &clash_data::catalog::BuildingType> = catalog
        .building_types
        .iter()
        .map(|(k, bt)| (k.as_str(), bt))
        .collect();

    // Cache per-(key, mode) stats lookups to avoid scanning catalog JSON per building instance.
    struct TypeMetrics {
        name: String,
        size: i32,
        half_hit: f64,
        hp: f64,
        range: f64,
        min_range: f64,
        dps: f64,
        hits_air: bool,
        hits_ground: bool,
        is_defense: bool,
    }
    let mut metrics_cache: BTreeMap<(&str, &str), TypeMetrics> = BTreeMap::new();

    let mut buildings = Vec::with_capacity(layout.buildings.len());
    for (orig_index, b) in layout.buildings.iter().enumerate() {
        // STRICT VISIBLE-ONLY: Hidden Teslas are invisible to scouts and must
        // NEVER enter the visible scene.
        if b.key == "tesla" {
            continue;
        }
        let cache_key = (b.key.as_str(), b.mode.map_or("", Mode::as_str));
        let m = if let Some(cached) = metrics_cache.get(&cache_key) {
            cached
        } else {
            let bt = btypes
                .get(b.key.as_str())
                .ok_or_else(|| format!("unknown building key {}", b.key))?;
            let size = bt.size as i32;
            let is_banner = b.key == "banner";
            let has_record = catalog.stats.registry.get(&bt.name).is_some();
            let hitbox = if has_record {
                catalog
                    .stats
                    .attrs(&bt.name)
                    .get("hitbox")
                    .and_then(Json::opt_f64)
                    .filter(|v| *v > 0.0)
                    .unwrap_or(size.saturating_sub(1).max(1) as f64)
            } else {
                size.saturating_sub(1).max(1) as f64
            };

            let level = if b.key == "th" {
                Some(Level::Int(th))
            } else if is_banner || b.key == "crafting" {
                None
            } else {
                layout.setup.levels.get(&b.key).cloned().or_else(|| {
                    has_record
                        .then(|| catalog.stats.max_level(&bt.name, th))
                        .flatten()
                        .map(Level::Int)
                })
            };

            let hp = if is_banner {
                0.0
            } else if b.key == "crafting" {
                4200.0
            } else {
                level
                    .as_ref()
                    .and_then(|lv| catalog.stats.get(&bt.name, lv, &["Hitpoints", "hp"], None))
                    .unwrap_or(1800.0)
            };

            let (range, min_range, dps, hits_air, hits_ground, is_defense) =
                weapon_profile(&b.key, b.mode, th, level.as_ref(), &bt.name, catalog);

            metrics_cache.insert(
                cache_key,
                TypeMetrics {
                    name: bt.name.clone(),
                    size,
                    half_hit: hitbox / 2.0,
                    hp,
                    range,
                    min_range,
                    dps,
                    hits_air,
                    hits_ground,
                    is_defense,
                },
            );
            metrics_cache.get(&cache_key).expect("just inserted")
        };

        let is_banner = b.key == "banner";
        let index = buildings.len();
        buildings.push(VisibleBuilding {
            index,
            id: if b.id.is_empty() {
                format!("b{orig_index:04}")
            } else {
                b.id.clone()
            },
            key: b.key.clone(),
            name: m.name.clone(),
            pos: b.position,
            size: m.size,
            cx: b.position.0 as f64 + m.size as f64 / 2.0,
            cy: b.position.1 as f64 + m.size as f64 / 2.0,
            half_hit: m.half_hit,
            hp: m.hp,
            dps: m.dps,
            range: m.range,
            min_range: m.min_range,
            hits_air: m.hits_air,
            hits_ground: m.hits_ground,
            is_defense: m.is_defense,
            is_key_defense: is_key_defense(&b.key),
            is_th: b.key == "th",
            is_cc: b.key == "cc",
            is_storage: is_storage(&b.key),
            is_banner,
            value_weight: defense_value_weight(&b.key),
            mode: b.mode,
            compartment_id: 0,
            wall_depth: 0,
        });
    }

    // Deduplicate and sort walls for complete determinism.
    let mut walls: Vec<Tile> = layout
        .walls
        .iter()
        .map(|w| w.position)
        .filter(|&(x, y)| (0..VILLAGE).contains(&x) && (0..VILLAGE).contains(&y))
        .collect();
    walls.sort_unstable();
    walls.dedup();

    // Read Fireball / Earthquake / Giant Arrow parameters from catalog for this TH.
    let fb_level = catalog
        .stats
        .max_level("Fireball", th)
        .map(Level::Int)
        .unwrap_or(Level::Int(27));
    let fireball_radius = catalog
        .stats
        .get(
            "Fireball",
            &fb_level,
            &["Damage Radius", "damage radius"],
            None,
        )
        .filter(|&v| v > 0.0)
        .unwrap_or(6.0);
    let fireball_damage = catalog
        .stats
        .get(
            "Fireball",
            &fb_level,
            &["Projectile Damage", "projectile damage", "Damage"],
            None,
        )
        .filter(|&v| v > 0.0)
        .unwrap_or(4100.0);

    let eq_level = catalog
        .stats
        .max_level("Earthquake Spell", th)
        .map(Level::Int)
        .unwrap_or(Level::Int(5));
    let eq_pct_first = catalog
        .stats
        .get(
            "Earthquake Spell",
            &eq_level,
            &["Building Damage", "Damage"],
            None,
        )
        .map(|v| if v > 1.0 { v / 100.0 } else { v })
        .filter(|&v| v > 0.0 && v < 1.0)
        .unwrap_or(0.29);
    let eq_pct_second = eq_pct_first / 3.0;

    let ga_level = catalog
        .stats
        .max_level("Giant Arrow", th)
        .map(Level::Int)
        .unwrap_or(Level::Int(18));
    let arrow_damage = catalog
        .stats
        .get(
            "Giant Arrow",
            &ga_level,
            &["Projectile Damage", "projectile damage", "Damage"],
            None,
        )
        .filter(|&v| v > 0.0)
        .unwrap_or(1500.0);

    Ok(VisibleScene {
        town_hall: th,
        buildings,
        walls,
        defending_heroes: layout.setup.heroes.iter().map(|h| h.hero.clone()).collect(),
        guardian: layout.setup.guardian.clone(),
        fireball_radius,
        fireball_damage,
        eq_pct_first,
        eq_pct_second,
        arrow_damage,
        arrow_radius: air_opening::ARROW_RADIUS,
    })
}
