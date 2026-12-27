//! What tells of the tabs out of sight, over the end of the strip they are at: how many those are, and
//! the light of one that asks for its reader. A press lists them by their names.
use super::{Shows, close, open, shows};
use crate::{
    kit::{Child, El, Press, close_menu, el, ib, icon, item, many, menu, open_menu},
    model::{HasModel, Place, Tab},
    sidebar::{self, Light, LightState},
    workflows,
};
use gpui_kit::{App, InteractiveElement as _, MouseButton, Window};

/// An end of the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Before,
    After,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Before, Self::After];

    /// What tells of those at this end is known by, and their list.
    fn key(self) -> &'static str {
        match self {
            Self::Before => "tabs-before",
            Self::After => "tabs-after",
        }
    }
}

/// The light of the one of `out` its reader is to look at first: one that needs them, or else one that ended
/// with something they have not seen.
fn calls(out: &[Tab], cx: &mut App) -> Option<El> {
    let mut lights = Vec::new();
    for tab in out {
        let light = match (workflows::made_at(&tab.place, cx), &tab.place) {
            (Some(flow), _) => sidebar::flow_light_of(&flow, cx),
            (None, Place::Chat(id)) => sidebar::light_of(id, cx),
            (None, Place::Workflow(id)) => sidebar::flow_light_of(id, cx),
            _ => continue,
        };
        lights.push(light);
    }
    let is_done = |light: &&Light| light.state == Some(LightState::Done);
    let needs = lights.iter().find(|light| light.needs());
    needs.or_else(|| lights.iter().find(is_done))?.draw()
}

/// What counts the tabs `out` at an end of the strip, with nothing but their number where it is `tight`.
pub fn counted(side: Side, out: &[Tab], tight: bool, cx: &mut App) -> El {
    let ids: Vec<u64> = out.iter().map(|tab| tab.id).collect();
    let menu = open_menu(cx);
    let is_open = menu.is_some_and(|menu| menu.read(cx).kind() == side.key());
    let (before, after) = (side == Side::Before, side == Side::After);
    let says = many(out.len(), "more tab", "more tabs");
    let button = el("button.tt-more")
        .key(side.key())
        .attr("aria-haspopup", "menu")
        .expanded(is_open)
        .says(says.clone())
        .title(says)
        .block_mouse_except_scroll()
        .children(before.then(|| icon("chevron-left", 13.)))
        .children(calls(out, cx))
        .child(out.len().to_string())
        .children(after.then(|| icon("chevron-right", 13.)))
        .press(move |press, window, cx| list(side, ids.clone(), press, window, cx));
    el("div.tt-end")
        .class_if(after, "last")
        .class_if(tight, "bare")
        .child(button)
}

/// Lists the tabs `ids`, which are those that were out of sight as it opens.
fn list(side: Side, ids: Vec<u64>, press: &Press, window: &mut Window, cx: &mut App) {
    let menu = menu(side.key(), press).label("Tabs");
    let menu = match side {
        Side::Before => menu,
        Side::After => menu.ends(),
    };
    menu.open(
        move |window, cx| {
            let nav = cx.model().nav.read(cx);
            let now = nav.tab();
            let tabs = nav.tabs().iter().filter(|tab| ids.contains(&tab.id));
            let tabs: Vec<Tab> = tabs.cloned().collect();
            if tabs.is_empty() {
                window.defer(cx, close_menu);
            }
            let lines = tabs.iter().map(|tab| line(tab, tab.id == now, cx));
            lines.collect()
        },
        window,
        cx,
    );
}

/// A tab in the list: what it shows by its whole name, and what closes it.
fn line(tab: &Tab, on: bool, cx: &mut App) -> Child {
    let Shows { mark, name, end } = shows(&tab.place, cx);
    let (id, place) = (tab.id, tab.place.clone());
    let words = el("span").child(name.clone()).into();
    let whole = [Some(mark), Some(words), end].into_iter().flatten();
    let entry = item(name)
        .on(on)
        .whole(whole.collect())
        .press(move |window, cx| open(place.clone(), window, cx));
    el("div.tl")
        .key(("tab-line", id))
        .on_mouse_down(MouseButton::Middle, |_, window, cx| {
            // A long list must not begin to scroll by it.
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_mouse_up(MouseButton::Middle, move |_, _, cx| close(id, cx))
        .child(entry)
        .child(
            ib("x", "Close")
                .class("tl-x")
                .key(("close-line", id))
                .press(move |_, _, cx| close(id, cx)),
        )
        .into()
}
