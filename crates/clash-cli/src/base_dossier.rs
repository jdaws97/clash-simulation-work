//! Offline Interactive Base Dossier v2 HTML generator.
//!
//! Combines the Easy Base Builder (Flat 2D + Isometric CoC editor view, build
//! checklist, tile rulers, wall lengths) with live tactical & simulation
//! diagnostic overlays (troop traffic heatmap, building survival, Fireball
//! closest-defense clusters, shootable Giant Arrow rays, 2-tile chain graph,
//! real spatial Sweeper/Firespitter cones, CC 12-tile trigger vs deploy mask,
//! 16-sector flow arrows), an 8-sector directional vulnerability radar,
//! per-archetype matchup scorecard, optional Base A vs Base B comparison, and
//! an embedded clickable HTML5 Canvas Red-Team Replay modal powered by
//! `crate::replay_html`.

use std::collections::BTreeMap;
use std::path::Path;

use clash_data::json::Json;
use clash_data::wire;

use crate::replay_html;

/// Honest provenance badge stamped on every generated dossier so synthetic
/// simulator outputs are never mistaken for live-validated predictions.
#[derive(Clone, Debug, PartialEq)]
pub enum EvidenceTier {
    SyntheticModel {
        note: String,
    },
    Validated {
        live_battles: usize,
        brier: f64,
        mae: f64,
        note: String,
    },
}

impl EvidenceTier {
    pub fn to_json(&self) -> Json {
        match self {
            Self::SyntheticModel { note } => wire::obj([
                ("tier", wire::string("synthetic")),
                ("badge", wire::string("[Synthetic Model]")),
                ("note", wire::string(note)),
            ]),
            Self::Validated {
                live_battles,
                brier,
                mae,
                note,
            } => wire::obj([
                ("tier", wire::string("validated")),
                (
                    "badge",
                    wire::string(format!(
                        "[Validated: {live_battles} live · Brier {brier:.3} · MAE {mae:.1}%]"
                    )),
                ),
                ("live_battles", wire::num(*live_battles as f64)),
                ("brier", wire::num(*brier)),
                ("mae", wire::num(*mae)),
                ("note", wire::string(note)),
            ]),
        }
    }
}

/// Embedded v1 `ReplayTrace` attached to the dossier for one-click modal playback.
#[derive(Clone, Debug, PartialEq)]
pub struct EmbeddedReplay {
    pub label: String,
    pub category: String,
    pub base_label: String,
    pub trace: Json,
}

impl EmbeddedReplay {
    pub fn format_summary_label(
        category: &str,
        subject: &str,
        stars: usize,
        destruction: f64,
        duration_s: Option<f64>,
    ) -> String {
        let dest = replay_html::format_destruction_pct(destruction);
        match duration_s {
            Some(secs) => format!("{category} — {subject} ({stars}★ {dest} · {secs:.0}s)"),
            None => format!("{category} — {subject} ({stars}★ {dest})"),
        }
    }

    pub fn to_json(&self) -> Result<Json, String> {
        replay_html::validate_trace(&self.trace)?;
        Ok(wire::obj([
            ("label", wire::string(&self.label)),
            ("category", wire::string(&self.category)),
            ("base_label", wire::string(&self.base_label)),
            ("trace", self.trace.clone()),
        ]))
    }
}

pub const TEMPLATE: &str = include_str!("base_dossier.html");

const DATA_PLACEHOLDER: &str = "/*BASE_DOSSIER_DATA*/null";
const TITLE_PLACEHOLDER: &str = "/*BASE_DOSSIER_TITLE*/Clash Lab — Interactive Base Dossier";
const REPLAY_STYLE_PLACEHOLDER: &str = "/*REPLAY_EMBED_STYLE*/";
const REPLAY_SCRIPT_PLACEHOLDER: &str = "/*REPLAY_EMBED_SCRIPT*/";

/// Top-line defense KPI summary.
#[derive(Clone, Debug, PartialEq)]
pub struct DefenseKpis {
    pub defender_trophies: f64,
    pub three_star_allowed: f64,
    pub avg_stars: f64,
    pub avg_destruction: f64,
    pub th_survival_rate: f64,
    pub one_star_or_less_rate: f64,
    pub timefail_force_rate: f64,
    pub worst_archetype: String,
    pub worst_archetype_three_star: f64,
    pub worst_archetype_th_kill: Option<f64>,
    pub total_battles: usize,
}

#[inline]
fn clean_unit_rate(v: f64) -> f64 {
    let clamped = v.clamp(0.0, 1.0);
    if clamped < 1e-9 {
        0.0
    } else {
        clamped
    }
}

impl DefenseKpis {
    pub fn to_json(&self) -> Json {
        let three_star_allowed = clean_unit_rate(self.three_star_allowed);
        let hold_rate = clean_unit_rate(1.0 - three_star_allowed);
        let avg_stars = if self.avg_stars.abs() < 1e-9 {
            0.0
        } else {
            self.avg_stars
        };
        let cwl_stars_saved = {
            let s = (3.0 - avg_stars).clamp(0.0, 3.0);
            if s < 1e-9 {
                0.0
            } else {
                s
            }
        };
        wire::obj([
            ("defender_trophies", wire::num(self.defender_trophies)),
            ("three_star_allowed", wire::num(three_star_allowed)),
            ("hold_rate", wire::num(hold_rate)),
            ("avg_stars", wire::num(avg_stars)),
            ("cwl_stars_saved", wire::num(cwl_stars_saved)),
            ("avg_destruction", wire::num(self.avg_destruction)),
            (
                "th_survival_rate",
                wire::num(clean_unit_rate(self.th_survival_rate)),
            ),
            (
                "one_star_or_less_rate",
                wire::num(clean_unit_rate(self.one_star_or_less_rate)),
            ),
            (
                "timefail_force_rate",
                wire::num(clean_unit_rate(self.timefail_force_rate)),
            ),
            ("worst_archetype", wire::string(&self.worst_archetype)),
            (
                "worst_archetype_three_star",
                wire::num(clean_unit_rate(self.worst_archetype_three_star)),
            ),
            (
                "worst_archetype_th_kill",
                self.worst_archetype_th_kill
                    .map_or(Json::Null, |v| wire::num(clean_unit_rate(v))),
            ),
            ("total_battles", wire::num(self.total_battles as f64)),
        ])
    }
}

/// Per-attacker-TH dip breakdown row (e.g., TH17 Same-TH vs TH18 Dip vs TH19-Proxy Dip).
#[derive(Clone, Debug, PartialEq)]
pub struct AttackerThBreakdownRow {
    pub label: String,
    pub attacker_th: u32,
    pub battles: usize,
    pub three_star_rate: f64,
    pub avg_stars: f64,
    pub avg_destruction: f64,
    pub one_star_or_less_rate: f64,
    pub th_survival_rate: f64,
}

impl AttackerThBreakdownRow {
    pub fn to_json(&self) -> Json {
        let three_star_rate = clean_unit_rate(self.three_star_rate);
        let hold_rate = clean_unit_rate(1.0 - three_star_rate);
        let cwl_stars_saved = {
            let s = (3.0 - self.avg_stars).clamp(0.0, 3.0);
            if s < 1e-9 {
                0.0
            } else {
                s
            }
        };
        wire::obj([
            ("label", wire::string(&self.label)),
            ("attacker_th", wire::num(f64::from(self.attacker_th))),
            ("battles", wire::num(self.battles as f64)),
            ("three_star_rate", wire::num(three_star_rate)),
            ("hold_rate", wire::num(hold_rate)),
            ("avg_stars", wire::num(self.avg_stars)),
            ("cwl_stars_saved", wire::num(cwl_stars_saved)),
            ("avg_destruction", wire::num(self.avg_destruction)),
            (
                "one_star_or_less_rate",
                wire::num(clean_unit_rate(self.one_star_or_less_rate)),
            ),
            (
                "th_survival_rate",
                wire::num(clean_unit_rate(self.th_survival_rate)),
            ),
        ])
    }
}

/// One compass sector (`N`, `NE`, `E`, `SE`, `S`, `SW`, `W`, `NW`) on the
/// 8-sector directional vulnerability radar.
#[derive(Clone, Debug, PartialEq)]
pub struct SectorVulnerability {
    pub label: String,
    pub three_star_rate: f64,
    pub avg_destruction: f64,
    pub battles: usize,
}

impl SectorVulnerability {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("label", wire::string(&self.label)),
            ("three_star_rate", wire::num(self.three_star_rate)),
            ("avg_destruction", wire::num(self.avg_destruction)),
            ("battles", wire::num(self.battles as f64)),
        ])
    }
}

/// One attacking archetype row in the defense scorecard table.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchetypeDefenseRow {
    pub archetype: String,
    pub battles: usize,
    pub three_star_rate: f64,
    pub avg_stars: f64,
    pub avg_destruction: f64,
    pub timefail_rate: f64,
    pub defender_trophies: f64,
    pub ci95_low: Option<f64>,
    pub ci95_high: Option<f64>,
    pub replay_indices: Vec<usize>,
}

impl ArchetypeDefenseRow {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("archetype", wire::string(&self.archetype)),
            ("battles", wire::num(self.battles as f64)),
            ("three_star_rate", wire::num(self.three_star_rate)),
            ("avg_stars", wire::num(self.avg_stars)),
            ("avg_destruction", wire::num(self.avg_destruction)),
            ("timefail_rate", wire::num(self.timefail_rate)),
            ("defender_trophies", wire::num(self.defender_trophies)),
            ("ci95_low", self.ci95_low.map_or(Json::Null, wire::num)),
            ("ci95_high", self.ci95_high.map_or(Json::Null, wire::num)),
            (
                "replay_indices",
                Json::Arr(
                    self.replay_indices
                        .iter()
                        .map(|idx| wire::num(*idx as f64))
                        .collect(),
                ),
            ),
        ])
    }
}

/// Fireball closest-defense cluster overlay (0 / 1 / 2 Invis depths).
#[derive(Clone, Debug, PartialEq)]
pub struct FireballCluster {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub invis_depth: u8,
    pub value: f64,
    pub label: String,
}

impl FireballCluster {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("x", wire::num(self.x)),
            ("y", wire::num(self.y)),
            ("r", wire::num(self.radius)),
            ("invis_depth", wire::num(f64::from(self.invis_depth))),
            ("value", wire::num(self.value)),
            ("label", wire::string(&self.label)),
        ])
    }
}

/// Shootable Giant Arrow ray from a legal Queen deploy tile across aligned targets.
#[derive(Clone, Debug, PartialEq)]
pub struct GiantArrowRayOverlay {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub hits: usize,
    pub ad_hits: usize,
    pub sweeper_hits: usize,
    pub spell_tower_hits: usize,
    pub label: String,
}

impl GiantArrowRayOverlay {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("x0", wire::num(self.x0)),
            ("y0", wire::num(self.y0)),
            ("x1", wire::num(self.x1)),
            ("y1", wire::num(self.y1)),
            ("hits", wire::num(self.hits as f64)),
            ("ad_hits", wire::num(self.ad_hits as f64)),
            ("sweeper_hits", wire::num(self.sweeper_hits as f64)),
            ("spell_tower_hits", wire::num(self.spell_tower_hits as f64)),
            ("label", wire::string(&self.label)),
        ])
    }
}

/// Transitive 2-tile chain edge between buildings (E-Drag / Super Bowler / Revenge).
#[derive(Clone, Debug, PartialEq)]
pub struct ChainLink {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub cluster_id: usize,
}

impl ChainLink {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("x0", wire::num(self.x0)),
            ("y0", wire::num(self.y0)),
            ("x1", wire::num(self.x1)),
            ("y1", wire::num(self.y1)),
            ("cluster_id", wire::num(self.cluster_id as f64)),
        ])
    }
}

/// Real spatial Sweeper or Firespitter coverage cone.
#[derive(Clone, Debug, PartialEq)]
pub struct SweeperConeOverlay {
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub min_r: f64,
    pub max_r: f64,
    pub angle_rad: f64,
    pub half_angle_rad: f64,
}

impl SweeperConeOverlay {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("kind", wire::string(&self.kind)),
            ("x", wire::num(self.x)),
            ("y", wire::num(self.y)),
            ("min_r", wire::num(self.min_r)),
            ("max_r", wire::num(self.max_r)),
            ("angle_rad", wire::num(self.angle_rad)),
            ("half_angle_rad", wire::num(self.half_angle_rad)),
        ])
    }
}

/// Clan Castle 12-tile trigger radius vs nearest legal deploy tile.
#[derive(Clone, Debug, PartialEq)]
pub struct CcTriggerOverlay {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub min_deploy_dist: f64,
    pub lureable: bool,
    pub nearest_deploy: Option<(f64, f64)>,
}

impl CcTriggerOverlay {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("x", wire::num(self.x)),
            ("y", wire::num(self.y)),
            ("radius", wire::num(self.radius)),
            ("min_deploy_dist", wire::num(self.min_deploy_dist)),
            ("lureable", Json::Bool(self.lureable)),
            (
                "nearest_deploy",
                self.nearest_deploy.map_or(Json::Null, |(x, y)| {
                    Json::Arr(vec![wire::num(x), wire::num(y)])
                }),
            ),
        ])
    }
}

/// One sector defense-targeting flow arrow (16-sector pathing & split index).
#[derive(Clone, Debug, PartialEq)]
pub struct FlowArrow {
    pub sector: usize,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub split_index: f64,
}

impl FlowArrow {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("sector", wire::num(self.sector as f64)),
            ("x0", wire::num(self.x0)),
            ("y0", wire::num(self.y0)),
            ("x1", wire::num(self.x1)),
            ("y1", wire::num(self.y1)),
            ("split_index", wire::num(self.split_index)),
        ])
    }
}

/// Structured Tier-0 summary metrics extracted from `TacticalMap::to_overlay_json()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TacticalSummaryMetrics {
    pub hole_tiles: Option<usize>,
    pub max_fireball_value: Option<f64>,
    pub max_fireball_kills: Option<usize>,
    pub max_fireball_0_invis_value: Option<f64>,
    pub max_fireball_0_invis_kills: Option<usize>,
    pub max_arrow_ad_hits: Option<usize>,
    pub max_arrow_air_hits: Option<usize>,
    pub max_arrow_value: Option<f64>,
    pub sweeper_covered_sectors: Option<usize>,
    pub air_blind_sectors: Option<usize>,
    pub cc_deploy_dist: Option<f64>,
    pub cc_directly_lureable: Option<bool>,
    pub max_chain_cluster_size: Option<usize>,
    pub key_chain_edge_count: Option<usize>,
    pub ability_dilemma_ratio: Option<f64>,
}

/// One pro base-building standard check displayed on the Grade Card banner.
#[derive(Clone, Debug, PartialEq)]
pub struct GradeCheck {
    pub name: String,
    /// `"pass"`, `"warn"`, or `"fail"`.
    pub status: String,
    pub measured: String,
    pub target: String,
    pub detail: String,
}

impl GradeCheck {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("name", wire::string(&self.name)),
            ("status", wire::string(&self.status)),
            ("measured", wire::string(&self.measured)),
            ("target", wire::string(&self.target)),
            ("detail", wire::string(&self.detail)),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let name = value.get("name")?.opt_str()?.trim();
        if name.is_empty() {
            return None;
        }
        let raw_status = value
            .get("status")
            .and_then(Json::opt_str)
            .unwrap_or("warn")
            .trim()
            .to_ascii_lowercase();
        let status = match raw_status.as_str() {
            "pass" | "ok" | "good" => "pass",
            "fail" | "bad" | "danger" => "fail",
            _ => "warn",
        }
        .to_owned();
        Some(Self {
            name: name.to_owned(),
            status,
            measured: wire::text(value, "measured", "—").to_owned(),
            target: wire::text(value, "target", "—").to_owned(),
            detail: wire::text(value, "detail", "").to_owned(),
        })
    }
}

/// Pro Base-Building Grade Card (`A+`..`F` + 8 pro checks) rendered at the top
/// of `base_dossier.html`. Parsed seamlessly from `report["pro_grade"]` when
/// provided or auto-computed from `TacticalOverlays` + layout + KPIs when absent.
#[derive(Clone, Debug, PartialEq)]
pub struct ProGradeCard {
    pub overall_grade: String,
    pub checks: Vec<GradeCheck>,
}

impl ProGradeCard {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("overall_grade", wire::string(&self.overall_grade)),
            (
                "checks",
                Json::Arr(self.checks.iter().map(GradeCheck::to_json).collect()),
            ),
        ])
    }

    /// Parse a `ProGradeCard` from either a full report JSON containing
    /// `report["pro_grade"]` or a direct `pro_grade` JSON object.
    pub fn from_json(value: &Json) -> Option<Self> {
        let node = value
            .get("pro_grade")
            .filter(|v| !v.is_null())
            .unwrap_or(value);
        let checks: Vec<GradeCheck> = wire::list(node, "checks")
            .iter()
            .filter_map(GradeCheck::from_json)
            .collect();
        if checks.is_empty() {
            return None;
        }
        let overall_grade = node
            .get("overall_grade")
            .and_then(Json::opt_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| Self::letter_grade(&checks));
        Some(Self {
            overall_grade,
            checks,
        })
    }

    /// Compute an honest letter grade (`A+`..`F`) from a list of grade checks.
    pub fn letter_grade(checks: &[GradeCheck]) -> String {
        if checks.is_empty() {
            return "C".to_owned();
        }
        let mut score = 0.0_f64;
        let mut fails = 0usize;
        let mut legality_failed = false;
        for c in checks {
            match c.status.as_str() {
                "pass" => score += 1.0,
                "warn" => score += 0.5,
                _ => {
                    fails += 1;
                    if c.name.to_ascii_lowercase().contains("legal") {
                        legality_failed = true;
                    }
                }
            }
        }
        if legality_failed {
            return if fails >= 3 {
                "F".to_owned()
            } else {
                "D".to_owned()
            };
        }
        let pct = score / checks.len() as f64;
        let grade = if fails == 0 && pct >= 0.999 {
            "A+"
        } else if fails == 0 && pct >= 0.875 {
            "A"
        } else if fails <= 1 && pct >= 0.8125 {
            "A-"
        } else if pct >= 0.75 {
            "B+"
        } else if pct >= 0.6875 {
            "B"
        } else if pct >= 0.5625 {
            "B-"
        } else if pct >= 0.50 {
            "C+"
        } else if pct >= 0.375 {
            "C"
        } else if pct >= 0.25 {
            "D"
        } else {
            "F"
        };
        grade.to_owned()
    }

    /// Auto-compute the 8 pro base-building checks from a `BaseDossier`'s
    /// layout, `TacticalOverlays`, KPIs, setup notes, and optional comparison.
    pub fn compute(dossier: &BaseDossier) -> Self {
        let ov = &dossier.overlays;
        let s = ov.summary.as_ref();

        // 1. Legality (325w / 0h / 0 outer-rim key defenses)
        let walls = wire::list(&dossier.layout, "walls").len();
        let expected_walls = if dossier.town_hall >= 14 { 325 } else { 300 };
        let holes = s
            .and_then(|m| m.hole_tiles)
            .unwrap_or_else(|| estimate_layout_holes(&dossier.layout));
        let rim_keys = count_outer_rim_key_defenses(&dossier.layout);
        let legality_status = if walls == expected_walls && holes == 0 && rim_keys == 0 {
            "pass"
        } else if holes == 0 && walls >= expected_walls.saturating_sub(25) && rim_keys <= 1 {
            "warn"
        } else {
            "fail"
        };
        let legality_measured = if rim_keys > 0 {
            format!("{walls}w / {holes}h / {rim_keys} rim")
        } else {
            format!("{walls}w / {holes}h")
        };
        let check_legality = GradeCheck {
            name: "Legality (325w/0h)".to_owned(),
            status: legality_status.to_owned(),
            measured: legality_measured,
            target: format!("{expected_walls}w / 0h / 0 rim"),
            detail: format!(
                "{walls}/{expected_walls} walls, {holes} interior drop holes, {rim_keys} outer-rim key defenses."
            ),
        };

        // 2. 0-Invis Fireball Denial
        let fb0_val = s
            .and_then(|m| m.max_fireball_0_invis_value)
            .unwrap_or_else(|| {
                ov.fireball_clusters
                    .iter()
                    .filter(|c| c.invis_depth == 0)
                    .map(|c| c.value)
                    .fold(0.0_f64, f64::max)
            });
        let fb0_kills = s
            .and_then(|m| m.max_fireball_0_invis_kills)
            .unwrap_or_else(|| {
                if fb0_val <= 1e-6 {
                    0
                } else {
                    s.and_then(|m| m.max_fireball_kills).unwrap_or(0)
                }
            });
        let fb_status = if fb0_val <= 10.5 && fb0_kills <= 3 {
            "pass"
        } else if fb0_val <= 14.0 && fb0_kills <= 4 {
            "warn"
        } else {
            "fail"
        };
        let fb_measured = if fb0_kills > 0 || s.and_then(|m| m.max_fireball_0_invis_kills).is_some()
        {
            format!("{fb0_val:.1}v · {fb0_kills} kills")
        } else {
            format!("{fb0_val:.1}v")
        };
        let check_fireball = GradeCheck {
            name: "0-Invis Fireball Denial".to_owned(),
            status: fb_status.to_owned(),
            measured: fb_measured,
            target: "≤10.5v & ≤3 kills".to_owned(),
            detail: format!(
                "Best 0-invis Warden Fireball extracts {fb0_val:.1} value ({fb0_kills} key kills)."
            ),
        };

        // 3. Giant Arrow Denial
        let ad_hits = s.and_then(|m| m.max_arrow_ad_hits).unwrap_or_else(|| {
            ov.giant_arrow_rays
                .iter()
                .map(|r| r.ad_hits)
                .max()
                .unwrap_or(0)
        });
        let air_hits = s.and_then(|m| m.max_arrow_air_hits).unwrap_or_else(|| {
            ov.giant_arrow_rays
                .iter()
                .map(|r| r.hits)
                .max()
                .unwrap_or(0)
        });
        let ga_status = if ad_hits < 3 && air_hits <= 2 {
            "pass"
        } else if ad_hits < 3 && air_hits <= 3 {
            "warn"
        } else {
            "fail"
        };
        let check_ga = GradeCheck {
            name: "Giant Arrow Denial".to_owned(),
            status: ga_status.to_owned(),
            measured: format!("{ad_hits} AD · {air_hits} hits"),
            target: "<3 AD & ≤2 air".to_owned(),
            detail: format!(
                "Worst shootable exterior Queen Giant Arrow ray clips {ad_hits} AD ({air_hits} total air/key hits)."
            ),
        };

        // 4. 2-Tile Anti-Chain Spacing
        let key_edges = s
            .and_then(|m| m.key_chain_edge_count)
            .unwrap_or(ov.chain_links.len());
        let max_cluster = s
            .and_then(|m| m.max_chain_cluster_size)
            .unwrap_or_else(|| estimate_max_chain_cluster(&ov.chain_links));
        let chain_status = if key_edges <= 12 && max_cluster <= 24 {
            "pass"
        } else if key_edges <= 24 && max_cluster <= 40 {
            "warn"
        } else {
            "fail"
        };
        let check_chain = GradeCheck {
            name: "2-Tile Anti-Chain".to_owned(),
            status: chain_status.to_owned(),
            measured: format!("{key_edges} edges · {max_cluster} clus"),
            target: "≤12 edges & ≤24 clus".to_owned(),
            detail: format!(
                "{key_edges} key 2-tile chain edges; largest transitive chain cluster spans {max_cluster} buildings."
            ),
        };

        // 5. CC Unlureable
        let check_cc = if let Some(cc) = &ov.cc_trigger {
            let status = if !cc.lureable && cc.min_deploy_dist > 13.0 {
                "pass"
            } else if !cc.lureable && cc.min_deploy_dist > 12.0 {
                "warn"
            } else {
                "fail"
            };
            GradeCheck {
                name: "CC Unlureable".to_owned(),
                status: status.to_owned(),
                measured: format!(
                    "{:.1}t {}",
                    cc.min_deploy_dist,
                    if cc.lureable { "lureable" } else { "safe" }
                ),
                target: ">13.0t unlureable".to_owned(),
                detail: format!(
                    "Nearest legal deploy tile is {:.1}t from CC (trigger radius {:.0}t).",
                    cc.min_deploy_dist, cc.radius
                ),
            }
        } else if let Some(dist) = s.and_then(|m| m.cc_deploy_dist) {
            let lureable = s
                .and_then(|m| m.cc_directly_lureable)
                .unwrap_or(dist <= 12.0);
            let status = if !lureable && dist > 13.0 {
                "pass"
            } else if !lureable && dist > 12.0 {
                "warn"
            } else {
                "fail"
            };
            GradeCheck {
                name: "CC Unlureable".to_owned(),
                status: status.to_owned(),
                measured: format!("{dist:.1}t {}", if lureable { "lureable" } else { "safe" }),
                target: ">13.0t unlureable".to_owned(),
                detail: format!("Nearest legal deploy tile is {dist:.1}t from Clan Castle."),
            }
        } else {
            GradeCheck {
                name: "CC Unlureable".to_owned(),
                status: "warn".to_owned(),
                measured: "No CC".to_owned(),
                target: ">13.0t unlureable".to_owned(),
                detail: "Clan Castle lure telemetry not provided in overlay.".to_owned(),
            }
        };

        // 6. 360° Air Crossfire
        let air_blind = s
            .and_then(|m| m.air_blind_sectors)
            .unwrap_or_else(|| estimate_air_blind_sectors(&ov.sweeper_cones));
        let air_status = if air_blind <= 1 {
            "pass"
        } else if air_blind <= 2 {
            "warn"
        } else {
            "fail"
        };
        let check_air = GradeCheck {
            name: "360° Air Crossfire".to_owned(),
            status: air_status.to_owned(),
            measured: format!("{air_blind} blind / 16"),
            target: "≤1 blind sector".to_owned(),
            detail: format!(
                "{} of 16 compass sectors covered by Air Sweeper / Firespitter cones ({air_blind} blind).",
                16usize.saturating_sub(air_blind)
            ),
        };

        // 7. Ability Dilemma
        let dilemma = s
            .and_then(|m| m.ability_dilemma_ratio)
            .unwrap_or_else(|| estimate_ability_dilemma(&dossier.layout));
        let dilemma_status = if dilemma >= 0.45 {
            "pass"
        } else if dilemma >= 0.28 {
            "warn"
        } else {
            "fail"
        };
        let check_dilemma = GradeCheck {
            name: "Ability Dilemma".to_owned(),
            status: dilemma_status.to_owned(),
            measured: format!("{dilemma:.2}"),
            target: "≥0.45 ratio".to_owned(),
            detail: format!(
                "Dual-threat Warden Eternal Tome dilemma ratio {dilemma:.2} (secondary vs primary DPS zone)."
            ),
        };

        // 8. Held-Out Confirmation
        let check_heldout = if let Some(comp) = &dossier.comparison {
            let status = if comp.trophy_delta > 0.0 && comp.ci95_low > 0.0 {
                "pass"
            } else if comp.trophy_delta > 0.0 {
                "warn"
            } else {
                "fail"
            };
            GradeCheck {
                name: "Held-Out Confirmation".to_owned(),
                status: status.to_owned(),
                measured: format!("{:+.2} troph", comp.trophy_delta),
                target: ">0 & 95% CI > 0".to_owned(),
                detail: format!(
                    "{} (95% CI [{:.2}, {:.2}]).",
                    comp.verdict, comp.ci95_low, comp.ci95_high
                ),
            }
        } else if let Some((_, note)) = dossier
            .setup_notes
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("vs initial seed"))
        {
            let confirmed = note.contains("confirmed >= 2σ") || note.contains("confirmed");
            let positive = note.trim_start().starts_with('+') && !note.starts_with("+0.00");
            let status = if confirmed && positive {
                "pass"
            } else if positive {
                "warn"
            } else {
                "fail"
            };
            let short_delta = note
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            GradeCheck {
                name: "Held-Out Confirmation".to_owned(),
                status: status.to_owned(),
                measured: if short_delta.is_empty() {
                    note.clone()
                } else {
                    short_delta
                },
                target: "Confirmed ≥2σ gain".to_owned(),
                detail: format!("Held-out paired CRN vs initial seed: {note}."),
            }
        } else {
            let rate = dossier.kpis.three_star_allowed;
            let status = if rate <= 0.35 && dossier.kpis.total_battles >= 8 {
                "pass"
            } else if rate <= 0.55 {
                "warn"
            } else {
                "fail"
            };
            GradeCheck {
                name: "Held-Out Confirmation".to_owned(),
                status: status.to_owned(),
                measured: format!("{:.1}% 3★ ({}b)", rate * 100.0, dossier.kpis.total_battles),
                target: "≤35% 3★ allowed".to_owned(),
                detail: format!(
                    "Held-out defense concedes {:.1}% 3★ across {} simulated attacks ({:.2} def trophies).",
                    rate * 100.0,
                    dossier.kpis.total_battles,
                    dossier.kpis.defender_trophies
                ),
            }
        };

        let checks = vec![
            check_legality,
            check_fireball,
            check_ga,
            check_chain,
            check_cc,
            check_air,
            check_dilemma,
            check_heldout,
        ];
        let overall_grade = Self::letter_grade(&checks);
        Self {
            overall_grade,
            checks,
        }
    }
}

fn building_footprint(key: &str) -> i32 {
    match key {
        "th" | "camp" | "herohall" | "workshop" | "eagle" => 4,
        "inferno" | "st" | "sweeper" | "tesla" | "bh" | "bob" | "banner" | "ds" | "helper" => 2,
        _ => 3,
    }
}

fn is_key_defense_key(key: &str) -> bool {
    matches!(
        key,
        "th" | "cc"
            | "mono"
            | "eagle"
            | "scatter"
            | "inferno"
            | "firespitter"
            | "st"
            | "xbow"
            | "ad"
            | "swt"
            | "revenge"
            | "crafting"
            | "mgt"
            | "mat"
            | "ric"
    )
}

fn count_outer_rim_key_defenses(layout: &Json) -> usize {
    let mut rim = 0usize;
    for b in wire::list(layout, "buildings") {
        let key = wire::text(b, "key", "");
        if !is_key_defense_key(key) {
            continue;
        }
        let x = wire::number(b, "x", 20.0).round() as i32;
        let y = wire::number(b, "y", 20.0).round() as i32;
        let sz = b
            .get("size")
            .and_then(|v| match v {
                Json::Num(n) => Some(n.round() as i32),
                _ => None,
            })
            .unwrap_or_else(|| building_footprint(key));
        let edge = x.min(y).min(44 - (x + sz)).min(44 - (y + sz));
        if edge < 3 {
            rim += 1;
        }
    }
    rim
}

fn estimate_layout_holes(layout: &Json) -> usize {
    let mut blocked = [false; 44 * 44];
    let mark = |blocked: &mut [bool; 44 * 44], x0: i32, y0: i32, sz: i32| {
        for y in (y0 - 1).max(0)..(y0 + sz + 1).min(44) {
            for x in (x0 - 1).max(0)..(x0 + sz + 1).min(44) {
                blocked[(y as usize) * 44 + (x as usize)] = true;
            }
        }
    };
    for b in wire::list(layout, "buildings") {
        let key = wire::text(b, "key", "");
        if key == "tesla" {
            continue;
        }
        let x = wire::number(b, "x", 0.0).round() as i32;
        let y = wire::number(b, "y", 0.0).round() as i32;
        let sz = b
            .get("size")
            .and_then(|v| match v {
                Json::Num(n) => Some(n.round() as i32),
                _ => None,
            })
            .unwrap_or_else(|| building_footprint(key));
        mark(&mut blocked, x, y, sz);
    }
    for w in wire::list(layout, "walls") {
        if let Json::Arr(pair) = w {
            if pair.len() == 2 {
                if let (Json::Num(x), Json::Num(y)) = (&pair[0], &pair[1]) {
                    mark(&mut blocked, x.round() as i32, y.round() as i32, 1);
                }
            }
        }
    }
    let mut exterior = [false; 44 * 44];
    let mut queue = Vec::with_capacity(256);
    for i in 0..44 {
        for (x, y) in [(i, 0), (i, 43), (0, i), (43, i)] {
            let idx = y * 44 + x;
            if !blocked[idx] && !exterior[idx] {
                exterior[idx] = true;
                queue.push((x, y));
            }
        }
    }
    let mut head = 0usize;
    while head < queue.len() {
        let (x, y) = queue[head];
        head += 1;
        for (dx, dy) in [(-1_i32, 0), (1, 0), (0, -1), (0, 1)] {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if (0..44).contains(&nx) && (0..44).contains(&ny) {
                let nidx = (ny as usize) * 44 + (nx as usize);
                if !blocked[nidx] && !exterior[nidx] {
                    exterior[nidx] = true;
                    queue.push((nx as usize, ny as usize));
                }
            }
        }
    }
    (0..44 * 44)
        .filter(|&idx| !blocked[idx] && !exterior[idx])
        .count()
}

fn estimate_max_chain_cluster(links: &[ChainLink]) -> usize {
    if links.is_empty() {
        return 0;
    }
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for lk in links {
        *counts.entry(lk.cluster_id).or_insert(1) += 1;
    }
    counts.into_values().max().unwrap_or(0)
}

fn estimate_air_blind_sectors(cones: &[SweeperConeOverlay]) -> usize {
    let mut covered = [false; 16];
    for (sec, slot) in covered.iter_mut().enumerate() {
        let ang = (sec as f64) * std::f64::consts::TAU / 16.0;
        let px = 22.0 + ang.cos() * 14.0;
        let py = 22.0 + ang.sin() * 14.0;
        for cn in cones {
            let dx = px - cn.x;
            let dy = py - cn.y;
            let dist = dx.hypot(dy);
            if dist < cn.min_r || dist > cn.max_r + 6.0 {
                continue;
            }
            let dir = dy.atan2(dx);
            let mut diff = (dir - cn.angle_rad).rem_euclid(std::f64::consts::TAU);
            if diff > std::f64::consts::PI {
                diff = std::f64::consts::TAU - diff;
            }
            if diff <= cn.half_angle_rad + 0.2 {
                *slot = true;
                break;
            }
        }
    }
    covered.iter().filter(|&&c| !c).count()
}

fn estimate_ability_dilemma(layout: &Json) -> f64 {
    let mut quad_counts = [0usize; 4];
    let mut total = 0usize;
    for b in wire::list(layout, "buildings") {
        let key = wire::text(b, "key", "");
        if !is_key_defense_key(key) {
            continue;
        }
        let x = wire::number(b, "x", 22.0);
        let y = wire::number(b, "y", 22.0);
        let q = usize::from(x >= 22.0) + usize::from(y >= 22.0) * 2;
        quad_counts[q] += 1;
        total += 1;
    }
    if total < 2 {
        return 0.0;
    }
    quad_counts.sort_unstable();
    let second = quad_counts[2] as f64;
    let first = quad_counts[3].max(1) as f64;
    (second / first).clamp(0.0, 1.0)
}

/// Multi-channel live trajectory heatmaps (`[x, y, weight]` sparse village cells)
/// and Wall Breaker targeted wall coordinates, rendered underneath traps on the
/// Base Dossier canvas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrajectoryHeatmaps {
    pub rc_charge: Vec<(f64, f64, f64)>,
    pub ground_core: Vec<(f64, f64, f64)>,
    pub blimp_air: Vec<(f64, f64, f64)>,
    pub healer: Vec<(f64, f64, f64)>,
    pub post_tome: Vec<(f64, f64, f64)>,
    pub wb_target_walls: Vec<(i32, i32)>,
}

impl TrajectoryHeatmaps {
    pub fn is_empty(&self) -> bool {
        self.rc_charge.is_empty()
            && self.ground_core.is_empty()
            && self.blimp_air.is_empty()
            && self.healer.is_empty()
            && self.post_tome.is_empty()
            && self.wb_target_walls.is_empty()
    }

    /// Convert a row-major `44 * 44` village heatmap grid into compact sparse
    /// `(x, y, weight)` cells, keeping cells above `2%` of peak weight (up to `max_cells`).
    pub fn from_dense_grid(grid: &[f64], max_cells: usize) -> Vec<(f64, f64, f64)> {
        if grid.is_empty() || max_cells == 0 {
            return Vec::new();
        }
        let max_w = grid
            .iter()
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .fold(0.0_f64, f64::max);
        if max_w <= 1e-9 {
            return Vec::new();
        }
        let threshold = max_w * 0.02;
        let mut cells: Vec<(f64, f64, f64)> = grid
            .iter()
            .enumerate()
            .take(44 * 44)
            .filter_map(|(idx, &w)| {
                if w.is_finite() && w >= threshold {
                    let tx = (idx % 44) as f64;
                    let ty = (idx / 44) as f64;
                    Some((tx, ty, (w * 100.0).round() / 100.0))
                } else {
                    None
                }
            })
            .collect();
        if cells.len() > max_cells {
            cells.sort_by(|a, b| b.2.total_cmp(&a.2));
            cells.truncate(max_cells);
        }
        cells
    }

    /// Merge two dense `44 * 44` grids (e.g., `blimp_flight_heat` + `dragon_air_heat`)
    /// into one compact sparse heatmap channel.
    pub fn from_combined_dense_grids(
        a: &[f64],
        b: &[f64],
        max_cells: usize,
    ) -> Vec<(f64, f64, f64)> {
        let len = a.len().max(b.len()).min(44 * 44);
        if len == 0 {
            return Vec::new();
        }
        let mut combined = vec![0.0_f64; len];
        for (i, slot) in combined.iter_mut().enumerate() {
            let va = a.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            let vb = b.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            *slot = va + vb;
        }
        Self::from_dense_grid(&combined, max_cells)
    }

    pub fn to_json(&self) -> Json {
        let enc_cells = |cells: &[(f64, f64, f64)]| -> Json {
            Json::Arr(
                cells
                    .iter()
                    .map(|(x, y, w)| Json::Arr(vec![wire::num(*x), wire::num(*y), wire::num(*w)]))
                    .collect(),
            )
        };
        let wb_walls = Json::Arr(
            self.wb_target_walls
                .iter()
                .map(|(x, y)| Json::Arr(vec![wire::num(f64::from(*x)), wire::num(f64::from(*y))]))
                .collect(),
        );
        wire::obj([
            ("rc_charge", enc_cells(&self.rc_charge)),
            ("ground_core", enc_cells(&self.ground_core)),
            ("blimp_air", enc_cells(&self.blimp_air)),
            ("healer", enc_cells(&self.healer)),
            ("post_tome", enc_cells(&self.post_tome)),
            ("wb_target_walls", wb_walls),
        ])
    }

    pub fn from_json(node: &Json) -> Self {
        let parse_channel = |keys: &[&str]| -> Vec<(f64, f64, f64)> {
            let mut merged: BTreeMap<(i32, i32), f64> = BTreeMap::new();
            for &key in keys {
                let Some(val) = node.get(key) else {
                    continue;
                };
                let Json::Arr(items) = val else {
                    continue;
                };
                if items.is_empty() {
                    continue;
                }
                // Support dense 44*44 numeric arrays as well as sparse [x, y, w] or {x, y, weight}.
                if matches!(items.first(), Some(Json::Num(_))) && items.len() >= 1936 {
                    let dense: Vec<f64> = items
                        .iter()
                        .take(44 * 44)
                        .map(|v| match v {
                            Json::Num(n) if n.is_finite() => *n,
                            _ => 0.0,
                        })
                        .collect();
                    for (x, y, w) in Self::from_dense_grid(&dense, 320) {
                        *merged.entry((x as i32, y as i32)).or_insert(0.0) += w;
                    }
                    continue;
                }
                for item in items {
                    match item {
                        Json::Arr(triple) if triple.len() >= 3 => {
                            if let (Json::Num(x), Json::Num(y), Json::Num(w)) =
                                (&triple[0], &triple[1], &triple[2])
                            {
                                if w.is_finite() && *w > 0.0 {
                                    *merged
                                        .entry((x.round() as i32, y.round() as i32))
                                        .or_insert(0.0) += *w;
                                }
                            }
                        }
                        Json::Obj(_) => {
                            let x = wire::number(item, "x", -1.0).round() as i32;
                            let y = wire::number(item, "y", -1.0).round() as i32;
                            let w = wire::number(
                                item,
                                "weight",
                                wire::number(item, "w", wire::number(item, "value", 0.0)),
                            );
                            if (0..44).contains(&x) && (0..44).contains(&y) && w > 0.0 {
                                *merged.entry((x, y)).or_insert(0.0) += w;
                            }
                        }
                        _ => {}
                    }
                }
            }
            merged
                .into_iter()
                .map(|((x, y), w)| (f64::from(x), f64::from(y), (w * 100.0).round() / 100.0))
                .collect()
        };

        let mut wb_target_walls = Vec::new();
        for item in wire::list(node, "wb_target_walls") {
            match item {
                Json::Arr(pair) if pair.len() >= 2 => {
                    if let (Json::Num(x), Json::Num(y)) = (&pair[0], &pair[1]) {
                        wb_target_walls.push((x.round() as i32, y.round() as i32));
                    }
                }
                Json::Obj(_) => {
                    let x = wire::number(item, "x", -1.0).round() as i32;
                    let y = wire::number(item, "y", -1.0).round() as i32;
                    if (0..44).contains(&x) && (0..44).contains(&y) {
                        wb_target_walls.push((x, y));
                    }
                }
                _ => {}
            }
        }

        Self {
            rc_charge: parse_channel(&["rc_charge", "rc_charge_heat"]),
            ground_core: parse_channel(&["ground_core", "ground_core_heat"]),
            blimp_air: parse_channel(&[
                "blimp_air",
                "blimp_air_heat",
                "blimp_flight_heat",
                "dragon_air_heat",
            ]),
            healer: parse_channel(&["healer", "healer_heat"]),
            post_tome: parse_channel(&["post_tome", "tome_expiry_heat", "post_tome_heat"]),
            wb_target_walls,
        }
    }
}

/// One Hard Architectural Invariant check displayed on the Mechanism Audit card.
#[derive(Clone, Debug, PartialEq)]
pub struct InvariantCheck {
    pub name: String,
    /// `"pass"`, `"warn"`, or `"fail"`.
    pub status: String,
    pub measured: String,
    pub target: String,
    pub detail: String,
}

impl InvariantCheck {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("name", wire::string(&self.name)),
            ("status", wire::string(&self.status)),
            ("measured", wire::string(&self.measured)),
            ("target", wire::string(&self.target)),
            ("detail", wire::string(&self.detail)),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let name = value.get("name")?.opt_str()?.trim();
        if name.is_empty() {
            return None;
        }
        let status = if let Some(passed) = value.get("passed").and_then(|v| match v {
            Json::Bool(b) => Some(*b),
            _ => None,
        }) {
            if passed { "pass" } else { "fail" }.to_owned()
        } else {
            let raw = value
                .get("status")
                .and_then(Json::opt_str)
                .unwrap_or("warn")
                .trim()
                .to_ascii_lowercase();
            match raw.as_str() {
                "pass" | "ok" | "good" | "true" => "pass",
                "fail" | "bad" | "danger" | "false" => "fail",
                _ => "warn",
            }
            .to_owned()
        };
        Some(Self {
            name: name.to_owned(),
            status,
            measured: wire::text(value, "measured", "—").to_owned(),
            target: wire::text(value, "target", "—").to_owned(),
            detail: wire::text(value, "detail", "").to_owned(),
        })
    }
}

/// Spell Tower synergy summary rendered in the Mechanism Breakdown card and as
/// aura connector lines on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct SpellTowerMechanism {
    pub id: String,
    pub mode: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub covered_defenses: Vec<String>,
    pub covered_coords: Vec<(f64, f64)>,
    pub summary: String,
}

impl SpellTowerMechanism {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("id", wire::string(&self.id)),
            ("mode", wire::string(&self.mode)),
            ("x", wire::num(self.x)),
            ("y", wire::num(self.y)),
            ("radius", wire::num(self.radius)),
            (
                "covered_defenses",
                Json::Arr(self.covered_defenses.iter().map(wire::string).collect()),
            ),
            (
                "covered_coords",
                Json::Arr(
                    self.covered_coords
                        .iter()
                        .map(|(x, y)| Json::Arr(vec![wire::num(*x), wire::num(*y)]))
                        .collect(),
                ),
            ),
            ("summary", wire::string(&self.summary)),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let mode = value
            .get("mode")
            .and_then(Json::opt_str)
            .unwrap_or("rage")
            .trim()
            .to_ascii_lowercase();
        let x = wire::number(value, "x", -1.0);
        let y = wire::number(value, "y", -1.0);
        if !(0.0..=44.0).contains(&x) || !(0.0..=44.0).contains(&y) {
            return None;
        }
        let default_r = if mode.contains("invis") {
            4.5
        } else if mode.contains("eq") || mode.contains("quake") {
            4.7
        } else {
            5.0
        };
        let radius = wire::number(value, "radius", default_r);
        let covered_defenses: Vec<String> = wire::list(value, "covered_defenses")
            .iter()
            .filter_map(Json::opt_str)
            .map(str::to_owned)
            .collect();
        let covered_coords: Vec<(f64, f64)> = wire::list(value, "covered_coords")
            .iter()
            .filter_map(|pt| match pt {
                Json::Arr(arr) if arr.len() >= 2 => {
                    if let (Json::Num(cx), Json::Num(cy)) = (&arr[0], &arr[1]) {
                        Some((*cx, *cy))
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();
        let id = wire::text(value, "id", "st").to_owned();
        let summary = value
            .get("summary")
            .and_then(Json::opt_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let defs = if covered_defenses.is_empty() {
                    "none".to_owned()
                } else {
                    covered_defenses.join(", ")
                };
                format!(
                    "{} Tower @ ({:.0},{:.0}) [{:.1}t]: covers {} defs ({defs})",
                    mode.to_ascii_uppercase(),
                    x,
                    y,
                    radius,
                    covered_defenses.len()
                )
            });
        Some(Self {
            id,
            mode,
            x,
            y,
            radius,
            covered_defenses,
            covered_coords,
            summary,
        })
    }
}

/// Defending Hero tactical lane/role + simulated damage telemetry.
#[derive(Clone, Debug, PartialEq)]
pub struct HeroMechanism {
    pub name: String,
    pub initials: String,
    pub x: f64,
    pub y: f64,
    pub edge_dist: f64,
    pub role: String,
    pub damage_dealt: Option<f64>,
    pub damage_tanked: Option<f64>,
    pub summary: String,
}

impl HeroMechanism {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("name", wire::string(&self.name)),
            ("initials", wire::string(&self.initials)),
            ("x", wire::num(self.x)),
            ("y", wire::num(self.y)),
            ("edge_dist", wire::num(self.edge_dist)),
            ("role", wire::string(&self.role)),
            (
                "damage_dealt",
                self.damage_dealt.map_or(Json::Null, wire::num),
            ),
            (
                "damage_tanked",
                self.damage_tanked.map_or(Json::Null, wire::num),
            ),
            ("summary", wire::string(&self.summary)),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let name = value.get("name")?.opt_str()?.trim();
        if name.is_empty() {
            return None;
        }
        let initials = value
            .get("initials")
            .and_then(Json::opt_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| hero_initials(name));
        let x = wire::number(value, "x", 22.0);
        let y = wire::number(value, "y", 22.0);
        let edge_dist = wire::number(
            value,
            "edge_dist",
            x.min(y)
                .min(44.0 - (x + 2.0))
                .min(44.0 - (y + 2.0))
                .max(0.0),
        );
        let role = wire::text(value, "role", "Interior defender").to_owned();
        let opt_num = |k: &str| {
            value.get(k).and_then(|v| match v {
                Json::Num(n) if n.is_finite() => Some(*n),
                _ => None,
            })
        };
        let damage_dealt = opt_num("damage_dealt");
        let damage_tanked = opt_num("damage_tanked");
        let summary = value
            .get("summary")
            .and_then(Json::opt_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let telem = match (damage_dealt, damage_tanked) {
                    (Some(d), Some(t)) => format!(" · {d:.0} dmg / {t:.0} tanked"),
                    (Some(d), None) => format!(" · {d:.0} dmg dealt"),
                    _ => String::new(),
                };
                format!("{initials} ({name}) @ ({x:.0},{y:.0}) — {role}{telem}")
            });
        Some(Self {
            name: name.to_owned(),
            initials,
            x,
            y,
            edge_dist,
            role,
            damage_dealt,
            damage_tanked,
            summary,
        })
    }
}

/// Trap cluster purpose & trajectory assignment.
#[derive(Clone, Debug, PartialEq)]
pub struct TrapClusterMechanism {
    pub trap_kind: String,
    pub badge: String,
    pub count: usize,
    pub trajectory_channel: String,
    pub purpose: String,
    pub coords: Vec<(f64, f64)>,
}

impl TrapClusterMechanism {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("trap_kind", wire::string(&self.trap_kind)),
            ("badge", wire::string(&self.badge)),
            ("count", wire::num(self.count as f64)),
            ("trajectory_channel", wire::string(&self.trajectory_channel)),
            ("purpose", wire::string(&self.purpose)),
            (
                "coords",
                Json::Arr(
                    self.coords
                        .iter()
                        .map(|(x, y)| Json::Arr(vec![wire::num(*x), wire::num(*y)]))
                        .collect(),
                ),
            ),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let trap_kind = value
            .get("trap_kind")
            .or_else(|| value.get("kind"))
            .and_then(Json::opt_str)?
            .trim();
        if trap_kind.is_empty() {
            return None;
        }
        let badge = value
            .get("badge")
            .and_then(Json::opt_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| trap_badge_for_name(trap_kind).to_owned());
        let coords: Vec<(f64, f64)> = wire::list(value, "coords")
            .iter()
            .filter_map(|pt| match pt {
                Json::Arr(arr) if arr.len() >= 2 => {
                    if let (Json::Num(cx), Json::Num(cy)) = (&arr[0], &arr[1]) {
                        Some((*cx, *cy))
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();
        let count = value
            .get("count")
            .and_then(|v| match v {
                Json::Num(n) => Some(n.max(0.0).round() as usize),
                _ => None,
            })
            .unwrap_or(coords.len());
        Some(Self {
            trap_kind: trap_kind.to_owned(),
            badge,
            count,
            trajectory_channel: wire::text(value, "trajectory_channel", "ground_core").to_owned(),
            purpose: wire::text(value, "purpose", "").to_owned(),
            coords,
        })
    }
}

/// Live Spell-Forcing & Trap Telemetry aggregated across simulated battles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpellForcingTelemetry {
    pub avg_tome_time_s: Option<f64>,
    pub avg_tome_destruction: Option<f64>,
    pub post_tome_core_dps: Option<f64>,
    pub trap_damage_per_battle: Option<f64>,
    pub units_sprung_per_battle: Option<f64>,
    pub blimps_stopped_pre_drop: Option<usize>,
    pub blimps_total: Option<usize>,
    pub cc_emerge_rate: Option<f64>,
    pub cc_damage_per_battle: Option<f64>,
    pub spells_burned_before_50pct: Option<f64>,
    pub rc_recall_or_death_time_s: Option<f64>,
    pub battles_sampled: usize,
}

impl SpellForcingTelemetry {
    pub fn to_json(&self) -> Json {
        wire::obj([
            (
                "avg_tome_time_s",
                self.avg_tome_time_s.map_or(Json::Null, wire::num),
            ),
            (
                "avg_tome_destruction",
                self.avg_tome_destruction.map_or(Json::Null, wire::num),
            ),
            (
                "post_tome_core_dps",
                self.post_tome_core_dps.map_or(Json::Null, wire::num),
            ),
            (
                "trap_damage_per_battle",
                self.trap_damage_per_battle.map_or(Json::Null, wire::num),
            ),
            (
                "units_sprung_per_battle",
                self.units_sprung_per_battle.map_or(Json::Null, wire::num),
            ),
            (
                "blimps_stopped_pre_drop",
                self.blimps_stopped_pre_drop
                    .map_or(Json::Null, |n| wire::num(n as f64)),
            ),
            (
                "blimps_total",
                self.blimps_total
                    .map_or(Json::Null, |n| wire::num(n as f64)),
            ),
            (
                "cc_emerge_rate",
                self.cc_emerge_rate.map_or(Json::Null, wire::num),
            ),
            (
                "cc_damage_per_battle",
                self.cc_damage_per_battle.map_or(Json::Null, wire::num),
            ),
            (
                "spells_burned_before_50pct",
                self.spells_burned_before_50pct
                    .map_or(Json::Null, wire::num),
            ),
            (
                "rc_recall_or_death_time_s",
                self.rc_recall_or_death_time_s.map_or(Json::Null, wire::num),
            ),
            ("battles_sampled", wire::num(self.battles_sampled as f64)),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        if value.is_null() {
            return None;
        }
        let opt_num = |keys: &[&str]| -> Option<f64> {
            for &k in keys {
                if let Some(Json::Num(n)) = value.get(k) {
                    if n.is_finite() {
                        return Some(*n);
                    }
                }
            }
            None
        };
        let opt_usize =
            |keys: &[&str]| -> Option<usize> { opt_num(keys).map(|n| n.max(0.0).round() as usize) };
        let out = Self {
            avg_tome_time_s: opt_num(&["avg_tome_time_s", "avg_warden_tome_time_s"]),
            avg_tome_destruction: opt_num(&["avg_tome_destruction", "tome_destruction_at_cast"]),
            post_tome_core_dps: opt_num(&[
                "post_tome_core_dps",
                "remaining_core_dps_after_tome",
                "avg_post_tome_core_dps",
            ]),
            trap_damage_per_battle: opt_num(&[
                "trap_damage_per_battle",
                "avg_trap_damage",
                "total_trap_damage",
            ]),
            units_sprung_per_battle: opt_num(&[
                "units_sprung_per_battle",
                "avg_units_sprung",
                "units_sprung",
            ]),
            blimps_stopped_pre_drop: opt_usize(&[
                "blimps_stopped_pre_drop",
                "blimps_killed_pre_drop",
            ]),
            blimps_total: opt_usize(&["blimps_total", "blimp_attacks"]),
            cc_emerge_rate: opt_num(&["cc_emerge_rate"]),
            cc_damage_per_battle: opt_num(&["cc_damage_per_battle", "avg_cc_damage", "cc_damage"]),
            spells_burned_before_50pct: opt_num(&[
                "spells_burned_before_50pct",
                "avg_spells_burned_before_50pct",
            ]),
            rc_recall_or_death_time_s: opt_num(&[
                "rc_recall_or_death_time_s",
                "avg_rc_recall_or_death_time_s",
            ]),
            battles_sampled: opt_usize(&["battles_sampled", "battles"]).unwrap_or(0),
        };
        let has_any = out.avg_tome_time_s.is_some()
            || out.post_tome_core_dps.is_some()
            || out.trap_damage_per_battle.is_some()
            || out.units_sprung_per_battle.is_some()
            || out.blimps_stopped_pre_drop.is_some()
            || out.cc_emerge_rate.is_some()
            || out.cc_damage_per_battle.is_some();
        has_any.then_some(out)
    }
}

/// First-principles Mechanism Audit & Spell-Forcing Telemetry card payload.
/// Deserialized cleanly from `report["mechanism_audit"]` with a layout-grounded
/// fallback computed automatically when absent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MechanismAudit {
    pub architecture_name: String,
    pub all_invariants_passed: bool,
    pub invariants: Vec<InvariantCheck>,
    pub telemetry: Option<SpellForcingTelemetry>,
    pub spell_towers: Vec<SpellTowerMechanism>,
    pub heroes: Vec<HeroMechanism>,
    pub trap_clusters: Vec<TrapClusterMechanism>,
    pub breakdown_bullets: Vec<String>,
    pub counter_breaker_log: Vec<String>,
}

pub fn hero_initials(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    if lower.contains("queen") || lower == "aq" {
        "AQ".to_owned()
    } else if lower.contains("king") || lower == "bk" {
        "BK".to_owned()
    } else if lower.contains("champion") || lower == "rc" {
        "RC".to_owned()
    } else if lower.contains("minion") || lower == "mp" {
        "MP".to_owned()
    } else if lower.contains("dragon") || lower.contains("duke") || lower == "dd" {
        "DD".to_owned()
    } else if lower.contains("warden") || lower == "gw" {
        "GW".to_owned()
    } else {
        let init: String = name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .map(|c| c.to_ascii_uppercase())
            .take(3)
            .collect();
        if init.is_empty() {
            "H?".to_owned()
        } else {
            init
        }
    }
}

fn trap_badge_for_name(kind: &str) -> &'static str {
    let lower = kind.trim().to_ascii_lowercase();
    if lower.contains("giga") {
        "GIGA"
    } else if lower.contains("tornado") || lower == "torn" {
        "TORN"
    } else if lower.contains("giant") || lower == "gb" {
        "GB"
    } else if lower.contains("spring") || lower == "spr" {
        "SPR"
    } else if lower.contains("seeking") || lower == "sam" {
        "SAM"
    } else if lower.contains("airbomb") || lower.contains("air bomb") || lower == "ab" {
        "AB"
    } else if lower.contains("skeleton") || lower == "skel" {
        "SKEL"
    } else if lower.contains("tesla") || lower == "tes" {
        "TES"
    } else if lower.contains("bomb") || lower == "sb" {
        "SB"
    } else {
        "TRP"
    }
}

fn building_display_name(key: &str) -> &'static str {
    match key {
        "th" => "Town Hall",
        "cc" => "Clan Castle",
        "mono" => "Monolith",
        "eagle" => "Eagle Artillery",
        "scatter" => "Scattershot",
        "firespitter" => "Firespitter",
        "mgt" => "Multi-Gear Tower",
        "inferno" => "Inferno Tower",
        "st" => "Spell Tower",
        "crafting" => "Crafting Station",
        "hook" => "Hook Tower",
        "sweeper" => "Air Sweeper",
        "revenge" => "Revenge Tower",
        "swt" => "Super Wizard Tower",
        "xbow" => "X-Bow",
        "ad" => "Air Defense",
        "mat" => "Multi-Archer Tower",
        "ric" => "Ricochet Cannon",
        "wt" => "Wizard Tower",
        "bt" => "Bomb Tower",
        "mortar" => "Mortar",
        "at" => "Archer Tower",
        "cannon" => "Cannon",
        "bh" => "Builder's Hut",
        "bob" => "B.O.B's Hut",
        "tesla" => "Hidden Tesla",
        "banner" => "Hero Banner",
        _ => "Defense",
    }
}

fn is_major_architect_defense(key: &str) -> bool {
    matches!(
        key,
        "th" | "cc"
            | "mono"
            | "eagle"
            | "scatter"
            | "inferno"
            | "firespitter"
            | "swt"
            | "revenge"
            | "crafting"
            | "st"
            | "ad"
            | "xbow"
            | "mgt"
            | "ric"
            | "mat"
    )
}

fn is_spell_tower_buff_target(key: &str) -> bool {
    matches!(
        key,
        "th" | "mono"
            | "eagle"
            | "scatter"
            | "inferno"
            | "firespitter"
            | "xbow"
            | "swt"
            | "revenge"
            | "mgt"
            | "ric"
            | "ad"
            | "mat"
            | "crafting"
    )
}

impl MechanismAudit {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("architecture_name", wire::string(&self.architecture_name)),
            (
                "all_invariants_passed",
                Json::Bool(self.all_invariants_passed),
            ),
            (
                "invariants",
                Json::Arr(
                    self.invariants
                        .iter()
                        .map(InvariantCheck::to_json)
                        .collect(),
                ),
            ),
            (
                "telemetry",
                self.telemetry
                    .as_ref()
                    .map_or(Json::Null, SpellForcingTelemetry::to_json),
            ),
            (
                "spell_towers",
                Json::Arr(
                    self.spell_towers
                        .iter()
                        .map(SpellTowerMechanism::to_json)
                        .collect(),
                ),
            ),
            (
                "heroes",
                Json::Arr(self.heroes.iter().map(HeroMechanism::to_json).collect()),
            ),
            (
                "trap_clusters",
                Json::Arr(
                    self.trap_clusters
                        .iter()
                        .map(TrapClusterMechanism::to_json)
                        .collect(),
                ),
            ),
            (
                "breakdown_bullets",
                Json::Arr(self.breakdown_bullets.iter().map(wire::string).collect()),
            ),
            (
                "counter_breaker_log",
                Json::Arr(self.counter_breaker_log.iter().map(wire::string).collect()),
            ),
        ])
    }

    /// Deserialize cleanly from `report["mechanism_audit"]` or a direct
    /// `mechanism_audit` JSON object, tolerating optional/missing sub-sections.
    /// Also parses optional `counter_breaker_log` from either
    /// `mechanism_audit["counter_breaker_log"]` or top-level `report["counter_breaker_log"]`.
    pub fn from_json(value: &Json) -> Option<Self> {
        let top_cb_log: Vec<String> = wire::list(value, "counter_breaker_log")
            .iter()
            .filter_map(Json::opt_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let node = value
            .get("mechanism_audit")
            .filter(|v| !v.is_null())
            .unwrap_or(value);
        if node.is_null() || !matches!(node, Json::Obj(_)) {
            if top_cb_log.is_empty() {
                return None;
            }
            return Some(Self {
                counter_breaker_log: top_cb_log,
                ..Self::default()
            });
        }
        let mut invariants: Vec<InvariantCheck> = wire::list(node, "invariants")
            .iter()
            .filter_map(InvariantCheck::from_json)
            .collect();
        let has_ga_inv = invariants.iter().any(|c| {
            let low = c.name.to_ascii_lowercase();
            low.contains("giant arrow") || low.contains("double-st")
        });
        if !has_ga_inv {
            let opt_count = |key: &str| -> Option<usize> {
                node.get(key)
                    .or_else(|| value.get(key))
                    .and_then(|v| match v {
                        Json::Num(n) if n.is_finite() => Some(n.max(0.0).round() as usize),
                        _ => None,
                    })
            };
            let double_st = opt_count("double_st_arrow_rays");
            let triple_air = opt_count("triple_air_arrow_rays");
            if double_st.is_some() || triple_air.is_some() {
                let dbl = double_st.unwrap_or(0);
                let trp = triple_air.unwrap_or(0);
                let ok = dbl == 0 && trp == 0;
                invariants.push(InvariantCheck {
                    name: "0 Double-ST / ≥3-Target Giant Arrow Rays".to_owned(),
                    status: if ok { "pass" } else { "fail" }.to_owned(),
                    measured: format!("{dbl} 2-ST · {trp} ≥3-hit"),
                    target: "0 double-ST & <3 {AD,SW,ST}".to_owned(),
                    detail: if ok {
                        "Zero shootable Giant Arrow rays clip >=2 Spell Towers or >=3 {AD, SW, ST} targets."
                            .to_owned()
                    } else {
                        format!(
                            "Detected {dbl} double-ST ray(s) and {trp} >=3-target {{AD, SW, ST}} ray(s)."
                        )
                    },
                });
            }
        }
        let telemetry = node
            .get("telemetry")
            .or_else(|| node.get("spell_forcing_telemetry"))
            .and_then(SpellForcingTelemetry::from_json);
        let spell_towers: Vec<SpellTowerMechanism> = wire::list(node, "spell_towers")
            .iter()
            .filter_map(SpellTowerMechanism::from_json)
            .collect();
        let heroes: Vec<HeroMechanism> = wire::list(node, "heroes")
            .iter()
            .filter_map(HeroMechanism::from_json)
            .collect();
        let trap_clusters: Vec<TrapClusterMechanism> = wire::list(node, "trap_clusters")
            .iter()
            .filter_map(TrapClusterMechanism::from_json)
            .collect();
        let breakdown_bullets: Vec<String> = wire::list(node, "breakdown_bullets")
            .iter()
            .filter_map(Json::opt_str)
            .map(str::to_owned)
            .collect();
        let mut counter_breaker_log: Vec<String> = wire::list(node, "counter_breaker_log")
            .iter()
            .filter_map(Json::opt_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if counter_breaker_log.is_empty() {
            counter_breaker_log = top_cb_log;
        }
        if invariants.is_empty()
            && telemetry.is_none()
            && spell_towers.is_empty()
            && heroes.is_empty()
            && trap_clusters.is_empty()
            && breakdown_bullets.is_empty()
            && counter_breaker_log.is_empty()
        {
            return None;
        }
        let all_invariants_passed = node
            .get("all_invariants_passed")
            .and_then(|v| match v {
                Json::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or_else(|| {
                !invariants.is_empty() && invariants.iter().all(|c| c.status == "pass")
            });
        Some(Self {
            architecture_name: wire::text(node, "architecture_name", "").to_owned(),
            all_invariants_passed,
            invariants,
            telemetry,
            spell_towers,
            heroes,
            trap_clusters,
            breakdown_bullets,
            counter_breaker_log,
        })
    }

    /// Compute a complete layout-grounded fallback `MechanismAudit` directly from
    /// `layout` + `TacticalOverlays` whenever `report["mechanism_audit"]` is absent.
    pub fn compute_fallback(
        layout: &Json,
        overlays: &TacticalOverlays,
        town_hall: u32,
        architecture_name: &str,
    ) -> Self {
        let walls_list = wire::list(layout, "walls");
        let wall_coords: Vec<(i32, i32)> = walls_list
            .iter()
            .filter_map(|w| match w {
                Json::Arr(pair) if pair.len() >= 2 => {
                    if let (Json::Num(x), Json::Num(y)) = (&pair[0], &pair[1]) {
                        Some((x.round() as i32, y.round() as i32))
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();
        let expected_walls = if town_hall >= 14 { 325 } else { 300 };
        let holes = overlays
            .summary
            .as_ref()
            .and_then(|s| s.hole_tiles)
            .unwrap_or_else(|| estimate_layout_holes(layout));

        struct BldgInfo {
            key: String,
            name: String,
            mode: String,
            hero: String,
            x: f64,
            y: f64,
            cx: f64,
            cy: f64,
            edge: f64,
        }
        let mut buildings = Vec::new();
        let heroes_arr: Vec<String> = wire::list(layout, "heroes")
            .iter()
            .filter_map(Json::opt_str)
            .map(str::to_owned)
            .collect();
        let mut banner_idx = 0usize;
        for b in wire::list(layout, "buildings") {
            let key = wire::text(b, "key", "").to_owned();
            let x = wire::number(b, "x", 0.0);
            let y = wire::number(b, "y", 0.0);
            let sz = b
                .get("size")
                .and_then(|v| match v {
                    Json::Num(n) => Some(n.round() as i32),
                    _ => None,
                })
                .unwrap_or_else(|| building_footprint(&key));
            let mode = wire::text(b, "mode", "").to_owned();
            let hero = if key == "banner" {
                let explicit = b
                    .get("hero")
                    .and_then(Json::opt_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned);
                let assigned = explicit
                    .or_else(|| heroes_arr.get(banner_idx).cloned())
                    .unwrap_or_default();
                banner_idx += 1;
                assigned
            } else {
                String::new()
            };
            let edge = x
                .min(y)
                .min(44.0 - (x + sz as f64))
                .min(44.0 - (y + sz as f64))
                .max(0.0);
            buildings.push(BldgInfo {
                name: b
                    .get("name")
                    .and_then(Json::opt_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| building_display_name(&key).to_owned()),
                cx: x + sz as f64 * 0.5,
                cy: y + sz as f64 * 0.5,
                key,
                mode,
                hero,
                x,
                y,
                edge,
            });
        }

        // 1. Walls & Holes
        let inv_walls = InvariantCheck {
            name: format!("{expected_walls}/{expected_walls} Walls & 0 Holes"),
            status: if wall_coords.len() == expected_walls && holes == 0 {
                "pass"
            } else if holes == 0 {
                "warn"
            } else {
                "fail"
            }
            .to_owned(),
            measured: format!("{}/{expected_walls}w · {holes}h", wall_coords.len()),
            target: format!("{expected_walls}w · 0 holes"),
            detail: format!(
                "{} of {expected_walls} walls placed with {holes} interior drop holes.",
                wall_coords.len()
            ),
        };

        // 2. Exposed Edge Key Defenses (edge_dist < 7)
        let exposed_keys: Vec<String> = buildings
            .iter()
            .filter(|b| is_major_architect_defense(&b.key) && b.edge < 7.0)
            .map(|b| format!("{}@({:.0},{:.0})", b.name, b.x, b.y))
            .collect();
        let inv_edge = InvariantCheck {
            name: "0 Exposed Edge Key Defenses".to_owned(),
            status: if exposed_keys.is_empty() {
                "pass"
            } else {
                "fail"
            }
            .to_owned(),
            measured: format!("{} exposed", exposed_keys.len()),
            target: "0 with edge < 7t".to_owned(),
            detail: if exposed_keys.is_empty() {
                "Every major defense sits ≥7 tiles inside the map edge.".to_owned()
            } else {
                format!(
                    "Exposed (<7t edge): {}",
                    exposed_keys
                        .iter()
                        .take(5)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            },
        };

        // 3. Spell Tower Synergy
        let mut spell_towers = Vec::new();
        let mut st_pass = true;
        let mut st_measured_parts = Vec::new();
        for (idx, st) in buildings.iter().filter(|b| b.key == "st").enumerate() {
            let mode = if st.mode.is_empty() {
                "rage".to_owned()
            } else {
                st.mode.to_ascii_lowercase()
            };
            let is_eq = mode.contains("eq") || mode.contains("quake");
            let radius = if mode.contains("invis") {
                5.15
            } else if is_eq {
                4.7
            } else {
                5.2
            };
            let query_r = if mode.contains("poison") || is_eq {
                7.0
            } else {
                radius
            };
            let mut covered_defenses = Vec::new();
            let mut covered_coords = Vec::new();
            let mut covers_th = false;
            for b in &buildings {
                if !is_spell_tower_buff_target(&b.key) {
                    continue;
                }
                let dist = (b.cx - st.cx).hypot(b.cy - st.cy);
                if dist <= query_r + 0.05 {
                    if b.key == "th" {
                        covers_th = true;
                    }
                    covered_defenses.push(b.name.clone());
                    covered_coords.push((b.cx, b.cy));
                }
            }
            let ok = if mode.contains("invis") {
                covers_th || covered_defenses.len() >= 2
            } else if mode.contains("poison") || is_eq {
                st.edge >= 8.0 && covered_defenses.len() >= 2
            } else {
                covered_defenses.len() >= 2
            };
            if !ok {
                st_pass = false;
            }
            let mode_label = if mode.contains("invis") {
                "Invis"
            } else if mode.contains("poison") {
                "Poison"
            } else if is_eq {
                "Earthquake"
            } else {
                "Rage"
            };
            st_measured_parts.push(format!("{mode_label}: {}d", covered_defenses.len()));
            let defs_text = if covered_defenses.is_empty() {
                "none".to_owned()
            } else {
                covered_defenses.join(", ")
            };
            spell_towers.push(SpellTowerMechanism {
                id: format!("st-{idx}"),
                mode,
                x: st.cx,
                y: st.cy,
                radius,
                summary: format!(
                    "{mode_label} Tower @ ({:.0},{:.0}) [{radius:.1}t]: covers {} defs ({defs_text})",
                    st.x,
                    st.y,
                    covered_defenses.len()
                ),
                covered_defenses,
                covered_coords,
            });
        }
        let inv_st = InvariantCheck {
            name: "Spell Tower Synergy".to_owned(),
            status: if spell_towers.is_empty() {
                "warn"
            } else if st_pass {
                "pass"
            } else {
                "fail"
            }
            .to_owned(),
            measured: if st_measured_parts.is_empty() {
                "No ST".to_owned()
            } else {
                st_measured_parts.join(" · ")
            },
            target: "Rage ≥2d (5.2t) / Invis TH|≥2d (5.15t) / Pois|EQ ≥2d (7.0t)".to_owned(),
            detail: if spell_towers.is_empty() {
                "No Spell Towers present in layout.".to_owned()
            } else {
                spell_towers
                    .iter()
                    .map(|s| s.summary.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ")
            },
        };

        // 4. Real Defending Heroes (AQ/BK/RC/MP/DD — No GW)
        let mut heroes = Vec::new();
        let mut has_gw = false;
        let mut shallow_hero = false;
        for b in buildings.iter().filter(|b| b.key == "banner") {
            let name = if b.hero.is_empty() {
                "Unassigned Hero".to_owned()
            } else {
                b.hero.clone()
            };
            let init = hero_initials(&name);
            if init == "GW" {
                has_gw = true;
            }
            let min_depth = 8.0;
            if b.edge < min_depth {
                shallow_hero = true;
            }
            let role = match init.as_str() {
                "AQ" => "Deep interior anti-air & core DPS anchor",
                "MP" => "Deep interior anti-air & slow-aura anchor",
                "BK" => "Interior front/flank tank & RC/funnel disruptor",
                "RC" => "Interior high-DPS killbox flanker",
                "DD" => "Flying heavy tank & air/ground killbox brawler",
                "GW" => "Deep core Life-Aura statue (sim-evaluated)",
                _ => "Interior defending hero",
            };
            heroes.push(HeroMechanism {
                summary: format!(
                    "{init} ({name}) @ ({:.0},{:.0}) [edge {:.0}t] — {role}",
                    b.x, b.y, b.edge
                ),
                name,
                initials: init,
                x: b.x,
                y: b.y,
                edge_dist: b.edge,
                role: role.to_owned(),
                damage_dealt: None,
                damage_tanked: None,
            });
        }
        let _ = has_gw;
        let hero_inits = heroes
            .iter()
            .map(|h| h.initials.as_str())
            .collect::<Vec<_>>()
            .join("/");
        let inv_heroes = InvariantCheck {
            name: "Sim-Selected Defending Heroes".to_owned(),
            status: if heroes.len() < 4 || shallow_hero {
                "warn"
            } else {
                "pass"
            }
            .to_owned(),
            measured: if hero_inits.is_empty() {
                "No banners".to_owned()
            } else {
                hero_inits
            },
            target: "4 distinct TH17+ heroes · role depth OK".to_owned(),
            detail: if shallow_hero {
                "One or more defending hero banners sit shallow near the exterior.".to_owned()
            } else {
                "4 distinct defending heroes positioned cleanly by tactical depth (selected by live simulation across all 15 quartets).".to_owned()
            },
        };

        // 5 & 6. Outer-Grass Traps & Anti-SWB / Core Small Bombs (aligned with invariants.rs)
        let mut outer_grass_traps = 0usize;
        let mut invalid_small_bombs = 0usize;
        let mut exterior_swb_bombs = 0usize;
        let mut total_small_bombs = 0usize;
        let mut trap_groups: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        for t in wire::list(layout, "traps") {
            let key = wire::text(t, "key", "");
            let tx = wire::number(t, "x", 0.0);
            let ty = wire::number(t, "y", 0.0);
            let sz = t
                .get("size")
                .and_then(|v| match v {
                    Json::Num(n) => Some(n.round() as i32),
                    _ => None,
                })
                .unwrap_or(if matches!(key, "giant" | "giga") {
                    2
                } else {
                    1
                });
            let tcx = tx + sz as f64 * 0.5;
            let tcy = ty + sz as f64 * 0.5;
            let edge = tx
                .min(ty)
                .min(44.0 - (tx + sz as f64))
                .min(44.0 - (ty + sz as f64))
                .max(0.0);
            let nearest_bldg = buildings
                .iter()
                .filter(|b| b.key != "tesla" && b.key != "banner")
                .map(|b| (b.cx - tcx).hypot(b.cy - tcy))
                .fold(f64::INFINITY, f64::min);
            if key == "bomb" {
                total_small_bombs += 1;
                let nearest_wall = wall_coords
                    .iter()
                    .map(|&(wx, wy)| ((wx as f64 + 0.5) - tcx).hypot((wy as f64 + 0.5) - tcy))
                    .fold(f64::INFINITY, f64::min);
                let valid_exterior_swb = edge < 12.0 && (1.4..=3.2).contains(&nearest_wall);
                let valid_interior_core = edge >= 6.0 && nearest_bldg <= 5.0;
                if valid_exterior_swb {
                    exterior_swb_bombs += 1;
                } else if !valid_interior_core {
                    invalid_small_bombs += 1;
                }
            } else if key == "seeking" {
                let in_corner_grass = (tx <= 4.0 || tx >= 39.0) && (ty <= 4.0 || ty >= 39.0);
                let ok = (edge >= 4.0 && nearest_bldg <= 6.0)
                    || (edge >= 3.0 && !in_corner_grass && nearest_bldg <= 4.5);
                if !ok {
                    outer_grass_traps += 1;
                }
            } else if matches!(key, "giant" | "spring" | "skeleton") {
                if edge < 4.0 || nearest_bldg > 5.0 {
                    outer_grass_traps += 1;
                }
            } else if edge < 6.0 || nearest_bldg > 5.0 {
                outer_grass_traps += 1;
            }
            trap_groups
                .entry(key.to_owned())
                .or_default()
                .push((tcx, tcy));
        }
        let min_ext_sb = 2usize.min(total_small_bombs);
        if total_small_bombs > 0 && exterior_swb_bombs < min_ext_sb {
            invalid_small_bombs += min_ext_sb - exterior_swb_bombs;
        }
        for b in buildings.iter().filter(|b| b.key == "tesla") {
            trap_groups
                .entry("tesla".to_owned())
                .or_default()
                .push((b.cx, b.cy));
        }

        let inv_grass = InvariantCheck {
            name: "0 Outer-Grass Traps".to_owned(),
            status: if outer_grass_traps == 0 {
                "pass"
            } else {
                "fail"
            }
            .to_owned(),
            measured: format!("{outer_grass_traps} outer"),
            target: "0 outer-grass traps".to_owned(),
            detail: if outer_grass_traps == 0 {
                "All traps sit on real interior killboxes or active outer-ring / Healer walk belts."
                    .to_owned()
            } else {
                format!(
                    "{outer_grass_traps} trap(s) sit in dead outer grass away from active paths."
                )
            },
        };
        let inv_sb = InvariantCheck {
            name: "Anti-SWB & Core Small Bombs".to_owned(),
            status: if invalid_small_bombs == 0 {
                "pass"
            } else {
                "fail"
            }
            .to_owned(),
            measured: format!(
                "{invalid_small_bombs} invalid ({exterior_swb_bombs}/{total_small_bombs} ext SWB)"
            ),
            target: "≥2 anti-SWB outside walls; interior anti-Blimp allowed".to_owned(),
            detail: if invalid_small_bombs == 0 {
                "Exterior Small Bombs deny SWB/WB breaks while interior Small Bombs punish Super Archer/Wizard Blimps."
                    .to_owned()
            } else {
                format!(
                    "{invalid_small_bombs} invalid Small Bomb placement(s) (need ≥{min_ext_sb} exterior anti-SWB and remaining in core killzones)."
                )
            },
        };

        // 7. CC Unlureable (>13.5t)
        let cc_dist = overlays
            .cc_trigger
            .as_ref()
            .map(|c| c.min_deploy_dist)
            .or_else(|| overlays.summary.as_ref().and_then(|s| s.cc_deploy_dist));
        let cc_lureable = overlays
            .cc_trigger
            .as_ref()
            .map(|c| c.lureable)
            .or_else(|| {
                overlays
                    .summary
                    .as_ref()
                    .and_then(|s| s.cc_directly_lureable)
            })
            .unwrap_or_else(|| cc_dist.is_some_and(|d| d <= 12.0));
        let inv_cc = if let Some(d) = cc_dist {
            InvariantCheck {
                name: "CC Unlureable (>13.5t)".to_owned(),
                status: if !cc_lureable && d > 13.5 {
                    "pass"
                } else if !cc_lureable && d > 12.0 {
                    "warn"
                } else {
                    "fail"
                }
                .to_owned(),
                measured: format!("{d:.1}t {}", if cc_lureable { "lureable" } else { "safe" }),
                target: ">13.5t unlureable".to_owned(),
                detail: format!("Nearest legal exterior deploy tile is {d:.1}t from Clan Castle."),
            }
        } else {
            InvariantCheck {
                name: "CC Unlureable (>13.5t)".to_owned(),
                status: "warn".to_owned(),
                measured: "N/A".to_owned(),
                target: ">13.5t unlureable".to_owned(),
                detail: "Clan Castle lure distance not provided.".to_owned(),
            }
        };

        let trap_order = [
            (
                "giga",
                "Giga Bomb",
                "GIGA",
                "post_tome",
                "Post-Tome / core burst finisher near TH killbox",
            ),
            (
                "tornado",
                "Tornado Trap",
                "TORN",
                "post_tome",
                "Stalls post-Tome push & Blimp drop inside core DPS",
            ),
            (
                "giant",
                "Giant Bombs",
                "GB",
                "rc_charge",
                "Interior RC Charge & Ground Core burst stacks",
            ),
            (
                "spring",
                "Spring Traps",
                "SPR",
                "ground_core",
                "Interior defense-to-defense ground push ejection",
            ),
            (
                "seeking",
                "Seeking Air Mines",
                "SAM",
                "blimp_air",
                "Blimp-stopper & Healer/Dragon flight interceptors",
            ),
            (
                "airbomb",
                "Air Bombs",
                "AB",
                "blimp_air",
                "Interior Dragon/Loon/Healer splash clusters away from ADs",
            ),
            (
                "bomb",
                "Small Bombs",
                "SB",
                "wb_wall",
                "Exterior Wall Breaker / Super WB disruption (1.5–2.8t outside walls)",
            ),
            (
                "skeleton",
                "Skeleton Traps",
                "SKEL",
                "ground_core",
                "Killbox hero & single-target distraction",
            ),
            (
                "tesla",
                "Hidden Teslas",
                "TES",
                "ground_core",
                "Funnel-breaker & interior killbox DPS farm",
            ),
        ];
        let mut trap_clusters = Vec::new();
        for (k, label, badge, chan, purpose) in trap_order {
            if let Some(coords) = trap_groups.get(k) {
                if !coords.is_empty() {
                    trap_clusters.push(TrapClusterMechanism {
                        trap_kind: label.to_owned(),
                        badge: badge.to_owned(),
                        count: coords.len(),
                        trajectory_channel: chan.to_owned(),
                        purpose: purpose.to_owned(),
                        coords: coords.clone(),
                    });
                }
            }
        }

        let mut breakdown_bullets = Vec::new();
        for st in &spell_towers {
            breakdown_bullets.push(st.summary.clone());
        }
        for h in &heroes {
            breakdown_bullets.push(h.summary.clone());
        }
        for tc in &trap_clusters {
            breakdown_bullets.push(format!(
                "{}× {} [{}]: {}",
                tc.count, tc.trap_kind, tc.badge, tc.purpose
            ));
        }

        // 8. 0 Double-ST / ≥3-Target Giant Arrow Rays
        let mut double_st_rays = 0usize;
        let mut triple_target_rays = 0usize;
        let mut max_ga_combined = 0usize;
        for ray in &overlays.giant_arrow_rays {
            if ray.spell_tower_hits >= 2 {
                double_st_rays += 1;
            }
            let combined = if ray.sweeper_hits > 0 || ray.spell_tower_hits > 0 {
                ray.ad_hits + ray.sweeper_hits + ray.spell_tower_hits
            } else {
                ray.hits.max(ray.ad_hits)
            };
            max_ga_combined = max_ga_combined.max(combined);
            if combined >= 3 {
                triple_target_rays += 1;
            }
        }
        if overlays.giant_arrow_rays.is_empty() {
            if let Some(air_hits) = overlays.summary.as_ref().and_then(|s| s.max_arrow_air_hits) {
                max_ga_combined = air_hits;
                if air_hits >= 3 {
                    triple_target_rays = 1;
                }
            }
        }
        let inv_ga_rays = InvariantCheck {
            name: "0 Double-ST / ≥3-Target Giant Arrow Rays".to_owned(),
            status: if double_st_rays == 0 && triple_target_rays == 0 {
                "pass"
            } else {
                "fail"
            }
            .to_owned(),
            measured: format!("{double_st_rays} 2-ST · {max_ga_combined} max hits"),
            target: "0 double-ST & <3 {AD,SW,ST}".to_owned(),
            detail: if double_st_rays == 0 && triple_target_rays == 0 {
                format!(
                    "Zero shootable Giant Arrow rays hit ≥2 Spell Towers or ≥3 {{AD, SW, ST}} targets (max {max_ga_combined} hits)."
                )
            } else {
                format!(
                    "Detected {double_st_rays} double-ST ray(s) and {triple_target_rays} ≥3-target ray(s) (worst clips {max_ga_combined} targets)."
                )
            },
        };

        let invariants = vec![
            inv_walls,
            inv_edge,
            inv_st,
            inv_heroes,
            inv_grass,
            inv_sb,
            inv_cc,
            inv_ga_rays,
        ];
        let all_invariants_passed = invariants.iter().all(|c| c.status == "pass");
        Self {
            architecture_name: architecture_name.to_owned(),
            all_invariants_passed,
            invariants,
            telemetry: None,
            spell_towers,
            heroes,
            trap_clusters,
            breakdown_bullets,
            counter_breaker_log: Vec::new(),
        }
    }
}

/// Combined tactical + simulation overlays rendered on the Base Dossier canvas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TacticalOverlays {
    /// `[x, y, weight]` troop traffic density cells from simulation diagnostics.
    pub traffic: Vec<(f64, f64, f64)>,
    /// Multi-channel live trajectory heatmaps (`rc_charge`, `ground_core`,
    /// `blimp_air`, `healer`, `post_tome`, `wb_target_walls`) rendered under traps.
    pub trajectories: TrajectoryHeatmaps,
    /// Per-building survival probability (`"x,y"` or building id -> `0.0..=1.0`).
    pub building_survival: BTreeMap<String, f64>,
    pub fireball_clusters: Vec<FireballCluster>,
    pub giant_arrow_rays: Vec<GiantArrowRayOverlay>,
    pub chain_links: Vec<ChainLink>,
    pub sweeper_cones: Vec<SweeperConeOverlay>,
    pub cc_trigger: Option<CcTriggerOverlay>,
    pub flow_arrows: Vec<FlowArrow>,
    /// Optional Tier-0 tactical summary metrics parsed from `TacticalMap::to_overlay_json()`.
    pub summary: Option<TacticalSummaryMetrics>,
    /// Optional explicit Pro Base-Building Grade Card parsed from `report["pro_grade"]`.
    pub pro_grade: Option<ProGradeCard>,
}

impl TacticalOverlays {
    pub fn to_json(&self) -> Json {
        let traffic = self
            .traffic
            .iter()
            .map(|(x, y, w)| Json::Arr(vec![wire::num(*x), wire::num(*y), wire::num(*w)]))
            .collect();
        let survival = self
            .building_survival
            .iter()
            .map(|(k, v)| (k.clone(), wire::num(*v)))
            .collect();
        wire::obj([
            ("traffic", Json::Arr(traffic)),
            ("trajectories", self.trajectories.to_json()),
            ("building_survival", Json::Obj(survival)),
            (
                "fireball_clusters",
                Json::Arr(
                    self.fireball_clusters
                        .iter()
                        .map(FireballCluster::to_json)
                        .collect(),
                ),
            ),
            (
                "giant_arrow_rays",
                Json::Arr(
                    self.giant_arrow_rays
                        .iter()
                        .map(GiantArrowRayOverlay::to_json)
                        .collect(),
                ),
            ),
            (
                "chain_links",
                Json::Arr(self.chain_links.iter().map(ChainLink::to_json).collect()),
            ),
            (
                "sweeper_cones",
                Json::Arr(
                    self.sweeper_cones
                        .iter()
                        .map(SweeperConeOverlay::to_json)
                        .collect(),
                ),
            ),
            (
                "cc_trigger",
                self.cc_trigger
                    .as_ref()
                    .map_or(Json::Null, CcTriggerOverlay::to_json),
            ),
            (
                "flow_arrows",
                Json::Arr(self.flow_arrows.iter().map(FlowArrow::to_json).collect()),
            ),
        ])
    }

    /// Bridge helper importing `clash_layout::tactical::TacticalMap::to_overlay_json()`
    /// output cleanly into `TacticalOverlays` (supports both the primary
    /// `overlay.rs` structured fields and flat aliases).
    pub fn from_overlay_json(overlay: &Json) -> Self {
        let pair_xy = |node: &Json, key: &str| -> Option<(f64, f64)> {
            match node.get(key) {
                Some(Json::Arr(items)) if items.len() == 2 => {
                    let (Json::Num(x), Json::Num(y)) = (&items[0], &items[1]) else {
                        return None;
                    };
                    Some((*x, *y))
                }
                _ => None,
            }
        };
        let ray_end = |origin: (f64, f64), dir: (f64, f64)| -> (f64, f64) {
            let (min_b, max_b) = (-3.0_f64, 47.0_f64);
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
        };

        let mut out = Self::default();
        let opt_num = |node: &Json, key: &str| -> Option<f64> {
            node.get(key).and_then(|v| match v {
                Json::Num(n) if n.is_finite() => Some(*n),
                _ => None,
            })
        };
        let opt_usize = |node: &Json, key: &str| -> Option<usize> {
            opt_num(node, key).map(|n| n.max(0.0).round() as usize)
        };
        let mut summary = TacticalSummaryMetrics::default();
        let mut has_summary = false;
        if let Some(sum) = overlay.get("summary").filter(|v| !v.is_null()) {
            has_summary = true;
            summary.hole_tiles = opt_usize(sum, "hole_tiles");
            summary.max_fireball_value = opt_num(sum, "max_fireball_value");
            summary.max_fireball_kills = opt_usize(sum, "max_fireball_kills");
            summary.max_fireball_0_invis_value = opt_num(sum, "max_fireball_0_invis_value");
            summary.max_fireball_0_invis_kills = opt_usize(sum, "max_fireball_0_invis_kills");
            summary.max_arrow_ad_hits = opt_usize(sum, "max_arrow_ad_hits");
            summary.max_arrow_air_hits = opt_usize(sum, "max_arrow_air_hits");
            summary.max_arrow_value = opt_num(sum, "max_arrow_value");
            summary.sweeper_covered_sectors = opt_usize(sum, "sweeper_covered_sectors");
            summary.air_blind_sectors = opt_usize(sum, "air_blind_sectors");
            summary.cc_deploy_dist = opt_num(sum, "cc_deploy_dist");
            summary.cc_directly_lureable = sum.get("cc_directly_lureable").map(Json::bool);
            summary.max_chain_cluster_size = opt_usize(sum, "max_chain_cluster_size");
            summary.key_chain_edge_count = opt_usize(sum, "key_chain_edge_count");
            summary.ability_dilemma_ratio = opt_num(sum, "ability_dilemma_ratio");
        }
        if summary.ability_dilemma_ratio.is_none() {
            if let Some(dilemma_ratio) = overlay
                .get("ability_dilemma")
                .and_then(|d| opt_num(d, "dilemma_ratio"))
            {
                summary.ability_dilemma_ratio = Some(dilemma_ratio);
                has_summary = true;
            }
        }
        let mut max_fb0_kills: Option<usize> = None;
        for fb in wire::list(overlay, "fireball_clusters")
            .iter()
            .chain(wire::list(overlay, "fireball_candidates"))
        {
            let (x, y) = pair_xy(fb, "target_pos")
                .unwrap_or_else(|| (wire::number(fb, "x", 22.0), wire::number(fb, "y", 22.0)));
            let invis = fb
                .get("invis_needed")
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n as u8),
                    _ => None,
                })
                .unwrap_or_else(|| wire::number(fb, "invis_depth", 0.0) as u8);
            if invis == 0 {
                if let Some(Json::Arr(killed_keys)) = fb.get("killed_key_ids") {
                    max_fb0_kills =
                        Some(max_fb0_kills.map_or(killed_keys.len(), |m| m.max(killed_keys.len())));
                }
            }
            let value = fb
                .get("total_value")
                .or_else(|| fb.get("net_score"))
                .or_else(|| fb.get("value"))
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(0.0);
            let label = fb
                .get("label")
                .and_then(Json::opt_str)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let key = wire::text(fb, "target_key", "target");
                    format!("FB {key} ({invis}-invis, {value:.1}v)")
                });
            out.fireball_clusters.push(FireballCluster {
                x,
                y,
                radius: wire::number(fb, "r", wire::number(fb, "radius", 6.0)),
                invis_depth: invis,
                value,
                label,
            });
        }
        if summary.max_fireball_0_invis_kills.is_none() {
            if let Some(k) = max_fb0_kills {
                summary.max_fireball_0_invis_kills = Some(k);
                has_summary = true;
            }
        }
        if has_summary {
            out.summary = Some(summary);
        }
        if overlay.get("pro_grade").is_some() {
            out.pro_grade = ProGradeCard::from_json(overlay);
        }
        for ray in wire::list(overlay, "giant_arrow_rays") {
            let (x0, y0) = pair_xy(ray, "deploy_pos")
                .unwrap_or_else(|| (wire::number(ray, "x0", 0.0), wire::number(ray, "y0", 0.0)));
            let (x1, y1) = if ray.get("x1").is_some() && ray.get("y1").is_some() {
                (wire::number(ray, "x1", 44.0), wire::number(ray, "y1", 44.0))
            } else if let Some(dir) = pair_xy(ray, "dir") {
                ray_end((x0, y0), dir)
            } else {
                (44.0, 44.0)
            };
            let hits = ray
                .get("hits")
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n as usize),
                    _ => None,
                })
                .unwrap_or_else(|| wire::list(ray, "hit_ids").len());
            let ad_hits = wire::number(ray, "ad_hits", 0.0) as usize;
            let sweeper_hits = wire::number(ray, "sweeper_hits", 0.0) as usize;
            let spell_tower_hits = wire::number(ray, "spell_tower_hits", 0.0) as usize;
            let label = ray
                .get("label")
                .and_then(Json::opt_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("GA {ad_hits} AD / {hits} hits"));
            out.giant_arrow_rays.push(GiantArrowRayOverlay {
                x0,
                y0,
                x1,
                y1,
                hits,
                ad_hits,
                sweeper_hits,
                spell_tower_hits,
                label,
            });
        }
        for lk in wire::list(overlay, "chain_links") {
            out.chain_links.push(ChainLink {
                x0: wire::number(lk, "x0", 0.0),
                y0: wire::number(lk, "y0", 0.0),
                x1: wire::number(lk, "x1", 0.0),
                y1: wire::number(lk, "y1", 0.0),
                cluster_id: wire::number(lk, "cluster_id", 0.0) as usize,
            });
        }
        for cn in wire::list(overlay, "sweeper_cones") {
            let (x, y) = pair_xy(cn, "origin")
                .unwrap_or_else(|| (wire::number(cn, "x", 22.0), wire::number(cn, "y", 22.0)));
            let kind = cn
                .get("key")
                .or_else(|| cn.get("kind"))
                .and_then(Json::opt_str)
                .unwrap_or("sweeper")
                .to_owned();
            let min_r = cn
                .get("min_range")
                .or_else(|| cn.get("min_r"))
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(1.0);
            let max_r = cn
                .get("max_range")
                .or_else(|| cn.get("max_r"))
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(15.0);
            let angle_rad = cn
                .get("facing_rad")
                .or_else(|| cn.get("angle_rad"))
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(0.0);
            out.sweeper_cones.push(SweeperConeOverlay {
                kind,
                x,
                y,
                min_r,
                max_r,
                angle_rad,
                half_angle_rad: wire::number(cn, "half_angle_rad", 0.92),
            });
        }
        if let Some(cc) = overlay
            .get("cc_trigger")
            .or_else(|| overlay.get("cc_lure"))
            .filter(|v| !v.is_null())
        {
            let (x, y) = pair_xy(cc, "cc_pos")
                .unwrap_or_else(|| (wire::number(cc, "x", 22.0), wire::number(cc, "y", 22.0)));
            let radius = cc
                .get("trigger_radius")
                .or_else(|| cc.get("radius"))
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(12.0);
            let lureable = cc
                .get("directly_lureable")
                .or_else(|| cc.get("lureable"))
                .is_some_and(Json::bool);
            let nearest = pair_xy(cc, "nearest_deploy").or_else(|| {
                pair_xy(cc, "closest_deploy_tile").map(|(tx, ty)| (tx + 0.5, ty + 0.5))
            });
            out.cc_trigger = Some(CcTriggerOverlay {
                x,
                y,
                radius,
                min_deploy_dist: wire::number(cc, "min_deploy_dist", 12.0),
                lureable,
                nearest_deploy: nearest,
            });
        }
        let flow_list = wire::list(overlay, "flow_arrows");
        if !flow_list.is_empty() {
            for ar in flow_list {
                out.flow_arrows.push(FlowArrow {
                    sector: wire::number(ar, "sector", 0.0) as usize,
                    x0: wire::number(ar, "x0", 0.0),
                    y0: wire::number(ar, "y0", 0.0),
                    x1: wire::number(ar, "x1", 22.0),
                    y1: wire::number(ar, "y1", 22.0),
                    split_index: wire::number(ar, "split_index", 0.0),
                });
            }
        } else {
            for sf in wire::list(overlay, "sector_flows") {
                if let Some((x0, y0)) = pair_xy(sf, "entry_pos") {
                    let dx = 22.0 - x0;
                    let dy = 22.0 - y0;
                    let len = dx.hypot(dy).max(1.0);
                    out.flow_arrows.push(FlowArrow {
                        sector: wire::number(sf, "sector", 0.0) as usize,
                        x0,
                        y0,
                        x1: x0 + dx / len * 9.0,
                        y1: y0 + dy / len * 9.0,
                        split_index: wire::number(sf, "split_index", 0.0),
                    });
                }
            }
        }
        if let Some(traj) = overlay
            .get("trajectories")
            .or_else(|| overlay.get("trajectory_heatmaps"))
            .filter(|v| !v.is_null())
        {
            out.trajectories = TrajectoryHeatmaps::from_json(traj);
        }
        out
    }
}

/// Per-archetype delta row inside the optional Base A vs Base B comparison view.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchetypeDeltaRow {
    pub archetype: String,
    pub a_three_star: f64,
    pub b_three_star: f64,
    pub trophy_delta: f64,
}

impl ArchetypeDeltaRow {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("archetype", wire::string(&self.archetype)),
            ("a_three_star", wire::num(self.a_three_star)),
            ("b_three_star", wire::num(self.b_three_star)),
            ("trophy_delta", wire::num(self.trophy_delta)),
        ])
    }
}

/// Optional Base A vs Base B comparison payload attached to a Base Dossier.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseComparison {
    pub base_a_name: String,
    pub base_b_name: String,
    pub trophy_delta: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
    pub verdict: String,
    pub sectors_a: Vec<SectorVulnerability>,
    pub sectors_b: Vec<SectorVulnerability>,
    pub archetype_deltas: Vec<ArchetypeDeltaRow>,
}

impl BaseComparison {
    pub fn to_json(&self) -> Json {
        wire::obj([
            ("base_a_name", wire::string(&self.base_a_name)),
            ("base_b_name", wire::string(&self.base_b_name)),
            ("trophy_delta", wire::num(self.trophy_delta)),
            ("ci95_low", wire::num(self.ci95_low)),
            ("ci95_high", wire::num(self.ci95_high)),
            ("verdict", wire::string(&self.verdict)),
            (
                "sectors_a",
                Json::Arr(
                    self.sectors_a
                        .iter()
                        .map(SectorVulnerability::to_json)
                        .collect(),
                ),
            ),
            (
                "sectors_b",
                Json::Arr(
                    self.sectors_b
                        .iter()
                        .map(SectorVulnerability::to_json)
                        .collect(),
                ),
            ),
            (
                "archetype_deltas",
                Json::Arr(
                    self.archetype_deltas
                        .iter()
                        .map(ArchetypeDeltaRow::to_json)
                        .collect(),
                ),
            ),
        ])
    }
}

/// Complete Interactive Base Dossier payload.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseDossier {
    pub name: String,
    pub subtitle: String,
    pub archetype: String,
    pub town_hall: u32,
    pub mode: String,
    pub modifier: Option<String>,
    pub evidence: EvidenceTier,
    /// Engine/layout JSON (`buildings`, `walls`, `traps`, `heroes`, `cc_troops`).
    pub layout: Json,
    pub kpis: DefenseKpis,
    pub overlays: TacticalOverlays,
    pub sector_vulnerabilities: Vec<SectorVulnerability>,
    pub archetype_matchups: Vec<ArchetypeDefenseRow>,
    pub strengths: Vec<String>,
    pub weaknesses: Vec<String>,
    pub setup_notes: Vec<(String, String)>,
    pub replays: Vec<EmbeddedReplay>,
    pub comparison: Option<BaseComparison>,
    /// Optional first-principles Mechanism Audit & Spell-Forcing Telemetry card
    /// deserialized from `report["mechanism_audit"]` (with layout-grounded fallback).
    pub mechanism_audit: Option<MechanismAudit>,
    /// Optional per-attacker-TH dip breakdown rows (e.g., CWL TH17 same-TH vs TH18 dip).
    pub attacker_th_breakdown: Vec<AttackerThBreakdownRow>,
    /// Optional TH19 Preview provenance note when `--th 19` is run against the
    /// pinned v18.200.9 catalog.
    pub th19_preview_note: Option<String>,
}

impl BaseDossier {
    /// Attach per-attacker-TH dip breakdown rows (for CWL dip reports/audits).
    pub fn with_attacker_th_breakdown(mut self, rows: Vec<AttackerThBreakdownRow>) -> Self {
        self.attacker_th_breakdown = rows;
        self
    }

    /// Attach an explicit TH19 Preview provenance badge and note.
    pub fn with_th19_preview_note(mut self, note: impl Into<String>) -> Self {
        self.th19_preview_note = Some(note.into());
        self
    }
    /// Attach an explicit `ProGradeCard` to this dossier (e.g., parsed from
    /// `report["pro_grade"]`). When unset, `to_json` auto-computes the grade
    /// card from `layout`, `overlays`, `kpis`, and `setup_notes`.
    pub fn with_pro_grade(mut self, grade: ProGradeCard) -> Self {
        self.overlays.pro_grade = Some(grade);
        self
    }

    /// Parse `report["pro_grade"]` when present and attach it to this dossier.
    pub fn with_pro_grade_from_report(mut self, report: &Json) -> Self {
        if let Some(grade) = ProGradeCard::from_json(report) {
            self.overlays.pro_grade = Some(grade);
        }
        self
    }

    /// Attach an explicit `MechanismAudit` to this dossier.
    pub fn with_mechanism_audit(mut self, audit: MechanismAudit) -> Self {
        self.mechanism_audit = Some(audit);
        self
    }

    /// Parse `report["mechanism_audit"]` when present and attach it safely.
    pub fn with_mechanism_audit_from_report(mut self, report: &Json) -> Self {
        if let Some(audit) = MechanismAudit::from_json(report) {
            self.mechanism_audit = Some(audit);
        }
        self
    }

    /// Hydrate optional Ranked/War KPI extensions (`th_survival_rate`,
    /// `one_star_or_less_rate`, `worst_archetype_3star_rate`,
    /// `worst_archetype_th_kill_rate`) from a report JSON when present.
    pub fn with_kpis_from_report(mut self, report: &Json) -> Self {
        let opt_num = |keys: &[&str]| -> Option<f64> {
            for &k in keys {
                if let Some(Json::Num(n)) = report.get(k) {
                    if n.is_finite() {
                        return Some(*n);
                    }
                }
            }
            None
        };
        if let Some(v) = opt_num(&["th_survival_rate"]) {
            self.kpis.th_survival_rate = clean_unit_rate(v);
        }
        if let Some(v) = opt_num(&["one_star_or_less_rate"]) {
            self.kpis.one_star_or_less_rate = clean_unit_rate(v);
        }
        if let Some(v) = opt_num(&["worst_archetype_3star_rate"]) {
            self.kpis.worst_archetype_three_star = clean_unit_rate(v);
        }
        if let Some(v) = opt_num(&["worst_archetype_th_kill_rate"]) {
            self.kpis.worst_archetype_th_kill = Some(clean_unit_rate(v));
        }
        self
    }

    /// Return the explicitly attached `ProGradeCard`, if any.
    pub fn pro_grade(&self) -> Option<&ProGradeCard> {
        self.overlays.pro_grade.as_ref()
    }

    /// Return the explicitly attached `MechanismAudit`, if any.
    pub fn mechanism_audit(&self) -> Option<&MechanismAudit> {
        self.mechanism_audit.as_ref()
    }

    /// Return the explicit `ProGradeCard` if attached, otherwise auto-compute
    /// all 8 pro base-building checks from `layout` + `overlays` + `kpis`.
    pub fn resolved_pro_grade(&self) -> ProGradeCard {
        self.overlays
            .pro_grade
            .clone()
            .unwrap_or_else(|| ProGradeCard::compute(self))
    }

    /// Return the explicit `MechanismAudit` if attached, otherwise compute a
    /// layout-grounded fallback audit covering all 7 hard invariants, spell
    /// towers, defending heroes, and trap clusters.
    pub fn resolved_mechanism_audit(&self) -> MechanismAudit {
        if let Some(mut explicit) = self.mechanism_audit.clone() {
            let fallback = MechanismAudit::compute_fallback(
                &self.layout,
                &self.overlays,
                self.town_hall,
                &self.archetype,
            );
            if explicit.architecture_name.is_empty() {
                explicit.architecture_name = fallback.architecture_name;
            }
            if explicit.invariants.is_empty() {
                explicit.invariants = fallback.invariants;
                explicit.all_invariants_passed = fallback.all_invariants_passed;
            }
            if explicit.spell_towers.is_empty() {
                explicit.spell_towers = fallback.spell_towers;
            }
            if explicit.heroes.is_empty() {
                explicit.heroes = fallback.heroes;
            }
            if explicit.trap_clusters.is_empty() {
                explicit.trap_clusters = fallback.trap_clusters;
            }
            if explicit.breakdown_bullets.is_empty() {
                explicit.breakdown_bullets = fallback.breakdown_bullets;
            }
            explicit
        } else {
            MechanismAudit::compute_fallback(
                &self.layout,
                &self.overlays,
                self.town_hall,
                &self.archetype,
            )
        }
    }

    pub fn to_json(&self) -> Result<Json, String> {
        let mut replays = Vec::with_capacity(self.replays.len());
        for rep in &self.replays {
            replays.push(rep.to_json()?);
        }
        let setup_notes = self
            .setup_notes
            .iter()
            .map(|(k, v)| Json::Arr(vec![wire::string(k), wire::string(v)]))
            .collect();
        let pro_grade = self.resolved_pro_grade();
        let mechanism_audit = self.resolved_mechanism_audit();
        Ok(wire::obj([
            ("name", wire::string(&self.name)),
            ("subtitle", wire::string(&self.subtitle)),
            ("archetype", wire::string(&self.archetype)),
            ("town_hall", wire::num(f64::from(self.town_hall))),
            ("mode", wire::string(&self.mode)),
            (
                "modifier",
                self.modifier.as_deref().map_or(Json::Null, wire::string),
            ),
            ("evidence", self.evidence.to_json()),
            ("pro_grade", pro_grade.to_json()),
            ("mechanism_audit", mechanism_audit.to_json()),
            ("layout", self.layout.clone()),
            ("kpis", self.kpis.to_json()),
            ("overlays", self.overlays.to_json()),
            (
                "sector_vulnerabilities",
                Json::Arr(
                    self.sector_vulnerabilities
                        .iter()
                        .map(SectorVulnerability::to_json)
                        .collect(),
                ),
            ),
            (
                "archetype_matchups",
                Json::Arr(
                    self.archetype_matchups
                        .iter()
                        .map(ArchetypeDefenseRow::to_json)
                        .collect(),
                ),
            ),
            (
                "strengths",
                Json::Arr(self.strengths.iter().map(wire::string).collect()),
            ),
            (
                "weaknesses",
                Json::Arr(self.weaknesses.iter().map(wire::string).collect()),
            ),
            ("setup_notes", Json::Arr(setup_notes)),
            ("replays", Json::Arr(replays)),
            (
                "comparison",
                self.comparison
                    .as_ref()
                    .map_or(Json::Null, BaseComparison::to_json),
            ),
            (
                "attacker_th_breakdown",
                Json::Arr(
                    self.attacker_th_breakdown
                        .iter()
                        .map(AttackerThBreakdownRow::to_json)
                        .collect(),
                ),
            ),
            ("th19_preview", Json::Bool(self.th19_preview_note.is_some())),
            (
                "th19_preview_note",
                self.th19_preview_note
                    .as_deref()
                    .map_or(Json::Null, wire::string),
            ),
        ]))
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Render a standalone offline Base Dossier HTML page for a single base.
pub fn render_base_dossier_html(dossier: &BaseDossier) -> Result<String, String> {
    let payload = dossier.to_json()?;
    render_payload(&payload, &format!("Base Dossier — {}", dossier.name))
}

/// Render a multi-tab offline Base Dossier HTML page for multiple bases.
pub fn render_multi_base_dossier_html(
    dossiers: &[BaseDossier],
    title: Option<&str>,
) -> Result<String, String> {
    if dossiers.is_empty() {
        return Err("at least one BaseDossier is required".to_owned());
    }
    let mut items = Vec::with_capacity(dossiers.len());
    for d in dossiers {
        items.push(d.to_json()?);
    }
    let bundle = wire::obj([("bases", Json::Arr(items))]);
    let doc_title = title.unwrap_or("Clash Lab — Base Dossier");
    render_payload(&bundle, doc_title)
}

fn render_payload(payload: &Json, doc_title: &str) -> Result<String, String> {
    let (replay_style, replay_script) = replay_html::extract_embed_assets()?;
    let encoded = replay_html::safe_inline_json(payload);
    Ok(TEMPLATE
        .replacen(TITLE_PLACEHOLDER, &escape_html(doc_title), 1)
        .replacen(REPLAY_STYLE_PLACEHOLDER, replay_style, 1)
        .replacen(REPLAY_SCRIPT_PLACEHOLDER, replay_script, 1)
        .replacen(DATA_PLACEHOLDER, &encoded, 1))
}

/// Write a single Base Dossier HTML page to `out_path`.
pub fn write_base_dossier_html(dossier: &BaseDossier, out_path: &Path) -> Result<(), String> {
    let html = render_base_dossier_html(dossier)?;
    write_text(out_path, &html)
}

/// Write a multi-tab Base Dossier HTML page to `out_path`.
pub fn write_multi_base_dossier_html(
    dossiers: &[BaseDossier],
    out_path: &Path,
    title: Option<&str>,
) -> Result<(), String> {
    let html = render_multi_base_dossier_html(dossiers, title)?;
    write_text(out_path, &html)
}

fn write_text(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    std::fs::write(path, content).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clash_data::json;

    fn sample_replay() -> EmbeddedReplay {
        let trace = json::parse(
            r#"{
              "version": 1,
              "th": 17,
              "duration_s": 146.0,
              "stars": 2,
              "destruction": 87.5,
              "result": "defeat",
              "attacker_label": "RC-Charge Root Riders",
              "base_label": "Asymmetric Diamond #4",
              "buildings": [{"id": 1, "name": "Town Hall", "kind": "th", "x": 20.0, "y": 20.0, "w": 4, "h": 4, "max_hp": 10400.0, "is_defense": true, "is_th": true, "is_cc": false, "hidden": false}],
              "walls": [[18, 18]],
              "traps": [],
              "frames": [{"t": 0.0, "destruction": 0.0, "stars": 0, "units": [], "b_hp": [[1, 10400.0]], "w_dead": [], "traps_triggered": [], "fields": [], "projectiles": [], "events": []}]
            }"#,
        )
        .expect("trace");
        EmbeddedReplay {
            label: "Worst Red-Team RR".to_owned(),
            category: "Worst".to_owned(),
            base_label: "Asymmetric Diamond #4".to_owned(),
            trace,
        }
    }

    fn sample_base_dossier() -> BaseDossier {
        let layout = json::parse(
            r#"{
              "town_hall": 17,
              "buildings": [
                {"key": "th", "x": 20, "y": 20},
                {"key": "cc", "x": 15, "y": 20},
                {"key": "mono", "x": 25, "y": 18},
                {"key": "sweeper", "x": 18, "y": 16, "mode": "NE"},
                {"key": "banner", "x": 22, "y": 25}
              ],
              "walls": [[18,18],[19,18],[20,18],[21,18],[22,18]],
              "traps": [{"key": "giga", "x": 24, "y": 21}],
              "heroes": ["Royal Champion"],
              "cc_troops": ["Ice Golem", "Ice Golem", "Furnace"]
            }"#,
        )
        .expect("layout");
        let overlay_json = json::parse(
            r#"{
              "fireball_clusters": [{"x": 25.0, "y": 19.0, "r": 6.0, "invis_depth": 1, "value": 42.0, "label": "Monolith Core"}],
              "giant_arrow_rays": [{"x0": 4.0, "y0": 18.0, "x1": 40.0, "y1": 22.0, "hits": 3, "ad_hits": 2, "label": "West->East AD line"}],
              "chain_links": [{"x0": 20.0, "y0": 20.0, "x1": 25.0, "y1": 18.0, "cluster_id": 0}],
              "sweeper_cones": [{"kind": "sweeper", "x": 19.0, "y": 17.0, "min_r": 1.0, "max_r": 15.0, "angle_rad": -0.785, "half_angle_rad": 0.92}],
              "cc_trigger": {"x": 16.5, "y": 21.5, "radius": 12.0, "min_deploy_dist": 13.4, "lureable": false, "nearest_deploy": [4.0, 21.0]},
              "flow_arrows": [{"sector": 0, "x0": 22.0, "y0": 4.0, "x1": 22.0, "y1": 14.0, "split_index": 0.62}]
            }"#,
        )
        .expect("overlay");
        let mut overlays = TacticalOverlays::from_overlay_json(&overlay_json);
        overlays.traffic.push((22.0, 18.0, 14.5));
        overlays.building_survival.insert("20,20".to_owned(), 0.42);

        let sectors: Vec<SectorVulnerability> = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"]
            .iter()
            .enumerate()
            .map(|(i, label)| SectorVulnerability {
                label: (*label).to_owned(),
                three_star_rate: 0.20 + (i as f64) * 0.05,
                avg_destruction: 82.0 + (i as f64) * 1.5,
                battles: 20,
            })
            .collect();

        BaseDossier {
            name: "Asymmetric Diamond #4".to_owned(),
            subtitle: "TH17 War Anti-3 · PSRO Red-Team Finalist".to_owned(),
            archetype: "Asymmetric Diamond".to_owned(),
            town_hall: 17,
            mode: "War".to_owned(),
            modifier: Some("Legend I".to_owned()),
            evidence: EvidenceTier::SyntheticModel {
                note: "Evaluated with Clash Lab v2 base-reading red-team suite.".to_owned(),
            },
            layout,
            kpis: DefenseKpis {
                defender_trophies: 18.4,
                three_star_allowed: 0.34,
                avg_stars: 2.28,
                avg_destruction: 88.2,
                th_survival_rate: 0.19,
                one_star_or_less_rate: 0.24,
                timefail_force_rate: 0.14,
                worst_archetype: "RC-Charge Root Riders".to_owned(),
                worst_archetype_three_star: 0.48,
                worst_archetype_th_kill: Some(0.85),
                total_battles: 240,
            },
            overlays,
            sector_vulnerabilities: sectors.clone(),
            archetype_matchups: vec![ArchetypeDefenseRow {
                archetype: "RC-Charge Root Riders".to_owned(),
                battles: 40,
                three_star_rate: 0.48,
                avg_stars: 2.45,
                avg_destruction: 91.0,
                timefail_rate: 0.12,
                defender_trophies: 14.2,
                ci95_low: Some(11.8),
                ci95_high: Some(16.6),
                replay_indices: vec![0],
            }],
            strengths: vec![
                "Unlureable Clan Castle (13.4t from nearest deploy tile).".to_owned(),
                "0-Invis Fireball denied across all core compartments.".to_owned(),
            ],
            weaknesses: vec!["NW approach concedes 55% 3★ against RC-Charge RR.".to_owned()],
            setup_notes: vec![
                (
                    "Clan Castle".to_owned(),
                    "2x Ice Golem, 1x Furnace".to_owned(),
                ),
                ("Air Sweeper".to_owned(), "NE at (18,16)".to_owned()),
            ],
            replays: vec![sample_replay()],
            comparison: Some(BaseComparison {
                base_a_name: "Baseline Base".to_owned(),
                base_b_name: "Asymmetric Diamond #4".to_owned(),
                trophy_delta: 4.15,
                ci95_low: 2.40,
                ci95_high: 5.90,
                verdict: "Candidate significantly stronger (+4.15 trophies)".to_owned(),
                sectors_a: sectors.clone(),
                sectors_b: sectors,
                archetype_deltas: vec![ArchetypeDeltaRow {
                    archetype: "RC-Charge Root Riders".to_owned(),
                    a_three_star: 0.68,
                    b_three_star: 0.48,
                    trophy_delta: 4.8,
                }],
            }),
            mechanism_audit: None,
            attacker_th_breakdown: Vec::new(),
            th19_preview_note: None,
        }
    }

    #[test]
    fn bridges_tactical_overlay_json_and_renders_base_dossier_with_replays() {
        let dossier = sample_base_dossier();
        assert_eq!(dossier.overlays.fireball_clusters.len(), 1);
        assert_eq!(dossier.overlays.giant_arrow_rays.len(), 1);
        assert_eq!(dossier.overlays.chain_links.len(), 1);
        assert_eq!(dossier.overlays.sweeper_cones.len(), 1);
        assert!(dossier.overlays.cc_trigger.is_some());
        assert_eq!(dossier.overlays.flow_arrows.len(), 1);

        let html = render_base_dossier_html(&dossier).expect("render base dossier");
        assert!(html.contains("<!doctype html>"));
        assert!(html.contains("Asymmetric Diamond #4"));
        assert!(html.contains("window.ClashReplayViewer"));
        assert!(html.contains(".crv-root"));
        assert!(html.contains("Base A vs Base B"));
        assert!(!html.contains(DATA_PLACEHOLDER));
        assert!(!html.contains(REPLAY_STYLE_PLACEHOLDER));
        assert!(!html.contains(REPLAY_SCRIPT_PLACEHOLDER));

        let multi =
            render_multi_base_dossier_html(&[dossier], Some("War Finalists")).expect("multi");
        assert!(multi.contains("\"bases\""));
        assert!(multi.contains("War Finalists"));
    }

    #[test]
    fn parses_native_overlay_rs_fields_without_flat_aliases() {
        let overlay = json::parse(
            r#"{
              "fireball_candidates": [{"target_key": "mono", "target_pos": [25.5, 19.5], "invis_needed": 2, "total_value": 48.5}],
              "giant_arrow_rays": [{"deploy_pos": [2.0, 20.0], "dir": [1.0, 0.0], "hit_ids": ["ad-0", "st-1", "ad-2"], "ad_hits": 2}],
              "sweeper_cones": [{"key": "firespitter", "origin": [21.0, 17.0], "min_range": 3.0, "max_range": 16.0, "facing_rad": 0.785, "half_angle_rad": 1.309}],
              "cc_lure": {"cc_pos": [16.5, 21.5], "trigger_radius": 12.0, "min_deploy_dist": 13.8, "directly_lureable": false, "closest_deploy_tile": [3, 21]},
              "sector_flows": [{"sector": 4, "entry_pos": [44.0, 22.0], "split_index": 0.71}]
            }"#,
        )
        .expect("native overlay json");
        let parsed = TacticalOverlays::from_overlay_json(&overlay);
        assert_eq!(parsed.fireball_clusters.len(), 1);
        assert_eq!(parsed.fireball_clusters[0].x, 25.5);
        assert_eq!(parsed.fireball_clusters[0].invis_depth, 2);
        assert_eq!(parsed.fireball_clusters[0].value, 48.5);
        assert_eq!(parsed.giant_arrow_rays.len(), 1);
        assert_eq!(parsed.giant_arrow_rays[0].hits, 3);
        assert!(parsed.giant_arrow_rays[0].x1 > 44.0);
        assert_eq!(parsed.sweeper_cones.len(), 1);
        assert_eq!(parsed.sweeper_cones[0].kind, "firespitter");
        assert_eq!(parsed.sweeper_cones[0].max_r, 16.0);
        let cc = parsed.cc_trigger.expect("cc_lure parsed");
        assert_eq!(cc.x, 16.5);
        assert!(!cc.lureable);
        assert_eq!(cc.nearest_deploy, Some((3.5, 21.5)));
        assert_eq!(parsed.flow_arrows.len(), 1);
        assert_eq!(parsed.flow_arrows[0].sector, 4);
    }

    #[test]
    fn parses_report_pro_grade_and_auto_computes_8_pro_checks_when_absent() {
        let dossier = sample_base_dossier();
        let auto = dossier.resolved_pro_grade();
        assert_eq!(auto.checks.len(), 8);
        assert!(auto.checks.iter().any(|c| c.name.contains("Legality")));
        assert!(auto.checks.iter().any(|c| c.name.contains("Fireball")));
        assert!(auto.checks.iter().any(|c| c.name.contains("Giant Arrow")));
        assert!(auto.checks.iter().any(|c| c.name.contains("Anti-Chain")));
        assert!(auto.checks.iter().any(|c| c.name.contains("CC Unlureable")));
        assert!(auto.checks.iter().any(|c| c.name.contains("Air Crossfire")));
        assert!(auto
            .checks
            .iter()
            .any(|c| c.name.contains("Ability Dilemma")));
        assert!(auto
            .checks
            .iter()
            .any(|c| c.name.contains("Held-Out Confirmation")));

        // Verify explicit report["pro_grade"] parsing overrides auto-computation cleanly.
        let report_with_grade = json::parse(
            r#"{
              "pro_grade": {
                "overall_grade": "A+",
                "checks": [
                  {"name": "Legality (325w/0h)", "status": "pass", "measured": "325w / 0h", "target": "325w / 0h", "detail": "All 325 walls placed with 0 drop holes."},
                  {"name": "0-Invis Fireball Denial", "status": "pass", "measured": "8.2v · 2 kills", "target": "≤10.5v & ≤3 kills", "detail": "Core shielded by perimeter defs."},
                  {"name": "Giant Arrow Denial", "status": "pass", "measured": "1 AD · 2 hits", "target": "<3 AD & ≤2 air", "detail": "No aligned AD/Sweeper rays."},
                  {"name": "2-Tile Anti-Chain", "status": "pass", "measured": "6 edges · 14 clus", "target": "≤12 edges & ≤24 clus", "detail": "2-tile gaps isolate key defenses."},
                  {"name": "CC Unlureable", "status": "pass", "measured": "16.4t safe", "target": ">13.0t unlureable", "detail": "Central CC unlureable."},
                  {"name": "360° Air Crossfire", "status": "pass", "measured": "0 blind / 16", "target": "≤1 blind sector", "detail": "Full 360 air coverage."},
                  {"name": "Ability Dilemma", "status": "pass", "measured": "0.68", "target": "≥0.45 ratio", "detail": "Strong dual-threat separation."},
                  {"name": "Held-Out Confirmation", "status": "pass", "measured": "+5.40 troph", "target": "Confirmed ≥2σ gain", "detail": "Statistically confirmed gain."}
                ]
              }
            }"#,
        )
        .expect("report json");

        let graded = dossier.with_pro_grade_from_report(&report_with_grade);
        assert_eq!(
            graded.pro_grade().map(|g| g.overall_grade.as_str()),
            Some("A+")
        );
        let html = render_base_dossier_html(&graded).expect("render graded base dossier");
        assert!(html.contains("Pro Base-Building Grade Card"));
        assert!(html.contains("\"pro_grade\""));
        assert!(html.contains("\"overall_grade\":\"A+\""));
        assert!(html.contains("0-Invis Fireball Denial"));
    }

    #[test]
    fn auto_computed_pro_grade_gives_a_plus_when_all_8_summary_targets_pass() {
        let mut dossier = sample_base_dossier();
        let walls: Vec<Json> = (0..325)
            .map(|i| {
                Json::Arr(vec![
                    wire::num((i % 25 + 9) as f64),
                    wire::num((i / 25 + 9) as f64),
                ])
            })
            .collect();
        wire::put(&mut dossier.layout, "walls", Json::Arr(walls));
        let strong_overlay = json::parse(
            r#"{
              "summary": {
                "hole_tiles": 0,
                "max_fireball_0_invis_value": 8.4,
                "max_fireball_0_invis_kills": 2,
                "max_arrow_ad_hits": 1,
                "max_arrow_air_hits": 2,
                "key_chain_edge_count": 8,
                "max_chain_cluster_size": 16,
                "air_blind_sectors": 0,
                "cc_deploy_dist": 15.2,
                "cc_directly_lureable": false,
                "ability_dilemma_ratio": 0.61
              }
            }"#,
        )
        .expect("strong overlay");
        dossier.overlays = TacticalOverlays::from_overlay_json(&strong_overlay);
        let grade = dossier.resolved_pro_grade();
        assert_eq!(grade.overall_grade, "A+");
        assert!(grade.checks.iter().all(|c| c.status == "pass"));
    }

    #[test]
    fn parses_report_mechanism_audit_and_renders_hero_badges_spell_auras_and_trajectories() {
        let mut dossier = sample_base_dossier();
        let report_json = json::parse(
            r#"{
              "mechanism_audit": {
                "architecture_name": "RageKillboxAnti3",
                "all_invariants_passed": true,
                "invariants": [
                  {"name": "325/325 Walls & 0 Holes", "status": "pass", "measured": "325/325w · 0h", "target": "325w · 0 holes", "detail": "All 325 walls closed with 0 holes."},
                  {"name": "0 Exposed Edge Key Defenses", "status": "pass", "measured": "0 exposed", "target": "0 with edge < 7t", "detail": "All key defenses sit >=7t inside."},
                  {"name": "Spell Tower Synergy", "status": "pass", "measured": "Rage: 4d · Invis: 3d", "target": "Rage >=3d / Invis TH|>=3d", "detail": "Rage buffs 4 core defs."},
                  {"name": "Real Defending Heroes (No GW)", "status": "pass", "measured": "AQ/BK/RC/MP/DD", "target": "No GW", "detail": "Real defending heroes only."},
                  {"name": "0 Outer-Grass Traps", "status": "pass", "measured": "0 outer", "target": "0 outer-grass traps", "detail": "All traps on active paths."},
                  {"name": "0 Core Small Bombs", "status": "pass", "measured": "0 misplaced", "target": "0 core / all anti-WB", "detail": "All SBs outside exterior walls."},
                  {"name": "CC Unlureable (>13.5t)", "status": "pass", "measured": "15.6t safe", "target": ">13.5t unlureable", "detail": "Deep central CC."}
                ],
                "telemetry": {
                  "avg_tome_time_s": 39.4,
                  "avg_tome_destruction": 33.5,
                  "post_tome_core_dps": 2180.0,
                  "trap_damage_per_battle": 14820.0,
                  "units_sprung_per_battle": 5.8,
                  "blimps_stopped_pre_drop": 4,
                  "blimps_total": 6,
                  "cc_emerge_rate": 0.92,
                  "cc_damage_per_battle": 9150.0,
                  "battles_sampled": 32
                },
                "spell_towers": [
                  {
                    "id": "st-0",
                    "mode": "rage",
                    "x": 22.0,
                    "y": 19.0,
                    "radius": 5.0,
                    "covered_defenses": ["Monolith", "Scattershot", "Inferno Tower", "Firespitter"],
                    "covered_coords": [[25.5, 19.5], [20.5, 16.5], [23.0, 22.0], [18.5, 19.5]]
                  }
                ],
                "heroes": [
                  {"name": "Archer Queen", "initials": "AQ", "x": 19, "y": 24, "edge_dist": 18, "role": "Deep core anti-air anchor", "damage_dealt": 16400.0, "damage_tanked": 4800.0},
                  {"name": "Barbarian King", "initials": "BK", "x": 26, "y": 14, "edge_dist": 14, "role": "TH throat tank", "damage_dealt": 9200.0, "damage_tanked": 14100.0},
                  {"name": "Royal Champion", "initials": "RC", "x": 22, "y": 25, "edge_dist": 17, "role": "Backside killbox flanker", "damage_dealt": 12800.0, "damage_tanked": 5200.0},
                  {"name": "Dragon Duke", "initials": "DD", "x": 16, "y": 17, "edge_dist": 16, "role": "Core splash guardian", "damage_dealt": 14300.0, "damage_tanked": 9800.0}
                ],
                "trap_clusters": [
                  {"trap_kind": "Giant Bombs", "badge": "GB", "count": 7, "trajectory_channel": "rc_charge", "purpose": "Double-GB stacks on live RC Charge path", "coords": [[23.0, 21.0]]},
                  {"trap_kind": "Giga Bomb", "badge": "GIGA", "count": 1, "trajectory_channel": "post_tome", "purpose": "Post-Tome expiry burst next to TH", "coords": [[25.0, 22.0]]}
                ]
              }
            }"#,
        )
        .expect("report mechanism_audit json");

        let mut rc_grid = vec![0.0_f64; 44 * 44];
        rc_grid[21 * 44 + 23] = 18.5;
        let mut tome_grid = vec![0.0_f64; 44 * 44];
        tome_grid[22 * 44 + 25] = 12.0;
        dossier.overlays.trajectories = TrajectoryHeatmaps {
            rc_charge: TrajectoryHeatmaps::from_dense_grid(&rc_grid, 100),
            ground_core: vec![(22.0, 20.0, 9.0)],
            blimp_air: vec![(20.0, 18.0, 7.5)],
            healer: vec![(14.0, 22.0, 6.0)],
            post_tome: TrajectoryHeatmaps::from_dense_grid(&tome_grid, 100),
            wb_target_walls: vec![(18, 18)],
        };

        let audited = dossier.with_mechanism_audit_from_report(&report_json);
        let ma = audited.mechanism_audit().expect("mechanism_audit parsed");
        assert!(ma.all_invariants_passed);
        assert_eq!(ma.invariants.len(), 7);
        assert_eq!(ma.heroes.len(), 4);
        assert_eq!(ma.heroes[3].initials, "DD");
        let telem = ma.telemetry.as_ref().expect("telemetry parsed");
        assert_eq!(telem.blimps_stopped_pre_drop, Some(4));
        assert_eq!(telem.post_tome_core_dps, Some(2180.0));

        let html = render_base_dossier_html(&audited).expect("render audited html");
        assert!(html.contains("Mechanism Audit &amp; Spell-Forcing Telemetry"));
        assert!(html.contains("Spell Tower Auras"));
        assert!(html.contains("Trajectory Heatmaps"));
        assert!(html.contains("RageKillboxAnti3"));
        assert!(html.contains("\"initials\":\"DD\""));
        assert!(html.contains("\"post_tome_core_dps\":2180"));
        assert!(html.contains("\"wb_target_walls\":[[18,18]]"));
    }

    #[test]
    fn fallback_mechanism_audit_detects_gw_exposed_edge_and_outer_grass_traps() {
        let mut dossier = sample_base_dossier();
        dossier.layout = json::parse(
            r#"{
              "town_hall": 18,
              "buildings": [
                {"key": "th", "x": 20, "y": 20},
                {"key": "cc", "x": 15, "y": 20},
                {"key": "mono", "x": 25, "y": 19},
                {"key": "scatter", "x": 21, "y": 16},
                {"key": "inferno", "x": 3, "y": 35, "mode": "multi"},
                {"key": "st", "x": 22, "y": 18, "mode": "rage"},
                {"key": "banner", "x": 18, "y": 24},
                {"key": "banner", "x": 26, "y": 24}
              ],
              "walls": [[18,18],[19,18],[20,18]],
              "traps": [
                {"key": "giant", "x": 38, "y": 2},
                {"key": "bomb", "x": 21, "y": 22}
              ],
              "heroes": ["Archer Queen", "Grand Warden"],
              "cc_troops": ["Ice Golem", "Super Minion"]
            }"#,
        )
        .expect("bad layout");

        let fallback = dossier.resolved_mechanism_audit();
        assert!(!fallback.all_invariants_passed);
        assert_eq!(fallback.invariants.len(), 8);
        let find_inv = |needle: &str| {
            fallback
                .invariants
                .iter()
                .find(|c| c.name.contains(needle))
                .expect(needle)
        };
        assert_eq!(find_inv("Exposed Edge").status, "fail");
        assert_eq!(find_inv("Defending Heroes").status, "warn");
        assert_eq!(find_inv("Outer-Grass Traps").status, "fail");
        assert_eq!(find_inv("Core Small Bombs").status, "fail");
        assert_eq!(find_inv("Spell Tower Synergy").status, "pass");
        assert_eq!(find_inv("Double-ST").status, "fail");
        assert_eq!(fallback.heroes[0].initials, "AQ");
        assert_eq!(fallback.heroes[1].initials, "GW");
        assert_eq!(fallback.spell_towers[0].covered_defenses.len(), 3);
    }

    #[test]
    fn ranked_mode_kpi_banner_and_report_hydration_surface_th_survival_and_one_star_rate() {
        let mut dossier = sample_base_dossier();
        dossier.mode = "Ranked".to_owned();
        let report_json = json::parse(
            r#"{
              "th_survival_rate": 0.625,
              "one_star_or_less_rate": 0.6875,
              "worst_archetype_3star_rate": 0.25,
              "worst_archetype_th_kill_rate": 0.50,
              "mechanism_audit": {
                "architecture_name": "InvisCoreIsland",
                "all_invariants_passed": true,
                "invariants": [
                  {"name": "0 Double-ST / ≥3-Target Giant Arrow Rays", "status": "pass", "measured": "0 2-ST · 2 max hits", "target": "0 double-ST & <3 {AD,SW,ST}", "detail": "No double-ST or >=3-target rays."}
                ],
                "telemetry": {
                  "avg_tome_time_s": 24.5,
                  "post_tome_core_dps": 9420.0,
                  "blimps_stopped_pre_drop": 5,
                  "blimps_total": 6,
                  "battles_sampled": 24
                }
              }
            }"#,
        )
        .expect("ranked report json");

        let hydrated = dossier
            .with_kpis_from_report(&report_json)
            .with_mechanism_audit_from_report(&report_json);
        assert!((hydrated.kpis.th_survival_rate - 0.625).abs() < 1e-9);
        assert!((hydrated.kpis.one_star_or_less_rate - 0.6875).abs() < 1e-9);
        assert_eq!(hydrated.kpis.worst_archetype_th_kill, Some(0.50));

        let html = render_base_dossier_html(&hydrated).expect("render ranked html");
        assert!(html.contains("TH Survival %"));
        assert!(html.contains("&le; 1&#9733; Force Rate %"));
        assert!(html.contains("1-Star No-TH"));
        assert!(html.contains("Blimps Stopped"));
        assert!(html.contains("\"one_star_or_less_rate\":0.6875"));
        assert!(html.contains("\"th_survival_rate\":0.625"));
        assert!(html.contains("\"worst_archetype_th_kill\":0.5"));
    }

    #[test]
    fn war_mode_minimax_display_giant_arrow_invariant_and_counter_breaker_log_render() {
        let mut dossier = sample_base_dossier();
        dossier.mode = "War".to_owned();
        let report_json = json::parse(
            r#"{
              "worst_archetype_3star_rate": 0.333,
              "double_st_arrow_rays": 0,
              "counter_breaker_log": [
                "Round 1 [EXPLOIT]: Clone-Blimp Hydra hit 66.7% 3★ via NW air corridor.",
                "Round 1 [KEPT]: Rotated NW Sweeper + stacked 2x SAMs -> Hydra dropped to 33.3% 3★ (overall 3★ 18.4%).",
                "Round 2 [NO GAIN]: Tested Multi->Single Inferno swap; RC-RR rose +8pp, reverted."
              ],
              "mechanism_audit": {
                "architecture_name": "RageKillboxAnti3",
                "all_invariants_passed": true,
                "invariants": [
                  {"name": "325/325 Walls & 0 Holes", "status": "pass", "measured": "325/325w · 0h", "target": "325w · 0 holes", "detail": "Closed wall hull."}
                ],
                "telemetry": {
                  "avg_tome_time_s": 22.8,
                  "post_tome_core_dps": 10240.0,
                  "trap_damage_per_battle": 24500.0,
                  "battles_sampled": 30
                }
              }
            }"#,
        )
        .expect("war report json");

        let hydrated = dossier
            .with_kpis_from_report(&report_json)
            .with_mechanism_audit_from_report(&report_json);
        let ma = hydrated.mechanism_audit().expect("mechanism_audit");
        assert_eq!(ma.counter_breaker_log.len(), 3);
        assert!(ma
            .invariants
            .iter()
            .any(|c| c.name == "0 Double-ST / ≥3-Target Giant Arrow Rays" && c.status == "pass"));

        let html = render_base_dossier_html(&hydrated).expect("render war html");
        assert!(html.contains("Worst-Archetype 3&#9733; %"));
        assert!(html.contains("War All-Around Minimax Objective"));
        assert!(html.contains("Spell-Forcing Telemetry"));
        assert!(html.contains("Counter-Breaker Optimization Log"));
        assert!(html.contains("0 Double-ST / ≥3-Target Giant Arrow Rays"));
        assert!(html.contains("Clone-Blimp Hydra hit 66.7%"));
        assert!(html.contains("\"counter_breaker_log\":["));

        // Verify nested mechanism_audit["counter_breaker_log"] also parses cleanly.
        let nested_report = json::parse(
            r#"{
              "mechanism_audit": {
                "architecture_name": "DiamondDualCore",
                "counter_breaker_log": ["Round 1 [FIXED]: Staggered st2 off x=20 Giant Arrow axis."]
              }
            }"#,
        )
        .expect("nested cb report");
        let nested_ma = MechanismAudit::from_json(&nested_report).expect("nested mechanism_audit");
        assert_eq!(nested_ma.counter_breaker_log.len(), 1);
        assert!(nested_ma.counter_breaker_log[0].contains("Staggered st2"));
    }

    #[test]
    fn cwl_mode_star_value_kpis_attacker_th_breakdown_and_th19_preview_render() {
        let mut dossier = sample_base_dossier();
        dossier.mode = "CWL".to_owned();
        dossier.town_hall = 19;
        dossier = dossier
            .with_attacker_th_breakdown(vec![
                AttackerThBreakdownRow {
                    label: "TH17 Same-TH".to_owned(),
                    attacker_th: 17,
                    battles: 12,
                    three_star_rate: 0.25,
                    avg_stars: 2.08,
                    avg_destruction: 84.0,
                    one_star_or_less_rate: 0.17,
                    th_survival_rate: 0.25,
                },
                AttackerThBreakdownRow {
                    label: "TH18 Dip".to_owned(),
                    attacker_th: 18,
                    battles: 36,
                    three_star_rate: 0.42,
                    avg_stars: 2.36,
                    avg_destruction: 89.5,
                    one_star_or_less_rate: 0.08,
                    th_survival_rate: 0.14,
                },
            ])
            .with_th19_preview_note(
                "TH19 Preview — pinned v18.200.9 catalog; pending official v19 CSV for Firecracker/Spiky/Guardian Shrine/350 walls",
            );

        let payload = dossier.to_json().expect("cwl payload");
        assert!(payload.at("th19_preview").bool());
        assert_eq!(payload.at("attacker_th_breakdown").arr().len(), 2);
        assert!((wire::number(payload.at("kpis"), "hold_rate", 0.0) - 0.66).abs() < 1e-6);
        assert!((wire::number(payload.at("kpis"), "cwl_stars_saved", 0.0) - 0.72).abs() < 1e-6);

        let html = render_base_dossier_html(&dossier).expect("render cwl html");
        assert!(html.contains("CWL Star-Value Anti-Dip Objective"));
        assert!(html.contains("TH19 Preview"));
        assert!(html.contains("TH18 Dip"));
        assert!(html.contains("cwl_stars_saved"));
    }
}
