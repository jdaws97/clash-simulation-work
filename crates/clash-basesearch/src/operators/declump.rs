//! Spreads a crowded defense: Super Bowler bounces and Root Rider chains pay
//! off where buildings sit within a tile of each other (human TH16 bases
//! average about 2 such neighbours per defense; generated cores twice that).
//! One of the three most crowded defenses moves up to 8 tiles, staying inside
//! the walls if it was inside (any walled room) or outside if it was outside, to the free spot with the fewest close neighbours.
use std::collections::VecDeque;

use crate::layout::model::{Layout, Tile};

use super::inapplicable;
use crate::spatial::size;
use crate::{Context, ProposalRng, Rejection};

/// Wall-only four-connected regions; 0 is everything reachable from the edge.
fn regions(layout: &Layout) -> Vec<usize> {
    let mut label = vec![usize::MAX; 1936];
    for w in &layout.walls {
        label[(w.position.1 * 44 + w.position.0) as usize] = usize::MAX - 1;
    }
    let mut next = 1;
    for start in 0..1936 {
        if label[start] != usize::MAX {
            continue;
        }
        let mut tiles = vec![start];
        let mut queue = VecDeque::from([start]);
        label[start] = next;
        let mut edge = false;
        while let Some(i) = queue.pop_front() {
            let (x, y) = ((i % 44) as i32, (i / 44) as i32);
            edge |= x == 0 || y == 0 || x == 43 || y == 43;
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if (0..44).contains(&nx) && (0..44).contains(&ny) {
                    let j = (ny * 44 + nx) as usize;
                    if label[j] == usize::MAX {
                        label[j] = next;
                        tiles.push(j);
                        queue.push_back(j);
                    }
                }
            }
        }
        let value = if edge { 0 } else { next };
        for i in tiles {
            label[i] = value;
        }
        next += 1;
    }
    label
}

/// Buildings whose footprint is within one tile (edge to edge) of (p, s).
fn crowd(feet: &[(Tile, i32)], skip: usize, p: Tile, s: i32) -> usize {
    feet.iter()
        .enumerate()
        .filter(|&(j, &((x, y), t))| {
            let gx = (x - (p.0 + s)).max(p.0 - (x + t)).max(0);
            let gy = (y - (p.1 + s)).max(p.1 - (y + t)).max(0);
            j != skip && gx.max(gy) <= 1
        })
        .count()
}

pub fn edit(context: &Context, draft: &mut Layout, rng: &mut ProposalRng) -> Result<(), Rejection> {
    let feet: Vec<(Tile, i32)> = draft
        .buildings
        .iter()
        .map(|b| Ok((b.position, size(context, &b.key, false)?)))
        .collect::<Result<_, Rejection>>()?;
    let mut crowded: Vec<(usize, usize)> = draft
        .buildings
        .iter()
        .enumerate()
        .filter(|(_, b)| b.key != "th" && crate::archive::is_defense(&b.key))
        .map(|(i, _)| (crowd(&feet, i, feet[i].0, feet[i].1), i))
        .collect();
    crowded.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    crowded.truncate(3);
    if crowded.is_empty() || crowded[0].0 == 0 {
        return Err(inapplicable("no crowded defense"));
    }
    let (before, index) = crowded[rng.index(crowded.len())];
    let ((x0, y0), s) = feet[index];
    let label = regions(draft);
    let home = label[((y0 + s / 2) * 44 + x0 + s / 2) as usize];
    let mut occupied = vec![false; 1936];
    for (j, &((x, y), t)) in feet.iter().enumerate() {
        if j == index {
            continue;
        }
        for dy in 0..t {
            for dx in 0..t {
                occupied[((y + dy) * 44 + x + dx) as usize] = true;
            }
        }
    }
    for w in &draft.walls {
        occupied[(w.position.1 * 44 + w.position.0) as usize] = true;
    }
    let mut best: Vec<Tile> = Vec::new();
    let mut fewest = before;
    for y in (y0 - 8).max(0)..=(y0 + 8).min(44 - s) {
        for x in (x0 - 8).max(0)..=(x0 + 8).min(44 - s) {
            let free =
                (0..s).all(|dy| (0..s).all(|dx| !occupied[((y + dy) * 44 + x + dx) as usize]));
            if !free || (label[((y + s / 2) * 44 + x + s / 2) as usize] == 0) != (home == 0) {
                continue;
            }
            let n = crowd(&feet, index, (x, y), s);
            if n < fewest {
                fewest = n;
                best.clear();
            }
            if n == fewest && n < before {
                best.push((x, y));
            }
        }
    }
    if best.is_empty() {
        return Err(inapplicable("no less crowded spot"));
    }
    draft.buildings[index].position = best[rng.index(best.len())];
    Ok(())
}
