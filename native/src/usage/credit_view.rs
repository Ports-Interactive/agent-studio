//! CreditUsage.svelte: what an account's credits stand at, row by row.
use super::{credits::reading, figures::Figures, width::columns};
use crate::{
    look::HasLook,
    model::{Provider, accounts::UsageSnapshot},
    ui::TextStyles,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Pixels, Role, Styled, div, prelude::*, px,
};

/// How a reading is shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reads {
    pub loading: bool,
    /// It is only what it was.
    pub stale: bool,
    /// In a card of the panel under the composer, whose small print it takes after.
    pub in_panel: bool,
}

/// The credits of an account in `width`; none for an agent that has none.
pub fn credits(
    provider: Provider,
    snapshot: Option<&UsageSnapshot>,
    reads: Reads,
    width: Pixels,
    cx: &App,
) -> Option<AnyElement> {
    let look = cx.look();
    let credits = reading(provider, snapshot)?;
    let old = (reads.stale && snapshot.is_some()).then(|| {
        let small = match reads.in_panel {
            true => div().text_size(look.text_xs).leading(look.leading_snug),
            // A browser's own size for small print.
            false => div().sized(look.text_xs / 1.2, &look),
        };
        small.text_color(look.warning).child("Last reported")
    });
    let heading = div()
        .flex()
        .flex_wrap()
        .justify_between()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .mb(px(6.))
        .text_color(look.text_muted)
        .weight(500.)
        .child("Credits")
        .children(old);
    let value = match reads.loading && snapshot.is_none() {
        true => "Checking…".into(),
        false => credits.value,
    };
    let read = credits
        .rows
        .iter()
        .map(|(label, value)| format!("{label} {value}"));
    let says = [format!("Credits {value}")].into_iter().chain(read);
    let says = says.collect::<Vec<_>>().join(", ");
    let value = div()
        .sized(look.text_lg, &look)
        .weight(600.)
        .figures_spaced(look.tracking_tight, &look)
        .text_color(look.text)
        .child(value);
    let row = |(label, value): (&'static str, String)| {
        div()
            .flex()
            .flex_wrap()
            .justify_between()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .child(div().text_color(look.text_muted).child(label))
            .child(
                div()
                    .figures(&look)
                    .text_color(look.text_secondary)
                    .child(value),
            )
            .into_any_element()
    };
    let rows: Vec<AnyElement> = credits.rows.into_iter().map(row).collect();
    let gaps = [px(28.), px(6.)];
    // Without a row the list still holds its margin open.
    let rows = columns(width, look.text_px(240.), gaps, rows).mt(px(10.));
    let section = div()
        .id("credits")
        .role(Role::Group)
        .aria_label(says)
        .min_w(px(0.))
        .sized(look.text_xs, &look)
        .child(heading)
        .child(value)
        .child(rows);
    Some(section.into_any_element())
}
