//! The composer (docs/MIGRATION-2.0.md, ticket 9): the message being written, with its mentions, images
//! and commands, the tools beside it, the model and reasoning it goes to, and the button that sends
//! it or stops the reply.
//!
//! `Composer` (view.rs) holds what is written as the draft of its chat (drafts/), and is drawn by
//! area.rs, above.rs and row.rs. writing.rs says what changes it, sending.rs what its button and keys
//! do, waiting.rs what becomes of the messages behind a running reply, and send.rs what a chat sends
//! without it: Retry, Continue after a usage limit, a plan's implementation, a goal's resume and a
//! compaction.
mod above;
mod area;
mod assist;
mod balance;
mod commands;
mod drafts;
mod images;
mod mentions;
mod queue;
mod returned;
mod row;
mod send;
mod sending;
mod shortcuts;
mod standing;
mod steer;
mod templates;
#[cfg(test)]
mod tests;
mod unshared;
mod view;
mod waiting;
mod writing;

pub use returned::{Undo, give_back, take_back};
pub use send::{
    act_on_goal, can_compact, compact, continue_after_limit, implement_plan, retry, says, sync_now,
};
pub use standing::{answers, can_send, is_plan};
pub use unshared::{follow_queues, sends_behind};
pub use view::Composer;

use crate::{
    model::{HasModel, How, Place, Start},
    worktrees,
};
use drafts::{
    Drafts,
    saved::{Content, Key},
};
use futures::future::BoxFuture;
use gpui_kit::{App, Context, SharedString, Window};
use view::Shown;

/// Has the composer the window shows do `what`, once whatever goes on now is done.
fn with_shown(
    what: impl FnOnce(&mut Composer, &mut Window, &mut Context<Composer>) + 'static,
    cx: &mut App,
) {
    let Some((window, composer)) = view::shown(cx).composer.clone() else {
        return;
    };
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| {
            composer.update(cx, |composer, cx| what(composer, window, cx))
        });
    });
}

/// Puts `text` into the composer of the chat the window shows, after what it holds, and the keyboard
/// behind it.
pub fn insert(text: &str, cx: &mut App) {
    let text = text.to_owned();
    with_shown(
        move |composer, window, cx| {
            composer.rewrite(|held| templates::fields::appended(held, &text), window, cx);
        },
        cx,
    );
}

/// Puts `text` before what the composer of the chat the window shows holds, and the keyboard in it.
pub fn prepend(text: &str, cx: &mut App) {
    let text = text.to_owned();
    with_shown(
        move |composer, window, cx| {
            composer.rewrite(|held| format!("{text}{held}"), window, cx);
        },
        cx,
    );
}

/// Sends what the composer of the chat the window shows holds, as its button does: a screen's
/// `studio.chat` calls it after `new_chat` and `insert`, whose work is done by then.
pub fn send(cx: &mut App) {
    with_shown(|composer, window, cx| composer.send(window, cx), cx);
}

/// Sends `text` in the chat `chat` by itself, as a button beside the chat does: behind its running reply
/// where one runs. What its composer holds stays there.
pub fn say(chat: &SharedString, text: &str, cx: &mut App) {
    send::say(chat, text, cx);
}

/// Gives the composer the window shows the keyboard, as what lay over the chat closes.
pub fn focus(cx: &mut App) {
    with_shown(|composer, window, cx| composer.focus(window, cx), cx);
}

/// What the composer of the chat the window shows holds.
fn written(cx: &App) -> Option<&Content> {
    let shown = cx.try_global::<Shown>().and_then(|it| it.composer.as_ref());
    let (_, composer) = shown?;
    Some(&composer.upgrade()?.read(cx).content)
}

/// The text of the composer of the chat the window shows.
#[cfg(test)]
pub fn text(cx: &App) -> String {
    let held = written(cx).map(|content| content.text.to_string());
    held.unwrap_or_default()
}

/// Whether nothing is written or attached in the composer of the chat the window shows.
pub fn is_empty(cx: &App) -> bool {
    written(cx).is_none_or(Content::is_empty)
}

/// `text` as `insert` would leave the message.
fn with_draft(text: &str, cx: &App) -> String {
    let held = written(cx).map(|content| &*content.text);
    templates::fields::appended(held.unwrap_or_default(), text)
}

/// Opens a new chat, its composer ready. The keyboard stays where it is, as on the sidebar's tabs,
/// but one that begins in a folder or on a computer of its user's choice gives it to the composer.
pub fn new_chat(start: Start, cx: &mut App) {
    let placed = start.is_placed();
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| next.start(start, cx));
    if placed {
        focus(cx);
    }
}

/// Opens a new chat in a tab of its own, beside the one that shows.
pub fn new_chat_in_tab(start: Start, cx: &mut App) {
    let nav = cx.model().nav.clone();
    let apart = How {
        apart: true,
        ..How::default()
    };
    nav.update(cx, |nav, cx| nav.go_as(Place::NewChat, apart, cx));
    new_chat(start, cx);
}

/// Has the next message plan first, or no longer. Answers whether the window shows a chat.
pub fn toggle_plan(cx: &mut App) -> bool {
    let shows = view::shown(cx).composer.is_some();
    with_shown(
        |composer, _, cx| {
            composer.change(
                |settings| {
                    let plans = settings.plan_mode == Some(true);
                    settings.plan_mode = Some(!plans);
                },
                cx,
            );
        },
        cx,
    );
    shows
}

/// Writes a letter that was typed elsewhere at the end of what the message box of the chat shown
/// holds, and has the keyboard there from then on. Answers whether there is one.
pub fn write_on(letter: &str, _: &mut Window, cx: &mut App) -> bool {
    if view::shown(cx).composer.is_none() {
        return false;
    }
    let letter = letter.to_owned();
    with_shown(
        move |composer, window, cx| {
            composer.rewrite(|held| format!("{held}{letter}"), window, cx);
        },
        cx,
    );
    true
}

/// Empties the new chat `id` that was never sent, which then leaves the sidebar. The one the window
/// shows stays open.
pub fn discard(id: &str, cx: &mut App) {
    let model = cx.model();
    let shown = *model.nav.read(cx).place() == Place::NewChat;
    let open = model.next.read(cx).scratch();
    let open = open.is_some_and(|scratch| shown && scratch.id == id);
    let drafts = Drafts::of(cx);
    if !open {
        return drafts.update(cx, |drafts, cx| drafts.drop_scratch(id, cx));
    }
    worktrees::give_up(cx);
    drafts.update(cx, |drafts, cx| {
        drafts.replace(&Key::scratch(id), Content::default(), cx);
    });
}

/// Ends once every draft is saved, and what was sent where it went, as before the window closes or
/// the computer turns off.
pub fn saved(cx: &mut App) -> BoxFuture<'static, ()> {
    let drafts = Drafts::of(cx);
    let saved = drafts.update(cx, |drafts, cx| drafts.all_saved(cx));
    Box::pin(saved)
}

/// The toolbar's Agent picker opened or closed. While its list is open a new chat stays on the
/// account it shows, whatever the accounts' usage does (Start on the least used account).
pub fn picks_agent(open: bool, cx: &mut App) {
    view::shown(cx).picking = open;
    with_shown(|composer, _, cx| composer.weigh(cx), cx);
}
