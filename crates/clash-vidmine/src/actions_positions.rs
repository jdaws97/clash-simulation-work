//! Appearance proposals for dense events. Absolute tiles require an independently
//! reviewed camera/grid reference; absence of that evidence remains explicit.

use crate::action_icons::option;
use crate::actions::object;
use crate::camera::{Tracker, Transform};
use crate::json::Value;
use crate::{appearance, spatial, video};
use std::fs;
use std::io;
use std::path::Path;

pub fn command(args: &[String]) -> io::Result<()> {
    let video = Path::new(args.first().ok_or_else(|| {
        io::Error::other(
            "actions-positions VIDEO --in ACTIONS_JSON --out JSON [--attack N] [--truth JSON]",
        )
    })?);
    let input = Value::parse(&fs::read_to_string(option(args, "--in")?)?)?;
    let optional = |name: &str| {
        args.windows(2)
            .find(|pair| pair[0] == name)
            .map(|pair| pair[1].as_str())
    };
    let selected = optional("--attack")
        .map(|s| s.parse::<usize>().map_err(io::Error::other))
        .transpose()?;
    let mut attacks = Vec::new();
    for attack in input.get("attacks").array() {
        if selected.is_some_and(|n| attack.get("attack").number() != Some(n as f64)) {
            continue;
        }
        let mut events = Vec::new();
        for event in attack.get("actions").array() {
            let interval = event.get("video_interval").array();
            if interval.len() != 2 {
                return Err(io::Error::other("event missing video interval"));
            }
            let lo = interval[0]
                .number()
                .ok_or_else(|| io::Error::other("invalid interval"))?;
            let hi = interval[1]
                .number()
                .filter(|hi| *hi >= lo)
                .ok_or_else(|| io::Error::other("invalid interval"))?;
            let mut result = event.clone();
            result.set("accepted_position", false.into());
            result.set("tile", Value::Null);
            if hi - lo > 0.5 {
                result.set(
                    "position_status",
                    "interval too wide for an onset proposal".into(),
                );
                result.set("candidates", Value::Array(Vec::new()));
                events.push(result);
                continue;
            }
            let before_time = (lo - 0.10).max(0.0);
            let after_time = hi + 0.15;
            let before = video::frame(video, before_time)?;
            let after = video::frame(video, after_time)?;
            let factor = before.w as f64 / 640.0;
            let bottom = 469.0 / factor;
            let tracker = Tracker::new(&before, None, 469.0);
            let camera = tracker.estimate_pair(&after);
            let candidates = if camera.reliable {
                appearance::detect(
                    &spatial::resize(&before, 640),
                    &spatial::resize(&after, 640),
                    Transform::identity(),
                    camera.transform,
                    None,
                    bottom as usize,
                    event.get("kind").string() == Some("spell"),
                )
            } else {
                Vec::new()
            };
            result.set(
                "screen",
                candidates
                    .first()
                    .map(|candidate| {
                        Value::Array(vec![
                            (candidate.x * factor).into(),
                            (candidate.y * factor).into(),
                        ])
                    })
                    .unwrap_or(Value::Null),
            );
            result.set(
                "candidates",
                Value::Array(
                    candidates
                        .iter()
                        .map(|candidate| candidate.json(factor, None, None))
                        .collect(),
                ),
            );
            result.set("camera_pair", camera.json(after_time, factor));
            result.set(
                "burst",
                Value::Array(vec![before_time.into(), after_time.into()]),
            );
            result.set("position_status", "unverified appearance proposal; no independent absolute grid origin; screen coordinates only".into());
            events.push(result);
        }
        attacks.push(object(&[
            ("attack", attack.get("attack").clone()),
            ("actions", Value::Array(events)),
        ]));
    }
    let mut report = object(&[
        ("status", "proposals_only_not_accepted_deployments".into()),
        ("tile_coordinates_available", false.into()),
        ("attacks", Value::Array(attacks)),
    ]);
    if let Some(truth_path) = optional("--truth") {
        let truth = Value::parse(&fs::read_to_string(truth_path)?)?;
        report.set("evaluation", score(&report, &truth));
    }
    fs::write(option(args, "--out")?, report.encode() + "\n")
}

fn score(report: &Value, truth: &Value) -> Value {
    let mut errors = Vec::new();
    let mut missing = 0;
    let mut rows = Vec::new();
    for label in truth.get("positions").array() {
        let predicted = report
            .get("attacks")
            .array()
            .iter()
            .find(|attack| attack.get("attack") == label.get("attack"))
            .and_then(|attack| {
                attack
                    .get("actions")
                    .array()
                    .iter()
                    .filter(|event| event.get("card") == label.get("card"))
                    .filter(|event| {
                        label.get("count_before") == &Value::Null
                            || event.get("count_before") == label.get("count_before")
                    })
                    .filter_map(|event| {
                        Some((
                            event,
                            (event.get("video_t").number()? - label.get("video_t").number()?).abs(),
                        ))
                    })
                    .filter(|(_, delta)| *delta <= 0.3)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(event, _)| event)
            });
        let point = |value: &Value| {
            let values = value.get("screen").array();
            Some((values.first()?.number()?, values.get(1)?.number()?))
        };
        let error = predicted
            .and_then(point)
            .zip(point(label))
            .map(|(predicted, real)| (predicted.0 - real.0).hypot(predicted.1 - real.1));
        if let Some(error) = error {
            errors.push(error);
        } else {
            missing += 1;
        }
        rows.push(object(&[
            ("truth", label.clone()),
            (
                "first_proposal_error_pixels",
                error.map(Value::from).unwrap_or(Value::Null),
            ),
        ]));
    }
    errors.sort_by(f64::total_cmp);
    object(&[
        ("labels", (rows.len() as f64).into()),
        ("missing", (missing as f64).into()),
        ("measured", (errors.len() as f64).into()),
        ("median_first_proposal_error_pixels", crate::tempo_metrics::quantile(&errors, 0.5).map(Value::from).unwrap_or(Value::Null)),
        ("tile_error", Value::Null),
        ("method", "first ranked appearance candidate against manually marked screen birth locations; missing events remain in coverage denominator".into()),
        ("rows", Value::Array(rows)),
    ])
}
