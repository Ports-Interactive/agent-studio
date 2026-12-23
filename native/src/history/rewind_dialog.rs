//! Rewind conversation (RewindDialog.svelte): which of the user's messages `/rewind` goes back to before.
use super::acts;
use crate::{
    model::{Chat, HasModel, Message},
    ui::{Button, Choice, Kind, dialog, dialog_actions, dialog_error, dialog_text, picker},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, px,
};
use std::rc::Rc;

const NAME: &str = "rewind";

struct RewindDialog {
    id: SharedString,
    chat: Entity<Chat>,
    choices: Rc<Vec<Choice>>,
    chosen: SharedString,
    busy: bool,
    error: Option<SharedString>,
}

/// Whether the chat has a message of the user's to go back to.
pub fn has_choices(chat: &str, cx: &App) -> bool {
    let held = cx.model().workspace.read(cx).held(chat);
    held.is_some_and(|chat| acts::yours(&chat.read(cx).messages).next().is_some())
}

/// What the message, the `at`th of the user's, is called in the list.
fn named(at: usize, message: &Message) -> String {
    let text: String = message.text().chars().take(100).collect();
    let text = if text.is_empty() {
        "Image message"
    } else {
        &text
    };
    format!("{}. {text}", at + 1)
}

pub fn open(chat: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let Some(held) = model.workspace.read(cx).held(chat) else {
        return;
    };
    let view = cx.new(|cx: &mut Context<RewindDialog>| {
        super::close_elsewhere(NAME, cx);
        let messages = &held.read(cx).messages;
        let choices = acts::yours(messages).enumerate();
        let choices =
            choices.map(|(at, message)| Choice::new(message.id.clone(), named(at, message)));
        let choices: Vec<Choice> = choices.collect();
        let chosen = acts::yours(messages).next_back();
        RewindDialog {
            id: chat.clone(),
            chosen: chosen.map(|message| message.id.clone()).unwrap_or_default(),
            chat: held,
            choices: Rc::new(choices),
            busy: false,
            error: None,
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let messages = &self.chat.read(cx).messages;
        let at = messages
            .iter()
            .position(|message| message.id == self.chosen);
        let count = messages.len() - at.unwrap_or(messages.len());
        let what = if count == 1 { "message" } else { "messages" };
        let busy = self.busy;
        let choose = cx.processor(|dialog: &mut Self, id: SharedString, _, cx| {
            dialog.chosen = id;
            cx.notify();
        });
        let chooses = picker(
            "rewind/message",
            "Rewind to message",
            self.choices.clone(),
            self.chosen.clone(),
        )
        .field()
        .disabled(busy)
        .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        let cancel = Button::new("rewind/cancel", "Cancel")
            .disabled(busy)
            .on_click(|_, _, cx| super::close(NAME, cx));
        let confirm = Button::new("rewind/confirm", if busy { "Rewinding…" } else { "Rewind" })
            .kind(Kind::Primary)
            .disabled(busy)
            .on_click(cx.listener(|dialog, _, _, cx| dialog.confirm(cx)));
        let says = format!("{count} {what} will be set aside; files unchanged.");
        let error = self.error.clone();
        dialog(NAME, "Rewind conversation")
            .busy(busy)
            .on_close(|_, cx| super::close(NAME, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(chooses)
                    .child(dialog_text(cx).child(says))
                    .children(error.map(|error| dialog_error(error, cx)))
                    .child(dialog_actions(cx).child(cancel).child(confirm)),
            )
    }
}
