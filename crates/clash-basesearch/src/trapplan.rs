//! Hidden traps placed from traffic: where the attack population's heroes,
//! Healers and armies actually walk and fly (successful attacks weigh more).
//! Each trap goes where the most traffic of its targets passes within its
//! trigger radius; covered traffic then counts half, so traps spread over
//! different routes instead of stacking on one. Hidden Teslas are placed the
//! same way first, from hero, Healer and army traffic within their range.
use std::collections::BTreeMap;

use crate::diagnostics::Diagnosis;
use crate::layout::model::Mode;
use crate::layout::AdmittedLayout;

use super::repair::{finish, RepairLimits};
use super::spatial::{size, Board};
use super::{Context, Proposal, Rejection};

/// Engine trigger radius (tiles) and whether it hits ground / air, by key.
pub type TrapReach = BTreeMap<String, (f64, bool, bool)>;

const ORDER: [&str; 8] = [
    "tornado", "giga", "giant", "seeking", "skeleton", "airbomb", "spring", "bomb",
];

fn heat(diagnosis: &Diagnosis, key: &str, air: bool) -> Vec<f64> {
    let mut grid = vec![0.0; 1936];
    for (&(x, y), value) in &diagnosis.trap_heat(key, air) {
        grid[(y * 44 + x) as usize] = *value;
    }
    grid
}

pub fn plan(
    context: &Context,
    base: &AdmittedLayout,
    diagnosis: &Diagnosis,
    reach: &TrapReach,
    seed: u64,
) -> Result<Proposal, Rejection> {
    let mut draft = base.layout().clone();
    let mut board = Board::new();
    // Traps stay inside the no-deploy zone (within one tile of a building or
    // wall): open deploy ground only catches the sim's fixed drop points,
    // while real attackers drop anywhere along the edge.
    let mut inside = vec![false; 1936];
    let mut cover = |x: i32, y: i32| {
        for ty in (y - 1).max(0)..=(y + 1).min(43) {
            for tx in (x - 1).max(0)..=(x + 1).min(43) {
                inside[(ty * 44 + tx) as usize] = true;
            }
        }
    };
    for b in &draft.buildings {
        // Hidden Teslas do not block deployment, and are re-placed below.
        if b.key == "tesla" {
            continue;
        }
        let s = size(context, &b.key, false)?;
        board.take(b.position, s);
        for dy in 0..s {
            for dx in 0..s {
                cover(b.position.0 + dx, b.position.1 + dy);
            }
        }
    }
    for w in &draft.walls {
        board.take(w.position, 1);
        cover(w.position.0, w.position.1);
    }
    // Hidden Teslas: each 2x2 goes inside the base where the most hero, Healer
    // and army traffic passes within its 7-tile range (reveal at 6); covered
    // traffic then counts half, as for traps.
    let mut tesla_heat = vec![0.0; 1936];
    for (class, weight) in [
        ("hero_ground", 1.0),
        ("hero_air", 1.0),
        ("healer", 1.0),
        ("ground_mass", 0.5),
        ("air_mass", 0.5),
    ] {
        if let Some(tiles) = diagnosis.traffic.get(class) {
            let total = tiles.values().sum::<f64>().max(1.0);
            for (&(x, y), value) in tiles {
                tesla_heat[(y * 44 + x) as usize] += weight * value / total;
            }
        }
    }
    let teslas: Vec<usize> = (0..draft.buildings.len())
        .filter(|&i| draft.buildings[i].key == "tesla")
        .collect();
    for i in teslas {
        let s = size(context, "tesla", false)?;
        let mut best: Option<(f64, (i32, i32))> = None;
        for y in 0..=44 - s {
            for x in 0..=44 - s {
                if !board.fits((x, y), s)
                    || !(0..s).all(|d| (0..s).all(|e| inside[((y + d) * 44 + x + e) as usize]))
                {
                    continue;
                }
                let (cx, cy) = (x as f64 + 1.0, y as f64 + 1.0);
                let mut value = 0.0;
                for ty in (cy as i32 - 7).max(0)..=(cy as i32 + 7).min(43) {
                    for tx in (cx as i32 - 7).max(0)..=(cx as i32 + 7).min(43) {
                        if (tx as f64 + 0.5 - cx).hypot(ty as f64 + 0.5 - cy) <= 7.0 {
                            value += tesla_heat[(ty * 44 + tx) as usize];
                        }
                    }
                }
                if best.is_none_or(|(b, _)| value > b) {
                    best = Some((value, (x, y)));
                }
            }
        }
        let (_, p) = best.ok_or(Rejection::RepairBudget)?;
        board.take(p, s);
        draft.buildings[i].position = p;
        let (cx, cy) = (p.0 as f64 + 1.0, p.1 as f64 + 1.0);
        for (t, heat) in tesla_heat.iter_mut().enumerate() {
            let (tx, ty) = ((t % 44) as f64 + 0.5, (t / 44) as f64 + 0.5);
            if (tx - cx).hypot(ty - cy) <= 7.0 {
                *heat *= 0.5;
            }
        }
    }
    // Remaining traffic weight per domain after earlier traps.
    let mut ground = vec![1.0; 1936];
    let mut air = vec![1.0; 1936];
    let mut order: Vec<usize> = (0..draft.traps.len()).collect();
    order.sort_by_key(|&i| {
        let key = draft.traps[i].key.as_str();
        (
            ORDER.iter().position(|&k| k == key).unwrap_or(ORDER.len()),
            i,
        )
    });
    for i in order {
        let key = draft.traps[i].key.clone();
        let s = size(context, &key, true)?;
        let &(radius, hits_ground, hits_air) = reach
            .get(&key)
            .ok_or_else(|| Rejection::NotApplicable(format!("no engine reach for {key}")))?;
        let modes: Vec<Option<Mode>> = if key == "skeleton" {
            vec![Some(Mode::Ground), Some(Mode::Air)]
        } else {
            vec![draft.traps[i].mode]
        };
        let mut best: Option<(f64, (i32, i32), Option<Mode>)> = None;
        for mode in modes {
            let flying = match mode {
                Some(Mode::Air) => true,
                Some(Mode::Ground) => false,
                _ => hits_air && !hits_ground,
            };
            let map = heat(diagnosis, &key, flying);
            let remaining = if flying { &air } else { &ground };
            let r = radius.ceil() as i32;
            for y in 0..=44 - s {
                for x in 0..=44 - s {
                    if !board.fits((x, y), s)
                        || !(0..s).all(|d| (0..s).all(|e| inside[((y + d) * 44 + x + e) as usize]))
                    {
                        continue;
                    }
                    let (cx, cy) = (x as f64 + s as f64 / 2.0, y as f64 + s as f64 / 2.0);
                    let mut value = 0.0;
                    for ty in (cy as i32 - r).max(0)..=(cy as i32 + r).min(43) {
                        for tx in (cx as i32 - r).max(0)..=(cx as i32 + r).min(43) {
                            let d = (tx as f64 + 0.5 - cx).hypot(ty as f64 + 0.5 - cy);
                            if d <= radius {
                                let t = (ty * 44 + tx) as usize;
                                value += map[t] * remaining[t];
                            }
                        }
                    }
                    if best.is_none_or(|(b, _, _)| value > b) {
                        best = Some((value, (x, y), mode));
                    }
                }
            }
        }
        let (_, position, mode) = best.ok_or(Rejection::RepairBudget)?;
        board.take(position, s);
        let trap = &mut draft.traps[i];
        trap.position = position;
        trap.mode = mode;
        let flying = match mode {
            Some(Mode::Air) => true,
            Some(Mode::Ground) => false,
            _ => hits_air && !hits_ground,
        };
        let remaining = if flying { &mut air } else { &mut ground };
        let (cx, cy) = (
            position.0 as f64 + s as f64 / 2.0,
            position.1 as f64 + s as f64 / 2.0,
        );
        for (t, weight) in remaining.iter_mut().enumerate() {
            let (tx, ty) = ((t % 44) as f64 + 0.5, (t / 44) as f64 + 0.5);
            if (tx - cx).hypot(ty - cy) <= radius {
                *weight *= 0.5;
            }
        }
    }
    finish(
        context,
        base,
        draft,
        "traffic-trap-plan",
        seed,
        RepairLimits::default(),
    )
}
