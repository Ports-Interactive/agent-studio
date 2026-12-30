//! The sidebar: the wordmark, Agent and Workflow, the search, the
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
mod snoozes;
mod state;
mod subchats;
mod top;
mod waiting;
mod watch;

pub use actions::{
    bring_back, can_archive, dismiss, end_snooze, go_on, open, open_draft, pin, pinned, snoozed,
    stay,
};
pub use deletion::{ask_to_delete, delete_chats};
pub use headings::doing;
pub use lights::{
    Light, State as LightState, active_chats, alone as light_alone, finished, next_that_needs,
    of as light_of, of_flow as flow_light_of, stands_for, step, under, waiting, working,
};
pub use lines::{Gap, Shape, Sizes, Standing};
pub use menus::of_chat as chat_menu;
pub use opening::begin;
pub use peek::peeks;
pub use rows::{Is, Stands, ago, used};
pub use shutdown::shutdown;
pub use state::is_agent_open;
pub use watch::{look_again, reads};

use crate::{
    badge::Waiting,
    composer,
    frame::{self, Fit, RAIL},
    kit::{Child, El, el, ib, kept, scrolled, standing},
    look::{HasLook, arranged::SideKind},
    model::{HasModel, Row, started},
    stops,
    ui::{Drags as _, draws},
};
use flights::Flights;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Global, InteractiveElement as _,
    IntoElement, Pixels, Render, SharedString, StyleRefinement, Styled as _, Window, px,
};
use list::List;
use state::Scope;
pub use state::lists;
use std::{cell::RefCell, hash::Hash, rc::Rc};
pub use top::{brand, list_of, runs, standings};

/// Has the list `list` stand in the sidebar.
pub fn show_list(list: crate::look::arranged::List, cx: &mut App) {
    lists(cx).update(cx, |lists, cx| lists.show_list(list, cx));
}

/// The icons models chose for folders.
pub fn folder_icons(cx: &mut App) -> crate::model::folder_icons::FolderIcons {
    let board = state::board(cx);
    let board = board.borrow();
    board.icons.clone()
}

/// How many chats the agent of `chat` started.
pub fn started(chat: &str, cx: &mut App) -> usize {
    // Whoever shows it hears of another.
    let _ = cx.model().workspace.read(cx);
    state::board(cx).borrow().starters.count(chat)
}

/// The chats the agent of `chat` started itself and goes on with, the oldest first, each with whether it is at
/// work: it replies, or a Monitor or a chat of its own keeps it so.
pub fn started_by(chat: &str, cx: &mut App) -> Vec<(SharedString, bool)> {
    let board = state::board(cx);
    let watch = watch::watch(cx);
    let theirs = board.borrow().starters.from(chat);
    let (watch, workspace) = (watch.read(cx), cx.model().workspace.read(cx));
    let rows = theirs.iter().filter_map(|id| workspace.row(id));
    let own = rows.filter(|row| started::starter(row).is_some_and(|by| by == chat));
    let mut own: Vec<&Row> = own.collect();
    own.sort_by(|one, other| one.created_at.cmp(&other.created_at));
    own.into_iter()
        .map(|row| {
            let works = started::at_work(row) || watch.monitored().contains(&row.id);
            (row.id.clone(), works)
        })
        .collect()
}

/// Moves the chat `id` to History, as its toolbar's button does, and answers whether it moved
/// (`actions::archive`). The button leaves with the chat, so the keyboard goes on in the composer of
/// what shows then: a page has none.
pub fn archive(id: &SharedString, cx: &mut App) -> bool {
    let moved = actions::archive(id, cx);
    if moved && cx.model().nav.read(cx).shows_chat() {
        composer::focus(cx);
    }
    moved
}

/// The chat `id` that shows is gone, with these, as another device deleted them: the first of the list
/// takes its place.
pub fn leaves(id: &SharedString, gone: &[SharedString], cx: &mut App) {
    let next = actions::next_after(id, gone, cx);
    actions::give_way(&crate::model::Place::Chat(id.clone()), next, cx);
}

/// Snoozes the open chat `id` until the app starts again, as its toolbar's button does: one of Active
/// leaves for History as `archive` has it leave, and one that is there stays.
pub fn snooze(id: &SharedString, cx: &mut App) {
    if actions::snooze(id, cx) {
        composer::focus(cx);
    }
}

/// The user stops the reply of the chat `id`: what works for it leaves its place under the row for that.
pub fn stops(id: &SharedString, cx: &mut App) {
    state::acts_on(&[state::under_key(id)], cx);
}

/// The user does something to these chats, drafts, workflows or runs, for which they leave their places in
/// the lists.
pub fn acts_on(ids: &[SharedString], cx: &mut App) {
    state::acts_on(ids, cx);
}

/// Shows where the lists have the chat: for one that was forked or imported.
pub fn show(chat: &SharedString, cx: &mut App) {
    lists(cx).update(cx, |lists, cx| lists.reveal(chat, cx));
}

/// Shows the list of screens, as `/screens` does.
pub fn show_screens(cx: &mut App) {
    lists(cx).update(cx, |lists, cx| lists.show(Scope::Screens, cx));
}

/// All that waits for the user, by whether they have read it, which the badge on the app's icon shows. Whoever shows it
/// observes this.
pub fn waiting_chats(cx: &mut App) -> Entity<Waiting> {
    watch::watch(cx).read(cx).waiting().clone()
}

/// What tells of what the chats do as it changes.
pub fn pending_watch(cx: &mut App) -> Entity<watch::Watch> {
    watch::watch(cx)
}

pub struct Sidebar {
    stage: flights::Shared,
    /// The tab of the list that shows.
    tab: FocusHandle,
    list: Entity<List>,
    flights: Entity<Flights>,
}

/// Whether the list has more than its room shows at once, which the card beside it hears of.
struct Scrolls(Entity<bool>);

impl Global for Scrolls {}

fn scrolls_of(cx: &mut App) -> Entity<bool> {
    if let Some(Scrolls(scrolls)) = cx.try_global::<Scrolls>() {
        return scrolls.clone();
    }
    let scrolls = cx.new(|_| false);
    cx.set_global(Scrolls(scrolls.clone()));
    scrolls
}

/// Whether the chat `id` is a comparison's, which its first run stands for.
pub fn is_comparison(id: &SharedString, cx: &App) -> bool {
    let comparisons = &cx.model().workspace.read(cx).settings().comparisons;
    let mut runs = comparisons.iter().flat_map(|own| &own.runs);
    runs.any(|run| run.conversation_id == *id)
}

/// Whether the list has more than its room shows at once: a browser then draws what comes after it,
/// as the chat does, on a layer (`ui::layered`).
pub fn scrolls(cx: &mut App) -> bool {
    *scrolls_of(cx).read(cx)
}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stage = Rc::new(RefCell::new(flights::Stage::default()));
        let tab = cx.focus_handle();
        let list = cx.new(|cx| List::new(&stage, &tab, window, cx));
        // What it draws around the list goes by these.
        let model = cx.model().clone();
        let shown = lists(cx);
        cx.observe(&shown, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.nav, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.workspace, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&model.reservations, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&model.computer, |_, _, cx| cx.notify()).detach();
        let watched = watch::watch(cx);
        cx.observe(&watched, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |_, _, cx| {
            let watch = watch::watch(cx);
            watch.update(cx, |watch, cx| watch.follow_reader(cx));
        })
        .detach();
        Self {
            list,
            tab,
            stage: stage.clone(),
            flights: cx.new(|cx| Flights::new(&stage, cx)),
        }
    }

    /// The prints alone, one below another, with what the list has at its top and its foot.
    fn rail(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        self.stage.borrow_mut().pegs.clear();
        // A sub-agent on its page has no print of its own there.
        let shown = cx.model().nav.read(cx).of_chat().cloned();
        let pegs: Vec<El> = lights::active_chats(cx)
            .into_iter()
            .filter_map(|id| {
                let row = cx.model().workspace.read(cx).row(&id)?.clone();
                let used = used(&row, &row, cx);
                let light = lights::of(&id, cx);
                let on = shown.as_ref() == Some(&id);
                let peg = rows::peg(&id, row.title.clone(), &used, &light, on);
                let stage = self.stage.clone();
                Some(peg.lies(move |bounds, _, _| {
                    stage.borrow_mut().pegs.insert(id.clone(), bounds);
                }))
            })
            .collect();
        let on = *cx.model().nav.read(cx).place() == crate::model::Place::Settings;
        let stage = self.stage.clone();
        let list = el("div.scroll").child(el("div.rows").children(pegs));
        let list = list.lies(move |bounds, _, _| stage.borrow_mut().rail = Some(bounds));
        let whole = el("aside.side.rail");
        let above = frame::mac_buttons::above_rail(window, cx);
        let whole = match above > 0. {
            true => whole.style(format!("padding-top:{above}px")),
            false => whole,
        };
        self.lies(whole)
            .drags_window()
            .child(top::logo())
            .child(top::find_button(cx))
            .child(top::plus(cx))
            .child(scrolled("rail", list, window, cx).occlude())
            .child(
                ib("rotate-ccw-clock", "History")
                    .key("rail/history")
                    .occlude()
                    .press(menus::past),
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
            .still(self.flights.clone())
            .still(top::pending(cx))
    }

    /// The sidebar itself, which notes where it lies.
    fn lies(&self, own: El) -> El {
        let stage = self.stage.clone();
        own.key("sidebar")
            .lies(move |bounds, _, _| stage.borrow_mut().side = bounds)
    }
}

/// What stands atop the list, `wide` wide: drawn again as something it reads changes or `of` does, and with each
/// minute, since lights tell how much of a wait is left.
fn atop(
    name: &'static str,
    wide: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut App) -> El + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Child {
    let minute = cx.now() / 60_000;
    let draw = move |_: &mut Window, cx: &mut App| draw(cx).into_any_element();
    kept(name, name, wide, (minute, of), draw, window, cx)
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("sidebar");
        let own = cx.own();
        let phone = Fit::of(window).phone();
        if own.side.kind == SideKind::Rail && !phone {
            return self.rail(window, cx);
        }
        self.stage.borrow_mut().rail = None;
        // On a phone it is all of the window.
        let wide = match phone {
            true => Fit::of(window).wide,
            // Hidden, it lies over the page as wide as it stood beside that.
            false if own.side.kind == SideKind::Hidden => {
                own.side.width.min(frame::most_side(Fit::of(window)))
            }
            false => frame::lay(window, cx).side.max(RAIL),
        };
        let inner = px(wide);
        let foot = kept(
            "sidebar/foot",
            "sidebar/foot",
            inner,
            (
                own.foot.clone(),
                own.meters,
                cx.model().nav.read(cx).place() == &crate::model::Place::Usage,
            ),
            |window, cx| foot::foot(window, cx).into_any_element(),
            window,
            cx,
        );
        let tab = self.tab.clone();
        let clear = frame::mac_buttons::by_list(wide, top::LEAST, window, cx);
        let top = atop(
            "sidebar/top",
            inner,
            (clear.0.to_bits(), clear.1.to_bits()),
            move |cx| top::top(wide, clear, cx),
            window,
            cx,
        );
        let lights = own.side.lights;
        let lights = lights.then(|| atop("sidebar/lights", inner, (), top::fleet, window, cx));
        let tabs = move |cx: &mut App| top::row_of_lists(&tab, cx);
        let tabs = atop("sidebar/lists", inner, (), tabs, window, cx);
        // Drawn again only as what is in it changes, not with what is around it.
        let fills = StyleRefinement::default().w_full().flex_1().min_h(px(0.));
        let list = self.list.clone().cached_while(fills, standing(cx));
        // Not by the sheet's own value, by which every element in it would be worked out again for each width.
        let whole = el("aside.side");
        let whole = match phone {
            true => whole,
            false => whole.adjust(move |style| style.size.width = Some(inner.into())),
        };
        self.lies(whole)
            .class_if(own.side.kind == SideKind::Hidden && !phone, "drawer")
            .child(top)
            .children(lights)
            .child(tabs)
            .put(list)
            .children(foot::update(window, cx))
            .children(stops::coming(cx))
            .child(foot)
            .still(self.flights.clone())
            .still(top::pending(cx))
    }
}

#[cfg(test)]
mod tests;
