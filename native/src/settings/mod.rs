//! Settings: a list of pages, with a field to find one by, and the page that is chosen. Each part of a
//! page is a view of its own, which draws itself again alone.
mod about;
mod app_updates;
mod auto_compact;
mod background;
mod changelog;
mod cli_updates;
mod instructions;
mod look;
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
pub use new_chats::{include, takes_new_chats};
pub use notifications::{Tells, tells_of};
#[cfg(test)]
pub use own::Own;
pub use own::own_window;
pub use parts::shows;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub use played::Played;

use crate::{
    administration::{self, Administration},
    connections, frame,
    kit::{Child, El, el, icon, scrolled_by, standing, typed},
    model::{HasModel, Place},
    palette::{SETTINGS, single},
    ui::{container_width_of, draws, made_of},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, ElementId, Entity, IntoElement, Pixels, Render,
    ScrollHandle, SharedString, Window,
    base::input::{InputEvent, InputState},
    px,
};
use std::collections::HashMap;

/// A page of the list: its id, its name, its icon, and the words it is found by beside its name.
type Page = (&'static str, &'static str, &'static str, &'static str);
/// A part of a page, by its name.
type Part = (&'static str, AnyView);

/// How wide what a page holds is at most (`.settings .narrow`).
const WIDEST: f32 = 620.;

/// Everything the page shows.
pub struct Settings {
    find: Entity<InputState>,
    /// The pages that were shown, each with how far it is scrolled.
    pages: HashMap<&'static str, (Vec<Part>, ScrollHandle)>,
    /// The card of the relay's private workspaces, once the page it is on was shown.
    administration: Option<Entity<Administration>>,
}

/// The page, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Settings::new(window, cx)).into()
}

/// The window goes to a page of it again: what that shows is asked for before it does, as when it is made.
pub fn comes_back(page: &AnyView, window: &mut Window, cx: &mut App) {
    if let Ok(page) = page.clone().downcast::<Settings>() {
        page.update(cx, |page, cx| drop(page.page(window, cx)));
    }
}

/// The parts of the page `id`.
fn parts_of(id: &str, window: &mut Window, cx: &mut App) -> Vec<Part> {
    match id {
        "agents" => vec![
            ("new-chats", new_chats::NewChats::new(cx).into()),
            ("compaction", auto_compact::Compaction::new(cx).into()),
            ("instructions", instructions::Both::new(window, cx).into()),
        ],
        "look" => vec![("look", look::Looks::new(cx).into())],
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
            ("updates", AppUpdates::new(window, cx).into()),
            ("about", about::About::new(cx).into()),
        ],
        _ => vec![("accounts", connections::accounts(window, cx))],
    }
}

/// The pages whose name or words hold `sought`, or where none do those with a setting whose name does.
fn found(sought: &str) -> Vec<&'static Page> {
    let sought = sought.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&sought);
    let pages = |holds: &dyn Fn(&Page) -> bool| -> Vec<&'static Page> {
        SETTINGS.iter().filter(|page| holds(page)).collect()
    };
    let named = pages(&|(_, name, _, words)| holds(name) || holds(words));
    if !named.is_empty() {
        return named;
    }
    pages(&|(id, ..)| single().any(|(name, on)| on == *id && holds(name)))
}

impl Settings {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (nav, mut shown) = (cx.model().nav.clone(), Self::now(cx));
        cx.observe(&nav, move |_, _, cx| {
            let before = std::mem::replace(&mut shown, Self::now(cx));
            if shown != before {
                cx.notify();
            }
        })
        .detach();
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find a setting"));
        cx.subscribe(&find, |_, find, told, cx| {
            if !matches!(told, InputEvent::Change) {
                return;
            }
            // The first that is found shows, where the one that shows is none of them.
            let found = found(&find.read(cx).value());
            let now = Self::now(cx);
            if let Some((first, ..)) = found.first()
                && !found.iter().any(|(id, ..)| *id == now)
            {
                crate::frame::go_setting(*first, cx);
            }
            cx.notify();
        })
        .detach();
        let mut page = Self {
            find,
            pages: HashMap::new(),
            administration: None,
        };
        // What it shows first asks for that at once.
        page.page(window, cx);
        page
    }

    fn now(cx: &App) -> &'static str {
        let chosen = cx.model().nav.read(cx).page(&Place::Settings);
        let known = SETTINGS.iter().find(|(id, ..)| *id == chosen.as_ref());
        known.map_or("accounts", |(id, ..)| id)
    }

    /// The page that shows, made as it does for the first time.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Vec<Part>, ScrollHandle) {
        let now = Self::now(cx);
        if now == "data" && self.administration.is_none() {
            let card = administration::card(window, cx);
            cx.observe(&card, |_, _, cx| cx.notify()).detach();
            self.administration = Some(card);
        }
        let made = self
            .pages
            .entry(now)
            .or_insert_with(|| (parts_of(now, window, cx), ScrollHandle::new()));
        made.clone()
    }

    fn list(&self, now: &str, cx: &App) -> El {
        let found = found(&self.find.read(cx).value());
        let none = found
            .is_empty()
            .then(|| el("p.none").child("Nothing found."));
        let entries = found.into_iter().map(|(id, name, glyph, _)| {
            el("button")
                .key(SharedString::from(format!("setting/{id}")))
                .class_if(*id == now, "on")
                .selected(*id == now)
                .child(icon(glyph, 16.))
                .child(*name)
                .press(move |_, _, cx| frame::go_setting(*id, cx))
        });
        el("nav")
            .says("Settings")
            .child(
                el("input.field")
                    .key("find-setting")
                    .child(typed(&self.find, "Find a setting")),
            )
            .children(entries)
            .children(none)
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
        let now = Self::now(cx);
        let (mut parts, scroll) = self.page(window, cx);
        let card = self.administration.as_ref();
        if let Some(card) = card.filter(|card| now == "data" && card.read(cx).shows()) {
            parts.push(("administration", card.clone().into()));
        }
        // Beside the list of pages, or under it on a phone.
        let phone = frame::Fit::of(window).phone();
        let expected = frame::page_wide(window, cx) - if phone { 28. } else { 280. };
        let id = ElementId::from("settings");
        let (wide, measures) = container_width_of(&id, px(expected), window, cx);
        let wide = wide.min(px(WIDEST));
        let name = SETTINGS
            .iter()
            .find(|(id, ..)| *id == now)
            .map_or("", |own| own.1);
        let parts: Vec<Child> = parts
            .into_iter()
            .map(|part| Self::slides(part, wide, cx))
            .collect();
        let column = el("div.narrow")
            .key(SharedString::from(format!("setting/{now}/page")))
            .child(el("h3").child(name))
            .children(parts);
        let column = el("div").put(measures).child(column);
        let page = el("div.page.settings")
            .child(self.list(now, cx))
            .child(column);
        let scrolls = SharedString::from(format!("settings/{now}/scroll"));
        el("div.view")
            .key("settings")
            .child(frame::page_head(
                "Settings",
                Some("settings"),
                Vec::new(),
                window,
                cx,
            ))
            .child(scrolled_by(scrolls, &scroll, page, window, cx))
    }
}
