//! The ways of the lines between the cards: straight down from the first way out of a step, around the
//! corner from the second, in a lane beside the cards back up to one above, and home to a loop.
use super::{
    Cards, Lies, Link,
    lay::{BELOW, LANE, Laid, Spot, leaves_aside},
};
use gpui_kit::SharedString;

/// How round the corners of a line are.
pub const ROUND: f64 = 11.;

/// How far apart two lines back up stand.
const BESIDE: f64 = 12.;

pub type Point = (f64, f64);

/// Which way the tip of a line looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tip {
    Down,
    Left,
    Right,
    /// It joins another line, which has the tip.
    None,
}

/// A line's corners, one after another, where a step is added on it, and its tip.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<Point>,
    pub plus: Point,
    pub tip: Tip,
}

/// The way of `link`, whose cards lie as `laid` has them.
pub fn route(cards: &Cards, link: &Link, laid: &Laid) -> Option<Route> {
    let (a, b) = (laid.at.get(&link.source)?, laid.at.get(&link.target)?);
    let side = leaves_aside(cards, link);
    let ways = cards.card(&link.source).map_or(1, |card| card.ways.len());
    let (middle, foot) = (a.middle(), a.foot());
    let above = b.y - BELOW / 2.;
    let down = |points: Vec<Point>, plus: Point| Route {
        points,
        plus,
        tip: Tip::Down,
    };
    if laid.back.contains(&link.id) {
        let (low, high) = (a.y.min(b.y), foot.max(b.foot()));
        let beside = laid
            .at
            .values()
            .filter(|spot| spot.y < high && spot.foot() > low);
        let beside = beside.map(Spot::right).fold(f64::MIN, f64::max);
        // Several stand beside one another.
        let back = cards.links.iter();
        let mut back = back.filter(|own| laid.back.contains(&own.id));
        let nth = back.position(|own| own.id == link.id).unwrap_or(0);
        let lane = beside + 26. + BESIDE * nth as f64;
        let to = b.middle();
        return Some(Route {
            points: vec![
                (a.right(), middle),
                (lane, middle),
                (lane, to),
                (b.right(), to),
            ],
            plus: (lane, (middle + to) / 2.),
            tip: Tip::Left,
        });
    }
    if side {
        let lane = laid.lanes.get(&link.id).copied();
        if lane.is_none() && b.x > a.right() + 8. && b.y > middle + 12. {
            let points = vec![(a.right(), middle), (b.x, middle), (b.x, b.y)];
            return Some(down(points, (b.x, (middle + b.y) / 2. + 4.)));
        }
        let lane = lane.unwrap_or_default().max(a.right() + LANE);
        let points = vec![
            (a.right(), middle),
            (lane, middle),
            (lane, above),
            (b.x, above),
            (b.x, b.y),
        ];
        return Some(down(points, (lane, (middle + above) / 2.)));
    }
    // Further rows of tasks are reached between the cards of those above.
    let hands_out = cards.lies == Lies::Goal
        && cards
            .cards
            .first()
            .is_some_and(|goal| goal.id != link.source);
    if hands_out && !b.first && a.w > b.w {
        let lane = b.x + if b.x < 0. { 1. } else { -1. } * (b.w / 2. + 12.);
        let top = foot + BELOW / 2.;
        let points = vec![
            (a.x, foot),
            (a.x, top),
            (lane, top),
            (lane, above + 6.),
            (b.x, above + 6.),
            (b.x, b.y),
        ];
        return Some(down(points, (lane, top)));
    }
    if (a.x - b.x).abs() < 2. {
        let low = if ways > 1 { 8. } else { 0. };
        return Some(down(
            vec![(a.x, foot), (b.x, b.y)],
            (a.x, (foot + b.y) / 2. + low),
        ));
    }
    let points = vec![(a.x, foot), (a.x, above), (b.x, above), (b.x, b.y)];
    Some(down(points, ((a.x + b.x) / 2., above)))
}

/// The ways home from the last steps of what each loop does each time, each with that step and its loop.
/// Those on one side of a loop come together on their way along it, which is drawn once.
pub fn homes(laid: &Laid) -> Vec<(SharedString, Route)> {
    let mut all = Vec::new();
    let mut loops: Vec<&SharedString> = laid.home.iter().map(|(_, to)| to).collect();
    loops.dedup();
    for to in loops {
        let Some(own) = laid.at.get(to) else { continue };
        let foot = own.foot() - 13.;
        let from = laid.home.iter().filter(|(_, of)| of == to);
        let from = from.filter_map(|(from, _)| Some((from, laid.at.get(from)?)));
        let lane = |spot: &Spot| spot.left() - 13.;
        let (mut left, mut right): (Vec<_>, Vec<_>) =
            from.partition(|(_, spot)| lane(spot) < own.left());
        // The nearest first, which the others join.
        left.sort_by(|a, b| b.1.x.total_cmp(&a.1.x));
        right.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        for (from, end, tip) in [
            (left, own.left(), Tip::Right),
            (right, own.right(), Tip::Left),
        ] {
            let (mut end, mut tip) = (end, tip);
            for (id, spot) in from {
                let (lane, middle) = (lane(spot), spot.middle());
                let points = vec![
                    (spot.left(), middle),
                    (lane, middle),
                    (lane, foot),
                    (end, foot),
                ];
                let route = Route {
                    points,
                    plus: (lane, middle),
                    tip,
                };
                all.push((id.clone(), route));
                (end, tip) = (lane, Tip::None);
            }
        }
    }
    all
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A corner of a line: where it begins to turn, the corner itself, and where it goes on.
pub type Bend = [Point; 3];

/// The straight pieces of a line and its corners, each rounded by as much as the pieces beside it have
/// room for.
pub fn pieces(points: &[Point]) -> (Vec<[Point; 2]>, Vec<Bend>) {
    let towards = |from: Point, to: Point, by: f64| {
        let long = distance(from, to).max(1e-9);
        let share = by / long;
        (
            from.0 + (to.0 - from.0) * share,
            from.1 + (to.1 - from.1) * share,
        )
    };
    let (mut straight, mut bends) = (Vec::new(), Vec::new());
    let mut from = points.first().copied().unwrap_or_default();
    for at in 1..points.len() {
        let to = points[at];
        let Some(next) = points.get(at + 1).copied() else {
            straight.push([from, to]);
            break;
        };
        let (into, out) = (distance(points[at - 1], to), distance(to, next));
        let begins = towards(to, points[at - 1], ROUND.min(into / 2.));
        let ends = towards(to, next, ROUND.min(out / 2.));
        straight.push([from, begins]);
        bends.push([begins, to, ends]);
        from = ends;
    }
    (straight, bends)
}

impl Route {
    /// How far the point `p` is from it.
    pub fn distance(&self, p: Point) -> f64 {
        let pieces = self.points.windows(2).map(|ends| {
            let (a, b) = (ends[0], ends[1]);
            let long = distance(a, b);
            if long == 0. {
                return distance(a, p);
            }
            let along = ((p.0 - a.0) * (b.0 - a.0) + (p.1 - a.1) * (b.1 - a.1)) / (long * long);
            let along = along.clamp(0., 1.);
            distance((a.0 + (b.0 - a.0) * along, a.1 + (b.1 - a.1) * along), p)
        });
        pieces.fold(f64::INFINITY, f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::graph::{Card, Way, lay::lay_out};

    fn cards() -> Cards {
        let card = |id: &'static str, ways: &[&'static str]| Card {
            id: id.into(),
            ways: ways
                .iter()
                .map(|port| Way {
                    port: (*port).into(),
                    name: "".into(),
                    took: None,
                })
                .collect(),
            ..Card::default()
        };
        let link = |source: &'static str, port: &'static str, target: &'static str| Link {
            id: format!("{source}-{target}").into(),
            source: source.into(),
            port: port.into(),
            target: target.into(),
            went: Default::default(),
        };
        Cards {
            cards: vec![
                card("check", &["out"]),
                card("passed", &["true", "false"]),
                card("mend", &["out"]),
            ],
            links: vec![
                link("check", "out", "passed"),
                link("passed", "false", "mend"),
                link("mend", "out", "check"),
            ],
            lies: Lies::Steps,
        }
    }

    #[test]
    fn a_line_goes_down_around_the_corner_and_back_up() {
        let cards = cards();
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        let of = |at: usize| route(&cards, &cards.links[at], &laid).unwrap();
        assert_eq!(of(0).points, [(0., 100.), (0., 154.)]);
        assert_eq!(of(0).plus, (0., 127.));
        assert_eq!(of(1).points, [(116., 204.), (292., 204.), (292., 308.)]);
        // Back up it goes in a lane beside every card on its way.
        assert_eq!(
            of(2).points,
            [(408., 358.), (434., 358.), (434., 50.), (116., 50.)]
        );
        assert_eq!(of(2).tip, Tip::Left);
        assert!(of(2).distance((434., 200.)) < 1e-9);
        assert!((of(2).distance((440., 200.)) - 6.).abs() < 1e-9);
    }

    #[test]
    fn ways_home_come_together() {
        let spot = |x: f64, y: f64| Spot {
            x,
            y,
            w: 200.,
            h: 100.,
            first: false,
        };
        let home = |id: &'static str| (SharedString::from(id), SharedString::from("loop"));
        let laid = Laid {
            at: [
                ("loop".into(), spot(0., 0.)),
                ("near".into(), spot(300., 300.)),
                ("far".into(), spot(600., 300.)),
                ("left".into(), spot(-300., 300.)),
            ]
            .into(),
            home: vec![home("far"), home("left"), home("near")],
            ..Laid::default()
        };
        let all = homes(&laid);
        let ends: Vec<_> = all
            .iter()
            .map(|(id, own)| (id.as_ref(), *own.points.last().unwrap(), own.tip))
            .collect();
        assert_eq!(
            ends,
            [
                ("left", (-100., 87.), Tip::Right),
                ("near", (100., 87.), Tip::Left),
                // It ends where the way of the nearer one begins.
                ("far", (187., 87.), Tip::None),
            ]
        );
    }

    #[test]
    fn corners_are_as_round_as_there_is_room() {
        let (straight, bends) = pieces(&[(0., 0.), (0., 100.), (8., 100.), (8., 200.)]);
        assert_eq!(straight[0], [(0., 0.), (0., 89.)]);
        assert_eq!(bends[0], [(0., 89.), (0., 100.), (4., 100.)]);
        assert_eq!(bends[1], [(4., 100.), (8., 100.), (8., 111.)]);
        assert_eq!(straight[2], [(8., 111.), (8., 200.)]);
    }
}
