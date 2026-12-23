//! The ways connections go (`WorkflowEdge.svelte`, `edgeDetour` in src/lib/workflow-layout.ts). Steps
//! flow downwards: a connection leaves its port, goes across halfway and down into what follows. One
//! that skips rows would run straight behind the steps between its ends and seem to join them: it
//! goes around them instead, in a lane beside them.
use super::view::Rect;
use agent_studio_core::workflows::model::Position;

/// Which side of a card a connection leaves from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Bottom,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Line(Position),
    /// A curve pulled towards its first point.
    Curve(Position, Position),
    /// One pulled towards both.
    Bend(Position, Position, Position),
}

impl Part {
    fn end(&self) -> Position {
        match *self {
            Self::Line(to) | Self::Curve(_, to) | Self::Bend(_, _, to) => to,
        }
    }
}

/// A connection's way over the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub start: Position,
    pub parts: Vec<Part>,
    pub bounds: Rect,
}

fn at(x: f64, y: f64) -> Position {
    Position { x, y }
}

fn distance(a: Position, b: Position) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn between(a: Position, b: Position, share: f64) -> Position {
    at(a.x + (b.x - a.x) * share, a.y + (b.y - a.y) * share)
}

impl Route {
    fn new(start: Position, parts: Vec<Part>) -> Self {
        let mut bounds = Rect::new(start, 0.0, 0.0);
        for part in &parts {
            let points = match *part {
                Part::Line(to) => vec![to],
                Part::Curve(a, to) => vec![a, to],
                Part::Bend(a, b, to) => vec![a, b, to],
            };
            for point in points {
                bounds = bounds.with(&Rect::new(point, 0.0, 0.0));
            }
        }
        Self {
            start,
            parts,
            bounds,
        }
    }

    /// Its points one after another, close enough together for its curves to look round.
    pub fn points(&self) -> Vec<Position> {
        /// How many pieces a curve is told in.
        const PIECES: u32 = 8;
        let mut points = vec![self.start];
        let mut from = self.start;
        for part in &self.parts {
            match *part {
                Part::Line(to) => points.push(to),
                Part::Curve(pull, to) => points.extend((1..=PIECES).map(|piece| {
                    let t = f64::from(piece) / f64::from(PIECES);
                    between(between(from, pull, t), between(pull, to, t), t)
                })),
                Part::Bend(a, b, to) => points.extend((1..=PIECES * 4).map(|piece| {
                    let t = f64::from(piece) / f64::from(PIECES * 4);
                    let middle = between(a, b, t);
                    let first = between(between(from, a, t), middle, t);
                    let last = between(middle, between(b, to, t), t);
                    between(first, last, t)
                })),
            }
            from = part.end();
        }
        points
    }

    /// How far the point `p` is from it.
    pub fn distance(&self, p: Position) -> f64 {
        let points = self.points();
        let nearest = points.windows(2).map(|ends| {
            let (a, b) = (ends[0], ends[1]);
            let length = distance(a, b);
            if length == 0.0 {
                return distance(a, p);
            }
            let along = (p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y);
            distance(
                between(a, b, (along / (length * length)).clamp(0.0, 1.0)),
                p,
            )
        });
        nearest.fold(f64::INFINITY, f64::min)
    }

    /// The way of a connection from `from`, which leaves a card at its `side`, to `to`, into a card's
    /// top, among the other cards `boxes`.
    pub fn new_between(from: Position, side: Side, to: Position, boxes: &[Rect]) -> Self {
        detour(from, side, to, boxes).unwrap_or_else(|| stepped(from, side, to))
    }

    /// The way of a connection being dragged, from the port at `from` to the pointer or, where it
    /// `enters` a card, the port it snaps to.
    pub fn dragged(from: Position, side: Side, to: Position, enters: bool) -> Self {
        // How far a curve's pull reaches (`getControlWithCurvature`).
        let pull = |towards: f64| {
            if towards >= 0.0 {
                0.5 * towards
            } else {
                0.25 * 25.0 * (-towards).sqrt()
            }
        };
        let (first, last) = match side {
            Side::Bottom => {
                let reach = pull(to.y - from.y);
                (at(from.x, from.y + reach), at(to.x, to.y - reach))
            }
            Side::Right => {
                let reach = pull(to.x - from.x);
                let last = match enters {
                    true => at(to.x, to.y - pull(to.y - from.y)),
                    false => at(to.x - reach, to.y),
                };
                (at(from.x + reach, from.y), last)
            }
        };
        Self::new(from, vec![Part::Bend(first, last, to)])
    }
}

/// A way of straight pieces through `points` with round corners.
fn rounded(points: &[Position], radius: f64) -> Route {
    let mut kept: Vec<Position> = Vec::with_capacity(points.len());
    for point in points {
        if kept.last() != Some(point) {
            kept.push(*point);
        }
    }
    let mut parts = Vec::new();
    for corner in kept.windows(3) {
        let (before, corner, after) = (corner[0], corner[1], corner[2]);
        let (into, out) = (distance(before, corner), distance(corner, after));
        let bend = radius.min(into / 2.0).min(out / 2.0);
        let straight = before.x == corner.x && corner.x == after.x
            || before.y == corner.y && corner.y == after.y;
        if straight {
            parts.push(Part::Line(corner));
            continue;
        }
        parts.push(Part::Line(between(corner, before, bend / into)));
        parts.push(Part::Curve(corner, between(corner, after, bend / out)));
    }
    let start = kept.first().copied().unwrap_or_default();
    parts.extend(kept.last().map(|last| Part::Line(*last)));
    Route::new(start, parts)
}

/// The usual way (`getSmoothStepPath`): out of the port, across halfway, and down into the card.
fn stepped(from: Position, side: Side, to: Position) -> Route {
    /// How far it goes straight before it turns.
    const LEAD: f64 = 20.0;
    const RADIUS: f64 = 5.0;
    let end = at(to.x, to.y - LEAD);
    let points = match side {
        Side::Bottom => {
            let start = at(from.x, from.y + LEAD);
            if start.y < end.y {
                let middle = (start.y + end.y) / 2.0;
                [start, at(start.x, middle), at(end.x, middle), end].to_vec()
            } else {
                // Back up to a step above, beside the two.
                let middle = (start.x + end.x) / 2.0;
                [start, at(middle, start.y), at(middle, end.y), end].to_vec()
            }
        }
        Side::Right => {
            let start = at(from.x + LEAD, from.y);
            let across = start.x < end.x && start.y <= end.y;
            let turn = match across {
                true => at(end.x, start.y),
                false => at(start.x, end.y),
            };
            [start, turn, end].to_vec()
        }
    };
    let mut way = vec![from];
    way.extend(points);
    way.push(to);
    rounded(&way, RADIUS)
}

/// The way around the steps that would hide a connection's usual one, or none where nothing is in
/// the way, for connections back up and for those that leave from a step's side.
fn detour(from: Position, side: Side, to: Position, boxes: &[Rect]) -> Option<Route> {
    const LEAD: f64 = 18.0;
    const GAP: f64 = 28.0;
    const RADIUS: f64 = 8.0;
    const MARGIN: f64 = 4.0;
    if side != Side::Bottom || to.y - from.y <= 2.0 * LEAD {
        return None;
    }
    let down = |x: f64, y0: f64, y1: f64, card: &Rect| {
        card.x - MARGIN < x && x < card.right() + MARGIN && card.y < y1 && card.bottom() > y0
    };
    let across = |y: f64, x0: f64, x1: f64, card: &Rect| {
        card.y - MARGIN < y
            && y < card.bottom() + MARGIN
            && card.x < x0.max(x1)
            && card.right() > x0.min(x1)
    };
    let middle = (from.y + to.y) / 2.0;
    let blocked = boxes.iter().any(|card| {
        down(from.x, from.y, middle, card)
            || across(middle, from.x, to.x, card)
            || down(to.x, middle, to.y, card)
    });
    if !blocked {
        return None;
    }
    let (top, bottom) = (from.y + LEAD, to.y - LEAD);
    let near = || {
        boxes
            .iter()
            .filter(|card| card.y < bottom && card.bottom() > top)
    };
    // A lane on each side, moved out until no step stands in it.
    let lane = |left: bool| {
        let edge = |card: &Rect| if left { card.x } else { card.right() };
        let further = |a: f64, b: f64| if left { a.min(b) } else { a.max(b) };
        let gap = if left { -GAP } else { GAP };
        let hides = |card: &&Rect| down(from.x, top, bottom, card) || down(to.x, top, bottom, card);
        let ends = further(from.x, to.x);
        let mut x = near().filter(hides).map(edge).fold(ends, further) + gap;
        for _ in near() {
            let hit = near().filter(|card| down(x, top, bottom, card)).map(edge);
            let Some(edge) = hit.reduce(further) else {
                break;
            };
            x = edge + gap;
        }
        x
    };
    let (left, right) = (lane(true), lane(false));
    let cost = |x: f64| (from.x - x).abs() + (to.x - x).abs();
    let x = if cost(left) <= cost(right) {
        left
    } else {
        right
    };
    let way = [
        from,
        at(from.x, top),
        at(x, top),
        at(x, bottom),
        at(to.x, bottom),
        to,
    ];
    Some(rounded(&way, RADIUS))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f64 = 248.0;
    const HEIGHT: f64 = 96.0;

    fn card(x: f64, y: f64) -> Rect {
        Rect::new(at(x, y), WIDTH, HEIGHT)
    }

    #[test]
    fn a_connection_that_skips_rows_goes_around_the_steps_between() {
        let (from, to) = (at(124.0, HEIGHT), at(124.0, 480.0));
        let cards = [card(0.0, 160.0), card(0.0, 320.0)];
        let way = detour(from, Side::Bottom, to, &cards).expect("two steps are in its way");
        for point in way.points() {
            assert!(!cards.iter().any(|card| card.contains(point)), "{point:?}");
        }
        assert!(way.bounds.x < 0.0, "in a lane at their left");
        assert_eq!((way.start, way.parts.last()), (from, Some(&Part::Line(to))));
        // Nothing in the way, or a connection back up, keeps the usual one.
        assert_eq!(detour(from, Side::Bottom, to, &[]), None);
        assert_eq!(
            detour(at(124.0, 400.0), Side::Bottom, at(124.0, 0.0), &cards),
            None
        );
        assert_eq!(detour(from, Side::Right, to, &cards), None);
        // A lane another step stands in moves further out, or to the other side.
        let beside = card(-WIDTH - 20.0, 160.0);
        let taken = [cards[0], cards[1], beside];
        let way = detour(from, Side::Bottom, to, &taken).unwrap();
        assert!(
            way.points()
                .iter()
                .all(|point| point.x < beside.x || point.x > 0.0)
        );
    }

    #[test]
    fn the_usual_way_goes_across_halfway() {
        let way = stepped(at(124.0, 100.0), Side::Bottom, at(424.0, 200.0));
        let corners: Vec<Position> = way
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Curve(corner, _) => Some(*corner),
                _ => None,
            })
            .collect();
        assert_eq!(corners, [at(124.0, 150.0), at(424.0, 150.0)]);
        assert!(way.distance(at(274.0, 152.0)) - 2.0 < 1e-9);
        // Straight down it is one line.
        let straight = stepped(at(124.0, 100.0), Side::Bottom, at(124.0, 200.0));
        assert!(
            straight
                .parts
                .iter()
                .all(|part| matches!(part, Part::Line(_)))
        );
        assert_eq!(straight.bounds, Rect::new(at(124.0, 100.0), 0.0, 100.0));
    }

    #[test]
    fn a_way_back_up_goes_beside_the_two() {
        let way = stepped(at(124.0, 500.0), Side::Bottom, at(424.0, 100.0));
        assert_eq!((way.bounds.y, way.bounds.bottom()), (80.0, 520.0));
        assert!(way.points().iter().any(|point| point.x == 274.0));
    }

    #[test]
    fn a_failure_leaves_from_the_side() {
        // Down to a step at the right, and to one at the left.
        let right = stepped(at(252.0, 48.0), Side::Right, at(424.0, 200.0));
        assert_eq!(right.bounds, Rect::new(at(252.0, 48.0), 172.0, 152.0));
        let left = stepped(at(252.0, 48.0), Side::Right, at(100.0, 200.0));
        assert_eq!(left.bounds.right(), 272.0);
        let up = stepped(at(252.0, 248.0), Side::Right, at(424.0, 100.0));
        assert_eq!(up.bounds.y, 80.0);
    }

    #[test]
    fn a_dragged_connection_curves_to_the_pointer() {
        let way = Route::dragged(at(0.0, 0.0), Side::Bottom, at(100.0, 200.0), false);
        assert_eq!(
            way.parts,
            [Part::Bend(
                at(0.0, 100.0),
                at(100.0, 100.0),
                at(100.0, 200.0)
            )]
        );
        assert_eq!(way.points().last(), Some(&at(100.0, 200.0)));
        let up = Route::dragged(at(0.0, 0.0), Side::Bottom, at(0.0, -100.0), true);
        assert_eq!(up.bounds.bottom(), 62.5);
        // From a side it trails the pointer, and goes into a card from above.
        let end = |enters: bool| {
            let way = Route::dragged(at(0.0, 0.0), Side::Right, at(100.0, 200.0), enters);
            way.parts[0]
        };
        let to = at(100.0, 200.0);
        assert_eq!(end(false), Part::Bend(at(50.0, 0.0), at(50.0, 200.0), to));
        assert_eq!(end(true), Part::Bend(at(50.0, 0.0), at(100.0, 100.0), to));
    }
}
