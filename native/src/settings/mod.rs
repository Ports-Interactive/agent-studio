//! Settings (docs/MIGRATION-2.0.md, ticket 13), in the order of 1.x's page (SettingsPage.svelte): how the
//! interface looks on this device, what the app does on this computer, what chats start with, and
//! what the workspace holds. Each card is a view of its own, which draws itself again alone.
mod about;
mod app_updates;
mod appearance;
mod auto_compact;
mod background;
mod changelog;
mod cli_updates;
mod idle_compact;
mod instructions;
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
pub use appearance::appearance_sample;
pub use auto_compact::{AutoCompactPicker, auto_compact_picker};
pub use own::own_window;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub use played::Played;

use crate::{
    administration,
    look::HasLook,
    model::HasModel,
    shell::page_width,
    ui::{container_width, draws, measured, scroll_box},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, IntoElement, ParentElement, Render, Styled, Window,
    div, px,
};

/// Everything the page shows, each card by its name.
pub struct Settings {
    cards: Vec<(&'static str, AnyView)>,
}

/// The card the private workspaces of a relay come before.
const DATA: &str = "workspace-data";
const APPEARANCE: &str = "appearance";

/// The page, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    let cards: Vec<(&'static str, AnyView)> = vec![
        (APPEARANCE, appearance::Appearance::new(window, cx).into()),
        (
            "notifications",
            notifications::Notifications::new(window, cx).into(),
        ),
        ("background", background::Background::new(cx).into()),
        ("reservations", reservations::Reservations::new(cx).into()),
        ("worktrees", worktrees::Worktrees::new(cx).into()),
        ("updates", AppUpdates::new(cx).into()),
        ("cli-updates", cli_updates::CliUpdates::new(cx).into()),
        ("new-chats", new_chats::NewChats::new(window, cx).into()),
        (
            "claude-instructions",
            instructions::Instructions::new(instructions::Of::Claude, window, cx).into(),
        ),
        (
            "codex-instructions",
            instructions::Instructions::new(instructions::Of::Codex, window, cx).into(),
        ),
        ("auto-compact", auto_compact::AutoCompact::new(cx).into()),
        ("idle-compact", idle_compact::IdleCompact::new(cx).into()),
        (DATA, workspace_data::WorkspaceData::new(cx).into()),
        ("about", about::About::new(cx).into()),
    ];
    cx.new(|_| Settings { cards }).into()
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("settings");
        let look = cx.look();
        // A narrow window leaves the cards more of its width.
        let beside = match window.viewport_size().width.as_f32() {
            wide if wide <= 650. => 18.,
            wide if wide <= 1190. => 28.,
            _ => 40.,
        };
        let most = look.page_px(800.);
        let (wide, measures) = container_width(&"settings".into(), window, cx);
        let wide = wide.unwrap_or_else(|| page_width(window, cx));
        let width = wide.min(most) - px(beside * 2.);
        // Each is moved as it was drawn while the page scrolls, and drawn again as itself or the
        // settings change: the chats beside those do all the time.
        let workspace = cx.model().workspace.clone();
        let settings = workspace.read(cx).settings().number();
        let slides = |name: &'static str, card: AnyView| {
            let card = card.kept(width, settings).named(name).slides();
            measured(name, card.but_for([workspace.entity_id()])).into_any_element()
        };
        let mut cards = Vec::new();
        for (name, card) in &self.cards {
            if *name == DATA
                && let Some(card) = administration::card(window, cx)
            {
                cards.push(slides("administration", card));
            }
            cards.push(match *name {
                // Its sample stays in sight, wherever the rest is: its own parts slide.
                APPEARANCE => measured(*name, card.clone()).into_any_element(),
                name => slides(name, card.clone()),
            });
        }
        let content = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .w_full()
            .max_w(most)
            .mx_auto()
            .px(px(beside))
            .pt(px(36.))
            .pb(px(32.))
            .children(cards);
        let content = div().relative().w_full().child(measures).child(content);
        scroll_box("page")
            .shows_through()
            .flex_1()
            .min_h(px(0.))
            .child(content)
    }
}
