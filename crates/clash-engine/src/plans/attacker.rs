//! Ports committed plans.py:199-327,766-1523,1877-2070,2281-2469.
//! Scouting is deterministic; caches retain the reference's complete score keys.

use super::*;
use crate::catalog::game_float;
use crate::geom;
use crate::grid::RES;
use std::cell::Cell;

pub type Band = (f64, f64, f64, f64, f64);
pub type Cluster = (f64, f64, f64, usize);

#[derive(Clone, Debug, PartialEq)]
pub struct ClusterEffect {
    pub kind: String,
    pub radius: f64,
    pub damage: f64,
}

impl ClusterEffect {
    fn new(kind: &str, radius: f64, damage: f64) -> Self {
        Self {
            kind: kind.to_owned(),
            radius,
            damage,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ScoreKey {
    effects: Vec<ClusterEffect>,
    points: Vec<(f64, f64)>,
    min_kills: usize,
    band: Option<Band>,
    hp: Option<Vec<f64>>,
    eq_hits: Option<Vec<usize>>,
}

#[derive(Default)]
pub struct ClusterCache {
    version: Option<(f64, Vec<(BuildingId, f64, usize)>)>,
    points: Vec<((Option<(f64, f64)>, Option<f64>), Vec<(f64, f64)>)>,
    scores: Vec<(ScoreKey, Option<Cluster>)>,
}

#[derive(Clone, Debug)]
pub struct DefenseSnipe {
    pub target: BuildingId,
    pub tool: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub value: f64,
    pub seconds: f64,
    pub cost: f64,
    pub damage: Vec<(BuildingId, f64)>,
    pub casts: i64,
    pub confidence: f64,
}

impl DefenseSnipe {
    pub fn load(value: &Json) -> Self {
        Self {
            target: BuildingId(value.at("target").at("$building").usize()),
            tool: value.at("tool").str().to_owned(),
            kind: value.at("kind").str().to_owned(),
            x: value.at("x").f64(),
            y: value.at("y").f64(),
            value: value.at("value").f64(),
            seconds: number(value, "seconds", 0.0),
            cost: number(value, "cost", 0.0),
            damage: value
                .at("damage")
                .obj()
                .iter()
                .map(|(id, damage)| {
                    (
                        BuildingId(id.parse().expect("snipe building id")),
                        damage.f64(),
                    )
                })
                .collect(),
            casts: number(value, "casts", 0.0) as i64,
            confidence: number(value, "confidence", 1.0),
        }
    }
}

// Playbook overrides are captured from the current steps, never from scout RNG.
#[derive(Clone, Debug, Default)]
pub struct ScoutingContext {
    pub inventory: Vec<(String, i64)>,
    pub unavailable: Vec<String>,
    pub roles: Vec<(String, String)>,
    pub reservations: Vec<(String, i64)>,
    pub pending_spells: Vec<(String, i64)>,
    pub pending_heroes: Vec<String>,
    pub reserve_lightning: bool,
    pub used_spell_reservations: Cell<bool>,
}

pub fn band_hit(building: &Building, band: Band, kind: &str, radius: f64) -> bool {
    let (x, y, dx, dy, length) = band;
    let along = (building.x - x) * dx + (building.y - y) * dy;
    if kind == "arrow" {
        let off = ((building.x - x) * dy - (building.y - y) * dx).abs();
        return 0.0 < along && along < length && off <= building.half_hit + radius;
    }
    clash_layout::tactical::air_opening::dash_intersects(
        (x, y),
        (dx, dy),
        length,
        (building.x, building.y),
        building.half_hit,
        radius,
    )
}

fn storage(key: &str) -> bool {
    matches!(key, "gs" | "es" | "ds")
}

fn damage_spell_targetable(battle: &Battle, building: &Building, kind: &str) -> bool {
    // local/research/usage/lightning-spell.md: Invisibility allows spell damage;
    // Overgrowth and unrevealed Teslas do not. Mirror spells tick/quake_hit.
    // https://clashofclans.fandom.com/wiki/Lightning_Spell
    if !building.alive
        || battle.t < building.overgrown_until
        || building.key == "tesla" && !building.revealed
        || storage(&building.key)
    {
        return false;
    }
    match kind {
        "lightning" => !matches!(building.key.as_str(), "th" | "cc"),
        "quake" => building.counted,
        _ => false,
    }
}

impl AttackPlan {
    pub fn defense_cluster(
        &self,
        battle: &mut Battle,
        effects: &[ClusterEffect],
        hp: Option<&[(BuildingId, f64)]>,
        eq_hits: Option<&[(BuildingId, usize)]>,
        points: Option<&[(f64, f64)]>,
        min_kills: usize,
        band: Option<Band>,
        mut center: Option<(f64, f64)>,
        mut reach: Option<f64>,
    ) -> Option<Cluster> {
        let defenses: Vec<_> = battle
            .visible_buildings()
            .filter(|b| {
                b.is_defense
                    && (battle.building_targetable(b.id)
                        || effects
                            .iter()
                            .any(|effect| damage_spell_targetable(battle, b, &effect.kind)))
                    && !self.snipe_claimed.contains(&b.id)
                    && hp.is_none_or(|hp| lookup(hp, b.id, b.hp) > 1e-9)
            })
            .map(|b| b.id)
            .collect();
        if defenses.is_empty() || effects.is_empty() {
            return None;
        }
        let version = (
            battle.t,
            defenses
                .iter()
                .map(|id| {
                    let b = battle.building(*id);
                    (*id, b.hp, b.eq_hits)
                })
                .collect(),
        );
        if battle.cluster_cache.version.as_ref() != Some(&version) {
            battle.cluster_cache = ClusterCache {
                version: Some(version),
                ..ClusterCache::default()
            };
        }
        let points = if let Some(points) = points {
            points.to_vec()
        } else {
            if center.is_none() {
                // The reference includes pets/Totems here if their group is main.
                let army: Vec<_> = battle
                    .attackers_pool()
                    .filter(|u| u.alive && u.group == "main")
                    .map(Unit::reference)
                    .collect();
                if !army.is_empty() {
                    center = Some(centroid(battle, &army));
                    reach = Some(18.0);
                }
            }
            let key = (center, reach);
            if let Some((_, points)) = battle.cluster_cache.points.iter().find(|(k, _)| *k == key) {
                points.clone()
            } else {
                let mut nearby: Vec<_> = defenses
                    .iter()
                    .copied()
                    .filter(|id| match (center, reach) {
                        (Some((x, y)), Some(reach)) => {
                            battle.building(*id).edge_distance(x, y) <= reach
                        }
                        _ => true,
                    })
                    .collect();
                nearby.sort_by(|a, b| {
                    threat(&battle.building(*b).key, 1.0)
                        .total_cmp(&threat(&battle.building(*a).key, 1.0))
                });
                let points: Vec<_> = nearby
                    .into_iter()
                    .take(24)
                    .map(|id| {
                        let b = battle.building(id);
                        (b.x, b.y)
                    })
                    .collect();
                battle.cluster_cache.points.push((key, points.clone()));
                points
            }
        };
        let key = ScoreKey {
            effects: effects.to_vec(),
            points: points.clone(),
            min_kills,
            band,
            hp: hp.map(|hp| {
                defenses
                    .iter()
                    .map(|id| lookup(hp, *id, battle.building(*id).hp))
                    .collect()
            }),
            eq_hits: eq_hits.map(|hits| {
                defenses
                    .iter()
                    .map(|id| lookup(hits, *id, battle.building(*id).eq_hits))
                    .collect()
            }),
        };
        if let Some((_, result)) = battle.cluster_cache.scores.iter().find(|(k, _)| *k == key) {
            return *result;
        }
        let mut best: Option<Cluster> = None;
        for (x, y) in points {
            let mut score = 0.0;
            let mut kills = 0;
            for id in &defenses {
                let b = battle.building(*id);
                let remaining = hp.map_or(b.hp, |hp| lookup(hp, *id, b.hp));
                let mut damage = 0.0;
                let mut quakes = eq_hits.map_or(b.eq_hits, |hits| lookup(hits, *id, b.eq_hits));
                for effect in effects {
                    let kind = effect.kind.as_str();
                    if matches!(kind, "arrow" | "dash") {
                        if band_hit(b, band.expect("line scoring band"), kind, effect.radius) {
                            damage += if kind == "arrow" {
                                clash_layout::tactical::air_opening::arrow_damage(
                                    effect.damage,
                                    b.key == "ad",
                                )
                            } else {
                                effect.damage
                            };
                        }
                        continue;
                    } else if b.edge_distance(x, y) > effect.radius {
                        continue;
                    }
                    if kind == "lightning"
                        && (storage(&b.key) || matches!(b.key.as_str(), "th" | "cc"))
                    {
                        continue;
                    }
                    if kind == "quake" {
                        damage += b.max_hp * effect.damage / (2 * quakes + 1) as f64;
                        quakes += 1;
                    } else {
                        damage += effect.damage;
                    }
                }
                score += threat(&b.key, 1.0) * 1.0_f64.min(damage / remaining);
                if damage >= remaining - 1e-9 {
                    kills += 1;
                }
            }
            if score > 0.0 && kills >= min_kills && best.is_none_or(|best| score > best.2) {
                best = Some((x, y, score, kills));
            }
        }
        battle.cluster_cache.scores.push((key, best));
        best
    }

    pub fn charge_point(&self, battle: &mut Battle, angle: f64, lateral: f64) -> (f64, f64) {
        let center = battle.catalog.world as f64 / 2.0;
        let origin = edge_point(battle, angle, lateral);
        let direction = py_atan2(origin.1 - center, origin.0 - center);
        let buildings: Vec<_> = battle.visible_buildings().map(|b| b.id).collect();
        let mut candidates = Vec::new();
        for id in buildings {
            let b = battle.building(id);
            if !b.is_defense || !battle.building_targetable(id) {
                continue;
            }
            let bearing = py_atan2(b.y - center, b.x - center);
            if py_cos(bearing - direction) < py_cos(std::f64::consts::PI / 4.0) {
                continue;
            }
            let (x, y) = edge_point(battle, bearing, lateral);
            let b = battle.building(id);
            if b.edge_distance(x, y) <= 12.0 {
                candidates.push((b.x, b.y));
            }
        }
        let effects = [ClusterEffect::new("damage", 6.0, f64::INFINITY)];
        let cluster = self.defense_cluster(
            battle,
            &effects,
            None,
            None,
            Some(&candidates),
            0,
            None,
            None,
            None,
        );
        match cluster {
            Some(cluster) => edge_point(
                battle,
                py_atan2(cluster.1 - center, cluster.0 - center),
                lateral,
            ),
            None => edge_point(battle, angle, lateral),
        }
    }

    fn snipe_loadout(&self, battle: &Battle, name: &str) -> HeroLoadout {
        self.loadouts
            .iter()
            .find(|(hero, _)| hero == name)
            .map(|(_, loadout)| loadout.clone())
            .unwrap_or_else(|| heroes::default_loadout(battle, name).expect("default hero loadout"))
    }

    fn owned(&self, name: &str) -> bool {
        !self.account_equipment || self.equipment_levels.iter().any(|(item, _)| item == name)
    }

    fn equipment_level(&self, battle: &Battle, name: &str) -> Level {
        self.equipment_levels
            .iter()
            .find(|(item, _)| item == name)
            .and_then(|(_, level)| level.clone())
            .filter(level_truth)
            .unwrap_or_else(|| {
                Level::Int(
                    battle
                        .catalog
                        .stats
                        .max_level(name, self.town_hall)
                        .expect("equipment max level"),
                )
            })
    }

    pub fn has_backpack(&self, battle: &Battle) -> bool {
        self.snipe_loadout(battle, "Dragon Duke")
            .equipment
            .iter()
            .any(|item| item == "Rocket Backpack")
            && self.owned("Rocket Backpack")
    }

    pub fn backpack_point(&self, battle: &mut Battle, angle: f64, lateral: f64) -> (f64, f64) {
        let level = self.equipment_level(battle, "Rocket Backpack");
        let damage = game_float(
            battle.catalog.equipment_ability("Rocket Backpack", &level),
            "ActAsPenetratingDamage",
        );
        let point = edge_point(battle, angle, lateral);
        // Pre-collect targetable visible defenses once so the 360-angle sweep runs
        // without allocating 360 ScoreKeys or polluting battle.cluster_cache.
        let defenses: Vec<(BuildingId, f64)> = battle
            .visible_buildings()
            .filter(|b| {
                b.is_defense
                    && (battle.building_targetable(b.id)
                        || damage_spell_targetable(battle, b, "dash"))
                    && !self.snipe_claimed.contains(&b.id)
                    && b.hp > 1e-9
            })
            .map(|b| (b.id, threat(&b.key, 1.0)))
            .collect();
        if defenses.is_empty() {
            return point;
        }
        let mut best: Option<(f64, f64, f64)> = None;
        for index in 0..360 {
            let (x, y) = if index == 0 {
                point
            } else {
                edge_point(
                    battle,
                    angle + index as f64 * (std::f64::consts::PI / 180.0),
                    0.0,
                )
            };
            if !battle.can_deploy(x, y) {
                continue;
            }
            let (dx, dy, length, radius) = heroes::dash_geometry(battle, x, y, (1.0, 0.0));
            let band = (x, y, dx, dy, length);
            let mut score = 0.0;
            for &(id, w) in &defenses {
                let b = battle.building(id);
                if band_hit(b, band, "dash", radius) {
                    score += w * 1.0_f64.min(damage / b.hp);
                }
            }
            if score > 0.0 && best.is_none_or(|b| score > b.2) {
                best = Some((x, y, score));
            }
        }
        best.map_or(point, |best| (best.0, best.1))
    }
}

fn lookup<T: Copy>(items: &[(BuildingId, T)], id: BuildingId, default: T) -> T {
    items
        .iter()
        .find(|(key, _)| *key == id)
        .map_or(default, |(_, value)| *value)
}

fn level_truth(level: &Level) -> bool {
    match level {
        Level::Int(value) => *value != 0,
        Level::Text(value) => !value.is_empty(),
    }
}

impl AttackPlan {
    pub fn cluster_effects(
        &self,
        battle: &Battle,
        kind: &str,
        mut count: i64,
    ) -> Vec<ClusterEffect> {
        let mut effects = Vec::new();
        for stock in &self.stock {
            if stock.name != spell_name(kind) || stock.remaining <= 0 {
                continue;
            }
            let level = stock.level.as_ref().expect("resolved spell stock level");
            let radius = battle
                .catalog
                .resolved
                .at("zap_radii")
                .at(&format!("{}|{level}", stock.name))
                .f64();
            let value = if kind == "eq" {
                battle
                    .catalog
                    .stats
                    .get(&stock.name, level, &["Building Damage %"], None)
                    .expect("quake damage")
                    / 100.0
            } else {
                battle
                    .catalog
                    .stats
                    .get(&stock.name, level, &["damage", "Damage"], None)
                    .expect("spell damage")
            };
            let take = count.min(stock.remaining);
            for _ in 0..take {
                effects.push(ClusterEffect::new(
                    if kind == "eq" { "quake" } else { kind },
                    radius,
                    value,
                ));
            }
            count -= take;
            if count == 0 {
                break;
            }
        }
        effects
    }

    pub fn unreserved_spells(&self, kind: &str, fallback: bool) -> i64 {
        let mut available = count(&self.spells, kind);
        if fallback {
            if let Some(context) = &self.scouting_context {
                context.used_spell_reservations.set(true);
                if available <= count(&context.reservations, kind) {
                    return 0;
                }
                available -= count(&context.pending_spells, kind);
            }
        }
        available.max(0)
    }

    pub fn cluster_state(
        &self,
        battle: &Battle,
    ) -> (Vec<(BuildingId, f64)>, Vec<(BuildingId, usize)>) {
        let mut targets: Vec<_> = battle
            .visible_buildings()
            .filter(|b| b.alive)
            .map(|b| ZapTarget {
                id: b.id,
                hp: b.hp,
                eq_hits: b.eq_hits,
            })
            .collect();
        let mut casts = Vec::new();
        for pending in &battle.pending {
            if let Some(shared) = &pending.extra.quake {
                let field = shared.borrow();
                if field.kind == Tag::Quake {
                    account_cluster(
                        battle,
                        &field,
                        1.0,
                        ZapCast::Pending(Rc::as_ptr(shared) as usize),
                        &mut targets,
                        &mut casts,
                    );
                }
            }
        }
        for (index, field) in battle.fields.iter().enumerate() {
            if matches!(field.kind, Tag::Lightning | Tag::Quake) {
                let hits = if field.kind == Tag::Quake { 5.0 } else { 1.0 };
                account_cluster(
                    battle,
                    field,
                    hits,
                    ZapCast::Field(index),
                    &mut targets,
                    &mut casts,
                );
            }
        }
        let hp = targets
            .iter()
            .map(|target| {
                let hp = if self.snipe_claimed.contains(&target.id) {
                    0.0
                } else {
                    target.hp
                };
                (target.id, hp)
            })
            .collect();
        let hits = targets
            .iter()
            .map(|target| (target.id, target.eq_hits))
            .collect();
        (hp, hits)
    }

    fn spare_quakes(&self, battle: &Battle) -> i64 {
        let available = self.unreserved_spells("eq", self.fallback);
        let mut reserved = self.fallback_quakes.len() as i64;
        if self.ground
            && !self.allowed_spell("jump")
            && battle.walls.iter().any(|w| w.alive)
            && count(&self.spells, "eq") >= 4
        {
            reserved = reserved.max(4);
        }
        if self.p("eq_core_dist") > 2.0 && self.last("eq_core") < 0.0 {
            reserved = reserved.max(round_half_even(self.p("eq_core_n")) as i64);
        }
        (available - reserved).max(0)
    }

    fn allowed_spell(&self, kind: &str) -> bool {
        if self.fallback {
            if let Some(context) = &self.scouting_context {
                context.used_spell_reservations.set(true);
                return count(&self.spells, kind) > count(&context.reservations, kind);
            }
        }
        self.have(kind)
    }

    fn hold_line_quake(&self, battle: &Battle) -> bool {
        for (name, equipment) in [
            ("Archer Queen", "Giant Arrow"),
            ("Dragon Duke", "Rocket Backpack"),
        ] {
            let deployed: Vec<_> = battle
                .attackers_pool()
                .filter(|u| u.name == name && u.kind != Tag::HeroClone)
                .collect();
            if !deployed.is_empty() {
                if deployed.iter().any(|u| {
                    u.alive
                        && !u.ability_used
                        && u.kit.as_ref().is_some_and(|kit| kit.has(equipment))
                        && u.extra.line_quake_until.is_none()
                }) {
                    return true;
                }
                continue;
            }
            if !self
                .snipe_loadout(battle, name)
                .equipment
                .iter()
                .any(|item| item == equipment)
                || !self.owned(equipment)
            {
                continue;
            }
            let pending = self.scouting_context.as_ref().map_or_else(
                || {
                    self.push_heroes.iter().any(|hero| hero == name)
                        || self.funnel_heroes.iter().any(|(hero, _)| hero == name)
                        || self.charge_hero.as_deref() == Some(name)
                },
                |context| context.pending_heroes.iter().any(|hero| hero == name),
            );
            if pending {
                return true;
            }
        }
        false
    }

    pub fn spare_lightning_cluster(&mut self, battle: &mut Battle) -> bool {
        if !self.cluster_casts.is_empty() {
            let (kind, x, y) = self.cluster_casts.remove(0);
            let effects = if self.allowed_spell(&kind) {
                self.cluster_effects(battle, &kind, 1)
            } else {
                Vec::new()
            };
            let cluster = if effects.is_empty() {
                None
            } else {
                self.defense_cluster(
                    battle,
                    &effects,
                    None,
                    None,
                    Some(&[(x, y)]),
                    0,
                    None,
                    None,
                    None,
                )
            };
            if cluster.is_some() {
                self.use_spell(battle, &kind, x, y);
                return true;
            }
            self.cluster_casts.clear();
        }
        let available = self.unreserved_spells("lightning", self.fallback);
        if available == 0 {
            return false;
        }
        if self.finish_damage_spell(battle, "lightning", available) {
            return true;
        }
        let (hp, eq_hits) = self.cluster_state(battle);
        if battle
            .visible_buildings()
            .any(|b| b.alive && b.key == "ad" && lookup(&hp, b.id, 0.0) > 1e-9)
        {
            return false;
        }
        let effects = self.cluster_effects(battle, "lightning", available);
        let mut combo: Option<(Cluster, usize)> = None;
        if available >= 2 && self.spare_quakes(battle) > i64::from(self.hold_line_quake(battle)) {
            let quake = self.cluster_effects(battle, "eq", 1);
            for count in [2, 3] {
                if count > available as usize {
                    break;
                }
                let mut combined = quake.clone();
                combined.extend_from_slice(&effects[..count.min(effects.len())]);
                let candidate = self.defense_cluster(
                    battle,
                    &combined,
                    Some(&hp),
                    Some(&eq_hits),
                    None,
                    2,
                    None,
                    None,
                    None,
                );
                if let Some(candidate) = candidate {
                    if combo.is_none_or(|(cluster, _)| candidate.2 > cluster.2) {
                        combo = Some((candidate, count));
                    }
                }
            }
        }
        if let Some((cluster, count)) = combo {
            self.cluster_casts = vec![("lightning".to_owned(), cluster.0, cluster.1); count].into();
            self.use_spell(battle, "eq", cluster.0, cluster.1);
            return true;
        }
        let Some(cluster) = self.defense_cluster(
            battle,
            &effects,
            Some(&hp),
            Some(&eq_hits),
            None,
            0,
            None,
            None,
            None,
        ) else {
            return false;
        };
        self.use_spell(battle, "lightning", cluster.0, cluster.1);
        true
    }

    pub fn spare_quake(&mut self, battle: &mut Battle) -> bool {
        let available = self.spare_quakes(battle);
        if available <= i64::from(self.hold_line_quake(battle)) {
            return false;
        }
        if self.finish_damage_spell(battle, "eq", available) {
            return true;
        }
        let (hp, hits) = self.cluster_state(battle);
        let effects = self.cluster_effects(battle, "eq", available);
        let Some(cluster) = self.defense_cluster(
            battle,
            &effects,
            Some(&hp),
            Some(&hits),
            None,
            0,
            None,
            None,
            None,
        ) else {
            return false;
        };
        self.use_spell(battle, "eq", cluster.0, cluster.1);
        true
    }

    fn finish_damage_spell(&mut self, battle: &mut Battle, key: &str, available: i64) -> bool {
        // local/research/usage/cleanup-troops-and-end-of-attack-play.md:
        // https://clashofclans.fandom.com/wiki/Lightning_Spell
        // Policy: the existing late phase, spare stock and actual kill breakpoints.
        if battle.t < 150.0 {
            return false;
        }
        let (hp, eq_hits) = self.cluster_state(battle);
        let effects = self.cluster_effects(battle, key, available);
        let mut best: Option<(usize, BuildingId)> = None;
        for building in battle.visible_buildings() {
            if !building.alive || !building.counted || self.snipe_claimed.contains(&building.id) {
                continue;
            }
            // Only living buildings represented in the forecast can need a finish.
            let remaining = lookup(&hp, building.id, 0.0);
            if remaining <= 1e-9 {
                continue;
            }
            let mut damage = 0.0;
            let mut quakes = lookup(&eq_hits, building.id, building.eq_hits);
            for (index, effect) in effects.iter().enumerate() {
                if !damage_spell_targetable(battle, building, &effect.kind) {
                    break;
                }
                if effect.kind == "quake" {
                    damage += building.max_hp * effect.damage / (2 * quakes + 1) as f64;
                    quakes += 1;
                } else {
                    damage += effect.damage;
                }
                if damage >= remaining - 1e-9 {
                    let count = index + 1;
                    if best.is_none_or(|(previous, _)| count < previous) {
                        best = Some((count, building.id));
                    }
                    break;
                }
            }
        }
        let Some((_, target)) = best else {
            return false;
        };
        let building = battle.building(target);
        let (x, y) = (building.x, building.y);
        self.use_spell(battle, key, x, y);
        true
    }

    pub fn ability_band(&self, battle: &Battle, hero: UnitRef) -> Option<(Band, ClusterEffect)> {
        let u = battle.unit(hero);
        let kit = u.kit.as_ref().expect("hero kit");
        let (kind, dx, dy, length, radius, damage) = if kit.has("Giant Arrow") {
            let target = u.target.filter(|target| battle.entity_alive(*target))?;
            match target {
                EntityRef::Building(id) if !battle.building_targetable(id) => return None,
                EntityRef::Unit(unit)
                    if unit.team == Team::Def && !battle.unit(unit).targetable(battle) =>
                {
                    return None
                }
                _ => {}
            }
            let (dx, dy, length, radius) = heroes::arrow_geometry(battle, hero, Some(target));
            let damage = game_float(
                battle
                    .catalog
                    .equipment_ability("Giant Arrow", kit.lv("Giant Arrow")),
                "Damage",
            );
            ("arrow", dx, dy, length, radius, damage)
        } else if kit.has("Rocket Backpack") {
            let (dx, dy, length, radius) = heroes::dash_geometry(battle, u.x, u.y, u.extra.facing);
            let damage = game_float(
                battle
                    .catalog
                    .equipment_ability("Rocket Backpack", kit.lv("Rocket Backpack")),
                "ActAsPenetratingDamage",
            );
            ("dash", dx, dy, length, radius, damage)
        } else {
            return None;
        };
        Some((
            (u.x, u.y, dx, dy, length),
            ClusterEffect::new(kind, radius, damage),
        ))
    }

    pub fn aim_cluster(&self, battle: &mut Battle, hero: UnitRef, kind: &str) -> bool {
        let Some((band, effect)) = self.ability_band(battle, hero) else {
            return false;
        };
        self.defense_cluster(
            battle,
            &[effect],
            None,
            None,
            Some(&[(band.0, band.1)]),
            0,
            Some(band),
            None,
            None,
        )
        .is_some_and(|current| current.2 >= self.p(&format!("{kind}_threat")))
    }

    pub fn line_ability(
        &mut self,
        battle: &mut Battle,
        hero: UnitRef,
        force: bool,
        deadline: Option<f64>,
    ) -> bool {
        let t = battle.t;
        let since = *battle
            .unit_mut(hero)
            .extra
            .line_ability_since
            .get_or_insert(t);
        let limit = deadline.map_or(since + 10.0, |deadline| (since + 10.0).min(deadline));
        let ready = battle
            .unit(hero)
            .kit
            .as_ref()
            .expect("hero kit")
            .has("Rocket Backpack")
            || self.aim_cluster(battle, hero, "arrow");
        if force || ready || t >= limit {
            return self.fire_aimed(battle, hero, Some(limit));
        }
        false
    }

    pub fn fire_aimed(
        &mut self,
        battle: &mut Battle,
        hero: UnitRef,
        deadline: Option<f64>,
    ) -> bool {
        if self.pair_line_quake(battle, hero, deadline) {
            return false;
        }
        heroes::activate(battle, hero, false);
        true
    }

    fn pair_line_quake(
        &mut self,
        battle: &mut Battle,
        hero: UnitRef,
        deadline: Option<f64>,
    ) -> bool {
        if let Some(until) = battle.unit(hero).extra.line_quake_until {
            return battle.t < until && deadline.is_none_or(|deadline| battle.t < deadline);
        }
        let pace = crate::playbook::action_time(battle, crate::playbook::Action::Spell, 1);
        let wait = pace.max(battle.params.spell_landing_delay + 4.0 * 0.4);
        if deadline.is_some_and(|deadline| battle.t + wait > deadline) {
            return false;
        }
        let fallback = self.fallback;
        self.fallback = true;
        let spare = self.spare_quakes(battle);
        self.fallback = fallback;
        if spare == 0 {
            return false;
        }
        let Some((band, effect)) = self.ability_band(battle, hero) else {
            return false;
        };
        let (x, y, dx, dy, length) = band;
        let mut targets: Vec<_> = battle
            .visible_buildings()
            .filter(|b| {
                b.is_defense
                    && battle.building_targetable(b.id)
                    && band_hit(b, band, &effect.kind, effect.radius)
            })
            .collect();
        targets.sort_by(|a, b| threat(&b.key, 1.0).total_cmp(&threat(&a.key, 1.0)));
        let mut points: Vec<_> = targets
            .into_iter()
            .take(12)
            .map(|b| {
                let along = length.min(0.0_f64.max((b.x - x) * dx + (b.y - y) * dy));
                (x + dx * along, y + dy * along)
            })
            .collect();
        let centers = points.clone();
        for (index, first) in centers.iter().enumerate() {
            for second in &centers[index + 1..] {
                if points.len() >= 24 {
                    break;
                }
                points.push(((first.0 + second.0) / 2.0, (first.1 + second.1) / 2.0));
            }
        }
        let (hp, hits) = self.cluster_state(battle);
        let mut effects = self.cluster_effects(battle, "eq", 1);
        effects.push(effect);
        let cluster = self.defense_cluster(
            battle,
            &effects,
            Some(&hp),
            Some(&hits),
            Some(&points),
            0,
            Some(band),
            None,
            None,
        );
        let Some(cluster) = cluster else {
            return false;
        };
        self.use_spell(battle, "eq", cluster.0, cluster.1);
        battle.unit_mut(hero).extra.line_quake_until = Some(battle.t + wait);
        self.busy_until = self.busy_until.max(battle.t + pace);
        true
    }

    pub fn cluster_ability(&self, battle: &mut Battle, hero: UnitRef, force: bool) -> bool {
        let t = battle.t;
        let since = *battle
            .unit_mut(hero)
            .extra
            .cluster_ability_since
            .get_or_insert(t);
        if force || t - since >= 10.0 {
            heroes::activate(battle, hero, false);
            return true;
        }
        if t < battle.unit(hero).extra.cluster_ability_check_at {
            return false;
        }
        battle.unit_mut(hero).extra.cluster_ability_check_at = t + 0.5;
        let u = battle.unit(hero);
        let kit = u.kit.as_ref().expect("hero kit");
        let (x, y) = (u.x, u.y);
        let (radius, damage, reach) = if kit.has("Fireball") {
            let radius = heroes::col(
                battle,
                "Fireball",
                kit.lv("Fireball"),
                &["damage radius"],
                0.0,
            );
            let damage = heroes::col(
                battle,
                "Fireball",
                kit.lv("Fireball"),
                &["projectile damage"],
                0.0,
            );
            (radius, damage, u.range + radius)
        } else if u.name_id == Name::RoyalChampion {
            let mut damage = 0.0;
            if kit.has("Rocket Spear") {
                damage += u.dmg
                    + heroes::col(
                        battle,
                        "Rocket Spear",
                        kit.lv("Rocket Spear"),
                        &["damage per shot increase"],
                        0.0,
                    ) * battle.atk_hero_mult;
            }
            if kit.has("Seeking Shield") {
                // local/research/usage/seeking-shield.md: fixed ability damage.
                // https://clashofclans.fandom.com/wiki/Seeking_Shield
                damage += heroes::col(
                    battle,
                    "Seeking Shield",
                    kit.lv("Seeking Shield"),
                    &["projectile damage"],
                    0.0,
                );
            }
            (
                6.0,
                damage,
                if kit.has("Rocket Spear") {
                    heroes::spear_range(battle)
                } else {
                    u.range + 6.0
                },
            )
        } else {
            return false;
        };
        let defenses = heroes::targets(battle, true);
        let nearest = defenses.into_iter().min_by(|a, b| {
            heroes::distance(battle, *a, x, y).total_cmp(&heroes::distance(battle, *b, x, y))
        });
        let Some(nearest) = nearest else {
            heroes::activate(battle, hero, false);
            return true;
        };
        let point = battle.entity_position(nearest);
        let effects = [ClusterEffect::new("damage", radius, damage)];
        let best = self.defense_cluster(
            battle,
            &effects,
            None,
            None,
            None,
            0,
            None,
            Some((x, y)),
            Some(reach),
        );
        let current = self.defense_cluster(
            battle,
            &effects,
            None,
            None,
            Some(&[point]),
            0,
            None,
            None,
            None,
        );
        let ready = best.zip(current).is_some_and(|(best, current)| {
            current.2 >= best.2 && heroes::distance(battle, nearest, x, y) <= reach
        });
        if force || ready || t - since >= 10.0 {
            heroes::activate(battle, hero, false);
            return true;
        }
        false
    }
}

fn account_cluster(
    battle: &Battle,
    field: &Field,
    hits: f64,
    cast: ZapCast,
    targets: &mut [ZapTarget],
    casts: &mut Vec<(ZapCast, BuildingId, usize)>,
) {
    for target in targets {
        let b = battle.building(target.id);
        if b.edge_distance(field.x, field.y) > field.radius {
            continue;
        }
        if field.kind == Tag::Lightning {
            if !storage(&b.key) && !matches!(b.key.as_str(), "th" | "cc") {
                target.hp -= field.value;
            }
        } else if b.counted && !storage(&b.key) {
            let n = if let Some((_, _, n)) = casts
                .iter()
                .find(|(key, id, _)| *key == cast && *id == target.id)
            {
                *n
            } else {
                let n = field
                    .extra
                    .quake_hits
                    .iter()
                    .find(|(key, _)| *key == EntityRef::Building(target.id))
                    .map(|(_, n)| *n)
                    .unwrap_or_else(|| {
                        target.eq_hits += 1;
                        target.eq_hits
                    });
                casts.push((cast, target.id, n));
                n
            };
            target.hp -= b.max_hp * field.value * hits / (2 * n - 1) as f64;
        }
    }
}

impl AttackPlan {
    fn snipe_available(&self, name: &str) -> bool {
        if self.snipe_deployed.iter().any(|tool| tool == name) {
            return false;
        }
        if let Some(context) = &self.scouting_context {
            if context.unavailable.iter().any(|tool| tool == name) {
                return false;
            }
            if name == "Flame Flinger" {
                return self.siege.as_deref() == Some(name) && count(&context.inventory, name) > 0;
            }
        } else {
            if name == "Flame Flinger" {
                return self.siege.as_deref() == Some(name);
            }
            if self.charge_hero.as_deref() == Some(name) {
                return false;
            }
        }
        self.push_heroes.iter().any(|hero| hero == name)
            || self.funnel_heroes.iter().any(|(hero, _)| hero == name)
    }

    fn snipe_weights(&self, battle: &Battle) -> Vec<(BuildingId, f64)> {
        let troops: Vec<_> = self.scouting_context.as_ref().map_or_else(
            || {
                let mut troops: Vec<_> = self
                    .main
                    .iter()
                    .chain(self.support.iter())
                    .flat_map(|wave| wave.units.iter().cloned())
                    .collect();
                troops.extend(
                    self.flank
                        .iter()
                        .map(|(name, count, _)| (name.clone(), *count)),
                );
                troops.extend(self.cleanup.iter().cloned());
                troops
            },
            |context| context.inventory.clone(),
        );
        let mut air = 0;
        let mut ground = 0;
        for (name, count) in troops {
            if name == "Healer" || text(battle.catalog.stats.record(&name), "kind", "") == "siege" {
                continue;
            }
            let attrs = battle.catalog.stats.attrs(&name);
            let housing = count * number(attrs, "housing", 0.0) as i64;
            if flag(attrs, "is_flying") {
                air += housing;
            } else {
                ground += housing;
            }
        }
        let air_army = air > ground;
        let healers = self.scouting_context.as_ref().map_or_else(
            || {
                self.charge_n
                    + self
                        .main
                        .iter()
                        .chain(self.support.iter())
                        .flat_map(|wave| wave.units.iter())
                        .filter(|(name, _)| name == "Healer")
                        .map(|(_, count)| *count)
                        .sum::<i64>()
            },
            |context| count(&context.inventory, "Healer"),
        );
        // local/research/usage/hidden-tesla.md: concealed Teslas are not scouted.
        // https://clashofclans.fandom.com/wiki/Hidden_Tesla/Home_Village
        let others: Vec<_> = battle
            .visible_buildings()
            .filter(|b| b.key != "wall" && (b.key != "tesla" || b.revealed))
            .collect();
        battle
            .visible_buildings()
            .map(|b| {
                let mut weight = threat(&b.key, 1.0);
                if air_army {
                    weight *= match b.key.as_str() {
                        "ad" => 2.5,
                        "sweeper" => 3.0,
                        "eagle" | "scatter" => 1.25,
                        _ => 1.0,
                    };
                    if b.weapon
                        .as_ref()
                        .is_some_and(|weapon| weapon.targets == Tag::Ground)
                    {
                        weight *= 0.2;
                    }
                } else if b.key == "ad" {
                    weight *= if healers != 0 { 0.5 } else { 0.0 };
                } else if b.key == "sweeper" {
                    // local/research/usage/air-sweeper.md: Sweepers displace Healers.
                    // https://clashofclans.fandom.com/wiki/Air_Sweeper
                    weight *= if healers != 0 { 0.5 } else { 0.0 };
                }
                if healers >= 4 || self.charge_hero.is_some() {
                    if b.key == "mono" {
                        weight *= 1.6;
                    } else if b.key == "inferno" && b.mode.as_deref() == Some("single") {
                        weight *= 1.5;
                    }
                }
                if let Some(weapon) = &b.weapon {
                    if !others.is_empty() {
                        let covered = others
                            .iter()
                            .filter(|other| {
                                if other.id == b.id {
                                    return false;
                                }
                                let distance = py_hypot(other.x - b.x, other.y - b.y);
                                weapon.min_range <= distance
                                    && distance <= weapon.range + b.half_hit
                            })
                            .count();
                        weight *= 1.0 + covered as f64 / others.len() as f64;
                    }
                }
                (b.id, weight)
            })
            .collect()
    }

    fn snipe_role(&self, name: &str) -> &str {
        let role = self
            .scouting_context
            .as_ref()
            .and_then(|context| context.roles.iter().find(|(hero, _)| hero == name));
        if let Some((_, role)) = role {
            return role;
        }
        if self.push_heroes.iter().any(|hero| hero == name) || self.siege.as_deref() == Some(name) {
            "main"
        } else {
            "funnel"
        }
    }

    fn snipe_cost(&self, battle: &Battle, name: &str, kind: &str) -> f64 {
        let mut cost = match kind {
            "queen" => 3.0,
            "arrow" | "flinger" => 4.0,
            "spear" => 5.0,
            "dash" | "fireball" => 7.0,
            _ => unreachable!("snipe tool kind"),
        };
        cost += if self.snipe_role(name) == "main" {
            2.0
        } else {
            0.5
        };
        if !matches!(kind, "queen" | "flinger") {
            let paired = self
                .snipe_loadout(battle, name)
                .equipment
                .iter()
                .filter(|item| self.owned(item))
                .map(|item| match item.as_str() {
                    "Eternal Tome" => 6.0,
                    "Healing Tome" => 3.0,
                    "Invisibility Vial" | "Healer Puppet" | "Haste Vial" | "Seeking Shield"
                    | "Action Figure" | "Revenge Deck" => 2.0,
                    "Royal Gem" => 1.5,
                    _ => 0.0,
                })
                .sum::<f64>();
            cost += paired;
        }
        cost
    }

    fn snipe_level(&self, battle: &Battle, name: &str) -> Level {
        self.level(battle, name)
            .filter(level_truth)
            .unwrap_or_else(|| {
                Level::Int(
                    battle
                        .catalog
                        .stats
                        .max_level(name, self.town_hall)
                        .expect("snipe troop max level"),
                )
            })
    }

    // heroes.py:581-651: the sustained tools' infinity is only a ranking estimate.
    fn sniping_tool(&self, battle: &Battle, name: &str) -> Option<(String, f64, f64, f64)> {
        let level = self.snipe_level(battle, name);
        if name == "Flame Flinger" {
            let data = battle.catalog.game_data("characters", name, Some(&level));
            return Some((
                "flinger".to_owned(),
                battle.catalog.numbers(name, &level).range,
                game_float(data, "DamageRadius") / 100.0,
                f64::INFINITY,
            ));
        }
        let item = match name {
            "Archer Queen" => "Giant Arrow",
            "Royal Champion" => "Rocket Spear",
            "Dragon Duke" => "Rocket Backpack",
            "Grand Warden" => "Fireball",
            _ => unreachable!("opening hero"),
        };
        let equipped = self
            .snipe_loadout(battle, name)
            .equipment
            .iter()
            .any(|equipment| equipment == item && self.owned(equipment));
        if !equipped {
            return (name == "Archer Queen").then(|| {
                (
                    "queen".to_owned(),
                    battle.catalog.numbers(name, &level).range,
                    0.0,
                    f64::INFINITY,
                )
            });
        }
        let level = self.equipment_level(battle, item);
        let (kind, reach, radius, damage) = match item {
            "Giant Arrow" => {
                let data = battle.catalog.equipment_ability(item, &level);
                (
                    "arrow",
                    f64::INFINITY,
                    clash_layout::tactical::air_opening::ARROW_RADIUS,
                    game_float(data, "Damage"),
                )
            }
            "Rocket Spear" => {
                let damage = heroes::col(battle, item, &level, &["damage per shot increase"], 0.0)
                    * heroes::col(battle, item, &level, &["number of attacks"], 0.0);
                (
                    "spear",
                    heroes::spear_range(battle),
                    0.0,
                    damage * self.strength,
                )
            }
            "Rocket Backpack" => {
                let data = battle.catalog.equipment_ability(item, &level);
                (
                    "dash",
                    game_float(data, "MovementOverrideDistance"),
                    clash_layout::tactical::air_opening::BACKPACK_RADIUS,
                    game_float(data, "ActAsPenetratingDamage"),
                )
            }
            _ => (
                "fireball",
                f64::INFINITY,
                heroes::col(battle, item, &level, &["damage radius"], 0.0),
                heroes::col(battle, item, &level, &["projectile damage"], 0.0),
            ),
        };
        Some((kind.to_owned(), reach, radius, damage))
    }

    fn snipe_lightning_count(&self) -> i64 {
        if self
            .scouting_context
            .as_ref()
            .is_some_and(|context| context.reserve_lightning)
        {
            return 0;
        }
        self.unreserved_spells("lightning", true)
    }

    fn snipe_timing(
        &self,
        battle: &Battle,
        name: &str,
        kind: &str,
        target: BuildingId,
        x: f64,
        y: f64,
        mut damage: f64,
    ) -> (f64, f64, f64) {
        use crate::playbook::{action_time, Action};
        let target = battle.building(target);
        let distance = py_hypot(target.x - x, target.y - y);
        let mut seconds =
            action_time(battle, Action::Deploy, 1) + action_time(battle, Action::Ability, 1);
        let numbers = battle
            .catalog
            .numbers(name, &self.snipe_level(battle, name));
        let hero = is_hero(name);
        // local/research/usage/archer-queen.md: equipment supplies passive HP.
        // https://clashofclans.fandom.com/wiki/Hero_Equipment
        // Match deploy: strength, equipment HP, then the ranked Hero modifier.
        let mut max_hp = numbers.hp * self.strength;
        if hero {
            let loadout = self.snipe_loadout(battle, name);
            for item in &loadout.equipment {
                if !self.owned(item) {
                    continue;
                }
                let level = self.equipment_level(battle, item);
                max_hp += heroes::col(
                    battle,
                    item,
                    &level,
                    &["hitpoint increase", "hp increase"],
                    0.0,
                );
            }
            max_hp *= battle.atk_hero_mult;
        }
        match kind {
            "arrow" => seconds += distance / 35.0,
            "dash" => seconds += distance / 15.0,
            "fireball" => seconds += 1.5,
            "spear" => {
                let level = self.equipment_level(battle, "Rocket Spear");
                let bonus = heroes::col(
                    battle,
                    "Rocket Spear",
                    &level,
                    &["damage per shot increase"],
                    0.0,
                );
                let shot = (numbers.dmg + bonus) * self.strength * battle.atk_hero_mult;
                let shots = 1.0_f64.max((target.hp / 1.0_f64.max(shot)).ceil());
                seconds += (shots - 1.0) * numbers.interval + distance / 12.0;
            }
            _ => {
                // local/research/usage/flame-flinger.md: ranked penalties affect Heroes.
                // https://supercell.com/en/games/clashofclans/blog/news/upcoming-changes-to-ranked-mode/
                let hero_mult = if hero { battle.atk_hero_mult } else { 1.0 };
                let dps = 1.0_f64.max(numbers.dps * self.strength * hero_mult);
                seconds = action_time(battle, Action::Deploy, 1) + target.hp / dps;
                let projectile_speed = if kind == "flinger" { 5.0 } else { 12.0 };
                seconds += distance / projectile_speed;
                damage = target.hp;
            }
        }
        let warden_air = self
            .warden_mode
            .as_deref()
            .map_or(!self.ground, |mode| mode == "air");
        let flying = numbers.flying || name == "Grand Warden" && warden_air;
        let excluded_target = if flying { Tag::Ground } else { Tag::Air };
        let mut incoming = 0.0;
        for defense in battle.visible_buildings() {
            let Some(weapon) = &defense.weapon else {
                continue;
            };
            if !battle.building_targetable(defense.id) || weapon.targets == excluded_target {
                continue;
            }
            if weapon.kind == Tag::Eagle && battle.deployed_housing < weapon.extra.activation as i64
            {
                continue;
            }
            if weapon.kind == Tag::Firespitter
                && !crate::defense::firespitter_in_sector(battle, defense.id, x, y)
            {
                continue;
            }
            let separation = py_hypot(defense.x - x, defense.y - y);
            if weapon.min_range <= separation && separation <= weapon.range {
                incoming += crate::defense::opening_damage(
                    battle,
                    defense.id,
                    max_hp,
                    hero,
                    seconds,
                    name == "Flame Flinger",
                    flying,
                    Some((x, y)),
                );
            }
        }
        for defender in &battle.defenders {
            incoming += crate::defense::opening_unit_damage(
                battle,
                defender.reference(),
                x,
                y,
                flying,
                hero,
                seconds,
            );
        }
        let loss = 1.0_f64.min(incoming / 1.0_f64.max(max_hp));
        (damage, seconds, loss)
    }

    fn opening_reachable(&self, battle: &mut Battle, tiles: &[(f64, f64)]) -> Vec<bool> {
        if let Some(reached) = &battle.opening_reachable {
            return reached.clone();
        }
        let n = battle.grid.n;
        let mut blocked = battle.grid.blocked.clone();
        for b in battle.visible_buildings() {
            if b.key == "tesla" && !b.revealed {
                let bound = |value| {
                    (round_half_even(value * RES as f64) as isize).clamp(0, n as isize) as usize
                };
                for i in bound(b.x - b.half_hit)..bound(b.x + b.half_hit) {
                    for j in bound(b.y - b.half_hit)..bound(b.y + b.half_hit) {
                        blocked[i * n + j] = false;
                    }
                }
            }
        }
        let walkable: Vec<_> = blocked
            .iter()
            .zip(&battle.grid.wall)
            .map(|(blocked, wall)| !(*blocked || *wall))
            .collect();
        let mut reached = vec![false; n * n];
        let mut queue = Vec::new();
        for &(x, y) in tiles {
            let (i, j) = battle.grid.cell(x, y);
            if walkable[i * n + j] && !reached[i * n + j] {
                reached[i * n + j] = true;
                queue.push((i, j));
            }
        }
        let mut head = 0;
        while head < queue.len() {
            let (i, j) = queue[head];
            head += 1;
            for (di, dj) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni < 0 || nj < 0 || ni >= n as isize || nj >= n as isize {
                    continue;
                }
                let (ni, nj) = (ni as usize, nj as usize);
                if reached[ni * n + nj] || !walkable[ni * n + nj] {
                    continue;
                }
                // Navigation blocks building corners, but permits diagonal wall gaps.
                // data/source/wiki/text/Wall_Home_Village.txt:30:
                // https://clashofclans.fandom.com/wiki/Wall/Home_Village
                if di != 0 && dj != 0 && (blocked[i * n + nj] || blocked[ni * n + j]) {
                    continue;
                }
                reached[ni * n + nj] = true;
                queue.push((ni, nj));
            }
        }
        battle.opening_reachable = Some(reached.clone());
        reached
    }

    fn exposed_defenses(&mut self, battle: &mut Battle) -> Vec<DefenseSnipe> {
        use crate::playbook::{action_time, Action};
        if !self.snipe_exposed || self.snipe_mode == "off" {
            return Vec::new();
        }
        let mut tools = Vec::new();
        for name in [
            "Archer Queen",
            "Royal Champion",
            "Flame Flinger",
            "Dragon Duke",
            "Grand Warden",
        ] {
            if self.snipe_available(name) {
                if let Some(tool) = self.sniping_tool(battle, name) {
                    tools.push((name, tool));
                }
            }
        }
        let lightning = self.snipe_lightning_count();
        if lightning != 0 {
            let effects = self.cluster_effects(battle, "lightning", lightning);
            tools.push((
                "Lightning Spell",
                (
                    "lightning".to_owned(),
                    f64::INFINITY,
                    effects[0].radius,
                    effects.iter().map(|e| e.damage).sum(),
                ),
            ));
        }
        if tools.is_empty() {
            return Vec::new();
        }
        let visible: Vec<_> = battle
            .visible_buildings()
            .filter(|b| battle.building_targetable(b.id))
            .map(|b| b.id)
            .collect();
        let defenses: Vec<_> = visible
            .iter()
            .copied()
            .filter(|id| battle.is_defense_target(*id))
            .collect();
        let spell_defenses: Vec<_> = battle
            .visible_buildings()
            .filter(|b| {
                battle.is_defense_target(b.id) && damage_spell_targetable(battle, b, "lightning")
            })
            .map(|b| b.id)
            .collect();
        let weights = self.snipe_weights(battle);
        let main_point = edge_point(battle, self.angle, 0.0);
        let tiles = battle.deploy_tiles().to_vec();
        let reached = self.opening_reachable(battle, &tiles);
        let mut ranked_tiles: Vec<(BuildingId, Vec<(f64, f64, f64)>)> = Vec::new();
        let lightning_effects =
            self.cluster_effects(battle, "lightning", self.snipe_lightning_count());
        let fallback = self.fallback;
        self.fallback = true;
        let paired_quake = self.spare_quakes(battle) > 0;
        self.fallback = fallback;
        let mut out = Vec::new();
        for (name, (kind, reach, mut radius, damage)) in tools {
            let tool_defenses = if kind == "lightning" {
                &spell_defenses
            } else {
                &defenses
            };
            let mut targets = tool_defenses.to_vec();
            targets.sort_by(|a, b| lookup(&weights, *b, 0.0).total_cmp(&lookup(&weights, *a, 0.0)));
            targets.truncate(24);
            let (approach, base_cost) = if kind == "lightning" {
                (0.5, 0.0)
            } else {
                let range = battle
                    .catalog
                    .numbers(name, &self.snipe_level(battle, name))
                    .range;
                (
                    if kind == "spear" {
                        reach
                    } else {
                        reach.min(range)
                    },
                    self.snipe_cost(battle, name, &kind),
                )
            };
            let multi_target = matches!(
                kind.as_str(),
                "arrow" | "fireball" | "dash" | "flinger" | "lightning"
            );
            for &target_id in &targets {
                let target = battle.building(target_id);
                if (!multi_target && lookup(&weights, target_id, 0.0) < base_cost - 0.5)
                    || (multi_target && lookup(&weights, target_id, 0.0) <= 0.0)
                    || kind == "lightning"
                        && (storage(&target.key) || matches!(target.key.as_str(), "th" | "cc"))
                {
                    continue;
                }
                let extent = target.half_hit + approach;
                let n = battle.grid.n;
                let start = |value: f64| ((value * RES as f64) as isize).max(0) as usize;
                let end = |value: f64| {
                    (((value * RES as f64) as isize) + 1).min(n as isize).max(0) as usize
                };
                // local/research/usage/lightning-spell.md: spells need no approach.
                // https://clashofclans.fandom.com/wiki/Lightning_Spell
                let accessible = kind == "lightning"
                    || (start(target.x - extent)..end(target.x + extent)).any(|i| {
                        (start(target.y - extent)..end(target.y + extent)).any(|j| {
                            reached[i * n + j]
                                && target.edge_distance(
                                    (i as f64 + 0.5) / RES as f64,
                                    (j as f64 + 0.5) / RES as f64,
                                ) <= approach
                        })
                    });
                if !accessible {
                    continue;
                }
                if !ranked_tiles.iter().any(|(id, _)| *id == target_id) {
                    let mut ranked: Vec<_> = tiles
                        .iter()
                        .map(|&(x, y)| {
                            (
                                geom::edge_distance_sq(x, y, target.x, target.y, target.half_hit),
                                x,
                                y,
                            )
                        })
                        .collect();
                    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
                    ranked_tiles.push((target_id, ranked));
                }
                let ranked = &ranked_tiles
                    .iter()
                    .find(|(id, _)| *id == target_id)
                    .expect("ranked target")
                    .1;
                let reach_sq = if reach.is_finite() {
                    reach * reach
                } else {
                    f64::INFINITY
                };
                let legal_len = ranked.partition_point(|item| item.0 <= reach_sq);
                let legal = &ranked[..legal_len];
                let mut drops = Vec::new();
                if kind == "lightning" {
                    if let Some(&(d2, x, y)) = legal.first() {
                        drops.push((d2.sqrt(), x, y));
                    }
                } else {
                    let step = (legal.len() / 12).max(1);
                    for (idx, &(d2, x, y)) in legal.iter().enumerate() {
                        if idx < 4 || idx + 4 >= legal.len() || idx % step == 0 {
                            let item = (d2.sqrt(), x, y);
                            if !drops.contains(&item) {
                                drops.push(item);
                            }
                        }
                    }
                }
                let mut best: Option<((f64, f64), DefenseSnipe)> = None;
                for (distance, x, y) in drops {
                    let mut band = None;
                    let mut center = (target.x, target.y);
                    let mut effect_kind = "damage";
                    if matches!(kind.as_str(), "queen" | "arrow") {
                        let nearest = *visible
                            .iter()
                            .min_by(|a, b| {
                                let ba = battle.building(**a);
                                let bb = battle.building(**b);
                                geom::edge_distance_sq(x, y, ba.x, ba.y, ba.half_hit).total_cmp(
                                    &geom::edge_distance_sq(x, y, bb.x, bb.y, bb.half_hit),
                                )
                            })
                            .expect("visible target");
                        if kind == "queen" && nearest != target_id {
                            continue;
                        }
                        if kind == "arrow" {
                            let nearest = battle.building(nearest);
                            let (dx, dy) = (nearest.x - x, nearest.y - y);
                            let length = py_hypot(dx, dy);
                            let data = battle.catalog.game_data(
                                "special_abilities",
                                "ArcherQueenPierceProjectile",
                                None,
                            );
                            band = Some((
                                x,
                                y,
                                dx / length,
                                dy / length,
                                length + game_float(data, "PenetratingExtraRange") / 100.0,
                            ));
                            effect_kind = "arrow";
                        }
                    } else if kind == "dash" {
                        let (dx, dy, length, dash_radius) =
                            heroes::dash_geometry(battle, x, y, (1.0, 0.0));
                        radius = dash_radius;
                        band = Some((x, y, dx, dy, length));
                        effect_kind = "dash";
                    } else if matches!(kind.as_str(), "spear" | "flinger" | "fireball") {
                        let nearest = *defenses
                            .iter()
                            .min_by(|a, b| {
                                battle
                                    .building(**a)
                                    .edge_distance(x, y)
                                    .total_cmp(&battle.building(**b).edge_distance(x, y))
                            })
                            .expect("defense target");
                        if kind != "fireball" && nearest != target_id {
                            continue;
                        }
                        let nearest = battle.building(nearest);
                        center = (nearest.x, nearest.y);
                        if kind == "fireball" && target.edge_distance(center.0, center.1) > radius {
                            continue;
                        }
                    }
                    if let Some(band) = band {
                        if !band_hit(target, band, effect_kind, radius) {
                            continue;
                        }
                        center = (x, y);
                    }
                    let mut casts = 0;
                    let (dealt, mut seconds, loss, mut cost) = if kind == "lightning" {
                        let mut dealt = 0.0;
                        for effect in &lightning_effects {
                            dealt += effect.damage;
                            casts += 1;
                            if dealt >= target.hp {
                                break;
                            }
                        }
                        if dealt < target.hp {
                            continue;
                        }
                        (
                            dealt,
                            casts as f64 * action_time(battle, Action::Spell, 1)
                                + battle.params.spell_landing_delay,
                            0.0,
                            1.5 * casts as f64,
                        )
                    } else {
                        let (dealt, seconds, loss) =
                            self.snipe_timing(battle, name, &kind, target_id, x, y, damage);
                        (dealt, seconds, loss, base_cost)
                    };
                    if kind != "lightning" {
                        if paired_quake && matches!(kind.as_str(), "arrow" | "dash") {
                            seconds += action_time(battle, Action::Spell, 1)
                                .max(battle.params.spell_landing_delay + 4.0 * 0.4);
                            cost += 1.5;
                        }
                        cost += 2.0 * py_hypot(x - main_point.0, y - main_point.1)
                            / battle.catalog.world as f64;
                    }
                    if seconds > 12.0 {
                        continue;
                    }
                    cost += 0.25 * seconds + 4.0 * loss;
                    let mut hits = Vec::new();
                    let mut value = -cost;
                    for &id in tool_defenses {
                        let defense = battle.building(id);
                        let mut hit = band.map_or_else(
                            || defense.edge_distance(center.0, center.1) <= radius,
                            |band| band_hit(defense, band, effect_kind, radius),
                        );
                        if matches!(kind.as_str(), "queen" | "spear") {
                            hit = id == target_id;
                        }
                        if !hit
                            || kind == "lightning"
                                && (storage(&defense.key)
                                    || matches!(defense.key.as_str(), "th" | "cc"))
                        {
                            continue;
                        }
                        let hit_damage = if kind == "arrow" {
                            clash_layout::tactical::air_opening::arrow_damage(
                                dealt,
                                defense.key == "ad",
                            )
                        } else {
                            dealt
                        };
                        let probability = 1.0_f64.min(hit_damage / defense.hp) * (1.0 - loss);
                        hits.push((id, hit_damage));
                        // Score every building hit by multi-target Giant Arrow / Fireball /
                        // Dash / Lightning instead of discarding all collateral targets.
                        value += lookup(&weights, id, 0.0) * probability;
                    }
                    let rank = (value, distance);
                    if best
                        .as_ref()
                        .is_none_or(|(previous, candidate)| rank > (candidate.value, previous.1))
                    {
                        best = Some((
                            rank,
                            DefenseSnipe {
                                target: target_id,
                                tool: name.to_owned(),
                                kind: kind.clone(),
                                x,
                                y,
                                value,
                                seconds,
                                cost,
                                damage: hits,
                                casts,
                                confidence: 1.0 - loss,
                            },
                        ));
                    }
                }
                if let Some((_, chosen)) = best {
                    out.push(chosen);
                }
            }
        }
        out
    }

    fn selected_snipes(&self, battle: &Battle, exposed: &[DefenseSnipe]) -> Vec<DefenseSnipe> {
        use crate::playbook::{action_time, Action};
        if !self.snipe_exposed || self.snipe_mode == "off" {
            return Vec::new();
        }
        let threshold = if self.snipe_mode == "value" {
            2.0
        } else {
            -0.5
        };
        let mut remaining: Vec<_> = battle.visible_buildings().map(|b| (b.id, b.hp)).collect();
        let weights = self.snipe_weights(battle);
        let mut selected = Vec::new();
        let mut used: Vec<String> = Vec::new();
        let mut at = 0.0;
        loop {
            let mut best: Option<(f64, &DefenseSnipe)> = None;
            for candidate in exposed {
                let hp = lookup(&remaining, candidate.target, 0.0);
                if used.contains(&candidate.tool) || hp <= 0.0 || at + candidate.seconds > 12.0 {
                    continue;
                }
                let mut hit_value = 0.0;
                for &(id, dmg) in &candidate.damage {
                    let id_hp = lookup(&remaining, id, 0.0);
                    if id_hp <= 0.0 {
                        continue;
                    }
                    let probability = 1.0_f64.min(dmg / id_hp) * candidate.confidence;
                    hit_value += lookup(&weights, id, 0.0) * probability;
                }
                let value = hit_value - candidate.cost - 0.25 * at;
                if value >= threshold && best.is_none_or(|(previous, _)| value > previous) {
                    best = Some((value, candidate));
                }
            }
            let Some((_, chosen)) = best else {
                break;
            };
            used.push(chosen.tool.clone());
            selected.push(chosen.clone());
            for &(id, damage) in &chosen.damage {
                let entry = remaining
                    .iter_mut()
                    .find(|(key, _)| *key == id)
                    .expect("remaining building HP");
                entry.1 -= damage;
            }
            at += if chosen.kind == "lightning" {
                action_time(battle, Action::Spell, 1) * chosen.casts as f64
            } else {
                action_time(battle, Action::Deploy, 1)
            };
        }
        selected
    }

    pub fn opening_deployments(&mut self, battle: &mut Battle) -> Vec<Deployment> {
        use crate::playbook::{action_time, Action};
        self.snipe_deployed.clear();
        self.snipe_assignments.clear();
        self.snipe_claimed.clear();
        self.snipe_lightning = None;
        self.snipe_lightning_at = 0.0;
        self.snipe_lightning_left = 0;
        let exposed = if self.snipe_exposed {
            self.exposed_defenses(battle)
        } else {
            Vec::new()
        };
        let mut out = Vec::new();
        let mut at = 0.0;
        let mut remaining: Vec<_> = battle.visible_buildings().map(|b| (b.id, b.hp)).collect();
        for chosen in self.selected_snipes(battle, &exposed) {
            if chosen.kind == "lightning" {
                self.snipe_lightning = Some(chosen.clone());
                self.snipe_lightning_at = at;
                self.snipe_lightning_left = chosen.casts;
            } else {
                set(
                    &mut self.snipe_assignments,
                    chosen.tool.clone(),
                    chosen.clone(),
                );
                self.snipe_deployed.push(chosen.tool.clone());
                out.push(Deployment {
                    time: at,
                    name: chosen.tool.clone(),
                    x: chosen.x,
                    y: chosen.y,
                    group: "snipe".to_owned(),
                    level: self.level(battle, &chosen.tool),
                    town_hall: Some(self.town_hall),
                    source: "army".to_owned(),
                    mode: None,
                });
                self.log_snipe(
                    at,
                    &format!("deploy:{}", chosen.kind),
                    chosen.target,
                    chosen.x,
                    chosen.y,
                );
            }
            for &(id, damage) in &chosen.damage {
                let entry = remaining
                    .iter_mut()
                    .find(|(key, _)| *key == id)
                    .expect("remaining building HP");
                entry.1 -= damage;
                if entry.1 <= 0.0 && chosen.kind != "lightning" && !self.snipe_claimed.contains(&id)
                {
                    self.snipe_claimed.push(id);
                }
            }
            at += if chosen.kind == "lightning" {
                action_time(battle, Action::Spell, 1) * chosen.casts as f64
            } else {
                action_time(battle, Action::Deploy, 1)
            };
        }
        if !out.is_empty() {
            self.busy_until = at;
        }
        // Python exports these sets in repr order. Their runtime uses are membership only.
        self.snipe_deployed.sort();
        self.snipe_claimed.sort_by_key(|id| id.0.to_string());
        out
    }

    fn log_snipe(&mut self, time: f64, kind: &str, target: BuildingId, x: f64, y: f64) {
        self.snipe_log.push(Json::Arr(vec![
            Json::Num(round_decimal(time, 1)),
            Json::Str(kind.to_owned()),
            Json::Num(target.0 as f64),
            Json::Num(x),
            Json::Num(y),
        ]));
    }

    pub fn opening_actions(&mut self, battle: &mut Battle) -> bool {
        use crate::playbook::{action_time, Action};
        // local/research/usage/hero-sniping-of-exposed-defenses.md:
        // https://clashofclans.fandom.com/wiki/Rocket_Spear
        // Claims predict the opening, not permanent destruction. Release any
        // survivor when the existing 12-second opening policy ends.
        if battle.t > 12.0 {
            self.snipe_claimed.clear();
            // Tick callbacks also read the previous copy-on-write plan.
            match &mut battle.plan {
                Plan::Attack(plan) => plan.snipe_claimed.clear(),
                Plan::Playbook(plan) => plan.attack.snipe_claimed.clear(),
                Plan::Running(running) => running.snipe_claimed.clear(),
                Plan::Stage { .. } => {}
            }
        }
        if !self.snipe_exposed
            || self.snipe_mode == "off"
            || battle.t > 12.0
            || battle.t < self.busy_until
        {
            return false;
        }
        // local/research/usage/lightning-spell.md: concealed buildings take spells.
        // https://clashofclans.fandom.com/wiki/Lightning_Spell
        if let Some(chosen) = self.snipe_lightning.clone().filter(|chosen| {
            self.snipe_lightning_left > 0
                && battle.t >= self.snipe_lightning_at
                && damage_spell_targetable(battle, battle.building(chosen.target), "lightning")
                && !self.snipe_claimed.contains(&chosen.target)
        }) {
            let available = self.snipe_lightning_count().min(self.snipe_lightning_left);
            let (hp, _) = self.cluster_state(battle);
            let remaining = lookup(&hp, chosen.target, 0.0);
            let effects = if available != 0 {
                self.cluster_effects(battle, "lightning", available)
            } else {
                Vec::new()
            };
            if remaining > 0.0
                && effects.iter().map(|effect| effect.damage).sum::<f64>() >= remaining
                && battle.t + battle.params.spell_landing_delay <= 12.0
            {
                let target = battle.building(chosen.target);
                let (x, y) = (target.x, target.y);
                self.use_spell(battle, "lightning", x, y);
                self.snipe_lightning_left -= 1;
                self.snipe_lightning_at = battle.t + action_time(battle, Action::Spell, 1);
                self.busy_until = self.busy_until.max(self.snipe_lightning_at);
                self.log_snipe(battle.t, "lightning", chosen.target, x, y);
                return true;
            }
        }
        if battle.t < self.busy_until {
            return false;
        }
        let units: Vec<_> = battle.attackers_pool().map(Unit::reference).collect();
        for hero in units {
            let u = battle.unit(hero);
            let assignment = self
                .snipe_assignments
                .iter()
                .find(|(name, _)| *name == u.name);
            let Some((_, chosen)) = assignment else {
                continue;
            };
            let chosen = chosen.clone();
            if !u.alive
                || u.kind == Tag::HeroClone
                || u.ability_used
                || u.kit.is_none()
                || battle.t + chosen.seconds > 12.0
                || !battle.building_targetable(chosen.target)
                || chosen.kind == "queen"
            {
                continue;
            }
            if matches!(chosen.kind.as_str(), "arrow" | "dash") {
                let Some((band, effect)) = self.ability_band(battle, hero) else {
                    continue;
                };
                if !band_hit(
                    battle.building(chosen.target),
                    band,
                    &effect.kind,
                    effect.radius,
                ) {
                    continue;
                }
                if !self.fire_aimed(battle, hero, None) {
                    return true;
                }
            } else {
                let (x, y) = (u.x, u.y);
                let nearest = heroes::targets(battle, true).into_iter().min_by(|a, b| {
                    heroes::distance(battle, *a, x, y)
                        .total_cmp(&heroes::distance(battle, *b, x, y))
                });
                let Some(nearest) = nearest else {
                    continue;
                };
                let target = battle.building(chosen.target);
                if chosen.kind == "spear" {
                    if nearest != EntityRef::Building(chosen.target)
                        || target.edge_distance(x, y) > heroes::spear_range(battle)
                    {
                        continue;
                    }
                } else {
                    let center = battle.entity_position(nearest);
                    let level = u.kit.as_ref().expect("hero kit").lv("Fireball");
                    let radius = heroes::col(battle, "Fireball", level, &["damage radius"], 0.0);
                    if target.edge_distance(center.0, center.1) > radius {
                        continue;
                    }
                }
                heroes::activate(battle, hero, false);
            }
            let u = battle.unit(hero);
            self.log_snipe(battle.t, &chosen.kind, chosen.target, u.x, u.y);
            self.busy_until = battle.t + action_time(battle, Action::Ability, 1);
            return true;
        }
        false
    }
}

// =============================================================================
// Wave 2 Closed-Loop Reactive Micro-Controller (Strictly Visible State Only)
// =============================================================================

/// Effective housing weight used for spatial army clustering and Tome gating.
#[inline]
pub fn unit_cluster_weight(unit: &Unit) -> i64 {
    if unit.is_hero {
        25
    } else if matches!(unit.kind, Tag::Siege | Tag::SiegeIdle) {
        30
    } else {
        unit.housing.max(1)
    }
}

/// Effective brain reaction cadence respecting `ExecutionProfile` (zero added delay when perfect).
#[inline]
pub fn effective_reaction_delay(battle: &Battle) -> f64 {
    battle.params.reaction_delay + battle.params.execution.reaction_delay
}

/// Royal Champion / charge hero invisibility & Spirit Fox synchronization state.
#[derive(Clone, Copy, Debug)]
pub struct RcCloakStatus {
    pub invisible_until: f64,
    pub fox_next: Option<f64>,
    pub needs_invis_now: bool,
    pub wait_for_fox: bool,
}

/// Inspect a hero's current cloak expiry, live Spirit Fox cycle, and in-flight
/// attacker Invis bottles so we never double-stack or waste Invis during Fox cloak.
pub fn rc_cloak_status(battle: &Battle, hero_ref: UnitRef) -> RcCloakStatus {
    let hero = battle.unit(hero_ref);
    let invisible_until = hero
        .invisible_until
        .max(hero.extra.equipment_invisible_until);
    let fox_next = hero
        .kit
        .as_ref()
        .and_then(|kit| kit.pet_unit)
        .filter(|&pet_ref| {
            let pet = battle.unit(pet_ref);
            pet.alive && pet.name_id == Name::SpiritFox
        })
        .map(|pet_ref| battle.unit(pet_ref).extra.fox_next);

    let lead = battle.params.spell_landing_delay + 0.15;
    let wait_for_fox = fox_next.is_some_and(|next| next <= battle.t + lead + 0.20);
    let already_covered = invisible_until > battle.t + lead + 0.15;
    let invis_in_flight = battle.fields.iter().any(|f| {
        f.kind == Tag::Invis
            && f.team == Team::Atk
            && f.started > battle.t
            && geom::within(hero.x, hero.y, f.x, f.y, f.radius + 0.5)
    });
    RcCloakStatus {
        invisible_until,
        fox_next,
        needs_invis_now: !already_covered && !wait_for_fox && !invis_in_flight,
        wait_for_fox,
    }
}

/// Lookup active Invisibility Spell radius from the catalog (default 4.0 tiles).
pub fn invis_spell_radius(battle: &Battle) -> f64 {
    let level = battle
        .plan
        .spell_level("Invisibility Spell")
        .cloned()
        .unwrap_or_else(|| {
            Level::Int(
                battle
                    .catalog
                    .stats
                    .max_level("Invisibility Spell", battle.town_hall)
                    .unwrap_or(4),
            )
        });
    battle
        .catalog
        .resolved
        .get("spell_radii")
        .and_then(|radii| radii.get(&format!("Invisibility Spell|{level}")))
        .map_or(4.0, Json::f64)
}

/// Place an Invisibility Spell *behind* the hero relative to its target defense
/// so the hero stays safely cloaked while the target defense remains strictly
/// outside the invisibility radius and stays visible/attackable.
pub fn invis_behind_target_point(
    battle: &Battle,
    hero_ref: UnitRef,
    invis_radius: f64,
) -> (f64, f64) {
    let hero = battle.unit(hero_ref);
    let world = battle.catalog.world as f64;
    let target_building = match hero.target {
        Some(EntityRef::Building(id)) => {
            let b = battle.building(id);
            (b.alive && battle.attacker_knows_building(b)).then_some(id)
        }
        _ => None,
    }
    .or_else(|| {
        battle
            .visible_buildings()
            .filter(|b| b.alive && b.is_defense && b.dist(hero.x, hero.y) <= 8.5)
            .min_by(|a, b| {
                a.edge_distance(hero.x, hero.y)
                    .total_cmp(&b.edge_distance(hero.x, hero.y))
            })
            .map(|b| b.id)
    })
    .or_else(|| {
        battle
            .visible_buildings()
            .filter(|b| b.alive && b.dist(hero.x, hero.y) <= 6.5)
            .min_by(|a, b| {
                a.edge_distance(hero.x, hero.y)
                    .total_cmp(&b.edge_distance(hero.x, hero.y))
            })
            .map(|b| b.id)
    });

    let Some(target_id) = target_building else {
        return (hero.x, hero.y);
    };
    let target = battle.building(target_id);
    let dx = target.x - hero.x;
    let dy = target.y - hero.y;
    let dist = py_hypot(dx, dy);
    if dist <= 1e-6 {
        return (hero.x, hero.y);
    }
    let (ux, uy) = (dx / dist, dy / dist);
    // Predict forward travel during spell bottle landing if hero is still closing to range.
    let edge_d = target.edge_distance(hero.x, hero.y);
    let walk = (edge_d - hero.range)
        .max(0.0)
        .min(hero.speed * battle.params.spell_landing_delay);
    let pred_x = hero.x + ux * walk;
    let pred_y = hero.y + uy * walk;

    // The field pulses at the current position. A fixed radius-minus-0.75
    // offset exposes the hero as soon as she steps to her next defense.
    // Back off only enough to leave the target visible. Keep a small
    // clearance for diagonal approaches and clamp at the map border.
    let offset = (invis_radius + 0.2 - target.edge_distance(pred_x, pred_y))
        .clamp(0.0, (invis_radius - 0.5).max(0.0));
    (
        (pred_x - ux * offset).clamp(0.6, world - 0.6),
        (pred_y - uy * offset).clamp(0.6, world - 0.6),
    )
}

/// Check whether a unit is currently inside an active visible Tornado Trap vortex.
#[inline]
pub fn unit_in_active_tornado(battle: &Battle, unit: &Unit) -> bool {
    battle.fields.iter().any(|f| {
        f.kind == Tag::Tornado
            && battle.t >= f.started
            && battle.t <= f.until
            && geom::within(unit.x, unit.y, f.x, f.y, f.radius + 0.5)
    })
}

/// Evaluate whether an RC / charge hero should auto-Recall due to low HP danger,
/// unexpected emerged CC overwhelm, heavy core defense overwhelm, active Tornado
/// stall under fire, or normal charge duration completion. Strictly visible state only.
pub fn should_auto_recall_charge(
    battle: &Battle,
    hero_ref: UnitRef,
    charge_at: f64,
    charge_len: f64,
    recall_hp_frac: f64,
    invis_left: i64,
) -> bool {
    let hero = battle.unit(hero_ref);
    if !hero.alive {
        return false;
    }
    let frac = hero.hp / hero.max_hp.max(1.0);
    if frac < recall_hp_frac {
        return true;
    }
    if battle.t - charge_at > charge_len {
        return true;
    }
    let cloak = rc_cloak_status(battle, hero_ref);
    let uncloaked = battle.t >= cloak.invisible_until;

    let mut heavy_locks = 0_usize;
    let mut tesla_locks = 0_usize;
    for b in battle.visible_buildings() {
        if !b.alive {
            continue;
        }
        let Some(w) = &b.weapon else {
            continue;
        };
        let locked_on_hero = w.target == Some(hero_ref) || w.multi.contains(&hero_ref);
        if !locked_on_hero {
            continue;
        }
        if threat(&b.key, 0.0) >= 5.0 {
            heavy_locks += 1;
        }
        if b.hidden_tesla && b.revealed {
            tesla_locks += 1;
        }
    }
    if frac < 0.42 && uncloaked && heavy_locks >= 2 {
        return true;
    }
    // Unexpected emerged CC overwhelm (strictly visible emerged defenders).
    let mut cc_count = 0_usize;
    let mut high_burst_cc = false;
    for d in battle.defenders_pool() {
        if !d.alive || battle.t < d.active_at || d.dist(hero.x, hero.y) > 7.5 {
            continue;
        }
        if d.kind == Tag::Cc || d.is_hero {
            cc_count += 1;
            if is_high_burst_defender(d) || d.name_id == Name::IceGolem {
                high_burst_cc = true;
            }
        }
    }
    let impaired = battle.t < hero.frozen_until
        || battle.t < hero.stun_until
        || hero
            .extra
            .slows
            .iter()
            .any(|(_, (_, _, until))| battle.t < *until);
    if cc_count >= 2 || high_burst_cc {
        if invis_left <= 0 {
            return true;
        }
        if invis_left == 1 && (frac < 0.50 || (uncloaked && impaired && frac < 0.60)) {
            return true;
        }
        if invis_left >= 2 && (frac < 0.42 || (uncloaked && heavy_locks >= 2 && frac < 0.50)) {
            return true;
        }
    }
    // Core or revealed Tesla-farm overwhelm without Invis protection.
    if heavy_locks >= 3 || tesla_locks >= 2 {
        if invis_left <= 0 {
            return true;
        }
        if invis_left == 1 && uncloaked && frac < 0.55 {
            return true;
        }
        if invis_left >= 2 && uncloaked && (frac < 0.42 || (heavy_locks >= 3 && frac < 0.52)) {
            return true;
        }
    }
    // Active visible Tornado Trap stall under uncloaked defense fire.
    if unit_in_active_tornado(battle, hero)
        && (heavy_locks >= 1 || tesla_locks >= 1)
        && (invis_left <= 0 || (uncloaked && frac < 0.65))
    {
        return true;
    }
    false
}

/// High-burst emerged CC troops / defending heroes that warrant emergency Freeze / Poison.
#[inline]
pub fn is_high_burst_defender(d: &Unit) -> bool {
    d.is_hero
        || matches!(
            d.name_id,
            Name::SuperMinion
                | Name::InfernoDragon
                | Name::Headhunter
                | Name::Firemite
                | Name::Furnace
                | Name::RocketBalloon
                | Name::Balloon
                | Name::SuperDragon
                | Name::Dragon
                | Name::ElectroDragon
                | Name::Yeti
                | Name::SuperYeti
                | Name::ElectroTitan
                | Name::Witch
        )
}

/// High-housing spatial cluster of live attacking units with forward heading projection.
#[derive(Clone, Debug)]
pub struct UnitCluster {
    pub members: Vec<UnitRef>,
    pub cx: f64,
    pub cy: f64,
    pub lead_x: f64,
    pub lead_y: f64,
    pub housing: i64,
    pub avg_hp: f64,
    pub engaged: usize,
}

/// Find the highest-housing live spatial cluster within `radius` tiles (never
/// dead space between split army halves) and project `lead_tiles` ahead along
/// the cluster's target vector.
pub fn dominant_unit_cluster(
    battle: &Battle,
    units: &[UnitRef],
    radius: f64,
    lead_tiles: f64,
    prioritize_hurt: bool,
) -> Option<UnitCluster> {
    if units.is_empty() {
        return None;
    }
    let r_sq = radius * radius;
    let mut best_score = f64::NEG_INFINITY;
    let mut best_housing = -1_i64;
    let mut best_seed_id = usize::MAX;
    let mut best_members: Vec<UnitRef> = Vec::new();
    let mut scratch: Vec<UnitRef> = Vec::new();

    for &seed_ref in units {
        let seed = battle.unit(seed_ref);
        if !seed.alive {
            continue;
        }
        scratch.clear();
        let mut housing = 0_i64;
        let mut score = 0.0_f64;
        for &other_ref in units {
            let other = battle.unit(other_ref);
            if !other.alive {
                continue;
            }
            if geom::dist_sq(seed.x, seed.y, other.x, other.y) <= r_sq {
                scratch.push(other_ref);
                let w = unit_cluster_weight(other);
                housing += w;
                if prioritize_hurt {
                    let frac = (other.hp / other.max_hp.max(1.0)).clamp(0.0, 1.0);
                    score += w as f64 * (1.15 - frac);
                } else {
                    score += w as f64;
                }
            }
        }
        let better = score > best_score + 1e-6
            || ((score - best_score).abs() <= 1e-6
                && (housing > best_housing
                    || (housing == best_housing && seed.id.0 < best_seed_id)));
        if better {
            best_score = score;
            best_housing = housing;
            best_seed_id = seed.id.0;
            best_members.clone_from(&scratch);
        }
    }
    if best_members.is_empty() {
        return None;
    }

    let mut w_sum = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut hp_sum = 0.0_f64;
    let mut engaged = 0_usize;
    let mut vx = 0.0_f64;
    let mut vy = 0.0_f64;
    for &r in &best_members {
        let u = battle.unit(r);
        let w = unit_cluster_weight(u) as f64;
        w_sum += w;
        sx += u.x * w;
        sy += u.y * w;
        hp_sum += (u.hp / u.max_hp.max(1.0)).clamp(0.0, 1.0);
        if u.target.is_some() && u.cooldown > 0.0 {
            engaged += 1;
        }
        let heading_target = u.wall_target.map(EntityRef::Wall).or(u.target);
        if let Some(target) = heading_target.filter(|t| battle.entity_alive(*t)) {
            let (tx, ty) = battle.entity_position(target);
            let dx = tx - u.x;
            let dy = ty - u.y;
            let d = py_hypot(dx, dy);
            if d > 1e-6 {
                vx += (dx / d) * w;
                vy += (dy / d) * w;
            }
        }
    }
    let cx = sx / w_sum.max(1.0);
    let cy = sy / w_sum.max(1.0);
    let mut vlen = py_hypot(vx, vy);
    if vlen <= 1e-6 {
        // Fall back to heading toward the nearest visible living building.
        if let Some(nearest) = battle
            .visible_buildings()
            .filter(|b| b.alive)
            .min_by(|a, b| a.dist(cx, cy).total_cmp(&b.dist(cx, cy)))
        {
            vx = nearest.x - cx;
            vy = nearest.y - cy;
            vlen = py_hypot(vx, vy);
        }
    }
    let world = battle.catalog.world as f64;
    let (lead_x, lead_y) = if vlen > 1e-6 && lead_tiles > 0.0 {
        (
            (cx + (vx / vlen) * lead_tiles).clamp(0.6, world - 0.6),
            (cy + (vy / vlen) * lead_tiles).clamp(0.6, world - 0.6),
        )
    } else {
        (cx, cy)
    };
    Some(UnitCluster {
        avg_hp: hp_sum / best_members.len() as f64,
        members: best_members,
        cx,
        cy,
        lead_x,
        lead_y,
        housing: best_housing,
        engaged,
    })
}

/// Optimal weighted set-cover Freeze cast point covering active visible defenses
/// and emerged high-DPS CC troops/heroes within the 3.5-tile Freeze radius.
#[derive(Clone, Copy, Debug)]
pub struct FreezeCandidate {
    pub x: f64,
    pub y: f64,
    pub score: f64,
    pub buildings_covered: usize,
    pub defenders_covered: usize,
}

#[derive(Clone, Copy)]
struct FreezeTarget {
    x: f64,
    y: f64,
    half_hit: f64,
    weight: f64,
    active: bool,
    emergency: bool,
    is_building: bool,
}

fn defender_freeze_weight(d: &Unit) -> f64 {
    if d.is_hero {
        return 6.0;
    }
    match d.name_id {
        Name::InfernoDragon => 7.5,
        Name::SuperMinion => 6.5,
        Name::Headhunter => 5.5,
        Name::Balloon | Name::RocketBalloon => 5.0,
        Name::Dragon
        | Name::ElectroDragon
        | Name::SuperDragon
        | Name::Yeti
        | Name::SuperYeti
        | Name::ElectroTitan
        | Name::Witch => 5.5,
        Name::Furnace => 4.0,
        Name::Firemite => 3.0,
        _ if d.kind == Tag::Cc => 2.0,
        _ => 1.5,
    }
}

/// Solve weighted set-cover for a 3.5-tile Freeze Spell over all uncovered
/// visible defenses and emerged CC troops/heroes.
pub fn best_freeze_cluster(
    battle: &Battle,
    units: &[UnitRef],
    focus: (f64, f64),
    freeze_first: &[String],
    min_threat: f64,
    freeze_reach: f64,
    min_units: f64,
) -> Option<FreezeCandidate> {
    const FREEZE_RADIUS: f64 = 3.5;
    let inner_r = FREEZE_RADIUS * 0.75;
    let t = battle.t;

    let priority = |key: &str| {
        freeze_first
            .iter()
            .position(|k| k == key)
            .map(|i| 100.0 - i as f64)
    };

    // Detect revealed Hidden Tesla farm and active visible Tornado stalls (strictly visible).
    let revealed_teslas_near = battle
        .visible_buildings()
        .filter(|b| {
            b.alive
                && b.hidden_tesla
                && b.revealed
                && b.weapon
                    .as_ref()
                    .is_some_and(|w| w.target.is_some() || !w.multi.is_empty())
                && b.dist(focus.0, focus.1) <= 12.0
        })
        .count();
    let tornado_stalled_units: Vec<UnitRef> = units
        .iter()
        .copied()
        .filter(|&r| {
            let u = battle.unit(r);
            u.alive && unit_in_active_tornado(battle, u)
        })
        .collect();

    let mut targets: Vec<FreezeTarget> = Vec::new();
    for b in battle.visible_buildings() {
        if !b.alive || !battle.building_targetable(b.id) {
            continue;
        }
        let Some(w) = &b.weapon else {
            continue;
        };
        if b.frozen_until > t + 0.5 {
            continue;
        }
        // Skip buildings already inside an active or landing attacker Freeze bottle.
        if battle.fields.iter().any(|field| {
            field.kind == Tag::Freeze
                && field.team == Team::Atk
                && field.until > t + 0.4
                && b.edge_distance(field.x, field.y) <= field.radius
        }) {
            continue;
        }
        let d_focus = b.dist(focus.0, focus.1);
        let in_range_units = units
            .iter()
            .filter(|r| battle.unit(**r).dist(b.x, b.y) <= w.range + freeze_reach)
            .count();
        if d_focus > 14.0 && in_range_units == 0 {
            continue;
        }
        if min_units > 0.0 && (in_range_units as f64) < min_units {
            continue;
        }
        let firing = w.target.is_some() || !w.multi.is_empty();
        let hitting_hero = w.target.is_some_and(|r| battle.unit(r).is_hero)
            || w.multi.iter().any(|r| battle.unit(*r).is_hero);
        let hitting_tornado = w.target.is_some_and(|r| tornado_stalled_units.contains(&r))
            || w.multi.iter().any(|r| tornado_stalled_units.contains(r));

        let mut base = priority(&b.key)
            .filter(|v| *v != 0.0)
            .unwrap_or_else(|| threat(&b.key, 1.0));
        if b.hidden_tesla && b.revealed && revealed_teslas_near >= 2 {
            base = base.max(4.5);
        }
        if b.key == "inferno" && b.mode.as_deref() != Some("multi") && firing {
            base += 3.0;
        }
        let mult = if hitting_tornado {
            1.65
        } else if hitting_hero && firing {
            1.5
        } else if firing {
            1.3
        } else {
            0.75
        };
        let emergency =
            hitting_tornado || (b.hidden_tesla && b.revealed && revealed_teslas_near >= 2);
        targets.push(FreezeTarget {
            x: b.x,
            y: b.y,
            half_hit: b.half_hit,
            weight: base * mult,
            active: firing && (d_focus <= w.range + freeze_reach + 3.0 || in_range_units > 0),
            emergency,
            is_building: true,
        });
    }

    // Include emerged visible defenders / high-DPS CC troops & defending heroes.
    for d in battle.defenders_pool() {
        if !d.alive || t < d.active_at || d.frozen_until > t + 0.5 {
            continue;
        }
        if battle.fields.iter().any(|field| {
            field.kind == Tag::Freeze
                && field.team == Team::Atk
                && field.until > t + 0.4
                && geom::within(d.x, d.y, field.x, field.y, field.radius)
        }) {
            continue;
        }
        let near_focus = d.dist(focus.0, focus.1) <= 11.5;
        let near_units = units.iter().any(|r| battle.unit(*r).dist(d.x, d.y) <= 8.5);
        if !near_focus && !near_units {
            continue;
        }
        let high_burst = is_high_burst_defender(d);
        let mult = if d.target.is_some() { 1.3 } else { 0.9 };
        targets.push(FreezeTarget {
            x: d.x,
            y: d.y,
            half_hit: 0.0,
            weight: defender_freeze_weight(d) * mult,
            active: d.target.is_some() || high_burst,
            emergency: high_burst,
            is_building: false,
        });
    }

    if targets.is_empty() || !targets.iter().any(|item| item.active) {
        return None;
    }

    // Keep top 14 highest-weight candidates to build fast deterministic set-cover centers.
    let mut ranked: Vec<usize> = (0..targets.len()).collect();
    ranked.sort_by(|&a, &b| targets[b].weight.total_cmp(&targets[a].weight));
    ranked.truncate(14);

    let mut centers: Vec<(f64, f64)> = Vec::with_capacity(ranked.len() * (ranked.len() + 1) / 2);
    for (idx_a, &ia) in ranked.iter().enumerate() {
        let a = targets[ia];
        centers.push((a.x, a.y));
        for &ib in &ranked[idx_a + 1..] {
            let b = targets[ib];
            let max_span = 2.0 * FREEZE_RADIUS + a.half_hit + b.half_hit + 0.1;
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let d2 = dx * dx + dy * dy;
            if d2 <= max_span * max_span {
                centers.push(((a.x + b.x) * 0.5, (a.y + b.y) * 0.5));
                // Edge-adjusted midpoint accounts for asymmetric building half_hit vs point defenders.
                if (a.half_hit - b.half_hit).abs() > 1e-6 && d2 > 1e-9 {
                    let d = d2.sqrt();
                    let shift = (a.half_hit - b.half_hit) * 0.5;
                    centers.push((
                        (a.x + b.x) * 0.5 + (dx / d) * shift,
                        (a.y + b.y) * 0.5 + (dy / d) * shift,
                    ));
                }
                // Also test weighted centroid when one target has higher threat weight.
                let w_tot = a.weight + b.weight;
                if w_tot > 0.0 {
                    centers.push((
                        (a.x * a.weight + b.x * b.weight) / w_tot,
                        (a.y * a.weight + b.y * b.weight) / w_tot,
                    ));
                }
            }
        }
    }

    let mut best: Option<FreezeCandidate> = None;
    let mut best_dist = f64::INFINITY;
    for (px, py) in centers {
        let mut score = 0.0;
        let mut active_covered = 0_usize;
        let mut has_emergency = false;
        let mut b_cov = 0_usize;
        let mut d_cov = 0_usize;
        for item in &targets {
            let d = if item.is_building {
                geom::edge_distance(px, py, item.x, item.y, item.half_hit)
            } else {
                py_hypot(px - item.x, py - item.y)
            };
            if d <= FREEZE_RADIUS {
                // Match v2 outer-ring 0.9x Freeze duration weighting.
                let ring = if d <= inner_r { 1.0 } else { 0.9 };
                score += item.weight * ring;
                if item.active {
                    active_covered += 1;
                }
                has_emergency |= item.emergency;
                if item.is_building {
                    b_cov += 1;
                } else {
                    d_cov += 1;
                }
            }
        }
        if active_covered == 0 {
            continue;
        }
        let threshold = if has_emergency {
            min_threat.min(5.0)
        } else {
            min_threat
        };
        if score < threshold {
            continue;
        }
        let dist_focus = py_hypot(px - focus.0, py - focus.1);
        let better = match best {
            None => true,
            Some(prev) => {
                score > prev.score + 1e-6
                    || ((score - prev.score).abs() <= 1e-6
                        && (b_cov + d_cov > prev.buildings_covered + prev.defenders_covered
                            || (b_cov + d_cov == prev.buildings_covered + prev.defenders_covered
                                && dist_focus < best_dist)))
            }
        };
        if better {
            best_dist = dist_focus;
            best = Some(FreezeCandidate {
                x: px,
                y: py,
                score,
                buildings_covered: b_cov,
                defenders_covered: d_cov,
            });
        }
    }
    best
}

/// Predictively trigger Grand Warden Eternal Tome before fatal burst damage lands:
/// 1. Armed Giga Bomb fuse counting down (`fuse_at >= 0.0`, strictly visible!).
/// 2. Imminent Town Hall destruction / death bomb & poison over a major cluster.
/// 3. Battle Blimp crossing the core / Air Defense zone or about to exit Warden's aura.
/// 4. High-burst Monolith / Scatter / Single-Inferno / Eagle lock or active Tornado stall.
pub fn predictive_warden_tome_reason(battle: &Battle, warden_ref: UnitRef) -> Option<&'static str> {
    let warden = battle.unit(warden_ref);
    if !warden.alive || warden.name_id != Name::GrandWarden || warden.ability_used {
        return None;
    }
    let kit = warden.kit.as_ref()?;
    if !kit.has("Eternal Tome") {
        return None;
    }
    let t = battle.t;
    let aura_r = 9.0; // Exact Eternal Tome radius matching `heroes::moving_auras`.
    let aura_units: Vec<UnitRef> = battle
        .attackers_near(warden.x, warden.y, aura_r)
        .into_iter()
        .filter(|&r| {
            let u = battle.unit(r);
            u.alive && u.name_id != Name::Totem && u.kind != Tag::Pet
        })
        .collect();
    if aura_units.is_empty() {
        return None;
    }
    let aura_housing: i64 = aura_units
        .iter()
        .map(|&r| unit_cluster_weight(battle.unit(r)))
        .sum();

    // ExecutionProfile ability_jitter scales reaction margin cleanly (perfect = 0 jitter).
    let giga_horizon = (1.35 - 0.35 * battle.params.execution.ability_jitter).max(0.75);

    // 1. Armed Giga Bomb fuse (STRICTLY VISIBLE: only when already triggered `fuse_at >= 0.0`).
    for tr in &battle.traps {
        if tr.key == "giga" && tr.armed && tr.fuse_at >= 0.0 {
            let rem = tr.fuse_at - t;
            if rem >= 0.0 && rem <= giga_horizon {
                let threatened: i64 = aura_units
                    .iter()
                    .filter(|&&r| battle.unit(r).dist(tr.x, tr.y) <= tr.radius + 1.5)
                    .map(|&r| unit_cluster_weight(battle.unit(r)))
                    .sum();
                if threatened >= 35 {
                    return Some("giga_bomb_fuse");
                }
            }
        }
    }

    // 2. Imminent Town Hall destruction / Giga death bomb & poison over cluster.
    if let Some(th_id) = battle.th {
        let th = battle.building(th_id);
        // Mirror defense::on_destroy. TH17 moved its blast to a
        // separate Giga Bomb, handled above only when the fuse is visible.
        if th.alive
            && th
                .weapon
                .as_ref()
                .is_some_and(|w| w.kind == Tag::GigaInferno && w.extra.death > 0.0)
        {
            let th_frac = th.hp / th.max_hp.max(1.0);
            let being_attacked = battle
                .attackers_pool()
                .any(|u| u.alive && u.target == Some(EntityRef::Building(th_id)));
            if being_attacked && (th_frac <= 0.24 || th.hp <= 2200.0) {
                let threatened: i64 = aura_units
                    .iter()
                    .filter(|&&r| battle.unit(r).dist(th.x, th.y) <= 5.5)
                    .map(|&r| unit_cluster_weight(battle.unit(r)))
                    .sum();
                if threatened >= 35 {
                    return Some("imminent_th_bomb");
                }
            }
        }
    }

    // 3. Battle Blimp crossing core / Air Defense zone or exiting Warden aura.
    for &r in &aura_units {
        let u = battle.unit(r);
        if u.name_id == Name::BattleBlimp && u.kind == Tag::Siege {
            let hp_frac = u.hp / u.max_hp.max(1.0);
            let under_aa = battle.visible_buildings().any(|b| {
                b.alive
                    && matches!(
                        b.key.as_str(),
                        "ad" | "scatter" | "mono" | "th" | "sweeper" | "inferno" | "firespitter"
                    )
                    && b.weapon
                        .as_ref()
                        .is_some_and(|w| w.target == Some(r) || w.multi.contains(&r))
            });
            let in_tornado = unit_in_active_tornado(battle, u);
            let near_edge_to_core = u.dist(warden.x, warden.y) >= 6.8
                && battle.th.is_some_and(|id| {
                    let th = battle.building(id);
                    th.alive && u.dist(th.x, th.y) <= 16.0
                });
            if hp_frac < 0.72 || under_aa || in_tornado || near_edge_to_core {
                return Some("blimp_core_escort");
            }
        }
    }

    // 4. High-burst defense lock / incoming shell / visible Tornado stall on major housing cluster.
    // Require >= 3.0s post-spawn and meaningful aura coverage so Warden never pops Tome on the outer edge.
    let live_group_housing: i64 = battle
        .attackers_pool()
        .filter(|u| {
            u.alive && u.group == warden.group && u.name_id != Name::Totem && u.kind != Tag::Pet
        })
        .map(unit_cluster_weight)
        .sum();
    let live_army_housing = if live_group_housing > 0 {
        live_group_housing
    } else {
        battle
            .attackers_pool()
            .filter(|u| u.alive && u.name_id != Name::Totem && u.kind != Tag::Pet)
            .map(unit_cluster_weight)
            .sum()
    };
    let meaningful_coverage = aura_housing >= 80
        || (live_army_housing > 0
            && aura_housing >= 55
            && aura_housing as f64 >= live_army_housing as f64 * 0.40);
    if t - warden.spawned_at >= 3.0 && meaningful_coverage {
        // Active Tornado trapping a major housing cluster while visible defenses fire.
        let tornado_housing: i64 = aura_units
            .iter()
            .filter(|&&r| unit_in_active_tornado(battle, battle.unit(r)))
            .map(|&r| unit_cluster_weight(battle.unit(r)))
            .sum();
        let any_def_on_aura = battle.visible_buildings().any(|b| {
            b.alive
                && b.weapon.as_ref().is_some_and(|w| {
                    w.target.is_some_and(|tgt| aura_units.contains(&tgt))
                        || w.multi.iter().any(|tgt| aura_units.contains(tgt))
                })
        });
        if tornado_housing >= 40 && any_def_on_aura {
            return Some("tornado_stall_tome");
        }

        // Incoming heavy Eagle / Scatter / Monolith / TH Artillery projectile landing within 0.85s.
        let shell_horizon = (0.85 - 0.25 * battle.params.execution.ability_jitter).max(0.45);
        for p in &battle.pending {
            let rem = p.at - t;
            if rem < 0.0 || rem > shell_horizon {
                continue;
            }
            if !matches!(p.src.as_str(), "eagle" | "scatter" | "mono" | "th") {
                continue;
            }
            let (tx, ty) = p
                .target
                .map_or((p.x, p.y), |tgt| battle.entity_position(tgt));
            let hit_housing: i64 = aura_units
                .iter()
                .filter(|&&r| battle.unit(r).dist(tx, ty) <= 3.5)
                .map(|&r| unit_cluster_weight(battle.unit(r)))
                .sum();
            if hit_housing >= 40 {
                return Some("incoming_heavy_burst");
            }
        }

        // High-burst Monolith / Scatter / ramped Single-Inferno / Revenge / TH weapon locks.
        let mut heavy_locks = 0_usize;
        let mut ramped_single_inferno = false;
        for b in battle.visible_buildings() {
            if !b.alive {
                continue;
            }
            let Some(w) = &b.weapon else {
                continue;
            };
            let locked = w.target.is_some_and(|tgt| aura_units.contains(&tgt))
                || w.multi.iter().any(|tgt| aura_units.contains(tgt));
            if !locked {
                continue;
            }
            match b.key.as_str() {
                "mono" | "scatter" | "th" | "revenge" => heavy_locks += 1,
                "inferno" if b.mode.as_deref() != Some("multi") => {
                    let target_low = w.target.is_some_and(|tgt| {
                        let u = battle.unit(tgt);
                        u.alive && u.hp < 0.55 * u.max_hp
                    });
                    if w.lock_time >= 1.5 || target_low {
                        heavy_locks += 1;
                        ramped_single_inferno = true;
                    }
                }
                _ => {}
            }
        }
        let hurt_housing: i64 = aura_units
            .iter()
            .filter(|&&r| {
                let u = battle.unit(r);
                u.hp < 0.75 * u.max_hp
            })
            .map(|&r| unit_cluster_weight(battle.unit(r)))
            .sum();
        if heavy_locks >= 3
            || (heavy_locks >= 2 && hurt_housing as f64 >= aura_housing as f64 * 0.20)
            || (ramped_single_inferno && hurt_housing >= 25)
        {
            return Some("high_burst_lock");
        }
    }
    None
}

/// Lead a Poison Spell along the velocity vector of uncovered emerged CC troops
/// and defending heroes so the bottle lands where they arrive rather than behind them.
pub fn lead_poison_point(battle: &Battle, focus: (f64, f64), min_foes: f64) -> Option<(f64, f64)> {
    let t = battle.t;
    let world = battle.catalog.world as f64;
    let foes: Vec<&Unit> = battle
        .defenders_pool()
        .filter(|d| {
            d.alive
                && t >= d.active_at
                && d.dist(focus.0, focus.1) <= 10.5
                && !battle.fields.iter().any(|f| {
                    f.kind == Tag::Poison
                        && f.team == Team::Atk
                        && f.until > t + 1.5
                        && geom::within(d.x, d.y, f.x, f.y, f.radius)
                })
        })
        .collect();
    if foes.is_empty() {
        return None;
    }
    let has_priority = foes.iter().any(|d| d.is_hero || is_high_burst_defender(d));
    if (foes.len() as f64) < min_foes && !has_priority {
        return None;
    }
    let lead_t = (battle.params.spell_landing_delay + 0.65).min(1.25);
    let mut w_sum = 0.0_f64;
    let mut px = 0.0_f64;
    let mut py = 0.0_f64;
    for d in foes {
        let goal = d
            .target
            .filter(|tgt| battle.entity_alive(*tgt))
            .map_or(focus, |tgt| battle.entity_position(tgt));
        let dx = goal.0 - d.x;
        let dy = goal.1 - d.y;
        let dist = py_hypot(dx, dy);
        let travel = (d.speed * lead_t).min((dist - d.range * 0.6).max(0.0));
        let (lx, ly) = if dist > 1e-6 && travel > 0.0 {
            (d.x + (dx / dist) * travel, d.y + (dy / dist) * travel)
        } else {
            (d.x, d.y)
        };
        let w = if d.is_hero {
            3.0
        } else if is_high_burst_defender(d) {
            2.5
        } else {
            1.0
        };
        w_sum += w;
        px += lx * w;
        py += ly * w;
    }
    Some((
        (px / w_sum.max(1.0)).clamp(0.6, world - 0.6),
        (py / w_sum.max(1.0)).clamp(0.6, world - 0.6),
    ))
}

/// Detect an engaging defending hero and compute a legal Headhunter reaction drop
/// aligned with our live army cluster.
pub fn reactive_headhunter_drop(
    battle: &mut Battle,
    focus: (f64, f64),
    available_hh: i64,
    last_hh_t: f64,
) -> Option<(f64, f64, i64)> {
    if available_hh <= 0 || battle.t - last_hh_t < 6.0 {
        return None;
    }
    let t = battle.t;
    let hero_pos = battle
        .defenders_pool()
        .filter(|d| {
            d.alive
                && d.is_hero
                && t >= d.active_at
                && (d.target.is_some() || d.dist(focus.0, focus.1) <= 9.0)
        })
        .min_by(|a, b| {
            a.dist(focus.0, focus.1)
                .total_cmp(&b.dist(focus.0, focus.1))
        })
        .map(|d| (d.x, d.y))?;

    // Aim for the legal deployment tile closest to the hero while biased toward our live push.
    let desired = (
        hero_pos.0 * 0.65 + focus.0 * 0.35,
        hero_pos.1 * 0.65 + focus.1 * 0.35,
    );
    let tiles = battle.deploy_tiles();
    let best = tiles.iter().copied().min_by(|a, b| {
        geom::dist_sq(a.0, a.1, desired.0, desired.1)
            .total_cmp(&geom::dist_sq(b.0, b.1, desired.0, desired.1))
    })?;
    Some((best.0, best.1, available_hh.min(2)))
}

#[cfg(test)]
mod snipe_collateral_tests {
    use super::*;

    #[test]
    fn giant_arrow_scores_multi_target_collateral_air_defenses() {
        let single_layout = crate::test_support::json(
            r#"{"buildings":[
                {"key":"ad","x":2,"y":20},
                {"key":"gs","x":38,"y":5}
            ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"ad":13,"gs":1}}"#,
        );
        let aligned_layout = crate::test_support::json(
            r#"{"buildings":[
                {"key":"ad","x":2,"y":20},
                {"key":"ad","x":20,"y":20},
                {"key":"gs","x":38,"y":5}
            ],"walls":[],"traps":[],"heroes":[],"cc_troops":[],"levels":{"ad":13,"gs":1}}"#,
        );
        let plan_json = crate::test_support::json(
            r#"{
                "$type":"AttackPlan",
                "main":[{"$type":"Wave","group":"main","units":[["Dragon",10.0]],"spread":3.0}],
                "funnel_heroes":[["Archer Queen",0.0]],
                "flank":[],
                "support":[],
                "push_heroes":[],
                "cleanup":[],
                "breakers":[],
                "spells":{},
                "cc_troops":[],
                "cc_spells":{},
                "_spell_stock":[],
                "_cast_log":[],
                "pol":{},
                "freeze_first":[],
                "zap_ad":[0,0],
                "recalled":[],
                "troop_levels":{},
                "hero_levels":{},
                "pet_levels":{},
                "spell_levels":{},
                "auto_ability_on_ko":true,
                "ground":false,
                "loadouts":{"Archer Queen":{"$type":"HeroLoadout","hero":"Archer Queen","equipment":["Giant Arrow","Healer Puppet"],"pet":null}},
                "equipment_levels":{"Giant Arrow":18,"Healer Puppet":18},
                "angle":3.141592653589793,
                "town_hall":16,
                "strength":1.0,
                "snipe_exposed":true,
                "snipe_mode":"aggressive",
                "_phase":"funnel"
            }"#,
        );
        let options = crate::test_support::json(r#"{"seed":1,"town_hall":16}"#);
        let catalog = crate::test_support::catalog();
        let mut b_single =
            crate::setup::build(&single_layout, &plan_json, &options, Arc::clone(&catalog))
                .unwrap();
        let mut b_aligned =
            crate::setup::build(&aligned_layout, &plan_json, &options, Arc::clone(&catalog))
                .unwrap();

        let snipes_of = |battle: &mut Battle| {
            let placeholder = match &battle.plan {
                Plan::Attack(plan) => Plan::Running(RunningPlan {
                    config: Arc::clone(&plan.config),
                    snipe_claimed: Vec::new().into(),
                    cc_released: plan.cc_released,
                }),
                _ => panic!("expected AttackPlan"),
            };
            let Plan::Attack(mut plan) = std::mem::replace(&mut battle.plan, placeholder) else {
                unreachable!();
            };
            plan.snipe_deployed.clear();
            plan.snipe_claimed.clear();
            plan.snipe_assignments.clear();
            let out = plan.exposed_defenses(battle);
            battle.plan = Plan::Attack(plan);
            out
        };

        let single_arrow = snipes_of(&mut b_single)
            .into_iter()
            .filter(|s| s.kind == "arrow")
            .map(|s| s.value)
            .fold(f64::NEG_INFINITY, f64::max);
        let aligned_best = snipes_of(&mut b_aligned)
            .into_iter()
            .filter(|s| s.kind == "arrow")
            .max_by(|a, b| a.value.total_cmp(&b.value))
            .expect("aligned arrow snipe");

        assert!(
            aligned_best.damage.len() >= 2,
            "aligned Giant Arrow must hit both ADs (hits={:?})",
            aligned_best.damage
        );
        assert!(
            aligned_best.value > single_arrow + 1.0,
            "collateral AD hit must increase Giant Arrow value (aligned={}, single={})",
            aligned_best.value,
            single_arrow
        );
    }
}
