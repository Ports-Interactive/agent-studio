//! The accounts of an agent, with what is used of each: its five hours where one of them has that limit,
//! its week, and Fable's own where that counts.
use super::{
    offers::{self, Offer, accounts as offered},
    target::Target,
};
use crate::{
    chat,
    kit::{Child, El, MenuAt, dot, el, icon, item},
    model::{ChatSettings, HasModel, Provider},
    usage::{Share, Slot, limits_of},
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// A column of the list, none for one that only keeps its room.
type Column = Option<Slot>;
type Chooses = Rc<dyn Fn(&Offer, &mut Window, &mut App)>;

/// The limits the accounts of `provider` have a bar for.
fn limits(provider: Provider, shares: &[Vec<Share>]) -> Vec<Slot> {
    let mut all = shares.iter().flatten();
    let short = all.any(|share| share.slot == Slot::FiveHour);
    let shows = |slot: &Slot| match slot {
        Slot::FiveHour => short,
        Slot::Weekly => true,
        Slot::FableWeekly => provider == Provider::Claude,
    };
    Slot::ALL.into_iter().filter(shows).collect()
}

/// The columns of an agent whose accounts have `own`, in a list whose agents have `every` between them:
/// each limit stands in one place whichever agent is chosen.
fn columns(own: &[Slot], every: &[Slot]) -> Vec<Column> {
    let there = Slot::ALL.into_iter().filter(|slot| every.contains(slot));
    let shown = |slot: Slot| Some(slot).filter(|slot| own.contains(slot));
    there.map(shown).collect()
}

/// Whether the menu that holds so many takes more room, so that names keep theirs.
fn is_wide(columns: &[Column]) -> bool {
    columns.len() > 2
}

fn with(settings: &ChatSettings, offer: &Offer) -> ChatSettings {
    ChatSettings {
        connection_id: offer.connection.clone(),
        ..settings.clone()
    }
}

/// What is used of each of `offers`, as `settings` go with it.
fn shares(offers: &[Offer], settings: &ChatSettings, cx: &mut App) -> Vec<Vec<Share>> {
    let of = |offer: &Offer| limits_of(&with(settings, offer), true, cx);
    offers.iter().map(of).collect()
}

/// How one limit stands, or when there is more again.
fn cell(column: Column, shares: &[Share]) -> El {
    let Some(slot) = column else {
        return el("span");
    };
    let Some(share) = shares.iter().find(|own| own.slot == slot) else {
        return el("span.none").child("–");
    };
    // The column says which limit it is, but where an account has one of another length in its place.
    let own_name = share.own_name.clone();
    let own_name = own_name.map(|name| el("small").child(name));
    if share.stand.is_full() {
        let back = share.back.as_ref();
        let says = back.map_or("Used up".into(), |back| format!("Back {back}"));
        let says = el("span").child(says);
        return el("span.acc-back").child(says).children(own_name);
    }
    if share.stand.used.is_none() {
        return el("span.none").child("–");
    }
    let cell = el("span.acc-v.paced")
        .attr("data-tone", share.stand.tone().word())
        .child(share.stand.bar())
        .child(el("b").child(share.stand.percent()));
    let words = share.stand.words();
    match own_name {
        // Beside one another, or over one another where the text is large.
        Some(name) => cell.child(el("span.acc-own").child(name).children(words)),
        None => cell.children(words),
    }
}

/// `full`: nothing is left of one of its limits that count for the model chosen. `stays`: the menu shows
/// more than the accounts.
fn row(
    offer: Offer,
    (on, full, stays): (bool, bool, bool),
    (shares, columns): (&[Share], &[Column]),
    choose: &Chooses,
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
    let name = el("span").child(offer.name.clone());
    let name = match offer.wrong {
        Some(_) => el("span.acc-name")
            .child(name)
            .child(icon("circle-alert", 14.).class("warn")),
        None => name,
    };
    let mut whole: Vec<Child> = vec![mark.into(), name.into()];
    whole.append(&mut cells);
    let entry = item(offer.name.clone()).class("acc").on(on).whole(whole);
    let entry = if full { entry.class("is-full") } else { entry };
    let entry = if stays { entry.stays() } else { entry };
    let wrong = offer.wrong.clone();
    let says = shares.iter().map(|share| share.says.clone());
    let says: Vec<SharedString> = wrong.clone().into_iter().chain(says).collect();
    let entry = match says.is_empty() {
        true => entry,
        false => entry.title(says.join("\n")),
    };
    let choose = choose.clone();
    entry
        .note(wrong.unwrap_or_default())
        .press(move |window, cx| choose(&offer, window, cx))
        .into()
}

/// The rows of `offers`, of which `chosen` is the one the next message goes with.
fn rows(
    offers: Vec<Offer>,
    settings: &ChatSettings,
    (chosen, stays): (Option<&SharedString>, bool),
    (shares, columns): (&[Vec<Share>], &[Column]),
    choose: &Chooses,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let mut rows: Vec<Child> = Vec::new();
    for (offer, shares) in offers.into_iter().zip(shares) {
        let on = chosen.is_some_and(|chosen| offer.connection.as_ref() == Some(chosen));
        let full = limits_of(&with(settings, &offer), false, cx);
        let full = full.iter().any(|share| share.stand.is_full());
        rows.push(row(offer, (on, full, stays), (shares, columns), choose));
    }
    let list = el("div.acc-list").children(rows);
    crate::kit::scrolled("accounts", list, window, cx)
}

/// The list under the names of its columns. `least`: as high for every agent.
fn whole(columns: &[Column], least: bool, best: Option<Child>, list: El) -> El {
    let head = columns.iter().map(|column| {
        let name = column.map_or("", Slot::label);
        el("small")
            .key(SharedString::from(format!("column/{name}")))
            .child(name)
    });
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

/// The accounts the next message can go with, and whether the menu that holds them is a wide one.
/// `least`: also the one with the most room, whichever that is, as a new chat can.
pub fn accounts(
    target: &Target,
    settings: &ChatSettings,
    least: bool,
    window: &mut Window,
    cx: &mut App,
) -> (El, bool) {
    let own = settings.connection_id.as_ref();
    let offers = offered(settings.provider, own, cx);
    let used = shares(&offers, settings, cx);
    let shown = limits(settings.provider, &used);
    // As many columns for every agent of a new chat, so that nothing moves from one to the next.
    let mut every = shown.clone();
    if least {
        for agent in offers::agents(cx)
            .into_iter()
            .filter(|agent| *agent != settings.provider)
        {
            let settings = ChatSettings {
                provider: agent,
                model: SharedString::default(),
                ..settings.clone()
            };
            let offers = offered(agent, None, cx);
            every.extend(limits(agent, &shares(&offers, &settings, cx)));
        }
    }
    let mut columns = columns(&shown, &every);
    if least && columns.len() < 2 {
        columns.push(None);
    }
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
    let chooses = least && (follows || offers::agents(cx).into_iter().any(several));
    let best: Option<Child> = chooses.then(|| {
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
        entry.press(move |_, cx| of.choose_least(cx)).into()
    });
    let of = target.clone();
    let choose: Chooses = Rc::new(move |offer: &Offer, _: &mut Window, cx: &mut App| {
        of.choose_account(offer.connection.clone(), cx);
        // One to sign in to is chosen, and shown where its sign-in is.
        if offer.signs_in {
            chat::open_connections(offer.connection.clone(), cx);
        }
    });
    let chosen = own.filter(|_| !follows);
    let list = rows(
        offers,
        settings,
        (chosen, true),
        (&used, &columns),
        &choose,
        window,
        cx,
    );
    (whole(&columns, least, best, list), is_wide(&columns))
}

/// Opens the accounts the chat `chat` can go on with, at `at`: those with the most room come first.
/// `choose` is told which of the others was pressed.
pub fn use_account(
    chat: &SharedString,
    at: MenuAt,
    choose: impl Fn(&SharedString, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(chat) = cx.model().workspace.read(cx).row(chat).cloned() else {
        return;
    };
    let (id, settings) = (chat.id.clone(), chat.settings.clone());
    let offers = offers::of_chat(&chat, cx);
    super::look_again(settings.provider, &offers, cx);
    // They stay where they stood as it opened, whatever comes of their readings.
    let mut order: Vec<(bool, f64, Option<SharedString>)> = Vec::new();
    for offer in offers {
        let used = limits_of(&with(&settings, &offer), false, cx);
        let used = used
            .iter()
            .filter_map(|share| share.stand.used)
            .fold(0., f64::max);
        order.push((offer.wrong.is_some(), used, offer.connection));
    }
    order.sort_by(|one, other| one.0.cmp(&other.0).then(one.1.total_cmp(&other.1)));
    let choose = Rc::new(choose);
    let holds = move |window: &mut Window, cx: &mut App| -> Vec<Child> {
        let Some(chat) = cx.model().workspace.read(cx).row(&id).cloned() else {
            return Vec::new();
        };
        let (settings, own) = (&chat.settings, chat.settings.connection_id.clone());
        let mut offers = offers::of_chat(&chat, cx);
        offers.sort_by_key(|offer| order.iter().position(|own| own.2 == offer.connection));
        let used = shares(&offers, settings, cx);
        let shown = limits(settings.provider, &used);
        let columns = columns(&shown, &shown);
        let (now, choose) = (own.clone(), choose.clone());
        let choose: Chooses =
            Rc::new(
                move |offer: &Offer, _: &mut Window, cx: &mut App| match &offer.connection {
                    Some(id) if offer.signs_in => chat::open_connections(Some(id.clone()), cx),
                    Some(id) if now.as_ref() != Some(id) => choose(id, cx),
                    _ => {}
                },
            );
        let marks = (own.as_ref(), false);
        let list = rows(
            offers,
            settings,
            marks,
            (&used, &columns),
            &choose,
            window,
            cx,
        );
        let menu = el("div.engine-menu").class_if(is_wide(&columns), "wide");
        vec![menu.child(whole(&columns, false, None, list)).into()]
    };
    at.label("Account").open(holds, window, cx);
}

/// The name of an account in one line, for what names who pays.
pub fn payer(settings: &ChatSettings, cx: &App) -> Option<(SharedString, gpui_kit::Hsla)> {
    offers::account_of(settings.connection_id.as_deref(), cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_limit_has_one_place_whichever_agent_is_chosen() {
        use Slot::{FableWeekly, FiveHour, Weekly};
        let every = [Weekly, FableWeekly, FiveHour, Weekly];
        assert_eq!(
            columns(&[Weekly, FableWeekly], &every),
            [None, Some(Weekly), Some(FableWeekly)]
        );
        assert_eq!(
            columns(&[FiveHour, Weekly], &every),
            [Some(FiveHour), Some(Weekly), None]
        );
        assert_eq!(columns(&[Weekly], &[Weekly]), [Some(Weekly)]);
    }
}
