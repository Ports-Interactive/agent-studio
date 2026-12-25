//! How a reply ended that did not finish: the usage limit that stopped it, with when the chat goes on and
//! another account to go on with, or what went wrong.
use super::tree::{Leaf, leaf};
use crate::{
    chat::{Of, pick_account},
    composer,
    kit::{El, dot, el, icon, soft},
    look::HasLook,
    model::{
        HasModel, Message, Status,
        limits::{self, continue_label, limit_of},
    },
    sidebar,
    text::{Said, selectable},
    ui::{account_color, made_of},
};
use gpui_kit::{App, SharedString, Window};

/// The account that ran `message`: its color and its name.
fn account(of: &Of, message: &Message, cx: &App) -> Option<(El, SharedString)> {
    let own = message.settings.as_ref();
    let own = own.and_then(|own| own.connection_id.clone());
    let connection = own.or(of.chat.read(cx).settings.connection_id.clone())?;
    let settings = cx.model().workspace.read(cx).settings();
    let account = settings.fleet.account_of(&connection)?;
    let color = account_color(settings.account_color(&account.id), &cx.look());
    Some((dot(color, None), account.name.clone()))
}

/// What stopped a reply, or nothing where it finished or its user stopped it.
pub fn stopped(of: &Of, cx: &mut App) -> Option<Leaf> {
    let message = of.read(cx)?;
    if let Some(limit) = limit_of(message) {
        let version = made_of((message.changes, of.last));
        let (own, said) = (of.clone(), limit.clone());
        let draw = move |card: El, _: &mut Window, cx: &mut App| limited(&own, &limit, card, cx);
        let card = leaf(of.key("limit"), version, || el("div.hold.is-limit"), draw);
        return Some(card.says(move |_| Said::one(said.clone())));
    }
    let error = message.error.clone().filter(|error| !error.is_empty())?;
    let failed = message.status == Status::Error;
    let retries = failed && of.last && !of.read_only && of.chat.read(cx).running().is_none();
    let version = made_of((message.changes, retries));
    let (own, said) = (of.clone(), error.clone());
    let draw = move |card: El, _: &mut Window, cx: &mut App| {
        let words = selectable(own.key("error/words"), error.clone());
        let card = card.role("alert").child(el("p").put(words));
        if !retries {
            return card;
        }
        let chat = own.chat_id.clone();
        let again = el("button.go")
            .key(own.key("retry"))
            .disabled(!composer::can_send(&chat, cx))
            .child("Try again")
            .press(move |_, _, cx| composer::retry(&chat, cx));
        let answers = soft("Answer").key(own.key("answer"));
        let answers = answers.press(|_, _, cx| composer::focus(cx));
        card.child(el("div.acts").child(again).child(answers))
    };
    let card = leaf(of.key("ended"), version, || el("div.ask.bad"), draw);
    Some(card.says(move |_| Said::one(said.clone())))
}

fn limited(of: &Of, limit: &SharedString, card: El, cx: &mut App) -> El {
    let Some(message) = of.read(cx) else {
        return card;
    };
    let provider = of.chat.read(cx).settings.provider;
    let wait = limits::wait(message, provider);
    let plan = limits::continuation(message).filter(|_| of.last);
    let named = account(of, message, cx);
    // The time is read only while something here changes with it.
    let counts = wait.is_some() || plan.is_some();
    let now = if counts { cx.clock() } else { 0 };
    let left = wait.map_or(100, |wait| wait.left(now));
    let goes_on = plan.as_ref().and_then(|plan| match plan.held {
        true => (plan.at <= now).then(|| "the limit reset".to_owned()),
        false => Some(continue_label(plan.at, now)),
    });
    let said: Vec<String> = goes_on.into_iter().collect();
    let more = el("small").children(named.map(|(dot, name)| {
        let name = match said.is_empty() {
            true => name.to_string(),
            false => format!("{name}, "),
        };
        el("span").child(dot).child(" ").child(name)
    }));
    let more = more.children(said);
    let light = el("i.light.wait").own("--left", format!("{left}%"));
    let words = selectable(of.key("limit/words"), limit.clone());
    let words = el("span").child(el("b").put(words)).child(more);
    let ours = of.last && !of.read_only;
    let idle = ours && of.chat.read(cx).running().is_none();
    let switches = idle && !cx.model().next.read(cx).switchable(cx).is_empty();
    let act = |part: &str, label: &'static str, act: fn(&SharedString, &mut App)| {
        let chat = of.chat_id.clone();
        let own = soft(label).key(of.key(format_args!("limit/{part}")));
        own.press(move |_, _, cx| act(&chat, cx))
    };
    let another = switches.then(|| {
        el("button.go")
            .key(of.key("limit/account"))
            .child("Use another account")
            .child(icon("chevron-down", 13.))
            .press(|_, _, cx| pick_account(cx))
    });
    let (held, waits) = match &plan {
        Some(plan) if ours => (plan.held && plan.at <= now, !plan.held),
        _ => (false, false),
    };
    card.role("status")
        .child(light)
        .child(words)
        .children(another)
        .children(held.then(|| act("continue", "Go on", sidebar::go_on)))
        .children(held.then(|| act("dismiss", "Dismiss", sidebar::dismiss)))
        .children(waits.then(|| act("cancel", "Stop here", sidebar::stay)))
}
