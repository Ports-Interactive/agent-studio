//! What the CLIs of accounts tell of them while they run (live_usage.rs), here and on the other
//! computers, before anything reads them.
use super::{Accounts, ProviderStatus, Reading, UsageKey};
use crate::{
    client::Host,
    format,
    model::live_usage::{self, AccountUpdate},
};
use gpui_kit::{Context, SharedString};
use serde_json::{Value, json};

/// How old what a CLI told of its account may be, in milliseconds, and how far ahead of this
/// computer's clock.
const TOLD_WITHIN: f64 = 180_000.;
const AHEAD: f64 = 60_000.;

impl Accounts {
    /// The newest that the CLIs of an account told of it.
    pub(super) fn told(&self, key: &UsageKey) -> Option<&live_usage::Mark> {
        self.told.latest(key.connection.as_deref()?)
    }

    /// Asks this computer's app what its CLIs told before the window opened.
    pub(super) fn hear_told(&mut self, cx: &mut Context<Self>) {
        let told = self
            .client
            .call::<Vec<Value>>("live_account_updates", json!({}));
        cx.spawn(async move |accounts, cx| {
            let Ok(told) = told.await else { return };
            let _ = accounts.update(cx, |accounts, cx| {
                for update in told {
                    if let Ok(update) = serde_json::from_value(update) {
                        accounts.hear(update, &Host::Here, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Takes what a CLI on the computer `host` told of its account.
    pub(super) fn hear(&mut self, update: AccountUpdate, host: &Host, cx: &mut Context<Self>) {
        let workspace = self.workspace.read(cx);
        let id = update.connection_id.clone();
        let account = workspace.settings().fleet.account_of(&id);
        let provider = account.map(|account| account.provider);
        let Some(provider) = provider.filter(|own| update.snapshot.provider == own.id()) else {
            return;
        };
        let age = format::now() as f64 - update.snapshot.checked_at * 1000.;
        let is_its_own = workspace.host_of(Some(&id)) == *host;
        if !is_its_own || !(-AHEAD..=TOLD_WITHIN).contains(&age) {
            return;
        }
        let before = self.told.latest(&id).cloned();
        if !self.told.accepts(&update) {
            return;
        }
        let moved = self
            .told
            .latest(&id)
            .is_some_and(|now| now.moved_since(before.as_ref()));
        let of = |known: &UsageKey| known.connection.as_ref() == Some(&id);
        let known: Vec<UsageKey> = self.usage.keys().filter(|key| of(key)).cloned().collect();
        let known = known
            .into_iter()
            .filter(|key| self.usage[key].value.is_some());
        let mut keys: Vec<UsageKey> = known.collect();
        if keys.is_empty() {
            keys.push(UsageKey {
                provider,
                connection: Some(id.clone()),
                model: SharedString::default(),
            });
        }
        self.could_be_read(&keys[0]);
        for key in keys {
            let held = self.usage.entry(key.clone()).or_default();
            let previous = held.value.as_ref().filter(|_| !moved);
            held.value = Some(live_usage::merged(previous, &update));
            cx.emit(Reading { key, whole: false });
        }
        if moved && *host == Host::Here {
            let status = ProviderStatus {
                id: provider.id().into(),
                installed: true,
                auth: if update.auth_mode.is_some() {
                    "unknown"
                } else {
                    "login"
                }
                .into(),
                detail: "Account changed. Checking sign-in…".into(),
                ..ProviderStatus::default()
            };
            self.statuses.insert(id.clone(), status);
            self.moved.insert(id.clone());
            self.check(&id, cx);
        } else if moved {
            self.read_moved(&id, cx);
        }
        self.changed(Some(&id), cx);
    }

    /// Reads the connection `id` anew, whose login is another account's now.
    pub(super) fn read_moved(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let own = self
            .usage
            .iter()
            .filter(|(key, _)| key.connection.as_ref() == Some(id));
        let last = own
            .max_by_key(|(_, held)| held.at)
            .map(|(key, _)| key.clone());
        let Some(key) = last else {
            return;
        };
        self.read_usage(&key, true, cx);
        let scope = (key.provider, key.connection);
        if self.models.contains_key(&scope) && self.can_ask(scope.0, scope.1.as_deref(), cx) {
            self.ask_models(scope.0, scope.1, cx);
        }
    }
}
