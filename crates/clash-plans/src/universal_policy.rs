//! Universal Parametric Attacker Policy (`UniversalPolicy`).
//!
//! Plays ANY legal `ArmyGenome` (or build JSON) against any visible `TacticalMap`
//! by composing dynamic openers, funnels, breaches, and reactive micro-control,
//! with recursive `tempo_scale` pacing overrides.

use clash_data::json::Json;
use clash_engine::layout::tactical::TacticalMap;

use crate::army_genome::ArmyGenome;
use crate::compile::Compiler;
use crate::policy::AttackerPolicy;
use crate::tactical::{synthesize_tactical_plans, TacticalCandidate, TacticalSkillTier};

#[derive(Clone, Copy, Debug)]
pub struct UniversalPolicy {
    pub skill: TacticalSkillTier,
}

impl Default for UniversalPolicy {
    fn default() -> Self {
        Self {
            skill: TacticalSkillTier::WarPro,
        }
    }
}

impl UniversalPolicy {
    pub fn propose_for_genome(
        &self,
        compiler: &Compiler<'_>,
        genome: &ArmyGenome,
        tactical_map: &TacticalMap,
        top_k: usize,
    ) -> Result<Vec<TacticalCandidate>, String> {
        let build = genome.to_build_json();
        self.propose_plans(compiler, &build, tactical_map, top_k)
    }
}

impl AttackerPolicy for UniversalPolicy {
    fn name(&self) -> &'static str {
        "universal"
    }

    fn propose_plans(
        &self,
        compiler: &Compiler<'_>,
        build: &Json,
        tactical_map: &TacticalMap,
        top_k: usize,
    ) -> Result<Vec<TacticalCandidate>, String> {
        let mut cands =
            synthesize_tactical_plans(compiler, build, tactical_map, self.skill, top_k.max(1))?;
        let tempo_scale = build
            .get("tempo_scale")
            .and_then(|v| match v {
                Json::Num(n) => Some(*n),
                _ => None,
            })
            .unwrap_or(1.0);
        if (tempo_scale - 1.0).abs() > 0.02 {
            for cand in &mut cands {
                scale_plan_delays(&mut cand.plan, tempo_scale);
            }
        }
        Ok(cands)
    }
}

/// Recursively scale timed triggers (`delay`, `t`) inside `when`/`until` (`all`/`any` trees)
/// and repeating `every` cadences, while preserving tight `< 1.0s` micro-reaction delays.
fn scale_trigger_tree(node: &mut Json, scale: f64) {
    match node {
        Json::Obj(fields) => {
            for (k, v) in fields.iter_mut() {
                if k == "delay" || k == "t" {
                    if let Json::Num(n) = v {
                        if *n >= 1.0 {
                            *n = (*n * scale * 10.0).round() / 10.0;
                        }
                    }
                } else if k == "all" || k == "any" {
                    scale_trigger_tree(v, scale);
                }
            }
        }
        Json::Arr(items) => {
            for item in items.iter_mut() {
                scale_trigger_tree(item, scale);
            }
        }
        _ => {}
    }
}

/// Apply a bounded tempo scaling factor to timed delays and cadences inside a `PlaybookPlan`.
fn scale_plan_delays(plan: &mut Json, tempo_scale: f64) {
    let scale = tempo_scale.clamp(0.70, 1.35);
    let Json::Obj(fields) = plan else {
        return;
    };
    let Some((_, Json::Arr(steps))) = fields.iter_mut().find(|(k, _)| k == "steps") else {
        return;
    };
    for step in steps {
        let Json::Obj(sfields) = step else {
            continue;
        };
        for (sk, sv) in sfields.iter_mut() {
            if sk == "when" || sk == "until" {
                scale_trigger_tree(sv, scale);
            } else if sk == "every" {
                if let Json::Num(n) = sv {
                    if *n >= 1.0 {
                        *n = (*n * scale * 10.0).round() / 10.0;
                    }
                }
            }
        }
    }
}
