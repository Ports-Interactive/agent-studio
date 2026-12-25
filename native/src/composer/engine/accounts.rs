//! The accounts of an agent, with what is used of each: its week, and Fable's own where that counts.
use super::{
    offers::{Offer, accounts as offered},
    target::Target,
};
use crate::{
    chat,
    kit::{Child, El, dot, el, icon, item, meter},
    model::ChatSettings,
    usage::{Share, Slot, limits_of},
};
use gpui_kit::{App, SharedString, Window};

/// A column of the list, none for one that only keeps its room.
type Column = Option<Slot>;

fn columns(settings: &ChatSettings, shares: &[Vec<Share>], keeps: bool) -> Vec<Column> {
    let reports = |slot: Slot| {
        shares
            .iter()
            .flatten()
            .any(|share| share.slot == Some(slot))
    };
    // Two columns for every agent of a new chat, so that nothing moves from one to the next.
    match settings.provider {
        crate::model::Provider::Claude => vec![Some(Slot::Weekly), Some(Slot::FableWeekly)],
        _ if reports(Slot::FiveHour) => vec![Some(Slot::FiveHour), Some(Slot::Weekly)],
        _ if keeps => vec![Some(Slot::Weekly), None],
        _ => vec![Some(Slot::Weekly)],
    }
}

/// How much of one limit is used, or when there is more again.
fn cell(column: Column, shares: &[Share]) -> El {
    let Some(slot) = column else {
        return el("span");
    };
    // An account whose five hours are used up is out too, whatever is left of its week.
    let short = shares
        .iter()
        .find(|own| own.slot == Some(Slot::FiveHour) && own.is_full());
    let own = shares.iter().find(|own| own.slot == Some(slot));
    let own = short.filter(|_| slot == Slot::Weekly).or(own);
    let Some(share) = own else {
        return el("span.none").child("–");
    };
    if share.is_full() {
        let back = share.back.as_ref();
        let says = back.map_or("Used up".into(), |back| format!("Back {back}"));
        return el("span.acc-back").child(says);
    }
    let Some(used) = share.used else {
        return el("span.none").child("–");
    };
    el("span.acc-v")
        .attr("data-tone", share.tone.word())
        .child(meter(used, None, share.tone))
        .child(el("b").child(share.percent()))
}

/// `full`: nothing is left of one of its limits that count for the model chosen.
fn row(
    offer: Offer,
    (on, full): (bool, bool),
    (shares, columns): (&[Share], &[Column]),
    target: &Target,
) -> Child {
    let mut cells: Vec<Child> = match offer.signs_in {
        true => {
            let mut cells: Vec<Child> = columns.iter().skip(1).map(|_| el("span").into()).collect();
            cells.push(el("span.none").child("Sign in").into());
            cells
        }
        false => columns
            .iter()
            .map(|column| cell(*column, shares).into())
            .collect(),
    };
    let mark = match offer.color {
        Some(color) => dot(color, None),
        None => el("span"),
    };
    let mut whole: Vec<Child> = vec![mark.into(), el("span").child(offer.name.clone()).into()];
    whole.append(&mut cells);
    let says: Vec<&str> = shares.iter().map(|share| &*share.says).collect();
    let entry = item(offer.name.clone())
        .class("acc")
        .on(on)
        .stays()
        .whole(whole);
    let entry = if full { entry.class("is-full") } else { entry };
    let entry = match says.is_empty() {
        true => entry,
        false => entry.title(says.join("\n")),
    };
    let target = target.clone();
    entry
        .press(move |_: &mut Window, cx: &mut App| {
            target.choose_account(offer.connection.clone(), cx);
            // One to sign in to is chosen, and shown where its sign-in is.
            if offer.signs_in {
                chat::open_connections(offer.connection.clone(), cx);
            }
        })
        .into()
}

/// The accounts the next message can go with. `least`: also the one with the most room, whichever that
/// is, as a new chat can.
pub fn accounts(
    target: &Target,
    settings: &ChatSettings,
    least: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let own = settings.connection_id.as_ref();
    let offers = offered(settings.provider, own, cx);
    let shares: Vec<Vec<Share>> = offers
        .iter()
        .map(|offer| {
            let of = ChatSettings {
                connection_id: offer.connection.clone(),
                ..settings.clone()
            };
            limits_of(&of, true, cx)
        })
        .collect();
    let columns = columns(settings, &shares, least);
    let head = columns.iter().map(|column| {
        let name = column.map_or("", Slot::label);
        el("small").child(name)
    });
    let follows = target.is_least(cx);
    let best = least.then(|| target.least(cx)).flatten();
    let best = best.and_then(|id| {
        let name = offers
            .iter()
            .find(|offer| offer.connection.as_ref() == Some(&id))?;
        Some(name.name.clone())
    });
    // Its line has room for every agent once one of them has several accounts, so that nothing moves.
    let several = |agent| offered(agent, None, cx).len() > 1;
    let chooses = least && (follows || super::offers::agents(cx).into_iter().any(several));
    let best = chooses.then(|| {
        let of = target.clone();
        let now = best.map(|name| el("small").child(format!(" now {name}")));
        let words = el("span").child("Least used").children(now);
        let whole: Vec<Child> = [icon("sparkles", 14.), words]
            .into_iter()
            .chain(columns.iter().map(|_| el("span")))
            .map(Into::into)
            .collect();
        let entry = item("Least used")
            .class("acc")
            .on(follows)
            .stays()
            .whole(whole);
        entry.press(move |_, cx| of.choose_least(cx))
    });
    let rows: Vec<Child> = offers
        .into_iter()
        .zip(&shares)
        .map(|(offer, shares)| {
            let on = !follows && offer.connection.as_ref() == own;
            let of = ChatSettings {
                connection_id: offer.connection.clone(),
                ..settings.clone()
            };
            let full = limits_of(&of, false, cx).iter().any(Share::is_full);
            row(offer, (on, full), (shares, &columns), target)
        })
        .collect();
    let list = el("div.acc-list").children(rows);
    let list = crate::kit::scrolled("accounts", list, window, cx);
    el("div.accounts")
        .class_if(least, "steady")
        .own("--n", columns.len())
        .child(
            el("div.acc-head")
                .child(el("span"))
                .child(el("span"))
                .children(head),
        )
        .children(best)
        .child(list)
}

/// The name of an account in one line, for what names who pays.
pub fn payer(settings: &ChatSettings, cx: &App) -> Option<(SharedString, gpui_kit::Hsla)> {
    super::offers::account_of(settings.connection_id.as_deref(), cx)
}
