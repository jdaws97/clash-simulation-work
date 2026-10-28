//! Defense setup for a fixed layout: Clan Castle troops, Spell Tower modes and
//! multi-target Infernos, as layout edits. `clash basesearch setup` tries the
//! options of `data/source/setup-options.json` stage by stage and keeps a
//! change only when it wins a paired comparison; it then plans traps.
use std::path::Path;

use crate::json::{self, Json};
use crate::layout::model::{CcEntry, Mode};
use crate::layout::{admit, AdmissionPolicy, AdmittedLayout, Layout};
use crate::Context;

pub struct SetupOptions {
    pub cc_packages: Vec<(String, Vec<String>)>,
    pub spell_tower_modes: Vec<Vec<Mode>>,
    pub inferno_multi: Vec<usize>,
    pub sweeper_facings: Vec<Mode>,
}

impl SetupOptions {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let document = json::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let cc_packages = document
            .at("cc_packages")
            .obj()
            .iter()
            .map(|(name, troops)| {
                (
                    name.clone(),
                    troops.arr().iter().map(|t| t.str().to_owned()).collect(),
                )
            })
            .collect();
        let spell_tower_modes = document
            .at("spell_tower_modes")
            .arr()
            .iter()
            .map(|pair| {
                pair.arr()
                    .iter()
                    .map(|m| {
                        Mode::parse(m.str()).ok_or_else(|| format!("unknown mode {}", m.str()))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let inferno_multi = document
            .at("inferno_multi")
            .arr()
            .iter()
            .map(Json::usize)
            .collect();
        let sweeper_facings = document
            .at("sweeper_facings")
            .arr()
            .iter()
            .map(|m| Mode::parse(m.str()).ok_or_else(|| format!("unknown facing {}", m.str())))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            cc_packages,
            spell_tower_modes,
            inferno_multi,
            sweeper_facings,
        })
    }
}

/// One named setup change of a layout.
pub struct Variant {
    pub name: String,
    pub base: AdmittedLayout,
}

fn admitted(context: &Context, layout: Layout) -> Result<AdmittedLayout, String> {
    admit(
        layout,
        &context.rules,
        context.catalog.clone(),
        &AdmissionPolicy::default(),
    )
    .map_err(|report| crate::util::encode(&report.to_json()))
}

/// The layout with these Clan Castle troops, one entry per troop.
pub fn with_cc(
    context: &Context,
    base: &AdmittedLayout,
    troops: &[String],
) -> Result<AdmittedLayout, String> {
    let mut layout = base.layout().clone();
    layout.setup.cc_troops = troops
        .iter()
        .map(|name| CcEntry {
            name: name.clone(),
            source: None,
            level: None,
            count: 1,
            object_form: false,
        })
        .collect();
    admitted(context, layout)
}

/// The layout with each building of `key` given the next mode, in layout order.
pub fn with_modes(
    context: &Context,
    base: &AdmittedLayout,
    key: &str,
    modes: &[Mode],
) -> Result<AdmittedLayout, String> {
    let mut layout = base.layout().clone();
    let mut next = modes.iter();
    for building in layout.buildings.iter_mut().filter(|b| b.key == key) {
        if let Some(mode) = next.next() {
            building.mode = Some(*mode);
        }
    }
    admitted(context, layout)
}

/// The layout with its first `multi` Infernos on multi-target, the rest single.
pub fn with_multi_infernos(
    context: &Context,
    base: &AdmittedLayout,
    multi: usize,
) -> Result<AdmittedLayout, String> {
    let mut layout = base.layout().clone();
    for (index, building) in layout
        .buildings
        .iter_mut()
        .filter(|b| b.key == "inferno")
        .enumerate()
    {
        building.mode = Some(if index < multi {
            Mode::Multi
        } else {
            Mode::Single
        });
    }
    admitted(context, layout)
}

/// The layout with the `index`-th Air Sweeper (layout order) given `facing`.
pub fn with_sweeper_facing(
    context: &Context,
    base: &AdmittedLayout,
    index: usize,
    facing: Mode,
) -> Result<AdmittedLayout, String> {
    let mut layout = base.layout().clone();
    if let Some(building) = layout
        .buildings
        .iter_mut()
        .filter(|b| b.key == "sweeper")
        .nth(index)
    {
        building.mode = Some(facing);
    }
    admitted(context, layout)
}

/// The variants of one stage (0: Clan Castle, 1: Spell Towers, 2: Infernos,
/// 3: one Air Sweeper turned to another facing).
pub fn stage(
    context: &Context,
    options: &SetupOptions,
    base: &AdmittedLayout,
    stage: usize,
) -> Result<Vec<Variant>, String> {
    let mut out = Vec::new();
    match stage {
        0 => {
            for (name, troops) in &options.cc_packages {
                out.push(Variant {
                    name: format!("cc {name}"),
                    base: with_cc(context, base, troops)?,
                });
            }
        }
        1 => {
            for modes in &options.spell_tower_modes {
                let names: Vec<&str> = modes.iter().map(|m| m.as_str()).collect();
                out.push(Variant {
                    name: format!("spell towers {}", names.join("+")),
                    base: with_modes(context, base, "st", modes)?,
                });
            }
        }
        2 => {
            for &multi in &options.inferno_multi {
                out.push(Variant {
                    name: format!("infernos {multi} multi"),
                    base: with_multi_infernos(context, base, multi)?,
                });
            }
        }
        _ => {
            let sweepers = base
                .layout()
                .buildings
                .iter()
                .filter(|b| b.key == "sweeper")
                .count();
            for index in 0..sweepers {
                let current = base
                    .layout()
                    .buildings
                    .iter()
                    .filter(|b| b.key == "sweeper")
                    .nth(index)
                    .and_then(|b| b.mode)
                    .unwrap_or(Mode::E);
                for &facing in options.sweeper_facings.iter().filter(|&&f| f != current) {
                    out.push(Variant {
                        name: format!("sweeper {} {}", index + 1, facing.as_str()),
                        base: with_sweeper_facing(context, base, index, facing)?,
                    });
                }
            }
        }
    }
    // Drop variants identical to the current setup.
    out.retain(|v| v.base.engine_json() != base.engine_json());
    Ok(out)
}
