// entities.py:15-16,59-64: center distance and distance to a square hitbox.
#[inline]
pub fn dist(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = ax - bx;
    let dy = ay - by;
    (dx * dx + dy * dy).sqrt()
}

#[inline]
pub fn dist_sq(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy
}

#[inline]
pub fn within(ax: f64, ay: f64, bx: f64, by: f64, radius: f64) -> bool {
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy <= radius * radius
}

#[inline]
pub fn edge_distance(x: f64, y: f64, cx: f64, cy: f64, half_hit: f64) -> f64 {
    let dx = ((x - cx).abs() - half_hit).max(0.0);
    let dy = ((y - cy).abs() - half_hit).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

#[inline]
pub fn edge_distance_sq(x: f64, y: f64, cx: f64, cy: f64, half_hit: f64) -> f64 {
    let dx = ((x - cx).abs() - half_hit).max(0.0);
    let dy = ((y - cy).abs() - half_hit).max(0.0);
    dx * dx + dy * dy
}

// units.py:60-74: closed slabs; contact at either segment endpoint counts.
pub fn segment_entry(
    x: f64,
    y: f64,
    tx: f64,
    ty: f64,
    cx: f64,
    cy: f64,
    half_hit: f64,
) -> Option<f64> {
    let mut enter: f64 = 0.0;
    let mut leave: f64 = 1.0;
    for (start, end, center) in [(x, tx, cx), (y, ty, cy)] {
        let low = center - half_hit;
        let high = center + half_hit;
        let delta = end - start;
        if delta == 0.0 {
            if start < low || start > high {
                return None;
            }
            continue;
        }
        let first = (low - start) / delta;
        let last = (high - start) / delta;
        enter = enter.max(first.min(last));
        leave = leave.min(first.max(last));
    }
    if enter <= leave {
        Some(enter)
    } else {
        None
    }
}

// pathing.py:190-193 and battle.py:938-950 use Python's nearest-even rounding.
pub fn round_half_even(value: f64) -> f64 {
    value.round_ties_even()
}

#[inline]
pub fn round6(value: f64) -> f64 {
    if !value.is_finite() || value.abs() >= 17_179_869_184.0 {
        return value;
    }
    (value * 1_000_000.0).round_ties_even() / 1_000_000.0
}

/// Deterministic Euclidean norm using IEEE-754 multiply-add + sqrt (with safe
/// fallback for extreme magnitudes). Avoids CPython's 30-op software hypot.
#[inline]
pub fn py_hypot(a: f64, b: f64) -> f64 {
    let sum = a * a + b * b;
    if sum.is_finite() && (sum > 1e-290 || sum == 0.0) {
        sum.sqrt()
    } else {
        a.hypot(b)
    }
}

// Since python-frozen, maths is platform-identical by construction through
// detmath's fixed musl algorithms on every platform (see docs/GOLDEN.md).

/// math.cos
#[inline]
pub fn py_cos(x: f64) -> f64 {
    crate::detmath::cos(x)
}

/// math.sin
#[inline]
pub fn py_sin(x: f64) -> f64 {
    crate::detmath::sin(x)
}

/// math.atan2(y, x)
#[inline]
pub fn py_atan2(y: f64, x: f64) -> f64 {
    crate::detmath::atan2(y, x)
}

/// Deterministic power with fast paths for common squares and square roots.
#[inline]
pub fn py_pow(x: f64, y: f64) -> f64 {
    if y == 2.0 {
        x * x
    } else if y == 0.5 && x >= 0.0 {
        x.sqrt()
    } else {
        crate::detmath::pow(x, y)
    }
}
