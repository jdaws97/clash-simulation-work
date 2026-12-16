//! Visible scouting on sampled hidden layouts, then locked-plan evaluation.
//! TH19 uses upgraded traditional TH18 compositions, without squad abilities.
//! Rates are outcomes against these policies, not estimates of live hold rates.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;
use clash_engine::setup;
use clash_engine::telemetry::BattleTelemetry;
use clash_layout::model::Layout;
use clash_layout::tactical::TacticalMap;
use clash_plans::compile::Compiler;
use clash_plans::meta_v2;
use clash_plans::tactical::{synthesize_tactical_plans, TacticalSkillTier};
use clash_scoring::scoring::defender_trophies;
use clash_scoring::scouting::hidden_sample;

use crate::genome::VILLAGE;
mod air_route;
mod probes;
pub use probes::{evaluate_air_probes, evaluate_air_routes, evaluate_th17_probes};

pub const GRID_LEN: usize = (VILLAGE * VILLAGE) as usize; // 1936

/// Archetype-paired CRN battle seed so TH17/TH18/TH19 variants of the same strategy
/// share identical battle RNG (eliminating non-monotonic RNG noise) AND dossier replays match!
#[inline]
pub fn eval_battle_seed_for_army(base_seed: u64, army_id: &str, eval_idx: usize) -> u64 {
    let slot = archetype_seed_slot(army_id);
    base_seed.wrapping_add(90_001 + slot * 977 + eval_idx as u64 * 53)
}

#[inline]
fn archetype_seed_slot(army_id: &str) -> u64 {
    // Strip the `-17-`, `-18-`, `-19-` TH suffix so TH17/18/19 variants of the same
    // strategy (e.g. `rc-charge-dragons`) share identical scout & battle RNG (true CRN!).
    let stem = army_id
        .split("-17-")
        .next()
        .unwrap_or(army_id)
        .split("-18-")
        .next()
        .unwrap_or(army_id)
        .split("-19-")
        .next()
        .unwrap_or(army_id);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in stem.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h % 10_000
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArmyTier {
    Th17War,
    Th18Dip,
    Th19Dip,
}

impl ArmyTier {
    #[inline]
    pub fn is_dip(self) -> bool {
        matches!(self, Self::Th18Dip | Self::Th19Dip)
    }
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
    pub ranked: bool,
    /// Number of tactical candidates per army synthesized by `TacticalMap` (`4..=8`)
    pub tactical_k: usize,
    /// Number of real surgical mutations applied to top tactical candidates (`0..=4`)
    pub surgical_variants: usize,
    /// Number of visible-only hidden-info belief samples used during 24h scouting (`1..=5`)
    pub scout_samples: usize,
    /// Number of confirmation seeds per army
    pub eval_seeds: usize,
    /// Include TH18/19 CWL dip armies alongside TH17 War armies
    pub include_dips: bool,
    /// Number of TH17 War armies (up to 13)
    pub max_th17_armies: usize,
    /// Combined TH18 and TH19 army budget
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
            ranked: false,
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
            ranked: false,
            tactical_k: 4,
            surgical_variants: 1,
            scout_samples: 2,
            eval_seeds: 2,
            include_dips: true,
            max_th17_armies: 8,
            max_dip_armies: 8,
            measure_deception: false,
            seed,
            threads: threads.max(1),
        }
    }

    pub fn war_confirm(seed: u64, threads: usize) -> Self {
        Self {
            ranked: false,
            tactical_k: 6,
            surgical_variants: 3,
            scout_samples: 3,
            eval_seeds: 9,
            include_dips: true,
            max_th17_armies: 13,
            max_dip_armies: 8,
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
    pub avg_time: f64,
    /// Seconds remaining, conditional on a successful clear.
    pub clear_margin: f64,
    pub avg_units_left: f64,
    pub avg_trap_damage: f64,
    pub defense: clash_engine::telemetry::DefenseStats,
    pub chosen_plan_angle: f64,
    /// Representative `ei` index in `0..eval_seeds` matching this army's typical outcome
    pub rep_seed_idx: usize,
    pub chosen_plan: Json,
    pub defender_trophies: f64,
    pub unused_spells: f64,
    pub undeployed_units: f64,
    pub housing: Json,
    /// Actual deployments in the locked battles, only retained in probe mode.
    pub traces: Vec<Json>,
}

#[derive(Clone, Debug)]
pub struct WarCwlEval {
    pub ranked: bool,
    pub defender_trophies: f64,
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
    pub per_army: Vec<ArmyEvalRow>,
    /// Per-building survival rate across all evaluated battles (`"tx,ty" -> 0.0..=1.0`)
    pub building_survival: BTreeMap<String, f64>,
    /// 8-sector compass vulnerability summary `(label, three_star_rate, avg_destruction, battles)`
    pub sector_vuln: Vec<(String, f64, f64, usize)>,
    /// 4x (44*44) normalized spatial heatmaps: `[ground, air, 3star_failure, tome_expiry]`
    pub ground_heat: Vec<f32>,
    pub air_heat: Vec<f32>,
    pub totem_air_heat: Vec<f32>,
    pub failure_heat: Vec<f32>,
    pub tome_expiry_heat: Vec<f32>,
    pub rc_charge_heat: Vec<f32>,
    pub healer_heat: Vec<f32>,
    pub wb_target_walls: Vec<(i32, i32)>,
}

/// Each tier receives the same family priority. Compile the TH19 inventory
/// before planning so the compiler validates capacities, levels and spells.
pub fn build_redteam_roster(
    max_th17: usize,
    max_dip: usize,
    include_dips: bool,
    has_th19_overlay: bool,
) -> Vec<RedTeamArmy> {
    let mut out = Vec::new();
    let n19 = if has_th19_overlay { max_dip / 2 } else { 0 };
    for (th, tier, count) in [
        (17, ArmyTier::Th17War, max_th17),
        (18, ArmyTier::Th18Dip, max_dip - n19),
        (19, ArmyTier::Th19Dip, n19),
    ] {
        if !include_dips && tier.is_dip() {
            continue;
        }
        let families = [
            "totem-sky-wagon-dragons",
            "rc-charge-dragons",
            if th == 17 {
                "zap-totem-dragons"
            } else {
                "meteor-golem-smash"
            },
            "thrower-ruin-smash",
            "fireball-thrower",
            "super-bowler-torch",
            "rc-charge-root-rider",
            "clone-blimp-hydra",
            if th == 17 {
                "super-yeti-smash"
            } else {
                "electro-dragon"
            },
            if th == 17 {
                "electro-dragon"
            } else {
                "zap-totem-dragons"
            },
            if th == 17 {
                "queen-charge-lalo"
            } else {
                "super-yeti-smash"
            },
            "fireball-warden",
            "thrower-smash",
        ];
        for family in families.into_iter().take(count) {
            let Some(spec) = meta_v2::by_id(&format!("{family}-{}-1", th.min(18))) else {
                continue;
            };
            let mut build = spec.to_build_json();
            if th == 19 {
                let Json::Obj(map) = &mut build else {
                    unreachable!()
                };
                obj_set(map, "th", Json::Num(19.0));
                obj_set(map, "name", Json::Str(spec.name.replace("TH18", "TH19")));
                if let Some(Json::Obj(cc)) = obj_get_mut(map, "cc") {
                    let is_air_family = family.contains("dragon")
                        || family.contains("hydra")
                        || family.contains("lalo");
                    let filler = if is_air_family { "Balloon" } else { "Giant" };
                    let count = obj_get(cc, filler).and_then(Json::opt_f64).unwrap_or(0.0);
                    obj_set(cc, filler, Json::Num(count + 1.0));
                }
            }
            out.push(RedTeamArmy {
                id: format!("{family}-{th}-1"),
                archetype: spec.archetype.slug().to_owned(),
                tier,
                attacker_th: th,
                build_json: build,
            });
        }
    }
    out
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

fn make_battle_options(seed: u64, ranked: bool) -> Json {
    Json::Obj(vec![
        ("seed".to_owned(), Json::Num(seed as f64)),
        ("town_hall".to_owned(), Json::Num(17.0)),
        (
            "battle_mode".to_owned(),
            Json::Str(if ranked { "ranked" } else { "war" }.to_owned()),
        ),
    ])
}

fn strip_traps_and_teslas(layout_json: &Json) -> Json {
    let mut stripped = layout_json.clone();
    if let Json::Obj(ref mut map) = stripped {
        if let Some(Json::Arr(traps)) = obj_get_mut(map, "traps") {
            traps.retain(|t| t.get("key").and_then(Json::opt_str) == Some("giga"));
        }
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
    let has_th19 = catalog.stats.max_level("Dragon", 19) > catalog.stats.max_level("Dragon", 18);
    let roster = build_redteam_roster(
        cfg.max_th17_armies,
        cfg.max_dip_armies,
        cfg.include_dips,
        has_th19,
    );
    evaluate_roster(layout, catalog, cfg, neural_hints, &roster, false)
}

/// Equal coverage per attacking TH. Keep variants separate until reporting.
pub fn evaluate_focus(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
) -> Result<WarCwlEval, String> {
    if catalog.stats.max_level("Dragon", 19) <= catalog.stats.max_level("Dragon", 18) {
        return Err("focus requires the TH19 offense overlay".into());
    }
    let families = [
        "totem-sky-wagon-dragons",
        "rc-charge-dragons",
        "thrower-ruin-smash",
        "fireball-thrower",
        "rc-charge-root-rider",
        "thrower-smash",
        "clone-blimp-hydra",
        "electro-dragon",
    ];
    let mut roster = build_redteam_roster(13, 26, true, true);
    let count = if cfg.eval_seeds > 2 {
        families.len()
    } else {
        5
    };
    roster.retain(|a| {
        families[..count]
            .iter()
            .any(|family| a.id == format!("{family}-{}-1", a.attacker_th))
    });
    if roster.len() != count * 3 {
        return Err(format!(
            "incomplete focus roster: {:?}",
            roster.iter().map(|a| &a.id).collect::<Vec<_>>()
        ));
    }
    evaluate_roster(layout, catalog, cfg, &[], &roster, false)
}

// All candidates for an army share the same number of scout samples.
#[derive(Default)]
struct ScoutResults {
    triples: f64,
    stars: f64,
    damage: f64,
    clear_margin: f64,
    trophies: f64,
}

impl ScoutResults {
    fn record(&mut self, stars: usize, damage: f64, seconds: f64) {
        self.trophies += defender_trophies(stars as i64, damage) as f64;
        self.stars += stars as f64;
        self.damage += damage;
        if stars == 3 {
            self.triples += 1.0;
            self.clear_margin += (180.0 - seconds).max(0.0) / 180.0;
        }
    }

    fn utility(&self, ranked: bool) -> [f64; 4] {
        if ranked {
            [-self.trophies, self.triples, self.stars, self.damage]
        } else {
            [self.triples, self.stars, self.damage, self.clear_margin]
        }
    }
}

// Compare actual visible inputs, including order, IDs, levels and banner assignments.
// A Weak prevents address reuse without permanently retaining a campaign's catalog.
#[derive(PartialEq, Debug)]
struct ScoutKey {
    visible: Layout,
    seed: u64,
    ranked: bool,
    tactical_k: usize,
    variants: usize,
    samples: usize,
    roster: Vec<(String, i64, String)>,
}

impl ScoutKey {
    fn new(layout: &Layout, cfg: &RedTeamConfig, roster: &[RedTeamArmy]) -> Self {
        let mut visible = layout.clone();
        visible.name.clear();
        visible.notes.clear();
        visible.setup.cc_troops.clear();
        visible.buildings.retain(|b| b.key != "tesla");
        visible.traps.retain(|t| t.key == "giga");
        visible
            .setup
            .levels
            .retain(|k, _| k != "tesla" && (!k.starts_with("trap:") || k == "trap:giga"));
        Self {
            visible,
            seed: cfg.seed,
            ranked: cfg.ranked,
            tactical_k: cfg.tactical_k,
            variants: cfg.surgical_variants,
            samples: cfg.scout_samples.max(1),
            roster: roster
                .iter()
                .map(|a| {
                    (
                        a.id.clone(),
                        a.attacker_th,
                        clash_data::wire::encode(&a.build_json),
                    )
                })
                .collect(),
        }
    }
}

type CachedScoutPlans = Arc<Vec<(Json, Json)>>;
type PlanCache = std::collections::VecDeque<(std::sync::Weak<Catalog>, ScoutKey, CachedScoutPlans)>;

fn plan_cache() -> std::sync::MutexGuard<'static, PlanCache> {
    static CACHE: std::sync::Mutex<PlanCache> = std::sync::Mutex::new(PlanCache::new());
    CACHE.lock().expect("scout cache poisoned")
}

fn cached_plans(catalog: &Arc<Catalog>, key: &ScoutKey) -> Option<CachedScoutPlans> {
    let owner = Arc::downgrade(catalog);
    plan_cache()
        .iter()
        .rev()
        .find(|(c, k, _)| c.ptr_eq(&owner) && k == key)
        .map(|(_, _, v)| Arc::clone(v))
}

fn remember_plans(catalog: &Arc<Catalog>, key: ScoutKey, value: CachedScoutPlans) {
    let mut cache = plan_cache();
    cache.retain(|(c, _, _)| c.strong_count() > 0);
    if cache.len() >= 64 {
        cache.pop_front();
    }
    cache.push_back((Arc::downgrade(catalog), key, value));
}

fn evaluate_roster(
    layout: &Layout,
    catalog: Arc<Catalog>,
    cfg: &RedTeamConfig,
    neural_hints: &[NeuralAttackHint],
    roster: &[RedTeamArmy],
    trace: bool,
) -> Result<WarCwlEval, String> {
    if layout.town_hall != 17 {
        return Err("TH17 evaluator requires a TH17 defender".into());
    }
    if roster.is_empty() {
        return Err("empty red-team roster".to_owned());
    }
    let layout_json = layout.to_json();

    // Pre-compile the REAL TH17 base ONCE with defender town_hall = 17!
    // Attacker levels (TH17 War, TH18 Dip, TRUE TH19 Dip) are driven by `plan.town_hall`!
    let opts_def = make_battle_options(cfg.seed, cfg.ranked);
    let compiled_real = setup::compile_layout(&layout_json, &opts_def, Arc::clone(&catalog))
        .map_err(|e| format!("compile real TH17 base: {e:?}"))?;

    // Optional trap-stripped twin for measuring hidden-info Deception / Ambush Delta!
    let compiled_notrap = if cfg.measure_deception {
        let stripped = strip_traps_and_teslas(&layout_json);
        Some(
            setup::compile_layout(&stripped, &opts_def, Arc::clone(&catalog))
                .map_err(|e| format!("compile no-trap twin: {e:?}"))?,
        )
    } else {
        None
    };

    let n_scout = cfg.scout_samples.max(1);
    let is_fast_air_army = |id: &str| {
        id.contains("dragon") || id.contains("hydra") || id.contains("lalo") || id.contains("air")
    };

    // Never cache a trace or a hinted policy. Each real battle still runs independently.
    let cache_key = (neural_hints.is_empty() && !trace).then(|| ScoutKey::new(layout, cfg, roster));
    let (chosen_plans, army_housing): (Vec<Json>, Vec<Json>) = if let Some(cached) = cache_key
        .as_ref()
        .and_then(|key| cached_plans(&catalog, key))
    {
        cached.iter().cloned().unzip()
    } else {
        let tmap = TacticalMap::analyze(layout, &catalog)?;

        // Pre-compile `scout_samples` visible-only hidden-info belief layouts (ZERO oracle leakage!)
        let mut scout_compiled = Vec::with_capacity(n_scout);
        for s in 0..n_scout {
            let sample_seed = (cfg.seed.wrapping_add(1009 * (s as u64 + 1)) & 0x7FFF_FFFF) as i64;
            let vis_sample = hidden_sample(&layout_json, &catalog, sample_seed)?;
            let c = setup::compile_layout(&vis_sample, &opts_def, Arc::clone(&catalog))
                .map_err(|e| format!("compile visible belief sample {s}: {e:?}"))?;
            scout_compiled.push(c);
        }

        // Synthesize candidate plans + real surgical perturbations for every army on the visible TacticalMap
        let compiler = Compiler::load_cached(Path::new("."), &catalog.stats)?;
        let synth_one =
            |ai: usize, army: &RedTeamArmy| -> Result<(usize, Vec<Json>, Json), String> {
                let cands = synthesize_tactical_plans(
                    &compiler,
                    &army.build_json,
                    &tmap,
                    if cfg.ranked {
                        TacticalSkillTier::Legends
                    } else {
                        TacticalSkillTier::WarPro
                    },
                    if trace { 12 } else { cfg.tactical_k.max(2) },
                )?;
                let mut plans: Vec<Json> = cands
                    .into_iter()
                    .filter(|c| !trace || probes::matches_opener(&army.id, c))
                    .take(cfg.tactical_k.max(2))
                    .map(|c| c.plan)
                    .collect();
                if plans.is_empty() {
                    return Err(format!("{}: no tactical plans", army.id));
                }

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

                if let Some(pair) = clash_plans::tactical::paired_funnel_plan(
                    &compiler,
                    &army.build_json,
                    &tmap,
                    if cfg.ranked {
                        TacticalSkillTier::Legends
                    } else {
                        TacticalSkillTier::WarPro
                    },
                )? {
                    if !trace || probes::matches_opener(&army.id, &pair) {
                        plans.push(pair.plan);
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
                for plan in &mut plans {
                    if trace {
                        probes::apply_schedule(&army.id, plan)?;
                    }
                    if plan.at("town_hall").i64() != army.attacker_th {
                        return Err(format!("{}: attacker tier mismatch", army.id));
                    }
                    compiler
                        .require_legal(plan)
                        .map_err(|e| format!("{}: {e}", army.id))?;
                    if army.attacker_th == 19 {
                        let levels = plan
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
                        if let Json::Obj(map) = plan {
                            obj_set(map, "cc_levels", Json::Obj(levels.into_iter().collect()));
                        }
                    }
                }
                let housing = compiler.housing(&plans[0])?;
                Ok((ai, plans, housing))
            };

        let mut army_candidates: Vec<(usize, Vec<Json>, Json)> =
            if cfg.threads > 1 && roster.len() > 1 {
                let next_ai = std::sync::atomic::AtomicUsize::new(0);
                let out_mutex = std::sync::Mutex::new(Vec::with_capacity(roster.len()));
                let n_workers = cfg.threads.clamp(1, roster.len());
                std::thread::scope(|scope| -> Result<(), String> {
                    let mut handles = Vec::with_capacity(n_workers);
                    for _ in 0..n_workers {
                        handles.push(scope.spawn(|| -> Result<(), String> {
                            loop {
                                let ai = next_ai.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                if ai >= roster.len() {
                                    break;
                                }
                                let item = synth_one(ai, &roster[ai])?;
                                out_mutex.lock().unwrap().push(item);
                            }
                            Ok(())
                        }));
                    }
                    for h in handles {
                        h.join().map_err(|_| "plan synthesis worker panicked")??;
                    }
                    Ok(())
                })?;
                let mut items = out_mutex.into_inner().unwrap();
                items.sort_by_key(|(ai, _, _)| *ai);
                items
            } else {
                let mut items = Vec::with_capacity(roster.len());
                for (ai, army) in roster.iter().enumerate() {
                    items.push(synth_one(ai, army)?);
                }
                items
            };

        // Stage 1: Fine-grained battle-level work-stealing across ALL (army, plan, scout_sample)
        // battles! Schedule heavier ground armies before faster air armies (LPT) to minimize
        // tail stragglers while aggregating deterministically in exact (ai, pi, si) order.
        #[derive(Clone, Copy)]
        struct ScoutTask {
            slot: usize,
            ai: usize,
            pi: usize,
            si: usize,
            arch_slot: u64,
        }
        let mut scout_offsets: Vec<usize> = Vec::with_capacity(roster.len());
        let mut scout_tasks_heavy: Vec<ScoutTask> = Vec::new();
        let mut scout_tasks_light: Vec<ScoutTask> = Vec::new();
        let mut total_scout_slots = 0usize;
        for (ai, army) in roster.iter().enumerate() {
            scout_offsets.push(total_scout_slots);
            let arch_slot = archetype_seed_slot(&army.id);
            let n_plans = army_candidates[ai].1.len();
            let target_vec = if is_fast_air_army(&army.id) {
                &mut scout_tasks_light
            } else {
                &mut scout_tasks_heavy
            };
            for pi in 0..n_plans {
                for si in 0..n_scout {
                    target_vec.push(ScoutTask {
                        slot: total_scout_slots,
                        ai,
                        pi,
                        si,
                        arch_slot,
                    });
                    total_scout_slots += 1;
                }
            }
        }
        scout_tasks_heavy.extend(scout_tasks_light);
        let scout_tasks = scout_tasks_heavy;

        let scout_raw_mutex: std::sync::Mutex<Vec<(usize, usize, f64, f64)>> =
            std::sync::Mutex::new(Vec::with_capacity(total_scout_slots));
        {
            let worker_count = cfg.threads.clamp(1, scout_tasks.len().max(1));
            let next_idx = std::sync::atomic::AtomicUsize::new(0);
            let tasks_ref = &scout_tasks;
            let roster_ref = roster;
            let cands_ref = &army_candidates;
            let sc_ref = &scout_compiled;
            std::thread::scope(|scope| -> Result<(), String> {
                let mut handles = Vec::with_capacity(worker_count);
                for _ in 0..worker_count {
                    handles.push(scope.spawn(|| -> Result<(), String> {
                        let mut local = Vec::new();
                        loop {
                            let ti = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if ti >= tasks_ref.len() {
                                break;
                            }
                            let task = tasks_ref[ti];
                            let army = &roster_ref[task.ai];
                            let plan = &cands_ref[task.ai].1[task.pi];
                            let sseed = cfg
                                .seed
                                .wrapping_add(task.arch_slot * 131 + task.si as u64 * 7);
                            let opts = make_battle_options(sseed, cfg.ranked);
                            let mut b = setup::build_compiled(&sc_ref[task.si], plan, &opts)
                                .map_err(|e| {
                                    format!("{} scout {} plan {}: {e:?}", army.id, task.si, task.pi)
                                })?;
                            let res = b.run();
                            local.push((task.slot, res.stars, res.destruction as f64, res.time));
                        }
                        if !local.is_empty() {
                            scout_raw_mutex.lock().unwrap().extend(local);
                        }
                        Ok(())
                    }));
                }
                for h in handles {
                    h.join().map_err(|_| "scout worker panicked")??;
                }
                Ok(())
            })?;
        }
        let mut scout_outcomes_flat = vec![(0usize, 0.0_f64, 0.0_f64); total_scout_slots];
        for (slot, stars, dest, time) in scout_raw_mutex.into_inner().unwrap() {
            scout_outcomes_flat[slot] = (stars, dest, time);
        }

        let mut plans_out: Vec<Json> = Vec::with_capacity(roster.len());
        let mut housing_out: Vec<Json> = Vec::with_capacity(roster.len());
        for ai in 0..roster.len() {
            let base = scout_offsets[ai];
            let n_plans = army_candidates[ai].1.len();
            let mut best_pi = 0usize;
            let mut best_util = [f64::NEG_INFINITY; 4];
            for pi in 0..n_plans {
                let mut outcomes = ScoutResults::default();
                for si in 0..n_scout {
                    let (stars, dest, time) = scout_outcomes_flat[base + pi * n_scout + si];
                    outcomes.record(stars, dest, time);
                }
                let util = outcomes.utility(cfg.ranked);
                if util > best_util {
                    best_util = util;
                    best_pi = pi;
                }
            }
            plans_out.push(army_candidates[ai].1.swap_remove(best_pi));
            housing_out.push(army_candidates[ai].2.clone());
        }
        if let Some(key) = cache_key {
            let pairs: Vec<(Json, Json)> = plans_out
                .iter()
                .cloned()
                .zip(housing_out.iter().cloned())
                .collect();
            remember_plans(&catalog, key, Arc::new(pairs));
        }
        (plans_out, housing_out)
    };

    // Stage 2 + Stage 3: Fine-grained battle-level work-stealing across ALL real-base
    // evaluation seeds and optional no-trap deception ablation battles!
    let n_eval = cfg.eval_seeds.max(1);
    let n_dec = n_eval.min(3);
    #[derive(Clone, Copy)]
    enum EvalTask {
        Real { ai: usize, ei: usize },
        NoTrap { ai: usize, ei: usize },
    }
    struct RealBattleOut {
        ai: usize,
        ei: usize,
        stars: usize,
        destruction: f64,
        th_destroyed: bool,
        time: f64,
        units_left: usize,
        trophies: f64,
        unused_spells: f64,
        undeployed_units: f64,
        trace: Option<Json>,
        tel: BattleTelemetry,
    }
    let mut eval_tasks_heavy: Vec<EvalTask> = Vec::new();
    let mut eval_tasks_light: Vec<EvalTask> = Vec::new();
    let run_deception = cfg.measure_deception && compiled_notrap.is_some();
    for (ai, army) in roster.iter().enumerate() {
        let target_vec = if is_fast_air_army(&army.id) {
            &mut eval_tasks_light
        } else {
            &mut eval_tasks_heavy
        };
        for ei in 0..n_eval {
            target_vec.push(EvalTask::Real { ai, ei });
        }
        if run_deception {
            for ei in 0..n_dec {
                target_vec.push(EvalTask::NoTrap { ai, ei });
            }
        }
    }
    eval_tasks_heavy.extend(eval_tasks_light);
    let eval_tasks = eval_tasks_heavy;

    let real_out_mutex: std::sync::Mutex<Vec<RealBattleOut>> =
        std::sync::Mutex::new(Vec::with_capacity(roster.len() * n_eval));
    let notrap_out_mutex: std::sync::Mutex<Vec<(usize, usize, usize)>> =
        std::sync::Mutex::new(Vec::with_capacity(if run_deception {
            roster.len() * n_dec
        } else {
            0
        }));

    {
        let worker_count = cfg.threads.clamp(1, eval_tasks.len().max(1));
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let tasks_ref = &eval_tasks;
        let roster_ref = roster;
        let plans_ref = &chosen_plans;
        let real_ref = &compiled_real;
        let nt_ref = compiled_notrap.as_ref();
        std::thread::scope(|scope| -> Result<(), String> {
            let mut handles = Vec::with_capacity(worker_count);
            for _ in 0..worker_count {
                handles.push(scope.spawn(|| -> Result<(), String> {
                    loop {
                        let ti = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if ti >= tasks_ref.len() {
                            break;
                        }
                        match tasks_ref[ti] {
                            EvalTask::Real { ai, ei } => {
                                let army = &roster_ref[ai];
                                let eseed = eval_battle_seed_for_army(cfg.seed, &army.id, ei);
                                let opts = make_battle_options(eseed, cfg.ranked);
                                let mut battle =
                                    setup::build_compiled(real_ref, &plans_ref[ai], &opts)
                                        .map_err(|e| {
                                            format!("{} evaluation {ei}: {e:?}", army.id)
                                        })?;
                                let (res, tel) = battle.run_with_telemetry();
                                let trophies =
                                    defender_trophies(res.stars as i64, res.destruction as f64)
                                        as f64;
                                let (unused_spells, undeployed_units, battle_trace) =
                                    if let clash_engine::state::Plan::Playbook(p) = &battle.plan {
                                        let tr = if trace {
                                            Some(probes::battle_trace(
                                                &battle,
                                                &tel,
                                                p,
                                                ei,
                                                res.time,
                                                res.stars,
                                                res.destruction as f64,
                                            ))
                                        } else {
                                            None
                                        };
                                        let us =
                                            p.attack.stock.iter().map(|s| s.remaining).sum::<i64>()
                                                as f64;
                                        let uu =
                                            p.inventory.iter().map(|(_, n)| *n).sum::<i64>() as f64;
                                        (us, uu, tr)
                                    } else {
                                        return Err(format!("{} expected Playbook", army.id));
                                    };
                                real_out_mutex.lock().unwrap().push(RealBattleOut {
                                    ai,
                                    ei,
                                    stars: res.stars,
                                    destruction: res.destruction as f64,
                                    th_destroyed: res.th_destroyed,
                                    time: res.time,
                                    units_left: res.units_left,
                                    trophies,
                                    unused_spells,
                                    undeployed_units,
                                    trace: battle_trace,
                                    tel,
                                });
                            }
                            EvalTask::NoTrap { ai, ei } => {
                                let army = &roster_ref[ai];
                                let nt = nt_ref.expect("compiled_notrap");
                                let eseed = eval_battle_seed_for_army(cfg.seed, &army.id, ei);
                                let opts = make_battle_options(eseed, cfg.ranked);
                                let mut b = setup::build_compiled(nt, &plans_ref[ai], &opts)
                                    .map_err(|e| format!("{} ablation {ei}: {e:?}", army.id))?;
                                let r = b.run();
                                notrap_out_mutex.lock().unwrap().push((ai, ei, r.stars));
                            }
                        }
                    }
                    Ok(())
                }));
            }
            for h in handles {
                h.join().map_err(|_| "simulation worker panicked")??;
            }
            Ok(())
        })?;
    }

    let mut real_outs = real_out_mutex.into_inner().unwrap();
    real_outs.sort_by_key(|o| (o.ai, o.ei));
    let mut notrap_outs = notrap_out_mutex.into_inner().unwrap();
    notrap_outs.sort_by_key(|&(ai, ei, _)| (ai, ei));

    let mut real_iter = real_outs.into_iter().peekable();
    let mut notrap_iter = notrap_outs.into_iter().peekable();
    let mut raw: Vec<(usize, ArmyEvalRow, BattleTelemetry, Vec<f64>, f64, f64)> =
        Vec::with_capacity(roster.len());

    for (ai, army) in roster.iter().enumerate() {
        let mut stars_sum = 0.0;
        let mut p3_sum = 0.0_f64;
        let mut clear_margin = 0.0;
        let (mut trophies, mut unused_spells, mut undeployed_units) = (0.0, 0.0, 0.0);
        let mut real_dec_stars = 0.0;
        let mut real_dec_p3 = 0.0;
        let mut le1_sum = 0.0;
        let mut dest_sum = 0.0;
        let mut th_kill_sum = 0.0;
        let mut tf_sum = 0.0;
        let mut time_sum = 0.0;
        let mut units_left_sum = 0.0;
        let mut trap_dmg_sum = 0.0;
        let mut merged_tel = BattleTelemetry::new();
        let mut fail_heat = vec![0.0_f64; GRID_LEN];
        let mut per_seed_outcomes: Vec<(usize, usize, f64)> = Vec::with_capacity(n_eval);
        let mut traces = Vec::new();

        while real_iter.peek().is_some_and(|o| o.ai == ai) {
            let o = real_iter.next().unwrap();
            trophies += o.trophies;
            if let Some(tr) = o.trace {
                traces.push(tr);
            }
            unused_spells += o.unused_spells;
            undeployed_units += o.undeployed_units;
            if o.stars >= 3 {
                p3_sum += 1.0;
                clear_margin += (180.0 - o.time).max(0.0);
                if o.ei < n_dec {
                    real_dec_p3 += 1.0;
                }
                for (idx, slot) in fail_heat.iter_mut().enumerate().take(GRID_LEN) {
                    let g = o.tel.ground_core_heat.get(idx).copied().unwrap_or(0.0)
                        + o.tel.rc_charge_heat.get(idx).copied().unwrap_or(0.0);
                    let a = o.tel.dragon_air_heat.get(idx).copied().unwrap_or(0.0)
                        + o.tel.blimp_flight_heat.get(idx).copied().unwrap_or(0.0);
                    *slot += g + a;
                }
            }
            if o.ei < n_dec {
                real_dec_stars += o.stars as f64;
            }
            if o.stars <= 1 {
                le1_sum += 1.0;
            }
            stars_sum += o.stars as f64;
            dest_sum += o.destruction;
            per_seed_outcomes.push((o.ei, o.stars, o.destruction));
            if o.th_destroyed {
                th_kill_sum += 1.0;
            }
            if o.stars < 3 && o.time >= 179.0 {
                tf_sum += 1.0;
            }
            time_sum += o.time.clamp(0.0, 180.0);
            units_left_sum += o.units_left as f64;
            trap_dmg_sum += o.tel.total_trap_damage;
            merged_tel.merge_from(&o.tel);
        }

        let mut notrap_stars = 0.0;
        let mut notrap_p3 = 0.0;
        while notrap_iter.peek().is_some_and(|&(a, _, _)| a == ai) {
            let (_, _, stars) = notrap_iter.next().unwrap();
            notrap_stars += stars as f64;
            if stars >= 3 {
                notrap_p3 += 1.0;
            }
        }
        if run_deception {
            notrap_stars /= n_dec as f64;
            notrap_p3 /= n_dec as f64;
        }
        real_dec_stars /= n_dec as f64;
        real_dec_p3 /= n_dec as f64;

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
        let chosen_plan = chosen_plans[ai].clone();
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
            avg_time: time_sum / nf,
            clear_margin: clear_margin / p3_sum.max(1.0_f64),
            avg_units_left: units_left_sum / nf,
            avg_trap_damage: trap_dmg_sum / nf,
            defense: merged_tel.defense.clone(),
            chosen_plan_angle: plan_angle_rad(&chosen_plan),
            rep_seed_idx,
            defender_trophies: trophies / nf,
            unused_spells: unused_spells / nf,
            undeployed_units: undeployed_units / nf,
            housing: army_housing[ai].clone(),
            traces,
            chosen_plan,
        };
        let dec_stars = if cfg.measure_deception {
            notrap_stars - real_dec_stars
        } else {
            0.0
        };
        let dec_p3 = if cfg.measure_deception {
            notrap_p3 - real_dec_p3
        } else {
            0.0
        };
        raw.push((ai, row, merged_tel, fail_heat, dec_stars, dec_p3));
    }

    let mut per_army = Vec::with_capacity(raw.len());
    let mut ground_acc = vec![0.0_f64; GRID_LEN];
    let mut air_acc = vec![0.0_f64; GRID_LEN];
    let mut totem_air_acc = vec![0.0_f64; GRID_LEN];
    let mut fail_acc = vec![0.0_f64; GRID_LEN];
    let mut tome_acc = vec![0.0_f64; GRID_LEN];
    let mut rc_acc = vec![0.0_f64; GRID_LEN];
    let mut healer_acc = vec![0.0_f64; GRID_LEN];
    let mut wb_walls_acc: Vec<(i32, i32)> = Vec::new();
    let mut bldg_surv_acc: BTreeMap<(i32, i32), (u32, u32)> = BTreeMap::new();
    let mut dec_stars_sum = 0.0;
    let mut dec_p3_sum = 0.0;

    for (_, row, tel, fh, ds, dp3) in raw {
        let is_totem = row.army_id.contains("totem");
        for i in 0..GRID_LEN {
            let rc_v = tel.rc_charge_heat.get(i).copied().unwrap_or(0.0);
            let h_v = tel.healer_heat.get(i).copied().unwrap_or(0.0);
            let drag_v = tel.dragon_air_heat.get(i).copied().unwrap_or(0.0);
            ground_acc[i] += tel.ground_core_heat.get(i).copied().unwrap_or(0.0) + rc_v;
            air_acc[i] += drag_v + tel.blimp_flight_heat.get(i).copied().unwrap_or(0.0) + h_v * 0.5;
            if is_totem {
                totem_air_acc[i] +=
                    drag_v + tel.tome_expiry_heat.get(i).copied().unwrap_or(0.0) * 1.5;
            }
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
    let dip_rows: Vec<&ArmyEvalRow> = per_army.iter().filter(|r| r.tier.is_dip()).collect();

    let mut risks = th17_rows.clone();
    risks.sort_by(|a, b| {
        b.three_star_rate
            .total_cmp(&a.three_star_rate)
            .then_with(|| b.avg_stars.total_cmp(&a.avg_stars))
            .then_with(|| b.avg_destruction.total_cmp(&a.avg_destruction))
            .then_with(|| b.clear_margin.total_cmp(&a.clear_margin))
            .then_with(|| a.army_id.cmp(&b.army_id))
    });
    let (th17_worst_3star, th17_worst_army) = risks
        .first()
        .map(|r| (r.three_star_rate, r.army_id.clone()))
        .unwrap_or_default();
    let top3_n = risks.len().clamp(1, 3);
    let th17_top3_3star = risks
        .iter()
        .take(top3_n)
        .map(|r| r.three_star_rate)
        .sum::<f64>()
        / top3_n as f64;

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
        dip_top3_3star,
        dip_one_star_or_less,
        dip_avg_stars,
        dip_avg_destruction,
        dip_th_surv,
    ) = if dip_rows.is_empty() {
        (
            th17_mean_3star,
            th17_worst_3star,
            th17_top3_3star,
            th17_one_star_or_less,
            th17_avg_stars,
            th17_avg_destruction,
            th17_th_surv,
        )
    } else {
        let dn = dip_rows.len() as f64;
        let dm3 = dip_rows.iter().map(|r| r.three_star_rate).sum::<f64>() / dn;
        let mut dip_p3s: Vec<f64> = dip_rows.iter().map(|r| r.three_star_rate).collect();
        dip_p3s.sort_by(|a, b| b.total_cmp(a));
        let dw3 = dip_p3s.first().copied().unwrap_or(0.0);
        let d_top3_n = dip_p3s.len().clamp(1, 3);
        let d_top3 = dip_p3s.iter().take(d_top3_n).sum::<f64>() / d_top3_n as f64;
        let dle1 = dip_rows
            .iter()
            .map(|r| r.one_star_or_less_rate)
            .sum::<f64>()
            / dn;
        let das = dip_rows.iter().map(|r| r.avg_stars).sum::<f64>() / dn;
        let dad = dip_rows.iter().map(|r| r.avg_destruction).sum::<f64>() / dn;
        let dts = 1.0 - (dip_rows.iter().map(|r| r.th_kill_rate).sum::<f64>() / dn);
        (dm3, dw3, d_top3, dle1, das, dad, dts)
    };

    // Outcomes only. Worst counter and three strongest counters receive extra weight.
    // Ranked protects Same-TH17 trophy average, worst-3 matchups, AND Town Hall survival.
    // War/CWL optimizes minimax anti-3-star + star denial + TH survival across TH17 & Dips.
    let defender_trophies = per_army.iter().map(|r| r.defender_trophies).sum::<f64>() / n_total;
    let th17_trophies = th17_rows.iter().map(|r| r.defender_trophies).sum::<f64>() / th17_n;
    let mut th17_tr_sorted: Vec<f64> = th17_rows.iter().map(|r| r.defender_trophies).collect();
    th17_tr_sorted.sort_by(|a, b| a.total_cmp(b));
    let worst3_tr_n = th17_tr_sorted.len().clamp(1, 3);
    let th17_worst3_trophies =
        th17_tr_sorted.iter().take(worst3_tr_n).sum::<f64>() / worst3_tr_n as f64;
    let war_loss = 0.4 * th17_worst_3star + 0.35 * th17_top3_3star + 0.25 * th17_mean_3star;
    let dip_loss = 0.4 * dip_worst_3star + 0.35 * dip_top3_3star + 0.25 * dip_mean_3star;
    let composite_score = if cfg.ranked {
        0.55 * th17_trophies
            + 0.25 * th17_worst3_trophies
            + 0.20 * defender_trophies
            + 4.0 * th17_th_surv
    } else {
        100.0 * (2.0 - war_loss - dip_loss)
            + 30.0 * (6.0 - th17_avg_stars - dip_avg_stars)
            + 15.0 * th17_th_surv
            + 10.0 * dip_th_surv
            - 0.05 * (th17_avg_destruction + dip_avg_destruction)
    };

    let norm_grid = |acc: Vec<f64>| -> Vec<f32> {
        let max_v = acc.iter().copied().fold(0.0_f64, f64::max).max(1e-6);
        acc.into_iter().map(|v| (v / max_v) as f32).collect()
    };

    Ok(WarCwlEval {
        ranked: cfg.ranked,
        defender_trophies,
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
        per_army,
        building_survival,
        sector_vuln,
        ground_heat: norm_grid(ground_acc),
        air_heat: norm_grid(air_acc),
        totem_air_heat: norm_grid(totem_air_acc),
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
    fn cache_separates_visible_edits_rosters_and_scout_budgets() {
        let (rules, cat) = crate::tests::load_data();
        let base = crate::generate_clean_th17_base(
            crate::genome::ArchStyle::Procedural,
            false,
            912,
            &rules,
            cat.clone(),
        )
        .unwrap();
        let l = base.admitted.layout();
        let cfg = RedTeamConfig::fast(14, 1);
        let mut roster = build_redteam_roster(1, 0, false, false);
        let key = |l: &Layout, c: &RedTeamConfig| ScoutKey::new(l, c, &roster);
        let plans = Arc::new(Vec::new());
        remember_plans(&cat, key(l, &cfg), plans.clone());
        let mut variant = l.clone();
        variant.setup.cc_troops.clear();
        variant.traps.retain(|t| t.key == "giga");
        variant.buildings.retain(|b| b.key != "tesla");
        assert!(Arc::ptr_eq(
            &cached_plans(&cat, &key(&variant, &cfg)).unwrap(),
            &plans
        ));
        variant.setup.guardian = Some("different".into());
        assert!(cached_plans(&cat, &key(&variant, &cfg)).is_none());
        for changed in [
            RedTeamConfig {
                seed: 65,
                ..cfg.clone()
            },
            RedTeamConfig {
                scout_samples: 4,
                ..cfg.clone()
            },
            RedTeamConfig {
                ranked: true,
                ..cfg.clone()
            },
        ] {
            assert!(cached_plans(&cat, &key(l, &changed)).is_none());
        }
        roster[0].build_json = Json::Null;
        assert!(cached_plans(&cat, &ScoutKey::new(l, &cfg, &roster)).is_none());
    }

    #[test]
    fn scout_prioritizes_mode_and_only_rewards_speed_on_clears() {
        let score = |hits: &[(usize, f64, f64)], ranked| {
            let mut result = ScoutResults::default();
            for &(stars, pct, seconds) in hits {
                result.record(stars, pct, seconds);
            }
            result.utility(ranked)
        };
        let risky = [(3, 100., 110.), (0, 4., 20.)];
        let steady = [(2, 98., 120.), (2, 98., 170.)];
        assert!(score(&risky, false) > score(&steady, false));
        assert!(score(&risky, true) < score(&steady, true));
        assert_eq!(
            score(&[(2, 90., 75.)], false),
            score(&[(2, 90., 170.)], false)
        );
        assert!(score(&[(3, 100., 75.)], false) > score(&[(3, 100., 170.)], false));
    }

    #[test]
    fn rosters_compile_from_the_intended_tiers() {
        for (same, dips, overlay, expected) in [
            (8, 8, true, [8, 4, 4]),
            (13, 16, true, [13, 8, 8]),
            (8, 4, false, [8, 4, 0]),
        ] {
            let roster = build_redteam_roster(same, dips, true, overlay);
            let mut counts = [0; 3];
            let mut ids = std::collections::BTreeSet::new();
            for army in roster {
                assert!(ids.insert(army.id));
                assert_eq!(army.build_json.at("th").i64(), army.attacker_th);
                counts[(army.attacker_th - 17) as usize] += 1;
            }
            assert_eq!(counts, expected);
        }
    }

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
