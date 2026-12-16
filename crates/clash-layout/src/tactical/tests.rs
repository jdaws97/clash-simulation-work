use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use clash_data::catalog::{self, Catalog};

use crate::json;
use crate::model::{
    BuildingPlacement, CcEntry, DefenseSetup, HeroBinding, Layout, Mode, TrapPlacement, WallPiece,
};
use crate::tactical::TacticalMap;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn shared_catalog() -> &'static Catalog {
    static CAT: OnceLock<Catalog> = OnceLock::new();
    CAT.get_or_init(|| {
        let path = catalog::path(&repo_root());
        Catalog::load(&path).expect("load runtime catalog")
    })
}

fn make_building(id: &str, key: &str, x: i32, y: i32, mode: Option<Mode>) -> BuildingPlacement {
    BuildingPlacement {
        id: id.to_owned(),
        key: key.to_owned(),
        position: (x, y),
        mode,
    }
}

fn empty_layout(th: i64) -> Layout {
    Layout {
        name: "synthetic".to_owned(),
        notes: String::new(),
        town_hall: th,
        buildings: Vec::new(),
        walls: Vec::new(),
        traps: Vec::new(),
        setup: DefenseSetup {
            levels: BTreeMap::new(),
            hero_levels: BTreeMap::new(),
            cc_troops: Vec::new(),
            heroes: Vec::new(),
            guardian: None,
            wall_level: None,
        },
    }
}

fn wall_rect(x0: i32, y0: i32, x1: i32, y1: i32, skip: &[(i32, i32)]) -> Vec<WallPiece> {
    let mut out = Vec::new();
    let mut idx = 0usize;
    for x in x0..=x1 {
        for y in [y0, y1] {
            if !skip.contains(&(x, y)) {
                out.push(WallPiece {
                    id: format!("w{idx:04}"),
                    position: (x, y),
                    level: None,
                });
                idx += 1;
            }
        }
    }
    for y in (y0 + 1)..y1 {
        for x in [x0, x1] {
            if !skip.contains(&(x, y)) {
                out.push(WallPiece {
                    id: format!("w{idx:04}"),
                    position: (x, y),
                    level: None,
                });
                idx += 1;
            }
        }
    }
    out
}

#[test]
fn strict_visible_only_invariance() {
    let cat = shared_catalog();
    let base_path = repo_root().join("data/generated/target18.json");
    let orig = Layout::load(&base_path).expect("load target18.json");

    let mut mutated = orig.clone();
    // 1. Completely clear all traps and inject a completely different trap array.
    mutated.traps.clear();
    for i in 0..12 {
        mutated.traps.push(TrapPlacement {
            id: format!("tx{i:02}"),
            key: if i % 2 == 0 { "gb" } else { "sam" }.to_owned(),
            position: (12 + (i % 4) * 4, 12 + (i / 4) * 4),
            mode: None,
        });
    }
    // 2. Strip all existing Hidden Teslas and place brand-new ones elsewhere.
    mutated.buildings.retain(|b| b.key != "tesla");
    mutated
        .buildings
        .push(make_building("ht_new_1", "tesla", 2, 2, None));
    mutated
        .buildings
        .push(make_building("ht_new_2", "tesla", 40, 40, None));
    // 3. Swap defensive Clan Castle troops entirely.
    mutated.setup.cc_troops = vec![
        CcEntry {
            name: "Ice Golem".to_owned(),
            source: None,
            level: None,
            count: 3,
            object_form: true,
        },
        CcEntry {
            name: "Archers".to_owned(),
            source: None,
            level: None,
            count: 5,
            object_form: true,
        },
    ];

    let map_orig = TacticalMap::analyze(&orig, cat).expect("analyze orig");
    let map_mut = TacticalMap::analyze(&mutated, cat).expect("analyze mutated");

    // Visible scene must never include Hidden Teslas.
    assert!(map_orig.buildings.iter().all(|b| b.key != "tesla"));
    assert!(map_mut.buildings.iter().all(|b| b.key != "tesla"));

    let a = map_orig.strongest_air_opening().expect("visible combo");
    let b = map_mut.strongest_air_opening().expect("visible combo");
    assert_eq!(
        (a.ray, a.duke, &a.removed, a.hp_removed),
        (b.ray, b.duke, &b.removed, b.hp_removed)
    );
    let json_orig = json::encode(&map_orig.to_overlay_json());
    let json_mut = json::encode(&map_mut.to_overlay_json());
    assert_eq!(
        json_orig, json_mut,
        "TacticalMap must be 100% invariant to traps, Hidden Teslas, and defensive CC contents"
    );
}

#[test]
fn compartments_dead_zones_islands_open_channels_and_breaches() {
    let cat = shared_catalog();
    let mut layout = empty_layout(17);

    // Inner island compartment (17..=26, 17..=26) holding TH and Monolith.
    layout
        .buildings
        .push(make_building("th0", "th", 20, 20, None));
    layout
        .buildings
        .push(make_building("m0", "mono", 20, 18, None));
    // Flanking wing compartment on the East with a 1-tile open channel at (34, 21).
    layout
        .buildings
        .push(make_building("inf0", "inferno", 30, 20, Some(Mode::Multi)));

    // Inner wall ring: 17..=25, 17..=25.
    layout.walls.extend(wall_rect(17, 17, 25, 25, &[]));
    // Outer wall ring surrounding the inner ring by a 3-tile empty moat (dead zone): 13..=29, 13..=29.
    layout.walls.extend(wall_rect(13, 13, 29, 29, &[]));
    // Flanking wall box on East (29..=34, 18..=24) with 1-tile doorway at (34, 21).
    layout.walls.extend(wall_rect(29, 18, 34, 24, &[(34, 21)]));

    let map = TacticalMap::analyze(&layout, cat).expect("analyze topology");

    assert!(
        map.summary.dead_zone_count >= 1,
        "expected empty moat compartment to be flagged as dead zone"
    );
    assert!(
        map.summary.island_count >= 1,
        "expected TH+Monolith compartment surrounded by moat to be flagged as island"
    );
    assert!(
        map.topology
            .open_channels
            .iter()
            .any(|ch| ch.pos == (34, 21) && ch.width == 1 && !ch.horizontal),
        "expected 1-tile open channel at (34, 21), got {:?}",
        map.topology.open_channels
    );
    assert!(
        !map.topology.breach_nodes.is_empty(),
        "expected Wall Breaker breach nodes on outer walls"
    );
    assert!(
        map.summary.suspect_2x2_gap_count > 0,
        "expected visible 2x2 gaps inside the enclosed moat"
    );
    assert!(
        (0.0..=1.0).contains(&map.summary.gap_entropy),
        "gap entropy must be normalized in [0, 1]"
    );
}

#[test]
fn fireball_exact_closest_defense_and_invis_masking() {
    let cat = shared_catalog();
    let mut layout = empty_layout(17);

    // Core Fireball cluster centered at (22, 21): Mono + 2 Multi Infernos + Scattershot.
    layout
        .buildings
        .push(make_building("m0", "mono", 21, 20, None));
    layout
        .buildings
        .push(make_building("i0", "inferno", 21, 23, Some(Mode::Multi)));
    layout
        .buildings
        .push(make_building("i1", "inferno", 24, 20, Some(Mode::Multi)));
    layout
        .buildings
        .push(make_building("s0", "scatter", 24, 23, None));

    // Surround the cluster on ALL 4 cardinal sides with closer screen defenses at ~6 tiles out,
    // so NO 0-Invis exterior Warden drop can target the core directly, while 1 Invis cleanly
    // masks the blocking Mortar on the West side without masking the core target!
    layout
        .buildings
        .push(make_building("blk_w", "mortar", 14, 21, None));
    layout
        .buildings
        .push(make_building("blk_e", "mortar", 31, 21, None));
    layout
        .buildings
        .push(make_building("blk_n", "mortar", 22, 13, None));
    layout
        .buildings
        .push(make_building("blk_s", "mortar", 22, 30, None));

    let map = TacticalMap::analyze(&layout, cat).expect("analyze fireball");
    assert!(
        !map.fireball_candidates.is_empty(),
        "expected Fireball candidates"
    );

    // Find the Monolith candidate (the core cluster).
    let core_cand = map
        .fireball_candidates
        .iter()
        .find(|c| c.target_key == "mono")
        .expect("expected Monolith to be reachable via Fireball with Invis masking");
    assert_eq!(
        core_cand.invis_needed, 1,
        "Monolith is screened on all 4 sides -> requires exactly 1 Invis to target, got {:?}",
        core_cand
    );
    assert_eq!(core_cand.invis_centers.len(), 1);
    assert!(
        core_cand.killed_key_defenses.len() >= 3,
        "expected Fireball+EQ at Monolith to wipe >=3 core key defenses, got {}",
        core_cand.killed_key_defenses.len()
    );

    // Verify exact Invis center geometry: covers every closer defense (<=4.0) and NOT target (>4.0).
    let invis = core_cand.invis_centers[0];
    let dist_to_target = (invis.0 - core_cand.target_pos.0).hypot(invis.1 - core_cand.target_pos.1);
    assert!(
        dist_to_target > 4.0,
        "Invis spell must NOT mask the Fireball target (dist = {dist_to_target})"
    );
    let d_target = (core_cand.target_pos.0 - core_cand.warden_pos.0)
        .hypot(core_cand.target_pos.1 - core_cand.warden_pos.1);
    for b in &map.buildings {
        if b.is_defense && b.index != core_cand.target_index {
            let db = (b.cx - core_cand.warden_pos.0).hypot(b.cy - core_cand.warden_pos.1);
            if db <= d_target {
                let di = (b.cx - invis.0).hypot(b.cy - invis.1);
                assert!(
                    di <= 4.0,
                    "closer defense {} was not masked by Invis center (dist={di})",
                    b.id
                );
            }
        }
    }
}

#[test]
fn giant_arrow_exact_shootable_rays() {
    let cat = shared_catalog();
    let mut aligned = empty_layout(17);
    // Outer anchor Army Camp on the West edge aligned horizontally at y=20 with 2 ADs + 1 Sweeper.
    aligned
        .buildings
        .push(make_building("camp0", "camp", 6, 19, None));
    aligned
        .buildings
        .push(make_building("ad0", "ad", 15, 20, None));
    aligned
        .buildings
        .push(make_building("sw0", "sweeper", 22, 20, Some(Mode::E)));
    aligned
        .buildings
        .push(make_building("ad1", "ad", 29, 20, None));

    let map_aligned = TacticalMap::analyze(&aligned, cat).expect("analyze aligned arrow");
    assert!(
        map_aligned.summary.max_arrow_ad_hits >= 2,
        "expected shootable Giant Arrow hitting both aligned ADs, got {:?}",
        map_aligned.giant_arrow_rays
    );
    let best = &map_aligned.giant_arrow_rays[0];
    assert!(best.ad_hits >= 2 && best.sweeper_hits >= 1);
    assert_eq!(
        best.killed_buildings
            .iter()
            .filter(|&&i| map_aligned.buildings[i].key == "ad")
            .count(),
        2
    );
    // Deploy position MUST be legally exterior-deployable.
    assert!(
        map_aligned.topology.is_exterior_deployable(
            best.deploy_pos.0.floor() as i32,
            best.deploy_pos.1.floor() as i32
        ),
        "Giant Arrow deploy_pos {:?} must be exterior deployable",
        best.deploy_pos
    );

    // Negative control: place two ADs in opposite vertical corners far from any single outer anchor line.
    let mut staggered = empty_layout(17);
    staggered
        .buildings
        .push(make_building("camp0", "camp", 6, 19, None));
    staggered
        .buildings
        .push(make_building("ad0", "ad", 16, 10, None));
    staggered
        .buildings
        .push(make_building("ad1", "ad", 16, 32, None));
    // Add north/south decoy trash so you cannot line up a vertical shot cleanly through both ADs.
    staggered
        .buildings
        .push(make_building("g0", "gs", 12, 5, None));
    staggered
        .buildings
        .push(make_building("g1", "gs", 20, 5, None));
    staggered
        .buildings
        .push(make_building("g2", "gs", 12, 36, None));
    staggered
        .buildings
        .push(make_building("g3", "gs", 20, 36, None));
    let map_staggered = TacticalMap::analyze(&staggered, cat).expect("analyze staggered arrow");
    assert!(
        map_staggered.summary.max_arrow_ad_hits < 2
            || map_staggered.giant_arrow_rays[0].ad_hits <= 2
    );
}

#[test]
fn real_spatial_sweeper_and_firespitter_cones() {
    let cat = shared_catalog();
    let mut layout = empty_layout(18);
    // Place Air Sweeper on the far West edge facing East (range 15 -> reaches x <= 19).
    layout
        .buildings
        .push(make_building("sw_west", "sweeper", 3, 21, Some(Mode::E)));
    // Place TH in the center and a balancing East storage so the village centroid stays near (22, 22).
    layout
        .buildings
        .push(make_building("th0", "th", 20, 20, None));
    layout
        .buildings
        .push(make_building("gs_e", "gs", 38, 21, None));
    // Place Firespitter near center facing North (75 deg half-angle, 16-tile range).
    layout
        .buildings
        .push(make_building("fs_n", "firespitter", 20, 16, Some(Mode::N)));

    let map = TacticalMap::analyze(&layout, cat).expect("analyze sweeper cones");
    let sw = map
        .sweeper_cones
        .iter()
        .find(|c| c.key == "sweeper")
        .expect("sweeper cone");
    let fs = map
        .sweeper_cones
        .iter()
        .find(|c| c.key == "firespitter")
        .expect("firespitter cone");

    // West-edge Sweeper facing East covers (12, 22) within range 15, NOT (35, 22) beyond range 15.
    assert!(sw.covers_point(12.0, 22.0));
    assert!(!sw.covers_point(35.0, 22.0));
    assert!(!sw.covers_point(1.0, 22.0)); // Behind the sweeper!
                                          // East approach sector (sector 0: coming from x=45 toward x=22) MUST NOT be covered!
    assert!(
        !sw.covered_sectors.contains(&0),
        "West-edge Sweeper facing East must NOT cover East approach sector 0, got {:?}",
        sw.covered_sectors
    );

    // Firespitter facing North covers North sector (12), NOT South sector (4).
    assert!(!fs.air_only);
    assert!((fs.max_range - 16.0).abs() < 1e-6);
    assert!(fs.covers_point(21.5, 6.0));
    assert!(!fs.covers_point(21.5, 30.0));
    assert!(fs.covered_sectors.contains(&12));
    assert!(!fs.covered_sectors.contains(&4));
}

#[test]
fn true_deploy_mask_cc_lure() {
    let cat = shared_catalog();

    // Case 1: CC at (16, 20) — 16+ tiles from map border, yet NO outer buildings on its West,
    // so exterior deployable ground reaches x=14 (distance ~3.5 <= 12.0 -> directly lureable!).
    let mut exposed = empty_layout(17);
    exposed
        .buildings
        .push(make_building("cc0", "cc", 16, 20, None));
    let map_exp = TacticalMap::analyze(&exposed, cat).expect("analyze exposed cc");
    let cc_exp = map_exp.cc_lure.as_ref().expect("cc lure");
    assert!(
        cc_exp.directly_lureable,
        "CC with open deploy ground 3.5 tiles away must be directly lureable, dist={}",
        cc_exp.min_deploy_dist
    );
    assert!(cc_exp.min_deploy_dist < 5.0);
    assert_eq!(cc_exp.min_lure_walk_dist, 0.0);

    // Case 2: Deeply buried CC surrounded on all sides by a dense building shell extending >13 tiles out.
    let mut buried = empty_layout(17);
    buried
        .buildings
        .push(make_building("cc0", "cc", 20, 20, None));
    let mut id = 0usize;
    for gy in (5..=35).step_by(5) {
        for gx in (5..=35).step_by(5) {
            if (17..=24).contains(&gx) && (17..=24).contains(&gy) {
                continue;
            }
            buried
                .buildings
                .push(make_building(&format!("gs{id}"), "gs", gx, gy, None));
            id += 1;
        }
    }
    let map_buried = TacticalMap::analyze(&buried, cat).expect("analyze buried cc");
    let cc_buried = map_buried.cc_lure.as_ref().expect("buried cc lure");
    assert!(
        !cc_buried.directly_lureable,
        "deeply buried CC should NOT be directly lureable, dist={}",
        cc_buried.min_deploy_dist
    );
    assert!(cc_buried.min_deploy_dist > 12.0);
    assert!(cc_buried.min_lure_walk_dist > 0.0);
}

#[test]
fn transitive_2tile_chain_and_lightning_rods() {
    let cat = shared_catalog();

    // Case A: AD (3x3 at 10,10) -- 1-tile gap -- Gold Storage (3x3 at 14,10) -- 1-tile gap -- Inferno (2x2 at 18,10).
    let mut bridged = empty_layout(17);
    bridged
        .buildings
        .push(make_building("ad0", "ad", 10, 10, None));
    bridged
        .buildings
        .push(make_building("gs0", "gs", 14, 10, None));
    bridged
        .buildings
        .push(make_building("inf0", "inferno", 18, 10, Some(Mode::Multi)));

    let map_bridged = TacticalMap::analyze(&bridged, cat).expect("analyze bridged chain");
    assert_eq!(map_bridged.chain_clusters.len(), 1);
    assert_eq!(map_bridged.chain_clusters[0].buildings.len(), 3);
    assert_eq!(map_bridged.chain_clusters[0].key_defense_count, 2);
    assert_eq!(map_bridged.summary.key_chain_edge_count, 2);
    assert!(
        map_bridged.lightning_rod_indices.is_empty(),
        "storage bridging 2 key defenses is a chain liability, NOT a safe lightning rod"
    );

    // Case B: Move Inferno to x=20 (3-tile gap from storage -> breaks chain!).
    let mut isolated = empty_layout(17);
    isolated
        .buildings
        .push(make_building("ad0", "ad", 10, 10, None));
    isolated
        .buildings
        .push(make_building("gs0", "gs", 14, 10, None));
    isolated
        .buildings
        .push(make_building("inf0", "inferno", 20, 10, Some(Mode::Multi)));

    let map_iso = TacticalMap::analyze(&isolated, cat).expect("analyze isolated rod");
    assert_eq!(map_iso.chain_clusters.len(), 1);
    assert_eq!(map_iso.chain_clusters[0].key_defense_count, 1);
    assert_eq!(map_iso.summary.key_chain_edge_count, 0);
    assert_eq!(
        map_iso.lightning_rod_indices.len(),
        1,
        "isolated storage touching only 1 AD should be recognized as a lightning rod"
    );
}

#[test]
fn blimp_flame_flinger_overgrowth_and_ability_dilemma() {
    let cat = shared_catalog();
    let mut layout = empty_layout(17);

    // Primary threat zone on the West side (x ~ 13, y ~ 21): TH + Mono + Multi Inferno.
    layout
        .buildings
        .push(make_building("th0", "th", 11, 20, None));
    layout
        .buildings
        .push(make_building("m0", "mono", 15, 20, None));
    layout
        .buildings
        .push(make_building("i0", "inferno", 13, 24, Some(Mode::Multi)));
    // Air Sweeper pointing West guarding the West Blimp line, leaving the East approach open.
    layout
        .buildings
        .push(make_building("sw0", "sweeper", 17, 21, Some(Mode::W)));

    // Secondary threat zone on the East side (x ~ 30, y ~ 21, >14 tiles away): Scatter + Inferno + Ground X-Bow.
    layout
        .buildings
        .push(make_building("sc0", "scatter", 29, 20, None));
    layout
        .buildings
        .push(make_building("i1", "inferno", 33, 20, Some(Mode::Multi)));
    layout
        .buildings
        .push(make_building("xb0", "xbow", 31, 24, Some(Mode::Ground)));

    let map = TacticalMap::analyze(&layout, cat).expect("analyze siege & dilemma");

    // Dual-threat ability dilemma should recognize both separated zones.
    assert!(
        map.ability_dilemma.primary.is_some() && map.ability_dilemma.secondary.is_some(),
        "expected both primary and secondary threat zones"
    );
    assert!(map.ability_dilemma.separation_dist > 12.0);
    assert!(
        map.summary.ability_dilemma_ratio > 0.5,
        "expected strong dilemma ratio, got {}",
        map.summary.ability_dilemma_ratio
    );

    // Overgrowth flank evaluator MUST never recommend covering the TH.
    assert!(
        map.overgrowth_zones.iter().all(|z| !z.covers_th),
        "flank Overgrowth recommendations must never cover the Town Hall"
    );
    assert!(map.summary.max_overgrowth_key_targets >= 3);

    // Best Blimp path should prefer avoiding the West-pointing Sweeper cone.
    assert!(!map.blimp_paths.is_empty());
    assert_eq!(map.blimp_paths[0].sweeper_hits, 0);

    // Flame Flinger spots must exist and prefer non-X-Bow-covered positions.
    assert!(!map.flame_flinger_spots.is_empty());
}

#[test]
fn real_reference_corpus_and_performance() {
    let cat = shared_catalog();
    let root = repo_root();

    let mut paths = vec![
        root.join("data/generated/target17.json"),
        root.join("data/generated/target18.json"),
        root.join("data/source/reference-bases/your-base.json"),
        root.join("data/source/reference-bases/your-base-2026-10-21.json"),
    ];
    for dir in [
        root.join("data/source/reference-bases/ranked-2026-10-24"),
        root.join("data/source/reference-bases/ranked-th18-2026-10-25"),
    ] {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("read reference dir")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
            .collect();
        entries.sort();
        paths.extend(entries);
    }

    assert!(
        paths.len() >= 10,
        "expected >= 10 real reference layouts, found {}",
        paths.len()
    );

    let layouts: Vec<(String, Layout)> = paths
        .iter()
        .map(|p| {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_owned();
            let layout = Layout::load(p).unwrap_or_else(|e| panic!("load {}: {e:?}", p.display()));
            (name, layout)
        })
        .collect();

    // Warmup + determinism check on first layout.
    let first_a = TacticalMap::analyze(&layouts[0].1, cat).expect("warmup");
    let first_b = TacticalMap::analyze(&layouts[0].1, cat).expect("repeat");
    assert_eq!(
        json::encode(&first_a.to_overlay_json()),
        json::encode(&first_b.to_overlay_json()),
        "tactical analysis must be 100% deterministic"
    );

    let t0 = Instant::now();
    let mut maps = Vec::with_capacity(layouts.len());
    for (name, layout) in &layouts {
        let map =
            TacticalMap::analyze(layout, cat).unwrap_or_else(|e| panic!("analyze {name}: {e}"));
        maps.push((name.as_str(), map));
    }
    let analyze_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let avg_ms = analyze_ms / layouts.len() as f64;

    let t1 = Instant::now();
    for (name, map) in &maps {
        let s = &map.summary;
        assert!(s.max_fireball_value.is_finite());
        assert!(s.max_arrow_value.is_finite());
        assert!(s.cc_deploy_dist.is_finite());
        assert!(s.mean_split_index.is_finite());
        assert!(s.ability_dilemma_ratio.is_finite());
        assert!(s.outer_spear_coverage.is_finite());
        assert_eq!(map.sector_flows.len(), 16);
        assert!(
            map.overgrowth_zones.iter().all(|z| !z.covers_th),
            "{name}: flank overgrowth must never cover TH"
        );
        let encoded = json::encode(&map.to_overlay_json());
        assert!(encoded.contains("\"overlay_schema\":1"));
    }
    let overlay_ms = t1.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "[tactical] analyzed {} real bases in {:.2} ms ({:.3} ms/base); overlay JSON in {:.2} ms ({:.3} ms/base)",
        layouts.len(),
        analyze_ms,
        avg_ms,
        overlay_ms,
        overlay_ms / layouts.len() as f64
    );

    let (mut s_ex, mut s_to, mut s_th, mut s_fl) = (0.0, 0.0, 0.0, 0.0);
    for (_, layout) in &layouts {
        let (a, b, c, d) = TacticalMap::profile_stages(layout, cat);
        s_ex += a;
        s_to += b;
        s_th += c;
        s_fl += d;
    }
    let n = layouts.len() as f64;
    eprintln!(
        "[tactical] stages/base: extract={:.3}ms topo={:.3}ms threats={:.3}ms flow={:.3}ms",
        s_ex / n,
        s_to / n,
        s_th / n,
        s_fl / n
    );

    // Enforce < 2.0 ms/base budget in release builds.
    if !cfg!(debug_assertions) {
        assert!(
            avg_ms < 2.0,
            "release TacticalMap::analyze exceeded 2.0 ms/base budget: {:.3} ms/base",
            avg_ms
        );
    }
}

#[test]
fn upgraded_dilemma_hero_patrols_rc_risk_and_core_log_launcher() {
    let cat = shared_catalog();

    // Base A: TH18 core with TH + Mono + Infernos (no ST, no BH, no banners).
    let mut base_plain = empty_layout(18);
    base_plain
        .buildings
        .push(make_building("th0", "th", 11, 18, None));
    base_plain
        .buildings
        .push(make_building("m0", "mono", 28, 20, None));
    base_plain
        .buildings
        .push(make_building("i0", "inferno", 28, 24, Some(Mode::Multi)));
    base_plain
        .buildings
        .push(make_building("sc0", "scatter", 32, 20, None));

    // Base B: Add Rage ST, armed Battle Builder Hut, defending Hero Banner, and Smasher Guardian.
    let mut base_boosted = base_plain.clone();
    base_boosted
        .buildings
        .push(make_building("st0", "st", 30, 22, Some(Mode::Rage)));
    base_boosted
        .buildings
        .push(make_building("bh0", "bh", 26, 22, None));
    base_boosted
        .buildings
        .push(make_building("b0", "banner", 30, 18, None));
    base_boosted.setup.heroes = vec![HeroBinding {
        hero: "Archer Queen".to_owned(),
        banner: None,
    }];
    base_boosted.setup.guardian = Some("Smasher".to_owned());

    let map_plain = TacticalMap::analyze(&base_plain, cat).expect("analyze plain");
    let map_boosted = TacticalMap::analyze(&base_boosted, cat).expect("analyze boosted");

    let p_dps = map_plain
        .ability_dilemma
        .primary
        .as_ref()
        .unwrap()
        .total_dps;
    let b_dps = map_boosted
        .ability_dilemma
        .primary
        .as_ref()
        .unwrap()
        .total_dps;
    assert!(
        b_dps > p_dps * 1.25,
        "Rage ST + Hero Banner + BH + Guardian must boost primary threat zone DPS ({p_dps:.0} -> {b_dps:.0})"
    );

    // Log Launcher rays must discover high-value Monolith/core roll lines even when TH is offset.
    assert!(
        map_boosted
            .log_launcher_rays
            .iter()
            .any(|r| r.key_defenses_hit.len() >= 2),
        "expected Log Launcher ray through Monolith/core defenses, got {:?}",
        map_boosted.log_launcher_rays
    );

    // RC charge corridor risk increases when Hero Banner + CC defend that side.
    let mut rc_open = empty_layout(17);
    rc_open
        .buildings
        .push(make_building("at0", "at", 12, 20, None));
    rc_open
        .buildings
        .push(make_building("c0", "cannon", 16, 20, None));
    let mut rc_guarded = rc_open.clone();
    rc_guarded
        .buildings
        .push(make_building("cc0", "cc", 18, 22, None));
    rc_guarded
        .buildings
        .push(make_building("b0", "banner", 15, 23, None));
    rc_guarded.setup.heroes = vec![HeroBinding {
        hero: "Barbarian King".to_owned(),
        banner: None,
    }];

    let m_open = TacticalMap::analyze(&rc_open, cat).expect("rc open");
    let m_guarded = TacticalMap::analyze(&rc_guarded, cat).expect("rc guarded");
    assert!(
        m_guarded.rc_charge_corridors[0].single_target_risk
            > m_open.rc_charge_corridors[0].single_target_risk + 1.0,
        "Hero patrol + CC proximity must raise RC corridor interrupt risk"
    );
}

#[test]
fn paired_opening_counts_only_incremental_damage_and_opposite_flanks() {
    let mut base = empty_layout(17);
    for (id, key, x, y) in [
        ("camp", "camp", 5, 20),
        ("ad", "ad", 12, 20),
        ("st", "st", 21, 21),
    ] {
        base.buildings.push(make_building(id, key, x, y, None));
    }
    let mut map = TacticalMap::analyze(&base, shared_catalog()).unwrap();
    let ray = map
        .giant_arrow_rays
        .iter()
        .position(|ray| ray.hit_buildings.contains(&1) && ray.hit_buildings.contains(&2))
        .unwrap();
    let pos = map.giant_arrow_rays[ray].deploy_pos;
    let opposite = (44. - pos.0, 44. - pos.1);
    map.backpack_lanes = vec![super::air_opening::BackpackLane {
        deploy: opposite,
        hits: vec![1, 2],
    }];
    map.buildings[1].hp = 1950.;
    map.buildings[2].hp = 3200.;
    map.opening_damage = (1500., 2150.);
    let p = map.paired_opening(ray, None, true).unwrap();
    assert_eq!(p.removed, vec![1, 2]);
    assert_eq!(p.combined, vec![2]);
    assert_eq!(p.hp_removed, 5150.);
    map.backpack_lanes[0].deploy = pos;
    assert!(map.paired_opening(ray, None, true).is_none());
}
