//! Opt-in desktop history. The regular command registry and the relay have
//! no authority to open this reader. Listing handles live only in this helper.
mod codex;
mod paths;
mod project;
pub(crate) use project::{place_allowed, project_folder};
mod snapshot;
#[cfg(test)]
mod tests;

use crate::{
    imports::{self, Catalog, Source},
    profile::Mode,
    AppHandle,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};
use uuid::Uuid;

pub(super) use paths::roots;
use paths::Roots;
pub(crate) use paths::{directory, open, read_index, Entry};
pub(crate) use snapshot::reopen;

/// Codex enumerates both active and archived threads. Only copies in a
/// new profile are made active. Do not move or unarchive the original.
pub(crate) fn active_rollout(relative: &Path) -> Result<PathBuf> {
    let path = relative
        .strip_prefix("sessions")
        .or_else(|_| relative.strip_prefix("archived_sessions"))
        .map_err(|_| INVALID)?;
    if path.file_name().is_none()
        || !path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return Err(INVALID.into());
    }
    Ok(PathBuf::from("sessions").join(path))
}

pub(crate) const COMMAND: &str = "native_device_history";
const STALE: &str = "The history changed. Read chats again.";
const INVALID: &str = "Choose a chat from this computer.";
const UNAVAILABLE: &str = "Cannot read this computer’s history.";

type Result<T> = std::result::Result<T, String>;

static READERS: LazyLock<Mutex<HashMap<Uuid, Arc<Browser>>>> = LazyLock::new(Default::default);

pub(crate) struct Browser {
    catalog: Catalog,
    environment: String,
    fleet: Value,
    roots: Roots,
    files: Mutex<HashMap<(String, String), Entry>>,
    // Titles from the user's desktop and session indexes are absent
    // from an isolated CLI's database. Keep them with the dialog only.
    desktops: Mutex<HashMap<String, Option<String>>>,
    codex_names: Mutex<HashMap<String, String>>,
    accounts: Mutex<HashMap<String, Option<String>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    dialog: Uuid,
    method: String,
    args: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Selection {
    key: String,
    conversation_id: String,
    connection_id: Option<String>,
}

pub(super) async fn dispatch(app: AppHandle, value: Value) -> Result<Value> {
    if crate::server::active() || crate::installed::active() {
        return Err(INVALID.into());
    }
    let Request {
        dialog,
        method,
        args,
    } = serde_json::from_value(value).map_err(|_| INVALID)?;
    if method == "open" {
        let roots: Roots = serde_json::from_value(args).map_err(|_| INVALID)?;
        if crate::profile::cli_directory().is_some()
            && roots != Roots::fixture(&imports::app_root(&app)?)
        {
            return Err(INVALID.into());
        }
        let environment = crate::profiles::installation(&app)?.id;
        let browser = Browser {
            catalog: Catalog::default(),
            environment,
            fleet: imports::fleet(&app)?,
            roots,
            files: Mutex::default(),
            desktops: Mutex::default(),
            codex_names: Mutex::default(),
            accounts: Mutex::default(),
        };
        let sources = browser.sources();
        let mut readers = READERS.lock().map_err(|_| UNAVAILABLE)?;
        if readers.contains_key(&dialog) {
            return Err(STALE.into());
        }
        readers.insert(dialog, Arc::new(browser));
        return Ok(sources);
    }
    if method == "close" {
        let removed = READERS.lock().map_err(|_| UNAVAILABLE)?.remove(&dialog);
        drop(removed);
        return Ok(Value::Null);
    }
    let scope = READERS
        .lock()
        .map_err(|_| UNAVAILABLE)?
        .get(&dialog)
        .cloned()
        .ok_or(STALE)?;
    match method.as_str() {
        "list" => {
            let source = args["source"].as_str().ok_or(INVALID)?;
            let result = imports::scan(&app, &scope.catalog, source, Some(&scope)).await?;
            serde_json::to_value(result).map_err(|_| UNAVAILABLE.into())
        }
        "import" => {
            let selected: Selection = serde_json::from_value(args).map_err(|_| INVALID)?;
            scope.review(&selected.key, &selected.connection_id)?;
            let result = imports::convert_selected(
                &app,
                &scope.catalog,
                &selected.key,
                &selected.conversation_id,
                selected.connection_id,
                Some(&scope),
            )
            .await?;
            serde_json::to_value(result).map_err(|_| UNAVAILABLE.into())
        }
        _ => Err(INVALID.into()),
    }
}

impl Browser {
    fn sources(&self) -> Value {
        Value::Array(
            ["claude", "codex"]
                .into_iter()
                .map(|name| {
                    let source = Source {
                        provider: name.into(),
                        environment_id: self.environment.clone(),
                        connection_id: None,
                    };
                    json!({"id":source.id(), "provider":name, "environmentId":self.environment})
                })
                .collect(),
        )
    }

    pub fn allow(&self, source: &Source, local: &str, fleet: &Value) -> Result<()> {
        if local != self.environment
            || source.environment_id != local
            || source.connection_id.is_some()
            || !matches!(source.provider.as_str(), "claude" | "codex")
        {
            return Err(INVALID.into());
        }
        if fleet != &self.fleet {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub fn root(&self, provider: &str) -> Result<PathBuf> {
        match provider {
            "claude" => Ok(self.roots.claude.clone()),
            "codex" => Ok(self.roots.codex.clone()),
            _ => Err(INVALID.into()),
        }
    }

    pub fn claude_files(&self) -> Result<Vec<(PathBuf, u64, u128)>> {
        Roots::root(&self.roots.claude)?;
        let folder = self.roots.claude.join("projects");
        if !paths::available(&folder)? {
            return Ok(Vec::new());
        }
        let mut rows = vec![];
        for (file, bytes, time) in imports::claude::sessions(&self.roots.claude) {
            let Some(id) = file.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let Ok(entry) = Entry::read(&file) else {
                continue;
            };
            self.files
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .insert(("claude".into(), id.into()), entry);
            rows.push((file, bytes, time));
        }
        Ok(rows)
    }

    pub fn desktop_index(&self) -> HashMap<String, imports::claude::DesktopSession> {
        let entries = imports::claude::desktop_index_in(&self.roots.desktop());
        self.desktops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(
                entries
                    .iter()
                    .map(|(id, entry)| (id.clone(), entry.title.clone())),
            );
        entries
    }

    /// A desktop chat assigned to an organization cannot borrow the first
    /// unrelated account on the same computer. It remains readable without a login.
    pub fn bind(
        &self,
        key: String,
        session: &str,
        provider: &str,
        owners: &[String],
        proposed: Option<String>,
    ) -> Result<Option<String>> {
        let tied = provider == "claude"
            && self
                .desktops
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .contains_key(session);
        let chosen = proposed.filter(|id| {
            !tied
                || self.fleet["connections"].as_array().is_some_and(|all| {
                    all.iter().any(|c| {
                        c["id"] == *id && owners.iter().any(|owner| c["accountId"] == *owner)
                    })
                })
        });
        self.accounts
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .insert(key, chosen.clone());
        Ok(chosen)
    }

    pub(crate) fn title(
        &self,
        provider: &str,
        session: &str,
        converted: Option<String>,
    ) -> Result<Option<String>> {
        match provider {
            "codex" => Ok(self
                .codex_names
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .get(session)
                .cloned()
                .or(converted)),
            "claude" => Ok(converted.or(self
                .desktops
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .get(session)
                .cloned()
                .flatten())),
            _ => Err(INVALID.into()),
        }
    }

    fn review(&self, key: &str, selected: &Option<String>) -> Result<()> {
        if self.accounts.lock().map_err(|_| UNAVAILABLE)?.get(key) != Some(selected) {
            return Err(STALE.into());
        }
        Ok(())
    }
}
