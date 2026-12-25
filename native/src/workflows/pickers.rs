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

/// The name of a computer that runs workflows.
pub fn name_of(id: &str, drivers: &[Driver]) -> SharedString {
    let known = drivers.iter().find(|driver| driver.id == id);
    known.map_or_else(|| "Another computer".into(), |driver| driver.name.clone())
}

/// Where a workflow runs, in a few words.
pub fn runs_where(value: &DriverChoice, drivers: &[Driver]) -> String {
    let own = name_of(&value.preferred, drivers);
    let others = drivers
        .iter()
        .filter(|driver| driver.id != value.preferred)
        .count();
    let next = continuing(value, drivers);
    let then = match next.len() {
        _ if others == 0 => String::new(),
        0 => " only".into(),
        count if count == others => ", then any".into(),
        _ => {
            let names: Vec<SharedString> = next.iter().map(|id| name_of(id, drivers)).collect();
            format!(", then {}", names.join(", "))
        }
    };
    format!("{own}{then}")
}

/// `value` on the computer `preferred`, which no longer goes on with it by itself. The one it ran on
/// may, where every other did.
pub fn moved(value: &DriverChoice, preferred: &str, drivers: &[Driver]) -> DriverChoice {
    let next = continuing(value, drivers);
    let others = drivers
        .iter()
        .filter(|driver| driver.id != value.preferred)
        .count();
    let every = next.len() == others;
    let mut list: Vec<String> = next
        .iter()
        .filter(|id| *id != preferred)
        .map(ToString::to_string)
        .collect();
    if every && !value.preferred.is_empty() && value.preferred != preferred {
        list.push(value.preferred.clone());
    }
    DriverChoice {
        preferred: preferred.into(),
        elsewhere: true,
        continue_on: Some(list),
    }
}

/// `value` with the computer `id` among those that go on with it, or no more.
pub fn joined(value: &DriverChoice, id: &str, on: bool, drivers: &[Driver]) -> DriverChoice {
    let next = continuing(value, drivers).into_iter();
    let mut list: Vec<String> = next
        .filter(|known| *known != id)
        .map(|known| known.to_string())
        .collect();
    if on {
        list.push(id.into());
    }
    DriverChoice {
        preferred: value.preferred.clone(),
        elsewhere: true,
        continue_on: Some(list),
    }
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

    fn driver(id: &'static str) -> Driver {
        Driver {
            id: id.into(),
            name: id.to_uppercase().into(),
            server: false,
            offline: false,
        }
    }

    fn choice(preferred: &str, elsewhere: bool, named: Option<&[&str]>) -> DriverChoice {
        DriverChoice {
            preferred: preferred.into(),
            elsewhere,
            continue_on: named.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
        }
    }

    #[test]
    fn where_a_workflow_runs_is_said_in_a_few_words() {
        let drivers = [driver("pc"), driver("laptop"), driver("vps")];
        assert_eq!(
            runs_where(&choice("pc", true, None), &drivers),
            "PC, then any"
        );
        assert_eq!(runs_where(&choice("pc", false, None), &drivers), "PC only");
        assert_eq!(
            runs_where(&choice("pc", true, Some(&["vps"])), &drivers),
            "PC, then VPS"
        );
        assert_eq!(runs_where(&choice("pc", true, None), &drivers[..1]), "PC");
        assert_eq!(
            runs_where(&choice("gone", false, None), &drivers),
            "Another computer only"
        );
    }

    #[test]
    fn the_computer_it_ran_on_goes_on_with_it_where_every_other_did() {
        let drivers = [driver("pc"), driver("laptop"), driver("vps")];
        let next = moved(&choice("pc", true, None), "vps", &drivers);
        assert_eq!(next, choice("vps", true, Some(&["laptop", "pc"])));
        // Named computers stay the ones named.
        let next = moved(&choice("pc", true, Some(&["vps"])), "vps", &drivers);
        assert_eq!(next, choice("vps", true, Some(&[])));
        let next = joined(&choice("pc", false, None), "laptop", true, &drivers);
        assert_eq!(next, choice("pc", true, Some(&["laptop"])));
        let next = joined(&choice("pc", true, None), "laptop", false, &drivers);
        assert_eq!(next, choice("pc", true, Some(&["vps"])));
    }
}
