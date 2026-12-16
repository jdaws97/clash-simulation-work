//! Universal Parametric Attacker Policy (`UniversalPolicy`).
//!
//! Plays ANY legal `ArmyGenome` (or build JSON) against any visible `TacticalMap`
//! by composing dynamic openers, funnels, breaches, and reactive micro-control,
//! with optional `tempo_scale` pacing overrides.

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
        let mut cands =
            synthesize_tactical_plans(compiler, &build, tactical_map, self.skill, top_k.max(1))?;
        if (genome.tempo_scale - 1.0).abs() > 0.02 {
            for cand in &mut cands {
                scale_plan_delays(&mut cand.plan, genome.tempo_scale);
            }
        }
        Ok(cands)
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
        synthesize_tactical_plans(compiler, build, tactical_map, self.skill, top_k.max(1))
    }
}

/// Apply a bounded tempo scaling factor to timed `when` delays inside a `PlaybookPlan`.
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
        if let Some((_, Json::Obj(when))) = sfields.iter_mut().find(|(k, _)| k == "when") {
            for (wk, wv) in when.iter_mut() {
                if (wk == "delay" || wk == "t") && matches!(wv, Json::Num(_)) {
                    if let Json::Num(v) = wv {
                        *v = (*v * scale * 10.0).round() / 10.0;
                    }
                }
            }
        }
    }
}
