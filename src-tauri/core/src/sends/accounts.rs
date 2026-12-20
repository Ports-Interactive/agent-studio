//! What the app knows of the accounts its chats reply on: whether each can take a message now, and
//! how its CLI names its models. The window knew both alone until ticket 5 of
//! docs/RUST-MIGRATION.md, so a queued message could go only while one was open.
use crate::{models::ModelInfo, providers::ProviderStatus, App};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How long an account found signed in counts as able to take a message without another check: a
/// reply it completed or a check of the window's says so as well.
const READY_FOR: Duration = Duration::from_secs(5 * 60);
/// How long a message waits before an account that could not take it is checked again.
const CHECK_EVERY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Accounts {
    /// Whether each account could take a message, and when that was last found.
    checked: Mutex<HashMap<String, (bool, Instant)>>,
    /// The models each account's CLI last listed, by id, with their names.
    names: Mutex<HashMap<String, HashMap<String, String>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(provider: &str, connection: Option<&str>) -> String {
    format!("{provider}:{}", connection.unwrap_or_default())
}

impl Accounts {
    /// Whether an account can take a message, as a check or a reply just found.
    pub fn found(&self, provider: &str, connection: Option<&str>, ready: bool) {
        lock(&self.checked).insert(key(provider, connection), (ready, Instant::now()));
    }

    /// Whether an account can take a message, when that was found lately.
    fn known(&self, provider: &str, connection: Option<&str>) -> Option<bool> {
        let (ready, at) = *lock(&self.checked).get(&key(provider, connection))?;
        let lasts = if ready { READY_FOR } else { CHECK_EVERY };
        (at.elapsed() < lasts).then_some(ready)
    }

    /// The models an account's CLI listed (`models::catalog`).
    pub fn listed(
        &self,
        provider: &str,
        connection: Option<&str>,
        catalog: &BTreeMap<String, Vec<ModelInfo>>,
    ) {
        let names: HashMap<String, String> = catalog
            .get(provider)
            .into_iter()
            .flatten()
            .map(ModelInfo::named)
            .map(|(id, name)| (id.to_owned(), super::places::listed_name(name).to_owned()))
            .collect();
        // A CLI that listed nothing but its default says nothing of what that is.
        if names.len() > 1 {
            lock(&self.names).insert(key(provider, connection), names);
        }
    }

    /// An updated CLI can name other models by the same alias.
    pub fn forget_names(&self) {
        lock(&self.names).clear();
    }

    /// A model's name as its account's CLI last listed it.
    pub fn name(&self, provider: &str, connection: Option<&str>, model: &str) -> Option<String> {
        lock(&self.names)
            .get(&key(provider, connection))?
            .get(model)
            .cloned()
    }
}

/// Whether the account can take a message now, asking its CLI when nothing told lately.
pub async fn ready(app: &App, provider: &str, connection: Option<&str>) -> bool {
    let accounts = &app.state::<super::Sends>().accounts;
    if let Some(ready) = accounts.known(provider, connection) {
        return ready;
    }
    let Ok(status) = check(app, provider, connection).await else {
        accounts.found(provider, connection, false);
        return false;
    };
    status.installed && status.auth == "ready"
}

/// Asks an account's CLI whether it is installed and signed in, for Connections and for a message
/// that waits to be sent on it.
pub async fn check(
    app: &App,
    provider: &str,
    connection: Option<&str>,
) -> Result<ProviderStatus, String> {
    let profile = crate::profiles::resolve(app, provider, connection)?;
    let lender = profile.lender.clone();
    let shares = profile
        .links_directory()
        .filter(|_| profile.distribution.is_none());
    let root = profile.root.clone();
    let mut status = crate::profiles::scope(profile, crate::providers::detect_one(provider)).await;
    // The check linked the profile to this computer's directory of its agent, as far as Windows
    // let it.
    if let Some(kind) = shares {
        match root.as_deref().and_then(crate::linking::last) {
            Some(crate::linking::State::NeedsPermission) => {
                status.sharing = Some(kind.needs_permission.into());
                status.sharing_permission = cfg!(windows);
            }
            Some(crate::linking::State::Unlinked(reason)) => status.sharing = Some(reason),
            _ => {}
        }
    }
    // A borrowed Codex login is the Windows login: its state and identity are that login's, while
    // the installation stays this distribution's own.
    if let Some(lender) = lender.filter(|_| status.installed) {
        let source = crate::profiles::scope(*lender, crate::providers::detect_one(provider)).await;
        status.account = source.account;
        status.detail = if source.auth == "ready" {
            "Uses this account's Windows login.".into()
        } else {
            "Uses this account's Windows login, which needs signing in. Open sign-in signs in on Windows.".into()
        };
        status.auth = source.auth;
    }
    if let Some(sends) = app.try_state::<super::Sends>() {
        let ready = status.installed && status.auth == "ready";
        let was = lock(&sends.accounts.checked)
            .get(&key(provider, connection))
            .map(|(ready, _)| *ready);
        sends.accounts.found(provider, connection, ready);
        // What waited for this account goes now.
        if ready && was == Some(false) {
            sends.wake();
        }
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_found_ready_takes_messages_without_another_check() {
        let accounts = Accounts::default();
        assert_eq!(accounts.known("claude", Some("one")), None);
        accounts.found("claude", Some("one"), true);
        accounts.found("claude", Some("two"), false);
        assert_eq!(accounts.known("claude", Some("one")), Some(true));
        assert_eq!(accounts.known("claude", Some("two")), Some(false));
        assert_eq!(accounts.known("codex", Some("one")), None);
        let ago = |seconds: u64| Instant::now().checked_sub(Duration::from_secs(seconds));
        let (Some(minutes), Some(minute)) = (ago(301), ago(61)) else {
            return;
        };
        lock(&accounts.checked).insert("claude:one".into(), (true, minutes));
        lock(&accounts.checked).insert("claude:two".into(), (false, minute));
        assert_eq!(accounts.known("claude", Some("one")), None);
        assert_eq!(accounts.known("claude", Some("two")), None);
    }

    #[test]
    fn a_model_is_named_as_its_account_s_cli_listed_it() {
        let accounts = Accounts::default();
        let listed = |pairs: &[(&str, &str)]| {
            BTreeMap::from([(
                "claude".to_string(),
                pairs
                    .iter()
                    .map(|(id, name)| ModelInfo::of(id, name))
                    .collect(),
            )])
        };
        accounts.listed(
            "claude",
            Some("one"),
            &listed(&[("", "CLI default · Opus 5.5"), ("opus", "Opus 5.5")]),
        );
        let name = |connection, model| accounts.name("claude", connection, model);
        assert_eq!(name(Some("one"), "opus").as_deref(), Some("Opus 5.5"));
        assert_eq!(name(Some("one"), "").as_deref(), Some("Opus 5.5"));
        assert_eq!(name(Some("one"), "sonnet"), None);
        assert_eq!(name(Some("two"), "opus"), None);
        // A CLI that could not be asked lists its default alone, which names nothing new.
        accounts.listed("claude", Some("one"), &listed(&[("", "CLI default")]));
        assert_eq!(name(Some("one"), "opus").as_deref(), Some("Opus 5.5"));
        accounts.forget_names();
        assert_eq!(name(Some("one"), "opus"), None);
    }
}
