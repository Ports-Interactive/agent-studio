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
    list::{List, Shown},
    marks::Uses,
    menus::{Of, open_menu},
    peek,
};
use crate::{
    format,
    kit::{El, el, ib, print, time},
    look::HasLook,
    model::{HasModel, Message, Row},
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
