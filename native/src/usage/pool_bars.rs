//! PoolUsage.svelte: what the accounts balanced on a computer used together, drawn as the bars under
//! the composer draw one account's: each limit they report, the average share used against the
//! average of their even-use guides, with its pace. It changes once for each round of readings, and
//! with nothing to show it draws nothing, its label included.
use super::{
    figures::Figures,
    limits::percentage,
    meter_bar::{Shares, meter_bar},
    pace::State,
    pool::{self, Held, Together},
    readings,
    shown::{as_meter, bar_heading, pace_mark},
    state,
};
use crate::{
    look::HasLook,
    model::{HasModel, Provider, balance},
    ui::{Hinted, TextStyles, container_width, measured, spoken_heading},
    usage::words::counted,
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, div, prelude::*, px,
};

/// Below this width, counted in the size of its text, the limits stand one under another.
const FOLDS: f32 = 40.98;

/// How each limit is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// One under another over a hairline, as in Settings.
    Stacked,
    /// Two to a row while they fit, as Connections lays out an account's own.
    Columns { folded: bool },
}

fn accounts(limit: &Together) -> String {
    match limit.unread {
        0 => counted(limit.counted, "account", "accounts"),
        unread => format!("{} of {} accounts", limit.counted, limit.counted + unread),
    }
}

fn limit(id: &ElementId, limit: &Together, shape: Shape, cx: &App) -> AnyElement {
    let look = cx.look();
    let own = |part: &'static str| ElementId::from((id.clone(), SharedString::from(part)));
    let columns = matches!(shape, Shape::Columns { .. });
    let name = limit.slot.label();
    let used = limit.used.zip(limit.pace.recommended());
    let warns = limit.pace.tone().warns();
    let title = used.map(|(used, guide)| {
        let [used, guide] = [used, guide].map(percentage);
        let label = limit.pace.state.label();
        let of = accounts(limit);
        format!("Average of {of}: {used} used, recommended {guide}. {label}.")
    });
    let spoken = match used {
        Some((used, guide)) => {
            let [used, guide] = [used, guide].map(percentage);
            let of = accounts(limit);
            format!("{used} used, recommended {guide}, average of {of}")
        }
        None => "Checking usage".into(),
    };
    let value = match limit.used {
        Some(used) => format!("{} used", percentage(used)),
        None => "Checking…".into(),
    };
    let color = match (warns, columns) {
        (true, _) => look.warning,
        (_, true) => look.text,
        (_, false) => look.text_secondary,
    };
    let label = div()
        .one_line()
        .text_color(if columns {
            look.text_secondary
        } else {
            look.text_muted
        })
        .when(columns, |this| this.weight(500.))
        .child(name);
    let value = div()
        .weight(500.)
        .figures(&look)
        .text_color(color)
        .when(columns, |this| this.sized(look.text_sm, &look))
        .whitespace_nowrap()
        .child(value);
    let mark = (limit.pace.state != State::Unknown)
        .then(|| pace_mark(own("pace"), &limit.pace, limit.pace.describe(), cx).into_any_element());
    let shares = Shares {
        used: limit.used,
        guide: limit.pace.recommended(),
        chat: 0.,
    };
    let bar = meter_bar(shares, limit.pace.tone().color(&look)).compact();
    let bar = measured(format!("{}", own("bar")), bar);
    let meter = as_meter(
        div(),
        own("meter"),
        format!("{name} limit used"),
        limit.used,
        spoken,
    );
    div()
        .id(own("limit"))
        .flex()
        .flex_col()
        .min_w(px(0.))
        .gap(px(if columns { 8. } else { 5. }))
        .when_some(title, |this, title| this.hint(title))
        .child(bar_heading(label, value, mark, true))
        .child(meter.child(bar))
        .into_any_element()
}

fn limits(id: &ElementId, limits: &[Together], shape: Shape, cx: &App) -> AnyElement {
    let look = cx.look();
    let drawn = limits.iter().map(|one| {
        let id = (id.clone(), SharedString::from(one.slot.id())).into();
        limit(&id, one, shape, cx)
    });
    let grid = div()
        .sized(look.text_xs, &look)
        .children(drawn.collect::<Vec<_>>());
    match shape {
        Shape::Stacked => grid
            .flex()
            .flex_col()
            .w_full()
            .gap(px(10.))
            .pb(px(11.))
            .border_b_1()
            .border_color(look.border),
        Shape::Columns { folded: true } => grid.flex().flex_col().gap(px(16.)),
        Shape::Columns { folded: false } => grid.grid().grid_cols(2).gap_x(px(28.)).gap_y(px(18.)),
    }
    .into_any_element()
}

/// What the accounts of `connections` used together, as the place `id` shows it.
fn held(
    id: &ElementId,
    provider: Provider,
    connections: &[SharedString],
    window: &mut Window,
    cx: &mut App,
) -> Vec<Together> {
    let now = state::now(cx);
    let read = connections
        .iter()
        .map(|connection| readings::reading(provider, connection, cx).reading);
    let read: Vec<pool::Reading> = read.collect();
    let held = window.use_keyed_state((id.clone(), "held"), cx, |_, _| Held::default());
    held.update(cx, |held, _| held.show(provider, &read, now).to_vec())
}

/// What an agent's accounts of `connections` used together, one limit under another, as Settings
/// shows it over their checkboxes; none while nothing is known of any limit of theirs.
pub fn together(
    provider: Provider,
    connections: &[SharedString],
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let first = connections.first()?;
    let id = ElementId::from(SharedString::from(format!("together-{first}")));
    let shown = held(&id, provider, connections, window, cx);
    (!shown.is_empty()).then(|| limits(&id, &shown, Shape::Stacked, cx))
}

/// Overall usage of an agent's accounts on a computer.
#[derive(IntoElement)]
pub struct Overall {
    environments: Vec<SharedString>,
    provider: Provider,
}

/// What an agent's accounts on the `environments` of one computer used together, named beside its
/// bars as Connections shows it. It draws nothing for fewer than two accounts, for those Settings
/// left out of balancing, and while nothing is known of any limit.
pub fn overall(environments: Vec<SharedString>, provider: Provider) -> Overall {
    Overall {
        environments,
        provider,
    }
}

impl Overall {
    fn connections(&self, cx: &App) -> Vec<SharedString> {
        let workspace = cx.model().workspace.read(cx);
        let settings = workspace.settings();
        let fleet = &settings.fleet;
        let of_agent = |account: &str| {
            let account = fleet.account(account);
            account.is_some_and(|account| account.provider == self.provider)
        };
        let own = fleet.connections.iter().filter(|connection| {
            self.environments.contains(&connection.environment_id)
                && of_agent(&connection.account_id)
        });
        let own: Vec<SharedString> = own.map(|connection| connection.id.clone()).collect();
        if own.len() < 2 {
            return Vec::new();
        }
        let left_out = balance::excluded(&settings.preferences, fleet);
        let takes = |id: &SharedString| balance::takes_part(id, &left_out, cx);
        own.into_iter().filter(takes).collect()
    }
}

impl RenderOnce for Overall {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let connections = self.connections(cx);
        let Some(first) = self.environments.first() else {
            return div();
        };
        let name = format!("overall-{first}-{}", self.provider.id());
        let id = ElementId::from(SharedString::from(name.clone()));
        let shown = held(&id, self.provider, &connections, window, cx);
        if shown.is_empty() {
            return div();
        }
        let look = cx.look();
        // 1.x folds the page's columns at a width of its window, and the limits at their own.
        let narrow = window.viewport_size().width <= px(1000.);
        let (wide, watch) = container_width(&id, window, cx);
        let folded = wide.is_some_and(|wide| wide <= look.text_xs * FOLDS);
        let bars = div().relative().min_w(px(0.)).child(watch).child(limits(
            &id,
            &shown,
            Shape::Columns { folded },
            cx,
        ));
        let label = spoken_heading("Overall usage")
            .sized(look.text_base, &look)
            .weight(600.)
            .text_color(look.text_secondary)
            .child("Overall usage");
        let around = div()
            .w_full()
            .px(px(16.))
            .pt(px(14.))
            .pb(px(16.))
            .border_t_1()
            .border_color(look.border);
        let within = match narrow {
            true => around
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(label)
                .child(bars),
            false => around
                .flex()
                .items_start()
                .gap(px(24.))
                .child(share(label, 0.7).min_w(px(160.)))
                .child(share(bars, 2.)),
        };
        div().w_full().child(measured(name, within))
    }
}

/// `child` with `part` of the row's width, as a grid's `fr` has it.
fn share(child: impl IntoElement, part: f32) -> gpui_kit::Div {
    let mut share = div().min_w(px(0.)).child(child);
    let style = share.style();
    style.flex_grow = Some(part);
    style.flex_shrink = Some(1.);
    style.flex_basis = Some(px(0.).into());
    share
}
