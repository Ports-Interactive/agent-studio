//! The graph a canvas holds, as it is drawn: each card shaped once, and each connection's way worked
//! out as the graph, the look or a card's place changes, never for a frame. What is out of sight is
//! left out by where it lies.
use super::{
    routes::Route,
    shape::{PORT, Shape},
    view::Rect,
};
use crate::{
    look::Tokens,
    workflows::cards::{Card, Cards, Link},
};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{Pixels, SharedString, Window};
use std::{collections::HashMap, rc::Rc};

/// How far a card reaches out of itself, with its ports, their labels and its shadow.
const REACH: f64 = 48.0;

/// A card and its place in the graph.
#[derive(Clone)]
pub struct Placed {
    pub card: Rc<Card>,
    pub shape: Rc<Shape>,
    pub at: Position,
}

impl Placed {
    /// The room it takes, as the page measures it.
    pub fn rect(&self) -> Rect {
        self.shape.place(self.at)
    }

    /// Everything of it that shows.
    pub fn reach(&self) -> Rect {
        self.rect().grown(REACH)
    }

    /// The point `at` of the graph, from its corner.
    pub fn within(&self, at: Position) -> gpui_kit::Point<Pixels> {
        let (x, y) = (at.x - self.at.x, at.y - self.at.y);
        gpui_kit::point(gpui_kit::px(x as f32), gpui_kit::px(y as f32))
    }
}

/// The cards by how high they stand. Only those between the two ends of a connection can be in its way,
/// which are a few of hundreds: each is routed anew with every move of a card.
struct Rows {
    /// Each card's place among all, and its rectangle, the highest first.
    cards: Vec<(usize, Rect)>,
    tallest: f64,
}

impl Rows {
    fn new(rects: Vec<Rect>) -> Self {
        let tallest = rects.iter().map(|rect| rect.height).fold(0.0, f64::max);
        let mut cards: Vec<(usize, Rect)> = rects.into_iter().enumerate().collect();
        cards.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y));
        Self { cards, tallest }
    }

    /// All that reach between `top` and `bottom`, and perhaps a few that stand just above.
    fn between(&self, top: f64, bottom: f64) -> &[(usize, Rect)] {
        let place = |least: f64| self.cards.partition_point(|(_, rect)| rect.y < least);
        let (first, last) = (place(top - self.tallest), place(bottom));
        &self.cards[first.min(last)..last]
    }
}

/// A connection and its way.
#[derive(Clone)]
pub struct Wire {
    pub link: Link,
    pub route: Rc<Route>,
}

#[derive(Default)]
pub struct Scene {
    pub cards: Vec<Placed>,
    pub wires: Vec<Wire>,
    index: HashMap<SharedString, usize>,
    /// The look and the display's scale its cards were shaped for.
    shaped: Option<(Rc<Tokens>, f32)>,
}

impl Scene {
    /// Whether its cards were shaped for another look, or another scale of the display.
    pub fn is_stale(&self, look: &Rc<Tokens>, window: &Window) -> bool {
        let shaped = self.shaped.as_ref();
        shaped.is_none_or(|(shaped, scale)| {
            !Rc::ptr_eq(shaped, look) || *scale != window.scale_factor()
        })
    }

    pub fn is_of_another_scale(&self, window: &Window) -> bool {
        let shaped = self.shaped.as_ref();
        shaped.is_some_and(|(_, scale)| *scale != window.scale_factor())
    }

    /// Takes the graph `graph`, whose cards lie where it says, or where `moved` has them. Cards that
    /// did not change keep their shapes.
    pub fn take(
        &mut self,
        graph: &Cards,
        moved: &HashMap<SharedString, Position>,
        look: &Rc<Tokens>,
        window: &Window,
    ) {
        let same_look = !self.is_stale(look, window);
        self.shaped = Some((look.clone(), window.scale_factor()));
        let mut before: HashMap<SharedString, Placed> = std::mem::take(&mut self.cards)
            .into_iter()
            .map(|placed| (placed.card.id.clone(), placed))
            .collect();
        self.cards = graph
            .cards
            .iter()
            .map(|card| {
                let at = moved.get(&card.id).copied().unwrap_or(card.at);
                let known = before.remove(&card.id).filter(|_| same_look);
                match known.filter(|known| known.card.draws_as(card)) {
                    Some(known) => Placed {
                        card: Rc::new(card.clone()),
                        at,
                        ..known
                    },
                    None => Placed {
                        shape: Rc::new(Shape::new(card, look, window)),
                        card: Rc::new(card.clone()),
                        at,
                    },
                }
            })
            .collect();
        self.index = self
            .cards
            .iter()
            .enumerate()
            .map(|(at, placed)| (placed.card.id.clone(), at))
            .collect();
        self.route(&graph.links);
    }

    /// Works out the way of each of `links`.
    fn route(&mut self, links: &[Link]) {
        let rows = Rows::new(self.rects());
        let mut before: HashMap<SharedString, Rc<Route>> = std::mem::take(&mut self.wires)
            .into_iter()
            .map(|wire| (wire.link.id, wire.route))
            .collect();
        let wires = links.iter().filter_map(|link| {
            let (source, target) = (self.index.get(&link.source)?, self.index.get(&link.target)?);
            let card = &self.cards[*source];
            let (from, side) = card.shape.leaves(card.at, &link.port);
            let next = &self.cards[*target];
            let to = next.shape.enters(next.at);
            let between = rows.between(from.y, to.y).iter();
            let between = between.filter(|(at, _)| at != source && at != target);
            let between: Vec<Rect> = between.map(|(_, rect)| *rect).collect();
            let route = Route::new_between(from, side, to, &between);
            let known = before.remove(&link.id).filter(|known| **known == route);
            Some(Wire {
                link: link.clone(),
                route: known.unwrap_or_else(|| Rc::new(route)),
            })
        });
        self.wires = wires.collect();
    }

    /// Moves cards to other places in the graph, with their connections.
    pub fn place(&mut self, places: &[(SharedString, Position)]) {
        for (id, at) in places {
            if let Some(index) = self.index.get(id) {
                self.cards[*index].at = *at;
            }
        }
        let links: Vec<Link> = self.wires.iter().map(|wire| wire.link.clone()).collect();
        self.route(&links);
    }

    pub fn card(&self, id: &str) -> Option<&Placed> {
        self.index.get(id).map(|index| &self.cards[*index])
    }

    pub fn rects(&self) -> Vec<Rect> {
        self.cards.iter().map(Placed::rect).collect()
    }

    /// The card at `at`, the last one drawn there.
    pub fn card_at(&self, at: Position) -> Option<&Placed> {
        let mut cards = self.cards.iter().rev();
        cards.find(|placed| placed.rect().contains(at))
    }

    /// The connection within ten pixels of `at`, the last one drawn.
    pub fn wire_at(&self, at: Position) -> Option<&Wire> {
        const NEAR: f64 = 10.0;
        let mut wires = self.wires.iter().rev();
        wires.find(|wire| {
            wire.route.bounds.grown(NEAR).contains(at) && wire.route.distance(at) <= NEAR
        })
    }

    /// The port of a card at `at`: which of its exits, or its entrance.
    pub fn port_at(&self, at: Position) -> Option<(&Placed, Option<usize>)> {
        let half = PORT / 2.0;
        let near =
            |middle: Position| (middle.x - at.x).abs() <= half && (middle.y - at.y).abs() <= half;
        self.cards.iter().rev().find_map(|placed| {
            if !placed.reach().contains(at) {
                return None;
            }
            let exits = placed.shape.exits.iter();
            let exit = exits.enumerate().find(|(_, exit)| {
                near(Position {
                    x: placed.at.x + exit.at.x,
                    y: placed.at.y + exit.at.y,
                })
            });
            if let Some((index, _)) = exit {
                return Some((placed, Some(index)));
            }
            let enters = placed.card.input && near(placed.shape.entrance(placed.at));
            enters.then_some((placed, None))
        })
    }

    /// The nearest port within twenty pixels of `at` that a connection from the card `from` may end
    /// in, as the entrance of a card, or that is in its way.
    pub fn nearest_port(&self, at: Position, from: &str) -> Option<(&Placed, bool)> {
        const NEAR: f64 = 20.0;
        let mut nearest: Option<(f64, &Placed, bool)> = None;
        for placed in &self.cards {
            if !placed.rect().grown(NEAR + PORT).contains(at) {
                continue;
            }
            let entrance = placed.card.input;
            let entrance = entrance.then(|| (placed.shape.enters(placed.at), true));
            let exits = placed.shape.exits.iter().map(|exit| {
                let (middle, _) = placed.shape.leaves(placed.at, &exit.id);
                (middle, false)
            });
            let exits = exits.filter(|_| placed.card.id != from);
            for (port, enters) in entrance.into_iter().chain(exits) {
                let away = (port.x - at.x).hypot(port.y - at.y);
                let closer = nearest.is_none_or(|(known, _, _)| away < known);
                if away <= NEAR && closer {
                    nearest = Some((away, placed, enters));
                }
            }
        }
        nearest.map(|(_, placed, enters)| (placed, enters))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cards_between_two_heights_are_looked_at() {
        let card = |y: f64, height: f64| Rect::new(Position { x: 0.0, y }, 248.0, height);
        // The second is as tall as two rows.
        let rows = Rows::new(vec![
            card(480.0, 96.0),
            card(0.0, 256.0),
            card(320.0, 96.0),
            card(160.0, 96.0),
        ]);
        let between = |top: f64, bottom: f64| -> Vec<usize> {
            let cards = rows.between(top, bottom).iter();
            cards.map(|(at, _)| *at).collect()
        };
        assert_eq!(between(260.0, 320.0), [3], "the tallest one ended");
        assert_eq!(between(250.0, 330.0), [1, 3, 2]);
        assert!(between(1000.0, 1100.0).is_empty());
        assert!(between(100.0, 0.0).is_empty(), "a way back up");
    }
}
