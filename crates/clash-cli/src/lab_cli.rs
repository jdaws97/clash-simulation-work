//! `clash lab` CLI — Co-Evolution & Quality-Diversity Base + Army Lab.
//!
//! Subcommands:
//! - `clash lab generate-bases`: sample legal 325-wall bases from Procedural, Freeform, and Diagonal families + tensors.
//! - `clash lab evolve-armies`: sample, mutate, or cross legal `ArmyGenome`s (plus optional meta anchors).
//! - `clash lab matrix`: evaluate a full `Bases × Armies` payoff matrix via `rayon` with optional replay & heatmap export.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use clap::{Args, Subcommand};
use clash_basesearch::audit::{audit_layout, ProHygieneReport};
use clash_basesearch::generator::{BaseDescriptor, GeneratorFamily};
use clash_basesearch::matrix::{
    army_niche_key, evaluate_payoff_matrix, ArmyEntry, BaseEntry, MatrixConfig,
};
use clash_basesearch::redteam::GRID_LEN;
use clash_basesearch::surgery::propose_lab_surgical_neighbor;
use clash_basesearch::tensor::encode_layout_tensors;
use clash_basesearch::Rng64;
use clash_data::catalog::Catalog;
use clash_data::json;
use clash_layout::model::Layout;
use clash_layout::rules::BaseRules;
use clash_plans::army_genome::{ArmyDescriptor, ArmyGenome, ArmyRng};
use clash_plans::meta_v2;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::default_catalog_path;

#[derive(Subcommand, Debug)]
pub enum LabCmd {
    /// Generate legal 325-wall bases across Procedural, Freeform, and Diagonal families
    #[command(name = "generate-bases")]
    GenerateBases(GenerateBasesArgs),
    /// Surgically mutate parent bases (any family) guided by optional failure heatmaps
    #[command(name = "mutate-bases")]
    MutateBases(MutateBasesArgs),
    /// Sample, mutate, or cross legal ArmyGenomes (plus optional meta anchors)
    #[command(name = "evolve-armies")]
    EvolveArmies(EvolveArmiesArgs),
    /// Evaluate a Bases × Armies payoff matrix via rayon and export champion replays
    Matrix(MatrixArgs),
}

#[derive(Args, Debug)]
pub struct MutateBasesArgs {
    /// Parent bases JSONL (Procedural, Freeform, Diagonal, or Anchor)
    #[arg(long)]
    pub parents: PathBuf,
    /// Number of mutated child bases to generate
    #[arg(long, default_value_t = 18)]
    pub count: usize,
    /// Acceptance gate: legal | hygiene
    #[arg(long, default_value = "legal")]
    pub gate: String,
    /// Optional binary f32 heatmaps file aligned with parents (N_parents * 44 * 44)
    #[arg(long)]
    pub heatmaps: Option<PathBuf>,
    /// Bias surgical ops toward anti-air / anti-Totem dragon defenses
    #[arg(long = "air-crisis")]
    pub air_crisis: bool,
    /// Bias surgical ops toward anti-ground / anti-Meteor-Golem defenses
    #[arg(long = "ground-crisis")]
    pub ground_crisis: bool,
    /// Deterministic RNG seed
    #[arg(long, default_value_t = 2026_1216)]
    pub seed: u64,
    /// Output directory for bases.jsonl, tensors.f32, scalars.f32
    #[arg(long, default_value = "local/lab-mutated")]
    pub out: PathBuf,
    /// Worker thread count
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Args, Debug)]
pub struct GenerateBasesArgs {
    /// Generator family: all | procedural | freeform | diagonal
    #[arg(long, default_value = "all")]
    pub family: String,
    /// Number of bases to generate
    #[arg(long, default_value_t = 24)]
    pub count: usize,
    /// Acceptance gate: legal | hygiene
    #[arg(long, default_value = "legal")]
    pub gate: String,
    /// Deterministic RNG seed
    #[arg(long, default_value_t = 2026_1215)]
    pub seed: u64,
    /// Output directory for bases.jsonl, tensors.f32, scalars.f32
    #[arg(long, default_value = "local/lab-bases")]
    pub out: PathBuf,
    /// Worker thread count
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Args, Debug)]
pub struct EvolveArmiesArgs {
    /// Number of new/mutated evolved armies to generate
    #[arg(long, default_value_t = 12)]
    pub count: usize,
    /// Deterministic RNG seed
    #[arg(long, default_value_t = 2026_1215)]
    pub seed: u64,
    /// Output JSONL file path
    #[arg(long, default_value = "local/lab-armies.jsonl")]
    pub out: PathBuf,
    /// Optional parent armies JSONL to mutate & cross from
    #[arg(long)]
    pub parents: Option<PathBuf>,
    /// Prepend frozen TH17 War meta anchor armies
    #[arg(long)]
    pub anchors: bool,
    /// Include TH18/19 CWL dip anchor armies when --anchors is set
    #[arg(long = "th19-dips")]
    pub th19_dips: bool,
    /// Maximum number of anchor armies to include
    #[arg(long = "max-anchors", default_value_t = 6)]
    pub max_anchors: usize,
}

#[derive(Args, Debug)]
pub struct MatrixArgs {
    /// Input bases JSONL (or a single raw layout .json)
    #[arg(long)]
    pub bases: PathBuf,
    /// Input armies JSONL
    #[arg(long)]
    pub armies: PathBuf,
    /// Output payoff matrix JSON
    #[arg(long)]
    pub out: PathBuf,
    /// Optional output JSON for notable ReplayTrace recordings
    #[arg(long = "replays-out")]
    pub replays_out: Option<PathBuf>,
    /// Optional binary f32 heatmap output (N_bases * 44 * 44)
    #[arg(long = "heatmaps-out")]
    pub heatmaps_out: Option<PathBuf>,
    /// Fast screening mode (1 scout sample, 1 eval seed, k=3)
    #[arg(long)]
    pub fast: bool,
    /// Confirmation mode (2 scout samples, 3 eval seeds, k=5)
    #[arg(long)]
    pub confirm: bool,
    /// Override tactical candidate count
    #[arg(long = "tactical-k")]
    pub tactical_k: Option<usize>,
    /// Override visible-only scout sample count
    #[arg(long = "scout-samples")]
    pub scout_samples: Option<usize>,
    /// Override confirmation eval seed count
    #[arg(long = "eval-seeds")]
    pub eval_seeds: Option<usize>,
    /// Maximum ReplayTrace recordings to export
    #[arg(long = "max-replays", default_value_t = 6)]
    pub max_replays: usize,
    /// Deterministic RNG seed
    #[arg(long, default_value_t = 2026_1215)]
    pub seed: u64,
    /// Worker thread count
    #[arg(long, default_value_t = 14)]
    pub threads: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct BaseRecord {
    pub id: String,
    pub family: String,
    pub layout_hash: String,
    pub descriptor: BaseDescriptor,
    pub audit: ProHygieneReport,
    pub layout: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArmyRecord {
    pub id: String,
    pub is_anchor: bool,
    pub niche_key: String,
    pub descriptor: ArmyDescriptor,
    pub genome: ArmyGenome,
}

pub fn run_cmd(cmd: LabCmd) -> Result<(), String> {
    match cmd {
        LabCmd::GenerateBases(args) => cmd_generate_bases(args),
        LabCmd::MutateBases(args) => cmd_mutate_bases(args),
        LabCmd::EvolveArmies(args) => cmd_evolve_armies(args),
        LabCmd::Matrix(args) => cmd_matrix(args),
    }
}

fn load_catalog_and_rules() -> Result<(Arc<Catalog>, BaseRules), String> {
    let cat_path = default_catalog_path();
    let catalog = Catalog::load(&cat_path)
        .map_err(|e| format!("failed to load catalog {}: {e}", cat_path.display()))?;
    let rules = BaseRules::load(Path::new("data/generated/base_rules.json"))
        .map_err(|e| format!("failed to load base_rules.json: {e}"))?;
    Ok((Arc::new(catalog), rules))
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

fn write_f32_bin(path: &Path, data: &[f32]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
    }
    let f = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(f);
    for &v in data {
        w.write_all(&v.to_le_bytes())
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    w.flush()
        .map_err(|e| format!("flush {}: {e}", path.display()))
}

fn fnv1a_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn parse_families(spec: &str) -> Result<Vec<GeneratorFamily>, String> {
    match spec.to_ascii_lowercase().as_str() {
        "all" => Ok(GeneratorFamily::ALL.to_vec()),
        "procedural" => Ok(vec![GeneratorFamily::Procedural]),
        "freeform" => Ok(vec![GeneratorFamily::Freeform]),
        "diagonal" => Ok(vec![GeneratorFamily::Diagonal]),
        other => Err(format!(
            "unknown --family '{other}' (expected all|procedural|freeform|diagonal)"
        )),
    }
}

fn cmd_generate_bases(args: GenerateBasesArgs) -> Result<(), String> {
    let t0 = Instant::now();
    let families = parse_families(&args.family)?;
    let require_hygiene = match args.gate.to_ascii_lowercase().as_str() {
        "legal" => false,
        "hygiene" => true,
        other => return Err(format!("unknown --gate '{other}' (expected legal|hygiene)")),
    };
    let (catalog, rules) = load_catalog_and_rules()?;
    let threads = args.threads.max(1);

    let mut records: Vec<BaseRecord> = Vec::with_capacity(args.count);
    let mut all_tensors: Vec<f32> = Vec::new();
    let mut all_scalars: Vec<f32> = Vec::new();
    let mut seen_hashes: BTreeSet<String> = BTreeSet::new();

    let max_attempts = (args.count * 24).max(80);
    let mut attempt = 0usize;

    while records.len() < args.count && attempt < max_attempts {
        let remaining = args.count - records.len();
        let batch_n = (remaining * 2).max(threads * 2).min(max_attempts - attempt);
        let jobs: Vec<(usize, GeneratorFamily, u64)> = (0..batch_n)
            .map(|k| {
                let idx = attempt + k;
                let fam = families[idx % families.len()];
                let seed = args.seed.wrapping_add((idx as u64 + 1) * 7_919);
                (idx, fam, seed)
            })
            .collect();
        attempt += batch_n;

        let mut results: Vec<(usize, BaseRecord, Vec<f32>, Vec<f32>)> = with_pool(threads, || {
            jobs.par_iter()
                .filter_map(|&(idx, fam, seed)| {
                    let mut rng = Rng64::new(seed);
                    let built = fam
                        .sample(&rules, Arc::clone(&catalog), &mut rng, None, true)
                        .ok()?;
                    if require_hygiene && !built.audit.passed {
                        return None;
                    }
                    let layout = built.admitted.layout();
                    if !clash_basesearch::audit::spell_towers_have_good_coverage(layout, &catalog) {
                        return None;
                    }
                    let layout_str = serde_json::to_string(&layout.to_json()).ok()?;
                    let lhash = fnv1a_hex(&layout_str);
                    let layout_val: serde_json::Value = serde_json::from_str(&layout_str).ok()?;
                    let desc = BaseDescriptor::from_built(&built);
                    let (sp, sc) =
                        encode_layout_tensors(layout, catalog.as_ref(), Some(&built.audit));
                    let rec = BaseRecord {
                        id: format!("{}-{}-{:04}", fam.slug(), &lhash[..6], idx),
                        family: fam.slug().to_owned(),
                        layout_hash: lhash,
                        descriptor: desc,
                        audit: built.audit,
                        layout: layout_val,
                    };
                    Some((idx, rec, sp, sc))
                })
                .collect()
        })?;
        results.sort_by_key(|(idx, _, _, _)| *idx);

        for (_, rec, sp, sc) in results {
            if records.len() >= args.count {
                break;
            }
            if seen_hashes.insert(rec.layout_hash.clone()) {
                records.push(rec);
                all_tensors.extend_from_slice(&sp);
                all_scalars.extend_from_slice(&sc);
            }
        }
    }

    fs::create_dir_all(&args.out).map_err(|e| format!("mkdir {}: {e}", args.out.display()))?;
    let jsonl_path = args.out.join("bases.jsonl");
    let mut f = BufWriter::new(
        File::create(&jsonl_path).map_err(|e| format!("create {}: {e}", jsonl_path.display()))?,
    );
    for rec in &records {
        let line = serde_json::to_string(rec).map_err(|e| format!("serialize base: {e}"))?;
        writeln!(f, "{line}").map_err(|e| format!("write base: {e}"))?;
    }
    f.flush().map_err(|e| format!("flush bases.jsonl: {e}"))?;
    write_f32_bin(&args.out.join("tensors.f32"), &all_tensors)?;
    write_f32_bin(&args.out.join("scalars.f32"), &all_scalars)?;

    let unique_cells: BTreeSet<&str> = records
        .iter()
        .map(|r| r.descriptor.cell_label.as_str())
        .collect();
    println!(
        "Generated {} bases ({} MAP-Elites cells, {} attempts, {:.2}s) -> {}",
        records.len(),
        unique_cells.len(),
        attempt,
        t0.elapsed().as_secs_f64(),
        args.out.display()
    );
    Ok(())
}

fn read_f32_bin(path: &Path) -> Result<Vec<f32>, String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let (chunks, rem) = bytes.as_chunks::<4>();
    if !rem.is_empty() {
        return Err(format!("{} byte length not multiple of 4", path.display()));
    }
    Ok(chunks.iter().map(|&c| f32::from_le_bytes(c)).collect())
}

fn cmd_mutate_bases(args: MutateBasesArgs) -> Result<(), String> {
    let t0 = Instant::now();
    let require_hygiene = match args.gate.to_ascii_lowercase().as_str() {
        "legal" => false,
        "hygiene" => true,
        other => return Err(format!("unknown --gate '{other}' (expected legal|hygiene)")),
    };
    let (catalog, rules) = load_catalog_and_rules()?;
    let parents = load_base_entries(&args.parents, catalog.as_ref())?;
    if parents.is_empty() {
        return Err("mutate-bases requires at least 1 parent base".to_owned());
    }
    let heatmaps_flat = match &args.heatmaps {
        Some(p) if p.is_file() => Some(read_f32_bin(p)?),
        _ => None,
    };
    let threads = args.threads.max(1);

    let mut seen_hashes: BTreeSet<String> = parents
        .iter()
        .filter_map(|p| serde_json::to_string(&p.layout.to_json()).ok())
        .map(|s| fnv1a_hex(&s))
        .collect();
    let mut records: Vec<BaseRecord> = Vec::with_capacity(args.count);
    let mut all_tensors: Vec<f32> = Vec::new();
    let mut all_scalars: Vec<f32> = Vec::new();

    let max_attempts = (args.count * 12).max(48);
    let mut attempt = 0usize;

    while records.len() < args.count && attempt < max_attempts {
        let remaining = args.count - records.len();
        let batch_n = (remaining * 2).max(threads * 2).min(max_attempts - attempt);
        let jobs: Vec<(usize, usize, u64)> = (0..batch_n)
            .map(|k| {
                let idx = attempt + k;
                let pi = idx % parents.len();
                let seed = args.seed.wrapping_add((idx as u64 + 1) * 11_317);
                (idx, pi, seed)
            })
            .collect();
        attempt += batch_n;

        let mut results: Vec<(usize, BaseRecord, Vec<f32>, Vec<f32>)> = with_pool(threads, || {
            jobs.par_iter()
                .filter_map(|&(idx, pi, seed)| {
                    let parent = &parents[pi];
                    let heat_slice = heatmaps_flat.as_ref().and_then(|flat| {
                        let start = pi * GRID_LEN;
                        flat.get(start..start + GRID_LEN)
                    });
                    let mut rng = Rng64::new(seed);
                    let (mutated, rep, _tags) = propose_lab_surgical_neighbor(
                        &parent.layout,
                        heat_slice,
                        args.air_crisis,
                        args.ground_crisis,
                        require_hygiene,
                        &rules,
                        Arc::clone(&catalog),
                        true,
                        &mut rng,
                    )?;
                    let layout_str = serde_json::to_string(&mutated.to_json()).ok()?;
                    let lhash = fnv1a_hex(&layout_str);
                    let layout_val: serde_json::Value = serde_json::from_str(&layout_str).ok()?;
                    let desc = BaseDescriptor::compute(&mutated, &rep, mutated.walls.len());
                    let (sp, sc) = encode_layout_tensors(&mutated, catalog.as_ref(), Some(&rep));
                    let fam = if parent.family == "anchor" {
                        "procedural".to_owned()
                    } else {
                        parent.family.clone()
                    };
                    let rec = BaseRecord {
                        id: format!("{}-{}-m{:03}", fam, &lhash[..6], idx),
                        family: fam,
                        layout_hash: lhash,
                        descriptor: desc,
                        audit: rep,
                        layout: layout_val,
                    };
                    Some((idx, rec, sp, sc))
                })
                .collect()
        })?;
        results.sort_by_key(|(idx, _, _, _)| *idx);

        for (_, rec, sp, sc) in results {
            if records.len() >= args.count {
                break;
            }
            if seen_hashes.insert(rec.layout_hash.clone()) {
                records.push(rec);
                all_tensors.extend_from_slice(&sp);
                all_scalars.extend_from_slice(&sc);
            }
        }
    }

    fs::create_dir_all(&args.out).map_err(|e| format!("mkdir {}: {e}", args.out.display()))?;
    let jsonl_path = args.out.join("bases.jsonl");
    let mut f = BufWriter::new(
        File::create(&jsonl_path).map_err(|e| format!("create {}: {e}", jsonl_path.display()))?,
    );
    for rec in &records {
        let line = serde_json::to_string(rec).map_err(|e| format!("serialize base: {e}"))?;
        writeln!(f, "{line}").map_err(|e| format!("write base: {e}"))?;
    }
    f.flush().map_err(|e| format!("flush bases.jsonl: {e}"))?;
    write_f32_bin(&args.out.join("tensors.f32"), &all_tensors)?;
    write_f32_bin(&args.out.join("scalars.f32"), &all_scalars)?;

    println!(
        "Mutated {} bases from {} parents ({} attempts, {:.2}s) -> {}",
        records.len(),
        parents.len(),
        attempt,
        t0.elapsed().as_secs_f64(),
        args.out.display()
    );
    Ok(())
}

fn load_army_records(path: &Path) -> Result<Vec<ArmyRecord>, String> {
    let f = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for (ln, line) in BufReader::new(f).lines().enumerate() {
        let line = line.map_err(|e| format!("read {}:{}: {e}", path.display(), ln + 1))?;
        if line.trim().is_empty() {
            continue;
        }
        let rec: ArmyRecord = serde_json::from_str(&line)
            .map_err(|e| format!("parse {}:{}: {e}", path.display(), ln + 1))?;
        out.push(rec);
    }
    Ok(out)
}

fn cmd_evolve_armies(args: EvolveArmiesArgs) -> Result<(), String> {
    let (catalog, _) = load_catalog_and_rules()?;
    let mut rng = ArmyRng::new(args.seed);
    let mut out_records: Vec<ArmyRecord> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();

    if args.anchors {
        let mut chosen_specs = Vec::new();
        let dip_specs = if args.th19_dips && args.max_anchors >= 2 {
            let dip_budget = (args.max_anchors / 3).clamp(1, 4);
            meta_v2::builds_for_th(18)
                .into_iter()
                .take(dip_budget)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let th17_budget = args.max_anchors.saturating_sub(dip_specs.len());
        chosen_specs.extend(meta_v2::builds_for_th(17).into_iter().take(th17_budget));
        chosen_specs.extend(dip_specs);

        for spec in chosen_specs {
            let mut genome = ArmyGenome::from_meta_spec(spec);
            genome.repair(&catalog.stats);
            let id = format!("anchor-{}", spec.id());
            if seen_ids.insert(id.clone()) {
                let descriptor = genome.descriptor(&catalog.stats);
                let niche_key = army_niche_key(&descriptor);
                out_records.push(ArmyRecord {
                    id,
                    is_anchor: true,
                    niche_key,
                    descriptor,
                    genome,
                });
            }
        }
    }

    let parents: Vec<ArmyRecord> = match &args.parents {
        Some(p) => load_army_records(p)?,
        None => Vec::new(),
    };

    for i in 0..args.count {
        let id = format!("evo-{}-{:03}", args.seed % 100_000, i);
        let mut genome = if parents.is_empty() {
            ArmyGenome::random_th17(&catalog.stats, &mut rng, &id)
        } else if parents.len() >= 2 && rng.chance(0.30) {
            let a = &parents[rng.next_usize(parents.len())].genome;
            let b = &parents[rng.next_usize(parents.len())].genome;
            a.crossover(b, &catalog.stats, &mut rng, &id)
        } else {
            let p = &parents[rng.next_usize(parents.len())].genome;
            p.mutate(&catalog.stats, &mut rng, &id)
        };
        genome.repair(&catalog.stats);
        let descriptor = genome.descriptor(&catalog.stats);
        let niche_key = army_niche_key(&descriptor);
        out_records.push(ArmyRecord {
            id,
            is_anchor: false,
            niche_key,
            descriptor,
            genome,
        });
    }

    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
    }
    let mut f = BufWriter::new(
        File::create(&args.out).map_err(|e| format!("create {}: {e}", args.out.display()))?,
    );
    for rec in &out_records {
        let line = serde_json::to_string(rec).map_err(|e| format!("serialize army: {e}"))?;
        writeln!(f, "{line}").map_err(|e| format!("write army: {e}"))?;
    }
    f.flush().map_err(|e| format!("flush armies: {e}"))?;

    let niches: BTreeSet<&str> = out_records.iter().map(|r| r.niche_key.as_str()).collect();
    println!(
        "Wrote {} armies ({} niches) -> {}",
        out_records.len(),
        niches.len(),
        args.out.display()
    );
    Ok(())
}

fn load_base_entries(path: &Path, catalog: &Catalog) -> Result<Vec<BaseEntry>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("empty bases file {}", path.display()));
    }
    let lines: Vec<&str> = if trimmed.starts_with('{') && trimmed.contains('\n') {
        if serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
            vec![trimmed]
        } else {
            trimmed.lines().filter(|l| !l.trim().is_empty()).collect()
        }
    } else {
        trimmed.lines().filter(|l| !l.trim().is_empty()).collect()
    };

    let mut out = Vec::with_capacity(lines.len());
    for (idx, raw) in lines.iter().enumerate() {
        let doc = json::parse(raw).map_err(|e| format!("parse base #{idx}: {e}"))?;
        let id = doc
            .get("id")
            .and_then(json::Json::opt_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("base-{idx:03}"));
        let family = doc
            .get("family")
            .and_then(json::Json::opt_str)
            .unwrap_or("custom")
            .to_owned();
        let ljson = doc.get("layout").unwrap_or(&doc);
        let layout = Layout::from_json(ljson).map_err(|e| format!("layout {id}: {e:?}"))?;
        let cell_label = doc
            .get("descriptor")
            .and_then(|d| d.get("cell_label"))
            .and_then(json::Json::opt_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                let audit = audit_layout(&layout, catalog);
                BaseDescriptor::compute(&layout, &audit, layout.walls.len()).cell_label
            });
        out.push(BaseEntry {
            id,
            family,
            cell_label,
            layout,
        });
    }
    Ok(out)
}

fn cmd_matrix(args: MatrixArgs) -> Result<(), String> {
    let t0 = Instant::now();
    let (catalog, _) = load_catalog_and_rules()?;
    let bases = load_base_entries(&args.bases, catalog.as_ref())?;
    let army_recs = load_army_records(&args.armies)?;
    let armies: Vec<ArmyEntry> = army_recs
        .into_iter()
        .map(|r| ArmyEntry {
            id: r.id,
            is_anchor: r.is_anchor,
            genome: r.genome,
        })
        .collect();

    let mut cfg = if args.confirm {
        MatrixConfig::confirm(args.seed, args.threads)
    } else {
        MatrixConfig::fast(args.seed, args.threads)
    };
    if let Some(k) = args.tactical_k {
        cfg.tactical_k = k.max(1);
    }
    if let Some(s) = args.scout_samples {
        cfg.scout_samples = s.max(1);
    }
    if let Some(e) = args.eval_seeds {
        cfg.eval_seeds = e.max(1);
    }
    cfg.record_replays = args.replays_out.is_some();
    cfg.max_replays = args.max_replays;

    let report = evaluate_payoff_matrix(&bases, &armies, catalog, &cfg)?;

    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
    }
    let json_text =
        serde_json::to_string_pretty(&report).map_err(|e| format!("serialize matrix: {e}"))?;
    fs::write(&args.out, json_text).map_err(|e| format!("write {}: {e}", args.out.display()))?;

    if let Some(rp) = &args.replays_out {
        if let Some(parent) = rp.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
            }
        }
        let rjson = serde_json::to_string(&report.replays)
            .map_err(|e| format!("serialize replays: {e}"))?;
        fs::write(rp, rjson).map_err(|e| format!("write {}: {e}", rp.display()))?;
    }

    if let Some(hp) = &args.heatmaps_out {
        let flat: Vec<f32> = report.heatmaps.iter().flatten().copied().collect();
        write_f32_bin(hp, &flat)?;
    }

    println!(
        "Evaluated {}x{} payoff matrix ({} replays, {:.2}s) -> {}",
        report.bases.len(),
        report.armies.len(),
        report.replays.len(),
        t0.elapsed().as_secs_f64(),
        args.out.display()
    );
    Ok(())
}
