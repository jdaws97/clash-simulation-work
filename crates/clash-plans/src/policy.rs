//! Pluggable attacker policy interface separating *what army is brought* from
//! *how it plays a visible base* (scripted tactical, neural, or search-based).

use clash_data::json::Json;
use clash_engine::layout::tactical::TacticalMap;

use crate::compile::Compiler;
use crate::tactical::{synthesize_tactical_plans, TacticalCandidate, TacticalSkillTier};

/// Visible-only attacker policy: given a scouted `TacticalMap` (zero hidden info)
/// and an army specification JSON, produces ranked candidate `PlaybookPlan` JSONs.
pub trait AttackerPolicy: Send + Sync {
    fn name(&self) -> &'static str;

    fn propose_plans(
        &self,
        compiler: &Compiler<'_>,
        build: &Json,
        tactical_map: &TacticalMap,
        top_k: usize,
    ) -> Result<Vec<TacticalCandidate>, String>;
}

/// Default tactical heuristic attacker policy backed by `clash_plans::tactical`.
#[derive(Clone, Copy, Debug)]
pub struct TacticalPolicy {
    pub skill: TacticalSkillTier,
}

impl Default for TacticalPolicy {
    fn default() -> Self {
        Self {
            skill: TacticalSkillTier::WarPro,
        }
    }
}

impl AttackerPolicy for TacticalPolicy {
    fn name(&self) -> &'static str {
        "tactical"
    }

    fn propose_plans(
        &self,
        compiler: &Compiler<'_>,
        build: &Json,
        tactical_map: &TacticalMap,
        top_k: usize,
    ) -> Result<Vec<TacticalCandidate>, String> {
        synthesize_tactical_plans(compiler, build, tactical_map, self.skill, top_k)
    }
}
