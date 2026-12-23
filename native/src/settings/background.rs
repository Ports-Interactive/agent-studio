//! BackgroundSettings.svelte: whether the app runs on as its window closes. Starting with the computer
//! is 2.0's own.
use super::{
    own::own,
    parts::{alert, checkbox_line, status},
};
use crate::ui::{card, checkbox};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString, Window,
};

pub(super) struct Background {
    behavior: super::own::Behavior,
    error: Option<SharedString>,
}

impl Background {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let behavior = own(cx).behavior(cx);
        cx.new(|_| Self {
            behavior,
            error: None,
        })
    }

    /// Shows what is kept, whether or not it could be changed.
    fn changed(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.error = result.err().map(Into::into);
        self.behavior = own(cx).behavior(cx);
        cx.notify();
    }
}

impl Render for Background {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let behavior = &self.behavior;
        let place = if behavior.menu_bar {
            "menu bar"
        } else {
            "system tray"
        };
        let unavailable = behavior.unavailable.clone();
        let keeps = checkbox(
            "close-to-tray",
            format!("Keep running in the {place} when the window closes"),
            behavior.close_to_tray && unavailable.is_none(),
        )
        .disabled(unavailable.is_some())
        .on_change(cx.processor(|card: &mut Self, enabled, _, cx| {
            let result = own(cx).keep_running(enabled, cx);
            card.changed(result, cx);
        }));
        let computer = if cfg!(target_os = "macos") {
            "Start when I sign in"
        } else {
            "Start with Windows"
        };
        let starts = behavior.starts.map(|starts| {
            checkbox("start-with-computer", computer, starts).on_change(cx.processor(
                |card: &mut Self, enabled, _, cx| {
                    let result = own(cx).start_with_computer(enabled, cx);
                    card.changed(result, cx);
                },
            ))
        });
        card("app-window", "Background")
            .child(checkbox_line(keeps))
            .children(unavailable.map(|reason| status(reason, cx)))
            .children(starts.map(checkbox_line))
            .children(self.error.clone().map(|error| alert(error, cx)))
    }
}
