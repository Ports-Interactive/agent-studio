//! The Manage account transaction edits only the selected connections. Other
//! workspace changes while the dialog is open must survive failed saves.
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use studio_domain::{Connection, Fleet, Provider};

const SOURCE: &str = "sharedContextConnectionId";
const MODE: &str = "sharedContext";
const CONVERTED: &str = "fromTerminalLogin";
const COMPUTER: &str = "computer";
const CHANGED: &str = "Shared context changed elsewhere. Reopen Manage account before saving.";
const UNAVAILABLE: &str =
    "The shared context source changed. Reopen Manage account and choose it again.";

pub fn shared_choice(connection: &Connection) -> &str {
    if let Some(id) = source(connection) {
        id
    } else if connection.extra.get(MODE).and_then(Value::as_str) == Some("none") {
        ""
    } else {
        COMPUTER
    }
}

fn source(connection: &Connection) -> Option<&str> {
    connection
        .extra
        .get(SOURCE)
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

#[derive(Clone, PartialEq, Eq)]
struct Signature {
    account: String,
    environment: String,
    profile: String,
    terminal: bool,
    provider: Option<Provider>,
    choice: String,
}

fn signatures(fleet: &Fleet) -> BTreeMap<String, Signature> {
    fleet
        .connections
        .iter()
        .map(|c| {
            (
                c.id.clone(),
                Signature {
                    account: c.account_id.clone(),
                    environment: c.environment_id.clone(),
                    profile: c.profile.clone(),
                    terminal: c.terminal_login(),
                    provider: fleet.account(&c.account_id).map(|a| a.provider),
                    choice: shared_choice(c).to_owned(),
                },
            )
        })
        .collect()
}

fn available(
    fleet: &Fleet,
    target: &Connection,
    candidate: &Connection,
    provider: Provider,
) -> bool {
    candidate.id != target.id
        && !candidate.terminal_login()
        && !target.terminal_login()
        && candidate.environment_id == target.environment_id
        && source(candidate).is_none()
        && fleet
            .account(&candidate.account_id)
            .is_some_and(|a| a.provider == provider)
}

#[derive(Clone, PartialEq, Eq)]
pub struct SharedRow {
    pub connection_id: String,
    pub environment: String,
    pub existing: bool,
    pub options: Vec<(String, String)>,
    selected: String,
}
impl SharedRow {
    pub fn selected(&self) -> &str {
        &self.selected
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SharedContext {
    pub account: String,
    pub provider: Provider,
    rows: Vec<SharedRow>,
    baseline: BTreeMap<String, Signature>,
}

impl SharedContext {
    /// Supply exactly the IDs edited by Manage account on this computer.
    pub fn new(
        fleet: &Fleet,
        ids: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, String> {
        let mut rows = vec![];
        let mut seen = HashSet::new();
        let mut account = None;
        for id in ids {
            let id = id.as_ref();
            if !seen.insert(id.to_owned()) {
                continue;
            }
            let c = fleet
                .connection(id)
                .ok_or("This connection is unavailable.")?;
            if c.terminal_login() {
                continue;
            }
            let owner = fleet
                .account(&c.account_id)
                .ok_or("This account is unavailable.")?;
            if owner.provider == Provider::Gemini {
                return Err("Shared context is available for Claude and Codex.".into());
            }
            if let Some(prev) = account
                && prev != owner
            {
                return Err("Select one account.".into());
            }
            account = Some(owner);
            let environment = fleet
                .environment(&c.environment_id)
                .ok_or("This environment is unavailable.")?;
            let used = fleet
                .connections
                .iter()
                .any(|other| source(other) == Some(id));
            let mut options = vec![
                (COMPUTER.to_owned(), "This computer’s CLI context".into()),
                (String::new(), "This account only".into()),
            ];
            if !used {
                for candidate in &fleet.connections {
                    if available(fleet, c, candidate, owner.provider)
                        && let Some(other) = fleet.account(&candidate.account_id)
                    {
                        options.push((candidate.id.clone(), other.name.clone()));
                    }
                }
            }
            rows.push(SharedRow {
                connection_id: c.id.clone(),
                environment: environment.name.clone(),
                existing: c.profile == "existing",
                options,
                selected: shared_choice(c).to_owned(),
            });
        }
        let account = account.ok_or("Select an account connection first.")?;
        Ok(Self {
            account: account.name.clone(),
            provider: account.provider,
            rows,
            baseline: signatures(fleet),
        })
    }
    pub fn rows(&self) -> &[SharedRow] {
        &self.rows
    }
    pub fn set(&mut self, id: &str, choice: &str) -> Result<(), String> {
        let row = self
            .rows
            .iter_mut()
            .find(|r| r.connection_id == id)
            .ok_or(CHANGED)?;
        if !row.options.iter().any(|(key, _)| key == choice) {
            return Err(UNAVAILABLE.into());
        }
        row.selected = choice.to_owned();
        Ok(())
    }
    pub fn changed(&self) -> bool {
        self.rows.iter().any(|r| {
            self.baseline
                .get(&r.connection_id)
                .is_some_and(|b| b.choice != r.selected)
        })
    }
    /// Validate the complete source graph before touching any edited record.
    /// Never resolve a remote terminal conversion against a local installation.
    pub fn apply(
        &self,
        fleet: &mut Fleet,
        running: bool,
        local: impl Fn(&str) -> bool,
        installed: impl Fn(&str, Provider) -> bool,
    ) -> Result<Committed, String> {
        if self.baseline != signatures(fleet) {
            return Err(CHANGED.into());
        }
        if running && self.changed() {
            return Err("Wait for the running reply before changing shared context.".into());
        }
        let mut edits = vec![];
        let mut converted = vec![];
        for row in &self.rows {
            let c = fleet.connection(&row.connection_id).ok_or(CHANGED)?;
            let value = row.selected();
            if !row.options.iter().any(|(key, _)| key == value) {
                return Err(UNAVAILABLE.into());
            }
            if !value.is_empty() && value != COMPUTER {
                let candidate = fleet.connection(value).ok_or(UNAVAILABLE)?;
                let also_linked = self.rows.iter().any(|r| {
                    r.connection_id == candidate.id
                        && !r.selected.is_empty()
                        && r.selected != COMPUTER
                });
                if !available(fleet, c, candidate, self.provider)
                    || also_linked
                    || fleet.connections.iter().any(|o| source(o) == Some(&c.id))
                {
                    return Err(UNAVAILABLE.into());
                }
            }
            if value == shared_choice(c) {
                continue;
            }
            let before = Record::read(c);
            let mut after = before.clone();
            after.mode = None;
            after.source = None;
            if value.is_empty() {
                if c.profile == "existing" {
                    if !local(&c.environment_id) {
                        return Err("Separate this login on its own computer.".into());
                    }
                    if !installed(&c.environment_id, self.provider) {
                        return Err(
                            "Install this CLI on the selected computer, then refresh Connections."
                                .into(),
                        );
                    }
                    after.profile = "isolated".into();
                    after.converted = Some(json!(true));
                    converted.push(c.id.clone());
                }
                after.mode = Some(json!("none"));
            } else if value != COMPUTER {
                after.source = Some(json!(value));
            }
            edits.push(Edit {
                provider: self.provider,
                id: c.id.clone(),
                account: c.account_id.clone(),
                environment: c.environment_id.clone(),
                before,
                after,
            });
        }
        for edit in &edits {
            let c = fleet
                .connections
                .iter_mut()
                .find(|c| c.id == edit.id)
                .expect("validated in this transaction");
            edit.after.write(c);
        }
        Ok(Committed { edits, converted })
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Record {
    profile: String,
    mode: Option<Value>,
    source: Option<Value>,
    converted: Option<Value>,
}
impl Record {
    fn read(c: &Connection) -> Self {
        Self {
            profile: c.profile.clone(),
            mode: c.extra.get(MODE).cloned(),
            source: c.extra.get(SOURCE).cloned(),
            converted: c.extra.get(CONVERTED).cloned(),
        }
    }
    fn write(&self, c: &mut Connection) {
        c.profile.clone_from(&self.profile);
        for (key, value) in [
            (MODE, &self.mode),
            (SOURCE, &self.source),
            (CONVERTED, &self.converted),
        ] {
            if let Some(v) = value {
                c.extra.insert(key.into(), v.clone());
            } else {
                c.extra.remove(key);
            }
        }
    }
}
struct Edit {
    provider: Provider,
    id: String,
    account: String,
    environment: String,
    before: Record,
    after: Record,
}

impl Edit {
    fn current(&self, fleet: &Fleet) -> bool {
        fleet
            .owner(&self.id)
            .is_some_and(|a| a.provider == self.provider)
            && fleet.connection(&self.id).is_some_and(|c| {
                c.account_id == self.account
                    && c.environment_id == self.environment
                    && !c.terminal_login()
                    && Record::read(c) == self.after
            })
    }
}

/// Keep until the workspace save succeeds. Only then should the shell update
/// login state and open sign-in on converted.first().
#[must_use = "Keep this receipt until the edited workspace has been saved"]
pub struct Committed {
    edits: Vec<Edit>,
    pub converted: Vec<String>,
}
impl Committed {
    /// A change between isolated and account-supplied context only changes
    /// instructions. Entering or leaving the computer source also changes
    /// provider directory links. Prove that transition safe before saving.
    pub fn preflights(&self, fleet: &Fleet) -> Vec<Value> {
        fn linked(r: &Record) -> bool {
            r.profile == "isolated"
                && r.source.as_ref().is_none_or(Value::is_null)
                && r.mode.as_ref().and_then(Value::as_str) != Some("none")
        }
        self.edits
            .iter()
            .filter(|e| {
                matches!(e.provider, Provider::Codex | Provider::Claude)
                    && e.before.profile == "isolated"
                    && linked(&e.before) != linked(&e.after)
                    && (e.provider == Provider::Claude
                        || !fleet
                            .environment(&e.environment)
                            .is_some_and(|env| env.platform == "wsl"))
            })
            .map(|e| {
                json!({
                    "connectionId":e.id,"accountId":e.account,"provider":e.provider,
                    "attach":linked(&e.after)
                })
            })
            .collect()
    }
    pub fn changed(&self) -> bool {
        !self.edits.is_empty()
    }
    /// A completed save must not start a sign-in on a replacement account.
    pub fn current(&self, fleet: &Fleet) -> Vec<String> {
        self.edits
            .iter()
            .filter(|edit| edit.current(fleet))
            .map(|edit| edit.id.clone())
            .collect()
    }
    /// Returns how many edits were still ours to undo.
    pub fn rollback(self, fleet: &mut Fleet) -> usize {
        let mut reverted = 0;
        for edit in self.edits {
            if edit.current(fleet)
                && let Some(c) = fleet.connections.iter_mut().find(|c| c.id == edit.id)
            {
                edit.before.write(c);
                reverted += 1;
            }
        }
        reverted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Fleet {
        serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Desktop"}],
            "environments":[{"id":"win","computerId":"pc","name":"Windows","platform":"windows"},{"id":"lin","computerId":"pc","name":"Ubuntu","platform":"wsl"}],
            "accounts":[
                {"id":"a","provider":"claude","name":"Home","purpose":"personal"},
                {"id":"b","provider":"claude","name":"Work","purpose":"personal"},
                {"id":"c","provider":"codex","name":"Work","purpose":"personal"},
                {"id":"d","provider":"gemini","name":"Home","purpose":"personal"}],
            "connections":[
                {"id":"one","accountId":"a","environmentId":"win","profile":"existing"},
                {"id":"two","accountId":"a","environmentId":"lin","profile":"existing"},
                {"id":"three","accountId":"b","environmentId":"win","profile":"isolated"},
                {"id":"four","accountId":"c","environmentId":"win","profile":"isolated"},
                {"id":"five","accountId":"d","environmentId":"win","profile":"existing"}]
        })).unwrap()
    }
    #[test]
    fn only_real_profile_links_need_preflight_and_choosing_an_account_detaches_them() {
        let mut f = fixture();
        f.connections[0].profile = "isolated".into();
        let change = |fleet: &mut Fleet, choice: &str| {
            let mut c = SharedContext::new(fleet, ["one"]).unwrap();
            c.set("one", choice).unwrap();
            c.apply(fleet, false, |_| true, |_, _| true)
                .unwrap()
                .preflights(fleet)
        };
        let check = |attach: bool| {
            vec![json!({"connectionId":"one","accountId":"a","provider":"claude","attach":attach})]
        };
        assert_eq!(change(&mut f, "three"), check(false));
        assert!(change(&mut f, "").is_empty());
        assert_eq!(change(&mut f, "computer"), check(true));
        assert_eq!(change(&mut f, ""), check(false));
        assert!(change(&mut f, "three").is_empty());
    }
    #[test]
    fn a_local_terminal_permission_is_not_a_shared_source() {
        let mut fleet = fixture();
        let mut pending = SharedContext::new(&fleet, ["three"]).unwrap();
        pending.set("three", "one").unwrap();
        fleet.connections[0]
            .extra
            .insert("terminalLogin".into(), json!(true));
        assert!(
            pending
                .apply(&mut fleet, false, |_| true, |_, _| true)
                .is_err()
        );
        assert!(SharedContext::new(&fleet, ["one"]).is_err());
        assert!(
            SharedContext::new(&fleet, ["three"])
                .unwrap()
                .set("three", "one")
                .is_err()
        );
        assert_eq!(
            SharedContext::new(&fleet, ["one", "two"])
                .unwrap()
                .rows()
                .len(),
            1
        );
    }

    #[test]
    fn sources_require_same_agent_location_no_chains_or_foreign_accounts() {
        let mut fleet = fixture();
        assert!(SharedContext::new(&fleet, ["five"]).is_err());
        assert!(SharedContext::new(&fleet, ["one", "three"]).is_err());
        let mut set = SharedContext::new(&fleet, ["one", "two"]).unwrap();
        assert_eq!(set.rows()[0].selected(), COMPUTER);
        assert_eq!(set.rows()[0].options.len(), 3);
        for source in ["one", "two", "four", "five", "absent"] {
            assert!(set.set("one", source).is_err())
        }
        set.set("one", "three").unwrap();
        assert!(set.apply(&mut fleet, true, |_| true, |_, _| true).is_err());
        let applied = set.apply(&mut fleet, false, |_| true, |_, _| true).unwrap();
        assert_eq!(shared_choice(&fleet.connections[0]), "three");
        assert!(
            SharedContext::new(&fleet, ["three"])
                .unwrap()
                .set("three", "one")
                .is_err()
        );
        fleet.connections[0]
            .extra
            .insert("unrelated".into(), json!(42));
        assert_eq!(applied.rollback(&mut fleet), 1);
        assert_eq!(fleet.connections[0].extra["unrelated"], 42);
        assert_eq!(shared_choice(&fleet.connections[0]), COMPUTER);
    }
    #[test]
    fn converting_terminal_logins_is_atomic_and_opens_only_after_durable_save() {
        let mut fleet = fixture();
        let original = fleet.clone();
        let mut set = SharedContext::new(&fleet, ["one", "two"]).unwrap();
        set.set("one", "").unwrap();
        set.set("two", "").unwrap();
        assert!(
            set.apply(&mut fleet, false, |id| id == "win", |_, _| true)
                .is_err()
        );
        assert!(
            set.apply(&mut fleet, false, |_| true, |id, _| id == "win")
                .is_err()
        );
        assert_eq!(fleet, original);
        let edits = set.apply(&mut fleet, false, |_| true, |_, _| true).unwrap();
        assert_eq!(edits.converted, vec!["one", "two"]);
        assert_eq!(shared_choice(&fleet.connections[0]), "");
        assert_eq!(fleet.connections[0].extra[CONVERTED], true);
        assert_eq!(fleet.connections[0].profile, "isolated");
        assert_eq!(edits.rollback(&mut fleet), 2);
        assert_eq!(fleet, original);
    }
    #[test]
    fn do_not_act_on_a_later_provider_or_a_terminal_grant() {
        for grant in [false, true] {
            let mut fleet = fixture();
            let mut set = SharedContext::new(&fleet, ["three"]).unwrap();
            set.set("three", "").unwrap();
            let changes = set.apply(&mut fleet, false, |_| true, |_, _| true).unwrap();
            assert_eq!(changes.current(&fleet), ["three"]);
            if grant {
                fleet.connections[2]
                    .extra
                    .insert("terminalLogin".into(), json!(true));
            } else {
                fleet.accounts[1].provider = Provider::Codex;
            }
            assert!(changes.current(&fleet).is_empty());
            assert_eq!(changes.rollback(&mut fleet), 0);
            assert_eq!(shared_choice(&fleet.connections[2]), "");
        }
    }
    #[test]
    fn reject_stale_dialog_and_never_undo_a_later_source_choice() {
        let mut fleet = fixture();
        let mut set = SharedContext::new(&fleet, ["three"]).unwrap();
        set.set("three", "one").unwrap();
        let edit = set.apply(&mut fleet, false, |_| true, |_, _| true).unwrap();
        assert!(set.apply(&mut fleet, false, |_| true, |_, _| true).is_err());
        let mut changed = SharedContext::new(&fleet, ["three"]).unwrap();
        changed.set("three", "").unwrap();
        let _committed = changed
            .apply(&mut fleet, false, |_| true, |_, _| true)
            .unwrap();
        assert_eq!(edit.rollback(&mut fleet), 0);
        assert_eq!(shared_choice(&fleet.connections[2]), "");
    }
}
