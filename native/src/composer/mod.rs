//! The composer: the message being written, with its mentions, images
//! and commands, the tools beside it, the model and reasoning it goes to, and the button that sends
//! it or stops the reply.
//!
//! `Composer` (view.rs) holds what is written as the draft of its chat (drafts/), and is drawn by
//! area.rs with above.rs, row.rs, the button of who answers (engine/), what completes the text
//! (offers.rs) and the limits under it (limits.rs). writing.rs says what changes it, sending.rs what its button and keys
//! do, waiting.rs what becomes of the messages behind a running reply, and send.rs what a chat sends
//! without it: Retry, Continue after a usage limit, a plan's implementation, a goal's resume and a
//! compaction.
mod above;
mod area;
mod asked;
mod assist;
mod balance;
mod commands;
mod drafts;
mod engine;
mod images;
mod limits;
mod mentions;
mod offers;
mod pictures;
mod plus;
mod queue;
mod returned;
mod row;
mod send;
mod sending;
mod shortcuts;
mod standing;
mod steer;
mod talk;
mod templates;
#[cfg(test)]
mod tests;
mod unshared;
mod view;
mod waiting;
mod writing;

pub use balance::least as least_used;
pub use returned::{give_back, take_back};
pub use send::{
    Begins, begin_beside, can_compact, compact, continue_after_limit, implement_plan, retry, says,
    sync_now,
};
pub use standing::{answers, can_send, has_failed, is_plan};
pub use unshared::{follow_queues, sends_behind};
pub use view::Composer;

use crate::{
    kit::{self, Child, Press},
    look,
    model::{HasModel, How, Place, Start},
    worktrees,
};
use drafts::{
    Drafts,
    saved::{Content, Key},
};
use futures::future::BoxFuture;
use gpui_kit::{App, Context, Focusable as _, IntoElement as _, SharedString, Window, px};
use view::Shown;

/// What stands under the messages of a chat, in a column `wide` wide: what keeps the next message from
/// going, the message box, and the limits under it.
pub fn below(wide: f32, _: &mut Window, cx: &mut App) -> Vec<Child> {
    let composer = view::shown(cx).composer.clone();
    let composer = composer.and_then(|(_, composer)| composer.upgrade());
    let of = kit::standing(cx);
    let composer = composer.map(|composer| composer.kept(px(wide), of));
    composer
        .map(|own| Child::Any(own.into_any_element()))
        .into_iter()
        .collect()
}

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

/// What the message box of the chat the window shows has in it, what an input method still composes too.
#[cfg(any(test, feature = "checks"))]
pub fn text(cx: &App) -> String {
    let shown = cx.try_global::<Shown>().and_then(|it| it.composer.as_ref());
    let composer = shown.and_then(|(_, composer)| composer.upgrade());
    let field = composer.map(|composer| composer.read(cx).field.clone());
    field.map_or_else(String::new, |field| field.read(cx).value().to_string())
}

/// Whether nothing is written or attached in the composer of the chat the window shows.
pub fn is_empty(cx: &App) -> bool {
    written(cx).is_none_or(Content::is_empty)
}

/// Opens a new chat, its composer ready. The keyboard goes to it where the look's behavior has writing
/// begin there with +, and stays where it is for one the window begins by itself.
pub fn new_chat(start: Start, cx: &mut App) {
    let writes = !start.quiet && look::acts(cx).plus;
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| next.start(start, cx));
    if writes {
        focus(cx);
    }
}

/// Opens a new chat in a tab of its own, beside the one that shows.
pub fn new_chat_in_tab(start: Start, cx: &mut App) {
    let how = How::Apart;
    new_chat(Start { how, ..start }, cx);
}

/// Whether the message box of the chat the window shows has the keyboard.
pub fn has_keyboard(window: &Window, cx: &mut App) -> bool {
    let shown = view::shown(cx).composer.clone();
    let composer = shown.and_then(|(_, composer)| composer.upgrade());
    composer.is_some_and(|own| own.read(cx).field.focus_handle(cx).is_focused(window))
}

/// The key that has the next message plan first was pressed. It is that only in the message box, or where
/// nothing has the keyboard: elsewhere Shift+Tab goes back, as in any window.
pub fn plan_key(window: &mut Window, cx: &mut App) -> bool {
    let is_own = window.focused(cx).is_none() || has_keyboard(window, cx);
    is_own && toggle_plan(cx)
}

/// Has the next message plan first, or no longer. Answers whether the window shows a chat.
pub fn toggle_plan(cx: &mut App) -> bool {
    let shows = cx.model().nav.read(cx).shows_chat() && view::shown(cx).composer.is_some();
    if shows {
        with_shown(
            |composer, _, cx| {
                let plans = composer
                    .standing
                    .as_ref()
                    .is_some_and(|it| it.settings.plans());
                composer.plan(!plans, cx);
            },
            cx,
        );
    }
    shows
}

/// Writes a letter that was typed elsewhere at the end of what the message box of the chat shown
/// holds, and has the keyboard there from then on. Answers whether there is one.
pub fn write_on(letter: &str, window: &mut Window, cx: &mut App) -> bool {
    if view::shown(cx).composer.is_none() {
        return false;
    }
    let composer = view::shown(cx).composer.clone();
    let composer = composer.and_then(|(_, composer)| composer.upgrade());
    let presses = |composer: gpui_kit::Entity<Composer>| {
        composer.update(cx, |composer, cx| {
            composer.presses_option(letter, window, cx)
        })
    };
    if composer.is_some_and(presses) {
        return true;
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

/// Why a draft, or an image in one, is not saved on this device, where the last save of them failed.
pub fn unsaved(cx: &mut App) -> Option<SharedString> {
    let drafts = Drafts::of(cx);
    drafts.read(cx).unsaved()
}

/// Opens the menu of who answers for the run `id` of the new chat that compares.
pub fn pick_run(id: &SharedString, press: &Press, window: &mut Window, cx: &mut App) {
    let at = kit::menu(engine::MENU, press);
    engine::open(engine::Target::Run(id.clone()), at, window, cx);
}

pub use engine::{beside, faces, has_other_account, pick_model, use_account, wrong};

/// Opens the menu of who answers the chat the window shows.
pub fn pick_account(cx: &mut App) {
    with_shown(|composer, window, cx| composer.open_engine(window, cx), cx);
}
