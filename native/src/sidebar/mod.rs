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
mod peek;
mod pins;
mod reorder;
mod rows;
mod sessions;
mod shutdown;
mod signs;
mod snoozes;
mod state;
mod subchats;
mod top;
mod watch;
mod wire;

pub use actions::{bring_back, can_archive, dismiss, end_snooze, go_on, pin, pinned, snoozed, stay};
pub use deletion::{ask_to_delete, delete_chats};
pub use lights::{
    Light, active_chats, State as LightState, next_that_needs, of as light_of, of_flow as flow_light_of, step,
};
pub use lines::Standing;
pub use menus::of_chat as chat_menu;
pub use rows::{Used, used};
pub use opening::begin;
pub use snoozes::Standing as Snoozed;
pub use watch::look_again;

use crate::{
    composer, customize,
    frame::{self, Fit, RAIL},
    kit::{El, el, ib, kept, scrolled},
    look::{HasLook, arranged::SideKind},
    model::{HasModel, Start},
    ui::{Drags as _, draws},
};
use flights::Flights;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, InteractiveElement as _, IntoElement,
    KeyBinding, Render, SharedString, Window, actions, px,
};
use list::List;
use state::{Scope, lists};
use std::{cell::RefCell, rc::Rc};
pub use top::{brand, list_of, lit};

/// Has the list `list` stand in the sidebar.
pub fn show_list(list: crate::look::arranged::List, cx: &mut App) {
    lists(cx).update(cx, |lists, cx| lists.show_list(list, cx));
}

actions!(sidebar, [NewConversation]);

/// The icons models chose for folders.
pub fn folder_icons(cx: &mut App) -> crate::model::folder_icons::FolderIcons {
    let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
    let board = board.borrow();
    board.icons.clone()
}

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
        let list = cx.new(|cx| List::new(&stage, &tab, window, cx));
        // What it draws around the list goes by these.
        let model = cx.model().clone();
        let shown = lists(cx);
        cx.observe(&shown, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.nav, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.workspace, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.reservations, |_, _, cx| cx.notify()).detach();
        let watched = watch::watch(cx);
        cx.observe(&watched, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |_, _, cx| {
            let watch = watch::watch(cx);
            watch.update(cx, |watch, cx| watch.follow_reader(cx));
        })
        .detach();
        Self {
            list,
            stage: stage.clone(),
            flights: cx.new(|cx| Flights::new(&stage, cx)),
        }
    }

    /// The prints alone, one below another, with what the list has at its top and its foot.
    fn rail(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let shown = cx.model().nav.read(cx).chat().cloned();
        let pegs: Vec<El> = lights::active_chats(cx)
            .into_iter()
            .filter_map(|id| {
                let row = cx.model().workspace.read(cx).row(&id)?.clone();
                let used = used(&row, &row, cx);
                let light = lights::of(&id, cx).draw();
                Some(rows::peg(&id, row.title.clone(), &used, light, shown.as_ref() == Some(&id)))
            })
            .collect();
        let on = *cx.model().nav.read(cx).place() == crate::model::Place::Settings;
        let list = el("div.scroll").child(el("div.rows").children(pegs));
        customize::part(el("aside.side.rail").key("sidebar"), "sidebar", 0, true)
            .drags_window()
            .child(top::logo())
            .child(top::find_button(cx))
            .child(top::plus(cx))
            .child(scrolled("rail", list, window, cx).occlude())
            .child(
                ib("rotate-ccw-clock", "History")
                    .key("rail/history")
                    .occlude()
                    .press(|press, window, cx| menus::past(press, window, cx)),
            )
            .child(
                ib("settings", "Settings")
                    .key("settings")
                    .class_if(on, "is-on")
                    .occlude()
                    .press(|_, _, cx| {
                        let nav = cx.model().nav.clone();
                        nav.update(cx, |nav, cx| nav.toggle(crate::model::Place::Settings, cx));
                    }),
            )
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("sidebar");
        let own = cx.own();
        let phone = Fit::of(window).phone();
        if own.side.kind == SideKind::Rail && !phone {
            return self.rail(window, cx);
        }
        let inner = px(frame::lay(window, cx).side.max(RAIL));
        let foot = kept(
            "sidebar/foot",
            "sidebar/foot",
            inner,
            (own.foot.clone(), cx.model().nav.read(cx).place() == &crate::model::Place::Usage),
            |window, cx| foot::foot(window, cx).into_any_element(),
            window,
            cx,
        );
        let list = self.list.clone();
        customize::part(el("aside.side").key("sidebar"), "sidebar", 0, true)
            .class_if(own.side.kind == SideKind::Hidden && !phone, "drawer")
            .child(top::top(cx))
            .children(own.side.lights.then(|| top::fleet(cx)))
            .child(top::row_of_lists(cx))
            .put(list)
            .children(foot::update(window, cx))
            .child(foot)
            .still(self.flights.clone())
    }
}

#[cfg(test)]
mod tests;
