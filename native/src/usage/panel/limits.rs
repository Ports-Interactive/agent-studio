//! The limits of the chat's account, how far each is against how far it should be by now, the account's
//! credits, and the other accounts of its computer the chat can go on with.
use super::Shown;
use crate::{
    frame,
    kit::{Child, El, dot, el, meter},
    look::HasLook,
    model::{ChatSettings, HasModel, Provider, accounts::UsageKey, limits, next::Picked},
    ui::account_color,
    usage::{
        controls::{Whose, inside},
        credits::reading,
        estimate::share_label,
        limits::{Shows, checked_label, percentage, reset_label, visible_limits},
        pace::State,
        shown::Limit,
    },
};
use gpui_kit::{App, SharedString, Window};

/// Another account the chat can go on with, by its connection, with the limit that would stop it first.
struct Other {
    connection: SharedString,
    account: SharedString,
    name: SharedString,
    tightest: Option<(SharedString, f64)>,
}

/// The limit of the account that would stop a chat of `settings` first.
fn tightest(
    settings: &ChatSettings,
    connection: &SharedString,
    cx: &App,
) -> Option<(SharedString, f64)> {
    let of = ChatSettings {
        connection_id: Some(connection.clone()),
        ..settings.clone()
    };
    let usage = cx.model().accounts.read(cx).usage(&UsageKey::of(&of)).value;
    let shows = Shows {
        provider: settings.provider,
        model: &settings.model,
        ..Shows::default()
    };
    let limits = visible_limits(usage.as_ref(), shows).into_iter();
    let used = limits.filter_map(|own| Some((own.label.clone(), own.used_percent?)));
    used.max_by(|one, other| one.1.total_cmp(&other.1))
}

/// The other accounts of the chat's agent where it runs, those with the most room first.
fn others(shown: &Shown, cx: &App) -> Vec<Other> {
    let model = cx.model();
    let fleet = &model.workspace.read(cx).settings().fleet;
    let own = shown.settings.connection_id.as_ref();
    let mut others: Vec<Other> = model
        .next
        .read(cx)
        .switchable(cx)
        .into_iter()
        .filter(|id| Some(id) != own)
        .filter_map(|id| {
            let account = fleet.account_of(&id)?;
            Some(Other {
                tightest: tightest(&shown.settings, &id, cx),
                account: account.id.clone(),
                name: account.name.clone(),
                connection: id,
            })
        })
        .collect();
    let used = |own: &Other| own.tightest.as_ref().map_or(f64::MAX, |own| own.1);
    others.sort_by(|one, other| used(one).total_cmp(&used(other)));
    others
}

/// Has the chat go on with the account of `connection`, from its next message on. One a limit stopped
/// goes on with it at once.
fn switch(connection: SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let next = model.next.clone();
    next.update(cx, |next, cx| {
        let settings = ChatSettings {
            connection_id: Some(connection),
            ..next.settings(cx)
        };
        next.change(settings, Some(Picked::Agent), cx);
    });
    let Some(chat) = model.nav.read(cx).chat().cloned() else {
        return;
    };
    let now = model.clock.read(cx).now();
    let row = model.workspace.read(cx).row(&chat).cloned();
    if row.is_some_and(|row| limits::at_limit(&row, now)) {
        crate::composer::continue_after_limit(&chat, cx);
    }
}

fn limit(shown: &Shown, own: &Limit) -> El {
    let tone = own.tone();
    let used = own.used();
    let resets = match used {
        Some(_) => reset_label(&own.window.resets_at, shown.now),
        None => String::new(),
    };
    let stands = match own.pace.state {
        State::Below => "Room left",
        State::OnTrack => "Even",
        State::Ahead => "Ahead of even use",
        State::Exhausted => "Used up",
        State::Unknown => "",
    };
    let share = (own.share > 0.).then(|| format!("this chat {}", share_label(own.share)));
    let old = own.old.then(|| "last reported".to_owned());
    let budget = own
        .pace
        .budget
        .filter(|_| own.pace.state != State::Exhausted);
    let budget = budget.map(|own| format!("{} left a {}", percentage(own.share), own.unit));
    let parts = [
        Some(stands.to_owned()).filter(|own| !own.is_empty()),
        share,
        old,
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    let value = used.map_or("Checking…".into(), |used| format!("{}%", used.round()));
    let small = el("small").child(parts.join(", "));
    let small = match budget {
        Some(budget) => small.title(budget),
        None => small,
    };
    let row = el("div.limit")
        .key(SharedString::from(format!("limit/{}", own.window.id)))
        .attr("data-tone", tone.word())
        .role("group")
        .says(format!(
            "{}: {value}, {}",
            own.window.label,
            parts.join(", ")
        ))
        .child(
            el("span")
                .child(el("b").child(own.window.label.clone()))
                .child(el("small").child(resets)),
        )
        .child(meter(used.unwrap_or(0.), own.pace.recommended(), tone))
        .child(el("span").child(el("b").child(value)).child(small));
    match own.bar_title(shown.now) {
        Some(title) => row.title(title),
        None => row,
    }
}

/// All of it, as it stands inside the side panel.
pub fn limits(shown: &Shown, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let provider = shown.settings.provider;
    let connection = shown.settings.connection_id.clone();
    let settings = cx.model().workspace.read(cx).settings();
    let account = connection
        .as_deref()
        .and_then(|id| settings.fleet.account_of(id));
    let name = account.map_or(provider.name().into(), |account| account.name.clone());
    let look = cx.look();
    let color = account.map(|account| account_color(settings.account_color(&account.id), &look));
    let read = shown.snapshot.as_ref();
    let read = read.map(|snapshot| checked_label(snapshot.checked_at, shown.now));
    let (old, read) = (shown.is_stale(), read.unwrap_or_default());
    let who = el("div.who-line")
        .children(color.map(|color| dot(color, Some(11.))))
        .child(el("b").title(read.clone()).child(name.clone()))
        .child(el("small").child(provider.name()))
        .child(el("span.gap"))
        .children(old.then(|| el("small").child(read)));
    let mut all: Vec<Child> = vec![who.into()];
    if let Some(error) = &shown.error {
        all.push(
            el("p.bad")
                .role("alert")
                .says(error.clone())
                .child(error.clone())
                .into(),
        );
    }
    all.extend(
        shown
            .limits
            .iter()
            .map(|own| Child::from(limit(shown, own))),
    );
    if shown.limits.is_empty() {
        let says = if shown.checking {
            "Checking…"
        } else {
            "No limit reported."
        };
        all.push(el("p.none").child(says).into());
    }
    if let Some(connection) = connection {
        let whose = Whose {
            provider,
            name: name.clone(),
            disabled: shown.error.is_some() || !shown.ready,
            in_panel: true,
            connection,
        };
        all.extend(inside(whose, shown.snapshot.as_ref(), window, cx));
    }
    if matches!(provider, Provider::Claude | Provider::Codex)
        && let Some(credits) = reading(provider, shown.snapshot.as_ref())
        && credits.is_reported()
    {
        let row = |name: String, value: String| {
            let value = el("dd").child(value);
            el("div").child(el("dt").child(name)).child(value)
        };
        let first = row("Credits".into(), credits.value);
        let rows = credits
            .rows
            .into_iter()
            .map(|(name, value)| row(name.to_owned(), value));
        all.push(
            el("dl")
                .key("credits")
                .child(first)
                .children(rows.collect::<Vec<_>>())
                .into(),
        );
    }
    let others = others(shown, cx);
    if !others.is_empty() {
        all.push(el("h4").child("More room on this computer").into());
    }
    let look = cx.look();
    all.extend(others.into_iter().map(|own| {
        let settings = cx.model().workspace.read(cx).settings();
        let color = account_color(settings.account_color(&own.account), &look);
        let small = own
            .tightest
            .map(|(name, used)| format!("{name} {}%", used.round()));
        let connection = own.connection.clone();
        let row = el("button.line")
            .key(SharedString::from(format!("go-on/{connection}")))
            .title("Go on with this account")
            .child(dot(color, None))
            .child(el("span.name").child(el("span").child(own.name)))
            .children(small.map(|small| el("small").child(small)))
            .press(move |_, _, cx| switch(connection.clone(), cx));
        Child::from(row)
    }));
    all.push(
        el("button.soft")
            .key("all-accounts")
            .child("All accounts")
            .press(|_, _, cx| frame::go_usage("limits", cx))
            .into(),
    );
    all
}
