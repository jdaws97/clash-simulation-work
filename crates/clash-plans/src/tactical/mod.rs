//! Layer 2 Base-Adaptive Tactical Plan Synthesizer (`clash_plans::tactical`).
//!
//! Reads any visible `clash_layout::tactical::TacticalMap` + any army build and
//! synthesizes `K = 4..8` genuinely distinct, base-specific executable
//! `PlaybookPlan` candidates plus human-readable `TacticalBlueprint`s — zero
//! layout-blind templates, zero fixed compass angles, zero oracle leakage.

pub mod builder;
pub mod opener;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::armies::{array, list, object, put, string};
use crate::catalog::Catalog;
use crate::compile::Compiler;
use crate::json::Json;
use crate::layout::model::{Layout, Tile};
use crate::layout::tactical::TacticalMap;
use crate::plans::number;
use crate::runner::{Job, PreparedInputs, Runner};
use crate::ExecutionProfile;

use self::builder::compile_candidate;
use self::opener::{select_candidate_decisions, ArmyCapabilities};

/// Attacker execution skill tier controlling human tempo, scouting depth, and
/// execution profile — ALWAYS keeping raw `1.0` game stats (zero HP/DPS
/// stat-fudging).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TacticalSkillTier {
    Casual,
    #[default]
    Legends,
    WarPro,
}

impl TacticalSkillTier {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "casual" => Ok(Self::Casual),
            "legends" | "legend" | "ranked" => Ok(Self::Legends),
            "war-pro" | "warpro" | "war_pro" | "pro" => Ok(Self::WarPro),
            _ => Err("skill_tier must be casual, legends, or war-pro".to_owned()),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Casual => "casual",
            Self::Legends => "legends",
            Self::WarPro => "war-pro",
        }
    }

    pub const fn stat_multiplier(self) -> f64 {
        1.0
    }

    /// Tempo scaling factor for phase spacing (WarPro executes tighter,
    /// disciplined multi-phase cadence; Casual rushes main earlier).
    pub const fn tempo_scale(self) -> f64 {
        match self {
            Self::WarPro => 1.0,
            Self::Legends => 0.90,
            Self::Casual => 0.72,
        }
    }

    pub const fn reaction_delay(self) -> f64 {
        match self {
            Self::WarPro => 0.25,
            Self::Legends => 0.60,
            Self::Casual => 1.35,
        }
    }

    pub const fn hidden_samples(self) -> usize {
        match self {
            Self::WarPro => 5,
            Self::Legends => 3,
            Self::Casual => 1,
        }
    }

    pub const fn to_engine_profile(self) -> ExecutionProfile {
        match self {
            Self::WarPro => ExecutionProfile::war_pro(),
            Self::Legends => ExecutionProfile::legends(),
            Self::Casual => ExecutionProfile::casual(),
        }
    }
}

/// Primary base-reading opener family selected from `TacticalMap`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum OpenerKind {
    FireballWarden,
    GiantArrowQueen,
    RcInvisCharge,
    CloneBlimp,
    LogLauncher,
    FlameFlinger,
    QueenCharge,
    ZapOpen,
    DirectSmash,
}

impl OpenerKind {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::FireballWarden => "fireball-warden",
            Self::GiantArrowQueen => "giant-arrow-queen",
            Self::RcInvisCharge => "rc-invis-charge",
            Self::CloneBlimp => "clone-blimp",
            Self::LogLauncher => "log-launcher",
            Self::FlameFlinger => "flame-flinger",
            Self::QueenCharge => "queen-charge",
            Self::ZapOpen => "zap-open",
            Self::DirectSmash => "direct-smash",
        }
    }
}

#[derive(Clone, Debug)]
pub struct OpenerDirective {
    pub kind: OpenerKind,
    pub deploy_pos: (f64, f64),
    pub target_pos: (f64, f64),
    pub target_key: String,
    pub invis_mask_centers: Vec<(f64, f64)>,
    pub invis_offset_pos: Option<(f64, f64)>,
    pub spirit_fox_synced: bool,
    pub expected_value: f64,
    pub summary: String,
}

#[derive(Clone, Debug)]
pub struct FunnelDirective {
    pub left_cut_angle_deg: f64,
    pub right_cut_angle_deg: f64,
    pub main_entry_angle_deg: f64,
    pub l_shape_carved: bool,
    pub rationale: String,
}

#[derive(Clone, Debug)]
pub struct BreachDirective {
    pub tile: Tile,
    pub is_junction: bool,
    pub compartments_opened: usize,
    pub unlocked_value: f64,
    pub rationale: String,
}

#[derive(Clone, Debug)]
pub struct SpellDirective {
    pub spell: String,
    pub count: i64,
    pub target_pos: Option<(f64, f64)>,
    pub target_key: Option<String>,
    pub trigger: String,
}

#[derive(Clone, Debug)]
pub struct CleanupDirective {
    pub reserved_units: Vec<(String, i64)>,
    pub reserved_housing: i64,
    pub trigger_destruction_pct: f64,
    pub min_delay_after_main_s: f64,
    pub rationale: String,
}

#[derive(Clone, Debug)]
pub struct TacticalPhaseSpec {
    pub window: String,
    pub title: String,
    pub action: String,
    pub trigger: String,
}

impl TacticalPhaseSpec {
    pub fn to_json(&self) -> Json {
        let mut obj = object();
        put(&mut obj, "window", string(&self.window));
        put(&mut obj, "title", string(&self.title));
        put(&mut obj, "action", string(&self.action));
        put(&mut obj, "trigger", string(&self.trigger));
        obj
    }
}

/// Human-readable base-specific attack blueprint paired with every executable
/// `PlaybookPlan` (directly serializable for `army_dossier.rs`).
#[derive(Clone, Debug)]
pub struct TacticalBlueprint {
    pub candidate_id: String,
    pub archetype: String,
    pub opener_kind: OpenerKind,
    pub skill_tier: TacticalSkillTier,
    pub entry_angle_rad: f64,
    pub entry_angle_deg: f64,
    pub compass: String,
    pub charge_side: String,
    pub flank_offset_rad: f64,
    pub entry_rationale: String,
    pub opener: OpenerDirective,
    pub funnel: FunnelDirective,
    pub breach: Option<BreachDirective>,
    pub spells: Vec<SpellDirective>,
    pub cleanup: CleanupDirective,
    pub recovery_branches: Vec<String>,
    pub phases: Vec<TacticalPhaseSpec>,
    pub tactical_score: f64,
}

impl TacticalBlueprint {
    pub fn to_json(&self) -> Json {
        let mut obj = object();
        put(&mut obj, "candidate_id", string(&self.candidate_id));
        put(&mut obj, "archetype", string(&self.archetype));
        put(&mut obj, "opener_kind", string(self.opener_kind.slug()));
        put(&mut obj, "skill_tier", string(self.skill_tier.name()));
        put(&mut obj, "entry_angle_rad", Json::Num(self.entry_angle_rad));
        put(&mut obj, "entry_angle_deg", Json::Num(self.entry_angle_deg));
        put(&mut obj, "compass", string(&self.compass));
        put(&mut obj, "charge_side", string(&self.charge_side));
        put(
            &mut obj,
            "flank_offset_rad",
            Json::Num(self.flank_offset_rad),
        );
        put(&mut obj, "entry_rationale", string(&self.entry_rationale));
        put(&mut obj, "tactical_score", Json::Num(self.tactical_score));

        let mut opener_obj = object();
        put(&mut opener_obj, "kind", string(self.opener.kind.slug()));
        put(
            &mut opener_obj,
            "deploy_pos",
            array([
                Json::Num(self.opener.deploy_pos.0),
                Json::Num(self.opener.deploy_pos.1),
            ]),
        );
        put(
            &mut opener_obj,
            "target_pos",
            array([
                Json::Num(self.opener.target_pos.0),
                Json::Num(self.opener.target_pos.1),
            ]),
        );
        put(
            &mut opener_obj,
            "target_key",
            string(&self.opener.target_key),
        );
        put(
            &mut opener_obj,
            "spirit_fox_synced",
            Json::Bool(self.opener.spirit_fox_synced),
        );
        put(
            &mut opener_obj,
            "invis_mask_centers",
            Json::Arr(
                self.opener
                    .invis_mask_centers
                    .iter()
                    .map(|&(x, y)| array([Json::Num(x), Json::Num(y)]))
                    .collect(),
            ),
        );
        if let Some((ox, oy)) = self.opener.invis_offset_pos {
            put(
                &mut opener_obj,
                "invis_offset_pos",
                array([Json::Num(ox), Json::Num(oy)]),
            );
        }
        put(&mut opener_obj, "summary", string(&self.opener.summary));
        put(&mut obj, "opener", opener_obj);

        let mut funnel_obj = object();
        put(
            &mut funnel_obj,
            "left_cut_angle_deg",
            Json::Num(self.funnel.left_cut_angle_deg),
        );
        put(
            &mut funnel_obj,
            "right_cut_angle_deg",
            Json::Num(self.funnel.right_cut_angle_deg),
        );
        put(
            &mut funnel_obj,
            "main_entry_angle_deg",
            Json::Num(self.funnel.main_entry_angle_deg),
        );
        put(
            &mut funnel_obj,
            "l_shape_carved",
            Json::Bool(self.funnel.l_shape_carved),
        );
        put(&mut funnel_obj, "rationale", string(&self.funnel.rationale));
        put(&mut obj, "funnel", funnel_obj);

        if let Some(breach) = &self.breach {
            let mut b = object();
            put(
                &mut b,
                "tile",
                array([
                    Json::Num(breach.tile.0 as f64),
                    Json::Num(breach.tile.1 as f64),
                ]),
            );
            put(&mut b, "is_junction", Json::Bool(breach.is_junction));
            put(
                &mut b,
                "compartments_opened",
                Json::Num(breach.compartments_opened as f64),
            );
            put(&mut b, "unlocked_value", Json::Num(breach.unlocked_value));
            put(&mut b, "rationale", string(&breach.rationale));
            put(&mut obj, "breach", b);
        } else {
            put(&mut obj, "breach", Json::Null);
        }

        put(
            &mut obj,
            "spells",
            Json::Arr(
                self.spells
                    .iter()
                    .map(|s| {
                        let mut so = object();
                        put(&mut so, "spell", string(&s.spell));
                        put(&mut so, "count", Json::Num(s.count as f64));
                        if let Some((x, y)) = s.target_pos {
                            put(&mut so, "target_pos", array([Json::Num(x), Json::Num(y)]));
                        }
                        if let Some(key) = &s.target_key {
                            put(&mut so, "target_key", string(key));
                        }
                        put(&mut so, "trigger", string(&s.trigger));
                        so
                    })
                    .collect(),
            ),
        );

        let mut cleanup_obj = object();
        put(
            &mut cleanup_obj,
            "reserved_housing",
            Json::Num(self.cleanup.reserved_housing as f64),
        );
        put(
            &mut cleanup_obj,
            "trigger_destruction_pct",
            Json::Num(self.cleanup.trigger_destruction_pct),
        );
        put(
            &mut cleanup_obj,
            "min_delay_after_main_s",
            Json::Num(self.cleanup.min_delay_after_main_s),
        );
        put(
            &mut cleanup_obj,
            "rationale",
            string(&self.cleanup.rationale),
        );
        put(&mut obj, "cleanup", cleanup_obj);

        put(
            &mut obj,
            "recovery_branches",
            Json::Arr(self.recovery_branches.iter().map(|r| string(r)).collect()),
        );
        put(
            &mut obj,
            "phases",
            Json::Arr(self.phases.iter().map(TacticalPhaseSpec::to_json).collect()),
        );
        obj
    }
}

/// One synthesized base-adaptive attack candidate pairing an executable engine
/// `PlaybookPlan` with its human-readable `TacticalBlueprint`.
#[derive(Clone, Debug)]
pub struct TacticalCandidate {
    pub blueprint: TacticalBlueprint,
    pub plan: Json,
    pub tactical_score: f64,
}

/// Result of visible-only belief-rollout plan selection (zero oracle leakage).
#[derive(Clone, Debug)]
pub struct VisibleSelection {
    pub winner_index: usize,
    pub planning_battles: usize,
    pub expected_trophies: f64,
    pub expected_destruction: f64,
    pub per_candidate_scores: Vec<(f64, f64)>,
}

/// Analyze an engine layout JSON strictly from visible entities (stripping
/// traps, Hidden Teslas, and defensive CC troops).
pub fn analyze_layout_json(layout_json: &Json, catalog: &Catalog) -> Result<TacticalMap, String> {
    let layout = Layout::from_json(layout_json).map_err(|report| format!("{report:?}"))?;
    TacticalMap::analyze(&layout, catalog)
}

/// Synthesize `k` (`4..=8` recommended) genuinely distinct, base-specific,
/// catalog-legal attack candidates tailored to `tactical_map` and `skill_tier`.
pub fn synthesize_tactical_plans(
    compiler: &Compiler<'_>,
    build: &Json,
    tactical_map: &TacticalMap,
    skill_tier: TacticalSkillTier,
    k: usize,
) -> Result<Vec<TacticalCandidate>, String> {
    let caps = ArmyCapabilities::inspect(build, compiler.stats)?;
    let decisions = select_candidate_decisions(&caps, tactical_map, skill_tier, k);
    let mut out = Vec::with_capacity(decisions.len());
    for (idx, decision) in decisions.iter().enumerate() {
        let candidate = compile_candidate(
            compiler, build, &caps, decision, skill_tier, idx, idx as i64,
        )?;
        out.push(candidate);
    }
    if out.is_empty() {
        return Err("unable to synthesize any tactical plan candidate".to_owned());
    }
    Ok(out)
}

/// An extra visible-only trial. It competes on the same belief layouts
/// and seeds as every existing candidate, including the original opener.
pub fn paired_funnel_plan(
    compiler: &Compiler<'_>,
    build: &Json,
    map: &TacticalMap,
    tier: TacticalSkillTier,
) -> Result<Option<TacticalCandidate>, String> {
    if !crate::armies::items(build, "troops")
        .iter()
        .any(|(key, count)| {
            matches!(key.as_str(), "Dragon" | "Dragon Rider" | "Thrower") && count.i64() > 0
        })
    {
        return Ok(None);
    }
    let caps = ArmyCapabilities::inspect(build, compiler.stats)?;
    opener::paired_decision(&caps, map, tier)
        .map(|decision| compile_candidate(compiler, build, &caps, &decision, tier, 0, 0))
        .transpose()
}

fn attacker_trophies(stars: i64, pct: f64) -> f64 {
    if stars >= 3 {
        40.0
    } else if stars == 2 {
        (16 + ((pct - 50.0) / 3.0).floor().max(0.0) as i64) as f64
    } else if stars == 1 {
        (5 + (((pct - 1.0).max(0.0)) / 9.0).floor() as i64).min(15) as f64
    } else {
        ((pct / 10.0).floor() as i64).min(4) as f64
    }
}

/// The Giga Bomb is visible to scouts. Copy only public placement, never
/// hidden trap order, IDs, or extra metadata. See Supercell TH17 release notes.
pub fn visible_traps(layout: &Json) -> Result<Vec<Json>, String> {
    let mut out = Vec::new();
    for trap in list(layout, "traps") {
        if trap.get("key").and_then(Json::opt_str) != Some("giga") {
            continue;
        }
        if !out.is_empty() {
            return Err("more than one visible Giga Bomb".into());
        }
        let mut visible = object();
        put(&mut visible, "key", string("giga"));
        for k in ["x", "y"] {
            let coord = trap
                .get(k)
                .and_then(Json::opt_f64)
                .filter(|v| v.fract() == 0.0 && (0.0..=42.0).contains(v))
                .ok_or("invalid Giga Bomb position")?;
            put(&mut visible, k, Json::Num(coord));
        }
        out.push(visible);
    }
    Ok(out)
}

/// Strict visible-only fallback projection used when callers invoke
/// `select_best_visible_plan` directly from `clash-plans` without supplying
/// `clash_scoring::scouting::hidden_sample`. Excludes hidden traps, Teslas, and CC contents.
fn strip_hidden_visible_only(layout: &Json, catalog: &Catalog, _seed: i64) -> Result<Json, String> {
    let mut visible = object();
    for key in [
        "town_hall",
        "walls",
        "wall_level",
        "wall_levels",
        "heroes",
        "hero_levels",
        "guardian",
    ] {
        if let Some(value) = layout.get(key) {
            put(&mut visible, key, value.clone());
        }
    }
    let buildings: Vec<Json> = list(layout, "buildings")
        .iter()
        .filter(|b| b.get("key").and_then(Json::opt_str) != Some("tesla"))
        .cloned()
        .collect();
    put(&mut visible, "buildings", Json::Arr(buildings));
    if let Some(Json::Obj(levels)) = layout.get("levels") {
        let kept: Vec<_> = levels
            .iter()
            .filter(|(k, _)| {
                k == "guardian"
                    || k == "trap:giga"
                    || (k != "tesla" && catalog.building_types.iter().any(|(b, _)| b == k))
            })
            .cloned()
            .collect();
        if !kept.is_empty() {
            put(&mut visible, "levels", Json::Obj(kept));
        }
    }
    put(&mut visible, "traps", Json::Arr(visible_traps(layout)?));
    put(&mut visible, "cc_troops", Json::Arr(Vec::new()));
    Ok(visible)
}

fn fnv_seed(base_seed: i64, domain: u64, sample: usize) -> i64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in base_seed
        .to_le_bytes()
        .into_iter()
        .chain(domain.to_le_bytes())
        .chain((sample as u64).to_le_bytes())
    {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    ((domain << 48) | (hash & ((1 << 48) - 1))) as i64
}

/// Mode-aware visible-only belief-rollout plan selection (ZERO oracle leakage).
///
/// - When `is_war_or_cwl == true`: attackers maximize `(P(3★), avg_stars, avg_destruction)`
///   matching real War / CWL scouting priorities instead of Legends trophies.
/// - When `is_war_or_cwl == false`: attackers maximize `(avg_attacker_trophies, avg_destruction)`.
///
/// Pass `clash_scoring::scouting::hidden_sample` as `hidden_sampler` when
/// calling from `clash-scoring`, `clash-basesearch`, or `clash-armysearch`.
#[allow(clippy::too_many_arguments)]
pub fn select_best_visible_plan_with_mode<F>(
    catalog: Arc<Catalog>,
    layout: &Json,
    candidates: &[TacticalCandidate],
    skill_tier: TacticalSkillTier,
    seed: i64,
    threads: usize,
    modifier: Option<String>,
    is_war_or_cwl: bool,
    hidden_sampler: F,
) -> Result<VisibleSelection, String>
where
    F: Fn(&Json, &Catalog, i64) -> Result<Json, String>,
{
    if candidates.is_empty() {
        return Err("select_best_visible_plan requires at least one candidate".to_owned());
    }
    let samples = skill_tier.hidden_samples().max(1);
    let town_hall = number(layout, "town_hall", 16.0) as i64;
    let mut hidden_layouts = Vec::with_capacity(samples);
    for s in 0..samples {
        hidden_layouts.push(hidden_sampler(layout, &catalog, fnv_seed(seed, 1, s))?);
    }
    let plans: Vec<Json> = candidates.iter().map(|c| c.plan.clone()).collect();
    let mut jobs = Vec::with_capacity(candidates.len() * samples);
    for cand_idx in 0..candidates.len() {
        for s in 0..samples {
            jobs.push(Job::new(
                s,
                cand_idx,
                fnv_seed(seed, 2, s),
                town_hall,
                modifier.clone(),
            ));
        }
    }
    let runner = Runner::new(catalog, PreparedInputs::new(hidden_layouts, plans));
    let rows = runner
        .run(&jobs, threads.max(1))
        .map_err(|err| format!("visible tactical scouting: {err:?}"))?;
    let planning_battles = rows.len();

    let mut per_candidate_scores = Vec::with_capacity(candidates.len());
    let mut best_idx = 0usize;
    let mut best_rank = (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut best_report = (0.0_f64, 0.0_f64);
    for (cand_idx, chunk) in rows.chunks(samples).enumerate() {
        let n = chunk.len() as f64;
        let mean_troph: f64 = chunk
            .iter()
            .map(|r| attacker_trophies(r.stars as i64, r.destruction as f64))
            .sum::<f64>()
            / n;
        let mean_dest: f64 = chunk.iter().map(|r| r.destruction as f64).sum::<f64>() / n;
        per_candidate_scores.push((mean_troph, mean_dest));
        let rank = if is_war_or_cwl {
            let p3 = chunk.iter().filter(|r| r.stars >= 3).count() as f64 / n;
            let mean_stars = chunk.iter().map(|r| r.stars as f64).sum::<f64>() / n;
            (p3, mean_stars, mean_dest)
        } else {
            (mean_troph, mean_dest, 0.0)
        };
        if rank > best_rank {
            best_rank = rank;
            best_report = (mean_troph, mean_dest);
            best_idx = cand_idx;
        }
    }

    Ok(VisibleSelection {
        winner_index: best_idx,
        planning_battles,
        expected_trophies: best_report.0,
        expected_destruction: best_report.1,
        per_candidate_scores,
    })
}

/// Select the highest expected-utility tactical candidate using ONLY
/// visible-only hidden-state belief rollouts (ZERO oracle leakage).
///
/// Pass `clash_scoring::scouting::hidden_sample` as `hidden_sampler` when
/// calling from `clash-scoring` or `clash-armysearch` to use full
/// geometry-conditioned trap, Tesla, and CC belief priors.
#[allow(clippy::too_many_arguments)]
pub fn select_best_visible_plan_with_sampler<F>(
    catalog: Arc<Catalog>,
    layout: &Json,
    candidates: &[TacticalCandidate],
    skill_tier: TacticalSkillTier,
    seed: i64,
    threads: usize,
    modifier: Option<String>,
    hidden_sampler: F,
) -> Result<VisibleSelection, String>
where
    F: Fn(&Json, &Catalog, i64) -> Result<Json, String>,
{
    select_best_visible_plan_with_mode(
        catalog,
        layout,
        candidates,
        skill_tier,
        seed,
        threads,
        modifier,
        false,
        hidden_sampler,
    )
}

/// Convenience wrapper for visible-only plan selection when no external
/// hidden-prior sampler is provided (strips traps, Teslas, and CC cleanly).
pub fn select_best_visible_plan(
    catalog: Arc<Catalog>,
    layout: &Json,
    candidates: &[TacticalCandidate],
    skill_tier: TacticalSkillTier,
    seed: i64,
    threads: usize,
    modifier: Option<String>,
) -> Result<VisibleSelection, String> {
    select_best_visible_plan_with_sampler(
        catalog,
        layout,
        candidates,
        skill_tier,
        seed,
        threads,
        modifier,
        strip_hidden_visible_only,
    )
}
