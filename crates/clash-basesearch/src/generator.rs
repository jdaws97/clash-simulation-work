//! Pluggable base-generation and behavioral-descriptor interface for
//! Quality-Diversity (MAP-Elites) and co-evolutionary base discovery.

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_layout::model::Layout;
use clash_layout::rules::BaseRules;

use crate::audit::ProHygieneReport;
use crate::genome::{ArchStyle, BaseGenome, VILLAGE};
use crate::traps::TrapTrafficHint;
use crate::{build_th17_base, BuiltTh17Base, Rng64};

/// Low-dimensional geometric behavior descriptor for MAP-Elites / diversity archives.
/// Separates *what a base looks like* from *how well it defends*, enabling search
/// across radically different topologies rather than converging on one template.
#[derive(Clone, Debug, serde::Serialize)]
pub struct BaseDescriptor {
    /// Distance of the Town Hall center from the village center (0 = centralized, ~14 = corner).
    pub th_centrality: f64,
    /// Number of enclosed wall compartments (low = open/channel, high = dense compartment grid).
    pub closed_compartments: usize,
    /// Mean radial spread of key core defenses around their centroid (compact core vs. spread).
    pub core_spread: f64,
    /// Fraction of walls used in structural enclosures vs. exterior/dead-zone features.
    pub structural_wall_ratio: f64,
}

impl BaseDescriptor {
    pub fn from_built(built: &BuiltTh17Base) -> Self {
        Self::compute(
            built.admitted.layout(),
            &built.audit,
            built.structural_walls,
        )
    }

    pub fn compute(layout: &Layout, audit: &ProHygieneReport, structural_walls: usize) -> Self {
        let mid = f64::from(VILLAGE) * 0.5;
        let mut th_centrality = 0.0;
        let mut cores = Vec::new();
        for b in &layout.buildings {
            let cx = f64::from(b.position.0) + 1.5;
            let cy = f64::from(b.position.1) + 1.5;
            if b.key == "th" {
                th_centrality = ((cx - mid).hypot(cy - mid)).clamp(0.0, 25.0);
            }
            if matches!(
                b.key.as_str(),
                "th" | "mono" | "scatter" | "inferno" | "firespitter" | "st"
            ) {
                cores.push((cx, cy));
            }
        }
        let core_spread = if cores.is_empty() {
            0.0
        } else {
            let mx = cores.iter().map(|p| p.0).sum::<f64>() / cores.len() as f64;
            let my = cores.iter().map(|p| p.1).sum::<f64>() / cores.len() as f64;
            cores
                .iter()
                .map(|p| (p.0 - mx).hypot(p.1 - my))
                .sum::<f64>()
                / cores.len() as f64
        };
        Self {
            th_centrality,
            closed_compartments: audit.closed_compartments,
            core_spread,
            structural_wall_ratio: structural_walls as f64 / 325.0,
        }
    }
}

/// Pluggable base generator contract so different representations (compartment
/// packer, freeform wall search, Voronoi, neural) can compete on the same evaluator.
pub trait BaseGenerator: Send + Sync {
    fn name(&self) -> &'static str;

    fn sample(
        &self,
        rules: &BaseRules,
        catalog: Arc<Catalog>,
        rng: &mut Rng64,
        hint: Option<&TrapTrafficHint>,
    ) -> Result<BuiltTh17Base, String>;
}

/// Default procedural TH17 constructive generator backed by `build_th17_base`.
#[derive(Clone, Copy, Debug)]
pub struct ProceduralGenerator {
    pub style: ArchStyle,
    pub include_crafting: bool,
    pub allow_eq_tower: bool,
}

impl Default for ProceduralGenerator {
    fn default() -> Self {
        Self {
            style: ArchStyle::Procedural,
            include_crafting: false,
            allow_eq_tower: true,
        }
    }
}

impl BaseGenerator for ProceduralGenerator {
    fn name(&self) -> &'static str {
        "procedural-th17"
    }

    fn sample(
        &self,
        rules: &BaseRules,
        catalog: Arc<Catalog>,
        rng: &mut Rng64,
        hint: Option<&TrapTrafficHint>,
    ) -> Result<BuiltTh17Base, String> {
        let genome = BaseGenome::random_with_opts(
            self.style,
            self.include_crafting,
            self.allow_eq_tower,
            rng,
        );
        build_th17_base(&genome, rules, catalog, hint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_computes_finite_metrics() {
        let layout =
            Layout::parse(r#"{"name":"t","town_hall":17,"buildings":[],"walls":[],"traps":[]}"#)
                .unwrap();
        let report = ProHygieneReport {
            wall_count: 325,
            hole_tiles: 0,
            wall_2x2_blobs: 0,
            wall_1tile_alleys: 0,
            wall_interior_stubs: 0,
            border_wall_dots: 0,
            closed_compartments: 9,
            interior_storages: 4,
            interior_builder_huts: 5,
            interior_minor_defs: 5,
            interior_core_defs: 8,
            interior_trash_bldgs: 0,
            rim_key_defs: 0,
            edge_border_buildings: 0,
            queen_snipeable_core_defs: 0,
            total_core_defs: 10,
            max_gb_cluster_r4: 1,
            max_spring_cluster_r4: 1,
            max_ab_cluster_r4: 2,
            max_sam_cluster_r4: 2,
            airbombs_near_ad: 0,
            decoy_2x2_gaps: 4,
            max_fireball_0invis_value: 7.0,
            max_arrow_ad_hits: 1,
            max_backpack_ad_hits: 1,
            max_arrow_air_hits: 2,
            cc_deploy_dist: 15.0,
            cc_lureable: false,
            max_flame_flinger_value: 6.0,
            ability_dilemma_ratio: 0.7,
            passed: true,
            failures: Vec::new(),
            hygiene_score: 90.0,
        };
        let d = BaseDescriptor::compute(&layout, &report, 260);
        assert_eq!(d.closed_compartments, 9);
        assert!((d.structural_wall_ratio - 0.8).abs() < 1e-6);
    }
}
