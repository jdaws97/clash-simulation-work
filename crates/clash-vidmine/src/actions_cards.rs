//! Carry card geometry through dim badges, using bar translation only.
//! Identity and printed counts must still be read independently in every sample.

use crate::identity::{self, Levels};
use crate::image::{Image, Rect};

#[derive(Default)]
pub(crate) struct CardTracker {
    previous: Option<Image>,
    rectangles: Vec<Rect>,
}

impl CardTracker {
    fn error(before: &Image, after: &Image, rectangles: &[Rect], shift: isize) -> f64 {
        let mut errors = Vec::new();
        for rect in rectangles {
            let left = rect.x as isize + shift;
            if left < 0 || left + rect.w as isize > after.w as isize {
                continue;
            }
            let mut error = 0.0;
            for y in [40, 55, 70, 85] {
                for column in 1..=5 {
                    let dx = rect.w * column / 6;
                    let a = before.pixel(rect.x + dx, y);
                    let b = after.pixel(left as usize + dx, y);
                    error += (0..3)
                        .map(|c| (a[c] as f64 - b[c] as f64).abs())
                        .sum::<f64>()
                        / 765.0;
                }
            }
            errors.push(error / 20.0);
        }
        if errors.len() < 4 {
            return 1.0;
        }
        errors.sort_by(f64::total_cmp);
        let retained = (errors.len() * 7 / 10).max(1);
        errors[..retained].iter().sum::<f64>() / retained as f64
    }

    pub(crate) fn rectangles(&mut self, image: &Image, levels: &Levels) -> Vec<Rect> {
        let mut rectangles: Vec<_> = identity::frame_cards(image, levels)
            .into_iter()
            .map(|(rect, _)| rect)
            .collect();
        let bar = image.crop(Rect::new(0, 455, image.w, 121));
        if let Some(previous) = &self.previous {
            let mut best = (0, Self::error(previous, &bar, &self.rectangles, 0));
            if best.1 > 0.02 {
                for shift in (-900..=900).step_by(4) {
                    let error = Self::error(previous, &bar, &self.rectangles, shift);
                    if error < best.1 {
                        best = (shift, error);
                    }
                }
                let coarse = best.0;
                for shift in coarse - 4..=coarse + 4 {
                    let error = Self::error(previous, &bar, &self.rectangles, shift);
                    if error < best.1 {
                        best = (shift, error);
                    }
                }
            }
            if best.1 <= 0.08 {
                for old in &self.rectangles {
                    let left = old.x as isize + best.0;
                    if left < 0 || left + old.w as isize > image.w as isize {
                        continue;
                    }
                    let proposed = Rect::new(left as usize, old.y, old.w, old.h);
                    if !rectangles
                        .iter()
                        .any(|rect| rect.x.abs_diff(proposed.x) < 20)
                    {
                        rectangles.push(proposed);
                    }
                }
            }
        }
        rectangles.sort_by_key(|rect| rect.x);
        self.rectangles.clone_from(&rectangles);
        self.previous = Some(bar);
        rectangles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_bar_shift_has_lower_error_than_same_columns() {
        let mut before = Image::blank(1280, 121);
        let mut after = Image::blank(1280, 121);
        let rectangles: Vec<_> = (0..10)
            .map(|index| Rect::new(60 + index * 77, 473, 72, 90))
            .collect();
        for (index, rect) in rectangles.iter().enumerate() {
            for y in 0..121 {
                for x in rect.x..rect.x + rect.w {
                    let color = [
                        (index * 23) as u8,
                        ((x + y) * 3 % 255) as u8,
                        (index * 17 + 13) as u8,
                    ];
                    let source = (y * before.w + x) * 3;
                    before.data[source..source + 3].copy_from_slice(&color);
                    let target = (y * after.w + x + 100) * 3;
                    after.data[target..target + 3].copy_from_slice(&color);
                }
            }
        }
        assert_eq!(CardTracker::error(&before, &after, &rectangles, 100), 0.0);
        assert!(CardTracker::error(&before, &after, &rectangles, 0) > 0.03);
    }
}
