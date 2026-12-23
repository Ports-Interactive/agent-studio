//! What a reply took, used and cost, in the panel its time opens: where its time went, its tokens,
//! its cost, its share of the account's limits, and what the account's credits did meanwhile
//! (AccountChanges.svelte).
use super::{Shows, boxed, quiet, total_words};
use crate::{
    format::{self, Look as Format},
    look::{HasLook, Tokens},
    model::Provider,
    ui::{Hinted, TextStyles, disclosure},
    usage::{Spend, reply_time},
    work::{
        marks::{figures, told},
        opened,
    },
};
use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement, Role, SharedString, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

/// Where the account's changes are open or closed, among what is open of the message.
const CHANGES: &str = "footer/account";

/// A line of the panel: what it is, what it came to, and what that means.
struct Row {
    label: SharedString,
    value: SharedString,
    hint: Option<SharedString>,
}

impl Row {
    fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            hint: None,
        }
    }
}

const UNKNOWN: &str = "Not reported";

/// What a cost in dollars reads as here, down to a millionth.
fn dollars(value: f64) -> String {
    if value > 0. && value < 0.000001 {
        return "<$0.000001".into();
    }
    let (minus, value) = if value < 0. {
        ("-", -value)
    } else {
        ("", value)
    };
    let whole = format::english(value, 6);
    let places = whole.split_once('.').map_or(0, |(_, places)| places.len());
    let point = if places == 0 { "." } else { "" };
    let more = "0".repeat(2_usize.saturating_sub(places));
    format!("{minus}${whole}{point}{more}")
}

fn rows(shows: &Shows, spend: &Spend, cx: &App) -> Vec<Row> {
    let Some(message) = shows.message(cx) else {
        return Vec::new();
    };
    let usage = message.usage.as_ref();
    let session = usage.is_some_and(|usage| usage.scope.as_deref() == Some("session"));
    let whole = |tokens: Option<f64>| match tokens {
        Some(tokens) => format::number(tokens, 3).into(),
        None => SharedString::from(UNKNOWN),
    };
    let chat = |of_chat: &'static str, own: &'static str| if session { of_chat } else { own };
    let mut rows = vec![
        Row::new(
            chat("Chat input tokens", "Input tokens"),
            whole(spend.input),
        ),
        Row::new(
            chat("Chat output tokens", "Output tokens"),
            whole(spend.output),
        ),
    ];
    if spend.cached_input.is_some() {
        rows.push(Row::new("Cached input tokens", whole(spend.cached_input)));
    }
    if spend.reasoning.is_some() {
        rows.push(Row::new("Reasoning tokens", whole(spend.reasoning)));
    }
    if let Some(ms) = message.duration_ms {
        rows.push(Row::new("Elapsed time", format::reply_time(ms)));
    }
    if let Some(total) = shows.total(cx) {
        let words = total_words(total);
        rows.push(Row::new(
            "Total AI time",
            words.unwrap_or("Not recorded".into()),
        ));
    }
    let cost = match (session, is_total(shows, spend, cx)) {
        (true, _) => "Estimated chat cost (USD)",
        (false, true) => "Chat cost so far (USD)",
        _ => "Estimated cost (USD)",
    };
    let usd = spend.usd.map(dollars);
    rows.push(Row::new(cost, usd.unwrap_or(UNKNOWN.into())));
    let provider = message.settings.as_ref().map(|settings| settings.provider);
    if provider == Some(Provider::Codex) {
        let credits = usage.and_then(|usage| usage.session_credits);
        let credits = credits
            .or(spend.credits)
            .map(|credits| format::number(credits, 6));
        let credits = credits.unwrap_or(UNKNOWN.into());
        rows.push(Row::new("Estimated chat credits", credits));
    }
    if let Some(usd) = usage.and_then(|usage| usage.session_cost_usd) {
        rows.push(Row::new("Estimated native chat cost (USD)", dollars(usd)));
    }
    rows.extend(spend.limits.iter().map(|limit| {
        let of = limit
            .account
            .as_ref()
            .map(|account| format!(" · {account}"));
        let label = format!("{} limit used{}", limit.label, of.unwrap_or_default());
        let several = limit.windows > 1;
        Row {
            hint: several.then(|| format!("Across {} windows", limit.windows).into()),
            ..Row::new(label, limit.share.clone())
        }
    }));
    rows
}

/// Claude replies saved before costs were a reply's own hold the CLI's running total.
fn is_total(shows: &Shows, spend: &Spend, cx: &App) -> bool {
    shows.message(cx).is_some_and(|message| {
        let settings = message.settings.as_ref();
        let claude = settings.is_some_and(|settings| settings.provider == Provider::Claude);
        let scope = message
            .usage
            .as_ref()
            .and_then(|usage| usage.scope.as_deref());
        claude && spend.usd.is_some() && scope != Some("reply")
    })
}

/// A list of what things came to, a line for each (`dl`).
fn list(rows: Vec<Row>, look: &Tokens) -> Div {
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        told(div(), format!("{}: {}", row.label, row.value))
            .flex()
            .flex_wrap()
            .justify_between()
            .gap_x(px(18.))
            .gap_y(px(4.))
            .py(px(3.))
            .when(at > 0, |this| this.border_t_1().border_color(look.border))
            .child(row.label)
            .child(
                div()
                    .id("value")
                    .text_color(look.text)
                    .font_features(figures(look))
                    .when_some(row.hint, |this, hint| this.hint(hint))
                    .child(row.value),
            )
    });
    div().children(rows)
}

pub fn panel(shows: &Rc<Shows>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let spend = shows.spend(cx);
    let rows = rows(shows, &spend, cx);
    let missing = shows.total(cx).map_or(0, |total| total.missing);
    let missing = (missing > 0).then(|| {
        let replies = if missing == 1 { "reply" } else { "replies" };
        format!("Timing is missing for {missing} {replies}.")
    });
    let session = shows.message(cx).and_then(|message| message.usage.as_ref());
    let session = session.is_some_and(|usage| usage.scope.as_deref() == Some("session"));
    let total = session || is_total(shows, &spend, cx);
    let note = |said: SharedString| quiet(said, &look).mt(px(8.));
    let card = reply_time(&shows.of, window, cx);
    let breakdown = boxed(&look)
        .id("usage")
        .role(Role::Region)
        .aria_label("Reply time, usage and cost")
        .px(px(14.))
        .py(px(10.))
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(list(rows, &look))
        .children(missing.map(|missing| note(missing.into())))
        .children(total.then(|| note("Chat total so far, not an additional charge.".into())))
        .children(changes(shows, &spend, &look, cx));
    let breakdown = crate::ui::measured(shows.of.key("footer/usage-panel"), breakdown);
    div()
        .w_full()
        .children(card.map(|card| div().w_full().pt(px(6.)).child(card)))
        .child(div().w_full().pt(px(6.)).child(breakdown))
        .into_any_element()
}

/// What the account's credits and extra usage did while the reply ran, where its readings tell.
fn changes(shows: &Rc<Shows>, spend: &Spend, look: &Tokens, cx: &App) -> Option<AnyElement> {
    if spend.changes.is_empty() {
        return None;
    }
    let message = shows.message(cx)?;
    let observed = message.account_usage.as_ref();
    let between = observed.and_then(|observed| {
        let at = |seconds: u64| format::time(seconds as i64 * 1000, Format::Moment);
        let (before, after) = (observed.before.as_ref()?, observed.after.as_ref()?);
        Some(format!(
            "{} – {}",
            at(before.checked_at),
            at(after.checked_at)
        ))
    });
    let open = opened::is_open(&shows.of.message, CHANGES, "open", cx);
    let (rows, sizes, of) = (spend.changes.clone(), look.clone(), shows.of.clone());
    let label = "Account changes during this reply";
    let quiet_heading = look.clone();
    let details = disclosure(shows.of.key(CHANGES), label, open)
        .fits()
        .heading(move |heading, _| {
            let look = quiet_heading;
            let color = if heading.hovered {
                look.text
            } else {
                look.text_muted
            };
            div()
                .flex()
                .sized(look.text_xs, &look)
                .weight(500.)
                .text_color(color)
                .child(heading.triangle(look.text_xs, color, &look))
                .child(label)
        })
        .content(move |_, _| {
            let look = sizes;
            let line = |said: String| quiet(said, &look).my(px(6.));
            let rows = rows.into_iter().map(|(label, value)| {
                told(div(), format!("{label}: {value}"))
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_x(px(16.))
                    .gap_y(px(4.))
                    .my(px(5.))
                    .child(label)
                    .child(
                        div()
                            .text_color(look.text)
                            .font_features(figures(&look))
                            .child(value),
                    )
            });
            div()
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .children(between.map(line))
                .child(div().my(px(6.)).children(rows))
                .child(line(
                    "Shared account observations; other chats may contribute.".into(),
                ))
        })
        .on_change(move |open, _, cx| {
            opened::set_open(&of, &CHANGES.into(), &"open".into(), open, cx)
        });
    Some(div().mt(px(10.)).child(details).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cost_reads_in_cents_and_as_far_as_it_tells_something() {
        let costs = [
            (0., "$0.00"),
            (0.5, "$0.50"),
            (0.1234567, "$0.123457"),
            (12., "$12.00"),
            (1234.5, "$1,234.50"),
            (0.0000004, "<$0.000001"),
        ];
        for (cost, text) in costs {
            assert_eq!(dollars(cost), text);
        }
    }
}
