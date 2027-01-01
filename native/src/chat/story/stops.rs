//! How a reply ended that did not finish: the usage limit that stopped it, with when the chat goes on and
//! another account to go on with, or what went wrong. Once its chat went on, a line says it. What cut it off
//! from outside is told of by `crate::stops`.
use super::tree::{Leaf, leaf};
use crate::{
    chat::{Of, pick_account, recall::standing},
    composer,
    kit::{El, dot, el, icon, soft},
    look::HasLook,
    model::{
        HasModel, Message, Status,
        limits::{self, continue_label, limit_of},
    },
    sidebar, stops,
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

/// Whether the reply `of` still stands as it was read while it ran: it goes on, or its reader was further up in it as it
/// ended and is not back at the end yet.
pub fn is_open(of: &Of, cx: &App) -> bool {
    goes_on(of, cx) || standing(&of.page(cx), cx).is_some_and(|own| own.contains(&of.message))
}

/// Whether the reply `of` runs, or something stopped it that waits for its user.
pub fn goes_on(of: &Of, cx: &App) -> bool {
    let goes = |message: &Message| message.is_running() || (of.last && is_stopped(message));
    of.read(cx).is_some_and(goes)
}

/// Whether a usage limit stopped a reply, or anything else that went wrong.
pub fn is_stopped(message: &Message) -> bool {
    message.status == Status::Error || limit_of(message).is_some()
}

/// What stopped a reply in few words, where its provider's text says which limit that is.
fn called(limit: &str) -> Option<String> {
    limits::named(limit).map(|name| format!("{name} reached"))
}

/// The account the chat went on with after the reply `of`, where that is another.
fn went_on(of: &Of, cx: &App) -> Option<(El, SharedString)> {
    let messages = &of.chat.read(cx).messages;
    let at = messages.iter().position(|own| own.id == of.message)?;
    let connection = |own: &Message| own.settings.as_ref()?.connection_id.clone();
    let next = messages[at + 1..].iter().find(|own| own.is_reply())?;
    let other = connection(next) != connection(&messages[at]);
    other.then(|| account(of, next, cx)).flatten()
}

/// What stopped a reply whose chat went on, in a line.
fn passed(of: &Of, cx: &mut App) -> Option<Leaf> {
    let message = of.read(cx)?;
    let limit = limit_of(message);
    let error = message.error.clone().filter(|error| !error.is_empty());
    let whole = limit.clone().or(error)?;
    let own = of.clone();
    let version = made_of((message.changes, of.chat.read(cx).messages.len()));
    let said = limit.is_none().then(|| whole.clone());
    let draw = move |line: El, _: &mut Window, cx: &mut App| {
        let Some(limit) = &limit else {
            let words = selectable(own.key("error/words"), whole.clone());
            return line
                .child(icon("circle-alert", 14.))
                .child(el("span").put(words));
        };
        let of = own.read(cx).and_then(|message| account(&own, message, cx));
        let mut said = el("span").child(called(limit).unwrap_or_else(|| limit.to_string()));
        if let Some((dot, name)) = of {
            said = said.child(" on ").child(dot).child(format!(" {name}"));
        }
        said = match went_on(&own, cx) {
            Some((dot, name)) => said
                .child(". Went on with ")
                .child(dot)
                .child(format!(" {name}.")),
            None => said.child(". Went on."),
        };
        line.child(icon("gauge", 14.))
            .title(limit.clone())
            .child(said)
    };
    let line = leaf(of.key("ended"), version, || el("p.aside"), draw);
    Some(line.says(move |_| said.clone().map(Said::one).unwrap_or_default()))
}

/// What stopped a reply, or nothing where it finished or its user stopped it.
pub fn stopped(of: &Of, cx: &mut App) -> Option<Leaf> {
    if let Some(cut) = stops::card(of, cx) {
        return cut;
    }
    if !goes_on(of, cx) {
        return passed(of, cx);
    }
    let message = of.read(cx)?;
    if let Some(limit) = limit_of(message) {
        let version = made_of((message.changes, of.last));
        let short = called(&limit).map(SharedString::from);
        let (own, said) = (of.clone(), short.unwrap_or_else(|| limit.clone()));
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
    let plan = limits::continuation(message).filter(|_| of.last);
    let named = account(of, message, cx);
    // Another model has room where the limit is of this one alone.
    let family = message
        .model_name
        .as_ref()
        .and_then(|name| name.split(' ').next());
    let alone = family.is_some_and(|family| {
        family.len() > 2 && limit.to_lowercase().contains(&family.to_lowercase())
    });
    // The time is read only while something here changes with it.
    let now = if plan.is_some() { cx.clock() } else { 0 };
    let goes_on = plan.as_ref().and_then(|plan| match plan.held {
        true => (plan.at <= now).then(|| "the limit reset".to_owned()),
        false => {
            let says = continue_label(plan.at, now);
            Some(
                says.replace("Continues", "goes on by itself")
                    .replace("Waiting", "waiting"),
            )
        }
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
    let light = sidebar::light_of(&of.chat_id, cx).draw();
    let light = light.unwrap_or_else(|| el("i.light.wait").own("--left", "100%"));
    let short = called(limit).map(SharedString::from);
    let words = selectable(
        of.key("limit/words"),
        short.unwrap_or_else(|| limit.clone()),
    );
    let words = el("span")
        .child(el("b").title(limit.clone()).put(words))
        .child(more);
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
    let models = (idle && alone).then(|| {
        soft("Another model")
            .key(of.key("limit/model"))
            .press(composer::pick_model)
    });
    let (held, waits) = match &plan {
        Some(plan) if ours => (plan.held && plan.at <= now, !plan.held),
        _ => (false, false),
    };
    card.role("status")
        .child(light)
        .child(words)
        .children(another)
        .children(models)
        .children(held.then(|| act("continue", "Go on", sidebar::go_on)))
        .children(held.then(|| act("dismiss", "Dismiss", sidebar::dismiss)))
        .children(waits.then(|| act("cancel", "Stop here", sidebar::stay)))
}
