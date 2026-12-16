//! `clash th17` CLI — TH17 War/CWL Base Architect, 24h-Scout Red-Team Evaluator,
//! Interactive HTML5 Dossier & Replay Exporter, and High-Speed Binary Tensor Bridge
//! for the RTX 4090 PyTorch Neural Co-Evolution Pipeline.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use clash_basesearch::audit::{audit_layout, render_ascii, ProHygieneReport};
use clash_basesearch::genome::{ArchStyle, BaseGenome};
use clash_basesearch::redteam::{
    eval_battle_seed_for_army, evaluate_th17_war_cwl, ArmyTier, NeuralAttackHint, RedTeamConfig,
    WarCwlEval, GRID_LEN,
};
use clash_basesearch::surgery::{polish_layout, PolishConfig};
use clash_basesearch::tensor::{encode_layout_tensors, FULL_CHANNELS, SCALAR_DIM, SIDE};
use clash_basesearch::traps::TrapTrafficHint;
use clash_basesearch::{build_th17_base, Rng64};
use clash_data::catalog::Catalog;
use clash_data::json::{self, Json};
use clash_data::wire;
use clash_engine::setup;
use clash_layout::model::Layout;
use clash_layout::rules::BaseRules;
use clash_layout::tactical::TacticalMap;

use crate::base_dossier::{
    self, ArchetypeDefenseRow, AttackerThBreakdownRow, BaseDossier, DefenseKpis, EmbeddedReplay,
    EvidenceTier, GradeCheck, ProGradeCard, SectorVulnerability, TacticalOverlays,
    TrajectoryHeatmaps,
};
use crate::default_catalog_path;

fn load_catalog_and_rules(th19_dips: bool) -> Result<(Arc<Catalog>, BaseRules), String> {
    let path = default_catalog_path();
    let th19_path = Path::new("data/source/th19-offense-2026-12.json");
    if th19_dips && !th19_path.is_file() {
        return Err("missing TH19 offense overlay".into());
    }
    let mut catalog = if th19_dips {
        Catalog::load_with_th19_offense(&path, th19_path)
            .map_err(|e| format!("failed to load catalog with TH19 overlay: {e}"))?
    } else {
        Catalog::load(&path)
            .map_err(|e| format!("failed to load catalog {}: {e}", path.display()))?
    };
    catalog.add_squad_barracks();
    let mut rules = BaseRules::load(Path::new("data/generated/base_rules.json"))
        .map_err(|e| format!("failed to load base_rules.json: {e}"))?;
    rules
        .town_halls
        .get_mut(&17)
        .ok_or("missing TH17 rules")?
        .buildings
        .insert("squad".into(), 1);
    Ok((Arc::new(catalog), rules))
}

fn flag_str<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn flag_usize(args: &[String], flag: &str, def: usize) -> usize {
    flag_str(args, flag)
        .and_then(|s| s.parse().ok())
        .unwrap_or(def)
}

fn flag_u64(args: &[String], flag: &str, def: u64) -> u64 {
    flag_str(args, flag)
        .and_then(|s| s.parse().ok())
        .unwrap_or(def)
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn write_f32_bin(path: &Path, data: &[f32]) -> Result<(), String> {
    let f = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(f);
    for &v in data {
        w.write_all(&v.to_le_bytes())
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    w.flush()
        .map_err(|e| format!("flush {}: {e}", path.display()))
}

fn read_f32_bin(path: &Path) -> Result<Vec<f32>, String> {
    let mut f = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let (chunks, rem) = bytes.as_chunks::<4>();
    if !rem.is_empty() {
        return Err(format!("{} byte length not multiple of 4", path.display()));
    }
    let mut out = Vec::with_capacity(chunks.len());
    for &chunk in chunks {
        out.push(f32::from_le_bytes(chunk));
    }
    Ok(out)
}

fn audit_to_json(a: &ProHygieneReport) -> Json {
    wire::obj([
        ("passed", Json::Bool(a.passed)),
        ("hygiene_score", wire::num(a.hygiene_score)),
        ("wall_count", wire::num(a.wall_count as f64)),
        ("hole_tiles", wire::num(a.hole_tiles as f64)),
        ("wall_2x2_blobs", wire::num(a.wall_2x2_blobs as f64)),
        ("wall_1tile_alleys", wire::num(a.wall_1tile_alleys as f64)),
        (
            "wall_interior_stubs",
            wire::num(a.wall_interior_stubs as f64),
        ),
        (
            "closed_compartments",
            wire::num(a.closed_compartments as f64),
        ),
        ("interior_storages", wire::num(a.interior_storages as f64)),
        (
            "interior_builder_huts",
            wire::num(a.interior_builder_huts as f64),
        ),
        (
            "interior_minor_defs",
            wire::num(a.interior_minor_defs as f64),
        ),
        (
            "queen_snipeable_core_defs",
            wire::num(a.queen_snipeable_core_defs as f64),
        ),
        ("total_core_defs", wire::num(a.total_core_defs as f64)),
        ("max_gb_cluster_r4", wire::num(a.max_gb_cluster_r4 as f64)),
        (
            "max_spring_cluster_r4",
            wire::num(a.max_spring_cluster_r4 as f64),
        ),
        ("max_ab_cluster_r4", wire::num(a.max_ab_cluster_r4 as f64)),
        ("max_sam_cluster_r4", wire::num(a.max_sam_cluster_r4 as f64)),
        ("airbombs_near_ad", wire::num(a.airbombs_near_ad as f64)),
        ("decoy_2x2_gaps", wire::num(a.decoy_2x2_gaps as f64)),
        (
            "max_fireball_0invis_value",
            wire::num(a.max_fireball_0invis_value),
        ),
        ("max_arrow_ad_hits", wire::num(a.max_arrow_ad_hits as f64)),
        (
            "max_backpack_ad_hits",
            wire::num(a.max_backpack_ad_hits as f64),
        ),
        ("max_arrow_air_hits", wire::num(a.max_arrow_air_hits as f64)),
        ("cc_deploy_dist", wire::num(a.cc_deploy_dist)),
        (
            "max_flame_flinger_value",
            wire::num(a.max_flame_flinger_value),
        ),
        ("ability_dilemma_ratio", wire::num(a.ability_dilemma_ratio)),
        (
            "failures",
            Json::Arr(a.failures.iter().map(wire::string).collect()),
        ),
    ])
}

fn eval_to_json(id: &str, style: &str, ev: &WarCwlEval) -> Json {
    let n = ev.eval_seeds.max(1) as f64;
    let armies_json: Vec<Json> = ev
        .per_army
        .iter()
        .map(|r| {
            wire::obj([
                ("army_id", wire::string(&r.army_id)),
                ("archetype", wire::string(&r.archetype)),
                (
                    "tier",
                    wire::string(match r.tier {
                        ArmyTier::Th17War => "th17_war",
                        ArmyTier::Th18Dip => "th18_dip",
                        ArmyTier::Th19Dip => "th19_dip",
                    }),
                ),
                ("three_star_rate", wire::num(r.three_star_rate)),
                ("avg_stars", wire::num(r.avg_stars)),
                ("defender_trophies", wire::num(r.defender_trophies)),
                ("unused_spells", wire::num(r.unused_spells)),
                ("undeployed_units", wire::num(r.undeployed_units)),
                ("housing", r.housing.clone()),
                ("one_star_or_less_rate", wire::num(r.one_star_or_less_rate)),
                ("avg_time", wire::num(r.avg_time)),
                ("clear_margin", wire::num(r.clear_margin)),
                ("avg_units_left", wire::num(r.avg_units_left)),
                ("avg_destruction", wire::num(r.avg_destruction)),
                ("th_kill_rate", wire::num(r.th_kill_rate)),
                ("timefail_rate", wire::num(r.timefail_rate)),
                ("avg_trap_damage", wire::num(r.avg_trap_damage)),
                (
                    "avg_tower_casts",
                    wire::num(r.defense.tower_casts as f64 / n),
                ),
                (
                    "avg_th_hidden_s",
                    wire::num(r.defense.th_hidden_seconds / n),
                ),
                (
                    "avg_rage_weapon_s",
                    wire::num(r.defense.rage_weapon_seconds / n),
                ),
                ("avg_sweeper_tiles", wire::num(r.defense.sweeper_tiles / n)),
                (
                    "avg_totem_absorbed",
                    wire::num(r.defense.totem_absorbed / n),
                ),
                (
                    "avg_tome_blocked_raw",
                    wire::num(r.defense.tome_blocked_raw / n),
                ),
                ("chosen_angle", wire::num(r.chosen_plan_angle)),
            ])
        })
        .collect();
    wire::obj([
        ("id", wire::string(id)),
        ("style", wire::string(style)),
        ("composite_score", wire::num(ev.composite_score)),
        (
            "mode",
            wire::string(if ev.ranked { "ranked" } else { "war_cwl" }),
        ),
        ("defender_trophies", wire::num(ev.defender_trophies)),
        ("eval_seeds", wire::num(ev.eval_seeds as f64)),
        ("th17_worst_3star", wire::num(ev.th17_worst_3star)),
        ("th17_worst_army", wire::string(&ev.th17_worst_army)),
        (
            "worst_armies",
            Json::Arr(
                ev.per_army
                    .iter()
                    .filter(|row| {
                        row.three_star_rate
                            == ev
                                .per_army
                                .iter()
                                .filter(|other| other.tier == row.tier)
                                .map(|other| other.three_star_rate)
                                .fold(0.0_f64, f64::max)
                    })
                    .map(|row| wire::string(&row.army_id))
                    .collect(),
            ),
        ),
        ("th17_top3_3star", wire::num(ev.th17_top3_3star)),
        ("th17_mean_3star", wire::num(ev.th17_mean_3star)),
        ("th17_avg_stars", wire::num(ev.th17_avg_stars)),
        ("th17_avg_destruction", wire::num(ev.th17_avg_destruction)),
        ("th17_th_surv", wire::num(ev.th17_th_surv)),
        ("th17_timefail_rate", wire::num(ev.th17_timefail_rate)),
        ("dip_mean_3star", wire::num(ev.dip_mean_3star)),
        ("dip_worst_3star", wire::num(ev.dip_worst_3star)),
        ("dip_avg_stars", wire::num(ev.dip_avg_stars)),
        ("dip_avg_destruction", wire::num(ev.dip_avg_destruction)),
        ("dip_th_surv", wire::num(ev.dip_th_surv)),
        ("deception_stars_saved", wire::num(ev.deception_stars_saved)),
        (
            "deception_3star_prevented",
            wire::num(ev.deception_3star_prevented),
        ),
        ("per_army", Json::Arr(armies_json)),
    ])
}

pub fn run(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("--help");
    match sub {
        "generate" => cmd_generate(&args[1..]),
        "mutate" => cmd_mutate(&args[1..]),
        "batch-eval" => cmd_batch_eval(&args[1..]),
        "audit" => cmd_audit(&args[1..]),
        "eval" => cmd_eval(&args[1..]),
        "probe" => cmd_probe(&args[1..]),
        "dossier" => cmd_dossier(&args[1..]),
        "polish" => cmd_polish(&args[1..]),
        _ => {
            println!(concat!(
                "Clash Lab v5 — TH17 War & CWL Base Architect\n\n",
                "Subcommands:\n",
                "  clash th17 generate   --count N --seed S --out DIR [--style SLUG|--templates|--routes|--legacy] [--air-defense] [--crafting] [--no-eq-tower]\n",
                "  clash th17 mutate     --parents P.jsonl --count N --seed S --out DIR [--heatmaps H.f32] [--no-eq-tower]\n",
                "  clash th17 batch-eval --layouts L.jsonl --out S.jsonl [--heatmaps-out H.f32] [--neighbors-out edits.jsonl] [--hints N.jsonl | --probes | --focus --th19-dips [--baseline]]\n",
                "                        [--pilot|--fast|--confirm] [--strict] [--ranked] [--th19-dips] [--seed S] [--threads 14]\n",
                "  clash th17 polish     <layout.json> --out DIR [--iters 50] [--batch 6] [--beam 3] [--fast-seeds 1] [--verify-seeds 5]\n",
                "                        [--hidden-blitz 24] [--ranked] [--confirm] [--th19-dips] [--no-eq-tower] [--seed S] [--threads 14]\n",
        "  clash th17 probe      <layout.json> --out P.json [--air|--air-routes] [--confirm] [--ranked] [--seed S] [--threads 14]\n",
                "  clash th17 audit      <layout.json> [--ascii] [--opening-repairs FILE.jsonl --limit N]\n",
                "  clash th17 eval       <layout.json> [--fast|--confirm] [--ranked] [--th19-dips] [--seed S] [--threads 14] [--out R.json] [--dossier D.html]\n",
                "  clash th17 dossier    <layout.json> --out D.html [--th19-dips] [--seed S] [--threads 14]\n",
            ));
            Ok(())
        }
    }
}

fn cmd_generate(args: &[String]) -> Result<(), String> {
    let count = flag_usize(args, "--count", 40);
    let seed = flag_u64(args, "--seed", 2026_1205);
    let out_dir = PathBuf::from(flag_str(args, "--out").unwrap_or("local/v3-gen"));
    let include_crafting = has_flag(args, "--crafting") && !has_flag(args, "--no-crafting");
    let allow_eq_tower = !has_flag(args, "--no-eq-tower");
    let air_defense = has_flag(args, "--air-defense");
    let use_templates = has_flag(args, "--templates");
    let routes = has_flag(args, "--routes");
    let legacy = has_flag(args, "--legacy");
    if routes && (legacy || use_templates || has_flag(args, "--style")) {
        return Err(
            "--routes requires procedural generation without --style, --templates or --legacy"
                .into(),
        );
    }
    let threads = flag_usize(args, "--threads", 14).max(1);
    let style_filter = flag_str(args, "--style")
        .map(|s| ArchStyle::parse(s).ok_or_else(|| format!("unknown style {s}")))
        .transpose()?;
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let (catalog, rules) = load_catalog_and_rules(false)?;
    let t0 = Instant::now();

    let mut rng = Rng64::new(seed);
    let mut rows_json = Vec::with_capacity(count);
    let mut all_tensors = Vec::with_capacity(count * FULL_CHANNELS * SIDE * SIDE);
    let mut all_scalars = Vec::with_capacity(count * SCALAR_DIM);
    let mut seen_hashes = std::collections::BTreeSet::<u64>::new();

    let mut attempts = 0usize;
    let max_attempts = count * (if routes { 120 } else { 60 }) + 128;
    while rows_json.len() < count && attempts < max_attempts {
        let remaining = count - rows_json.len();
        let batch_n = (remaining * 2)
            .max(threads * 2)
            .min(max_attempts - attempts);
        let mut batch: Vec<(ArchStyle, BaseGenome)> = Vec::with_capacity(batch_n);
        for _ in 0..batch_n {
            let style = style_filter.unwrap_or_else(|| {
                if use_templates {
                    ArchStyle::ALL[1 + attempts % (ArchStyle::ALL.len() - 1)]
                } else {
                    ArchStyle::Procedural
                }
            });
            let mut genome =
                BaseGenome::random_with_opts(style, include_crafting, allow_eq_tower, &mut rng);
            if legacy {
                if let Some(salt) = genome.partition_salt.take() {
                    genome.open_mouth_mask = salt;
                }
            }
            if routes {
                genome.routes = true;
                genome.open_mouth_mask = 1 << (genome.divider_mask % 2);
                if genome.open_mouth_mask == 2
                    && !clash_basesearch::skeleton::build_skeleton(&genome)
                        .rooms
                        .iter()
                        .any(|r| r.has_open_mouth)
                {
                    genome.open_mouth_mask = 1;
                }
            }
            if air_defense {
                use clash_basesearch::genome::{
                    CcPreset, HeroQuartet, SpellTowerPair, TrapStrategy,
                };
                genome.xbow_air_count = 4;
                genome.inferno_singles = 1 + rng.next_usize(2) as u8;
                genome.heroes = HeroQuartet::AqMpRcDd;
                genome.trap_strategy = TrapStrategy::AntiAirBlimp;
                genome.cc = [
                    CcPreset::IceSuperMinionHh,
                    CcPreset::SuperDragonIce,
                    CcPreset::DoubleWitchHhArch,
                    CcPreset::HoundWitchHh,
                ][rng.next_usize(4)];
                genome.spell_towers = [
                    SpellTowerPair::DoubleRage,
                    SpellTowerPair::InvisRage,
                    SpellTowerPair::RagePoison,
                    SpellTowerPair::DoublePoison,
                ][rng.next_usize(4)];
            }
            attempts += 1;
            batch.push((style, genome));
        }

        let n_workers = threads.min(batch.len()).max(1);
        let chunk_sz = batch.len().div_ceil(n_workers);
        let mut results: Vec<
            Option<(
                ArchStyle,
                BaseGenome,
                u64,
                usize,
                ProHygieneReport,
                Layout,
                Vec<f32>,
                Vec<f32>,
            )>,
        > = Vec::with_capacity(batch.len());
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(n_workers);
            for chunk in batch.chunks(chunk_sz) {
                let cat = Arc::clone(&catalog);
                let rules_ref = &rules;
                handles.push(s.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len());
                    for (style, genome) in chunk {
                        if let Ok(built) =
                            build_th17_base(genome, rules_ref, Arc::clone(&cat), None)
                        {
                            if built.audit.passed {
                                let fp =
                                    clash_basesearch::layout_fingerprint(built.admitted.layout());
                                let (t, sc) = encode_layout_tensors(
                                    built.admitted.layout(),
                                    &cat,
                                    Some(&built.audit),
                                );
                                out.push(Some((
                                    *style,
                                    genome.clone(),
                                    fp,
                                    built.structural_walls,
                                    built.audit,
                                    built.admitted.layout().clone(),
                                    t,
                                    sc,
                                )));
                                continue;
                            }
                        }
                        out.push(None);
                    }
                    out
                }));
            }
            for h in handles {
                results.extend(h.join().expect("generate worker"));
            }
        });

        for item in results.into_iter().flatten() {
            if rows_json.len() >= count {
                break;
            }
            let (style, genome, fp, structural_walls, audit, layout, t, sc) = item;
            if !seen_hashes.insert(fp) {
                continue;
            }
            all_tensors.extend_from_slice(&t);
            all_scalars.extend_from_slice(&sc);
            let idx = rows_json.len();
            let id = format!("gen-{idx:05}");
            let row = wire::obj([
                ("id", wire::string(&id)),
                ("style", wire::string(style.slug())),
                ("layout_hash", wire::string(format!("{fp:016x}"))),
                ("structural_walls", wire::num(structural_walls as f64)),
                ("genome", genome.to_json()),
                ("audit", audit_to_json(&audit)),
                ("layout", layout.to_json()),
            ]);
            rows_json.push(row);
        }
    }

    if rows_json.len() < count {
        return Err(format!(
            "generated only {} of {count} clean layouts in {attempts} attempts",
            rows_json.len()
        ));
    }
    let cand_path = out_dir.join("candidates.jsonl");
    {
        let mut f = BufWriter::new(
            File::create(&cand_path).map_err(|e| format!("create {}: {e}", cand_path.display()))?,
        );
        for row in &rows_json {
            writeln!(f, "{}", wire::encode(row))
                .map_err(|e| format!("write {}: {e}", cand_path.display()))?;
        }
    }
    write_f32_bin(&out_dir.join("tensors.f32"), &all_tensors)?;
    write_f32_bin(&out_dir.join("scalars.f32"), &all_scalars)?;

    println!(
        "Generated {} hygiene-passing TH17 bases ({} attempts, {:.2}s) -> {}",
        rows_json.len(),
        attempts,
        t0.elapsed().as_secs_f64(),
        out_dir.display()
    );
    Ok(())
}

fn cmd_mutate(args: &[String]) -> Result<(), String> {
    let parents_path = PathBuf::from(
        flag_str(args, "--parents").ok_or_else(|| "missing --parents <file.jsonl>".to_owned())?,
    );
    let count = flag_usize(args, "--count", 160);
    let seed = flag_u64(args, "--seed", 2026_1206);
    let out_dir = PathBuf::from(flag_str(args, "--out").unwrap_or("local/v3-mut"));
    let heatmaps_path = flag_str(args, "--heatmaps").map(PathBuf::from);
    let force_no_eq = has_flag(args, "--no-eq-tower");
    let threads = flag_usize(args, "--threads", 14).max(1);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let (catalog, rules) = load_catalog_and_rules(false)?;
    let t0 = Instant::now();

    // Load parent genomes + optional worst-counter archetype strings + parent hashes (for dedup!)
    let file =
        File::open(&parents_path).map_err(|e| format!("open {}: {e}", parents_path.display()))?;
    let mut parents: Vec<(BaseGenome, Vec<String>)> = Vec::new();
    let mut seen_hashes = std::collections::BTreeSet::<u64>::new();
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let doc = json::parse(&line).map_err(|e| format!("parse parent json: {e}"))?;
        let mut g = BaseGenome::from_json(doc.at("genome"))?;
        if force_no_eq {
            g.allow_eq_tower = false;
        }
        if let Some(h_str) = doc.get("layout_hash").and_then(Json::opt_str) {
            if let Ok(h_val) = u64::from_str_radix(h_str, 16) {
                seen_hashes.insert(h_val);
            }
        }
        let worst = doc
            .get("worst_army")
            .and_then(Json::opt_str)
            .or_else(|| doc.get("th17_worst_army").and_then(Json::opt_str))
            .map(ToOwned::to_owned);
        let tied: Vec<_> = doc
            .get("worst_armies")
            .and_then(|v| {
                if let Json::Arr(ids) = v {
                    Some(ids)
                } else {
                    None
                }
            })
            .into_iter()
            .flatten()
            .filter_map(Json::opt_str)
            .map(str::to_owned)
            .collect();
        parents.push((
            g,
            if tied.is_empty() {
                worst.into_iter().collect()
            } else {
                tied
            },
        ));
    }
    if parents.is_empty() {
        return Err("no parent genomes loaded".to_owned());
    }

    // Optional per-parent 4x44x44 heatmaps (`[ground, air, failure, tome]`)
    // Blend `failure_heat` (ch 2) and `tome_expiry_heat` (ch 3) directly into trap traffic guidance!
    let parent_hints: Vec<Option<TrapTrafficHint>> = if let Some(hp) = heatmaps_path {
        let raw = read_f32_bin(&hp)?;
        let stride = 4 * GRID_LEN;
        (0..parents.len())
            .map(|i| {
                if (i + 1) * stride <= raw.len() {
                    let base = i * stride;
                    let g_slice = &raw[base..base + GRID_LEN];
                    let a_slice = &raw[base + GRID_LEN..base + 2 * GRID_LEN];
                    let f_slice = &raw[base + 2 * GRID_LEN..base + 3 * GRID_LEN];
                    let t_slice = &raw[base + 3 * GRID_LEN..base + 4 * GRID_LEN];
                    let ground_heat: Vec<f32> = (0..GRID_LEN)
                        .map(|j| g_slice[j] + 0.85 * f_slice[j] + 0.40 * t_slice[j])
                        .collect();
                    let air_heat: Vec<f32> = (0..GRID_LEN)
                        .map(|j| a_slice[j] + 0.85 * f_slice[j] + 0.90 * t_slice[j])
                        .collect();
                    Some(TrapTrafficHint {
                        ground_heat,
                        air_heat,
                    })
                } else {
                    None
                }
            })
            .collect()
    } else {
        vec![None; parents.len()]
    };

    let mut rng = Rng64::new(seed);
    let mut rows_json = Vec::with_capacity(count);
    let mut all_tensors = Vec::with_capacity(count * FULL_CHANNELS * SIDE * SIDE);
    let mut all_scalars = Vec::with_capacity(count * SCALAR_DIM);

    let mut attempts = 0usize;
    let max_attempts = count * 22 + 96;
    while rows_json.len() < count && attempts < max_attempts {
        let remaining = count - rows_json.len();
        let batch_n = (remaining * 2)
            .max(threads * 2)
            .min(max_attempts - attempts);
        let mut batch: Vec<(BaseGenome, Option<usize>)> = Vec::with_capacity(batch_n);
        for _ in 0..batch_n {
            let pi = rng.next_usize(parents.len());
            let (ref parent_g, ref worst_opt) = parents[pi];
            let mut child_g = if !worst_opt.is_empty() {
                let w = &worst_opt[rng.next_usize(worst_opt.len())];
                if rng.chance(0.50) {
                    parent_g.mutate_counter_archetype(w, &mut rng)
                } else {
                    parent_g.mutate(&mut rng).0
                }
            } else {
                parent_g.mutate(&mut rng).0
            };
            if !child_g.allow_eq_tower && child_g.spell_towers.uses_eq() {
                child_g.spell_towers =
                    clash_basesearch::genome::SpellTowerPair::pick(false, &mut rng);
            }
            attempts += 1;
            let same_frame = child_g.style == parent_g.style
                && child_g.rotation == parent_g.rotation
                && child_g.mirror_x == parent_g.mirror_x
                && child_g.shift_x == parent_g.shift_x
                && child_g.shift_y == parent_g.shift_y
                && child_g.core_w_delta == parent_g.core_w_delta
                && child_g.core_h_delta == parent_g.core_h_delta
                && child_g.partition_salt == parent_g.partition_salt
                && child_g.routes == parent_g.routes
                && child_g.channel_width == parent_g.channel_width
                && child_g.divider_mask == parent_g.divider_mask
                && child_g.open_mouth_mask == parent_g.open_mouth_mask;
            batch.push((child_g, if same_frame { Some(pi) } else { None }));
        }

        let n_workers = threads.min(batch.len()).max(1);
        let chunk_sz = batch.len().div_ceil(n_workers);
        let mut results: Vec<
            Option<(
                BaseGenome,
                u64,
                usize,
                ProHygieneReport,
                Layout,
                Vec<f32>,
                Vec<f32>,
            )>,
        > = Vec::with_capacity(batch.len());
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(n_workers);
            for chunk in batch.chunks(chunk_sz) {
                let cat = Arc::clone(&catalog);
                let rules_ref = &rules;
                let hints_ref = &parent_hints;
                handles.push(s.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len());
                    for (child_g, hint_idx) in chunk {
                        let hint = hint_idx.and_then(|idx| hints_ref[idx].as_ref());
                        if let Ok(built) =
                            build_th17_base(child_g, rules_ref, Arc::clone(&cat), hint)
                        {
                            if built.audit.passed {
                                let fp =
                                    clash_basesearch::layout_fingerprint(built.admitted.layout());
                                let (t, sc) = encode_layout_tensors(
                                    built.admitted.layout(),
                                    &cat,
                                    Some(&built.audit),
                                );
                                out.push(Some((
                                    child_g.clone(),
                                    fp,
                                    built.structural_walls,
                                    built.audit,
                                    built.admitted.layout().clone(),
                                    t,
                                    sc,
                                )));
                                continue;
                            }
                        }
                        out.push(None);
                    }
                    out
                }));
            }
            for h in handles {
                results.extend(h.join().expect("mutate worker"));
            }
        });

        for item in results.into_iter().flatten() {
            if rows_json.len() >= count {
                break;
            }
            let (child_g, fp, structural_walls, audit, layout, t, sc) = item;
            if !seen_hashes.insert(fp) {
                continue;
            }
            all_tensors.extend_from_slice(&t);
            all_scalars.extend_from_slice(&sc);
            let idx = rows_json.len();
            let id = format!("mut-{idx:05}");
            let row = wire::obj([
                ("id", wire::string(&id)),
                ("style", wire::string(child_g.style.slug())),
                ("layout_hash", wire::string(format!("{fp:016x}"))),
                ("structural_walls", wire::num(structural_walls as f64)),
                ("genome", child_g.to_json()),
                ("audit", audit_to_json(&audit)),
                ("layout", layout.to_json()),
            ]);
            rows_json.push(row);
        }
    }

    let cand_path = out_dir.join("candidates.jsonl");
    {
        let mut f = BufWriter::new(
            File::create(&cand_path).map_err(|e| format!("create {}: {e}", cand_path.display()))?,
        );
        for row in &rows_json {
            writeln!(f, "{}", wire::encode(row))
                .map_err(|e| format!("write {}: {e}", cand_path.display()))?;
        }
    }
    write_f32_bin(&out_dir.join("tensors.f32"), &all_tensors)?;
    write_f32_bin(&out_dir.join("scalars.f32"), &all_scalars)?;

    println!(
        "Mutated {} hygiene-passing TH17 bases from {} parents ({} attempts, {:.2}s) -> {}",
        rows_json.len(),
        parents.len(),
        attempts,
        t0.elapsed().as_secs_f64(),
        out_dir.display()
    );
    Ok(())
}

fn evaluation_config(args: &[String], seed: u64, threads: usize) -> RedTeamConfig {
    let confirm = has_flag(args, "--confirm");
    let fast = has_flag(args, "--fast");
    let mut cfg = if confirm {
        RedTeamConfig::war_confirm(seed, threads)
    } else if fast {
        RedTeamConfig::fast(seed, threads)
    } else {
        RedTeamConfig {
            seed,
            threads,
            ..RedTeamConfig::default()
        }
    };
    if confirm {
        cfg.max_th17_armies = 13;
        cfg.max_dip_armies = if has_flag(args, "--th19-dips") { 16 } else { 8 };
    }
    if has_flag(args, "--ranked") {
        cfg.ranked = true;
        cfg.tactical_k = if confirm { 3 } else { 2 };
        cfg.surgical_variants = 0;
        cfg.scout_samples = if confirm { 2 } else { 1 };
        cfg.measure_deception = false;
    }
    cfg
}

fn cmd_batch_eval(args: &[String]) -> Result<(), String> {
    let layouts_path = PathBuf::from(
        flag_str(args, "--layouts").ok_or_else(|| "missing --layouts <file.jsonl>".to_owned())?,
    );
    let out_path = PathBuf::from(
        flag_str(args, "--out").ok_or_else(|| "missing --out <scores.jsonl>".to_owned())?,
    );
    let heatmaps_out = flag_str(args, "--heatmaps-out").map(PathBuf::from);
    let hints_path = flag_str(args, "--hints").map(PathBuf::from);
    let seed = flag_u64(args, "--seed", 2026_1205);
    let threads = flag_usize(args, "--threads", 14);
    let th19_dips = has_flag(args, "--th19-dips");
    let focus = has_flag(args, "--focus");
    let probes = has_flag(args, "--probes");
    let baseline = has_flag(args, "--baseline");
    if baseline && !focus {
        return Err("--baseline requires --focus".into());
    }
    if focus && (!th19_dips || hints_path.is_some() || probes) {
        return Err(
            "--focus requires --th19-dips and is incompatible with --probes and --hints".into(),
        );
    }
    if probes && (th19_dips || hints_path.is_some() || has_flag(args, "--ranked")) {
        return Err("--probes uses the TH17 war diagnostic roster without hints or dips".into());
    }
    let mut cfg = evaluation_config(args, seed, threads);
    let pilot = has_flag(args, "--pilot");
    if pilot {
        if focus
            || probes
            || !th19_dips
            || cfg.ranked
            || has_flag(args, "--confirm")
            || hints_path.is_some()
        {
            return Err(
                "--pilot requires ordinary War --th19-dips without hints or confirmation".into(),
            );
        }
        cfg = RedTeamConfig::fast(seed, threads);
        cfg.scout_samples = 1;
        cfg.tactical_k = 2;
        cfg.surgical_variants = 0;
    }
    if focus && !has_flag(args, "--confirm") {
        cfg.tactical_k = if cfg.ranked { 2 } else { 3 };
        cfg.scout_samples = 1;
        cfg.surgical_variants = 0;
    }
    let (catalog, rules) = load_catalog_and_rules(th19_dips)?;
    let t0 = Instant::now();

    // Load optional neural attacker hints keyed by candidate `id`
    let mut hints_by_id: BTreeMap<String, Vec<NeuralAttackHint>> = BTreeMap::new();
    if let Some(hp) = hints_path {
        if hp.is_file() {
            let f = File::open(&hp).map_err(|e| format!("open {}: {e}", hp.display()))?;
            for line in BufReader::new(f).lines() {
                let line = line.map_err(|e| e.to_string())?;
                if line.trim().is_empty() {
                    continue;
                }
                let doc = json::parse(&line).map_err(|e| format!("parse hint: {e}"))?;
                let id = doc.at("id").str().to_owned();
                let mut vec_h = Vec::new();
                if let Some(Json::Arr(arr)) = doc.get("hints") {
                    for h in arr {
                        if let Some(army_id) = h.get("army_id").and_then(Json::opt_str) {
                            let angle = h.at("entry_angle_rad").f64();
                            let tempo = h
                                .get("tempo_scale")
                                .and_then(|v| match v {
                                    Json::Num(n) => Some(*n),
                                    _ => None,
                                })
                                .unwrap_or(1.0);
                            vec_h.push(NeuralAttackHint {
                                army_id: army_id.to_owned(),
                                entry_angle_rad: angle,
                                tempo_scale: tempo,
                            });
                        }
                    }
                }
                hints_by_id.insert(id, vec_h);
            }
        }
    }

    let f =
        File::open(&layouts_path).map_err(|e| format!("open {}: {e}", layouts_path.display()))?;
    let mut rows: Vec<(String, String, Layout)> = Vec::new();
    for line in BufReader::new(f).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let doc = json::parse(&line).map_err(|e| format!("parse layout line: {e}"))?;
        let id = doc
            .get("id")
            .and_then(Json::opt_str)
            .unwrap_or("base")
            .to_owned();
        let style = doc
            .get("style")
            .and_then(Json::opt_str)
            .unwrap_or("custom")
            .to_owned();
        let ljson = doc.get("layout").unwrap_or(&doc);
        let layout = Layout::from_json(ljson).map_err(|r| format!("bad layout {id}: {r:?}"))?;
        rows.push((id, style, layout));
    }

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
    }
    let mut out_f = BufWriter::new(
        File::create(&out_path).map_err(|e| format!("create {}: {e}", out_path.display()))?,
    );
    let mut neighbors = if let Some(path) = flag_str(args, "--neighbors-out") {
        if cfg.ranked || probes || focus || !th19_dips || !has_flag(args, "--strict") {
            return Err(
                "--neighbors-out requires --strict --th19-dips in ordinary War mode".into(),
            );
        }
        Some(BufWriter::new(
            File::create_new(path).map_err(|e| format!("{path}: {e}"))?,
        ))
    } else {
        None
    };
    let mut all_heatmaps: Vec<f32> = Vec::new();

    for (i, (id, style, layout)) in rows.iter().enumerate() {
        let hints = hints_by_id.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let mut baseline_audit = None;
        if focus || pilot || has_flag(args, "--strict") {
            clash_layout::admit::admit(
                layout.clone(),
                &rules,
                Arc::clone(&catalog),
                &clash_basesearch::strict_th17_policy(),
            )
            .map_err(|report| format!("{id}: {:?}", report.issues))?;
            let report = audit_layout(layout, &catalog);
            if !report.passed {
                if !baseline {
                    return Err(format!("{id}: {:?}", report.failures));
                }
                eprintln!("Control {id} failed design checks: {:?}", report.failures);
            }
            if baseline {
                baseline_audit = Some(audit_to_json(&report));
            }
        }
        let ev = if focus {
            clash_basesearch::redteam::evaluate_focus(layout, Arc::clone(&catalog), &cfg)?
        } else if probes {
            clash_basesearch::redteam::evaluate_th17_probes(layout, Arc::clone(&catalog), &cfg)?
        } else {
            evaluate_th17_war_cwl(layout, Arc::clone(&catalog), &cfg, hints)?
        };
        let mut j = eval_to_json(id, style, &ev);
        if let (Json::Obj(fields), Some(audit)) = (&mut j, baseline_audit) {
            fields.push(("baseline_audit".into(), audit));
        }
        writeln!(out_f, "{}", wire::encode(&j)).map_err(|e| format!("write: {e}"))?;
        if let Some(writer) = neighbors.as_mut() {
            for (n, (child, report, edit)) in
                clash_basesearch::surgery::route_neighbors(layout, &ev, &rules, &catalog, seed)?
                    .into_iter()
                    .enumerate()
            {
                let row = wire::obj([
                    ("id", wire::string(format!("{id}-edit{n}"))),
                    ("parent", wire::string(id)),
                    ("style", wire::string(style)),
                    ("edit", wire::string(edit)),
                    (
                        "layout_hash",
                        wire::string(format!(
                            "{:016x}",
                            clash_basesearch::layout_fingerprint(&child)
                        )),
                    ),
                    ("audit", audit_to_json(&report)),
                    ("layout", child.to_json()),
                ]);
                writeln!(writer, "{}", wire::encode(&row)).map_err(|e| e.to_string())?;
            }
        }
        if heatmaps_out.is_some() {
            all_heatmaps.extend_from_slice(&ev.ground_heat);
            all_heatmaps.extend_from_slice(&ev.air_heat);
            all_heatmaps.extend_from_slice(&ev.failure_heat);
            all_heatmaps.extend_from_slice(&ev.tome_expiry_heat);
        }
        println!(
            "[{}/{}] {} ({}) | score={:.1} | TH17 worst={:.0}% ({}) top3={:.0}% mean={:.0}% stars={:.2} | Dip 3*={:.0}% stars={:.2} | dec={:+.2}*",
            i + 1,
            rows.len(),
            id,
            style,
            ev.composite_score,
            ev.th17_worst_3star * 100.0,
            ev.th17_worst_army,
            ev.th17_top3_3star * 100.0,
            ev.th17_mean_3star * 100.0,
            ev.th17_avg_stars,
            ev.dip_mean_3star * 100.0,
            ev.dip_avg_stars,
            ev.deception_stars_saved,
        );
    }
    if let Some(mut writer) = neighbors {
        writer.flush().map_err(|e| e.to_string())?;
    }
    out_f.flush().map_err(|e| e.to_string())?;
    if let Some(hp) = heatmaps_out {
        write_f32_bin(&hp, &all_heatmaps)?;
    }

    println!(
        "Batch-evaluated {} bases in {:.1}s -> {}",
        rows.len(),
        t0.elapsed().as_secs_f64(),
        out_path.display()
    );
    Ok(())
}

fn load_single_layout(path: &Path) -> Result<Layout, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let doc = json::parse(&text).map_err(|e| format!("parse {}: {e}", path.display()))?;
    let ljson = doc.get("layout").unwrap_or(&doc);
    Layout::from_json(ljson).map_err(|r| format!("invalid layout {}: {r:?}", path.display()))
}

fn opening_forecast(scout: &clash_layout::tactical::TacticalMap) -> Json {
    let Some(pair) = scout.strongest_air_opening() else {
        return Json::Null;
    };
    let ray = &scout.giant_arrow_rays[pair.ray];
    let xy = |(x, y): (f64, f64)| Json::Arr(vec![wire::num(x), wire::num(y)]);
    let targets = pair.removed.iter().map(|&i| {
        let b = &scout.buildings[i];
        wire::obj([
            ("key", wire::string(&b.key)),
            ("center", xy((b.cx, b.cy))),
            ("combined", Json::Bool(pair.combined.contains(&i))),
        ])
    });
    wire::obj([
        ("queen", xy(ray.deploy_pos)),
        ("direction", xy(ray.dir)),
        ("duke", xy(pair.duke)),
        ("removed", wire::arr(targets)),
        ("hp", wire::num(pair.hp_removed)),
    ])
}

fn cmd_audit(args: &[String]) -> Result<(), String> {
    let path = PathBuf::from(
        args.first()
            .ok_or_else(|| "usage: clash th17 audit <layout.json> [--ascii]".to_owned())?,
    );
    let show_ascii = has_flag(args, "--ascii");
    let (catalog, rules) = load_catalog_and_rules(false)?;
    let layout = load_single_layout(&path)?;
    clash_layout::admit::admit(
        layout.clone(),
        &rules,
        Arc::clone(&catalog),
        &clash_basesearch::strict_th17_policy(),
    )
    .map_err(|report| format!("TH17 legality check failed: {:?}", report.issues))?;
    let a = audit_layout(&layout, &catalog);
    println!("=== TH17 Pro Hygiene Audit: {} ===", path.display());
    println!(
        "PASS={} | hygiene_score={:.1} | walls={} holes={} blobs={} alleys={} stubs={} rooms={}",
        a.passed,
        a.hygiene_score,
        a.wall_count,
        a.hole_tiles,
        a.wall_2x2_blobs,
        a.wall_1tile_alleys,
        a.wall_interior_stubs,
        a.closed_compartments
    );
    println!(
        "Interior: storages={}/9 bh={}/5 minor_defs={}/9 core_defs={} | edge_bldgs={}",
        a.interior_storages,
        a.interior_builder_huts,
        a.interior_minor_defs,
        a.interior_core_defs,
        a.edge_border_buildings
    );
    println!(
        "Dissection: AQ-snipeable core={}/{} | FB 0-invis={:.1} | Arrow AD={} Air={} | CC dist={:.1} (lure={}) | FF={:.1} | 2x2 gaps={}",
        a.queen_snipeable_core_defs,
        a.total_core_defs,
        a.max_fireball_0invis_value,
        a.max_arrow_ad_hits,
        a.max_arrow_air_hits,
        a.cc_deploy_dist,
        a.cc_lureable,
        a.max_flame_flinger_value,
        a.decoy_2x2_gaps
    );
    println!(
        "Traps (max r<=4 cluster): GB={} Spring={} AirBomb={} SAM={} | AirBombs near AD={}",
        a.max_gb_cluster_r4,
        a.max_spring_cluster_r4,
        a.max_ab_cluster_r4,
        a.max_sam_cluster_r4,
        a.airbombs_near_ad
    );
    if !a.failures.is_empty() {
        println!("Failures: {:?}", a.failures);
    }
    let scout = clash_layout::tactical::TacticalMap::analyze(&layout, &catalog)?;
    if let Some(pair) = scout.strongest_air_opening() {
        let sites = pair
            .removed
            .iter()
            .map(|&i| format!("{}@{:?}", scout.buildings[i].key, scout.buildings[i].pos))
            .collect::<Vec<_>>();
        println!(
            "Opening forecast | Queen {:.2?} | Duke {:.2?} | {:.0} HP | projected removals {}",
            scout.giant_arrow_rays[pair.ray].deploy_pos,
            pair.duke,
            pair.hp_removed,
            sites.join(", ")
        );
    }
    if show_ascii {
        println!("\n{}", render_ascii(&layout, true));
    }
    if !a.passed && flag_str(args, "--opening-repairs").is_none() {
        return Err("TH17 hygiene check failed".to_owned());
    }
    if let Some(dest) = flag_str(args, "--opening-repairs") {
        let repairs = clash_basesearch::surgery::opening_repairs(
            &layout,
            &rules,
            &catalog,
            flag_usize(args, "--limit", 4),
        )?;
        let source_opening = opening_forecast(&scout);
        let mut rows = Vec::new();
        for (i, (mut edited, report, tag)) in repairs.into_iter().enumerate() {
            let id = format!(
                "opening-{:016x}-{}",
                clash_basesearch::layout_fingerprint(&layout),
                i + 1
            );
            let forecast = opening_forecast(&clash_layout::tactical::TacticalMap::analyze(
                &edited, &catalog,
            )?);
            edited.name = id.clone();
            println!("{id} | {tag}");
            rows.push(wire::encode(&wire::obj([
                ("id", wire::string(id)),
                ("style", wire::string("opening-repair")),
                ("change", wire::string(tag)),
                ("opening", forecast),
                ("source_opening", source_opening.clone()),
                ("layout", edited.to_json()),
                ("audit", audit_to_json(&report)),
            ])));
        }
        if rows.is_empty() {
            return Err(
                "No opening repairs passed re-scouting and the structural audit".to_owned(),
            );
        }
        let mut file = File::create_new(dest).map_err(|e| format!("create {dest}: {e}"))?;
        for row in rows {
            writeln!(file, "{row}").map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn build_v3_pro_grade(audit: &ProHygieneReport, ev: &WarCwlEval) -> ProGradeCard {
    let wall_ok = audit.wall_count == 325
        && audit.hole_tiles == 0
        && audit.wall_2x2_blobs == 0
        && audit.wall_1tile_alleys == 0
        && audit.wall_interior_stubs == 0;
    let wall_status = if wall_ok { "pass" } else { "fail" };
    let c1 = GradeCheck {
        name: "Legality & Wall Hygiene".to_owned(),
        status: wall_status.to_owned(),
        measured: format!(
            "{}w / {}h / {}b / {}a",
            audit.wall_count, audit.hole_tiles, audit.wall_2x2_blobs, audit.wall_1tile_alleys
        ),
        target: "325w / 0h / 0b / 0a".to_owned(),
        detail: format!(
            "{}/325 walls, {} spawn holes, {} 2x2 blobs, {} 1-tile alleys, {} stubs.",
            audit.wall_count,
            audit.hole_tiles,
            audit.wall_2x2_blobs,
            audit.wall_1tile_alleys,
            audit.wall_interior_stubs
        ),
    };

    let aq_status = if audit.queen_snipeable_core_defs == 0 {
        "pass"
    } else {
        "fail"
    };
    let c2 = GradeCheck {
        name: "Queen 5-Tile Standoff".to_owned(),
        status: aq_status.to_owned(),
        measured: format!(
            "{}/{} core",
            audit.queen_snipeable_core_defs, audit.total_core_defs
        ),
        target: "≤2 AQ-snipe core".to_owned(),
        detail: format!(
            "{} of {} core defenses reachable by an exterior Archer Queen.",
            audit.queen_snipeable_core_defs, audit.total_core_defs
        ),
    };

    let fb_status = if audit.max_fireball_0invis_value <= 9.5 {
        "pass"
    } else if audit.max_fireball_0invis_value <= 11.5 {
        "warn"
    } else {
        "fail"
    };
    let c3 = GradeCheck {
        name: "0-Invis Fireball Denial".to_owned(),
        status: fb_status.to_owned(),
        measured: format!("{:.1}v", audit.max_fireball_0invis_value),
        target: "≤9.5v (max 11.5v)".to_owned(),
        detail: format!(
            "Worst 0-invis Warden Fireball extracts {:.1} value.",
            audit.max_fireball_0invis_value
        ),
    };

    let cc_ga_status =
        if !audit.cc_lureable && audit.cc_deploy_dist >= 13.5 && audit.max_arrow_ad_hits < 3 {
            if audit.max_arrow_air_hits <= 3 {
                "pass"
            } else {
                "warn"
            }
        } else if !audit.cc_lureable && audit.max_arrow_ad_hits < 3 {
            "warn"
        } else {
            "fail"
        };
    let c4 = GradeCheck {
        name: "CC Unlureable & Giant Arrow".to_owned(),
        status: cc_ga_status.to_owned(),
        measured: format!(
            "{:.1}t · {} AD / {} air",
            audit.cc_deploy_dist, audit.max_arrow_ad_hits, audit.max_arrow_air_hits
        ),
        target: "≥13.5t & <3 AD".to_owned(),
        detail: format!(
            "CC deploy distance {:.1}t ({}); worst Giant Arrow hits {} AD ({} air/key).",
            audit.cc_deploy_dist,
            if audit.cc_lureable {
                "lureable"
            } else {
                "safe"
            },
            audit.max_arrow_ad_hits,
            audit.max_arrow_air_hits
        ),
    };

    let traps_clean = audit.max_gb_cluster_r4 <= 2
        && audit.max_spring_cluster_r4 <= 2
        && audit.max_ab_cluster_r4 <= 3
        && audit.max_sam_cluster_r4 <= 3
        && audit.airbombs_near_ad == 0;
    let trap_status = if traps_clean && ev.deception_stars_saved >= 0.25 {
        "pass"
    } else if traps_clean {
        "warn"
    } else {
        "fail"
    };
    let c5 = GradeCheck {
        name: "Trap Spread & Ambush".to_owned(),
        status: trap_status.to_owned(),
        measured: format!(
            "{}/{}/{}/{} · {:+.2}★",
            audit.max_gb_cluster_r4,
            audit.max_spring_cluster_r4,
            audit.max_ab_cluster_r4,
            audit.max_sam_cluster_r4,
            ev.deception_stars_saved
        ),
        target: "≤2/2/3/3 & ≥+0.25★".to_owned(),
        detail: format!(
            "Max r≤4 trap clusters GB={} Sp={} AB={} SAM={}, AB near AD={}; hidden traps save {:+.2}★ ({:+.0}% 3★ prevented).",
            audit.max_gb_cluster_r4,
            audit.max_spring_cluster_r4,
            audit.max_ab_cluster_r4,
            audit.max_sam_cluster_r4,
            audit.airbombs_near_ad,
            ev.deception_stars_saved,
            ev.deception_3star_prevented * 100.0
        ),
    };

    let tank_status = if audit.interior_storages >= 3
        && audit.interior_builder_huts >= 5
        && audit.max_flame_flinger_value <= 8.5
    {
        "pass"
    } else if audit.interior_storages >= 2 && audit.max_flame_flinger_value <= 11.0 {
        "warn"
    } else {
        "fail"
    };
    let c6 = GradeCheck {
        name: "Interior Tanking & FF Denial".to_owned(),
        status: tank_status.to_owned(),
        measured: format!(
            "{} stor · {} BH · {:.1} FF",
            audit.interior_storages, audit.interior_builder_huts, audit.max_flame_flinger_value
        ),
        target: "≥3 stor · 5 BH · ≤8.5 FF".to_owned(),
        detail: format!(
            "{} interior tanking storages, {}/5 interior core-repairing Builder Huts, worst Flame Flinger value {:.1}.",
            audit.interior_storages, audit.interior_builder_huts, audit.max_flame_flinger_value
        ),
    };

    let war_status = if ev.th17_mean_3star <= 0.35 {
        "pass"
    } else if ev.th17_mean_3star <= 0.50 {
        "warn"
    } else {
        "fail"
    };
    let c7 = GradeCheck {
        name: "TH17 Defense".to_owned(),
        status: war_status.to_owned(),
        measured: format!(
            "{:.0}% 3★ · {:.2}★",
            ev.th17_mean_3star * 100.0,
            ev.th17_avg_stars
        ),
        target: "≤35% 3★ allowed".to_owned(),
        detail: format!(
            "TH17 mean 3★ {:.1}% ({:.2}★, {:.1}% destr, {:.0}% timefails).",
            ev.th17_mean_3star * 100.0,
            ev.th17_avg_stars,
            ev.th17_avg_destruction,
            ev.th17_timefail_rate * 100.0
        ),
    };

    let dip_status = if ev.dip_mean_3star <= 0.55 {
        "pass"
    } else if ev.dip_mean_3star <= 0.75 {
        "warn"
    } else {
        "fail"
    };
    let c8 = GradeCheck {
        name: "TH18/19 CWL Dip Defense".to_owned(),
        status: dip_status.to_owned(),
        measured: format!(
            "{:.0}% 3★ · {:.2}★",
            ev.dip_mean_3star * 100.0,
            ev.dip_avg_stars
        ),
        target: "≤55% dip 3★".to_owned(),
        detail: format!(
            "TH18/19 CWL Dip mean 3★ {:.1}% ({:.2}★, {:.1}% destr, {:.0}% TH survival).",
            ev.dip_mean_3star * 100.0,
            ev.dip_avg_stars,
            ev.dip_avg_destruction,
            ev.dip_th_surv * 100.0
        ),
    };

    let checks = vec![c1, c2, c3, c4, c5, c6, c7, c8];
    let overall_grade = ProGradeCard::letter_grade(&checks);
    ProGradeCard {
        overall_grade,
        checks,
    }
}

fn export_interactive_dossier(
    layout: &Layout,
    catalog: Arc<Catalog>,
    ev: &WarCwlEval,
    seed: u64,
    out_html: &Path,
) -> Result<(), String> {
    let layout_json = layout.to_json();
    let tmap = TacticalMap::analyze(layout, &catalog)?;
    let overlay_json = tmap.to_overlay_json();
    let mut overlays = TacticalOverlays::from_overlay_json(&overlay_json);
    let audit = audit_layout(layout, &catalog);
    overlays.pro_grade = Some(build_v3_pro_grade(&audit, ev));

    // Wire REAL simulation Building Survival, Traffic Heatmap, and 5-channel Trajectory Heatmaps!
    overlays.building_survival = ev.building_survival.clone();
    let ground_f64: Vec<f64> = ev.ground_heat.iter().map(|&v| f64::from(v)).collect();
    let air_f64: Vec<f64> = ev.air_heat.iter().map(|&v| f64::from(v)).collect();
    let rc_f64: Vec<f64> = ev.rc_charge_heat.iter().map(|&v| f64::from(v)).collect();
    let healer_f64: Vec<f64> = ev.healer_heat.iter().map(|&v| f64::from(v)).collect();
    let tome_f64: Vec<f64> = ev.tome_expiry_heat.iter().map(|&v| f64::from(v)).collect();
    overlays.traffic = TrajectoryHeatmaps::from_combined_dense_grids(&ground_f64, &air_f64, 420);
    overlays.trajectories = TrajectoryHeatmaps {
        rc_charge: TrajectoryHeatmaps::from_dense_grid(&rc_f64, 260),
        ground_core: TrajectoryHeatmaps::from_dense_grid(&ground_f64, 300),
        blimp_air: TrajectoryHeatmaps::from_dense_grid(&air_f64, 300),
        healer: TrajectoryHeatmaps::from_dense_grid(&healer_f64, 240),
        post_tome: TrajectoryHeatmaps::from_dense_grid(&tome_f64, 240),
        wb_target_walls: ev.wb_target_walls.clone(),
    };

    // Embed 1 exact-seed representative HTML5 replay for EVERY army in the scorecard!
    // Uses the exact `eval_battle_seed(seed, idx, row.rep_seed_idx)` evaluated in `evaluate_th17_war_cwl`
    // so every replay matches the scorecard row's actual battle result.
    let mut replays = Vec::with_capacity(ev.per_army.len());
    let mut army_replay_idx: Vec<Vec<usize>> = vec![Vec::new(); ev.per_army.len()];
    for (idx, row) in ev.per_army.iter().enumerate() {
        let _atk_th = match row.tier {
            ArmyTier::Th17War => 17,
            ArmyTier::Th18Dip => 18,
            ArmyTier::Th19Dip => 19,
        };
        let cat = match row.tier {
            ArmyTier::Th17War => {
                if row.three_star_rate >= 0.5 {
                    "TH17 Counter"
                } else {
                    "TH17 Hold"
                }
            }
            ArmyTier::Th18Dip => {
                if row.three_star_rate >= 0.5 {
                    "TH18 Dip"
                } else {
                    "TH18 Hold"
                }
            }
            ArmyTier::Th19Dip => {
                if row.three_star_rate >= 0.5 {
                    "TH19 Dip"
                } else {
                    "TH19 Hold"
                }
            }
        };
        let eseed = eval_battle_seed_for_army(seed, &row.army_id, row.rep_seed_idx);
        // Defender TH is always 17; attacker TH (17/18/19) comes from `row.chosen_plan.town_hall`!
        let opts = Json::Obj(vec![
            ("seed".into(), Json::Num(eseed as f64)),
            ("town_hall".into(), Json::Num(17.0)),
            (
                "battle_mode".into(),
                Json::Str(if ev.ranked { "ranked" } else { "war" }.into()),
            ),
        ]);
        {
            let mut battle =
                setup::build(&layout_json, &row.chosen_plan, &opts, Arc::clone(&catalog))
                    .map_err(|e| format!("replay {}: {e:?}", row.army_id))?;
            let (res, trace) = battle.run_with_replay(&row.army_id, &layout.name);
            let trace_json = json::parse(&trace.to_json())
                .map_err(|e| format!("parse replay trace json: {e}"))?;
            let label = EmbeddedReplay::format_summary_label(
                cat,
                &row.army_id,
                res.stars,
                res.destruction as f64,
                Some(res.time),
            );
            let rep_i = replays.len();
            replays.push(EmbeddedReplay {
                label,
                category: cat.to_owned(),
                base_label: layout.name.clone(),
                trace: trace_json,
            });
            army_replay_idx[idx].push(rep_i);
        }
    }

    let matchups: Vec<ArchetypeDefenseRow> = ev
        .per_army
        .iter()
        .enumerate()
        .map(|(idx, r)| ArchetypeDefenseRow {
            archetype: format!(
                "{} [{}]",
                r.army_id,
                match r.tier {
                    ArmyTier::Th17War => "TH17",
                    ArmyTier::Th18Dip => "TH18 Dip",
                    ArmyTier::Th19Dip => "TH19 Dip",
                }
            ),
            battles: ev.eval_seeds,
            three_star_rate: r.three_star_rate,
            avg_stars: r.avg_stars,
            avg_destruction: r.avg_destruction,
            timefail_rate: r.timefail_rate,
            defender_trophies: r.defender_trophies,
            ci95_low: None,
            ci95_high: None,
            replay_indices: army_replay_idx[idx].clone(),
        })
        .collect();

    let sector_vulnerabilities: Vec<SectorVulnerability> = ev
        .sector_vuln
        .iter()
        .map(|(label, p3, dest, battles)| SectorVulnerability {
            label: label.clone(),
            three_star_rate: *p3,
            avg_destruction: *dest,
            battles: *battles,
        })
        .collect();

    let th17_armies = ev
        .per_army
        .iter()
        .filter(|r| r.tier == ArmyTier::Th17War)
        .count();
    let th18_rows: Vec<_> = ev
        .per_army
        .iter()
        .filter(|r| r.tier == ArmyTier::Th18Dip)
        .collect();
    let th19_rows: Vec<_> = ev
        .per_army
        .iter()
        .filter(|r| r.tier == ArmyTier::Th19Dip)
        .collect();
    let mut th_breakdown = vec![AttackerThBreakdownRow {
        attacker_th: 17,
        label: "TH17 Same-TH".to_owned(),
        battles: th17_armies * ev.eval_seeds,
        three_star_rate: ev.th17_mean_3star,
        avg_stars: ev.th17_avg_stars,
        avg_destruction: ev.th17_avg_destruction,
        th_survival_rate: ev.th17_th_surv,
        one_star_or_less_rate: ev.th17_one_star_or_less,
    }];
    if !th18_rows.is_empty() {
        let n = th18_rows.len() as f64;
        th_breakdown.push(AttackerThBreakdownRow {
            attacker_th: 18,
            label: "TH18 CWL Dip".to_owned(),
            battles: th18_rows.len() * ev.eval_seeds,
            three_star_rate: th18_rows.iter().map(|r| r.three_star_rate).sum::<f64>() / n,
            avg_stars: th18_rows.iter().map(|r| r.avg_stars).sum::<f64>() / n,
            avg_destruction: th18_rows.iter().map(|r| r.avg_destruction).sum::<f64>() / n,
            th_survival_rate: 1.0 - th18_rows.iter().map(|r| r.th_kill_rate).sum::<f64>() / n,
            one_star_or_less_rate: th18_rows
                .iter()
                .map(|r| r.one_star_or_less_rate)
                .sum::<f64>()
                / n,
        });
    }
    if !th19_rows.is_empty() {
        let n = th19_rows.len() as f64;
        th_breakdown.push(AttackerThBreakdownRow {
            attacker_th: 19,
            label: "TH19 CWL Dip".to_owned(),
            battles: th19_rows.len() * ev.eval_seeds,
            three_star_rate: th19_rows.iter().map(|r| r.three_star_rate).sum::<f64>() / n,
            avg_stars: th19_rows.iter().map(|r| r.avg_stars).sum::<f64>() / n,
            avg_destruction: th19_rows.iter().map(|r| r.avg_destruction).sum::<f64>() / n,
            th_survival_rate: 1.0 - th19_rows.iter().map(|r| r.th_kill_rate).sum::<f64>() / n,
            one_star_or_less_rate: th19_rows
                .iter()
                .map(|r| r.one_star_or_less_rate)
                .sum::<f64>()
                / n,
        });
    }

    let mut weaknesses: Vec<String> = Vec::new();
    for r in &ev.per_army {
        if r.tier == ArmyTier::Th17War && r.three_star_rate >= 0.50 {
            weaknesses.push(format!(
                "TH17 vulnerable vs {}: {:.0}% 3★ ({:.2}★, {:.1}% destr)",
                r.army_id,
                r.three_star_rate * 100.0,
                r.avg_stars,
                r.avg_destruction
            ));
        } else if r.tier.is_dip() && r.three_star_rate >= 0.75 {
            weaknesses.push(format!(
                "{} Dip threat — {}: {:.0}% 3★ ({:.2}★, {:.1}% destr)",
                if r.tier == ArmyTier::Th19Dip {
                    "TH19"
                } else {
                    "TH18"
                },
                r.army_id,
                r.three_star_rate * 100.0,
                r.avg_stars,
                r.avg_destruction
            ));
        }
    }
    if weaknesses.is_empty() {
        weaknesses
            .push("No TH17 army exceeded 50% 3★; watch top TH18/19 air dips in CWL.".to_owned());
    }

    let dossier = BaseDossier {
        name: layout.name.clone(),
        subtitle: format!("TH17 {} | TH17 triples {:.1}% | Higher TH triples {:.1}%", if ev.ranked {"Ranked"} else {"War / CWL"}, ev.th17_mean_3star*100.0,ev.dip_mean_3star*100.0),
        archetype: "v3 TH17 War/CWL Architect".to_owned(),
        town_hall: 17,
        mode: if ev.ranked {"ranked"} else {"cwl"}.to_owned(),
        modifier: None,
        evidence: EvidenceTier::SyntheticModel {
            note: format!(
                "Traditional armies, simulated ({} battles = {} seeds/army, visible-only scouting, Thrower/Dragon/Super-Bowler meta).",
                ev.per_army.len() * ev.eval_seeds,
                ev.eval_seeds
            ),
        },
        layout: layout_json,
        kpis: DefenseKpis {
            defender_trophies: ev.defender_trophies,
            three_star_allowed: ev.th17_mean_3star,
            avg_stars: ev.th17_avg_stars,
            avg_destruction: ev.th17_avg_destruction,
            th_survival_rate: ev.th17_th_surv,
            one_star_or_less_rate: ev.th17_one_star_or_less,
            timefail_force_rate: ev.th17_timefail_rate,
            worst_archetype: ev.th17_worst_army.clone(),
            worst_archetype_three_star: ev.th17_worst_3star,
            worst_archetype_th_kill: Some(
                ev.per_army
                    .iter()
                    .filter(|r| r.tier == ArmyTier::Th17War)
                    .map(|r| r.th_kill_rate)
                    .fold(0.0_f64, f64::max),
            ),
            total_battles: ev.per_army.len() * ev.eval_seeds,
        },
        overlays,
        sector_vulnerabilities,
        archetype_matchups: matchups,
        strengths: vec![
            format!(
                "TH17 counters: worst 3★ = {:.0}% ({}), top-3 3★ = {:.0}%, mean 3★ = {:.1}%",
                ev.th17_worst_3star * 100.0,
                ev.th17_worst_army,
                ev.th17_top3_3star * 100.0,
                ev.th17_mean_3star * 100.0,
            ),
            format!(
                "TH18/19 CWL Dip Defense: dip 3★ = {:.1}%, dip avg stars = {:.2}, TH survival = {:.0}%",
                ev.dip_mean_3star * 100.0,
                ev.dip_avg_stars,
                ev.dip_th_surv * 100.0
            ),
            format!(
                "Hidden-Trap Deception Ambush: {:+.2} stars saved ({:+.0}% 3★ prevented vs trap-stripped twin)",
                ev.deception_stars_saved,
                ev.deception_3star_prevented * 100.0
            ),
        ],
        weaknesses,
        setup_notes: vec![("Notes".to_owned(), layout.notes.clone())],
        replays,
        comparison: None,
        mechanism_audit: None,
        attacker_th_breakdown: th_breakdown,
        th19_preview_note: None,
    };
    base_dossier::write_base_dossier_html(&dossier, out_html)?;
    Ok(())
}

fn cmd_probe(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("probe requires layout.json")?;
    let out = flag_str(args, "--out").ok_or("probe requires --out P.json")?;
    if has_flag(args, "--th19-dips") {
        return Err("probe only compares TH17 attackers".into());
    }
    let seed = flag_u64(args, "--seed", 2026_1211);
    let cfg = evaluation_config(args, seed, flag_usize(args, "--threads", 14));
    let routes = has_flag(args, "--air-routes");
    if routes && has_flag(args, "--air") {
        return Err("choose either --air or --air-routes".into());
    }
    let air = routes || has_flag(args, "--air");
    let (catalog, _) = load_catalog_and_rules(air)?;
    let layout = load_single_layout(Path::new(path))?;
    let ev = if routes {
        clash_basesearch::redteam::evaluate_air_routes(&layout, catalog, &cfg)?
    } else if air {
        clash_basesearch::redteam::evaluate_air_probes(&layout, catalog, &cfg)?
    } else {
        clash_basesearch::redteam::evaluate_th17_probes(&layout, catalog, &cfg)?
    };
    let rows = ev.per_army.into_iter().map(|r| {
        wire::obj([
            ("army_id", wire::string(r.army_id)),
            ("chosen_plan_angle", wire::num(r.chosen_plan_angle)),
            (
                "paired_funnel",
                Json::Bool(r.chosen_plan.at("steps").arr().iter().any(|s| {
                    s.get("id").and_then(Json::opt_str) == Some("funnel_hero")
                        && s.get("what").and_then(Json::opt_str) == Some("Dragon Duke")
                        && s.get("at")
                            .and_then(Json::opt_str)
                            .is_some_and(|at| at.starts_with("deploy_point:"))
                })),
            ),
            ("housing", r.housing),
            ("unused_spells", wire::num(r.unused_spells)),
            ("undeployed_units", wire::num(r.undeployed_units)),
            ("battles", Json::Arr(r.traces)),
        ])
    });
    wire::write(
        Path::new(out),
        &wire::obj([
            ("layout", wire::string(layout.name)),
            ("seed", wire::string(seed.to_string())),
            (
                "mode",
                wire::string(if cfg.ranked { "ranked" } else { "war_cwl" }),
            ),
            ("probes", wire::arr(rows)),
        ]),
    )
}

fn cmd_eval(args: &[String]) -> Result<(), String> {
    let path = PathBuf::from(
        args.first()
            .ok_or_else(|| "usage: clash th17 eval <layout.json> [--fast|--confirm] [--ranked] [--th19-dips] [--dossier out.html]".to_owned())?,
    );
    let seed = flag_u64(args, "--seed", 2026_1205);
    let threads = flag_usize(args, "--threads", 14);
    let th19_dips = has_flag(args, "--th19-dips");
    let cfg = evaluation_config(args, seed, threads);
    let (catalog, _) = load_catalog_and_rules(th19_dips)?;
    let layout = load_single_layout(&path)?;
    let t0 = Instant::now();
    let audit = audit_layout(&layout, &catalog);
    let ev = evaluate_th17_war_cwl(&layout, Arc::clone(&catalog), &cfg, &[])?;

    println!(
        "=== TH17 Evaluation: {} ({:.1}s) ===",
        path.display(),
        t0.elapsed().as_secs_f64()
    );
    println!(
        "Hygiene PASS={} (score={:.1}, blobs={}, alleys={}, stubs={}, AQ-snipe={}/{}, int_stor={}, traps={}/{}/{}/{})",
        audit.passed,
        audit.hygiene_score,
        audit.wall_2x2_blobs,
        audit.wall_1tile_alleys,
        audit.wall_interior_stubs,
        audit.queen_snipeable_core_defs,
        audit.total_core_defs,
        audit.interior_storages,
        audit.max_gb_cluster_r4,
        audit.max_spring_cluster_r4,
        audit.max_ab_cluster_r4,
        audit.max_sam_cluster_r4
    );
    println!(
        "Composite Score: {:.1} ({} battles = {} seeds/army)\n  Same TH  : worst 3*={:.0}% ({}) | top3 3*={:.0}% | mean 3*={:.1}% | stars={:.2} | destr={:.1}% | TH surv={:.0}% | timefail={:.0}%\n  TH18/19  : dip 3*={:.1}% | dip stars={:.2} | dip destr={:.1}% | dip TH surv={:.0}%\n  Deception: {:+.2} stars saved ({:+.0}% 3* prevented by hidden traps/Teslas)",
        ev.composite_score,
        ev.per_army.len() * ev.eval_seeds,
        ev.eval_seeds,
        ev.th17_worst_3star * 100.0,
        ev.th17_worst_army,
        ev.th17_top3_3star * 100.0,
        ev.th17_mean_3star * 100.0,
        ev.th17_avg_stars,
        ev.th17_avg_destruction,
        ev.th17_th_surv * 100.0,
        ev.th17_timefail_rate * 100.0,
        ev.dip_mean_3star * 100.0,
        ev.dip_avg_stars,
        ev.dip_avg_destruction,
        ev.dip_th_surv * 100.0,
        ev.deception_stars_saved,
        ev.deception_3star_prevented * 100.0
    );
    for r in &ev.per_army {
        println!(
            "  [{:8}] {:32} 3*={:5.1}%  stars={:.2}  destr={:5.1}%  tf={:4.0}%  trap_dmg={:6.0}",
            match r.tier {
                ArmyTier::Th17War => "TH17",
                ArmyTier::Th18Dip => "TH18 Dip",
                ArmyTier::Th19Dip => "TH19 Dip",
            },
            r.army_id,
            r.three_star_rate * 100.0,
            r.avg_stars,
            r.avg_destruction,
            r.timefail_rate * 100.0,
            r.avg_trap_damage
        );
    }

    if ev.ranked {
        println!(
            "Ranked defensive trophies per attack = {:.2}",
            ev.defender_trophies
        );
    }
    if let Some(out_json) = flag_str(args, "--out") {
        let j = eval_to_json(&layout.name, "custom", &ev);
        fs::write(out_json, wire::encode(&j)).map_err(|e| format!("write {out_json}: {e}"))?;
    }
    if let Some(dossier_path) = flag_str(args, "--dossier") {
        export_interactive_dossier(
            &layout,
            Arc::clone(&catalog),
            &ev,
            seed,
            Path::new(dossier_path),
        )?;
        println!("Wrote interactive HTML5 dossier + replays -> {dossier_path}");
    }
    Ok(())
}

fn cmd_dossier(args: &[String]) -> Result<(), String> {
    let mut forwarded = args.to_vec();
    if let Some(pos) = forwarded.iter().position(|a| a == "--out") {
        forwarded[pos] = "--dossier".to_owned();
    }
    forwarded.push("--confirm".to_owned());
    cmd_eval(&forwarded)
}

fn cmd_polish(args: &[String]) -> Result<(), String> {
    let path = args
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| "usage: clash th17 polish <layout.json> --out DIR [flags]".to_owned())?;
    let out_dir = PathBuf::from(flag_str(args, "--out").unwrap_or("local/v6-polish"));
    let iters = flag_usize(args, "--iters", 50);
    let batch = flag_usize(args, "--batch", 6);
    let beam_width = flag_usize(args, "--beam", 3);
    let fast_seeds = flag_usize(args, "--fast-seeds", 1);
    let verify_seeds = flag_usize(args, "--verify-seeds", 5);
    let hidden_blitz = flag_usize(args, "--hidden-blitz", 24);
    let seed = flag_u64(args, "--seed", 2026_1206);
    let threads = flag_usize(args, "--threads", 14);
    let ranked = has_flag(args, "--ranked");
    let th19_dips = has_flag(args, "--th19-dips");
    let allow_eq_tower = !has_flag(args, "--no-eq-tower");
    let do_confirm = has_flag(args, "--confirm");

    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    let (catalog, rules) = load_catalog_and_rules(th19_dips)?;
    let initial = load_single_layout(&path)?;

    let t0 = Instant::now();
    println!(
        "=== TH17 v6 Extreme Beam Surgical Evolution: {} (mode={} beam={} iters={} batch={} blitz={} fast={} verify={} th19={}) ===",
        path.display(),
        if ranked { "ranked" } else { "war" },
        beam_width,
        iters,
        batch,
        hidden_blitz,
        fast_seeds,
        verify_seeds,
        th19_dips
    );
    let pcfg = PolishConfig {
        iters,
        batch,
        beam_width,
        fast_seeds,
        verify_seeds,
        allow_eq_tower,
        ranked,
        th19_dips,
        hidden_blitz,
        seed,
        threads,
    };
    let res = polish_layout(&initial, &rules, Arc::clone(&catalog), &pcfg)?;
    println!(
        "Polish complete in {:.1}s: verify {:.2} -> {:.2} ({:+.2}) | promotions={} | evals={}",
        t0.elapsed().as_secs_f64(),
        res.start_verify_score,
        res.best_verify_score,
        res.best_verify_score - res.start_verify_score,
        res.promotions,
        res.candidates_evaluated
    );

    let layout_path = out_dir.join("polished_layout.json");
    fs::write(&layout_path, wire::encode(&res.layout.to_json()))
        .map_err(|e| format!("write {}: {e}", layout_path.display()))?;

    let log_path = out_dir.join("polish_log.txt");
    fs::write(&log_path, res.mutation_log.join("\n"))
        .map_err(|e| format!("write {}: {e}", log_path.display()))?;

    if do_confirm {
        let confirm_seed = seed.wrapping_add(999_001);
        let confirm_cfg = evaluation_config(args, confirm_seed, threads);
        let ev = evaluate_th17_war_cwl(&res.layout, Arc::clone(&catalog), &confirm_cfg, &[])?;
        println!(
            "\n=== HELD-OUT 9-SEED CONFIRMATION ({} battles, mode={}) ===\n  Composite: {:.2} | Tr={:.2} | TH17 War 3*={:.1}% (stars={:.2}, THsurv={:.1}%) | Dip 3*={:.1}% (stars={:.2}) | Decep={:+.2}*",
            ev.per_army.len() * ev.eval_seeds,
            if ranked { "ranked" } else { "war" },
            ev.composite_score,
            ev.defender_trophies,
            ev.th17_mean_3star * 100.0,
            ev.th17_avg_stars,
            ev.th17_th_surv * 100.0,
            ev.dip_mean_3star * 100.0,
            ev.dip_avg_stars,
            ev.deception_stars_saved
        );
        for r in &ev.per_army {
            println!(
                "  [{:8}] {:32} 3*={:5.1}%  stars={:.2}  destr={:5.1}%  tf={:4.0}%",
                match r.tier {
                    ArmyTier::Th17War => "TH17",
                    ArmyTier::Th18Dip => "TH18 Dip",
                    ArmyTier::Th19Dip => "TH19 Dip",
                },
                r.army_id,
                r.three_star_rate * 100.0,
                r.avg_stars,
                r.avg_destruction,
                r.timefail_rate * 100.0,
            );
        }
        let rep_path = out_dir.join("confirmed_report.json");
        let j = eval_to_json(&res.layout.name, "polished", &ev);
        fs::write(&rep_path, wire::encode(&j))
            .map_err(|e| format!("write {}: {e}", rep_path.display()))?;
        let dossier_path = out_dir.join("confirmed_dossier.html");
        export_interactive_dossier(
            &res.layout,
            Arc::clone(&catalog),
            &ev,
            confirm_seed,
            &dossier_path,
        )?;
        println!(
            "Saved polished layout -> {} | dossier -> {}",
            layout_path.display(),
            dossier_path.display()
        );
    } else {
        println!("Saved polished layout -> {}", layout_path.display());
    }
    Ok(())
}
