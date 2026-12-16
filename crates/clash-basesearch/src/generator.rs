//! Pluggable base-generation and MAP-Elites behavioral-descriptor interface
//! uniting 3 competing geometry families on the same evaluator:
//! 1. `ProceduralGenerator` (compartment packer)
//! 2. `FreeformChannelGenerator` (open-channel / dead-zone / island cores)
//! 3. `DiagonalDiamondGenerator` (45-degree Manhattan-diamond wall lattices)

use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_layout::model::Layout;
use clash_layout::rules::BaseRules;

use crate::audit::ProHygieneReport;
use crate::gen_diagonal::DiagonalDiamondGenerator;
use crate::gen_freeform::FreeformChannelGenerator;
use crate::genome::{ArchStyle, BaseGenome, VILLAGE};
use crate::traps::TrapTrafficHint;
use crate::{build_th17_base, BuiltTh17Base, Rng64};

/// Competing base geometry families in the MAP-Elites archive.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeneratorFamily {
    Procedural,
    Freeform,
    Diagonal,
}

impl GeneratorFamily {
    pub const ALL: [Self; 3] = [Self::Procedural, Self::Freeform, Self::Diagonal];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Procedural => "procedural",
            Self::Freeform => "freeform",
            Self::Diagonal => "diagonal",
        }
    }

    pub fn sample(
        self,
        rules: &BaseRules,
        catalog: Arc<Catalog>,
        rng: &mut Rng64,
        hint: Option<&TrapTrafficHint>,
        allow_eq_tower: bool,
    ) -> Result<BuiltTh17Base, String> {
        match self {
            Self::Procedural => ProceduralGenerator {
                allow_eq_tower,
                ..ProceduralGenerator::default()
            }
            .sample(rules, catalog, rng, hint),
            Self::Freeform => {
                FreeformChannelGenerator { allow_eq_tower }.sample(rules, catalog, rng, hint)
            }
            Self::Diagonal => {
                DiagonalDiamondGenerator { allow_eq_tower }.sample(rules, catalog, rng, hint)
            }
        }
    }
}

/// Low-dimensional geometric behavior descriptor for MAP-Elites / diversity archives.
/// Separates *what a base looks like* from *how well it defends*, enabling search
/// across radically different topologies rather than converging on one template.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BaseDescriptor {
    /// Distance of the Town Hall center from the village center (0 = centralized, ~14 = corner).
    pub th_centrality: f64,
    /// Number of enclosed wall compartments (low = open/channel, high = dense compartment grid).
    pub closed_compartments: usize,
    /// Mean radial spread of key core defenses around their centroid (compact core vs. spread).
    pub core_spread: f64,
    /// Fraction of walls used in structural enclosures vs. exterior/dead-zone features.
    pub structural_wall_ratio: f64,
    /// Discrete MAP-Elites cell label (`<th_bin>|<comp_bin>|<spread_bin>`).
    pub cell_label: String,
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
            let half = match b.key.as_str() {
                "th" | "camp" | "workshop" | "herohall" => 2.0,
                "inferno" | "st" | "sweeper" | "bh" | "banner" | "tesla" | "bob" => 1.0,
                _ => 1.5,
            };
            let cx = f64::from(b.position.0) + half;
            let cy = f64::from(b.position.1) + half;
            if b.key == "th" {
                th_centrality = (cx - mid).hypot(cy - mid).clamp(0.0, 25.0);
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
        let th_tag = if th_centrality < 3.5 {
            "center"
        } else if th_centrality < 7.5 {
            "offset"
        } else {
            "edge"
        };
        let comp_tag = if audit.closed_compartments <= 4 {
            "open"
        } else if audit.closed_compartments <= 8 {
            "mid"
        } else {
            "dense"
        };
        let spread_tag = if core_spread < 7.5 {
            "compact"
        } else if core_spread < 10.0 {
            "balanced"
        } else {
            "spread"
        };
        Self {
            th_centrality,
            closed_compartments: audit.closed_compartments,
            core_spread,
            structural_wall_ratio: structural_walls as f64 / 325.0,
            cell_label: format!("{th_tag}|{comp_tag}|{spread_tag}"),
        }
    }

    pub fn cell_key(&self) -> (usize, usize, usize) {
        let a = if self.th_centrality < 3.5 {
            0
        } else if self.th_centrality < 7.5 {
            1
        } else {
            2
        };
        let b = if self.closed_compartments <= 4 {
            0
        } else if self.closed_compartments <= 8 {
            1
        } else {
            2
        };
        let c = if self.core_spread < 7.5 {
            0
        } else if self.core_spread < 10.0 {
            1
        } else {
            2
        };
        (a, b, c)
    }
}

/// Pluggable base generator contract so different representations (compartment
/// packer, freeform open-channel, 45-degree diagonal diamond, neural) compete
/// on the exact same evaluator.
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
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[test]
    fn all_three_generator_families_produce_legal_325_wall_bases_across_diverse_cells() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut catalog = Catalog::load(&root.join("data/generated/catalog.json")).unwrap();
        catalog.add_squad_barracks();
        let catalog = Arc::new(catalog);
        let mut rules = BaseRules::load(&root.join("data/generated/base_rules.json")).unwrap();
        rules
            .town_halls
            .get_mut(&17)
            .unwrap()
            .buildings
            .insert("squad".into(), 1);

        let mut rng = Rng64::new(2026_1215);
        let mut cells = BTreeSet::new();
        for family in GeneratorFamily::ALL {
            let mut ok = 0;
            let mut last_err = String::new();
            for _ in 0..24 {
                match family.sample(&rules, Arc::clone(&catalog), &mut rng, None, true) {
                    Ok(built) => {
                        assert_eq!(built.admitted.layout().walls.len(), 325);
                        let desc = BaseDescriptor::from_built(&built);
                        cells.insert((family.slug(), desc.cell_label));
                        ok += 1;
                        if ok >= 3 {
                            break;
                        }
                    }
                    Err(e) => last_err = e,
                }
            }
            assert!(
                ok >= 3,
                "family {} only produced {ok}/3 legal 325-wall 0-hole bases (last err: {last_err})",
                family.slug()
            );
        }
        assert!(
            cells.len() >= 4,
            "3 competing families should populate diverse MAP-Elites niches, got {:?}",
            cells
        );
    }
}
