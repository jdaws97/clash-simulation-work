//! Legends / Ranked trophy calculation and compact JSON helpers.

use clash_data::json::Json;

fn floor_div(numerator: f64, denominator: f64) -> i64 {
    let quotient = numerator / denominator;
    let floor = quotient.floor();
    if quotient - floor > 1.0 - 1e-12 {
        (floor + 1.0) as i64
    } else {
        floor as i64
    }
}

/// Legends / Ranked attacker trophy payout from `(stars, destruction_pct)`.
pub fn attacker_trophies(stars: i64, pct: f64) -> i64 {
    if stars >= 3 {
        40
    } else if stars == 2 {
        16 + floor_div(pct - 50.0, 3.0).max(0)
    } else if stars == 1 {
        (5 + floor_div((pct - 1.0).max(0.0), 9.0)).min(15)
    } else {
        floor_div(pct, 10.0).min(4)
    }
}

/// Legends / Ranked defender trophies saved (`40 - attacker_trophies`).
pub fn defender_trophies(stars: i64, pct: f64) -> i64 {
    40 - attacker_trophies(stars, pct)
}

pub(crate) fn number(value: &Json, key: &str, default: f64) -> f64 {
    match value.get(key) {
        Some(Json::Num(number)) => *number,
        Some(Json::Bool(flag)) => f64::from(*flag),
        _ => default,
    }
}

pub(crate) fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

pub(crate) fn list<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    value.get(key).map_or(&[], Json::arr)
}

pub(crate) fn put(target: &mut Json, key: &str, value: Json) {
    let Json::Obj(fields) = target else {
        panic!("expected JSON object");
    };
    if let Some((_, slot)) = fields.iter_mut().find(|(k, _)| k == key) {
        *slot = value;
    } else {
        fields.push((key.to_owned(), value));
    }
}

pub(crate) fn string(s: &str) -> Json {
    Json::Str(s.to_owned())
}
