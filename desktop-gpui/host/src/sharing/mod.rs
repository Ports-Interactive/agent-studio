//! User-initiated Windows file sharing. Elevation can only create known
//! symbolic links in a new private staging directory. The original worker
//! revalidates the local account before installing any of them.
mod stage;
#[cfg(test)]
mod tests;

use crate::{context, history, linking, profile, profiles, AppHandle, Manager};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(super) const COMMAND: &str = "native_allow_context_links";
pub(super) const ARG: &str = "--studio-context-links";
const INVALID: &str = "Recheck this connection before sharing its files.";
const UNSAFE: &str = "Cannot share files outside this computer’s Studio profiles.";
const RESTRICTED: &str = "Windows file permissions require the standard desktop profile.";
const DECLINED: &str = "Permission declined. These files stay separate.";
const REFUSED: &str = "Windows did not grant file links. Choose Allow to retry.";
type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    provider: String,
    connection: String,
    account: String,
}

fn implementation(provider: &str) -> Result<&'static linking::Shared> {
    match provider {
        "claude" => Ok(&linking::CLAUDE),
        "codex" => Ok(&linking::CODEX),
        _ => Err(INVALID.into()),
    }
}

fn uuid(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id)
        .ok()
        .filter(|value| value.to_string() == id)
        .ok_or_else(|| INVALID.into())
}

fn entry<'a>(rows: &'a Value, id: &str) -> Result<&'a Value> {
    uuid(id)?;
    let mut rows = rows
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|row| row["id"] == id);
    let selected = rows.next().ok_or(INVALID)?;
    if rows.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(selected)
}

impl Intent {
    fn check(&self, fleet: &Value, environment: &str) -> Result<()> {
        implementation(&self.provider)?;
        let row = entry(&fleet["connections"], &self.connection)?;
        let owner = entry(&fleet["accounts"], &self.account)?;
        let computer = entry(&fleet["environments"], environment)?;
        if owner["provider"] != self.provider
            || row["accountId"] != self.account
            || row["environmentId"] != environment
            || row["profile"] != "isolated"
            || row["terminalLogin"] == true
            || !row["sharedContextConnectionId"].is_null()
            || !(row["sharedContext"].is_null() || row["sharedContext"] == "computer")
            || !computer["discoveredOn"].is_null()
            || computer["platform"] != "windows"
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn resolve(&self, app: &AppHandle, data: &Path) -> Result<Target> {
        let fleet = crate::saved::fleet(data, INVALID, INVALID)?;
        self.check(&fleet, &profiles::installation(app)?.id)?;
        let target = Target::new(data, self)?;
        let profile = profiles::resolve(app, &self.provider, Some(&self.connection))?;
        if profile.root.as_ref() != Some(&target.profile)
            || profile.links_directory() != Some(target.kind)
            || profile.distribution.is_some()
            || profile.terminal.is_some()
            || context::native_default_root(target.kind.provider).as_ref() != Some(&target.source)
            || !history::directory(&target.profile)
            || !history::directory(&target.source)
        {
            return Err(UNSAFE.into());
        }
        Ok(target)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    kind: &'static linking::Shared,
    source: PathBuf,
    profile: PathBuf,
}

impl Target {
    fn new(data: &Path, request: &Intent) -> Result<Self> {
        let kind = implementation(&request.provider)?;
        let id = uuid(&request.connection)?;
        Ok(Self {
            kind,
            source: source(data, kind),
            profile: data
                .join("profiles")
                .join(kind.provider)
                .join(id.to_string()),
        })
    }
}

fn source(data: &Path, kind: &linking::Shared) -> PathBuf {
    data.join("home").join(format!(".{}", kind.provider))
}

fn normal() -> Result<PathBuf> {
    Ok(crate::startup::data_root("AgentStudio2")
        .map_err(|_| RESTRICTED)?
        .join("profile"))
}

pub(super) async fn dispatch(app: AppHandle, value: Value) -> Result<Value> {
    static ASKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _request = ASKING
        .try_lock()
        .map_err(|_| "Windows is already checking file permissions.")?;
    let action: Intent = serde_json::from_value(value).map_err(|_| INVALID)?;
    let data = app.path().app_local_data_dir().map_err(|_| INVALID)?;
    if crate::server::active() {
        return Err(RESTRICTED.into());
    }
    let mode = profile::mode(&data).ok_or(RESTRICTED)?;
    let real = match mode {
        profile::Mode::Private if data == normal()? => true,
        profile::Mode::Fixtures => false,
        _ => return Err(RESTRICTED.into()),
    };
    let target = action.resolve(&app, &data)?;
    if linking::last(&target.profile) != Some(linking::State::NeedsPermission) {
        return Err(INVALID.into());
    }
    match linking::ensure_of(target.kind, target.profile.clone(), target.source.clone()).await {
        linking::State::Linked => return Ok(Value::Null),
        linking::State::Unlinked(reason) => return Err(reason),
        linking::State::NeedsPermission => (),
    }
    // No storage or profile lock is held while the user considers Windows' prompt.
    let root = data.clone();
    let kind = target.kind;
    let links = crate::panics::spawn_blocking(move || {
        let links = stage::Prepared::new(&root, kind)?;
        if !real {
            links.dry_run(&root)?;
            return Err(DECLINED.to_owned());
        }
        linking::ask_for_staged_files(kind, links.id).map_err(|reason| {
            if reason == linking::DECLINED {
                DECLINED.to_owned()
            } else {
                reason
            }
        })?;
        Ok(links)
    })
    .await
    .map_err(|_| REFUSED)??;
    {
        let _lock = linking::lock_for_staged_files(&target.profile).await?;
        if action.resolve(&app, &data)? != target {
            return Err(INVALID.into());
        }
        if linking::files_linked_of(target.kind, &target.profile, &target.source) {
            return Ok(Value::Null);
        }
        if linking::last(&target.profile) != Some(linking::State::NeedsPermission) {
            return Err(INVALID.into());
        }
        links.install(&target)?;
    }
    match linking::ensure_of(target.kind, target.profile, target.source).await {
        linking::State::Linked => Ok(Value::Null),
        linking::State::Unlinked(reason) => Err(reason),
        linking::State::NeedsPermission => Err(REFUSED.into()),
    }
}

/// Command line contains no paths. Never enter the ordinary app after a
/// rejected request. The Windows known folder is resolved independently.
pub(super) fn enter(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    let provider = args
        .next()
        .ok_or(INVALID)?
        .into_string()
        .map_err(|_| INVALID)?;
    let token = args
        .next()
        .ok_or(INVALID)?
        .into_string()
        .map_err(|_| INVALID)?;
    let kind = implementation(&provider)?;
    let token = uuid(&token)?;
    if args.next().is_some()
        || cfg!(test)
        || [
            "STUDIO_GPUI_PROFILE",
            "STUDIO_GPUI_TEST_CLI_DIR",
            "STUDIO_GPUI_VERIFY_INSTALLED",
            "AGENT_STUDIO_SERVER",
        ]
        .iter()
        .any(|key| std::env::var_os(key).is_some())
    {
        return Err(RESTRICTED.into());
    }
    stage::create_links(&normal()?, kind, token)
}
