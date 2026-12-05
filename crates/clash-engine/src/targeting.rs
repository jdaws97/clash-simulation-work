//! Experimental AI hypotheses derived from local v18.200.9 CSV names.
//! All behavior in this module is opt-in; see docs/PROBE_CARDS.md.

use crate::geom;
use crate::grid::{GOAL_REACH_MIN, RES};
use crate::labels::{Name, Tag};
use crate::state::*;
use crate::units;

#[derive(Clone, Copy, Debug)]
pub enum ForcedRetarget {
    Default,
    Jump,
    Tesla,
}

#[derive(Clone, Debug, Default)]
pub struct TargetMemory {
    pub original: Option<BuildingId>,
    pub forgotten: Option<BuildingId>,
    pub forced: Option<ForcedRetarget>,
    pub last_progress: f64,
    pub distance: Option<f64>,
    pub obstacle_hp: Option<f64>,
    pub selected_wall: Option<WallId>,
    pub wall_until: f64,
    pub ignores_walls: bool,
}

impl Battle {
    pub fn attacker_knows_building(&self, building: &Building) -> bool {
        !self.params.hidden_information || !building.hidden_tesla || building.revealed
    }

    pub fn visible_buildings(&self) -> impl Iterator<Item = &Building> {
        self.buildings
            .iter()
            .filter(|building| self.attacker_knows_building(building))
    }

    pub fn attacker_knows_trap(&self, trap: &Trap) -> bool {
        !self.params.hidden_information || trap.fuse_at >= 0.0 || !trap.armed
    }

    pub fn normal_wall_extra(&self) -> f64 {
        let cost = if self.params.target_list {
            self.params.wall_cost_base / self.params.internal_units_per_tile
        } else {
            self.params.wall_cost
        };
        cost / RES as f64
    }

    pub fn force_retarget(&mut self, reference: UnitRef, cause: ForcedRetarget) {
        if !self.params.target_list {
            return;
        }
        let original = match self.unit(reference).target {
            Some(EntityRef::Building(id)) => Some(id),
            _ => None,
        };
        let memory = self.target_memory.entry(reference).or_default();
        if memory.original.is_none() {
            memory.original = original;
        }
        memory.forced = Some(cause);
        self.unit_mut(reference).target = None;
    }

    /// No progress means neither closer to the destination nor damaging an obstacle.
    /// Euclidean progress, the timer reset rule, and expiry are hypotheses.
    pub fn target_memory_tick(&mut self, reference: UnitRef) {
        if !self.params.target_list {
            return;
        }
        let u = self.unit(reference);
        let current = u.target;
        let wall = u.wall_target;
        let distance = current.map(|target| self.entity_edge_distance(target, u.x, u.y));
        let obstacle_hp = wall
            .map(|id| self.walls[id.0].hp)
            .or_else(|| match current {
                Some(EntityRef::Building(id)) => Some(self.building(id).hp),
                _ => None,
            });
        let ignores_walls = self.wall_mode(reference) == Tag::Ignore;
        let t = self.t;
        let forget_after = self.params.forget_target_time / 1000.0;
        let wall_dead = wall.is_some_and(|id| !self.walls[id.0].alive);
        let memory = self.target_memory.entry(reference).or_default();
        let jump_changed = memory.ignores_walls != ignores_walls;
        memory.ignores_walls = ignores_walls;
        let progressed = match (distance, memory.distance) {
            (Some(now), Some(before)) => now < before - 1e-6,
            (Some(_), None) => true,
            _ => false,
        } || obstacle_hp != memory.obstacle_hp;
        if progressed {
            memory.last_progress = t;
        }
        memory.distance = distance;
        memory.obstacle_hp = obstacle_hp;
        let expired = matches!(current, Some(EntityRef::Building(_)))
            && t - memory.last_progress >= forget_after;
        if expired {
            if let Some(EntityRef::Building(id)) = current {
                memory.forgotten = Some(id);
            }
            memory.original = None;
            memory.distance = None;
            memory.last_progress = t;
        }
        if wall_dead || t >= memory.wall_until {
            memory.selected_wall = None;
        }
        if expired || wall_dead && self.params.retarget_after_destroying_wall {
            self.force_retarget(reference, ForcedRetarget::Default);
            if wall_dead && self.params.retarget_after_destroying_wall {
                self.target_memory.entry(reference).or_default().original = None;
            }
        } else if jump_changed {
            self.force_retarget(reference, ForcedRetarget::Jump);
        }
    }

    pub fn effective_wall_extra(&self, reference: UnitRef) -> f64 {
        let u = self.unit(reference);
        if self.t < u.extra.horse_until
            && u.team == Team::Atk
            && u.spec.walls == Tag::Normal
            && !u.flying
            && !u.underground
            && self.t >= u.extra.jump_until
            && crate::effects::torch_stats(u, self.t).1 == 0.0
        {
            // Stick Horse BK prefers taking a slightly longer open path around walls
            // (~3.5 tile surcharge) before choosing to leap over a closed wall.
            return 3.5 / RES as f64;
        }
        match self.wall_mode(reference) {
            Tag::Normal => self.normal_wall_extra(),
            Tag::Ignore | Tag::Fly | Tag::Smash => 0.0,
            _ => self.normal_wall_extra(),
        }
    }

    pub fn target_list_target(&mut self, reference: UnitRef, pool: &[BuildingId]) -> BuildingId {
        let memory = self
            .target_memory
            .get(&reference)
            .cloned()
            .unwrap_or_default();
        let keep_original = if memory.forced.is_some() {
            self.params.stick_to_targeted_building_when_forcing_retarget
        } else {
            self.params.remember_original_target
        };
        if let Some(original) = memory
            .original
            .filter(|id| keep_original && pool.contains(id) && Some(*id) != memory.forgotten)
        {
            self.target_memory.entry(reference).or_default().forced = None;
            return original;
        }
        let u = self.unit(reference);
        let (x, y) = (u.x, u.y);
        let wall_extra = self.effective_wall_extra(reference);
        let use_paths = !u.flying && !u.underground && wall_extra > 0.0;
        let reach = units::effective_range(self, u).max(GOAL_REACH_MIN);
        let max_list = self.params.max_target_list_size as usize;
        let mut candidates: Vec<(BuildingId, f64)> = pool
            .iter()
            .copied()
            .filter(|id| Some(*id) != memory.forgotten || pool.len() == 1)
            .map(|id| {
                let b = self.building(id);
                (id, geom::edge_distance_sq(x, y, b.x, b.y, b.half_hit))
            })
            .collect();
        if candidates.len() > max_list {
            candidates.select_nth_unstable_by(max_list, |a, b| a.1.total_cmp(&b.1));
            candidates.truncate(max_list);
        }
        candidates.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0 .0.cmp(&b.0 .0)));
        let primary = candidates.len().min(self.params.target_list_size as usize);
        let forced = memory.forced.is_some();
        let noise = memory.forced.map_or(0.0, |cause| match cause {
            ForcedRetarget::Default => self.params.force_new_target_default_max_noise,
            ForcedRetarget::Jump => self.params.force_new_target_jump_max_noise,
            ForcedRetarget::Tesla => self.params.force_new_target_tesla_max_noise,
        }) / self.params.internal_units_per_tile;
        let extra_penalty = self.params.extra_target_path_cost_penalty;
        let mut geometry = std::mem::take(&mut self.building_geometry_scratch);
        geometry.clear();
        geometry.extend(candidates.iter().map(|(id, _)| {
            let b = self.building(*id);
            (b.x, b.y, b.half_hit)
        }));
        // Fast path: evaluate only the primary Rule-of-3 candidates first unless forced,
        // and stop Dijkstra the instant frontier_min exceeds best_score + noise.
        let mut best = 0;
        let mut best_score = f64::INFINITY;
        if use_paths {
            let initial_len = if forced { geometry.len() } else { primary };
            let costs_slice = self
                .navigation_grid(reference)
                .exact_building_costs_bounded(
                    x,
                    y,
                    wall_extra,
                    &geometry[..initial_len],
                    reach,
                    primary,
                    extra_penalty,
                    noise,
                );
            let all_unreachable =
                !forced && geometry.len() > primary && costs_slice.iter().all(|cost| *cost >= 1e8);
            if all_unreachable {
                let mut all_costs: Vec<f64> = costs_slice.iter().map(|&c| f64::from(c)).collect();
                let rest = self
                    .navigation_grid(reference)
                    .exact_building_costs_bounded(
                        x,
                        y,
                        wall_extra,
                        &geometry[primary..],
                        reach,
                        0,
                        extra_penalty,
                        noise,
                    );
                all_costs.extend(rest.iter().map(|&c| f64::from(c)));
                for (rank, &cost) in all_costs.iter().enumerate() {
                    let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                    let random = if noise > 0.0 {
                        self.rng_mut().uniform(0.0, noise)
                    } else {
                        0.0
                    };
                    let score = cost + extra_rank * extra_penalty + random;
                    if score < best_score {
                        best = rank;
                        best_score = score;
                    }
                }
            } else if noise > 0.0 {
                // Copy out only when RNG mutation borrows `self` mutably.
                let costs_copy: Vec<f64> = costs_slice.iter().map(|&c| f64::from(c)).collect();
                for (rank, &cost) in costs_copy.iter().enumerate() {
                    let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                    let random = self.rng_mut().uniform(0.0, noise);
                    let score = cost + extra_rank * extra_penalty + random;
                    if score < best_score {
                        best = rank;
                        best_score = score;
                    }
                }
            } else {
                for (rank, &cost) in costs_slice.iter().enumerate() {
                    let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                    let score = f64::from(cost) + extra_rank * extra_penalty;
                    if score < best_score {
                        best = rank;
                        best_score = score;
                    }
                }
            }
        } else {
            let expand = forced || candidates[..primary].iter().all(|(_, d2)| d2.sqrt() >= 1e8);
            let count = if expand { candidates.len() } else { primary };
            for (rank, &(_, d2)) in candidates.iter().take(count).enumerate() {
                let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                let random = if noise > 0.0 {
                    self.rng_mut().uniform(0.0, noise)
                } else {
                    0.0
                };
                let score = d2.sqrt() + extra_rank * extra_penalty + random;
                if score < best_score {
                    best = rank;
                    best_score = score;
                }
            }
        }
        geometry.clear();
        self.building_geometry_scratch = geometry;
        let chosen = candidates[best].0;
        let memory = self.target_memory.entry(reference).or_default();
        if !memory.original.is_some_and(|id| pool.contains(&id))
            || !self.params.remember_original_target
            || memory.original == memory.forgotten
        {
            memory.original = Some(chosen);
        }
        memory.forced = None;
        memory.distance = None;
        memory.last_progress = self.t;
        chosen
    }

    /// Rule-of-3 targeting across defense buildings plus an optional defending
    /// Grand Warden statue. Delegates with zero overhead to `target_list_target`
    /// when no statue is present.
    pub fn target_list_target_or_statue(
        &mut self,
        reference: UnitRef,
        pool: &[BuildingId],
        statue: Option<UnitRef>,
    ) -> EntityRef {
        let Some(statue_ref) = statue else {
            return EntityRef::Building(self.target_list_target(reference, pool));
        };
        if pool.is_empty() {
            return EntityRef::Unit(statue_ref);
        }
        let memory = self
            .target_memory
            .get(&reference)
            .cloned()
            .unwrap_or_default();
        let keep_original = if memory.forced.is_some() {
            self.params.stick_to_targeted_building_when_forcing_retarget
        } else {
            self.params.remember_original_target
        };
        if let Some(original) = memory
            .original
            .filter(|id| keep_original && pool.contains(id) && Some(*id) != memory.forgotten)
        {
            self.target_memory.entry(reference).or_default().forced = None;
            return EntityRef::Building(original);
        }
        let u = self.unit(reference);
        let (x, y) = (u.x, u.y);
        let wall_extra = self.effective_wall_extra(reference);
        let use_paths = !u.flying && !u.underground && wall_extra > 0.0;
        let reach = units::effective_range(self, u).max(GOAL_REACH_MIN);
        let max_list = self.params.max_target_list_size as usize;
        let mut candidates: Vec<(EntityRef, usize, f64)> = pool
            .iter()
            .copied()
            .filter(|id| Some(*id) != memory.forgotten || pool.len() == 1)
            .map(|id| {
                let b = self.building(id);
                (
                    EntityRef::Building(id),
                    id.0,
                    geom::edge_distance_sq(x, y, b.x, b.y, b.half_hit),
                )
            })
            .collect();
        let s = self.unit(statue_ref);
        candidates.push((
            EntityRef::Unit(statue_ref),
            usize::MAX,
            geom::dist_sq(x, y, s.x, s.y),
        ));
        if candidates.len() > max_list {
            candidates.select_nth_unstable_by(max_list, |a, b| a.2.total_cmp(&b.2));
            candidates.truncate(max_list);
        }
        candidates.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.1.cmp(&b.1)));
        let primary = candidates.len().min(self.params.target_list_size as usize);
        let forced = memory.forced.is_some();
        let noise = memory.forced.map_or(0.0, |cause| match cause {
            ForcedRetarget::Default => self.params.force_new_target_default_max_noise,
            ForcedRetarget::Jump => self.params.force_new_target_jump_max_noise,
            ForcedRetarget::Tesla => self.params.force_new_target_tesla_max_noise,
        }) / self.params.internal_units_per_tile;
        let extra_penalty = self.params.extra_target_path_cost_penalty;
        let mut geometry = std::mem::take(&mut self.building_geometry_scratch);
        geometry.clear();
        geometry.extend(candidates.iter().map(|(entity, _, _)| match *entity {
            EntityRef::Building(id) => {
                let b = self.building(id);
                (b.x, b.y, b.half_hit)
            }
            EntityRef::Unit(uid) => {
                let su = self.unit(uid);
                (su.x, su.y, 0.0)
            }
            _ => unreachable!(),
        }));
        let mut best = 0;
        let mut best_score = f64::INFINITY;
        if use_paths {
            let initial_len = if forced { geometry.len() } else { primary };
            let costs_slice = self
                .navigation_grid(reference)
                .exact_building_costs_bounded(
                    x,
                    y,
                    wall_extra,
                    &geometry[..initial_len],
                    reach,
                    primary,
                    extra_penalty,
                    noise,
                );
            let all_unreachable =
                !forced && geometry.len() > primary && costs_slice.iter().all(|cost| *cost >= 1e8);
            if all_unreachable {
                let mut all_costs: Vec<f64> = costs_slice.iter().map(|&c| f64::from(c)).collect();
                let rest = self
                    .navigation_grid(reference)
                    .exact_building_costs_bounded(
                        x,
                        y,
                        wall_extra,
                        &geometry[primary..],
                        reach,
                        0,
                        extra_penalty,
                        noise,
                    );
                all_costs.extend(rest.iter().map(|&c| f64::from(c)));
                for (rank, &cost) in all_costs.iter().enumerate() {
                    let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                    let random = if noise > 0.0 {
                        self.rng_mut().uniform(0.0, noise)
                    } else {
                        0.0
                    };
                    let score = cost + extra_rank * extra_penalty + random;
                    if score < best_score {
                        best = rank;
                        best_score = score;
                    }
                }
            } else if noise > 0.0 {
                let costs_copy: Vec<f64> = costs_slice.iter().map(|&c| f64::from(c)).collect();
                for (rank, &cost) in costs_copy.iter().enumerate() {
                    let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                    let random = self.rng_mut().uniform(0.0, noise);
                    let score = cost + extra_rank * extra_penalty + random;
                    if score < best_score {
                        best = rank;
                        best_score = score;
                    }
                }
            } else {
                for (rank, &cost) in costs_slice.iter().enumerate() {
                    let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                    let score = f64::from(cost) + extra_rank * extra_penalty;
                    if score < best_score {
                        best = rank;
                        best_score = score;
                    }
                }
            }
        } else {
            let expand = forced
                || candidates[..primary]
                    .iter()
                    .all(|(_, _, d2)| d2.sqrt() >= 1e8);
            let count = if expand { candidates.len() } else { primary };
            for (rank, &(_, _, d2)) in candidates.iter().take(count).enumerate() {
                let extra_rank = (rank + 1).saturating_sub(primary) as f64;
                let random = if noise > 0.0 {
                    self.rng_mut().uniform(0.0, noise)
                } else {
                    0.0
                };
                let score = d2.sqrt() + extra_rank * extra_penalty + random;
                if score < best_score {
                    best = rank;
                    best_score = score;
                }
            }
        }
        geometry.clear();
        self.building_geometry_scratch = geometry;
        let chosen = candidates[best].0;
        let memory = self.target_memory.entry(reference).or_default();
        if let EntityRef::Building(chosen_id) = chosen {
            if !memory.original.is_some_and(|id| pool.contains(&id))
                || !self.params.remember_original_target
                || memory.original == memory.forgotten
            {
                memory.original = Some(chosen_id);
            }
        } else {
            memory.original = None;
        }
        memory.forced = None;
        memory.distance = None;
        memory.last_progress = self.t;
        chosen
    }

    /// Seed-centred neighborhoods, not connected components: a long chain must
    /// not combine two distant armies. Membership and tie rules are hypotheses.
    pub fn spatial_follow_target(&self, reference: UnitRef) -> (Option<EntityRef>, bool) {
        let u = self.unit(reference);
        let range = if u.name_id == Name::ApprenticeWarden {
            self.params.apprentice_radius
        } else {
            self.params.warden_radius
        };
        let radius = self.params.target_groups_radius / self.params.internal_units_per_tile;
        let threshold = if u.name_id == Name::ApprenticeWarden {
            self.params.apprentice_target_groups_min_weight
        } else {
            self.params.target_groups_min_weight
        } / self.params.group_weight_units_per_weight;
        let hot = &self.catalog.hot;
        let mut allies: Vec<(UnitRef, f64, f64, f64)> = self
            .attackers_near_iter(u.x, u.y, range)
            .filter_map(|ally| {
                if ally == reference {
                    return None;
                }
                let a = self.unit(ally);
                if a.name_id == Name::Totem {
                    return None;
                }
                let w = hot.warden_weight(&a.name, a.is_hero, a.kind == Tag::Pet);
                Some((ally, a.x, a.y, w))
            })
            .collect();
        if allies.is_empty() {
            return (None, false);
        }
        allies.sort_by_key(|(ally, _, _, _)| ally.id.0);
        let radius_sq = radius * radius;
        let mut best: Option<(f64, f64, usize)> = None;
        for (idx, &(_, sx, sy, _)) in allies.iter().enumerate() {
            let mut total = 0.0;
            for &(_, ax, ay, aw) in &allies {
                if geom::dist_sq(sx, sy, ax, ay) <= radius_sq {
                    total += aw;
                }
            }
            if total >= threshold {
                let distance = geom::dist_sq(u.x, u.y, sx, sy);
                if best.is_none_or(|(previous, d, _)| {
                    total > previous || total == previous && distance < d
                }) {
                    best = Some((total, distance, idx));
                }
            }
        }
        let Some((_, _, seed_idx)) = best else {
            return (None, false);
        };
        let (_, sx, sy, _) = allies[seed_idx];
        let mut votes: Vec<(EntityRef, f64)> = Vec::new();
        for &(ally, ax, ay, aw) in &allies {
            if geom::dist_sq(sx, sy, ax, ay) > radius_sq {
                continue;
            }
            let a = self.unit(ally);
            let target = a
                .wall_target
                .filter(|id| self.walls[id.0].alive)
                .map(EntityRef::Wall)
                .or(a.target);
            let Some(target) = target.filter(|target| match target {
                EntityRef::Building(id) => self.building_targetable(*id),
                EntityRef::Wall(id) => self.walls[id.0].alive,
                _ => false,
            }) else {
                continue;
            };
            if let Some((_, score)) = votes.iter_mut().find(|(id, _)| *id == target) {
                *score += aw;
            } else {
                votes.push((target, aw));
            }
        }
        // First ID-ordered ally wins ties; changing this is a probe hypothesis.
        let mut chosen = None;
        let mut score = -1.0;
        for (target, vote) in votes {
            if vote > score {
                chosen = Some(target);
                score = vote;
            }
        }
        (
            chosen,
            chosen.is_none() && self.params.warden_waits_for_group_retargeting,
        )
    }
}
