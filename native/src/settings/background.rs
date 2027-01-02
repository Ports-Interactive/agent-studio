//! Whether the app runs on as its window closes, whether it starts with the computer, and whether its user
//! shows as active meanwhile.
use super::{
    own::own,
    parts::{alert, section},
};
use crate::{active, kit::switch, model::HasModel};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};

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
        let behavior = self.behavior.clone();
        let name = match behavior.menu_bar {
            true => "Keep running in the menu bar",
            false => "Keep running in the tray",
        };
        let usable = behavior.unavailable.is_none();
        let keeps = cx.processor(|card: &mut Self, enabled, _, cx| {
            let result = own(cx).keep_running(enabled, cx);
            card.changed(result, cx);
        });
        let on = behavior.close_to_tray && usable;
        let keeps = switch(name, behavior.unavailable.clone(), on, usable, keeps);
        let name = match cfg!(target_os = "macos") {
            true => "Start when I sign in",
            false => "Start with Windows",
        };
        let starts = behavior.starts.map(|starts| {
            let start = cx.processor(|card: &mut Self, enabled, _, cx| {
                let result = own(cx).start_with_computer(enabled, cx);
                card.changed(result, cx);
            });
            switch(name, None, starts, true, start).key("start-with-computer")
        });
        let shows = active::OFFERED.then(|| {
            // Why it could not be kept stands in the note's place, so that nothing moves as that comes and goes.
            let unkept = cx.model().device.read(cx).trouble.clone();
            let note = "Screen stays on and unlocked. Lock it, and you show as away";
            let note = unkept.unwrap_or_else(|| note.into());
            let on = active::is_chosen(cx);
            let choose = |on, _: &mut Window, cx: &mut App| active::choose(on, cx);
            switch(active::NAME, Some(note), on, true, choose).key("show-as-active")
        });
        section("background")
            .child(keeps.key("close-to-tray"))
            .children(starts)
            .children(shows)
            .children(self.error.clone().map(alert))
    }
}
