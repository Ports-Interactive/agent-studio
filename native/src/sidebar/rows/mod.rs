//! The rows of the lists: a chat with its print, its name and its one light, what works for it under it,
//! a draft, and a workflow. A row is one button; a small one over its end does the other thing one
//! does with it.
mod chat;
mod flows;
mod under;

pub(super) use chat::{backs, chat, peg};
pub(super) use flows::{draft, new_workflow, workflow};
pub(super) use under::{agent, started_chat, waiting_run, worker};

use super::{
    flights::Shared,
    groups, headings,
    lights::{Light, State},
    list::{List, Shown},
    marks::Uses,
    menus::{Of, open_menu},
    peek,
};
use crate::{
    format,
    kit::{El, Sign, el, ib, print, signed, time},
    look::HasLook,
    model::{HasModel, Message, Row},
    stops,
    ui::{ModelMark, account_color, asks_menu, pointed},
};
use gpui_kit::{
    App, Entity, FocusHandle, Hsla, InteractiveElement as _, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, StatefulInteractiveElement as _, Window,
};
use std::rc::Rc;

/// What every line is drawn with.
pub struct Drawing<'a> {
    pub list: &'a Entity<List>,
    pub shown: &'a Rc<Shown>,
    pub stage: &'a Shared,
}

/// The one button a row is, with its place for the keyboard.
fn button(focus: &FocusHandle) -> El {
    el("button").focused_by(&focus.clone().tab_stop(true))
}

/// A name that is cut short where it has no room, with what is under it.
fn named(name: SharedString, under: Option<SharedString>) -> El {
    el("span.name")
        .child(el("span").child(name))
        .children(under.map(|under| el("small").child(under)))
}

/// The folder of a chat, as the heading there has it: what it is called, and that with its icon for the end
/// of a row that stands out of it, by the name `key`.
fn project(row: &Row, key: &str, of: &Drawing, cx: &App) -> (SharedString, El) {
    let board = of.shown.board.borrow();
    let location = board.location(row, cx);
    let name = groups::called(location.as_ref());
    let label = el("small.project")
        .key(SharedString::from(format!("{key}/project")))
        .child(headings::glyph(location.as_ref(), &board.icons, 14.))
        .child(el("span").child(name.clone()));
    (name, label)
}

/// The small button over the end of a row, which shows as the pointer or the keyboard is there.
fn act(
    key: impl Into<SharedString>,
    icon: &str,
    title: impl Into<SharedString>,
    says: String,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let key: SharedString = key.into();
    ib(icon, title)
        .says(says)
        .key(key)
        .class("act")
        .press(move |_, window, cx| {
            // What holds it opens the chat.
            cx.stop_propagation();
            act(window, cx);
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// What has a chat that a stop cut off go on from there, in the place of what moves one to History.
fn goes_on(key: &str, id: &SharedString, title: &SharedString) -> El {
    let own = id.clone();
    let says = format!("Continue {title}");
    act(key.to_owned(), "play", "Continue", says, move |_, cx| {
        stops::go_on_from_row(&own, cx);
    })
}

/// What a chat uses, as its row marks it.
pub struct Used {
    pub mark: ModelMark,
    /// The color of its account, and its model and account in words.
    pub account: Option<Hsla>,
    pub label: String,
}

/// What the chat `row` uses, whose messages `voice` holds.
pub fn used(row: &Row, voice: &Row, cx: &App) -> Used {
    let uses = Uses::of(&row.settings, voice);
    of_account(&uses.model, uses.provider, uses.connection.as_deref(), cx)
}

pub(super) fn of_account(
    model: &str,
    provider: crate::model::Provider,
    connection: Option<&str>,
    cx: &App,
) -> Used {
    let settings = cx.model().workspace.read(cx).settings();
    let connection = connection.and_then(|id| settings.fleet.connection(id));
    let account = connection.map(|connection| &connection.account_id);
    let name = account.and_then(|id| Some(&settings.fleet.account(id)?.name));
    let parts = [Some(model), name.map(|name| name.as_ref())];
    let parts: Vec<&str> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    let look = cx.look();
    Used {
        mark: ModelMark::of(provider, model),
        account: account.map(|id| account_color(settings.account_color(id), &look)),
        label: parts.join(" · "),
    }
}

/// The print of what a chat uses, framed in its account's color where that shows.
fn print_of(used: &Used, size: f32, framed: bool) -> El {
    print(&used.mark, size, used.account.filter(|_| framed))
}

/// The same with the sign of what works for another chat.
fn signed_of(used: &Used, size: f32, framed: bool, sign: Sign) -> El {
    signed(&used.mark, size, used.account.filter(|_| framed), sign)
}

/// Has the look go by how the chat of a row or a peg stands: what works by itself steps back, and what is its
/// reader's turn stands out, in the color of its light until they saw what that is about. One that does
/// nothing is their turn where it is `listed` among those in use, and as any other elsewhere. History has
/// none of it: its rows look as they always did.
fn stands(own: El, light: &Light, listed: bool) -> El {
    let (class, is) = match light.state {
        Some(State::Works) if light.aside => return own.class_if(listed, "yours"),
        Some(State::Works | State::Waits(_)) => return own.class("at-work"),
        Some(State::Done) => ("yours", "is-done"),
        Some(State::Asks | State::CutOff | State::Hangs) => ("yours", "is-needs"),
        Some(State::Failed) => ("yours", "is-bad"),
        None => return own.class_if(listed, "yours"),
    };
    own.class(class).class(is)
}

/// How long something runs since `began`, counted on while it is on screen.
fn runs(began: Option<format::Millis>, cx: &mut App) -> Option<El> {
    let passed = cx.clock() - began?;
    Some(el("time").child(time(passed as f64 / 1000.)))
}

fn began(reply: &Message) -> Option<format::Millis> {
    format::parse(&reply.created_at)
}

/// What a row that can be moved or has a menu does beside opening: the right button or the menu's key
/// opens that, a press may become a drag, and Alt with the arrows moves it.
fn answers(row: El, what: Of, of: &Drawing) -> El {
    let (list, menu) = (of.list.clone(), what.clone());
    let row = row.on_mouse_down(
        MouseButton::Right,
        move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            open_menu(&menu, pointed(event.position), &list, window, cx);
        },
    );
    let moved = match &what {
        Of::Chat(id) => Some((super::lines::chat_key(id), id.clone())),
        _ => None,
    };
    let (list, key_of) = (of.list.clone(), moved.clone());
    let row = row.on_key_down(move |event: &KeyDownEvent, window, cx| {
        if asks_menu(event) {
            list.update(cx, |own, cx| own.open_menu_under(&what, window, cx));
            cx.stop_propagation();
        } else if let Some((key, _)) = &key_of
            && list.update(cx, |list, cx| list.key_moves(key, event, cx))
        {
            cx.stop_propagation();
        }
    });
    let Some((key, id)) = moved else { return row };
    let list = of.list.clone();
    row.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| workspace.expects(&id, cx));
        list.update(cx, |list, _| list.press(&key, event));
    })
}

/// Has a short look at the chat show while the pointer rests on its row.
fn peeked(row: El, id: &SharedString) -> El {
    let (id, lies) = (
        id.clone(),
        Rc::new(std::cell::Cell::new(Default::default())),
    );
    let own = lies.clone();
    row.lies(move |bounds, _, _| own.set(bounds))
        .on_hover(move |on, window, cx| peek::hovers(&id, lies.get(), *on, window, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        kit::{self, css},
        look::{self, Tokens},
        testing::{settle, stage},
    };
    use gpui_kit::{IntoElement as _, TestAppContext, canvas};
    use std::{cell::RefCell, collections::BTreeMap};

    /// What works by itself is as grey as its reader has it, the app's own work beside an idle chat aside. What is
    /// their turn is white, and a workflow that does nothing is as it always was.
    #[gpui_kit::test]
    fn names_are_as_grey_as_their_reader_has_them(cx: &mut TestAppContext) {
        const WORKS: Option<State> = Some(State::Works);
        // The name of each, its row, what its chat does, and whether that is listed among those in use.
        const ROWS: [(&str, &str, Option<State>, bool); 12] = [
            // It lies under the pointer, which a window of these tests has in its corner.
            ("pointed", "div.row", WORKS, true),
            ("works", "div.row", WORKS, true),
            ("waits", "div.row", Some(State::Waits(None)), true),
            ("limited", "div.row", Some(State::Waits(Some(0.5))), true),
            ("open", "div.row.on", WORKS, true),
            ("below", "div.row.sub", WORKS, true),
            ("yours", "div.row", None, true),
            ("done", "div.row", Some(State::Done), true),
            ("failed", "div.row", Some(State::Failed), true),
            ("aside", "div.row", WORKS, true),
            ("asks below", "div.row.sub", Some(State::Asks), true),
            ("workflow", "div.row", None, false),
        ];
        let seen: Rc<RefCell<BTreeMap<&str, String>>> = Rc::default();
        let told = seen.clone();
        let (_, cx) = stage(cx, move |_, cx| {
            let rows = ROWS.map(|(name, sign, state, listed)| {
                let mut light = Light::works();
                (light.state, light.aside) = (state, name == "aside");
                let told = told.clone();
                let ink = canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let color = window.text_style().color;
                        told.borrow_mut().insert(name, css(color));
                    },
                );
                let own = stands(el(sign), &light, listed);
                own.key(name).child(el("button").put(ink))
            });
            kit::page(cx).children(rows).into_any_element()
        });
        let look = cx.update(|_, cx| cx.look());
        let half = crate::look::mix(look.text_secondary, look.text_muted, 0.5);
        let Tokens {
            text,
            text_secondary: soft,
            text_muted: muted,
            text_quiet: quiet,
            ..
        } = *look;
        for (fade, [works, open, below, yours]) in [
            ("off", [soft, text, muted, soft]),
            ("little", [half, soft, muted, text]),
            ("medium", [muted, soft, muted, text]),
            ("lot", [quiet, soft, quiet, text]),
        ] {
            cx.update(|_, cx| look::set("row.fade", fade, cx));
            settle(cx);
            let asks = if fade == "off" { muted } else { text };
            let own = [
                soft, works, works, works, open, below, yours, yours, yours, yours, asks, soft,
            ];
            let expected = ROWS.iter().zip(own);
            let expected = expected.map(|((name, ..), color)| (*name, css(color)));
            assert_eq!(*seen.borrow(), expected.collect(), "{fade}");
        }
    }
}
