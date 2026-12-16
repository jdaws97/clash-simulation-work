//! Ports battle.py:212-234,370-577,787-958,1079-1085.
//! Damage, movement and AI continue in combat.rs, movement.rs and ai.rs.

use std::sync::Arc;

use crate::geom::{round6, round_half_even};
use crate::labels::{Name, Tag};
use crate::source::Source;
use crate::state::*;
use crate::stats::Level;
use crate::trace::{exported_value, round_decimal, LogValue};
use crate::{defense, effects, geom, heroes, spells, traps, units};

pub(crate) const BUCKET: f64 = 4.0;
pub(crate) const BUCKET_DIM: usize = 13;
pub(crate) const NO_BUCKET: usize = usize::MAX;

pub struct SpawnOptions {
    pub level: Option<Level>,
    pub kind: Tag,
    pub group: String,
    pub owner: Option<UnitRef>,
    pub town_hall: Option<i64>,
}

impl Default for SpawnOptions {
    fn default() -> Self {
        Self {
            level: None,
            kind: Tag::Troop,
            group: "main".to_owned(),
            owner: None,
            town_hall: None,
        }
    }
}

impl Battle {
    // battle.py:214-234: delayed activation is distinct from a direct setter.
    pub fn th_active(&self) -> bool {
        self.th_on_at.is_some_and(|at| self.t >= at)
    }

    pub fn trigger_th(&mut self) {
        if self.th_on_at.is_none()
            && self.th.is_some_and(|id| {
                let th = self.building(id);
                th.weapon.is_some() && !th.extra.unavailable
            })
        {
            self.th_on_at = Some(self.t + self.params.th_activation_delay);
        }
    }

    // Clash of Clans truncates (floors) integer destruction percentage.
    pub fn raw_destruction(&self) -> f64 {
        100.0 * self.destroyed_counted as f64 / self.total_counted.max(1) as f64
    }

    pub fn destruction(&self) -> usize {
        let total = self.total_counted.max(1);
        (100 * self.destroyed_counted) / total
    }

    pub fn stars(&self) -> usize {
        usize::from(self.destruction() >= 50)
            + usize::from(self.th.is_some_and(|id| !self.building(id).alive))
            + usize::from(self.destroyed_counted >= self.total_counted)
    }

    // battle.py:536-554: unavailable structures can still be targeted.
    #[inline]
    pub fn building_targetable(&self, id: BuildingId) -> bool {
        self.building(id).targetable(self.t)
    }

    #[inline]
    pub fn is_defense_target(&self, id: BuildingId) -> bool {
        self.building(id).defense_target(self.th_active())
    }

    // battle.py:_buckets: refresh membership without reapplying health auras.
    pub fn rebuild_buckets(&mut self) {
        self.refresh_buckets();
        heroes::apply_auras(self);
    }

    pub(crate) fn rebuild_buckets_if_dirty(&mut self) {
        self.refresh_buckets_if_dirty();
        heroes::apply_auras(self);
    }

    pub(crate) fn refresh_buckets_if_dirty(&mut self) {
        if self.buckets_dirty || !self.buckets_initialized {
            self.refresh_buckets();
        }
    }

    #[inline]
    fn bucket_lookup(&self, i: i32, j: i32) -> Option<usize> {
        if (0..BUCKET_DIM as i32).contains(&i) && (0..BUCKET_DIM as i32).contains(&j) {
            let index = self.bucket_grid[i as usize * BUCKET_DIM + j as usize];
            (index != NO_BUCKET).then_some(index)
        } else {
            self.bucket_indices.get(&(i, j)).copied()
        }
    }

    #[inline]
    fn bucket_set(&mut self, i: i32, j: i32, index: usize) {
        if (0..BUCKET_DIM as i32).contains(&i) && (0..BUCKET_DIM as i32).contains(&j) {
            self.bucket_grid[i as usize * BUCKET_DIM + j as usize] = index;
        } else {
            self.bucket_indices.insert((i, j), index);
        }
    }

    #[inline]
    fn bucket_clear(&mut self, i: i32, j: i32) {
        if (0..BUCKET_DIM as i32).contains(&i) && (0..BUCKET_DIM as i32).contains(&j) {
            self.bucket_grid[i as usize * BUCKET_DIM + j as usize] = NO_BUCKET;
        } else {
            self.bucket_indices.remove(&(i, j));
        }
    }

    pub fn refresh_buckets(&mut self) {
        for (_, mut members) in self.buckets.drain(..) {
            members.clear();
            self.spare_bucket_members.push(members);
        }
        self.bucket_grid.fill(NO_BUCKET);
        if !self.bucket_indices.is_empty() {
            self.bucket_indices.clear();
        }
        // No callbacks run while gathering membership; index traversal has the
        // same attacker_order/in_pool filter as the former reference snapshot.
        for index in 0..self.attacker_order.len() {
            let reference = self.attacker_order[index];
            let unit = self.unit(reference);
            if !unit.in_pool || !unit.alive {
                continue;
            }
            let cell = ((unit.x / BUCKET) as i32, (unit.y / BUCKET) as i32);
            let index = match self.bucket_lookup(cell.0, cell.1) {
                Some(index) => index,
                None => {
                    let index = self.buckets.len();
                    let members = self.spare_bucket_members.pop().unwrap_or_default();
                    self.buckets.push((cell, members));
                    self.bucket_set(cell.0, cell.1, index);
                    index
                }
            };
            self.buckets[index].1.push(reference);
        }
        self.buckets_initialized = true;
        self.buckets_dirty = false;
    }

    // battle.py:_update_bucket: moves append to the destination's member list.
    pub fn update_bucket(&mut self, reference: UnitRef, previous: (i32, i32)) {
        if reference.team != Team::Atk || !self.buckets_initialized {
            return;
        }
        let unit = self.unit(reference);
        let current = ((unit.x / BUCKET) as i32, (unit.y / BUCKET) as i32);
        if current == previous {
            return;
        }
        self.buckets_dirty = true;
        if let Some(index) = self.bucket_lookup(previous.0, previous.1) {
            let members = &mut self.buckets[index].1;
            if let Some(position) = members.iter().position(|member| *member == reference) {
                members.remove(position);
            }
            if members.is_empty() {
                self.bucket_clear(previous.0, previous.1);
            }
        }
        let index = match self.bucket_lookup(current.0, current.1) {
            Some(index) => index,
            None => {
                let index = self.buckets.len();
                let members = self.spare_bucket_members.pop().unwrap_or_default();
                self.buckets.push((current, members));
                self.bucket_set(current.0, current.1, index);
                index
            }
        };
        self.buckets[index].1.push(reference);
    }

    pub(crate) fn insert_into_bucket(&mut self, reference: UnitRef) {
        if !self.buckets_initialized {
            return;
        }
        let unit = self.unit(reference);
        let cell = ((unit.x / BUCKET) as i32, (unit.y / BUCKET) as i32);
        let index = match self.bucket_lookup(cell.0, cell.1) {
            Some(index) => index,
            None => {
                let index = self.buckets.len();
                let members = self.spare_bucket_members.pop().unwrap_or_default();
                self.buckets.push((cell, members));
                self.bucket_set(cell.0, cell.1, index);
                index
            }
        };
        if !self.buckets[index].1.contains(&reference) {
            self.buckets[index].1.push(reference);
        }
        self.buckets_dirty = true;
    }

    // Read-only users can stop early. Mutation callers collect current bucket
    // membership and live positions before their first callback.
    pub fn attackers_near_iter(
        &self,
        x: f64,
        y: f64,
        radius: f64,
    ) -> impl Iterator<Item = UnitRef> + '_ {
        let radius_squared = radius * radius;
        let min_i = ((x - radius) / BUCKET) as i32;
        let max_i = ((x + radius) / BUCKET) as i32;
        let min_j = ((y - radius) / BUCKET) as i32;
        let max_j = ((y + radius) / BUCKET) as i32;
        (min_i..=max_i)
            .flat_map(move |i| {
                (min_j..=max_j)
                    .filter_map(move |j| self.bucket_lookup(i, j))
                    .flat_map(move |index| self.buckets[index].1.iter().copied())
            })
            .filter(move |&reference| {
                let unit = self.unit(reference);
                let dx = unit.x - x;
                let dy = unit.y - y;
                dx * dx + dy * dy <= radius_squared && unit.alive && !unit.extra.suspended
            })
    }

    pub fn attackers_near(&self, x: f64, y: f64, radius: f64) -> Vec<UnitRef> {
        self.attackers_near_iter(x, y, radius).collect()
    }

    pub fn defenders_near(&self, x: f64, y: f64, radius: f64) -> Vec<UnitRef> {
        let radius_squared = radius * radius;
        self.defenders_pool()
            .filter(|unit| {
                let dx = unit.x - x;
                let dy = unit.y - y;
                unit.alive && dx * dx + dy * dy <= radius_squared
            })
            .map(Unit::reference)
            .collect()
    }

    // battle.py:579-584: Totems count as both heights for attack eligibility.
    pub fn can_hit(&self, attacker: UnitRef, victim: UnitRef) -> bool {
        let attacker = self.unit(attacker);
        let victim = self.unit(victim);
        if !victim.alive || victim.underground || victim.extra.leaping {
            return false;
        }
        if victim.name_id == Name::Totem {
            return true;
        }
        if victim.flying {
            attacker.hits_air
        } else {
            attacker.hits_ground
        }
    }

    fn ensure_no_deploy_bitmap(&mut self) {
        if self.nd_bitmap_version == Some(self.grid.version) && !self.nd_bitmap.is_empty() {
            return;
        }
        if self.nd_version == Some(self.grid.version) {
            // An exported current-version set is authoritative; materialize
            // its bitmap without recomputing the exported red line.
            if self.nd_bitmap.is_empty() {
                self.rebuild_no_deploy_bitmap();
            }
            self.nd_bitmap_version = Some(self.grid.version);
            return;
        }
        let world = self.catalog.world;
        let world_i = world as i32;
        self.nd_bitmap.resize(world * world, false);
        self.nd_bitmap.fill(false);
        self.nd_oob_cache.clear();
        let mut mark = |x: i32, y: i32| {
            if x >= 0 && y >= 0 && x < world_i && y < world_i {
                self.nd_bitmap[x as usize * world + y as usize] = true;
            } else {
                self.nd_oob_cache.insert((x, y));
            }
        };
        for &(tx, ty) in &self.banner_tiles {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    mark(tx + dx, ty + dy);
                }
            }
        }
        for b in &self.buildings {
            if !b.alive || b.key == "tesla" || b.key == "banner" || b.size == 0 {
                continue;
            }
            let x0 = round_half_even(b.x - b.size as f64 / 2.0) as i32;
            let y0 = round_half_even(b.y - b.size as f64 / 2.0) as i32;
            for dx in -1..=b.size as i32 {
                for dy in -1..=b.size as i32 {
                    mark(x0 + dx, y0 + dy);
                }
            }
        }
        for w in &self.walls {
            if w.alive {
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        mark(w.tx + dx, w.ty + dy);
                    }
                }
            }
        }
        self.nd_bitmap_version = Some(self.grid.version);
    }

    // battle.py:370-390: the red line follows standing footprints and walls;
    // banners remain occupied, while Hidden Teslas never create a red line.
    pub fn live_no_deploy(&mut self) -> &std::collections::HashSet<(i32, i32)> {
        if self.nd_version == Some(self.grid.version) {
            if self.nd_bitmap.is_empty() {
                self.rebuild_no_deploy_bitmap();
            }
            self.nd_bitmap_version = Some(self.grid.version);
            return &self.nd_cache;
        }
        self.ensure_no_deploy_bitmap();
        self.nd_cache.clear();
        let world = self.catalog.world;
        for x in 0..world {
            let row = x * world;
            for y in 0..world {
                if self.nd_bitmap[row + y] {
                    self.nd_cache.insert((x as i32, y as i32));
                }
            }
        }
        self.nd_cache.extend(self.nd_oob_cache.iter().copied());
        self.nd_version = Some(self.grid.version);
        &self.nd_cache
    }

    fn rebuild_no_deploy_bitmap(&mut self) {
        let world = self.catalog.world;
        self.nd_bitmap.resize(world * world, false);
        self.nd_bitmap.fill(false);
        self.nd_oob_cache.clear();
        for &(x, y) in &self.nd_cache {
            if x >= 0 && y >= 0 && (x as usize) < world && (y as usize) < world {
                self.nd_bitmap[x as usize * world + y as usize] = true;
            } else {
                self.nd_oob_cache.insert((x, y));
            }
        }
    }

    pub(crate) fn rebuild_initial_no_deploy_bitmap(&mut self) {
        let world = self.catalog.world;
        self.initial_nd_bitmap.resize(world * world, false);
        self.initial_nd_bitmap.fill(false);
        for &(x, y) in &self.no_deploy {
            if x >= 0 && y >= 0 && (x as usize) < world && (y as usize) < world {
                self.initial_nd_bitmap[x as usize * world + y as usize] = true;
            }
        }
    }

    #[inline]
    pub fn initial_no_deploy_tile(&self, x: i32, y: i32) -> bool {
        let world = self.catalog.world;
        if x >= 0
            && y >= 0
            && (x as usize) < world
            && (y as usize) < world
            && !self.initial_nd_bitmap.is_empty()
        {
            self.initial_nd_bitmap[x as usize * world + y as usize]
        } else {
            self.no_deploy.contains(&(x, y))
        }
    }

    // Call live_no_deploy / ensure_no_deploy_bitmap first. Out-of-world
    // red-line cells still matter to playbook.inside, and remain in nd_oob_cache.
    pub fn no_deploy_tile(&self, x: i32, y: i32) -> bool {
        let world = self.catalog.world;
        if x >= 0 && y >= 0 && (x as usize) < world && (y as usize) < world {
            self.nd_bitmap[x as usize * world + y as usize]
        } else {
            self.nd_oob_cache.contains(&(x, y))
        }
    }

    pub fn can_deploy(&mut self, x: f64, y: f64) -> bool {
        let world = self.catalog.world as f64;
        if !(0.0 <= x && x < world && 0.0 <= y && y < world) {
            return false;
        }
        self.ensure_no_deploy_bitmap();
        !self.nd_bitmap[x as usize * self.catalog.world + y as usize]
    }

    pub fn deploy_tiles(&mut self) -> &[(f64, f64)] {
        if self.dt_version == Some(self.grid.version) {
            return &self.dt_cache;
        }
        self.ensure_no_deploy_bitmap();
        self.dt_cache.clear();
        let world = self.catalog.world;
        for x in 0..world {
            let row = x * world;
            for y in 0..world {
                if !self.nd_bitmap[row + y] {
                    self.dt_cache.push((x as f64 + 0.5, y as f64 + 0.5));
                }
            }
        }
        self.dt_version = Some(self.grid.version);
        &self.dt_cache
    }

    // battle.py:409-424: walls, rather than red-line occupancy, enclose holes.
    pub fn inside_spots(&mut self) -> Vec<(f64, f64)> {
        use std::collections::HashSet;
        self.ensure_no_deploy_bitmap();
        let world = self.catalog.world as i32;
        let walls: HashSet<_> = self
            .walls
            .iter()
            .filter(|w| w.alive)
            .map(|w| (w.tx, w.ty))
            .collect();
        let mut queue = Vec::new();
        for i in 0..world {
            for j in [0, world - 1] {
                queue.push((i, j));
            }
        }
        for i in 0..world {
            for j in [0, world - 1] {
                queue.push((j, i));
            }
        }
        let mut seen: HashSet<_> = queue.iter().copied().collect();
        while let Some((x, y)) = queue.pop() {
            // data/source/wiki/text/Wall_Home_Village.txt:30: diagonal gaps are passable.
            // https://clashofclans.fandom.com/wiki/Wall/Home_Village
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let next = (x + dx, y + dy);
                if 0 <= next.0
                    && next.0 < world
                    && 0 <= next.1
                    && next.1 < world
                    && !walls.contains(&next)
                    && !seen.contains(&next)
                {
                    seen.insert(next);
                    queue.push(next);
                }
            }
        }
        let mut spots = Vec::new();
        for x in 0..world {
            for y in 0..world {
                let tile = (x, y);
                if !seen.contains(&tile) && !self.no_deploy_tile(x, y) && !walls.contains(&tile) {
                    spots.push((x as f64 + 0.5, y as f64 + 0.5));
                }
            }
        }
        spots
    }

    // battle.py:427-455. Catalog summon_spec already includes heroes.summon_spec.
    pub fn spawn(
        &mut self,
        name: &str,
        team: Team,
        x: f64,
        y: f64,
        options: SpawnOptions,
    ) -> UnitRef {
        let town_hall = options
            .town_hall
            .filter(|th| *th != 0)
            .unwrap_or(self.town_hall);
        let level = options.level.unwrap_or_else(|| {
            Level::Int(
                self.catalog
                    .stats
                    .max_level(name, town_hall)
                    .filter(|lv| *lv != 0)
                    .unwrap_or(1),
            )
        });
        let nums = *self.catalog.numbers(name, &level);
        let spec = Arc::clone(&self.catalog.unit(name).summon_spec);
        self.uid += 1;
        let mut facing = (
            self.catalog.world as f64 / 2.0 - x,
            self.catalog.world as f64 / 2.0 - y,
        );
        if facing == (0.0, 0.0) {
            facing = (1.0, 0.0);
        }
        let is_hero = options.kind == Tag::Hero || options.kind == Tag::HeroClone;
        let unit = Unit {
            source: format!("unit:{name}").into(),
            name_id: Name::from_str(name),
            id: UnitId(self.uid),
            name: name.to_owned(),
            kind: options.kind,
            team,
            level: Some(level),
            x,
            y,
            hp: nums.hp,
            max_hp: nums.hp,
            base_max_hp: nums.hp,
            dmg: nums.dmg,
            interval: nums.interval,
            range: nums.range,
            speed: nums.speed,
            housing: nums.housing,
            flying: nums.flying || spec.walls == Tag::Fly,
            hits_air: nums.hits_air,
            hits_ground: nums.hits_ground,
            spec,
            alive: true,
            cooldown: 0.0,
            target: None,
            target_kind: None,
            wall_target: None,
            group: options.group,
            spawned_at: self.t,
            active_at: self.t,
            stuck: 0.0,
            frozen_until: 0.0,
            stun_until: 0.0,
            held_until: 0.0,
            invisible_until: 0.0,
            invuln_until: 0.0,
            move_slow: 1.0,
            move_slow_until: 0.0,
            atk_slow: 1.0,
            atk_slow_until: 0.0,
            rage_dmg: 1.0,
            rage_spd: 0.0,
            rage_until: 0.0,
            haste_spd: 0.0,
            haste_until: 0.0,
            iceblock_red: 0.0,
            iceblock_until: 0.0,
            dmg_taken_mult: 1.0,
            dmg_taken_until: 0.0,
            aura_bonus: 0.0,
            aura_dmg: 1.0,
            underground: false,
            aware_until: 0.0,
            last_hit: -100.0,
            poison_stack: 0,
            is_hero,
            kit: None,
            pet: None,
            owner: options.owner,
            follow: None,
            home: None,
            leash: 0.0,
            ability_used: false,
            decay: 0.0,
            dash: None,
            extra: UnitExtra {
                facing,
                ..UnitExtra::default()
            },
            damage_dealt: 0.0,
            in_pool: true,
            cache: UnitCache::default(),
        };
        let mut unit = unit;
        unit.populate_cache(&self.catalog);
        let reference = unit.reference();
        let is_aura_source = matches!(unit.name_id, Name::GrandWarden | Name::ApprenticeWarden);
        let pool = match team {
            Team::Atk => &mut self.attackers,
            Team::Def => &mut self.defenders,
        };
        let index = pool.len();
        pool.push(unit);
        self.register_unit(reference.id, team, index);
        if is_aura_source {
            self.aura_sources.push(reference);
            self.any_active_aura = true;
        }
        if team == Team::Atk {
            self.attacker_order.push(reference);
            self.buckets_dirty = true;
        }
        units::on_spawn(self, reference);
        if team == Team::Atk {
            heroes::new_member(self, reference);
        }
        if let Some(owner) = options.owner {
            units::inherit_clone(self, owner, reference);
        }
        reference
    }

    pub fn deploy(&mut self, mut deployment: Deployment) -> UnitRef {
        // battle.py:458-462: stable min retains x-major tile order on ties.
        if !self.can_deploy(deployment.x, deployment.y) {
            let mut best = None;
            let mut best_distance = f64::INFINITY;
            for &(x, y) in self.deploy_tiles() {
                // Python `** 2` is the C runtime's pow, which differs from
                // dx * dx in the last bit for some inputs (geom::py_pow).
                let distance =
                    geom::py_pow(x - deployment.x, 2.0) + geom::py_pow(y - deployment.y, 2.0);
                if best.is_none() || distance < best_distance {
                    best = Some((x, y));
                    best_distance = distance;
                }
            }
            let (x, y) = best.expect("no legal deployment tile");
            deployment.x = x;
            deployment.y = y;
        }
        self.start_battle();
        if self.first_deploy_t.is_none() {
            self.first_deploy_t = Some(self.t);
        }
        let record_kind = self
            .catalog
            .stats
            .record(&deployment.name)
            .at("kind")
            .str()
            .to_owned();
        let kind = match record_kind.as_str() {
            "hero" => "hero",
            "siege" => "siege",
            _ => "troop",
        };
        let reference = self.spawn(
            &deployment.name,
            Team::Atk,
            deployment.x,
            deployment.y,
            SpawnOptions {
                level: deployment.level.clone(),
                kind: Tag::from(kind),
                group: deployment.group.clone(),
                owner: None,
                town_hall: deployment.town_hall,
            },
        );
        let strength = self.plan.strength();
        let default_mode = self.plan.default_warden_mode().to_owned();
        let warden_air_range = if self.flyer_range == "gamedata" {
            self.catalog.game_ranges.get("Grand Warden|alt").copied()
        } else {
            None
        };
        let unit = self.unit_mut(reference);
        // battle.py:469-480: Stage's default Warden mode is ground.
        if unit.name_id == Name::GrandWarden {
            let mode = deployment.mode.as_deref().unwrap_or(&default_mode);
            assert!(
                mode == "air" || mode == "ground",
                "Grand Warden mode must be air or ground"
            );
            unit.flying = mode == "air";
            if unit.flying {
                if let Some(range) = warden_air_range {
                    unit.range = range;
                }
            }
        }
        if strength != 1.0 {
            unit.hp *= strength;
            unit.max_hp *= strength;
            unit.base_max_hp *= strength;
            unit.dmg *= strength;
            unit.extra.strength = strength;
        }
        if unit.is_hero {
            heroes::equip(self, reference);
            // battle.py:495-498: Phoenix follows as a grounded egg until hatching.
            if let Some(pet) = self.unit(reference).pet {
                if self.unit(pet).extra.egg {
                    self.unit_mut(pet).flying = false;
                }
            }
            let multiplier = self.atk_hero_mult;
            if multiplier != 1.0 {
                let unit = self.unit_mut(reference);
                unit.hp *= multiplier;
                unit.max_hp *= multiplier;
                unit.base_max_hp *= multiplier;
                unit.dmg *= multiplier;
            }
        }
        let unit = self.unit(reference);
        let is_hero = unit.is_hero;
        let housing = unit.housing;
        let activation_housing = if is_hero {
            25
        } else if kind == "siege" {
            1
        } else {
            housing
        };
        // battle.py:489-512: direct CC troops contribute no activation housing.
        if deployment.source != "cc" && deployment.source != "clan_castle" {
            self.deployed_housing += activation_housing;
        }
        // battle.py:502-518: donated sieges still count for Eagle activation,
        // but carry their own source and do not count for Monolith Arrow.
        let donated_siege = kind == "siege" && self.plan.siege_donated();
        let source = if donated_siege {
            "donated_siege"
        } else {
            deployment.source.as_str()
        };
        self.unit_mut(reference).extra.deployment_source = Some(source.to_owned());
        if source == "army"
            && ["troop", "super_troop", "hero", "siege"].contains(&record_kind.as_str())
        {
            self.monolith_housing += activation_housing;
        }
        if self.record {
            self.log_event(vec![
                LogValue::Float(round_decimal(self.t, 1)),
                LogValue::from("deploy"),
                LogValue::from(deployment.name),
                LogValue::Float(round_decimal(deployment.x, 1)),
                LogValue::Float(round_decimal(deployment.y, 1)),
            ]);
        }
        reference
    }

    // battle.py:787-810: Stage needs no plan validation.
    pub fn start_battle(&mut self) {
        assert!(!self.ended, "Battle has ended");
        self.scouting = false;
    }

    pub fn end_battle(&mut self) {
        self.ended = true;
    }

    pub fn run(&mut self) -> BattleResult {
        self.run_observed(|_, _| {})
    }

    fn run_observed(&mut self, mut observe: impl FnMut(&Battle, f64)) -> BattleResult {
        while !self.ended && (self.scouting || self.t < self.max_time) {
            let tick = self.t;
            let scouting = self.scouting;
            self.step();
            if self.scouting {
                continue;
            }
            if !scouting && self.t > tick {
                observe(self, tick);
            }
            if self.destroyed_counted >= self.total_counted || self.offense_finished() {
                break;
            }
        }
        self.ended = true;
        self.result()
    }

    /// Run the battle to completion while capturing a compact v1 `ReplayTrace`
    /// compatible with the offline HTML5 Canvas replay viewer.
    pub fn run_with_replay(
        &mut self,
        attacker_label: &str,
        base_label: &str,
    ) -> (BattleResult, crate::replay::ReplayTrace) {
        self.replay = Some(crate::replay::ReplayRecorder::new(
            self,
            attacker_label.to_owned(),
            base_label.to_owned(),
        ));
        let result = self.run();
        let recorder = self.replay.take().expect("active replay recorder");
        let trace = recorder.finish(self);
        (result, trace)
    }

    /// Run the battle to completion while capturing first-principles `BattleTelemetry`
    /// (44x44 village trajectory heatmaps, spell-forcing, trap, CC, and hero metrics).
    pub fn run_with_telemetry(&mut self) -> (BattleResult, crate::telemetry::BattleTelemetry) {
        self.run_with_telemetry_observed(|_, _| {})
    }

    /// Read the completed state of each simulated tick using the same timestamp
    /// as the telemetry sampler. Observers cannot change targeting or RNG.
    pub fn run_with_telemetry_observed(
        &mut self,
        observe: impl FnMut(&Battle, f64),
    ) -> (BattleResult, crate::telemetry::BattleTelemetry) {
        self.telemetry = Some(crate::telemetry::TelemetryRecorder::new(self));
        let result = self.run_observed(observe);
        let recorder = self.telemetry.take().expect("active telemetry recorder");
        let telemetry = recorder.finish(self);
        (result, telemetry)
    }

    /// Capture combat attribution without retaining every attack in normal evaluations.
    pub fn run_with_air_telemetry(
        &mut self,
        observe: impl FnMut(&Battle, f64),
    ) -> (
        BattleResult,
        crate::telemetry::BattleTelemetry,
        crate::telemetry::air::AirCombat,
    ) {
        let mut recorder = crate::telemetry::TelemetryRecorder::new(self);
        recorder.air = Some(Box::default());
        self.telemetry = Some(recorder);
        let result = self.run_observed(observe);
        let mut recorder = self.telemetry.take().expect("active telemetry recorder");
        let combat = *recorder.air.take().expect("air tracking enabled");
        (result, recorder.finish(self), combat)
    }

    #[inline]
    pub fn record_replay_event(
        &mut self,
        kind: &'static str,
        x: f64,
        y: f64,
        label: impl Into<String>,
    ) {
        if let Some(recorder) = &mut self.replay {
            recorder.push_event(kind, x, y, label.into());
        }
    }

    pub fn offense_finished(&self) -> bool {
        // battle.py:821-855: Stage has no spell inventory or deferred callbacks.
        if self.attackers_pool().any(|unit| {
            unit.alive
                && !matches!(unit.name_id, Name::Healer | Name::Unicorn | Name::Totem)
                && unit.kind != Tag::SiegeIdle
        }) {
            return false;
        }
        if self.deployments[self.next_deploy..]
            .iter()
            .any(|d| d.name != "Healer")
            || match &self.plan {
                Plan::Attack(p) => p.has_offensive_pending(self),
                Plan::Playbook(p) => p.has_offensive_pending(self),
                Plan::Running(_) | Plan::Stage { .. } => self.plan.has_pending(),
            }
        {
            return false;
        }
        if !self.fast_end {
            if let Some(p) = self.plan.attack() {
                if crate::plans::count(&p.spells, "lightning") != 0
                    || crate::plans::count(&p.spells, "eq") != 0
                {
                    return false;
                }
            }
        }
        // battle.py:853-858: an offensive quake or delayed Blimp CC cargo stays active.
        if self.pending.iter().any(|pending| {
            pending.extra.blimp_cc.is_some()
                || matches!(
                    pending.actor,
                    Some(EntityRef::Unit(UnitRef {
                        team: Team::Atk,
                        ..
                    }))
                )
                || pending.extra.quake.is_some() && pending.team == Team::Def
        }) {
            return false;
        }
        !self.fields.iter().any(|field| {
            [
                "lightning",
                "quake",
                "rolling_log",
                "revive_cast",
                "revive_due",
                "summon",
                "santa",
                "birthday",
            ]
            .contains(&field.kind.as_str())
        })
    }

    pub fn result(&mut self) -> BattleResult {
        // battle.py:872-890: result() itself can append the onboard cargo event.
        if self.record && !self.onboard_cargo.is_empty() {
            let cargo = self
                .onboard_cargo
                .iter()
                .map(|entry| {
                    let level = match &entry.level {
                        Level::Int(level) => LogValue::Int(*level),
                        Level::Text(level) => LogValue::from(level.clone()),
                    };
                    let mut row = vec![
                        ("name".to_owned(), LogValue::from(entry.name.clone())),
                        ("level".to_owned(), level),
                        ("source".to_owned(), LogValue::from(entry.source.clone())),
                    ];
                    row.extend(
                        entry
                            .unknown
                            .iter()
                            .map(|(key, value)| (key.clone(), exported_value(self, value))),
                    );
                    LogValue::Map(row)
                })
                .collect();
            self.log_event(vec![
                LogValue::Float(round_decimal(self.t, 1)),
                LogValue::from("onboard_cc"),
                LogValue::List(cargo),
            ]);
        }
        let mut destroyed: Vec<(String, usize)> = Vec::new();
        let mut surviving = Vec::new();
        for building in &self.buildings {
            if building.counted && !building.alive {
                if let Some((_, count)) = destroyed.iter_mut().find(|(key, _)| *key == building.key)
                {
                    *count += 1;
                } else {
                    destroyed.push((building.key.clone(), 1));
                }
            }
            if building.alive && building.is_defense {
                surviving.push(building.key.clone());
            }
        }
        BattleResult {
            stars: self.stars(),
            destruction: self.destruction(),
            th_destroyed: self.th.is_some_and(|id| !self.building(id).alive),
            time: round_decimal(self.t, 1),
            destroyed_keys: destroyed,
            surviving_defenses: surviving,
            units_left: self.attackers_pool().filter(|unit| unit.alive).count(),
            log: self.log.clone(),
        }
    }

    // battle.py:893-950: retain exact subsystem order and snapshot iteration.
    pub fn step(&mut self) {
        if self.ended || self.t >= self.max_time {
            return;
        }
        if self.scouting {
            self.scout_time = self.params.scout_time.min(self.scout_time + self.dt);
            if self.scout_time >= self.params.scout_time {
                self.start_battle();
            }
            return;
        }
        let t = self.t;
        while self.next_deploy < self.deployments.len()
            && self.deployments[self.next_deploy].time <= t
        {
            self.deploy(self.deployments[self.next_deploy].clone());
            self.next_deploy += 1;
        }
        self.rebuild_buckets_if_dirty();
        self.plan_on_tick();
        if self.ended {
            return;
        }
        self.refresh_buckets_if_dirty();
        self.src_obj = None;
        self.src = Source::Literal("spell");
        self.effect = Tag::Spell;
        spells::tick(self);
        self.refresh_buckets_if_dirty();
        self.resolve_pending();
        self.refresh_buckets_if_dirty();
        self.src = Source::Literal("trap");
        self.src_obj = None;
        self.effect = Tag::Trap;
        traps::tick(self);
        self.refresh_buckets_if_dirty();
        self.castle();
        heroes::guardians_tick(self);
        defense::bell_tick(self);
        defense::builders_tick(self);
        let mut actors = std::mem::take(&mut self.actor_scratch);
        actors.clear();
        actors.extend(self.attackers_pool().map(Unit::reference));
        for &reference in &actors {
            if self.unit(reference).alive {
                effects::damage_source(
                    self,
                    Some(EntityRef::Unit(reference)),
                    Tag::Attack,
                    |battle| {
                        battle.act_attacker(reference);
                    },
                );
            }
        }
        actors.clear();
        self.actor_scratch = actors;
        self.refresh_buckets_if_dirty();
        self.separate();
        self.rebuild_buckets_if_dirty();
        let spatial = Arc::clone(&self.spatial);
        for &index in &spatial.armed_buildings {
            let building = &self.buildings[index];
            if building.alive && building.weapon.is_some() {
                let id = building.id;
                self.src = building.source.clone();
                effects::damage_source(
                    self,
                    Some(EntityRef::Building(id)),
                    Tag::Attack,
                    |battle| {
                        defense::act(battle, id);
                    },
                );
            }
        }
        let mut actors = std::mem::take(&mut self.actor_scratch);
        actors.clear();
        actors.extend(self.defenders_pool().map(Unit::reference));
        for &reference in &actors {
            let unit = self.unit(reference);
            if unit.alive {
                self.src = unit.source.clone();
                effects::damage_source(
                    self,
                    Some(EntityRef::Unit(reference)),
                    Tag::Attack,
                    |battle| {
                        battle.act_defender(reference);
                    },
                );
            }
        }
        actors.clear();
        self.actor_scratch = actors;
        self.src_obj = None;
        if round_half_even(t * 10.0) as i64 % 50 == 0 {
            self.grid.prune();
        }
        // battle.py:940-947: retire list membership without invalidating ids.
        if self.attackers_pool().count() > 160 {
            // local/research/usage/bag-of-frostmites.md: generated Frostmites
            // can die between plan ticks; retain their history before pruning.
            // https://clashofclans.fandom.com/wiki/Bag_of_Frostmites
            if let Plan::Playbook(plan) = &mut self.plan {
                for unit in &self.attackers {
                    if unit.in_pool
                        && unit.kind != Tag::HeroClone
                        && !plan.deployed.contains(&unit.name)
                    {
                        plan.deployed.push(unit.name.clone());
                    }
                }
            }
            for unit in &mut self.attackers {
                if unit.in_pool && !unit.alive && !unit.is_hero && unit.extra.recalled.is_none() {
                    unit.in_pool = false;
                    self.buckets_dirty = true;
                }
            }
        }
        if self.defenders_pool().count() > 80 {
            for unit in &mut self.defenders {
                if unit.in_pool && !unit.alive {
                    unit.in_pool = false;
                }
            }
        }
        if self.record && round_half_even(t * 10.0) as i64 % 5 == 0 {
            self.frames.push(self.snapshot());
        }
        if self.telemetry.is_some() {
            let mut recorder = self.telemetry.take().expect("telemetry recorder");
            recorder.sample_tick(self);
            self.telemetry = Some(recorder);
        }
        self.t = round6(t + self.dt);
        if self.replay.is_some() {
            let mut recorder = self.replay.take().expect("replay recorder");
            recorder.sample(self, false);
            self.replay = Some(recorder);
        }
    }

    fn plan_on_tick(&mut self) {
        let placeholder = match &mut self.plan {
            Plan::Attack(plan) => Plan::Running(RunningPlan {
                config: Arc::clone(&plan.config),
                snipe_claimed: std::mem::take(&mut plan.snipe_claimed),
                cc_released: plan.cc_released,
            }),
            Plan::Playbook(plan) => Plan::Running(RunningPlan {
                config: Arc::clone(&plan.attack.config),
                snipe_claimed: std::mem::take(&mut plan.attack.snipe_claimed),
                cc_released: plan.attack.cc_released,
            }),
            Plan::Stage { .. } | Plan::Running(_) => return,
        };
        let mut active = std::mem::replace(&mut self.plan, placeholder);
        match &mut active {
            Plan::Attack(running) => {
                running.on_tick(self);
                if let Plan::Running(done) = &mut self.plan {
                    running.snipe_claimed = std::mem::take(&mut done.snipe_claimed);
                    running.cc_released |= done.cc_released;
                }
            }
            Plan::Playbook(running) => {
                running.on_tick(self);
                if let Plan::Running(done) = &mut self.plan {
                    running.attack.snipe_claimed = std::mem::take(&mut done.snipe_claimed);
                    running.attack.cc_released |= done.cc_released;
                }
            }
            _ => unreachable!(),
        }
        self.plan = active;
    }

    pub(crate) fn populate_runtime_caches(&mut self) {
        let catalog = Arc::clone(&self.catalog);
        self.rebuild_initial_no_deploy_bitmap();
        self.spatial = Arc::new(crate::compiled::StaticSpatialGrid::build(
            &self.buildings,
            &self.walls,
        ));
        for building in &mut self.buildings {
            defense::populate_weapon_cache(&catalog, building);
        }
        for index in 0..self.builders.len() {
            let owner_id = self.builders[index].owner;
            let owner = self.building(owner_id);
            let speed = catalog.stats.attrs(&owner.name).at("speed_display").f64() / 8.0;
            let repair_per_hit = catalog
                .stats
                .get(
                    &owner.name,
                    owner.level.as_ref().expect("Builder's Hut level"),
                    &["Repair per Hit"],
                    None,
                )
                .expect("Builder's Hut repair per hit");
            self.builders[index].speed = speed;
            self.builders[index].repair_per_hit = repair_per_hit;
        }
        self.aura_sources.clear();
        self.has_crown = false;
        self.any_active_aura = false;
        for unit in self.attackers.iter_mut().chain(self.defenders.iter_mut()) {
            unit.populate_cache(&catalog);
            if let Some(kit) = &mut unit.kit {
                kit.populate_cache(&catalog);
                if kit.has_dark_crown {
                    self.has_crown = true;
                    self.any_active_aura = true;
                }
            }
            if matches!(unit.name_id, Name::GrandWarden | Name::ApprenticeWarden) {
                self.aura_sources.push(unit.reference());
                self.any_active_aura = true;
            }
            if unit.aura_bonus != 0.0
                || unit.aura_dmg != 1.0
                || !unit.extra.rage_auras.is_empty()
                || unit.extra.meteor_aura_transfer
            {
                self.any_active_aura = true;
            }
        }
    }

    // battle.py:952-958: frames are independent of the per-tick trace.
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            t: round_decimal(self.t, 1),
            units: self
                .attackers_pool()
                .chain(self.defenders_pool())
                .filter(|unit| unit.alive)
                .map(|unit| SnapshotUnit {
                    name: unit.name.clone(),
                    x: round_decimal(unit.x, 2),
                    y: round_decimal(unit.y, 2),
                    hp_fraction: round_decimal(unit.hp / 1.0_f64.max(unit.max_hp), 2),
                    team: unit.team,
                })
                .collect(),
            dead: self
                .buildings
                .iter()
                .filter(|b| !b.alive && b.key != "banner")
                .map(|b| b.id)
                .collect(),
            walls: self
                .walls
                .iter()
                .filter(|w| !w.alive)
                .map(|w| (w.tx, w.ty))
                .collect(),
        }
    }
}
