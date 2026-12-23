//! How a reply ended that did not finish: the usage limit that stopped it, with when the chat goes on
//! and another account to go on with; what went wrong; or that the user stopped it.
use super::{Of, Piece, quiet::quiet, readable::readable};
use crate::{
    look::{HasLook, Tokens},
    model::{
        HasModel, Message, Status,
        limits::{self, GoesOn, continue_label, limit_of},
    },
    sidebar,
    text::Said,
    ui::{Button, TextStyles, icon, limit_mark, measured},
};
use gpui_kit::{
    App, Div, IntoElement, ParentElement, Role, SharedString, Stateful, Styled, div, prelude::*, px,
};

const STOPPED: &str = "Response stopped.";

/// The middle of a card's first line, whose icon meets it: the line grows faster than the icon.
fn lowered(look: &Tokens) -> gpui_kit::Pixels {
    px(9.5 * look.text_scale - 7.5 * look.control_scale)
}

pub fn pieces(of: &Of, message: &Message) -> Option<Piece> {
    let changes = message.changes;
    if let Some(limit) = limit_of(message) {
        return Some(limited(of, limit, changes));
    }
    let key = of.key("ended");
    if let Some(error) = message.error.clone().filter(|error| !error.is_empty()) {
        let said = error.clone();
        let ended = Piece::new(key, changes, move |_, cx| {
            let look = cx.look();
            let card = card("error", &look)
                .items_start()
                .gap(px(10.))
                .bg(look.danger_soft)
                .border_color(look.danger_border)
                .text_color(look.danger)
                .child(
                    div()
                        .flex_none()
                        .mt(lowered(&look))
                        .child(icon("circle-alert", 15.).color(look.danger)),
                )
                .child(readable("why", error.clone()).flex_1().min_w(px(0.)));
            measured("error", card).into_any_element()
        });
        return Some(ended.says(move |_| Said::one(said.clone())));
    }
    (message.status == Status::Cancelled).then(|| {
        let ended = Piece::new(key, changes, |_, cx| {
            let look = cx.look();
            let line = readable("stopped", STOPPED)
                .sized(look.text_xs, &look)
                .leading(look.leading_normal)
                .text_color(look.text_muted);
            measured("stopped", line).into_any_element()
        });
        ended.says(|_| Said::one(STOPPED))
    })
}

fn card(id: &'static str, look: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Status)
        .flex()
        .w_full()
        .px(px(13.))
        .py(px(10.))
        .border_1()
        .rounded(look.radius_lg)
        .text_size(look.text_sm)
        .leading(look.leading_normal)
}

/// The card of the limit that stopped a reply (`.usage-limit`).
fn limited(of: &Of, limit: SharedString, changes: u64) -> Piece {
    let (asked, said) = (of.clone(), limit.clone());
    let of = of.clone();
    let card = Piece::new(of.key("limit"), changes, move |_, cx| {
        let look = cx.look();
        let Some(message) = of.read(cx) else {
            return div().into_any_element();
        };
        let wait = limits::wait(message, of.chat.read(cx).settings.provider);
        let plan = limits::continuation(message).filter(|_| of.last);
        // The time is read only while something here changes with it.
        let counts = wait.is_some() || plan.is_some();
        let now = if counts { cx.clock() } else { 0 };
        let left = wait.map_or(100, |wait| wait.left(now));
        let goes_on = plan.and_then(|plan| continuation(&of, plan, now, &look));
        let switches = of.last
            && !of.read_only
            && of.chat.read(cx).running().is_none()
            && !cx.model().next.read(cx).switchable(cx).is_empty();
        let words = div()
            .flex_1()
            .min_w(px(0.))
            .child(
                readable("why", limit.clone())
                    .text_color(look.text)
                    .weight(500.),
            )
            .children(goes_on);
        let line = div()
            .flex()
            .flex_1()
            .flex_basis(look.text_px(220.))
            .min_w(px(0.))
            .items_start()
            .gap(px(10.))
            .child(div().flex_none().mt(lowered(&look)).child(limit_mark(
                left,
                15.,
                look.warning,
                cx,
            )))
            .child(words);
        let switch = switches.then(|| {
            Button::new("switch-account", "Switch account")
                .leading(icon("arrow-right-left", 14.))
                .on_click(|_, _, cx| super::pick_account(cx))
        });
        let card = card("limit", &look)
            .flex_wrap()
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(8.))
            .bg(look.warning_soft)
            .border_color(look.warning_border)
            .child(line)
            .children(switch.map(|switch| div().flex_none().ml_auto().child(switch)));
        measured("limit", card).into_any_element()
    });
    let card = card.says(move |cx| {
        let plan = asked.read(cx).filter(|_| asked.last);
        let plan = plan.and_then(limits::continuation);
        let when = plan.and_then(|plan| when(&plan, cx.model().clock.read(cx).now()));
        let words = [Some(said.clone()), when];
        words.into_iter().flatten().flat_map(Said::one).collect()
    });
    card.margins(12., 4.)
}

/// When a chat goes on after its limit, as its card says it.
fn when(plan: &GoesOn, now: i64) -> Option<SharedString> {
    match plan.held {
        true => (plan.at <= now).then(|| "Limit reset".into()),
        false => Some(continue_label(plan.at, now).into()),
    }
}

/// When the chat goes on, and what changes that: nothing for a chat put away until its limit reset.
fn continuation(of: &Of, plan: GoesOn, now: i64, look: &Tokens) -> Option<Div> {
    let act = |part: &str, label: &'static str, act: fn(&SharedString, &mut App)| {
        let chat = of.chat_id.clone();
        quiet(of.key(part), label, move |_, cx| act(&chat, cx)).accent()
    };
    let line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(10.))
        .text_color(look.text_muted);
    let line = line.child(readable("when", when(&plan, now)?));
    if plan.held {
        return Some(match of.read_only {
            true => line,
            false => line
                .child(act("continue", "Continue", sidebar::go_on))
                .child(act("dismiss", "Dismiss", sidebar::dismiss)),
        });
    }
    Some(line.when(!of.read_only, |line| {
        let cancel = act("cancel", "Cancel", sidebar::stay);
        line.child(cancel.heard("Cancel continuing"))
    }))
}
