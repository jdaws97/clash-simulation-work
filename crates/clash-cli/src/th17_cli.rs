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
    eval_battle_seed, evaluate_th17_war_cwl, ArmyTier, NeuralAttackHint, RedTeamConfig, WarCwlEval,
    GRID_LEN,
};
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
    let catalog = if th19_dips && th19_path.is_file() {
        Catalog::load_with_th19_offense(&path, th19_path)
            .map_err(|e| format!("failed to load catalog with TH19 overlay: {e}"))?
    } else {
        Catalog::load(&path)
            .map_err(|e| format!("failed to load catalog {}: {e}", path.display()))?
    };
    let rules = BaseRules::load(Path::new("data/generated/base_rules.json"))
        .map_err(|e| format!("failed to load base_rules.json: {e}"))?;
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
                    }),
                ),
                ("three_star_rate", wire::num(r.three_star_rate)),
                ("avg_stars", wire::num(r.avg_stars)),
                ("avg_destruction", wire::num(r.avg_destruction)),
                ("th_kill_rate", wire::num(r.th_kill_rate)),
                ("timefail_rate", wire::num(r.timefail_rate)),
                ("avg_trap_damage", wire::num(r.avg_trap_damage)),
                ("chosen_angle", wire::num(r.chosen_plan_angle)),
            ])
        })
        .collect();
    wire::obj([
        ("id", wire::string(id)),
        ("style", wire::string(style)),
        ("composite_score", wire::num(ev.composite_score)),
        ("eval_seeds", wire::num(ev.eval_seeds as f64)),
        ("th17_3star_ci95", wire::num(ev.th17_3star_ci95)),
        ("dip_3star_ci95", wire::num(ev.dip_3star_ci95)),
        ("th17_worst_3star", wire::num(ev.th17_worst_3star)),
        ("th17_worst_army", wire::string(&ev.th17_worst_army)),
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
        "dossier" => cmd_dossier(&args[1..]),
        _ => {
            println!(concat!(
                "Clash Lab v3 — TH17 War & CWL Base Architect\n\n",
                "Subcommands:\n",
                "  clash th17 generate   --count N --seed S --out DIR [--style SLUG] [--no-crafting] [--no-eq-tower]\n",
                "  clash th17 mutate     --parents P.jsonl --count N --seed S --out DIR [--heatmaps H.f32] [--no-eq-tower]\n",
                "  clash th17 batch-eval --layouts L.jsonl --out S.jsonl [--heatmaps-out H.f32] [--hints N.jsonl]\n",
                "                        [--fast|--confirm] [--th19-dips] [--seed S] [--threads 14]\n",
                "  clash th17 audit      <layout.json> [--ascii]\n",
                "  clash th17 eval       <layout.json> [--fast|--confirm] [--th19-dips] [--seed S] [--threads 14] [--out R.json] [--dossier D.html]\n",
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
    let include_crafting = !has_flag(args, "--no-crafting");
    let allow_eq_tower = !has_flag(args, "--no-eq-tower");
    let style_filter = flag_str(args, "--style").and_then(ArchStyle::parse);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let (catalog, rules) = load_catalog_and_rules(false)?;
    let t0 = Instant::now();

    let mut rng = Rng64::new(seed);
    let mut rows_json = Vec::with_capacity(count);
    let mut all_tensors = Vec::with_capacity(count * FULL_CHANNELS * SIDE * SIDE);
    let mut all_scalars = Vec::with_capacity(count * SCALAR_DIM);
    let mut seen_hashes = std::collections::BTreeSet::<u64>::new();

    let mut attempts = 0usize;
    let max_attempts = count * 20 + 64;
    while rows_json.len() < count && attempts < max_attempts {
        let idx = rows_json.len();
        let style = style_filter.unwrap_or_else(|| ArchStyle::ALL[idx % ArchStyle::ALL.len()]);
        let genome =
            BaseGenome::random_with_opts(style, include_crafting, allow_eq_tower, &mut rng);
        attempts += 1;
        if let Ok(built) = build_th17_base(&genome, &rules, Arc::clone(&catalog), None) {
            if !built.audit.passed {
                continue;
            }
            let fp = clash_basesearch::layout_fingerprint(built.admitted.layout());
            if !seen_hashes.insert(fp) {
                continue;
            }
            let (t, s) =
                encode_layout_tensors(built.admitted.layout(), &catalog, Some(&built.audit));
            all_tensors.extend_from_slice(&t);
            all_scalars.extend_from_slice(&s);
            let id = format!("gen-{idx:05}");
            let row = wire::obj([
                ("id", wire::string(&id)),
                ("style", wire::string(style.slug())),
                ("layout_hash", wire::string(format!("{fp:016x}"))),
                ("structural_walls", wire::num(built.structural_walls as f64)),
                ("genome", genome.to_json()),
                ("audit", audit_to_json(&built.audit)),
                ("layout", built.admitted.layout().to_json()),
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
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let (catalog, rules) = load_catalog_and_rules(false)?;
    let t0 = Instant::now();

    // Load parent genomes + optional worst-counter archetype strings + parent hashes (for dedup!)
    let file =
        File::open(&parents_path).map_err(|e| format!("open {}: {e}", parents_path.display()))?;
    let mut parents: Vec<(BaseGenome, Option<String>)> = Vec::new();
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
            .get("th17_worst_army")
            .and_then(Json::opt_str)
            .map(ToOwned::to_owned);
        parents.push((g, worst));
    }
    if parents.is_empty() {
        return Err("no parent genomes loaded".to_owned());
    }

    // Optional per-parent 4x44x44 heatmaps (`[ground, air, failure, tome]`)
    let parent_hints: Vec<Option<TrapTrafficHint>> = if let Some(hp) = heatmaps_path {
        let raw = read_f32_bin(&hp)?;
        let stride = 4 * GRID_LEN;
        (0..parents.len())
            .map(|i| {
                if (i + 1) * stride <= raw.len() {
                    let base = i * stride;
                    Some(TrapTrafficHint {
                        ground_heat: raw[base..base + GRID_LEN].to_vec(),
                        air_heat: raw[base + GRID_LEN..base + 2 * GRID_LEN].to_vec(),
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
        let pi = rng.next_usize(parents.len());
        let (ref parent_g, ref worst_opt) = parents[pi];
        let mut child_g = if let Some(w) = worst_opt {
            if rng.chance(0.50) {
                parent_g.mutate_counter_archetype(w, &mut rng)
            } else {
                parent_g.mutate(&mut rng).0
            }
        } else {
            parent_g.mutate(&mut rng).0
        };
        if !child_g.allow_eq_tower && child_g.spell_towers.uses_eq() {
            child_g.spell_towers = clash_basesearch::genome::SpellTowerPair::pick(false, &mut rng);
        }
        attempts += 1;
        let hint = parent_hints[pi].as_ref();
        if let Ok(built) = build_th17_base(&child_g, &rules, Arc::clone(&catalog), hint) {
            if !built.audit.passed {
                continue;
            }
            let fp = clash_basesearch::layout_fingerprint(built.admitted.layout());
            if !seen_hashes.insert(fp) {
                continue;
            }
            let (t, s) =
                encode_layout_tensors(built.admitted.layout(), &catalog, Some(&built.audit));
            all_tensors.extend_from_slice(&t);
            all_scalars.extend_from_slice(&s);
            let idx = rows_json.len();
            let id = format!("mut-{idx:05}");
            let row = wire::obj([
                ("id", wire::string(&id)),
                ("style", wire::string(child_g.style.slug())),
                ("layout_hash", wire::string(format!("{fp:016x}"))),
                ("structural_walls", wire::num(built.structural_walls as f64)),
                ("genome", child_g.to_json()),
                ("audit", audit_to_json(&built.audit)),
                ("layout", built.admitted.layout().to_json()),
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
    let cfg = if has_flag(args, "--confirm") {
        RedTeamConfig::war_confirm(seed, threads)
    } else if has_flag(args, "--fast") {
        RedTeamConfig::fast(seed, threads)
    } else {
        RedTeamConfig {
            seed,
            threads,
            ..RedTeamConfig::default()
        }
    };

    let (catalog, _) = load_catalog_and_rules(th19_dips)?;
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
    let mut all_heatmaps: Vec<f32> = Vec::with_capacity(rows.len() * 4 * GRID_LEN);

    for (i, (id, style, layout)) in rows.iter().enumerate() {
        let hints = hints_by_id.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let ev = evaluate_th17_war_cwl(layout, Arc::clone(&catalog), &cfg, hints)?;
        let j = eval_to_json(id, style, &ev);
        writeln!(out_f, "{}", wire::encode(&j)).map_err(|e| format!("write: {e}"))?;
        all_heatmaps.extend_from_slice(&ev.ground_heat);
        all_heatmaps.extend_from_slice(&ev.air_heat);
        all_heatmaps.extend_from_slice(&ev.failure_heat);
        all_heatmaps.extend_from_slice(&ev.tome_expiry_heat);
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

fn cmd_audit(args: &[String]) -> Result<(), String> {
    let path = PathBuf::from(
        args.first()
            .ok_or_else(|| "usage: clash th17 audit <layout.json> [--ascii]".to_owned())?,
    );
    let show_ascii = has_flag(args, "--ascii");
    let (catalog, _) = load_catalog_and_rules(false)?;
    let layout = load_single_layout(&path)?;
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
    if show_ascii {
        println!("\n{}", render_ascii(&layout, true));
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

    let aq_status = if audit.queen_snipeable_core_defs <= 2 {
        "pass"
    } else if audit.queen_snipeable_core_defs <= 4 {
        "warn"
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
        name: "TH17 War Defense".to_owned(),
        status: war_status.to_owned(),
        measured: format!(
            "{:.0}% 3★ · {:.2}★",
            ev.th17_mean_3star * 100.0,
            ev.th17_avg_stars
        ),
        target: "≤35% 3★ allowed".to_owned(),
        detail: format!(
            "TH17 War mean 3★ {:.1}% ({:.2}★, {:.1}% destr, {:.0}% timefails).",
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
        let atk_th = match row.tier {
            ArmyTier::Th17War => 17,
            ArmyTier::Th18Dip => 18,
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
                    "TH18/19 Dip"
                } else {
                    "Dip Hold"
                }
            }
        };
        let eseed = eval_battle_seed(seed, idx, row.rep_seed_idx);
        let opts = Json::Obj(vec![
            ("seed".into(), Json::Num(eseed as f64)),
            ("town_hall".into(), Json::Num(atk_th as f64)),
            ("battle_mode".into(), Json::Str("war".into())),
        ]);
        if let Ok(mut battle) =
            setup::build(&layout_json, &row.chosen_plan, &opts, Arc::clone(&catalog))
        {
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

    let n_seeds_f = ev.eval_seeds.max(1) as f64;
    let matchups: Vec<ArchetypeDefenseRow> = ev
        .per_army
        .iter()
        .enumerate()
        .map(|(idx, r)| {
            let trophies = 40.0 * (1.0 - r.three_star_rate);
            let se = 40.0 * (r.three_star_rate * (1.0 - r.three_star_rate) / n_seeds_f).sqrt();
            ArchetypeDefenseRow {
                archetype: format!(
                    "{} [{}]",
                    r.army_id,
                    match r.tier {
                        ArmyTier::Th17War => "TH17 War",
                        ArmyTier::Th18Dip => "TH18/19 Dip",
                    }
                ),
                battles: ev.eval_seeds,
                three_star_rate: r.three_star_rate,
                avg_stars: r.avg_stars,
                avg_destruction: r.avg_destruction,
                timefail_rate: r.timefail_rate,
                defender_trophies: trophies,
                ci95_low: Some((trophies - 1.96 * se).max(0.0)),
                ci95_high: Some((trophies + 1.96 * se).min(40.0)),
                replay_indices: army_replay_idx[idx].clone(),
            }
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
    let dip_armies = ev
        .per_army
        .iter()
        .filter(|r| r.tier == ArmyTier::Th18Dip)
        .count();
    let th_breakdown = vec![
        AttackerThBreakdownRow {
            attacker_th: 17,
            label: "TH17 Same-TH War".to_owned(),
            battles: th17_armies * ev.eval_seeds,
            three_star_rate: ev.th17_mean_3star,
            avg_stars: ev.th17_avg_stars,
            avg_destruction: ev.th17_avg_destruction,
            th_survival_rate: ev.th17_th_surv,
            one_star_or_less_rate: ev.th17_one_star_or_less,
        },
        AttackerThBreakdownRow {
            attacker_th: 18,
            label: "TH18/19 CWL Dip".to_owned(),
            battles: dip_armies * ev.eval_seeds,
            three_star_rate: ev.dip_mean_3star,
            avg_stars: ev.dip_avg_stars,
            avg_destruction: ev.dip_avg_destruction,
            th_survival_rate: ev.dip_th_surv,
            one_star_or_less_rate: ev.dip_one_star_or_less,
        },
    ];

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
        } else if r.tier == ArmyTier::Th18Dip && r.three_star_rate >= 0.80 {
            weaknesses.push(format!(
                "TH18/19 Dip threat — {}: {:.0}% 3★ ({:.2}★, {:.1}% destr)",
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
        subtitle: format!(
            "TH17 War & TH18/19 CWL Dip | Score {:.1} | TH17 3★ {:.1}% (±{:.1}%) | Dip 3★ {:.1}% (±{:.1}%)",
            ev.composite_score,
            ev.th17_mean_3star * 100.0,
            ev.th17_3star_ci95 * 100.0,
            ev.dip_mean_3star * 100.0,
            ev.dip_3star_ci95 * 100.0,
        ),
        archetype: "v3 TH17 War/CWL Architect".to_owned(),
        town_hall: 17,
        mode: "cwl".to_owned(),
        modifier: None,
        evidence: EvidenceTier::SyntheticModel {
            note: format!(
                "Clash Lab v3.2 24h-Scout Red-Team ({} battles = {} seeds/army, visible-only scouting, Thrower/Dragon/Super-Bowler meta).",
                ev.per_army.len() * ev.eval_seeds,
                ev.eval_seeds
            ),
        },
        layout: layout_json,
        kpis: DefenseKpis {
            defender_trophies: ev.composite_score,
            three_star_allowed: ev.th17_mean_3star,
            avg_stars: ev.th17_avg_stars,
            avg_destruction: ev.th17_avg_destruction,
            th_survival_rate: ev.th17_th_surv,
            one_star_or_less_rate: ev.th17_one_star_or_less,
            timefail_force_rate: ev.th17_timefail_rate,
            worst_archetype: ev.th17_worst_army.clone(),
            worst_archetype_three_star: ev.th17_worst_3star,
            worst_archetype_th_kill: Some(1.0 - ev.th17_th_surv),
            total_battles: ev.per_army.len() * ev.eval_seeds,
        },
        overlays,
        sector_vulnerabilities,
        archetype_matchups: matchups,
        strengths: vec![
            format!(
                "TH17 War Minimax: worst 3★ = {:.0}% ({}), top-3 3★ = {:.0}%, mean 3★ = {:.1}% (±{:.1}%)",
                ev.th17_worst_3star * 100.0,
                ev.th17_worst_army,
                ev.th17_top3_3star * 100.0,
                ev.th17_mean_3star * 100.0,
                ev.th17_3star_ci95 * 100.0,
            ),
            format!(
                "TH18/19 CWL Dip Defense: dip 3★ = {:.1}% (±{:.1}%), dip avg stars = {:.2}, TH survival = {:.0}%",
                ev.dip_mean_3star * 100.0,
                ev.dip_3star_ci95 * 100.0,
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

fn cmd_eval(args: &[String]) -> Result<(), String> {
    let path = PathBuf::from(
        args.first()
            .ok_or_else(|| "usage: clash th17 eval <layout.json> [--fast|--confirm] [--th19-dips] [--dossier out.html]".to_owned())?,
    );
    let seed = flag_u64(args, "--seed", 2026_1205);
    let threads = flag_usize(args, "--threads", 14);
    let th19_dips = has_flag(args, "--th19-dips");
    let cfg = if has_flag(args, "--confirm") {
        RedTeamConfig::war_confirm(seed, threads)
    } else if has_flag(args, "--fast") {
        RedTeamConfig::fast(seed, threads)
    } else {
        RedTeamConfig {
            seed,
            threads,
            measure_deception: true,
            ..RedTeamConfig::default()
        }
    };

    let (catalog, _) = load_catalog_and_rules(th19_dips)?;
    let layout = load_single_layout(&path)?;
    let t0 = Instant::now();
    let audit = audit_layout(&layout, &catalog);
    let ev = evaluate_th17_war_cwl(&layout, Arc::clone(&catalog), &cfg, &[])?;

    println!(
        "=== TH17 24h-Scout Red-Team Evaluation: {} ({:.1}s) ===",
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
        "Composite Score: {:.1} ({} battles = {} seeds/army)\n  TH17 War : worst 3*={:.0}% ({}) | top3 3*={:.0}% | mean 3*={:.1}% (+/-{:.1}%) | stars={:.2} | destr={:.1}% | TH surv={:.0}% | timefail={:.0}%\n  TH18/19  : dip 3*={:.1}% (+/-{:.1}%) | dip stars={:.2} | dip destr={:.1}% | dip TH surv={:.0}%\n  Deception: {:+.2} stars saved ({:+.0}% 3* prevented by hidden traps/Teslas)",
        ev.composite_score,
        ev.per_army.len() * ev.eval_seeds,
        ev.eval_seeds,
        ev.th17_worst_3star * 100.0,
        ev.th17_worst_army,
        ev.th17_top3_3star * 100.0,
        ev.th17_mean_3star * 100.0,
        ev.th17_3star_ci95 * 100.0,
        ev.th17_avg_stars,
        ev.th17_avg_destruction,
        ev.th17_th_surv * 100.0,
        ev.th17_timefail_rate * 100.0,
        ev.dip_mean_3star * 100.0,
        ev.dip_3star_ci95 * 100.0,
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
                ArmyTier::Th17War => "TH17 War",
                ArmyTier::Th18Dip => "Dip 18+",
            },
            r.army_id,
            r.three_star_rate * 100.0,
            r.avg_stars,
            r.avg_destruction,
            r.timefail_rate * 100.0,
            r.avg_trap_damage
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
