//! Careless attackers: realistic mistakes written into an attack plan before
//! the battle, so the engine plays a sloppier attack without any engine change.
//! Each mistake happens independently with probability `rate`, drawn from the
//! battle's own seed, so runs stay reproducible:
//!
//! - sloppy deploy: the attack angle drifts up to 0.6 rad, the funnel heroes
//!   and flank are skipped, and main waves spread three times wider;
//! - heroes misplayed: funnel and charge heroes are dropped with the main army
//!   (straight into the core's traps) and abilities are not auto-triggered;
//! - wasted abilities: each scripted hero ability is skipped;
//! - wasted spells: one to three brewed spells are thrown away and the Air
//!   Defense lightning zap and freeze priorities are dropped.
//!
//! `attackers.careless` (0 to 1) sets the rate; 0 leaves plans untouched.
use crate::json::Json;
use crate::ProposalRng;

fn field<'a>(value: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match value {
        Json::Obj(items) => items.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

fn set(value: &mut Json, key: &str, item: Json) {
    if let Some(slot) = field(value, key) {
        *slot = item;
    }
}

/// Applies careless mistakes to one plan; returns the mistakes made.
pub fn apply(plan: &mut Json, rate: f64, seed: u64) -> Vec<&'static str> {
    let mut made = Vec::new();
    if rate <= 0.0 {
        return made;
    }
    let mut rng = ProposalRng::new(seed ^ 0x6361_7265_6c65_7373);
    let roll = |rng: &mut ProposalRng| rng.unit() < rate;

    // Sloppy deploy.
    if roll(&mut rng) {
        if let Some(Json::Num(angle)) = field(plan, "angle") {
            *angle += 0.6 * (2.0 * rng.unit() - 1.0);
            made.push("angle");
        }
    }
    if roll(&mut rng) {
        set(plan, "funnel_heroes", Json::Arr(Vec::new()));
        set(plan, "flank", Json::Arr(Vec::new()));
        made.push("no-funnel");
    }
    if roll(&mut rng) {
        if let Some(Json::Arr(waves)) = field(plan, "main") {
            for wave in waves.iter_mut() {
                if let Some(Json::Num(spread)) = field(wave, "spread") {
                    *spread *= 3.0;
                }
            }
            made.push("wide-wave");
        }
    }

    // Heroes misplayed and abilities wasted.
    let heroes_with_main = roll(&mut rng);
    if heroes_with_main {
        set(plan, "auto_ability_on_ko", Json::Bool(false));
        made.push("heroes-in-main");
    }
    if let Some(Json::Arr(steps)) = field(plan, "steps") {
        // Skipped steps hand their timing to the steps that waited on them.
        let mut skipped: Vec<(String, Json)> = Vec::new();
        let mut kept = Vec::new();
        for mut step in std::mem::take(steps) {
            let action = step.get("action").and_then(Json::opt_str).unwrap_or("");
            if action == "ability" && roll(&mut rng) {
                let id = step
                    .get("id")
                    .and_then(Json::opt_str)
                    .unwrap_or("")
                    .to_owned();
                let when = step.get("when").cloned().unwrap_or(Json::Null);
                skipped.push((id, when));
                made.push("ability-skipped");
                continue;
            }
            if heroes_with_main && action == "deploy" {
                if let Some(Json::Str(at)) = field(&mut step, "at") {
                    if at == "edge:funnel" || at == "edge:charge" {
                        *at = "edge:main".to_owned();
                    }
                }
            }
            kept.push(step);
        }
        for step in &mut kept {
            let after = step
                .get("when")
                .and_then(|w| w.get("after"))
                .and_then(Json::opt_str)
                .map(str::to_owned);
            if let Some(after) = after {
                if let Some((_, when)) = skipped.iter().find(|(id, _)| *id == after) {
                    set(step, "when", when.clone());
                }
            }
        }
        *steps = kept;
    }

    // Wasted spells.
    if roll(&mut rng) {
        // Scripted spell steps still need their spells; only the rest (the
        // ones the attack brain casts on its own) can be thrown away.
        let mut needed: Vec<(String, i64)> = Vec::new();
        for step in plan.get("steps").map_or(&[][..], Json::arr) {
            if step.get("action").and_then(Json::opt_str) != Some("spell") {
                continue;
            }
            let name = step.get("what").and_then(Json::opt_str).unwrap_or("");
            let count = match step.get("count") {
                Some(Json::Num(n)) => *n as i64,
                _ => i64::MAX / 4,
            };
            match needed.iter_mut().find(|(n, _)| n == name) {
                Some((_, total)) => *total = total.saturating_add(count),
                None => needed.push((name.to_owned(), count)),
            }
        }
        let mut waste = 1 + rng.index(3) as i64;
        let mut wasted: Vec<(String, i64)> = Vec::new();
        if let Some(Json::Arr(stock)) = field(plan, "_spell_stock") {
            for entry in stock.iter_mut() {
                if waste == 0 {
                    break;
                }
                if entry.get("origin").and_then(Json::opt_str) != Some("brewed") {
                    continue;
                }
                let name = entry
                    .get("name")
                    .and_then(Json::opt_str)
                    .unwrap_or("")
                    .to_owned();
                let reserved = needed
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map_or(0, |(_, count)| *count);
                if let Some(Json::Num(remaining)) = field(entry, "remaining") {
                    let spare = (*remaining as i64 - reserved).max(0);
                    let take = spare.min(waste);
                    *remaining -= take as f64;
                    waste -= take;
                    if let Some((_, count)) = needed.iter_mut().find(|(n, _)| *n == name) {
                        *count = (*count - (*remaining as i64)).max(0);
                    }
                    if take > 0 {
                        wasted.push((name, take));
                    }
                }
            }
        }
        // The attack brain plans casts from the brewed counts, so they drop
        // with the stock.
        if let Some(spells) = field(plan, "spells") {
            for (name, take) in &wasted {
                let Some(key) = crate::plans::spell_key(name) else {
                    continue;
                };
                if let Some(Json::Num(count)) = field(spells, key) {
                    *count = (*count - *take as f64).max(0.0);
                }
            }
        }
        set(
            plan,
            "zap_ad",
            Json::Arr(vec![Json::Num(0.0), Json::Num(0.0)]),
        );
        set(plan, "freeze_first", Json::Arr(Vec::new()));
        made.push("spells-wasted");
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Json {
        crate::json::parse(
            r#"{"angle": 1.0, "funnel_heroes": [["Barbarian King", -6]], "flank": [],
            "main": [{"group": "main", "spread": 3, "units": []}],
            "auto_ability_on_ko": true, "zap_ad": [6, 0], "freeze_first": ["inferno"],
            "_spell_stock": [{"name": "Rage Spell", "origin": "brewed", "remaining": 3}],
            "steps": [
              {"id": "queen", "action": "deploy", "at": "edge:charge", "when": {"t": 0}},
              {"id": "tome", "action": "ability", "when": {"after": "queen", "delay": 1}},
              {"id": "late", "action": "deploy", "at": "edge:main", "when": {"after": "tome", "delay": 0}}
            ]}"#,
        )
        .unwrap()
    }

    #[test]
    fn zero_rate_leaves_the_plan_alone() {
        let mut p = plan();
        assert!(apply(&mut p, 0.0, 7).is_empty());
        assert_eq!(p, plan());
    }

    #[test]
    fn full_rate_makes_every_mistake_and_keeps_steps_linked() {
        let mut p = plan();
        let made = apply(&mut p, 1.0, 7);
        for mistake in [
            "angle",
            "no-funnel",
            "wide-wave",
            "heroes-in-main",
            "ability-skipped",
            "spells-wasted",
        ] {
            assert!(made.contains(&mistake), "{mistake} missing from {made:?}");
        }
        assert_eq!(p.at("funnel_heroes").arr().len(), 0);
        assert_eq!(p.at("main").arr()[0].at("spread").f64(), 9.0);
        assert_eq!(p.at("zap_ad").arr()[0].f64(), 0.0);
        assert!(p.at("_spell_stock").arr()[0].at("remaining").f64() < 3.0);
        let steps = p.at("steps").arr();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].at("at").str(), "edge:main");
        // "late" waited on the skipped ability and inherits its timing.
        assert_eq!(steps[1].at("when").at("after").str(), "queen");
    }

    #[test]
    fn same_seed_same_mistakes() {
        let (mut a, mut b) = (plan(), plan());
        assert_eq!(apply(&mut a, 0.5, 11), apply(&mut b, 0.5, 11));
        assert_eq!(a, b);
    }
}
