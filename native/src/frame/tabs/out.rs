//! What tells of the tabs out of sight, over the end of the strip they are at: how many those are, and
//! the light of one that asks for its reader. A press lists them by their names.
use super::{Shows, close, open, shows};
use crate::{
    kit::{Child, El, Press, close_menu, el, ib, icon, item, many, menu, middle, open_menu},
    model::{HasModel, Tab},
    sidebar::{Light, LightState},
};
use gpui_kit::{App, InteractiveElement as _, Window};

/// An end of the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Before,
    After,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Before, Self::After];

    /// Where they are, for whoever does not see that.
    fn says(self) -> &'static str {
        match self {
            Self::Before => "to the left",
            Self::After => "to the right",
        }
    }

    /// What tells of those at this end is known by, and their list.
    fn key(self) -> &'static str {
        match self {
            Self::Before => "tabs-before",
            Self::After => "tabs-after",
        }
    }
}

/// The light of the one its reader is to look at first, of the `lights` of those out of sight: one that needs
/// them, or else one that ended with something they have not seen.
fn calls(lights: &[Option<Light>]) -> Option<El> {
    let lights = || lights.iter().flatten();
    let is_done = |light: &&Light| light.state == Some(LightState::Done);
    let needs = lights().find(|light| light.needs());
    needs.or_else(|| lights().find(is_done))?.draw()
}

/// What counts the tabs `ids` at an end of the strip, with nothing but their number where it is `tight`.
pub fn counted(side: Side, ids: Vec<u64>, lights: &[Option<Light>], tight: bool, cx: &App) -> El {
    let menu = open_menu(cx);
    let is_open = menu.is_some_and(|menu| menu.read(cx).kind() == side.key());
    let (before, after) = (side == Side::Before, side == Side::After);
    let count = ids.len();
    let says = many(count, "more tab", "more tabs");
    let button = el("button.tt-more")
        .key(side.key())
        .attr("aria-haspopup", "menu")
        .expanded(is_open)
        .says(format!("{says} {}", side.says()))
        .title(says)
        // What drags the window lies behind it.
        .occlude()
        .children(before.then(|| icon("chevron-left", 13.)))
        .children(calls(lights))
        .child(count.to_string())
        .children(after.then(|| icon("chevron-right", 13.)))
        .press(move |press, window, cx| list(side, ids.clone(), press, window, cx));
    let end = el("div.tt-end")
        .may_cover("It counts the tabs that are scrolled under it")
        .class_if(after, "last")
        .class_if(tight, "bare")
        .child(button);
    match side {
        // It lies over what closes the tab beneath it.
        Side::Before => end.occlude(),
        Side::After => end,
    }
}

/// Lists the tabs `ids`, which are those that were out of sight as it opens.
fn list(side: Side, ids: Vec<u64>, press: &Press, window: &mut Window, cx: &mut App) {
    let menu = menu(side.key(), press).label(format!("Tabs {}", side.says()));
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
    let Shows {
        mark, name, end, ..
    } = shows(&tab.place, cx);
    let (id, place) = (tab.id, tab.place.clone());
    let closes = format!("Close {name}");
    let words = el("span").child(name.clone()).into();
    let whole = [Some(mark), Some(words), end].into_iter().flatten();
    let entry = item(name)
        .on(on)
        .whole(whole.collect())
        .press(move |window, cx| open(place.clone(), window, cx));
    let whole = el("div.tl").key(("tab-line", id)).child(entry).child(
        ib("x", "Close")
            .says(closes)
            .class("tl-x")
            .key(("close-line", id))
            .press(move |_, _, cx| close(id, cx)),
    );
    middle(whole, move |_, cx| close(id, cx)).into()
}
