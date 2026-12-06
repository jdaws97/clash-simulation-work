//! True 24-Hour-Scout Red-Team Surgical Attacker & TH17 War + TH18/19 CWL Dip Minimax Scorer.
//!
//! Replaces the broken no-op `adversarial.rs` and diluted average-weighted scoring with:
//! 1. **Dual-Tier Roster**:
//!    - 8 diverse TH17 War counter-armies (RC Charge RR, RC Charge Dragons, Fireball Warden,
//!      Fireball Throwers, Totem Sky-Wagon Dragons, Thrower/Ruin Smash, Clone Blimp Hydra, QC LaLo)
//!    - 4 lethal TH18 / TH19 CWL Dip armies (dip RR, dip Dragons, dip Throwers, dip Fireball)
//! 2. **Real Surgical Plan Mutations (ZERO No-Op)**:
//!    Mutates ACTUAL `PlaybookPlan` fields (`angle` in radians, nested `when.delay`, `spread`
//!    on `main` waves) plus optional **Neural Attacker Entry Proposals** (`angle_rad`) from the
//!    RTX 4090 PyTorch policy!
//! 3. **Strict Visible-Only 24h Scouting (ZERO Oracle Leakage)**:
//!    Selects each army's best surgical plan on sampled hidden-info belief layouts
//!    (`clash_scoring::scouting::hidden_sample`), maximizing War 3-star utility.
//! 4. **True War/CWL Minimax + Anti-Dip + Deception Objective**:
//!    No `<5%` share cutoff, no average dilution — penalizes the worst-case TH17 counter,
//!    top-3 TH17 counters, TH18/19 dip 3-star & average stars, and rewards time-fails &
//!    hidden trap ambush effectiveness!
//! 5. **44x44 Spatial Traffic & Failure Heatmaps**:
//!    Exports normalized `ground_heat`, `air_heat`, `failure_heat` (3-star breakthrough paths),
//!    and `tome_expiry_heat` for both Rust trap surgery and RTX 4090 neural training!

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_engine::setup;
use clash_engine::telemetry::{run_compiled_with_telemetry, BattleTelemetry};
use clash_layout::model::Layout;
use clash_layout::tactical::TacticalMap;
use clash_plans::compile::Compiler;
use clash_plans::meta_v2::{self, MetaBuildSpec, MetaPoolMode};
use clash_plans::tactical::{synthesize_tactical_plans, TacticalSkillTier};
use clash_scoring::scouting::hidden_sample;

use crate::genome::VILLAGE;
use crate::traps::TrapTrafficHint;

pub const GRID_LEN: usize = (VILLAGE * VILLAGE) as usize; // 1936

/// Canonical deterministic seed for battle `(army_idx, eval_idx)` so dossier replays
/// reproduce the EXACT same battle evaluated in the scorecard.
#[inline]
pub fn eval_battle_seed(base_seed: u64, army_idx: usize, eval_idx: usize) -> u64 {
    base_seed.wrapping_add(90_001 + army_idx as u64 * 977 + eval_idx as u64 * 53)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArmyTier {
    Th17War,
    Th18Dip,
}

#[derive(Clone, Debug)]
pub struct RedTeamArmy {
    pub id: String,
    pub archetype: String,
    pub tier: ArmyTier,
    pub attacker_th: i64,
    pub build_json: Json,
}

/// Optional neural spatial proposal injected by the RTX 4090 Attacker Policy for a given army!
#[derive(Clone, Debug)]
pub struct NeuralAttackHint {
    pub army_id: String,
    /// Proposed main push entry angle in radians (`-PI..PI`)
    pub entry_angle_rad: f64,
    /// Optional tempo scale (`0.75..1.35`)
    pub tempo_scale: f64,
}

#[derive(Clone, Debug)]
pub struct RedTeamConfig {
    /// Number of tactical candidates per army synthesized by `TacticalMap` (`4..=8`)
    pub tactical_k: usize,
    /// Number of real surgical mutations applied to top tactical candidates (`0..=4`)
    pub surgical_variants: usize,
    /// Number of visible-only hidden-info belief samples used during 24h scouting (`1..=5`)
    pub scout_samples: usize,
    /// Number of real-base confirmation seeds per army (`1..=4`)
    pub eval_seeds: usize,
    /// Include TH18/19 CWL dip armies alongside TH17 War armies
    pub include_dips: bool,
    /// Number of TH17 War armies (up to 8)
    pub max_th17_armies: usize,
    /// Number of TH18/19 Dip armies (up to 4)
    pub max_dip_armies: usize,
    /// Compute hidden-trap deception delta (real base vs trap-stripped base)
    pub measure_deception: bool,
    /// Base seed for deterministic CRN/held-out evaluation
    pub seed: u64,
    /// Worker thread count
    pub threads: usize,
}

impl Default for RedTeamConfig {
    fn default() -> Self {
        Self {
            tactical_k: 4,
            surgical_variants: 2,
            scout_samples: 2,
            eval_seeds: 2,
            include_dips: true,
            max_th17_armies: 8,
            max_dip_armies: 4,
            measure_deception: false,
            seed: 2026_1205,
            threads: 14,
        }
    }
}

impl RedTeamConfig {
    pub fn fast(seed: u64, threads: usize) -> Self {
        Self {
            tactical_k: 4,
            surgical_variants: 1,
            scout_samples: 2,
            eval_seeds: 2,
            include_dips: true,
            max_th17_armies: 8,
            max_dip_armies: 5,
            measure_deception: false,
            seed,
            threads: threads.max(1),
        }
    }

    pub fn war_confirm(seed: u64, threads: usize) -> Self {
        Self {
            tactical_k: 6,
            surgical_variants: 3,
            scout_samples: 3,
            eval_seeds: 9,
            include_dips: true,
            max_th17_armies: 8,
            max_dip_armies: 5,
            measure_deception: true,
            seed,
            threads: threads.max(1),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ArmyEvalRow {
    pub army_id: String,
    pub archetype: String,
    pub tier: ArmyTier,
    pub three_star_rate: f64,
    pub one_star_or_less_rate: f64,
    pub avg_stars: f64,
    pub avg_destruction: f64,
    pub th_kill_rate: f64,
    pub timefail_rate: f64,
    pub avg_trap_damage: f64,
    pub chosen_plan_angle: f64,
    /// Representative `ei` index in `0..eval_seeds` matching this army's typical outcome
    pub rep_seed_idx: usize,
    pub chosen_plan: Json,
}

#[derive(Clone, Debug)]
pub struct WarCwlEval {
    pub th17_worst_3star: f64,
    pub th17_worst_army: String,
    pub th17_top3_3star: f64,
    pub th17_mean_3star: f64,
    pub th17_one_star_or_less: f64,
    pub th17_avg_stars: f64,
    pub th17_avg_destruction: f64,
    pub th17_th_surv: f64,
    pub th17_timefail_rate: f64,
    pub dip_mean_3star: f64,
    pub dip_worst_3star: f64,
    pub dip_one_star_or_less: f64,
    pub dip_avg_stars: f64,
    pub dip_avg_destruction: f64,
    pub dip_th_surv: f64,
    /// Stars saved by real hidden traps & Teslas vs a trap-stripped twin of the base (`>= 0` = good ambush!)
    pub deception_stars_saved: f64,
    pub deception_3star_prevented: f64,
    /// Composite TH17 War + TH18/19 CWL Dip Minimax Score (higher = stronger base!)
    pub composite_score: f64,
    /// Number of real-base evaluation seeds run per army (`total_battles = per_army.len() * eval_seeds`)
    pub eval_seeds: usize,
    /// Approximate 95% confidence interval half-width on TH17 War mean 3-star rate
    pub th17_3star_ci95: f64,
    /// Approximate 95% confidence interval half-width on TH18/19 Dip mean 3-star rate
    pub dip_3star_ci95: f64,
    pub per_army: Vec<ArmyEvalRow>,
    /// Per-building survival rate across all evaluated battles (`"tx,ty" -> 0.0..=1.0`)
    pub building_survival: BTreeMap<String, f64>,
    /// 8-sector compass vulnerability summary `(label, three_star_rate, avg_destruction, battles)`
    pub sector_vuln: Vec<(String, f64, f64, usize)>,
    /// 4x (44*44) normalized spatial heatmaps: `[ground, air, 3star_failure, tome_expiry]`
    pub ground_heat: Vec<f32>,
    pub air_heat: Vec<f32>,
    pub failure_heat: Vec<f32>,
    pub tome_expiry_heat: Vec<f32>,
    pub rc_charge_heat: Vec<f32>,
    pub healer_heat: Vec<f32>,
    pub wb_target_walls: Vec<(i32, i32)>,
}

impl WarCwlEval {
    pub fn to_trap_hint(&self) -> TrapTrafficHint {
        TrapTrafficHint {
            ground_heat: self.ground_heat.clone(),
            air_heat: self.air_heat.clone(),
        }
    }
}

/// Build the canonical late-2026 TH17 War + TH18/19 CWL Dip Red-Team army roster:
/// focused squarely on the actual dominant meta — **Throwers, Dragons, and Super Bowlers**
/// (with 1 TH17 Root Rider check and zero Root Rider / E-Drag / LaLo dip bloat).
pub fn build_redteam_roster(
    max_th17: usize,
    max_dip: usize,
    include_dips: bool,
) -> Vec<RedTeamArmy> {
    let mut roster = Vec::new();

    // Priority TH17 War meta: Throwers (3), Super Bowlers (1), Dragons/Hydra (3), Root Riders (1)
    let th17_priority = [
        "thrower-ruin-smash-17-1",
        "fireball-thrower-17-1",
        "super-bowler-torch-17-1",
        "thrower-smash-17-1",
        "totem-sky-wagon-dragons-17-1",
        "rc-charge-dragons-17-1",
        "clone-blimp-hydra-17-1",
        "rc-charge-root-rider-17-1",
    ];
    let th17_weighted = meta_v2::weighted_builds(17, MetaPoolMode::War);
    let mut picked_th17: Vec<&'static MetaBuildSpec> = Vec::new();
    for want_id in th17_priority {
        if picked_th17.len() >= max_th17 {
            break;
        }
        if let Some((spec, _)) = th17_weighted.iter().find(|(s, _)| s.id() == want_id) {
            picked_th17.push(*spec);
        }
    }
    for (spec, _) in &th17_weighted {
        if picked_th17.len() >= max_th17 {
            break;
        }
        if !picked_th17.iter().any(|p| p.id() == spec.id()) {
            picked_th17.push(*spec);
        }
    }
    for spec in picked_th17 {
        roster.push(RedTeamArmy {
            id: spec.id(),
            archetype: spec.archetype.slug().to_owned(),
            tier: ArmyTier::Th17War,
            attacker_th: 17,
            build_json: spec.to_build_json(),
        });
    }

    if include_dips && max_dip > 0 {
        // Real TH18/19 CWL Dip meta: Throwers (2), Super Bowlers (1), Dragons (2)
        let dip_priority = [
            "thrower-ruin-smash-18-1",
            "fireball-thrower-18-1",
            "super-bowler-torch-18-1",
            "totem-sky-wagon-dragons-18-1",
            "rc-charge-dragons-18-1",
        ];
        let th18_weighted = meta_v2::weighted_builds(18, MetaPoolMode::War);
        let mut picked_dip: Vec<&'static MetaBuildSpec> = Vec::new();
        for want_id in dip_priority {
            if picked_dip.len() >= max_dip {
                break;
            }
            if let Some((spec, _)) = th18_weighted.iter().find(|(s, _)| s.id() == want_id) {
                picked_dip.push(*spec);
            }
        }
        for (spec, _) in &th18_weighted {
            if picked_dip.len() >= max_dip {
                break;
            }
            if !picked_dip.iter().any(|p| p.id() == spec.id()) {
                picked_dip.push(*spec);
            }
        }
        for spec in picked_dip {
            roster.push(RedTeamArmy {
                id: spec.id(),
                archetype: spec.archetype.slug().to_owned(),
                tier: ArmyTier::Th18Dip,
                attacker_th: 18,
                build_json: spec.to_build_json(),
            });
        }
    }

    roster
}

fn obj_get<'a>(entries: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn obj_get_mut<'a>(entries: &'a mut [(String, Json)], key: &str) -> Option<&'a mut Json> {
    entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn obj_set(entries: &mut Vec<(String, Json)>, key: &str, val: Json) {
    if let Some((_, slot)) = entries.iter_mut().find(|(k, _)| k == key) {
        *slot = val;
    } else {
        entries.push((key.to_owned(), val));
    }
}

/// REAL Surgical Plan Mutator — modifies ACTUAL verified `PlaybookPlan` JSON fields!
/// - `angle_delta_rad`: shifts top-level `"angle"` (radians, wraps to `-PI..PI`)
/// - `tempo_scale`: scales nested `"when.delay"` (and `"when.t"`) on steps
/// - `spread_override`: widens or focuses `"spread"` on `"main"` deployment waves
pub fn mutate_plan_surgical(
    base_plan: &Json,
    angle_delta_rad: f64,
    tempo_scale: f64,
    spread_override: Option<f64>,
) -> Json {
    let mut plan = base_plan.clone();
    if let Json::Obj(ref mut map) = plan {
        if angle_delta_rad.abs() > 1e-6 {
            let cur = obj_get(map, "angle")
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(0.0);
            let mut next = cur + angle_delta_rad;
            while next > std::f64::consts::PI {
                next -= std::f64::consts::TAU;
            }
            while next < -std::f64::consts::PI {
                next += std::f64::consts::TAU;
            }
            obj_set(map, "angle", Json::Num(next));
        }
        if let Some(Json::Arr(ref mut steps)) = obj_get_mut(map, "steps") {
            for step in steps.iter_mut() {
                let Json::Obj(ref mut s_map) = step else {
                    continue;
                };
                if (tempo_scale - 1.0).abs() > 1e-6 {
                    if let Some(when_val) = obj_get_mut(s_map, "when") {
                        scale_when_delays(when_val, tempo_scale);
                    }
                }
                if let Some(sp) = spread_override {
                    let is_main_deploy = obj_get(s_map, "action").and_then(Json::opt_str)
                        == Some("deploy")
                        && obj_get(s_map, "group").and_then(Json::opt_str) == Some("main");
                    if is_main_deploy {
                        obj_set(s_map, "spread", Json::Num(sp));
                    }
                }
            }
        }
    }
    plan
}

fn scale_when_delays(when: &mut Json, scale: f64) {
    match when {
        Json::Obj(ref mut map) => {
            if let Some(Json::Num(d)) = obj_get_mut(map, "delay") {
                *d = (*d * scale).clamp(0.0, 90.0);
            }
            if let Some(Json::Num(t)) = obj_get_mut(map, "t") {
                if *t > 0.0 {
                    *t = (*t * scale).clamp(0.1, 140.0);
                }
            }
            if let Some(Json::Num(ev)) = obj_get_mut(map, "every") {
                *ev = (*ev * scale).clamp(2.5, 30.0);
            }
            if let Some(any) = obj_get_mut(map, "any") {
                scale_when_delays(any, scale);
            }
            if let Some(all) = obj_get_mut(map, "all") {
                scale_when_delays(all, scale);
            }
        }
        Json::Arr(ref mut arr) => {
            for item in arr.iter_mut() {
                scale_when_delays(item, scale);
            }
        }
        _ => {}
    }
}

fn plan_angle_rad(plan: &Json) -> f64 {
    plan.get("angle")
        .and_then(|v| match v {
            Json::Num(n) => Some(*n),
            _ => None,
        })
        .unwrap_or(0.0)
}

fn make_battle_options(seed: u64, attacker_th: i64) -> Json {
    Json::Obj(vec![
        ("seed".to_owned(), Json::Num(seed as f64)),
        ("town_hall".to_owned(), Json::Num(attacker_th as f64)),
        ("battle_mode".to_owned(), Json::Str("war".to_owned())),
    ])
}

fn strip_traps_and_teslas(layout_json: &Json) -> Json {
    let mut stripped = layout_json.clone();
    if let Json::Obj(ref mut map) = stripped {
        obj_set(map, "traps", Json::Arr(Vec::new()));
        if let Some(Json::Arr(ref mut bldgs)) = obj_get_mut(map, "buildings") {
            bldgs.retain(|b| b.get("key").and_then(Json::opt_str) != Some("tesla"));
        }
        map.retain(|(k, _)| k != "instance_ids");
    }
    stripped
}

/// Evaluate a TH17 layout against the full 24-Hour-Scout Red-Team Roster (both TH17 War
/// AND TH18/19 CWL Dips), returning true War/CWL minimax scores, per-army breakdown,
/// deception delta, and 44x44 spatial traffic & failure heatmaps!
pub fn evaluate_th17_war_cwl(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
    neural_hints: &[NeuralAttackHint],
) -> Result<WarCwlEval, String> {
    let layout_json = layout.to_json();
    let tmap = TacticalMap::analyze(layout, &catalog)?;
    let roster = build_redteam_roster(cfg.max_th17_armies, cfg.max_dip_armies, cfg.include_dips);
    if roster.is_empty() {
        return Err("empty red-team roster".to_owned());
    }

    // Pre-compile the REAL base ONCE for TH17 and ONCE for TH18 dips (massive speedup!)
    let opts_17 = make_battle_options(cfg.seed, 17);
    let compiled_real_17 = setup::compile_layout(&layout_json, &opts_17, Arc::clone(&catalog))
        .map_err(|e| format!("compile real base (TH17): {e:?}"))?;
    let compiled_real_18 = if cfg.include_dips {
        let opts_18 = make_battle_options(cfg.seed, 18);
        Some(
            setup::compile_layout(&layout_json, &opts_18, Arc::clone(&catalog))
                .map_err(|e| format!("compile real base (TH18 dip): {e:?}"))?,
        )
    } else {
        None
    };

    // Optional trap-stripped twin for measuring hidden-info Deception / Ambush Delta!
    let (compiled_notrap_17, compiled_notrap_18) = if cfg.measure_deception {
        let stripped = strip_traps_and_teslas(&layout_json);
        let c17 = setup::compile_layout(&stripped, &opts_17, Arc::clone(&catalog))
            .map_err(|e| format!("compile no-trap twin (TH17): {e:?}"))?;
        let c18 = if cfg.include_dips {
            let opts_18 = make_battle_options(cfg.seed, 18);
            Some(
                setup::compile_layout(&stripped, &opts_18, Arc::clone(&catalog))
                    .map_err(|e| format!("compile no-trap twin (TH18): {e:?}"))?,
            )
        } else {
            None
        };
        (Some(c17), c18)
    } else {
        (None, None)
    };

    // Pre-compile `scout_samples` visible-only hidden-info belief layouts (ZERO oracle leakage!)
    let n_scout = cfg.scout_samples.max(1);
    let mut scout_compiled_17 = Vec::with_capacity(n_scout);
    let mut scout_compiled_18 = Vec::with_capacity(n_scout);
    for s in 0..n_scout {
        let sample_seed = (cfg.seed.wrapping_add(1009 * (s as u64 + 1)) & 0x7FFF_FFFF) as i64;
        let vis_sample = hidden_sample(&layout_json, &catalog, sample_seed)?;
        let c17 = setup::compile_layout(&vis_sample, &opts_17, Arc::clone(&catalog))
            .map_err(|e| format!("compile visible belief sample {s}: {e:?}"))?;
        scout_compiled_17.push(c17);
        if cfg.include_dips {
            let opts_18 = make_battle_options(cfg.seed, 18);
            let c18 = setup::compile_layout(&vis_sample, &opts_18, Arc::clone(&catalog))
                .map_err(|e| format!("compile visible belief sample {s} (dip): {e:?}"))?;
            scout_compiled_18.push(c18);
        }
    }

    // Synthesize candidate plans + real surgical perturbations for every army on the visible TacticalMap
    let compiler = Compiler::load(Path::new("."), &catalog.stats)?;
    let mut army_candidates: Vec<(usize, Vec<Json>)> = Vec::with_capacity(roster.len());
    for (ai, army) in roster.iter().enumerate() {
        let cands = synthesize_tactical_plans(
            &compiler,
            &army.build_json,
            &tmap,
            TacticalSkillTier::WarPro,
            cfg.tactical_k.max(2),
        )?;
        let mut plans: Vec<Json> = cands.iter().map(|c| c.plan.clone()).collect();

        // Add REAL surgical perturbations around the top tactical candidate!
        if !plans.is_empty() && cfg.surgical_variants > 0 {
            let top0 = plans[0].clone();
            let mutations: [(f64, f64, Option<f64>); 4] = [
                (0.24, 0.88, Some(2.4)),  // sharper +14 deg flank punch, tighter spread
                (-0.24, 1.15, Some(4.2)), // -14 deg flank, patient funnel, wide sweep
                (0.45, 1.0, Some(3.0)),   // +26 deg side shift
                (-0.45, 0.92, None),      // -26 deg side shift
            ];
            for &(ang, tempo, spread) in mutations.iter().take(cfg.surgical_variants) {
                plans.push(mutate_plan_surgical(&top0, ang, tempo, spread));
            }
        }

        // Inject Neural Attacker spatial entry proposal from RTX 4090 policy if supplied!
        if let Some(hint) = neural_hints.iter().find(|h| h.army_id == army.id) {
            if let Some(base_p) = plans.first() {
                let delta = hint.entry_angle_rad - plan_angle_rad(base_p);
                plans.push(mutate_plan_surgical(
                    base_p,
                    delta,
                    hint.tempo_scale.clamp(0.75, 1.35),
                    None,
                ));
            }
        }
        army_candidates.push((ai, plans));
    }

    // Parallel worker execution across all armies (using std::thread::scope — zero external crates!)
    let worker_count = cfg.threads.clamp(1, roster.len().max(1));
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let results_mutex: std::sync::Mutex<
        Vec<(usize, ArmyEvalRow, BattleTelemetry, Vec<f64>, f64, f64)>,
    > = std::sync::Mutex::new(Vec::with_capacity(roster.len()));

    let roster_ref = &roster;
    let cands_ref = &army_candidates;
    let sc17_ref = &scout_compiled_17;
    let sc18_ref = &scout_compiled_18;
    let real17_ref = &compiled_real_17;
    let real18_ref = compiled_real_18.as_ref();
    let nt17_ref = compiled_notrap_17.as_ref();
    let nt18_ref = compiled_notrap_18.as_ref();

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                let ai = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if ai >= roster_ref.len() {
                    break;
                }
                let army = &roster_ref[ai];
                let plans = &cands_ref[ai].1;
                let scout_layouts = if army.tier == ArmyTier::Th18Dip && !sc18_ref.is_empty() {
                    sc18_ref
                } else {
                    sc17_ref
                };

                // Stage 1: Visible-Only 24h Scouting — pick plan with highest War 3★ utility
                let mut best_pi = 0usize;
                let mut best_util = f64::NEG_INFINITY;
                for (pi, plan) in plans.iter().enumerate() {
                    let mut p3 = 0.0;
                    let mut stars_sum = 0.0;
                    let mut dest_sum = 0.0;
                    for (si, sl) in scout_layouts.iter().enumerate() {
                        let sseed = cfg
                            .seed
                            .wrapping_add(ai as u64 * 131 + pi as u64 * 31 + si as u64 * 7);
                        let opts = make_battle_options(sseed, army.attacker_th);
                        if let Ok(mut b) = setup::build_compiled(sl, plan, &opts) {
                            let res = b.run();
                            if res.stars >= 3 {
                                p3 += 1.0;
                            }
                            stars_sum += res.stars as f64;
                            dest_sum += res.destruction as f64;
                        }
                    }
                    let n = scout_layouts.len() as f64;
                    let util = (p3 / n) * 100.0 + (stars_sum / n) * 10.0 + (dest_sum / n) * 0.05;
                    if util > best_util {
                        best_util = util;
                        best_pi = pi;
                    }
                }
                let chosen_plan = plans[best_pi].clone();

                // Stage 2: Evaluate winning 24h-scout plan on the REAL base with telemetry!
                let real_compiled = if army.tier == ArmyTier::Th18Dip {
                    real18_ref.unwrap_or(real17_ref)
                } else {
                    real17_ref
                };
                let n_eval = cfg.eval_seeds.max(1);
                let mut stars_sum = 0.0;
                let mut p3_sum = 0.0;
                let mut le1_sum = 0.0;
                let mut dest_sum = 0.0;
                let mut th_kill_sum = 0.0;
                let mut tf_sum = 0.0;
                let mut trap_dmg_sum = 0.0;
                let mut merged_tel = BattleTelemetry::new();
                let mut fail_heat = vec![0.0_f64; GRID_LEN];
                let mut per_seed_outcomes: Vec<(usize, usize, f64)> = Vec::with_capacity(n_eval);

                for ei in 0..n_eval {
                    let eseed = eval_battle_seed(cfg.seed, ai, ei);
                    let opts = make_battle_options(eseed, army.attacker_th);
                    if let Ok((res, tel)) =
                        run_compiled_with_telemetry(real_compiled, &chosen_plan, &opts)
                    {
                        if res.stars >= 3 {
                            p3_sum += 1.0;
                            // Credit 3-star breakthrough tiles into failure_heat!
                            for (idx, slot) in fail_heat.iter_mut().enumerate().take(GRID_LEN) {
                                let g = tel.ground_core_heat.get(idx).copied().unwrap_or(0.0)
                                    + tel.rc_charge_heat.get(idx).copied().unwrap_or(0.0);
                                let a = tel.dragon_air_heat.get(idx).copied().unwrap_or(0.0)
                                    + tel.blimp_flight_heat.get(idx).copied().unwrap_or(0.0);
                                *slot += g + a;
                            }
                        }
                        if res.stars <= 1 {
                            le1_sum += 1.0;
                        }
                        stars_sum += res.stars as f64;
                        dest_sum += res.destruction as f64;
                        per_seed_outcomes.push((ei, res.stars, res.destruction as f64));
                        if res.th_destroyed {
                            th_kill_sum += 1.0;
                        }
                        if res.stars < 3 && res.time >= 179.0 {
                            tf_sum += 1.0;
                        }
                        trap_dmg_sum += tel.total_trap_damage;
                        merged_tel.merge_from(&tel);
                    }
                }

                // Stage 3: Optional Trap-Ambush Deception Delta (same plan vs trap-stripped twin!)
                let mut notrap_stars = 0.0;
                let mut notrap_p3 = 0.0;
                if cfg.measure_deception {
                    let nt_compiled = if army.tier == ArmyTier::Th18Dip {
                        nt18_ref.or(nt17_ref)
                    } else {
                        nt17_ref
                    };
                    if let Some(nt) = nt_compiled {
                        let n_dec = n_eval.min(3);
                        for ei in 0..n_dec {
                            let eseed = eval_battle_seed(cfg.seed, ai, ei);
                            let opts = make_battle_options(eseed, army.attacker_th);
                            if let Ok(mut b) = setup::build_compiled(nt, &chosen_plan, &opts) {
                                let r = b.run();
                                notrap_stars += r.stars as f64;
                                if r.stars >= 3 {
                                    notrap_p3 += 1.0;
                                }
                            }
                        }
                        notrap_stars /= n_dec as f64;
                        notrap_p3 /= n_dec as f64;
                    }
                }

                let nf = n_eval as f64;
                let avg_stars = stars_sum / nf;
                let avg_dest = dest_sum / nf;
                let want_3star = (p3_sum / nf) >= 0.5;
                let rep_seed_idx = per_seed_outcomes
                    .iter()
                    .min_by(|a, b| {
                        let a_match = (a.1 >= 3) == want_3star;
                        let b_match = (b.1 >= 3) == want_3star;
                        b_match.cmp(&a_match).then_with(|| {
                            let da = (a.1 as f64 - avg_stars).abs() * 25.0 + (a.2 - avg_dest).abs();
                            let db = (b.1 as f64 - avg_stars).abs() * 25.0 + (b.2 - avg_dest).abs();
                            da.total_cmp(&db)
                        })
                    })
                    .map(|x| x.0)
                    .unwrap_or(0);
                let row = ArmyEvalRow {
                    army_id: army.id.clone(),
                    archetype: army.archetype.clone(),
                    tier: army.tier,
                    three_star_rate: p3_sum / nf,
                    one_star_or_less_rate: le1_sum / nf,
                    avg_stars,
                    avg_destruction: avg_dest,
                    th_kill_rate: th_kill_sum / nf,
                    timefail_rate: tf_sum / nf,
                    avg_trap_damage: trap_dmg_sum / nf,
                    chosen_plan_angle: plan_angle_rad(&chosen_plan),
                    rep_seed_idx,
                    chosen_plan,
                };
                let dec_stars = if cfg.measure_deception {
                    (notrap_stars - row.avg_stars).max(0.0)
                } else {
                    0.0
                };
                let dec_p3 = if cfg.measure_deception {
                    (notrap_p3 - row.three_star_rate).max(0.0)
                } else {
                    0.0
                };

                results_mutex
                    .lock()
                    .unwrap()
                    .push((ai, row, merged_tel, fail_heat, dec_stars, dec_p3));
            });
        }
    });

    let mut raw = results_mutex.into_inner().unwrap();
    raw.sort_by_key(|(ai, _, _, _, _, _)| *ai);

    let mut per_army = Vec::with_capacity(raw.len());
    let mut ground_acc = vec![0.0_f64; GRID_LEN];
    let mut air_acc = vec![0.0_f64; GRID_LEN];
    let mut fail_acc = vec![0.0_f64; GRID_LEN];
    let mut tome_acc = vec![0.0_f64; GRID_LEN];
    let mut rc_acc = vec![0.0_f64; GRID_LEN];
    let mut healer_acc = vec![0.0_f64; GRID_LEN];
    let mut wb_walls_acc: Vec<(i32, i32)> = Vec::new();
    let mut bldg_surv_acc: BTreeMap<(i32, i32), (u32, u32)> = BTreeMap::new();
    let mut dec_stars_sum = 0.0;
    let mut dec_p3_sum = 0.0;

    for (_, row, tel, fh, ds, dp3) in raw {
        for i in 0..GRID_LEN {
            let rc_v = tel.rc_charge_heat.get(i).copied().unwrap_or(0.0);
            let h_v = tel.healer_heat.get(i).copied().unwrap_or(0.0);
            ground_acc[i] += tel.ground_core_heat.get(i).copied().unwrap_or(0.0) + rc_v;
            air_acc[i] += tel.dragon_air_heat.get(i).copied().unwrap_or(0.0)
                + tel.blimp_flight_heat.get(i).copied().unwrap_or(0.0)
                + h_v * 0.5;
            fail_acc[i] += fh[i];
            tome_acc[i] += tel.tome_expiry_heat.get(i).copied().unwrap_or(0.0);
            rc_acc[i] += rc_v;
            healer_acc[i] += h_v;
        }
        for &wpos in &tel.wb_target_walls {
            if !wb_walls_acc.contains(&wpos) && wb_walls_acc.len() < 40 {
                wb_walls_acc.push(wpos);
            }
        }
        for &(pos, alive, total) in &tel.building_survival_counts {
            let entry = bldg_surv_acc.entry(pos).or_insert((0, 0));
            entry.0 += alive;
            entry.1 += total;
        }
        dec_stars_sum += ds;
        dec_p3_sum += dp3;
        per_army.push(row);
    }
    let building_survival: BTreeMap<String, f64> = bldg_surv_acc
        .into_iter()
        .filter(|(_, (_, tot))| *tot > 0)
        .map(|((tx, ty), (alive, tot))| (format!("{tx},{ty}"), alive as f64 / tot as f64))
        .collect();

    // 8-sector compass vulnerability summary from actual army attack angles
    const SECTORS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let mut sec_p3 = [0.0_f64; 8];
    let mut sec_dest = [0.0_f64; 8];
    let mut sec_cnt = [0usize; 8];
    let eval_seeds = cfg.eval_seeds.max(1);
    for row in &per_army {
        // Angle convention: 0 = East (+x), +PI/2 = South (+y), -PI/2 = North (-y)
        let shifted =
            (row.chosen_plan_angle + std::f64::consts::FRAC_PI_2).rem_euclid(std::f64::consts::TAU);
        let idx = ((shifted / (std::f64::consts::TAU / 8.0)).round() as usize) % 8;
        sec_p3[idx] += row.three_star_rate;
        sec_dest[idx] += row.avg_destruction;
        sec_cnt[idx] += 1;
    }
    let sector_vuln: Vec<(String, f64, f64, usize)> = (0..8)
        .map(|i| {
            if sec_cnt[i] > 0 {
                let c = sec_cnt[i] as f64;
                (
                    SECTORS[i].to_owned(),
                    sec_p3[i] / c,
                    sec_dest[i] / c,
                    sec_cnt[i] * eval_seeds,
                )
            } else {
                (SECTORS[i].to_owned(), 0.0, 0.0, 0)
            }
        })
        .collect();

    let n_total = per_army.len().max(1) as f64;
    let deception_stars_saved = dec_stars_sum / n_total;
    let deception_3star_prevented = dec_p3_sum / n_total;

    // Aggregate TH17 War Minimax Metrics
    let th17_rows: Vec<&ArmyEvalRow> = per_army
        .iter()
        .filter(|r| r.tier == ArmyTier::Th17War)
        .collect();
    let dip_rows: Vec<&ArmyEvalRow> = per_army
        .iter()
        .filter(|r| r.tier == ArmyTier::Th18Dip)
        .collect();

    let mut th17_p3s: Vec<(f64, &str)> = th17_rows
        .iter()
        .map(|r| (r.three_star_rate, r.army_id.as_str()))
        .collect();
    th17_p3s.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (th17_worst_3star, th17_worst_army) = th17_p3s
        .first()
        .map(|&(r, id)| (r, id.to_owned()))
        .unwrap_or((0.0, String::new()));
    let top3_n = th17_p3s.len().clamp(1, 3);
    let th17_top3_3star =
        th17_p3s.iter().take(top3_n).map(|&(r, _)| r).sum::<f64>() / top3_n as f64;

    let th17_n = th17_rows.len().max(1) as f64;
    let th17_mean_3star = th17_rows.iter().map(|r| r.three_star_rate).sum::<f64>() / th17_n;
    let th17_one_star_or_less = th17_rows
        .iter()
        .map(|r| r.one_star_or_less_rate)
        .sum::<f64>()
        / th17_n;
    let th17_avg_stars = th17_rows.iter().map(|r| r.avg_stars).sum::<f64>() / th17_n;
    let th17_avg_destruction = th17_rows.iter().map(|r| r.avg_destruction).sum::<f64>() / th17_n;
    let th17_th_surv = 1.0 - (th17_rows.iter().map(|r| r.th_kill_rate).sum::<f64>() / th17_n);
    let th17_timefail_rate = th17_rows.iter().map(|r| r.timefail_rate).sum::<f64>() / th17_n;

    let (
        dip_mean_3star,
        dip_worst_3star,
        dip_one_star_or_less,
        dip_avg_stars,
        dip_avg_destruction,
        dip_th_surv,
    ) = if dip_rows.is_empty() {
        (
            th17_mean_3star,
            th17_worst_3star,
            th17_one_star_or_less,
            th17_avg_stars,
            th17_avg_destruction,
            th17_th_surv,
        )
    } else {
        let dn = dip_rows.len() as f64;
        let dm3 = dip_rows.iter().map(|r| r.three_star_rate).sum::<f64>() / dn;
        let dw3 = dip_rows
            .iter()
            .map(|r| r.three_star_rate)
            .fold(0.0_f64, f64::max);
        let dle1 = dip_rows
            .iter()
            .map(|r| r.one_star_or_less_rate)
            .sum::<f64>()
            / dn;
        let das = dip_rows.iter().map(|r| r.avg_stars).sum::<f64>() / dn;
        let dad = dip_rows.iter().map(|r| r.avg_destruction).sum::<f64>() / dn;
        let dts = 1.0 - (dip_rows.iter().map(|r| r.th_kill_rate).sum::<f64>() / dn);
        (dm3, dw3, dle1, das, dad, dts)
    };

    // TRUE WAR/CWL MINIMAX + ANTI-DIP + DECEPTION COMPOSITE SCORE
    let composite_score = 100.0 * (1.0 - th17_worst_3star)
        + 90.0 * (1.0 - th17_top3_3star)
        + 50.0 * (1.0 - th17_mean_3star)
        + 30.0 * (3.0 - th17_avg_stars)
        + 60.0 * (1.0 - dip_mean_3star)
        + 35.0 * (3.0 - dip_avg_stars)
        + 25.0 * th17_timefail_rate
        + 25.0 * deception_3star_prevented
        + 15.0 * deception_stars_saved
        - 0.15 * (0.65 * th17_avg_destruction + 0.35 * dip_avg_destruction);

    let th17_total_b = (th17_rows.len().max(1) * eval_seeds) as f64;
    let dip_total_b = (dip_rows.len().max(1) * eval_seeds) as f64;
    let th17_3star_ci95 = 1.96 * (th17_mean_3star * (1.0 - th17_mean_3star) / th17_total_b).sqrt();
    let dip_3star_ci95 = 1.96 * (dip_mean_3star * (1.0 - dip_mean_3star) / dip_total_b).sqrt();

    let norm_grid = |acc: Vec<f64>| -> Vec<f32> {
        let max_v = acc.iter().copied().fold(0.0_f64, f64::max).max(1e-6);
        acc.into_iter().map(|v| (v / max_v) as f32).collect()
    };

    Ok(WarCwlEval {
        th17_worst_3star,
        th17_worst_army,
        th17_top3_3star,
        th17_mean_3star,
        th17_one_star_or_less,
        th17_avg_stars,
        th17_avg_destruction,
        th17_th_surv,
        th17_timefail_rate,
        dip_mean_3star,
        dip_worst_3star,
        dip_one_star_or_less,
        dip_avg_stars,
        dip_avg_destruction,
        dip_th_surv,
        deception_stars_saved,
        deception_3star_prevented,
        composite_score,
        eval_seeds,
        th17_3star_ci95,
        dip_3star_ci95,
        per_army,
        building_survival,
        sector_vuln,
        ground_heat: norm_grid(ground_acc),
        air_heat: norm_grid(air_acc),
        failure_heat: norm_grid(fail_acc),
        tome_expiry_heat: norm_grid(tome_acc),
        rc_charge_heat: norm_grid(rc_acc),
        healer_heat: norm_grid(healer_acc),
        wb_target_walls: wb_walls_acc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surgical_mutator_actually_mutates_real_playbook_fields() {
        let when = Json::Obj(vec![
            ("after".into(), Json::Str("opener".into())),
            ("delay".into(), Json::Num(5.0)),
        ]);
        let step = Json::Obj(vec![
            ("action".into(), Json::Str("deploy".into())),
            ("group".into(), Json::Str("main".into())),
            ("spread".into(), Json::Num(3.0)),
            ("when".into(), when),
        ]);
        let base = Json::Obj(vec![
            ("angle".into(), Json::Num(0.5)),
            ("steps".into(), Json::Arr(vec![step])),
        ]);

        let mutated = mutate_plan_surgical(&base, 0.25, 1.2, Some(4.5));
        assert_ne!(base, mutated, "surgical mutation must NEVER be a no-op!");
        assert!((plan_angle_rad(&mutated) - 0.75).abs() < 1e-9);
        let step0 = &mutated.at("steps").arr()[0];
        assert!((step0.at("spread").f64() - 4.5).abs() < 1e-9);
        assert!((step0.at("when").at("delay").f64() - 6.0).abs() < 1e-9);
    }
}
