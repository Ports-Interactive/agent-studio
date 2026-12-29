//! What a chat at work does now, for the places that show others than the one that is open. The lists hold
//! its reply without its calls, so it is held whole for as long as one of them is on screen.
use super::{does, does_since};
use crate::{
    format::Millis,
    model::{Chat, HasModel},
};
use gpui_kit::{App, Context, ElementId, Entity, SharedString, Subscription, Window};

/// A chat something shows the doing of.
struct Doing {
    /// None where it is gone.
    chat: Option<(Entity<Chat>, Subscription)>,
    /// What it does, and since when.
    does: Option<(SharedString, Option<Millis>)>,
}

fn read(chat: &Entity<Chat>, cx: &App) -> Option<(SharedString, Option<Millis>)> {
    let running = chat.read(cx).running()?;
    Some((does(running), does_since(running)))
}

impl Doing {
    fn new(id: &SharedString, cx: &mut Context<Self>) -> Self {
        let workspace = cx.model().workspace.clone();
        let chat = workspace.update(cx, |workspace, cx| workspace.hold(id, cx));
        let does = chat.as_ref().and_then(|chat| read(chat, cx));
        let chat = chat.map(|chat| {
            let follows = cx.observe(&chat, |own: &mut Self, chat, cx| {
                let does = read(&chat, cx);
                // Not with every word of it.
                if own.does != does {
                    own.does = does;
                    cx.notify();
                }
            });
            (chat, follows)
        });
        Self { chat, does }
    }
}

/// What the running reply of the chat `id` does now, in a few words, and nothing while none runs. The view
/// that asks is drawn again as it goes on to something else.
pub fn doing_now(id: &SharedString, window: &mut Window, cx: &mut App) -> Option<SharedString> {
    doing_since(id, window, cx).map(|(does, _)| does)
}

/// The same with when it began with that, where its calls tell.
pub fn doing_since(
    id: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<(SharedString, Option<Millis>)> {
    let runs = |cx: &App| {
        let row = cx.model().workspace.read(cx).row(id)?;
        let running = row.running()?;
        Some((does(running), None))
    };
    let listed = runs(cx)?;
    let key = ElementId::from(SharedString::from(format!("does/{id}")));
    let own = window.use_keyed_state(key, cx, |_, cx| Doing::new(id, cx));
    let own = own.read(cx);
    // Until it was read, and as another reply of it began.
    let whole = own.chat.as_ref().and(own.does.clone());
    Some(whole.unwrap_or(listed))
}
