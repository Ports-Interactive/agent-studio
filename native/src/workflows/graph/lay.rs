//! How a graph arranges itself: every step below the ones that lead to it, the first way out of one
//! straight down and the second to its side. What one has dragged stands as far from there as one has
//! put it.
use super::{Cards, Lies, Link};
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

/// Lays out `cards`, each as high as `high` says, on a page so `wide`.
pub fn lay_out(cards: &Cards, high: impl Fn(&str) -> f64, wide: f64) -> Laid {
    let mut laid = match cards.lies {
        Lies::Steps => steps(cards, &high),
        Lies::Goal => goal(cards, &high, wide),
    };
    for card in &cards.cards {
        if let Some(spot) = laid.at.get_mut(&card.id) {
            spot.h = high(&card.id);
            spot.x += card.away.0;
            spot.y += card.away.1;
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

fn steps(cards: &Cards, high: &dyn Fn(&str) -> f64) -> Laid {
    let links: Vec<&Link> = cards
        .links
        .iter()
        .filter(|link| cards.card(&link.source).is_some() && cards.card(&link.target).is_some())
        .collect();
    let leads = |id: &str, port: Option<&str>| -> Vec<&Link> {
        let own = links.iter().filter(|link| link.source == id);
        own.filter(|link| port.is_none_or(|port| link.port == port))
            .copied()
            .collect()
    };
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
            let ways = cards
                .card(id)
                .map(|card| card.ways.as_slice())
                .unwrap_or_default();
            ways.iter()
                .flat_map(|way| leads(id, Some(&way.port)))
                .collect()
        };
        let is_root = |id: &SharedString| !links.iter().any(|link| link.target == *id);
        let roots = cards.cards.iter().rev().filter(|card| is_root(&card.id));
        for root in roots.chain(&cards.cards).map(|card| &card.id) {
            if seen.contains_key(root) {
                continue;
            }
            seen.insert(root, Seen::On);
            let mut path = vec![(root, next(root).into_iter())];
            while let Some((id, more)) = path.last_mut() {
                let Some(link) = more.next() else {
                    seen.insert(id, Seen::Done);
                    order.insert(0, id);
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
    }
    let step = WIDE + ASIDE;
    let mut x: HashMap<&SharedString, f64> = HashMap::new();
    let mut row: HashMap<&SharedString, usize> = HashMap::new();
    let mut lone = 0.;
    for id in &order {
        let ins = links
            .iter()
            .filter(|link| link.target == **id && !laid.back.contains(&link.id));
        let ins: Vec<&&Link> = ins.collect();
        let above = ins.iter().filter_map(|link| row.get(&link.source));
        row.insert(id, above.map(|row| row + 1).max().unwrap_or_default());
        if ins.is_empty() {
            x.insert(id, lone * step);
            lone += 1.;
            continue;
        }
        let wants = ins.iter().filter_map(|link| {
            let twins = leads(&link.source, Some(&link.port));
            let own = twins.iter().position(|twin| twin.id == link.id)? as f64;
            let aside = if leaves_aside(cards, link) { step } else { 0. };
            let among = match twins.len() {
                1 => 0.,
                count => (own - (count - 1) as f64 / 2.) * step,
            };
            Some(x.get(&link.source)? + aside + among)
        });
        let wants: Vec<f64> = wants.collect();
        let low = wants.iter().copied().fold(f64::INFINITY, f64::min);
        let own = match wants.len() {
            0 => 0.,
            count if low < -1. && count > 1 => wants.iter().sum::<f64>() / count as f64,
            _ => low,
        };
        x.insert(id, own);
    }
    let last = row.values().copied().max().unwrap_or_default();
    let mut y = 0.;
    for at in 0..=last {
        let mut line: Vec<&SharedString> = Vec::new();
        line.extend(order.iter().filter(|id| row[**id] == at));
        line.sort_by(|a, b| x[*a].total_cmp(&x[*b]));
        let mut before: Option<f64> = None;
        for id in &line {
            let own = before.map_or(x[*id], |before| x[*id].max(before + step));
            x.insert(id, own);
            before = Some(own);
            let spot = Spot {
                x: own,
                y,
                w: WIDE,
                ..Spot::default()
            };
            laid.at.insert((*id).clone(), spot);
        }
        let highest = line.iter().map(|id| high(id)).fold(0., f64::max);
        y += highest + BELOW;
    }
    // The last step of what a loop does each time leads home to it.
    for card in cards
        .cards
        .iter()
        .filter(|card| card.ways.iter().any(|way| way.port == "each"))
    {
        let mut known: HashSet<&SharedString> = HashSet::new();
        let mut from: Vec<&SharedString> = leads(&card.id, Some("each"))
            .iter()
            .map(|link| &link.target)
            .collect();
        while let Some(id) = from.pop() {
            if *id == card.id || !known.insert(id) {
                continue;
            }
            let next = leads(id, None);
            if next.is_empty() {
                laid.home.push((id.clone(), card.id.clone()));
            }
            from.extend(next.iter().map(|link| &link.target));
        }
    }
    laid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::graph::{Card, Way};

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
        let laid = lay_out(&cards, |_| 100., 900.);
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
        let laid = lay_out(&cards, |_| 80., 900.);
        assert_eq!(laid.home, [("look".into(), "each".into())]);
        assert!(at(&laid, "look").0 > at(&laid, "after").0);
    }

    #[test]
    fn what_one_has_put_aside_stays_as_far_away() {
        let mut cards = Cards {
            cards: vec![card("start", &["out"]), card("next", &["out"])],
            links: vec![link("start", "out", "next")],
            lies: Lies::Steps,
        };
        cards.cards[1].away = (40., -8.);
        assert_eq!(at(&lay_out(&cards, |_| 100., 900.), "next"), (40., 146.));
        // One above that grows moves it all the same.
        let high = |id: &str| if id == "start" { 140. } else { 100. };
        assert_eq!(at(&lay_out(&cards, high, 900.), "next"), (40., 186.));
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
        let laid = lay_out(&cards, |_| 100., 900.);
        assert_eq!(at(&laid, "b"), (0., 314.));
        assert_eq!(at(&laid, "a").0, -196.);
        assert!(at(&laid, "d").1 > at(&laid, "a").1);
        assert!(laid.at[&SharedString::from("a")].first);
        // A narrower page has two beside each other.
        let laid = lay_out(&cards, |_| 100., 500.);
        assert_eq!(at(&laid, "a").0, -98.);
        assert!(at(&laid, "c").1 > at(&laid, "a").1);
    }
}
