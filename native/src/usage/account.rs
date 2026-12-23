//! AccountUsage.svelte: an account's limits and credits on its card in Connections, with what else the
//! account says. Only the limits a reading reports show; until the account's first one, which a
//! connected account is about to have, those it may have wait as Checking…
use super::{
    controls::{Whose, controls},
    credit_view::{Reads, credits},
    figures::Figures,
    limits::{account_limits, checked_label, percentage, reset_label, reset_time},
    pace::{Standing, State},
    readings,
    shown::{Limit, as_meter, pace_mark},
    state,
};
use crate::{
    format::{self, Look, Millis},
    look::HasLook,
    model::{HasModel, accounts::UsageKey},
    ui::{Hinted, TextStyles, container_width, measured, spinner, spoken},
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    Styled, Window, div, prelude::*, px,
};

/// Below this width, counted in the size of the text around it, the limits stand one under
/// another.
const FOLDS: f32 = 32.2;
const BUDGET: &str = "Remaining share of the full limit available per hour or day until reset.";

#[derive(IntoElement)]
pub struct AccountUsage {
    connection: SharedString,
    unavailable: Option<SharedString>,
    about: Option<Pixels>,
}

/// The usage of the account on `connection`. `unavailable` says why it cannot be read, where it
/// cannot.
pub fn account(connection: SharedString, unavailable: Option<SharedString>) -> AccountUsage {
    AccountUsage {
        connection,
        unavailable: unavailable.filter(|reason| !reason.is_empty()),
        about: None,
    }
}

impl AccountUsage {
    /// How wide it is about to be, for the first time it is drawn.
    pub fn about(mut self, wide: Pixels) -> Self {
        self.about = Some(wide);
        self
    }
}

fn moment(at: Millis) -> String {
    format::time(at, Look::Moment)
}

fn limit(id: ElementId, limit: &Limit, stale: bool, now: Millis, cx: &App) -> AnyElement {
    let look = cx.look();
    let own = |part: &'static str| ElementId::from((id.clone(), SharedString::from(part)));
    let label = limit.window.label.clone();
    let heading = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mb(px(8.))
        .sized(look.text_xs, &look)
        .weight(500.)
        .text_color(look.text_secondary)
        .child(div().flex_1().min_w(px(0.)).child(label.clone()))
        .child(
            div()
                .sized(look.text_sm, &look)
                .figures(&look)
                .text_color(look.text)
                .child(limit.value()),
        )
        .child(pace_mark(
            own("pace"),
            &limit.pace,
            limit.pace.describe(),
            cx,
        ));
    let read = Limit {
        old: stale,
        ..limit.clone()
    };
    let name = format!("{label} limit used");
    let meter = as_meter(div(), own("meter"), name, limit.used(), read.bar_value(now))
        .when_some(limit.bar_title(now), |this, title| this.hint(title))
        .child(measured(own("bar").to_string(), limit.bar(cx).compact()));
    let meta = limit.used().map(|_| {
        let resets = reset_time(&limit.window.resets_at).map(moment);
        let budget = limit
            .pace
            .budget
            .filter(|_| limit.pace.state != State::Exhausted);
        let budget = budget.map(|budget| {
            let share = percentage(budget.share);
            let says = format!("Budget {share}/{}", budget.unit);
            spoken(own("budget"), says.clone()).hint(BUDGET).child(says)
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(12.))
            .gap_y(px(5.))
            .mt(px(8.))
            .text_size(look.text_xs)
            .leading(look.leading_snug)
            .text_color(look.text_muted)
            .child(
                spoken(own("reset"), reset_label(&limit.window.resets_at, now))
                    .when_some(resets, |this, at| this.hint(at))
                    .child(reset_label(&limit.window.resets_at, now)),
            )
            .children(budget)
    });
    let advice = (limit.pace.state == State::Exhausted).then(|| {
        spoken(own("advice"), limit.pace.advice)
            .mt(px(8.))
            .text_size(look.text_xs)
            .leading(look.leading_normal)
            .text_color(limit.pace.tone().color(&look))
            .child(limit.pace.advice)
    });
    div()
        .id(id.clone())
        .role(Role::Group)
        .aria_label(format!("{label} usage"))
        .min_w(px(0.))
        .child(heading)
        .child(meter)
        .children(meta)
        .children(advice)
        .into_any_element()
}

impl RenderOnce for AccountUsage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let model = cx.model().clone();
        let id = ElementId::from(SharedString::from(format!("usage-{}", self.connection)));
        let fleet = &model.workspace.read(cx).settings().fleet;
        let Some(account) = fleet.account_of(&self.connection).cloned() else {
            return div();
        };
        let now = state::now(cx);
        let key = UsageKey {
            provider: account.provider,
            connection: Some(self.connection.clone()),
            ..UsageKey::default()
        };
        let accounts = model.accounts.read(cx);
        let held = accounts.usage(&key);
        let ready = accounts.can_ask(account.provider, Some(&self.connection), cx);
        // A newer reading is under way or can be had, so the last one stands as it was read.
        let renewing = held.error.is_none()
            && (held.loading || ready || readings::awaits(&self.connection, cx));
        let unavailable = self.unavailable;
        let snapshot = held.value.as_ref();
        let failed = held.error.is_some() || (unavailable.is_some() && !renewing);
        let first = snapshot.is_none() && unavailable.is_none();
        let checking = held.error.is_none() && (held.loading || first);
        let standing = Standing { failed, renewing };
        let limits = account_limits(snapshot, account.provider, checking).into_iter();
        let limits: Vec<Limit> = limits
            .map(|window| Limit::new(window, snapshot, now, standing))
            .collect();
        let stale = snapshot.is_some() && (failed || limits.iter().any(|limit| limit.old));

        let says: SharedString = match snapshot {
            Some(_) if held.loading => "Updating…".into(),
            None if held.loading => "Checking usage…".into(),
            _ if stale => "Last reported".into(),
            Some(snapshot) => checked_label(snapshot.checked_at, now).into(),
            None => "No reading yet".into(),
        };
        let spins = held.loading.then(|| spinner(12., look.text_faint, cx));
        let status = spoken((id.clone(), "status"), says.clone())
            .flex()
            .items_center()
            .gap(px(6.))
            .children(spins)
            .child(says);
        let read = snapshot.map(|snapshot| moment((snapshot.checked_at * 1000.) as Millis));
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .mb(px(12.))
            .sized(look.text_xs, &look)
            .weight(500.)
            .text_color(look.text_muted)
            .child("Usage")
            .child(
                status
                    .id((id.clone(), "status"))
                    .whitespace_nowrap()
                    .weight(400.)
                    .text_color(look.text_faint)
                    .when_some(read, |this, read| this.hint(read)),
            );

        let (wide, watch) = container_width(&id, window, cx);
        let wide = wide.or(self.about).unwrap_or(look.page_px(600.));
        let folded = wide <= look.text_md * FOLDS;
        let column = if folded { wide } else { (wide - px(28.)) / 2. };
        let reads = Reads {
            loading: held.loading,
            stale,
            in_panel: false,
        };
        let own_credits = credits(account.provider, snapshot, reads, column, cx);
        let shown = limits.iter().map(|one| {
            let id = (id.clone(), one.window.id.clone()).into();
            limit(id, one, stale, now, cx)
        });
        let shown: Vec<AnyElement> = shown.chain(own_credits).collect();
        let nothing = unavailable.is_some() && snapshot.is_none();
        let grid = (!nothing).then(|| match folded {
            true => div().flex().flex_col().gap(px(16.)).children(shown),
            false => div()
                .grid()
                .grid_cols(2)
                .gap_x(px(28.))
                .gap_y(px(18.))
                .children(shown),
        });

        let whose = Whose {
            provider: account.provider,
            connection: self.connection.clone(),
            name: account.name.clone(),
            disabled: unavailable.is_some(),
            in_panel: false,
        };
        let more = controls(&id, whose, snapshot, window, cx);
        // It stays while the account is read again, so that nothing below it moves for that.
        let none = limits.is_empty() && snapshot.is_some_and(|snapshot| !snapshot.partial);
        let note = unavailable
            .or(held.error.clone())
            .or_else(|| none.then(|| "No limits reported.".into()));
        let note = note.map(|note| {
            spoken("usage-note", note.clone())
                .mt(px(8.))
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child(note)
        });
        let section = div()
            .id(id.clone())
            .role(Role::Region)
            .aria_label(format!("Usage for {}", account.name))
            .relative()
            .min_w(px(0.))
            .child(watch)
            .child(heading)
            .children(grid)
            .children(more)
            .children(note);
        div()
            .min_w(px(0.))
            .child(measured(format!("usage {}", self.connection), section))
    }
}
