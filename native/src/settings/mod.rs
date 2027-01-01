//! Settings: its pages, one of which shows where a chat stands, and the list of them at the side (`list.rs`). Each part
//! of a page is a view of its own, which draws itself again alone. What Look and behavior shows is Customize's.
mod about;
mod app_updates;
mod auto_compact;
mod background;
mod changelog;
mod cli_updates;
mod instructions;
mod list;
mod new_chats;
mod notifications;
mod own;
mod parts;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
mod played;
mod reservations;
#[cfg(test)]
mod tests;
mod workspace_data;
mod worktrees;

pub use app_updates::AppUpdates;
pub use list::List;
pub use new_chats::{include, takes_new_chats};
pub use notifications::{Tells, tells_of};
pub use own::own_window;
pub use parts::looks_again;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub use played::Played;

use crate::{
    administration, connections, customize, frame,
    kit::{Child, el, scrolled_by, standing},
    model::{HasModel, Place},
    palette::SETTINGS,
    ui::{container_width_of, draws, made_of},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, ElementId, IntoElement, Pixels, Render, ScrollHandle,
    SharedString, Window, px,
};
use std::collections::HashMap;

/// A page of the list: its id, its name, its icon, and the words it is found by beside its name.
type Page = (&'static str, &'static str, &'static str, &'static str);
/// A part of a page, by its name.
type Part = (&'static str, AnyView);

/// How wide what a page holds is at most (`.narrow`), and what stays free at both sides of it (`.page`).
const WIDEST: f32 = 700.;
const BESIDE: f32 = 40.;

/// The pages that were shown, each with how far it is scrolled.
pub struct Settings(HashMap<&'static str, (Vec<Part>, ScrollHandle)>);

/// Which page shows.
fn now(cx: &App) -> &'static str {
    let chosen = cx.model().nav.read(cx).page(&Place::Settings);
    let known = SETTINGS.iter().find(|(id, ..)| *id == chosen.as_ref());
    known.map_or("accounts", |(id, ..)| id)
}

/// The page, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Settings::new(window, cx)).into()
}

/// The parts of the page `id`.
fn parts_of(id: &str, window: &mut Window, cx: &mut App) -> Vec<Part> {
    match id {
        "agents" => vec![
            ("new-chats", new_chats::NewChats::new(cx).into()),
            ("compaction", auto_compact::Compaction::new(cx).into()),
            ("instructions", instructions::Both::new(window, cx).into()),
        ],
        // That one is Customize's.
        "look" => Vec::new(),
        "alerts" => vec![(
            "notifications",
            notifications::Notifications::new(window, cx).into(),
        )],
        "computer" => vec![
            ("background", background::Background::new(cx).into()),
            ("reservations", reservations::Reservations::new(cx).into()),
            ("worktrees", worktrees::Worktrees::new(window, cx).into()),
            ("cli-updates", cli_updates::CliUpdates::new(cx).into()),
        ],
        "data" => vec![
            ("sync", connections::sync(window, cx)),
            (
                "workspace-data",
                workspace_data::WorkspaceData::new(cx).into(),
            ),
        ],
        "about" => vec![
            ("updates", AppUpdates::new(cx).into()),
            ("about", about::About::new(cx).into()),
        ],
        _ => vec![("accounts", connections::accounts(window, cx))],
    }
}

impl Settings {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (nav, mut shown) = (cx.model().nav.clone(), now(cx));
        cx.observe(&nav, move |_, _, cx| {
            let before = std::mem::replace(&mut shown, now(cx));
            if shown != before {
                cx.notify();
            }
        })
        .detach();
        let mut page = Self(HashMap::new());
        // What it shows first asks for that at once.
        page.page(window, cx);
        page
    }

    /// The page that shows, made as it does for the first time.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Vec<Part>, ScrollHandle) {
        let now = now(cx);
        let made = self
            .0
            .entry(now)
            .or_insert_with(|| (parts_of(now, window, cx), ScrollHandle::new()));
        made.clone()
    }

    /// A part of the page, `width` wide, moved as it was drawn while that scrolls, and drawn again as
    /// itself or the settings change: the chats beside those do all the time.
    fn slides((name, view): Part, width: Pixels, cx: &App) -> Child {
        let workspace = cx.model().workspace.clone();
        let settings = workspace.read(cx).settings().number();
        let of = made_of((settings, standing(cx)));
        let part = view.kept(width, of).named(name).slides();
        Child::Any(part.but_for([workspace.entity_id()]).into_any_element())
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("settings");
        let now = now(cx);
        let view = el("div.view").key("settings/page");
        if now == "look" {
            return view.put(customize::page(window, cx));
        }
        let (mut parts, scroll) = self.page(window, cx);
        if now == "data"
            && let Some(card) = administration::card(window, cx)
        {
            parts.push(("administration", card));
        }
        let expected = frame::page_wide(window, cx) - BESIDE;
        let id = ElementId::from("settings");
        let (wide, measures) = container_width_of(&id, px(expected), window, cx);
        let wide = wide.min(px(WIDEST));
        let own = SETTINGS.iter().find(|(id, ..)| *id == now);
        let (name, glyph) = own.map_or(("", "settings"), |own| (own.1, own.2));
        let parts: Vec<Child> = parts
            .into_iter()
            .map(|part| Self::slides(part, wide, cx))
            .collect();
        let column = el("div.narrow")
            .key(SharedString::from(format!("setting/{now}/page")))
            .children(parts);
        let column = el("div").put(measures).child(column);
        let page = el("div.page.settings").child(column);
        let scrolls = SharedString::from(format!("settings/{now}/scroll"));
        let head = frame::page_head(name, Some(glyph), Vec::new(), window, cx);
        view.child(head)
            .child(scrolled_by(scrolls, &scroll, page, window, cx))
    }
}
