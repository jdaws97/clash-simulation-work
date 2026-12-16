//! Base-adaptive tactical opener, funnel, breach, and flank-Overgrowth
//! selection strictly from visible `clash_layout::tactical::TacticalMap`.

use std::f64::consts::{PI, TAU};

use crate::armies::{is_siege, items, list, loadouts};
use crate::json::Json;
use crate::layout::model::Tile;
use crate::layout::tactical::{
    BlimpPath, BreachNode, FireballCandidate, FlameFlingerSpot, GiantArrowRay, LogLauncherRay,
    OvergrowthZone, RcChargeCorridor, SectorFlow, TacticalMap, VILLAGE,
};
use crate::plans::{flag, number, spell_key, text};
use crate::stats::Stats;

use super::{
    BreachDirective, CleanupDirective, FunnelDirective, OpenerDirective, OpenerKind,
    SpellDirective, TacticalSkillTier,
};

pub const VILLAGE_CENTER: f64 = VILLAGE as f64 * 0.5; // 22.0

/// Signed angular difference `target - base` wrapped to `(-PI, PI]`.
pub fn signed_angle_diff(base: f64, target: f64) -> f64 {
    let mut diff = (target - base) % TAU;
    if diff <= -PI {
        diff += TAU;
    } else if diff > PI {
        diff -= TAU;
    }
    diff
}

/// Unsigned angular distance in `[0, PI]`.
pub fn angle_dist(a: f64, b: f64) -> f64 {
    signed_angle_diff(a, b).abs()
}

/// Convert a village-space point `(px, py)` (`0..44`) into the exact polar
/// angle expected by `clash_engine::plans::edge_point` (centered at `(22, 22)`).
pub fn angle_from_center(pos: (f64, f64)) -> f64 {
    (pos.1 - VILLAGE_CENTER)
        .atan2(pos.0 - VILLAGE_CENTER)
        .rem_euclid(TAU)
}

/// Human-readable 16-point compass label for an engine angle (radians).
pub fn compass_label(angle_rad: f64) -> &'static str {
    const LABELS: [&str; 16] = [
        "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW", "N", "NNE",
        "NE", "ENE",
    ];
    let norm = angle_rad.rem_euclid(TAU);
    let idx = ((norm / TAU) * 16.0).round() as usize % 16;
    LABELS[idx]
}

/// Inspect what tactical capabilities an army build actually carries.
#[derive(Clone, Debug)]
pub struct ArmyCapabilities {
    pub heroes: Vec<String>,
    pub siege: Option<String>,
    pub is_air: bool,
    pub has_fireball: bool,
    pub has_giant_arrow: bool,
    pub has_eternal_tome: bool,
    pub has_heroic_torch: bool,
    pub has_electro_boots: bool,
    pub has_rocket_spear: bool,
    pub has_rocket_backpack: bool,
    pub has_eq_boots: bool,
    pub has_spiky_ball: bool,
    pub has_dark_orb: bool,
    pub blimp_has_super_yeti: bool,
    pub rc_has_spirit_fox: bool,
    pub healer_count: i64,
    pub wall_breaker_count: i64,
    pub super_wb_count: i64,
    pub invis_count: i64,
    pub eq_count: i64,
    pub clone_count: i64,
    pub rage_count: i64,
    pub freeze_count: i64,
    pub recall_count: i64,
    pub overgrowth_count: i64,
    pub lightning_count: i64,
    pub totem_count: i64,
    pub revive_count: i64,
    pub poison_count: i64,
    pub heal_count: i64,
    pub haste_count: i64,
    pub ice_block_count: i64,
    pub cleanup_candidates: Vec<(String, i64, i64)>, // (name, count, housing_each)
}

impl ArmyCapabilities {
    pub fn inspect(build: &Json, stats: &Stats) -> Result<Self, String> {
        let heroes_json = list(build, "heroes");
        let heroes: Vec<String> = heroes_json.iter().map(|h| h.str().to_owned()).collect();
        let resolved_loadouts = loadouts(build, heroes_json)?;

        let hero_has_equip = |hero: &str, item: &str| -> bool {
            heroes.iter().any(|h| h == hero)
                && resolved_loadouts
                    .get(hero)
                    .map(|l| {
                        list(l, "equipment")
                            .iter()
                            .any(|e| e.opt_str() == Some(item))
                    })
                    .unwrap_or(false)
        };
        let hero_pet = |hero: &str| -> Option<String> {
            resolved_loadouts
                .get(hero)
                .and_then(|l| l.get("pet"))
                .and_then(Json::opt_str)
                .map(str::to_owned)
        };

        let mut siege = None;
        let mut air_space = 0.0_f64;
        let mut total_main_space = 0.0_f64;
        let mut healer_count = 0_i64;
        let mut wall_breaker_count = 0_i64;
        let mut super_wb_count = 0_i64;
        let mut cleanup_candidates = Vec::new();

        for (name, count_val) in items(build, "troops") {
            let count = count_val.i64();
            if count <= 0 {
                continue;
            }
            if is_siege(&name) {
                siege = Some(name);
                continue;
            }
            let attrs = stats.attrs(&name);
            let housing = number(attrs, "housing_ck", number(attrs, "housing", 1.0)).max(1.0);
            match name.as_str() {
                "Healer" => healer_count += count,
                "Wall Breaker" => wall_breaker_count += count,
                "Super Wall Breaker" => super_wb_count += count,
                "Minion" | "Archer" | "Barbarian" | "Goblin" => {
                    cleanup_candidates.push((name.clone(), count, housing as i64));
                }
                "Super Barbarian" | "Wizard" | "Baby Dragon" if count <= 2 => {
                    cleanup_candidates.push((name.clone(), count, housing as i64));
                }
                _ => {
                    let space = count as f64 * housing;
                    total_main_space += space;
                    if flag(attrs, "flying") || flag(attrs, "is_flying") {
                        air_space += space;
                    }
                }
            }
        }
        let mut blimp_has_super_yeti = false;
        for (name, count_val) in items(build, "cc") {
            let count = count_val.i64();
            if count <= 0 {
                continue;
            }
            if siege.is_none() && is_siege(&name) {
                siege = Some(name);
            } else if name == "Super Yeti" {
                blimp_has_super_yeti = true;
            }
        }

        let mut spells = [0_i64; 14];
        let mut add_spell = |name: &str, count: i64| {
            let Some(key) = spell_key(name) else {
                return;
            };
            let slot = match key {
                "invis" => 0,
                "eq" => 1,
                "clone" => 2,
                "rage" => 3,
                "freeze" => 4,
                "recall" => 5,
                "overgrowth" => 6,
                "lightning" => 7,
                "totem" => 8,
                "revive" => 9,
                "poison" => 10,
                "heal" => 11,
                "haste" => 12,
                "iceblock" => 13,
                _ => return,
            };
            spells[slot] += count;
        };
        for (name, count_val) in items(build, "spells") {
            add_spell(&name, count_val.i64());
        }
        for (name, count_val) in items(build, "cc") {
            if spell_key(&name).is_some() {
                add_spell(&name, count_val.i64());
            }
        }

        let is_air = if total_main_space > 0.0 {
            air_space > 0.5 * total_main_space
        } else {
            text(build, "warden_mode", "") == "air"
        };

        Ok(Self {
            has_fireball: hero_has_equip("Grand Warden", "Fireball"),
            has_giant_arrow: hero_has_equip("Archer Queen", "Giant Arrow"),
            has_eternal_tome: hero_has_equip("Grand Warden", "Eternal Tome"),
            has_heroic_torch: hero_has_equip("Grand Warden", "Heroic Torch"),
            has_electro_boots: hero_has_equip("Royal Champion", "Electro Boots"),
            has_rocket_spear: hero_has_equip("Royal Champion", "Rocket Spear"),
            has_rocket_backpack: hero_has_equip("Dragon Duke", "Rocket Backpack"),
            has_eq_boots: hero_has_equip("Barbarian King", "Earthquake Boots"),
            has_spiky_ball: hero_has_equip("Barbarian King", "Spiky Ball"),
            has_dark_orb: hero_has_equip("Minion Prince", "Dark Orb"),
            blimp_has_super_yeti,
            rc_has_spirit_fox: hero_pet("Royal Champion").as_deref() == Some("Spirit Fox"),
            heroes,
            siege,
            is_air,
            healer_count,
            wall_breaker_count,
            super_wb_count,
            invis_count: spells[0],
            eq_count: spells[1],
            clone_count: spells[2],
            rage_count: spells[3],
            freeze_count: spells[4],
            recall_count: spells[5],
            overgrowth_count: spells[6],
            lightning_count: spells[7],
            totem_count: spells[8],
            revive_count: spells[9],
            poison_count: spells[10],
            heal_count: spells[11],
            haste_count: spells[12],
            ice_block_count: spells[13],
            cleanup_candidates,
        })
    }

    pub fn has_hero(&self, hero: &str) -> bool {
        self.heroes.iter().any(|h| h == hero)
    }
}

/// Complete geometric decision bundle for one base-adaptive tactical candidate.
#[derive(Clone, Debug)]
pub struct CandidateDecision {
    pub score: f64,
    pub main_angle: f64,
    pub charge_side: &'static str,
    pub flank_offset: f64,
    pub opener: OpenerDirective,
    pub fireball_eq_needed: Option<u8>,
    pub flinger_deploy_pos: Option<(f64, f64)>,
    /// Exterior perimeter deploy point aligned directly outside `breach.tile` for SWB/WB drops.
    pub breach_deploy_pos: Option<(f64, f64)>,
    /// Best multi-target Giant Arrow exterior deploy tile even when another opener is primary.
    pub giant_arrow_deploy_pos: Option<(f64, f64)>,
    pub paired_duke: Option<(f64, f64)>,
    /// Prioritized AD/Sweeper cluster centers for multi-cluster Lightning split in `ZapOpen`.
    pub zap_targets: Vec<(f64, f64)>,
    /// Optional exterior deploy point facing a visible Invisibility Spell Tower so a
    /// pro attacker can pre-trigger the Invis cloak before the main push hits the core.
    pub invis_pretrigger_pos: Option<(f64, f64)>,
    pub cleanup_positions: [(f64, f64); 2],
    pub funnel: FunnelDirective,
    pub breach: Option<BreachDirective>,
    pub spells: Vec<SpellDirective>,
    pub cleanup: CleanupDirective,
    pub entry_rationale: String,
    pub recovery_branches: Vec<String>,
}

/// Minimum Fireball total value required before committing Warden Walk + Fireball.
pub const FIREBALL_MIN_VALUE: f64 = 7.5;
/// Minimum Battle Blimp path safety score (reject suicidal sweeper/firespitter lanes).
pub const BLIMP_MIN_SAFETY: f64 = 0.1;
/// Queen Charge 12-tile entry DPS threshold above which heavy burst is steeply penalized.
pub const QC_ENTRY_DPS_SOFT_CAP: f64 = 1200.0;

fn qc_entry_dps_penalty(entry_dps_12: f64) -> f64 {
    let base = 0.005 * entry_dps_12;
    let excess = (entry_dps_12 - QC_ENTRY_DPS_SOFT_CAP).max(0.0);
    base + 0.025 * excess
}

fn sector_flow_score(flow: &SectorFlow, is_air: bool, map: &TacticalMap) -> f64 {
    let th_bonus = flow
        .hops_to_th
        .map_or(0.0, |h| 12.0 / (1.0 + 0.45 * h as f64));
    let core_bonus = flow
        .hops_to_core
        .map_or(0.0, |h| 9.0 / (1.0 + 0.4 * h as f64));
    let deflection_pen = if is_air {
        4.0 * flow.moat_deflection
    } else {
        11.0 * flow.moat_deflection
    };
    let split_pen = 6.0 * flow.split_index;
    let dps_pen = 0.0025 * flow.entry_dps_12;
    let sweeper_pen = if is_air {
        let dir = (
            VILLAGE_CENTER - flow.entry_pos.0,
            VILLAGE_CENTER - flow.entry_pos.1,
        );
        let opposing = map
            .sweeper_cones
            .iter()
            .filter(|c| {
                c.covered_sectors.contains(&flow.sector) && c.opposes_direction(dir.0, dir.1)
            })
            .count();
        7.5 * opposing as f64
    } else {
        0.0
    };
    let funnel_bonus = 0.6 * (flow.funnel_trash_count.min(8) as f64);
    th_bonus + core_bonus + funnel_bonus - deflection_pen - split_pen - dps_pen - sweeper_pen
}

/// Pick the best main-push `SectorFlow` forming an L-shape (`~35°..105°`) from
/// an opener cut at `opener_angle` (or aligned with `opener_angle` if `same_axis`).
fn choose_main_sector(
    map: &TacticalMap,
    opener_angle: f64,
    same_axis: bool,
    is_air: bool,
) -> (f64, Option<&SectorFlow>) {
    if map.sector_flows.is_empty() {
        return (opener_angle, None);
    }
    let best = map.sector_flows.iter().max_by(|a, b| {
        let score_one = |f: &SectorFlow| -> f64 {
            let f_ang = angle_from_center(f.entry_pos);
            let d = angle_dist(opener_angle, f_ang);
            let geom_align = if same_axis {
                18.0 * (1.0 - (d / PI)).powi(2)
            } else {
                // Ideal L-shape angle is ~65° (1.13 rad) adjacent to the opener cut.
                let ideal = 1.13_f64;
                if (0.45..=1.85).contains(&d) {
                    14.0 - 5.5 * (d - ideal).abs()
                } else {
                    -10.0 * (d - ideal).abs()
                }
            };
            sector_flow_score(f, is_air, map) + geom_align
        };
        score_one(a).total_cmp(&score_one(b))
    });
    match best {
        Some(flow) => {
            let main_angle = if same_axis {
                opener_angle
            } else {
                angle_from_center(flow.entry_pos)
            };
            (main_angle, Some(flow))
        }
        None => (opener_angle, None),
    }
}

fn flank_geometry(main_angle: f64, opener_angle: f64) -> (&'static str, f64) {
    let diff = signed_angle_diff(main_angle, opener_angle);
    let side = if diff < 0.0 { "left" } else { "right" };
    let offset = diff.abs().clamp(0.42, 1.65);
    (side, offset)
}

fn choose_breach_node(map: &TacticalMap, main_angle: f64) -> Option<BreachDirective> {
    let best: &BreachNode = map.topology.breach_nodes.iter().max_by(|a, b| {
        let score_node = |n: &BreachNode| -> f64 {
            let pos = (n.pos.0 as f64 + 0.5, n.pos.1 as f64 + 0.5);
            let d = angle_dist(main_angle, angle_from_center(pos));
            if d > 1.25 {
                return -100.0 - d;
            }
            let align = (1.0 - d / 1.35).max(0.0);
            let junc = if n.is_junction { 1.35 } else { 1.0 };
            n.unlocked_value * junc * (0.4 + 0.6 * align)
        };
        score_node(a).total_cmp(&score_node(b))
    })?;
    let pos = (best.pos.0 as f64 + 0.5, best.pos.1 as f64 + 0.5);
    if angle_dist(main_angle, angle_from_center(pos)) > 1.35 {
        return None;
    }
    Some(BreachDirective {
        tile: best.pos,
        is_junction: best.is_junction,
        compartments_opened: best.compartments_opened.len(),
        unlocked_value: best.unlocked_value,
        rationale: format!(
            "Wall-break at ({}, {}){} opening {} compartment(s) (value {:.1})",
            best.pos.0,
            best.pos.1,
            if best.is_junction { " junction" } else { "" },
            best.compartments_opened.len(),
            best.unlocked_value,
        ),
    })
}

/// Minimum perpendicular clearance (tiles) between a flank Overgrowth center
/// and the main push corridor so Overgrowth trims core-edge flanks without blocking
/// our own push.
pub const FLANK_OVERGROWTH_MIN_PERP: f64 = 6.5;
const OVERGROWTH_RADIUS: f64 = 4.5;

/// Perpendicular distance from `pos` to the main push corridor (measured
/// against both the inward radial axis from `entry_pt` through village center
/// and the `entry_pt -> TH` axis when Town Hall is visible).
pub fn corridor_perp_distance(
    pos: (f64, f64),
    main_angle: f64,
    entry_pt: (f64, f64),
    th_pos: Option<(f64, f64)>,
) -> f64 {
    let u_main = (-main_angle.cos(), -main_angle.sin());
    let dx = pos.0 - entry_pt.0;
    let dy = pos.1 - entry_pt.1;
    let perp_main = (dx * u_main.1 - dy * u_main.0).abs();

    if let Some((tx, ty)) = th_pos {
        let vx = tx - entry_pt.0;
        let vy = ty - entry_pt.1;
        let len = vx.hypot(vy);
        if len >= 3.0 {
            let ux = vx / len;
            let uy = vy / len;
            let perp_th = (dx * uy - dy * ux).abs();
            return perp_main.min(perp_th);
        }
    }
    perp_main
}

fn choose_flank_overgrowth(
    map: &TacticalMap,
    main_angle: f64,
    charge_side: &str,
) -> Option<((f64, f64), String, f64)> {
    // Strictly flank-only Overgrowth: NEVER cover Town Hall and ALWAYS keep
    // >= 7.5 tiles perpendicular clearance from the main push corridor.
    let th_building = map.buildings.iter().find(|b| b.is_th);
    let th_pos = th_building.map(|b| (b.cx, b.cy));
    let entry_pt = map
        .sector_flows
        .iter()
        .min_by(|a, b| {
            angle_dist(main_angle, angle_from_center(a.entry_pos))
                .total_cmp(&angle_dist(main_angle, angle_from_center(b.entry_pos)))
        })
        .map(|f| f.entry_pos)
        .unwrap_or((
            VILLAGE_CENTER + 20.0 * main_angle.cos(),
            VILLAGE_CENTER + 20.0 * main_angle.sin(),
        ));

    let th_clear = |center: (f64, f64)| -> bool {
        th_building.is_none_or(|th| {
            th.edge_dist(center.0, center.1) > OVERGROWTH_RADIUS + 0.35
                && (center.0 - th.cx).hypot(center.1 - th.cy) >= 6.5
        })
    };
    let flank_clear = |center: (f64, f64)| -> bool {
        th_clear(center)
            && corridor_perp_distance(center, main_angle, entry_pt, th_pos)
                >= FLANK_OVERGROWTH_MIN_PERP
    };
    // Mildly prefer trimming the flank opposite the opener cut so Overgrowth
    // suppresses live cross-fire rather than an already-cleared corner.
    let side_bonus = |center: (f64, f64)| -> f64 {
        let diff = signed_angle_diff(main_angle, angle_from_center(center));
        let on_opposite_flank =
            (charge_side == "left" && diff > 0.0) || (charge_side == "right" && diff < 0.0);
        if on_opposite_flank {
            1.15
        } else {
            1.0
        }
    };

    if let Some(best) = map
        .overgrowth_zones
        .iter()
        .filter(|z| !z.covers_th && !z.covered_buildings.is_empty() && flank_clear(z.center))
        .max_by(|a, b| {
            let score_og = |z: &OvergrowthZone| -> f64 { z.flank_score * side_bonus(z.center) };
            score_og(a).total_cmp(&score_og(b))
        })
    {
        let key = best
            .covered_key_defenses
            .iter()
            .chain(best.covered_buildings.iter())
            .filter_map(|&idx| map.buildings.get(idx))
            .find(|b| b.key != "th")
            .map(|b| b.key.clone())
            .unwrap_or_else(|| "scatter".to_owned());
        return Some((best.center, key, best.suppressed_dps));
    }

    // Fallback: synthesize a strictly flank-safe Overgrowth center directly
    // from visible flank defenses when none of the top-8 cached zones clear
    // the main corridor by >= 7.5 tiles.
    let mut best_fallback: Option<(f64, (f64, f64), String, f64)> = None;
    for cand in map
        .buildings
        .iter()
        .filter(|b| !b.is_banner && !b.is_th && (b.is_defense || b.is_key_defense))
    {
        let center = (cand.cx, cand.cy);
        if !flank_clear(center) {
            continue;
        }
        let mut suppressed_dps = 0.0;
        let mut covered_value = 0.0;
        for b in &map.buildings {
            if b.is_banner || !b.is_defense {
                continue;
            }
            if b.edge_dist(center.0, center.1) <= OVERGROWTH_RADIUS {
                suppressed_dps += b.dps;
                covered_value += b.value_weight;
            }
        }
        if covered_value <= 0.0 {
            continue;
        }
        let score = (covered_value + suppressed_dps / 900.0) * side_bonus(center);
        if best_fallback
            .as_ref()
            .is_none_or(|(prev, _, _, _)| score > *prev)
        {
            best_fallback = Some((score, center, cand.key.clone(), suppressed_dps));
        }
    }
    best_fallback.map(|(_, center, key, dps)| (center, key, dps))
}

fn choose_flinger_spot(
    map: &TacticalMap,
    opener_angle: f64,
    main_angle: f64,
) -> Option<(f64, f64)> {
    map.flame_flinger_spots
        .iter()
        .max_by(|a, b| {
            let score = |s: &FlameFlingerSpot| -> f64 {
                let ang = angle_from_center(s.deploy_pos);
                let opener_sep = angle_dist(ang, opener_angle);
                let main_sep = angle_dist(ang, main_angle);
                let safety_mult = if s.threatening_defenses == 0 {
                    1.35
                } else {
                    0.65 / (1.0 + s.threatening_defenses as f64)
                };
                let sep_bonus = if opener_sep >= 0.70 { 1.15 } else { 0.75 }
                    * if (0.55..=2.35).contains(&main_sep) {
                        1.10
                    } else {
                        0.90
                    };
                s.safe_value * safety_mult * sep_bonus
            };
            score(a).total_cmp(&score(b))
        })
        .map(|s| s.deploy_pos)
}

/// Pick two safe late-stage exterior cleanup anchors:
///   [0] Trailing cleared opener/entry side (swept first by opener + main push).
///   [1] Safe opposite/backend flank with lowest entry DPS (avoids live side killboxes).
fn choose_cleanup_positions(
    map: &TacticalMap,
    main_angle: f64,
    opener_angle: f64,
) -> [(f64, f64); 2] {
    let exterior_at = |angle: f64| -> (f64, f64) {
        (
            (VILLAGE_CENTER + 20.5 * angle.cos()).clamp(0.5, VILLAGE as f64 - 0.5),
            (VILLAGE_CENTER + 20.5 * angle.sin()).clamp(0.5, VILLAGE as f64 - 0.5),
        )
    };
    let opposite_backend = (main_angle + PI).rem_euclid(TAU);

    let trailing = map
        .sector_flows
        .iter()
        .filter(|f| {
            let ang = angle_from_center(f.entry_pos);
            angle_dist(ang, opener_angle) <= 0.90 || angle_dist(ang, main_angle) <= 0.65
        })
        .min_by(|a, b| {
            let sa =
                a.entry_dps_12 + 300.0 * angle_dist(angle_from_center(a.entry_pos), opener_angle);
            let sb =
                b.entry_dps_12 + 300.0 * angle_dist(angle_from_center(b.entry_pos), opener_angle);
            sa.total_cmp(&sb)
        })
        .map(|f| f.entry_pos)
        .unwrap_or_else(|| exterior_at(opener_angle));

    let opposite = map
        .sector_flows
        .iter()
        .filter(|f| angle_dist(angle_from_center(f.entry_pos), main_angle) >= 1.45)
        .min_by(|a, b| {
            let sa = a.entry_dps_12
                + 250.0 * angle_dist(angle_from_center(a.entry_pos), opposite_backend);
            let sb = b.entry_dps_12
                + 250.0 * angle_dist(angle_from_center(b.entry_pos), opposite_backend);
            sa.total_cmp(&sb)
        })
        .map(|f| f.entry_pos)
        .unwrap_or_else(|| exterior_at(opposite_backend));

    [trailing, opposite]
}

fn plan_cleanup(caps: &ArmyCapabilities) -> CleanupDirective {
    let mut reserved = Vec::new();
    let mut reserved_housing = 0_i64;
    let target_housing = 14_i64;
    // Prefer cheap fast cleanup units (Minions, Archers, Super Barbarians,
    // Wizards, Baby Dragon), holding 10-15 housing for late anti-timefail work.
    for preferred in [
        "Minion",
        "Archer",
        "Super Barbarian",
        "Wizard",
        "Barbarian",
        "Goblin",
        "Baby Dragon",
    ] {
        if reserved_housing >= target_housing {
            break;
        }
        if let Some((_, count, h_each)) = caps
            .cleanup_candidates
            .iter()
            .find(|(name, _, _)| name == preferred)
        {
            let needed = ((target_housing - reserved_housing) / (*h_each).max(1)).max(1);
            let take = (*count).min(needed);
            if take > 0 {
                reserved.push((preferred.to_owned(), take));
                reserved_housing += take * *h_each;
            }
        }
    }
    let rationale = if reserved.is_empty() {
        "No dedicated small cleanup troops; rely on late hero/siege edge clear".to_owned()
    } else {
        let list_str = reserved
            .iter()
            .map(|(n, c)| format!("{c}x {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "Reserve {reserved_housing} housing ({list_str}) held until late cleared-edge stage on safe trailing/opposite flanks"
        )
    };
    CleanupDirective {
        reserved_units: reserved,
        reserved_housing,
        trigger_destruction_pct: 70.0,
        min_delay_after_main_s: 52.0,
        rationale,
    }
}

fn plan_spells(
    caps: &ArmyCapabilities,
    map: &TacticalMap,
    main_angle: f64,
    charge_side: &str,
    opener: &OpenerDirective,
    fireball_eq_needed: Option<u8>,
    skill_tier: TacticalSkillTier,
) -> Vec<SpellDirective> {
    let mut out = Vec::new();
    if opener.kind == OpenerKind::FireballWarden {
        if caps.invis_count > 0 && !opener.invis_mask_centers.is_empty() {
            out.push(SpellDirective {
                spell: "Invisibility Spell".to_owned(),
                count: (opener.invis_mask_centers.len() as i64).min(caps.invis_count),
                target_pos: opener.invis_mask_centers.first().copied(),
                target_key: Some(opener.target_key.clone()),
                trigger: "Mask interfering defenses immediately before Warden Fireball".to_owned(),
            });
        }
        let eq_to_use = fireball_eq_needed.map_or(caps.eq_count.min(2), |n| {
            (n as i64).min(caps.eq_count).min(2)
        });
        if eq_to_use > 0 {
            out.push(SpellDirective {
                spell: "Earthquake Spell".to_owned(),
                count: eq_to_use,
                target_pos: Some(opener.target_pos),
                target_key: Some(opener.target_key.clone()),
                trigger: "Follow-up Earthquake on Fireball impact to finish key defenses"
                    .to_owned(),
            });
        }
        if caps.recall_count > 0 {
            out.push(SpellDirective {
                spell: "Recall Spell".to_owned(),
                count: 1,
                target_pos: Some(opener.deploy_pos),
                target_key: None,
                trigger: "Recall Grand Warden + Healers after Fireball pocket clear and redeploy behind main push".to_owned(),
            });
        }
    }
    if opener.kind == OpenerKind::RcInvisCharge && caps.invis_count > 0 {
        let cadence = if caps.rc_has_spirit_fox {
            3.9 + 0.10 * skill_tier.reaction_delay()
        } else {
            3.6 + 0.10 * skill_tier.reaction_delay()
        };
        out.push(SpellDirective {
            spell: "Invisibility Spell".to_owned(),
            count: caps.invis_count,
            target_pos: opener.invis_offset_pos.or(Some(opener.target_pos)),
            target_key: None,
            trigger: format!(
                "Cast every {cadence:.1}s ({}) offset behind RC away from next defense; never cloak target",
                if caps.rc_has_spirit_fox {
                    "Spirit Fox synced"
                } else {
                    "standard RC cadence"
                }
            ),
        });
        if caps.recall_count > 0 {
            out.push(SpellDirective {
                spell: "Recall Spell".to_owned(),
                count: 1,
                target_pos: Some(opener.target_pos),
                target_key: None,
                trigger: "Recall RC before core/CC suicide or when Invis stock expires; redeploy with main push".to_owned(),
            });
        }
    }
    if opener.kind == OpenerKind::CloneBlimp && caps.clone_count > 0 {
        out.push(SpellDirective {
            spell: "Clone Spell".to_owned(),
            count: caps.clone_count,
            target_pos: Some(opener.target_pos),
            target_key: Some("th".to_owned()),
            trigger: "Drop Clone(s) + Rage immediately on Battle Blimp release in core".to_owned(),
        });
    }
    if opener.kind == OpenerKind::ZapOpen && caps.lightning_count >= 3 {
        out.push(SpellDirective {
            spell: "Lightning Spell".to_owned(),
            count: caps.lightning_count,
            target_pos: Some(opener.target_pos),
            target_key: Some(opener.target_key.clone()),
            trigger: "Opening Zap clear on aligned Air Defense / Sweeper cluster".to_owned(),
        });
    }
    if caps.overgrowth_count > 0 {
        if let Some((center, key, suppressed_dps)) =
            choose_flank_overgrowth(map, main_angle, charge_side)
        {
            out.push(SpellDirective {
                spell: "Overgrowth Spell".to_owned(),
                count: caps.overgrowth_count,
                target_pos: Some(center),
                target_key: Some(key.clone()),
                trigger: format!(
                    "Flank-only Overgrowth at ({:.1}, {:.1}) suppressing {:.0} DPS around {key} (>= 7.5t off main corridor, never covers TH)",
                    center.0, center.1, suppressed_dps
                ),
            });
        }
    }
    if caps.rage_count > 0 {
        out.push(SpellDirective {
            spell: "Rage Spell".to_owned(),
            count: caps.rage_count,
            target_pos: map.ability_dilemma.primary.as_ref().map(|z| z.center),
            target_key: None,
            trigger: "Core engagement rage when main push enters heavy DPS zone".to_owned(),
        });
    }
    if caps.totem_count > 0 {
        out.push(SpellDirective {
            spell: "Totem Spell".to_owned(),
            count: caps.totem_count,
            target_pos: map.ability_dilemma.primary.as_ref().map(|z| z.center),
            target_key: None,
            trigger: "Drop Totem on active core defenses when main push takes heavy fire"
                .to_owned(),
        });
    }
    if caps.freeze_count > 0 {
        out.push(SpellDirective {
            spell: "Freeze Spell".to_owned(),
            count: caps.freeze_count,
            target_pos: map.ability_dilemma.secondary.as_ref().map(|z| z.center),
            target_key: Some("inferno".to_owned()),
            trigger: "Freeze high-DPS Infernos / Monolith / Scattershots during core push"
                .to_owned(),
        });
    }
    if caps.poison_count > 0 {
        out.push(SpellDirective {
            spell: "Poison Spell".to_owned(),
            count: caps.poison_count,
            target_pos: map.cc_lure.as_ref().map(|c| c.cc_pos),
            target_key: Some("cc".to_owned()),
            trigger: "Drop Poison on defending CC troops / enemy heroes engaging main push"
                .to_owned(),
        });
    }
    if caps.heal_count > 0 {
        out.push(SpellDirective {
            spell: "Healing Spell".to_owned(),
            count: caps.heal_count,
            target_pos: map.ability_dilemma.secondary.as_ref().map(|z| z.center),
            target_key: None,
            trigger: "Heal main push through splash defenses / Giant Bomb core zones".to_owned(),
        });
    }
    if caps.haste_count > 0 {
        out.push(SpellDirective {
            spell: "Haste Spell".to_owned(),
            count: caps.haste_count,
            target_pos: None,
            target_key: None,
            trigger: "Accelerate Balloons through Air Defenses and sweepers".to_owned(),
        });
    }
    if caps.revive_count > 0 {
        out.push(SpellDirective {
            spell: "Revive Spell".to_owned(),
            count: caps.revive_count,
            target_pos: None,
            target_key: None,
            trigger: "Revive primary carry hero on KO during mid/late push".to_owned(),
        });
    }
    if caps.ice_block_count > 0 {
        out.push(SpellDirective {
            spell: "Ice Block Spell".to_owned(),
            count: caps.ice_block_count,
            target_pos: None,
            target_key: None,
            trigger: "Shield hero under heavy single-target/Monolith burst".to_owned(),
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
/// Locate the closest exterior deploy tile facing a visible Invisibility Spell Tower
/// (strictly from visible `TacticalMap` buildings — zero hidden-trap peeking!).
fn choose_invis_pretrigger_deploy(map: &TacticalMap, main_angle: f64) -> Option<(f64, f64)> {
    let mut best: Option<(f64, (f64, f64))> = None;
    for b in &map.buildings {
        if b.key != "st" || b.mode != Some(crate::layout::model::Mode::Invis) {
            continue;
        }
        let ang = (b.cy - VILLAGE_CENTER).atan2(b.cx - VILLAGE_CENTER);
        let align = angle_dist(ang, main_angle);
        // Prefer an Invis Tower along or flanking the main approach corridor.
        let dist_from_center = (b.cx - VILLAGE_CENTER).hypot(b.cy - VILLAGE_CENTER);
        let score = 10.0 - 2.0 * align + 0.15 * dist_from_center;
        let deploy = (
            (VILLAGE_CENTER + 22.5 * ang.cos()).clamp(-1.5, VILLAGE as f64 + 1.5),
            (VILLAGE_CENTER + 22.5 * ang.sin()).clamp(-1.5, VILLAGE as f64 + 1.5),
        );
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, deploy));
        }
    }
    best.map(|(_, pos)| pos)
}

fn choose_breach_deploy_pos(map: &TacticalMap, tile: Tile) -> (f64, f64) {
    let target = (tile.0 as f64 + 0.5, tile.1 as f64 + 0.5);
    if let Some(&(tx, ty)) = map.topology.perimeter_deploy_tiles.iter().min_by(|a, b| {
        let da = ((a.0 as f64 + 0.5) - target.0).hypot((a.1 as f64 + 0.5) - target.1);
        let db = ((b.0 as f64 + 0.5) - target.0).hypot((b.1 as f64 + 0.5) - target.1);
        da.total_cmp(&db)
    }) {
        return (tx as f64 + 0.5, ty as f64 + 0.5);
    }
    let ang = angle_from_center(target);
    (
        (VILLAGE_CENTER + 21.0 * ang.cos()).clamp(-1.5, VILLAGE as f64 + 1.5),
        (VILLAGE_CENTER + 21.0 * ang.sin()).clamp(-1.5, VILLAGE as f64 + 1.5),
    )
}

fn choose_zap_targets(map: &TacticalMap, main_angle: f64) -> Vec<(f64, f64)> {
    let mut ads: Vec<(f64, (f64, f64))> = map
        .buildings
        .iter()
        .filter(|b| b.key == "ad")
        .map(|ad| {
            // Bonus for ADs touching a Sweeper, Spell Tower, or key defense (Zap splash value).
            let splash_bonus: f64 = map
                .buildings
                .iter()
                .filter(|other| {
                    other.index != ad.index
                        && matches!(
                            other.key.as_str(),
                            "sweeper" | "st" | "inferno" | "scatter" | "xbow" | "firespitter"
                        )
                        && ad.center_dist(other) <= 4.0
                })
                .map(|o| if o.key == "sweeper" { 2.5 } else { 1.4 })
                .sum();
            // Prefer ADs along or flanking the main air approach corridor.
            let align = 1.0 - angle_dist(angle_from_center((ad.cx, ad.cy)), main_angle) / PI;
            (ad.value_weight + splash_bonus + 1.2 * align, (ad.cx, ad.cy))
        })
        .collect();
    ads.sort_by(|a, b| b.0.total_cmp(&a.0));
    ads.into_iter().take(3).map(|(_, pos)| pos).collect()
}

fn best_secondary_giant_arrow_pos(map: &TacticalMap) -> Option<(f64, f64)> {
    map.giant_arrow_rays
        .iter()
        .filter(|r| r.ad_hits + r.sweeper_hits + r.spell_tower_hits >= 2 || r.total_value >= 4.0)
        .max_by(|a, b| a.total_value.total_cmp(&b.total_value))
        .map(|r| r.deploy_pos)
}

fn build_decision(
    score: f64,
    opener: OpenerDirective,
    fireball_eq_needed: Option<u8>,
    same_axis: bool,
    caps: &ArmyCapabilities,
    map: &TacticalMap,
    skill_tier: TacticalSkillTier,
    rationale: String,
    recovery_branches: Vec<String>,
) -> CandidateDecision {
    let opener_angle = angle_from_center(opener.deploy_pos);
    let (main_angle, main_flow) = choose_main_sector(map, opener_angle, same_axis, caps.is_air);
    let (charge_side, flank_offset) = if same_axis {
        ("left", 0.72)
    } else {
        flank_geometry(main_angle, opener_angle)
    };
    let opposite_angle = if charge_side == "left" {
        (main_angle + flank_offset).rem_euclid(TAU)
    } else {
        (main_angle - flank_offset).rem_euclid(TAU)
    };
    let breach = if !caps.is_air && (caps.wall_breaker_count > 0 || caps.super_wb_count > 0) {
        choose_breach_node(map, main_angle)
    } else {
        None
    };
    let breach_deploy_pos = breach
        .as_ref()
        .map(|b| choose_breach_deploy_pos(map, b.tile));
    let giant_arrow_deploy_pos = if caps.has_giant_arrow {
        best_secondary_giant_arrow_pos(map)
    } else {
        None
    };
    let zap_targets = if caps.lightning_count >= 3 {
        choose_zap_targets(map, main_angle)
    } else {
        Vec::new()
    };
    let flinger_deploy_pos = if opener.kind == OpenerKind::FlameFlinger {
        Some(opener.deploy_pos)
    } else if caps.siege.as_deref() == Some("Flame Flinger") {
        choose_flinger_spot(map, opener_angle, main_angle)
    } else {
        None
    };
    let cleanup_positions = choose_cleanup_positions(map, main_angle, opener_angle);
    let invis_pretrigger_pos = if skill_tier == TacticalSkillTier::Casual {
        None
    } else {
        choose_invis_pretrigger_deploy(map, main_angle)
    };
    let spells = plan_spells(
        caps,
        map,
        main_angle,
        charge_side,
        &opener,
        fireball_eq_needed,
        skill_tier,
    );
    let cleanup = plan_cleanup(caps);
    let funnel = FunnelDirective {
        left_cut_angle_deg: (main_angle - flank_offset).rem_euclid(TAU).to_degrees(),
        right_cut_angle_deg: (main_angle + flank_offset).rem_euclid(TAU).to_degrees(),
        main_entry_angle_deg: main_angle.to_degrees(),
        l_shape_carved: !same_axis,
        rationale: format!(
            "Opener cuts {} flank ({}) while opposite flank clears {} ({}), funneling main push through {} (split={:.2}, moat={:.2})",
            charge_side,
            compass_label(opener_angle),
            if charge_side == "left" { "right" } else { "left" },
            compass_label(opposite_angle),
            compass_label(main_angle),
            main_flow.map_or(0.0, |f| f.split_index),
            main_flow.map_or(0.0, |f| f.moat_deflection),
        ),
    };
    CandidateDecision {
        score,
        main_angle,
        charge_side,
        flank_offset,
        opener,
        fireball_eq_needed,
        flinger_deploy_pos,
        breach_deploy_pos,
        giant_arrow_deploy_pos,
        paired_duke: None,
        zap_targets,
        invis_pretrigger_pos,
        cleanup_positions,
        funnel,
        breach,
        spells,
        cleanup,
        entry_rationale: rationale,
        recovery_branches,
    }
}

fn fireball_directive(fb: &FireballCandidate, _map: &TacticalMap) -> OpenerDirective {
    // Preserve exact `fb.warden_pos` so both `fb.invis_centers` masking geometry
    // and survivable `warden_dps_exposure` stay consistent with the Fireball center.
    let deploy_pos = fb.warden_pos;
    OpenerDirective {
        kind: OpenerKind::FireballWarden,
        deploy_pos,
        target_pos: fb.target_pos,
        target_key: fb.target_key.clone(),
        invis_mask_centers: fb.invis_centers.clone(),
        invis_offset_pos: None,
        spirit_fox_synced: false,
        expected_value: fb.total_value,
        summary: format!(
            "Warden Walk from {} ({:.1},{:.1}) -> Fireball {} at ({:.1},{:.1}) using {} Invis + {} EQ (kills {} key defs, value {:.1})",
            compass_label(angle_from_center(deploy_pos)),
            deploy_pos.0,
            deploy_pos.1,
            fb.target_key,
            fb.target_pos.0,
            fb.target_pos.1,
            fb.invis_needed,
            fb.eq_needed,
            fb.killed_key_defenses.len(),
            fb.total_value,
        ),
    }
}

/// Stars' Hydra and Ninj's Throwers cut opposite sides before the main wave.
/// Keep this proposal separate from ordinary candidates so visible rollouts
/// compare the two openings without adding a synthetic score bonus.
pub(super) fn paired_decision(
    caps: &ArmyCapabilities,
    map: &TacticalMap,
    tier: TacticalSkillTier,
) -> Option<CandidateDecision> {
    if !caps.has_giant_arrow || !caps.has_rocket_backpack {
        return None;
    }
    let pair = map
        .giant_arrow_rays
        .iter()
        .enumerate()
        .filter_map(|(i, ray)| {
            let (angle, _) =
                choose_main_sector(map, angle_from_center(ray.deploy_pos), false, caps.is_air);
            map.paired_opening(i, Some(angle), caps.is_air)
        })
        .max_by(|a, b| a.cmp_value(b))?;
    let ray = &map.giant_arrow_rays[pair.ray];
    let mut opener = giant_arrow_directive(ray);
    if ray.ad_hits == 0 {
        opener.target_key = if ray.sweeper_hits > 0 {
            "sweeper"
        } else if ray.spell_tower_hits > 0 {
            "st"
        } else {
            "anchor"
        }
        .to_owned();
    }
    let rationale = format!(
        "Queen from {}, Duke from {}. The opening projects {} removals before movement and repairs.",
        compass_label(angle_from_center(ray.deploy_pos)),
        compass_label(angle_from_center(pair.duke)),
        pair.removed.len(),
    );
    let mut decision = build_decision(
        ray.total_value,
        opener,
        None,
        false,
        caps,
        map,
        tier,
        rationale,
        Vec::new(),
    );
    decision.paired_duke = Some(pair.duke);
    let mut left = angle_from_center(ray.deploy_pos)
        .to_degrees()
        .rem_euclid(360.);
    let mut right = angle_from_center(pair.duke).to_degrees().rem_euclid(360.);
    if decision.charge_side == "right" {
        std::mem::swap(&mut left, &mut right);
    }
    decision.funnel.left_cut_angle_deg = left;
    decision.funnel.right_cut_angle_deg = right;
    decision.funnel.rationale = decision.entry_rationale.clone();
    Some(decision)
}

fn giant_arrow_directive(ray: &GiantArrowRay) -> OpenerDirective {
    let target_pos = (
        ray.deploy_pos.0 + 18.0 * ray.dir.0,
        ray.deploy_pos.1 + 18.0 * ray.dir.1,
    );
    let target_key = if ray.ad_hits > 0 {
        "ad"
    } else if ray.sweeper_hits > 0 {
        "sweeper"
    } else if ray.spell_tower_hits > 0 {
        "st"
    } else {
        "ad"
    };
    OpenerDirective {
        kind: OpenerKind::GiantArrowQueen,
        deploy_pos: ray.deploy_pos,
        target_pos,
        target_key: target_key.to_owned(),
        invis_mask_centers: Vec::new(),
        invis_offset_pos: None,
        spirit_fox_synced: false,
        expected_value: ray.total_value,
        summary: format!(
            "Deploy Queen at {} ({:.1},{:.1}) anchored on {} -> Giant Arrow hits {} AD, {} Sweeper, {} Spell Tower (value {:.1})",
            compass_label(angle_from_center(ray.deploy_pos)),
            ray.deploy_pos.0,
            ray.deploy_pos.1,
            ray.anchor_key,
            ray.ad_hits,
            ray.sweeper_hits,
            ray.spell_tower_hits,
            ray.total_value,
        ),
    }
}

fn rc_corridor_directive(
    rc: &RcChargeCorridor,
    map: &TacticalMap,
    spirit_fox: bool,
) -> OpenerDirective {
    let first_def = rc
        .defenses_cleared
        .first()
        .and_then(|&idx| map.buildings.get(idx));
    let target_pos = first_def.map_or((VILLAGE_CENTER, VILLAGE_CENTER), |b| (b.cx, b.cy));
    let target_key = first_def.map_or_else(|| "defense".to_owned(), |b| b.key.clone());
    // Compute behind-RC Invis offset (1.8 tiles back toward entry_pos from RC's
    // target vector so Invis covers RC without cloaking the next defense).
    let dx = rc.entry_pos.0 - target_pos.0;
    let dy = rc.entry_pos.1 - target_pos.1;
    let d = dx.hypot(dy).max(1.0);
    let invis_offset = (target_pos.0 + 1.8 * dx / d, target_pos.1 + 1.8 * dy / d);
    OpenerDirective {
        kind: OpenerKind::RcInvisCharge,
        deploy_pos: rc.entry_pos,
        target_pos,
        target_key,
        invis_mask_centers: Vec::new(),
        invis_offset_pos: Some(invis_offset),
        spirit_fox_synced: spirit_fox,
        expected_value: rc.weighted_value_killed,
        summary: format!(
            "RC Electro-Boots charge at {} ({:.1},{:.1}) clearing {} defs ({} key, L-funnel {:.1}, value {:.1}); Invis offset behind RC ({})",
            compass_label(angle_from_center(rc.entry_pos)),
            rc.entry_pos.0,
            rc.entry_pos.1,
            rc.defenses_cleared.len(),
            rc.key_defenses_cleared.len(),
            rc.l_shape_funnel_score,
            rc.weighted_value_killed,
            if spirit_fox {
                "Spirit Fox 3.9s cadence"
            } else {
                "3.6s cadence"
            },
        ),
    }
}

fn blimp_directive(path: &BlimpPath) -> OpenerDirective {
    OpenerDirective {
        kind: OpenerKind::CloneBlimp,
        deploy_pos: path.entry_pos,
        target_pos: path.target_pos,
        target_key: if path.targets_th { "th" } else { "core" }.to_owned(),
        invis_mask_centers: Vec::new(),
        invis_offset_pos: None,
        spirit_fox_synced: false,
        expected_value: path.payload_value,
        summary: format!(
            "Blimp from {} ({:.1},{:.1}) -> {} ({:.1},{:.1}): {} sweeper / {} firespitter conflicts, safety {:.1}",
            compass_label(angle_from_center(path.entry_pos)),
            path.entry_pos.0,
            path.entry_pos.1,
            if path.targets_th { "TH" } else { "Core" },
            path.target_pos.0,
            path.target_pos.1,
            path.sweeper_hits,
            path.firespitter_hits,
            path.safety_score,
        ),
    }
}

fn log_launcher_directive(ray: &LogLauncherRay) -> OpenerDirective {
    OpenerDirective {
        kind: OpenerKind::LogLauncher,
        deploy_pos: ray.entry_pos,
        target_pos: ray.target_pos,
        target_key: "th".to_owned(),
        invis_mask_centers: Vec::new(),
        invis_offset_pos: None,
        spirit_fox_synced: false,
        expected_value: ray.value_score,
        summary: format!(
            "Log Launcher from {} ({:.1},{:.1}) -> TH piercing {} walls and {} key defenses (score {:.1})",
            compass_label(angle_from_center(ray.entry_pos)),
            ray.entry_pos.0,
            ray.entry_pos.1,
            ray.walls_pierced,
            ray.key_defenses_hit.len(),
            ray.value_score,
        ),
    }
}

fn flame_flinger_directive(spot: &FlameFlingerSpot) -> OpenerDirective {
    OpenerDirective {
        kind: OpenerKind::FlameFlinger,
        deploy_pos: spot.deploy_pos,
        target_pos: spot.deploy_pos,
        target_key: "flank".to_owned(),
        invis_mask_centers: Vec::new(),
        invis_offset_pos: None,
        spirit_fox_synced: false,
        expected_value: spot.safe_value,
        summary: format!(
            "Flame Flinger drop at {} ({:.1},{:.1}): {} long-range threats, clears {} buildings ({} key, safe value {:.1})",
            compass_label(angle_from_center(spot.deploy_pos)),
            spot.deploy_pos.0,
            spot.deploy_pos.1,
            spot.threatening_defenses,
            spot.reachable_buildings.len(),
            spot.reachable_key_defenses.len(),
            spot.safe_value,
        ),
    }
}

/// Rank and deduplicate up to `k` genuinely distinct base-specific tactical
/// decisions strictly from `TacticalMap` + `ArmyCapabilities`.
pub fn select_candidate_decisions(
    caps: &ArmyCapabilities,
    map: &TacticalMap,
    skill_tier: TacticalSkillTier,
    k: usize,
) -> Vec<CandidateDecision> {
    let target_k = k.clamp(1, 12);
    let mut raw: Vec<CandidateDecision> = Vec::new();

    // 1. Fireball Warden candidates (exact closest-defense + 0/1/2 Invis).
    //    Gate out low-value / non-key outer snipes (e.g. isolated Mortar value 5.2).
    if caps.has_fireball {
        let mut fbs: Vec<&FireballCandidate> = map
            .fireball_candidates
            .iter()
            .filter(|fb| {
                (fb.invis_needed as i64) <= caps.invis_count
                    && fb.total_value >= FIREBALL_MIN_VALUE
                    && (!fb.killed_key_defenses.is_empty()
                        || fb.hits_cc
                        || fb.hits_th
                        || map
                            .buildings
                            .get(fb.target_index)
                            .is_some_and(|b| b.is_key_defense))
            })
            .collect();
        fbs.sort_by(|a, b| b.net_score.total_cmp(&a.net_score));
        for fb in fbs.into_iter().take(4) {
            let dir = fireball_directive(fb, map);
            let rationale = format!(
                "Fireball Warden targets {} (value {:.1}, {} Invis, {} EQ) then carves L-shape main entry",
                fb.target_key, fb.total_value, fb.invis_needed, fb.eq_needed
            );
            raw.push(build_decision(
                35.0 + fb.net_score,
                dir,
                Some(fb.eq_needed),
                false,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "If hidden Tesla shifts closest-defense before Fireball, drop 1 extra Invis on Tesla".to_owned(),
                    "If Warden takes early single-target burst, cast Ice Block or Recall early".to_owned(),
                ],
            ));
        }
    }

    // 2. RC Invis-Charge candidates (Electro Boots + Invis).
    if caps.has_hero("Royal Champion")
        && (caps.has_electro_boots || caps.invis_count >= 4)
        && caps.invis_count >= 3
    {
        let mut rcs: Vec<&RcChargeCorridor> = map.rc_charge_corridors.iter().collect();
        rcs.sort_by(|a, b| b.net_score.total_cmp(&a.net_score));
        for rc in rcs.into_iter().take(4) {
            let dir = rc_corridor_directive(rc, map, caps.rc_has_spirit_fox);
            let rationale = format!(
                "RC Invis-Charge carves {} corridor (value {:.1}, L-funnel {:.1}) before the main push",
                compass_label(angle_from_center(rc.entry_pos)),
                rc.weighted_value_killed,
                rc.l_shape_funnel_score,
            );
            let rc_base = if caps.is_air && caps.invis_count >= 5 {
                36.0
            } else {
                32.0
            };
            raw.push(build_decision(
                rc_base + rc.net_score,
                dir,
                None,
                false,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "If RC pulls defensive CC or hits 2x2 Giant Bomb stack, Recall immediately"
                        .to_owned(),
                    "If RC path veers onto Single Inferno / Monolith, freeze or early-ability"
                        .to_owned(),
                ],
            ));
        }
    }

    // 3. Battle Blimp / Clone-Blimp Hydra candidates (Sweeper-aware).
    //    Reject suicidal Blimp lanes (`safety_score <= 0.1`) so armies pick an alternative opener.
    if caps.siege.as_deref() == Some("Battle Blimp") {
        let mut blimps: Vec<&BlimpPath> = map
            .blimp_paths
            .iter()
            .filter(|p| p.safety_score > BLIMP_MIN_SAFETY)
            .collect();
        blimps.sort_by(|a, b| {
            let sa = 18.0 * a.safety_score + 0.25 * a.payload_value;
            let sb = 18.0 * b.safety_score + 0.25 * b.payload_value;
            sb.total_cmp(&sa)
        });
        for path in blimps.into_iter().take(4) {
            let dir = blimp_directive(path);
            let safety_term = 14.0 * path.safety_score
                - if path.safety_score < 0.35 {
                    16.0 * (0.35 - path.safety_score)
                } else {
                    0.0
                };
            let bonus = if caps.clone_count > 0 {
                22.0
            } else if caps.is_air {
                16.0
            } else {
                10.0
            };
            let rationale = format!(
                "Sweeper-safe Blimp lane from {} ({} sweeper hits, safety {:.2}) escorted by Warden Eternal Tome",
                compass_label(angle_from_center(path.entry_pos)),
                path.sweeper_hits,
                path.safety_score,
            );
            raw.push(build_decision(
                bonus + safety_term + 0.25 * path.payload_value,
                dir,
                None,
                true,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "If Tornado Trap stalls Blimp short of TH, release early inside Eternal Tome and drop Clone/Rage".to_owned(),
                    "If SAMs chip Blimp early, pop Eternal Tome before HP drops below 40%".to_owned(),
                ],
            ));
        }
    }

    // 4. Giant Arrow Queen opening candidates (legal exterior deploy -> AD/Sweeper/ST sweep).
    if caps.has_giant_arrow {
        let mut rays: Vec<&GiantArrowRay> = map.giant_arrow_rays.iter().collect();
        let ray_invis_bonus = |ray: &GiantArrowRay| -> f64 {
            let hits_invis = ray.hit_buildings.iter().any(|&idx| {
                map.buildings.get(idx).is_some_and(|b| {
                    b.key == "st" && b.mode == Some(crate::layout::model::Mode::Invis)
                })
            });
            if hits_invis {
                4.5
            } else {
                0.0
            }
        };
        rays.sort_by(|a, b| {
            (b.total_value + ray_invis_bonus(b)).total_cmp(&(a.total_value + ray_invis_bonus(a)))
        });
        for ray in rays.into_iter().take(4) {
            let dir = giant_arrow_directive(ray);
            let multi_bonus = if ray.ad_hits + ray.sweeper_hits + ray.spell_tower_hits >= 2 {
                3.5
            } else {
                0.0
            };
            let bonus =
                (if caps.is_air { 30.0 } else { 14.0 }) + ray_invis_bonus(ray) + multi_bonus;
            let rationale = format!(
                "Giant Arrow from {} through {} hits {} AD + {} Sweeper + {} Spell Tower before main sweep",
                compass_label(angle_from_center(ray.deploy_pos)),
                ray.anchor_key,
                ray.ad_hits,
                ray.sweeper_hits,
                ray.spell_tower_hits,
            );
            raw.push(build_decision(
                bonus + ray.total_value,
                dir,
                None,
                false,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "If corner Tesla redirects Queen off the anchor building, fire Giant Arrow immediately once aligned".to_owned(),
                    "Keep main air wave behind remaining Air Sweeper cones".to_owned(),
                ],
            ));
        }
    }

    // 5. Log Launcher candidates.
    if caps.siege.as_deref() == Some("Log Launcher") {
        let mut logs: Vec<&LogLauncherRay> = map.log_launcher_rays.iter().collect();
        logs.sort_by(|a, b| b.value_score.total_cmp(&a.value_score));
        for ray in logs.into_iter().take(3) {
            let dir = log_launcher_directive(ray);
            let rationale = format!(
                "Log Launcher from {} opens {} walls straight into TH hitting {} key defenses",
                compass_label(angle_from_center(ray.entry_pos)),
                ray.walls_pierced,
                ray.key_defenses_hit.len(),
            );
            raw.push(build_decision(
                22.0 + ray.value_score,
                dir,
                None,
                true,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "Tank Log Launcher with Ice Golem / main smash so logs open inner core walls"
                        .to_owned(),
                ],
            ));
        }
    }

    // 6. Flame Flinger candidates.
    if caps.siege.as_deref() == Some("Flame Flinger") {
        let mut spots: Vec<&FlameFlingerSpot> = map.flame_flinger_spots.iter().collect();
        spots.sort_by(|a, b| b.safe_value.total_cmp(&a.safe_value));
        for spot in spots.into_iter().take(3) {
            let dir = flame_flinger_directive(spot);
            let rationale = format!(
                "Safe Flame Flinger at {} ({} threats, safe value {:.1}) carves one full flank before main push",
                compass_label(angle_from_center(spot.deploy_pos)),
                spot.threatening_defenses,
                spot.safe_value,
            );
            raw.push(build_decision(
                24.0 + spot.safe_value,
                dir,
                None,
                false,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "Test Flame Flinger drop with 1 troop/hero to pop corner Teslas or Skeleton Traps".to_owned(),
                ],
            ));
        }
    }

    // 7. Queen Charge candidates (AQ + >= 4 Healers).
    //    Steeply penalize >1200 DPS entry corners in both sorting AND final score.
    if caps.has_hero("Archer Queen") && caps.healer_count >= 4 {
        let qc_score = |flow: &SectorFlow| -> f64 {
            sector_flow_score(flow, false, map) - qc_entry_dps_penalty(flow.entry_dps_12)
        };
        let mut flows: Vec<&SectorFlow> = map.sector_flows.iter().collect();
        flows.sort_by(|a, b| qc_score(b).total_cmp(&qc_score(a)));
        for flow in flows.into_iter().take(3) {
            let dir = OpenerDirective {
                kind: OpenerKind::QueenCharge,
                deploy_pos: flow.entry_pos,
                target_pos: map
                    .cc_lure
                    .as_ref()
                    .map_or((VILLAGE_CENTER, VILLAGE_CENTER), |c| c.cc_pos),
                target_key: "cc".to_owned(),
                invis_mask_centers: Vec::new(),
                invis_offset_pos: None,
                spirit_fox_synced: false,
                expected_value: 14.0,
                summary: format!(
                    "Queen Charge entry at {} ({:.1},{:.1}) targeting CC / core compartment (entry DPS {:.0})",
                    compass_label(angle_from_center(flow.entry_pos)),
                    flow.entry_pos.0,
                    flow.entry_pos.1,
                    flow.entry_dps_12,
                ),
            };
            let rationale = format!(
                "Queen Charge at low-burst {} sector ({:.0} entry DPS) secures CC + TH/core pocket, carving L-path for main wave",
                compass_label(angle_from_center(flow.entry_pos)),
                flow.entry_dps_12,
            );
            raw.push(build_decision(
                23.0 + qc_score(flow),
                dir,
                None,
                false,
                caps,
                map,
                skill_tier,
                rationale,
                vec![
                    "Drop Rage + Poison immediately on enemy CC engagement; Freeze Single Inferno / Monolith".to_owned(),
                ],
            ));
        }
    }

    // 8. Zap / Lightning opening candidates (for Zap Dragons / Zap E-Drag).
    if caps.lightning_count >= 4 {
        let ad_positions: Vec<(f64, f64)> = map
            .buildings
            .iter()
            .filter(|b| b.key == "ad")
            .map(|b| (b.cx, b.cy))
            .collect();
        let target_pos = ad_positions
            .first()
            .copied()
            .unwrap_or((VILLAGE_CENTER, VILLAGE_CENTER));
        let mut flows: Vec<&SectorFlow> = map.sector_flows.iter().collect();
        flows.sort_by(|a, b| {
            sector_flow_score(b, true, map).total_cmp(&sector_flow_score(a, true, map))
        });
        for flow in flows.into_iter().take(2) {
            let dir = OpenerDirective {
                kind: OpenerKind::ZapOpen,
                deploy_pos: flow.entry_pos,
                target_pos,
                target_key: "ad".to_owned(),
                invis_mask_centers: Vec::new(),
                invis_offset_pos: None,
                spirit_fox_synced: false,
                expected_value: 12.0,
                summary: format!(
                    "Zap exposed Air Defenses then launch air wave behind Sweepers from {} ({:.1},{:.1})",
                    compass_label(angle_from_center(flow.entry_pos)),
                    flow.entry_pos.0,
                    flow.entry_pos.1,
                ),
            };
            raw.push(build_decision(
                20.0 + sector_flow_score(flow, true, map),
                dir,
                None,
                true,
                caps,
                map,
                skill_tier,
                format!(
                    "Zap removes key ADs; air wave enters {} behind opposing Air Sweepers",
                    compass_label(angle_from_center(flow.entry_pos)),
                ),
                vec!["Save Freeze / Eternal Tome for TH weapon and Multi-Inferno core".to_owned()],
            ));
        }
    }

    // 9. Direct SectorFlow L-shape push diversity candidates (guarantees K distinct
    //    base-adaptive approaches even for pure smash or E-Drag builds).
    let mut flows: Vec<&SectorFlow> = map.sector_flows.iter().collect();
    flows.sort_by(|a, b| {
        sector_flow_score(b, caps.is_air, map).total_cmp(&sector_flow_score(a, caps.is_air, map))
    });
    for flow in flows.into_iter().take(8) {
        let dir = OpenerDirective {
            kind: OpenerKind::DirectSmash,
            deploy_pos: flow.entry_pos,
            target_pos: (VILLAGE_CENTER, VILLAGE_CENTER),
            target_key: "th".to_owned(),
            invis_mask_centers: Vec::new(),
            invis_offset_pos: None,
            spirit_fox_synced: false,
            expected_value: sector_flow_score(flow, caps.is_air, map).max(0.0),
            summary: format!(
                "Direct L-funnel smash from {} ({:.1},{:.1}) (hops_th={:?}, moat={:.2}, split={:.2})",
                compass_label(angle_from_center(flow.entry_pos)),
                flow.entry_pos.0,
                flow.entry_pos.1,
                flow.hops_to_th,
                flow.moat_deflection,
                flow.split_index,
            ),
        };
        raw.push(build_decision(
            10.0 + sector_flow_score(flow, caps.is_air, map),
            dir,
            None,
            true,
            caps,
            map,
            skill_tier,
            format!(
                "Cleanest pathing corridor at {} minimizing moat deflection ({:.2}) and split ({:.2})",
                compass_label(angle_from_center(flow.entry_pos)),
                flow.moat_deflection,
                flow.split_index,
            ),
            vec![
                "Use Eternal Tome / Totem on first high-DPS killbox; hold Freeze for backend core".to_owned(),
            ],
        ));
    }

    // Sort highest tactical score first, then pick K genuinely distinct
    // candidates (enforcing angular/opener diversity so we don't emit K copies
    // of the exact same entry side!).
    raw.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut chosen: Vec<CandidateDecision> = Vec::with_capacity(target_k);
    for cand in &raw {
        if chosen.len() >= target_k {
            break;
        }
        let duplicate = chosen.iter().any(|prev| {
            prev.opener.kind == cand.opener.kind
                && angle_dist(prev.main_angle, cand.main_angle) < 0.42
                && angle_dist(
                    angle_from_center(prev.opener.deploy_pos),
                    angle_from_center(cand.opener.deploy_pos),
                ) < 0.42
        });
        if !duplicate {
            chosen.push(cand.clone());
        }
    }
    // Fill any remaining slots up to `target_k` with relaxed angular threshold.
    for cand in raw {
        if chosen.len() >= target_k {
            break;
        }
        let too_close = chosen
            .iter()
            .any(|prev| angle_dist(prev.main_angle, cand.main_angle) < 0.25);
        if !too_close {
            chosen.push(cand);
        }
    }
    chosen
}
