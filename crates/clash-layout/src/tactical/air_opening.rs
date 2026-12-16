//! Shared opening rules for visible scouting, planning and battle resolution.

/// Supercell, State of Gameplay Part 2, May 2026. Only Air Defense receives
/// the double hit. Other anti-air structures, defenders and walls do not.
/// https://supercell.com/en/games/clashofclans/blog/news/state-of-gameplay-part-2/
#[inline]
pub fn arrow_damage(base: f64, air_defense: bool) -> f64 {
    if air_defense {
        base * 2.0
    } else {
        base
    }
}

// Geometry assumptions retained from the current engine. Measured in tiles
// beyond half_hit. Keep the actual hit tests and all scouting paths in sync.
pub const ARROW_RADIUS: f64 = 0.5;
pub const BACKPACK_RADIUS: f64 = 1.0;

use super::{TacticalMap, VisibleBuilding, VILLAGE};
use std::cmp::Ordering;

type Point = (f64, f64);
const CENTER: f64 = VILLAGE as f64 / 2.;

/// Planning proxy for a center-directed dash, before walking or a retarget.
/// A building is eligible if the center segment passes within the hit radius
/// of its square hitbox. Endpoints and projected corners cover the minimum.
pub fn dash_intersects(
    start: Point,
    dir: Point,
    length: f64,
    pos: Point,
    half: f64,
    radius: f64,
) -> bool {
    let x = pos.0 - start.0;
    let y = pos.1 - start.1;
    if (x * dir.1 - y * dir.0).abs() > half * (dir.0.abs() + dir.1.abs()) + radius {
        return false;
    }
    let near = |px: f64, py: f64| {
        let along = (px * dir.0 + py * dir.1).clamp(0., length);
        let dx = ((x - dir.0 * along).abs() - half).max(0.);
        let dy = ((y - dir.1 * along).abs() - half).max(0.);
        dx * dx + dy * dy <= radius * radius
    };
    near(x, y)
        || [-half, half]
            .iter()
            .any(|&ox| [-half, half].iter().any(|&oy| near(x + ox, y + oy)))
}

#[derive(Clone, Debug)]
pub struct BackpackLane {
    pub deploy: Point,
    pub hits: Vec<usize>,
}

pub(super) fn lanes(buildings: &[VisibleBuilding], perimeter: &[(i32, i32)]) -> Vec<BackpackLane> {
    perimeter
        .iter()
        .filter_map(|&(tx, ty)| {
            let deploy = (tx as f64 + 0.5, ty as f64 + 0.5);
            let delta = (CENTER - deploy.0, CENTER - deploy.1);
            let len = delta.0.hypot(delta.1);
            if len == 0. {
                return None;
            }
            let dir = (delta.0 / len, delta.1 / len);
            let hits: Vec<_> = buildings
                .iter()
                .filter(|b| {
                    !b.is_banner
                        && (b.is_defense
                            || b.is_cc
                            || b.is_th
                            || matches!(b.key.as_str(), "st" | "sweeper"))
                })
                .filter(|b| {
                    dash_intersects(
                        deploy,
                        dir,
                        super::WORLD_SPAN as f64 * std::f64::consts::SQRT_2,
                        (b.cx, b.cy),
                        b.half_hit,
                        BACKPACK_RADIUS,
                    )
                })
                .map(|b| b.index)
                .collect();
            (!hits.is_empty()).then_some(BackpackLane { deploy, hits })
        })
        .collect()
}

/// A static forecast from visible buildings only. No traps, defensive troops,
/// repair, timing, or credit for hitting the same HP twice. Real fights decide
/// whether to retain a plan or promote a defensive edit.
#[derive(Clone, Debug)]
pub struct PairedOpening {
    pub ray: usize,
    pub duke: Point,
    pub removed: Vec<usize>,
    pub combined: Vec<usize>,
    pub hp_removed: f64,
}

impl PairedOpening {
    pub fn cmp_value(&self, other: &Self) -> Ordering {
        self.removed
            .len()
            .cmp(&other.removed.len())
            .then_with(|| self.hp_removed.total_cmp(&other.hp_removed))
    }
}

fn relevant(b: &VisibleBuilding, air: bool) -> bool {
    if !b.is_key_defense || b.hp <= 0. {
        return false;
    }
    match b.key.as_str() {
        "cc" | "st" | "th" => true,
        "ad" | "sweeper" => air,
        _ => b.is_defense && if air { b.hits_air } else { b.hits_ground },
    }
}

impl TacticalMap {
    /// Try both halves of the village with the main entry between the two
    /// heroes. With no selected entry this is a defender's exposure screen.
    pub fn paired_opening(
        &self,
        ray_index: usize,
        main: Option<f64>,
        air: bool,
    ) -> Option<PairedOpening> {
        let ray = self.giant_arrow_rays.get(ray_index)?;
        let (arrow, backpack) = self.opening_damage;
        if backpack <= 0. || arrow <= 0. {
            return None;
        }
        let queen = (ray.deploy_pos.0 - CENTER, ray.deploy_pos.1 - CENTER);
        let axis = main.map(|ang| ang.sin_cos());
        let mut remaining = self.buildings.iter().map(|b| b.hp).collect::<Vec<_>>();
        let mut first_hp = 0.;
        let mut first_kills = Vec::new();
        for &idx in &ray.hit_buildings {
            let b = &self.buildings[idx];
            if !relevant(b, air) {
                continue;
            }
            let dealt = arrow_damage(arrow, b.key == "ad").min(b.hp);
            first_hp += dealt;
            remaining[idx] -= dealt;
            if remaining[idx] <= 0. {
                first_kills.push(idx);
            }
        }
        let mut best: Option<PairedOpening> = None;
        for lane in &self.backpack_lanes {
            let duke = (lane.deploy.0 - CENTER, lane.deploy.1 - CENTER);
            // Opposing edges, not two heroes cutting the same side.
            if queen.0 * duke.0 + queen.1 * duke.1 > 0. {
                continue;
            }
            if let Some((sin, cos)) = axis {
                let cross = |v: Point| cos * v.1 - sin * v.0;
                if cross(queen) * cross(duke) >= 0. {
                    continue;
                }
            }
            let mut hp = first_hp;
            let mut kills = first_kills.len();
            for &idx in &lane.hits {
                if remaining[idx] <= 0. || !relevant(&self.buildings[idx], air) {
                    continue;
                }
                hp += backpack.min(remaining[idx]);
                kills += usize::from(backpack >= remaining[idx]);
            }
            if hp <= first_hp
                || best
                    .as_ref()
                    .is_some_and(|prev| (kills, hp) <= (prev.removed.len(), prev.hp_removed))
            {
                continue;
            }
            let mut removed = first_kills.clone();
            let mut combined = Vec::new();
            for &idx in &lane.hits {
                let b = &self.buildings[idx];
                if remaining[idx] > 0. && remaining[idx] <= backpack && relevant(b, air) {
                    removed.push(idx);
                    if b.hp > backpack {
                        combined.push(idx);
                    }
                }
            }
            best = Some(PairedOpening {
                ray: ray_index,
                duke: lane.deploy,
                removed,
                combined,
                hp_removed: hp,
            });
        }
        best
    }

    pub fn strongest_air_opening(&self) -> Option<PairedOpening> {
        (0..self.giant_arrow_rays.len())
            .filter_map(|i| self.paired_opening(i, None, true))
            .max_by(PairedOpening::cmp_value)
    }
}
