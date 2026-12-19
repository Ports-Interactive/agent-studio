//! Moving a managed connection off the computer context must stop the
//! old directory links before another CLI or context reader uses it.
//! Keep both the save and the file transition recoverable independently.
mod linux;
mod sessions;
#[cfg(test)]
mod tests;
mod transition;

use crate::{history, linking, profile, profiles, AppHandle, Manager};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const OWNER: &str = ".studio-context-owner.json";
const JOURNAL: &str = ".studio-context-detach.json";
const UNSAFE: &str =
    "A context path is redirected or unreadable. Check this account’s profile first.";
const CHANGED: &str = "The shared profile changed. Refresh Connections and try again.";
const OWNERSHIP: &str =
    "Cannot confirm who owns these profile links. Check the account on its computer.";
const WRITE: &str = "Cannot prepare this account’s private context. Shared originals were kept.";
const RECOVER: &str =
    "The pending private copy no longer matches its source. Check both profiles before retrying.";
const UNAVAILABLE: &str = "Change shared context on this connection’s computer.";
type Result<T> = std::result::Result<T, String>;

fn canonical(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id)
}

fn absent(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

fn ensure_folder(path: &Path) -> Result<()> {
    if !path.parent().is_some_and(history::directory) {
        return Err(UNSAFE.into());
    }
    if absent(path) {
        fs::create_dir(path).map_err(|_| WRITE)?;
    }
    if !history::directory(path) {
        return Err(UNSAFE.into());
    }
    Ok(())
}

fn write_new(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path
        .parent()
        .filter(|path| history::directory(path))
        .ok_or(UNSAFE)?;
    let mut file = NamedTempFile::new_in(parent).map_err(|_| WRITE)?;
    serde_json::to_writer(&mut file, value).map_err(|_| WRITE)?;
    file.as_file().sync_all().map_err(|_| WRITE)?;
    crate::durable::persist_noclobber(file, path).map_err(|_| WRITE)?;
    Ok(())
}

#[derive(Serialize, Deserialize, Eq, PartialEq, Debug, Clone)]
#[serde(deny_unknown_fields)]
struct Owner {
    connection: String,
    environment: String,
    account: String,
    provider: String,
}

impl Owner {
    fn new(selected: &profiles::Profile, connection: &Value, environment: &str) -> Result<Self> {
        let account = connection["accountId"].as_str().ok_or(OWNERSHIP)?;
        if connection["id"] != selected.id
            || connection["environmentId"] != environment
            || connection["profile"] != "isolated"
            || connection["terminalLogin"] == true
            || ![account, environment, &selected.id]
                .into_iter()
                .all(canonical)
        {
            return Err(OWNERSHIP.into());
        }
        Ok(Self {
            account: account.to_owned(),
            environment: environment.to_owned(),
            provider: selected.provider.clone(),
            connection: selected.id.clone(),
        })
    }

    fn marked(&self, path: &Path) -> Result<bool> {
        let entry = path.join(OWNER);
        if absent(&entry) {
            return Ok(false);
        }
        let bytes = history::read_index(&entry).map_err(|_| OWNERSHIP)?;
        if serde_json::from_slice::<Self>(&bytes).map_err(|_| OWNERSHIP)? != *self {
            return Err(OWNERSHIP.into());
        }
        Ok(true)
    }
}

struct Scope<'a> {
    data: &'a Path,
    profile: &'a profiles::Profile,
    kind: &'static linking::Shared,
    owner: Owner,
    root: PathBuf,
    shared: PathBuf,
}
impl<'a> Scope<'a> {
    fn new(
        data: &'a Path,
        profile: &'a profiles::Profile,
        row: &Value,
        environment: &str,
    ) -> Result<Self> {
        let owner = Owner::new(profile, row, environment)?;
        let kind = match profile.provider.as_str() {
            "claude" => &linking::CLAUDE,
            "codex" => &linking::CODEX,
            _ => return Err(UNAVAILABLE.into()),
        };
        let root = data
            .join("profiles")
            .join(kind.provider)
            .join(&owner.connection);
        let shared = data.join("home").join(format!(".{}", kind.provider));
        if profile.root.as_ref() != Some(&root)
            || profile.distribution.is_some()
            || !profile.isolated
            || profile.terminal.is_some()
        {
            return Err(UNSAFE.into());
        }
        Ok(Self {
            data,
            profile,
            kind,
            owner,
            root,
            shared,
        })
    }
    fn verify(&self) -> Result<()> {
        if !history::directory(&self.root) || !history::directory(&self.shared) {
            return Err(UNSAFE.into());
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Active {
    selected: Option<(Owner, bool, PathBuf)>,
    claimed: bool,
}

/// Share the profile lock with the inherited link operation. A stale
/// connection check queued before a context change cannot relink later.
type Transition = Arc<Mutex<Active>>;
static STATES: LazyLock<Mutex<HashMap<PathBuf, Transition>>> = LazyLock::new(Default::default);
pub(crate) fn transitions(root: &Path) -> Transition {
    STATES
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .entry(root.to_owned())
        .or_default()
        .clone()
}

impl Active {
    pub(crate) fn authorize_links(
        &mut self,
        kind: &linking::Shared,
        root: &Path,
        source: &Path,
    ) -> Result<()> {
        let Some((owner, shared, directory)) = &self.selected else {
            // Direct tests of the inherited linker have no host writer.
            return if profile::scoped() {
                Err(OWNERSHIP.into())
            } else {
                Ok(())
            };
        };
        if !*shared || directory != source || owner.provider != kind.provider {
            return Err(CHANGED.into());
        }
        if !self.claimed {
            if !history::directory(root) || !history::directory(source) {
                return Err(UNSAFE.into());
            }
            if !owner.marked(root)? {
                write_new(&root.join(OWNER), owner)?;
            }
            self.claimed = true;
        } else if !owner.marked(root)? {
            return Err(OWNERSHIP.into());
        }
        Ok(())
    }

    fn select(&mut self, scope: &Scope<'_>, shared: bool) -> Result<()> {
        let stamp = (scope.owner.clone(), shared, scope.shared.clone());
        if self.selected.as_ref() == Some(&stamp) {
            return Ok(());
        }
        scope.verify()?;
        self.claimed = false;
        // A failed transition must invalidate both the old selection and
        // future stale authorization attempts. The next check retries it.
        self.selected = None;
        let pending = !absent(&scope.root.join(JOURNAL));
        if !shared || pending {
            let plan = transition::Plan::inspect(scope)?;
            plan.commit(scope)?;
        }
        if shared {
            transition::can_attach(scope)?;
        }
        self.selected = Some(stamp);
        Ok(())
    }
}

/// A managed Linux installation is bound to exactly the distribution found
/// by this Windows host. A name or UUID from a synchronized edit is not enough.
pub(crate) fn distribution_owner(
    fleet: &Value,
    environment: &str,
    connection: &Value,
    provider: &str,
    distribution: Option<&str>,
) -> Result<Option<String>> {
    let Some(distribution) = distribution else {
        return Ok(None);
    };
    let host = unique(&fleet["environments"], environment)?;
    let selected = connection["environmentId"].as_str().ok_or(CHANGED)?;
    let place = unique(&fleet["environments"], selected)?;
    if crate::terminal::verified_distribution(host, place, provider)? != distribution {
        return Err(CHANGED.into());
    }
    if connection["profile"] != "isolated" || connection["terminalLogin"] == true {
        return Ok(None);
    }
    let account = connection["accountId"].as_str().ok_or(CHANGED)?;
    let id = connection["id"].as_str().ok_or(CHANGED)?;
    if ![id, selected, account].into_iter().all(canonical)
        || unique(&fleet["connections"], id)? != connection
        || unique(&fleet["accounts"], account)?["provider"] != provider
    {
        return Err(CHANGED.into());
    }
    Ok(Some(format!("{id}:{selected}:{account}")))
}

fn shares(row: &Value) -> bool {
    row["sharedContext"] != "none" && row["sharedContextConnectionId"].is_null()
}

pub(crate) fn activate(
    data: &Path,
    selected: &profiles::Profile,
    connection: &Value,
    environment: &str,
) -> Result<()> {
    if !selected.isolated
        || selected.terminal.is_some()
        || !matches!(selected.provider.as_str(), "codex" | "claude")
        || !matches!(
            profile::mode(data),
            Some(profile::Mode::Private | profile::Mode::Fixtures)
        )
    {
        return Ok(());
    }
    if selected.distribution.is_some() {
        return if selected.provider == "claude" {
            linux::change(data, selected, connection, environment, None)
        } else {
            Ok(())
        };
    }
    let scope = Scope::new(data, selected, connection, environment)?;
    let mode = selected.links_directory().is_some();
    let gate = transitions(&scope.root);
    let mut active = gate.lock().map_err(|_| CHANGED)?;
    if active
        .selected
        .as_ref()
        .is_none_or(|(owner, sharing, _)| owner != &scope.owner || *sharing != mode)
    {
        let fleet = crate::saved::fleet(data, CHANGED, CHANGED)?;
        let current = fleet["connections"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["id"] == selected.id)
            .ok_or(CHANGED)?;
        if Owner::new(selected, current, environment)? != scope.owner || shares(current) != mode {
            return Err(CHANGED.into());
        }
    }
    active.select(&scope, mode)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Check {
    provider: String,
    account_id: String,
    connection_id: String,
    attach: bool,
}

/// Preflight performs no account migration. A peer must return the explicit
/// acknowledgement, never a normal 1.x context response or an empty value.
pub(crate) fn preview(app: AppHandle, args: Value) -> Result<Value> {
    let check: Check = serde_json::from_value(args).map_err(|_| CHANGED)?;
    let data = app.path().app_local_data_dir().map_err(|_| UNSAFE)?;
    if !matches!(
        profile::mode(&data),
        Some(profile::Mode::Private | profile::Mode::Fixtures)
    ) {
        return Err(UNAVAILABLE.into());
    }
    let environment = profiles::installation(&app)?.id;
    let fleet = crate::saved::fleet(&data, CHANGED, CHANGED)?;
    inspect_fleet(&data, &environment, &fleet, &check)?;
    Ok(json!({"checked":true}))
}

fn unique<'a>(rows: &'a Value, id: &str) -> Result<&'a Value> {
    let mut matches = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["id"] == id);
    let row = matches.next().ok_or(CHANGED)?;
    if matches.next().is_some() {
        return Err(CHANGED.into());
    }
    Ok(row)
}

/// Resolve only the account identity. Calling profiles::resolve here would
/// activate pending transitions and create missing profile directories before
/// the user knows whether the requested change is possible.
fn inspect_fleet(data: &Path, environment: &str, fleet: &Value, check: &Check) -> Result<()> {
    let row = unique(&fleet["connections"], &check.connection_id)?;
    let account = unique(&fleet["accounts"], &check.account_id)?;
    if account["provider"] != check.provider
        || row["accountId"] != check.account_id
        || check.attach == shares(row)
    {
        return Err(CHANGED.into());
    }
    if row["environmentId"] != environment {
        let host = unique(&fleet["environments"], environment)?;
        let selected = unique(
            &fleet["environments"],
            row["environmentId"].as_str().ok_or(CHANGED)?,
        )?;
        let distribution = crate::terminal::verified_distribution(host, selected, &check.provider)?;
        let profile = profiles::Profile {
            id: check.connection_id.clone(),
            provider: check.provider.clone(),
            isolated: true,
            namespace: crate::services::namespace(data),
            distribution: Some(distribution),
            ..Default::default()
        };
        return linux::change(data, &profile, row, environment, Some(check.attach));
    }
    let profile = profiles::Profile {
        id: check.connection_id.clone(),
        provider: check.provider.clone(),
        isolated: true,
        root: Some(
            data.join("profiles")
                .join(&check.provider)
                .join(&check.connection_id),
        ),
        ..Default::default()
    };
    let scope = Scope::new(data, &profile, row, environment)?;
    let gate = transitions(&scope.root);
    let active = gate.lock().map_err(|_| CHANGED)?;
    if active
        .selected
        .as_ref()
        .is_some_and(|(owner, _, _)| *owner != scope.owner)
    {
        return Err(CHANGED.into());
    }
    // A never-used account has no links to migrate. Missing names below a
    // redirected ancestor, however, do not qualify as a new profile.
    for folder in [
        data.join("profiles"),
        data.join("profiles").join(scope.kind.provider),
        scope.root.clone(),
    ] {
        if absent(&folder) {
            return Ok(());
        }
        if !history::directory(&folder) {
            return Err(UNSAFE.into());
        }
    }
    if check.attach {
        transition::can_attach(&scope)?;
    } else {
        transition::Plan::inspect(&scope)?;
    }
    Ok(())
}
