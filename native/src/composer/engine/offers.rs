//! Who can answer: the agents of the computer the next message works on, and the accounts of each, as far
//! as they can be chosen there.
use crate::{
    composer::standing,
    look::HasLook,
    model::{ChatSettings, HasModel, Location, Provider, Row, settings::Fleet},
    ui::account_color,
};
use gpui_kit::{App, Hsla, SharedString};

/// An account of an agent, or the agent's own CLI where its computer names no account.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub connection: Option<SharedString>,
    pub name: SharedString,
    pub color: Option<Hsla>,
    /// It has to be signed in to first.
    pub signs_in: bool,
    /// Its CLI is not there, or was not looked for yet.
    pub missing: bool,
    /// Why nothing could go with it now.
    pub wrong: Option<SharedString>,
}

/// The connections of `provider` where a chat at `location` runs, or on the computer `computer` where
/// that has nowhere to run one.
fn connected(
    fleet: &Fleet,
    provider: Provider,
    location: Option<&Location>,
    computer: &str,
) -> Vec<SharedString> {
    if let Some(location) = location {
        let there = fleet.connections_at(location, Some(provider)).into_iter();
        return there.map(|connection| connection.id.clone()).collect();
    }
    let views = fleet.computer_views();
    let view = views.iter().find(|view| view.id == computer);
    let places = view.map_or(&[][..], |view| &view.environments);
    let there = fleet.connections.iter().filter(|connection| {
        let account = fleet.account(&connection.account_id);
        account.is_some_and(|account| account.provider == provider)
            && places
                .iter()
                .any(|place| place.id == connection.environment_id)
    });
    there.map(|connection| connection.id.clone()).collect()
}

/// Those of `provider` at `location` of the computer `computer` that can be chosen: whose CLI is there, and
/// `own`, the one a chat has already, whatever became of it. On this computer one can be chosen while it
/// is still looked for. `saved`: the chat has messages already.
fn offered(
    provider: Provider,
    own: Option<&SharedString>,
    (location, computer): (Option<&Location>, &str),
    saved: bool,
    cx: &App,
) -> Vec<Offer> {
    let model = cx.model();
    let (accounts, workspace) = (model.accounts.read(cx), model.workspace.read(cx));
    let settings = workspace.settings();
    let fleet = &settings.fleet;
    let there = connected(fleet, provider, location, computer);
    let look = cx.look();
    let wrong = |id: &SharedString| {
        let with = ChatSettings {
            provider,
            connection_id: Some(id.clone()),
            ..ChatSettings::default()
        };
        standing::hint(&with, location, computer, saved, cx)?.wrong()
    };
    there
        .into_iter()
        .filter(|id| own == Some(id) || accounts.can_choose(id, cx))
        .map(|id| {
            let account = fleet.account_of(&id);
            let status = accounts.status(&id, cx);
            let color =
                account.map(|account| account_color(settings.account_color(&account.id), &look));
            Offer {
                name: account.map_or("Account".into(), |account| account.name.clone()),
                color,
                signs_in: status.is_some_and(|status| status.needs_sign_in()),
                missing: status.is_none_or(|status| !status.installed),
                wrong: wrong(&id),
                connection: Some(id),
            }
        })
        .collect()
}

/// The accounts of `provider` that can be chosen for the next message, `own` among them.
pub fn accounts(provider: Provider, own: Option<&SharedString>, cx: &App) -> Vec<Offer> {
    let next = cx.model().next.read(cx);
    let (location, computer) = (next.location(cx), next.computer(cx));
    let (saved, at) = (next.chat(cx).is_some(), (location.as_ref(), &*computer));
    let mut offers = offered(provider, own, at, saved, cx);
    if offers.is_empty() && saved {
        offers.push(Offer {
            connection: own.cloned(),
            name: provider.name().into(),
            color: None,
            signs_in: false,
            missing: false,
            wrong: None,
        });
    }
    offers
}

/// The accounts the chat `row` can go on with, its own among them.
pub fn of_chat(row: &Row, cx: &App) -> Vec<Offer> {
    let workspace = cx.model().workspace.read(cx);
    let fleet = &workspace.settings().fleet;
    let Some(location) = row.listed_at(fleet, workspace.installation()) else {
        return Vec::new();
    };
    let (own, computer) = (
        row.settings.connection_id.as_ref(),
        fleet.computer_of(&location),
    );
    let at = (Some(&location), &*computer);
    offered(row.settings.provider, own, at, true, cx)
}

/// The agents a new chat can begin with here.
pub fn agents(cx: &App) -> Vec<Provider> {
    let there = |provider: &Provider| !accounts(*provider, None, cx).is_empty();
    let all = [Provider::Claude, Provider::Codex, Provider::Gemini];
    all.into_iter().filter(there).collect()
}

/// The account of `connection`, by its name and its color.
pub fn account_of(connection: Option<&str>, cx: &App) -> Option<(SharedString, Hsla)> {
    let settings = cx.model().workspace.read(cx).settings();
    let account = settings.fleet.account_of(connection?)?;
    let color = account_color(settings.account_color(&account.id), &cx.look());
    Some((account.name.clone(), color))
}
