//! Spatial threat analyzers: Air Sweeper & Firespitter cones, exact closest-defense
//! Fireball (0/1/2 Invis), exact shootable Giant Arrow ray-caster, deploy-mask CC lure,
//! transitive 2-tile chain clusters + lightning rods, dual-threat ability dilemma,
//! and outer 10-tile Rocket Spear coverage.
use std::collections::{BTreeSet, VecDeque};
use std::f64::consts::{PI, TAU};

use clash_data::catalog::Catalog;

use crate::model::{Mode, Tile};

use super::topology::Topology;
use super::{angle_diff, dist, dist_sq, facing_radians, VisibleBuilding, VisibleScene, VILLAGE};

const INVIS_SPELL_RADIUS: f64 = 4.0;
const EQ_RADIUS: f64 = 4.7;
const CC_TRIGGER_RADIUS: f64 = 12.0;
const SWEEPER_HALF_ANGLE_RAD: f64 = 52.5 * PI / 180.0;
const FIRESPITTER_HALF_ANGLE_RAD: f64 = 75.0 * PI / 180.0;

/// True spatial cone for an Air Sweeper (`52.5°`, `1..=15`) or Firespitter (`75°`, `0..=16`).
#[derive(Clone, Debug)]
pub struct SweeperCone {
    pub building_index: usize,
    pub key: String,
    pub origin: (f64, f64),
    pub facing_rad: f64,
    pub half_angle_rad: f64,
    pub min_range: f64,
    pub max_range: f64,
    pub air_only: bool,
    pub covered_sectors: Vec<usize>,
}

impl SweeperCone {
    /// True iff `(x, y)` lies strictly within the cone's range ring and angular sector.
    #[inline]
    pub fn covers_point(&self, x: f64, y: f64) -> bool {
        let dx = x - self.origin.0;
        let dy = y - self.origin.1;
        let d_sq = dx * dx + dy * dy;
        if d_sq < self.min_range * self.min_range || d_sq > self.max_range * self.max_range {
            return false;
        }
        if d_sq < 1e-12 {
            return self.min_range <= 0.0;
        }
        let (sin_f, cos_f) = self.facing_rad.sin_cos();
        let dot = dx * cos_f + dy * sin_f;
        let cos_h = self.half_angle_rad.cos();
        if cos_h >= 0.0 {
            dot >= 0.0 && dot * dot + 1e-9 >= (cos_h * cos_h) * d_sq
        } else {
            dot >= 0.0 || dot * dot <= (cos_h * cos_h) * d_sq
        }
    }

    /// True iff this cone opposes motion in direction `(move_dx, move_dy)`.
    /// Air Sweepers oppose flights moving toward/across their nose (`angle >= 80°`);
    /// Firespitters deal heavy damage to any unit inside their cone regardless of heading.
    #[inline]
    pub fn opposes_direction(&self, move_dx: f64, move_dy: f64) -> bool {
        if !self.air_only {
            return true;
        }
        let len_sq = move_dx * move_dx + move_dy * move_dy;
        if len_sq < 1e-12 {
            return true;
        }
        let (sin_f, cos_f) = self.facing_rad.sin_cos();
        // cos(80°) ≈ 0.17364817766693041; angle >= 80° iff dot / len <= cos(80°).
        let dot = move_dx * cos_f + move_dy * sin_f;
        dot <= 0.17364817766693041 * len_sq.sqrt()
    }
}

/// Precomputed trig-free cone tester for tight inner loops.
#[derive(Clone, Copy)]
pub(crate) struct FastCone {
    pub building_index: usize,
    pub origin_x: f64,
    pub origin_y: f64,
    pub cos_f: f64,
    pub sin_f: f64,
    pub cos_h_sq: f64,
    pub min_r_sq: f64,
    pub max_r_sq: f64,
    pub air_only: bool,
}

impl FastCone {
    pub(crate) fn from_cone(c: &SweeperCone) -> Self {
        let (sin_f, cos_f) = c.facing_rad.sin_cos();
        let cos_h = c.half_angle_rad.cos().max(0.0);
        Self {
            building_index: c.building_index,
            origin_x: c.origin.0,
            origin_y: c.origin.1,
            cos_f,
            sin_f,
            cos_h_sq: cos_h * cos_h,
            min_r_sq: c.min_range * c.min_range,
            max_r_sq: c.max_range * c.max_range,
            air_only: c.air_only,
        }
    }

    #[inline]
    pub(crate) fn covers_point(&self, x: f64, y: f64) -> bool {
        let dx = x - self.origin_x;
        let dy = y - self.origin_y;
        let d_sq = dx * dx + dy * dy;
        if d_sq < self.min_r_sq || d_sq > self.max_r_sq {
            return false;
        }
        if d_sq < 1e-12 {
            return self.min_r_sq <= 0.0;
        }
        let dot = dx * self.cos_f + dy * self.sin_f;
        dot >= 0.0 && dot * dot + 1e-9 >= self.cos_h_sq * d_sq
    }

    #[inline]
    pub(crate) fn opposes_direction(&self, move_dx: f64, move_dy: f64) -> bool {
        if !self.air_only {
            return true;
        }
        let len_sq = move_dx * move_dx + move_dy * move_dy;
        if len_sq < 1e-12 {
            return true;
        }
        let dot = move_dx * self.cos_f + move_dy * self.sin_f;
        dot <= 0.17364817766693041 * len_sq.sqrt()
    }
}

/// Exact closest-defense Fireball candidate with minimal Invis masking (0, 1, or 2 Invis).
#[derive(Clone, Debug)]
pub struct FireballCandidate {
    pub target_index: usize,
    pub target_key: String,
    pub target_pos: (f64, f64),
    pub warden_pos: (f64, f64),
    pub invis_needed: u8,
    pub invis_centers: Vec<(f64, f64)>,
    pub eq_needed: u8,
    pub killed_buildings: Vec<usize>,
    pub killed_key_defenses: Vec<usize>,
    pub hits_cc: bool,
    pub hits_th: bool,
    pub warden_dps_exposure: f64,
    pub total_value: f64,
    pub net_score: f64,
}

/// Exact shootable Giant Arrow line from a legal exterior deploy tile through an outer anchor.
#[derive(Clone, Debug)]
pub struct GiantArrowRay {
    pub deploy_pos: (f64, f64),
    pub anchor_index: usize,
    pub anchor_key: String,
    pub dir: (f64, f64),
    pub hit_buildings: Vec<usize>,
    pub killed_buildings: Vec<usize>,
    pub ad_hits: usize,
    pub sweeper_hits: usize,
    pub spell_tower_hits: usize,
    pub key_hits: usize,
    pub total_value: f64,
}

/// Deploy-mask Clan Castle trigger reachability analysis.
#[derive(Clone, Debug)]
pub struct CcLureAnalysis {
    pub cc_index: usize,
    pub cc_pos: (f64, f64),
    pub closest_deploy_tile: Tile,
    pub min_deploy_dist: f64,
    pub trigger_radius: f64,
    pub directly_lureable: bool,
    pub min_lure_walk_dist: f64,
    pub covering_defense_count: usize,
    pub covering_dps: f64,
    pub fireball_killable: bool,
}

/// Connected component of visible buildings linked by `<= 1`-tile gaps (chainable).
#[derive(Clone, Debug)]
pub struct ChainCluster {
    pub buildings: Vec<usize>,
    pub defense_count: usize,
    pub key_defense_count: usize,
    pub total_value: f64,
    pub max_5_hop_value: f64,
}

/// High-DPS defensive threat cluster (radius 5.5) used for Eternal Tome dilemma evaluation.
#[derive(Clone, Debug)]
pub struct ThreatZone {
    pub center: (f64, f64),
    pub radius: f64,
    pub building_indices: Vec<usize>,
    pub total_dps: f64,
    pub total_value: f64,
}

/// Dual-threat Warden ability dilemma: strength of the 2nd non-overlapping threat zone.
#[derive(Clone, Debug)]
pub struct AbilityDilemma {
    pub primary: Option<ThreatZone>,
    pub secondary: Option<ThreatZone>,
    pub separation_dist: f64,
    pub second_zone_value: f64,
    pub dilemma_ratio: f64,
}

/// Precomputed polar index over exterior perimeter deploy tiles for O(1) sector lookups.
pub(crate) struct PerimeterPolar {
    center: (f64, f64),
    entries: Vec<(f64, f64, f64, f64)>, // (angle, dist_sq, px, py)
}

impl PerimeterPolar {
    pub(crate) fn build(topo: &Topology, center: (f64, f64)) -> Self {
        let mut entries = Vec::with_capacity(topo.perimeter_deploy_tiles.len());
        for &(tx, ty) in &topo.perimeter_deploy_tiles {
            let px = tx as f64 + 0.5;
            let py = ty as f64 + 0.5;
            let dx = px - center.0;
            let dy = py - center.1;
            entries.push((dy.atan2(dx), dx * dx + dy * dy, px, py));
        }
        Self { center, entries }
    }

    pub(crate) fn entry_for_angle(&self, target_angle: f64) -> (f64, f64) {
        if self.entries.is_empty() {
            return (
                (self.center.0 + 21.0 * target_angle.cos()).clamp(-2.5, 46.5),
                (self.center.1 + 21.0 * target_angle.sin()).clamp(-2.5, 46.5),
            );
        }
        let mut best_pos = (0.0, 0.0);
        let mut best_diff = f64::INFINITY;
        let mut best_dist_sq = f64::NEG_INFINITY;
        for &(ang, d_sq, px, py) in &self.entries {
            let diff = angle_diff(ang, target_angle);
            if diff + 1e-6 < best_diff || ((diff - best_diff).abs() <= 0.04 && d_sq > best_dist_sq)
            {
                best_diff = diff;
                best_dist_sq = d_sq;
                best_pos = (px, py);
            }
        }
        best_pos
    }
}

pub(crate) struct ThreatAnalysis {
    pub sweeper_cones: Vec<SweeperCone>,
    pub sweeper_covered_sectors: usize,
    pub air_blind_sectors: usize,
    pub fireball_candidates: Vec<FireballCandidate>,
    pub giant_arrow_rays: Vec<GiantArrowRay>,
    pub cc_lure: Option<CcLureAnalysis>,
    pub chain_clusters: Vec<ChainCluster>,
    pub key_chain_edge_count: usize,
    pub lightning_rod_indices: Vec<usize>,
    pub ability_dilemma: AbilityDilemma,
    pub outer_spear_coverage: f64,
    pub perimeter_polar: PerimeterPolar,
}

pub(crate) fn analyze(scene: &VisibleScene, topo: &Topology, catalog: &Catalog) -> ThreatAnalysis {
    let base_center = visible_base_center(scene);
    let perimeter_polar = PerimeterPolar::build(topo, base_center);
    let target_core = scene
        .buildings
        .iter()
        .find(|b| b.is_th)
        .map_or(base_center, |th| (th.cx, th.cy));

    let hero_patrols = hero_patrol_zones(scene);
    let (sweeper_cones, sweeper_covered_sectors, air_blind_sectors) =
        analyze_sweeper_cones(scene, &perimeter_polar, catalog, base_center, target_core);
    let fireball_candidates = analyze_fireball(scene, topo, &perimeter_polar, &hero_patrols);
    let giant_arrow_rays = analyze_giant_arrow(scene, topo);
    let cc_lure = analyze_cc_lure(scene, topo, &fireball_candidates);
    let (chain_clusters, key_chain_edge_count, lightning_rod_indices) = analyze_chains(scene);
    let ability_dilemma = analyze_ability_dilemma(scene, &hero_patrols);
    let outer_spear_coverage = analyze_outer_spear_coverage(scene, &sweeper_cones, base_center);

    ThreatAnalysis {
        sweeper_cones,
        sweeper_covered_sectors,
        air_blind_sectors,
        fireball_candidates,
        giant_arrow_rays,
        cc_lure,
        chain_clusters,
        key_chain_edge_count,
        lightning_rod_indices,
        ability_dilemma,
        outer_spear_coverage,
        perimeter_polar,
    }
}

pub(crate) fn visible_base_center(scene: &VisibleScene) -> (f64, f64) {
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut n = 0usize;
    for b in &scene.buildings {
        if b.is_banner {
            continue;
        }
        sx += b.cx;
        sy += b.cy;
        n += 1;
    }
    if n == 0 {
        (VILLAGE as f64 / 2.0, VILLAGE as f64 / 2.0)
    } else {
        (sx / n as f64, sy / n as f64)
    }
}

fn analyze_sweeper_cones(
    scene: &VisibleScene,
    polar: &PerimeterPolar,
    catalog: &Catalog,
    base_center: (f64, f64),
    target_core: (f64, f64),
) -> (Vec<SweeperCone>, usize, usize) {
    let sector_entries: Vec<(f64, f64)> = (0..16)
        .map(|s| polar.entry_for_angle(s as f64 * TAU / 16.0))
        .collect();

    let mut cones = Vec::new();
    let mut sweeper_sectors = [false; 16];
    let mut any_cone_sectors = [false; 16];

    for b in &scene.buildings {
        if b.key != "sweeper" && b.key != "firespitter" {
            continue;
        }
        let air_only = b.key == "sweeper";
        let facing_rad = facing_radians(b.mode, catalog);
        let half_angle_rad = if air_only {
            SWEEPER_HALF_ANGLE_RAD
        } else {
            FIRESPITTER_HALF_ANGLE_RAD
        };
        let mut cone = SweeperCone {
            building_index: b.index,
            key: b.key.clone(),
            origin: (b.cx, b.cy),
            facing_rad,
            half_angle_rad,
            min_range: b.min_range,
            max_range: b.range,
            air_only,
            covered_sectors: Vec::new(),
        };

        let fast = FastCone::from_cone(&cone);
        for (sector, &entry) in sector_entries.iter().enumerate() {
            let covered_center = ray_opposed_by_cone(&fast, entry, base_center);
            let covered_th = ray_opposed_by_cone(&fast, entry, target_core);
            if covered_center || covered_th {
                cone.covered_sectors.push(sector);
                any_cone_sectors[sector] = true;
                if air_only {
                    sweeper_sectors[sector] = true;
                }
            }
        }
        cones.push(cone);
    }

    let sweeper_covered = sweeper_sectors.iter().filter(|&&c| c).count();
    let air_blind = any_cone_sectors.iter().filter(|&&c| !c).count();
    (cones, sweeper_covered, air_blind)
}

fn ray_opposed_by_cone(cone: &FastCone, start: (f64, f64), end: (f64, f64)) -> bool {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    if !cone.opposes_direction(dx, dy) {
        return false;
    }
    let samples = 16;
    let mut hits = 0usize;
    for step in 1..=samples {
        let t = step as f64 / (samples + 1) as f64;
        let px = start.0 + dx * t;
        let py = start.1 + dy * t;
        if cone.covers_point(px, py) {
            hits += 1;
            if hits >= 2 {
                return true;
            }
        }
    }
    false
}

fn is_high_value_fireball_center(key: &str) -> bool {
    matches!(
        key,
        "mono"
            | "scatter"
            | "inferno"
            | "firespitter"
            | "revenge"
            | "cc"
            | "swt"
            | "xbow"
            | "mgt"
            | "mat"
            | "ric"
            | "ricochet"
            | "st"
            | "eagle"
            | "crafting"
            | "th"
    )
}

/// Penalty for Grand Warden drop-tile DPS exposure during Fireball walk-in.
/// Below Healer sustain (`<= 450 DPS`), exposure pays a mild linear cost; above
/// `450 DPS` it scales meaningfully without a `1.5` cap so lethal drop tiles
/// lose to survivable walk-in tiles.
fn warden_exposure_penalty(dps: f64) -> f64 {
    const HEALER_SUSTAIN_DPS: f64 = 450.0;
    if dps <= HEALER_SUSTAIN_DPS {
        dps / 1200.0
    } else {
        let excess = dps - HEALER_SUSTAIN_DPS;
        HEALER_SUSTAIN_DPS / 1200.0 + excess / 220.0
    }
}

#[derive(Clone, Copy)]
struct SplashBld {
    cx: f64,
    cy: f64,
    half_hit: f64,
    max_reach: f64,
    hp: f64,
    value_weight: f64,
    index: usize,
    is_key_defense: bool,
    is_storage: bool,
    is_cc: bool,
    is_th: bool,
    is_hv: bool,
}

#[derive(Clone, Copy)]
struct GroundDef {
    cx: f64,
    cy: f64,
    min_r_sq: f64,
    max_r_sq: f64,
    dps: f64,
}

struct FireballSplashSummary {
    eq_needed: u8,
    cluster_has_high_value: bool,
    total_value: f64,
}

fn evaluate_fireball_splash_summary(
    scene: &VisibleScene,
    splash_blds: &[SplashBld],
    target_cx: f64,
    target_cy: f64,
    in_splash: &mut Vec<(usize, bool)>,
) -> FireballSplashSummary {
    let fb_r_sq = scene.fireball_radius * scene.fireball_radius;
    let eq_r_sq = EQ_RADIUS * EQ_RADIUS;
    in_splash.clear();
    let mut cluster_has_high_value = false;
    for (si, b) in splash_blds.iter().enumerate() {
        let ax = (b.cx - target_cx).abs();
        let ay = (b.cy - target_cy).abs();
        if ax > b.max_reach || ay > b.max_reach {
            continue;
        }
        let ex = (ax - b.half_hit).max(0.0);
        let ey = (ay - b.half_hit).max(0.0);
        let ed_sq = ex * ex + ey * ey;
        if ed_sq <= fb_r_sq {
            cluster_has_high_value |= b.is_hv;
            in_splash.push((si, ed_sq <= eq_r_sq));
        }
    }

    let mut best_eq = 0u8;
    let mut best_adj = f64::NEG_INFINITY;
    let mut best_total = 0.0;

    for eq_count in 0u8..=2 {
        let mut total_value = 0.0;
        for &(si, in_eq) in in_splash.iter() {
            let b = &splash_blds[si];
            let mut dmg = scene.fireball_damage;
            if eq_count >= 1 && !b.is_storage && in_eq {
                dmg += b.hp * scene.eq_pct_first;
                if eq_count >= 2 {
                    dmg += b.hp * scene.eq_pct_second;
                }
            }
            if dmg >= b.hp - 1e-6 {
                total_value += b.value_weight;
            } else if b.is_key_defense {
                let frac = (dmg / b.hp).clamp(0.0, 1.0);
                if frac >= 0.5 {
                    total_value += 0.35 * frac * b.value_weight;
                }
            }
        }
        let adj = total_value - 0.55 * eq_count as f64;
        if adj > best_adj {
            best_adj = adj;
            best_eq = eq_count;
            best_total = total_value;
        }
    }

    FireballSplashSummary {
        eq_needed: best_eq,
        cluster_has_high_value,
        total_value: best_total,
    }
}

fn materialize_fireball_splash(
    scene: &VisibleScene,
    splash_blds: &[SplashBld],
    in_splash: &[(usize, bool)],
    best_eq: u8,
) -> (Vec<usize>, Vec<usize>, bool, bool) {
    let mut killed_buildings = Vec::new();
    let mut killed_key_defenses = Vec::new();
    let mut hits_cc = false;
    let mut hits_th = false;
    for &(si, in_eq) in in_splash {
        let b = &splash_blds[si];
        let mut dmg = scene.fireball_damage;
        if best_eq >= 1 && !b.is_storage && in_eq {
            dmg += b.hp * scene.eq_pct_first;
            if best_eq >= 2 {
                dmg += b.hp * scene.eq_pct_second;
            }
        }
        if dmg >= b.hp - 1e-6 {
            killed_buildings.push(b.index);
            if b.is_key_defense {
                killed_key_defenses.push(b.index);
            }
            hits_cc |= b.is_cc;
            hits_th |= b.is_th;
        } else if b.is_key_defense {
            hits_cc |= b.is_cc;
            hits_th |= b.is_th;
        }
    }
    (killed_buildings, killed_key_defenses, hits_cc, hits_th)
}

/// Visible defending hero patrol profile derived strictly from placed `banner`
/// buildings and visible `layout.setup.heroes` (never reads traps/Teslas/CC).
#[derive(Clone, Copy, Debug)]
pub(crate) struct HeroPatrolZone {
    pub cx: f64,
    pub cy: f64,
    pub radius: f64,
    pub dps: f64,
    pub value: f64,
}

pub(crate) fn hero_patrol_zones(scene: &VisibleScene) -> Vec<HeroPatrolZone> {
    let banners: Vec<&VisibleBuilding> = scene.buildings.iter().filter(|b| b.is_banner).collect();
    if banners.is_empty() {
        return Vec::new();
    }
    let scale = if scene.town_hall >= 18 {
        1.08
    } else if scene.town_hall >= 17 {
        1.0
    } else {
        0.92
    };
    let mut zones = Vec::with_capacity(banners.len());
    for (idx, b) in banners.into_iter().enumerate() {
        let hero_name = scene
            .defending_heroes
            .get(idx)
            .map(String::as_str)
            .unwrap_or("");
        let (dps, radius, value) = match hero_name {
            "Archer Queen" => (620.0 * scale, 9.5, 2.0),
            "Royal Champion" => (540.0 * scale, 9.0, 1.9),
            "Dragon Duke" => (520.0 * scale, 9.0, 2.0),
            "Minion Prince" => (490.0 * scale, 9.5, 1.8),
            "Barbarian King" => (470.0 * scale, 8.5, 1.8),
            "Grand Warden" => (320.0 * scale, 9.5, 1.6),
            _ => (460.0 * scale, 9.0, 1.6),
        };
        zones.push(HeroPatrolZone {
            cx: b.cx,
            cy: b.cy,
            radius,
            dps,
            value,
        });
    }
    zones
}

fn analyze_fireball(
    scene: &VisibleScene,
    topo: &Topology,
    polar: &PerimeterPolar,
    hero_patrols: &[HeroPatrolZone],
) -> Vec<FireballCandidate> {
    let defenses: Vec<&VisibleBuilding> = scene.buildings.iter().filter(|b| b.is_defense).collect();
    if defenses.is_empty() {
        return Vec::new();
    }

    // Compact L1-cache-friendly tables built once per base.
    let splash_blds: Vec<SplashBld> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner && b.hp > 0.0)
        .map(|b| SplashBld {
            cx: b.cx,
            cy: b.cy,
            half_hit: b.half_hit,
            max_reach: scene.fireball_radius + b.half_hit,
            hp: b.hp,
            value_weight: b.value_weight,
            index: b.index,
            is_key_defense: b.is_key_defense,
            is_storage: b.is_storage,
            is_cc: b.is_cc,
            is_th: b.is_th,
            is_hv: is_high_value_fireball_center(&b.key),
        })
        .collect();
    let ground_defs: Vec<GroundDef> = defenses
        .iter()
        .filter(|b| b.hits_ground && b.key != "eagle" && b.key != "sweeper")
        .map(|b| GroundDef {
            cx: b.cx,
            cy: b.cy,
            min_r_sq: b.min_range * b.min_range,
            max_r_sq: b.range * b.range,
            dps: b.dps,
        })
        .collect();

    // 36 polar-sampled exterior perimeter tiles (divisible by 4 for exact 90°
    // rotation symmetry) + nearest perimeter tile per target.
    let mut warden_spots: Vec<(f64, f64, f64)> = Vec::with_capacity(40);
    let perim_pts: Vec<(f64, f64)> = topo
        .perimeter_deploy_tiles
        .iter()
        .map(|&(tx, ty)| (tx as f64 + 0.5, ty as f64 + 0.5))
        .collect();
    for s in 0..36 {
        let pos = polar.entry_for_angle(s as f64 * TAU / 36.0);
        if !warden_spots
            .iter()
            .any(|&(px, py, _)| dist_sq((px, py), pos) < 0.25)
        {
            let exp = warden_exposure_at(&ground_defs, hero_patrols, pos);
            warden_spots.push((pos.0, pos.1, exp));
        }
    }

    // L1-cache-friendly contiguous defense coordinate table.
    let def_pts: Vec<(f64, f64, usize)> = defenses.iter().map(|d| (d.cx, d.cy, d.index)).collect();

    let mut raw_candidates: Vec<(FireballCandidate, bool)> = Vec::new();
    let mut closer: Vec<(f64, f64)> = Vec::with_capacity(14);
    let mut in_splash: Vec<(usize, bool)> = Vec::with_capacity(16);

    for &target in &defenses {
        let splash = evaluate_fireball_splash_summary(
            scene,
            &splash_blds,
            target.cx,
            target.cy,
            &mut in_splash,
        );
        if splash.total_value < 1.5 && defenses.len() > 4 {
            continue;
        }

        let nearest_entry = perim_pts
            .iter()
            .copied()
            .min_by(|&a, &b| {
                dist_sq(a, (target.cx, target.cy)).total_cmp(&dist_sq(b, (target.cx, target.cy)))
            })
            .map(|p| (p.0, p.1, f64::NAN));

        // Track both best overall choice AND best 0-invis choice so a slightly higher-net
        // 1-invis setup never hides a lethal 0-invis Fireball vulnerability.
        let mut best_choice: Option<((f64, f64), u8, Vec<(f64, f64)>, f64, f64)> = None;
        let mut best_zero_invis: Option<((f64, f64), Vec<(f64, f64)>, f64, f64)> = None;

        for (wx, wy, cached_exp) in nearest_entry
            .into_iter()
            .chain(warden_spots.iter().copied())
        {
            let wpos = (wx, wy);
            let best_invis = best_choice.as_ref().map_or(3u8, |c| c.1);
            let best_net = best_choice.as_ref().map_or(f64::NEG_INFINITY, |c| c.4);
            let need_zero_invis = best_zero_invis.is_none();
            if !need_zero_invis
                && splash.total_value - 0.50 * (splash.eq_needed as f64) <= best_net - 1e-6
            {
                break;
            }

            let d_target = dist((target.cx, target.cy), wpos);
            let walk_pen = 0.25 * (d_target - 10.0).max(0.0);
            let known_exp_pen = if cached_exp.is_nan() {
                0.0
            } else {
                warden_exposure_penalty(cached_exp)
            };
            if !need_zero_invis
                && splash.total_value - 0.50 * (splash.eq_needed as f64) - walk_pen - known_exp_pen
                    < best_net - 1e-6
            {
                continue;
            }
            let thresh_sq = (d_target + 0.12) * (d_target + 0.12);
            closer.clear();
            let mut too_many = false;
            for &(dx_pos, dy_pos, idx) in &def_pts {
                if idx == target.index {
                    continue;
                }
                if dist_sq((dx_pos, dy_pos), wpos) <= thresh_sq {
                    closer.push((dx_pos, dy_pos));
                    if closer.len() > 12 {
                        too_many = true;
                        break;
                    }
                }
            }
            if too_many {
                continue;
            }
            let min_possible_invis: u8 = if closer.is_empty() { 0 } else { 1 };
            let upper_bound = splash.total_value
                - 0.85 * (min_possible_invis as f64)
                - 0.50 * (splash.eq_needed as f64)
                - walk_pen;
            if upper_bound < best_net - 1e-6 {
                continue;
            }

            let invis_solution = if closer.is_empty() {
                Some(Vec::new())
            } else if let Some(c1) = find_one_invis_center(&closer, (target.cx, target.cy)) {
                Some(vec![c1])
            } else if best_invis <= 1
                && splash.total_value - 1.70 - 0.50 * (splash.eq_needed as f64) - walk_pen
                    < best_net - 1e-6
            {
                None
            } else {
                find_two_invis_centers(&closer, (target.cx, target.cy), wpos)
            };

            let Some(invis_centers) = invis_solution else {
                continue;
            };
            let invis_needed = invis_centers.len() as u8;
            let pre_exposure = splash.total_value
                - 0.85 * (invis_needed as f64)
                - 0.50 * (splash.eq_needed as f64)
                - walk_pen;
            if pre_exposure < best_net - 1e-6 && !(invis_needed == 0 && need_zero_invis) {
                continue;
            }
            let warden_dps_exposure = if cached_exp.is_nan() {
                warden_exposure_at(&ground_defs, hero_patrols, wpos)
            } else {
                cached_exp
            };
            let net_score = pre_exposure - warden_exposure_penalty(warden_dps_exposure);

            let replace = match &best_choice {
                None => true,
                Some(prev) => {
                    net_score > prev.4 + 1e-6
                        || ((net_score - prev.4).abs() <= 1e-6 && invis_needed < prev.1)
                }
            };
            if invis_needed == 0
                && best_zero_invis
                    .as_ref()
                    .is_none_or(|prev| net_score > prev.3 + 1e-6)
            {
                best_zero_invis =
                    Some((wpos, invis_centers.clone(), warden_dps_exposure, net_score));
            }
            if replace {
                best_choice = Some((
                    wpos,
                    invis_needed,
                    invis_centers,
                    warden_dps_exposure,
                    net_score,
                ));
            }
        }

        if let Some((wpos, invis_needed, invis_centers, warden_dps_exposure, net_score)) =
            best_choice
        {
            let (killed_buildings, killed_key_defenses, hits_cc, hits_th) =
                materialize_fireball_splash(scene, &splash_blds, &in_splash, splash.eq_needed);
            if invis_needed > 0 {
                if let Some((z_wpos, z_centers, z_exp, z_net)) = best_zero_invis {
                    raw_candidates.push((
                        FireballCandidate {
                            target_index: target.index,
                            target_key: target.key.clone(),
                            target_pos: (target.cx, target.cy),
                            warden_pos: z_wpos,
                            invis_needed: 0,
                            invis_centers: z_centers,
                            eq_needed: splash.eq_needed,
                            killed_buildings: killed_buildings.clone(),
                            killed_key_defenses: killed_key_defenses.clone(),
                            hits_cc,
                            hits_th,
                            warden_dps_exposure: z_exp,
                            total_value: splash.total_value,
                            net_score: z_net,
                        },
                        splash.cluster_has_high_value,
                    ));
                }
            }
            raw_candidates.push((
                FireballCandidate {
                    target_index: target.index,
                    target_key: target.key.clone(),
                    target_pos: (target.cx, target.cy),
                    warden_pos: wpos,
                    invis_needed,
                    invis_centers,
                    eq_needed: splash.eq_needed,
                    killed_buildings,
                    killed_key_defenses,
                    hits_cc,
                    hits_th,
                    warden_dps_exposure,
                    total_value: splash.total_value,
                    net_score,
                },
                splash.cluster_has_high_value,
            ));
        }
    }

    let has_hv_candidate = raw_candidates
        .iter()
        .any(|(c, _)| is_high_value_fireball_center(&c.target_key));
    let best_hv_splash = raw_candidates
        .iter()
        .filter(|(c, _)| is_high_value_fireball_center(&c.target_key))
        .map(|(c, _)| c.total_value)
        .fold(0.0_f64, f64::max);

    let mut candidates: Vec<FireballCandidate> = raw_candidates
        .into_iter()
        .filter(|(c, cluster_has_hv)| {
            if c.target_key != "bh" || !has_hv_candidate {
                return true;
            }
            // Do not let Builder's Huts hijack primary Fireball centers when a
            // high-value defense is in the cluster or within 10% splash value.
            !*cluster_has_hv && best_hv_splash < 0.90 * c.total_value
        })
        .map(|(c, _)| c)
        .collect();

    candidates.sort_by(|a, b| {
        b.net_score
            .total_cmp(&a.net_score)
            .then(b.total_value.total_cmp(&a.total_value))
            .then(a.invis_needed.cmp(&b.invis_needed))
            .then(a.target_index.cmp(&b.target_index))
    });
    let top_zero_invis = candidates
        .iter()
        .filter(|c| c.invis_needed == 0)
        .max_by(|a, b| {
            a.total_value
                .total_cmp(&b.total_value)
                .then(a.net_score.total_cmp(&b.net_score))
        })
        .cloned();
    candidates.truncate(12);
    if let Some(z0) = top_zero_invis {
        if !candidates
            .iter()
            .any(|c| c.invis_needed == 0 && c.total_value >= z0.total_value - 1e-6)
        {
            if candidates.len() >= 12 {
                candidates.pop();
            }
            candidates.push(z0);
        }
    }
    candidates
}

fn warden_exposure_at(
    ground_defs: &[GroundDef],
    hero_patrols: &[HeroPatrolZone],
    wpos: (f64, f64),
) -> f64 {
    // Fireball Warden walk-ins run ground mode with Healers, so count ground-capable
    // defensive DPS (capturing Ricochet Cannons / Ground X-Bows + defending hero patrols
    // while ignoring ADs).
    let mut ground_dps = 0.0;
    for b in ground_defs {
        let d_sq = dist_sq((b.cx, b.cy), wpos);
        if d_sq <= b.max_r_sq && d_sq >= b.min_r_sq {
            ground_dps += b.dps;
        }
    }
    for h in hero_patrols {
        let d_sq = dist_sq((h.cx, h.cy), wpos);
        if d_sq <= h.radius * h.radius {
            ground_dps += h.dps * 0.75;
        }
    }
    ground_dps
}

/// Exact geometric check: can one attacker Invisibility Spell (`r = 4.0`, building centers)
/// cover every point in `points` while keeping `target` strictly outside (`> 4.25`)?
fn find_one_invis_center(points: &[(f64, f64)], target: (f64, f64)) -> Option<(f64, f64)> {
    const COVER_R: f64 = INVIS_SPELL_RADIUS - 0.1; // 3.9
    const COVER_R_SQ: f64 = COVER_R * COVER_R;
    const EXCLUDE_R_SQ: f64 = (INVIS_SPELL_RADIUS + 0.25) * (INVIS_SPELL_RADIUS + 0.25);
    const MAX_DIAM_SQ: f64 = (2.0 * COVER_R) * (2.0 * COVER_R);

    if points.is_empty() {
        return None;
    }

    let valid = |c: (f64, f64)| -> bool {
        if dist_sq(c, target) < EXCLUDE_R_SQ {
            return false;
        }
        points.iter().all(|&p| dist_sq(c, p) <= COVER_R_SQ)
    };

    // Quick squared-diameter prune.
    let mut far_a = points[0];
    let mut far_b = points[0];
    let mut max_d_sq = 0.0;
    for i in 0..points.len() {
        for j in (i + 1)..points.len() {
            let d_sq = dist_sq(points[i], points[j]);
            if d_sq > max_d_sq {
                max_d_sq = d_sq;
                far_a = points[i];
                far_b = points[j];
            }
        }
    }
    if max_d_sq > MAX_DIAM_SQ {
        return None;
    }

    // 1. Centroid pushed away from target up to remaining cover slack.
    let (mut cx, mut cy) = (0.0, 0.0);
    for &(px, py) in points {
        cx += px;
        cy += py;
    }
    let inv_n = 1.0 / points.len() as f64;
    cx *= inv_n;
    cy *= inv_n;
    if valid((cx, cy)) {
        return Some((cx, cy));
    }
    let max_from_c_sq = points
        .iter()
        .map(|&p| dist_sq(p, (cx, cy)))
        .fold(0.0_f64, f64::max);
    let slack = (COVER_R - max_from_c_sq.sqrt()).max(0.0);
    let away_x = cx - target.0;
    let away_y = cy - target.1;
    let away_len_sq = away_x * away_x + away_y * away_y;
    if away_len_sq > 1e-12 && slack > 0.0 {
        let inv = slack / away_len_sq.sqrt();
        let cand = (cx + away_x * inv, cy + away_y * inv);
        if valid(cand) {
            return Some(cand);
        }
    }

    // 2. Single-point or vertex-shifted circles away from target.
    for &(px, py) in points {
        let vx = px - target.0;
        let vy = py - target.1;
        let vl_sq = vx * vx + vy * vy;
        if vl_sq > 1e-12 {
            let inv = (COVER_R - 0.1) / vl_sq.sqrt();
            let cand = (px + vx * inv, py + vy * inv);
            if valid(cand) {
                return Some(cand);
            }
        }
    }

    // 3. Farthest-pair midpoint shifted perpendicularly away from target.
    if max_d_sq > 1e-12 {
        let mx = 0.5 * (far_a.0 + far_b.0);
        let my = 0.5 * (far_a.1 + far_b.1);
        if valid((mx, my)) {
            return Some((mx, my));
        }
        let max_d = max_d_sq.sqrt();
        let h = (COVER_R_SQ - 0.25 * max_d_sq).max(0.0).sqrt();
        let nx = -(far_b.1 - far_a.1) / max_d;
        let ny = (far_b.0 - far_a.0) / max_d;
        for sign in [-1.0, 1.0] {
            let cand = (mx + sign * h * nx, my + sign * h * ny);
            if valid(cand) {
                return Some(cand);
            }
        }
    }

    None
}

fn find_two_invis_centers(
    points: &[(f64, f64)],
    target: (f64, f64),
    warden: (f64, f64),
) -> Option<Vec<(f64, f64)>> {
    let n = points.len();
    if !(2..=12).contains(&n) {
        return None;
    }

    // Partition attempt A: 2-means seeded by farthest pair (stack buffers, zero allocations).
    let mut far_a = points[0];
    let mut far_b = points[1];
    let mut max_d_sq = -1.0;
    for i in 0..n {
        for j in (i + 1)..n {
            let d_sq = dist_sq(points[i], points[j]);
            if d_sq > max_d_sq {
                max_d_sq = d_sq;
                far_a = points[i];
                far_b = points[j];
            }
        }
    }
    let mut g1 = [(0.0, 0.0); 12];
    let mut g2 = [(0.0, 0.0); 12];
    let mut n1 = 0usize;
    let mut n2 = 0usize;
    for &p in points {
        if dist_sq(p, far_a) <= dist_sq(p, far_b) {
            g1[n1] = p;
            n1 += 1;
        } else {
            g2[n2] = p;
            n2 += 1;
        }
    }
    if n1 > 0 && n2 > 0 {
        if let (Some(c1), Some(c2)) = (
            find_one_invis_center(&g1[..n1], target),
            find_one_invis_center(&g2[..n2], target),
        ) {
            return Some(vec![c1, c2]);
        }
    }

    // Partition attempt B: sort by perpendicular projection to (target - warden) — zero atan2.
    let perp_x = -(target.1 - warden.1);
    let perp_y = target.0 - warden.0;
    let mut by_proj = [(0.0_f64, (0.0_f64, 0.0_f64)); 12];
    for (slot, &p) in by_proj[..n].iter_mut().zip(points.iter()) {
        let key = (p.0 - warden.0) * perp_x + (p.1 - warden.1) * perp_y;
        *slot = (key, p);
    }
    by_proj[..n].sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sorted = [(0.0_f64, 0.0_f64); 12];
    for i in 0..n {
        sorted[i] = by_proj[i].1;
    }
    for split in 1..n {
        if let (Some(c1), Some(c2)) = (
            find_one_invis_center(&sorted[..split], target),
            find_one_invis_center(&sorted[split..n], target),
        ) {
            return Some(vec![c1, c2]);
        }
    }
    None
}

struct ArrowScore {
    deploy_pos: (f64, f64),
    anchor_index: usize,
    dir: (f64, f64),
    ad_hits: usize,
    sweeper_hits: usize,
    air_hits: usize,
    total_value: f64,
}

#[derive(Clone, Copy)]
struct MiniArrowBld {
    cx: f64,
    cy: f64,
    half_hit: f64,
    hit_r: f64,
    hp: f64,
    value_weight: f64,
    index: usize,
    kind: u8, // 0=other, 1=key, 2=st, 3=sweeper, 4=ad
    wall_depth: u8,
}

fn analyze_giant_arrow(scene: &VisibleScene, topo: &Topology) -> Vec<GiantArrowRay> {
    let countable: Vec<MiniArrowBld> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner)
        .map(|b| {
            let kind = match b.key.as_str() {
                "ad" => 4,
                "sweeper" => 3,
                "st" => 2,
                _ if b.is_key_defense => 1,
                _ => 0,
            };
            MiniArrowBld {
                cx: b.cx,
                cy: b.cy,
                half_hit: b.half_hit,
                hit_r: b.half_hit + scene.arrow_radius,
                hp: b.hp,
                value_weight: b.value_weight,
                index: b.index,
                kind,
                wall_depth: b.wall_depth,
            }
        })
        .collect();
    if countable.is_empty() {
        return Vec::new();
    }

    let mut raw: Vec<ArrowScore> = Vec::with_capacity(topo.perimeter_deploy_tiles.len() / 2 + 128);

    // Every exterior frontier tile matters. Skipping alternating entries
    // made the audit depend on the order of unrelated perimeter segments.
    for &(tx, ty) in &topo.perimeter_deploy_tiles {
        let qpos = (tx as f64 + 0.5, ty as f64 + 0.5);
        if let Some(anchor) = nearest_mini_building(&countable, qpos) {
            if let Some(score) = score_giant_arrow_ray(scene, &countable, qpos, anchor) {
                raw.push(score);
            }
        }
    }

    // Pass 2: targeted precision backward-casting from AD/Sweeper/Spell Tower targets
    // through outer anchor buildings (`wall_depth == 0`) to the exterior deploy frontier,
    // strictly verifying the anchor IS Queen's nearest building from that deploy point.
    let mut outer_anchors: Vec<MiniArrowBld> = Vec::with_capacity(countable.len() / 2);
    let mut inner_blds: Vec<MiniArrowBld> = Vec::with_capacity(countable.len() / 2);
    let mut high_targets: Vec<MiniArrowBld> = Vec::with_capacity(16);
    for &b in &countable {
        if b.wall_depth == 0 {
            outer_anchors.push(b);
        } else {
            inner_blds.push(b);
        }
        if b.kind >= 2 {
            high_targets.push(b);
        }
    }

    for &target in &high_targets {
        for &anchor in &outer_anchors {
            if anchor.index == target.index {
                continue;
            }
            let bx = anchor.cx - target.cx;
            let by = anchor.cy - target.cy;
            let blen_sq = bx * bx + by * by;
            if blen_sq < 2.25 {
                continue;
            }
            let inv = 1.0 / blen_sq.sqrt();
            let ux = bx * inv;
            let uy = by * inv;
            for step in 2..=34 {
                let d = step as f64 * 0.5;
                let qx = anchor.cx + ux * d;
                let qy = anchor.cy + uy * d;
                let tx = qx.floor() as i32;
                let ty = qy.floor() as i32;
                if topo.is_exterior_deployable(tx, ty) {
                    if is_nearest_mini_building(&outer_anchors, &inner_blds, (qx, qy), anchor) {
                        if let Some(score) =
                            score_giant_arrow_ray(scene, &countable, (qx, qy), anchor)
                        {
                            raw.push(score);
                        }
                    }
                    break;
                }
            }
        }
    }

    raw.sort_by(|a, b| {
        b.total_value
            .total_cmp(&a.total_value)
            .then(b.ad_hits.cmp(&a.ad_hits))
            .then(b.sweeper_hits.cmp(&a.sweeper_hits))
            .then(a.anchor_index.cmp(&b.anchor_index))
    });

    // Materialize full `GiantArrowRay` structs ONLY for the top deduplicated candidates.
    let mut seen_signatures: BTreeSet<Vec<usize>> = BTreeSet::new();
    let mut kept = Vec::with_capacity(14);
    // Keep witnesses for both audit maxima even if their total score is
    // below the tactical shortlist. Changing damage must not hide a line.
    let mut max_ad = 0;
    let mut max_air = 0;
    for cand in raw {
        if kept.len() >= 12 && cand.ad_hits <= max_ad && cand.air_hits <= max_air {
            continue;
        }
        if cand.total_value < 0.5 {
            break;
        }
        let ray = materialize_giant_arrow_ray(scene, &countable, &cand);
        let sig: Vec<usize> = ray
            .hit_buildings
            .iter()
            .copied()
            .filter(|&bi| {
                let k = scene.buildings[bi].key.as_str();
                matches!(k, "ad" | "sweeper" | "st") || scene.buildings[bi].is_key_defense
            })
            .collect();
        let dedup_key = if sig.is_empty() {
            vec![ray.anchor_index]
        } else {
            sig
        };
        if seen_signatures.insert(dedup_key) {
            max_ad = max_ad.max(cand.ad_hits);
            max_air = max_air.max(cand.air_hits);
            kept.push(ray);
        }
    }
    kept
}

#[inline]
fn is_nearest_mini_building(
    outer: &[MiniArrowBld],
    inner: &[MiniArrowBld],
    pos: (f64, f64),
    anchor: MiniArrowBld,
) -> bool {
    let aex = ((anchor.cx - pos.0).abs() - anchor.half_hit).max(0.0);
    let aey = ((anchor.cy - pos.1).abs() - anchor.half_hit).max(0.0);
    let anchor_edge_sq = aex * aex + aey * aey;
    let anchor_center_sq = dist_sq((anchor.cx, anchor.cy), pos);
    for slice in [outer, inner] {
        for &b in slice {
            if b.index == anchor.index {
                continue;
            }
            let ex = ((b.cx - pos.0).abs() - b.half_hit).max(0.0);
            let ey = ((b.cy - pos.1).abs() - b.half_hit).max(0.0);
            let ed_sq = ex * ex + ey * ey;
            if ed_sq + 1e-9 < anchor_edge_sq {
                return false;
            }
            if (ed_sq - anchor_edge_sq).abs() <= 1e-9
                && dist_sq((b.cx, b.cy), pos) < anchor_center_sq
            {
                return false;
            }
        }
    }
    true
}

fn nearest_mini_building(buildings: &[MiniArrowBld], pos: (f64, f64)) -> Option<MiniArrowBld> {
    let mut best: Option<MiniArrowBld> = None;
    let mut best_edge_sq = f64::INFINITY;
    let mut best_center_sq = f64::INFINITY;
    for &b in buildings {
        let ex = ((b.cx - pos.0).abs() - b.half_hit).max(0.0);
        let ey = ((b.cy - pos.1).abs() - b.half_hit).max(0.0);
        let ed_sq = ex * ex + ey * ey;
        if ed_sq > best_edge_sq + 1e-6 {
            continue;
        }
        let cd_sq = dist_sq((b.cx, b.cy), pos);
        if best.is_none()
            || ed_sq + 1e-9 < best_edge_sq
            || ((ed_sq - best_edge_sq).abs() <= 1e-9 && cd_sq < best_center_sq)
        {
            best = Some(b);
            best_edge_sq = ed_sq;
            best_center_sq = cd_sq;
        }
    }
    best
}

fn score_giant_arrow_ray(
    scene: &VisibleScene,
    countable: &[MiniArrowBld],
    qpos: (f64, f64),
    anchor: MiniArrowBld,
) -> Option<ArrowScore> {
    let dx = anchor.cx - qpos.0;
    let dy = anchor.cy - qpos.1;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-12 {
        return None;
    }
    let inv = 1.0 / len_sq.sqrt();
    let ux = dx * inv;
    let uy = dy * inv;

    let mut ad_hits = 0usize;
    let mut sweeper_hits = 0usize;
    let mut tower_hits = 0usize;
    let mut total_value = 0.0;
    let mut any_hit = false;

    for &b in countable {
        let rx = b.cx - qpos.0;
        let ry = b.cy - qpos.1;
        let along = rx * ux + ry * uy;
        if along <= 0.0 {
            continue;
        }
        if (rx * uy - ry * ux).abs() > b.hit_r {
            continue;
        }
        any_hit = true;
        match b.kind {
            4 => {
                ad_hits += 1;
                let killed = b.hp > 0.0
                    && super::air_opening::arrow_damage(scene.arrow_damage, true) >= b.hp - 1e-6;
                total_value += if killed { 2.5 } else { 1.5 };
            }
            3 => {
                sweeper_hits += 1;
                let killed = b.hp > 0.0 && scene.arrow_damage >= b.hp - 1e-6;
                total_value += if killed { 1.8 } else { 1.0 };
            }
            2 => {
                tower_hits += 1;
                total_value += 1.4;
            }
            1 => {
                let killed = b.hp > 0.0 && scene.arrow_damage >= b.hp - 1e-6;
                total_value += if killed {
                    b.value_weight
                } else {
                    0.40 * b.value_weight
                };
            }
            _ => {
                total_value += 0.05;
            }
        }
    }

    any_hit.then_some(ArrowScore {
        deploy_pos: qpos,
        anchor_index: anchor.index,
        dir: (ux, uy),
        ad_hits,
        sweeper_hits,
        air_hits: ad_hits + sweeper_hits + tower_hits,
        total_value,
    })
}

fn materialize_giant_arrow_ray(
    scene: &VisibleScene,
    countable: &[MiniArrowBld],
    score: &ArrowScore,
) -> GiantArrowRay {
    let qpos = score.deploy_pos;
    let (ux, uy) = score.dir;
    let mut hit_buildings = Vec::new();
    let mut killed_buildings = Vec::new();
    let mut ad_hits = 0usize;
    let mut sweeper_hits = 0usize;
    let mut spell_tower_hits = 0usize;
    let mut key_hits = 0usize;

    for &b in countable {
        let rx = b.cx - qpos.0;
        let ry = b.cy - qpos.1;
        let along = rx * ux + ry * uy;
        if along <= 0.0 {
            continue;
        }
        let perp = (rx * uy - ry * ux).abs();
        if perp > b.half_hit + scene.arrow_radius {
            continue;
        }
        hit_buildings.push(b.index);
        let dmg = super::air_opening::arrow_damage(scene.arrow_damage, b.kind == 4);
        if b.hp > 0.0 && dmg >= b.hp - 1e-6 {
            killed_buildings.push(b.index);
        }
        match b.kind {
            4 => {
                ad_hits += 1;
                key_hits += 1;
            }
            3 => {
                sweeper_hits += 1;
                key_hits += 1;
            }
            2 => {
                spell_tower_hits += 1;
                key_hits += 1;
            }
            1 => {
                key_hits += 1;
            }
            _ => {}
        }
    }

    GiantArrowRay {
        deploy_pos: qpos,
        anchor_index: score.anchor_index,
        anchor_key: scene.buildings[score.anchor_index].key.clone(),
        dir: score.dir,
        hit_buildings,
        killed_buildings,
        ad_hits,
        sweeper_hits,
        spell_tower_hits,
        key_hits,
        total_value: score.total_value,
    }
}

fn analyze_cc_lure(
    scene: &VisibleScene,
    topo: &Topology,
    fireball_candidates: &[FireballCandidate],
) -> Option<CcLureAnalysis> {
    let cc = scene.buildings.iter().find(|b| b.is_cc)?;
    let mut closest_tile = (0, 0);
    let mut min_dist_sq = f64::INFINITY;

    for &(tx, ty) in topo
        .perimeter_deploy_tiles
        .iter()
        .chain(topo.hole_tiles.iter())
    {
        let d_sq = dist_sq((tx as f64 + 0.5, ty as f64 + 0.5), (cc.cx, cc.cy));
        if d_sq < min_dist_sq {
            min_dist_sq = d_sq;
            closest_tile = (tx, ty);
        }
    }
    if !min_dist_sq.is_finite() {
        return None;
    }
    let min_dist = min_dist_sq.sqrt();

    let deploy_pt = (closest_tile.0 as f64 + 0.5, closest_tile.1 as f64 + 0.5);
    let mut covering_defense_count = 0usize;
    let mut covering_dps = 0.0;
    for b in &scene.buildings {
        if !b.is_defense || b.key == "eagle" || b.key == "sweeper" {
            continue;
        }
        let d_sq = dist_sq((b.cx, b.cy), deploy_pt);
        if d_sq <= b.range * b.range && d_sq >= b.min_range * b.min_range {
            covering_defense_count += 1;
            covering_dps += b.dps;
        }
    }

    let fireball_killable = fireball_candidates
        .iter()
        .any(|c| c.hits_cc && c.killed_buildings.contains(&cc.index));

    Some(CcLureAnalysis {
        cc_index: cc.index,
        cc_pos: (cc.cx, cc.cy),
        closest_deploy_tile: closest_tile,
        min_deploy_dist: min_dist,
        trigger_radius: CC_TRIGGER_RADIUS,
        directly_lureable: min_dist <= CC_TRIGGER_RADIUS,
        min_lure_walk_dist: (min_dist - CC_TRIGGER_RADIUS).max(0.0),
        covering_defense_count,
        covering_dps,
        fireball_killable,
    })
}

fn analyze_chains(scene: &VisibleScene) -> (Vec<ChainCluster>, usize, Vec<usize>) {
    let n = scene.buildings.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        if scene.buildings[i].is_banner {
            continue;
        }
        for j in (i + 1)..n {
            if scene.buildings[j].is_banner {
                continue;
            }
            if scene.buildings[i].tile_gap(&scene.buildings[j]) <= 1 {
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }

    let mut visited = vec![false; n];
    let mut comp_id = vec![usize::MAX; n];
    let mut clusters = Vec::new();
    let mut comp_key_counts = Vec::new();

    for start in 0..n {
        if visited[start] || scene.buildings[start].is_banner {
            continue;
        }
        let mut nodes = Vec::new();
        let mut q = VecDeque::from([start]);
        visited[start] = true;
        let cid = comp_key_counts.len();
        while let Some(u) = q.pop_front() {
            comp_id[u] = cid;
            nodes.push(u);
            for &v in &adj[u] {
                if !visited[v] {
                    visited[v] = true;
                    q.push_back(v);
                }
            }
        }
        nodes.sort_unstable();
        let key_defense_count = nodes
            .iter()
            .filter(|&&i| scene.buildings[i].is_key_defense)
            .count();
        comp_key_counts.push(key_defense_count);

        if nodes.len() < 2 {
            continue;
        }
        let defense_count = nodes
            .iter()
            .filter(|&&i| scene.buildings[i].is_defense)
            .count();
        let total_value: f64 = nodes.iter().map(|&i| scene.buildings[i].value_weight).sum();
        let max_5_hop_value = best_5_hop_edrag_value(scene, &adj, &nodes);

        clusters.push(ChainCluster {
            buildings: nodes,
            defense_count,
            key_defense_count,
            total_value,
            max_5_hop_value,
        });
    }

    let mut key_chain_edge_count = 0usize;
    for u in 0..n {
        if comp_id[u] == usize::MAX || comp_key_counts[comp_id[u]] < 2 {
            continue;
        }
        for &v in &adj[u] {
            if v <= u {
                continue;
            }
            if scene.buildings[u].is_key_defense || scene.buildings[v].is_key_defense {
                key_chain_edge_count += 1;
            }
        }
    }

    let mut lightning_rod_indices = Vec::new();
    for b in &scene.buildings {
        if !b.is_storage || comp_id[b.index] == usize::MAX {
            continue;
        }
        if comp_key_counts[comp_id[b.index]] != 1 {
            continue;
        }
        let protects_air_key = adj[b.index].iter().any(|&nbr| {
            matches!(
                scene.buildings[nbr].key.as_str(),
                "ad" | "sweeper" | "inferno" | "scatter" | "mono" | "firespitter"
            )
        });
        if protects_air_key {
            lightning_rod_indices.push(b.index);
        }
    }

    clusters.sort_by(|a, b| {
        b.max_5_hop_value
            .total_cmp(&a.max_5_hop_value)
            .then(b.key_defense_count.cmp(&a.key_defense_count))
            .then(b.buildings.len().cmp(&a.buildings.len()))
    });

    (clusters, key_chain_edge_count, lightning_rod_indices)
}

fn best_5_hop_edrag_value(scene: &VisibleScene, adj: &[Vec<usize>], nodes: &[usize]) -> f64 {
    let mut best = 0.0_f64;
    for &start in nodes {
        let mut cur = start;
        let mut seen = [usize::MAX; 5];
        seen[0] = start;
        let mut val = scene.buildings[start].value_weight;
        let mut mult = 1.0;

        for hop in 1..5 {
            mult *= 0.8;
            let mut next_node = None;
            let mut best_hp = -1.0;
            let mut best_dist_sq = f64::INFINITY;
            for &nbr in &adj[cur] {
                if seen[..hop].contains(&nbr) {
                    continue;
                }
                let hp = scene.buildings[nbr].hp;
                let d_sq = scene.buildings[cur].center_dist_sq(&scene.buildings[nbr]);
                if hp > best_hp + 1e-6 || ((hp - best_hp).abs() <= 1e-6 && d_sq < best_dist_sq) {
                    best_hp = hp;
                    best_dist_sq = d_sq;
                    next_node = Some(nbr);
                }
            }
            let Some(next) = next_node else {
                break;
            };
            seen[hop] = next;
            val += scene.buildings[next].value_weight * mult;
            cur = next;
        }
        best = best.max(val);
    }
    best
}

fn analyze_ability_dilemma(
    scene: &VisibleScene,
    hero_patrols: &[HeroPatrolZone],
) -> AbilityDilemma {
    const ZONE_RADIUS: f64 = 5.5;
    const ZONE_R_SQ: f64 = ZONE_RADIUS * ZONE_RADIUS;
    const MIN_SEP_SQ: f64 = 9.0 * 9.0;
    const BH_REPAIR_R_SQ: f64 = 6.5 * 6.5;
    const HERO_ZONE_R_SQ: f64 = 7.5 * 7.5;

    #[derive(Clone, Copy)]
    struct DilemmaBld {
        cx: f64,
        cy: f64,
        dps: f64,
        value_weight: f64,
        index: usize,
        is_anchor: bool,
        is_th: bool,
        st_kind: u8, // 0=none, 1=rage, 2=invis/poison
    }

    let mut def_or_th: Vec<DilemmaBld> = Vec::with_capacity(64);
    let mut armed_bhs: Vec<(f64, f64)> = Vec::with_capacity(6);
    for b in &scene.buildings {
        if !b.is_defense && !b.is_th {
            continue;
        }
        let st_kind = if b.key == "st" {
            match b.mode {
                Some(Mode::Rage) => 1,
                Some(Mode::Invis | Mode::Poison) => 2,
                _ => 0,
            }
        } else {
            0
        };
        if b.key == "bh" && b.is_defense {
            armed_bhs.push((b.cx, b.cy));
        }
        def_or_th.push(DilemmaBld {
            cx: b.cx,
            cy: b.cy,
            dps: b.dps,
            value_weight: b.value_weight,
            index: b.index,
            is_anchor: b.is_key_defense || b.is_th,
            is_th: b.is_th,
            st_kind,
        });
    }

    let (g_dps, g_val) = if scene.town_hall >= 18 {
        match scene.guardian.as_deref() {
            Some("Smasher") => (420.0, 2.2),
            Some("Logger") => (390.0, 2.0),
            _ => (450.0, 2.3),
        }
    } else {
        (0.0, 0.0)
    };

    // Zero-allocation scalar scoring across candidate anchors.
    let mut scored: Vec<((f64, f64), f64, f64)> = Vec::with_capacity(32);
    for anchor in &def_or_th {
        if !anchor.is_anchor {
            continue;
        }
        let mut total_dps = 0.0;
        let mut total_value = 0.0;
        let mut has_rage_st = false;
        let mut has_invis_or_poison_st = false;
        let mut has_th = false;
        for b in &def_or_th {
            if dist_sq((b.cx, b.cy), (anchor.cx, anchor.cy)) <= ZONE_R_SQ {
                total_dps += b.dps;
                total_value += b.value_weight;
                has_th |= b.is_th;
                if b.st_kind == 1 {
                    has_rage_st = true;
                } else if b.st_kind == 2 {
                    has_invis_or_poison_st = true;
                }
            }
        }
        if has_rage_st {
            total_dps *= 1.32;
            total_value *= 1.24;
        } else if has_invis_or_poison_st {
            total_value *= 1.18;
        }
        let nearby_bhs = armed_bhs
            .iter()
            .filter(|&&(bx, by)| dist_sq((bx, by), (anchor.cx, anchor.cy)) <= BH_REPAIR_R_SQ)
            .count()
            .min(3);
        if nearby_bhs > 0 {
            total_value *= 1.0 + 0.08 * nearby_bhs as f64;
        }
        for h in hero_patrols {
            if dist_sq((h.cx, h.cy), (anchor.cx, anchor.cy)) <= HERO_ZONE_R_SQ {
                total_dps += h.dps * 0.65;
                total_value += h.value * 0.70;
            }
        }
        if has_th && scene.town_hall >= 18 {
            total_dps += g_dps;
            total_value += g_val;
        }
        scored.push(((anchor.cx, anchor.cy), total_dps, total_value));
    }

    scored.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.1.total_cmp(&a.1)));

    let Some(&(p_center, p_dps, p_val)) = scored.first() else {
        return AbilityDilemma {
            primary: None,
            secondary: None,
            separation_dist: 0.0,
            second_zone_value: 0.0,
            dilemma_ratio: 0.0,
        };
    };

    let build_zone = |center: (f64, f64), total_dps: f64, total_value: f64| -> ThreatZone {
        let building_indices: Vec<usize> = def_or_th
            .iter()
            .filter(|b| dist_sq((b.cx, b.cy), center) <= ZONE_R_SQ)
            .map(|b| b.index)
            .collect();
        ThreatZone {
            center,
            radius: ZONE_RADIUS,
            building_indices,
            total_dps,
            total_value,
        }
    };

    let primary = build_zone(p_center, p_dps, p_val);
    let secondary = scored
        .iter()
        .skip(1)
        .find(|&&(c, _, _)| dist_sq(c, primary.center) > MIN_SEP_SQ)
        .map(|&(c, dps, val)| build_zone(c, dps, val));

    match secondary {
        Some(sec) => {
            let separation_dist = dist(sec.center, primary.center);
            let second_zone_value = sec.total_value;
            let dilemma_ratio = (sec.total_value / primary.total_value.max(1e-6)).min(1.0);
            AbilityDilemma {
                primary: Some(primary),
                secondary: Some(sec),
                separation_dist,
                second_zone_value,
                dilemma_ratio,
            }
        }
        None => AbilityDilemma {
            primary: Some(primary),
            secondary: None,
            separation_dist: 0.0,
            second_zone_value: 0.0,
            dilemma_ratio: 0.0,
        },
    }
}

fn analyze_outer_spear_coverage(
    scene: &VisibleScene,
    sweeper_cones: &[SweeperCone],
    base_center: (f64, f64),
) -> f64 {
    let outer_defenses: Vec<&VisibleBuilding> = scene
        .buildings
        .iter()
        .filter(|b| b.is_defense && b.wall_depth <= 1 && b.key != "sweeper")
        .collect();
    if outer_defenses.is_empty() {
        return 0.0;
    }

    let long_range_ground: Vec<&VisibleBuilding> = scene
        .buildings
        .iter()
        .filter(|b| {
            b.is_defense
                && b.hits_ground
                && b.range >= 11.0
                && b.key != "eagle"
                && !(b.key == "mgt" && b.mode == Some(Mode::Short))
        })
        .collect();

    let mut covered = 0usize;
    for &d in &outer_defenses {
        let mut vx = d.cx - base_center.0;
        let mut vy = d.cy - base_center.1;
        let vlen_sq = vx * vx + vy * vy;
        if vlen_sq < 1e-12 {
            vx = 1.0;
            vy = 0.0;
        } else {
            let inv = 1.0 / vlen_sq.sqrt();
            vx *= inv;
            vy *= inv;
        }
        let sx = (d.cx + 9.5 * vx).clamp(-2.5, 46.5);
        let sy = (d.cy + 9.5 * vy).clamp(-2.5, 46.5);

        let is_covered = long_range_ground.iter().any(|&g| {
            if g.key == "firespitter" {
                sweeper_cones
                    .iter()
                    .find(|c| c.building_index == g.index)
                    .is_some_and(|c| c.covers_point(sx, sy))
            } else {
                let d_sq = dist_sq((g.cx, g.cy), (sx, sy));
                d_sq <= g.range * g.range && d_sq >= g.min_range * g.min_range
            }
        });
        if is_covered {
            covered += 1;
        }
    }

    covered as f64 / outer_defenses.len() as f64
}
