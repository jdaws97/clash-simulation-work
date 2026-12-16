//! Strict Pro Structural Hygiene & Anti-Dissection Audit + ASCII Renderer.
//!
//! Measures every single architectural flaw that ruined old bases — directly comparable
//! side-by-side against real competitive bases (`rb02`, `real-l1x`, `real-l3x`):
//! - Exact 325 walls & 0 interior spawn holes
//! - 0 `2x2` wall blobs & 0 `1-tile` parallel double-wall alleys & 0 interior wall stubs
//! - Interior tanking storages (`>= 3`), interior Builder Huts (`>= 3`), integrated minor defs (`>= 3`)
//! - Archer Queen 5-tile wall standoff discipline (core defenses NOT freely snipeable!)
//! - Anti-Fireball 0-invis value ceiling, Anti-Giant-Arrow AD/air cap, Unlureable CC
//! - Zero trap clumping (`GB <= 2`, `Spring <= 2`, `AirBomb <= 3`, `SAM <= 3` within `r <= 4.5`)
//! - Decoy 2x2 interior gap count (24h-prep trap ambiguity!)
//! - Contour-hugging trash ring (penalizes hollow grass moats & detached border frames!)

use std::collections::VecDeque;

use clash_data::catalog::Catalog;
use clash_layout::model::Layout;
use clash_layout::tactical::TacticalMap;

use crate::genome::VILLAGE;

#[derive(Clone, Debug, serde::Serialize)]
pub struct ProHygieneReport {
    pub wall_count: usize,
    pub hole_tiles: usize,
    pub wall_2x2_blobs: usize,
    pub wall_1tile_alleys: usize,
    pub wall_interior_stubs: usize,
    pub border_wall_dots: usize,
    pub closed_compartments: usize,
    pub interior_storages: usize,
    pub interior_builder_huts: usize,
    pub interior_minor_defs: usize,
    pub interior_core_defs: usize,
    pub interior_trash_bldgs: usize,
    pub rim_key_defs: usize,
    pub edge_border_buildings: usize,
    /// Number of key core defenses (`th, mono, scatter, inferno, firespitter, st`)
    /// whose footprint edge is within `<= 4.5` tiles of exterior walkable ground!
    pub queen_snipeable_core_defs: usize,
    pub total_core_defs: usize,
    pub max_gb_cluster_r4: usize,
    pub max_spring_cluster_r4: usize,
    pub max_ab_cluster_r4: usize,
    pub max_sam_cluster_r4: usize,
    pub airbombs_near_ad: usize,
    pub decoy_2x2_gaps: usize,
    pub max_fireball_0invis_value: f64,
    pub max_arrow_ad_hits: usize,
    /// Maximum Air Defenses touched by a single modeled center-directed dash.
    pub max_backpack_ad_hits: usize,
    pub max_arrow_air_hits: usize,
    pub cc_deploy_dist: f64,
    pub cc_lureable: bool,
    pub max_flame_flinger_value: f64,
    pub ability_dilemma_ratio: f64,
    pub passed: bool,
    pub failures: Vec<String>,
    pub hygiene_score: f64,
}

fn building_size(key: &str) -> i32 {
    match key {
        "th" | "camp" | "workshop" | "herohall" => 4,
        "inferno" | "st" | "sweeper" | "bh" | "banner" | "tesla" | "bob" => 2,
        _ => 3,
    }
}

fn max_cluster(pts: &[(f64, f64)], radius: f64) -> usize {
    let r2 = radius * radius;
    let mut best = 0;
    for &(ax, ay) in pts {
        let c = pts
            .iter()
            .filter(|&&(bx, by)| (ax - bx).powi(2) + (ay - by).powi(2) <= r2)
            .count();
        if c > best {
            best = c;
        }
    }
    best
}

type Grid = [[bool; VILLAGE as usize]; VILLAGE as usize];

/// Flood all ground reachable without breaking walls, including open compartments.
/// Ignore building occupancy because an attacker can clear funnel buildings first.
pub(crate) fn exterior_ground(wall_grid: &Grid) -> Grid {
    // 3. Flood-fill exterior ground (4-neighbor, walls block) to classify closed interior vs exterior
    let mut exterior = [[false; VILLAGE as usize]; VILLAGE as usize];
    let mut q = VecDeque::new();
    for i in 0..VILLAGE {
        for &(sx, sy) in &[(i, 0), (i, VILLAGE - 1), (0, i), (VILLAGE - 1, i)] {
            if !wall_grid[sy as usize][sx as usize] && !exterior[sy as usize][sx as usize] {
                exterior[sy as usize][sx as usize] = true;
                q.push_back((sx, sy));
            }
        }
    }
    while let Some((x, y)) = q.pop_front() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = x + dx;
            let ny = y + dy;
            if (0..VILLAGE).contains(&nx)
                && (0..VILLAGE).contains(&ny)
                && !wall_grid[ny as usize][nx as usize]
                && !exterior[ny as usize][nx as usize]
            {
                exterior[ny as usize][nx as usize] = true;
                q.push_back((nx, ny));
            }
        }
    }

    exterior
}

pub(crate) fn protected_core(key: &str) -> bool {
    matches!(
        key,
        "th" | "mono" | "scatter" | "inferno" | "firespitter" | "st"
    )
}

/// Detailed Spell Tower aura audit:
/// - `covered`: defenses/core buildings reached by the Spell Tower's exact simulator aura
/// - `inner_covered`: defenses/core buildings whose centers sit cleanly inside the visual ring
///   (`<= 5.0t` for Rage, `<= 4.5t` for Invis, `<= 6.5t` for Poison/EQ)
/// - `storage_intrusions`: non-defensive Storages (`gs`/`es`/`ds`) wasting tiles inside a
///   Rage (`<= 5.0t` center) or Invis (`<= 4.5t` center) Spell Tower ring.
pub fn spell_tower_aura_stats(
    layout: &Layout,
    st: &clash_layout::model::BuildingPlacement,
    catalog: &Catalog,
) -> (usize, usize, usize, bool) {
    let sx = st.position.0 as f64 + 1.0;
    let sy = st.position.1 as f64 + 1.0;
    let mode = st.mode.unwrap_or(clash_layout::model::Mode::Rage);
    let mut count = 0usize;
    let mut inner_count = 0usize;
    let mut storage_intrusions = 0usize;
    let mut covers_th = false;
    for b in &layout.buildings {
        if b.id == st.id {
            continue;
        }
        let s = building_size(&b.key) as f64;
        let bx = b.position.0 as f64 + s * 0.5;
        let by = b.position.1 as f64 + s * 0.5;
        let center_d = (bx - sx).hypot(by - sy);

        if matches!(b.key.as_str(), "gs" | "es" | "ds") {
            let intrudes = match mode {
                clash_layout::model::Mode::Rage => center_d <= 5.0,
                clash_layout::model::Mode::Invis => center_d <= 4.5,
                _ => false,
            };
            if intrudes {
                storage_intrusions += 1;
            }
            continue;
        }

        let eligible = match mode {
            clash_layout::model::Mode::Invis => matches!(
                b.key.as_str(),
                "th" | "cc"
                    | "mono"
                    | "scatter"
                    | "firespitter"
                    | "inferno"
                    | "mgt"
                    | "crafting"
                    | "xbow"
                    | "ric"
                    | "mat"
                    | "ad"
            ),
            _ => matches!(
                b.key.as_str(),
                "th" | "mono"
                    | "scatter"
                    | "firespitter"
                    | "inferno"
                    | "mgt"
                    | "crafting"
                    | "xbow"
                    | "ric"
                    | "mat"
                    | "ad"
                    | "bt"
                    | "wt"
                    | "at"
            ),
        };
        if !eligible {
            continue;
        }
        let reached = match mode {
            clash_layout::model::Mode::Rage | clash_layout::model::Mode::Invis => {
                crate::packer::tower_reaches(
                    mode,
                    bx - sx,
                    by - sy,
                    crate::packer::half_hit(catalog, &b.key, s as i32),
                )
            }
            _ => center_d <= 6.5,
        };
        if reached {
            count += 1;
            let inner_r = match mode {
                clash_layout::model::Mode::Invis => 4.5,
                clash_layout::model::Mode::Rage => 5.0,
                _ => 6.5,
            };
            if center_d <= inner_r {
                inner_count += 1;
            }
            if b.key == "th" {
                covers_th = true;
            }
        }
    }
    (count, inner_count, storage_intrusions, covers_th)
}

/// Count how many key defenses/core structures fall inside a Spell Tower's effective aura
/// using exact simulator geometry (Rage: 5.0t hitbox edge; Invis: 4.5t center; Poison/EQ: 6.5t core zone).
/// Returns `(covered_count, covers_town_hall)`.
pub fn spell_tower_covered_count(
    layout: &Layout,
    st: &clash_layout::model::BuildingPlacement,
    catalog: &Catalog,
) -> (usize, bool) {
    let (count, _, _, covers_th) = spell_tower_aura_stats(layout, st, catalog);
    (count, covers_th)
}

/// True when every Spell Tower on the layout covers a strong multi-defense cluster
/// with ZERO Elixir/Gold/DE Storages wasting tiles inside a Rage or Invis aura:
/// - Rage: >= 4 defenses within 5.0t hitbox edge, >= 2 defense centers inside 5.0t, 0 storages inside 5.0t
/// - Invis: >= 3 core buildings within 4.5t center, 0 storages inside 4.5t
/// - Poison / EQ: >= 3 defenses within 6.5t core engagement zone
pub fn spell_towers_have_good_coverage(layout: &Layout, catalog: &Catalog) -> bool {
    layout.buildings.iter().filter(|b| b.key == "st").all(|st| {
        let (cnt, inner, storages, _has_th) = spell_tower_aura_stats(layout, st, catalog);
        match st.mode.unwrap_or(clash_layout::model::Mode::Rage) {
            clash_layout::model::Mode::Rage => cnt >= 4 && inner >= 2 && storages == 0,
            clash_layout::model::Mode::Invis => cnt >= 3 && storages == 0,
            _ => cnt >= 3,
        }
    })
}

/// Compute exact structural hygiene + tactical anti-dissection metrics for ANY `Layout`
/// (works identically on our generated bases AND on real pro reference bases!).
pub fn audit_layout(layout: &Layout, catalog: &Catalog) -> ProHygieneReport {
    let mut wall_grid = [[false; VILLAGE as usize]; VILLAGE as usize];
    for w in &layout.walls {
        let (x, y) = w.position;
        if (0..VILLAGE).contains(&x) && (0..VILLAGE).contains(&y) {
            wall_grid[y as usize][x as usize] = true;
        }
    }

    // 1. 2x2 solid wall blobs
    let mut wall_2x2_blobs = 0;
    for y in 0..(VILLAGE - 1) {
        for x in 0..(VILLAGE - 1) {
            if wall_grid[y as usize][x as usize]
                && wall_grid[y as usize][(x + 1) as usize]
                && wall_grid[(y + 1) as usize][x as usize]
                && wall_grid[(y + 1) as usize][(x + 1) as usize]
            {
                wall_2x2_blobs += 1;
            }
        }
    }

    // 2. 1-tile parallel double-wall alleys (empty tile sandwiched between parallel wall runs)
    let mut wall_1tile_alleys = 0;
    for y in 1..(VILLAGE - 1) {
        for x in 1..(VILLAGE - 1) {
            if wall_grid[y as usize][x as usize] {
                continue;
            }
            let h_alley = wall_grid[(y - 1) as usize][x as usize]
                && wall_grid[(y + 1) as usize][x as usize]
                && ((wall_grid[(y - 1) as usize][(x - 1) as usize]
                    && wall_grid[(y + 1) as usize][(x - 1) as usize])
                    || (wall_grid[(y - 1) as usize][(x + 1) as usize]
                        && wall_grid[(y + 1) as usize][(x + 1) as usize]));
            let v_alley = wall_grid[y as usize][(x - 1) as usize]
                && wall_grid[y as usize][(x + 1) as usize]
                && ((wall_grid[(y - 1) as usize][(x - 1) as usize]
                    && wall_grid[(y - 1) as usize][(x + 1) as usize])
                    || (wall_grid[(y + 1) as usize][(x - 1) as usize]
                        && wall_grid[(y + 1) as usize][(x + 1) as usize]));
            if h_alley || v_alley {
                wall_1tile_alleys += 1;
            }
        }
    }

    let exterior = exterior_ground(&wall_grid);
    // Count isolated interior wall stubs (degree 0 walls sitting strictly inside the walled zone
    // — NOT authentic exterior anti-WB corner spacers outside the perimeter!).
    let mut wall_interior_stubs = 0;
    for y in 1..(VILLAGE - 1) {
        for x in 1..(VILLAGE - 1) {
            if !wall_grid[y as usize][x as usize] {
                continue;
            }
            let orth = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .filter(|&&(dx, dy)| wall_grid[(y + dy) as usize][(x + dx) as usize])
                .count();
            if orth == 0 {
                // Strictly inside if bounded by walls in >= 3 cardinal directions (i.e. inside a room/mouth)
                let mut rays_hit = 0;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    for step in 1..=10 {
                        let nx = x + dx * step;
                        let ny = y + dy * step;
                        if !(0..VILLAGE).contains(&nx) || !(0..VILLAGE).contains(&ny) {
                            break;
                        }
                        if wall_grid[ny as usize][nx as usize] {
                            rays_hit += 1;
                            break;
                        }
                    }
                }
                if rays_hit >= 3 {
                    wall_interior_stubs += 1;
                }
            }
        }
    }

    let ext_boundary: Vec<_> = (0..VILLAGE)
        .flat_map(|y| (0..VILLAGE).map(move |x| (x, y)))
        .filter(|&(x, y)| exterior[y as usize][x as usize])
        .map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
        .collect();

    // Count border wall dots (walls dumped on the outer 3-tile map rim x<=2 || x>=41 || y<=2 || y>=41)
    let mut border_wall_dots = 0;
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if wall_grid[y as usize][x as usize]
                && (x <= 2 || x >= VILLAGE - 3 || y <= 2 || y >= VILLAGE - 3)
            {
                border_wall_dots += 1;
            }
        }
    }

    // 5. Building classification & Archer Queen reach audit
    let mut interior_storages = 0;
    let mut interior_builder_huts = 0;
    let mut interior_minor_defs = 0;
    let mut interior_core_defs = 0;
    let mut interior_trash_bldgs = 0;
    let mut rim_key_defs = 0;
    let mut edge_border_buildings: usize = 0;
    let mut queen_snipeable_core_defs = 0;
    let mut total_core_defs = 0;
    let mut ad_pts: Vec<(f64, f64)> = Vec::new();

    for b in &layout.buildings {
        let sz = building_size(&b.key);
        let (x, y) = b.position;
        let cx = x as f64 + sz as f64 * 0.5;
        let cy = y as f64 + sz as f64 * 0.5;
        let half_hit = ((sz as f64) - 1.0).max(1.0) * 0.5;
        let edge_d = x.min(y).min(VILLAGE - (x + sz)).min(VILLAGE - (y + sz));

        if x <= 1 || y <= 1 || x + sz >= VILLAGE - 1 || y + sz >= VILLAGE - 1 {
            edge_border_buildings += 1;
        }
        if matches!(
            b.key.as_str(),
            "th" | "mono" | "scatter" | "inferno" | "firespitter" | "st" | "xbow" | "ad"
        ) && edge_d < 5
        {
            rim_key_defs += 1;
        }
        if b.key == "ad" {
            ad_pts.push((cx, cy));
        }
        let strict_inside = !exterior[(y + sz / 2).clamp(0, VILLAGE - 1) as usize]
            [(x + sz / 2).clamp(0, VILLAGE - 1) as usize];
        if strict_inside
            && matches!(
                b.key.as_str(),
                "gm" | "ec"
                    | "dd"
                    | "camp"
                    | "workshop"
                    | "herohall"
                    | "lab"
                    | "barracks"
                    | "dbarracks"
                    | "squad"
                    | "sf"
                    | "dsf"
                    | "pethouse"
                    | "smith"
                    | "helper"
                    | "bob"
            )
        {
            interior_trash_bldgs += 1;
        }
        if strict_inside {
            match b.key.as_str() {
                "gs" | "es" | "ds" => interior_storages += 1,
                "bh" => interior_builder_huts += 1,
                "bt" | "wt" | "at" => interior_minor_defs += 1,
                "th" | "mono" | "scatter" | "inferno" | "firespitter" | "st" => {
                    interior_core_defs += 1;
                }
                _ => {}
            }
        }
        // Core threat Queen-snipe audit: can AQ (range 5.0) hit the building hitbox from outside?
        if protected_core(&b.key) {
            total_core_defs += 1;
            let min_aq_d = ext_boundary
                .iter()
                .map(|&(ex, ey)| {
                    let dx = ((cx - ex).abs() - half_hit).max(0.0);
                    let dy = ((cy - ey).abs() - half_hit).max(0.0);
                    dx.hypot(dy)
                })
                .fold(99.0_f64, f64::min);
            if min_aq_d <= 5.0 {
                queen_snipeable_core_defs += 1;
            }
        }
    }

    // 6. Trap clustering & Air Bomb vs AD separation
    let mut gb_pts = Vec::new();
    let mut spring_pts = Vec::new();
    let mut ab_pts = Vec::new();
    let mut sam_pts = Vec::new();
    let mut rim_air_traps = 0usize;
    let mut shallow_air_traps = 0usize;
    for t in &layout.traps {
        let sz = if matches!(t.key.as_str(), "giant" | "giga") {
            2.0
        } else {
            1.0
        };
        let pt = (
            t.position.0 as f64 + sz * 0.5,
            t.position.1 as f64 + sz * 0.5,
        );
        match t.key.as_str() {
            "giant" => gb_pts.push(pt),
            "spring" => spring_pts.push(pt),
            "airbomb" => {
                let edge = t
                    .position
                    .0
                    .min(t.position.1)
                    .min(VILLAGE - 1 - t.position.0)
                    .min(VILLAGE - 1 - t.position.1);
                if edge < 3 {
                    rim_air_traps += 1;
                } else if edge < 5 {
                    shallow_air_traps += 1;
                }
                ab_pts.push(pt);
            }
            "seeking" => {
                let edge = t
                    .position
                    .0
                    .min(t.position.1)
                    .min(VILLAGE - 1 - t.position.0)
                    .min(VILLAGE - 1 - t.position.1);
                if edge < 3 {
                    rim_air_traps += 1;
                } else if edge < 5 {
                    shallow_air_traps += 1;
                }
                sam_pts.push(pt);
            }
            _ => {}
        }
    }
    let max_gb_cluster_r4 = max_cluster(&gb_pts, 4.2);
    let max_spring_cluster_r4 = max_cluster(&spring_pts, 4.0);
    let max_ab_cluster_r4 = max_cluster(&ab_pts, 4.2);
    let max_sam_cluster_r4 = max_cluster(&sam_pts, 4.2);
    let airbombs_near_ad = ab_pts
        .iter()
        .filter(|&&(ax, ay)| {
            ad_pts
                .iter()
                .any(|&(dx, dy)| (ax - dx).hypot(ay - dy) < 4.0)
        })
        .count();

    // 7. Full visible-only TacticalMap audit (Fireball, Giant Arrow, CC lure, Flame Flinger, Gaps!)
    let tmap = TacticalMap::analyze(layout, catalog).expect("valid layout for TacticalMap");
    let closed_compartments = tmap.summary.compartment_count;
    let hole_tiles = tmap.summary.hole_tiles;
    let decoy_2x2_gaps = tmap.summary.suspect_2x2_gap_count;
    let max_fireball_0invis_value = tmap.summary.max_fireball_0_invis_value;
    let max_arrow_ad_hits = tmap.summary.max_arrow_ad_hits;
    let max_backpack_ad_hits = tmap
        .backpack_lanes
        .iter()
        .map(|lane| {
            lane.hits
                .iter()
                .filter(|&&i| tmap.buildings[i].key == "ad")
                .count()
        })
        .max()
        .unwrap_or(0);
    let max_arrow_air_hits = tmap.summary.max_arrow_air_hits;
    let cc_deploy_dist = tmap.summary.cc_deploy_dist;
    let cc_lureable = tmap.summary.cc_directly_lureable;
    let max_flame_flinger_value = tmap.summary.max_flame_flinger_value;
    let ability_dilemma_ratio = tmap.summary.ability_dilemma_ratio;

    // 8. Hard Pro Structural Hygiene Gate
    let mut failures = Vec::new();
    if layout.walls.len() != 325 {
        failures.push(format!("walls={} (need 325)", layout.walls.len()));
    }
    if hole_tiles > 0 {
        failures.push(format!("interior spawn holes={hole_tiles} (need 0)"));
    }
    if wall_2x2_blobs > 0 {
        failures.push(format!("wall 2x2 blobs={wall_2x2_blobs} (need 0)"));
    }
    if wall_1tile_alleys > 0 {
        failures.push(format!("wall 1-tile alleys={wall_1tile_alleys} (need 0)"));
    }
    if wall_interior_stubs > 0 {
        failures.push(format!(
            "interior floating wall stubs={wall_interior_stubs} (need 0)"
        ));
    }
    if border_wall_dots > 0 {
        failures.push(format!("border rim wall dots={border_wall_dots} (need 0)"));
    }
    if interior_trash_bldgs > 0 {
        failures.push(format!(
            "interior low-HP trash/collectors={interior_trash_bldgs} (need 0)"
        ));
    }
    if rim_key_defs > 0 {
        failures.push(format!(
            "key defenses on outer rim (edge<5)={rim_key_defs} (need 0)"
        ));
    }
    if queen_snipeable_core_defs > 0 {
        failures.push(format!(
            "core defenses within Queen range from exterior={queen_snipeable_core_defs} (need 0)"
        ));
    }
    if interior_storages < 3 {
        failures.push(format!("interior storages={interior_storages} (need >= 3)"));
    }
    if interior_builder_huts < 3 {
        failures.push(format!(
            "interior builder huts={interior_builder_huts} (need >= 3)"
        ));
    }
    if interior_minor_defs < 3 {
        failures.push(format!(
            "interior minor defs={interior_minor_defs} (need >= 3)"
        ));
    }
    if max_gb_cluster_r4 > 2 {
        failures.push(format!(
            "Giant Bomb cluster r<=4.2 = {max_gb_cluster_r4} (need <= 2)"
        ));
    }
    if max_spring_cluster_r4 > 2 {
        failures.push(format!(
            "Spring Trap cluster r<=4.0 = {max_spring_cluster_r4} (need <= 2)"
        ));
    }
    if max_ab_cluster_r4 > 3 {
        failures.push(format!(
            "Air Bomb cluster r<=4.2 = {max_ab_cluster_r4} (need <= 3)"
        ));
    }
    if max_sam_cluster_r4 > 3 {
        failures.push(format!(
            "SAM cluster r<=4.2 = {max_sam_cluster_r4} (need <= 3)"
        ));
    }
    if rim_air_traps > 0 {
        failures.push(format!(
            "SAM/AirBomb on outer rim (edge<3)={rim_air_traps} (need 0)"
        ));
    }
    if cc_lureable || cc_deploy_dist < 12.2 {
        failures.push(format!(
            "CC lureable (deploy_dist={cc_deploy_dist:.1}, need >= 12.2)"
        ));
    }
    if max_arrow_ad_hits >= 3 {
        failures.push(format!(
            "Giant Arrow hits {max_arrow_ad_hits} ADs (need <= 2)"
        ));
    }
    if max_arrow_air_hits >= 5 {
        failures.push(format!(
            "Giant Arrow hits {max_arrow_air_hits} AD/Sweeper/ST targets (need <= 4)"
        ));
    }
    let invis_towers: Vec<(f64, f64)> = layout
        .buildings
        .iter()
        .filter(|b| b.key == "st" && b.mode == Some(clash_layout::model::Mode::Invis))
        .map(|b| (b.position.0 as f64 + 1.0, b.position.1 as f64 + 1.0))
        .collect();
    // Only allow up to 16.5 Fireball value on clusters actually guarded by an Invis Tower
    // (within 4.5 tiles of its center); unprotected opposite-side clusters remain capped at 12.5!
    let mut max_fb_unprotected = 0.0_f64;
    let mut max_fb_invis_guarded = 0.0_f64;
    for c in tmap
        .fireball_candidates
        .iter()
        .filter(|c| c.invis_needed == 0)
    {
        let guarded = invis_towers
            .iter()
            .any(|&(sx, sy)| (c.target_pos.0 - sx).hypot(c.target_pos.1 - sy) <= 4.5);
        if guarded {
            max_fb_invis_guarded = max_fb_invis_guarded.max(c.total_value);
        } else {
            max_fb_unprotected = max_fb_unprotected.max(c.total_value);
        }
    }
    if max_fb_unprotected > 12.5 {
        failures.push(format!(
            "unprotected 0-invis Fireball value={max_fb_unprotected:.1} (need <= 12.5)"
        ));
    }
    if max_fb_invis_guarded > 16.5 {
        failures.push(format!(
            "invis-guarded 0-invis Fireball value={max_fb_invis_guarded:.1} (need <= 16.5)"
        ));
    }
    if decoy_2x2_gaps < 4 {
        failures.push(format!(
            "decoy 2x2 interior gaps={decoy_2x2_gaps} (need >= 4)"
        ));
    }

    // 8B. Verify Rage & Invis Spell Towers actually cover real defenses inside their auras
    //     AND sit deep enough (`edge_d >= 9`) that an opening Queen/Archer cannot bait them at t=1s!
    let mut shallow_spell_towers = 0usize;
    for st in layout.buildings.iter().filter(|b| b.key == "st") {
        let sx = st.position.0 as f64 + 1.0;
        let sy = st.position.1 as f64 + 1.0;
        let st_edge = st
            .position
            .0
            .min(st.position.1)
            .min(VILLAGE - (st.position.0 + 2))
            .min(VILLAGE - (st.position.1 + 2));
        if st_edge < 9 {
            failures.push(format!(
                "Spell Tower at ({},{}) is edge-baitable (edge_d={st_edge}, need >= 9)",
                st.position.0, st.position.1
            ));
        } else if st_edge < 11 {
            shallow_spell_towers += 1;
        }
        let (covered, inner_covered, storage_intrusions, _covers_th) =
            spell_tower_aura_stats(layout, st, catalog);
        match st.mode.unwrap_or(clash_layout::model::Mode::Rage) {
            clash_layout::model::Mode::Rage => {
                if covered < 4 || inner_covered < 2 {
                    failures.push(format!(
                        "Rage Spell Tower covers only {covered} defense(s) ({inner_covered} centered <=5t, need >=4 / >=2)"
                    ));
                }
                if storage_intrusions > 0 {
                    failures.push(format!(
                        "Rage Spell Tower has {storage_intrusions} storage(s) inside its 5.0t aura (need 0)"
                    ));
                }
            }
            clash_layout::model::Mode::Invis => {
                if covered < 3 {
                    failures.push(format!(
                        "Invis Spell Tower cloaks only {covered} core/def building(s) within 4.5t (need >= 3)"
                    ));
                }
                if storage_intrusions > 0 {
                    failures.push(format!(
                        "Invis Spell Tower has {storage_intrusions} storage(s) inside its 4.5t aura (need 0)"
                    ));
                }
            }
            _ => {
                if covered < 3 {
                    failures.push(format!(
                        "Poison/EQ Spell Tower guards only {covered} defense(s) within 6.5t (need >= 3)"
                    ));
                }
            }
        }
        let _ = (sx, sy);
    }

    // Composite continuous structural score (for fast Tier-0 ranking among passing bases)
    let mut hygiene_score = 100.0;
    hygiene_score -= (wall_2x2_blobs as f64) * 20.0;
    hygiene_score -= (wall_1tile_alleys as f64) * 15.0;
    hygiene_score -= (wall_interior_stubs as f64) * 20.0;
    hygiene_score -= (border_wall_dots as f64) * 15.0;
    hygiene_score -= (interior_trash_bldgs as f64) * 25.0;
    hygiene_score -= (rim_key_defs as f64) * 20.0;
    hygiene_score -= (hole_tiles as f64) * 50.0;
    hygiene_score -= (queen_snipeable_core_defs as f64) * 4.5;
    hygiene_score -= (max_fireball_0invis_value - 9.5).max(0.0) * 2.0;
    hygiene_score -= (max_arrow_ad_hits.saturating_sub(1) as f64) * 6.0;
    hygiene_score -= (max_arrow_air_hits.saturating_sub(2) as f64) * 4.0;
    hygiene_score -= (max_flame_flinger_value - 4.0).max(0.0) * 2.0;
    hygiene_score -= (airbombs_near_ad as f64) * 3.0;
    hygiene_score -= (shallow_air_traps as f64) * 2.5;
    hygiene_score -= (shallow_spell_towers as f64) * 5.0;
    hygiene_score -= (edge_border_buildings.saturating_sub(24) as f64) * 0.5;
    hygiene_score += (interior_storages.min(8) as f64) * 3.0;
    hygiene_score += (interior_builder_huts.min(5) as f64) * 2.0;
    hygiene_score += (interior_minor_defs.min(8) as f64) * 1.5;
    hygiene_score += ability_dilemma_ratio.min(1.0) * 10.0;

    ProHygieneReport {
        wall_count: layout.walls.len(),
        hole_tiles,
        wall_2x2_blobs,
        wall_1tile_alleys,
        wall_interior_stubs,
        border_wall_dots,
        closed_compartments,
        interior_storages,
        interior_builder_huts,
        interior_minor_defs,
        interior_core_defs,
        interior_trash_bldgs,
        rim_key_defs,
        edge_border_buildings,
        queen_snipeable_core_defs,
        total_core_defs,
        max_gb_cluster_r4,
        max_spring_cluster_r4,
        max_ab_cluster_r4,
        max_sam_cluster_r4,
        airbombs_near_ad,
        decoy_2x2_gaps,
        max_fireball_0invis_value,
        max_arrow_ad_hits,
        max_backpack_ad_hits,
        max_arrow_air_hits,
        cc_deploy_dist,
        cc_lureable,
        max_flame_flinger_value,
        ability_dilemma_ratio,
        passed: failures.is_empty(),
        failures,
        hygiene_score,
    }
}

/// Render a clean 44x44 ASCII visual map of any layout (buildings, walls, traps) for
/// instant human inspection!
pub fn render_ascii(layout: &Layout, show_traps: bool) -> String {
    let mut grid = [['.'; VILLAGE as usize]; VILLAGE as usize];
    for b in &layout.buildings {
        let sz = building_size(&b.key);
        let ch = match b.key.as_str() {
            "th" => 'T',
            "cc" => 'C',
            "mono" => 'M',
            "scatter" => 'S',
            "inferno" => 'I',
            "st" => 'Z',
            "xbow" => 'X',
            "ad" => 'A',
            "firespitter" => 'F',
            "ric" => 'R',
            "mat" => 'K',
            "mgt" => 'G',
            "crafting" => 'Q',
            "bh" => 'B',
            "banner" => 'H',
            "gs" | "es" | "ds" => '$',
            "tesla" => 't',
            "bt" | "wt" | "at" | "mortar" => 'd',
            "sweeper" => 'w',
            _ => 'o',
        };
        for dy in 0..sz {
            for dx in 0..sz {
                let x = b.position.0 + dx;
                let y = b.position.1 + dy;
                if (0..VILLAGE).contains(&x) && (0..VILLAGE).contains(&y) {
                    grid[y as usize][x as usize] = ch;
                }
            }
        }
    }
    for w in &layout.walls {
        let (x, y) = w.position;
        if (0..VILLAGE).contains(&x) && (0..VILLAGE).contains(&y) {
            grid[y as usize][x as usize] = '#';
        }
    }
    if show_traps {
        for t in &layout.traps {
            let (x, y) = t.position;
            let ch = match t.key.as_str() {
                "giga" => '!',
                "tornado" => '@',
                "giant" => 'g',
                "spring" => 's',
                "bomb" => 'b',
                "airbomb" => 'v',
                "seeking" => '^',
                "skeleton" => 'k',
                _ => '*',
            };
            if (0..VILLAGE).contains(&x)
                && (0..VILLAGE).contains(&y)
                && grid[y as usize][x as usize] == '.'
            {
                grid[y as usize][x as usize] = ch;
            }
        }
    }
    let mut out = String::with_capacity(44 * 48);
    for (y, row) in grid.iter().enumerate() {
        out.push_str(&format!("{y:02} "));
        for &c in row {
            out.push(c);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exterior_follows_ground_through_a_single_opening() {
        let mut walls = [[false; VILLAGE as usize]; VILLAGE as usize];
        walls[10][10..=30].fill(true);
        walls[30][10..=30].fill(true);
        for row in &mut walls[10..=30] {
            row[10] = true;
            row[30] = true;
        }
        assert!(!exterior_ground(&walls)[20][20]);
        walls[10][16] = false;
        let reachable = exterior_ground(&walls);
        assert!(reachable[20][20]);
        assert!(!reachable[10][17]);
    }

    #[test]
    fn spell_towers_cover_dense_defenses_with_zero_storages_inside() {
        let (rules, cat) = crate::tests::load_data();
        assert!((crate::packer::half_hit(&cat, "th", 4) - 1.5).abs() < 1e-6);
        assert!((crate::packer::half_hit(&cat, "mono", 3) - 1.0).abs() < 1e-6);
        assert!((crate::packer::half_hit(&cat, "inferno", 2) - 0.5).abs() < 1e-6);

        let mut rng = crate::Rng64::new(7777);
        for family in crate::generator::GeneratorFamily::ALL {
            let need_full_hygiene = family == crate::generator::GeneratorFamily::Procedural;
            for _ in 0..3 {
                let mut produced = None;
                for _ in 0..24 {
                    if let Ok(b) = family.sample(&rules, cat.clone(), &mut rng, None, false) {
                        let st_ok = spell_towers_have_good_coverage(b.admitted.layout(), &cat);
                        if st_ok && (!need_full_hygiene || b.audit.passed) {
                            produced = Some(b);
                            break;
                        }
                    }
                }
                let built = produced.unwrap_or_else(|| {
                    panic!(
                        "family {:?} failed to produce base with clean Spell Tower coverage",
                        family
                    )
                });
                let layout = built.admitted.layout();
                assert!(
                    spell_towers_have_good_coverage(layout, &cat),
                    "family {:?} failed spell tower coverage",
                    family
                );
                for st in layout.buildings.iter().filter(|b| b.key == "st") {
                    let (cnt, inner, storages, _) = spell_tower_aura_stats(layout, st, &cat);
                    match st.mode.unwrap_or(clash_layout::model::Mode::Rage) {
                        clash_layout::model::Mode::Rage => {
                            assert!(cnt >= 4 && inner >= 2, "Rage sparse: {cnt}/{inner}");
                            assert_eq!(storages, 0, "Storage inside Rage ST ring!");
                        }
                        clash_layout::model::Mode::Invis => {
                            assert!(cnt >= 3, "Invis sparse: {cnt}");
                            assert_eq!(storages, 0, "Storage inside Invis ST ring!");
                        }
                        _ => assert!(cnt >= 3, "Poison/EQ sparse: {cnt}"),
                    }
                }
            }
        }
    }
}
