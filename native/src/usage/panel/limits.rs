//! The limits of the chat's account, each beside what is expected of it by now, the account's credits, and the
//! other accounts of its computer the chat can go on with.
use super::Shown;
use crate::{
    frame,
    kit::{Child, dot, el},
    look::HasLook,
    model::{ChatSettings, HasModel, Provider, limits, next::Picked},
    ui::account_color,
    usage::{
        Share,
        controls::{Whose, inside},
        credits::reading,
        limits::checked_label,
        line::tightest,
    },
};
use gpui_kit::{App, SharedString, Window};

/// Another account the chat can go on with, by its connection, with the limit that would stop it first.
struct Other {
    connection: SharedString,
    account: SharedString,
    name: SharedString,
    tightest: Option<Share>,
}

/// The other accounts of the chat's agent where it runs, those with the most room first.
fn others(shown: &Shown, cx: &mut App) -> Vec<Other> {
    let model = cx.model().clone();
    let own = shown.settings.connection_id.as_ref();
    let switchable = model.next.read(cx).switchable(cx).into_iter();
    let mut others: Vec<Other> = switchable
        .filter(|id| Some(id) != own)
        .filter_map(|id| {
            let with = ChatSettings {
                connection_id: Some(id.clone()),
                ..shown.settings.clone()
            };
            let tightest = tightest(&with, cx);
            let settings = model.workspace.read(cx).settings();
            let account = settings.fleet.account_of(&id)?;
            Some(Other {
                tightest,
                account: account.id.clone(),
                name: account.name.clone(),
                connection: id,
            })
        })
        .collect();
    let used = |own: &Other| {
        let first = own.tightest.as_ref();
        first.and_then(|own| own.stand.used).unwrap_or(f64::MAX)
    };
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
    let Some(chat) = model.nav.read(cx).of_chat().cloned() else {
        return;
    };
    let now = cx.now();
    let row = model.workspace.read(cx).row(&chat).cloned();
    if row.is_some_and(|row| limits::at_limit(&row, now)) {
        crate::composer::continue_after_limit(&chat, cx);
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
        .child(
            el("b")
                .title(format!("{name}\n{read}").trim_end().to_owned())
                .child(name.clone()),
        )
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
    all.extend(shown.limits.iter().map(|own| {
        let card = own.card(own.name(), shown.now);
        Child::from(card.key(SharedString::from(format!("limit/{}", own.window.id))))
    }));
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
        let connection = own.connection.clone();
        let says = own
            .tightest
            .as_ref()
            .map(|first| format!("\n{}", first.says));
        let stands = own.tightest.map(|first| first.line().class("go-on"));
        let row = el("button.line")
            .key(SharedString::from(format!("go-on/{connection}")))
            .title(format!(
                "Go on with this account{}",
                says.unwrap_or_default()
            ))
            .child(dot(color, None))
            .child(el("span.name").child(el("span").child(own.name)))
            .children(stands)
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
