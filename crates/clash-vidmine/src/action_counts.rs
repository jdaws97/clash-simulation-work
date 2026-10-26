//! Count evidence and confirmed decreases, without interpreting unreadable values as zero.

use crate::json::Value;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Count {
    pub value: u32,
    pub confidence: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Sample {
    pub t: f64,
    pub counts: Vec<Option<Count>>,
}

pub(crate) fn read(path: &Path) -> io::Result<Vec<Sample>> {
    let mut result = Vec::new();
    for (i, line) in BufReader::new(fs::File::open(path)?).lines().enumerate() {
        let value = Value::parse(&line?)
            .map_err(|e| io::Error::other(format!("{}:{}: {e}", path.display(), i + 1)))?;
        let t = value
            .get("video_t")
            .number()
            .ok_or_else(|| io::Error::other("reading without time"))?;
        if result.last().is_some_and(|last: &Sample| t <= last.t) {
            return Err(io::Error::other(
                "readings must have strictly increasing times",
            ));
        }
        let counts = value
            .get("slots")
            .array()
            .iter()
            .map(|c| {
                let n = c.get("value").number()?;
                let confidence = c.get("confidence").number()?;
                (n.fract() == 0.0 && (0.0..=99.0).contains(&n) && confidence >= 0.47).then_some(
                    Count {
                        value: n as u32,
                        confidence,
                    },
                )
            })
            .collect();
        result.push(Sample { t, counts });
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    pub t: f64,
    pub last_t: f64,
    pub value: u32,
    pub confidence: f64,
}

/// A value needs three sightings, at most one second apart, permitting OCR nulls.
/// An intervening conflicting sighting ends the run. It is not majority interpolation.
pub(crate) fn states(samples: &[Sample], slot: usize, start: f64, end: f64) -> Vec<State> {
    let mut runs = Vec::<(State, usize)>::new();
    for sample in samples.iter().filter(|s| s.t >= start && s.t <= end) {
        let Some(count) = sample.counts.get(slot).copied().flatten() else {
            continue;
        };
        if let Some((last, sightings)) = runs.last_mut() {
            if last.value == count.value && sample.t - last.last_t <= 1.0 + 1e-6 {
                last.last_t = sample.t;
                last.confidence = last.confidence.min(count.confidence);
                *sightings += 1;
                continue;
            }
        }
        runs.push((
            State {
                t: sample.t,
                last_t: sample.t,
                value: count.value,
                confidence: count.confidence,
            },
            1,
        ));
    }
    runs.into_iter()
        .filter(|(_, n)| *n >= 3)
        .map(|(s, _)| s)
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) struct Drop {
    pub earliest: f64,
    pub latest: f64,
    pub before: u32,
    pub after: u32,
    pub confidence: f64,
}

#[derive(Default)]
pub(crate) struct Track {
    pub initial: Option<u32>,
    pub remaining: Option<u32>,
    pub drops: Vec<Drop>,
    pub rebounds: usize,
    pub gaps: usize,
}

/// Conserved inventory within an identity-stable segment. Sustained rebounds invalidate
/// a proposed drop (often an OCR 6->1->6); the rebound never refills inventory.
pub(crate) fn detect(states: &[State], initial: Option<u32>, start: f64, end: f64) -> Track {
    let mut track = Track {
        initial,
        remaining: initial,
        ..Track::default()
    };
    let mut previous: Option<State> = None;
    for (i, state) in states.iter().copied().enumerate() {
        if state.t < start || state.t > end {
            continue;
        }
        if track.initial.is_none() {
            track.initial = Some(state.value);
            track.remaining = Some(state.value);
        }
        let remaining = track.remaining.unwrap();
        if state.value > remaining {
            track.rebounds += 1;
            continue;
        }
        let rebound = states[i + 1..]
            .iter()
            .take_while(|s| s.t <= state.last_t + 1.2)
            .any(|s| s.value > state.value);
        if rebound && state.value < remaining {
            track.rebounds += 1;
            continue;
        }
        if state.value < remaining {
            if let Some(old) = previous {
                let gap = state.t - old.last_t;
                if gap <= 12.0 {
                    track.drops.push(Drop {
                        earliest: old.last_t,
                        latest: state.t,
                        before: remaining,
                        after: state.value,
                        confidence: state.confidence.min(old.confidence),
                    });
                } else {
                    track.gaps += 1;
                }
            } else {
                // No observed pre-decrease plateau: consumption is left-censored.
                track.gaps += 1;
            }
            track.remaining = Some(state.value);
        }
        previous = Some(state);
    }
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plateau(t: f64, end: f64, n: u32) -> State {
        State {
            t,
            last_t: end,
            value: n,
            confidence: 0.9,
        }
    }

    #[test]
    fn synthetic_inventory_multidrop_gap_and_rebound() {
        let observations = [
            plateau(0.0, 2.0, 8),
            plateau(2.2, 3.0, 1),
            plateau(3.2, 4.0, 8),
            plateau(5.0, 7.0, 5),
            plateau(10.0, 11.0, 2),
            plateau(40.0, 41.0, 0),
        ];
        let track = detect(&observations, Some(8), 0.0, 45.0);
        assert_eq!(
            track
                .drops
                .iter()
                .map(|d| d.before - d.after)
                .collect::<Vec<_>>(),
            [3, 3]
        );
        assert_eq!(track.remaining, Some(0));
        assert_eq!(track.gaps, 1);
        assert_eq!(track.rebounds, 1);
    }

    #[test]
    fn synthetic_nulls_do_not_deploy_and_inventory_does_not_refill() {
        let observations = [
            plateau(0.0, 2.0, 2),
            plateau(3.0, 4.0, 1),
            plateau(7.0, 9.0, 4),
            plateau(10.0, 11.0, 0),
        ];
        let track = detect(&observations, Some(2), 0.0, 12.0);
        assert_eq!(
            track.drops.iter().map(|d| d.before - d.after).sum::<u32>(),
            2
        );
        assert_eq!(track.rebounds, 1);
        assert!(detect(&[], Some(2), 0.0, 12.0).drops.is_empty());
    }
}
