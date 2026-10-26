//! One-to-one, count-weighted comparison with independent interval labels.

use crate::action_icons::option;
use crate::actions::object;
use crate::json::Value;
use std::fs;
use std::io;
use std::path::Path;

struct Label {
    card: String,
    kind: String,
    lo: f64,
    hi: f64,
}

fn expanded(value: &Value, truth: bool) -> io::Result<Vec<Label>> {
    let mut result = Vec::new();
    for action in value.get("actions").array() {
        if truth && action.get("confirmed") != &Value::Bool(true) {
            continue;
        }
        let kind = action.get("kind").string().unwrap_or("unknown");
        // This extractor has no admitted siege or hero actions. Their known
        // labels remain false negatives in the all-action denominator.
        let interval = action.get("video_interval").array();
        if interval.len() != 2 {
            return Err(io::Error::other(
                "action requires a two-endpoint video interval",
            ));
        }
        let lo = interval[0]
            .number()
            .ok_or_else(|| io::Error::other("invalid interval"))?;
        let hi = interval[1]
            .number()
            .filter(|hi| *hi >= lo)
            .ok_or_else(|| io::Error::other("reversed interval"))?;
        let count = action
            .get("count")
            .number()
            .filter(|n| n.fract() == 0.0 && *n >= 1.0 && *n <= 999.0)
            .ok_or_else(|| io::Error::other("invalid action count"))? as usize;
        for _ in 0..count {
            result.push(Label {
                card: action.get("card").string().unwrap_or("unknown").to_owned(),
                kind: kind.to_owned(),
                lo,
                hi,
            });
        }
    }
    Ok(result)
}

fn overlap(a: &Label, b: &Label, tolerance: f64) -> bool {
    a.lo <= b.hi + tolerance && b.lo <= a.hi + tolerance
}

fn augment(
    index: usize,
    predictions: &[Label],
    truth: &[Label],
    matched: &mut [Option<usize>],
    visited: &mut [bool],
    kind: Option<&str>,
) -> bool {
    for (target, label) in truth.iter().enumerate() {
        if visited[target]
            || predictions[index].card != label.card
            || predictions[index].kind != label.kind
            || kind.is_some_and(|kind| label.kind != kind)
            || !overlap(&predictions[index], label, 0.3)
        {
            continue;
        }
        visited[target] = true;
        if matched[target]
            .is_none_or(|previous| augment(previous, predictions, truth, matched, visited, kind))
        {
            matched[target] = Some(index);
            return true;
        }
    }
    false
}

fn metric(truth: &[Label], predictions: &[Label], kind: Option<&str>) -> Value {
    let mut matched = vec![None; truth.len()];
    for (index, prediction) in predictions.iter().enumerate() {
        if kind.is_none_or(|kind| prediction.kind == kind) {
            augment(
                index,
                predictions,
                truth,
                &mut matched,
                &mut vec![false; truth.len()],
                kind,
            );
        }
    }
    let mut errors = Vec::new();
    let mut narrow = 0;
    let mut wide_predictions = 0;
    let mut tightly_bracketed = 0;
    for (index, prediction) in matched.iter().enumerate() {
        let Some(prediction) = prediction else {
            continue;
        };
        let prediction = &predictions[*prediction];
        if prediction.hi - prediction.lo <= 0.300_001 {
            tightly_bracketed += 1;
        }
        let label = &truth[index];
        if label.hi - label.lo <= 0.300_001 {
            narrow += 1;
            if prediction.hi - prediction.lo <= 0.300_001 {
                errors.push(
                    ((prediction.lo + prediction.hi) * 0.5 - (label.lo + label.hi) * 0.5).abs(),
                );
            } else {
                wide_predictions += 1;
            }
        }
    }
    errors.sort_by(f64::total_cmp);
    let correct = matched.iter().flatten().count();
    let denominator = truth
        .iter()
        .filter(|label| kind.is_none_or(|kind| label.kind == kind))
        .count();
    let predicted = predictions
        .iter()
        .filter(|label| kind.is_none_or(|kind| label.kind == kind))
        .count();
    object(&[
        ("truth_units_or_casts", (denominator as f64).into()),
        ("predicted_units_or_casts", (predicted as f64).into()),
        ("matched", (correct as f64).into()),
        (
            "matched_with_prediction_interval_le_0_3s",
            (tightly_bracketed as f64).into(),
        ),
        (
            "precision",
            if predicted > 0 {
                (correct as f64 / predicted as f64).into()
            } else {
                Value::Null
            },
        ),
        (
            "recall",
            if denominator > 0 {
                (correct as f64 / denominator as f64).into()
            } else {
                Value::Null
            },
        ),
        ("narrow_truth_matched", (narrow as f64).into()),
        (
            "narrow_truth_with_wide_predictions",
            (wide_predictions as f64).into(),
        ),
        ("time_error_samples", (errors.len() as f64).into()),
        (
            "median_absolute_time_error_s",
            crate::tempo_metrics::quantile(&errors, 0.5)
                .map(Value::from)
                .unwrap_or(Value::Null),
        ),
    ])
}

pub fn command(args: &[String]) -> io::Result<()> {
    let input = args
        .first()
        .ok_or_else(|| io::Error::other("actions-score ACTIONS --truth JSON --out JSON"))?;
    let truth_path = option(args, "--truth")?;
    let report = Value::parse(&fs::read_to_string(input)?)?;
    let truth = Value::parse(&fs::read_to_string(truth_path)?)?;
    let mut all_truth = Vec::new();
    let mut all_predictions = Vec::new();
    let mut attacks = Vec::new();
    for labeled in truth.get("attacks").array() {
        let attack = labeled.get("attack");
        let predicted = report
            .get("attacks")
            .array()
            .iter()
            .find(|row| row.get("attack") == attack)
            .ok_or_else(|| {
                io::Error::other(format!("missing predicted attack {}", attack.encode()))
            })?;
        let labels = expanded(labeled, true)?;
        let predictions = expanded(predicted, false)?;
        attacks.push(object(&[
            ("attack", attack.clone()),
            ("metrics", metric(&labels, &predictions, None)),
        ]));
        // Video times are absolute and attacks do not overlap, so matching
        // combined rows cannot borrow labels from a different attack.
        all_truth.extend(labels);
        all_predictions.extend(predictions);
    }
    let result = object(&[
        ("status", "development comparison against partial manual labels; not held-out semantic accuracy".into()),
        ("matching", "maximum-cardinality one-to-one after expanding grouped counts; same card and kind, intervals overlap within 0.3s; wide brackets are not point-time validation".into()),
        ("truth", truth_path.into()),
        ("all_actions", metric(&all_truth, &all_predictions, None)),
        ("troops", metric(&all_truth, &all_predictions, Some("troop"))),
        ("spells", metric(&all_truth, &all_predictions, Some("spell"))),
        ("siege", metric(&all_truth, &all_predictions, Some("siege"))),
        ("hero_deploy", metric(&all_truth, &all_predictions, Some("hero_deploy"))),
        ("hero_ability", metric(&all_truth, &all_predictions, Some("hero_ability"))),
        ("attacks", Value::Array(attacks)),
    ]);
    fs::write(Path::new(option(args, "--out")?), result.encode() + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(lo: f64, hi: f64) -> Label {
        Label {
            card: "Archer".to_owned(),
            kind: "troop".to_owned(),
            lo,
            hi,
        }
    }

    #[test]
    fn synthetic_matching_is_one_to_one_and_wide_labels_cannot_certify_timing() {
        let truth = vec![label(0.0, 0.1), label(0.0, 1.0)];
        let predictions = vec![label(0.0, 0.1), label(0.0, 0.1), label(0.0, 0.1)];
        let result = metric(&truth, &predictions, None);
        assert_eq!(result.get("matched").number(), Some(2.0));
        assert_eq!(result.get("time_error_samples").number(), Some(1.0));
        assert_eq!(result.get("precision").number(), Some(2.0 / 3.0));
    }
}
