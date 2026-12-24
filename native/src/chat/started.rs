//! The chats a reply's agent started (StartedChats.svelte), under the reply that did: each opens its
//! chat and says how it stands meanwhile.
use super::{Act, Of, Piece, notes::open_chat, reply::color_of};
use crate::{
    format::{self, Millis},
    look::HasLook,
    model::{
        HasModel, Message, Row, limits, names,
        started::{Standing, standing},
    },
    motion::fading,
    ui::{
        Held, ModelMark, TextStyles, Touchable, chat_uses, icon, limit_mark, measured, ringed,
        scaled,
    },
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled, Window,
    base, div, prelude::*, px,
};
use std::rc::Rc;

/// What the card of a chat says of how it stands, and what assistive technology hears.
fn words(stands: Standing) -> &'static str {
    match stands {
        Standing::Working => "Working",
        Standing::Asking => "Waiting for you",
        Standing::Idle => "",
        Standing::Complete => "Finished",
        Standing::Error => "Failed",
        Standing::Cancelled => "Stopped",
        Standing::Limited => "Usage limit",
    }
}

/// The chats the reply of `run` started, the oldest first.
fn started_by(chat: &str, run: &str, cx: &App) -> Vec<SharedString> {
    let workspace = cx.model().workspace.read(cx);
    let mut started: Vec<&Row> = workspace
        .rows()
        .filter(|row| {
            let by = row.started_by.as_ref();
            by.is_some_and(|by| by.chat_id == chat && by.run_id.as_deref() == Some(run))
        })
        .collect();
    started.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    started.into_iter().map(|row| row.id.clone()).collect()
}

/// How many chats the agent of `chat` started, which tells when a reply shows another.
pub fn count(chat: &str, cx: &App) -> usize {
    let rows = cx.model().workspace.read(cx).rows();
    let by = |row: &&Row| row.started_by.as_ref().is_some_and(|by| by.chat_id == chat);
    rows.filter(by).count()
}

/// The cards of the chats a reply started, beside those of its pages and screens where there is room
/// (`.response-extras`).
pub fn extras(of: &Of, pages: Vec<Piece>, cx: &App) -> Option<Piece> {
    let run = of.read(cx).and_then(|message| message.run_id.clone());
    let started = run.map(|run| started_by(&of.chat_id, &run, cx));
    let started = started.unwrap_or_default();
    if started.is_empty() && pages.is_empty() {
        return None;
    }
    let versions = pages.iter().map(|page| page.version);
    let version = versions.fold(started.len() as u64, |all, version| {
        all.wrapping_mul(31).wrapping_add(version)
    });
    let of = of.clone();
    Some(Piece::new(of.key("extras"), version, move |window, cx| {
        let cards: Vec<AnyElement> = started
            .iter()
            .filter_map(|id| card(of.key(format!("started/{id}")), id, cx))
            .collect();
        // As wide as the widest of them asks for.
        let cards = (!cards.is_empty()).then(|| {
            let most = cx.look().text_px(460.);
            let list = div().id(of.key("started")).role(Role::List);
            let cards = list.aria_label("Started chats").children(cards);
            cards
                .flex()
                .flex_col()
                .gap(px(6.))
                .min_w(px(0.))
                .max_w(most)
        });
        let pages = pages.iter().map(|page| {
            let drawn = (page.draw)(window, cx);
            div().flex_auto().min_w(px(0.)).child(drawn)
        });
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(cards)
            .children(pages.collect::<Vec<_>>())
            .into_any_element()
    }))
}

/// What a chat uses, as its row in the sidebar marks it: its model, by its mark and its name, and its
/// account.
pub(super) fn uses(
    row: &Row,
    reply: Option<&Message>,
) -> (ModelMark, SharedString, Option<SharedString>) {
    let settings = reply
        .filter(|reply| reply.is_running())
        .and_then(|reply| reply.settings.as_deref())
        .unwrap_or(&row.settings);
    let name = match reply {
        Some(reply)
            if reply
                .settings
                .as_ref()
                .is_some_and(|own| own.model == settings.model) =>
        {
            names::reply_model_name(reply)
        }
        _ => names::model_name(&settings.model),
    };
    let mark = ModelMark::of(settings.provider, &name);
    (mark, name, settings.connection_id.clone())
}

/// A card that opens its chat, a wide `.secondary`.
#[derive(IntoElement)]
struct Card {
    key: SharedString,
    heard: SharedString,
    content: AnyElement,
    open: Act,
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.key, None, true, window, cx);
        let (background, border) = match held.hovered() {
            true => (look.surface_3, look.border_hover),
            false => (look.surface_2, look.border_strong),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let border = fading(&held.id, "border", border, window, cx);
        let open = self.open;
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(self.heard)
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_h(look.control_lg)
            .px(px(13.))
            .py(px(6.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_md)
            .bg(background)
            .text_color(look.text)
            .text_size(look.text_base)
            .weight(500.)
            .leading(1.3)
            .cursor_pointer()
            .child(self.content)
            .on_click(move |_, window, cx| open(window, cx));
        let pressed = if held.pressed() { 0.97 } else { 1. };
        let ringed = ringed(button, &held, look.radius_md);
        scaled(&held.id, pressed, ringed, window, cx)
    }
}

fn card(key: SharedString, id: &SharedString, cx: &mut App) -> Option<AnyElement> {
    let look = cx.look();
    let workspace = cx.model().workspace.clone();
    let row = workspace.read(cx).row(id)?.clone();
    let reply = row.latest_reply();
    let stands = standing(&row);
    let since = reply.and_then(|reply| format::parse(&reply.created_at));
    let ran = |cx: &mut App| -> Option<String> {
        let now: Millis = cx.clock();
        Some(format::elapsed((now - since?).max(0)))
    };
    let (mark, _, connection) = uses(&row, reply);
    let color = connection.map(|connection| color_of(&connection, &look, cx));
    let (color_said, before, said): (_, Option<AnyElement>, SharedString) = match stands {
        Standing::Working => {
            let said = ran(cx).unwrap_or_else(|| words(stands).into());
            (look.accent_text, None, said.into())
        }
        Standing::Asking => {
            let mark = icon("message-circle-question-mark", 14.).color(look.warning);
            (
                look.warning,
                Some(mark.into_any_element()),
                words(stands).into(),
            )
        }
        Standing::Limited => {
            let wait = reply.and_then(|reply| limits::wait(reply, row.settings.provider));
            let left = match wait {
                Some(wait) => wait.left(cx.clock()),
                None => 100,
            };
            let mark = limit_mark(left, 14., look.warning, cx);
            (
                look.warning,
                Some(mark.into_any_element()),
                words(stands).into(),
            )
        }
        Standing::Error => (look.danger, None, words(stands).into()),
        _ => (look.text_muted, None, words(stands).into()),
    };
    let heard = match stands {
        Standing::Idle => row.title.to_string(),
        stands => format!("{}, {}", row.title, words(stands).to_lowercase()),
    };
    let id = id.clone();
    let says = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .sized(look.text_xs, &look)
        .weight(400.)
        .text_color(color_said)
        .children(before)
        .child(said);
    let content = div()
        .flex()
        .flex_grow(1.)
        .min_w(px(0.))
        .items_center()
        .gap(px(10.))
        .child(chat_uses(&mark, color, px(18.), cx))
        .child(div().flex_grow(1.).one_line().child(row.title.clone()))
        .child(says);
    let open = move |_: &mut Window, cx: &mut App| open_chat(id.clone(), cx);
    let button = Card {
        key,
        heard: heard.into(),
        content: content.into_any_element(),
        open: Rc::new(open),
    };
    Some(measured("started", button).into_any_element())
}
