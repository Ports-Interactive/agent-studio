//! Local-only authority. A copy of workspace.json is never sufficient.
use super::*;
use std::{collections::BTreeMap, io::ErrorKind, sync::Mutex};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Approval {
    environment: String,
    /// The Windows host and the concrete WSL environment are both part of
    /// an approval. An ordinary local grant can never be reused in Linux.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distribution: Option<(String, String)>,
    pub account: String,
    pub provider: String,
    pub permissions: TerminalPermissions,
}

pub(super) fn unique<'a>(items: &'a Value, id: &str) -> Result<&'a Value> {
    if !Uuid::parse_str(id).is_ok_and(|uid| uid.to_string() == id) {
        return Err(INVALID.into());
    }
    let mut rows = items
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|item| item["id"] == id);
    let row = rows.next().ok_or(INVALID)?;
    if rows.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(row)
}

pub(crate) fn verified_distribution(host: &Value, place: &Value, provider: &str) -> Result<String> {
    #[cfg(any(windows, test))]
    {
        let anchor = host["id"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(INVALID)?;
        let name = place["distribution"].as_str().ok_or(INVALID)?;
        if host["platform"] != "windows"
            || !host["discoveredOn"].is_null()
            || !host["computerId"].is_string()
            || host["computerId"] != place["computerId"]
            || place["platform"] != "wsl"
            || place["discoveredOn"] != host["id"]
            || !matches!(provider, "codex" | "claude")
            || name.trim().is_empty()
            || name.starts_with('-')
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
            || place["id"] != crate::wsl::distribution_id(anchor, name)
        {
            return Err(INVALID.into());
        }
        Ok(name.to_owned())
    }
    #[cfg(not(any(windows, test)))]
    {
        let _ = (host, place, provider);
        Err(INVALID.into())
    }
}

impl Approval {
    pub(super) fn current(fleet: &Value, environment: &str, id: &str) -> Result<Self> {
        let row = unique(&fleet["connections"], id)?;
        let account = row["accountId"].as_str().ok_or(INVALID)?;
        let owner = unique(&fleet["accounts"], account)?;
        let provider = owner["provider"].as_str().ok_or(INVALID)?;
        let host = unique(&fleet["environments"], environment)?;
        let selected = row["environmentId"].as_str().ok_or(INVALID)?;
        let distribution = if selected == environment {
            None
        } else {
            let place = unique(&fleet["environments"], selected)?;
            let name = verified_distribution(host, place, provider)?;
            Some((selected.to_owned(), name))
        };
        let record = Self {
            environment: environment.to_owned(),
            distribution,
            account: account.to_owned(),
            provider: provider.to_owned(),
            permissions: TerminalPermissions::default(),
        };
        if !host["discoveredOn"].is_null()
            || !matches!(
                host["platform"].as_str(),
                Some("windows" | "linux" | "macos")
            )
            || (provider == "gemini" && host["platform"] != "windows")
            || !record.valid(row, environment, provider, id)
        {
            return Err(INVALID.into());
        }
        Ok(record)
    }

    pub(super) fn matches(&self, expected: &Self) -> bool {
        self.account == expected.account
            && self.environment == expected.environment
            && self.distribution == expected.distribution
            && self.provider == expected.provider
    }

    pub(super) fn valid(&self, row: &Value, environment: &str, provider: &str, id: &str) -> bool {
        self.environment == environment
            && self.provider == provider
            && matches!(provider, "codex" | "claude" | "gemini")
            && row["id"] == id
            && row["accountId"] == self.account
            && row["environmentId"]
                == self
                    .distribution
                    .as_ref()
                    .map(|(id, _)| id.as_str())
                    .unwrap_or(&self.environment)
            && row["profile"] == "isolated"
            && row["terminalLogin"] == true
            && row["sharedContext"] == "none"
            && row["sharedContextConnectionId"].is_null()
    }
}

type Entries = BTreeMap<String, Approval>;
pub(super) struct Registry {
    pub root: PathBuf,
    entries: Mutex<Result<Entries>>,
}

impl Registry {
    pub(super) fn open(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            entries: Mutex::new(read(root)),
        }
    }

    pub(super) fn get(&self, id: &str) -> Result<Option<Approval>> {
        let entries = self.entries.lock().map_err(|_| UNAVAILABLE)?;
        Ok(entries.as_ref().map_err(|_| UNAVAILABLE)?.get(id).cloned())
    }

    pub(super) fn set(&self, id: String, permission: Option<Approval>) -> Result<()> {
        let mut lock = self.entries.lock().map_err(|_| UNAVAILABLE)?;
        let original = lock.as_mut().map_err(|_| UNAVAILABLE)?;
        let mut next = original.clone();
        if let Some(permission) = permission {
            if next.iter().any(|(other, p)| {
                p.provider == permission.provider
                    && p.distribution == permission.distribution
                    && *other != id
            }) {
                return Err("This agent already uses the terminal login.".into());
            }
            next.insert(id.clone(), permission);
        } else {
            next.remove(&id);
        }
        if next != *original {
            persist(&self.root, &next)?;
            if let Some(previous) = original.get(&id) {
                if next
                    .get(&id)
                    .is_some_and(|updated| previous.matches(updated))
                {
                    crate::authority::permissions_changed(&self.root, &id);
                } else {
                    crate::authority::revoke(&self.root, &id);
                }
            }
            *original = next;
        }
        Ok(())
    }

    pub(super) fn reconcile(&self, fleet: Option<&Value>) {
        let Ok(mut lock) = self.entries.lock() else {
            return;
        };
        let Ok(entries) = lock.as_mut() else { return };
        let before = entries.len();
        if before == 0 {
            return;
        }
        entries.retain(|id, p| {
            fleet.is_some_and(|f| {
                Approval::current(f, &p.environment, id).is_ok_and(|expected| p.matches(&expected))
            })
        });
        if before != entries.len() && persist(&self.root, entries).is_err() {
            // The workspace commit has already succeeded. Never restore
            // access in memory to match a failed cleanup on disk.
            // Losing the registry denies all remaining terminal approvals.
            for id in entries.keys() {
                crate::authority::revoke(&self.root, id);
            }
            *lock = Err(STORAGE.into());
        }
    }
}

fn read(root: &Path) -> Result<Entries> {
    let path = root.join(FILE);
    if !history::directory(root) {
        return Err(UNAVAILABLE.into());
    }
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Entries::new()),
        Err(_) => Err(UNAVAILABLE.into()),
        Ok(_) => {
            let bytes = history::read_index(&path).map_err(|_| UNAVAILABLE)?;
            serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE.into())
        }
    }
}

fn persist(root: &Path, entries: &Entries) -> Result<()> {
    let path = root.join(FILE);
    if !history::directory(root) {
        return Err(STORAGE.into());
    }
    if !matches!(path.symlink_metadata(),Err(e) if e.kind()==ErrorKind::NotFound)
        && history::open(&path).is_err()
    {
        return Err(STORAGE.into());
    }
    let mut tmp = NamedTempFile::new_in(root).map_err(|_| STORAGE)?;
    serde_json::to_writer(&mut tmp, entries).map_err(|_| STORAGE)?;
    tmp.as_file().sync_all().map_err(|_| STORAGE)?;
    crate::durable::persist(tmp, path).map_err(|_| STORAGE)?;
    Ok(())
}
