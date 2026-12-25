//! Who can answer: the agents of the computer the next message works on, and the accounts of each, as far
//! as they can be chosen there.
use crate::{
    client::Host,
    look::HasLook,
    model::{HasModel, Location, Provider, settings::Fleet},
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

/// The accounts of `provider` that can be chosen for the next message: those whose CLI is there, and
/// `own`, the one a chat has already, whatever became of it. On this computer one can be chosen while
/// it is still looked for.
pub fn accounts(provider: Provider, own: Option<&SharedString>, cx: &App) -> Vec<Offer> {
    let model = cx.model();
    let (accounts, workspace) = (model.accounts.read(cx), model.workspace.read(cx));
    let settings = workspace.settings();
    let fleet = &settings.fleet;
    let next = model.next.read(cx);
    let there = connected(
        fleet,
        provider,
        next.location(cx).as_ref(),
        &next.computer(cx),
    );
    let can_choose = |id: &SharedString| match accounts.status(id, cx) {
        Some(status) => status.installed,
        None => workspace.host_of(Some(id)) == Host::Here,
    };
    let look = cx.look();
    let mut offers: Vec<Offer> = there
        .into_iter()
        .filter(|id| own == Some(id) || can_choose(id))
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
                connection: Some(id),
            }
        })
        .collect();
    if offers.is_empty() && next.chat(cx).is_some() {
        offers.push(Offer {
            connection: own.cloned(),
            name: provider.name().into(),
            color: None,
            signs_in: false,
            missing: false,
        });
    }
    offers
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
