//! The bars of the window, made of the buttons their reader chose: which there are, and how one is dragged
//! into another place or bar, or out of its own, while the part it is in is being customized. A press still
//! does what it does.
use super::parts;
use crate::{
    kit::{El, el, icon},
    look::{
        self, HasLook,
        arranged::{Arranged, Meters},
    },
};
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Global, InteractiveElement as _, MouseButton,
    MouseDownEvent, Pixels, Point, px,
};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Bar {
    Head,
    Tools,
    Foot,
}

impl Bar {
    pub(super) const ALL: [Self; 3] = [Self::Head, Self::Tools, Self::Foot];

    /// How the look and the sheets call it.
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Tools => "tools",
            Self::Foot => "foot",
        }
    }

    /// The bar that is arranged with the part `id` of the window.
    pub(super) fn of_part(id: &str) -> Option<Self> {
        match id {
            "header" => Some(Self::Head),
            "composer" => Some(Self::Tools),
            "footer" => Some(Self::Foot),
            _ => None,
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

/// The buttons that `bar` could have and has not.
pub(super) fn missing(bar: Bar, own: &Arranged) -> Vec<&'static str> {
    let has = bar.pieces(own);
    let fits = PIECES
        .iter()
        .filter(|piece| piece.of.contains(&bar) && piece.id != "gap");
    fits.map(|piece| piece.id)
        .filter(|id| !has.iter().any(|own| own == id))
        .collect()
}

// ---------- one that is dragged ----------
/// How far a button is dragged before it moves.
const FIRM: f32 = 5.;

/// A button that is held, and where it would go.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drag {
    pub piece: String,
    /// The bar it comes of, none for one that shows nowhere yet.
    pub from: Option<Bar>,
    start: Point<Pixels>,
    pub at: Point<Pixels>,
    pub moved: bool,
    /// The bar it is over, with the button it would stand before there.
    pub to: Option<(Bar, Option<String>)>,
}

#[derive(Default)]
pub(super) struct Held(pub Option<Drag>);

struct Shared(Entity<Held>);

impl Global for Shared {}

pub(super) fn held(cx: &mut App) -> Entity<Held> {
    if !cx.has_global::<Shared>() {
        let held = cx.new(|_| Held::default());
        cx.set_global(Shared(held));
    }
    cx.global::<Shared>().0.clone()
}

/// Where a button lies, in which bar.
type Lie = (Bar, String, Bounds<Pixels>);

thread_local! {
    /// Where the bars lie, and the buttons in them, while they can be moved.
    static BARS: RefCell<Vec<(Bar, Bounds<Pixels>)>> = RefCell::default();
    static LIE: RefCell<Vec<Lie>> = RefCell::default();
}

/// The button `piece` is pressed at `at`, and may be dragged from there.
pub(super) fn hold(piece: &str, from: Option<Bar>, at: Point<Pixels>, cx: &mut App) {
    let piece = piece.to_owned();
    held(cx).update(cx, |held, cx| {
        held.0 = Some(Drag {
            piece,
            from,
            start: at,
            at,
            moved: false,
            to: None,
        });
        cx.notify();
    });
}

/// Whether `piece` stands above the buttons of its bar, in a row of its own: so do the computer's meters in full.
pub fn is_above(piece: &str, own: &Arranged) -> bool {
    piece == "meters" && own.meters == Meters::Full
}

/// The bar at `at`, a little around it too, with the button that comes after there.
fn place_at(piece: &str, at: Point<Pixels>, own: &Arranged) -> Option<(Bar, Option<String>)> {
    let fits = known(piece)?.of;
    let there = |own: &Bounds<Pixels>| {
        at.x >= own.left() - px(34.)
            && at.x <= own.right() + px(34.)
            && at.y >= own.top() - px(26.)
            && at.y <= own.bottom() + px(26.)
    };
    let bar = BARS.with_borrow(|bars| {
        let bar = bars
            .iter()
            .find(|(bar, own)| fits.contains(bar) && there(own));
        bar.map(|own| own.0)
    })?;
    // One that stands above the others stays among them where it was, or comes first.
    if is_above(piece, own) {
        let all = bar.pieces(own);
        let after = all
            .iter()
            .position(|other| other == piece)
            .map_or(0, |at| at + 1);
        return Some((bar, all.get(after).cloned()));
    }
    let next = LIE.with_borrow(|all| {
        let others = || {
            let others = bar.pieces(own).iter().filter(|id| *id != piece);
            others.filter_map(|id| all.iter().find(|own| own.0 == bar && own.1 == *id))
        };
        // A bar can take several lines: the pointer is on the one nearest to it.
        let far = |own: &Lie| (own.2.center().y - at.y).abs().as_f32();
        let line = others()
            .min_by(|one, other| far(one).total_cmp(&far(other)))?
            .2;
        let after = |own: &&Lie| {
            let beside = own.2.bottom() > line.top() && own.2.center().x >= at.x;
            own.2.top() >= line.bottom() || beside
        };
        others().find(after).map(|own| own.1.clone())
    });
    Some((bar, next))
}

pub(super) fn drag_to(at: Point<Pixels>, cx: &mut App) {
    let arranged = look::chosen(cx);
    held(cx).update(cx, |held, cx| {
        let Some(own) = &mut held.0 else { return };
        let (x, y) = ((at.x - own.start.x).as_f32(), (at.y - own.start.y).as_f32());
        if !own.moved && x.hypot(y) < FIRM {
            return;
        }
        own.moved = true;
        own.at = at;
        own.to = place_at(&own.piece, at, &arranged);
        cx.notify();
    });
}

/// The button is let go of: it goes where it is, out of its bar where that is none, or was only pressed.
pub(super) fn drop_it(cx: &mut App) {
    let held = held(cx);
    let own = held.update(cx, |held, cx| {
        cx.notify();
        held.0.take()
    });
    let Some(Drag {
        piece, from, to, ..
    }) = own.filter(|own| own.moved)
    else {
        return;
    };
    match to {
        Some((bar, before)) => put(&piece, bar, before.as_deref(), cx),
        None if from.is_some() => take_away(&piece, cx),
        None => {}
    }
}

/// Puts the button `piece` into `bar`, before another or at its end.
pub(super) fn put(piece: &str, bar: Bar, before: Option<&str>, cx: &mut App) {
    look::change(cx, |own| {
        for bar in Bar::ALL {
            bar.pieces_mut(own).retain(|other| other != piece);
        }
        let all = bar.pieces_mut(own);
        let at = before.and_then(|before| all.iter().position(|own| own == before));
        all.insert(at.unwrap_or(all.len()), piece.to_owned());
    });
}

/// Shows the button `piece` in `bar`, before what stands at its end.
pub(super) fn add(piece: &str, bar: Bar, cx: &mut App) {
    let gap = bar.pieces(&look::chosen(cx)).iter().any(|own| own == "gap");
    put(piece, bar, gap.then_some("gap"), cx);
}

fn take_away(piece: &str, cx: &mut App) {
    look::change(cx, |own| {
        for bar in Bar::ALL {
            bar.pieces_mut(own).retain(|other| other != piece);
        }
    });
}

/// The bar `of` with its buttons, each by its name, those with nothing to do left out. While it is arranged
/// each can be dragged and taken away.
pub fn bar(of: Bar, pieces: Vec<(String, Option<El>)>, cx: &mut App) -> El {
    let whole = el("div.bar").attr("data-bar", of.word());
    if !parts::arranges(of) {
        return whole.children(pieces.into_iter().filter_map(|(_, own)| own));
    }
    LIE.with_borrow_mut(|all| all.retain(|own| own.0 != of));
    let drag = held(cx).read(cx).0.clone().filter(|drag| drag.moved);
    let to = drag
        .as_ref()
        .filter(|drag| !is_above(&drag.piece, &look::chosen(cx)))
        .and_then(|drag| drag.to.clone())
        .filter(|(bar, _)| *bar == of);
    let mut drawn: Vec<El> = Vec::new();
    let mut dropped = false;
    for (id, own) in pieces {
        // A button that has nothing to do in this chat has its place all the same.
        let own = match own {
            None if id == "pr" => el("span.pr-chip")
                .child(icon("git-pull-request", 14.))
                .child("#"),
            None => continue,
            Some(own) => own,
        };
        // What belongs to the page rather than to its reader stays where it is.
        if known(&id).is_none() {
            drawn.push(own);
            continue;
        }
        if drag.as_ref().is_some_and(|drag| drag.piece == id) {
            continue;
        }
        if to
            .as_ref()
            .is_some_and(|(_, before)| before.as_deref() == Some(id.as_str()))
        {
            drawn.push(el("i.drop").key("drop"));
            dropped = true;
        }
        drawn.push(moved(of, id, own, true));
    }
    if to.is_some() && !dropped {
        drawn.push(el("i.drop").key("drop"));
    }
    let lies = move |bounds, _: &mut gpui_kit::Window, _: &mut App| {
        BARS.with_borrow_mut(|all| {
            all.retain(|own| own.0 != of);
            all.push((of, bounds));
        });
    };
    whole.lies(lies).children(drawn)
}

/// The button `id` of the bar `of` where it stands above the others, as `draw` draws it. One that is dragged
/// shows there for as long as that is where it goes.
pub fn above(
    of: Bar,
    id: &str,
    draw: impl FnOnce(&mut App) -> Option<El>,
    cx: &mut App,
) -> Option<El> {
    let own = cx.own();
    if !is_above(id, &own) {
        return None;
    }
    let has = of.pieces(&own).iter().any(|piece| piece == id);
    if !parts::arranges(of) {
        return has.then(|| draw(cx)).flatten();
    }
    let drag = held(cx).read(cx).0.clone();
    let shows = match drag.filter(|drag| drag.moved && drag.piece == id) {
        Some(drag) => drag.to.is_some_and(|(bar, _)| bar == of),
        None => has,
    };
    let own = shows.then(|| draw(cx)).flatten()?;
    Some(moved(of, id.to_owned(), own, false).class("is-above"))
}

/// A button of a bar that is arranged: it can be dragged, and taken away by its cross. `among`: others can go
/// before it.
fn moved(bar: Bar, id: String, own: El, among: bool) -> El {
    let key = |part: &str| gpui_kit::SharedString::from(format!("piece/{id}{part}"));
    let (held, goes, named) = (id.clone(), id.clone(), id.clone());
    let away = el("b.off")
        .key(key("/away"))
        .role("button")
        .says(format!("Take {} away", called(&id).0))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            take_away(&goes, cx);
        })
        .child("\u{d7}");
    el("span.piece")
        .key(key(""))
        .class_if(id == "gap", "is-gap")
        .attr("data-piece", &id)
        .lies(move |bounds, _, _| {
            LIE.with_borrow_mut(|all| {
                all.retain(|own| (own.0, own.1.as_str()) != (bar, named.as_str()));
                if among {
                    all.push((bar, named.clone(), bounds));
                }
            });
        })
        .capture_any_mouse_down(move |event: &MouseDownEvent, _, cx| {
            if event.button == MouseButton::Left {
                hold(&held, Some(bar), event.position, cx);
            }
        })
        .child(own)
        .child(away)
}
