//! JSON overlay exporter for `TacticalMap` (consumed by Base Dossier & diagnostics).
use clash_data::json::Json;

use crate::json::{number, object, string};
use crate::model::Tile;

use super::threats::ThreatZone;
use super::{TacticalMap, MARGIN, VILLAGE};

fn round3(v: f64) -> Json {
    number((v * 1000.0).round() / 1000.0)
}

fn pt(p: (f64, f64)) -> Json {
    Json::Arr(vec![round3(p.0), round3(p.1)])
}

fn tile_json(t: Tile) -> Json {
    Json::Arr(vec![number(t.0), number(t.1)])
}

fn idx_arr(items: &[usize]) -> Json {
    Json::Arr(items.iter().map(|&i| number(i as f64)).collect())
}

fn building_ids(map: &TacticalMap, indices: &[usize]) -> Json {
    Json::Arr(
        indices
            .iter()
            .filter_map(|&i| map.buildings.get(i))
            .map(|b| string(&b.id))
            .collect(),
    )
}

fn threat_zone_json(map: &TacticalMap, z: &ThreatZone) -> Json {
    object([
        ("center", pt(z.center)),
        ("radius", round3(z.radius)),
        ("building_indices", idx_arr(&z.building_indices)),
        ("building_ids", building_ids(map, &z.building_indices)),
        ("total_dps", round3(z.total_dps)),
        ("total_value", round3(z.total_value)),
    ])
}

/// Extend a ray from `origin` along unit `dir` to the outer world boundary `[-MARGIN, VILLAGE + MARGIN]`.
fn ray_board_end(origin: (f64, f64), dir: (f64, f64)) -> (f64, f64) {
    let min_b = -MARGIN as f64;
    let max_b = (VILLAGE + MARGIN) as f64;
    let mut t_max = 70.0_f64;
    if dir.0.abs() > 1e-9 {
        let tx = if dir.0 > 0.0 {
            (max_b - origin.0) / dir.0
        } else {
            (min_b - origin.0) / dir.0
        };
        if tx > 0.0 {
            t_max = t_max.min(tx);
        }
    }
    if dir.1.abs() > 1e-9 {
        let ty = if dir.1 > 0.0 {
            (max_b - origin.1) / dir.1
        } else {
            (min_b - origin.1) / dir.1
        };
        if ty > 0.0 {
            t_max = t_max.min(ty);
        }
    }
    (origin.0 + dir.0 * t_max, origin.1 + dir.1 * t_max)
}

pub(crate) fn to_overlay_json(map: &TacticalMap) -> Json {
    let s = &map.summary;
    let summary = object([
        ("town_hall", number(s.town_hall as f64)),
        ("hole_tiles", number(s.hole_tiles as f64)),
        ("compartment_count", number(s.compartment_count as f64)),
        ("dead_zone_count", number(s.dead_zone_count as f64)),
        ("island_count", number(s.island_count as f64)),
        ("open_channel_count", number(s.open_channel_count as f64)),
        (
            "suspect_2x2_gap_count",
            number(s.suspect_2x2_gap_count as f64),
        ),
        ("gap_entropy", round3(s.gap_entropy)),
        ("max_fireball_value", round3(s.max_fireball_value)),
        ("max_fireball_kills", number(s.max_fireball_kills as f64)),
        (
            "max_fireball_0_invis_value",
            round3(s.max_fireball_0_invis_value),
        ),
        ("max_arrow_ad_hits", number(s.max_arrow_ad_hits as f64)),
        ("max_arrow_air_hits", number(s.max_arrow_air_hits as f64)),
        ("max_arrow_value", round3(s.max_arrow_value)),
        (
            "sweeper_covered_sectors",
            number(s.sweeper_covered_sectors as f64),
        ),
        ("air_blind_sectors", number(s.air_blind_sectors as f64)),
        ("cc_deploy_dist", round3(s.cc_deploy_dist)),
        ("cc_directly_lureable", Json::Bool(s.cc_directly_lureable)),
        (
            "max_chain_cluster_size",
            number(s.max_chain_cluster_size as f64),
        ),
        ("max_chain_5hop_value", round3(s.max_chain_5hop_value)),
        (
            "key_chain_edge_count",
            number(s.key_chain_edge_count as f64),
        ),
        ("lightning_rod_count", number(s.lightning_rod_count as f64)),
        ("mean_split_index", round3(s.mean_split_index)),
        ("mean_moat_deflection", round3(s.mean_moat_deflection)),
        ("max_rc_corridor_value", round3(s.max_rc_corridor_value)),
        ("best_blimp_safety", round3(s.best_blimp_safety)),
        ("max_log_launcher_value", round3(s.max_log_launcher_value)),
        ("max_flame_flinger_value", round3(s.max_flame_flinger_value)),
        (
            "max_overgrowth_key_targets",
            number(s.max_overgrowth_key_targets as f64),
        ),
        (
            "best_flank_overgrowth_value",
            round3(s.best_flank_overgrowth_value),
        ),
        ("ability_dilemma_ratio", round3(s.ability_dilemma_ratio)),
        (
            "second_threat_zone_value",
            round3(s.second_threat_zone_value),
        ),
        ("outer_spear_coverage", round3(s.outer_spear_coverage)),
    ]);

    let compartments = Json::Arr(
        map.topology
            .compartments
            .iter()
            .map(|c| {
                object([
                    ("id", number(c.id as f64)),
                    ("area", number(c.area as f64)),
                    ("centroid", pt(c.centroid)),
                    (
                        "bbox",
                        Json::Arr(vec![
                            number(c.bbox.0),
                            number(c.bbox.1),
                            number(c.bbox.2),
                            number(c.bbox.3),
                        ]),
                    ),
                    ("building_ids", building_ids(map, &c.building_indices)),
                    ("key_defense_count", number(c.key_defense_count as f64)),
                    ("total_value", round3(c.total_value)),
                    ("has_th", Json::Bool(c.has_th)),
                    ("has_cc", Json::Bool(c.has_cc)),
                    ("is_dead_zone", Json::Bool(c.is_dead_zone)),
                    ("is_island", Json::Bool(c.is_island)),
                    ("adjacent_compartments", idx_arr(&c.adjacent_compartments)),
                ])
            })
            .collect(),
    );

    let open_channels = Json::Arr(
        map.topology
            .open_channels
            .iter()
            .map(|ch| {
                object([
                    ("pos", tile_json(ch.pos)),
                    ("width", number(ch.width)),
                    ("horizontal", Json::Bool(ch.horizontal)),
                    ("touches_exterior", Json::Bool(ch.touches_exterior)),
                ])
            })
            .collect(),
    );

    let breach_nodes = Json::Arr(
        map.topology
            .breach_nodes
            .iter()
            .map(|n| {
                object([
                    ("pos", tile_json(n.pos)),
                    ("is_junction", Json::Bool(n.is_junction)),
                    ("compartments_opened", idx_arr(&n.compartments_opened)),
                    (
                        "unlocked_key_ids",
                        building_ids(map, &n.unlocked_key_defenses),
                    ),
                    ("unlocked_value", round3(n.unlocked_value)),
                ])
            })
            .collect(),
    );

    let suspect_2x2_gaps = Json::Arr(
        map.topology
            .suspect_2x2_gaps
            .iter()
            .map(|&t| tile_json(t))
            .collect(),
    );

    let sweeper_cones = Json::Arr(
        map.sweeper_cones
            .iter()
            .map(|c| {
                object([
                    ("building_id", string(&map.buildings[c.building_index].id)),
                    ("key", string(&c.key)),
                    ("kind", string(&c.key)),
                    ("x", round3(c.origin.0)),
                    ("y", round3(c.origin.1)),
                    ("origin", pt(c.origin)),
                    ("angle_rad", round3(c.facing_rad)),
                    ("facing_rad", round3(c.facing_rad)),
                    ("half_angle_rad", round3(c.half_angle_rad)),
                    ("min_r", round3(c.min_range)),
                    ("max_r", round3(c.max_range)),
                    ("min_range", round3(c.min_range)),
                    ("max_range", round3(c.max_range)),
                    ("air_only", Json::Bool(c.air_only)),
                    ("covered_sectors", idx_arr(&c.covered_sectors)),
                ])
            })
            .collect(),
    );

    let fireball_candidates = Json::Arr(
        map.fireball_candidates
            .iter()
            .map(|c| {
                let label = format!(
                    "FB {} ({}-invis, {:.1}v)",
                    c.target_key, c.invis_needed, c.total_value
                );
                object([
                    ("target_id", string(&map.buildings[c.target_index].id)),
                    ("target_key", string(&c.target_key)),
                    ("x", round3(c.target_pos.0)),
                    ("y", round3(c.target_pos.1)),
                    ("r", round3(6.0)),
                    ("invis_depth", number(c.invis_needed as f64)),
                    ("value", round3(c.total_value)),
                    ("label", string(label)),
                    ("target_pos", pt(c.target_pos)),
                    ("warden_pos", pt(c.warden_pos)),
                    ("invis_needed", number(c.invis_needed as f64)),
                    (
                        "invis_centers",
                        Json::Arr(c.invis_centers.iter().map(|&p| pt(p)).collect()),
                    ),
                    ("eq_needed", number(c.eq_needed as f64)),
                    ("killed_ids", building_ids(map, &c.killed_buildings)),
                    ("killed_key_ids", building_ids(map, &c.killed_key_defenses)),
                    ("hits_cc", Json::Bool(c.hits_cc)),
                    ("hits_th", Json::Bool(c.hits_th)),
                    ("warden_dps_exposure", round3(c.warden_dps_exposure)),
                    ("total_value", round3(c.total_value)),
                    ("net_score", round3(c.net_score)),
                ])
            })
            .collect(),
    );

    let giant_arrow_rays = Json::Arr(
        map.giant_arrow_rays
            .iter()
            .map(|r| {
                let end = ray_board_end(r.deploy_pos, r.dir);
                let label = format!(
                    "GA {} AD / {} SW ({:.1}v)",
                    r.ad_hits, r.sweeper_hits, r.total_value
                );
                object([
                    ("x0", round3(r.deploy_pos.0)),
                    ("y0", round3(r.deploy_pos.1)),
                    ("x1", round3(end.0)),
                    ("y1", round3(end.1)),
                    ("hits", number(r.hit_buildings.len() as f64)),
                    ("label", string(label)),
                    ("deploy_pos", pt(r.deploy_pos)),
                    ("anchor_id", string(&map.buildings[r.anchor_index].id)),
                    ("anchor_key", string(&r.anchor_key)),
                    ("dir", pt(r.dir)),
                    ("hit_ids", building_ids(map, &r.hit_buildings)),
                    ("killed_ids", building_ids(map, &r.killed_buildings)),
                    ("ad_hits", number(r.ad_hits as f64)),
                    ("sweeper_hits", number(r.sweeper_hits as f64)),
                    ("spell_tower_hits", number(r.spell_tower_hits as f64)),
                    ("key_hits", number(r.key_hits as f64)),
                    ("total_value", round3(r.total_value)),
                ])
            })
            .collect(),
    );

    let (cc_lure, cc_trigger) = match &map.cc_lure {
        Some(cc) => {
            let nearest = (
                cc.closest_deploy_tile.0 as f64 + 0.5,
                cc.closest_deploy_tile.1 as f64 + 0.5,
            );
            let lure = object([
                ("cc_id", string(&map.buildings[cc.cc_index].id)),
                ("cc_pos", pt(cc.cc_pos)),
                ("closest_deploy_tile", tile_json(cc.closest_deploy_tile)),
                ("min_deploy_dist", round3(cc.min_deploy_dist)),
                ("trigger_radius", round3(cc.trigger_radius)),
                ("directly_lureable", Json::Bool(cc.directly_lureable)),
                ("min_lure_walk_dist", round3(cc.min_lure_walk_dist)),
                (
                    "covering_defense_count",
                    number(cc.covering_defense_count as f64),
                ),
                ("covering_dps", round3(cc.covering_dps)),
                ("fireball_killable", Json::Bool(cc.fireball_killable)),
            ]);
            let trigger = object([
                ("x", round3(cc.cc_pos.0)),
                ("y", round3(cc.cc_pos.1)),
                ("radius", round3(cc.trigger_radius)),
                ("min_deploy_dist", round3(cc.min_deploy_dist)),
                ("lureable", Json::Bool(cc.directly_lureable)),
                ("nearest_deploy", pt(nearest)),
            ]);
            (lure, trigger)
        }
        None => (Json::Null, Json::Null),
    };

    let chain_clusters = Json::Arr(
        map.chain_clusters
            .iter()
            .map(|c| {
                object([
                    ("building_ids", building_ids(map, &c.buildings)),
                    ("defense_count", number(c.defense_count as f64)),
                    ("key_defense_count", number(c.key_defense_count as f64)),
                    ("total_value", round3(c.total_value)),
                    ("max_5_hop_value", round3(c.max_5_hop_value)),
                ])
            })
            .collect(),
    );

    let mut chain_links_vec = Vec::new();
    for (cluster_id, cluster) in map.chain_clusters.iter().enumerate() {
        for i in 0..cluster.buildings.len() {
            let a = &map.buildings[cluster.buildings[i]];
            for j in (i + 1)..cluster.buildings.len() {
                let b = &map.buildings[cluster.buildings[j]];
                if a.tile_gap(b) <= 1 {
                    chain_links_vec.push(object([
                        ("x0", round3(a.cx)),
                        ("y0", round3(a.cy)),
                        ("x1", round3(b.cx)),
                        ("y1", round3(b.cy)),
                        ("cluster_id", number(cluster_id as f64)),
                    ]));
                }
            }
        }
    }
    let chain_links = Json::Arr(chain_links_vec);

    let ability_dilemma = object([
        (
            "primary",
            map.ability_dilemma
                .primary
                .as_ref()
                .map_or(Json::Null, |z| threat_zone_json(map, z)),
        ),
        (
            "secondary",
            map.ability_dilemma
                .secondary
                .as_ref()
                .map_or(Json::Null, |z| threat_zone_json(map, z)),
        ),
        (
            "separation_dist",
            round3(map.ability_dilemma.separation_dist),
        ),
        (
            "second_zone_value",
            round3(map.ability_dilemma.second_zone_value),
        ),
        ("dilemma_ratio", round3(map.ability_dilemma.dilemma_ratio)),
    ]);

    let sector_flows = Json::Arr(
        map.sector_flows
            .iter()
            .map(|f| {
                object([
                    ("sector", number(f.sector as f64)),
                    ("angle_rad", round3(f.angle_rad)),
                    ("entry_pos", pt(f.entry_pos)),
                    ("hop_ids", building_ids(map, &f.hop_chain)),
                    (
                        "hops_to_th",
                        f.hops_to_th.map_or(Json::Null, |h| number(h as f64)),
                    ),
                    (
                        "hops_to_core",
                        f.hops_to_core.map_or(Json::Null, |h| number(h as f64)),
                    ),
                    ("moat_deflection", round3(f.moat_deflection)),
                    ("split_index", round3(f.split_index)),
                    ("entry_dps_12", round3(f.entry_dps_12)),
                    ("funnel_trash_count", number(f.funnel_trash_count as f64)),
                ])
            })
            .collect(),
    );

    let flow_arrows = Json::Arr(
        map.sector_flows
            .iter()
            .filter_map(|f| {
                let target_idx = f.hop_chain.get(1).or_else(|| f.hop_chain.first())?;
                let target = map.buildings.get(*target_idx)?;
                Some(object([
                    ("sector", number(f.sector as f64)),
                    ("x0", round3(f.entry_pos.0)),
                    ("y0", round3(f.entry_pos.1)),
                    ("x1", round3(target.cx)),
                    ("y1", round3(target.cy)),
                    ("split_index", round3(f.split_index)),
                ]))
            })
            .collect(),
    );

    let rc_charge_corridors = Json::Arr(
        map.rc_charge_corridors
            .iter()
            .map(|c| {
                object([
                    ("sector", number(c.sector as f64)),
                    ("entry_pos", pt(c.entry_pos)),
                    ("defenses_cleared", building_ids(map, &c.defenses_cleared)),
                    (
                        "key_defenses_cleared",
                        building_ids(map, &c.key_defenses_cleared),
                    ),
                    ("aura_trash_cleared", number(c.aura_trash_cleared as f64)),
                    ("weighted_value_killed", round3(c.weighted_value_killed)),
                    ("l_shape_funnel_score", round3(c.l_shape_funnel_score)),
                    ("single_target_risk", round3(c.single_target_risk)),
                    ("suspect_trap_gap_risk", round3(c.suspect_trap_gap_risk)),
                    ("net_score", round3(c.net_score)),
                ])
            })
            .collect(),
    );

    let blimp_paths = Json::Arr(
        map.blimp_paths
            .iter()
            .map(|p| {
                object([
                    ("sector", number(p.sector as f64)),
                    ("entry_pos", pt(p.entry_pos)),
                    ("target_pos", pt(p.target_pos)),
                    ("targets_th", Json::Bool(p.targets_th)),
                    ("flight_dist", round3(p.flight_dist)),
                    ("sweeper_hits", number(p.sweeper_hits as f64)),
                    ("firespitter_hits", number(p.firespitter_hits as f64)),
                    ("ad_exposure", round3(p.ad_exposure)),
                    ("payload_value", round3(p.payload_value)),
                    ("safety_score", round3(p.safety_score)),
                ])
            })
            .collect(),
    );

    let log_launcher_rays = Json::Arr(
        map.log_launcher_rays
            .iter()
            .map(|r| {
                object([
                    ("sector", number(r.sector as f64)),
                    ("entry_pos", pt(r.entry_pos)),
                    ("target_pos", pt(r.target_pos)),
                    ("walls_pierced", number(r.walls_pierced as f64)),
                    ("defenses_hit", building_ids(map, &r.defenses_hit)),
                    ("key_defenses_hit", building_ids(map, &r.key_defenses_hit)),
                    ("value_score", round3(r.value_score)),
                ])
            })
            .collect(),
    );

    let flame_flinger_spots = Json::Arr(
        map.flame_flinger_spots
            .iter()
            .map(|sp| {
                object([
                    ("deploy_pos", pt(sp.deploy_pos)),
                    (
                        "threatening_defenses",
                        number(sp.threatening_defenses as f64),
                    ),
                    ("threat_dps", round3(sp.threat_dps)),
                    (
                        "reachable_key_ids",
                        building_ids(map, &sp.reachable_key_defenses),
                    ),
                    ("reachable_value", round3(sp.reachable_value)),
                    ("safe_value", round3(sp.safe_value)),
                ])
            })
            .collect(),
    );

    let overgrowth_zones = Json::Arr(
        map.overgrowth_zones
            .iter()
            .map(|z| {
                object([
                    ("center", pt(z.center)),
                    ("radius", round3(z.radius)),
                    (
                        "covered_key_ids",
                        building_ids(map, &z.covered_key_defenses),
                    ),
                    ("suppressed_dps", round3(z.suppressed_dps)),
                    ("covers_th", Json::Bool(z.covers_th)),
                    ("flank_score", round3(z.flank_score)),
                ])
            })
            .collect(),
    );

    object([
        ("overlay_schema", number(1)),
        ("summary", summary),
        ("compartments", compartments),
        ("open_channels", open_channels),
        ("breach_nodes", breach_nodes),
        ("suspect_2x2_gaps", suspect_2x2_gaps),
        ("sweeper_cones", sweeper_cones),
        ("fireball_candidates", fireball_candidates),
        ("giant_arrow_rays", giant_arrow_rays),
        ("cc_lure", cc_lure),
        ("cc_trigger", cc_trigger),
        ("chain_clusters", chain_clusters),
        ("chain_links", chain_links),
        (
            "lightning_rods",
            building_ids(map, &map.lightning_rod_indices),
        ),
        ("ability_dilemma", ability_dilemma),
        ("sector_flows", sector_flows),
        ("flow_arrows", flow_arrows),
        ("rc_charge_corridors", rc_charge_corridors),
        ("blimp_paths", blimp_paths),
        ("log_launcher_rays", log_launcher_rays),
        ("flame_flinger_spots", flame_flinger_spots),
        ("overgrowth_zones", overgrowth_zones),
    ])
}
