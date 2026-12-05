//! Precompiled layout snapshots and static 4x4-tile spatial acceleration grids.
//!
//! Compiling a layout once per candidate base avoids re-parsing JSON, re-validating
//! catalog stats, recomputing initial no-deploy bitmaps, and rescanning all 100
//! buildings / 325 walls on every splash, invisibility trigger, and tornado tick.

use std::collections::HashSet;
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::fast_hash::FastMap as HashMap;
use crate::labels::{Name, Tag};
use crate::state::*;
use crate::stats::Level;

pub const SPATIAL_CELL_SIZE: f64 = 4.0;
pub const SPATIAL_DIM: usize = 13; // covers [0, 52) tiles (world = 50)
pub const SPATIAL_CELLS: usize = SPATIAL_DIM * SPATIAL_DIM;

#[inline]
pub fn spatial_coord(value: f64) -> usize {
    (value / SPATIAL_CELL_SIZE)
        .floor()
        .clamp(0.0, (SPATIAL_DIM - 1) as f64) as usize
}

#[inline]
pub fn spatial_index(cx: usize, cy: usize) -> usize {
    cx * SPATIAL_DIM + cy
}

/// Read-only spatial index over a layout's buildings and walls, shared via `Arc`
/// across all battles running against the same base.
#[derive(Clone, Debug)]
pub struct StaticSpatialGrid {
    pub building_cells: Vec<Vec<usize>>,
    pub wall_cells: Vec<Vec<usize>>,
    pub armed_buildings: Vec<usize>,
    pub invis_towers: Vec<usize>,
    pub teslas: Vec<usize>,
    pub hero_bells: Vec<usize>,
}

impl Default for StaticSpatialGrid {
    fn default() -> Self {
        Self {
            building_cells: vec![Vec::new(); SPATIAL_CELLS],
            wall_cells: vec![Vec::new(); SPATIAL_CELLS],
            armed_buildings: Vec::new(),
            invis_towers: Vec::new(),
            teslas: Vec::new(),
            hero_bells: Vec::new(),
        }
    }
}

impl StaticSpatialGrid {
    pub fn build(buildings: &[Building], walls: &[Wall]) -> Self {
        let mut grid = Self::default();
        for (idx, b) in buildings.iter().enumerate() {
            let min_cx = spatial_coord(b.x - b.half_hit);
            let max_cx = spatial_coord(b.x + b.half_hit);
            let min_cy = spatial_coord(b.y - b.half_hit);
            let max_cy = spatial_coord(b.y + b.half_hit);
            for cx in min_cx..=max_cx {
                for cy in min_cy..=max_cy {
                    grid.building_cells[spatial_index(cx, cy)].push(idx);
                }
            }
            if let Some(w) = &b.weapon {
                grid.armed_buildings.push(idx);
                if w.kind == Tag::SpellTower && w.mode.as_deref() == Some("invis") {
                    grid.invis_towers.push(idx);
                }
            }
            if b.hidden_tesla {
                grid.teslas.push(idx);
            }
            if b.name_id == Name::HeroBell {
                grid.hero_bells.push(idx);
            }
        }
        for (idx, w) in walls.iter().enumerate() {
            let cx = spatial_coord(w.x);
            let cy = spatial_coord(w.y);
            grid.wall_cells[spatial_index(cx, cy)].push(idx);
        }
        grid
    }

    /// Collect unique building indices whose footprint overlaps `[min_x..=max_x] x [min_y..=max_y]`,
    /// preserving original layout building order for deterministic splash/damage resolution.
    pub fn buildings_in_box(
        &self,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
        out: &mut Vec<usize>,
    ) {
        out.clear();
        let min_cx = spatial_coord(min_x);
        let max_cx = spatial_coord(max_x);
        let min_cy = spatial_coord(min_y);
        let max_cy = spatial_coord(max_y);
        // Fast stack bitset covers up to 256 buildings (real bases have <= 105).
        let mut seen = [0_u64; 4];
        for cx in min_cx..=max_cx {
            for cy in min_cy..=max_cy {
                for &idx in &self.building_cells[spatial_index(cx, cy)] {
                    let word = idx >> 6;
                    if word < seen.len() {
                        let bit = 1_u64 << (idx & 63);
                        if seen[word] & bit != 0 {
                            continue;
                        }
                        seen[word] |= bit;
                        out.push(idx);
                    } else if !out.contains(&idx) {
                        out.push(idx);
                    }
                }
            }
        }
        if out.len() > 1 {
            out.sort_unstable();
        }
    }

    /// Collect wall indices whose center lies inside cells overlapping
    /// `[min_x - 0.5 ..= max_x + 0.5] x [min_y - 0.5 ..= max_y + 0.5]`.
    pub fn walls_in_box(
        &self,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
        out: &mut Vec<usize>,
    ) {
        out.clear();
        let min_cx = spatial_coord(min_x - 0.5);
        let max_cx = spatial_coord(max_x + 0.5);
        let min_cy = spatial_coord(min_y - 0.5);
        let max_cy = spatial_coord(max_y + 0.5);
        for cx in min_cx..=max_cx {
            for cy in min_cy..=max_cy {
                out.extend_from_slice(&self.wall_cells[spatial_index(cx, cy)]);
            }
        }
    }
}

/// Immutable compiled layout + defensive setup ready for fast battle instantiation.
#[derive(Clone)]
pub struct CompiledLayout {
    pub catalog: Arc<Catalog>,
    pub town_hall: i64,
    pub hidden_information: bool,
    pub modifier: Option<String>,
    pub def_mult: f64,
    pub def_hero_mult: f64,
    pub guardian_mult: f64,
    pub atk_hero_mult: f64,
    pub battle_mode: String,
    pub crafting_phase: i64,
    pub crafting_date: String,
    pub allow_synthetic_cc: bool,
    pub defense_ammo: ExtraMap,
    pub upgrading: Vec<Value>,
    pub builder_starts: Vec<(String, (f64, f64))>,
    pub buildings: Vec<Building>,
    pub walls: Vec<Wall>,
    pub traps: Vec<Trap>,
    pub builders: Vec<Builder>,
    pub defenders: Vec<Unit>,
    pub uid: usize,
    pub unit_indices: Vec<Option<(Team, usize)>>,
    pub building_indices: Vec<Option<usize>>,
    pub wall_indices: HashMap<(i32, i32), WallId>,
    pub th: Option<BuildingId>,
    pub th_on_at: Option<f64>,
    pub cc_building: Option<BuildingId>,
    pub cc_queue: Vec<CargoEntry>,
    pub guardian: Option<UnitRef>,
    pub aura_sources: Vec<UnitRef>,
    pub defense_levels: Vec<(String, Level)>,
    pub hero_levels: Vec<(String, Level)>,
    pub wall_level: Option<Level>,
    pub cc_level: Vec<(String, Level)>,
    pub total_counted: usize,
    pub banner_tiles: HashSet<(i32, i32)>,
    pub initial_nd_bitmap: Vec<bool>,
    pub no_deploy: HashSet<(i32, i32)>,
    pub grid_blocked: Vec<bool>,
    pub grid_wall: Vec<bool>,
    pub spatial: Arc<StaticSpatialGrid>,
}
