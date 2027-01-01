//! What goes back in the tab that shows (asked for on 2026-12-31: "Add a "go back" button"; one arrow and none that
//! goes forward, and each tab with a way of its own). It stands before the tabs, or first in the head of the page where
//! none are above, and says where it leads. The other button of the mouse lists all that leads there. As in a browser it
//! leads out of what was opened in the place that shows before it leaves that.
use super::{Shows, begun, called, listed, shows, writes_in};
use crate::{
    comparisons, customize,
    frame::{Fit, keys, keys::Does, rooms, tabbed},
    kit::{
        Child, El, Press, apart, close_menu, el, ib, item, menu_at, open_menu, out_of_sight,
        with_keyboard,
    },
    model::{HasModel, Place, Stop},
    panel, workflows,
};
use gpui_kit::{
    App, Bounds, InteractiveElement as _, MouseButton, Pixels, SharedString, Window, px,
};
use std::{cell::Cell, fmt::Display, hash::Hash, mem, rc::Rc};

/// How far below the button its list opens, as one a press opens does.
const BELOW: f32 = 6.;
/// How high a place in the list is (`.item` in the stylesheets).
const LINE: f32 = 32.;

/// What was opened in a place and has all of its room, as a memory in its chat, and what goes back out of it, to what
/// that `says`.
pub struct Within {
    pub says: SharedString,
    pub leaves: Rc<dyn Fn(&mut App)>,
}

/// What was opened so in the place that shows, unless one came there with that open.
fn within(window: &Window, cx: &App) -> Option<Within> {
    if !cx.model().nav.read(cx).is_within() {
        return None;
    }
    let of_chat = panel::within(window, cx).or_else(|| comparisons::within(cx));
    of_chat.or_else(|| workflows::within(cx))
}

/// Whether the arrow stands in the head of the page and leads out of what is open there, which then needs none of its
/// own.
pub fn leads_out(window: &Window, cx: &App) -> bool {
    !tabbed(window, cx) && !Fit::of(window).phone() && within(window, cx).is_some()
}

/// Where its reader was, the last one first. A new chat is there for as long as it is one: it goes as its first message
/// does, or with nothing written in it as another is begun.
fn way<'a>(window: &Window, cx: &'a App) -> impl Iterator<Item = &'a Stop> + use<'a> {
    let chats = cx.model().next.read(cx).scratches();
    let is_there = |own: &Stop| chats.iter().any(|chat| chat.id == own.page);
    let way = cx.model().nav.read(cx).way(rooms(window, cx));
    way.filter(move |own| own.place != Place::NewChat || is_there(own))
}

fn name_of(stop: &Stop, cx: &App) -> SharedString {
    match &stop.place {
        Place::NewChat => begun(&stop.page, cx),
        place => called(place, cx),
    }
}

/// Shows `to` again as it was left, with the keyboard in its message as where one opens a chat.
fn goes(to: &Stop, window: &Window, cx: &mut App) {
    let (nav, rooms) = (cx.model().nav.clone(), rooms(window, cx));
    nav.update(cx, |nav, cx| nav.go_back(to, rooms, cx));
    writes_in(&to.place, window, cx);
}

/// Goes back by one step. Answers whether there was any.
pub fn go_back(window: &Window, cx: &mut App) -> bool {
    // Customize shows in the place of the page, and is what was gone to last.
    if cx.model().frame.read(cx).edit.is_some() {
        customize::close(cx);
        return true;
    }
    if let Some(own) = within(window, cx) {
        (own.leaves)(cx);
        return true;
    }
    let last = way(window, cx).next().cloned();
    if let Some(last) = &last {
        goes(last, window, cx);
    }
    last.is_some()
}

/// What that is called which Back leads to, if there is anything.
pub fn leads_back(window: &Window, cx: &App) -> Option<SharedString> {
    if cx.model().frame.read(cx).edit.is_some() {
        return Some(called(cx.model().nav.read(cx).place(), cx));
    }
    let own = within(window, cx).map(|own| own.says);
    own.or_else(|| way(window, cx).next().map(|last| name_of(last, cx)))
}

/// The arrow. In a window as narrow as a phone there is none: what stands there leads to the list.
pub fn button(window: &Window, cx: &App) -> Option<El> {
    if Fit::of(window).phone() {
        return None;
    }
    let last = leads_back(window, cx);
    let leads = last.is_some();
    let says = last.map_or("Back".to_owned(), |name| format!("Back to {name}"));
    let own = ib(
        "arrow-left",
        format!("{says} ({})", keys::of(Does::Back, cx)),
    )
    .key("go-back")
    .class("tt-back")
    .class_if(!leads, "dim")
    .disabled(!leads)
    .press(|_: &Press, window, cx| _ = go_back(window, cx));
    if !leads {
        return Some(own);
    }
    let lies = Rc::new(Cell::new(Bounds::default()));
    let laid = lies.clone();
    let own = own.lies(move |bounds, _, _| laid.set(bounds));
    Some(own.on_mouse_down(MouseButton::Right, move |_, window, cx| {
        cx.stop_propagation();
        list(lies.get(), window, cx);
    }))
}

/// Which places of the list are drawn: those in sight and about as many on either side, whatever there is of them.
type Drawn = Rc<Cell<(usize, usize)>>;

/// Lists all of the way, the last place first, below the button that lies `at`. The one that shows is the first, where
/// Back leads out of what was opened there.
fn list(mut at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    at.size.height += px(BELOW);
    let room = (window.viewport_size().height / px(LINE)).ceil() as usize;
    let drawn: Drawn = Rc::new(Cell::new((0, 2 * room)));
    menu_at("tabs-back", at).label("Where you were").open(
        move |window, cx| vec![places(&drawn, room, window, cx).into()],
        window,
        cx,
    );
}

/// The places of the list, of which a window has `room` for so many.
fn places(drawn: &Drawn, room: usize, window: &mut Window, cx: &mut App) -> El {
    let way: Vec<Stop> = way(window, cx).cloned().collect();
    let mut lines: Vec<Child> = Vec::new();
    let leads_out = within(window, cx).is_some();
    if leads_out {
        let place = cx.model().nav.read(cx).place().clone();
        let leaves = |window: &mut Window, cx: &mut App| _ = go_back(window, cx);
        lines.push(line("out", shows(&place, cx), &place, leaves));
    }
    if way.is_empty() && lines.is_empty() {
        window.defer(cx, close_menu);
    }
    let (from, to) = drawn.get();
    // The keyboard may have gone to one that is far away, which comes into sight by that.
    let keyboard = with_keyboard().map(|at| at.saturating_sub(lines.len()));
    let is_near = |at: usize| keyboard.is_some_and(|own| own.abs_diff(at) <= room);
    let (all, mut blank) = (way.len(), 0);
    for (at, stop) in way.into_iter().enumerate() {
        let name = name_of(&stop, cx);
        let to_it = stop.clone();
        let press = move |window: &mut Window, cx: &mut App| goes(&to_it, window, cx);
        if !(from..to).contains(&at) && !is_near(at) {
            out_of_sight(item(name).keyed(known(at)).press(press));
            blank += 1;
            continue;
        }
        lines.extend(room_of(mem::take(&mut blank)));
        let shown = Shows {
            name,
            ..shows(&stop.place, cx)
        };
        lines.push(line(at, shown, &stop, press));
    }
    lines.extend(room_of(blank));
    let drawn = drawn.clone();
    let sees = move |own: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let seen = window.sight();
        let at = |edge: Pixels| ((edge - own.top()) / px(LINE)).max(0.) as usize;
        let (first, last) = (at(seen.top()), at(seen.bottom()));
        // Half a window before its end is in sight.
        let near = room / 2;
        if from > 0 && first < from + near || to < all && last + near > to {
            drawn.set((first.saturating_sub(room), last + room));
            window.defer(cx, |_, cx| {
                if let Some(menu) = open_menu(cx) {
                    menu.update(cx, |_, cx| cx.notify());
                }
            });
        }
    };
    // The pointer goes over them, which draws the one it is on alone. Each keeps the place for the keyboard it was
    // drawn with.
    let lines = apart("way/line", leads_out, lines, window);
    el("div.tl-all").lies(sees).children(lines)
}

/// The room of so many places that are not drawn.
fn room_of(places: usize) -> Option<Child> {
    let high = places as f32 * LINE;
    (places > 0).then(|| el("div").style(format!("height:{high}px")).into())
}

/// What the place `at` so many of the list is known by.
fn known(at: impl Display) -> SharedString {
    format!("way/{at}").into()
}

/// A place in the list, which a press goes to.
fn line(
    at: impl Display,
    shown: Shows,
    to: &impl Hash,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> Child {
    let key = known(at);
    // Another one of the same name may come to stand there.
    let own = el("div.tl").key(key.clone()).leads(to);
    own.child(listed(shown).keyed(key).press(press)).into()
}
