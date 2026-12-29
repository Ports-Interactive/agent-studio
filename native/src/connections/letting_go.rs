//! Letting go of an account on a computer, or everywhere. Its chats stay and so do its login files, so
//! that Undo brings it back as it was. Its CLI signs out nowhere. Connected again later the account gets
//! another folder and signs in anew, and nothing takes the old folder with its login away.
use super::standing::Standing;
use crate::{
    kit,
    model::{HasModel, fleet},
};
use gpui_kit::{App, SharedString, Window};
use serde_json::Value;

/// The entries of `list` of the registry that `goes` tells of, as they are kept.
fn kept(list: &str, goes: impl Fn(&Value) -> bool, cx: &App) -> Vec<Value> {
    let raw = cx.model().workspace.read(cx).settings().raw();
    let entries = raw.get("fleet").and_then(|fleet| fleet[list].as_array());
    let entries = entries.into_iter().flatten();
    entries.filter(|entry| goes(entry)).cloned().collect()
}

/// Lets go of the connections `ids`, and with `account` of that too. `says` tells of it, with the way back.
fn let_go(ids: Vec<SharedString>, account: Option<SharedString>, says: String, cx: &mut App) {
    let is = |entry: &Value, ids: &[SharedString]| ids.iter().any(|id| entry["id"] == **id);
    let connections = kept("connections", |entry| is(entry, &ids), cx);
    let own: Vec<SharedString> = account.into_iter().collect();
    let accounts = kept("accounts", |entry| is(entry, &own), cx);
    let (gone, labels) = (ids.clone(), own);
    let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
        let fleet = fleet::registry(raw);
        fleet::entries(fleet, "connections").retain(|entry| !is(entry, &gone));
        fleet::entries(fleet, "accounts").retain(|entry| !is(entry, &labels));
    });
    cx.spawn(async move |cx| {
        let saved = saved.await;
        cx.update(|cx| match saved {
            Err(error) => kit::tell(error, cx),
            Ok(()) => {
                let known = cx.model().accounts.clone();
                for id in &ids {
                    known.update(cx, |known, cx| known.forget(id, cx));
                }
                let back = move |_: &mut Window, cx: &mut App| {
                    bring_back(connections.clone(), accounts.clone(), cx);
                };
                kit::tell_with(says, "Undo", back, cx);
            }
        });
    })
    .detach();
}

/// Has what was let go of be there again.
fn bring_back(connections: Vec<Value>, accounts: Vec<Value>, cx: &mut App) {
    let ids: Vec<SharedString> = connections
        .iter()
        .filter_map(|entry| Some(entry["id"].as_str()?.to_owned().into()))
        .collect();
    let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
        let fleet = fleet::registry(raw);
        for (list, gone) in [("accounts", &accounts), ("connections", &connections)] {
            let entries = fleet::entries(fleet, list);
            for entry in gone {
                if !entries.iter().any(|known| known["id"] == entry["id"]) {
                    entries.push(entry.clone());
                }
            }
        }
    });
    cx.spawn(async move |cx| {
        let saved = saved.await;
        cx.update(|cx| match saved {
            Err(error) => kit::tell(error, cx),
            Ok(()) => {
                let known = cx.model().accounts.clone();
                for id in &ids {
                    known.update(cx, |known, cx| known.check(id, cx));
                }
            }
        });
    })
    .detach();
}

/// Whether this window may let go of `connection`: this computer's own, or of one that takes that from
/// others.
pub fn may_let_go(connection: &str, cx: &App) -> bool {
    let standing = Standing::of(cx);
    let own = standing.fleet.connection(connection);
    own.is_some_and(|own| {
        let place = &own.environment_id;
        standing.is_here(place) || standing.takes_sign_ins(place, false)
    })
}

/// Asks before the account of `connection` signs out on its computer, called `computer`.
pub fn sign_out(
    connection: &SharedString,
    computer: &SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let Some(name) = fleet
        .account_of(connection)
        .map(|account| account.name.clone())
    else {
        return;
    };
    let (id, computer) = (connection.clone(), computer.clone());
    kit::sure(format!("Sign {name} out on {computer}?"), "Sign out")
        .danger()
        .text("Its chats stay, and so do its files.")
        .ask(
            move |_, cx| {
                let says = format!("Signed out on {computer}.");
                let_go(vec![id.clone()], None, says, cx);
            },
            window,
            cx,
        );
}

/// Asks before the account `account` goes from every computer.
pub fn remove(
    account: &SharedString,
    then: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let Some(name) = fleet.account(account).map(|own| own.name.clone()) else {
        return;
    };
    let ids: Vec<_> = fleet
        .connections_of(account)
        .map(|own| own.id.clone())
        .collect();
    let account = account.clone();
    let asks = kit::sure(format!("Remove {name}?"), "Remove").danger();
    let asks = match ids.is_empty() {
        true => asks.text("Its chats stay."),
        false => asks.text("It signs out on every computer. Its chats stay."),
    };
    asks.ask(
        move |_, cx| {
            let says = format!("{name} is removed.");
            let_go(ids.clone(), Some(account.clone()), says, cx);
            then(cx);
        },
        window,
        cx,
    );
}
