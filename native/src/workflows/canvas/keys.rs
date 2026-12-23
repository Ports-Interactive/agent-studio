//! What the keyboard does on a canvas, as @xyflow/svelte has it: Tab goes through the connections and
//! the cards with their buttons, Enter and Space choose what it is on, the arrows move the cards
//! chosen, Delete and Backspace delete them, and Escape lets go of them.
use super::{Canvas, Told};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{Context, KeyDownEvent, SharedString, Window};
use std::collections::HashSet;

/// How far an arrow moves a card, and with Shift.
const STEP: f64 = 5.0;
const LEAP: f64 = 20.0;

/// Where the keyboard is in the graph.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    Link(SharedString),
    Card(SharedString),
    /// A button of a card.
    Opener(SharedString, usize),
}

impl Canvas {
    fn stops(&self) -> Vec<Stop> {
        let links = self.scene.wires.iter();
        let links = links.map(|wire| Stop::Link(wire.link.id.clone()));
        let cards = self.scene.cards.iter().flat_map(|placed| {
            let id = &placed.card.id;
            let openers = 0..placed.shape.openers.len();
            let openers = openers.map(|index| Stop::Opener(id.clone(), index));
            std::iter::once(Stop::Card(id.clone())).chain(openers)
        });
        links.chain(cards).collect()
    }

    /// The keyboard came to the canvas, from what is before it or after.
    pub(super) fn enter(&mut self, back: bool, cx: &mut Context<Self>) {
        let stops = self.stops();
        let stop = if back { stops.last() } else { stops.first() };
        self.go(stop.cloned(), cx);
    }

    fn go(&mut self, stop: Option<Stop>, cx: &mut Context<Self>) {
        if let Some(Stop::Card(id) | Stop::Opener(id, _)) = &stop {
            let id = id.clone();
            self.reveal(&id, cx);
        }
        self.stop = stop;
        cx.notify();
    }

    /// Tab goes on to the next stop, or back; past the last the keyboard leaves the canvas.
    pub(super) fn next(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.stops();
        let at = self.stop.as_ref();
        let at = at.and_then(|stop| stops.iter().position(|known| known == stop));
        let next = match (at, back) {
            (Some(at), false) => stops.get(at + 1),
            (Some(at), true) => at.checked_sub(1).and_then(|at| stops.get(at)),
            (None, false) => stops.first(),
            (None, true) => None,
        };
        if let Some(next) = next {
            return self.go(Some(next.clone()), cx);
        }
        self.stop = None;
        cx.notify();
        if back {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
    }

    /// A key went down. Answers whether the canvas took it.
    pub(super) fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if held.control || held.alt || held.platform {
            return false;
        }
        let far = if held.shift { LEAP } else { STEP };
        match key {
            "enter" | "space" => return self.activate(cx),
            "escape" => {
                if self.chosen.is_empty() && self.chosen_links.is_empty() {
                    return false;
                }
                self.choose(None, cx);
            }
            "up" => return self.nudge((0.0, -far), "up", cx),
            "down" => return self.nudge((0.0, far), "down", cx),
            "left" => return self.nudge((-far, 0.0), "left", cx),
            "right" => return self.nudge((far, 0.0), "right", cx),
            "delete" | "backspace" => return self.delete(cx),
            _ => return false,
        }
        true
    }

    fn activate(&mut self, cx: &mut Context<Self>) -> bool {
        match self.stop.clone() {
            Some(Stop::Link(id)) => {
                self.chosen.clear();
                self.chosen_links = [id].into();
                cx.notify();
            }
            Some(Stop::Card(id)) => self.choose(Some(id), cx),
            Some(Stop::Opener(id, index)) => {
                let placed = self.scene.card(&id);
                let opener = placed.and_then(|placed| placed.shape.openers.get(index));
                if let Some(opener) = opener {
                    cx.emit(Told::Open(opener.opens.clone()));
                }
            }
            None => return false,
        }
        true
    }

    /// Moves the cards chosen, while the keyboard is on one of them.
    fn nudge(&mut self, by: (f64, f64), way: &str, cx: &mut Context<Self>) -> bool {
        let Some(Stop::Card(on)) = self.stop.clone() else {
            return false;
        };
        if !self.is_chosen(&on) {
            return false;
        }
        let cards = self.scene.cards.iter();
        let places = cards
            .filter(|placed| self.is_chosen(&placed.card.id))
            .map(|placed| {
                let at = Position {
                    x: placed.at.x + by.0,
                    y: placed.at.y + by.1,
                };
                (placed.card.id.clone(), at)
            });
        let places: Vec<(SharedString, Position)> = places.collect();
        if let Some((_, at)) = places.iter().find(|(id, _)| *id == on) {
            let (x, y) = (at.x.trunc(), at.y.trunc());
            let said = format!("Moved selected node {way}. New position, x: {x}, y: {y}");
            self.said = said.into();
        }
        self.scene.place(&places);
        self.moved.extend(places.iter().cloned());
        if self.shows.editable {
            cx.emit(Told::Moved(places));
        }
        cx.notify();
        true
    }

    /// Deletes what is chosen, with the connections of the cards that go. A workflow keeps at least
    /// one trigger.
    fn delete(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.shows.editable {
            return false;
        }
        let triggers = self.scene.cards.iter();
        let mut triggers = triggers.filter(|placed| placed.card.trigger).count();
        let mut cards = Vec::new();
        for placed in &self.scene.cards {
            if !self.is_chosen(&placed.card.id) {
                continue;
            }
            if placed.card.trigger {
                if triggers <= 1 {
                    continue;
                }
                triggers -= 1;
            }
            cards.push(placed.card.id.clone());
        }
        let gone: HashSet<&SharedString> = cards.iter().collect();
        let links = self.scene.wires.iter().map(|wire| &wire.link);
        let links = links.filter(|link| {
            self.chosen_links.contains(&link.id)
                || gone.contains(&link.source)
                || gone.contains(&link.target)
        });
        let links: Vec<SharedString> = links.map(|link| link.id.clone()).collect();
        if cards.is_empty() && links.is_empty() {
            return false;
        }
        self.stop = None;
        self.chosen_links.clear();
        cx.emit(Told::Remove { cards, links });
        cx.notify();
        true
    }
}
