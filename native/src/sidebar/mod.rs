//! The sidebar (docs/MIGRATION-2.0.md, ticket 6): the wordmark, Agent and Workflow, the search, the
//! chats of Active and History, the screens, and the buttons at its foot. With it goes what the app
//! follows of its chats whether or not a window shows them: which wait for the user, which finished
//! meanwhile, and what the computer alerts about (watch.rs).
//!
//! `board.rs` works out what the lists hold, `lines.rs` lays it out line by line, and `list.rs`
//! draws the lines near the screen; `actions.rs` is what the user does with a chat.
mod actions;
mod alert_text;
mod alerts;
mod board;
mod countdown;
mod deletion;
mod faces;
mod finished;
mod flights;
mod foot;
mod groups;
mod headings;
mod lights;
mod lines;
mod list;
mod mail;
mod marks;
mod menus;
mod opening;
mod order;
mod pins;
mod reorder;
mod rows;
mod sessions;
mod shutdown;
mod signs;
mod snoozes;
mod state;
mod subchats;
mod tool;
mod top;
mod watch;
mod wire;

pub use actions::{can_archive, dismiss, end_snooze, go_on, pin, pinned, snoozed, stay};
pub use deletion::{ask_to_delete, delete_chats};
pub use lights::{
    Light, State as LightState, next_that_needs, of as light_of, of_flow as flow_light_of, step,
};
pub use rows::{Used, used};
pub use opening::begin;
pub use snoozes::Standing as Snoozed;
pub use watch::look_again;

use crate::{
    composer,
    look::HasLook,
    model::{HasModel, Start},
    ui::{TextStyles as _, draws, kept, layered, measured},
};
use flights::Flights;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, Global, IntoElement, KeyBinding, ParentElement,
    Render, SharedString, StyleRefinement, Styled, Window, actions, div, prelude::*, px,
};
use list::List;
use state::{ModeChanged, Scope, lists};
use std::{cell::RefCell, rc::Rc};
use top::Top;

actions!(sidebar, [NewConversation]);

/// Moves the open chat `id` to History, as its toolbar's button does, and answers whether it moved
/// (`actions::archive`). The button leaves with the chat, so the keyboard goes on in the composer of
/// what shows then.
pub fn archive(id: &SharedString, cx: &mut App) -> bool {
    let moved = actions::archive(id, cx);
    if moved {
        composer::focus(cx);
    }
    moved
}

/// Snoozes the open chat `id` until the app starts again, as its toolbar's button does: one of Active
/// leaves for History as `archive` has it leave, and one that is there stays.
pub fn snooze(id: &SharedString, cx: &mut App) {
    if actions::snooze(id, cx) {
        composer::focus(cx);
    }
}

/// Shows where the lists have the chat, and ends a search: for one that was forked or imported.
pub fn show(chat: &SharedString, cx: &mut App) {
    lists(cx).update(cx, |lists, cx| {
        lists.search_for("", cx);
        lists.reveal(chat, cx);
    });
}

/// Shows the list of screens, as `/screens` does.
pub fn show_screens(cx: &mut App) {
    lists(cx).update(cx, |lists, cx| lists.show(Scope::Screens, cx));
}

/// What the user searches the lists for, or nothing.
pub fn search(cx: &mut App) -> SharedString {
    lists(cx).read(cx).search().clone()
}

/// How many chats wait for the user: the count on the app's icon. It is told as it changes to
/// whatever observes `pending_watch`.
pub fn pending(cx: &mut App) -> usize {
    watch::watch(cx).read(cx).pending()
}

/// What tells of the pending count's changes.
pub fn pending_watch(cx: &mut App) -> Entity<watch::Watch> {
    watch::watch(cx)
}

/// The keys of the sidebar are bound once.
struct Bound;

impl Global for Bound {}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.on_action(|_: &NewConversation, cx| {
        // A dialog over the window is answered first.
        let model = cx.model();
        let covered = model.nav.read(cx).over().next().is_some();
        if model.workspace.read(cx).is_ready() && !covered {
            composer::new_chat(Start::default(), cx);
        }
    });
    let key = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    };
    cx.bind_keys([KeyBinding::new(key, NewConversation, None)]);
}

pub struct Sidebar {
    stage: flights::Shared,
    top: Entity<Top>,
    list: Entity<List>,
    flights: Entity<Flights>,
}

/// What the list of the window's sidebar says of itself.
struct OnScreen(flights::Shared);

impl Global for OnScreen {}

/// Whether the chat `id` is a comparison's, which its first run stands for.
pub fn is_comparison(id: &SharedString, cx: &App) -> bool {
    let comparisons = &cx.model().workspace.read(cx).settings().comparisons;
    let mut runs = comparisons.iter().flat_map(|own| &own.runs);
    runs.any(|run| run.conversation_id == *id)
}

/// Whether the list has more than its room shows at once: a browser then draws what comes after it,
/// as the chat does, on a layer (`ui::layered`).
pub fn scrolls(cx: &App) -> bool {
    let list = cx.try_global::<OnScreen>();
    list.is_some_and(|list| list.0.borrow().scrolls)
}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let stage = Rc::new(RefCell::new(flights::Stage::default()));
        cx.set_global(OnScreen(stage.clone()));
        let tab = cx.focus_handle();
        let top = cx.new(|cx| Top::new(&tab, window, cx));
        let list = cx.new(|cx| List::new(&stage, &tab, window, cx));
        let shown = lists(cx);
        cx.subscribe_in(
            &shown,
            window,
            |sidebar, lists, _: &ModeChanged, window, cx| {
                // A row that opened the other mode's chat leaves with its list: its mode's tab keeps
                // the keyboard.
                let mode = lists.read(cx).mode();
                let within = sidebar.list.read(cx).has_focus(window, cx);
                if within {
                    let tab = sidebar.top.read(cx).mode_focus(mode).clone();
                    tab.focus(window, cx);
                }
            },
        )
        .detach();
        cx.observe_window_activation(window, |_, _, cx| {
            let watch = watch::watch(cx);
            watch.update(cx, |watch, cx| watch.follow_reader(cx));
        })
        .detach();
        Self {
            top,
            list,
            stage: stage.clone(),
            flights: cx.new(|cx| Flights::new(&stage, cx)),
        }
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("sidebar");
        let look = cx.look();
        let width = crate::frame::lay(window, cx).side.max(crate::frame::RAIL);
        // Within the room at either side.
        let inner = px(width - 20.);
        self.top.update(cx, |top, _| top.width = inner);
        let scrolls = self.stage.borrow().scrolls;
        let foot = kept(
            "sidebar/foot",
            "sidebar/foot",
            inner,
            scrolls,
            move |window, cx| {
                let foot = measured("tools", foot::foot(window, cx));
                match scrolls {
                    true => layered(foot).into_any_element(),
                    false => foot.into_any_element(),
                }
            },
            window,
            cx,
        );
        // Drawn again only as something of it changes, however often what is around it is.
        let filling = StyleRefinement::default().size_full();
        let list = AnyView::from(self.list.clone()).cached(filling);
        let top = self.top.clone().kept(inner, 0);
        measured(
            "sidebar",
            div()
                .id("sidebar")
                .interface_text(&look)
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(width))
                .h_full()
                .min_h(px(0.))
                .px(px(10.))
                .bg(look.bg_sidebar)
                .child(top)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h(px(60.))
                        .mx(px(-4.))
                        .child(list),
                )
                .child(foot)
                .child(self.flights.clone()),
        )
    }
}

#[cfg(test)]
mod tests;
