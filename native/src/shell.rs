//! What the window holds: the sidebar, and beside it what is shown, a chat or a page (`shown.rs`). Each
//! is a screen of its own area (native/SCREENS.md); the shell only says where they go, by `Nav`, and
//! lays over them what any of them opens.
mod shown;

use self::shown::Shown;
pub use self::shown::page_width;
#[cfg(test)]
use crate::chat::ChatPage;
use crate::{
    look,
    look::HasLook,
    model::{HasModel, Phase as Opened},
    sidebar::Sidebar,
    ui::TextStyles,
    usage, window as app_window,
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, ParentElement, Render, StyleRefinement, Styled, Window, div, prelude::*, px,
};

pub struct Shell {
    sidebar: Entity<Sidebar>,
    shown: Entity<Shown>,
    /// How often what it shows was drawn anew.
    drawn: u64,
    focus: FocusHandle,
}

impl Shell {
    #[cfg(test)]
    pub fn chat<'a>(&self, cx: &'a App) -> &'a Entity<ChatPage> {
        self.shown.read(cx).chat()
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        usage::start(cx);
        cx.observe_window_activation(window, |_, window, cx| {
            let rounds = cx.model().rounds.clone();
            let active = window.is_window_active();
            rounds.update(cx, |rounds, cx| rounds.activated(active, cx));
            if active {
                // Its user may have turned the system's animations off or on meanwhile.
                gpui_kit::base::apply_system_reduce_motion(cx);
            }
        })
        .detach();
        cx.on_focus_lost(window, |shell, window, cx| shell.keep_keyboard(window, cx))
            .detach();
        Self {
            sidebar: cx.new(|cx| Sidebar::new(window, cx)),
            shown: cx.new(|cx| Shown::new(window, cx)),
            drawn: 0,
            focus: cx.focus_handle(),
        }
    }

    /// What had the keyboard is gone. What takes its place takes that within a frame, as a menu gives
    /// it back; where nothing does, what was around it has it, as in a page: Tab goes on from there,
    /// and the window's keys are still heard.
    fn keep_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        let around = window.focus_lost_restore_target(cx);
        let own = self.focus.clone();
        // What has it by then may be of a place that does not show yet.
        fn once_shown(
            shown: Entity<Shown>,
            window: &mut Window,
            then: impl FnOnce(&mut Window, &mut App) + 'static,
        ) {
            window.on_next_frame(move |window, cx| match shown.read(cx).stands() {
                true => once_shown(shown, window, then),
                false => window.on_next_frame(then),
            });
        }
        once_shown(self.shown.clone(), window, move |window, cx| {
            // Whoever has it stands in the window, whose own context is around everything.
            let is_lost = |window: &Window| window.context_stack().is_empty();
            for next in around.iter().chain([&own]) {
                if is_lost(window) {
                    next.focus(window, cx);
                }
            }
        });
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("shell");
        look::follow(window, cx);
        let look = cx.look();
        let nav = cx.model().nav.clone();
        let place = nav.read(cx).place().clone();
        let over: Vec<AnyView> = nav.read(cx).over().map(|(_, view)| view.clone()).collect();
        let opening = *cx.model().workspace.read(cx).phase() == Opened::Opening;
        let stands = !opening
            && self
                .shown
                .update(cx, |shown, cx| shown.follow(&place, window, cx));
        // The parts of it are kept by themselves (`ui::kept`).
        self.drawn += u64::from(!stands);
        let beside = StyleRefinement::default().flex_1().min_w(px(0.)).h_full();
        let shown = self.shown.clone().cached_while(beside, self.drawn);
        div()
            .size_full()
            .relative()
            .flex()
            .bg(look.bg_sidebar)
            .interface_text(&look)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                if shell.focus.is_focused(window) && cx.model().nav.read(cx).chat().is_some() {
                    let chat = shell.shown.read(cx).chat().clone();
                    chat.update(cx, |chat, cx| chat.take_key(&event.keystroke, window, cx));
                }
            }))
            .child(self.sidebar.clone())
            .child(shown.stands(stands))
            .children(over)
            .child(app_window::counts_input())
    }
}
