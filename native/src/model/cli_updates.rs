//! The updates of this computer's CLIs (src/lib/cli-updates.ts), which the app runs by itself with each
//! one's own updater (the core's cli_updates.rs): whether it does, and what the last check of each
//! installation came to. An account whose CLI was updated is asked anew what it offers.
use super::{accounts::Accounts, message::Provider, read::each};
use crate::{
    client::Client,
    format::{self, Look},
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString};
use serde::Deserialize;
use serde_json::json;

/// What a check of one installation came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Checking,
    #[default]
    Current,
    Updated,
    /// It waits for a reply that uses the CLI.
    Waiting,
    Busy,
    /// Something else keeps it up to date.
    Managed,
    Blocked,
    Failed,
}

/// The CLI of one agent in one of this computer's environments.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliUpdate {
    pub provider: Provider,
    pub environment_id: SharedString,
    pub phase: Phase,
    #[serde(default)]
    pub version: Option<SharedString>,
    /// The version it was updated from.
    #[serde(default)]
    pub previous: Option<SharedString>,
    /// In milliseconds since 1970.
    #[serde(default)]
    pub checked_at: Option<i64>,
    #[serde(default)]
    pub message: Option<SharedString>,
}

/// Which CLIs the app keeps up to date by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Automatic {
    pub claude: bool,
    pub codex: bool,
    pub gemini: bool,
}

impl Automatic {
    pub fn of(self, provider: Provider) -> bool {
        match provider {
            Provider::Claude => self.claude,
            Provider::Codex => self.codex,
            Provider::Gemini => self.gemini,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Updates {
    pub automatic: Automatic,
    /// Why the app updates none by itself although it is on.
    #[serde(default)]
    pub notice: Option<SharedString>,
    #[serde(default, deserialize_with = "each")]
    pub statuses: Vec<CliUpdate>,
}

/// The agents whose CLIs are kept up to date, in the order Settings lists them.
pub const UPDATED: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

/// What the CLI of an agent is called (`cliName`).
pub fn cli_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude Code",
        Provider::Codex => "Codex",
        Provider::Gemini => "Antigravity CLI",
    }
}

impl CliUpdate {
    /// What its last check found, in a sentence (`cliUpdateSummary`).
    pub fn summary(&self) -> String {
        let name = cli_name(self.provider);
        let clock = |at: i64| format::time(at, Look::Time2);
        let checked = self.checked_at.map(clock);
        let or = |otherwise: &str| match &self.message {
            Some(message) => message.to_string(),
            None => otherwise.to_owned(),
        };
        match self.phase {
            Phase::Checking => format!("Checking for a newer {name}…"),
            Phase::Current => {
                let checked = checked
                    .map(|at| format!(" Checked {at}."))
                    .unwrap_or_default();
                format!("{}{checked}", or("Up to date."))
            }
            Phase::Updated => {
                let from = self.previous.as_ref();
                let from = from.map(|it| format!(" from {it}")).unwrap_or_default();
                let to = self.version.as_deref().unwrap_or("a newer version");
                let at = checked.map(|at| format!(" at {at}")).unwrap_or_default();
                format!("Updated{from} to {to}{at}.")
            }
            Phase::Waiting | Phase::Busy | Phase::Managed | Phase::Blocked => {
                or("Agent Studio leaves this installation as it is.")
            }
            Phase::Failed => {
                let why = or(&format!("{name} could not update."));
                format!("The last update did not finish: {why}")
            }
        }
    }
}

pub struct CliUpdates {
    client: Client,
    accounts: Entity<Accounts>,
    /// None until the app told of them.
    updates: Option<Updates>,
}

impl CliUpdates {
    pub fn new(client: &Client, accounts: &Entity<Accounts>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |this, _, told, cx| {
                if &*told.event == "studio-cli-update"
                    && let Some(updates) = told.read()
                {
                    this.take(updates, cx);
                }
            })
            .detach();
            let read = client.call::<Updates>("cli_update_status", json!({}));
            cx.spawn(async move |this, cx| {
                let Ok(read) = read.await else { return };
                let _ = this.update(cx, |this, cx| {
                    // What was told meanwhile is newer.
                    if this.updates.is_none() {
                        this.take(read, cx);
                    }
                });
            })
            .detach();
            Self {
                client: client.clone(),
                accounts: accounts.clone(),
                updates: None,
            }
        })
    }

    pub fn updates(&self) -> Option<&Updates> {
        self.updates.as_ref()
    }

    /// Takes what the app told (`applyCliUpdates`).
    pub fn take(&mut self, next: Updates, cx: &mut Context<Self>) {
        let known = self.updates.as_ref();
        let same = |old: &CliUpdate, new: &CliUpdate| {
            (old.provider, old.phase, old.checked_at) == (new.provider, new.phase, new.checked_at)
                && old.environment_id == new.environment_id
        };
        let is_new = |update: &&CliUpdate| {
            let mut statuses = known.iter().flat_map(|known| &known.statuses);
            update.phase == Phase::Updated && !statuses.any(|old| same(old, update))
        };
        let updated: Vec<_> = next.statuses.iter().filter(is_new).cloned().collect();
        self.updates = Some(next);
        for update in updated {
            self.accounts.update(cx, |accounts, cx| {
                accounts.updated(update.provider, &update.environment_id, cx);
            });
        }
        cx.notify();
    }

    /// Has the app keep the CLI of `provider` up to date by itself, or not.
    pub fn set_automatic(
        &self,
        provider: Provider,
        automatic: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Task<Result<(), String>> {
        let arguments = json!({ "provider": provider.id(), "automatic": automatic });
        self.ask("set_cli_auto_update", arguments, cx)
    }

    /// Looks for updates of every CLI now.
    pub fn check(&self, cx: &mut Context<Self>) -> gpui_kit::Task<Result<(), String>> {
        self.ask("check_cli_updates", json!({}), cx)
    }

    fn ask(
        &self,
        name: &str,
        arguments: serde_json::Value,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Task<Result<(), String>> {
        let asked = self.client.call::<Updates>(name, arguments);
        cx.spawn(async move |this, cx| {
            let updates = asked.await?;
            let _ = this.update(cx, |this, cx| this.take(updates, cx));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model};
    use gpui_kit::TestAppContext;
    use serde_json::Value;

    fn update(change: Value) -> CliUpdate {
        let mut update = json!({ "provider": "codex", "environmentId": "win", "phase": "current" });
        let change = change.as_object().unwrap().clone();
        update.as_object_mut().unwrap().extend(change);
        serde_json::from_value(update).unwrap()
    }

    #[test]
    fn a_check_reads_as_1_x_writes_it() {
        format::set_locale("en-US");
        let at = 1_797_951_600_000;
        let clock = format::time(at, Look::Time2);
        let reads = |change: Value| update(change).summary();
        assert_eq!(reads(json!({})), "Up to date.");
        assert_eq!(
            reads(json!({ "checkedAt": at })),
            format!("Up to date. Checked {clock}.")
        );
        assert_eq!(
            reads(
                json!({ "phase": "updated", "previous": "1.0.0", "version": "1.1.0",
                "checkedAt": at })
            ),
            format!("Updated from 1.0.0 to 1.1.0 at {clock}.")
        );
        assert_eq!(
            reads(json!({ "phase": "checking" })),
            "Checking for a newer Codex…"
        );
        assert_eq!(
            reads(json!({ "phase": "managed", "message": "Run brew upgrade." })),
            "Run brew upgrade."
        );
        assert_eq!(
            reads(json!({ "phase": "failed", "provider": "gemini" })),
            "The last update did not finish: Antigravity CLI could not update."
        );
    }

    /// The accounts of a CLI that was updated are asked anew, once.
    #[gpui_kit::test]
    fn an_updated_cli_is_asked_anew(cx: &mut TestAppContext) {
        let workspace = json!({
            "installation": { "id": "win", "computerId": "pc", "name": "Desktop" },
            "fleet": {
                "computers": [{ "id": "pc", "name": "Desktop" }],
                "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                    "platform": "windows" }],
                "accounts": [
                    { "id": "a", "name": "Work", "provider": "codex", "purpose": "work" },
                    { "id": "b", "name": "Home", "provider": "claude", "purpose": "personal" },
                ],
                "connections": [
                    { "id": "c1", "environmentId": "win", "accountId": "a", "profile": "existing" },
                    { "id": "c2", "environmentId": "win", "accountId": "b", "profile": "existing" },
                ],
            },
            "accounts": { "statuses": {
                "c1": { "installed": true, "auth": "ready" },
                "c2": { "installed": true, "auth": "ready" },
            } },
            "answers": { "cli_update_status": {
                "automatic": { "claude": true, "codex": true, "gemini": false }, "statuses": [],
            } },
        });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        cx.run_until_parked();
        let model = cx.update(|cx| cx.model().clone());
        model.cli_updates.read_with(cx, |updates, _| {
            assert!(updates.updates().unwrap().automatic.of(Provider::Claude));
        });
        let updated = json!({
            "automatic": { "claude": true, "codex": true, "gemini": false },
            "statuses": [{ "provider": "codex", "environmentId": "win", "phase": "updated",
                "version": "1.1.0", "checkedAt": 5 }],
        });
        let before = staged.asked("detect_connection").len();
        for _ in 0..2 {
            cx.update(|cx| model.client.tell("studio-cli-update", &updated, cx));
            cx.run_until_parked();
        }
        let asked = staged.asked("detect_connection");
        assert_eq!(asked.len(), before + 1);
        assert_eq!(asked.last().unwrap()["connectionId"], "c1");
    }
}
