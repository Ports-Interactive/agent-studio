//! Layout of adjacent sent images. File bytes, decode timing and viewport
//! width cannot change the partition or displace a reader's scroll anchor.
use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct Aspect(f64);

impl Aspect {
    pub fn new(width: Option<u32>, height: Option<u32>) -> Self {
        let ratio = match (width, height) {
            (Some(w), Some(h)) if w != 0 && h != 0 => f64::from(w) / f64::from(h),
            _ => 4. / 3.,
        };
        // These are tile proportions only. Fit even extreme strips in full.
        Self(ratio.clamp(0.3, 4.))
    }

    pub fn ratio(self) -> f32 {
        self.0 as f32
    }
}

#[derive(Clone, Copy, Default)]
struct Split {
    cost: f64,
    start: usize,
}

const EPSILON: f64 = 1e-9;

fn score(best: &[Split], width: &[f64], start: usize, end: usize) -> f64 {
    best[start].cost + (4. / (width[end] - width[start]) - 1.).powi(2)
}

/// Match sent-files.ts's minimum squared row-height error, preferring an
/// earlier last break on ties. The few recent breaks with width < 6 are
/// tried directly. Beyond 6 the penalty (4 / w - 1)^2 is concave. A newer
/// break can beat an older one only until a single crossover, so store the
/// winning breaks with their first losing end. This avoids a quadratic scan
/// on long deliveries without discarding any feasible row length.
pub fn rows(images: &[Aspect]) -> Vec<Range<usize>> {
    let mut width = Vec::with_capacity(images.len() + 1);
    width.push(0.);
    for aspect in images {
        width.push(width.last().unwrap() + aspect.0);
    }
    let mut best = Vec::with_capacity(width.len());
    best.push(Split::default());
    let mut older = Vec::<(usize, usize)>::new();
    let mut recent = 0;
    for end in 1..width.len() {
        while older.last().is_some_and(|&(_, until)| until <= end) {
            older.pop();
        }
        while width[end] - width[recent] >= 6. {
            let start = recent;
            recent += 1;
            let mut until = width.len();
            while let Some(&(prior, limit)) = older.last() {
                let wins = |at| {
                    score(&best, &width, start, at) + EPSILON < score(&best, &width, prior, at)
                };
                if !wins(end) {
                    until = end;
                    break;
                }
                if wins(limit - 1) {
                    older.pop();
                    continue;
                }
                let mut low = end;
                until = limit - 1;
                while low + 1 < until {
                    let mid = low + (until - low) / 2;
                    if wins(mid) {
                        low = mid;
                    } else {
                        until = mid;
                    }
                }
                break;
            }
            if until > end {
                older.push((start, until));
            }
        }
        let mut choice = Split {
            cost: f64::INFINITY,
            start: 0,
        };
        for start in (recent..end)
            .rev()
            .chain(older.last().map(|&(start, _)| start))
        {
            let cost = score(&best, &width, start, end);
            if cost <= choice.cost + EPSILON {
                choice = Split { cost, start };
            }
        }
        best.push(choice);
    }
    let mut rows = vec![];
    let mut end = images.len();
    while end > 0 {
        let start = best[end].start;
        rows.push(start..end);
        end = start;
    }
    rows.reverse();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_original_gallery_examples() {
        let screens = |count| rows(&vec![Aspect::new(Some(1600), Some(1000)); count]);
        assert!(screens(0).is_empty());
        for n in 1..=3 {
            assert_eq!(screens(n), std::iter::once(0..n).collect::<Vec<_>>());
        }
        assert_eq!(screens(4), [0..2, 2..4]);
        assert_eq!(screens(5), [0..2, 2..5]);
        assert_eq!(screens(8), [0..2, 2..5, 5..8]);
        assert_eq!(
            rows(&[0.97, 2., 0.8, 1.].map(Aspect)),
            std::iter::once(0..4).collect::<Vec<_>>()
        );
        assert_eq!(
            rows(&[2.37, 1.5, 3.56, 3.56].map(Aspect)),
            [0..2, 2..3, 3..4]
        );
        assert_eq!(Aspect::new(Some(10), Some(10000)).ratio(), 0.3);
        assert_eq!(Aspect::new(Some(10000), Some(10)).ratio(), 4.);
        assert_eq!(Aspect::new(None, None).ratio(), 4. / 3.);
        assert_eq!(Aspect::new(Some(7), Some(0)).ratio(), 4. / 3.);
    }

    // Independent exhaustive reference from the 1.x renderer.
    fn reference(images: &[Aspect]) -> Vec<Range<usize>> {
        let mut best = vec![(0., 0)];
        for end in 1..=images.len() {
            let mut aspect = 0.;
            let mut choice = (f64::INFINITY, 0);
            for from in (0..end).rev() {
                aspect += images[from].0;
                let cost = best[from].0 + (4. / aspect - 1.).powi(2);
                if cost <= choice.0 + EPSILON {
                    choice = (cost, from);
                }
            }
            best.push(choice);
        }
        let mut rows = vec![];
        let mut end = images.len();
        while end > 0 {
            rows.push(best[end].1..end);
            end = best[end].1;
        }
        rows.reverse();
        rows
    }

    #[test]
    fn every_break_matches_the_exhaustive_splitter_on_mixed_rows_and_ties() {
        let mut seed = 0x3513u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 9
        };
        for count in 1..=220 {
            let mixed = (0..count)
                .map(|_| Aspect::new(Some(next()), Some(next())))
                .collect::<Vec<_>>();
            assert_eq!(rows(&mixed), reference(&mixed));
            let runs = (0..count)
                .map(|_| Aspect([0.3, 1.6, 4., 1., 2.][next() as usize % 5]))
                .collect::<Vec<_>>();
            assert_eq!(rows(&runs), reference(&runs));
        }
    }

    #[test]
    fn large_delivery_keeps_every_file_in_order() {
        let parts = rows(&vec![Aspect(1.); 100_003]);
        assert!(parts.into_iter().flatten().eq(0..100_003));
    }
}
