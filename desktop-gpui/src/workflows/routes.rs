//! Graph edge routing and hit testing. Route in graph space, cache the
//! geometry and transform it once per visible edge while panning.
use super::layout::{Pos, Rect, pos};

const LEAD: f64 = 18.;
const GAP: f64 = 28.;
const MARGIN: f64 = 4.;

/// Sort by the top of each card and remember the furthest preceding bottom.
/// Adjacent steps only inspect the rows between them, even in long graphs.
pub(super) struct Obstacles {
    sorted: Vec<(usize, Rect)>,
    bottoms: Vec<f64>,
}
impl Obstacles {
    pub fn new(rects: &[Rect]) -> Self {
        let mut sorted: Vec<_> = rects.iter().copied().enumerate().collect();
        sorted.sort_by(|a, b| a.1.at.y.total_cmp(&b.1.at.y));
        let mut bottom = f64::NEG_INFINITY;
        let bottoms = sorted
            .iter()
            .map(|(_, b)| {
                bottom = bottom.max(b.bottom());
                bottom
            })
            .collect();
        Self { sorted, bottoms }
    }
    fn between(
        &self,
        from: f64,
        to: f64,
        source: usize,
        target: usize,
    ) -> impl Iterator<Item = Rect> + Clone {
        let first = self.bottoms.partition_point(|&v| v < from - MARGIN);
        let last = self.sorted.partition_point(|(_, b)| b.at.y <= to + MARGIN);
        self.sorted[first.min(last)..last]
            .iter()
            .filter_map(move |&(id, b)| {
                (id != source && id != target && b.bottom() >= from - MARGIN).then_some(b)
            })
    }
}

fn detour(from: Pos, to: Pos, cards: impl Iterator<Item = Rect> + Clone) -> Option<f64> {
    if to.y - from.y <= 2. * LEAD {
        return None;
    }
    let across = |x: f64, top: f64, bottom: f64, b: Rect| {
        b.at.x - MARGIN < x && x < b.right() + MARGIN && b.at.y < bottom && b.bottom() > top
    };
    let middle = (from.y + to.y) / 2.;
    let blocked = cards.clone().any(|b| {
        across(from.x, from.y, middle, b)
            || (b.at.y - MARGIN < middle
                && middle < b.bottom() + MARGIN
                && b.at.x < from.x.max(to.x)
                && b.right() > from.x.min(to.x))
            || across(to.x, middle, to.y, b)
    });
    if !blocked {
        return None;
    }
    let top = from.y + LEAD;
    let bottom = to.y - LEAD;
    let near = cards.filter(|b| b.at.y < bottom && b.bottom() > top);
    let mut left = from.x.min(to.x) - GAP;
    let mut right = from.x.max(to.x) + GAP;
    for b in near
        .clone()
        .filter(|&b| across(from.x, top, bottom, b) || across(to.x, top, bottom, b))
    {
        left = left.min(b.at.x - GAP);
        right = right.max(b.right() + GAP);
    }
    // Crossing a neighbouring column moves the lane past its outer edge.
    // Each move strictly increases the distance from the two endpoints.
    let mut by_right: Vec<_> = near.collect();
    by_right.sort_by(|a, b| b.right().total_cmp(&a.right()));
    for &b in &by_right {
        if across(left, top, bottom, b) {
            left = b.at.x - GAP;
        }
    }
    by_right.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
    for b in by_right {
        if across(right, top, bottom, b) {
            right = b.right() + GAP;
        }
    }
    let cost = |x: f64| (from.x - x).abs() + (to.x - x).abs();
    Some(if cost(left) <= cost(right) {
        left
    } else {
        right
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Segment {
    Line(Pos),
    Corner(Pos, Pos),
}

#[derive(Clone, Debug)]
pub(super) struct Route {
    pub start: Pos,
    pub segments: Vec<Segment>,
    pub bounds: Rect,
    pub anchor: Pos,
}

impl Route {
    pub fn between(
        from: Pos,
        to: Pos,
        side: bool,
        source: usize,
        target: usize,
        cards: &[Rect],
        obstacles: &Obstacles,
    ) -> Self {
        let top = from.y + LEAD;
        let bottom = to.y - LEAD;
        let mut points = vec![from];
        if side {
            let x = from.x + LEAD;
            if to.x >= x && to.y > from.y + LEAD {
                points.push(pos(to.x, from.y));
            } else {
                let x = if top >= bottom {
                    x.max(cards[target].right() + GAP)
                } else {
                    x
                };
                points.extend([pos(x, from.y), pos(x, bottom), pos(to.x, bottom)]);
            }
        } else if top >= bottom {
            // The return path goes around both cards, never through their labels.
            let left = cards[source].at.x.min(cards[target].at.x) - GAP;
            let right = cards[source].right().max(cards[target].right()) + GAP;
            let lane = if to.x < from.x { left } else { right };
            points.extend([
                pos(from.x, top),
                pos(lane, top),
                pos(lane, bottom),
                pos(to.x, bottom),
            ]);
        } else if let Some(lane) = detour(from, to, obstacles.between(from.y, to.y, source, target))
        {
            points.extend([
                pos(from.x, top),
                pos(lane, top),
                pos(lane, bottom),
                pos(to.x, bottom),
            ]);
        } else if from.x != to.x {
            let middle = (from.y + to.y) / 2.;
            points.extend([pos(from.x, middle), pos(to.x, middle)]);
        }
        points.push(to);
        Self::rounded(points, 8.)
    }

    pub fn guide(from: Pos, to: Pos, side: bool) -> Self {
        let middle = from.mix(to, 0.5);
        let bends = if side {
            [pos(middle.x, from.y), pos(middle.x, to.y)]
        } else {
            [pos(from.x, middle.y), pos(to.x, middle.y)]
        };
        Self::rounded(vec![from, bends[0], bends[1], to], 8.)
    }

    fn rounded(mut points: Vec<Pos>, radius: f64) -> Self {
        points.dedup();
        let start = points[0];
        let last = *points.last().unwrap();
        let bounds = points
            .iter()
            .fold(Rect::new(start, Pos::default()), |r, &p| {
                r.union(Rect::new(p, Pos::default()))
            });
        let anchor = if points.len() > 1 {
            let i = points.len() / 2;
            points[i - 1].mix(points[i], 0.5)
        } else {
            start
        };
        let mut segments = Vec::with_capacity(points.len() * 2);
        for triple in points.windows(3) {
            let (before, at, next) = (triple[0], triple[1], triple[2]);
            let into = (before - at).len();
            let out = (next - at).len();
            let r = radius.min(into / 2.).min(out / 2.);
            if r > 0. {
                segments.push(Segment::Line(at.mix(before, r / into)));
                segments.push(Segment::Corner(at, at.mix(next, r / out)));
            }
        }
        segments.push(Segment::Line(last));
        Self {
            start,
            segments,
            bounds,
            anchor,
        }
    }

    /// Iterate straight sections and short samples of each rounded corner.
    /// Used for moving dashes and pointer hit tests. The solid stroke keeps
    /// its original quadratic curves.
    pub fn walk(&self, mut visit: impl FnMut(Pos, Pos)) {
        let mut from = self.start;
        for &section in &self.segments {
            match section {
                Segment::Line(point) => {
                    visit(from, point);
                    from = point;
                }
                Segment::Corner(control, point) => {
                    let at = from;
                    for t in [0.25, 0.5, 0.75, 1.] {
                        let end = at.mix(control, t).mix(control.mix(point, t), t);
                        visit(from, end);
                        from = end;
                    }
                }
            }
        }
    }

    pub fn hit(&self, p: Pos, radius: f64) -> bool {
        if !self.bounds.pad(radius).covers(p) {
            return false;
        }
        let mut hit = false;
        self.walk(|a, b| {
            let d = b - a;
            let v = p - a;
            let len2 = d.x * d.x + d.y * d.y;
            let t = if len2 > 0. {
                ((v.x * d.x + v.y * d.y) / len2).clamp(0., 1.)
            } else {
                0.
            };
            hit |= (p - a.mix(b, t)).len() <= radius;
        });
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::{Obstacles, Rect, Route, Segment, detour, pos};

    #[test]
    fn skipped_rows_use_the_shortest_open_lane() {
        let from = pos(124., 96.);
        let to = pos(124., 480.);
        let card = |x, y| Rect::new(pos(x, y), pos(248., 96.));
        let mut boxes = vec![card(0., 0.), card(0., 160.), card(0., 320.), card(0., 480.)];
        let left = Route::between(from, to, false, 0, 3, &boxes, &Obstacles::new(&boxes));
        assert_eq!(left.bounds.at.x, -28.);
        assert!(left.hit(pos(-28., 288.), 3.));
        assert!(!left.hit(pos(124., 288.), 12.));
        boxes.push(card(-268., 160.));
        let right = Route::between(from, to, false, 0, 3, &boxes, &Obstacles::new(&boxes));
        assert_eq!(right.bounds.right(), 276.);
        assert!(right.hit(pos(276., 288.), 3.));
        assert_eq!(detour(from, to, std::iter::empty()), None);
        assert_eq!(detour(to, from, boxes.iter().copied()), None);
    }
    #[test]
    fn return_edges_error_ports_and_guides_remain_selectable() {
        let cards = [
            Rect::new(pos(0., 0.), pos(248., 96.)),
            Rect::new(pos(0., 160.), pos(248., 96.)),
        ];
        let index = Obstacles::new(&cards);
        let back = Route::between(pos(124., 256.), pos(124., 0.), false, 1, 0, &cards, &index);
        assert!(back.hit(pos(276., 120.), 10.));
        assert!(!back.hit(pos(124., 64.), 10.));
        let error = Route::between(pos(248., 48.), pos(124., 160.), true, 0, 1, &cards, &index);
        assert!(error.hit(pos(266., 100.), 3.));
        assert!(
            error
                .segments
                .iter()
                .any(|s| matches!(s, Segment::Corner(..)))
        );
        assert!(Route::guide(pos(10., 20.), pos(10., 20.), false).hit(pos(10., 20.), 1.));
    }
}
