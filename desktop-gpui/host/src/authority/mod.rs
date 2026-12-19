//! A parked CLI can initiate a turn after the profile that created it has
//! changed. Revocation is permanent for that process, even if the same login
//! is re-approved before the background cleanup task gets a chance to run.
//! Saved profile changes and permission writes are serialized by the worker.
use crate::{pool, profiles, AppHandle, Manager};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock, Weak,
};
use tokio::{
    sync::{oneshot, Notify},
    task::JoinSet,
};

const CHANGED: &str = "The connection changed. Refresh Connections and try again.";
static DIRECTORY: OnceLock<Directory> = OnceLock::new();

mod credits;
mod lender;
mod usage;
pub(crate) use credits::{ResetAttempt, ResetOwner};
pub(crate) use lender::{managed_lender, Loan};
pub(crate) use usage::{BorrowedLogins, UsageLogin};

#[derive(Clone, Default)]
pub(crate) struct Permit {
    process: Option<Arc<AtomicBool>>,
    borrower: Option<Arc<AtomicBool>>,
    login: UsageLogin,
}
impl Permit {
    #[cfg(test)]
    pub(crate) fn test_account() -> Self {
        Self {
            process: Some(Arc::new(AtomicBool::new(true))),
            borrower: None,
            login: UsageLogin::new(),
        }
    }
    pub(crate) fn login(&self) -> &UsageLogin {
        &self.login
    }

    fn current(&self) -> bool {
        [&self.process, &self.borrower]
            .into_iter()
            .flatten()
            .all(|alive| alive.load(Ordering::Acquire))
    }
}

/// Keep the actual context source and lender alive in the same generation.
/// A new session after an account change must resolve all three afresh.
#[derive(Clone)]
pub(crate) struct Scope(Vec<Permit>);
impl Scope {
    fn add(&mut self, profile: &profiles::Profile) {
        if profile.permit.process.is_some() || profile.permit.borrower.is_some() {
            self.0.push(profile.permit.clone());
        }
        for related in [&profile.shared_source, &profile.lender]
            .into_iter()
            .flatten()
        {
            self.add(related);
        }
    }

    pub(crate) fn capture() -> Self {
        let mut scope = Self(vec![]);
        scope.add(&profiles::current());
        scope
    }

    pub(crate) fn current(&self) -> bool {
        self.0.iter().all(Permit::current)
    }
}

pub(crate) fn check() -> Result<(), String> {
    if Scope::capture().current() {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

#[derive(Default)]
struct Directory {
    root: PathBuf,
    // Keep only the login's nonce and a weak process reference between calls.
    active: Mutex<HashMap<String, Entry>>,
    changed: Notify,
}

struct Entry {
    process: Weak<AtomicBool>,
    login: UsageLogin,
}

#[derive(PartialEq)]
enum Keep {
    All,
    Usage,
    Nothing,
}

fn unique<'a>(fleet: &'a Value, collection: &str, id: &str) -> Option<&'a Value> {
    let mut matching = fleet
        .get(collection)?
        .as_array()?
        .iter()
        .filter(|v| v["id"] == id);
    let value = matching.next()?;
    matching.next().is_none().then_some(value)
}

/// Ignore purely visual edits, account names and discovery timestamps. The
/// provider and computer are part of the grant even for an instruction source.
#[derive(PartialEq)]
struct Identity<'a> {
    account: &'a str,
    provider: &'a str,
    environment: &'a str,
    platform: &'a Value,
    computer: &'a Value,
    distribution: &'a Value,
    host: &'a Value,
    profile: &'a str,
    terminal: bool,
    context: &'a Value,
    source: &'a Value,
    lender: Option<(&'a str, &'a Value)>,
}
impl Identity<'_> {
    // Context edits restart parked children but keep their account limits.
    fn login(mut self) -> Self {
        self.source = &Value::Null;
        self.context = &Value::Null;
        self
    }
}
fn identity<'a>(fleet: &'a Value, id: &str) -> Option<Identity<'a>> {
    let connection = unique(fleet, "connections", id)?;
    let account = connection["accountId"].as_str()?;
    let provider = unique(fleet, "accounts", account)?["provider"].as_str()?;
    let environment = connection["environmentId"].as_str()?;
    let place = unique(fleet, "environments", environment)?;
    let host = &place["discoveredOn"];
    let terminal = connection["terminalLogin"] == true;
    let profile = connection["profile"].as_str()?;
    let lender = if provider == "codex" && profile == "isolated" && !terminal && host.is_string() {
        let mut hosts = fleet["connections"]
            .as_array()?
            .iter()
            .filter(|c| c["accountId"] == account && c["environmentId"] == *host);
        let candidate = hosts.next();
        if hosts.next().is_some() {
            // The upstream resolver takes the first matching row. A partial
            // merge with duplicate hosts cannot safely choose a login.
            return None;
        }
        if let Some(c) = candidate.filter(|c| c["terminalLogin"] != true) {
            // Same connection and installation ids can arrive with different
            // computer metadata. A lender must be this distribution's own
            // Windows host, never another relay computer or a nested guest.
            let local = unique(fleet, "environments", host.as_str()?)?;
            if place["platform"] != "wsl"
                || local["platform"] != "windows"
                || local["computerId"].as_str()? != place["computerId"].as_str()?
                || local["discoveredOn"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
            {
                return None;
            }
            let lender_id = c["id"].as_str()?;
            unique(fleet, "connections", lender_id)?;
            Some((lender_id, &c["profile"]))
        } else {
            None
        }
    } else {
        None
    };
    Some(Identity {
        account,
        provider,
        environment,
        platform: &place["platform"],
        computer: &place["computerId"],
        distribution: &place["distribution"],
        host,
        profile,
        terminal,
        context: &connection["sharedContext"],
        source: &connection["sharedContextConnectionId"],
        lender,
    })
}

impl Directory {
    fn permit(&self, snapshot: &Value, current: &Value, id: &str) -> Result<Permit, String> {
        let expected = identity(snapshot, id).ok_or(CHANGED)?;
        if identity(current, id).as_ref() != Some(&expected) {
            return Err(CHANGED.into());
        }
        let mut active = self.active.lock().map_err(|_| CHANGED)?;
        let entry = active.entry(id.to_owned()).or_insert_with(|| Entry {
            process: Weak::new(),
            login: UsageLogin::new(),
        });
        let token = entry.process.upgrade().unwrap_or_else(|| {
            let fresh = Arc::new(AtomicBool::new(true));
            entry.process = Arc::downgrade(&fresh);
            fresh
        });
        Ok(Permit {
            process: Some(token),
            borrower: None,
            login: entry.login.clone(),
        })
    }

    fn retain(&self, keep: impl Fn(&str) -> bool) {
        self.refresh(|id| if keep(id) { Keep::All } else { Keep::Nothing });
    }

    fn refresh(&self, decide: impl Fn(&str) -> Keep) {
        let mut invalidated = false;
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|id, entry| {
                let keep = decide(id);
                if keep == Keep::All {
                    return true;
                }
                if let Some(token) = entry.process.upgrade() {
                    token.store(false, Ordering::Release);
                    invalidated = true;
                }
                entry.process = Weak::new();
                if keep == Keep::Usage {
                    return true;
                }
                entry.login.retire();
                crate::lending::retire_lender(id, &entry.login);
                false
            });
        if invalidated {
            self.changed.notify_one()
        }
    }

    fn publish(&self, before: &Value, after: &Value) {
        self.refresh(|id| {
            let Some(old) = identity(before, id) else {
                return Keep::Nothing;
            };
            let Some(new) = identity(after, id) else {
                return Keep::Nothing;
            };
            if old == new {
                Keep::All
            } else if old.login() == new.login() {
                Keep::Usage
            } else {
                Keep::Nothing
            }
        });
    }
}

pub(crate) fn tracking(root: &Path) -> bool {
    DIRECTORY.get().is_some_and(|dir| dir.root == root)
}

/// Called under the saved fleet lock, the same lock used to replace a fleet.
/// A resolver still holding an older snapshot must not claim a fresh token.
pub(crate) fn permit(
    root: &Path,
    snapshot: &Value,
    current: &Value,
    id: &str,
) -> Result<Permit, String> {
    DIRECTORY
        .get()
        .filter(|dir| dir.root == root)
        .ok_or(CHANGED)?
        .permit(snapshot, current, id)
}

pub(crate) fn publish(root: &Path, before: &Value, after: &Value) {
    if let Some(dir) = DIRECTORY.get().filter(|d| d.root == root) {
        dir.publish(before, after);
    }
}

/// Called only after an actual local grant change has been saved. A failed
/// write leaves the previous grant and its current processes unaffected.
pub(crate) fn revoke(root: &Path, id: &str) {
    if let Some(dir) = DIRECTORY.get().filter(|d| d.root == root) {
        dir.retain(|key| key != id);
    }
}

/// A change to the allowed terminal operations invalidates old processes
/// but keeps the meter attached to this same, still-approved login.
pub(crate) fn permissions_changed(root: &Path, id: &str) {
    if let Some(dir) = DIRECTORY.get().filter(|d| d.root == root) {
        dir.refresh(|key| if key == id { Keep::Usage } else { Keep::All });
    }
}

pub(super) fn enter(root: &Path) {
    DIRECTORY
        .set(Directory {
            root: root.to_owned(),
            ..Directory::default()
        })
        .unwrap_or_else(|_| panic!("duplicate account registry"));
}

/// Run entirely outside the saved fleet, permissions and parked-process
/// locks. Running foreground turns keep their owner through settlement.
/// The shutdown path joins every child already removed from the pool here.
pub(super) async fn retire(app: AppHandle, mut stop: oneshot::Receiver<()>) {
    let dir = DIRECTORY.get().expect("worker profile");
    let mut ending = JoinSet::new();
    loop {
        tokio::select! {
            _=&mut stop=>break,
            _=dir.changed.notified()=>{
                app.state::<crate::terminal::transfer::Pending>().retire();
                app.state::<crate::sign_in::SignIns>().cancel_revoked();
                if app.state::<crate::mcp::Management>().has_work(){
                    let other=app.clone();
                    ending.spawn(async move{other.state::<crate::mcp::Management>().sweep(&other,false).await;});
                }
                for process in app.state::<pool::Pool>().take_revoked(){
                    process.adopt_turns(None);
                    ending.spawn(process.finish());
                }
            }
            _=ending.join_next(),if !ending.is_empty()=>{}
        }
    }
    while ending.join_next().await.is_some() {}
}

#[cfg(test)]
mod tests;
