//! What the window holds, laid out by the frame (`frame/`, docs/standards/native-window.md): the
//! sidebar in its box, the tabs above, and the page on its sheet with the side panel beside it. Each
//! is a view of its own area; the shell only says where they go and lays over them what any of them
//! opens.
mod shown;

use self::shown::Shown;
#[cfg(test)]
use crate::chat::ChatPage;
use crate::{
    composer, customize,
    frame::{self, Fit, TopTabs, keys},
    kit::{self, El, el, grip},
    look::{
        self, HasLook,
        arranged::{Edge, SideKind},
    },
    model::{HasModel, Place},
    now, panel,
    panels::SidePanels,
    sidebar::{self, Sidebar},
    usage, window as app_window,
};
use agent_studio_markup::stays_out_of_view;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, Pixels, Point, Render, Window,
};

/// How wide the sidebar was made at first, and the least it can be: narrower, it shows prints alone.
const SIDE: f32 = 284.;
const SIDE_LEAST: f32 = 200.;
const SIDE_FOLDS: f32 = 150.;

pub struct Shell {
    sidebar: Entity<Sidebar>,
    tabs: Entity<TopTabs>,
    shown: Entity<Shown>,
    focus: FocusHandle,
    /// Where macOS draws the window's own buttons.
    buttons: Option<Point<Pixels>>,
}

impl Shell {
    #[cfg(test)]
    pub fn chat<'a>(&self, cx: &'a App) -> &'a Entity<ChatPage> {
        self.shown.read(cx).chat()
    }

    /// See `Shown::forgets`.
    #[cfg(test)]
    pub fn forgets(&self, cx: &mut App) {
        self.shown.update(cx, |shown, _| shown.forgets());
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        usage::start(cx);
        keys::follow(cx);
        now::feed(cx);
        // What a reply makes opens beside its chat, whether the window has shown a panel by then or not.
        SidePanels::of(cx);
        let frame = cx.model().frame.clone();
        cx.observe(&frame, |_, _, cx| cx.notify()).detach();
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
        let nav = cx.model().nav.clone();
        cx.observe_in(&nav, window, |shell, nav, window, cx| {
            // The message box goes with its chat, and nothing in Settings takes the keyboard after it. Found lost only once
            // that shows, all of it would be drawn a second time for the window to have it.
            let leaves = *nav.read(cx).place() == Place::Settings;
            if leaves && composer::has_keyboard(window, cx) {
                shell.focus.clone().focus(window, cx);
            }
        })
        .detach();
        Self {
            sidebar: cx.new(|cx| Sidebar::new(window, cx)),
            tabs: cx.new(TopTabs::new),
            shown: cx.new(|cx| Shown::new(window, cx)),
            focus: cx.focus_handle(),
            buttons: None,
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
                    // Nothing its reader did asks for another part of the page.
                    stays_out_of_view(next, window, cx);
                    next.focus(window, cx);
                }
            }
        });
    }

    /// The sidebar, or the list over the page, with the edge that makes it wider.
    fn side(&self, fit: Fit, window: &mut Window, cx: &mut Context<Self>) -> El {
        let own = cx.own();
        let kind = frame::side_kind(cx);
        let hidden = kind == SideKind::Hidden;
        let at = match kind {
            SideKind::Rail => frame::RAIL,
            _ => own.side.width,
        };
        // The list of Settings stands there whatever else does, and is no list of prints.
        let of_settings = *cx.model().nav.read(cx).on_screen() == Place::Settings;
        let edge = (!fit.phone() && !hidden).then(|| {
            let least = if of_settings { SIDE_LEAST } else { frame::RAIL };
            let bounds = [least, frame::most_side(fit).max(least)];
            grip("sidebar", at, bounds, SIDE, move |to, cx| {
                look::drift(cx, |own| match to < SIDE_FOLDS {
                    _ if of_settings => own.side.width = to.max(SIDE_LEAST),
                    true => own.side.kind = SideKind::Rail,
                    false => {
                        own.side.kind = SideKind::List;
                        own.side.width = to.max(SIDE_LEAST);
                    }
                });
            })
            .flip(own.side.at == Edge::Right)
            .draw(window, cx)
        });
        let own = el("div.side-box").key("side-box");
        let own = match hidden && !fit.phone() {
            // It lies over the page, whose head would take the presses on what is in it for the window's.
            true => own.class("drawer").occlude(),
            false => own,
        };
        own.put(Sidebar::in_box(&self.sidebar, window, cx))
            .children(edge)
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
        look::goes_by_edges(cx);
        keys::follow(cx);
        self.shown.update(cx, |shown, cx| shown.turn(window, cx));
        frame::mac_buttons::follow(&mut self.buttons, window, cx);
        let fit = Fit::of(window);
        let (deep, drawer) = {
            let frame = cx.model().frame.read(cx);
            (frame.deep, frame.drawer)
        };
        let phone = fit.phone();
        let shows_side = match phone {
            true => !deep,
            false => drawer || frame::side_kind(cx) != SideKind::Hidden,
        };
        let tabbed = frame::tabbed(window, cx);
        let nav = cx.model().nav.clone();
        let over: Vec<AnyView> = nav.read(cx).over().map(|(_, view)| view.clone()).collect();
        let side = shows_side.then(|| self.side(fit, window, cx));
        let sheet = (!phone || deep).then(|| {
            let main = el("main.main").key("main").put(self.shown.clone());
            let (beside, covers) = panel::side_box(window, cx).unzip();
            el("div.sheet")
                .key("sheet")
                .class_if(beside.is_some() && !fit.slim(), "with-panel")
                // The panel ends the head it lies over, whose own window buttons nobody can see then.
                .class_if(covers == Some(true), "covered")
                .child(main)
                .children(beside)
                .children(customize::beside(window, cx))
        });
        let win = el("div.win")
            .key("win")
            .class_if(!shows_side, "no-side")
            .children(side)
            .children(tabbed.then(|| TopTabs::bar(&self.tabs, window, cx)))
            .children(sheet);
        let page = kit::page(cx)
            .attr_if(tabbed, "data-tabs")
            .attr_if(phone, "data-phone");
        let page = match phone {
            true => page.attr("data-frame", "full"),
            false => page,
        };
        let page = page
            .track_focus(&self.focus)
            .on_action(keys::heard)
            .capture_key_down(|event: &KeyDownEvent, _, cx| {
                if keys::pressed(event, cx) {
                    cx.stop_propagation();
                }
            })
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                let shows_chat = cx.model().nav.read(cx).of_chat().is_some();
                if shows_chat && shell.focus.is_focused(window) {
                    let chat = shell.shown.read(cx).chat().clone();
                    chat.update(cx, |chat, cx| chat.take_key(&event.keystroke, window, cx));
                }
                if keys::left_over(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(win);
        let page = over.into_iter().fold(page, El::put);
        page.put(sidebar::peeks(cx))
            .put(kit::over(cx))
            .put(app_window::counts_input())
            .put(keys::side_button())
    }
}
