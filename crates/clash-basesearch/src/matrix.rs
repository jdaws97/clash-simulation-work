//! Deterministic `rayon`-parallel Base × Army Payoff Matrix Evaluator.
//!
//! Evaluates arbitrary pools of TH17 bases against arbitrary pools of `ArmyGenome`
//! attackers (evolved armies + frozen TH17/18/19 meta anchors) under strict
//! visible-only scouting (`hidden_sample`), using Common Random Numbers (CRN)
//! so results are bit-exact across thread counts, and exports compact `ReplayTrace`
//! JSONs for notable matchups.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_engine::compiled::CompiledLayout;
use clash_engine::replay::run_compiled_with_replay;
use clash_engine::setup;
use clash_layout::model::Layout;
use clash_layout::tactical::TacticalMap;
use clash_plans::army_genome::{ArmyDescriptor, ArmyGenome};
use clash_plans::compile::Compiler;
use clash_plans::universal_policy::UniversalPolicy;
use clash_scoring::scoring::defender_trophies;
use clash_scoring::scouting::hidden_sample;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::redteam::{run_in_pool, GRID_LEN};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatrixConfig {
    pub tactical_k: usize,
    pub scout_samples: usize,
    pub eval_seeds: usize,
    pub seed: u64,
    pub threads: usize,
    pub record_replays: bool,
    pub max_replays: usize,
}

impl MatrixConfig {
    pub fn fast(seed: u64, threads: usize) -> Self {
        Self {
            tactical_k: 3,
            scout_samples: 1,
            eval_seeds: 1,
            seed,
            threads: threads.max(1),
            record_replays: true,
            max_replays: 6,
        }
    }

    pub fn confirm(seed: u64, threads: usize) -> Self {
        Self {
            tactical_k: 5,
            scout_samples: 2,
            eval_seeds: 3,
            seed,
            threads: threads.max(1),
            record_replays: true,
            max_replays: 8,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BaseEntry {
    pub id: String,
    pub family: String,
    pub cell_label: String,
    pub layout: Layout,
}

#[derive(Clone, Debug)]
pub struct ArmyEntry {
    pub id: String,
    pub is_anchor: bool,
    pub genome: ArmyGenome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PayoffCell {
    pub base_idx: usize,
    pub army_idx: usize,
    pub stars: f64,
    pub destruction: f64,
    pub three_star_rate: f64,
    pub th_surv_rate: f64,
    pub time_s: f64,
    pub trap_damage: f64,
    pub defender_trophies: f64,
    pub chosen_plan_label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaseMatrixSummary {
    pub id: String,
    pub family: String,
    pub cell_label: String,
    pub mean_stars: f64,
    pub worst_stars: f64,
    pub mean_destruction: f64,
    pub three_star_rate: f64,
    pub hold_rate: f64,
    pub anchor_mean_stars: f64,
    pub evolved_mean_stars: f64,
    pub defense_score: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArmyMatrixSummary {
    pub id: String,
    pub niche_key: String,
    pub is_anchor: bool,
    pub attacker_th: i64,
    pub mean_stars: f64,
    pub mean_destruction: f64,
    pub three_star_rate: f64,
    pub anchor_breaker_bonus: f64,
    pub offense_score: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecordedReplay {
    pub base_id: String,
    pub army_id: String,
    pub reason: String,
    pub stars: usize,
    pub destruction: f64,
    pub trace: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PayoffMatrixReport {
    pub seed: u64,
    pub eval_seeds: usize,
    pub scout_samples: usize,
    pub bases: Vec<BaseMatrixSummary>,
    pub armies: Vec<ArmyMatrixSummary>,
    pub cells: Vec<Vec<PayoffCell>>,
    #[serde(skip)]
    pub heatmaps: Vec<Vec<f32>>,
    #[serde(skip)]
    pub replays: Vec<RecordedReplay>,
}

pub fn army_niche_key(desc: &ArmyDescriptor) -> String {
    let air_tag = if desc.air_ratio >= 0.65 {
        "air"
    } else if desc.air_ratio <= 0.35 {
        "ground"
    } else {
        "hybrid"
    };
    format!("{}|{}|{}", air_tag, desc.primary_troop, desc.opener_style)
}

fn make_battle_options(seed: u64) -> Json {
    Json::Obj(vec![
        ("seed".to_owned(), Json::Num((seed & 0x7FFF_FFFF) as f64)),
        ("town_hall".to_owned(), Json::Num(17.0)),
        ("battle_mode".to_owned(), Json::Str("war".to_owned())),
    ])
}

#[inline]
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn obj_set(fields: &mut Vec<(String, Json)>, key: &str, val: Json) {
    if let Some((_, slot)) = fields.iter_mut().find(|(k, _)| k == key) {
        *slot = val;
    } else {
        fields.push((key.to_owned(), val));
    }
}

fn hash_id(id: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h % 100_000
}

struct PreparedBase {
    vis_fp: u64,
    tactical: TacticalMap,
    compiled_real: Arc<CompiledLayout>,
    compiled_scouts: Vec<Arc<CompiledLayout>>,
}

struct CellEvalOut {
    bi: usize,
    ai: usize,
    cell: PayoffCell,
    heatmap: Vec<f32>,
    chosen_plan: Json,
    rep_seed_idx: usize,
}

/// Evaluate the full `bases × armies` payoff matrix deterministically in parallel.
pub fn evaluate_payoff_matrix(
    bases: &[BaseEntry],
    armies: &[ArmyEntry],
    catalog: Arc<Catalog>,
    cfg: &MatrixConfig,
) -> Result<PayoffMatrixReport, String> {
    if bases.is_empty() {
        return Err("matrix evaluation requires at least 1 base".to_owned());
    }
    if armies.is_empty() {
        return Err("matrix evaluation requires at least 1 army".to_owned());
    }

    let n_scout = cfg.scout_samples.max(1);
    let n_eval = cfg.eval_seeds.max(1);
    let tactical_k = cfg.tactical_k.max(1);
    let opts_def = make_battle_options(cfg.seed);

    // Stage 1: Compile real layouts + visible-only scout samples per base in parallel.
    let prepared_bases: Vec<PreparedBase> = run_in_pool(cfg.threads, || {
        bases
            .par_iter()
            .map(|base| {
                let real_json = base.layout.to_json();
                let vis_fp = crate::visible_layout_fingerprint(&base.layout);
                let tactical = TacticalMap::analyze(&base.layout, &catalog)?;
                let compiled_real =
                    setup::compile_layout(&real_json, &opts_def, Arc::clone(&catalog))
                        .map_err(|e| format!("base {} compile: {e:?}", base.id))?;
                let mut compiled_scouts = Vec::with_capacity(n_scout);
                for si in 0..n_scout {
                    let sseed = (mix64(cfg.seed ^ vis_fp ^ ((si as u64 + 1) * 0x9e37_79b9))
                        & 0x7FFF_FFFF) as i64;
                    let sampled = hidden_sample(&real_json, &catalog, sseed)?;
                    let compiled = setup::compile_layout(&sampled, &opts_def, Arc::clone(&catalog))
                        .map_err(|e| format!("base {} scout {si} compile: {e:?}", base.id))?;
                    compiled_scouts.push(compiled);
                }
                Ok(PreparedBase {
                    vis_fp,
                    tactical,
                    compiled_real,
                    compiled_scouts,
                })
            })
            .collect()
    })?;

    // Stage 2: Parallel evaluation of every (base, army) pair via rayon.
    let pairs: Vec<(usize, usize)> = (0..bases.len())
        .flat_map(|bi| (0..armies.len()).map(move |ai| (bi, ai)))
        .collect();

    let repo_root = if Path::new("data/source").is_dir() {
        Path::new(".")
    } else {
        Path::new("../..")
    };
    let compiler = Compiler::load_cached(repo_root, &catalog.stats)?;
    let policy = UniversalPolicy::default();
    let mut raw_cells: Vec<CellEvalOut> = run_in_pool(cfg.threads, || {
        pairs
            .par_iter()
            .map(|&(bi, ai)| {
                let pb = &prepared_bases[bi];
                let army = &armies[ai];

                let mut cands = policy
                    .propose_for_genome(&compiler, &army.genome, &pb.tactical, tactical_k)
                    .map_err(|e| format!("base {} vs army {}: {e}", bases[bi].id, army.id))?;
                if cands.is_empty() {
                    return Err(format!(
                        "base {} vs army {}: policy returned zero candidates",
                        bases[bi].id, army.id
                    ));
                }

                for cand in &mut cands {
                    compiler
                        .require_legal(&mut cand.plan)
                        .map_err(|e| format!("{} legalize: {e}", army.id))?;
                    if army.genome.th == 19 {
                        let levels = cand
                            .plan
                            .at("cc_troops")
                            .arr()
                            .iter()
                            .filter_map(Json::opt_str)
                            .filter_map(|name| {
                                catalog
                                    .stats
                                    .max_level(name, 19)
                                    .map(|v| (name.to_owned(), Json::Num(v as f64)))
                            })
                            .collect::<BTreeMap<_, _>>();
                        if let Json::Obj(map) = &mut cand.plan {
                            obj_set(map, "cc_levels", Json::Obj(levels.into_iter().collect()));
                        }
                    }
                }

                let army_slot = hash_id(&army.id);
                let mut best_pi = 0usize;
                if cands.len() > 1 {
                    let mut best_key = (-1.0_f64, -1.0_f64, f64::NEG_INFINITY);
                    for (pi, cand) in cands.iter().enumerate() {
                        let mut s_stars = 0.0;
                        let mut s_dest = 0.0;
                        let mut s_time = 0.0;
                        for (si, scout_compiled) in pb.compiled_scouts.iter().enumerate() {
                            let sseed = mix64(
                                cfg.seed
                                    ^ pb.vis_fp
                                    ^ army_slot.wrapping_mul(131)
                                    ^ (si as u64 + 1).wrapping_mul(0x517c_c1b7),
                            );
                            let opts = make_battle_options(sseed);
                            let mut b = setup::build_compiled(scout_compiled, &cand.plan, &opts)
                                .map_err(|e| {
                                    format!("{} vs {} scout {si}: {e:?}", bases[bi].id, army.id)
                                })?;
                            let res = b.run();
                            s_stars += res.stars as f64;
                            s_dest += res.destruction as f64;
                            s_time += res.time;
                        }
                        let key = (
                            s_stars / n_scout as f64,
                            s_dest / n_scout as f64,
                            -(s_time / n_scout as f64),
                        );
                        if key > best_key {
                            best_key = key;
                            best_pi = pi;
                        }
                    }
                }

                let chosen = cands.swap_remove(best_pi);
                let chosen_label = format!(
                    "{}@{}",
                    chosen.blueprint.opener_kind.slug(),
                    chosen.blueprint.compass
                );
                let chosen_plan = chosen.plan;

                // Evaluate locked plan on real base across CRN eval seeds.
                let mut stars_sum = 0.0;
                let mut dest_sum = 0.0;
                let mut p3_sum = 0.0;
                let mut th_surv_sum = 0.0;
                let mut time_sum = 0.0;
                let mut trap_sum = 0.0;
                let mut troph_sum = 0.0;
                let mut heat = vec![0.0_f32; GRID_LEN];
                let mut seed_scores: Vec<(usize, f64)> = Vec::with_capacity(n_eval);

                for ei in 0..n_eval {
                    let eseed = cfg
                        .seed
                        .wrapping_add(700_003 + army_slot * 977 + ei as u64 * 53);
                    let opts = make_battle_options(eseed);
                    let mut battle = setup::build_compiled(&pb.compiled_real, &chosen_plan, &opts)
                        .map_err(|e| format!("{} vs {} eval {ei}: {e:?}", bases[bi].id, army.id))?;
                    let (res, tel) = battle.run_with_telemetry();
                    seed_scores.push((ei, res.stars as f64 + 0.01 * res.destruction as f64));
                    stars_sum += res.stars as f64;
                    dest_sum += res.destruction as f64;
                    if res.stars >= 3 {
                        p3_sum += 1.0;
                    }
                    if !res.th_destroyed {
                        th_surv_sum += 1.0;
                    }
                    time_sum += res.time;
                    trap_sum += tel.total_trap_damage;
                    troph_sum += defender_trophies(res.stars as i64, res.destruction as f64) as f64;

                    let weight = if res.stars >= 3 {
                        1.0_f32
                    } else if res.stars == 2 {
                        0.45_f32
                    } else {
                        0.15_f32
                    };
                    for (idx, slot) in heat.iter_mut().enumerate().take(GRID_LEN) {
                        let g = tel.ground_core_heat.get(idx).copied().unwrap_or(0.0);
                        let a = tel.dragon_air_heat.get(idx).copied().unwrap_or(0.0);
                        let rc = tel.rc_charge_heat.get(idx).copied().unwrap_or(0.0);
                        let bl = tel.blimp_flight_heat.get(idx).copied().unwrap_or(0.0);
                        *slot += ((g + a + rc + bl) as f32) * weight;
                    }
                }

                let inv = 1.0 / n_eval as f64;
                let mean_perf = (stars_sum + 0.01 * dest_sum) * inv;
                let rep_seed_idx = seed_scores
                    .iter()
                    .min_by(|a, b| (a.1 - mean_perf).abs().total_cmp(&(b.1 - mean_perf).abs()))
                    .map(|&(ei, _)| ei)
                    .unwrap_or(0);
                let cell = PayoffCell {
                    base_idx: bi,
                    army_idx: ai,
                    stars: round3(stars_sum * inv),
                    destruction: round3(dest_sum * inv),
                    three_star_rate: round3(p3_sum * inv),
                    th_surv_rate: round3(th_surv_sum * inv),
                    time_s: round3(time_sum * inv),
                    trap_damage: round3(trap_sum * inv),
                    defender_trophies: round3(troph_sum * inv),
                    chosen_plan_label: chosen_label,
                };
                Ok(CellEvalOut {
                    bi,
                    ai,
                    cell,
                    heatmap: heat,
                    chosen_plan,
                    rep_seed_idx,
                })
            })
            .collect()
    })?;

    // Deterministic sort so aggregation is bit-exact across thread counts.
    raw_cells.sort_by_key(|c| (c.bi, c.ai));

    let n_bases = bases.len();
    let n_armies = armies.len();
    let mut cells: Vec<Vec<PayoffCell>> =
        (0..n_bases).map(|_| Vec::with_capacity(n_armies)).collect();
    let mut chosen_plans: Vec<Vec<Json>> =
        (0..n_bases).map(|_| Vec::with_capacity(n_armies)).collect();
    let mut rep_seeds: Vec<Vec<usize>> =
        (0..n_bases).map(|_| Vec::with_capacity(n_armies)).collect();
    let mut base_heatmaps: Vec<Vec<f32>> = vec![vec![0.0_f32; GRID_LEN]; n_bases];

    for item in raw_cells {
        for (dst, &src) in base_heatmaps[item.bi].iter_mut().zip(item.heatmap.iter()) {
            *dst += src;
        }
        cells[item.bi].push(item.cell);
        chosen_plans[item.bi].push(item.chosen_plan);
        rep_seeds[item.bi].push(item.rep_seed_idx);
    }

    // Normalize each base heatmap to [0, 1] for neural critic & trap hints.
    for hm in &mut base_heatmaps {
        let max_v = hm.iter().copied().fold(0.0_f32, f32::max);
        if max_v > 1e-6 {
            let inv = 1.0 / max_v;
            for v in hm.iter_mut() {
                *v *= inv;
            }
        }
    }

    // Stage 3: Summarize bases (minimax + mean) and armies (offense + anchor-breaker regret bonus).
    let mut base_summaries = Vec::with_capacity(n_bases);
    for (bi, base) in bases.iter().enumerate() {
        let row = &cells[bi];
        let mut s_sum = 0.0;
        let mut d_sum = 0.0;
        let mut p3_sum = 0.0;
        let mut worst_stars = 0.0_f64;
        let (mut anc_sum, mut anc_n) = (0.0, 0usize);
        let (mut evo_sum, mut evo_n) = (0.0, 0usize);
        for (ai, cell) in row.iter().enumerate() {
            s_sum += cell.stars;
            d_sum += cell.destruction;
            p3_sum += cell.three_star_rate;
            worst_stars = worst_stars.max(cell.stars);
            if armies[ai].is_anchor {
                anc_sum += cell.stars;
                anc_n += 1;
            } else {
                evo_sum += cell.stars;
                evo_n += 1;
            }
        }
        let inv = 1.0 / n_armies as f64;
        let mean_stars = s_sum * inv;
        let mean_destruction = d_sum * inv;
        let three_star_rate = p3_sum * inv;
        let hold_rate = (1.0 - three_star_rate).clamp(0.0, 1.0);
        let anchor_mean = if anc_n > 0 {
            anc_sum / anc_n as f64
        } else {
            mean_stars
        };
        let evolved_mean = if evo_n > 0 {
            evo_sum / evo_n as f64
        } else {
            mean_stars
        };
        let defense_score =
            (100.0 - 16.0 * mean_stars - 9.0 * worst_stars - 0.25 * mean_destruction)
                .clamp(0.0, 100.0);

        base_summaries.push(BaseMatrixSummary {
            id: base.id.clone(),
            family: base.family.clone(),
            cell_label: base.cell_label.clone(),
            mean_stars: round3(mean_stars),
            worst_stars: round3(worst_stars),
            mean_destruction: round3(mean_destruction),
            three_star_rate: round3(three_star_rate),
            hold_rate: round3(hold_rate),
            anchor_mean_stars: round3(anchor_mean),
            evolved_mean_stars: round3(evolved_mean),
            defense_score: round3(defense_score),
        });
    }

    // Blended meta-anchor benchmark on each base (50% mean anchor + 50% top-2 mean anchor)
    // so a single 3*/100% dominant anchor does not zero out anchor-breaker signal for strong evolved armies.
    let anchor_ref_per_base: Vec<f64> = (0..n_bases)
        .map(|bi| {
            let mut perfs: Vec<f64> = armies
                .iter()
                .enumerate()
                .filter(|(_, a)| a.is_anchor)
                .map(|(ai, _)| cells[bi][ai].stars + 0.01 * cells[bi][ai].destruction)
                .collect();
            if perfs.is_empty() {
                return 0.0;
            }
            perfs.sort_by(|a, b| b.total_cmp(a));
            let mean = perfs.iter().sum::<f64>() / perfs.len() as f64;
            let k = perfs.len().min(2);
            let topk = perfs[..k].iter().sum::<f64>() / k as f64;
            0.5 * mean + 0.5 * topk
        })
        .collect();
    let has_anchors = armies.iter().any(|a| a.is_anchor);

    let mut army_summaries = Vec::with_capacity(n_armies);
    for (ai, army) in armies.iter().enumerate() {
        let mut s_sum = 0.0;
        let mut d_sum = 0.0;
        let mut p3_sum = 0.0;
        let mut breaker_sum = 0.0;
        for (bi, row) in cells.iter().enumerate() {
            let c = &row[ai];
            s_sum += c.stars;
            d_sum += c.destruction;
            p3_sum += c.three_star_rate;
            if has_anchors && !army.is_anchor {
                let perf = c.stars + 0.01 * c.destruction;
                breaker_sum += (perf - anchor_ref_per_base[bi]).max(0.0);
            }
        }
        let inv = 1.0 / n_bases as f64;
        let mean_stars = s_sum * inv;
        let mean_destruction = d_sum * inv;
        let three_star_rate = p3_sum * inv;
        let breaker = breaker_sum * inv;
        let offense_score =
            25.0 * mean_stars + 20.0 * three_star_rate + 0.15 * mean_destruction + 18.0 * breaker;
        let desc = army.genome.descriptor(&catalog.stats);
        army_summaries.push(ArmyMatrixSummary {
            id: army.id.clone(),
            niche_key: army_niche_key(&desc),
            is_anchor: army.is_anchor,
            attacker_th: army.genome.th,
            mean_stars: round3(mean_stars),
            mean_destruction: round3(mean_destruction),
            three_star_rate: round3(three_star_rate),
            anchor_breaker_bonus: round3(breaker),
            offense_score: round3(offense_score),
        });
    }

    // Stage 4: Record compact ReplayTraces for notable matchups (for HTML spot-checker).
    let mut replays = Vec::new();
    if cfg.record_replays && cfg.max_replays > 0 {
        let mut picks: Vec<(usize, usize, String)> = Vec::new();
        let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
        let mut push_pick = |bi: usize, ai: usize, reason: String| {
            if picks.len() < cfg.max_replays && seen.insert((bi, ai)) {
                picks.push((bi, ai, reason));
            }
        };

        let best_bi = (0..n_bases)
            .max_by(|&a, &b| {
                base_summaries[a]
                    .defense_score
                    .total_cmp(&base_summaries[b].defense_score)
            })
            .unwrap_or(0);
        let best_ai = (0..n_armies)
            .max_by(|&a, &b| {
                army_summaries[a]
                    .offense_score
                    .total_cmp(&army_summaries[b].offense_score)
            })
            .unwrap_or(0);
        push_pick(best_bi, best_ai, "Champion Base vs Top Army".to_owned());

        let worst_counter_ai = (0..n_armies)
            .max_by(|&a, &b| {
                (cells[best_bi][a].stars, cells[best_bi][a].destruction)
                    .partial_cmp(&(cells[best_bi][b].stars, cells[best_bi][b].destruction))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(0);
        push_pick(
            best_bi,
            worst_counter_ai,
            "Champion Base vs Worst Counter".to_owned(),
        );

        if let Some(best_evo_ai) =
            (0..n_armies)
                .filter(|&ai| !armies[ai].is_anchor)
                .max_by(|&a, &b| {
                    army_summaries[a]
                        .offense_score
                        .total_cmp(&army_summaries[b].offense_score)
                })
        {
            push_pick(
                best_bi,
                best_evo_ai,
                "Champion Base vs Top Evolved Army".to_owned(),
            );
        }

        if has_anchors {
            if let Some((bi, ai)) = (0..n_bases)
                .flat_map(|bi| (0..n_armies).map(move |ai| (bi, ai)))
                .filter(|&(_, ai)| !armies[ai].is_anchor)
                .max_by(|&(b1, a1), &(b2, a2)| {
                    let u1 = (cells[b1][a1].stars + 0.01 * cells[b1][a1].destruction)
                        - anchor_ref_per_base[b1];
                    let u2 = (cells[b2][a2].stars + 0.01 * cells[b2][a2].destruction)
                        - anchor_ref_per_base[b2];
                    u1.total_cmp(&u2)
                })
            {
                push_pick(bi, ai, "Top Anchor-Breaker Upset".to_owned());
            }
        }

        for bi in 0..n_bases {
            push_pick(bi, best_ai, "Diverse Base Spot-Check".to_owned());
        }

        for (bi, ai, reason) in picks {
            let army_slot = hash_id(&armies[ai].id);
            let ei = rep_seeds[bi][ai];
            let eseed = cfg
                .seed
                .wrapping_add(700_003 + army_slot * 977 + ei as u64 * 53);
            let opts = make_battle_options(eseed);
            let (res, trace) = run_compiled_with_replay(
                &prepared_bases[bi].compiled_real,
                &chosen_plans[bi][ai],
                &opts,
                &armies[ai].id,
                &bases[bi].id,
            )
            .map_err(|e| format!("replay {} vs {}: {e:?}", bases[bi].id, armies[ai].id))?;
            let trace_val: serde_json::Value = serde_json::from_str(&trace.to_json())
                .map_err(|e| format!("replay trace parse: {e}"))?;
            replays.push(RecordedReplay {
                base_id: bases[bi].id.clone(),
                army_id: armies[ai].id.clone(),
                reason,
                stars: res.stars,
                destruction: round3(res.destruction as f64),
                trace: trace_val,
            });
        }
    }

    Ok(PayoffMatrixReport {
        seed: cfg.seed,
        eval_seeds: n_eval,
        scout_samples: n_scout,
        bases: base_summaries,
        armies: army_summaries,
        cells,
        heatmaps: base_heatmaps,
        replays,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use clash_layout::rules::BaseRules;
    use clash_plans::army_genome::ArmyRng;
    use clash_plans::meta_v2;

    use super::*;
    use crate::generator::{BaseDescriptor, GeneratorFamily};
    use crate::Rng64;

    #[test]
    fn payoff_matrix_is_bit_exact_across_thread_counts_and_records_replays() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Arc::new(
            Catalog::load(&root.join("data/generated/catalog.json")).expect("load catalog"),
        );
        let rules = BaseRules::load(&root.join("data/generated/base_rules.json")).expect("rules");

        let mut base_entries = Vec::new();
        for (i, family) in [GeneratorFamily::Procedural, GeneratorFamily::Diagonal]
            .into_iter()
            .enumerate()
        {
            let mut rng = Rng64::new(9001 + i as u64 * 17);
            let mut built = None;
            for _ in 0..20 {
                if let Ok(b) = family.sample(&rules, catalog.clone(), &mut rng, None, true) {
                    built = Some(b);
                    break;
                }
            }
            let built = built.expect("build base");
            let desc = BaseDescriptor::from_built(&built);
            base_entries.push(BaseEntry {
                id: format!("b{i}"),
                family: family.slug().to_owned(),
                cell_label: desc.cell_label,
                layout: built.admitted.layout().clone(),
            });
        }

        let specs = meta_v2::builds_for_th(17);
        let anchor_genome = ArmyGenome::from_meta_spec(specs[0]);
        let mut arng = ArmyRng::new(4242);
        let evolved_genome = ArmyGenome::random_th17(&catalog.stats, &mut arng, "evo-1");
        let army_entries = vec![
            ArmyEntry {
                id: specs[0].id(),
                is_anchor: true,
                genome: anchor_genome,
            },
            ArmyEntry {
                id: "evo-1".to_owned(),
                is_anchor: false,
                genome: evolved_genome,
            },
        ];

        let cfg1 = MatrixConfig {
            tactical_k: 2,
            scout_samples: 1,
            eval_seeds: 1,
            seed: 7777,
            threads: 1,
            record_replays: true,
            max_replays: 2,
        };
        let mut cfg4 = cfg1.clone();
        cfg4.threads = 4;

        let rep1 = evaluate_payoff_matrix(&base_entries, &army_entries, catalog.clone(), &cfg1)
            .expect("matrix 1t");
        let rep4 = evaluate_payoff_matrix(&base_entries, &army_entries, catalog, &cfg4)
            .expect("matrix 4t");

        let j1 = serde_json::to_string(&rep1).expect("ser 1");
        let j4 = serde_json::to_string(&rep4).expect("ser 4");
        assert_eq!(
            j1, j4,
            "payoff matrix must be bit-exact across thread counts"
        );
        assert_eq!(rep1.bases.len(), 2);
        assert_eq!(rep1.armies.len(), 2);
        assert_eq!(rep1.replays.len(), 2);
        assert!(rep1.replays[0].trace["frames"].as_array().is_some());
    }
}
