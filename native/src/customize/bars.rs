//! The bars of the window, made of the buttons their reader chose: which there are, and how those are chosen and put
//! in order, as chips of which a press puts one into its bar or takes it out, and a drag moves one among the others.
use super::{bench::Bench, draw::choice};
use crate::{
    kit::{El, el, follows, icon},
    look::{
        self,
        arranged::{Arranged, Meters},
    },
};
use gpui_kit::{
    App, Bounds, Context, InteractiveElement as _, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, SharedString, StatefulInteractiveElement as _,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Bar {
    Head,
    Tools,
    Foot,
}

impl Bar {
    /// How the look calls it.
    fn word(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Tools => "tools",
            Self::Foot => "foot",
        }
    }

    pub(super) fn pieces(self, own: &Arranged) -> &Vec<String> {
        match self {
            Self::Head => &own.head,
            Self::Tools => &own.tools,
            Self::Foot => &own.foot,
        }
    }

    fn pieces_mut(self, own: &mut Arranged) -> &mut Vec<String> {
        match self {
            Self::Head => &mut own.head,
            Self::Tools => &mut own.tools,
            Self::Foot => &mut own.foot,
        }
    }
}

/// A button a bar can be made of, and the bars it may stand in.
struct Piece {
    id: &'static str,
    name: &'static str,
    icon: &'static str,
    of: &'static [Bar],
}

const fn piece(
    id: &'static str,
    name: &'static str,
    icon: &'static str,
    of: &'static [Bar],
) -> Piece {
    Piece { id, name, icon, of }
}

const HEAD: &[Bar] = &[Bar::Head];
const TOOLS: &[Bar] = &[Bar::Tools];
const FOOT: &[Bar] = &[Bar::Foot];

const PIECES: [Piece; 27] = [
    piece("pr", "Pull request", "git-pull-request", HEAD),
    piece("archive", "Move to history", "archive", HEAD),
    piece("snooze", "Snooze", "alarm-clock", HEAD),
    piece("pin", "Pin", "pin", HEAD),
    piece("flow", "Make a workflow", "workflow", HEAD),
    piece("fork", "Fork", "git-fork", HEAD),
    piece("time", "Time and cost", "clock", &[Bar::Head, Bar::Foot]),
    piece("context", "What the model reads", "book-open", HEAD),
    piece("instructions", "Instructions", "sliders-horizontal", HEAD),
    piece("find", "Find in chat", "search", HEAD),
    piece("more", "More", "ellipsis", HEAD),
    piece("panel", "Side panel", "panel-right", HEAD),
    piece("plus", "Add", "plus", TOOLS),
    piece("mode", "Plan first", "list-checks", TOOLS),
    piece("fast", "Fast", "zap", TOOLS),
    piece("attach", "Images", "paperclip", TOOLS),
    piece("templates", "Templates", "file-text", TOOLS),
    piece("compare", "Compare models", "columns-3", TOOLS),
    piece("branch", "Branch", "git-branch", TOOLS),
    piece("meters", "This computer", "cpu", FOOT),
    piece("gauge", "Builds and reservations", "gauge", FOOT),
    piece("usage", "Usage", "chart-column", FOOT),
    piece("accounts", "Accounts", "plug", FOOT),
    piece("settings", "Settings", "settings", FOOT),
    piece("power", "Shut down when chats finish", "power", FOOT),
    piece(
        "customize",
        "Customize",
        "paintbrush",
        &[Bar::Foot, Bar::Head],
    ),
    piece("gap", "Space", "minus", FOOT),
];

fn known(id: &str) -> Option<&'static Piece> {
    PIECES.iter().find(|piece| piece.id == id)
}

/// The name and the icon of the button `id`.
pub(super) fn called(id: &str) -> (&'static str, &'static str) {
    known(id).map_or(("", "minus"), |piece| (piece.name, piece.icon))
}

/// Whether `piece` stands above the buttons of its bar, in a row of its own: so do the computer's meters in full.
pub fn is_above(piece: &str, own: &Arranged) -> bool {
    piece == "meters" && own.meters == Meters::Full
}

/// All that `bar` can have: what it has as that stands there, and before what stands at its end what it has not.
pub(super) fn all_of(bar: Bar, own: &Arranged) -> Vec<&'static str> {
    let has = bar.pieces(own);
    let mut all: Vec<&'static str> = has.iter().filter_map(|id| Some(known(id)?.id)).collect();
    let fits = PIECES.iter().filter(|piece| piece.of.contains(&bar));
    let more: Vec<&'static str> = (fits.map(|piece| piece.id))
        .filter(|id| !all.contains(id))
        .collect();
    let at = all.iter().position(|id| *id == "gap").unwrap_or(all.len());
    all.splice(at..at, more);
    all
}

/// How far a chip is dragged before it moves.
const FIRM: f32 = 5.;

/// A chip that is held.
struct Held {
    id: &'static str,
    from: Point<Pixels>,
    moved: bool,
}

/// The chips of a bar, in the order they stand in while one chooses among them: one that is put in or taken out stays
/// where it is.
#[derive(Default)]
pub(super) struct Chips {
    of: Option<Bar>,
    list: Vec<&'static str>,
    held: Option<Held>,
    /// The press that ends a drag does nothing else.
    dropped: bool,
    lies: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
}

impl Chips {
    /// Those of `list` that `bar` has, as they stand in it.
    fn on(list: &[&'static str], has: &[String]) -> Vec<String> {
        let own = list.iter().filter(|id| has.iter().any(|own| own == *id));
        own.map(|id| (*id).to_owned()).collect()
    }

    /// The chips of `bar` in their order.
    fn stand(&mut self, bar: Bar, own: &Arranged) -> Vec<&'static str> {
        let has = bar.pieces(own);
        let known: Vec<&String> = has.iter().filter(|id| known(id).is_some()).collect();
        let same = self.of == Some(bar) && Self::on(&self.list, has).iter().eq(known);
        if !same && self.held.is_none() {
            (self.of, self.list) = (Some(bar), all_of(bar, own));
        }
        self.list.clone()
    }

    /// The one that is held stays where it is, whoever lets go of it later.
    pub(super) fn let_go(&mut self) {
        self.held = None;
    }

    /// Moves the chip `id` to the place `to` of the others.
    fn move_to(&mut self, id: &'static str, to: usize) -> bool {
        let Some(from) = self.list.iter().position(|own| *own == id) else {
            return false;
        };
        let to = to.min(self.list.len() - 1);
        if from == to {
            return false;
        }
        let own = self.list.remove(from);
        self.list.insert(to, own);
        true
    }
}

/// Has `bar` hold those of `list` it has, in the order of that.
fn arrange(bar: Bar, list: &[&'static str], cx: &mut App) {
    look::change(cx, |own| {
        let pieces = bar.pieces_mut(own);
        *pieces = Chips::on(list, pieces);
    });
}

/// Puts the button `id` into `bar`, where it stands in `list`, or takes it out.
fn turn(bar: Bar, id: &'static str, list: &[&'static str], cx: &mut App) {
    look::change(cx, |own| {
        let pieces = bar.pieces_mut(own);
        match pieces.iter().any(|own| own == id) {
            true => pieces.retain(|own| own != id),
            false => {
                pieces.push(id.into());
                *pieces = Chips::on(list, pieces);
            }
        }
    });
}

impl Bench {
    /// The chip that is held takes the place of the one at `at`.
    fn chip_passes(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(held) = &mut self.chips.held else {
            return;
        };
        let far = (at - held.from).map(|far| far.as_f32());
        let is_far = far.x.hypot(far.y) >= FIRM;
        if !held.moved && !is_far {
            return;
        }
        if !std::mem::replace(&mut held.moved, true) {
            cx.notify();
        }
        let id = held.id;
        let over = {
            let lies = self.chips.lies.borrow();
            let is_there = |own: &&str| lies.get(*own).is_some_and(|own| own.contains(&at));
            self.chips.list.iter().position(is_there)
        };
        if over.is_some_and(|to| self.chips.move_to(id, to)) {
            cx.notify();
        }
    }

    fn chip_drops(&mut self, bar: Bar, cx: &mut Context<Self>) {
        let held = self.chips.held.take();
        cx.notify();
        if !held.is_some_and(|held| held.moved) {
            return;
        }
        self.chips.dropped = true;
        arrange(bar, &self.chips.list, cx);
        let bench = cx.weak_entity();
        cx.defer(move |cx| _ = bench.update(cx, |bench, _| bench.chips.dropped = false));
    }

    /// The buttons `bar` can have, those it has lit.
    pub(super) fn chips(&mut self, name: &'static str, bar: Bar, cx: &mut Context<Self>) -> El {
        let own = look::chosen(cx);
        let list = self.chips.stand(bar, &own);
        let has = bar.pieces(&own);
        let held = self.chips.held.as_ref().filter(|held| held.moved);
        let held = held.map(|held| held.id);
        let chips = list.iter().enumerate().map(|(at, id)| {
            let id = *id;
            let (name, glyph) = called(id);
            let on = has.iter().any(|own| own == id);
            let (bench, pressed, keyed) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
            let lies = self.chips.lies.clone();
            el("button")
                .key(SharedString::from(format!("chip/{}/{id}", bar.word())))
                .pressed(on)
                .class_if(held == Some(id), "held")
                .aria_keyshortcuts("Alt+ArrowLeft Alt+ArrowRight")
                .lies(move |bounds, _, _| {
                    lies.borrow_mut().insert(id, bounds);
                })
                .child(icon(glyph, 15.))
                .child(name)
                .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                    let _ = pressed.update(cx, |bench, cx| {
                        bench.chips.held = Some(Held {
                            id,
                            from: event.position,
                            moved: false,
                        });
                        cx.notify();
                    });
                })
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    let to = match event.keystroke.key.as_str() {
                        _ if !event.keystroke.modifiers.alt => return,
                        "left" => at.saturating_sub(1),
                        "right" => at + 1,
                        _ => return,
                    };
                    cx.stop_propagation();
                    let _ = keyed.update(cx, |bench, cx| {
                        if bench.chips.move_to(id, to) {
                            arrange(bar, &bench.chips.list, cx);
                            cx.notify();
                        }
                    });
                })
                .press(move |_, _, cx| {
                    let list = bench.update(cx, |bench, _| {
                        (!bench.chips.dropped).then(|| bench.chips.list.clone())
                    });
                    if let Ok(Some(list)) = list {
                        turn(bar, id, &list, cx);
                    }
                })
        });
        let chips = el("div.d-chips.with-ic").children(chips.collect::<Vec<_>>());
        let chips = match self.chips.held {
            None => chips,
            Some(_) => {
                let (moves, ends) = (cx.weak_entity(), cx.weak_entity());
                chips.still(follows(
                    move |at, _, cx| _ = moves.update(cx, |bench, cx| bench.chip_passes(at, cx)),
                    move |_, cx| _ = ends.update(cx, |bench, cx| bench.chip_drops(bar, cx)),
                ))
            }
        };
        choice(name).child(chips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_put_in_stands_before_what_is_at_the_end() {
        let own = Arranged::default();
        let all = all_of(Bar::Foot, &own);
        assert_eq!(all[..2], ["meters", "usage"]);
        assert_eq!(all[all.len() - 2..], ["gap", "settings"]);
        assert_eq!(
            all.len(),
            PIECES
                .iter()
                .filter(|own| own.of.contains(&Bar::Foot))
                .count()
        );
        // Without room between them what is missing comes last.
        let all = all_of(Bar::Head, &own);
        assert_eq!(all[..4], ["pr", "archive", "more", "panel"]);
    }

    #[test]
    fn a_chip_stays_where_it_is_as_it_is_put_in_or_taken_out() {
        let (mut chips, mut own) = (Chips::default(), Arranged::default());
        let first = chips.stand(Bar::Foot, &own);
        own.foot.retain(|id| id != "usage");
        assert_eq!(chips.stand(Bar::Foot, &own), first);
        // Another order, as a template or Undo brings, is what they stand in then.
        own.foot = ["settings", "gap", "usage"].map(String::from).to_vec();
        let then = chips.stand(Bar::Foot, &own);
        assert_eq!((then[0], then[then.len() - 1]), ("settings", "usage"));
        assert!(chips.move_to("usage", 0) && !chips.move_to("usage", 0));
        assert_eq!(
            Chips::on(&chips.list, &own.foot),
            ["usage", "settings", "gap"]
        );
    }
}
