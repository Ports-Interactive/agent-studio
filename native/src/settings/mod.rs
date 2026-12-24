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
pub use parts::looks_again;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub use played::Played;

use crate::{
    administration,
    look::HasLook,
    model::HasModel,
    shell::page_width,
    ui::{container_width_of, draws, hairline, measured, scroll_box},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, IntoElement, ParentElement, Pixels, Render, Styled,
    Window, div, px,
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

/// The room at the sides of the cards, of which a narrow window leaves them more.
fn beside(window: &Window) -> Pixels {
    px(match window.viewport_size().width.as_f32() {
        wide if wide <= 650. => 18.,
        wide if wide <= 1190. => 28.,
        _ => 40.,
    })
}

/// How wide the cards are in a page `wide`.
fn cards_in(wide: Pixels, window: &Window, cx: &App) -> Pixels {
    wide.min(cx.look().page_px(800.)) - beside(window) * 2.
}

/// How wide what a card holds is about to be, before it is laid out.
fn card_room(window: &Window, cx: &App) -> Pixels {
    let edge = px(if window.viewport_size().width <= px(650.) {
        16.
    } else {
        20.
    });
    let card = cards_in(page_width(window, cx), window, cx);
    card - (edge + hairline(&cx.look())) * 2.
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("settings");
        let look = cx.look();
        let expected = page_width(window, cx);
        let (wide, measures) = container_width_of(&"settings".into(), expected, window, cx);
        let width = cards_in(wide, window, cx);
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
            .max_w(look.page_px(800.))
            .mx_auto()
            .px(beside(window))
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
