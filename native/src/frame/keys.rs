//! What the window's keys do, whatever shows. Each can be given another key in Customize, which the
//! device keeps with the look (`Arranged::keys`); every place that names a key asks for it here.
use super::{Fit, on_mac, toggle_panel};
use crate::{
    composer, kit,
    look::{self, HasLook},
    menu_bar,
    model::{HasModel, Place, Start},
    sidebar, ui,
};
use gpui_kit::{
    Action, App, Global, KeyBinding, KeyDownEvent, Keystroke, NoAction, SharedString, Window,
};
use std::cell::{Cell, RefCell};

/// Something a key does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Does {
    Search,
    New,
    Now,
    Panel,
    Find,
    Plan,
    Steer,
    Next,
    Prev,
    Needs,
    Away,
    Close,
}

use Does::*;

impl Does {
    pub const ALL: [Self; 12] = [
        Search, New, Now, Panel, Find, Plan, Steer, Next, Prev, Needs, Away, Close,
    ];

    /// The name the device keeps its key by.
    pub fn id(self) -> &'static str {
        match self {
            Search => "search",
            New => "new",
            Now => "now",
            Panel => "panel",
            Find => "find",
            Plan => "plan",
            Steer => "steer",
            Next => "next",
            Prev => "prev",
            Needs => "needs",
            Away => "away",
            Close => "close",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Search => "Search or run",
            New => "New chat",
            Now => "Now",
            Panel => "Side panel",
            Find => "Find in chat",
            Plan => "Plan first",
            Steer => "Steer",
            Next => "Next chat",
            Prev => "Chat before",
            Needs => "Next that needs you",
            Away => "Move to history",
            Close => "Close the tab",
        }
    }

    /// The key it has unless it was given another.
    pub fn first(self) -> &'static str {
        match self {
            Search => "Ctrl K",
            New => "Ctrl N",
            Now => "Ctrl 0",
            Panel => "Ctrl B",
            Find => "Ctrl F",
            Plan => "Shift Tab",
            Steer => "Ctrl Enter",
            Next => "Alt \u{2193}",
            Prev => "Alt \u{2191}",
            Needs => "Alt N",
            Away => "Alt H",
            Close => "Ctrl W",
        }
    }
}

/// The key that does this now, as it is kept: `Ctrl K`.
fn kept(does: Does, cx: &App) -> String {
    let own = cx.own();
    let own = own.keys.get(does.id()).cloned();
    own.unwrap_or_else(|| does.first().to_owned())
}

/// The key that does this now, as it is written.
pub fn of(does: Does, cx: &App) -> SharedString {
    let key = kept(does, cx);
    match cfg!(target_os = "macos") {
        true => key
            .replace("Ctrl ", "\u{2318} ")
            .replace("Alt ", "\u{2325} ")
            .into(),
        false => key.into(),
    }
}

/// A press of keys as it is written, or nothing for one of Ctrl, Alt or Shift alone.
pub fn said(key: &Keystroke) -> Option<String> {
    let name = match key.key.as_str() {
        "control" | "alt" | "shift" | "platform" | "function" | "" => return None,
        "up" => "\u{2191}".to_owned(),
        "down" => "\u{2193}".to_owned(),
        "left" => "\u{2190}".to_owned(),
        "right" => "\u{2192}".to_owned(),
        "space" => "Space".to_owned(),
        own if own.chars().count() == 1 => own.to_uppercase(),
        own => {
            let mut letters = own.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first.chain(letters).collect()
        }
    };
    let held = key.modifiers;
    let main = if cfg!(target_os = "macos") {
        held.platform
    } else {
        held.control
    };
    let parts = [(main, "Ctrl"), (held.alt, "Alt"), (held.shift, "Shift")];
    let parts = parts
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name);
    let parts: Vec<&str> = parts.chain([name.as_str()]).collect();
    Some(parts.join(" "))
}

/// Whether `key` is the one that does this now.
pub fn is(does: Does, key: &Keystroke, cx: &App) -> bool {
    said(key).is_some_and(|told| told == kept(does, cx))
}

/// A key of the window was pressed, whatever has the keyboard, a web page too (src/web/page.rs).
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = window, no_json)]
pub struct Pressed(Does);

impl From<Does> for Pressed {
    fn from(does: Does) -> Self {
        Self(does)
    }
}

impl Pressed {
    /// Whether it was the up arrow or the down one with Alt, which moves a row that has the keyboard.
    pub fn moves_up(self, cx: &App) -> Option<bool> {
        match kept(self.0, cx).as_str() {
            "Alt \u{2191}" => Some(true),
            "Alt \u{2193}" => Some(false),
            _ => None,
        }
    }
}

/// The keys that are bound now.
#[derive(Default)]
struct Bound(Vec<(Does, String)>);

impl Global for Bound {}

/// A key as GPUI has it, `ctrl-k` for `Ctrl K`.
fn bound(key: &str) -> String {
    let parts = key.split(' ').map(|part| match part {
        "Ctrl" if cfg!(target_os = "macos") => "cmd".to_owned(),
        "\u{2191}" => "up".to_owned(),
        "\u{2193}" => "down".to_owned(),
        "\u{2190}" => "left".to_owned(),
        "\u{2192}" => "right".to_owned(),
        own => own.to_lowercase(),
    });
    parts.collect::<Vec<_>>().join("-")
}

/// Has the window hear the keys as they are now, once the look or what it does has changed.
pub fn follow(cx: &mut App) {
    let now: Vec<_> = Does::ALL
        .into_iter()
        .map(|does| (does, kept(does, cx)))
        .collect();
    let before = std::mem::replace(&mut cx.default_global::<Bound>().0, now.clone());
    if before == now {
        return;
    }
    if before.is_empty() {
        cx.intercept_keystrokes(|event, window, _| WRITES.set(writes(&event.keystroke, window)))
            .detach();
        // Where nothing in the window has the keyboard, nothing in it hears of an action either.
        cx.on_action(|pressed: &Pressed, cx| {
            cx.propagate();
            let (pressed, window) = (*pressed, cx.active_window());
            cx.defer(move |cx| {
                let Some(window) = window else { return };
                let _ = window.update(cx, |_, window, cx| {
                    if window.focused(cx).is_none() {
                        act(pressed.0, window, cx);
                    }
                });
            });
        });
    }
    let bind = |key: &str, action: Box<dyn Action>, cx: &App| {
        KeyBinding::load(&bound(key), action, None, false, None, cx).ok()
    };
    let gone = before
        .iter()
        .filter(|(_, key)| now.iter().all(|(_, own)| own != key));
    let gone = gone.filter_map(|(_, key)| bind(key, Box::new(NoAction {}), cx));
    let came = now.iter().filter(|own| !before.contains(own));
    let came = came.filter_map(|(does, key)| bind(key, Box::new(Pressed(*does)), cx));
    let all: Vec<KeyBinding> = gone.chain(came).collect();
    cx.bind_keys(all);
    if cfg!(target_os = "macos") {
        menu_bar::show(cx);
    }
}

thread_local!(static WRITES: Cell<bool> = const { Cell::new(false) });

/// Whether `key` writes something in the field that has the keyboard. With Option most do on a Mac, by its
/// keyboard: `ñ` begins with that and an N on many, and brackets are on its digits on others. There it is the
/// field's, whatever else it is for.
fn writes(key: &Keystroke, window: &Window) -> bool {
    let held = key.modifiers;
    let written = key.key_char.as_ref().is_some_and(|own| !own.is_empty());
    on_mac() && held.alt && !held.platform && !held.control && written && ui::typing(window)
}

/// Does what the key is for, or leaves it to whatever else hears it.
pub fn heard(pressed: &Pressed, window: &mut Window, cx: &mut App) {
    if WRITES.get() || HEARS.with_borrow(Option::is_some) || !act(pressed.0, window, cx) {
        cx.propagate();
    }
}

/// What hears the next press of keys in place of what it does, as Customize while it is given a key.
type Hears = Box<dyn FnOnce(Option<String>, &mut Window, &mut App)>;

thread_local!(static HEARS: RefCell<Option<Hears>> = const { RefCell::new(None) });

/// Has the next press of keys told to `hears` rather than do something: nothing for Escape.
pub fn listen(hears: impl FnOnce(Option<String>, &mut Window, &mut App) + 'static) {
    HEARS.set(Some(Box::new(hears)));
}

/// Nobody waits for a press of keys any more.
pub fn stop_listening() {
    HEARS.set(None);
}

/// Puts away the outermost thing Escape puts away, which what has the keyboard did not hear itself.
fn escaped(window: &mut Window, cx: &mut App) -> bool {
    let model = cx.model().clone();
    if model.frame.read(cx).picking {
        model.frame.update(cx, |frame, cx| {
            frame.picking = false;
            cx.notify();
        });
        return true;
    }
    if kit::open_menu(cx).is_some() {
        kit::close_menu(window, cx);
        return true;
    }
    if model.nav.read(cx).over().next().is_some() {
        return false;
    }
    let lies_over = {
        let frame = model.frame.read(cx);
        frame.sheet && Fit::of(window).slim() || frame.drawer
    };
    if lies_over {
        model.frame.update(cx, |frame, cx| {
            // The panel lies over the list.
            match frame.sheet {
                true => frame.sheet = false,
                false => frame.drawer = false,
            }
            cx.notify();
        });
    }
    lies_over
}

/// Does it, unless something lies over the window that is answered first, or its chats are not read yet.
fn act(does: Does, window: &mut Window, cx: &mut App) -> bool {
    let covered = cx.model().nav.read(cx).over().next().is_some();
    if covered && !(does == Search && crate::palette::is_open(cx)) {
        return false;
    }
    cx.model().workspace.read(cx).is_ready() && run(does, window, cx)
}

fn run(does: Does, window: &mut Window, cx: &mut App) -> bool {
    let model = cx.model().clone();
    let chat = model.nav.read(cx).chat().cloned();
    match does {
        Search => crate::palette::toggle(window, cx),
        New => composer::new_chat(Start::default(), cx),
        Now => model.nav.update(cx, |nav, cx| nav.go(Place::Now, cx)),
        Panel if chat.is_some() => toggle_panel(window, cx),
        Find if chat.is_some() => crate::chat::open_find(cx),
        Plan => return composer::plan_key(window, cx),
        Next => sidebar::step(true, cx),
        Prev => sidebar::step(false, cx),
        Needs => {
            if !sidebar::next_that_needs(cx) {
                kit::tell("Nothing needs you.", cx);
            }
        }
        Away => {
            let Some(chat) = chat else { return false };
            sidebar::archive(&chat, cx);
        }
        Close => {
            let nav = model.nav.clone();
            nav.update(cx, |nav, cx| nav.close_tab(nav.tab(), cx));
        }
        // The message box knows whether there is a reply to steer.
        Steer | Panel | Find => return false,
    }
    true
}

/// A key was pressed in the window that is none of its own, before what has the keyboard hears it.
/// Answers whether that did something.
pub fn pressed(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let key = &event.keystroke;
    let told = said(key);
    if HEARS.with_borrow(Option::is_some) {
        let Some(told) = told else { return true };
        if let Some(hears) = HEARS.take() {
            hears(Some(told).filter(|told| told != "Escape"), window, cx);
        }
        return true;
    }
    let Some(told) = told else { return false };
    if writes(key, window) {
        return false;
    }
    let covered = cx.model().nav.read(cx).over().next().is_some();
    // Alt with a digit chooses a project for a new chat.
    let starts = *cx.model().nav.read(cx).place() == Place::NewChat && !covered;
    let is_free = |cx: &App| Does::ALL.into_iter().all(|does| kept(does, cx) != told);
    if starts
        && is_free(cx)
        && let Some(at) = told
            .strip_prefix("Alt ")
            .and_then(|key| key.parse::<usize>().ok())
        && at > 0
    {
        return crate::chat::choose_place(at - 1, cx);
    }
    false
}

/// A key nothing in the window used: Escape puts away what lies over the page, and what is written
/// goes on in the message box.
pub fn left_over(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let key = &event.keystroke;
    if key.key == "escape" {
        return escaped(window, cx);
    }
    let model = cx.model().clone();
    let covered = model.nav.read(cx).over().next().is_some();
    if covered || ui::typing(window) || model.frame.read(cx).picking {
        return false;
    }
    if key.key == "f2" && model.nav.read(cx).chat().is_some() {
        model.frame.update(cx, |frame, cx| {
            frame.naming = true;
            cx.notify();
        });
        return true;
    }
    let held = key.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return false;
    }
    let letter = key.key_char.as_deref().unwrap_or(&key.key);
    let one = letter.chars().count() == 1 && !letter.trim().is_empty();
    let acts = look::acts(cx);
    if one && acts.anywhere && model.nav.read(cx).shows_chat() {
        return composer::write_on(letter, window, cx);
    }
    false
}
