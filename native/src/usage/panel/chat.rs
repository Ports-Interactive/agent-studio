//! ChatSpend.svelte: what the chat itself used and cost, all its replies together.
use super::details::card;
use crate::{
    format,
    look::HasLook,
    model::{Chat, Provider},
    ui::{Hinted, TextStyles, measured, spoken, spoken_heading},
    usage::{
        claude_costs::by_reply,
        estimate::{Total, records, rows},
        figures::Figures,
        spend::{self, ChatSpend},
        width::columns,
        words::money,
    },
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement, Pixels, SharedString, Styled, Window, div,
    prelude::*, px,
};

/// What the chat used, worked out again only once a reply told something of it.
fn spent(chat: &Entity<Chat>, window: &mut Window, cx: &mut App) -> ChatSpend {
    let kept = window.use_keyed_state("chat-spend", cx, |_, _| {
        None::<(SharedString, u64, ChatSpend)>
    });
    let read = chat.read(cx);
    let mark = records::mark(&read.settings, &read.messages);
    if let Some((of, was, spent)) = kept.read(cx)
        && *of == read.id
        && *was == mark
    {
        return *spent;
    }
    let costs = by_reply(&read.messages);
    let own = costs.into_iter().flatten();
    let spent = spend::chat_spend(read.settings.provider, &read.messages, own);
    let now = Some((read.id.clone(), mark, spent));
    kept.update(cx, |kept, _| *kept = now);
    spent
}

/// What `chat` used, in a card `width` wide, with `limits`, those of its accounts it used.
pub fn chat_spend(
    chat: &Entity<Chat>,
    limits: &[Total],
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let spent = spent(chat, window, cx);
    let count = |value: Option<f64>, places: i16| {
        value.map_or("Not reported".into(), |value| format::number(value, places))
    };
    let mut told: Vec<(SharedString, SharedString, Option<SharedString>)> = vec![
        ("Input tokens".into(), count(spent.input, 0).into(), None),
        ("Output tokens".into(), count(spent.output, 0).into(), None),
        (
            "Estimated cost (USD)".into(),
            money(spent.cost, "USD").into(),
            None,
        ),
    ];
    if chat.read(cx).settings.provider == Provider::Codex {
        let credits = count(spent.credits, 6);
        told.push(("Estimated credits".into(), credits.into(), None));
    }
    let limits = rows(limits).into_iter();
    told.extend(limits.map(|row| (row.label, row.value, row.hint)));
    let cell =
        |(at, (name, value, hint)): (usize, (SharedString, SharedString, Option<SharedString>))| {
            spoken(("chat-spent", at), format!("{name} {value}"))
                .min_w(px(0.))
                .child(div().text_color(look.text_muted).child(name))
                .child(
                    div()
                        .id(("chat-spend", at))
                        .mt(px(3.))
                        .sized(look.text_base, &look)
                        .weight(500.)
                        .figures(&look)
                        .text_color(look.text)
                        .when_some(hint, |this, hint| this.hint(hint))
                        .child(value),
                )
                .into_any_element()
        };
    let cells = told.into_iter().enumerate().map(cell).collect();
    let cells = columns(
        width - px(28.),
        look.text_px(140.),
        [px(16.), px(10.)],
        cells,
    )
    .my(px(10.))
    .sized(look.text_xs, &look);
    let partial = spent.partial.then(|| {
        spoken("chat-spend-partial", "Incomplete readings")
            .text_color(look.warning)
            .weight(500.)
            .child("Incomplete readings")
    });
    let heading = div()
        .flex()
        .flex_wrap()
        .justify_between()
        .gap(px(6.))
        .sized(look.text_xs, &look)
        .weight(500.)
        .text_color(look.text_muted)
        .child(spoken_heading("This chat").child("This chat"))
        .children(partial);
    let section = card(cx).my(px(8.)).child(heading).child(cells);
    measured("usage-details/chat", section).into_any_element()
}
