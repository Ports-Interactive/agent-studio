//! The minute before the computer turns off, which Cancel ends.
use super::shutdown::{Shutdown, State, time_left};
use crate::kit::{dialog, el, go, soft};
use gpui_kit::{Context, Entity, FocusHandle, IntoElement, Render, Window};

pub struct Countdown {
    shutdown: Entity<Shutdown>,
    /// Cancel has the keyboard, so that a key pressed by chance keeps the computer on.
    cancel: FocusHandle,
}

impl Countdown {
    /// What it lies over the window as.
    pub const NAME: &str = "shutdown";

    pub fn new(shutdown: &Entity<Shutdown>, cx: &mut Context<Self>) -> Self {
        cx.observe(shutdown, |_, _, cx| cx.notify()).detach();
        Self {
            shutdown: shutdown.clone(),
            cancel: cx.focus_handle().tab_stop(true),
        }
    }
}

impl Render for Countdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.shutdown.read(cx).state();
        let now = cx.background_executor().now();
        let left = match state {
            State::Counting { until } => time_left(until, now),
            _ => "0:00".to_owned(),
        };
        // The computer is turning off: nothing is left to cancel.
        let asked = state == State::Shutting { asked: true };
        let (cancels, escapes, shuts) = (
            self.shutdown.clone(),
            self.shutdown.clone(),
            self.shutdown.clone(),
        );
        let count = el("div.count").child(el("b").child(left)).child(
            el("p").child("Every chat has finished. Unsaved work in other apps will be lost."),
        );
        dialog(Self::NAME, "Shutting down")
            .size("small")
            .quiet()
            .busy(asked)
            .first(&self.cancel)
            .on_close(move |_, cx| escapes.update(cx, |own, cx| own.cancel(cx)))
            .child(count)
            .foot(
                soft("Shut down now")
                    .key("shutdown-now")
                    .disabled(!matches!(state, State::Counting { .. }))
                    .press(move |_, _, cx| shuts.update(cx, |own, cx| own.now(cx))),
            )
            .foot(
                go("Cancel")
                    .key("shutdown-cancel")
                    .focused_by(&self.cancel)
                    .disabled(asked)
                    .press(move |_, _, cx| cancels.update(cx, |own, cx| own.cancel(cx))),
            )
            .draw(window, cx)
    }
}
