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

#[derive(Clone, Debug)]
pub struct ProHygieneReport {
    pub wall_count: usize,
    pub hole_tiles: usize,
    pub wall_2x2_blobs: usize,
    pub wall_1tile_alleys: usize,
    pub wall_interior_stubs: usize,
    pub closed_compartments: usize,
    pub interior_storages: usize,
    pub interior_builder_huts: usize,
    pub interior_minor_defs: usize,
    pub interior_core_defs: usize,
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

    // Also compute "walled footprint" (includes C-compartments whose interior is bounded on 3 sides):
    // A tile is "inside walled zone" if !exterior OR at least 3 cardinal rays hit a wall within 10 tiles.
    let mut inside_zone = [[false; VILLAGE as usize]; VILLAGE as usize];
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if wall_grid[y as usize][x as usize] {
                continue;
            }
            if !exterior[y as usize][x as usize] {
                inside_zone[y as usize][x as usize] = true;
            } else {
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
                    inside_zone[y as usize][x as usize] = true;
                }
            }
        }
    }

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

    // 4. Exterior walkable boundary tiles for exact Archer Queen 5-tile reach check
    //    (Queen stands outside the outer wall perimeter, i.e., !inside_zone && !wall)
    let mut ext_boundary: Vec<(f64, f64)> = Vec::new();
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if !inside_zone[y as usize][x as usize] && !wall_grid[y as usize][x as usize] {
                let near_wall = (-1..=1).any(|dy| {
                    (-1..=1).any(|dx| {
                        let nx = x + dx;
                        let ny = y + dy;
                        (0..VILLAGE).contains(&nx)
                            && (0..VILLAGE).contains(&ny)
                            && wall_grid[ny as usize][nx as usize]
                    })
                });
                if near_wall {
                    ext_boundary.push((x as f64 + 0.5, y as f64 + 0.5));
                }
            }
        }
    }

    // 5. Building classification & Archer Queen reach audit
    let mut interior_storages = 0;
    let mut interior_builder_huts = 0;
    let mut interior_minor_defs = 0;
    let mut interior_core_defs = 0;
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
        let is_inside = inside_zone[(y + sz / 2).clamp(0, VILLAGE - 1) as usize]
            [(x + sz / 2).clamp(0, VILLAGE - 1) as usize];

        if x <= 1 || y <= 1 || x + sz >= VILLAGE - 1 || y + sz >= VILLAGE - 1 {
            edge_border_buildings += 1;
        }
        if b.key == "ad" {
            ad_pts.push((cx, cy));
        }
        if is_inside {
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
        if matches!(
            b.key.as_str(),
            "th" | "mono" | "scatter" | "inferno" | "firespitter" | "st"
        ) {
            total_core_defs += 1;
            let min_aq_d = ext_boundary
                .iter()
                .map(|&(ex, ey)| {
                    let dx = ((cx - ex).abs() - half_hit).max(0.0);
                    let dy = ((cy - ey).abs() - half_hit).max(0.0);
                    dx.hypot(dy)
                })
                .fold(99.0_f64, f64::min);
            if min_aq_d <= 4.7 {
                queen_snipeable_core_defs += 1;
            }
        }
    }

    // 6. Trap clustering & Air Bomb vs AD separation
    let mut gb_pts = Vec::new();
    let mut spring_pts = Vec::new();
    let mut ab_pts = Vec::new();
    let mut sam_pts = Vec::new();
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
            "airbomb" => ab_pts.push(pt),
            "seeking" => sam_pts.push(pt),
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
    if cc_lureable || cc_deploy_dist < 12.6 {
        failures.push(format!(
            "CC lureable (deploy_dist={cc_deploy_dist:.1}, need >= 12.6)"
        ));
    }
    if max_arrow_ad_hits >= 3 {
        failures.push(format!(
            "Giant Arrow hits {max_arrow_ad_hits} ADs (need <= 2)"
        ));
    }
    if max_fireball_0invis_value > 11.5 {
        failures.push(format!(
            "0-invis Fireball value={max_fireball_0invis_value:.1} (need <= 11.5)"
        ));
    }
    if decoy_2x2_gaps < 6 {
        failures.push(format!(
            "decoy 2x2 interior gaps={decoy_2x2_gaps} (need >= 6)"
        ));
    }

    // 8B. Verify Rage & Invis Spell Towers actually cover real defenses inside their auras!
    for st in layout.buildings.iter().filter(|b| b.key == "st") {
        let sx = st.position.0 as f64 + 1.0;
        let sy = st.position.1 as f64 + 1.0;
        if st.mode == Some(clash_layout::model::Mode::Rage) {
            let raged = layout
                .buildings
                .iter()
                .filter(|b| {
                    b.id != st.id
                        && matches!(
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
                        )
                })
                .filter(|b| {
                    let s = building_size(&b.key) as f64;
                    let bx = b.position.0 as f64 + s * 0.5;
                    let by = b.position.1 as f64 + s * 0.5;
                    (bx - sx).hypot(by - sy) <= 5.05
                })
                .count();
            if raged < 2 {
                failures.push(format!(
                    "Rage Spell Tower covers only {raged} defense(s) within 5.0t (need >= 2)"
                ));
            }
        } else if st.mode == Some(clash_layout::model::Mode::Invis) {
            let cloaked = layout
                .buildings
                .iter()
                .filter(|b| {
                    b.id != st.id
                        && matches!(
                            b.key.as_str(),
                            "th" | "mono"
                                | "scatter"
                                | "firespitter"
                                | "inferno"
                                | "cc"
                                | "mgt"
                                | "crafting"
                                | "xbow"
                                | "ric"
                                | "mat"
                                | "ad"
                        )
                })
                .filter(|b| {
                    let s = building_size(&b.key) as f64;
                    let bx = b.position.0 as f64 + s * 0.5;
                    let by = b.position.1 as f64 + s * 0.5;
                    (bx - sx).hypot(by - sy) <= 4.55
                })
                .count();
            if cloaked < 2 {
                failures.push(format!(
                    "Invis Spell Tower cloaks only {cloaked} core/def building(s) within 4.5t (need >= 2)"
                ));
            }
        }
    }

    // Composite continuous structural score (for fast Tier-0 ranking among passing bases)
    let mut hygiene_score = 100.0;
    hygiene_score -= (wall_2x2_blobs as f64) * 20.0;
    hygiene_score -= (wall_1tile_alleys as f64) * 15.0;
    hygiene_score -= (wall_interior_stubs as f64) * 20.0;
    hygiene_score -= (hole_tiles as f64) * 50.0;
    hygiene_score -= (queen_snipeable_core_defs as f64) * 4.5;
    hygiene_score -= (max_fireball_0invis_value - 7.5).max(0.0) * 3.0;
    hygiene_score -= (max_arrow_ad_hits.saturating_sub(1) as f64) * 6.0;
    hygiene_score -= (max_arrow_air_hits.saturating_sub(2) as f64) * 4.0;
    hygiene_score -= (max_flame_flinger_value - 4.0).max(0.0) * 2.0;
    hygiene_score -= (airbombs_near_ad as f64) * 3.0;
    hygiene_score -= (edge_border_buildings.saturating_sub(22) as f64) * 0.6;
    hygiene_score += (interior_storages.min(5) as f64) * 3.0;
    hygiene_score += (interior_builder_huts.min(5) as f64) * 2.0;
    hygiene_score += (interior_minor_defs.min(6) as f64) * 1.5;
    hygiene_score += ability_dilemma_ratio.min(1.0) * 10.0;

    ProHygieneReport {
        wall_count: layout.walls.len(),
        hole_tiles,
        wall_2x2_blobs,
        wall_1tile_alleys,
        wall_interior_stubs,
        closed_compartments,
        interior_storages,
        interior_builder_huts,
        interior_minor_defs,
        interior_core_defs,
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
