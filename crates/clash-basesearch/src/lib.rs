//! Clash-Lab v3 TH17 Competitive War/CWL Base Architect & Co-Evolution Engine.

#![forbid(unsafe_code)]

pub mod audit;
pub mod gen_diagonal;
pub mod gen_freeform;
pub mod generator;
pub mod genome;
pub mod matrix;
pub mod mutate;
pub mod packer;
pub mod redteam;
pub mod skeleton;
pub mod surgery;
pub mod tensor;
pub mod traps;

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_layout::admit::{admit, AdmittedLayout};
use clash_layout::model::{AdmissionPolicy, HolePolicy};
use clash_layout::rules::BaseRules;

use crate::audit::{audit_layout, ProHygieneReport};
use crate::genome::{ArchStyle, BaseGenome, VILLAGE};
use crate::packer::{assemble_layout, find_interior_spawn_holes, pack_th17_buildings};
use crate::skeleton::{build_skeleton, finish_exact_walls, WallSkeleton};
use crate::traps::{place_th17_teslas_and_traps, TrapTrafficHint};

/// Deterministic SplitMix64 PRNG (zero external crates, bit-exact across platforms).
#[derive(Clone, Debug)]
pub struct Rng64(u64);

impl Rng64 {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() % bound as u64) as usize
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64))
    }

    #[inline]
    pub fn range_i32(&mut self, lo: i32, hi_inclusive: i32) -> i32 {
        if hi_inclusive <= lo {
            return lo;
        }
        let span = (hi_inclusive - lo + 1) as usize;
        lo + self.next_usize(span) as i32
    }

    #[inline]
    pub fn chance(&mut self, p: f64) -> bool {
        self.next_f64() < p
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.next_usize(i + 1);
            slice.swap(i, j);
        }
    }
}

/// Complete compiled, legally admitted, and hygiene-audited TH17 base.
#[derive(Clone, Debug)]
pub struct BuiltTh17Base {
    pub genome: BaseGenome,
    pub admitted: AdmittedLayout,
    pub audit: ProHygieneReport,
    pub structural_walls: usize,
}

/// Strict TH17 War/CWL admission policy: exact 325 walls, ZERO interior spawn holes.
pub fn strict_th17_policy() -> AdmissionPolicy {
    AdmissionPolicy {
        holes: HolePolicy::Forbid,
        require_all_walls: true,
        ..AdmissionPolicy::default()
    }
}

/// Construct a complete, legally admitted TH17 War/CWL base from a `BaseGenome`.
pub fn build_th17_base(
    genome: &BaseGenome,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
    traffic_hint: Option<&TrapTrafficHint>,
) -> Result<BuiltTh17Base, String> {
    let skel = build_skeleton(genome);
    build_th17_from_skeleton(skel, genome, rules, catalog, traffic_hint, None)
}

/// Construct a legally admitted TH17 base from ANY custom `WallSkeleton`
/// (procedural compartments, freeform open-channels, or 45-degree diagonal diamonds).
pub fn build_th17_from_skeleton(
    mut skel: WallSkeleton,
    genome: &BaseGenome,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
    traffic_hint: Option<&TrapTrafficHint>,
    family_tag: Option<&str>,
) -> Result<BuiltTh17Base, String> {
    let structural_walls = skel.wall_count;

    let mut slot_rng = Rng64::new(genome.slot_seed);
    let mut pack = pack_th17_buildings(
        &skel,
        genome,
        &mut slot_rng,
        &catalog,
        rules.town_halls[&17].buildings.contains_key("squad"),
        family_tag.is_some(),
    )?;

    // Repair any interior spawn holes by relocating exterior non-core buildings directly over
    // the largest remaining hole cluster (NOT floating wall dots, NOT Hidden Teslas!).
    let mut relocated = vec![false; pack.buildings.len()];
    let repair_holes = |skel: &WallSkeleton,
                        pack: &mut crate::packer::PackGrid,
                        relocated: &mut [bool]| {
        for _pass in 0..32 {
            let holes = find_interior_spawn_holes(skel, &pack.buildings);
            if holes.is_empty() {
                break;
            }
            let &(hx, hy) = holes
                .iter()
                .max_by_key(|&&(ax, ay)| {
                    holes
                        .iter()
                        .filter(|&&(bx, by)| (ax - bx).abs() <= 2 && (ay - by).abs() <= 2)
                        .count()
                })
                .unwrap();

            let mut candidates: Vec<usize> = pack
                .buildings
                .iter()
                .enumerate()
                .rev()
                .filter(|&(i, b)| {
                    !relocated[i]
                        && b.room_id.is_none()
                        && !b.is_core
                        && matches!(b.key, "gs" | "es" | "ds" | "wt" | "at" | "bt")
                })
                .map(|(i, _)| i)
                .collect();
            if family_tag.is_some() {
                candidates.extend(
                    pack.buildings
                        .iter()
                        .enumerate()
                        .rev()
                        .filter(|&(i, b)| {
                            !relocated[i]
                                && b.room_id.is_none()
                                && !b.is_core
                                && !matches!(b.key, "gs" | "es" | "ds" | "wt" | "at" | "bt")
                        })
                        .map(|(i, _)| i),
                );
            }

            let mut patched = false;
            for bi in candidates {
                let sz = pack.buildings[bi].size;
                let old_x = pack.buildings[bi].x;
                let old_y = pack.buildings[bi].y;
                for dy in 0..sz {
                    for dx in 0..sz {
                        pack.occupied[(old_y + dy) as usize][(old_x + dx) as usize] = false;
                    }
                }
                let mut best_pos: Option<(usize, i32, i32)> = None;
                for oy in -(sz)..=1 {
                    for ox in -(sz)..=1 {
                        let nx = hx + ox;
                        let ny = hy + oy;
                        if nx >= 0
                            && ny >= 0
                            && nx + sz <= VILLAGE
                            && ny + sz <= VILLAGE
                            && pack.fits(nx, ny, sz)
                        {
                            let covered = holes
                                .iter()
                                .filter(|&&(px, py)| {
                                    px >= nx - 1 && px <= nx + sz && py >= ny - 1 && py <= ny + sz
                                })
                                .count();
                            if covered > 0 && best_pos.is_none_or(|(bc, _, _)| covered > bc) {
                                best_pos = Some((covered, nx, ny));
                            }
                        }
                    }
                }
                if let Some((_, nx, ny)) = best_pos {
                    for dy in 0..sz {
                        for dx in 0..sz {
                            pack.occupied[(ny + dy) as usize][(nx + dx) as usize] = true;
                        }
                    }
                    pack.buildings[bi].x = nx;
                    pack.buildings[bi].y = ny;
                    pack.buildings[bi].room_id = skel.room_id[ny as usize][nx as usize];
                    relocated[bi] = true;
                    patched = true;
                    break;
                } else {
                    for dy in 0..sz {
                        for dx in 0..sz {
                            pack.occupied[(old_y + dy) as usize][(old_x + dx) as usize] = true;
                        }
                    }
                }
            }
            if !patched {
                break;
            }
        }
    };
    repair_holes(&skel, &mut pack, &mut relocated);

    // Finish exact 325 walls using authentic outer anti-WB corner spacers (ZERO interior clutter!)
    let mut wall_rng = Rng64::new(genome.slot_seed ^ 0x51a7_c0de);
    finish_exact_walls(&mut skel, &pack.occupied, &mut wall_rng);
    // Sync finished walls into pack.occupied before placing Teslas & traps
    for y in 0..VILLAGE {
        for x in 0..VILLAGE {
            if skel.grid[y as usize][x as usize] {
                pack.occupied[y as usize][x as usize] = true;
            }
        }
    }
    // Re-check once after adding exterior finish walls in case a new pocket closed off.
    repair_holes(&skel, &mut pack, &mut relocated);

    // Place 5 Hidden Teslas + 47 TH17 traps via wall-aware path graph & anti-clumping engine
    let mut trap_rng = Rng64::new(genome.trap_seed);
    let traps = place_th17_teslas_and_traps(&skel, &mut pack, genome, traffic_hint, &mut trap_rng);

    let tag = family_tag.unwrap_or_else(|| genome.style.slug());
    let name = format!("v3-th17-{tag}");
    let notes = format!(
        "Clash-Lab TH17 {} (struct_walls={}, cc={}, traps={:?})",
        tag,
        structural_walls,
        genome.cc.name(),
        genome.trap_strategy
    );
    let layout = assemble_layout(name, notes, &skel, &pack.buildings, traps, genome, rules);
    let policy = strict_th17_policy();
    let admitted = admit(layout, rules, Arc::clone(&catalog), &policy).map_err(|report| {
        let issues: Vec<String> = report
            .issues
            .iter()
            .take(5)
            .map(|i| {
                format!(
                    "{}: {} (expected {:?}, actual {:?})",
                    i.code, i.path, i.expected, i.actual
                )
            })
            .collect();
        format!("admission rejected: {}", issues.join("; "))
    })?;
    let audit = audit_layout(admitted.layout(), &catalog);
    if genome.routes && audit.max_backpack_ad_hits > 1 {
        return Err("Route design exposes multiple Air Defenses to one Backpack lane".into());
    }

    Ok(BuiltTh17Base {
        genome: genome.clone(),
        admitted,
        audit,
        structural_walls,
    })
}

/// Deterministic 64-bit FNV-1a fingerprint of a compiled layout's exact walls, buildings,
/// traps, modes, defending heroes, and CC troops (used to eliminate duplicate/no-op mutations).
pub fn layout_fingerprint(layout: &clash_layout::model::Layout) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h = FNV_OFFSET;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    };

    let mut walls: Vec<(i32, i32)> = layout.walls.iter().map(|w| w.position).collect();
    walls.sort_unstable();
    for (x, y) in walls {
        mix(&x.to_le_bytes());
        mix(&y.to_le_bytes());
    }

    let mut bldgs: Vec<(&str, i32, i32, &str)> = layout
        .buildings
        .iter()
        .map(|b| {
            (
                b.key.as_str(),
                b.position.0,
                b.position.1,
                b.mode.map_or("", |m| m.as_str()),
            )
        })
        .collect();
    bldgs.sort_unstable();
    for (k, x, y, m) in bldgs {
        mix(k.as_bytes());
        mix(&x.to_le_bytes());
        mix(&y.to_le_bytes());
        mix(m.as_bytes());
    }

    let mut traps: Vec<(&str, i32, i32, &str)> = layout
        .traps
        .iter()
        .map(|t| {
            (
                t.key.as_str(),
                t.position.0,
                t.position.1,
                t.mode.map_or("", |m| m.as_str()),
            )
        })
        .collect();
    traps.sort_unstable();
    for (k, x, y, m) in traps {
        mix(k.as_bytes());
        mix(&x.to_le_bytes());
        mix(&y.to_le_bytes());
        mix(m.as_bytes());
    }

    for hero in &layout.setup.heroes {
        mix(hero.hero.as_bytes());
    }
    for cc in &layout.setup.cc_troops {
        mix(cc.name.as_bytes());
        mix(&cc.count.to_le_bytes());
    }
    h
}

/// Strictly visible-only 64-bit FNV-1a fingerprint of a layout (walls, non-Tesla buildings
/// and their modes, visible TH17+ Giga Bomb, and visible defending heroes). Excludes Hidden
/// Teslas, hidden traps, and Clan Castle contents so `VisiblePlanCache` can skip Stage-1
/// scouting with zero approximation whenever only hidden defense layers change.
pub fn visible_layout_fingerprint(layout: &clash_layout::model::Layout) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h = FNV_OFFSET;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    };

    mix(&layout.town_hall.to_le_bytes());
    let mut walls: Vec<(i32, i32)> = layout.walls.iter().map(|w| w.position).collect();
    walls.sort_unstable();
    for (x, y) in walls {
        mix(&x.to_le_bytes());
        mix(&y.to_le_bytes());
    }

    let mut bldgs: Vec<(&str, i32, i32, &str)> = layout
        .buildings
        .iter()
        .filter(|b| b.key != "tesla")
        .map(|b| {
            (
                b.key.as_str(),
                b.position.0,
                b.position.1,
                b.mode.map_or("", |m| m.as_str()),
            )
        })
        .collect();
    bldgs.sort_unstable();
    for (k, x, y, m) in bldgs {
        mix(k.as_bytes());
        mix(&x.to_le_bytes());
        mix(&y.to_le_bytes());
        mix(m.as_bytes());
    }

    let mut gigas: Vec<(i32, i32)> = layout
        .traps
        .iter()
        .filter(|t| t.key == "giga")
        .map(|t| t.position)
        .collect();
    gigas.sort_unstable();
    for (x, y) in gigas {
        mix(b"giga");
        mix(&x.to_le_bytes());
        mix(&y.to_le_bytes());
    }

    for hero in &layout.setup.heroes {
        mix(hero.hero.as_bytes());
    }
    h
}

/// Generate a hygiene-passing TH17 base of the given architectural style, retrying seeds cleanly.
pub fn generate_clean_th17_base(
    style: ArchStyle,
    include_crafting: bool,
    seed: u64,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
) -> Result<BuiltTh17Base, String> {
    generate_clean_th17_base_with_opts(style, include_crafting, true, seed, rules, catalog)
}

/// Generate a hygiene-passing TH17 base with explicit Crafting Station & EQ Spell Tower options.
pub fn generate_clean_th17_base_with_opts(
    style: ArchStyle,
    include_crafting: bool,
    allow_eq_tower: bool,
    seed: u64,
    rules: &BaseRules,
    catalog: Arc<Catalog>,
) -> Result<BuiltTh17Base, String> {
    let mut rng = Rng64::new(seed);
    let mut last_err = String::new();
    for _ in 0..128 {
        let genome =
            BaseGenome::random_with_opts(style, include_crafting, allow_eq_tower, &mut rng);
        match build_th17_base(&genome, rules, Arc::clone(&catalog), None) {
            Ok(built) if built.audit.passed => return Ok(built),
            Ok(built) => last_err = built.audit.failures.join(", "),
            Err(e) => last_err = e,
        }
    }
    Err(format!(
        "no clean TH17 base for {} after 128 attempts: {last_err}",
        style.slug()
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use std::sync::Arc;

    use clash_data::catalog::Catalog;
    use clash_layout::rules::BaseRules;

    use super::*;
    use crate::audit::render_ascii;
    use crate::tensor::{encode_layout_tensors, FULL_CHANNELS, SCALAR_DIM, SIDE};

    pub(super) fn load_data() -> (BaseRules, Arc<Catalog>) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let mut catalog = Catalog::load(&root.join("data/generated/catalog.json")).unwrap();
        catalog.add_squad_barracks();
        let mut rules = BaseRules::load(&root.join("data/generated/base_rules.json")).unwrap();
        rules
            .town_halls
            .get_mut(&17)
            .unwrap()
            .buildings
            .insert("squad".into(), 1);
        (rules, Arc::new(catalog))
    }

    #[test]
    fn gates_are_local_and_old_genomes_replay() {
        let mut rng = Rng64::new(719);
        for _ in 0..48 {
            let mut g = BaseGenome::random(ArchStyle::Procedural, false, &mut rng);
            g.open_mouth_mask = g.partition_salt.take().unwrap();
            let before = build_skeleton(&g);
            let mut c = BaseGenome::from_json(&g.to_json()).unwrap();
            c.separate_openings();
            assert_eq!(build_skeleton(&c).grid, before.grid);
            for bit in 0..5 {
                c.open_mouth_mask = 1 << bit;
                c.channel_width = 2;
                let narrow = build_skeleton(&c);
                c.channel_width = 3;
                let wide = build_skeleton(&c);
                assert_eq!(before.room_id, wide.room_id);
                assert!(before.wall_count.abs_diff(wide.wall_count) <= 3);
                assert_eq!(
                    narrow.rooms.iter().filter(|r| r.has_open_mouth).count(),
                    wide.rooms.iter().filter(|r| r.has_open_mouth).count()
                );
            }
        }
    }

    #[test]
    fn route_anchors_are_reserved_in_every_orientation() {
        let mut rng = Rng64::new(441201);
        for i in 0..96 {
            let mut g = BaseGenome::random(ArchStyle::Procedural, false, &mut rng);
            g.rotation = (i % 4) as u8;
            g.mirror_x = i % 8 >= 4;
            g.routes = true;
            g.open_mouth_mask = 1;
            let sk = build_skeleton(&g);
            assert_eq!(
                sk.rooms.iter().map(|r| r.mouth_tiles.len()).sum::<usize>(),
                g.channel_width as usize
            );
            assert!(sk.wall_count <= 325);
            let mut occupied = std::collections::BTreeSet::new();
            for a in skeleton::anchors(&g) {
                let (x, y) = a.position(&g);
                for u in x..x + a.size {
                    for v in y..y + a.size {
                        assert!(occupied.insert((u, v)), "overlapping anchor {}", a.key);
                        assert!(sk.interior[v as usize][u as usize] && !sk.is_wall(u, v));
                    }
                }
            }
            let roundtrip = BaseGenome::from_json(&g.to_json()).unwrap();
            assert!(roundtrip.routes);
            assert_eq!(sk.grid, build_skeleton(&roundtrip).grid);
        }
    }

    #[test]
    fn route_build_protects_at_least_one_ad_from_a_paired_opening() {
        let (rules, catalog) = load_data();
        let mut rng = Rng64::new(291983);
        for _ in 0..100 {
            let mut g = BaseGenome::random(ArchStyle::Procedural, false, &mut rng);
            g.routes = true;
            g.open_mouth_mask = 1;
            let Ok(built) = build_th17_base(&g, &rules, catalog.clone(), None) else {
                continue;
            };
            if !built.audit.passed {
                continue;
            }
            let layout = built.admitted.layout();
            let map = clash_layout::tactical::TacticalMap::analyze(layout, &catalog).unwrap();
            assert_eq!(layout.walls.len(), 325);
            assert!(built.audit.max_arrow_ad_hits <= 2);
            assert_eq!(built.audit.max_backpack_ad_hits, 1);
            let opening = map.strongest_air_opening().unwrap();
            assert!(
                opening
                    .removed
                    .iter()
                    .filter(|&&i| map.buildings[i].key == "ad")
                    .count()
                    <= 3
            );
            return;
        }
        panic!("No qualifying TH17 route layout");
    }

    #[test]
    fn procedural_seeds_change_room_sizes_with_other_settings_frozen() {
        let mut rng = Rng64::new(71452);
        let mut genome = BaseGenome::random(ArchStyle::Procedural, false, &mut rng);
        let mut shapes = std::collections::BTreeSet::new();
        for _ in 0..32 {
            genome.divider_mask = rng.next_u64() as u16;
            let skeleton = build_skeleton(&genome);
            let mut areas = vec![0usize; skeleton.rooms.len()];
            for &id in skeleton.room_id.iter().flatten().flatten() {
                areas[id] += 1;
            }
            areas.sort_unstable();
            shapes.insert(areas);
        }
        assert!(shapes.len() > 16, "room areas collapsed to a few templates");
    }

    #[test]
    fn all_th17_styles_admit_pass_hygiene_and_encode_tensors() {
        let (rules, catalog) = load_data();
        for (i, &style) in ArchStyle::ALL.iter().enumerate() {
            let built = generate_clean_th17_base(
                style,
                false,
                2026_1205 + i as u64 * 97,
                &rules,
                Arc::clone(&catalog),
            )
            .unwrap_or_else(|e| panic!("style {} failed: {e}", style.slug()));
            let layout = built.admitted.layout();
            assert_eq!(
                layout.buildings.iter().filter(|b| b.key == "squad").count(),
                1
            );
            assert!(!layout.buildings.iter().any(|b| b.key == "crafting"));
            let a = &built.audit;
            println!(
                "\n=== {} (struct_walls={} total={}) ===\n\
                 blobs={} alleys={} stubs={} holes={} rooms={} int_stor={} int_bh={} int_minor={} edge_bldgs={}\n\
                 aq_snipe={}/{} fb0={:.1} arrow_ad={} arrow_air={} cc_dist={:.1} ff={:.1} gaps={} traps(GB/Spr/AB/SAM)={}/{}/{}/{} ab_near_ad={}\n\
                 passed={} score={:.1} failures={:?}\n{}",
                style.display_name(),
                built.structural_walls,
                a.wall_count,
                a.wall_2x2_blobs,
                a.wall_1tile_alleys,
                a.wall_interior_stubs,
                a.hole_tiles,
                a.closed_compartments,
                a.interior_storages,
                a.interior_builder_huts,
                a.interior_minor_defs,
                a.edge_border_buildings,
                a.queen_snipeable_core_defs,
                a.total_core_defs,
                a.max_fireball_0invis_value,
                a.max_arrow_ad_hits,
                a.max_arrow_air_hits,
                a.cc_deploy_dist,
                a.max_flame_flinger_value,
                a.decoy_2x2_gaps,
                a.max_gb_cluster_r4,
                a.max_spring_cluster_r4,
                a.max_ab_cluster_r4,
                a.max_sam_cluster_r4,
                a.airbombs_near_ad,
                a.passed,
                a.hygiene_score,
                a.failures,
                render_ascii(built.admitted.layout(), true),
            );
            assert_eq!(a.queen_snipeable_core_defs, 0);
            assert_eq!(a.wall_count, 325);
            assert_eq!(a.hole_tiles, 0);
            assert_eq!(a.wall_2x2_blobs, 0);
            assert_eq!(a.wall_1tile_alleys, 0);
            assert_eq!(a.wall_interior_stubs, 0);
            assert!(
                a.passed,
                "{} failed hygiene: {:?}",
                style.slug(),
                a.failures
            );

            // Verify lossless tensor encoding including ALL trap channels (33..=41)!
            let (tensor, scalars) =
                encode_layout_tensors(built.admitted.layout(), &catalog, Some(a));
            assert_eq!(tensor.len(), FULL_CHANNELS * SIDE * SIDE);
            assert_eq!(scalars.len(), SCALAR_DIM);
            for trap_ch in [32, 33, 34, 35, 36, 37, 38, 39, 40, 41] {
                let sum: f32 = tensor[trap_ch * SIDE * SIDE..(trap_ch + 1) * SIDE * SIDE]
                    .iter()
                    .sum();
                assert!(
                    sum > 0.0,
                    "trap/tesla channel {trap_ch} was unexpectedly all zeros!"
                );
            }

            // Channel 27 (exterior deployable) must be populated & disjoint from walls/interior,
            // and Channel 28 (interior non-wall) must be strictly disjoint from Channel 0 (walls).
            let wall_plane = &tensor[0..SIDE * SIDE];
            let ext_plane = &tensor[27 * SIDE * SIDE..28 * SIDE * SIDE];
            let int_plane = &tensor[28 * SIDE * SIDE..29 * SIDE * SIDE];
            assert!(
                ext_plane.iter().sum::<f32>() > 20.0,
                "channel 27 (exterior deployable) too sparse for {}",
                style.slug()
            );
            assert!(
                int_plane.iter().sum::<f32>() > 100.0,
                "channel 28 (interior) too sparse for {}",
                style.slug()
            );
            for idx in 0..SIDE * SIDE {
                assert!(
                    !(wall_plane[idx] > 0.5 && int_plane[idx] > 0.5),
                    "channel 28 leaked a wall tile at {idx}"
                );
                assert!(
                    !(wall_plane[idx] > 0.5 && ext_plane[idx] > 0.5),
                    "channel 27 leaked onto a wall tile at {idx}"
                );
            }
        }
    }

    #[test]
    fn visible_layout_fingerprint_ignores_hidden_layers_only() {
        let (rules, catalog) = load_data();
        let built = generate_clean_th17_base(
            ArchStyle::DiamondMoat,
            false,
            2026_1212,
            &rules,
            Arc::clone(&catalog),
        )
        .expect("build base");
        let base = built.admitted.layout();
        let vis0 = visible_layout_fingerprint(base);
        let full0 = layout_fingerprint(base);

        // Mutating hidden layers (non-Giga traps, Hidden Teslas, CC troops) must keep
        // visible_fp identical while changing full_fp.
        let mut hidden_mod = base.clone();
        if let Some(t) = hidden_mod.traps.iter_mut().find(|t| t.key != "giga") {
            t.position = (t.position.0 ^ 1, t.position.1);
        }
        if let Some(tes) = hidden_mod.buildings.iter_mut().find(|b| b.key == "tesla") {
            tes.position = (tes.position.0 ^ 1, tes.position.1);
        }
        if let Some(cc) = hidden_mod.setup.cc_troops.first_mut() {
            cc.count += 1;
        }
        assert_eq!(visible_layout_fingerprint(&hidden_mod), vis0);
        assert_ne!(layout_fingerprint(&hidden_mod), full0);

        // Mutating the visible TH17 Giga Bomb must change BOTH fingerprints.
        let mut giga_mod = base.clone();
        if let Some(g) = giga_mod.traps.iter_mut().find(|t| t.key == "giga") {
            g.position = (g.position.0 ^ 1, g.position.1);
            assert_ne!(visible_layout_fingerprint(&giga_mod), vis0);
            assert_ne!(layout_fingerprint(&giga_mod), full0);
        }

        // Mutating a visible building mode must change BOTH fingerprints.
        let mut vis_mod = base.clone();
        if let Some(st) = vis_mod.buildings.iter_mut().find(|b| b.key == "st") {
            st.mode = Some(if st.mode == Some(clash_layout::model::Mode::Rage) {
                clash_layout::model::Mode::Invis
            } else {
                clash_layout::model::Mode::Rage
            });
        }
        assert_ne!(visible_layout_fingerprint(&vis_mod), vis0);
        assert_ne!(layout_fingerprint(&vis_mod), full0);
    }
}
