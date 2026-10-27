//! When each base building falls, from battle frames aligned to the base.
//!
//! Every sampled frame whose detections align with the stitched base gives,
//! for each base building in view, whether the detector still finds a
//! building there. A destroyed building turns to rubble, which the detector
//! does not report, so a building has fallen once it stays missing in every
//! later view. Buildings out of view or under the HUD give no evidence.

/// One building's evidence: (video time, detected) for each frame that had
/// it in view.
pub struct Track {
    pub key: String,
    pub x: i64,
    pub y: i64,
    pub seen: Vec<(f64, bool)>,
}

/// Fall time of a track: the midpoint between the last detection and the
/// first of the missing views after it, when at least `min_missing` views
/// follow and at most a fifth of them (detector noise on rubble or effects)
/// are detections. Returns (fall time, last detection, first missing view).
pub fn fall_time(track: &Track, min_missing: usize) -> Option<(f64, f64, f64)> {
    let seen = &track.seen;
    // Earliest split point k after a detection such that views k.. are
    // (almost) all missing.
    let mut best = None;
    for k in (1..seen.len()).rev() {
        if seen[k - 1].1 && !seen[k].1 {
            let after = &seen[k..];
            let hits = after.iter().filter(|s| s.1).count();
            if after.len() >= min_missing && hits * 5 <= after.len() {
                best = Some(k);
            }
        }
    }
    let k = best?;
    let (last, first) = (seen[k - 1].0, seen[k].0);
    Some(((last + first) / 2.0, last, first))
}
