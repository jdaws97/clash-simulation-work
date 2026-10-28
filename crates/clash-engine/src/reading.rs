//! Base reading: what an attacker sees when scouting a base, from the built
//! battle's own defenses (positions, ranges, damage, air/ground targets; Hidden
//! Teslas and traps are invisible and left out). For each of the planner's
//! eight sides, a charge path runs from outside the base along that side's
//! angle to the base centre; the reading reports what lies along it (value)
//! and what covers it (exposure). Charge, Fireball, siege and snipe decisions
//! are built on these readings.

use crate::labels::Tag;
use crate::state::Battle;

/// How much a defense is worth removing for an attacker's plan.
pub fn defense_value(key: &str) -> f64 {
    match key {
        "inferno" | "scatter" | "eagle" | "mono" | "firespitter" | "swt" | "revenge" => 3.0,
        "xbow" | "mat" | "ric" | "crafting" | "th" => 2.0,
        "ad" | "st" | "bt" | "wt" => 1.5,
        _ => 1.0,
    }
}

#[derive(Clone, Debug)]
pub struct Threat {
    pub key: String,
    pub x: f64,
    pub y: f64,
    pub range: f64,
    pub min_range: f64,
    pub dps: f64,
    pub air: bool,
    pub ground: bool,
}

#[derive(Clone, Debug)]
pub struct SideReading {
    pub side: usize,
    pub angle: f64,
    /// Where the path meets the outside of the base.
    pub entry: (f64, f64),
    /// Weighted defenses within `REACH` tiles of the path.
    pub value: f64,
    /// Mean defense DPS covering the path, by domain.
    pub air_exposure: f64,
    pub ground_exposure: f64,
}

/// Tiles either side of a charge path that a charge clears (hero range plus a
/// Fireball / Earthquake radius, roughly).
const REACH: f64 = 4.0;

pub struct Reading {
    pub centre: (f64, f64),
    pub threats: Vec<Threat>,
    pub sides: Vec<SideReading>,
}

impl Reading {
    /// Defense DPS covering a point, by domain.
    pub fn dps_at(&self, x: f64, y: f64) -> (f64, f64) {
        let (mut air, mut ground) = (0.0, 0.0);
        for t in &self.threats {
            let d = (t.x - x).hypot(t.y - y);
            if d <= t.range && d >= t.min_range {
                if t.air {
                    air += t.dps;
                }
                if t.ground {
                    ground += t.dps;
                }
            }
        }
        (air, ground)
    }
}

pub fn read(battle: &Battle) -> Reading {
    let visible: Vec<_> = battle
        .buildings
        .iter()
        .filter(|b| b.alive && b.counted && !b.hidden_tesla)
        .collect();
    let n = visible.len().max(1) as f64;
    let centre = (
        visible.iter().map(|b| b.x).sum::<f64>() / n,
        visible.iter().map(|b| b.y).sum::<f64>() / n,
    );
    let threats: Vec<Threat> = visible
        .iter()
        .filter_map(|b| {
            let w = b.weapon.as_ref()?;
            (w.interval > 0.0).then(|| Threat {
                key: b.key.clone(),
                x: b.x,
                y: b.y,
                range: w.range,
                min_range: w.min_range,
                dps: w.damage / w.interval,
                air: matches!(w.targets, Tag::Air | Tag::Both),
                ground: matches!(w.targets, Tag::Ground | Tag::Both),
            })
        })
        .collect();
    let mut reading = Reading {
        centre,
        threats,
        sides: Vec::new(),
    };
    let outer = visible
        .iter()
        .map(|b| (b.x - centre.0).hypot(b.y - centre.1) + b.size as f64 / 2.0)
        .fold(0.0, f64::max);
    for side in 0..8 {
        let angle = std::f64::consts::TAU * side as f64 / 8.0;
        let (dx, dy) = (angle.cos(), angle.sin());
        let length = outer + 2.0;
        let entry = (centre.0 + dx * length, centre.1 + dy * length);
        let steps = (length * 2.0).ceil() as usize;
        let (mut air, mut ground) = (0.0, 0.0);
        for i in 0..=steps {
            let f = i as f64 / steps as f64;
            let (a, g) = reading.dps_at(entry.0 - dx * length * f, entry.1 - dy * length * f);
            air += a;
            ground += g;
        }
        let value = visible
            .iter()
            .filter(|b| b.is_defense)
            .filter(|b| {
                // Distance from the defense to the entry-centre segment.
                let (px, py) = (b.x - centre.0, b.y - centre.1);
                let along = (px * dx + py * dy).clamp(0.0, length);
                let off = (px - dx * along).hypot(py - dy * along);
                off <= REACH + b.size as f64 / 2.0
            })
            .map(|b| defense_value(&b.key))
            .sum();
        reading.sides.push(SideReading {
            side,
            angle,
            entry,
            value,
            air_exposure: air / (steps + 1) as f64,
            ground_exposure: ground / (steps + 1) as f64,
        });
    }
    reading
}
