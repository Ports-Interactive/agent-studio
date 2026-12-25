//! Rewind: which of the user's messages `/rewind` goes back to before, the last of them first.
use super::acts;
use crate::{
    chat::said_at,
    kit::{Child, cancel, dialog, el, error, go, many},
    model::{Chat, HasModel, Message},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Window,
};

const NAME: &str = "rewind";
/// How much of a message tells which it is.
const SAID: usize = 300;

struct RewindDialog {
    id: SharedString,
    chat: Entity<Chat>,
    chosen: SharedString,
    busy: bool,
    error: Option<SharedString>,
    first: FocusHandle,
}

/// Whether the chat has a message of the user's to go back to.
pub fn has_choices(chat: &str, cx: &App) -> bool {
    let held = cx.model().workspace.read(cx).held(chat);
    held.is_some_and(|chat| acts::yours(&chat.read(cx).messages).next().is_some())
}

/// What the message is called in the list.
fn named(message: &Message) -> String {
    let text: String = message.text().chars().take(SAID).collect();
    match text.trim().is_empty() {
        true => "Pictures alone".into(),
        false => text,
    }
}

pub fn open(chat: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let Some(held) = model.workspace.read(cx).held(chat) else {
        return;
    };
    let view = cx.new(|cx: &mut Context<RewindDialog>| {
        super::close_elsewhere(NAME, cx);
        let chosen = acts::yours(&held.read(cx).messages).next_back();
        RewindDialog {
            id: chat.clone(),
            chosen: chosen.map(|message| message.id.clone()).unwrap_or_default(),
            chat: held,
            busy: false,
            error: None,
            first: cx.focus_handle().tab_stop(true),
        }
    });
    model.nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

impl RewindDialog {
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let done = acts::rewind(&self.id, &self.chosen, cx);
        cx.spawn(async move |dialog, cx| {
            let done = done.await;
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.busy = false;
                match done {
                    Ok(()) => cx.defer(|cx| super::close(NAME, cx)),
                    Err(error) => dialog.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for RewindDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let messages = &self.chat.read(cx).messages;
        let at = messages
            .iter()
            .position(|message| message.id == self.chosen);
        let count = messages.len() - at.unwrap_or(messages.len());
        let (busy, own) = (self.busy, cx.entity());
        let now = cx.now();
        let choices = acts::yours(messages).rev().map(|message| {
            let (id, own) = (message.id.clone(), own.clone());
            let on = id == self.chosen;
            let text = named(message);
            let choice = el("button")
                .key(SharedString::from(format!("rewind/to/{id}")))
                .role("radio")
                .says(text.clone())
                .aria(on)
                .disabled(busy)
                .child(el("span").child(text))
                .children(said_at(&message.created_at, now).map(|at| el("small").child(at)))
                .press(move |_, _, cx| {
                    own.update(cx, |dialog, cx| {
                        dialog.chosen = id.clone();
                        cx.notify();
                    });
                });
            Child::from(if on {
                choice.focused_by(&self.first)
            } else {
                choice
            })
        });
        let choices: Vec<Child> = choices.collect();
        let list = el("div.choices")
            .role("radiogroup")
            .says("To which message")
            .children(choices);
        let aside = format!(
            "{} set aside, files stay",
            many(count, "message", "messages")
        );
        let close = |_: &mut Window, cx: &mut App| super::close(NAME, cx);
        dialog(NAME, "Rewind")
            .busy(busy)
            .first(&self.first)
            .on_close(close)
            .child(list)
            .children(self.error.clone().map(error))
            .foot(el("small").child(aside))
            .foot(el("span.gap"))
            .foot(cancel("Cancel", close).key("rewind/cancel").disabled(busy))
            .foot(
                go(if busy { "Rewinding…" } else { "Rewind" })
                    .key("rewind/confirm")
                    .disabled(busy || at.is_none())
                    .press(move |_, _, cx| own.update(cx, |dialog, cx| dialog.confirm(cx))),
            )
            .draw(window, cx)
    }
}
