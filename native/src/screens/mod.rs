//! Screens (docs/MIGRATION-2.0.md, ticket 11): the pages agents keep for the user, their commands and
//! jobs, and the groups they are kept in.
//!
//! The computer that runs a screen's commands keeps it, and is asked for everything about it
//! (calls.rs). What each computer has is held in shelves.rs, for the list at the side (tree/, by the
//! rules of groups.rs) and the page of a screen (page.rs, drawn by head.rs), whose own page asks for
//! things through bridge.rs. What can be done with one is in one menu (menus.rs and changes.rs), and
//! its jobs show in another (jobs.rs and output.rs).
mod bridge;
mod calls;
mod changes;
mod groups;
mod head;
mod jobs;
mod menus;
mod output;
mod page;
mod shelves;
#[cfg(test)]
mod tests;
mod tree;

pub use page::page;
pub use tree::scrolled_by;

use crate::{
    kit::{El, el, icon},
    sidebar,
};
use gpui_kit::{AnyElement, App, Context, IntoElement as _, SharedString, Window};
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
    page::listed(id, cx).map_or_else(SharedString::default, |listed| listed.title)
}

/// The icon the screen `id` is shown by.
pub fn icon_of(id: &str, cx: &App) -> SharedString {
    let listed = page::listed(id, cx).unwrap_or_default();
    listed.glyph().to_owned().into()
}

/// Whether a job runs for the screen `id`.
pub fn works(id: &str, cx: &App) -> bool {
    page::listed(id, cx).is_some_and(|listed| listed.running > 0)
}

/// The screens of every computer in their groups, as the list at the side holds them, or what stands in
/// their place: that they are being read, that there are none, or what could not be read.
pub fn tree(window: &mut Window, cx: &mut App) -> AnyElement {
    let search = sidebar::search(cx);
    found(&search, window, cx)
}

/// A quiet line that says `text`, read aloud by its `role`.
fn quiet(role: &str, text: impl Into<SharedString>) -> El {
    let text = text.into();
    el("p.none").role(role).says(text.clone()).child(text)
}

/// What the entries under it in a menu are.
fn over(text: &'static str) -> El {
    el("h5").role("heading").says(text).child(text)
}

/// The list is open for as long as this is kept.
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
    let shelves = Shelves::of(cx);
    let shown = shelves.read(cx);
    let (nothing, reads) = (shown.tree(search, cx).is_empty(), shown.is_loading());
    let problems = shown.problems(cx).into_iter().map(|problem| {
        let (computer, error) = (problem.computer, problem.error);
        format!("Could not read the screens of {computer}: {error}")
    });
    let whole = el("div");
    let whole = if !nothing {
        let tree = Tree::of(cx);
        tree.update(cx, |tree, cx| tree.look_for(search, cx));
        whole.put(tree)
    } else if reads {
        whole.child(quiet("status", "Reading screens…").class("in-group"))
    } else {
        let (glyph, says) = match search.trim().is_empty() {
            true => ("layout-dashboard", "No screens"),
            false => ("search", "Nothing found"),
        };
        let empty = el("div.empty").key("screens/empty");
        let says = el("p").role("status").says(says).child(says);
        whole.child(empty.child(icon(glyph, 20.)).child(says))
    };
    let problems = problems.map(|says| quiet("alert", says).class("in-group"));
    whole.children(problems).into_any_element()
}
