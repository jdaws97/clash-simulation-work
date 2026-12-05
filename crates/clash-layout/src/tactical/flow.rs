//! Defense-targeting pathing flow graph, split index, moat deflection,
//! RC Invis-Charge corridor evaluator, and Blimp / Log Launcher / Flame Flinger /
//! Overgrowth spatial evaluators.
use std::f64::consts::{PI, TAU};

use super::threats::{
    hero_patrol_zones, visible_base_center, FastCone, HeroPatrolZone, PerimeterPolar, SweeperCone,
};
use super::topology::Topology;
use super::{dist, dist_sq, VisibleBuilding, VisibleScene, VILLAGE};

const OVERGROWTH_RADIUS: f64 = 4.5;
const OVERGROWTH_R_SQ: f64 = OVERGROWTH_RADIUS * OVERGROWTH_RADIUS;
const FLAME_FLINGER_RANGE: f64 = 11.0;
const FLAME_FLINGER_R_SQ: f64 = FLAME_FLINGER_RANGE * FLAME_FLINGER_RANGE;
const ELECTRO_BOOTS_RADIUS: f64 = 3.5;
const ELECTRO_BOOTS_R_SQ: f64 = ELECTRO_BOOTS_RADIUS * ELECTRO_BOOTS_RADIUS;

/// Defense-targeting hop chain and pathing metrics from one of 16 perimeter sectors.
#[derive(Clone, Debug)]
pub struct SectorFlow {
    pub sector: usize,
    pub angle_rad: f64,
    pub entry_pos: (f64, f64),
    pub hop_chain: Vec<usize>,
    pub hops_to_th: Option<usize>,
    pub hops_to_core: Option<usize>,
    pub moat_deflection: f64,
    pub split_index: f64,
    pub entry_dps_12: f64,
    pub funnel_trash_count: usize,
}

/// Candidate Royal Champion Invis-Charge + Electro Boots opening corridor.
#[derive(Clone, Debug)]
pub struct RcChargeCorridor {
    pub sector: usize,
    pub entry_pos: (f64, f64),
    pub defenses_cleared: Vec<usize>,
    pub key_defenses_cleared: Vec<usize>,
    pub aura_trash_cleared: usize,
    pub weighted_value_killed: f64,
    pub l_shape_funnel_score: f64,
    pub single_target_risk: f64,
    pub suspect_trap_gap_risk: f64,
    pub net_score: f64,
}

/// Candidate Battle Blimp flight line penalized by real Air Sweeper cones, Firespitters & ADs.
#[derive(Clone, Debug)]
pub struct BlimpPath {
    pub sector: usize,
    pub entry_pos: (f64, f64),
    pub target_pos: (f64, f64),
    pub targets_th: bool,
    pub flight_dist: f64,
    pub sweeper_hits: usize,
    pub firespitter_hits: usize,
    pub ad_exposure: f64,
    pub payload_value: f64,
    pub safety_score: f64,
}

/// Candidate Log Launcher roll line aimed toward the Town Hall.
#[derive(Clone, Debug)]
pub struct LogLauncherRay {
    pub sector: usize,
    pub entry_pos: (f64, f64),
    pub target_pos: (f64, f64),
    pub walls_pierced: usize,
    pub defenses_hit: Vec<usize>,
    pub key_defenses_hit: Vec<usize>,
    pub value_score: f64,
}

/// Candidate exterior Flame Flinger drop evaluated against long-range ground counters.
#[derive(Clone, Debug)]
pub struct FlameFlingerSpot {
    pub deploy_pos: (f64, f64),
    pub threatening_defenses: usize,
    pub threat_dps: f64,
    pub reachable_buildings: Vec<usize>,
    pub reachable_key_defenses: Vec<usize>,
    pub reachable_value: f64,
    pub safe_value: f64,
}

/// Candidate Overgrowth Spell disk (radius 6.0) scored as a flank funnel tool.
#[derive(Clone, Debug)]
pub struct OvergrowthZone {
    pub center: (f64, f64),
    pub radius: f64,
    pub covered_buildings: Vec<usize>,
    pub covered_key_defenses: Vec<usize>,
    pub suppressed_dps: f64,
    pub covers_th: bool,
    pub flank_score: f64,
}

pub(crate) struct FlowAnalysis {
    pub sector_flows: Vec<SectorFlow>,
    pub rc_charge_corridors: Vec<RcChargeCorridor>,
    pub blimp_paths: Vec<BlimpPath>,
    pub log_launcher_rays: Vec<LogLauncherRay>,
    pub flame_flinger_spots: Vec<FlameFlingerSpot>,
    pub overgrowth_zones: Vec<OvergrowthZone>,
    pub max_overgrowth_key_targets: usize,
}

pub(crate) fn analyze(
    scene: &VisibleScene,
    topo: &Topology,
    sweeper_cones: &[SweeperCone],
    polar: &PerimeterPolar,
    primary_threat_center: Option<(f64, f64)>,
) -> FlowAnalysis {
    let base_center = visible_base_center(scene);
    let th_pos = scene
        .buildings
        .iter()
        .find(|b| b.is_th)
        .map(|b| (b.cx, b.cy));

    let sector_entries: Vec<(usize, f64, (f64, f64))> = (0..16)
        .map(|s| {
            let angle = s as f64 * TAU / 16.0;
            (s, angle, polar.entry_for_angle(angle))
        })
        .collect();

    let defenses: Vec<&VisibleBuilding> = scene.buildings.iter().filter(|b| b.is_defense).collect();
    let chain_defs: Vec<ChainDef> = defenses
        .iter()
        .map(|d| ChainDef {
            cx: d.cx,
            cy: d.cy,
            index: d.index,
        })
        .collect();
    let fast_cones: Vec<FastCone> = sweeper_cones.iter().map(FastCone::from_cone).collect();
    let hero_patrols = hero_patrol_zones(scene);

    let sector_flows = analyze_sector_flows(
        scene,
        topo,
        &defenses,
        &chain_defs,
        &hero_patrols,
        polar,
        base_center,
        th_pos,
        &sector_entries,
    );
    let rc_charge_corridors = analyze_rc_charge_corridors(
        scene,
        topo,
        &defenses,
        &chain_defs,
        &hero_patrols,
        base_center,
        &sector_entries,
    );
    let blimp_paths = analyze_blimp_paths(
        scene,
        &fast_cones,
        th_pos,
        primary_threat_center,
        &sector_entries,
    );
    let log_launcher_rays =
        analyze_log_launcher_rays(scene, topo, th_pos, primary_threat_center, &sector_entries);
    let flame_flinger_spots = analyze_flame_flinger_spots(scene, topo, &fast_cones);
    let (overgrowth_zones, max_overgrowth_key_targets) =
        analyze_overgrowth_zones(scene, base_center, th_pos);

    FlowAnalysis {
        sector_flows,
        rc_charge_corridors,
        blimp_paths,
        log_launcher_rays,
        flame_flinger_spots,
        overgrowth_zones,
        max_overgrowth_key_targets,
    }
}

#[derive(Clone, Copy)]
struct ChainDef {
    cx: f64,
    cy: f64,
    index: usize,
}

#[inline]
fn count_walls_along(topo: &Topology, a: (f64, f64), b: (f64, f64)) -> usize {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let d_sq = dx * dx + dy * dy;
    if d_sq < 1e-12 {
        return 0;
    }
    let steps = (d_sq.sqrt() * 1.35).ceil().max(1.0) as usize;
    let inv = 1.0 / steps as f64;
    let step_x = dx * inv;
    let step_y = dy * inv;
    let mut px = a.0;
    let mut py = a.1;
    let mut walls = 0usize;
    let mut last_cell = (i32::MIN, i32::MIN);
    for _ in 1..steps {
        px += step_x;
        py += step_y;
        if px < 0.0 || py < 0.0 || px >= VILLAGE as f64 || py >= VILLAGE as f64 {
            continue;
        }
        let tx = px as i32;
        let ty = py as i32;
        if (tx, ty) == last_cell {
            continue;
        }
        last_cell = (tx, ty);
        if topo.is_wall(tx, ty) {
            walls += 1;
        }
    }
    walls
}

fn trace_defense_chain_buf<const N: usize>(
    topo: &Topology,
    defenses: &[ChainDef],
    start: (f64, f64),
    max_hops: usize,
    wall_weight: f64,
) -> ([usize; N], usize) {
    let mut used_mask = 0u128;
    let mut used_overflow: Vec<bool> = if defenses.len() > 128 {
        vec![false; defenses.len()]
    } else {
        Vec::new()
    };
    let mut buf = [0usize; N];
    let mut len = 0usize;
    let limit = max_hops.min(N);
    let mut cur = start;

    for _ in 0..limit {
        let mut best_slot = None;
        let mut best_cost = f64::INFINITY;
        let mut best_cost_sq = f64::INFINITY;
        for (slot, d_def) in defenses.iter().enumerate() {
            let is_used = if used_overflow.is_empty() {
                (used_mask & (1u128 << slot)) != 0
            } else {
                used_overflow[slot]
            };
            if is_used {
                continue;
            }
            let d_sq = dist_sq((d_def.cx, d_def.cy), cur);
            if d_sq >= best_cost_sq {
                continue;
            }
            let d = d_sq.sqrt();
            let cost = if wall_weight > 0.0 {
                d + wall_weight * count_walls_along(topo, cur, (d_def.cx, d_def.cy)) as f64
            } else {
                d
            };
            if cost < best_cost {
                best_cost = cost;
                best_cost_sq = cost * cost;
                best_slot = Some(slot);
            }
        }
        let Some(slot) = best_slot else {
            break;
        };
        if used_overflow.is_empty() {
            used_mask |= 1u128 << slot;
        } else {
            used_overflow[slot] = true;
        }
        let chosen = defenses[slot];
        buf[len] = chosen.index;
        len += 1;
        cur = (chosen.cx, chosen.cy);
    }
    (buf, len)
}

#[allow(clippy::too_many_arguments)]
fn analyze_sector_flows(
    scene: &VisibleScene,
    topo: &Topology,
    defenses: &[&VisibleBuilding],
    chain_defs: &[ChainDef],
    hero_patrols: &[HeroPatrolZone],
    polar: &PerimeterPolar,
    base_center: (f64, f64),
    th_pos: Option<(f64, f64)>,
    sector_entries: &[(usize, f64, (f64, f64))],
) -> Vec<SectorFlow> {
    let core_ref = th_pos.unwrap_or(base_center);
    let entry_defs: Vec<(f64, f64, f64, f64, f64)> = defenses
        .iter()
        .filter(|d| d.key != "eagle" && d.key != "sweeper")
        .map(|d| {
            let max_r = d.range + 1.0;
            (d.cx, d.cy, d.min_range * d.min_range, max_r * max_r, d.dps)
        })
        .collect();
    let trash_pts: Vec<(f64, f64)> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner && !b.is_defense)
        .map(|b| (b.cx, b.cy))
        .collect();
    let mut flows = Vec::with_capacity(sector_entries.len());

    for &(sector, angle_rad, entry_pos) in sector_entries {
        let (hop_buf, hop_len) =
            trace_defense_chain_buf::<10>(topo, chain_defs, entry_pos, 10, 0.35);
        let hop_chain: Vec<usize> = hop_buf[..hop_len].to_vec();

        let hops_to_th = hop_chain
            .iter()
            .position(|&bi| {
                let b = &scene.buildings[bi];
                b.is_th || th_pos.is_some_and(|th| dist_sq((b.cx, b.cy), th) <= 12.25)
            })
            .map(|i| i + 1);

        let hops_to_core = hop_chain
            .iter()
            .position(|&bi| {
                let b = &scene.buildings[bi];
                b.wall_depth >= 2 || dist_sq((b.cx, b.cy), base_center) <= 42.25
            })
            .map(|i| i + 1);

        let mut deflected = 0usize;
        let mut transitions = 0usize;
        let max_trans = hop_chain.len().min(6).saturating_sub(1);
        for i in 0..max_trans {
            let a = &scene.buildings[hop_chain[i]];
            let b = &scene.buildings[hop_chain[i + 1]];
            let sx = b.cx - a.cx;
            let sy = b.cy - a.cy;
            let slen_sq = sx * sx + sy * sy;
            let ix = core_ref.0 - a.cx;
            let iy = core_ref.1 - a.cy;
            let ilen_sq = ix * ix + iy * iy;
            if slen_sq > 1e-12 && ilen_sq > 6.25 {
                transitions += 1;
                let dot = (sx * ix + sy * iy) / (slen_sq * ilen_sq).sqrt();
                if dot < 0.35 {
                    deflected += 1;
                }
            }
        }
        let moat_deflection = if transitions == 0 {
            0.0
        } else {
            deflected as f64 / transitions as f64
        };

        let left_pos = polar.entry_for_angle(angle_rad - 0.18);
        let right_pos = polar.entry_for_angle(angle_rad + 0.18);
        let (left_buf, left_len) =
            trace_defense_chain_buf::<5>(topo, chain_defs, left_pos, 5, 0.35);
        let (right_buf, right_len) =
            trace_defense_chain_buf::<5>(topo, chain_defs, right_pos, 5, 0.35);
        let left_slice = &left_buf[..left_len];
        let right_slice = &right_buf[..right_len];
        let inter_len = left_slice
            .iter()
            .filter(|id| right_slice.contains(id))
            .count();
        let union_len = left_len + right_len - inter_len;
        let split_index = if union_len == 0 {
            0.0
        } else {
            1.0 - (inter_len as f64 / union_len as f64)
        };

        let probe = if hop_chain.is_empty() {
            entry_pos
        } else {
            let k = hop_chain.len().min(3);
            let px: f64 = hop_chain[..k]
                .iter()
                .map(|&bi| scene.buildings[bi].cx)
                .sum::<f64>()
                / k as f64;
            let py: f64 = hop_chain[..k]
                .iter()
                .map(|&bi| scene.buildings[bi].cy)
                .sum::<f64>()
                / k as f64;
            (px, py)
        };
        let mut entry_dps_12 = 0.0;
        for &(cx, cy, min_r_sq, max_r_sq, dps) in &entry_defs {
            let d_sq = dist_sq((cx, cy), probe);
            if d_sq <= max_r_sq && d_sq >= min_r_sq {
                entry_dps_12 += dps;
            }
        }
        for h in hero_patrols {
            let d_sq = dist_sq((h.cx, h.cy), probe);
            if d_sq <= h.radius * h.radius {
                entry_dps_12 += h.dps * 0.70;
            }
        }

        let funnel_trash_count = trash_pts
            .iter()
            .filter(|&&pt| dist_sq(pt, entry_pos) <= 56.25)
            .count();

        flows.push(SectorFlow {
            sector,
            angle_rad,
            entry_pos,
            hop_chain,
            hops_to_th,
            hops_to_core,
            moat_deflection,
            split_index,
            entry_dps_12,
            funnel_trash_count,
        });
    }
    flows
}

fn analyze_rc_charge_corridors(
    scene: &VisibleScene,
    topo: &Topology,
    defenses: &[&VisibleBuilding],
    chain_defs: &[ChainDef],
    hero_patrols: &[HeroPatrolZone],
    base_center: (f64, f64),
    sector_entries: &[(usize, f64, (f64, f64))],
) -> Vec<RcChargeCorridor> {
    if defenses.is_empty() {
        return Vec::new();
    }

    const RC_CHARGE_TIME_BUDGET: f64 = 36.0;
    const RC_EFFECTIVE_DPS: f64 = 960.0;
    const RC_MOVE_SPEED: f64 = 3.0;
    const CC_TRIGGER_R_SQ: f64 = 12.0 * 12.0;

    let cc_pos = scene
        .buildings
        .iter()
        .find(|b| b.is_cc)
        .map(|b| (b.cx, b.cy));
    let trash_pts: Vec<(f64, f64, f64)> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner && !b.is_defense)
        .map(|b| (b.cx, b.cy, b.half_hit))
        .collect();
    let gap_pts: Vec<(f64, f64)> = topo
        .suspect_2x2_gaps
        .iter()
        .map(|&(gx, gy)| (gx as f64 + 1.0, gy as f64 + 1.0))
        .collect();
    let single_threats: Vec<(f64, f64, f64, f64)> = defenses
        .iter()
        .copied()
        .filter_map(|d| {
            let hazard = if d.key == "mono" {
                1.4
            } else if d.key == "revenge" {
                1.25
            } else if d.key == "inferno" && d.mode != Some(crate::model::Mode::Multi) {
                1.0
            } else {
                return None;
            };
            Some((d.cx, d.cy, d.range * d.range, hazard))
        })
        .collect();
    let hero_aggro: Vec<(f64, f64, f64)> = hero_patrols
        .iter()
        .map(|h| {
            let r = (h.radius - 1.5).max(5.5);
            (h.cx, h.cy, r * r)
        })
        .collect();

    let mut corridors = Vec::with_capacity(sector_entries.len());

    for &(sector, _, entry_pos) in sector_entries {
        let (raw_buf, raw_len) = trace_defense_chain_buf::<8>(topo, chain_defs, entry_pos, 8, 0.0);

        let mut defenses_cleared = Vec::with_capacity(raw_len);
        let mut key_defenses_cleared = Vec::with_capacity(raw_len);
        let mut cleared_pts = [(0.0, 0.0); 8];
        let mut cleared_n = 0usize;
        let mut elapsed = 0.0;
        let mut prev = entry_pos;

        for &bi in &raw_buf[..raw_len] {
            let b = &scene.buildings[bi];
            let step_dist = dist((b.cx, b.cy), prev);
            let travel_t = (step_dist - 2.5).max(0.0) / RC_MOVE_SPEED;
            let kill_t = b.hp / RC_EFFECTIVE_DPS;
            if elapsed + travel_t + kill_t > RC_CHARGE_TIME_BUDGET && !defenses_cleared.is_empty() {
                break;
            }
            elapsed += travel_t + kill_t;
            defenses_cleared.push(bi);
            cleared_pts[cleared_n] = (b.cx, b.cy);
            cleared_n += 1;
            if b.is_key_defense {
                key_defenses_cleared.push(bi);
            }
            prev = (b.cx, b.cy);
        }

        if cleared_n == 0 {
            continue;
        }
        let cpts = &cleared_pts[..cleared_n];

        let mut single_target_risk = 0.0;
        for &(dx, dy, r_sq, hazard) in &single_threats {
            if cpts.iter().any(|&p| dist_sq(p, (dx, dy)) <= r_sq) {
                single_target_risk += hazard;
            }
        }
        // Defending Hero patrol aggro & CC lure interrupts along the RC corridor.
        for &(hx, hy, r_sq) in &hero_aggro {
            if cpts.iter().any(|&p| dist_sq(p, (hx, hy)) <= r_sq) {
                single_target_risk += 0.95;
            }
        }
        if let Some(cc) = cc_pos {
            if cpts.iter().any(|&p| dist_sq(p, cc) <= CC_TRIGGER_R_SQ) {
                single_target_risk += 1.15;
            }
        }
        // Heavy multi-wall depth along the corridor increases trap/compartment interrupt risk.
        let mut wall_crossings = 0usize;
        let mut cur_pt = entry_pos;
        for &p in cpts {
            wall_crossings += count_walls_along(topo, cur_pt, p);
            cur_pt = p;
        }
        let wall_risk = 0.12 * (wall_crossings.min(8) as f64);

        let aura_trash_cleared = trash_pts
            .iter()
            .filter(|&&(cx, cy, half_hit)| {
                let max_r = ELECTRO_BOOTS_RADIUS + half_hit;
                cpts.iter().any(|&(px, py)| {
                    let ax = (cx - px).abs();
                    let ay = (cy - py).abs();
                    if ax > max_r || ay > max_r {
                        return false;
                    }
                    let ex = (ax - half_hit).max(0.0);
                    let ey = (ay - half_hit).max(0.0);
                    ex * ex + ey * ey <= ELECTRO_BOOTS_R_SQ
                })
            })
            .count();

        let suspect_trap_gap_risk = gap_pts
            .iter()
            .filter(|&&gpos| cpts.iter().any(|&p| dist_sq(p, gpos) <= 12.25))
            .count() as f64;

        let mut angle_buf = [0.0_f64; 8];
        for (i, &(px, py)) in cpts.iter().enumerate() {
            angle_buf[i] = (py - base_center.1).atan2(px - base_center.0);
        }
        let spread = circular_angle_span(&angle_buf[..cleared_n]);
        let ideal_spread = 70.0 * PI / 180.0;
        let l_shape_funnel_score = if cleared_n >= 3 {
            (1.0 - (spread - ideal_spread).abs() / ideal_spread).clamp(0.0, 1.0)
        } else {
            0.25
        };

        let def_val: f64 = defenses_cleared
            .iter()
            .map(|&bi| scene.buildings[bi].value_weight)
            .sum();
        let weighted_value_killed = def_val + 0.20 * aura_trash_cleared as f64;
        let net_score = weighted_value_killed + 1.2 * l_shape_funnel_score
            - 0.65 * single_target_risk
            - 0.40 * suspect_trap_gap_risk
            - wall_risk;

        corridors.push(RcChargeCorridor {
            sector,
            entry_pos,
            defenses_cleared,
            key_defenses_cleared,
            aura_trash_cleared,
            weighted_value_killed,
            l_shape_funnel_score,
            single_target_risk,
            suspect_trap_gap_risk,
            net_score,
        });
    }

    corridors.sort_by(|a, b| {
        b.net_score
            .total_cmp(&a.net_score)
            .then(b.weighted_value_killed.total_cmp(&a.weighted_value_killed))
            .then(a.sector.cmp(&b.sector))
    });
    corridors.truncate(12);
    corridors
}

fn circular_angle_span(angles: &[f64]) -> f64 {
    let n = angles.len();
    if n <= 1 {
        return 0.0;
    }
    let mut stack_buf = [0.0_f64; 16];
    let mut heap_buf = Vec::new();
    let sorted: &mut [f64] = if n <= 16 {
        for (i, &a) in angles.iter().enumerate() {
            stack_buf[i] = a.rem_euclid(TAU);
        }
        &mut stack_buf[..n]
    } else {
        heap_buf.extend(angles.iter().map(|a| a.rem_euclid(TAU)));
        &mut heap_buf[..]
    };
    sorted.sort_by(f64::total_cmp);
    let mut max_gap = 0.0_f64;
    for i in 0..n {
        let next = if i + 1 < n {
            sorted[i + 1]
        } else {
            sorted[0] + TAU
        };
        max_gap = max_gap.max(next - sorted[i]);
    }
    (TAU - max_gap).clamp(0.0, TAU)
}

fn analyze_blimp_paths(
    scene: &VisibleScene,
    sweeper_cones: &[FastCone],
    th_pos: Option<(f64, f64)>,
    primary_threat_center: Option<(f64, f64)>,
    sector_entries: &[(usize, f64, (f64, f64))],
) -> Vec<BlimpPath> {
    let mut targets: Vec<((f64, f64), bool)> = Vec::new();
    if let Some(th) = th_pos {
        targets.push((th, true));
    }
    if let Some(core) = primary_threat_center {
        let distinct = th_pos.is_none_or(|th| dist_sq(th, core) >= 36.0);
        if distinct {
            targets.push((core, false));
        }
    }
    if targets.is_empty() {
        targets.push((visible_base_center(scene), false));
    }

    let ads: Vec<(f64, f64, f64)> = scene
        .buildings
        .iter()
        .filter(|b| b.key == "ad")
        .map(|b| (b.cx, b.cy, b.range * b.range))
        .collect();
    let mut paths = Vec::with_capacity(targets.len() * 16);

    for &(target_pos, targets_th) in &targets {
        let payload_value: f64 = scene
            .buildings
            .iter()
            .filter(|b| !b.is_banner && dist_sq((b.cx, b.cy), target_pos) <= 30.25)
            .map(|b| b.value_weight)
            .sum();

        for &(sector, _, entry_pos) in sector_entries {
            let dx = target_pos.0 - entry_pos.0;
            let dy = target_pos.1 - entry_pos.1;
            let flight_dist_sq = dx * dx + dy * dy;
            if flight_dist_sq < 1e-12 {
                continue;
            }
            let flight_dist = flight_dist_sq.sqrt();

            // Pre-filter opposing cones for this heading.
            let mut active_cones = [(0usize, false); 16];
            let mut n_active = 0usize;
            for (ci, cone) in sweeper_cones.iter().enumerate() {
                if n_active < 16 && cone.opposes_direction(dx, dy) {
                    active_cones[n_active] = (ci, cone.air_only);
                    n_active += 1;
                }
            }

            let samples = 20usize;
            let inv_samples = 1.0 / (samples + 1) as f64;
            let step_x = dx * inv_samples;
            let step_y = dy * inv_samples;
            let mut px = entry_pos.0;
            let mut py = entry_pos.1;
            let mut sweeper_mask = 0u32;
            let mut firespitter_mask = 0u32;
            let mut sweeper_ticks = 0usize;
            let mut firespitter_ticks = 0usize;
            let mut ad_ticks = 0usize;

            for _ in 1..=samples {
                px += step_x;
                py += step_y;
                for &(ci, air_only) in &active_cones[..n_active] {
                    if sweeper_cones[ci].covers_point(px, py) {
                        if air_only {
                            sweeper_mask |= 1u32 << ci;
                            sweeper_ticks += 1;
                        } else {
                            firespitter_mask |= 1u32 << ci;
                            firespitter_ticks += 1;
                        }
                    }
                }
                for &(adx, ady, ad_r_sq) in &ads {
                    if dist_sq((adx, ady), (px, py)) <= ad_r_sq {
                        ad_ticks += 1;
                    }
                }
            }

            let sweeper_hits = sweeper_mask.count_ones() as usize;
            let firespitter_hits = firespitter_mask.count_ones() as usize;
            let ad_exposure = ad_ticks as f64 / samples as f64;

            let penalty = (flight_dist / 36.0)
                + 0.32 * sweeper_hits as f64
                + 0.03 * sweeper_ticks as f64
                + 0.22 * firespitter_hits as f64
                + 0.025 * firespitter_ticks as f64
                + 0.12 * ad_exposure;
            let safety_score = (1.0 - penalty).clamp(0.0, 1.0);

            paths.push(BlimpPath {
                sector,
                entry_pos,
                target_pos,
                targets_th,
                flight_dist,
                sweeper_hits,
                firespitter_hits,
                ad_exposure,
                payload_value,
                safety_score,
            });
        }
    }

    paths.sort_by(|a, b| {
        b.safety_score
            .total_cmp(&a.safety_score)
            .then(b.payload_value.total_cmp(&a.payload_value))
            .then(a.sector.cmp(&b.sector))
    });
    paths.truncate(8);
    paths
}

#[inline]
fn count_walls_pierced_strip(
    topo: &Topology,
    entry_pos: (f64, f64),
    ux: f64,
    uy: f64,
    max_roll: f64,
) -> usize {
    let end_x = entry_pos.0 + ux * max_roll;
    let end_y = entry_pos.1 + uy * max_roll;
    let mut walls_pierced = 0usize;
    if ux.abs() >= uy.abs() {
        let min_x = (entry_pos.0.min(end_x) - 1.5).floor().max(0.0) as i32;
        let max_x = (entry_pos.0.max(end_x) + 1.5)
            .ceil()
            .min((VILLAGE - 1) as f64) as i32;
        let slope = uy / ux;
        let y_band = (0.95 / ux.abs()) + 0.55;
        for wx in min_x..=max_x {
            let rx = wx as f64 + 0.5 - entry_pos.0;
            let y_ray = entry_pos.1 + rx * slope;
            let min_y = (y_ray - y_band).floor().max(0.0) as i32;
            let max_y = (y_ray + y_band).ceil().min((VILLAGE - 1) as f64) as i32;
            for wy in min_y..=max_y {
                if !topo.is_wall(wx, wy) {
                    continue;
                }
                let ry = wy as f64 + 0.5 - entry_pos.1;
                let along = rx * ux + ry * uy;
                if along > 0.0 && along <= max_roll && (rx * uy - ry * ux).abs() <= 0.95 {
                    walls_pierced += 1;
                }
            }
        }
    } else {
        let min_y = (entry_pos.1.min(end_y) - 1.5).floor().max(0.0) as i32;
        let max_y = (entry_pos.1.max(end_y) + 1.5)
            .ceil()
            .min((VILLAGE - 1) as f64) as i32;
        let slope = ux / uy;
        let x_band = (0.95 / uy.abs()) + 0.55;
        for wy in min_y..=max_y {
            let ry = wy as f64 + 0.5 - entry_pos.1;
            let x_ray = entry_pos.0 + ry * slope;
            let min_x = (x_ray - x_band).floor().max(0.0) as i32;
            let max_x = (x_ray + x_band).ceil().min((VILLAGE - 1) as f64) as i32;
            for wx in min_x..=max_x {
                if !topo.is_wall(wx, wy) {
                    continue;
                }
                let rx = wx as f64 + 0.5 - entry_pos.0;
                let along = rx * ux + ry * uy;
                if along > 0.0 && along <= max_roll && (rx * uy - ry * ux).abs() <= 0.95 {
                    walls_pierced += 1;
                }
            }
        }
    }
    walls_pierced
}

fn analyze_log_launcher_rays(
    scene: &VisibleScene,
    topo: &Topology,
    th_pos: Option<(f64, f64)>,
    primary_threat_center: Option<(f64, f64)>,
    sector_entries: &[(usize, f64, (f64, f64))],
) -> Vec<LogLauncherRay> {
    let mut targets: Vec<(f64, f64)> = Vec::with_capacity(3);
    if let Some(th) = th_pos {
        targets.push(th);
    }
    if let Some(mono) = scene
        .buildings
        .iter()
        .find(|b| b.key == "mono")
        .map(|b| (b.cx, b.cy))
    {
        if targets.iter().all(|&t| dist_sq(t, mono) >= 25.0) {
            targets.push(mono);
        }
    }
    if let Some(core) = primary_threat_center {
        if targets.iter().all(|&t| dist_sq(t, core) >= 25.0) {
            targets.push(core);
        }
    }
    if targets.is_empty() {
        targets.push(visible_base_center(scene));
    }

    #[derive(Clone, Copy)]
    struct MiniRollDef {
        cx: f64,
        cy: f64,
        hit_r: f64,
        index: usize,
        is_key_defense: bool,
        value_weight: f64,
    }
    let def_or_key: Vec<MiniRollDef> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner && (b.is_defense || b.is_key_defense))
        .map(|b| MiniRollDef {
            cx: b.cx,
            cy: b.cy,
            hit_r: b.half_hit + 0.8,
            index: b.index,
            is_key_defense: b.is_key_defense,
            value_weight: b.value_weight,
        })
        .collect();
    let mut rays = Vec::with_capacity(sector_entries.len());

    for &(sector, _, entry_pos) in sector_entries {
        let mut best_meta: Option<((f64, f64), f64, f64, f64, usize, f64)> = None;
        for &target_pos in &targets {
            let dx = target_pos.0 - entry_pos.0;
            let dy = target_pos.1 - entry_pos.1;
            let dist_to_target = (dx * dx + dy * dy).sqrt();
            if dist_to_target < 4.0 {
                continue;
            }
            let ux = dx / dist_to_target;
            let uy = dy / dist_to_target;
            let max_roll = dist_to_target.min(26.0);

            let walls_pierced = count_walls_pierced_strip(topo, entry_pos, ux, uy, max_roll);
            let mut value_score = 0.35 * walls_pierced.min(8) as f64;
            for &b in &def_or_key {
                let rx = b.cx - entry_pos.0;
                let ry = b.cy - entry_pos.1;
                let along = rx * ux + ry * uy;
                if along <= 0.0 || along > max_roll {
                    continue;
                }
                if (rx * uy - ry * ux).abs() <= b.hit_r {
                    if b.is_key_defense {
                        value_score += 0.90 * b.value_weight;
                    } else {
                        value_score += 0.25;
                    }
                }
            }

            if dist_to_target < 10.0 {
                value_score *= 0.75;
            }
            let end_pt = (entry_pos.0 + ux * max_roll, entry_pos.1 + uy * max_roll);
            if count_walls_along(topo, entry_pos, end_pt) >= 2 {
                value_score += 0.35;
            }
            // Slight bonus for true TH-aligned roll lines (since Log Launcher always rolls toward TH in-game,
            // while Monolith/core roll lines still score strongly when TH is offset).
            let targets_th = th_pos.is_some_and(|th| dist_sq(th, target_pos) < 1.0);
            if targets_th {
                value_score += 0.45;
            }

            if best_meta.is_none_or(|prev| value_score > prev.5) {
                best_meta = Some((target_pos, ux, uy, max_roll, walls_pierced, value_score));
            }
        }
        if let Some((target_pos, ux, uy, max_roll, walls_pierced, value_score)) = best_meta {
            let mut defenses_hit = Vec::new();
            let mut key_defenses_hit = Vec::new();
            for &b in &def_or_key {
                let rx = b.cx - entry_pos.0;
                let ry = b.cy - entry_pos.1;
                let along = rx * ux + ry * uy;
                if along <= 0.0 || along > max_roll {
                    continue;
                }
                if (rx * uy - ry * ux).abs() <= b.hit_r {
                    defenses_hit.push(b.index);
                    if b.is_key_defense {
                        key_defenses_hit.push(b.index);
                    }
                }
            }
            rays.push(LogLauncherRay {
                sector,
                entry_pos,
                target_pos,
                walls_pierced,
                defenses_hit,
                key_defenses_hit,
                value_score,
            });
        }
    }

    rays.sort_by(|a, b| {
        b.value_score
            .total_cmp(&a.value_score)
            .then(b.key_defenses_hit.len().cmp(&a.key_defenses_hit.len()))
            .then(a.sector.cmp(&b.sector))
    });
    rays.truncate(8);
    rays
}

fn analyze_flame_flinger_spots(
    scene: &VisibleScene,
    topo: &Topology,
    sweeper_cones: &[FastCone],
) -> Vec<FlameFlingerSpot> {
    let perim = &topo.perimeter_deploy_tiles;
    if perim.is_empty() {
        return Vec::new();
    }

    let stride = (perim.len() / 36).max(1);
    let mut sample_positions: Vec<(f64, f64)> = perim
        .iter()
        .enumerate()
        .filter(|(i, _)| i % stride == 0)
        .map(|(_, &(tx, ty))| (tx as f64 + 0.5, ty as f64 + 0.5))
        .collect();

    for corner in [(-2.5, -2.5), (46.5, -2.5), (-2.5, 46.5), (46.5, 46.5)] {
        if let Some(&(tx, ty)) = perim.iter().min_by(|&&(ax, ay), &&(bx, by)| {
            let da = dist_sq((ax as f64 + 0.5, ay as f64 + 0.5), corner);
            let db = dist_sq((bx as f64 + 0.5, by as f64 + 0.5), corner);
            da.total_cmp(&db)
        }) {
            sample_positions.push((tx as f64 + 0.5, ty as f64 + 0.5));
        }
    }

    #[derive(Clone, Copy)]
    struct FfTarget {
        cx: f64,
        cy: f64,
        half_hit: f64,
        max_r: f64,
        weighted_val: f64,
        index: usize,
        is_key_defense: bool,
    }
    #[derive(Clone, Copy)]
    struct FfThreat {
        cx: f64,
        cy: f64,
        min_r_sq: f64,
        max_r_sq: f64,
        dps: f64,
        cone_idx: Option<usize>,
    }
    let countable: Vec<FfTarget> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner)
        .map(|b| FfTarget {
            cx: b.cx,
            cy: b.cy,
            half_hit: b.half_hit,
            max_r: FLAME_FLINGER_RANGE + b.half_hit,
            weighted_val: if b.is_key_defense {
                b.value_weight * 1.15
            } else {
                b.value_weight
            },
            index: b.index,
            is_key_defense: b.is_key_defense,
        })
        .collect();
    let ground_threats: Vec<FfThreat> = scene
        .buildings
        .iter()
        .filter(|b| !b.is_banner && b.is_defense && b.hits_ground && b.key != "eagle")
        .map(|b| {
            let cone_idx = if b.key == "firespitter" {
                sweeper_cones
                    .iter()
                    .position(|c| c.building_index == b.index)
            } else {
                None
            };
            let max_r = b.range + 0.25;
            FfThreat {
                cx: b.cx,
                cy: b.cy,
                min_r_sq: b.min_range * b.min_range,
                max_r_sq: max_r * max_r,
                dps: b.dps,
                cone_idx,
            }
        })
        .collect();

    // Pass 1: zero-allocation scalar scoring across all candidate positions.
    struct SpotScore {
        pos: (f64, f64),
        threatening_defenses: usize,
        threat_dps: f64,
        reachable_value: f64,
        safe_value: f64,
    }
    let mut scored = Vec::with_capacity(sample_positions.len());
    for pos in sample_positions {
        let mut reachable_value = 0.0;
        let mut any_reach = false;
        for &b in &countable {
            let ax = (b.cx - pos.0).abs();
            let ay = (b.cy - pos.1).abs();
            if ax > b.max_r || ay > b.max_r {
                continue;
            }
            let ex = (ax - b.half_hit).max(0.0);
            let ey = (ay - b.half_hit).max(0.0);
            if ex * ex + ey * ey <= FLAME_FLINGER_R_SQ {
                any_reach = true;
                reachable_value += b.weighted_val;
            }
        }
        if !any_reach {
            continue;
        }
        let mut threatening_defenses = 0usize;
        let mut threat_dps = 0.0;
        for &b in &ground_threats {
            let threatens = if let Some(ci) = b.cone_idx {
                sweeper_cones[ci].covers_point(pos.0, pos.1)
            } else {
                let d_sq = dist_sq((b.cx, b.cy), pos);
                d_sq <= b.max_r_sq && d_sq >= b.min_r_sq
            };
            if threatens {
                threatening_defenses += 1;
                threat_dps += b.dps;
            }
        }
        let safe_value = if threatening_defenses == 0 {
            reachable_value
        } else {
            reachable_value / (1.0 + 1.8 * threatening_defenses as f64)
        };
        scored.push(SpotScore {
            pos,
            threatening_defenses,
            threat_dps,
            reachable_value,
            safe_value,
        });
    }

    scored.sort_by(|a, b| {
        b.safe_value
            .total_cmp(&a.safe_value)
            .then(a.threatening_defenses.cmp(&b.threatening_defenses))
            .then(b.reachable_value.total_cmp(&a.reachable_value))
    });

    // Pass 2: deduplicate and materialize Vectors ONLY for the top 8 kept spots.
    let mut kept: Vec<FlameFlingerSpot> = Vec::with_capacity(8);
    for sp in scored {
        if kept.iter().any(|k| dist_sq(k.deploy_pos, sp.pos) < 25.0) {
            continue;
        }
        let mut reachable_buildings = Vec::new();
        let mut reachable_key_defenses = Vec::new();
        for &b in &countable {
            let ax = (b.cx - sp.pos.0).abs();
            let ay = (b.cy - sp.pos.1).abs();
            if ax > b.max_r || ay > b.max_r {
                continue;
            }
            let ex = (ax - b.half_hit).max(0.0);
            let ey = (ay - b.half_hit).max(0.0);
            if ex * ex + ey * ey <= FLAME_FLINGER_R_SQ {
                reachable_buildings.push(b.index);
                if b.is_key_defense {
                    reachable_key_defenses.push(b.index);
                }
            }
        }
        kept.push(FlameFlingerSpot {
            deploy_pos: sp.pos,
            threatening_defenses: sp.threatening_defenses,
            threat_dps: sp.threat_dps,
            reachable_buildings,
            reachable_key_defenses,
            reachable_value: sp.reachable_value,
            safe_value: sp.safe_value,
        });
        if kept.len() >= 8 {
            break;
        }
    }
    kept
}

fn analyze_overgrowth_zones(
    scene: &VisibleScene,
    base_center: (f64, f64),
    th_pos: Option<(f64, f64)>,
) -> (Vec<OvergrowthZone>, usize) {
    let key_and_def: Vec<&VisibleBuilding> = scene
        .buildings
        .iter()
        .filter(|b| b.is_defense || b.is_key_defense)
        .collect();
    if key_and_def.is_empty() {
        return (Vec::new(), 0);
    }
    let th_building = scene.buildings.iter().find(|b| b.is_th);

    let mut centers: Vec<(f64, f64)> = key_and_def.iter().map(|b| (b.cx, b.cy)).collect();
    let key_only: Vec<&VisibleBuilding> = key_and_def
        .iter()
        .copied()
        .filter(|b| b.is_key_defense)
        .collect();
    let pair_max_sq = (2.0 * OVERGROWTH_RADIUS + 2.0) * (2.0 * OVERGROWTH_RADIUS + 2.0);
    for i in 0..key_only.len() {
        for j in (i + 1)..key_only.len() {
            let d_sq = key_only[i].center_dist_sq(key_only[j]);
            if (16.0..=pair_max_sq).contains(&d_sq) {
                centers.push((
                    0.5 * (key_only[i].cx + key_only[j].cx),
                    0.5 * (key_only[i].cy + key_only[j].cy),
                ));
            }
        }
    }

    // L1-cache-friendly contiguous table of defense/key buildings.
    #[derive(Clone, Copy)]
    struct MiniDef {
        cx: f64,
        cy: f64,
        half_hit: f64,
        dps: f64,
        value_weight: f64,
        is_defense: bool,
        is_key_defense: bool,
    }
    let mini_defs: Vec<MiniDef> = key_and_def
        .iter()
        .map(|b| MiniDef {
            cx: b.cx,
            cy: b.cy,
            half_hit: b.half_hit,
            dps: b.dps,
            value_weight: b.value_weight,
            is_defense: b.is_defense,
            is_key_defense: b.is_key_defense,
        })
        .collect();

    // Pass 1: zero-allocation scalar scoring over mini_defs only.
    let mut max_overgrowth_key_targets = 0usize;
    let mut scored: Vec<((f64, f64), f64, f64)> = Vec::with_capacity(centers.len());

    for center in centers {
        let mut key_count = 0usize;
        let mut suppressed_dps = 0.0;
        let mut covered_def_value = 0.0;
        let covers_th =
            th_building.is_some_and(|th| th.edge_dist_sq(center.0, center.1) <= OVERGROWTH_R_SQ);

        for &b in &mini_defs {
            let max_reach = OVERGROWTH_RADIUS + b.half_hit;
            let ax = (b.cx - center.0).abs();
            let ay = (b.cy - center.1).abs();
            if ax > max_reach || ay > max_reach {
                continue;
            }
            let ex = (ax - b.half_hit).max(0.0);
            let ey = (ay - b.half_hit).max(0.0);
            if ex * ex + ey * ey <= OVERGROWTH_R_SQ {
                if b.is_key_defense {
                    key_count += 1;
                }
                if b.is_defense {
                    suppressed_dps += b.dps;
                    covered_def_value += b.value_weight;
                }
            }
        }

        max_overgrowth_key_targets = max_overgrowth_key_targets.max(key_count);

        if covers_th || covered_def_value <= 0.0 {
            continue;
        }
        let dist_center_sq = dist_sq(center, base_center);
        let dist_th_sq = th_pos.map_or(dist_center_sq, |th| dist_sq(center, th));
        let flank_bonus = if dist_center_sq >= 25.0 && dist_th_sq >= 49.0 {
            1.15
        } else if dist_th_sq >= 36.0 {
            0.95
        } else {
            0.70
        };
        let clamped_pos_penalty = if center.0 < 1.0
            || center.0 > (VILLAGE - 1) as f64
            || center.1 < 1.0
            || center.1 > (VILLAGE - 1) as f64
        {
            0.85
        } else {
            1.0
        };
        let flank_score =
            (covered_def_value + suppressed_dps / 900.0) * flank_bonus * clamped_pos_penalty;
        scored.push((center, suppressed_dps, flank_score));
    }

    scored.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.1.total_cmp(&a.1)));

    // Pass 2: materialize `OvergrowthZone` vectors ONLY for the top 8 deduplicated flank zones.
    let mut kept: Vec<OvergrowthZone> = Vec::with_capacity(8);
    for (center, suppressed_dps, flank_score) in scored {
        if kept.iter().any(|k| dist_sq(k.center, center) < 20.25) {
            continue;
        }
        let mut covered_buildings = Vec::new();
        let mut covered_key_defenses = Vec::new();
        for b in &scene.buildings {
            if b.is_banner {
                continue;
            }
            if b.edge_dist_sq(center.0, center.1) <= OVERGROWTH_R_SQ {
                covered_buildings.push(b.index);
                if b.is_key_defense {
                    covered_key_defenses.push(b.index);
                }
            }
        }
        kept.push(OvergrowthZone {
            center,
            radius: OVERGROWTH_RADIUS,
            covered_buildings,
            covered_key_defenses,
            suppressed_dps,
            covers_th: false,
            flank_score,
        });
        if kept.len() >= 8 {
            break;
        }
    }

    (kept, max_overgrowth_key_targets)
}
