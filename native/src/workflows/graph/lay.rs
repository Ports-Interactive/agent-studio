//! How a graph arranges itself: every step below the ones that lead to it, the first way out of one
//! straight down and the second to its side, each with room for all it leads to. What one has dragged stands
//! as far from there as one has put it.
use super::{Card, Cards, Lies, Link};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// How wide a card is, the room beside it and below it, and how wide a task's and the goal's are.
pub const WIDE: f64 = 232.;
const ASIDE: f64 = 60.;
pub const BELOW: f64 = 54.;
const TASK: f64 = 172.;
const GOAL: f64 = 380.;
/// The room between two tasks, and how wide a page has room for three of them side by side.
const APART: f64 = 24.;
const THREE: f64 = 640.;

/// Where a card lies: its middle, its top, and how large it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Of a task: it stands in the first row, right below who leads.
    pub first: bool,
}

impl Spot {
    pub fn left(&self) -> f64 {
        self.x - self.w / 2.
    }

    pub fn right(&self) -> f64 {
        self.x + self.w / 2.
    }

    pub fn foot(&self) -> f64 {
        self.y + self.h
    }

    pub fn middle(&self) -> f64 {
        self.y + self.h / 2.
    }

    pub fn holds(&self, x: f64, y: f64, more: f64) -> bool {
        (x - self.x).abs() < self.w / 2. + more && y > self.y - more && y < self.foot() + more
    }
}

/// The box around all of them: its left, its top, its right and its foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub foot: f64,
}

pub fn around<'a>(spots: impl Iterator<Item = &'a Spot>) -> Around {
    let all = spots.fold(None::<Around>, |all, spot| {
        let own = Around {
            left: spot.left(),
            top: spot.y,
            right: spot.right(),
            foot: spot.foot(),
        };
        Some(all.map_or(own, |all| Around {
            left: all.left.min(own.left),
            top: all.top.min(own.top),
            right: all.right.max(own.right),
            foot: all.foot.max(own.foot),
        }))
    });
    all.unwrap_or(Around {
        left: 0.,
        top: 0.,
        right: 1.,
        foot: 1.,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    pub at: HashMap<SharedString, Spot>,
    /// The lines that lead back up.
    pub back: HashSet<SharedString>,
    /// From the last steps of what a loop does each time, home to that.
    pub home: Vec<(SharedString, SharedString)>,
    /// Where the lines go down that leave at the side for a step further down.
    pub lanes: HashMap<SharedString, f64>,
}

/// How wide the card `at` of `cards` is.
pub fn width(cards: &Cards, at: usize) -> f64 {
    match (cards.lies, at) {
        (Lies::Steps, _) => WIDE,
        (Lies::Goal, 0) => GOAL,
        (Lies::Goal, 1) => WIDE,
        (Lies::Goal, _) => TASK,
    }
}

/// Whether the line `link` leaves its card at the side.
pub fn leaves_aside(cards: &Cards, link: &Link) -> bool {
    let card = cards.card(&link.source);
    card.is_some_and(|card| card.ways.len() > 1 && card.ways[0].port != link.port)
}

/// How near two cards come before they lie on one another.
const NEAR: f64 = 6.;

impl Laid {
    /// Whether the card `id` lies on another one that `counts`.
    pub fn is_on(&self, id: &str, counts: impl Fn(&str) -> bool) -> bool {
        let Some(own) = self.at.get(id) else {
            return false;
        };
        self.at.iter().any(|(other, spot)| {
            other != id
                && counts(other)
                && own.left() < spot.right() + NEAR
                && spot.left() < own.right() + NEAR
                && own.y < spot.foot() + NEAR
                && spot.y < own.foot() + NEAR
        })
    }
}

/// Lays out `cards`, each as high as `high` says, on a page so `wide`. One that was put aside where it
/// would lie on another stands in its own place, unless it is `held` now.
pub fn lay_out(
    cards: &Cards,
    high: impl Fn(&str) -> f64,
    wide: f64,
    held: impl Fn(&str) -> bool,
) -> Laid {
    let mut laid = match cards.lies {
        Lies::Steps => steps(cards, &high),
        Lies::Goal => goal(cards, &high, wide),
    };
    for (id, spot) in &mut laid.at {
        spot.h = high(id);
    }
    let own = |card: &&Card| card.away != (0., 0.) && laid.at.contains_key(&card.id);
    let mut aside: Vec<&Card> = cards.cards.iter().filter(own).collect();
    for card in &aside {
        if let Some(spot) = laid.at.get_mut(&card.id) {
            spot.x += card.away.0;
            spot.y += card.away.1;
        }
    }
    while let Some(at) = aside
        .iter()
        .position(|card| !held(&card.id) && laid.is_on(&card.id, |other| !held(other)))
    {
        let card = aside.remove(at);
        if let Some(spot) = laid.at.get_mut(&card.id) {
            spot.x -= card.away.0;
            spot.y -= card.away.1;
        }
    }
    laid
}

/// The goal, who leads below it, and the tasks in rows below that: those that follow others in rows
/// further down.
fn goal(cards: &Cards, high: &dyn Fn(&str) -> f64, wide: f64) -> Laid {
    let mut laid = Laid::default();
    let mut y = 0.;
    for (at, card) in cards.cards.iter().take(2).enumerate() {
        let spot = Spot {
            y,
            w: width(cards, at),
            ..Spot::default()
        };
        laid.at.insert(card.id.clone(), spot);
        y += high(&card.id) + BELOW;
    }
    let tasks: Vec<_> = cards.cards.iter().skip(2).collect();
    let known: HashSet<&SharedString> = tasks.iter().map(|card| &card.id).collect();
    // How many tasks each waits for, one after another.
    let mut depth: HashMap<&SharedString, usize> = tasks.iter().map(|card| (&card.id, 0)).collect();
    for _ in 0..tasks.len() {
        let mut moved = false;
        for link in cards
            .links
            .iter()
            .filter(|link| known.contains(&link.source))
        {
            let from = depth[&link.source] + 1;
            let Some(own) = depth.get_mut(&link.target) else {
                continue;
            };
            if *own < from && from < tasks.len() {
                *own = from;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let columns = if wide >= THREE { 3 } else { 2 };
    y += 6.;
    let mut first = true;
    let deepest = depth.values().copied().max().unwrap_or_default();
    for level in 0..=deepest {
        let own: Vec<_> = tasks
            .iter()
            .filter(|card| depth[&card.id] == level)
            .collect();
        for row in own.chunks(columns) {
            for (at, card) in row.iter().enumerate() {
                let spot = Spot {
                    x: (at as f64 - (row.len() - 1) as f64 / 2.) * (TASK + APART),
                    y,
                    w: TASK,
                    first,
                    h: 0.,
                };
                laid.at.insert(card.id.clone(), spot);
            }
            let highest = row.iter().map(|card| high(&card.id)).fold(0., f64::max);
            y += highest + BELOW - 12.;
            first = false;
        }
    }
    laid
}

/// How far apart a card and a line that passes it stay. Two lines may go the same way.
const PASSES: f64 = 20.;
/// How far beside its card the line of a way out at the side goes down (`routes::route`).
pub const LANE: f64 = 24.;

/// What stands in a row, from its left to its right.
#[derive(Clone, Copy, Debug)]
struct Taken {
    left: f64,
    right: f64,
    /// Not a card: a line on its way to a row further down.
    line: bool,
}

impl Taken {
    const CARD: Self = Self {
        left: -WIDE / 2.,
        right: WIDE / 2.,
        line: false,
    };

    fn line(x: f64) -> Self {
        Self {
            left: x,
            right: x,
            line: true,
        }
    }

    /// How far apart the two have to be, if at all.
    fn apart(&self, other: &Self) -> Option<f64> {
        match (self.line, other.line) {
            (false, false) => Some(ASIDE),
            (true, true) => None,
            _ => Some(PASSES),
        }
    }
}

/// A step with all that only it leads to, from that step's middle: what each row has, from the step's own
/// row on.
#[derive(Clone, Debug, Default)]
struct Shape {
    row: usize,
    rows: Vec<Vec<Taken>>,
}

impl Shape {
    fn new(row: usize) -> Self {
        Self {
            row,
            rows: Vec::new(),
        }
    }

    fn take(&mut self, row: usize, taken: Taken) {
        let at = row - self.row;
        if self.rows.len() <= at {
            self.rows.resize_with(at + 1, Vec::new);
        }
        self.rows[at].push(taken);
    }

    fn all(&self) -> impl Iterator<Item = (usize, &Taken)> {
        let (first, rows) = (self.row, self.rows.iter().enumerate());
        rows.flat_map(move |(at, row)| row.iter().map(move |taken| (first + at, taken)))
    }

    /// Has `other` stand in it, `by` to the right.
    fn holds(&mut self, other: &Self, by: f64) {
        for (row, taken) in other.all() {
            let taken = Taken {
                left: taken.left + by,
                right: taken.right + by,
                ..*taken
            };
            self.take(row, taken);
        }
    }

    /// Where `other` stands beside everything in it: as near to `wants` as that goes, and no further left
    /// than `least`.
    fn room(&self, other: &Self, wants: f64, least: f64) -> f64 {
        // From where to where it would stand too near to something.
        let mut near: Vec<(f64, f64)> = Vec::new();
        for (row, own) in other.all() {
            let beside = row.checked_sub(self.row).and_then(|at| self.rows.get(at));
            for taken in beside.into_iter().flatten() {
                let Some(apart) = own.apart(taken) else {
                    continue;
                };
                near.push((
                    taken.left - own.right - apart,
                    taken.right - own.left + apart,
                ));
            }
        }
        const TOUCH: f64 = 1e-6;
        let wants = wants.max(least);
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut right = wants;
        for (from, to) in &near {
            if *from + TOUCH < right && right + TOUCH < *to {
                right = *to;
            }
        }
        near.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut left = wants;
        for (from, to) in &near {
            if *from + TOUCH < left && left + TOUCH < *to {
                left = *from;
            }
        }
        match left >= least - TOUCH && wants - left < right - wants {
            true => left,
            false => right,
        }
    }
}

/// A line that leads further down, by its number and those of its steps and of the way out it leaves by.
#[derive(Clone, Copy, Debug)]
struct Goes {
    line: usize,
    from: usize,
    way: usize,
    to: usize,
}

/// Every step below all that lead to it, in a row. A step stands with all that only it leads to beside the
/// others so far that nothing of the two comes near: what the first way out of one leads to stands straight
/// below it, what the others do to the right of that, and what several ways lead to below the step they
/// parted at. So a lane stays straight however wide the one beside it is.
fn steps(cards: &Cards, high: &dyn Fn(&str) -> f64) -> Laid {
    let links: Vec<&Link> = cards
        .links
        .iter()
        .filter(|link| cards.card(&link.source).is_some() && cards.card(&link.target).is_some())
        .collect();
    let mut leads: HashMap<&SharedString, Vec<&Link>> = HashMap::new();
    for link in &links {
        leads.entry(&link.source).or_default().push(link);
    }
    let none = Vec::new();
    let leads = |id: &SharedString| leads.get(id).unwrap_or(&none);
    let mut laid = Laid::default();
    // A line that leads back up is found by walking down from the starts; it pushes nothing.
    let mut order: Vec<&SharedString> = Vec::new();
    {
        #[derive(PartialEq)]
        enum Seen {
            On,
            Done,
        }
        let mut seen: HashMap<&SharedString, Seen> = HashMap::new();
        let next = |id: &SharedString| -> Vec<&Link> {
            let card = cards.card(id);
            let ways = card.map(|card| card.ways.as_slice()).unwrap_or_default();
            let mut all = Vec::new();
            for way in ways {
                let own = leads(id).iter().filter(|link| link.port == way.port);
                all.extend(own.copied());
            }
            all
        };
        let entered: HashSet<&SharedString> = links.iter().map(|link| &link.target).collect();
        let roots = cards.cards.iter().rev();
        let roots = roots.filter(|card| !entered.contains(&card.id));
        for root in roots.chain(&cards.cards).map(|card| &card.id) {
            if seen.contains_key(root) {
                continue;
            }
            seen.insert(root, Seen::On);
            let mut path = vec![(root, next(root).into_iter())];
            while let Some((id, more)) = path.last_mut() {
                let Some(link) = more.next() else {
                    seen.insert(id, Seen::Done);
                    order.push(id);
                    path.pop();
                    continue;
                };
                match seen.get(&link.target) {
                    Some(Seen::On) => _ = laid.back.insert(link.id.clone()),
                    Some(Seen::Done) => {}
                    None => {
                        seen.insert(&link.target, Seen::On);
                        path.push((&link.target, next(&link.target).into_iter()));
                    }
                }
            }
        }
        order.reverse();
    }
    let number: HashMap<&SharedString, usize> =
        order.iter().enumerate().map(|(at, id)| (*id, at)).collect();
    let goes = links.iter().enumerate();
    let goes = goes.filter(|(_, link)| !laid.back.contains(&link.id));
    let goes: Vec<Goes> = goes
        .map(|(line, link)| {
            let ways = cards.card(&link.source).map(|card| card.ways.as_slice());
            let mut ways = ways.unwrap_or_default().iter();
            Goes {
                line,
                from: number[&link.source],
                way: ways.position(|way| way.port == link.port).unwrap_or(0),
                to: number[&link.target],
            }
        })
        .collect();
    let mut into: Vec<Vec<usize>> = vec![Vec::new(); order.len()];
    let mut out: Vec<Vec<Goes>> = vec![Vec::new(); order.len()];
    for own in &goes {
        into[own.to].push(own.from);
        out[own.from].push(*own);
    }
    // In their order every step comes after all that lead to it.
    let mut row = vec![0; order.len()];
    // The step every way to one comes through last, and how many of those there are above each.
    let mut below: Vec<Option<usize>> = vec![None; order.len()];
    let mut deep = vec![0; order.len()];
    for at in 0..order.len() {
        row[at] = into[at]
            .iter()
            .map(|from| row[*from] + 1)
            .max()
            .unwrap_or(0);
        let own = into[at]
            .iter()
            .map(|from| Some(*from))
            .reduce(|mut a, mut b| {
                while a != b {
                    let depth = |of: Option<usize>| of.map_or(0, |of| deep[of] + 1);
                    match depth(a) > depth(b) {
                        true => a = a.and_then(|a| below[a]),
                        false => b = b.and_then(|b| below[b]),
                    }
                }
                a
            });
        below[at] = own.flatten();
        deep[at] = below[at].map_or(0, |above| deep[above] + 1);
    }
    let step = WIDE + ASIDE;
    // How far each stands from the one it belongs below.
    let mut aside = vec![0.; order.len()];
    let mut shapes: Vec<Shape> = Vec::new();
    shapes.resize_with(order.len(), Shape::default);
    /// Several beside one another, from left to right, with where each of them stands.
    fn beside(all: &[usize], row: usize, step: f64, shapes: &[Shape]) -> (Shape, Vec<f64>) {
        let (mut group, mut places) = (Shape::new(row), Vec::<f64>::new());
        for own in all {
            let least = places.last().map_or(0., |last| last + step);
            let x = group.room(&shapes[*own], least, least);
            group.holds(&shapes[*own], x);
            places.push(x);
        }
        (group, places)
    }
    // What several ways lead to stands below the step those parted at, between them.
    let joins = |shape: &mut Shape, above: Option<usize>, aside: &mut [f64], shapes: &[Shape]| {
        let mut own: Vec<usize> = (0..order.len())
            .filter(|at| below[*at] == above && into[*at].len() > 1)
            .collect();
        own.sort_by_key(|at| (row[*at], *at));
        for at in own {
            let from = into[at].iter().map(|from| {
                let (mut x, mut on) = (0., Some(*from));
                while on != above {
                    let Some(own) = on else { break };
                    x += aside[own];
                    on = below[own];
                }
                x
            });
            let (low, high) = from.fold((f64::MAX, f64::MIN), |(low, high), x| {
                (low.min(x), high.max(x))
            });
            let x = shape.room(&shapes[at], 0_f64.clamp(low, high), f64::MIN);
            shape.holds(&shapes[at], x);
            aside[at] = x;
        }
    };
    let mut lanes: Vec<(usize, usize, f64)> = Vec::new();
    for at in (0..order.len()).rev() {
        let mut shape = Shape::new(row[at]);
        shape.take(row[at], Taken::CARD);
        for own in out[at].iter().filter(|own| own.way == 0) {
            for between in row[at] + 1..row[own.to] {
                shape.take(between, Taken::line(0.));
            }
        }
        let (mut last, mut reaches) = (0., 0_f64);
        let ways = out[at].iter().map(|own| own.way + 1).max().unwrap_or(0);
        for way in 0..ways {
            // A line at the side for a step further down goes in a lane free of what stands beside it.
            let far = out[at].iter().filter(|own| own.way == way && way > 0);
            for own in far.filter(|own| row[own.to] > row[at] + 1) {
                let mut line = Shape::new(row[at] + 1);
                for between in row[at] + 1..row[own.to] {
                    line.take(between, Taken::line(0.));
                }
                let beside = WIDE / 2. + LANE;
                let x = shape.room(&line, beside, beside);
                shape.holds(&line, x);
                lanes.push((at, own.line, x));
                reaches = reaches.max(x);
            }
            let own = out[at].iter().filter(|own| own.way == way);
            let own = own.filter(|own| into[own.to].len() == 1);
            let own: Vec<usize> = own.map(|own| own.to).collect();
            if own.is_empty() {
                continue;
            }
            let (group, places) = beside(&own, row[at] + 1, step, &shapes);
            let middle = (places[0] + places[places.len() - 1]) / 2.;
            let by = match way {
                0 => shape.room(&group, -middle, f64::MIN),
                _ => shape.room(&group, step - middle, last + step),
            };
            shape.holds(&group, by);
            for (at, x) in own.iter().zip(&places) {
                aside[*at] = x + by;
                last = x + by;
            }
            if way > 0 {
                reaches = reaches.max(last);
            }
        }
        if reaches > step + 1. {
            let line = Taken {
                left: WIDE / 2.,
                right: reaches,
                line: true,
            };
            shape.take(row[at], line);
        }
        joins(&mut shape, Some(at), &mut aside, &shapes);
        shapes[at] = shape;
    }
    let roots: Vec<usize> = (0..order.len()).filter(|at| into[*at].is_empty()).collect();
    let (mut whole, places) = beside(&roots, 0, step, &shapes);
    for (at, x) in roots.iter().zip(places) {
        aside[*at] = x;
    }
    joins(&mut whole, None, &mut aside, &shapes);
    let mut x = vec![0.; order.len()];
    for at in 0..order.len() {
        x[at] = aside[at] + below[at].map_or(0., |above| x[above]);
    }
    for (at, line, aside) in lanes {
        laid.lanes.insert(links[line].id.clone(), x[at] + aside);
    }
    let mut highest = vec![0_f64; row.iter().max().map_or(0, |last| last + 1)];
    for (at, id) in order.iter().enumerate() {
        highest[row[at]] = highest[row[at]].max(high(id));
    }
    let tops = highest.iter().scan(0., |y, high| {
        let own = *y;
        *y += high + BELOW;
        Some(own)
    });
    let tops: Vec<f64> = tops.collect();
    for (at, id) in order.iter().enumerate() {
        let spot = Spot {
            x: x[at],
            y: tops[row[at]],
            w: WIDE,
            ..Spot::default()
        };
        laid.at.insert((*id).clone(), spot);
    }
    // The last step of what a loop does each time leads home to it. What another loop in it does each time
    // leads home to that one, which goes on to this once it is through.
    let loops = |id: &str| {
        let card = cards.card(id);
        card.is_some_and(|card| card.ways.iter().any(|way| way.port == "each"))
    };
    for card in cards.cards.iter().filter(|card| loops(&card.id)) {
        let mut known: HashSet<&SharedString> = HashSet::new();
        let each = leads(&card.id).iter().filter(|link| link.port == "each");
        let mut from: Vec<&SharedString> = each.map(|link| &link.target).collect();
        while let Some(id) = from.pop() {
            if *id == card.id || !known.insert(id) {
                continue;
            }
            let within = loops(id);
            let next = leads(id)
                .iter()
                .filter(|link| !within || link.port != "each");
            let next: Vec<&SharedString> = next.map(|link| &link.target).collect();
            if next.is_empty() {
                laid.home.push((id.clone(), card.id.clone()));
            }
            from.extend(next);
        }
    }
    laid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::graph::Way;

    fn card(id: &'static str, ways: &[&'static str]) -> Card {
        let ways = ways.iter().map(|port| Way {
            port: (*port).into(),
            name: SharedString::default(),
            took: None,
        });
        Card {
            id: id.into(),
            ways: ways.collect(),
            ..Card::default()
        }
    }

    fn link(source: &'static str, port: &'static str, target: &'static str) -> Link {
        Link {
            id: format!("{source}-{target}").into(),
            source: source.into(),
            port: port.into(),
            target: target.into(),
            went: Default::default(),
        }
    }

    fn at(laid: &Laid, id: &'static str) -> (f64, f64) {
        let spot = laid.at[&SharedString::from(id)];
        (spot.x, spot.y)
    }

    #[test]
    fn the_first_way_goes_straight_down_and_the_second_to_the_side() {
        // The design's own sample: draft, check, passed? yes to ship it, no to mend it and back.
        let cards = Cards {
            cards: vec![
                card("start", &["out"]),
                card("check", &["out"]),
                card("passed", &["true", "false"]),
                card("mend", &["out"]),
                card("ship", &["approved", "rejected"]),
                card("open", &["out"]),
            ],
            links: vec![
                link("start", "out", "check"),
                link("check", "out", "passed"),
                link("passed", "true", "ship"),
                link("passed", "false", "mend"),
                link("mend", "out", "check"),
                link("ship", "approved", "open"),
            ],
            lies: Lies::Steps,
        };
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        assert_eq!(at(&laid, "start"), (0., 0.));
        assert_eq!(at(&laid, "check"), (0., 154.));
        assert_eq!(at(&laid, "passed"), (0., 308.));
        assert_eq!(at(&laid, "ship"), (0., 462.));
        assert_eq!(at(&laid, "mend"), (292., 462.));
        assert_eq!(at(&laid, "open"), (0., 616.));
        assert_eq!(laid.back, HashSet::from(["mend-check".into()]));
        assert!(laid.home.is_empty());
    }

    #[test]
    fn what_a_loop_does_each_time_leads_home() {
        let cards = Cards {
            cards: vec![
                card("each", &["done", "each"]),
                card("look", &["out"]),
                card("after", &[]),
            ],
            links: vec![link("each", "each", "look"), link("each", "done", "after")],
            lies: Lies::Steps,
        };
        let laid = lay_out(&cards, |_| 80., 900., |_| false);
        assert_eq!(laid.home, [("look".into(), "each".into())]);
        assert!(at(&laid, "look").0 > at(&laid, "after").0);
    }

    /// No two cards of `laid` lie on one another.
    fn apart(laid: &Laid) {
        for id in laid.at.keys() {
            assert!(!laid.is_on(id, |_| true), "{id} lies on another: {laid:#?}");
        }
    }

    #[test]
    fn a_lane_stays_straight_beside_a_wider_one() {
        // Two lanes, the first of which asks and mends beside what it goes on with.
        let cards = Cards {
            cards: vec![
                card("start", &["out"]),
                card("a", &["out"]),
                card("asks", &["true", "false"]),
                card("goes", &["out"]),
                card("mends", &["out"]),
                card("b", &["out"]),
                card("b2", &["out"]),
                card("b3", &["out"]),
                card("both", &["out"]),
                card("end", &[]),
            ],
            links: vec![
                link("start", "out", "a"),
                link("start", "out", "b"),
                link("a", "out", "asks"),
                link("asks", "true", "goes"),
                link("asks", "false", "mends"),
                link("goes", "out", "both"),
                link("mends", "out", "both"),
                link("b", "out", "b2"),
                link("b2", "out", "b3"),
                link("b3", "out", "both"),
                link("both", "out", "end"),
            ],
            lies: Lies::Steps,
        };
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        apart(&laid);
        let x = |id: &'static str| at(&laid, id).0;
        assert_eq!((x("a"), x("asks")), (x("goes"), x("goes")));
        assert_eq!(x("mends"), x("goes") + 292.);
        assert_eq!((x("b"), x("b2")), (x("b3"), x("b3")));
        // The second has room beside all of the first, and both come together below where they parted.
        assert_eq!(x("b"), x("mends") + 292.);
        assert_eq!((x("start"), x("both"), x("end")), (0., 0., 0.));
        assert_eq!(x("a"), -x("b"));
    }

    #[test]
    fn what_a_step_leads_to_at_its_side_has_room_beside_what_goes_on_below_it() {
        // A workflow of its owner's: two starts, a command that may fail, and what is told of either.
        let cards = Cards {
            cards: vec![
                card("morning", &["out"]),
                card("hand", &["out"]),
                card("tests", &["out", "error"]),
                card("passed", &["true", "false"]),
                card("nothing", &[]),
                card("tell", &["out"]),
                card("told", &[]),
                card("could", &["out"]),
                card("not", &[]),
            ],
            links: vec![
                link("morning", "out", "tests"),
                link("hand", "out", "tests"),
                link("tests", "out", "passed"),
                link("tests", "error", "could"),
                link("passed", "true", "nothing"),
                link("passed", "false", "tell"),
                link("tell", "out", "told"),
                link("could", "out", "not"),
            ],
            lies: Lies::Steps,
        };
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        apart(&laid);
        let x = |id: &'static str| at(&laid, id).0;
        assert_eq!((x("morning"), x("hand"), x("tests")), (0., 292., 0.));
        assert_eq!((x("passed"), x("nothing"), x("tell")), (0., 0., 292.));
        assert_eq!((x("could"), x("not")), (584., 584.));
    }

    #[test]
    fn a_line_past_several_rows_has_a_way_free_of_cards() {
        // It goes on straight down to the end past what the other lane does.
        let cards = Cards {
            cards: vec![
                card("asks", &["true", "false"]),
                card("one", &["out"]),
                card("two", &["out"]),
                card("end", &[]),
            ],
            links: vec![
                link("asks", "true", "end"),
                link("asks", "false", "one"),
                link("one", "out", "two"),
                link("two", "out", "end"),
            ],
            lies: Lies::Steps,
        };
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        assert_eq!((at(&laid, "asks").0, at(&laid, "end").0), (0., 0.));
        assert_eq!((at(&laid, "one").0, at(&laid, "two").0), (292., 292.));
    }

    /// Whatever leads where, no card lies on another, each stands below all that lead to it, and what goes
    /// on alone from the first way out of a step stands straight below that.
    #[test]
    fn no_graph_has_two_cards_on_one_another() {
        const IDS: [&str; 24] = [
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q",
            "r", "s", "t", "u", "v", "w", "x",
        ];
        let mut seed = 7_u64;
        let mut any = |below: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below.max(1)
        };
        for _ in 0..3000 {
            let count = 2 + any(IDS.len() - 1);
            let cards = IDS[..count].iter().map(|id| match any(3) {
                0 => card(id, &["true", "false"]),
                1 => card(id, &["out", "error"]),
                _ => card(id, &["out"]),
            });
            let cards: Vec<Card> = cards.collect();
            let mut links = Vec::new();
            for (to, target) in IDS.iter().enumerate().take(count).skip(1) {
                for _ in 0..1 + any(5) / 4 {
                    // Most follow a step just before them, a few lead back up.
                    let from = match any(12) {
                        0 => any(count),
                        1..=4 => any(to),
                        _ => to - 1 - any(3).min(to - 1),
                    };
                    let ways = &cards[from].ways;
                    let mut own = link(IDS[from], "", target);
                    own.port = ways[any(ways.len())].port.clone();
                    own.id = format!("{}-{}", own.id, links.len()).into();
                    links.push(own);
                }
            }
            let cards = Cards {
                cards,
                links,
                lies: Lies::Steps,
            };
            let high = |id: &str| 60. + (id.as_bytes()[0] % 7) as f64 * 25.;
            let laid = lay_out(&cards, high, 900., |_| false);
            assert_eq!(laid.at.len(), count);
            apart(&laid);
            for own in cards
                .links
                .iter()
                .filter(|own| !laid.back.contains(&own.id))
            {
                let (from, to) = (laid.at[&own.source], laid.at[&own.target]);
                assert!(
                    to.y >= from.foot() + BELOW - 1e-6,
                    "{} above what leads to it",
                    own.id
                );
                let source = cards.card(&own.source).unwrap();
                let first = source.ways[0].port == own.port;
                let alone = |own: &Link, by: fn(&Link) -> (&SharedString, &SharedString)| {
                    let all = cards
                        .links
                        .iter()
                        .filter(|other| !laid.back.contains(&other.id));
                    all.filter(|other| by(other) == by(own)).count() == 1
                };
                let into = cards
                    .links
                    .iter()
                    .filter(|other| other.target == own.target && !laid.back.contains(&other.id));
                if first && into.count() == 1 && alone(own, |link| (&link.source, &link.port)) {
                    assert_eq!(from.x, to.x, "{} goes straight down", own.id);
                }
            }
        }
    }

    #[test]
    fn what_was_put_on_another_card_stands_in_its_own_place() {
        let mut cards = Cards {
            cards: vec![card("start", &["out"]), card("next", &["out"])],
            links: vec![link("start", "out", "next")],
            lies: Lies::Steps,
        };
        cards.cards[1].away = (0., -100.);
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        assert_eq!(at(&laid, "next"), (0., 154.));
        // While one holds it there it goes along with the pointer.
        let laid = lay_out(&cards, |_| 100., 900., |id| id == "next");
        assert_eq!(at(&laid, "next"), (0., 54.));
        assert!(laid.is_on("next", |_| true) && !laid.is_on("next", |id| id != "start"));
    }

    #[test]
    fn a_loop_in_a_loop_leads_home_to_that_once_it_is_through() {
        let cards = Cards {
            cards: vec![
                card("rounds", &["done", "each"]),
                card("lane", &["done", "each"]),
                card("job", &["out"]),
            ],
            links: vec![link("rounds", "each", "lane"), link("lane", "each", "job")],
            lies: Lies::Steps,
        };
        let laid = lay_out(&cards, |_| 80., 900., |_| false);
        assert_eq!(
            laid.home,
            [
                ("lane".into(), "rounds".into()),
                ("job".into(), "lane".into())
            ]
        );
    }

    #[test]
    fn what_one_has_put_aside_stays_as_far_away() {
        let mut cards = Cards {
            cards: vec![card("start", &["out"]), card("next", &["out"])],
            links: vec![link("start", "out", "next")],
            lies: Lies::Steps,
        };
        cards.cards[1].away = (40., -8.);
        assert_eq!(
            at(&lay_out(&cards, |_| 100., 900., |_| false), "next"),
            (40., 146.)
        );
        // One above that grows moves it all the same.
        let high = |id: &str| if id == "start" { 140. } else { 100. };
        assert_eq!(
            at(&lay_out(&cards, high, 900., |_| false), "next"),
            (40., 186.)
        );
    }

    #[test]
    fn tasks_stand_in_rows_below_who_leads() {
        let cards = Cards {
            cards: vec![
                card("goal", &["out"]),
                card("lead", &["out"]),
                card("a", &["out"]),
                card("b", &["out"]),
                card("c", &["out"]),
                card("d", &["out"]),
            ],
            links: vec![
                link("goal", "out", "lead"),
                link("lead", "out", "a"),
                link("lead", "out", "b"),
                link("lead", "out", "c"),
                link("a", "out", "d"),
            ],
            lies: Lies::Goal,
        };
        let laid = lay_out(&cards, |_| 100., 900., |_| false);
        assert_eq!(at(&laid, "b"), (0., 314.));
        assert_eq!(at(&laid, "a").0, -196.);
        assert!(at(&laid, "d").1 > at(&laid, "a").1);
        assert!(laid.at[&SharedString::from("a")].first);
        // A narrower page has two beside each other.
        let laid = lay_out(&cards, |_| 100., 500., |_| false);
        assert_eq!(at(&laid, "a").0, -98.);
        assert!(at(&laid, "c").1 > at(&laid, "a").1);
    }
}
