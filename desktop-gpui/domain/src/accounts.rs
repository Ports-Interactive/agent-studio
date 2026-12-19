//! Account and connection identity are distinct. A chat records its connection.
//! Renaming one computer must not invalidate that chat's provider session.
use crate::{Account, Connection, Environment, Fields, Fleet, Meta, Provider, new_id};
use serde_json::{Value, json};
use std::collections::HashSet;

mod computer;
mod identity;
mod labels;
pub use computer::{ComputerChange, ComputerEdit};

pub const COLORS: [&str; 10] = [
    "red", "orange", "yellow", "green", "teal", "blue", "violet", "pink", "brown", "gray",
];
pub fn shown_color(name: &str) -> &'static str {
    COLORS.into_iter().find(|c| *c == name).unwrap_or("gray")
}
pub fn display_id(env: &Environment) -> &str {
    if env.platform == "wsl"
        && env
            .extra
            .get("discoveredOn")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty())
    {
        &env.id
    } else {
        &env.computer_id
    }
}
pub fn display_name<'a>(fleet: &'a Fleet, env: &'a Environment) -> &'a str {
    if display_id(env) == env.id {
        return &env.name;
    }
    fleet
        .computers
        .iter()
        .find(|c| c.id == env.computer_id)
        .map_or(&env.name, |c| &c.name)
}

impl Connection {
    /// Identifies a connection type. Authorization remains on its desktop.
    pub fn terminal_login(&self) -> bool {
        self.extra.get("terminalLogin") == Some(&Value::Bool(true))
    }
}

impl Fleet {
    pub fn offers_terminal(&self, env: &str, provider: Provider) -> bool {
        self.environment(env).is_some_and(|place| {
            matches!(place.platform.as_str(), "windows" | "macos" | "linux")
                && (provider != Provider::Gemini || place.platform == "windows")
                && !place.extra.contains_key("discoveredOn")
        }) && !self.connections.iter().any(|other| {
            other.environment_id == env
                && other.terminal_login()
                && self
                    .owner(&other.id)
                    .is_some_and(|a| a.provider == provider)
        })
    }
    pub fn offers_distribution_terminal(&self, host: &str, env: &str, provider: Provider) -> bool {
        matches!(provider, Provider::Claude | Provider::Codex)
            && crate::providers::managed_by(self, host, env).is_some()
            && !self.connections.iter().any(|other| {
                other.environment_id == env
                    && other.terminal_login()
                    && self
                        .owner(&other.id)
                        .is_some_and(|a| a.provider == provider)
            })
    }
    pub fn lender(&self, c: &Connection) -> Option<&Connection> {
        if c.terminal_login()
            || c.profile != "isolated"
            || self.account(&c.account_id)?.provider != Provider::Codex
        {
            return None;
        }
        let env = self.environment(&c.environment_id)?;
        let host = env.extra.get("discoveredOn")?.as_str()?;
        let windows = self.environment(host)?;
        if host.is_empty()
            || env.platform != "wsl"
            || windows.platform != "windows"
            || windows
                .extra
                .get("discoveredOn")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
            || windows.computer_id != env.computer_id
        {
            return None;
        }
        let mut hosts = self
            .connections
            .iter()
            .filter(|other| other.account_id == c.account_id && other.environment_id == host);
        let lender = hosts.next()?;
        (hosts.next().is_none() && !lender.terminal_login()).then_some(lender)
    }
    pub fn login_owner<'a>(&'a self, c: &'a Connection) -> &'a Connection {
        self.lender(c).unwrap_or(c)
    }
    pub fn account_connections<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Connection> {
        self.connections.iter().filter(move |c| c.account_id == id)
    }
    pub fn same_place(&self, left: &Connection, right: &Connection) -> bool {
        self.environment(&left.environment_id)
            .zip(self.environment(&right.environment_id))
            .is_some_and(|(a, b)| display_id(a) == display_id(b))
    }
}
fn color_for<'a>(meta: &'a Meta, id: &str) -> Option<&'a Value> {
    meta.extra
        .get("accountColors")?
        .as_array()?
        .iter()
        .find(|v| v["accountId"] == id)
}
fn set_color(meta: &mut Meta, id: &str, color: Option<Value>) {
    let colors = meta
        .extra
        .entry("accountColors")
        .or_insert_with(|| json!([]));
    let Some(rows) = colors.as_array_mut() else {
        return;
    };
    rows.retain(|v| v["accountId"] != id);
    if let Some(value) = color {
        rows.push(value);
    }
    rows.sort_by(|a, b| a["accountId"].as_str().cmp(&b["accountId"].as_str()));
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccountEdit {
    pub connection: String,
    pub account: Account,
    pub elsewhere: Vec<String>,
    pub here: Vec<String>,
    pub color: &'static str,
    original_color: Option<Value>,
    named: Vec<String>,
    links: Vec<Connection>,
}
impl AccountEdit {
    pub fn new(meta: &Meta, connection: &str) -> Result<Self, String> {
        let f = &meta.fleet;
        let selected = f.connection(connection).ok_or("Connection unavailable.")?;
        let account = f
            .account(&selected.account_id)
            .ok_or("Account unavailable.")?
            .clone();
        let own: Vec<_> = f
            .account_connections(&account.id)
            .filter(|c| f.same_place(c, selected))
            .collect();
        if own.is_empty() {
            return Err("Computer unavailable.".into());
        }
        let roots: HashSet<_> = own.iter().map(|c| &f.login_owner(c).id).collect();
        let (mut elsewhere, mut named) = (vec![], vec![]);
        for c in f.account_connections(&account.id) {
            if roots.contains(&f.login_owner(c).id) {
                named.push(c.id.clone());
            } else if let Some(env) = f.environment(&c.environment_id) {
                let name = display_name(f, env).to_owned();
                if !elsewhere.contains(&name) {
                    elsewhere.push(name);
                }
            }
        }
        let original_color = color_for(meta, &account.id).cloned();
        let color = shown_color(
            original_color
                .as_ref()
                .and_then(|v| v["color"].as_str())
                .unwrap_or(""),
        );
        Ok(Self {
            connection: connection.into(),
            elsewhere,
            here: own.iter().map(|c| c.id.clone()).collect(),
            links: f.account_connections(&account.id).cloned().collect(),
            account,
            color,
            original_color,
            named,
        })
    }
    pub fn apply(
        &self,
        meta: &mut Meta,
        name: &str,
        color: &str,
        everywhere: bool,
        at: &str,
    ) -> Result<Change, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter an account name.".into());
        }
        if !COLORS.contains(&color) {
            return Err("Choose an account color.".into());
        }
        self.check(meta)?;
        if meta
            .extra
            .get("accountColors")
            .is_some_and(|v| !v.is_array())
        {
            return Err("Cannot update account colors.".into());
        }
        let mut draft = Change::default();
        let split = !everywhere && !self.elsewhere.is_empty() && name != self.account.name;
        let mut new = self.account.clone();
        new.name = name.to_owned();
        if split {
            new.id = new_id();
            let index = meta
                .fleet
                .accounts
                .iter()
                .position(|a| a.id == self.account.id)
                .ok_or("Account unavailable.")?;
            meta.fleet.accounts.insert(index + 1, new.clone());
            for connection in &mut meta.fleet.connections {
                if self.named.contains(&connection.id) {
                    draft.reassigned.push((
                        connection.id.clone(),
                        std::mem::replace(&mut connection.account_id, new.id.clone()),
                    ));
                }
            }
            let remember = |ids: &mut Value| {
                if let Some(items) = ids.as_array_mut()
                    && items.iter().any(|v| v == &self.account.id)
                    && !items.iter().any(|v| v == &new.id)
                {
                    items.push(json!(new.id));
                }
            };
            if let Some(ids) = meta.preferences.get_mut("balanceExcluded") {
                remember(ids);
            }
            if let Some(places) = meta
                .preferences
                .get_mut("distributionAccounts")
                .and_then(Value::as_object_mut)
            {
                for ids in places.values_mut() {
                    remember(ids);
                }
            }
            draft.created = Some(new.clone());
        } else if name != self.account.name {
            let item = meta
                .fleet
                .accounts
                .iter_mut()
                .find(|a| a.id == new.id)
                .ok_or("Account unavailable.")?;
            draft.renamed = Some((
                item.id.clone(),
                std::mem::replace(&mut item.name, new.name.clone()),
                new.name.clone(),
            ));
        }
        if split || self.color != color {
            let before = color_for(meta, &new.id).cloned();
            let after = json!({"accountId":new.id,"color":color,"chosenAt":at});
            set_color(meta, &new.id, Some(after.clone()));
            draft.color = Some((new.id, before, after));
        }
        Ok(draft)
    }
}

/// A failed asynchronous save rolls back only the fields it still owns.
#[derive(Default, Debug)]
pub struct Change {
    created: Option<Account>,
    renamed: Option<(String, String, String)>,
    reassigned: Vec<(String, String)>,
    color: Option<(String, Option<Value>, Value)>,
    added: Option<Connection>,
    removed: Option<(usize, Connection)>,
    forgotten_default: Option<Provider>,
    label: Option<Box<labels::Removal>>,
}

impl Change {
    pub fn disconnect(meta: &mut Meta, expected: &Connection) -> Result<Self, String> {
        let f = &mut meta.fleet;
        let Some(index) = f.connections.iter().position(|c| c == expected) else {
            return Err("This connection changed.".into());
        };
        let removed = f.connections.remove(index);
        // A remembered new-chat default is a device preference. Forget
        // only the exact connection, never its account, drafts or replies.
        let forgotten_default = f.account(&removed.account_id).and_then(|account| {
            let defaults = meta
                .preferences
                .get_mut("connectionByProvider")?
                .as_object_mut()?;
            let name = account.provider.id();
            if defaults.get(name)?.as_str()? != removed.id {
                return None;
            }
            defaults.remove(name);
            Some(account.provider)
        });
        Ok(Self {
            forgotten_default,
            removed: Some((index, removed)),
            ..Default::default()
        })
    }
    /// Save an unapproved connection first. Its desktop can approve the
    /// login only after persistence has acknowledged this exact identity.
    pub fn connect_terminal(
        meta: &mut Meta,
        env: &str,
        owner: Option<&str>,
        name: &str,
        provider: Provider,
    ) -> Result<(Self, String), String> {
        if !meta.fleet.offers_terminal(env, provider) {
            return Err("This terminal login is unavailable.".into());
        }
        Self::unapproved(meta, env, owner, name, provider)
    }
    /// WSL reuse needs a separate, locally scoped grant even when a native
    /// connection for the same account is already approved on Windows.
    pub fn connect_distribution_terminal(
        meta: &mut Meta,
        host: &str,
        env: &str,
        owner: Option<&str>,
        name: &str,
        provider: Provider,
    ) -> Result<(Self, String), String> {
        if !meta.fleet.offers_distribution_terminal(host, env, provider) {
            return Err("This terminal login is unavailable.".into());
        }
        Self::unapproved(meta, env, owner, name, provider)
    }

    fn unapproved(
        meta: &mut Meta,
        env: &str,
        owner: Option<&str>,
        name: &str,
        provider: Provider,
    ) -> Result<(Self, String), String> {
        let (mut draft, id) = Self::connect(meta, env, owner, name, provider, false)?;
        let row = meta.fleet.connections.last_mut().expect("new connection");
        row.extra.insert("terminalLogin".into(), Value::Bool(true));
        row.extra.insert("sharedContext".into(), json!("none"));
        draft.added = Some(row.clone());
        Ok((draft, id))
    }
    pub fn connect(
        meta: &mut Meta,
        env: &str,
        owner: Option<&str>,
        name: &str,
        provider: Provider,
        existing: bool,
    ) -> Result<(Self, String), String> {
        let f = &mut meta.fleet;
        let environment = f.environment(env).ok_or("Computer unavailable.")?;
        if provider == Provider::Gemini
            && ((!existing && environment.platform != "windows")
                || environment.platform == "wsl" && environment.extra.contains_key("discoveredOn"))
        {
            return Err("Gemini accounts can be added on Windows only.".into());
        }
        let mut draft = Self::default();
        if existing
            && f.connections.iter().any(|c| {
                c.environment_id == env && f.owner(&c.id).is_some_and(|a| a.provider == provider)
            })
        {
            return Err("This agent already has an account here.".into());
        }
        let account = if let Some(id) = owner {
            let a = f
                .account(id)
                .filter(|a| a.provider == provider)
                .ok_or("Choose an account.")?;
            if f.account_connections(id).any(|c| c.environment_id == env) {
                return Err("This account is already connected on this computer.".into());
            }
            a.id.clone()
        } else {
            let name = name.trim();
            if name.is_empty() {
                return Err("Enter an account name.".into());
            }
            let a = Account {
                id: new_id(),
                name: name.into(),
                provider,
                purpose: "personal".into(),
                extra: Fields::new(),
            };
            f.accounts.push(a.clone());
            let id = a.id.clone();
            draft.created = Some(a);
            id
        };
        let c = Connection {
            id: new_id(),
            environment_id: env.into(),
            account_id: account,
            profile: if existing { "existing" } else { "isolated" }.into(),
            extra: Fields::new(),
        };
        f.connections.push(c.clone());
        let id = c.id.clone();
        draft.added = Some(c);
        Ok((draft, id))
    }
    pub fn rollback(self, meta: &mut Meta) {
        if let Some(label) = self.label {
            label.restore(meta);
        }
        if let Some((id, before, after)) = self.color
            && color_for(meta, &id) == Some(&after)
        {
            set_color(meta, &id, before);
        }
        let f = &mut meta.fleet;
        if let Some(c) = self.added {
            f.connections.retain(|v| v != &c);
        }
        if let Some((index, c)) = self.removed
            && f.connection(&c.id).is_none()
            && f.account(&c.account_id).is_some()
            && f.environment(&c.environment_id).is_some()
            && !f.connections.iter().any(|current| {
                current.environment_id == c.environment_id && current.account_id == c.account_id
            })
        {
            if let Some(provider) = self.forgotten_default
                && f.account(&c.account_id)
                    .is_some_and(|a| a.provider == provider)
                && let Some(defaults) = meta
                    .preferences
                    .get_mut("connectionByProvider")
                    .and_then(Value::as_object_mut)
            {
                // A different selection may have been saved in the meantime.
                defaults.entry(provider.id()).or_insert_with(|| json!(c.id));
            }
            f.connections.insert(index.min(f.connections.len()), c);
        }
        if let Some((id, before, after)) = self.renamed
            && let Some(a) = f
                .accounts
                .iter_mut()
                .find(|a| a.id == id && a.name == after)
        {
            a.name = before;
        }
        if let Some(a) = self.created {
            for (id, previous) in self.reassigned {
                if f.account(&previous).is_some()
                    && let Some(c) = f
                        .connections
                        .iter_mut()
                        .find(|c| c.id == id && c.account_id == a.id)
                {
                    c.account_id = previous;
                }
            }
            if f.account_connections(&a.id).next().is_none() && f.account(&a.id) == Some(&a) {
                f.accounts.retain(|v| v != &a);
                let forget = |ids: &mut Value| {
                    if let Some(items) = ids.as_array_mut() {
                        items.retain(|v| v != &a.id);
                    }
                };
                if let Some(ids) = meta.preferences.get_mut("balanceExcluded") {
                    forget(ids);
                }
                if let Some(places) = meta
                    .preferences
                    .get_mut("distributionAccounts")
                    .and_then(Value::as_object_mut)
                {
                    for ids in places.values_mut() {
                        forget(ids);
                    }
                }
                if color_for(meta, &a.id).is_some() {
                    set_color(meta, &a.id, None);
                }
            }
        }
    }
}

pub fn sign_in_update(shown: Option<&Value>, view: &Value) -> bool {
    let Some(id) = view["id"].as_str().filter(|s| !s.is_empty()) else {
        return false;
    };
    if !matches!(
        view["phase"].as_str(),
        Some("waiting" | "connected" | "cancelled" | "failed" | "expired")
    ) {
        return false;
    }
    shown.is_none_or(|s| {
        if s["id"] == id {
            s["phase"] == "waiting" || view["phase"] != "waiting"
        } else {
            s["phase"] != "waiting"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Meta {
        let fleet=serde_json::from_value(json!({
        "computers":[{"id":"here","name":"Desktop"},{"id":"there","name":"Notebook"}],
        "environments":[
          {"id":"win","name":"Windows","computerId":"here","platform":"windows"},
          {"id":"wsl","name":"Distribution","computerId":"here","platform":"wsl","discoveredOn":"win"},
          {"id":"alt","name":"Other","computerId":"there","platform":"linux"}
        ],
        "accounts":[{"id":"shared","provider":"codex","name":"Day","purpose":"personal"}],
        "connections":[
          {"id":"a","environmentId":"win","accountId":"shared","profile":"existing"},
          {"id":"b","environmentId":"wsl","accountId":"shared","profile":"isolated"},
          {"id":"c","environmentId":"alt","accountId":"shared","profile":"isolated"}
        ]
    })).unwrap();
        let mut meta = Meta {
            fleet,
            ..Meta::default()
        };
        meta.preferences["distributionAccounts"] = json!({"wsl":["shared","a"],"other":[]});
        meta.preferences["balanceExcluded"] = json!(["shared"]);
        meta.extra.insert(
            "accountColors".into(),
            json!([{"accountId":"shared","color":"future-pink"}]),
        );
        meta
    }
    #[test]
    fn dangling_account_labels_can_be_reused_edited_or_removed_and_restored() {
        let mut meta = fixture();
        let id = "shared";
        assert!(AccountEdit::unassigned(&meta, id).is_err());
        assert!(
            AccountEdit::new(&meta, "a")
                .unwrap()
                .remove_label(&mut meta)
                .is_err()
        );
        meta.fleet.connections.clear();
        let edit = AccountEdit::unassigned(&meta, id).unwrap();
        edit.apply(&mut meta, "Recovery", "blue", true, "2026-12-14T12:00:00Z")
            .unwrap();
        assert_eq!(meta.fleet.account(id).unwrap().name, "Recovery");
        assert!(edit.remove_label(&mut meta).is_err());
        let edit = AccountEdit::unassigned(&meta, id).unwrap();
        let old = json!(meta);
        let change = edit.remove_label(&mut meta).unwrap();
        assert!(meta.fleet.account(id).is_none());
        assert!(color_for(&meta, id).is_none());
        assert_eq!(
            meta.preferences["distributionAccounts"]["wsl"],
            json!(["a"])
        );
        assert_eq!(meta.preferences["balanceExcluded"], json!([]));
        change.rollback(&mut meta);
        assert_eq!(json!(meta), old);
        let (attempt, _) =
            Change::connect(&mut meta, "win", Some(id), "", Provider::Codex, false).unwrap();
        assert!(edit.remove_label(&mut meta).is_err());
        attempt.rollback(&mut meta);
        let change = edit.remove_label(&mut meta).unwrap();
        meta.preferences["balanceExcluded"] = json!(["another"]);
        change.rollback(&mut meta);
        assert_eq!(meta.preferences["balanceExcluded"], json!(["another"]));
        assert_eq!(meta.fleet.account(id).unwrap().name, "Recovery");
    }

    #[test]
    fn separate_by_default_only_with_disjoint_known_logins_and_detect_stale_links() {
        let mut meta = fixture();
        let edit = AccountEdit::new(&meta, "b").unwrap();
        let mut logins = json!({
            "a":{"auth":"ready","account":"  one@example.invalid "},
            "c":{"auth":"ready","account":"two@example.invalid"}
        });
        assert!(!edit.rename_together(|id| &logins[id]));
        logins["b"] = logins["c"].clone();
        assert!(edit.rename_together(|id| &logins[id]));
        logins["b"]["checkFailed"] = json!(true);
        assert!(!edit.rename_together(|id| &logins[id]));
        logins["c"]["auth"] = json!("unknown");
        assert!(edit.rename_together(|id| &logins[id]));
        logins["c"]["auth"] = json!("login");
        assert!(edit.rename_together(|id| &logins[id]));
        logins["c"] = json!({"auth":"ready","account":"one@example.invalid"});
        assert!(edit.rename_together(|id| &logins[id]));
        meta.fleet.connections[2].profile = "existing".into();
        assert!(edit.apply(&mut meta, "Changed", "gray", true, "").is_err());
        assert_eq!(meta.fleet.account("shared").unwrap().name, "Day");
    }

    #[test]
    fn disconnect_forgets_only_the_selected_default_and_preserves_newer_edits() {
        let mut meta = fixture();
        let prefs = json!({"codex":"a","claude":"other"});
        meta.preferences["connectionByProvider"] = prefs.clone();
        let [desktop, distribution] = [
            meta.fleet.connections[0].clone(),
            meta.fleet.connections[1].clone(),
        ];
        let different = Change::disconnect(&mut meta, &distribution).unwrap();
        assert_eq!(meta.preferences["connectionByProvider"], prefs);
        different.rollback(&mut meta);
        let failed = Change::disconnect(&mut meta, &desktop).unwrap();
        assert_eq!(
            meta.preferences["connectionByProvider"],
            json!({"claude":"other"})
        );
        failed.rollback(&mut meta);
        assert_eq!(meta.preferences["connectionByProvider"], prefs);
        let failed = Change::disconnect(&mut meta, &desktop).unwrap();
        meta.preferences["connectionByProvider"]["codex"] = json!("b");
        failed.rollback(&mut meta);
        assert_eq!(
            meta.preferences["connectionByProvider"],
            json!({"codex":"b","claude":"other"})
        );
    }

    #[test]
    fn a_shared_label_on_another_computer_never_rebinds_a_saved_draft() {
        let mut meta = fixture();
        meta.preferences["connectionByProvider"] = json!({"codex":"a"});
        let desktop = meta.fleet.connections[0].clone();
        let here = crate::Location {
            computer_id: "here".into(),
            environment_id: "win".into(),
            ..Default::default()
        };
        let draft = crate::Scratch {
            computer_id: "here".into(),
            settings: Some(meta.defaults_for(Provider::Codex)),
            location: Some(here.clone()),
            ..Default::default()
        };
        let key = format!("scratch:{}", new_id());
        let mut drafts = crate::Drafts::default();
        assert!(drafts.set(&key, "Unsent".into(), Some(draft.clone()), 1));
        Change::disconnect(&mut meta, &desktop).unwrap();
        // Another remote connection with the same name remains valid,
        // and reconnecting the local label creates a new identity.
        assert_eq!(meta.fleet.owner("c").unwrap().name, "Day");
        let fresh = meta.at_location(&meta.defaults_for(Provider::Codex), &here, |_| true);
        assert!(fresh.connection_id.is_none());
        let (_, replacement) =
            Change::connect(&mut meta, "win", Some("shared"), "", Provider::Codex, false).unwrap();
        assert_ne!(replacement, desktop.id);
        let fresh = meta.at_location(&meta.defaults_for(Provider::Codex), &here, |_| true);
        assert_eq!(fresh.connection_id.as_deref(), Some(replacement.as_str()));
        let restored = crate::Drafts::open(drafts.saved(2), 3).unwrap();
        let pinned = restored.get(&key).unwrap().scratch.as_ref().unwrap();
        assert_eq!(pinned, &draft);
        assert!(
            meta.fleet
                .validate_selection(pinned.settings.as_ref().unwrap(), pinned.location.as_ref())
                .is_err()
        );
    }

    #[test]
    fn disconnect_rollback_never_duplicates_a_reconnected_label() {
        let mut meta = fixture();
        let old = meta.fleet.connections[2].clone();
        let change = Change::disconnect(&mut meta, &old).unwrap();
        let (_, replacement) =
            Change::connect(&mut meta, "alt", Some("shared"), "", Provider::Codex, false).unwrap();
        change.rollback(&mut meta);
        assert_eq!(meta.fleet.connections.len(), 3);
        assert!(meta.fleet.connection("c").is_none());
        assert!(meta.fleet.connection(&replacement).is_some());
    }
    #[test]
    fn a_distro_cannot_choose_a_foreign_redirected_or_ambiguous_lender() {
        let original = fixture().fleet;
        let borrower = original.connection("b").unwrap();
        assert_eq!(original.login_owner(borrower).id, "a");
        let mut changed = original.clone();
        changed.environments[0].computer_id = "there".into();
        assert!(changed.lender(borrower).is_none());
        let mut changed = original.clone();
        changed.environments[0].platform = "linux".into();
        assert!(changed.lender(borrower).is_none());
        let mut changed = original.clone();
        changed.environments[0]
            .extra
            .insert("discoveredOn".into(), json!("alt"));
        assert!(changed.lender(borrower).is_none());
        let mut changed = original.clone();
        let mut duplicate = changed.connections[0].clone();
        duplicate.id = "another".into();
        changed.connections.push(duplicate);
        assert!(changed.lender(borrower).is_none());
        assert_eq!(original.retired_logins(&changed), ["b"]);
    }

    #[test]
    fn name_splits_keep_codex_lending_and_revert_without_losing_other_edits() {
        let mut meta = fixture();
        let edit = AccountEdit::new(&meta, "b").unwrap();
        assert_eq!(edit.here, ["b"]);
        assert_eq!(edit.elsewhere, ["Notebook"]);
        assert_eq!(edit.color, "gray");
        let change = edit
            .apply(&mut meta, "  Night  ", "red", false, "2026-11-20T09:45:09Z")
            .unwrap();
        let id = meta.fleet.owner("a").unwrap().id.clone();
        assert_ne!(id, "shared");
        assert_eq!(
            meta.fleet
                .lender(meta.fleet.connection("b").unwrap())
                .unwrap()
                .id,
            "a"
        );
        assert_eq!(meta.fleet.owner("b").unwrap().name, "Night");
        assert_eq!(meta.fleet.owner("c").unwrap().name, "Day");
        assert_eq!(meta.preferences["balanceExcluded"], json!(["shared", id]));
        assert_eq!(
            meta.preferences["distributionAccounts"]["wsl"],
            json!(["shared", "a", id])
        );
        assert_eq!(color_for(&meta, &id).unwrap()["color"], "red");
        assert_eq!(meta.preferences["distributionAccounts"]["other"], json!([]));
        meta.preferences["distributionAccounts"]["wsl"]
            .as_array_mut()
            .unwrap()
            .push(json!("changed"));
        meta.fleet.accounts[0].name = "Later".into();
        change.rollback(&mut meta);
        assert_eq!(meta.fleet.accounts.len(), 1);
        assert_eq!(meta.fleet.owner("a").unwrap().name, "Later");
        assert_eq!(
            meta.preferences["distributionAccounts"]["wsl"],
            json!(["shared", "a", "changed"])
        );
        assert_eq!(
            meta.extra["accountColors"],
            fixture().extra["accountColors"]
        );
    }
    #[test]
    fn naming_everywhere_retains_unrecognized_color_and_rejects_stale_writes() {
        let mut meta = fixture();
        let edit = AccountEdit::new(&meta, "a").unwrap();
        assert!(edit.apply(&mut meta, " ", "red", true, "").is_err());
        assert!(edit.apply(&mut meta, "Name", "unlisted", true, "").is_err());
        let change = edit.apply(&mut meta, "Work", "gray", true, "").unwrap();
        assert_eq!(meta.fleet.owner("c").unwrap().name, "Work");
        assert_eq!(
            meta.extra["accountColors"],
            fixture().extra["accountColors"]
        );
        assert!(edit.apply(&mut meta, "New", "blue", true, "").is_err());
        meta.fleet.accounts[0].name = "Incoming".to_owned();
        change.rollback(&mut meta);
        assert_eq!(meta.fleet.owner("c").unwrap().name, "Incoming");
    }
    #[test]
    fn different_login_policies_do_not_pair_by_physical_computer() {
        let mut meta = fixture();
        meta.fleet.accounts[0].provider = Provider::Claude;
        assert_eq!(
            AccountEdit::new(&meta, "a").unwrap().elsewhere,
            ["Distribution", "Notebook"]
        );
        AccountEdit::new(&meta, "b")
            .unwrap()
            .apply(&mut meta, "WSL", "brown", false, "2026-01-01T00:00:00Z")
            .unwrap();
        assert_ne!(
            meta.fleet.owner("b").unwrap().id,
            meta.fleet.owner("a").unwrap().id
        );
    }
    #[test]
    fn close_and_reconnect_are_scoped_to_one_profile() {
        let mut meta = fixture();
        let old = meta.fleet.clone();
        assert!(
            Change::connect(&mut meta, "win", Some("shared"), "", Provider::Codex, false).is_err()
        );
        assert!(Change::connect(&mut meta, "wsl", None, "Test", Provider::Gemini, false).is_err());
        assert!(Change::connect(&mut meta, "alt", None, "Test", Provider::Gemini, false).is_err());
        assert!(Change::connect(&mut meta, "win", None, "Test", Provider::Codex, true).is_err());
        let (change, id) =
            Change::connect(&mut meta, "win", None, "Test", Provider::Codex, false).unwrap();
        assert_eq!(meta.fleet.connection(&id).unwrap().profile, "isolated");
        change.rollback(&mut meta);
        assert_eq!(meta.fleet, old);
        let loss = Change::disconnect(&mut meta, &old.connections[2]).unwrap();
        assert_eq!(meta.fleet.connections.len(), 2);
        assert_eq!(meta.fleet.accounts.len(), 1);
        loss.rollback(&mut meta);
        assert_eq!(meta.fleet, old);
    }
    #[test]
    fn login_events_stay_with_their_own_request() {
        let a = json!({"id":"a","phase":"waiting"});
        let b = json!({"id":"b","phase":"waiting"});
        let end = json!({"id":"a","phase":"connected"});
        assert!(sign_in_update(None, &a));
        assert!(sign_in_update(Some(&a), &end));
        assert!(!sign_in_update(Some(&end), &a));
        assert!(sign_in_update(Some(&end), &b));
        assert!(!sign_in_update(Some(&b), &end));
        assert!(!sign_in_update(None, &json!({"phase":"waiting"})));
    }
}
