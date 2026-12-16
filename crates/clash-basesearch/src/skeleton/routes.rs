//! Design in canonical coordinates. A north approach leads to a protected
//! Town Hall and an east approach to a second damage zone. D4 moves both
//! the defenses and the intended entries together.
use super::{d4_tile, BaseGenome, RectRoomDef as Room, Rng64, RoomRole, WALL_BUDGET_TH17};

#[derive(Clone, Copy)]
pub(crate) struct Anchor {
    pub key: &'static str,
    pub x: i32,
    pub y: i32,
    pub size: i32,
}

impl Anchor {
    pub fn position(self, g: &BaseGenome) -> (i32, i32) {
        let (x, y) = d4_tile(self.x, self.y, g.rotation, g.mirror_x);
        let (u, v) = d4_tile(
            self.x + self.size - 1,
            self.y + self.size - 1,
            g.rotation,
            g.mirror_x,
        );
        (x.min(u) + g.shift_x, y.min(v) + g.shift_y)
    }
    fn inside(self, r: &Room) -> bool {
        r.contains_interior(self.x, self.y)
            && r.contains_interior(self.x + self.size - 1, self.y + self.size - 1)
    }
}

// A shallow, a deep and a diagonal Town Hall approach. The two pairs of
// ADs are staggered across the approaches, offset from the core objectives.
pub(crate) fn anchors(g: &BaseGenome) -> [Anchor; 9] {
    let salt = g.partition_salt.unwrap_or_default();
    let (x, y, u, v) = match salt % 3 {
        0 => (14, 16, 27, 25),
        1 => (15, 23, 26, 16),
        _ => (16, 18, 28, 22),
    };
    let dx = i32::from((salt >> 3) % 3) - 1;
    let dy = i32::from((salt >> 5) % 3) - 1;
    let a = |key, x, y, size| Anchor { key, x, y, size };
    [
        a("th", x, y, 4),
        a("cc", 21, 21, 3),
        a("mono", u, v, 3),
        // Avoid placing two ADs on the same diameter. A center-directed
        // dash sees four different bearings even after folding by 180 deg.
        // The audit checks the actual lanes after shift and rotation.
        a("ad", 9 + dx, 15 - dy.max(0), 3),
        a("ad", 32 + dy, 15 + dx, 3),
        a("ad", 15 - dy, 31 + dx, 3),
        a("ad", 25 - dx, 31 - dy, 3),
        a("st", x - 2, y + 2, 2),
        a("st", u + 3, v - 1, 2),
    ]
}

/// Discrete constrained partitioning. Enumerate every legal full cut of
/// every remaining room. Reserve the entire footprint of each anchor,
/// prefer separating objectives, then stagger the remaining dividers.
pub(super) fn solve(g: &BaseGenome) -> Vec<Room> {
    let pins = anchors(g);
    let mut rng = Rng64::new(u64::from(g.divider_mask));
    let (w, h) = (31 + g.core_w_delta, 31 + g.core_h_delta);
    let (x, y) = ((44 - w) / 2, (44 - h) / 2);
    // Stop exterior Queen access at y=10. A long open room pointing at
    // the Town Hall would defeat the required five-tile standoff.
    let mut rooms = vec![
        Room::new(RoomRole::OuterWing, x, y, x + w - 1, 10),
        Room::new(RoomRole::HeavyFlank, x, 12, x + w - 1, y + h - 1),
    ];
    let mut budget = WALL_BUDGET_TH17 as i32 - 2 * (w + h) - 4 - w;
    loop {
        let mut best = None;
        for (i, r) in rooms.iter().enumerate() {
            for vertical in [true, false] {
                let (lo, hi, cost) = if vertical {
                    (r.x0, r.x1, r.y1 - r.y0 + 1)
                } else {
                    (r.y0, r.y1, r.x1 - r.x0 + 1)
                };
                if cost > budget {
                    continue;
                }
                for cut in lo + 5..=hi - 5 {
                    let mut left = r.clone();
                    let mut right = r.clone();
                    if vertical {
                        left.x1 = cut - 1;
                        right.x0 = cut + 1;
                    } else {
                        left.y1 = cut - 1;
                        right.y0 = cut + 1;
                    }
                    let mut n = [0, 0];
                    let mut core = [0, 0];
                    let mut legal = true;
                    for (j, p) in pins.iter().enumerate().filter(|(_, p)| p.inside(r)) {
                        let side = if p.inside(&left) {
                            0
                        } else if p.inside(&right) {
                            1
                        } else {
                            legal = false;
                            break;
                        };
                        n[side] += 1;
                        if j < 3 {
                            core[side] += 1;
                        }
                    }
                    if !legal {
                        continue;
                    }
                    let split = core[0] * core[1] * 1000 + n[0] * n[1] * 15;
                    let balance = (hi + lo - 2 * cut).abs();
                    let score = split + (hi - lo) * 6 + cost - 3 * balance + rng.range_i32(0, 36);
                    if best.as_ref().is_none_or(|(s, _, _, _, _)| score > *s) {
                        best = Some((score, i, left, right, cost));
                    }
                }
            }
        }
        let Some((_, i, left, right, cost)) = best else {
            break;
        };
        rooms[i] = left;
        rooms.push(right);
        budget -= cost;
    }
    for r in &mut rooms {
        r.role = if pins[0].inside(r) {
            RoomRole::TownHall
        } else if pins[1].inside(r) {
            RoomRole::CentralCc
        } else if pins[2].inside(r) {
            RoomRole::Killbox
        } else if r.x0 == x || r.x1 == x + w - 1 || r.y0 == y || r.y1 == y + h - 1 {
            RoomRole::OuterWing
        } else {
            RoomRole::HeavyFlank
        };
    }
    rooms
}

/// Assign a stable bit to each perimeter room before applying any edits.
/// Width changes and toggles therefore cannot consume partition randomness.
pub(super) fn open_gates(rooms: &mut [Room], g: &BaseGenome) {
    let (w, h) = (31 + g.core_w_delta, 31 + g.core_h_delta);
    let (x, y) = ((44 - w) / 2, (44 - h) / 2);
    let pins = anchors(g);
    let mut chosen = Vec::new();
    for (bit, (side, aim)) in [
        (0, pins[0].x + 2),
        (1, pins[2].y + 1),
        (2, 24),
        (3, 18),
        (0, 30),
    ]
    .into_iter()
    .enumerate()
    {
        let candidate = rooms
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                // Keep the opened room itself outside the standoff radius.
                let safe = !g.routes
                    || pins
                        .iter()
                        .filter(|a| matches!(a.key, "th" | "mono" | "st"))
                        .all(|p| {
                            let dx = (p.x - r.x1).max(r.x0 - p.x - p.size + 1).max(0);
                            let dy = (p.y - r.y1).max(r.y0 - p.y - p.size + 1).max(0);
                            dx * dx + dy * dy > 25
                        });
                safe && !chosen.contains(i)
                    && matches!(r.role, RoomRole::HeavyFlank | RoomRole::OuterWing)
                    && match side {
                        0 => r.y0 == y,
                        1 => r.x1 == x + w - 1,
                        2 => r.y1 == y + h - 1,
                        _ => r.x0 == x,
                    }
            })
            .min_by_key(|(_, r)| {
                let (a, b) = if side % 2 == 0 {
                    (r.x0, r.x1)
                } else {
                    (r.y0, r.y1)
                };
                (a + b - 2 * aim).abs()
            })
            .map(|(i, _)| i);
        if let Some(i) = candidate {
            chosen.push(i);
            if g.open_mouth_mask & (1 << bit) != 0 {
                let r = &mut rooms[i];
                let start = if side % 2 == 0 { r.x0 } else { r.y0 };
                r.open_mouth = Some((side, aim - start - 1, g.channel_width));
            }
        }
    }
}
