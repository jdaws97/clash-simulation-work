//! Partial action timelines from saved count streams and sparse portrait observations.

use crate::action_counts::{self, Sample, State};
use crate::action_icons;
use crate::icons;
use crate::json::Value;
use crate::tempo_metrics::quantile;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

fn object(fields: impl IntoIterator<Item = (impl Into<String>, Value)>) -> Value {
    Value::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn number(n: Option<f64>) -> Value {
    n.map_or(Value::Null, Value::from)
}

fn count(value: usize) -> Value {
    Value::from(value as f64)
}

fn distribution(values: &[f64]) -> Value {
    object([
        ("n", count(values.len())),
        ("q1", number(quantile(values, 0.25))),
        ("median", number(quantile(values, 0.5))),
        ("q3", number(quantile(values, 0.75))),
    ])
}

#[derive(Clone, Debug)]
struct Card {
    kind: String,
    housing: u32,
}

fn catalog() -> io::Result<BTreeMap<String, Card>> {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/source/clashking-static-data.json"
    ));
    let data = Value::parse(&fs::read_to_string(path)?)?;
    let mut result = BTreeMap::new();
    for (family, kind) in [("troops", "troop"), ("spells", "spell"), ("heroes", "hero")] {
        for unit in data.get(family).array() {
            if unit.get("village").string().is_some_and(|s| s != "home") {
                continue;
            }
            let Some(name) = unit.get("name").string() else {
                continue;
            };
            let siege = unit.get("production_building").string() == Some("Workshop");
            let housing = unit.get("housing_space").number().unwrap_or(0.0) as u32;
            result.insert(
                name.to_owned(),
                Card {
                    kind: if siege { "siege" } else { kind }.to_owned(),
                    housing,
                },
            );
        }
    }
    Ok(result)
}

fn card<'a>(name: Option<&str>, cards: &'a BTreeMap<String, Card>) -> Option<&'a Card> {
    name.and_then(|n| cards.get(n))
}

fn rect(value: &Value) -> Option<[f64; 4]> {
    let a = value.array();
    Some([
        a.first()?.number()?,
        a.get(1)?.number()?,
        a.get(2)?.number()?,
        a.get(3)?.number()?,
    ])
}

#[derive(Clone, Debug)]
struct Anchor {
    t: f64,
    name: String,
    confidence: f64,
    source: String,
}

fn anchors(attack: &Value, slot: &Value) -> Vec<Anchor> {
    let mut result = Vec::new();
    let start = attack.get("video_t_start").number().unwrap_or(0.0);
    let key = attack
        .get("keyframe")
        .get("video_t")
        .number()
        .unwrap_or(start);
    if let Some(name) = slot
        .get("name")
        .string()
        .filter(|_| slot.get("name_confidence").number().unwrap_or(0.0) >= 0.8)
    {
        result.push(Anchor {
            t: if (key - start).abs() <= 2.0 {
                key
            } else {
                start
            },
            name: name.to_owned(),
            confidence: slot.get("name_confidence").number().unwrap_or(0.0),
            source: slot.get("icon").string().unwrap_or("").to_owned(),
        });
    }
    let Some(window) = rect(slot.get("count_box")) else {
        return result;
    };
    for observation in attack.get("army_cards").array() {
        let Some(name) = observation
            .get("name")
            .string()
            .filter(|_| observation.get("name_confidence").number().unwrap_or(0.0) >= 0.8)
        else {
            continue;
        };
        let Some(box_) = rect(observation.get("box")) else {
            continue;
        };
        let Some(t) = observation.get("video_t").number() else {
            continue;
        };
        // The right edge of the count window must coincide with the card's right edge.
        // Merely overlapping a portrait could join a neighbor's count to this identity.
        let right_error = (window[0] + window[2] - box_[0] - box_[2]).abs();
        if right_error > box_[2] * 0.13 || (window[1] - box_[1]).abs() > box_[3] * 0.18 {
            continue;
        }
        result.push(Anchor {
            t,
            name: name.to_owned(),
            confidence: observation.get("name_confidence").number().unwrap_or(0.0),
            source: observation.get("icon").string().unwrap_or("").to_owned(),
        });
    }
    result.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.name.cmp(&b.name)));
    result.dedup_by(|a, b| a.t == b.t && a.name == b.name);
    result
}

fn identity<'a>(
    anchors: &'a [Anchor],
    earliest: f64,
    latest: f64,
    shifts: &[f64],
) -> Option<&'a Anchor> {
    let before = anchors.iter().rev().find(|a| a.t <= latest + 0.6)?;
    let after = anchors.iter().find(|a| a.t > latest + 0.6);
    if after.is_some_and(|a| a.name != before.name) {
        // Sparse unlike snapshots bound a change; its time cannot be interpolated.
        return None;
    }
    if anchors
        .iter()
        .any(|a| a.t >= earliest && a.t <= latest && a.name != before.name)
        || shifts
            .iter()
            .any(|t| *t > before.t + 0.6 && *t <= latest + 0.6)
    {
        return None;
    }
    Some(before)
}

/// Simultaneous stable increases in several columns violate conserved inventory.
/// They are shift/overlay candidates, not proof of player scrolling.
fn shift_candidates(tracks: &[(usize, Vec<State>)]) -> Vec<f64> {
    let mut increases = Vec::new();
    for (slot, states) in tracks {
        for pair in states.windows(2) {
            if pair[1].value > pair[0].value && pair[1].t - pair[0].last_t <= 2.0 {
                increases.push((pair[1].t, *slot));
            }
        }
    }
    increases.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut result = Vec::new();
    for (t, _) in &increases {
        let slots: BTreeSet<_> = increases
            .iter()
            .filter(|(other, _)| (t - other).abs() <= 0.6)
            .map(|(_, s)| s)
            .collect();
        if slots.len() >= 3 && result.last().is_none_or(|old| t - old > 1.2) {
            result.push(*t);
        }
    }
    result
}

fn duplicate(a: &Value, b: &Value, samples: &[Sample], start: f64, end: f64) -> bool {
    let (Some(ra), Some(rb)) = (rect(a.get("count_box")), rect(b.get("count_box"))) else {
        return false;
    };
    if (ra[0] - rb[0]).abs() > 40.0 || (ra[1] - rb[1]).abs() > 20.0 {
        return false;
    }
    let sa = a.get("slot").number().unwrap_or(0.0) as usize;
    let sb = b.get("slot").number().unwrap_or(0.0) as usize;
    let mut paired = 0;
    let mut agree = 0;
    for sample in samples.iter().filter(|s| s.t >= start && s.t <= end) {
        if let (Some(ca), Some(cb)) = (
            sample.counts.get(sa).copied().flatten(),
            sample.counts.get(sb).copied().flatten(),
        ) {
            paired += 1;
            agree += usize::from(ca.value == cb.value);
        }
    }
    paired >= 10 && agree as f64 / paired as f64 >= 0.85
}

fn family(army: &[Value]) -> &'static str {
    let names: BTreeSet<_> = army.iter().filter_map(|a| a.get("card").string()).collect();
    if names.contains("Root Rider") && names.contains("Furnace") {
        "root_rider_furnace"
    } else if names.contains("Root Rider") {
        "root_rider"
    } else if names.contains("Balloon")
        && (names.contains("Ice Hound") || names.contains("Lava Hound"))
    {
        "lavaloon"
    } else if names.contains("Hog Rider") && names.contains("Healer") {
        "healer_hog"
    } else if names.contains("Hog Rider") {
        "hog"
    } else {
        "unidentified"
    }
}

fn reduce(attack: &Value, samples: &[Sample], date: &str, cards: &BTreeMap<String, Card>) -> Value {
    let start = attack.get("video_t_start").number().unwrap_or(0.0);
    let end = attack.get("video_t_end").number().unwrap_or(start);
    let prep = attack.get("preparation_t_start").number().unwrap_or(start);
    let tempo = crate::tempo::reduce(attack);
    let timing_ok = attack.get("usable_for_timing") == &Value::Bool(true)
        && attack.get("sped_up") != &Value::Bool(true)
        && tempo.is_ok();
    let clock: Vec<_> = attack
        .get("clock_series")
        .array()
        .iter()
        .filter_map(|s| {
            let c = s.get("clock_t").number()?;
            let t = s.get("video_t").number()?;
            (s.get("confidence").number().unwrap_or(0.0) >= 0.6 && (0.0..=180.0).contains(&c))
                .then_some((t, c))
        })
        .collect();
    let anchor = quantile(&clock.iter().map(|(t, c)| t + c).collect::<Vec<_>>(), 0.5);
    let inliers: Vec<_> = clock
        .iter()
        .filter(|(t, c)| anchor.is_some_and(|a| (t + c - a).abs() <= 2.0))
        .collect();
    let elapsed = |t: f64| -> Option<f64> {
        let value = t + 180.0 - anchor?;
        (tempo.is_ok()
            && t >= inliers.first()?.0 - 1.0
            && t <= inliers.last()?.0 + 3.0
            && (-0.6..=180.6).contains(&value))
        .then_some(value.clamp(0.0, 180.0))
    };
    let mut slots: Vec<_> = attack
        .get("slots")
        .array()
        .iter()
        .filter(|s| s.get("count_box") != &Value::Null)
        .collect();
    slots.sort_by(|a, b| {
        let quality = |s: &Value| {
            s.get("name").string().map_or(0.0, |_| {
                1.0 + s.get("name_confidence").number().unwrap_or(0.0)
            })
        };
        quality(b).total_cmp(&quality(a)).then(
            a.get("slot")
                .number()
                .partial_cmp(&b.get("slot").number())
                .unwrap(),
        )
    });
    let mut canonical = Vec::<&Value>::new();
    let mut duplicates = 0;
    for slot in slots {
        if canonical
            .iter()
            .any(|other| duplicate(slot, other, samples, start, end))
        {
            duplicates += 1;
        } else {
            canonical.push(slot);
        }
    }
    let tracks: Vec<_> = canonical
        .iter()
        .map(|s| {
            let slot = s.get("slot").number().unwrap_or(0.0) as usize;
            (slot, action_counts::states(samples, slot, prep, end))
        })
        .collect();
    let shifts = shift_candidates(&tracks);
    let mut actions = Vec::new();
    let mut inventories = Vec::new();
    let mut diagnostics = Vec::new();
    let mut gap_count = 0;
    let mut rebound_count = 0;
    let mut rejected = 0;
    let mut inventory_initial = 0;
    let mut known_initial_by_slot = BTreeMap::new();
    for (slot, (index, states)) in canonical.iter().zip(&tracks) {
        let anchors = anchors(attack, slot);
        let initial_identity = identity(&anchors, start, start, &[]);
        let info = card(initial_identity.map(|a| a.name.as_str()), cards);
        if info.is_some_and(|c| c.kind == "hero") {
            continue;
        }
        let cap = match info {
            Some(c) if c.kind == "spell" && c.housing > 0 => 14 / c.housing,
            Some(c) if c.kind == "troop" && c.housing > 0 => 370 / c.housing,
            Some(c) if c.kind == "siege" => 1,
            _ => 99,
        };
        let valid: Vec<_> = states.iter().copied().filter(|s| s.value <= cap).collect();
        let initial = valid
            .first()
            .filter(|s| s.t <= start + 1.0)
            .map(|s| s.value);
        let mut boundaries = vec![start];
        boundaries.extend(shifts.iter().copied().filter(|t| *t > start && *t < end));
        boundaries.push(end + 0.001);
        let mut deployed = 0;
        let mut initial_deployed = 0;
        let mut remaining = None;
        for (epoch, limits) in boundaries.windows(2).enumerate() {
            let epoch_start = if epoch == 0 { prep } else { limits[0] + 0.6 };
            let epoch_end = if limits[1] <= end {
                limits[1] - 0.6
            } else {
                end
            };
            let track = action_counts::detect(
                &valid,
                if epoch == 0 { initial } else { None },
                epoch_start,
                epoch_end,
            );
            gap_count += track.gaps;
            rebound_count += track.rebounds;
            remaining = track.remaining;
            let mut epoch_deployed = 0;
            for drop in track.drops {
                if drop.latest < start
                    || attack.get("cuts").array().iter().any(|c| {
                        c.get("video_t")
                            .number()
                            .or_else(|| c.get("t").number())
                            .is_some_and(|t| t > drop.earliest && t <= drop.latest)
                    })
                {
                    rejected += 1;
                    continue;
                }
                let identity = identity(&anchors, drop.earliest, drop.latest, &shifts);
                let name = identity.map(|a| a.name.as_str());
                let info = card(name, cards);
                if info.is_some_and(|c| c.kind == "hero") {
                    continue;
                }
                let amount = drop.before - drop.after;
                // A reacquired identity starts a separate count segment, never a
                // refill of the old card. Unknown post-shift segments are withheld.
                if track.initial.is_none_or(|n| epoch_deployed + amount > n)
                    || (epoch > 0 && identity.is_none())
                {
                    rejected += 1;
                    continue;
                }
                deployed += amount;
                epoch_deployed += amount;
                if epoch == 0 {
                    initial_deployed += amount;
                }
                let gap = drop.latest - drop.earliest;
                let confidence = drop.confidence.min(identity.map_or(0.55, |a| a.confidence))
                    * if gap > 2.0 { 0.75 } else { 1.0 };
                actions.push(object([
                    ("elapsed_s", number(elapsed(drop.latest))),
                    (
                        "elapsed_interval_s",
                        Value::Array(vec![
                            number(elapsed(drop.earliest)),
                            number(elapsed(drop.latest)),
                        ]),
                    ),
                    ("video_t", Value::from(drop.latest)),
                    ("card", name.map_or(Value::Null, Value::from)),
                    (
                        "kind",
                        Value::from(info.map_or("unknown", |c| c.kind.as_str())),
                    ),
                    ("count", count(amount as usize)),
                    ("confidence", Value::from(confidence)),
                    ("slot", count(*index)),
                    ("inventory_epoch", count(epoch)),
                    ("count_before", count(drop.before as usize)),
                    ("count_after", count(drop.after as usize)),
                    (
                        "housing",
                        info.filter(|c| c.kind == "troop")
                            .map_or(Value::Null, |c| count((c.housing * amount) as usize)),
                    ),
                    (
                        "identity_source",
                        identity.map_or(Value::Null, |a| Value::from(a.source.as_str())),
                    ),
                    (
                        "timing_status",
                        Value::from(if gap <= 2.0 {
                            "confirmed_decrease_bracket"
                        } else {
                            "interval_censored_OCR_gap"
                        }),
                    ),
                ]));
            }
        }
        if let Some(initial) = initial {
            inventory_initial += initial;
            known_initial_by_slot.insert(*index, initial);
        }
        if let Some(identity) = initial_identity {
            let info = card(Some(&identity.name), cards);
            inventories.push(object([
                ("card", Value::from(identity.name.as_str())),
                (
                    "kind",
                    Value::from(info.map_or("unknown", |c| c.kind.as_str())),
                ),
                (
                    "initial_count",
                    initial.map_or(Value::Null, |n| count(n as usize)),
                ),
                (
                    "initial_count_status",
                    Value::from(if initial.is_some() {
                        "early_repeated_count_lower_bound"
                    } else {
                        "missing_or_left_censored"
                    }),
                ),
                ("deployed_count", count(initial_deployed as usize)),
                ("all_epoch_count_decreases", count(deployed as usize)),
                (
                    "remaining_observed",
                    remaining.map_or(Value::Null, |n| count(n as usize)),
                ),
                ("slot", count(*index)),
                (
                    "housing_per_card",
                    info.map_or(Value::Null, |c| count(c.housing as usize)),
                ),
            ]));
        }
        diagnostics.push(object([
            ("slot", count(*index)),
            ("states", count(states.len())),
            (
                "identity_anchors",
                Value::Array(
                    anchors
                        .iter()
                        .map(|a| {
                            object([
                                ("video_t", Value::from(a.t)),
                                ("card", Value::from(a.name.as_str())),
                                ("crop", Value::from(a.source.as_str())),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]));
    }
    actions.sort_by(|a, b| {
        a.get("video_t")
            .number()
            .partial_cmp(&b.get("video_t").number())
            .unwrap()
            .then(
                a.get("slot")
                    .number()
                    .partial_cmp(&b.get("slot").number())
                    .unwrap(),
            )
    });
    let mut budgets = BTreeMap::<String, u32>::new();
    for entry in &inventories {
        if let (Some(name), Some(n)) = (
            entry.get("card").string(),
            entry.get("initial_count").number(),
        ) {
            budgets
                .entry(name.to_owned())
                .and_modify(|old| *old = (*old).max(n as u32))
                .or_insert(n as u32);
        }
    }
    let mut used = BTreeMap::<String, u32>::new();
    let mut used_space = BTreeMap::<String, u32>::new();
    let mut rejected_inventory = Vec::new();
    actions.retain(|action| {
        let Some(name) = action.get("card").string() else {
            return true;
        };
        let Some(info) = cards.get(name) else {
            return true;
        };
        let n = action.get("count").number().unwrap_or(0.0) as u32;
        let old = used.get(name).copied().unwrap_or(0);
        let budget = budgets
            .get(name)
            .copied()
            .unwrap_or_else(|| action.get("count_before").number().unwrap_or(0.0) as u32);
        budgets.entry(name.to_owned()).or_insert(budget);
        let space = if info.kind == "siege" {
            n
        } else {
            n * info.housing
        };
        let old_space = used_space.get(&info.kind).copied().unwrap_or(0);
        let limit = match info.kind.as_str() {
            "troop" => 370,
            "spell" => 14,
            "siege" => 1,
            _ => u32::MAX,
        };
        if old + n > budget || old_space + space > limit {
            let mut rejected = action.clone();
            rejected.set(
                "rejection",
                Value::from("exceeds observed card inventory or TH16 kind capacity"),
            );
            rejected_inventory.push(rejected);
            return false;
        }
        used.insert(name.to_owned(), old + n);
        used_space.insert(info.kind.clone(), old_space + space);
        true
    });
    let inventory_deployed = actions
        .iter()
        .filter(|a| {
            a.get("inventory_epoch").number() == Some(0.0)
                && a.get("slot")
                    .number()
                    .is_some_and(|s| known_initial_by_slot.contains_key(&(s as usize)))
        })
        .filter_map(|a| a.get("count").number())
        .sum::<f64>() as u32;
    for entry in &mut inventories {
        let slot = entry.get("slot").number();
        let n: f64 = actions
            .iter()
            .filter(|a| {
                a.get("slot").number() == slot && a.get("inventory_epoch").number() == Some(0.0)
            })
            .filter_map(|a| a.get("count").number())
            .sum();
        entry.set("deployed_count", Value::from(n));
    }
    let mut housing = BTreeMap::<String, u32>::new();
    for row in &inventories {
        if let (Some(kind), Some(n), Some(space)) = (
            row.get("kind").string(),
            row.get("initial_count").number(),
            row.get("housing_per_card").number(),
        ) {
            *housing.entry(kind.to_owned()).or_default() += if kind == "siege" {
                n as u32
            } else {
                (n * space) as u32
            };
        }
    }
    let plausible = housing.get("troop").copied().unwrap_or(0) <= 370
        && housing.get("spell").copied().unwrap_or(0) <= 14
        && housing.get("siege").copied().unwrap_or(0) <= 1;
    let initial_family = family(&inventories);
    let mut present: BTreeSet<_> = inventories
        .iter()
        .filter_map(|c| c.get("card").string().map(str::to_owned))
        .collect();
    for observation in attack
        .get("slots")
        .array()
        .iter()
        .chain(attack.get("army_cards").array())
    {
        let Some(name) = observation
            .get("name")
            .string()
            .filter(|_| observation.get("name_confidence").number().unwrap_or(0.0) >= 0.8)
        else {
            continue;
        };
        if !present.insert(name.to_owned()) {
            continue;
        }
        let info = card(Some(name), cards);
        inventories.push(object([
            ("card", Value::from(name)),
            (
                "kind",
                Value::from(info.map_or("unknown", |c| c.kind.as_str())),
            ),
            ("initial_count", Value::Null),
            (
                "initial_count_status",
                Value::from("named_portrait_only_no_attached_initial_count"),
            ),
            ("portrait_video_t", observation.get("video_t").clone()),
            ("portrait_source", observation.get("icon").clone()),
        ]));
    }
    let observed_family = family(&inventories);
    let trustworthy = timing_ok
        && tempo
            .as_ref()
            .is_ok_and(|(_, row)| row.get("trustworthy_final") == &Value::Bool(true));
    let final_result = if trustworthy {
        let row = &tempo.as_ref().unwrap().1;
        object([
            ("destruction", row.get("final_destruction").clone()),
            ("stars", row.get("final_stars").clone()),
            ("battle_end_s", row.get("battle_end_s").clone()),
            ("source", row.get("final_source").clone()),
        ])
    } else {
        Value::Null
    };
    object([
        ("video_id", attack.get("video_id").clone()),
        ("attack", attack.get("attack").clone()),
        ("date", Value::from(date)),
        ("usable_for_timing", Value::Bool(timing_ok)),
        ("timing_status", attack.get("timing_status").clone()),
        ("final_result", final_result),
        ("army", Value::Array(inventories)),
        ("army_family", Value::from(observed_family)),
        ("initial_inventory_family", Value::from(initial_family)),
        ("inventory_plausible", Value::Bool(plausible)),
        (
            "observed_initial_housing",
            object(housing.into_iter().map(|(k, n)| (k, count(n as usize)))),
        ),
        ("known_count_inventory", count(inventory_initial as usize)),
        (
            "detected_deployed_inventory",
            count(inventory_deployed as usize),
        ),
        (
            "inventory_accounted_fraction",
            number(
                (inventory_initial > 0)
                    .then_some(inventory_deployed as f64 / inventory_initial as f64),
            ),
        ),
        ("inventory_is_complete", Value::Bool(false)),
        ("hero_actions_available", Value::Bool(false)),
        ("count_events_semantically_validated", Value::Bool(false)),
        ("actions", Value::Array(actions)),
        (
            "diagnostics",
            object([
                ("duplicate_count_columns_removed", count(duplicates)),
                (
                    "shift_or_overlay_candidates",
                    Value::Array(shifts.into_iter().map(Value::from).collect()),
                ),
                ("unresolved_gaps", count(gap_count)),
                ("rebound_states", count(rebound_count)),
                ("rejected_drops", count(rejected)),
                ("tracks", Value::Array(diagnostics)),
                ("inventory_rejections", Value::Array(rejected_inventory)),
            ]),
        ),
        (
            "legacy_events",
            count(attack.get("deployments").array().len()),
        ),
        ("legacy_inventory_accounted_fraction", {
            let known: BTreeMap<_, _> = attack
                .get("slots")
                .array()
                .iter()
                .filter_map(|s| {
                    Some((
                        s.get("slot").number()? as usize,
                        s.get("initial_count").number()?,
                    ))
                })
                .collect();
            let initial: f64 = known.values().sum();
            let used: f64 = attack
                .get("deployments")
                .array()
                .iter()
                .filter(|s| {
                    s.get("slot")
                        .number()
                        .is_some_and(|n| known.contains_key(&(n as usize)))
                })
                .filter_map(|s| s.get("delta").number())
                .sum();
            number((initial > 0.0).then_some(used / initial))
        }),
        (
            "legacy_events_named_before",
            attack
                .get("va1_naming_before")
                .get("deployments_named")
                .clone(),
        ),
        (
            "legacy_slots_before",
            attack.get("va1_naming_before").clone(),
        ),
    ])
}

fn fingerprint(bytes: &[u8]) -> Value {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    Value::from(format!("fnv1a64:{hash:016x}").as_str())
}

fn validate(rows: &[Value]) -> io::Result<()> {
    for row in rows {
        if row.get("inventory_is_complete") != &Value::Bool(false) {
            return Err(io::Error::other(
                "VA1 must not certify a complete inventory",
            ));
        }
        if row
            .get("inventory_accounted_fraction")
            .number()
            .is_some_and(|n| !(0.0..=1.0).contains(&n))
        {
            return Err(io::Error::other("count inventory conservation failed"));
        }
        let mut previous = f64::NEG_INFINITY;
        let mut sieges = 0.0;
        for action in row.get("actions").array() {
            let t = action
                .get("video_t")
                .number()
                .ok_or_else(|| io::Error::other("action missing video time"))?;
            let n = action.get("count").number().unwrap_or(0.0);
            let before = action.get("count_before").number().unwrap_or(0.0);
            let after = action.get("count_after").number().unwrap_or(0.0);
            if t < previous || n <= 0.0 || n.fract() != 0.0 || before - after != n || after < 0.0 {
                return Err(io::Error::other("unordered or invalid count action"));
            }
            previous = t;
            if action.get("kind").string() == Some("hero") {
                return Err(io::Error::other(
                    "saved counts cannot establish hero actions",
                ));
            }
            if action.get("kind").string() == Some("siege") {
                sieges += n;
            }
        }
        if sieges > 1.0 {
            return Err(io::Error::other("more than one siege deployment"));
        }
        for entry in row.get("army").array() {
            if entry
                .get("initial_count")
                .number()
                .zip(entry.get("deployed_count").number())
                .is_some_and(|(initial, deployed)| deployed > initial)
            {
                return Err(io::Error::other(
                    "deployment exceeds attached initial inventory",
                ));
            }
        }
    }
    Ok(())
}

fn aggregate(rows: &[&Value]) -> Value {
    let usable: Vec<_> = rows
        .iter()
        .copied()
        .filter(|r| {
            r.get("usable_for_timing") == &Value::Bool(true)
                && r.get("inventory_plausible") == &Value::Bool(true)
        })
        .collect();
    let mut groups = BTreeMap::<String, Vec<(f64, f64)>>::new();
    for kind in ["troop", "spell", "siege", "hero", "unknown"] {
        groups.insert(format!("kind:{kind}"), Vec::new());
    }
    let mut spells = [0_usize; 2];
    let mut spells_definitely_after_60 = 0;
    let mut gaps = Vec::new();
    let mut middle = Vec::new();
    let mut late_spells = Vec::new();
    for row in &usable {
        for entry in row.get("army").array() {
            if let Some(name) = entry.get("card").string() {
                groups.entry(format!("card:{name}")).or_default();
            }
        }
        let mut times = BTreeMap::<String, Vec<f64>>::new();
        let mut all = Vec::new();
        let mut mid = 0.0;
        let mut spell_last = None;
        for action in row.get("actions").array() {
            let Some(t) = action.get("elapsed_s").number() else {
                continue;
            };
            all.push(t);
            if (30.0..=100.0).contains(&t) {
                mid += 1.0;
            }
            let kind = action.get("kind").string().unwrap_or("unknown");
            times.entry(format!("kind:{kind}")).or_default().push(t);
            if let Some(name) = action.get("card").string() {
                times.entry(format!("card:{name}")).or_default().push(t);
            }
            if kind == "spell" {
                let n = action.get("count").number().unwrap_or(0.0) as usize;
                spells[0] += n;
                spells[1] += if t > 60.0 { n } else { 0 };
                if action
                    .get("elapsed_interval_s")
                    .array()
                    .first()
                    .and_then(Value::number)
                    .is_some_and(|lower| lower > 60.0)
                {
                    spells_definitely_after_60 += n;
                }
                spell_last = Some(spell_last.unwrap_or(0.0_f64).max(t));
            }
        }
        middle.push(mid);
        if let Some(t) = spell_last {
            late_spells.push(t);
        }
        all.sort_by(f64::total_cmp);
        gaps.extend(
            all.windows(2)
                .filter_map(|p| (p[1] - p[0] >= 10.0).then_some(p[1] - p[0])),
        );
        for (name, mut times) in times {
            times.sort_by(f64::total_cmp);
            groups
                .entry(name)
                .or_default()
                .push((times[0], *times.last().unwrap()));
        }
    }
    let mut use_times = BTreeMap::new();
    for (name, uses) in groups {
        let mut value = object([
            ("attacks_with_observed_use", count(uses.len())),
            (
                "first_use_s",
                distribution(&uses.iter().map(|p| p.0).collect::<Vec<_>>()),
            ),
            (
                "last_use_s",
                distribution(&uses.iter().map(|p| p.1).collect::<Vec<_>>()),
            ),
        ]);
        for t in [60, 90, 120] {
            let n = uses.iter().filter(|p| p.1 > t as f64).count();
            value.set(
                &format!("share_using_after_{t}s_among_observed_users"),
                number((!uses.is_empty()).then_some(n as f64 / uses.len() as f64)),
            );
            value.set(&format!("attacks_using_after_{t}s"), count(n));
        }
        use_times.insert(name, value);
    }
    let curve: Vec<_> = (0..=180)
        .step_by(5)
        .map(|t| {
            let housing: Vec<_> = usable
                .iter()
                .map(|row| {
                    row.get("actions")
                        .array()
                        .iter()
                        .filter(|a| a.get("elapsed_s").number().is_some_and(|e| e <= t as f64))
                        .filter_map(|a| a.get("housing").number())
                        .sum()
                })
                .collect();
            let mut point = distribution(&housing);
            point.set("elapsed_s", Value::from(t as f64));
            point
        })
        .collect();
    let total: usize = rows.iter().map(|r| r.get("actions").array().len()).sum();
    let named: usize = rows
        .iter()
        .map(|r| {
            r.get("actions")
                .array()
                .iter()
                .filter(|a| a.get("card").string().is_some())
                .count()
        })
        .sum();
    let fractions: Vec<_> = rows
        .iter()
        .filter_map(|r| r.get("inventory_accounted_fraction").number())
        .collect();
    object([
        ("attacks", count(rows.len())),
        ("timing_and_inventory_eligible", count(usable.len())),
        ("events_after", count(total)),
        (
            "events_per_attack_mean",
            number((!rows.is_empty()).then_some(total as f64 / rows.len() as f64)),
        ),
        ("named_events_after", count(named)),
        (
            "events_per_attack",
            distribution(
                &rows
                    .iter()
                    .map(|r| r.get("actions").array().len() as f64)
                    .collect::<Vec<_>>(),
            ),
        ),
        ("inventory_accounted_fraction", distribution(&fractions)),
        ("use_times", Value::Object(use_times)),
        (
            "hero_uses",
            object([
                ("n", count(0)),
                ("status", Value::from("unavailable_no_count_stream")),
            ]),
        ),
        (
            "cumulative_observed_troop_housing_lower_bound",
            Value::Array(curve),
        ),
        ("named_spell_casts", count(spells[0])),
        ("named_spell_casts_after_60s", count(spells[1])),
        (
            "named_spell_casts_definitely_after_60s",
            count(spells_definitely_after_60),
        ),
        (
            "fraction_named_spell_casts_after_60s_interval",
            Value::Array(vec![
                number(
                    (spells[0] > 0).then_some(spells_definitely_after_60 as f64 / spells[0] as f64),
                ),
                number((spells[0] > 0).then_some(spells[1] as f64 / spells[0] as f64)),
            ]),
        ),
        (
            "fraction_named_spell_casts_after_60s",
            number((spells[0] > 0).then_some(spells[1] as f64 / spells[0] as f64)),
        ),
        ("observed_action_gaps_at_least_10s", distribution(&gaps)),
        (
            "events_between_30_and_100s_per_attack",
            distribution(&middle),
        ),
        ("last_named_spell_s", distribution(&late_spells)),
    ])
}

pub(crate) fn command(args: &[String]) -> io::Result<()> {
    for pair in args.chunks(2) {
        if pair.len() != 2 || !["--in", "--ids", "--out"].contains(&pair[0].as_str()) {
            return Err(io::Error::other(
                "timelines requires --in DIR --ids TSV --out JSON",
            ));
        }
    }
    let input = Path::new(action_icons::option(args, "--in")?);
    let output = Path::new(action_icons::option(args, "--out")?);
    let ids_path = Path::new(action_icons::option(args, "--ids")?);
    let selected = action_icons::ids(ids_path)?;
    let cards = catalog()?;
    let mut rows = Vec::new();
    let mut inputs = Vec::new();
    inputs.push(object([
        ("path", Value::from(ids_path.to_string_lossy().as_ref())),
        ("fingerprint", fingerprint(&fs::read(ids_path)?)),
    ]));
    let catalog_path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/source/clashking-static-data.json"
    ));
    inputs.push(object([
        ("path", Value::from(catalog_path.to_string_lossy().as_ref())),
        ("fingerprint", fingerprint(&fs::read(catalog_path)?)),
    ]));
    let mut before = BTreeMap::<String, usize>::new();
    let mut names_after = BTreeMap::<String, usize>::new();
    for (id, date) in &selected {
        let directory = input.join(id);
        let readings_path = directory.join("readings.jsonl");
        inputs.push(object([
            (
                "path",
                Value::from(readings_path.to_string_lossy().as_ref()),
            ),
            ("fingerprint", fingerprint(&fs::read(&readings_path)?)),
        ]));
        let samples = action_counts::read(&directory.join("readings.jsonl"))?;
        let paths = icons::attack_paths(&directory)?;
        if paths.is_empty() {
            return Err(io::Error::other(format!("no attacks for selected ID {id}")));
        }
        for path in paths {
            let text = fs::read_to_string(&path)?;
            inputs.push(object([
                ("path", Value::from(path.to_string_lossy().as_ref())),
                ("fingerprint", fingerprint(text.as_bytes())),
            ]));
            let attack = Value::parse(&text)?;
            if attack.get("video_id").string() != Some(id) {
                return Err(io::Error::other("attack video ID does not match directory"));
            }
            for field in ["slots", "army_cards", "deployments"] {
                let items = attack.get(field).array();
                *before.entry(format!("{field}_total")).or_default() += items.len();
                *before.entry(format!("{field}_named")).or_default() += attack
                    .get("va1_naming_before")
                    .get(&format!("{field}_named"))
                    .number()
                    .unwrap_or_else(|| {
                        items
                            .iter()
                            .filter(|c| c.get("name").string().is_some())
                            .count() as f64
                    })
                    as usize;
                *names_after.entry(format!("{field}_named")).or_default() += items
                    .iter()
                    .filter(|c| c.get("name").string().is_some())
                    .count();
            }
            rows.push(reduce(&attack, &samples, date, &cards));
        }
        eprintln!("timelines: {id} processed");
    }
    validate(&rows)?;
    let refs: Vec<_> = rows.iter().collect();
    let mut families = BTreeMap::<String, Vec<&Value>>::new();
    let mut videos = BTreeMap::<String, Vec<&Value>>::new();
    for row in &rows {
        families
            .entry(
                row.get("army_family")
                    .string()
                    .unwrap_or("unidentified")
                    .to_owned(),
            )
            .or_default()
            .push(row);
        videos
            .entry(row.get("video_id").string().unwrap_or("").to_owned())
            .or_default()
            .push(row);
    }
    let report = object([
        ("schema", Value::from("clash.action_timelines.va1.v1")),
        ("input", Value::from(input.to_string_lossy().as_ref())),
        ("ids", Value::from(ids_path.to_string_lossy().as_ref())),
        ("input_fingerprints", Value::Array(inputs)),
        ("date_source", Value::from("IDs TSV upload date; actual battle date unverified")),
        ("timeline_name_confidence_minimum", Value::from(0.8)),
        ("source_scope", Value::from("saved count/OCR streams and sparse crops only; no source video decoded")),
        ("method", Value::from("three repeated count sightings with <=1s null gaps; reject rebounds; delta preserves multi-unit drops; <=12s observation brackets retained; larger gaps left unresolved; overlapping correlated columns deduplicated; simultaneous increases screen shift/overlay candidates; crop identity anchors require count-window right-edge alignment; unlike sparse anchors cause identity abstention; no hero events; elapsed and finals reuse tempo reduction; aggregates use timing-eligible plausible rows; event times are upper bounds of brackets; all inventories/curves are observed lower bounds")),
        ("before", object(before.into_iter().map(|(k, n)| (k, count(n))))),
        ("naming_after", object(names_after.into_iter().map(|(k, n)| (k, count(n))))),
        ("aggregate", aggregate(&refs)),
        ("by_army_family", object(families.into_iter().map(|(k, v)| (k, aggregate(&v))))),
        ("by_video", object(videos.into_iter().map(|(k, v)| (k, aggregate(&v))))),
        ("known_gaps", Value::Array([
            "heroes and abilities have no saved count stream",
            "no deployment positions or unseen defender identities",
            "sparse deduplicated army crops do not retain positions at all observation times",
            "bar shifts without retained portrait anchors cannot be remapped reliably",
            "unreadable portraits/counts, final consumption to an unreadable card, left-censored inventory",
            "clock-preserving edits and unobserved actions remain possible; no idle-time claim from event gaps",
            "no complete army census; housing is a lower bound, not 320-space-normalized completeness",
        ].into_iter().map(Value::from).collect())),
        ("attacks", Value::Array(rows)),
    ]);
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(output, report.encode() + "\n")
}

pub(crate) fn summarize(path: &Path) -> io::Result<()> {
    let report = Value::parse(&fs::read_to_string(path)?)?;
    validate(report.get("attacks").array())?;
    for key in ["before", "naming_after"] {
        println!("{key}: {}", report.get(key).encode());
    }
    let aggregate = report.get("aggregate");
    for key in [
        "attacks",
        "timing_and_inventory_eligible",
        "events_after",
        "named_events_after",
        "events_per_attack",
        "inventory_accounted_fraction",
        "named_spell_casts",
        "named_spell_casts_after_60s",
        "fraction_named_spell_casts_after_60s",
        "observed_action_gaps_at_least_10s",
        "events_between_30_and_100s_per_attack",
        "last_named_spell_s",
    ] {
        println!("{key}: {}", aggregate.get(key).encode());
    }
    if let Value::Object(groups) = aggregate.get("use_times") {
        println!("group\tn\tfirst_q1\tfirst_median\tfirst_q3\tlast_q1\tlast_median\tlast_q3\tafter60\tafter90\tafter120");
        for (name, group) in groups {
            let values = [
                group.get("attacks_with_observed_use"),
                group.get("first_use_s").get("q1"),
                group.get("first_use_s").get("median"),
                group.get("first_use_s").get("q3"),
                group.get("last_use_s").get("q1"),
                group.get("last_use_s").get("median"),
                group.get("last_use_s").get("q3"),
                group.get("attacks_using_after_60s"),
                group.get("attacks_using_after_90s"),
                group.get("attacks_using_after_120s"),
            ];
            println!(
                "{name}\t{}",
                values
                    .iter()
                    .map(|v| v.encode())
                    .collect::<Vec<_>>()
                    .join("\t")
            );
        }
    }
    println!("housing elapsed\tn\tq1\tmedian\tq3");
    for point in aggregate
        .get("cumulative_observed_troop_housing_lower_bound")
        .array()
    {
        if point.get("elapsed_s").number().is_some_and(|t| {
            [
                0.0, 15.0, 30.0, 45.0, 60.0, 90.0, 100.0, 120.0, 150.0, 180.0,
            ]
            .contains(&t)
        }) {
            println!(
                "{}\t{}\t{}\t{}\t{}",
                point.get("elapsed_s").encode(),
                point.get("n").encode(),
                point.get("q1").encode(),
                point.get("median").encode(),
                point.get("q3").encode()
            );
        }
    }
    let rows = report.get("attacks").array();
    let sum = |field: &str| {
        rows.iter()
            .filter_map(|r| r.get("diagnostics").get(field).number())
            .sum::<f64>()
    };
    println!(
        "duplicates={} gaps={} rebounds={} rejected={}",
        sum("duplicate_count_columns_removed"),
        sum("unresolved_gaps"),
        sum("rebound_states"),
        sum("rejected_drops")
    );
    println!(
        "timing_usable={} trustworthy_finals={} implausible_inventory={}",
        rows.iter()
            .filter(|r| r.get("usable_for_timing") == &Value::Bool(true))
            .count(),
        rows.iter()
            .filter(|r| r.get("final_result") != &Value::Null)
            .count(),
        rows.iter()
            .filter(|r| r.get("inventory_plausible") == &Value::Bool(false))
            .count()
    );
    println!(
        "legacy_inventory_fraction={}",
        distribution(
            &rows
                .iter()
                .filter_map(|r| r.get("legacy_inventory_accounted_fraction").number())
                .collect::<Vec<_>>()
        )
        .encode()
    );
    let mut counters = BTreeMap::<&str, usize>::new();
    let mut before_events = Vec::new();
    let mut late = [0; 3];
    for row in rows {
        before_events.push(row.get("legacy_events").number().unwrap_or(0.0));
        let events = row.get("actions").array();
        if row.get("usable_for_timing") == &Value::Bool(true) {
            for (i, t) in [60.0, 90.0, 120.0].iter().enumerate() {
                late[i] += usize::from(
                    events
                        .iter()
                        .any(|a| a.get("elapsed_s").number().is_some_and(|e| e > *t)),
                );
            }
        }
        for event in events {
            *counters.entry("events").or_default() += 1;
            if event.get("count").number().is_some_and(|n| n > 1.0) {
                *counters.entry("multi_unit").or_default() += 1;
            }
            if event.get("timing_status").string() == Some("interval_censored_OCR_gap") {
                *counters.entry("gap_bracket").or_default() += 1;
            }
            if event
                .get("inventory_epoch")
                .number()
                .is_some_and(|n| n > 0.0)
            {
                *counters.entry("post_shift_reacquired").or_default() += 1;
            }
        }
        *counters.entry("inventory_rejections").or_default() += row
            .get("diagnostics")
            .get("inventory_rejections")
            .array()
            .len();
        *counters.entry("shift_candidates").or_default() += row
            .get("diagnostics")
            .get("shift_or_overlay_candidates")
            .array()
            .len();
        for track in row.get("diagnostics").get("tracks").array() {
            let anchors = track.get("identity_anchors").array();
            if anchors
                .windows(2)
                .any(|p| p[0].get("card") != p[1].get("card"))
            {
                *counters.entry("tracks_with_changed_portrait").or_default() += 1;
            }
        }
    }
    println!(
        "legacy_events_per_attack={}",
        distribution(&before_events).encode()
    );
    println!("any_action_after_60_90_120s={late:?}");
    println!("event_diagnostics={counters:?}");
    if let Value::Object(families) = report.get("by_army_family") {
        for (name, group) in families {
            println!(
                "family {name}: n={} eligible={} events={} spell_after60={}",
                group.get("attacks").encode(),
                group.get("timing_and_inventory_eligible").encode(),
                group.get("events_after").encode(),
                group.get("fraction_named_spell_casts_after_60s").encode()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_unlike_crops_do_not_interpolate_identity_and_shift_requires_reacquisition() {
        let anchors = vec![
            Anchor {
                t: 0.0,
                name: "Archer".to_owned(),
                confidence: 1.0,
                source: "synthetic".to_owned(),
            },
            Anchor {
                t: 20.0,
                name: "Freeze Spell".to_owned(),
                confidence: 1.0,
                source: "synthetic".to_owned(),
            },
        ];
        assert!(identity(&anchors, 8.0, 9.0, &[]).is_none());
        assert_eq!(
            identity(&anchors, 22.0, 23.0, &[10.0]).unwrap().name,
            "Freeze Spell"
        );
        assert!(identity(&anchors, 25.0, 26.0, &[24.0]).is_none());
    }

    #[test]
    fn synthetic_two_siege_columns_cannot_deploy_two_sieges() {
        let mut attack = Value::parse(r#"{"video_id":"synthetic","attack":1,"video_t_start":0,"video_t_end":8,"usable_for_timing":true,"slots":[{"slot":0,"name":"Synthetic Siege","name_confidence":1,"count_box":[0,0,20,12]},{"slot":1,"name":"Synthetic Siege","name_confidence":1,"count_box":[100,0,20,12]}]}"#).unwrap();
        attack.set(
            "clock_series",
            Value::Array(
                (0..=8)
                    .map(|i| {
                        object([
                            ("video_t", Value::from(i as f64)),
                            ("clock_t", Value::from(180.0 - i as f64)),
                            ("confidence", Value::from(1.0)),
                        ])
                    })
                    .collect(),
            ),
        );
        let samples: Vec<_> = (0..=40)
            .map(|i| Sample {
                t: i as f64 / 5.0,
                counts: vec![
                    Some(action_counts::Count {
                        value: u32::from(i < 10),
                        confidence: 1.0,
                    }),
                    Some(action_counts::Count {
                        value: u32::from(i < 20),
                        confidence: 1.0,
                    }),
                ],
            })
            .collect();
        let cards = BTreeMap::from([(
            "Synthetic Siege".to_owned(),
            Card {
                kind: "siege".to_owned(),
                housing: 0,
            },
        )]);
        let row = reduce(&attack, &samples, "synthetic", &cards);
        assert_eq!(row.get("actions").array().len(), 1);
        assert_eq!(
            row.get("actions").array()[0].get("count").number(),
            Some(1.0)
        );
        assert_eq!(
            row.get("diagnostics")
                .get("inventory_rejections")
                .array()
                .len(),
            1
        );
        assert!(row.get("inventory_accounted_fraction").number().unwrap() <= 1.0);
    }
}
