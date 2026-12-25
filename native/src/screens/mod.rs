//! Screens (docs/MIGRATION-2.0.md, ticket 11): the pages agents keep for the user, their commands and
//! jobs, and the groups they are kept in.
//!
//! The computer that runs a screen's commands keeps it, and is asked for everything about it
//! (calls.rs). What each computer has is held in shelves.rs, for the sidebar's tree (tree/, by the
//! rules of groups.rs) and the page of a screen (page.rs, drawn by bar.rs), whose own page asks for
//! things through bridge.rs. Its jobs show in a dialog of their own (jobs.rs and output.rs).
mod bar;
mod bridge;
mod calls;
mod deletion;
mod groups;
mod jobs;
mod output;
mod page;
mod shelves;
#[cfg(test)]
mod tests;
mod tree;

pub use page::page;
pub use tree::scrolled_by;

use crate::{
    look::HasLook,
    sidebar,
    ui::{TextStyles, aloud, icon, measured},
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use shelves::Shelves;
use tree::Tree;

/// Reads this computer's screens, which the sidebar counts from the start.
pub fn begin(cx: &mut App) {
    Shelves::of(cx);
}

/// How many screens there are, once a computer told of its own.
pub fn count(cx: &App) -> Option<usize> {
    Shelves::get(cx)?.read(cx).count()
}

/// The screens kept on the computer `environment`, as it last listed them, each by its id and title.
pub fn kept(environment: &str, cx: &App) -> Vec<(SharedString, SharedString)> {
    let Some(shelves) = Shelves::get(cx) else {
        return Vec::new();
    };
    let screens = shelves.read(cx).screens();
    let its = screens.filter(|screen| screen.environment_id == environment);
    its.map(|screen| (screen.id.clone(), screen.title.clone()))
        .collect()
}

/// Every screen there is, each with its computer, its id and its name.
pub fn known(cx: &App) -> Vec<(SharedString, SharedString, SharedString)> {
    let model = crate::model::HasModel::model(cx);
    let environments = &model.workspace.read(cx).settings().fleet.environments;
    let all = environments.iter().flat_map(|on| {
        let own = kept(&on.id, cx).into_iter();
        own.map(|(id, name)| (on.id.clone(), id, name))
    });
    all.collect()
}

/// What the screen `id` is called, and nothing where no computer told of it.
pub fn title(id: &str, cx: &App) -> SharedString {
    let shelves = Shelves::get(cx).map(|shelves| shelves.read(cx));
    let listed = shelves.and_then(|shelves| shelves.listed(id));
    listed.map_or_else(SharedString::default, |listed| listed.title.clone())
}

/// Has a computer list `screen` too, for a picture of one that is not there.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn knows(screen: serde_json::Value, cx: &mut App) {
    let shelves = Shelves::of(cx);
    if let Ok(screen) = serde_json::from_value(screen) {
        shelves.update(cx, |shelves, cx| shelves.note(screen, cx));
    }
}

/// The page of the screen `id` while that is open, for who pictures it.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn web_of(id: &str, cx: &App) -> Option<gpui_kit::Entity<crate::web::WebPage>> {
    page::web_of(id, cx)
}

/// The screens of every computer in their groups, as the sidebar's Screens tab lists them, or what
/// stands in their place: that they are being read, that there are none, or what could not be read.
pub fn tree(window: &mut Window, cx: &mut App) -> AnyElement {
    let search = sidebar::search(cx);
    found(&search, window, cx)
}

/// The tab is open for as long as this is kept.
struct Visit;

impl Visit {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shelves = Shelves::of(cx);
        shelves.update(cx, |shelves, cx| {
            shelves.shows = true;
            shelves.refresh_all(cx);
        });
        cx.on_release(move |_, cx| shelves.update(cx, |shelves, _| shelves.shows = false))
            .detach();
        let tree = Tree::of(cx);
        cx.observe_window_activation(window, move |_, window, cx| {
            // A drag whose release goes to another window is put back.
            if !window.is_window_active() {
                tree.update(cx, |tree, cx| tree.let_go(false, cx));
            }
        })
        .detach();
        Self
    }
}

/// As `tree`, of what `search` finds.
fn found(search: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    window.use_keyed_state("screens-tab", cx, Visit::new);
    let look = cx.look();
    let shelves = Shelves::of(cx);
    let shown = shelves.read(cx);
    let (nothing, reads) = (shown.tree(search, cx).is_empty(), shown.is_loading());
    let problems = shown.problems(cx);
    let quiet = |text: SharedString, around: f32| {
        div()
            .px(px(8.))
            .py(px(around))
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .child(aloud(text))
    };
    let content = if !nothing {
        let tree = Tree::of(cx);
        tree.update(cx, |tree, cx| tree.look_for(search, cx));
        tree.into_any_element()
    } else if reads {
        quiet("Reading screens…".into(), 18.).into_any_element()
    } else {
        empty(search.trim().is_empty(), cx)
    };
    let problems = problems.into_iter().map(|problem| {
        let (computer, error) = (problem.computer, problem.error);
        let said = format!("Could not read the screens of {computer}: {error}");
        quiet(said.into(), 4.)
    });
    div()
        .pt(px(4.))
        .pb(px(8.))
        .child(content)
        .children(problems.collect::<Vec<_>>())
        .into_any_element()
}

/// A quiet mark over one short line, where nothing is listed (`SidebarEmpty.svelte`).
fn empty(all: bool, cx: &App) -> AnyElement {
    let look = cx.look();
    let (glyph, text) = match all {
        true => ("layout-dashboard", "No screens"),
        false => ("search-x", "No matches"),
    };
    let tile = div()
        .flex()
        .items_center()
        .justify_center()
        .size(look.control_px(36.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
        .child(icon(glyph, 17.).color(look.text_muted));
    let said = div()
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .weight(500.)
        .text_color(look.text_secondary)
        .child(aloud(text));
    let whole = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .pt(px(32.))
        .pb(px(16.))
        .px(px(12.))
        .child(tile)
        .child(said);
    measured("screens/empty", whole).into_any_element()
}
