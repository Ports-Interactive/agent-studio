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
    ui::{measured, scroll_box},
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

/// The page, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    let cards: Vec<(&'static str, AnyView)> = vec![
        ("appearance", appearance::Appearance::new(window, cx).into()),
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
        let look = cx.look();
        let mut cards = Vec::new();
        for (name, card) in &self.cards {
            if *name == DATA
                && let Some(card) = administration::card(window, cx)
            {
                cards.push(measured("administration", card));
            }
            cards.push(measured(*name, card.clone()));
        }
        // A narrow window leaves the cards more of its width.
        let beside = match window.viewport_size().width.as_f32() {
            wide if wide <= 650. => 18.,
            wide if wide <= 1190. => 28.,
            _ => 40.,
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .w_full()
            .max_w(look.page_px(800.))
            .mx_auto()
            .px(px(beside))
            .pt(px(36.))
            .pb(px(32.))
            .children(cards);
        scroll_box("page")
            .shows_through()
            .flex_1()
            .min_h(px(0.))
            .child(content)
    }
}
