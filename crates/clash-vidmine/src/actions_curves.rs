//! Direct countdown-bin HUD samples, retaining unreadable cells and audit misses.

use crate::action_icons::option;
use crate::actions::object;
use crate::icons;
use crate::json::Value;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

struct Sample {
    t: f64,
    clock: Option<f64>,
    pct: Option<f64>,
}

fn samples(path: &Path) -> io::Result<Vec<Sample>> {
    BufReader::new(fs::File::open(path)?)
        .lines()
        .map(|line| {
            let value = Value::parse(&line?)?;
            Ok(Sample {
                t: value
                    .get("video_t")
                    .number()
                    .ok_or_else(|| io::Error::other("HUD sample missing time"))?,
                clock: value.get("clock").number(),
                pct: value
                    .get("pct")
                    .number()
                    .filter(|n| (0.0..=100.0).contains(n)),
            })
        })
        .collect()
}

fn curve(samples: &[Sample], origin: f64) -> Vec<Value> {
    let mut result = Vec::new();
    let mut previous = 0.0;
    for elapsed in (0..=180).step_by(2) {
        let expected_clock = 180.0 - elapsed as f64;
        let reading = samples
            .windows(2)
            .filter(|pair| {
                pair[0].t >= origin - 0.1
                    && pair[0].clock == Some(expected_clock)
                    && pair[1].clock == Some(expected_clock)
                    && pair[1].t - pair[0].t <= 0.11
                && pair[0].pct.is_some()
                && pair[0].pct == pair[1].pct
                // The live HUD resets its timer to zero on an early triple.
                // That is a terminal result, not an observation at battle t=180.
                && !(expected_clock == 0.0 && pair[0].pct == Some(100.0))
            })
            .map(|pair| &pair[0])
            .next();
        let pct = reading.and_then(|s| s.pct).filter(|n| *n >= previous);
        if let Some(pct) = pct {
            previous = pct;
        }
        result.push(object(&[
            ("t", (elapsed as f64).into()),
            ("pct", pct.map(Value::from).unwrap_or(Value::Null)),
            (
                "video_t",
                reading.map(|s| s.t.into()).unwrap_or(Value::Null),
            ),
            ("countdown_quantization_seconds", 1.0.into()),
        ]));
    }
    result
}

pub fn command(args: &[String]) -> io::Result<()> {
    let input = Path::new(option(args, "--in")?);
    let truth_path = args
        .windows(2)
        .find(|pair| pair[0] == "--truth")
        .map(|pair| pair[1].as_str());
    let truth = truth_path
        .map(|p| Value::parse(&fs::read_to_string(p)?))
        .transpose()?;
    let mut attacks = Vec::new();
    let mut audit = Vec::new();
    let mut exact = 0;
    let mut readable = 0;
    let mut absolute_error = 0.0;
    for path in icons::attack_paths(input)? {
        let report = Value::parse(&fs::read_to_string(&path)?)?;
        let attack = report.get("attack");
        let index = attack
            .number()
            .ok_or_else(|| io::Error::other("attack without index"))? as usize;
        let origin = report
            .get("origin_video_t")
            .number()
            .ok_or_else(|| io::Error::other("curve requires a clock anchor"))?;
        let observations = samples(&input.join(format!("attack-{index:02}-samples.jsonl")))?;
        if let Some(truth) = &truth {
            for label in truth
                .get("hud")
                .array()
                .iter()
                .filter(|label| label.get("attack") == attack)
            {
                let t = label
                    .get("video_t")
                    .number()
                    .ok_or_else(|| io::Error::other("HUD truth without time"))?;
                let closest = observations
                    .iter()
                    .filter(|s| (s.t - t).abs() <= 0.060_001)
                    .min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()));
                let predicted = closest.and_then(|s| s.pct);
                let real = label
                    .get("pct")
                    .number()
                    .ok_or_else(|| io::Error::other("HUD truth without pct"))?;
                if let Some(predicted) = predicted {
                    readable += 1;
                    exact += usize::from(predicted == real);
                    absolute_error += (predicted - real).abs();
                }
                audit.push(object(&[
                    ("truth", label.clone()),
                    (
                        "predicted",
                        predicted.map(Value::from).unwrap_or(Value::Null),
                    ),
                ]));
            }
        }
        attacks.push(object(&[
            ("attack", attack.clone()),
            (
                "destruction_every_2s",
                Value::Array(curve(&observations, origin)),
            ),
            (
                "first_sustained_100pct_video_t",
                observations
                    .windows(3)
                    .find(|samples| {
                        samples[0].t >= origin
                            && samples.iter().all(|sample| sample.pct == Some(100.0))
                            && samples[2].t - samples[0].t <= 0.21
                    })
                    .map(|samples| samples[0].t.into())
                    .unwrap_or(Value::Null),
            ),
        ]));
    }
    let result = object(&[
        ("method", "first adjacent equal readable percentages within each displayed two-second countdown bin; decreasing OCR values and 100%-completion timer resets rejected; missing cells stay null; terminal 100% video time separate, no interpolation or invented tail".into()),
        ("point_time_accuracy_certified", false.into()),
        ("attacks", Value::Array(attacks)),
        ("audit", object(&[
            ("labels", (audit.len() as f64).into()),
            ("readable", (readable as f64).into()),
            ("exact", (exact as f64).into()),
            ("mean_absolute_error_readable_pct_points", if readable > 0 { (absolute_error/readable as f64).into() } else { Value::Null }),
            ("rows", Value::Array(audit)),
        ])),
    ]);
    fs::write(option(args, "--out")?, result.encode() + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_clock_bins_keep_missing_and_reject_decreases_without_filling_tail() {
        let samples = vec![
            Sample {
                t: 0.0,
                clock: Some(180.0),
                pct: Some(0.0),
            },
            Sample {
                t: 0.1,
                clock: Some(180.0),
                pct: Some(0.0),
            },
            Sample {
                t: 2.0,
                clock: Some(178.0),
                pct: Some(12.0),
            },
            Sample {
                t: 2.1,
                clock: Some(178.0),
                pct: Some(12.0),
            },
            Sample {
                t: 4.0,
                clock: Some(176.0),
                pct: Some(2.0),
            },
            Sample {
                t: 4.1,
                clock: Some(176.0),
                pct: Some(2.0),
            },
        ];
        let result = curve(&samples, 0.0);
        assert_eq!(result[0].get("pct").number(), Some(0.0));
        assert_eq!(result[1].get("pct").number(), Some(12.0));
        assert_eq!(result[2].get("pct"), &Value::Null);
        assert_eq!(result.last().unwrap().get("pct"), &Value::Null);
    }

    #[test]
    fn synthetic_early_triple_timer_reset_is_not_a_180_second_curve_point() {
        let samples = vec![
            Sample {
                t: 80.0,
                clock: Some(100.0),
                pct: Some(99.0),
            },
            Sample {
                t: 80.1,
                clock: Some(100.0),
                pct: Some(99.0),
            },
            Sample {
                t: 81.0,
                clock: Some(0.0),
                pct: Some(100.0),
            },
            Sample {
                t: 81.1,
                clock: Some(0.0),
                pct: Some(100.0),
            },
        ];
        let result = curve(&samples, 0.0);
        assert_eq!(result[40].get("pct").number(), Some(99.0));
        assert_eq!(result[90].get("pct"), &Value::Null);
    }
}
