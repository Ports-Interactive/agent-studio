//! QuotaBars.svelte: an account's limits as the compact bars under the composer draw them, for a
//! list of accounts such as the Agent picker. Only those its reading reports show, waiting as
//! Checking… while its first reading is under way in the places its last reading here filled. They
//! sit in one row, each kind of limit in its column of the list, so the accounts line up.
use super::{
    figures::Figures,
    limits::{Shows, Slot, visible_limits},
    pace::Standing,
    readings,
    shown::{Limit, bar_heading},
    state,
};
use crate::{
    look::HasLook,
    model::{HasModel, Provider, settings::Connection},
    ui::{Hinted, TextStyles, measured},
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Pixels, SharedString, Styled, div, prelude::*, px,
};

/// The gap between two columns.
const GAP: Pixels = px(12.);

/// The kinds of limit a list of accounts shows, each in its own column: those that any of them
/// shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns(Vec<Slot>);

/// The columns of a list of `accounts`, each an agent and a connection.
pub fn columns(accounts: &[(Provider, SharedString)], cx: &mut App) -> Columns {
    let mut shown = Vec::new();
    for (provider, connection) in accounts {
        let limits = limits(*provider, connection, cx).unwrap_or_default();
        shown.extend(limits.iter().map(|limit| limit.slot));
    }
    Columns(
        Slot::ALL
            .into_iter()
            .filter(|slot| shown.contains(slot))
            .collect(),
    )
}

/// The accounts of the computer `connection` is on, as the pickers name one: a list with it lists
/// these.
pub fn listed_with(connection: &str, cx: &App) -> Vec<(Provider, SharedString)> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let computer = |connection: &Connection| {
        let environment = fleet.environment(&connection.environment_id)?;
        Some(environment.view_id().clone())
    };
    let Some(own) = fleet.connection(connection).and_then(computer) else {
        return Vec::new();
    };
    let there = fleet
        .connections
        .iter()
        .filter(|other| computer(other).as_ref() == Some(&own));
    let known = there.filter_map(|other| {
        let account = fleet.account(&other.account_id)?;
        Some((account.provider, other.id.clone()))
    });
    known.collect()
}

impl Columns {
    /// How wide a row of them is.
    pub fn width(&self, cx: &App) -> Pixels {
        let count = self.0.len() as f32;
        match count > 0. {
            true => column(cx) * count + GAP * (count - 1.),
            false => px(0.),
        }
    }
}

/// How wide a bar is, which holds its name, value and arrow in one line (`quotaColumn`).
fn column(cx: &App) -> Pixels {
    px(f32::from(cx.look().text_px(154.)).round())
}

/// The limits of an account a list shows, or none where nothing is known of them nor will be.
fn limits(provider: Provider, connection: &str, cx: &mut App) -> Option<Vec<Limit>> {
    let stands = readings::reading(provider, connection, cx);
    let reading = stands.reading;
    if reading.snapshot.is_none() && !stands.ready && !stands.awaiting {
        return None;
    }
    let now = state::now(cx);
    let shows = Shows {
        provider,
        // A reading that failed leaves none waiting while it is tried again.
        checking: reading.loading && !reading.failed,
        expected: reading.expected.as_deref(),
        ..Shows::default()
    };
    // A reading of an account that can still be read stands, however old, until the newer one the
    // list asks for arrives.
    let standing = Standing {
        failed: reading.failed,
        renewing: !reading.failed,
    };
    let snapshot = reading.snapshot.as_ref();
    let limits = visible_limits(snapshot, shows).into_iter();
    Some(
        limits
            .map(|window| Limit::new(window, snapshot, now, standing))
            .collect(),
    )
}

/// The bars of an account in the columns of its list, or in its own without any; none for one that
/// shows no limit.
pub fn bars(
    provider: Provider,
    connection: &str,
    columns: Option<&Columns>,
    cx: &mut App,
) -> Option<AnyElement> {
    let limits = limits(provider, connection, cx)?;
    if limits.is_empty() {
        return None;
    }
    let look = cx.look();
    let now = state::now(cx);
    let own = Columns(limits.iter().map(|limit| limit.slot).collect());
    let slots = &columns.unwrap_or(&own).0;
    let column = column(cx);
    let cells = slots.iter().map(|slot| {
        let Some(limit) = limits.iter().find(|limit| limit.slot == *slot) else {
            return div().w(column).min_w(px(0.)).into_any_element();
        };
        let id = SharedString::from(format!("{connection}/{}", slot.id()));
        let warns = limit.pace.tone().warns();
        let name = div()
            .one_line()
            .text_color(look.text_muted)
            .child(limit.window.label.clone());
        let value = div()
            .weight(500.)
            .figures(&look)
            .text_color(if warns {
                look.warning
            } else {
                look.text_secondary
            })
            .child(limit.value());
        let mark = limit.mark((gpui_kit::ElementId::from(id.clone()), "pace"), cx);
        div()
            .id(id.clone())
            .flex()
            .flex_col()
            .w(column)
            .min_w(px(0.))
            .gap(px(5.))
            .when_some(limit.title(now), |this, title| this.hint(title))
            .child(bar_heading(name, value, mark, true))
            .child(measured(id, limit.bar(cx).compact()))
            .into_any_element()
    });
    let cells: Vec<AnyElement> = cells.collect();
    let row = div()
        .flex()
        .min_w(px(0.))
        .gap(GAP)
        .sized(look.text_xs, &look)
        .weight(400.)
        .children(cells);
    Some(row.into_any_element())
}
