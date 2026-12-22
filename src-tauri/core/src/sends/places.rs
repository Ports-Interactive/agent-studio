//! Where a chat's next reply runs and on whose account, read from the computer and account registry
//! as the window reads it (src/lib/fleet.ts, src/lib/locations.ts), and what its reply is labelled
//! with (`connectionLabel`, `selectedModelName` in src/lib/replies.ts).
use crate::relay_sync::json::{list, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A chat's account and folder, as its saved fields name them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub computer_id: String,
    pub environment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_environment_id: Option<String>,
    #[serde(default)]
    pub path: String,
}

fn found<'a>(fleet: &'a Value, kind: &str, id: &str) -> Option<&'a Value> {
    list(fleet, kind)
        .iter()
        .find(|item| text(item, "id") == Some(id))
}

/// The account connection `id`, in the registry.
pub fn connection<'a>(fleet: &'a Value, id: &str) -> Option<&'a Value> {
    found(fleet, "connections", id)
}

/// The computer whose app runs an environment's CLIs (`executionHost`): its own, or for a WSL
/// distribution the Windows computer that found it.
pub fn execution_host<'a>(fleet: &'a Value, environment: &'a str) -> &'a str {
    found(fleet, "environments", environment)
        .and_then(|found| text(found, "discoveredOn"))
        .unwrap_or(environment)
}

/// Whether the computer `host` runs a reply of a chat in `location` on the account `connection`:
/// the account's computer, else the chat's (`runsOn` in src/lib/transport.ts).
pub fn runs_on(
    fleet: &Value,
    location: Option<&Value>,
    connection_id: Option<&str>,
    host: &str,
) -> bool {
    let environment = connection_id
        .and_then(|id| connection(fleet, id))
        .and_then(|connection| connection.get("environmentId"))
        .or_else(|| location.and_then(|place| place.get("executionEnvironmentId")))
        .or_else(|| location.and_then(|place| place.get("environmentId")))
        .and_then(Value::as_str);
    let Some(environment) = environment else {
        return false;
    };
    found(fleet, "environments", environment).is_some()
        && execution_host(fleet, environment) == host
}

/// The computer that runs a chat's next reply, by its account, else by its folder.
pub fn host<'a>(
    fleet: &'a Value,
    connection_id: Option<&str>,
    place: Option<&'a Place>,
) -> Option<&'a str> {
    let environment = connection_id
        .and_then(|id| connection(fleet, id))
        .and_then(|connection| text(connection, "environmentId"))
        .or(place.map(|place| place.environment_id.as_str()))?;
    Some(execution_host(fleet, environment))
}

/// Whether the chat's account is one its folder's computer runs, as a reply there needs
/// (`locationConnections`): any folder takes the accounts of the computer it runs on.
pub fn account_fits(fleet: &Value, connection_id: Option<&str>, place: &Place) -> bool {
    let in_computer = |id: &str| {
        found(fleet, "environments", id)
            .filter(|found| text(found, "computerId") == Some(place.computer_id.as_str()))
    };
    let execution_id = place
        .execution_environment_id
        .as_deref()
        .unwrap_or(&place.environment_id);
    let (Some(folder), Some(execution)) = (
        in_computer(&place.environment_id),
        in_computer(execution_id),
    ) else {
        return false;
    };
    let reaches = text(folder, "id") == text(execution, "id")
        || (text(execution, "platform") == Some("windows")
            && text(folder, "platform") == Some("wsl")
            && text(folder, "discoveredOn") == text(execution, "id"));
    let Some(connection) = connection_id.and_then(|id| connection(fleet, id)) else {
        return false;
    };
    reaches
        && text(connection, "environmentId") == Some(execution_id)
        && text(connection, "accountId").is_some_and(|id| found(fleet, "accounts", id).is_some())
}

/// What a reply records of where it runs: its account and that account's computer, which keeps its
/// history readable once the account is renamed or gone.
pub fn label(fleet: &Value, connection_id: Option<&str>) -> String {
    let Some(id) = connection_id else {
        return "This computer · CLI login".into();
    };
    let Some(connection) = connection(fleet, id) else {
        return "This environment · CLI login".into();
    };
    let name = |kind: &str, id: Option<&str>| {
        id.and_then(|id| found(fleet, kind, id))
            .and_then(|found| text(found, "name"))
    };
    let environment = text(connection, "environmentId");
    let computer = environment
        .and_then(|id| found(fleet, "environments", id))
        .and_then(|found| text(found, "computerId"));
    format!(
        "{} · {} / {}",
        name("accounts", text(connection, "accountId")).unwrap_or("Removed account"),
        name("computers", computer).unwrap_or("Computer"),
        name("environments", environment).unwrap_or("Environment"),
    )
}

/// A model's name where no catalog names it (`formatModelName`): claude-opus-5-5 reads as Opus
/// 5.5, gemini-4-neon as Gemini 4 Neon, gpt-6 as GPT-6 and an alias such as opus as Opus.
pub fn model_name(id: &str) -> String {
    if id.is_empty() {
        return "CLI default".into();
    }
    let claude = crate::models::claude_name(id);
    if claude != id {
        return claude;
    }
    let capital = |word: &str| {
        let mut letters = word.chars();
        letters
            .next()
            .map(|first| first.to_uppercase().chain(letters).collect::<String>())
            .unwrap_or_default()
    };
    if id.to_ascii_lowercase().starts_with("gemini-") {
        return id.split('-').map(capital).collect::<Vec<_>>().join(" ");
    }
    static WORD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    WORD.get_or_init(|| regex::Regex::new(r"(^|[- ])([a-z]+)").expect("the pattern is valid"))
        .replace_all(id, |found: &regex::Captures| {
            let word = &found[2];
            format!(
                "{}{}",
                &found[1],
                if word == "gpt" {
                    "GPT".into()
                } else {
                    capital(word)
                }
            )
        })
        .into_owned()
}

/// A model's name as a catalog lists it, without the mark of its CLI's default
/// (`selectedModelName`).
pub fn listed_name(name: &str) -> &str {
    name.strip_prefix("CLI default")
        .and_then(|rest| rest.trim_start().strip_prefix('·'))
        .map_or(name, str::trim_start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fleet() -> Value {
        json!({
            "computers": [{"id": "pc", "name": "Desktop"}],
            "environments": [
                {"id": "win", "computerId": "pc", "name": "Windows", "platform": "windows"},
                {"id": "wsl", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl", "discoveredOn": "win"},
                {"id": "vps", "computerId": "server", "name": "Linux", "platform": "linux"}
            ],
            "accounts": [{"id": "a", "name": "Work", "provider": "claude"}],
            "connections": [
                {"id": "here", "environmentId": "win", "accountId": "a", "profile": "existing"},
                {"id": "inside", "environmentId": "wsl", "accountId": "a", "profile": "isolated"},
                {"id": "there", "environmentId": "vps", "accountId": "gone", "profile": "existing"}
            ]
        })
    }
    fn place(environment: &str, execution: Option<&str>) -> Place {
        Place {
            computer_id: "pc".into(),
            environment_id: environment.into(),
            execution_environment_id: execution.map(Into::into),
            path: "/work".into(),
        }
    }

    #[test]
    fn a_chat_runs_where_its_account_is_else_where_its_folder_is() {
        let fleet = fleet();
        assert_eq!(host(&fleet, Some("here"), None), Some("win"));
        assert_eq!(host(&fleet, Some("inside"), None), Some("win"));
        assert_eq!(
            host(&fleet, Some("there"), Some(&place("win", None))),
            Some("vps")
        );
        assert_eq!(host(&fleet, None, Some(&place("wsl", None))), Some("win"));
        assert_eq!(host(&fleet, Some("gone"), None), None);
        assert_eq!(host(&fleet, None, None), None);
    }

    #[test]
    fn a_folder_takes_the_accounts_of_the_computer_it_runs_on() {
        let fleet = fleet();
        assert!(account_fits(&fleet, Some("here"), &place("win", None)));
        assert!(account_fits(&fleet, Some("inside"), &place("wsl", None)));
        // Windows opens its own distribution's folder with its own CLI.
        assert!(account_fits(
            &fleet,
            Some("here"),
            &place("wsl", Some("win"))
        ));
        assert!(!account_fits(&fleet, Some("inside"), &place("win", None)));
        assert!(!account_fits(&fleet, Some("here"), &place("vps", None)));
        assert!(!account_fits(&fleet, None, &place("win", None)));
    }

    #[test]
    fn a_reply_names_its_account_and_computer() {
        let fleet = fleet();
        assert_eq!(label(&fleet, Some("here")), "Work · Desktop / Windows");
        assert_eq!(
            label(&fleet, Some("there")),
            "Removed account · Computer / Linux"
        );
        assert_eq!(label(&fleet, Some("gone")), "This environment · CLI login");
        assert_eq!(label(&fleet, None), "This computer · CLI login");
    }

    #[test]
    fn models_are_named_as_the_window_names_them() {
        for (id, name) in [
            ("", "CLI default"),
            ("opus", "Opus"),
            ("claude-opus-5-5", "Opus 5.5"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("us.anthropic.claude-opus-5-5[1m]", "Opus 5.5"),
            ("gemini-4-neon", "Gemini 4 Neon"),
            ("gpt-6-codex", "GPT-6-Codex"),
            ("My Gateway/model", "My Gateway/model"),
        ] {
            assert_eq!(model_name(id), name, "{id}");
        }
        assert_eq!(listed_name("CLI default · Opus 5.5"), "Opus 5.5");
        assert_eq!(listed_name("CLI default"), "CLI default");
        assert_eq!(listed_name("Opus 5.5"), "Opus 5.5");
    }
}
