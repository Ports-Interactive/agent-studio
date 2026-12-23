//! ShutdownCountdown.svelte: the minute before the computer turns off, which Cancel ends.
use super::shutdown::{Shutdown, State, time_left};
use crate::{
    look::HasLook,
    ui::{Button, Kind, TextStyles, Width, dialog, dialog_actions, icon},
};
use gpui_kit::{
    Context, Entity, FocusHandle, IntoElement, ParentElement, Render, Styled, Window, div, px,
};

pub struct Countdown {
    shutdown: Entity<Shutdown>,
    cancel: FocusHandle,
    /// Cancel took the keyboard, so that a key pressed by chance keeps the computer on.
    focused: bool,
}

impl Countdown {
    /// What it lies over the window as.
    pub const NAME: &str = "shutdown";

    pub fn new(shutdown: &Entity<Shutdown>, cx: &mut Context<Self>) -> Self {
        cx.observe(shutdown, |_, _, cx| cx.notify()).detach();
        Self {
            shutdown: shutdown.clone(),
            cancel: cx.focus_handle(),
            focused: false,
        }
    }
}

impl Render for Countdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let state = self.shutdown.read(cx).state();
        let now = cx.background_executor().now();
        let title = match state {
            State::Counting { until } => format!("Shutting down in {}", time_left(until, now)),
            _ => "Shutting down…".to_owned(),
        };
        if !std::mem::replace(&mut self.focused, true) {
            let cancel = self.cancel.clone();
            window.on_next_frame(move |window, cx| cancel.focus(window, cx));
        }
        // The computer is turning off: nothing is left to cancel.
        let asked = state == State::Shutting { asked: true };
        let close = {
            let shutdown = self.shutdown.clone();
            move |cx: &mut gpui_kit::App| shutdown.update(cx, |shutdown, cx| shutdown.cancel(cx))
        };
        let shutdown = self.shutdown.clone();
        let (cancel, escape) = (close.clone(), close);
        dialog("shutdown", title)
            .width(Width::Small)
            .question()
            .leading(icon("power", 18.).color(look.danger))
            .busy(asked)
            .on_close(move |_, cx| escape(cx))
            .child(
                div()
                    .sized(look.text_base, &look)
                    .leading(look.leading_normal)
                    .text_color(look.text_secondary)
                    .child("All chats finished. Unsaved work in other apps will be lost."),
            )
            .child(
                dialog_actions(cx)
                    .mt(px(22.))
                    .child(
                        Button::new("shutdown-cancel", "Cancel")
                            .track_focus(&self.cancel)
                            .disabled(asked)
                            .on_click(move |_, _, cx| cancel(cx)),
                    )
                    .child(
                        Button::new("shutdown-now", "Shut down now")
                            .kind(Kind::Danger)
                            .disabled(!matches!(state, State::Counting { .. }))
                            .on_click(move |_, _, cx| {
                                shutdown.update(cx, |shutdown, cx| shutdown.now(cx));
                            }),
                    ),
            )
    }
}
