//! Opt-in zero-overhead v1 `ReplayTrace` recorder for offline HTML5 Canvas playback.
//!
//! When `Battle.replay` is `None`, recording incurs a single branch check and zero
//! allocations. When enabled via `Battle::run_with_replay`, samples are recorded
//! at 4 Hz (`0.25s`) plus immediately on combat events and battle end in village
//! `[0..44]` coordinates, serialized using compact delta encoding (`"encoding": "delta"`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::compiled::CompiledLayout;
use crate::content::ContentError;
use crate::json::Json;
use crate::labels::Tag;
use crate::setup;
use crate::state::{Battle, BattleResult, EntityRef, Team};

#[derive(Clone, Debug)]
pub struct ReplayBuilding {
    pub id: usize,
    pub name: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub w: usize,
    pub h: usize,
    pub max_hp: f64,
    pub is_defense: bool,
    pub is_th: bool,
    pub is_cc: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug)]
pub struct ReplayTrap {
    pub id: usize,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

#[derive(Clone, Debug)]
pub struct ReplayUnit {
    pub id: usize,
    pub name: String,
    pub team: &'static str,
    pub air: bool,
    pub hero: bool,
    pub x: f64,
    pub y: f64,
    pub hp: f64,
    pub max_hp: f64,
    pub invis: bool,
    pub tx: Option<f64>,
    pub ty: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ReplayField {
    pub kind: &'static str,
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

#[derive(Clone, Debug)]
pub struct ReplayProjectile {
    pub kind: &'static str,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub p: f64,
}

#[derive(Clone, Debug)]
pub struct ReplayEvent {
    pub kind: &'static str,
    pub x: f64,
    pub y: f64,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct ReplayFrame {
    pub t: f64,
    pub destruction: f64,
    pub stars: usize,
    pub units: Vec<ReplayUnit>,
    pub b_hp: Vec<(usize, f64)>,
    pub w_dead: Vec<usize>,
    pub traps_triggered: Vec<usize>,
    pub fields: Vec<ReplayField>,
    pub projectiles: Vec<ReplayProjectile>,
    pub events: Vec<ReplayEvent>,
}

/// Complete v1 `ReplayTrace` matching the shared `clash-engine` <-> `replay_viewer.html` schema.
#[derive(Clone, Debug)]
pub struct ReplayTrace {
    pub version: u32,
    pub th: i64,
    pub duration_s: f64,
    pub stars: usize,
    pub destruction: f64,
    pub result: &'static str,
    pub attacker_label: String,
    pub base_label: String,
    pub buildings: Vec<ReplayBuilding>,
    pub walls: Vec<[i32; 2]>,
    pub traps: Vec<ReplayTrap>,
    pub frames: Vec<ReplayFrame>,
}

/// Stateful per-battle recorder that emits compact delta frames every `sample_interval`
/// seconds or immediately when key events occur.
#[derive(Clone, Debug)]
pub struct ReplayRecorder {
    attacker_label: String,
    base_label: String,
    margin: f64,
    sample_interval: f64,
    last_sample_t: f64,
    buildings: Vec<ReplayBuilding>,
    walls: Vec<[i32; 2]>,
    traps: Vec<ReplayTrap>,
    last_b_hp: Vec<f64>,
    wall_dead_emitted: Vec<bool>,
    trap_triggered_emitted: Vec<bool>,
    pending_events: Vec<ReplayEvent>,
    frames: Vec<ReplayFrame>,
}

#[inline]
fn round_hp(value: f64) -> f64 {
    let rounded = value.max(0.0).round();
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

#[inline]
fn round2(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

#[inline]
fn push_num(out: &mut String, value: f64) {
    let v = if value == 0.0 { 0.0 } else { value };
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 9_007_199_254_740_992.0 {
        let _ = write!(out, "{}", v as i64);
    } else {
        let _ = write!(out, "{v}");
    }
}

fn field_kind_label(tag: &Tag) -> Option<&'static str> {
    match tag {
        Tag::Rage | Tag::DefRage => Some("rage"),
        Tag::Freeze | Tag::TeslaFreeze => Some("freeze"),
        Tag::Poison | Tag::DefPoison => Some("poison"),
        Tag::Invis | Tag::DefInvis => Some("invis"),
        Tag::Jump => Some("jump"),
        Tag::Overgrowth | Tag::TeslaOvergrowth => Some("overgrowth"),
        Tag::Heal => Some("heal"),
        Tag::Haste => Some("haste"),
        Tag::Clone => Some("clone"),
        Tag::Recall => Some("recall"),
        Tag::DefBurn => Some("burn"),
        Tag::Tornado => Some("tornado"),
        Tag::Iceblock => Some("ice_block"),
        Tag::Quake => Some("eq"),
        Tag::Lightning => Some("lightning"),
        Tag::ReviveCast | Tag::ReviveDue => Some("revive"),
        _ => None,
    }
}

fn projectile_kind_label(src: &str, visual_kind: Option<&'static str>) -> &'static str {
    if let Some(kind) = visual_kind {
        return kind;
    }
    if src.contains("Fireball") {
        "fireball"
    } else if src.contains("Giant Arrow") {
        "arrow"
    } else if src == "eagle" {
        "eagle"
    } else if src == "mortar" {
        "mortar"
    } else if src == "scatter" {
        "scatter"
    } else if src == "revenge" {
        "revenge"
    } else if src == "th" {
        "inferno_artillery"
    } else if src.starts_with("trap:") {
        "airbomb"
    } else {
        "shot"
    }
}

impl ReplayRecorder {
    pub fn new(battle: &Battle, attacker_label: String, base_label: String) -> Self {
        let margin = battle.catalog.margin;
        let margin_i = margin as i32;
        let buildings: Vec<ReplayBuilding> = battle
            .buildings
            .iter()
            .map(|b| {
                let half = b.size as f64 * 0.5;
                let kind = if b.key == "ric" {
                    "ricochet".to_owned()
                } else if b.key == "crafting" && b.mode.as_deref() == Some("hook") {
                    "hook".to_owned()
                } else {
                    b.key.clone()
                };
                ReplayBuilding {
                    id: b.id.0,
                    name: b.name.clone(),
                    kind,
                    x: round2(b.x - half - margin),
                    y: round2(b.y - half - margin),
                    w: b.size,
                    h: b.size,
                    max_hp: round_hp(b.max_hp),
                    is_defense: b.is_defense,
                    is_th: b.key == "th",
                    is_cc: b.key == "cc",
                    hidden: b.hidden_tesla && !b.revealed,
                }
            })
            .collect();
        // Seed delta tracker from static `max_hp` so frame 0 emits only buildings
        // starting below `max_hp`, and subsequent frames emit only integer HP changes.
        let last_b_hp = battle
            .buildings
            .iter()
            .map(|b| round_hp(b.max_hp))
            .collect();
        let walls = battle
            .walls
            .iter()
            .map(|w| [w.tx - margin_i, w.ty - margin_i])
            .collect();
        let wall_dead_emitted = vec![false; battle.walls.len()];
        let traps = battle
            .traps
            .iter()
            .map(|tr| ReplayTrap {
                id: tr.id.0,
                name: tr.name.clone(),
                x: round2(tr.x - margin),
                y: round2(tr.y - margin),
                radius: round2(tr.radius.max(tr.trigger)),
            })
            .collect();
        let trap_triggered_emitted = vec![false; battle.traps.len()];
        let mut recorder = Self {
            attacker_label,
            base_label,
            margin,
            sample_interval: 0.25,
            last_sample_t: f64::NEG_INFINITY,
            buildings,
            walls,
            traps,
            last_b_hp,
            wall_dead_emitted,
            trap_triggered_emitted,
            pending_events: Vec::new(),
            frames: Vec::with_capacity(512),
        };
        recorder.sample(battle, true);
        recorder
    }

    pub fn push_event(&mut self, kind: &'static str, x: f64, y: f64, label: String) {
        self.pending_events.push(ReplayEvent {
            kind,
            x: round2(x - self.margin),
            y: round2(y - self.margin),
            label,
        });
    }

    pub fn sample(&mut self, battle: &Battle, force: bool) {
        let t = round2(battle.t);
        let has_new_trap = battle.traps.iter().enumerate().any(|(idx, tr)| {
            (!tr.armed || tr.fuse_at >= 0.0)
                && idx < self.trap_triggered_emitted.len()
                && !self.trap_triggered_emitted[idx]
        });
        let due = force
            || !self.pending_events.is_empty()
            || has_new_trap
            || t - self.last_sample_t >= self.sample_interval - 1e-6;
        if !due {
            return;
        }
        // Avoid duplicate timestamp frames when no new events or traps arrived.
        if let Some(last) = self.frames.last() {
            if (last.t - t).abs() < 1e-6
                && self.pending_events.is_empty()
                && !has_new_trap
                && !force
            {
                return;
            }
        }
        let margin = self.margin;

        let mut b_hp = Vec::new();
        for (idx, b) in battle.buildings.iter().enumerate() {
            let hp = if b.alive { round_hp(b.hp) } else { 0.0 };
            if idx < self.last_b_hp.len() && (hp - self.last_b_hp[idx]).abs() > 1e-6 {
                self.last_b_hp[idx] = hp;
                b_hp.push((b.id.0, hp));
            }
        }

        let mut w_dead = Vec::new();
        for (idx, w) in battle.walls.iter().enumerate() {
            if !w.alive && idx < self.wall_dead_emitted.len() && !self.wall_dead_emitted[idx] {
                self.wall_dead_emitted[idx] = true;
                w_dead.push(idx);
            }
        }

        let mut traps_triggered = Vec::new();
        for (idx, tr) in battle.traps.iter().enumerate() {
            let triggered = !tr.armed || tr.fuse_at >= 0.0;
            if triggered
                && idx < self.trap_triggered_emitted.len()
                && !self.trap_triggered_emitted[idx]
            {
                self.trap_triggered_emitted[idx] = true;
                traps_triggered.push(tr.id.0);
            }
        }

        let destruction = battle.destruction() as f64;
        let stars = battle.stars();
        let events = std::mem::take(&mut self.pending_events);

        // Skip redundant forced final sample if the last frame already recorded the exact end state.
        if force {
            if let Some(last) = self.frames.last() {
                if (last.t - t).abs() < 1e-6
                    && b_hp.is_empty()
                    && w_dead.is_empty()
                    && traps_triggered.is_empty()
                    && events.is_empty()
                    && (last.destruction - destruction).abs() < 1e-6
                    && last.stars == stars
                {
                    return;
                }
            }
        }
        self.last_sample_t = t;

        let mut units = Vec::new();
        for u in battle.attackers_pool().chain(battle.defenders_pool()) {
            if !u.alive || u.extra.suspended {
                continue;
            }
            let (tx, ty) = match u.wall_target.map(EntityRef::Wall).or(u.target) {
                Some(entity) => {
                    let (ex, ey) = battle.entity_position(entity);
                    (Some(round2(ex - margin)), Some(round2(ey - margin)))
                }
                None => (None, None),
            };
            units.push(ReplayUnit {
                id: u.id.0,
                name: u.name.clone(),
                team: if u.team == Team::Atk { "att" } else { "def" },
                air: u.flying,
                hero: u.is_hero,
                x: round2(u.x - margin),
                y: round2(u.y - margin),
                hp: round_hp(u.hp),
                max_hp: round_hp(u.max_hp),
                invis: battle.t < u.invisible_until || battle.t < u.extra.equipment_invisible_until,
                tx,
                ty,
            });
        }

        let mut fields = Vec::new();
        for f in &battle.fields {
            if battle.t >= f.started && battle.t <= f.until {
                if let Some(kind) = field_kind_label(&f.kind) {
                    fields.push(ReplayField {
                        kind,
                        x: round2(f.x - margin),
                        y: round2(f.y - margin),
                        r: round2(f.radius),
                    });
                }
            }
        }

        let mut projectiles = Vec::new();
        for p in &battle.pending {
            if p.at <= battle.t || p.extra.blimp_cc.is_some() || p.extra.trap_skeleton.is_some() {
                continue;
            }
            let start_t = p.released_at.unwrap_or(battle.t);
            let span = (p.at - start_t).max(1e-6);
            let progress = ((battle.t - start_t) / span).clamp(0.0, 1.0);
            let origin = p
                .extra
                .origin
                .or_else(|| p.actor.map(|actor| battle.entity_position(actor)));
            let Some((ox, oy)) = origin else {
                continue;
            };
            let (tx, ty) = p
                .target
                .map_or((p.x, p.y), |target| battle.entity_position(target));
            projectiles.push(ReplayProjectile {
                kind: projectile_kind_label(p.src.as_str(), p.extra.visual_kind),
                x0: round2(ox - margin),
                y0: round2(oy - margin),
                x1: round2(tx - margin),
                y1: round2(ty - margin),
                p: round2(progress),
            });
        }

        self.frames.push(ReplayFrame {
            t,
            destruction,
            stars,
            units,
            b_hp,
            w_dead,
            traps_triggered,
            fields,
            projectiles,
            events,
        });
    }

    pub fn finish(mut self, battle: &Battle) -> ReplayTrace {
        self.sample(battle, true);
        let stars = battle.stars();
        let destruction = battle.destruction() as f64;
        ReplayTrace {
            version: 1,
            th: battle.town_hall,
            duration_s: round2(battle.t),
            stars,
            destruction,
            result: if stars >= 1 { "victory" } else { "defeat" },
            attacker_label: self.attacker_label,
            base_label: self.base_label,
            buildings: self.buildings,
            walls: self.walls,
            traps: self.traps,
            frames: self.frames,
        }
    }
}

fn push_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl ReplayTrace {
    /// Fast direct compact delta-encoded JSON serializer conforming strictly to
    /// the v1 `ReplayTrace` schema (`"encoding": "delta"`).
    pub fn to_json(&self) -> String {
        let mut unit_defs: BTreeMap<usize, (&str, u8, i64)> = BTreeMap::new();
        for f in &self.frames {
            for u in &f.units {
                unit_defs.entry(u.id).or_insert_with(|| {
                    let flags = u8::from(u.team == "def")
                        | (u8::from(u.air) << 1)
                        | (u8::from(u.hero) << 2);
                    (u.name.as_str(), flags, round_hp(u.max_hp) as i64)
                });
            }
        }

        let mut out = String::with_capacity(self.frames.len() * 160 + 4096);
        let _ = write!(
            out,
            "{{\"version\":{},\"encoding\":\"delta\",\"th\":{},\"duration_s\":",
            self.version, self.th
        );
        push_num(&mut out, round2(self.duration_s));
        let _ = write!(out, ",\"stars\":{},\"destruction\":", self.stars);
        push_num(&mut out, self.destruction);
        out.push_str(",\"result\":");
        push_escaped(&mut out, self.result);
        out.push_str(",\"attacker_label\":");
        push_escaped(&mut out, &self.attacker_label);
        out.push_str(",\"base_label\":");
        push_escaped(&mut out, &self.base_label);

        out.push_str(",\"buildings\":[");
        for (i, b) in self.buildings.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"id\":{},\"name\":", b.id);
            push_escaped(&mut out, &b.name);
            out.push_str(",\"kind\":");
            push_escaped(&mut out, &b.kind);
            out.push_str(",\"x\":");
            push_num(&mut out, round2(b.x));
            out.push_str(",\"y\":");
            push_num(&mut out, round2(b.y));
            let _ = write!(out, ",\"w\":{},\"h\":{},\"max_hp\":", b.w, b.h);
            push_num(&mut out, round_hp(b.max_hp));
            if b.is_defense {
                out.push_str(",\"is_defense\":true");
            }
            if b.is_th {
                out.push_str(",\"is_th\":true");
            }
            if b.is_cc {
                out.push_str(",\"is_cc\":true");
            }
            if b.hidden {
                out.push_str(",\"hidden\":true");
            }
            out.push('}');
        }

        out.push_str("],\"walls\":[");
        for (i, w) in self.walls.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{}]", w[0], w[1]);
        }

        out.push_str("],\"traps\":[");
        for (i, tr) in self.traps.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"id\":{},\"name\":", tr.id);
            push_escaped(&mut out, &tr.name);
            out.push_str(",\"x\":");
            push_num(&mut out, round2(tr.x));
            out.push_str(",\"y\":");
            push_num(&mut out, round2(tr.y));
            out.push_str(",\"radius\":");
            push_num(&mut out, round2(tr.radius));
            out.push('}');
        }

        out.push_str("],\"unit_defs\":[");
        for (i, (&id, &(name, flags, max_hp))) in unit_defs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{id},");
            push_escaped(&mut out, name);
            let _ = write!(out, ",{flags},{max_hp}]");
        }

        out.push_str("],\"frames\":[");
        let mut prev_destruction = f64::NAN;
        let mut prev_stars = usize::MAX;
        for (i, f) in self.frames.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"t\":");
            push_num(&mut out, round2(f.t));
            if i == 0 || (f.destruction - prev_destruction).abs() > 1e-6 {
                out.push_str(",\"destruction\":");
                push_num(&mut out, f.destruction);
                prev_destruction = f.destruction;
            }
            if i == 0 || f.stars != prev_stars {
                let _ = write!(out, ",\"stars\":{}", f.stars);
                prev_stars = f.stars;
            }
            if !f.units.is_empty() {
                out.push_str(",\"units\":[");
                for (j, u) in f.units.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    let hp_i = round_hp(u.hp) as i64;
                    let max_hp_i = round_hp(u.max_hp) as i64;
                    let def_max_hp = unit_defs.get(&u.id).map_or(max_hp_i, |d| d.2);
                    let _ = write!(out, "[{},", u.id);
                    push_num(&mut out, round2(u.x));
                    out.push(',');
                    push_num(&mut out, round2(u.y));
                    let _ = write!(out, ",{hp_i}");
                    if max_hp_i != def_max_hp {
                        if let (Some(tx), Some(ty)) = (u.tx, u.ty) {
                            out.push(',');
                            push_num(&mut out, round2(tx));
                            out.push(',');
                            push_num(&mut out, round2(ty));
                        } else {
                            out.push_str(",null,null");
                        }
                        let _ = write!(out, ",{},{}]", u8::from(u.invis), max_hp_i);
                    } else if let (Some(tx), Some(ty)) = (u.tx, u.ty) {
                        out.push(',');
                        push_num(&mut out, round2(tx));
                        out.push(',');
                        push_num(&mut out, round2(ty));
                        if u.invis {
                            out.push_str(",1]");
                        } else {
                            out.push(']');
                        }
                    } else if u.invis {
                        out.push_str(",1]");
                    } else {
                        out.push(']');
                    }
                }
                out.push(']');
            }
            if !f.b_hp.is_empty() {
                out.push_str(",\"b_hp\":[");
                for (j, &(id, hp)) in f.b_hp.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "[{id},");
                    push_num(&mut out, round_hp(hp));
                    out.push(']');
                }
                out.push(']');
            }
            if !f.w_dead.is_empty() {
                out.push_str(",\"w_dead\":[");
                for (j, wi) in f.w_dead.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "{wi}");
                }
                out.push(']');
            }
            if !f.traps_triggered.is_empty() {
                out.push_str(",\"traps_triggered\":[");
                for (j, ti) in f.traps_triggered.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "{ti}");
                }
                out.push(']');
            }
            if !f.fields.is_empty() {
                out.push_str(",\"fields\":[");
                for (j, fld) in f.fields.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "[\"{}\",", fld.kind);
                    push_num(&mut out, round2(fld.x));
                    out.push(',');
                    push_num(&mut out, round2(fld.y));
                    out.push(',');
                    push_num(&mut out, round2(fld.r));
                    out.push(']');
                }
                out.push(']');
            }
            if !f.projectiles.is_empty() {
                out.push_str(",\"projectiles\":[");
                for (j, proj) in f.projectiles.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    out.push('[');
                    if proj.kind != "shot" {
                        let _ = write!(out, "\"{}\",", proj.kind);
                    }
                    push_num(&mut out, round2(proj.x0));
                    out.push(',');
                    push_num(&mut out, round2(proj.y0));
                    out.push(',');
                    push_num(&mut out, round2(proj.x1));
                    out.push(',');
                    push_num(&mut out, round2(proj.y1));
                    out.push(',');
                    push_num(&mut out, round2(proj.p));
                    out.push(']');
                }
                out.push(']');
            }
            if !f.events.is_empty() {
                out.push_str(",\"events\":[");
                for (j, ev) in f.events.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "{{\"kind\":\"{}\",\"x\":", ev.kind);
                    push_num(&mut out, round2(ev.x));
                    out.push_str(",\"y\":");
                    push_num(&mut out, round2(ev.y));
                    out.push_str(",\"label\":");
                    push_escaped(&mut out, &ev.label);
                    out.push('}');
                }
                out.push(']');
            }
            out.push('}');
        }
        out.push_str("]}");
        out
    }

    /// Parse the serialized v1 trace into a `Json` value for interoperability with
    /// `clash-cli`'s `replay_html::validate_trace` and HTML embedders.
    pub fn to_json_value(&self) -> Json {
        crate::json::parse(&self.to_json()).expect("ReplayTrace emits valid JSON")
    }
}

/// Convenience one-call entry point to build and run a battle while recording a
/// v1 `ReplayTrace` compatible with `clash-cli`'s `replay_html` viewer.
pub fn run_battle_with_replay(
    layout: &Json,
    plan: &Json,
    options: &Json,
    catalog: Arc<Catalog>,
    attacker_label: &str,
    base_label: &str,
) -> Result<(BattleResult, ReplayTrace), ContentError> {
    let mut battle = setup::build(layout, plan, options, catalog)?;
    Ok(battle.run_with_replay(attacker_label, base_label))
}

/// Fast one-call entry point to run a battle against a precompiled `CompiledLayout`
/// while recording a v1 `ReplayTrace`.
pub fn run_compiled_with_replay(
    compiled: &CompiledLayout,
    plan: &Json,
    options: &Json,
    attacker_label: &str,
    base_label: &str,
) -> Result<(BattleResult, ReplayTrace), ContentError> {
    let mut battle = setup::build_compiled(compiled, plan, options)?;
    Ok(battle.run_with_replay(attacker_label, base_label))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use super::*;

    /// Legacy verbose full-snapshot JSON encoder matching the pre-compaction
    /// schema (full unit/field/projectile objects + full building HP & cumulative
    /// wall/trap arrays) used to verify byte reduction and exact state equivalence.
    fn encode_legacy_verbose_json(trace: &ReplayTrace) -> String {
        let mut out = String::with_capacity(trace.frames.len() * 1024);
        let _ = write!(
            out,
            "{{\"version\":{},\"th\":{},\"duration_s\":{},\"stars\":{},\"destruction\":{},\"result\":",
            trace.version, trace.th, trace.duration_s, trace.stars, trace.destruction
        );
        push_escaped(&mut out, trace.result);
        out.push_str(",\"attacker_label\":");
        push_escaped(&mut out, &trace.attacker_label);
        out.push_str(",\"base_label\":");
        push_escaped(&mut out, &trace.base_label);
        out.push_str(",\"buildings\":[");
        for (i, b) in trace.buildings.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"id\":{},\"name\":", b.id);
            push_escaped(&mut out, &b.name);
            out.push_str(",\"kind\":");
            push_escaped(&mut out, &b.kind);
            let _ = write!(
                out,
                ",\"x\":{:.2},\"y\":{:.2},\"w\":{},\"h\":{},\"max_hp\":{:.1},\"is_defense\":{},\"is_th\":{},\"is_cc\":{},\"hidden\":{}}}",
                b.x, b.y, b.w, b.h, b.max_hp, b.is_defense, b.is_th, b.is_cc, b.hidden
            );
        }
        out.push_str("],\"walls\":[");
        for (i, w) in trace.walls.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{}]", w[0], w[1]);
        }
        out.push_str("],\"traps\":[");
        for (i, tr) in trace.traps.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"id\":{},\"name\":", tr.id);
            push_escaped(&mut out, &tr.name);
            let _ = write!(
                out,
                ",\"x\":{:.2},\"y\":{:.2},\"radius\":{:.2}}}",
                tr.x, tr.y, tr.radius
            );
        }
        out.push_str("],\"frames\":[");
        let mut cur_hp: BTreeMap<usize, f64> =
            trace.buildings.iter().map(|b| (b.id, b.max_hp)).collect();
        let mut dead_walls: Vec<usize> = Vec::new();
        let mut trig_traps: Vec<usize> = Vec::new();
        for (i, f) in trace.frames.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            for &(id, hp) in &f.b_hp {
                cur_hp.insert(id, hp);
            }
            dead_walls.extend_from_slice(&f.w_dead);
            trig_traps.extend_from_slice(&f.traps_triggered);
            let _ = write!(
                out,
                "{{\"t\":{:.2},\"destruction\":{:.1},\"stars\":{},\"units\":[",
                f.t, f.destruction, f.stars
            );
            for (j, u) in f.units.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{{\"id\":{},\"name\":", u.id);
                push_escaped(&mut out, &u.name);
                let _ = write!(
                    out,
                    ",\"team\":\"{}\",\"air\":{},\"hero\":{},\"x\":{:.2},\"y\":{:.2},\"hp\":{:.1},\"max_hp\":{:.1},\"invis\":{}",
                    u.team, u.air, u.hero, u.x, u.y, u.hp, u.max_hp, u.invis
                );
                if let (Some(tx), Some(ty)) = (u.tx, u.ty) {
                    let _ = write!(out, ",\"tx\":{tx:.2},\"ty\":{ty:.2}");
                }
                out.push('}');
            }
            out.push_str("],\"b_hp\":[");
            for (j, (id, hp)) in cur_hp.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(out, "[{id},{hp:.1}]");
            }
            out.push_str("],\"w_dead\":[");
            for (j, wi) in dead_walls.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{wi}");
            }
            out.push_str("],\"traps_triggered\":[");
            for (j, ti) in trig_traps.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{ti}");
            }
            out.push_str("],\"fields\":[");
            for (j, fld) in f.fields.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"kind\":\"{}\",\"x\":{:.2},\"y\":{:.2},\"r\":{:.2}}}",
                    fld.kind, fld.x, fld.y, fld.r
                );
            }
            out.push_str("],\"projectiles\":[");
            for (j, proj) in f.projectiles.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"kind\":\"{}\",\"x0\":{:.2},\"y0\":{:.2},\"x1\":{:.2},\"y1\":{:.2},\"p\":{:.2}}}",
                    proj.kind, proj.x0, proj.y0, proj.x1, proj.y1, proj.p
                );
            }
            out.push_str("],\"events\":[");
            for (j, ev) in f.events.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"kind\":\"{}\",\"x\":{:.2},\"y\":{:.2},\"label\":",
                    ev.kind, ev.x, ev.y
                );
                push_escaped(&mut out, &ev.label);
                out.push('}');
            }
            out.push_str("]}");
        }
        out.push_str("]}");
        out
    }

    #[test]
    fn compact_delta_replay_shrinks_over_70_percent_and_preserves_exact_battle_state() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Arc::new(
            Catalog::load(&root.join("data/generated/catalog.json")).expect("load catalog"),
        );
        let cases_text = std::fs::read_to_string(root.join("fixtures/golden/cases.jsonl"))
            .expect("read golden cases");
        let case =
            crate::json::parse(cases_text.lines().next().expect("first case")).expect("parse case");
        let layout = case.at("layout");
        let plan = case.at("plan");
        let options = case.at("options");

        let mut battle = setup::build(layout, plan, options, catalog).expect("build battle");
        let (result, trace) = battle.run_with_replay("Golden Attacker", "Golden Base");

        // Exact destruction and stars alignment with BattleResult (zero 1% drift).
        assert_eq!(trace.stars, result.stars);
        assert_eq!(trace.destruction, result.destruction as f64);
        assert_eq!(trace.destruction.fract(), 0.0);

        let compact = trace.to_json();
        let verbose = encode_legacy_verbose_json(&trace);
        let ratio = compact.len() as f64 / verbose.len() as f64;
        assert!(
            ratio <= 0.30,
            "expected >= 70% shrinkage vs verbose snapshot (compact={} B, verbose={} B, ratio={ratio:.3})",
            compact.len(),
            verbose.len()
        );

        let parsed = crate::json::parse(&compact).expect("parse compact delta json");
        assert_eq!(parsed.at("encoding").str(), "delta");
        assert_eq!(parsed.at("stars").usize(), result.stars);
        assert_eq!(parsed.at("destruction").usize(), result.destruction);
        assert!(!parsed.at("unit_defs").arr().is_empty());

        // Frame 0 b_hp must emit only buildings starting below max_hp (e.g. non-alive hero banners)
        // and omit every undamaged alive building.
        let frames = parsed.at("frames").arr();
        let undamaged_alive_ids: BTreeSet<usize> = battle
            .buildings
            .iter()
            .filter(|b| b.alive && (round_hp(b.hp) - round_hp(b.max_hp)).abs() < 1e-6)
            .map(|b| b.id.0)
            .collect();
        if let Some(f0_bhp) = frames[0].get("b_hp") {
            for pair in f0_bhp.arr() {
                let bid = pair.arr()[0].usize();
                assert!(
                    !undamaged_alive_ids.contains(&bid),
                    "undamaged building {bid} should not be emitted on frame 0"
                );
            }
        }

        // Replay delta stream and confirm exact final building HPs, walls, traps, destruction, stars.
        let mut hp_by_id: BTreeMap<usize, i64> = parsed
            .at("buildings")
            .arr()
            .iter()
            .map(|b| (b.at("id").usize(), b.at("max_hp").i64()))
            .collect();
        let mut dead_walls = BTreeSet::new();
        let mut trig_traps = BTreeSet::new();
        let mut cur_dest = 0usize;
        let mut cur_stars = 0usize;
        let mut total_events = 0usize;
        let unit_def_ids: BTreeSet<usize> = parsed
            .at("unit_defs")
            .arr()
            .iter()
            .map(|row| row.arr()[0].usize())
            .collect();

        for f in frames {
            if let Some(d) = f.get("destruction") {
                cur_dest = d.usize();
            }
            if let Some(s) = f.get("stars") {
                cur_stars = s.usize();
            }
            if let Some(b_hp) = f.get("b_hp") {
                for pair in b_hp.arr() {
                    let p = pair.arr();
                    hp_by_id.insert(p[0].usize(), p[1].i64());
                }
            }
            if let Some(w_dead) = f.get("w_dead") {
                for wi in w_dead.arr() {
                    assert!(
                        dead_walls.insert(wi.usize()),
                        "wall index emitted more than once in delta stream"
                    );
                }
            }
            if let Some(traps) = f.get("traps_triggered") {
                for ti in traps.arr() {
                    assert!(
                        trig_traps.insert(ti.usize()),
                        "trap id emitted more than once in delta stream"
                    );
                }
            }
            if let Some(units) = f.get("units") {
                for u in units.arr() {
                    let row = u.arr();
                    assert!((4..=8).contains(&row.len()));
                    assert!(unit_def_ids.contains(&row[0].usize()));
                    assert_eq!(row[3].f64().fract(), 0.0, "unit HP must be integer");
                }
            }
            if let Some(evs) = f.get("events") {
                total_events += evs.arr().len();
            }
        }

        assert_eq!(cur_dest, result.destruction);
        assert_eq!(cur_stars, result.stars);
        let trace_events: usize = trace.frames.iter().map(|f| f.events.len()).sum();
        assert_eq!(total_events, trace_events);

        for b in &battle.buildings {
            let expected_hp = if b.alive { round_hp(b.hp) as i64 } else { 0 };
            assert_eq!(
                hp_by_id.get(&b.id.0).copied(),
                Some(expected_hp),
                "final HP mismatch for building {}",
                b.name
            );
        }
        let expected_dead_walls: BTreeSet<usize> = battle
            .walls
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.alive)
            .map(|(idx, _)| idx)
            .collect();
        assert_eq!(dead_walls, expected_dead_walls);

        let expected_traps: BTreeSet<usize> = battle
            .traps
            .iter()
            .filter(|tr| !tr.armed || tr.fuse_at >= 0.0)
            .map(|tr| tr.id.0)
            .collect();
        assert_eq!(trig_traps, expected_traps);
    }

    #[test]
    fn encodes_all_unit_tuple_variants_and_shot_projectile_shorthand() {
        let trace = ReplayTrace {
            version: 1,
            th: 17,
            duration_s: 1.5,
            stars: 1,
            destruction: 50.0,
            result: "victory",
            attacker_label: "Test".to_owned(),
            base_label: "Base".to_owned(),
            buildings: vec![ReplayBuilding {
                id: 1,
                name: "Town Hall".to_owned(),
                kind: "th".to_owned(),
                x: 20.0,
                y: 20.0,
                w: 4,
                h: 4,
                max_hp: 10400.0,
                is_defense: true,
                is_th: true,
                is_cc: false,
                hidden: false,
            }],
            walls: vec![[18, 18]],
            traps: vec![],
            frames: vec![
                ReplayFrame {
                    t: 0.0,
                    destruction: 0.0,
                    stars: 0,
                    units: vec![
                        ReplayUnit {
                            id: 10,
                            name: "Root Rider".to_owned(),
                            team: "att",
                            air: false,
                            hero: false,
                            x: 10.126,
                            y: 12.0,
                            hp: 5000.4,
                            max_hp: 5000.0,
                            invis: false,
                            tx: None,
                            ty: None,
                        },
                        ReplayUnit {
                            id: 11,
                            name: "Royal Champion".to_owned(),
                            team: "att",
                            air: false,
                            hero: true,
                            x: 11.25,
                            y: 13.5,
                            hp: 4500.0,
                            max_hp: 4500.0,
                            invis: true,
                            tx: None,
                            ty: None,
                        },
                        ReplayUnit {
                            id: 12,
                            name: "Dragon".to_owned(),
                            team: "att",
                            air: true,
                            hero: false,
                            x: 15.0,
                            y: 16.0,
                            hp: 4200.0,
                            max_hp: 4200.0,
                            invis: false,
                            tx: Some(20.0),
                            ty: Some(20.0),
                        },
                    ],
                    b_hp: vec![],
                    w_dead: vec![],
                    traps_triggered: vec![],
                    fields: vec![ReplayField {
                        kind: "invis",
                        x: 11.25,
                        y: 13.5,
                        r: 4.5,
                    }],
                    projectiles: vec![
                        ReplayProjectile {
                            kind: "shot",
                            x0: 15.0,
                            y0: 16.0,
                            x1: 20.0,
                            y1: 20.0,
                            p: 0.5,
                        },
                        ReplayProjectile {
                            kind: "fireball",
                            x0: 10.0,
                            y0: 12.0,
                            x1: 20.0,
                            y1: 20.0,
                            p: 0.25,
                        },
                    ],
                    events: vec![],
                },
                ReplayFrame {
                    t: 0.25,
                    destruction: 50.0,
                    stars: 1,
                    units: vec![
                        // Life Gem boosted max_hp triggers 8-element override tuple.
                        ReplayUnit {
                            id: 10,
                            name: "Root Rider".to_owned(),
                            team: "att",
                            air: false,
                            hero: false,
                            x: 11.0,
                            y: 12.5,
                            hp: 5500.0,
                            max_hp: 5800.0,
                            invis: true,
                            tx: Some(20.0),
                            ty: Some(20.0),
                        },
                        ReplayUnit {
                            id: 12,
                            name: "Dragon".to_owned(),
                            team: "att",
                            air: true,
                            hero: false,
                            x: 16.0,
                            y: 17.0,
                            hp: 4000.0,
                            max_hp: 4200.0,
                            invis: true,
                            tx: Some(20.0),
                            ty: Some(20.0),
                        },
                    ],
                    b_hp: vec![(1, 0.0)],
                    w_dead: vec![0],
                    traps_triggered: vec![],
                    fields: vec![],
                    projectiles: vec![],
                    events: vec![ReplayEvent {
                        kind: "th",
                        x: 20.0,
                        y: 20.0,
                        label: "Town Hall Destroyed".to_owned(),
                    }],
                },
            ],
        };

        let encoded = trace.to_json();
        let parsed = crate::json::parse(&encoded).expect("valid json");
        let b0 = &parsed.at("buildings").arr()[0];
        assert!(b0.get("is_cc").is_none());
        assert!(b0.get("hidden").is_none());
        assert!(b0.at("is_th").bool());

        let f0 = &parsed.at("frames").arr()[0];
        let u0 = f0.at("units").arr();
        assert_eq!(u0[0].arr().len(), 4);
        assert_eq!(u0[0].arr()[1].f64(), 10.13);
        assert_eq!(u0[1].arr().len(), 5);
        assert_eq!(u0[2].arr().len(), 6);
        let p0 = f0.at("projectiles").arr();
        assert_eq!(p0[0].arr().len(), 5);
        assert_eq!(p0[1].arr().len(), 6);
        assert_eq!(p0[1].arr()[0].str(), "fireball");

        let f1 = &parsed.at("frames").arr()[1];
        let u1 = f1.at("units").arr();
        assert_eq!(u1[0].arr().len(), 8);
        assert_eq!(u1[0].arr()[7].i64(), 5800);
        assert_eq!(u1[1].arr().len(), 7);
    }
}
