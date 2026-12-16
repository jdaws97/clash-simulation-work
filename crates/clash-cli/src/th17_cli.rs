//! `clash th17` CLI — TH17 War/CWL & Ranked Base Architect, Red-Team Evaluator,
//! and Binary Tensor Bridge, powered by `clap`, `rayon`, and `serde`.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use clap::{Args, Subcommand};
use clash_basesearch::audit::{audit_layout, render_ascii, ProHygieneReport};
use clash_basesearch::genome::{ArchStyle, BaseGenome};
use clash_basesearch::redteam::{
    evaluate_th17_war_cwl, ArmyTier, NeuralAttackHint, RedTeamConfig, WarCwlEval, GRID_LEN,
};
use clash_basesearch::surgery::{polish_layout, PolishConfig};
use clash_basesearch::tensor::{encode_layout_tensors, FULL_CHANNELS, SCALAR_DIM, SIDE};
use clash_basesearch::traps::TrapTrafficHint;
use clash_basesearch::{build_th17_base, Rng64};
use clash_data::catalog::Catalog;
use clash_data::json::{self, Json};
use clash_data::wire;
use clash_layout::model::Layout;
use clash_layout::rules::BaseRules;
use rayon::prelude::*;

use crate::default_catalog_path;

#[derive(Subcommand, Debug)]
pub enum Th17Cmd {
    /// Generate hygiene-passing TH17 base layouts and tensor packs
    Generate(GenerateArgs),
    /// Mutate parent genomes with optional failure-heatmap trap guidance
    Mutate(MutateArgs),
    /// Evaluate a JSONL batch of layouts under visible-only scouting
    #[command(name = "batch-eval")]
    BatchEval(BatchEvalArgs),
    /// Audit a single layout for TH17 legality and structural hygiene
    Audit(AuditArgs),
    /// Evaluate a single layout and optionally write JSON metrics
    Eval(EvalArgs),
    /// Run diagnostic probe armies (or --air / --air-routes) on a layout
    Probe(ProbeArgs),
    /// Surgically polish an existing TH17 layout with beam search
    Polish(PolishArgs),
}

#[derive(Args, Debug, Clone)]
pub struct EvalModeArgs {
    #[arg(long)]
    pub fast: bool,
    #[arg(long)]
    pub confirm: bool,
    #[arg(long)]
    pub ranked: bool,
    #[arg(long = "th19-dips")]
    pub th19_dips: bool,
    #[arg(long, default_value_t = 2026_1205)]
    pub seed: u64,
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Args, Debug)]
pub struct GenerateArgs {
    #[arg(long, default_value_t = 40)]
    pub count: usize,
    #[arg(long, default_value_t = 2026_1205)]
    pub seed: u64,
    #[arg(long, default_value = "local/v3-gen")]
    pub out: PathBuf,
    #[arg(long)]
    pub style: Option<String>,
    #[arg(long)]
    pub templates: bool,
    #[arg(long)]
    pub routes: bool,
    #[arg(long)]
    pub legacy: bool,
    #[arg(long = "air-defense")]
    pub air_defense: bool,
    #[arg(long)]
    pub crafting: bool,
    #[arg(long = "no-crafting")]
    pub no_crafting: bool,
    #[arg(long = "no-eq-tower")]
    pub no_eq_tower: bool,
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Args, Debug)]
pub struct MutateArgs {
    #[arg(long)]
    pub parents: PathBuf,
    #[arg(long, default_value_t = 160)]
    pub count: usize,
    #[arg(long, default_value_t = 2026_1206)]
    pub seed: u64,
    #[arg(long, default_value = "local/v3-mut")]
    pub out: PathBuf,
    #[arg(long)]
    pub heatmaps: Option<PathBuf>,
    #[arg(long = "no-eq-tower")]
    pub no_eq_tower: bool,
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Args, Debug)]
pub struct BatchEvalArgs {
    #[arg(long)]
    pub layouts: PathBuf,
    #[arg(long)]
    pub out: PathBuf,
    #[arg(long = "heatmaps-out")]
    pub heatmaps_out: Option<PathBuf>,
    #[arg(long = "neighbors-out")]
    pub neighbors_out: Option<PathBuf>,
    #[arg(long)]
    pub hints: Option<PathBuf>,
    #[arg(long)]
    pub probes: bool,
    #[arg(long)]
    pub focus: bool,
    #[arg(long)]
    pub baseline: bool,
    #[arg(long)]
    pub pilot: bool,
    #[arg(long)]
    pub strict: bool,
    #[command(flatten)]
    pub mode: EvalModeArgs,
}

#[derive(Args, Debug)]
pub struct AuditArgs {
    pub layout: PathBuf,
    #[arg(long)]
    pub ascii: bool,
    #[arg(long = "opening-repairs")]
    pub opening_repairs: Option<PathBuf>,
    #[arg(long, default_value_t = 4)]
    pub limit: usize,
}

#[derive(Args, Debug)]
pub struct EvalArgs {
    pub layout: PathBuf,
    #[arg(long)]
    pub out: Option<PathBuf>,
    #[command(flatten)]
    pub mode: EvalModeArgs,
}

#[derive(Args, Debug)]
pub struct ProbeArgs {
    pub layout: PathBuf,
    #[arg(long)]
    pub out: PathBuf,
    #[arg(long)]
    pub air: bool,
    #[arg(long = "air-routes")]
    pub air_routes: bool,
    #[arg(long)]
    pub fast: bool,
    #[arg(long)]
    pub confirm: bool,
    #[arg(long)]
    pub ranked: bool,
    #[arg(long = "th19-dips")]
    pub th19_dips: bool,
    #[arg(long, default_value_t = 2026_1211)]
    pub seed: u64,
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Args, Debug)]
pub struct PolishArgs {
    pub layout: PathBuf,
    #[arg(long, default_value = "local/v6-polish")]
    pub out: PathBuf,
    #[arg(long, default_value_t = 50)]
    pub iters: usize,
    #[arg(long, default_value_t = 6)]
    pub batch: usize,
    #[arg(long, default_value_t = 3)]
    pub beam: usize,
    #[arg(long = "fast-seeds", default_value_t = 1)]
    pub fast_seeds: usize,
    #[arg(long = "verify-seeds", default_value_t = 5)]
    pub verify_seeds: usize,
    #[arg(long = "hidden-blitz", default_value_t = 24)]
    pub hidden_blitz: usize,
    #[arg(long, default_value_t = 2026_1206)]
    pub seed: u64,
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
    #[arg(long)]
    pub ranked: bool,
    #[arg(long = "th19-dips")]
    pub th19_dips: bool,
    #[arg(long = "no-eq-tower")]
    pub no_eq_tower: bool,
    #[arg(long)]
    pub confirm: bool,
    #[arg(long)]
    pub fast: bool,
}

pub fn run_cmd(cmd: Th17Cmd) -> Result<(), String> {
    match cmd {
        Th17Cmd::Generate(args) => cmd_generate(args),
        Th17Cmd::Mutate(args) => cmd_mutate(args),
        Th17Cmd::BatchEval(args) => cmd_batch_eval(args),
        Th17Cmd::Audit(args) => cmd_audit(args),
        Th17Cmd::Eval(args) => cmd_eval(args),
        Th17Cmd::Probe(args) => cmd_probe(args),
        Th17Cmd::Polish(args) => cmd_polish(args),
    }
}

fn with_pool<T: Send>(threads: usize, f: impl FnOnce() -> T + Send) -> Result<T, String> {
    if threads <= 1 {
        return Ok(f());
    }
    Ok(rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| format!("rayon pool: {e}"))?
        .install(f))
}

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
    Ok(chunks.iter().map(|&c| f32::from_le_bytes(c)).collect())
}

fn audit_to_json(a: &ProHygieneReport) -> Json {
    let text = serde_json::to_string(a).expect("serialize ProHygieneReport");
    json::parse(&text).expect("parse serialized ProHygieneReport")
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

fn evaluation_config(
    fast: bool,
    confirm: bool,
    ranked: bool,
    th19_dips: bool,
    seed: u64,
    threads: usize,
) -> RedTeamConfig {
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
        cfg.max_dip_armies = if th19_dips { 16 } else { 8 };
    }
    if ranked {
        cfg.ranked = true;
        cfg.tactical_k = if confirm { 3 } else { 2 };
        cfg.surgical_variants = 0;
        cfg.scout_samples = if confirm { 2 } else { 1 };
        cfg.measure_deception = false;
    }
    cfg
}

fn cmd_generate(args: GenerateArgs) -> Result<(), String> {
    let include_crafting = args.crafting && !args.no_crafting;
    let allow_eq_tower = !args.no_eq_tower;
    if args.routes && (args.legacy || args.templates || args.style.is_some()) {
        return Err(
            "--routes requires procedural generation without --style, --templates or --legacy"
                .into(),
        );
    }
    let threads = args.threads.max(1);
    let style_filter = args
        .style
        .as_deref()
        .map(|s| ArchStyle::parse(s).ok_or_else(|| format!("unknown style {s}")))
        .transpose()?;
    fs::create_dir_all(&args.out).map_err(|e| format!("mkdir {}: {e}", args.out.display()))?;

    let (catalog, rules) = load_catalog_and_rules(false)?;
    let t0 = Instant::now();

    let mut rng = Rng64::new(args.seed);
    let mut rows_json = Vec::with_capacity(args.count);
    let mut all_tensors = Vec::with_capacity(args.count * FULL_CHANNELS * SIDE * SIDE);
    let mut all_scalars = Vec::with_capacity(args.count * SCALAR_DIM);
    let mut seen_hashes = std::collections::BTreeSet::<u64>::new();

    let mut attempts = 0usize;
    let max_attempts = args.count * (if args.routes { 120 } else { 60 }) + 128;
    while rows_json.len() < args.count && attempts < max_attempts {
        let remaining = args.count - rows_json.len();
        let batch_n = (remaining * 2)
            .max(threads * 2)
            .min(max_attempts - attempts);
        let mut batch: Vec<(ArchStyle, BaseGenome)> = Vec::with_capacity(batch_n);
        for _ in 0..batch_n {
            let style = style_filter.unwrap_or_else(|| {
                if args.templates {
                    ArchStyle::ALL[1 + attempts % (ArchStyle::ALL.len() - 1)]
                } else {
                    ArchStyle::Procedural
                }
            });
            let mut genome =
                BaseGenome::random_with_opts(style, include_crafting, allow_eq_tower, &mut rng);
            if args.legacy {
                if let Some(salt) = genome.partition_salt.take() {
                    genome.open_mouth_mask = salt;
                }
            }
            if args.routes {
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
            if args.air_defense {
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

        let results: Vec<_> = with_pool(threads, || {
            batch
                .par_iter()
                .map(|(style, genome)| {
                    let built = build_th17_base(genome, &rules, Arc::clone(&catalog), None).ok()?;
                    if !built.audit.passed {
                        return None;
                    }
                    let fp = clash_basesearch::layout_fingerprint(built.admitted.layout());
                    let (t, sc) = encode_layout_tensors(
                        built.admitted.layout(),
                        &catalog,
                        Some(&built.audit),
                    );
                    Some((
                        *style,
                        genome.clone(),
                        fp,
                        built.structural_walls,
                        built.audit,
                        built.admitted.layout().clone(),
                        t,
                        sc,
                    ))
                })
                .collect()
        })?;

        for item in results.into_iter().flatten() {
            if rows_json.len() >= args.count {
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

    if rows_json.len() < args.count {
        return Err(format!(
            "generated only {} of {} clean layouts in {attempts} attempts",
            rows_json.len(),
            args.count
        ));
    }
    let cand_path = args.out.join("candidates.jsonl");
    {
        let mut f = BufWriter::new(
            File::create(&cand_path).map_err(|e| format!("create {}: {e}", cand_path.display()))?,
        );
        for row in &rows_json {
            writeln!(f, "{}", wire::encode(row))
                .map_err(|e| format!("write {}: {e}", cand_path.display()))?;
        }
    }
    write_f32_bin(&args.out.join("tensors.f32"), &all_tensors)?;
    write_f32_bin(&args.out.join("scalars.f32"), &all_scalars)?;

    println!(
        "Generated {} hygiene-passing TH17 bases ({} attempts, {:.2}s) -> {}",
        rows_json.len(),
        attempts,
        t0.elapsed().as_secs_f64(),
        args.out.display()
    );
    Ok(())
}

fn cmd_mutate(args: MutateArgs) -> Result<(), String> {
    let threads = args.threads.max(1);
    fs::create_dir_all(&args.out).map_err(|e| format!("mkdir {}: {e}", args.out.display()))?;

    let (catalog, rules) = load_catalog_and_rules(false)?;
    let t0 = Instant::now();

    let file =
        File::open(&args.parents).map_err(|e| format!("open {}: {e}", args.parents.display()))?;
    let mut parents: Vec<(BaseGenome, Vec<String>)> = Vec::new();
    let mut seen_hashes = std::collections::BTreeSet::<u64>::new();
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let doc = json::parse(&line).map_err(|e| format!("parse parent json: {e}"))?;
        let mut g = BaseGenome::from_json(doc.at("genome"))?;
        if args.no_eq_tower {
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
            .and_then(|v| match v {
                Json::Arr(ids) => Some(ids),
                _ => None,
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

    let parent_hints: Vec<Option<TrapTrafficHint>> = if let Some(hp) = &args.heatmaps {
        let raw = read_f32_bin(hp)?;
        let stride = 4 * GRID_LEN;
        (0..parents.len())
            .map(|i| {
                if (i + 1) * stride <= raw.len() {
                    let base = i * stride;
                    let g_slice = &raw[base..base + GRID_LEN];
                    let a_slice = &raw[base + GRID_LEN..base + 2 * GRID_LEN];
                    let f_slice = &raw[base + 2 * GRID_LEN..base + 3 * GRID_LEN];
                    let t_slice = &raw[base + 3 * GRID_LEN..base + 4 * GRID_LEN];
                    let ground_heat = (0..GRID_LEN)
                        .map(|j| g_slice[j] + 0.85 * f_slice[j] + 0.40 * t_slice[j])
                        .collect();
                    let air_heat = (0..GRID_LEN)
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

    let mut rng = Rng64::new(args.seed);
    let mut rows_json = Vec::with_capacity(args.count);
    let mut all_tensors = Vec::with_capacity(args.count * FULL_CHANNELS * SIDE * SIDE);
    let mut all_scalars = Vec::with_capacity(args.count * SCALAR_DIM);

    let mut attempts = 0usize;
    let max_attempts = args.count * 22 + 96;
    while rows_json.len() < args.count && attempts < max_attempts {
        let remaining = args.count - rows_json.len();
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

        let results: Vec<_> = with_pool(threads, || {
            batch
                .par_iter()
                .map(|(child_g, hint_idx)| {
                    let hint = hint_idx.and_then(|idx| parent_hints[idx].as_ref());
                    let built =
                        build_th17_base(child_g, &rules, Arc::clone(&catalog), hint).ok()?;
                    if !built.audit.passed {
                        return None;
                    }
                    let fp = clash_basesearch::layout_fingerprint(built.admitted.layout());
                    let (t, sc) = encode_layout_tensors(
                        built.admitted.layout(),
                        &catalog,
                        Some(&built.audit),
                    );
                    Some((
                        child_g.clone(),
                        fp,
                        built.structural_walls,
                        built.audit,
                        built.admitted.layout().clone(),
                        t,
                        sc,
                    ))
                })
                .collect()
        })?;

        for item in results.into_iter().flatten() {
            if rows_json.len() >= args.count {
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

    let cand_path = args.out.join("candidates.jsonl");
    {
        let mut f = BufWriter::new(
            File::create(&cand_path).map_err(|e| format!("create {}: {e}", cand_path.display()))?,
        );
        for row in &rows_json {
            writeln!(f, "{}", wire::encode(row))
                .map_err(|e| format!("write {}: {e}", cand_path.display()))?;
        }
    }
    write_f32_bin(&args.out.join("tensors.f32"), &all_tensors)?;
    write_f32_bin(&args.out.join("scalars.f32"), &all_scalars)?;

    println!(
        "Mutated {} hygiene-passing TH17 bases from {} parents ({} attempts, {:.2}s) -> {}",
        rows_json.len(),
        parents.len(),
        attempts,
        t0.elapsed().as_secs_f64(),
        args.out.display()
    );
    Ok(())
}

fn cmd_batch_eval(args: BatchEvalArgs) -> Result<(), String> {
    if args.baseline && !args.focus {
        return Err("--baseline requires --focus".into());
    }
    if args.focus && (!args.mode.th19_dips || args.hints.is_some() || args.probes) {
        return Err(
            "--focus requires --th19-dips and is incompatible with --probes and --hints".into(),
        );
    }
    if args.probes && (args.mode.th19_dips || args.hints.is_some() || args.mode.ranked) {
        return Err("--probes uses the TH17 war diagnostic roster without hints or dips".into());
    }
    let mut cfg = evaluation_config(
        args.mode.fast,
        args.mode.confirm,
        args.mode.ranked,
        args.mode.th19_dips,
        args.mode.seed,
        args.mode.threads,
    );
    if args.pilot {
        if args.focus
            || args.probes
            || !args.mode.th19_dips
            || cfg.ranked
            || args.mode.confirm
            || args.hints.is_some()
        {
            return Err(
                "--pilot requires ordinary War --th19-dips without hints or confirmation".into(),
            );
        }
        cfg = RedTeamConfig::fast(args.mode.seed, args.mode.threads);
        cfg.scout_samples = 1;
        cfg.tactical_k = 2;
        cfg.surgical_variants = 0;
    }
    if args.focus && !args.mode.confirm {
        cfg.tactical_k = if cfg.ranked { 2 } else { 3 };
        cfg.scout_samples = 1;
        cfg.surgical_variants = 0;
    }
    let (catalog, rules) = load_catalog_and_rules(args.mode.th19_dips)?;
    let t0 = Instant::now();

    let mut hints_by_id: BTreeMap<String, Vec<NeuralAttackHint>> = BTreeMap::new();
    if let Some(hp) = &args.hints {
        if hp.is_file() {
            let f = File::open(hp).map_err(|e| format!("open {}: {e}", hp.display()))?;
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
        File::open(&args.layouts).map_err(|e| format!("open {}: {e}", args.layouts.display()))?;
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

    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
    }
    let mut out_f = BufWriter::new(
        File::create(&args.out).map_err(|e| format!("create {}: {e}", args.out.display()))?,
    );
    let mut neighbors = if let Some(path) = &args.neighbors_out {
        if cfg.ranked || args.probes || args.focus || !args.mode.th19_dips || !args.strict {
            return Err(
                "--neighbors-out requires --strict --th19-dips in ordinary War mode".into(),
            );
        }
        Some(BufWriter::new(
            File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?,
        ))
    } else {
        None
    };
    let mut all_heatmaps: Vec<f32> = Vec::new();

    for (i, (id, style, layout)) in rows.iter().enumerate() {
        let hints = hints_by_id.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let mut baseline_audit = None;
        if args.focus || args.pilot || args.strict {
            clash_layout::admit::admit(
                layout.clone(),
                &rules,
                Arc::clone(&catalog),
                &clash_basesearch::strict_th17_policy(),
            )
            .map_err(|report| format!("{id}: {:?}", report.issues))?;
            let report = audit_layout(layout, &catalog);
            if !report.passed {
                if !args.baseline {
                    return Err(format!("{id}: {:?}", report.failures));
                }
                eprintln!("Control {id} failed design checks: {:?}", report.failures);
            }
            if args.baseline {
                baseline_audit = Some(audit_to_json(&report));
            }
        }
        let ev = if args.focus {
            clash_basesearch::redteam::evaluate_focus(layout, Arc::clone(&catalog), &cfg)?
        } else if args.probes {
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
            for (n, (child, report, edit)) in clash_basesearch::surgery::route_neighbors(
                layout,
                &ev,
                &rules,
                &catalog,
                args.mode.seed,
            )?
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
        if args.heatmaps_out.is_some() {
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
    if let Some(hp) = &args.heatmaps_out {
        write_f32_bin(hp, &all_heatmaps)?;
    }

    println!(
        "Batch-evaluated {} bases in {:.1}s -> {}",
        rows.len(),
        t0.elapsed().as_secs_f64(),
        args.out.display()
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

fn cmd_audit(args: AuditArgs) -> Result<(), String> {
    let (catalog, rules) = load_catalog_and_rules(false)?;
    let layout = load_single_layout(&args.layout)?;
    clash_layout::admit::admit(
        layout.clone(),
        &rules,
        Arc::clone(&catalog),
        &clash_basesearch::strict_th17_policy(),
    )
    .map_err(|report| format!("TH17 legality check failed: {:?}", report.issues))?;
    let a = audit_layout(&layout, &catalog);
    println!("=== TH17 Pro Hygiene Audit: {} ===", args.layout.display());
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
    if args.ascii {
        println!("\n{}", render_ascii(&layout, true));
    }
    if !a.passed && args.opening_repairs.is_none() {
        return Err("TH17 hygiene check failed".to_owned());
    }
    if let Some(dest) = &args.opening_repairs {
        let repairs =
            clash_basesearch::surgery::opening_repairs(&layout, &rules, &catalog, args.limit)?;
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
        let mut file =
            File::create_new(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
        for row in rows {
            writeln!(file, "{row}").map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn cmd_probe(args: ProbeArgs) -> Result<(), String> {
    if args.th19_dips {
        return Err("probe only compares TH17 attackers".into());
    }
    if args.air_routes && args.air {
        return Err("choose either --air or --air-routes".into());
    }
    let cfg = evaluation_config(
        args.fast,
        args.confirm,
        args.ranked,
        false,
        args.seed,
        args.threads,
    );
    let air = args.air_routes || args.air;
    let (catalog, _) = load_catalog_and_rules(air)?;
    let layout = load_single_layout(&args.layout)?;
    let ev = if args.air_routes {
        clash_basesearch::redteam::evaluate_air_routes(&layout, catalog, &cfg)?
    } else if args.air {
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
        &args.out,
        &wire::obj([
            ("layout", wire::string(layout.name)),
            ("seed", wire::string(args.seed.to_string())),
            (
                "mode",
                wire::string(if cfg.ranked { "ranked" } else { "war_cwl" }),
            ),
            ("probes", wire::arr(rows)),
        ]),
    )
}

fn cmd_eval(args: EvalArgs) -> Result<(), String> {
    let cfg = evaluation_config(
        args.mode.fast,
        args.mode.confirm,
        args.mode.ranked,
        args.mode.th19_dips,
        args.mode.seed,
        args.mode.threads,
    );
    let (catalog, _) = load_catalog_and_rules(args.mode.th19_dips)?;
    let layout = load_single_layout(&args.layout)?;
    let t0 = Instant::now();
    let audit = audit_layout(&layout, &catalog);
    let ev = evaluate_th17_war_cwl(&layout, Arc::clone(&catalog), &cfg, &[])?;

    println!(
        "=== TH17 Evaluation: {} ({:.1}s) ===",
        args.layout.display(),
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
    if let Some(out_json) = &args.out {
        let j = eval_to_json(&layout.name, "custom", &ev);
        fs::write(out_json, wire::encode(&j))
            .map_err(|e| format!("write {}: {e}", out_json.display()))?;
    }
    Ok(())
}

fn cmd_polish(args: PolishArgs) -> Result<(), String> {
    let allow_eq_tower = !args.no_eq_tower;
    fs::create_dir_all(&args.out).map_err(|e| format!("mkdir {}: {e}", args.out.display()))?;
    let (catalog, rules) = load_catalog_and_rules(args.th19_dips)?;
    let initial = load_single_layout(&args.layout)?;

    let t0 = Instant::now();
    println!(
        "=== TH17 v6 Extreme Beam Surgical Evolution: {} (mode={} beam={} iters={} batch={} blitz={} fast={} verify={} th19={}) ===",
        args.layout.display(),
        if args.ranked { "ranked" } else { "war" },
        args.beam,
        args.iters,
        args.batch,
        args.hidden_blitz,
        args.fast_seeds,
        args.verify_seeds,
        args.th19_dips
    );
    let pcfg = PolishConfig {
        iters: args.iters,
        batch: args.batch,
        beam_width: args.beam,
        fast_seeds: args.fast_seeds,
        verify_seeds: args.verify_seeds,
        allow_eq_tower,
        ranked: args.ranked,
        th19_dips: args.th19_dips,
        hidden_blitz: args.hidden_blitz,
        seed: args.seed,
        threads: args.threads,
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

    let layout_path = args.out.join("polished_layout.json");
    fs::write(&layout_path, wire::encode(&res.layout.to_json()))
        .map_err(|e| format!("write {}: {e}", layout_path.display()))?;

    let log_path = args.out.join("polish_log.txt");
    fs::write(&log_path, res.mutation_log.join("\n"))
        .map_err(|e| format!("write {}: {e}", log_path.display()))?;

    if args.confirm {
        let confirm_seed = args.seed.wrapping_add(999_001);
        let confirm_cfg = evaluation_config(
            args.fast,
            args.confirm,
            args.ranked,
            args.th19_dips,
            confirm_seed,
            args.threads,
        );
        let ev = evaluate_th17_war_cwl(&res.layout, Arc::clone(&catalog), &confirm_cfg, &[])?;
        println!(
            "\n=== HELD-OUT 9-SEED CONFIRMATION ({} battles, mode={}) ===\n  Composite: {:.2} | Tr={:.2} | TH17 War 3*={:.1}% (stars={:.2}, THsurv={:.1}%) | Dip 3*={:.1}% (stars={:.2}) | Decep={:+.2}*",
            ev.per_army.len() * ev.eval_seeds,
            if args.ranked { "ranked" } else { "war" },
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
        let rep_path = args.out.join("confirmed_report.json");
        let j = eval_to_json(&res.layout.name, "polished", &ev);
        fs::write(&rep_path, wire::encode(&j))
            .map_err(|e| format!("write {}: {e}", rep_path.display()))?;
        println!(
            "Saved polished layout -> {} | report -> {}",
            layout_path.display(),
            rep_path.display()
        );
    } else {
        println!("Saved polished layout -> {}", layout_path.display());
    }
    Ok(())
}
