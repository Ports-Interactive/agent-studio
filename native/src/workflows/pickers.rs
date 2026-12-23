//! What the settings of workflows choose from (`WorkflowPickers` in src/lib/workflow-view.ts, as
//! src/routes/+page.svelte fills it): computers, their folders, accounts, models, chats, screens and
//! workflows, and the computers that run workflows.
use super::{begin::place, live::computer_name};
use crate::{
    model::{
        HasModel, Location, Pairing, Provider,
        accounts::{ModelInfo, model_choices},
    },
    screens,
    ui::Choice,
};
use agent_studio_core::{sends::places::Place, workflows::model::DriverChoice};
use gpui_kit::{App, SharedString};
use std::collections::HashSet;

/// A computer that runs workflows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Driver {
    pub id: SharedString,
    pub name: SharedString,
    /// It has no window and is always on.
    pub server: bool,
    pub offline: bool,
}

fn is_online(environment: &str, cx: &App) -> bool {
    cx.model().accounts.read(cx).is_online(environment, cx)
}

/// The app's own installation, as the store names computers.
pub fn here(cx: &App) -> SharedString {
    let workspace = cx.model().workspace.read(cx);
    let here = workspace.installation();
    here.map(|here| here.id.clone()).unwrap_or_default()
}

/// Every computer, by the environment its steps run in.
pub fn computers(cx: &App) -> Vec<Choice> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let views = fleet.computer_views();
    let choices = views.into_iter().filter_map(|view| {
        let first = view.environments.first()?;
        let choice = Choice::new(first.id.clone(), view.name.clone());
        Some(match is_online(&first.id, cx) {
            true => choice,
            false => choice.detail("Offline"),
        })
    });
    choices.collect()
}

/// `computers` below one that stands for none of them.
pub fn computers_or(name: &'static str, cx: &App) -> Vec<Choice> {
    let mut all = vec![Choice::new("", name)];
    all.extend(computers(cx));
    all
}

/// Where a step that runs on `environment` works, with no folder yet.
pub fn place_on(environment: &str, cx: &App) -> Option<Place> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let found = fleet.environment(environment)?;
    Some(place(&Location {
        path: SharedString::default(),
        ..Location::standalone(found)
    }))
}

/// The folders chosen lately on a computer.
pub fn folders(environment: &str, cx: &App) -> Vec<SharedString> {
    let preferences = &cx.model().workspace.read(cx).settings().preferences;
    let mut known = HashSet::new();
    let recent = preferences.recent_locations.iter();
    recent
        .filter(|location| location.execution() == environment && !location.path.is_empty())
        .filter(|location| known.insert(location.path.clone()))
        .map(|location| location.path.clone())
        .collect()
}

/// The accounts of `provider` connected on a computer.
pub fn accounts(provider: Provider, environment: &str, cx: &App) -> Vec<Choice> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let connections = fleet.connections.iter();
    connections
        .filter(|connection| connection.environment_id == environment)
        .filter_map(|connection| {
            let account = fleet.account(&connection.account_id)?;
            (account.provider == provider)
                .then(|| Choice::new(connection.id.clone(), account.name.clone()))
        })
        .collect()
}

/// The models of an account, or of the agent itself where no account is said, with the one its CLI
/// uses by itself.
pub fn models(provider: Provider, connection: &str, cx: &mut App) -> Vec<ModelInfo> {
    let accounts = cx.model().accounts.clone();
    let connection = (!connection.is_empty()).then(|| SharedString::from(connection.to_owned()));
    let listed = accounts.update(cx, |accounts, cx| {
        accounts.models(provider, connection.as_ref(), cx)
    });
    model_choices(&listed, "")
}

/// The user's chats, those of workflows aside.
pub fn chats(cx: &App) -> Vec<Choice> {
    let model = cx.model();
    let (workspace, flows) = (model.workspace.read(cx), model.flows.read(cx));
    let rows = workspace.rows().filter(|row| !flows.owns(&row.id));
    rows.map(|row| Choice::new(row.id.clone(), row.title.clone()))
        .collect()
}

/// The screens kept on a computer.
pub fn screens(environment: &str, cx: &App) -> Vec<Choice> {
    let kept = screens::kept(environment, cx).into_iter();
    kept.map(|(id, title)| Choice::new(id, title)).collect()
}

/// The saved workflows.
pub fn workflows(cx: &App) -> Vec<Choice> {
    let flows = cx.model().flows.read(cx);
    let saved = flows.summaries().filter(|summary| !summary.is_run());
    saved
        .map(|summary| Choice::new(summary.id.clone(), summary.title.clone()))
        .collect()
}

/// The computers that run workflows: every installation of the app, a WSL distribution being run by
/// the Windows it is on.
pub fn drivers(cx: &App) -> Vec<Driver> {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let own = workspace
        .installation()
        .map(|here| (here.id.clone(), here.server == Some(true)));
    let presence = model.accounts.read(cx).presence();
    let serves = |id: &SharedString| {
        let peer = presence.iter().find(|peer| peer.environment_id == *id);
        own.as_ref()
            .is_some_and(|(here, server)| here == id && *server)
            || peer.is_some_and(|peer| peer.features.iter().any(|feature| feature == "server"))
    };
    let environments = workspace.settings().fleet.environments.iter();
    environments
        .filter(|place| place.discovered_on.is_none() && place.platform != "wsl")
        .map(|place| Driver {
            id: place.id.clone(),
            name: computer_name(&place.id, cx).unwrap_or_else(|| "A computer".into()),
            server: serves(&place.id),
            offline: !is_online(&place.id, cx),
        })
        .collect()
}

/// Whether new chats start on the account with the most room, which steps then do too.
pub fn balances(cx: &App) -> bool {
    let preferences = &cx.model().workspace.read(cx).settings().preferences;
    preferences.balance_accounts == Some(true)
}

/// The computers that may go on with what `choice` runs while its own is offline: those it names, or
/// every other where it names none.
pub fn continuing(choice: &DriverChoice, drivers: &[Driver]) -> Vec<SharedString> {
    if !choice.elsewhere {
        return Vec::new();
    }
    let named: Vec<SharedString> = match &choice.continue_on {
        Some(named) => named.iter().map(|id| id.clone().into()).collect(),
        None => drivers.iter().map(|driver| driver.id.clone()).collect(),
    };
    let others = named.into_iter();
    others.filter(|id| *id != choice.preferred).collect()
}

/// A webhook trigger's address, where the relay in use takes webhooks (`workflowHookUrl`).
pub fn webhook_url(workflow: &str, node: &str, secret: &str, cx: &App) -> Option<SharedString> {
    let link = cx.model().link.read(cx);
    let Pairing::Paired(relay) = link.pairing() else {
        return None;
    };
    let stores = link.probe.as_ref()?;
    stores
        .get("workflows")
        .filter(|revision| revision.is_number())?;
    let base = relay.trim_end_matches('/');
    let node = encoded(node);
    Some(format!("{base}/v1/hooks/{workflow}/{node}/{secret}").into())
}

/// A part of an address as `encodeURIComponent` writes it.
fn encoded(part: &str) -> String {
    let mut text = String::with_capacity(part.len());
    for byte in part.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => text.push(char::from(byte)),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                text.push(char::from(byte));
            }
            byte => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_goes_on_with_a_run_is_named_or_everyone_else() {
        let driver = |id: &'static str| Driver {
            id: id.into(),
            name: id.into(),
            server: false,
            offline: false,
        };
        let drivers = [driver("pc"), driver("laptop"), driver("vps")];
        let choice = |elsewhere, named: Option<&[&str]>| DriverChoice {
            preferred: "pc".into(),
            elsewhere,
            continue_on: named.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
        };
        assert_eq!(continuing(&choice(true, None), &drivers), ["laptop", "vps"]);
        assert_eq!(
            continuing(&choice(true, Some(&["vps", "pc"])), &drivers),
            ["vps"]
        );
        assert!(continuing(&choice(true, Some(&[])), &drivers).is_empty());
        assert!(continuing(&choice(false, None), &drivers).is_empty());
    }

    #[test]
    fn a_part_of_an_address_is_written_as_the_page_writes_it() {
        assert_eq!(encoded("n1-a_b"), "n1-a_b");
        assert_eq!(encoded("a b/ç"), "a%20b%2F%C3%A7");
    }
}
