//! What the window's keys do, whatever shows. Each can be given another key in Customize, which the
//! device keeps with the look (`Arranged::keys`); every place that names a key asks for it here.
use super::{on_mac, toggle_panel};
use crate::{
    composer, customize, kit,
    look::{self, HasLook},
    menu_bar,
    model::{HasModel, Place, Start},
    panel, sidebar, ui, window as app_window,
};
use gpui_kit::{
    Action, App, Global, IntoElement, KeyBinding, KeyDownEvent, Keystroke, KeystrokeEvent,
    MouseButton, MouseDownEvent, NavigationDirection, SharedString, Styled as _, Unbind, Window,
    canvas,
};
use std::cell::{Cell, RefCell};

/// Something a key does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Does {
    Search,
    New,
    Now,
    Back,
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
    pub const ALL: [Self; 13] = [
        Search, New, Now, Back, Panel, Find, Plan, Steer, Next, Prev, Needs, Away, Close,
    ];

    /// The name the device keeps its key by.
    pub fn id(self) -> &'static str {
        match self {
            Search => "search",
            New => "new",
            Now => "now",
            Back => "back",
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
            Back => "Go back",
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
            Back => "Alt \u{2190}",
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
    match on_mac() {
        true => key
            .replace("Control ", "\u{2303} ")
            .replace("Ctrl ", "\u{2318} ")
            .replace("Alt ", "\u{2325} ")
            .into(),
        false => key.into(),
    }
}

/// A press of keys as it is written, or nothing for one of Ctrl, Alt or Shift alone and for one with the key of
/// Windows, which is the system's. On a Mac Command is what Ctrl is elsewhere, and its own Control another one.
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
    let (main, control) = match on_mac() {
        true => (held.platform, held.control),
        false if held.platform => return None,
        false => (held.control, false),
    };
    let parts = [
        (control, "Control"),
        (main, "Ctrl"),
        (held.alt, "Alt"),
        (held.shift, "Shift"),
    ];
    let parts = parts
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name);
    let parts: Vec<&str> = parts.chain([name.as_str()]).collect();
    Some(parts.join(" "))
}

/// Whether `key`, which is pressed now, is the one that does this.
pub fn is(does: Does, key: &Keystroke, cx: &App) -> bool {
    PRESS.get() == Press::Does && said(key).is_some_and(|told| told == kept(does, cx))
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
        "Ctrl" if on_mac() => "cmd".to_owned(),
        "Control" => "ctrl".to_owned(),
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
        cx.intercept_keystrokes(first).detach();
        cx.on_action(|pressed: &Pressed, cx| {
            cx.propagate();
            let (does, window) = (pressed.0, cx.active_window());
            cx.defer(move |cx| match window {
                // Where nothing in the window has the keyboard, nothing in it hears of an action either.
                Some(window) => {
                    let _ = window.update(cx, |_, window, cx| {
                        if window.focused(cx).is_none() {
                            act(does, window, cx);
                        }
                    });
                }
                // The menu bar of a Mac is there while the window is not.
                None if does == New => {
                    if let Some(window) = app_window::shown(cx) {
                        let _ = window.update(cx, |_, window, cx| act(does, window, cx));
                    }
                }
                None => {}
            });
        });
    }
    let bind = |key: &str, action: Box<dyn Action>, cx: &App| {
        KeyBinding::load(&bound(key), action, None, false, None, cx).ok()
    };
    // All are taken back and bound anew: of two that had one key, the one that keeps it has it then. What else has
    // a key, as the app itself has some, does by it again what it is for.
    let gone = before.iter().filter_map(|(does, key)| {
        let own = Unbind(Pressed(*does).name().into());
        bind(key, Box::new(own), cx)
    });
    let came = now
        .iter()
        .filter_map(|(does, key)| bind(key, Box::new(Pressed(*does)), cx));
    let all: Vec<KeyBinding> = gone.chain(came).collect();
    cx.bind_keys(all);
    if cfg!(target_os = "macos") {
        menu_bar::show(cx);
    }
}

/// Whose a press of keys is.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Press {
    /// That of what it does.
    Does,
    /// That of the field that has the keyboard, in which it writes something.
    Writes,
    /// That of whatever waited for it (`listen`).
    Told,
}

thread_local!(static PRESS: Cell<Press> = const { Cell::new(Press::Does) });

/// A press of keys begins, before anything in the window hears it or does what it is for.
fn first(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    let press = if HEARS.with_borrow(Option::is_some) {
        // One of Ctrl, Alt or Shift alone is only the beginning of it.
        let Some(told) = said(key) else { return };
        cx.stop_propagation();
        if let Some(hears) = HEARS.take() {
            hears(Some(told).filter(|told| told != "Escape"), window, cx);
        }
        Press::Told
    } else if writes(key, window) {
        Press::Writes
    } else {
        return;
    };
    PRESS.set(press);
    // What is chosen later in the menu bar of a Mac was not pressed.
    cx.defer(|_| PRESS.set(Press::Does));
}

/// Whether `key` is for the field that has the keyboard, whatever else it is for.
fn writes(key: &Keystroke, window: &Window) -> bool {
    is_for_writing(key) && ui::typing(window)
}

/// Whether `key` is for writing wherever one does, as most are with Option on a Mac. They write a letter, by its
/// keyboard: `ñ` begins with that and an N on many, and brackets are on its digits on others. And the arrows to the
/// side go by a word.
pub fn is_for_writing(key: &Keystroke) -> bool {
    let held = key.modifiers;
    // A line break is no letter, which Enter comes with there.
    let writes = |own: &String| own.chars().any(|letter| !letter.is_control());
    let written = key.key_char.as_ref().is_some_and(writes);
    let goes = matches!(key.key.as_str(), "left" | "right");
    on_mac() && held.alt && !held.platform && !held.control && (written || goes)
}

/// Whether `key` does something only where a message is written, as Plan does: a page that has the keyboard has it
/// for itself, and goes back with Shift and Tab as any does.
pub fn is_for_a_message(key: &Keystroke, cx: &App) -> bool {
    said(key).is_some_and(|said| said == kept(Plan, cx))
}

/// Does what the key is for, or leaves it to whatever else hears it.
pub fn heard(pressed: &Pressed, window: &mut Window, cx: &mut App) {
    if PRESS.get() != Press::Does || !act(pressed.0, window, cx) {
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
    if kit::open_menu(cx).is_some() {
        kit::close_menu(window, cx);
        return true;
    }
    if model.nav.read(cx).over().next().is_some() {
        return false;
    }
    // It lies over all of the window, and has the keyboard only until its reader takes that elsewhere.
    if model.frame.read(cx).edit.is_some() {
        customize::close(cx);
        return true;
    }
    let panel_lies_over = panel::stands(window, cx).is_some_and(|(_, over)| over);
    let lies_over = panel_lies_over || model.frame.read(cx).drawer;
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
    if !cx.model().workspace.read(cx).is_ready() {
        return false;
    }
    if cx.model().frame.read(cx).edit.is_none() {
        return run(does, window, cx);
    }
    // Customize shows in the place of the page, so what is about that has nothing to do. Going somewhere puts it away.
    match does {
        Panel | Find | Plan | Steer | Away => false,
        Close => {
            crate::customize::close(cx);
            true
        }
        Search | New | Now | Back | Next | Prev | Needs => run(does, window, cx),
    }
}

fn run(does: Does, window: &mut Window, cx: &mut App) -> bool {
    let model = cx.model().clone();
    let chat = model.nav.read(cx).chat().cloned();
    // A sub-agent's page has the side panel of its chat, and words to find.
    let reads = model.nav.read(cx).of_chat().is_some();
    match does {
        Search => crate::palette::toggle(window, cx),
        New => composer::new_chat(Start::default(), cx),
        Now => model.nav.update(cx, |nav, cx| nav.go(Place::Now, cx)),
        Back => return super::go_back(window, cx),
        Panel if reads => toggle_panel(window, cx),
        Find if reads => crate::chat::open_find(cx),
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

/// Hears the button at the side of a mouse, which goes back wherever the pointer is. What lies beneath it never hears
/// of that press, or a web page would go back among its own pages by it. It draws nothing, and stands after what lies
/// over the window, so that a menu is put away first.
pub fn side_button() -> impl IntoElement {
    let back = MouseButton::Navigate(NavigationDirection::Back);
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == back {
                    act(Back, window, cx);
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
}

/// A key was pressed in the window that is none of its own, before what has the keyboard hears it.
/// Answers whether that did something.
pub fn pressed(event: &KeyDownEvent, cx: &mut App) -> bool {
    match PRESS.get() {
        Press::Told => return true,
        Press::Writes => return false,
        Press::Does => {}
    }
    let Some(told) = said(&event.keystroke) else {
        return false;
    };
    let covered = cx.model().nav.read(cx).over().next().is_some();
    let covered = covered || cx.model().frame.read(cx).edit.is_some();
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
    if covered || ui::typing(window) || model.frame.read(cx).edit.is_some() {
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
    // What was opened of what the chat used lies where its message box is.
    let covers = |chat: &gpui_kit::SharedString| crate::panel::at_large(chat, window, cx).is_some();
    let covered = model.nav.read(cx).of_chat().is_some_and(covers);
    if one && acts.anywhere && !covered && model.nav.read(cx).place().has_box() {
        return composer::write_on(letter, window, cx);
    }
    false
}
