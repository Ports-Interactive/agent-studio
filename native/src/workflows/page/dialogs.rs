//! What asks before a run stops, or a run or a workflow is deleted, with its chats if the user wants
//! (WorkflowView.svelte).
use crate::{
    look::HasLook,
    model::HasModel,
    sidebar,
    ui::{Button, Kind, checkbox, dialog, dialog_actions, dialog_error, dialog_text, spoken},
    workflows::going,
};
use agent_studio_core::workflows::model::CommandKind;
use gpui_kit::{
    App, Context, FontWeight, HighlightStyle, IntoElement, ParentElement, Render, SharedString,
    Styled, StyledText, Window, div, px,
};
use std::rc::Rc;

type Close = Rc<dyn Fn(&mut App)>;

/// What a dialog is about to end.
#[derive(Clone, Debug)]
pub enum Doomed {
    /// A run that goes on, whose replies stop too.
    Stops,
    /// A run and its history, with the chats it started.
    Run { chats: Vec<SharedString> },
    /// A workflow, whose runs stay, with its assistant's chat.
    Workflow { chat: Option<SharedString> },
}

pub struct Deletes {
    id: SharedString,
    title: SharedString,
    doomed: Doomed,
    /// The workflow in whose place the run shows, which shows again once that is gone.
    workflow: Option<SharedString>,
    /// Its chats go with it, unless the user keeps them.
    with_chats: bool,
    busy: bool,
    error: Option<SharedString>,
    close: Close,
}

impl Deletes {
    /// Asks about `id`, called `title`; `close` takes the dialog away.
    pub fn new(
        id: SharedString,
        title: SharedString,
        doomed: Doomed,
        workflow: Option<SharedString>,
        close: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self {
            id,
            title,
            doomed,
            workflow,
            with_chats: true,
            busy: false,
            error: None,
            close: Rc::new(close),
        }
    }

    fn chats(&self) -> Vec<SharedString> {
        match &self.doomed {
            Doomed::Stops => Vec::new(),
            Doomed::Run { chats } => chats.clone(),
            Doomed::Workflow { chat } => chat.iter().cloned().collect(),
        }
    }

    fn act(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (id, stops) = (self.id.clone(), matches!(self.doomed, Doomed::Stops));
        let flows = cx.model().flows.clone();
        let done = flows.update(cx, |flows, cx| match stops {
            true => flows.command(&id, CommandKind::Stop, None, None, cx),
            false => flows.remove(&id, cx),
        });
        let chats = if self.with_chats {
            self.chats()
        } else {
            Vec::new()
        };
        let (close, workflow) = (self.close.clone(), self.workflow.clone());
        cx.spawn(async move |dialog, cx| {
            if let Err(error) = done.await {
                let _ = dialog.update(cx, |dialog, cx| {
                    dialog.busy = false;
                    dialog.error = Some(error.into());
                    cx.notify();
                });
                return;
            }
            // The page of what is gone may be gone by now, and this dialog with it.
            cx.update(|cx| {
                close(cx);
                if stops {
                    return;
                }
                if !chats.is_empty() {
                    sidebar::delete_chats(&chats, cx);
                }
                going::closed(workflow.as_ref(), cx);
            });
        })
        .detach();
    }

    /// What it says, the name of what it is about standing out.
    fn asks(&self, cx: &App) -> impl IntoElement {
        let look = cx.look();
        let (before, after) = match self.doomed {
            Doomed::Stops => ("Stop ", "? Its running replies stop too."),
            Doomed::Run { .. } => ("Delete the run ", " and its history?"),
            Doomed::Workflow { .. } => ("Delete ", "? Its runs stay."),
        };
        let words = SharedString::from(format!("{before}{}{after}", self.title));
        let strong = HighlightStyle {
            font_weight: Some(FontWeight(600.)),
            color: Some(look.text),
            ..HighlightStyle::default()
        };
        let named = before.len()..before.len() + self.title.len();
        let text = StyledText::new(words.clone()).with_highlights([(named, strong)]);
        spoken("asks", words).child(dialog_text(cx).child(text))
    }
}

impl Render for Deletes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, act) = match self.doomed {
            Doomed::Stops => ("Stop run", "Stop run"),
            Doomed::Run { .. } => ("Delete run", "Delete"),
            Doomed::Workflow { .. } => ("Delete workflow", "Delete"),
        };
        let also = match &self.doomed {
            Doomed::Run { chats } if !chats.is_empty() => {
                Some(format!("Also delete its {} chats", chats.len()))
            }
            Doomed::Workflow { chat: Some(_) } => Some("Also delete its chat".to_owned()),
            _ => None,
        };
        let (this, small) = (cx.entity(), cx.look().text_sm);
        let also = also.map(|also| {
            checkbox("also-chats", also, self.with_chats)
                .text(small)
                .apart(px(7.))
                .on_change(move |on, _, cx| {
                    this.update(cx, |dialog, cx| {
                        dialog.with_chats = on;
                        cx.notify();
                    });
                })
        });
        let (closes, cancels) = (self.close.clone(), self.close.clone());
        let error = self.error.clone();
        let actions = dialog_actions(cx)
            .child(
                Button::new("cancel", "Cancel")
                    .disabled(self.busy)
                    .on_click(move |_, _, cx| cancels(cx)),
            )
            .child(
                Button::new("confirm", act)
                    .kind(Kind::Danger)
                    .disabled(self.busy)
                    .on_click(cx.listener(|dialog, _, _, cx| dialog.act(cx))),
            );
        dialog("workflow-dialog", title)
            .busy(self.busy)
            .on_close(move |_, cx| closes(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(self.asks(cx))
                    .children(also)
                    .children(error.map(|error| dialog_error(error, cx)))
                    .child(actions),
            )
    }
}
