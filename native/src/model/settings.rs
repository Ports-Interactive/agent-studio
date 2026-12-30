//! What the workspace holds beside its chats (`workspaceSchema` in src/lib/domain.ts): the user's
//! computers and accounts, what they chose for their chats, and this device's own choices. It is
//! kept as it is saved, so what a later release adds stays, and read into what the screens show.
use super::{
    message::{Location, Mention, Provider, SkillReference},
    read::{each, maybe},
};
use gpui_kit::SharedString;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};

/// The workspace without its chats.
#[derive(Clone, Debug, Default)]
pub struct Index {
    raw: Map<String, Value>,
    read: Settings,
    /// Another one each time any of it changes.
    number: u64,
}

/// What a screen reads of it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub fleet: Fleet,
    #[serde(default)]
    pub preferences: Preferences,
    #[serde(default, deserialize_with = "each")]
    pub input_templates: Vec<InputTemplate>,
    /// Added to the prompt of every Claude chat; none is the app's own text.
    #[serde(default)]
    pub claude_instructions: Option<SharedString>,
    #[serde(default)]
    pub codex_instructions: Option<SharedString>,
    #[serde(default)]
    pub auto_compact_defaults: AutoCompactDefaults,
    #[serde(default, deserialize_with = "each")]
    pub app_sessions: Vec<AppSession>,
    #[serde(default, deserialize_with = "each")]
    pub folder_icons: Vec<FolderIcon>,
    #[serde(default, deserialize_with = "each")]
    pub account_colors: Vec<AccountColor>,
    #[serde(default, deserialize_with = "each")]
    pub snoozes: Vec<Snooze>,
    #[serde(default, deserialize_with = "each")]
    pub pins: Vec<Pin>,
    #[serde(default)]
    pub sidebar_order: SidebarOrder,
    #[serde(default, deserialize_with = "each")]
    pub comparisons: Vec<Comparison>,
    #[serde(default, deserialize_with = "each")]
    pub queued_messages: Vec<QueuedMessage>,
}

impl std::ops::Deref for Index {
    type Target = Settings;

    fn deref(&self) -> &Settings {
        &self.read
    }
}

impl Index {
    pub fn new(raw: Map<String, Value>) -> Self {
        let mut index = Self {
            raw,
            read: Settings::default(),
            number: 0,
        };
        index.reread();
        index
    }

    /// A number that stands for all of it as it is, for what is kept as it was drawn from it while
    /// the chats beside it change (`ui::sliding_but_for`).
    pub fn number(&self) -> u64 {
        self.number
    }

    fn reread(&mut self) {
        static NUMBERS: AtomicU64 = AtomicU64::new(1);
        self.number = NUMBERS.fetch_add(1, Ordering::Relaxed);
        // Each setting alone, so one this version cannot read leaves the others.
        fn field<T: DeserializeOwned + Default>(raw: &Map<String, Value>, name: &str) -> T {
            let value = raw.get(name).cloned();
            value.and_then(super::read::value).unwrap_or_default()
        }
        fn list<T: DeserializeOwned>(raw: &Map<String, Value>, name: &str) -> Vec<T> {
            let items = raw.get(name).and_then(Value::as_array);
            let items = items.into_iter().flatten().cloned();
            items.filter_map(super::read::value).collect()
        }
        let raw = &self.raw;
        self.read = Settings {
            fleet: field(raw, "fleet"),
            preferences: field(raw, "preferences"),
            input_templates: list(raw, "inputTemplates"),
            claude_instructions: field(raw, "claudeInstructions"),
            codex_instructions: field(raw, "codexInstructions"),
            auto_compact_defaults: field(raw, "autoCompactDefaults"),
            app_sessions: list(raw, "appSessions"),
            folder_icons: list(raw, "folderIcons"),
            account_colors: list(raw, "accountColors"),
            snoozes: list(raw, "snoozes"),
            pins: list(raw, "pins"),
            sidebar_order: field(raw, "sidebarOrder"),
            comparisons: list(raw, "comparisons"),
            queued_messages: list(raw, "queuedMessages"),
        };
    }

    /// As it is saved.
    pub fn raw(&self) -> &Map<String, Value> {
        &self.raw
    }

    /// Changes it as it is saved. Answers whether that changed anything.
    pub fn change(&mut self, change: impl FnOnce(&mut Map<String, Value>)) -> bool {
        let before = self.raw.clone();
        change(&mut self.raw);
        let changed = before != self.raw;
        if changed {
            self.reread();
        }
        changed
    }
}

/// The items of the list `name` of the workspace's settings, to change in place.
pub fn list_of<'a>(raw: &'a mut Map<String, Value>, name: &str) -> &'a mut Vec<Value> {
    let list = raw.entry(name).or_insert_with(|| Value::Array(Vec::new()));
    if !list.is_array() {
        *list = Value::Array(Vec::new());
    }
    match list {
        Value::Array(items) => items,
        _ => unreachable!("it was made a list"),
    }
}

/// The object `name` of the workspace's settings, to change in place.
pub fn object_of<'a>(raw: &'a mut Map<String, Value>, name: &str) -> &'a mut Map<String, Value> {
    let object = raw.entry(name).or_insert_with(|| Value::Object(Map::new()));
    if !object.is_object() {
        *object = Value::Object(Map::new());
    }
    match object {
        Value::Object(fields) => fields,
        _ => unreachable!("it was made an object"),
    }
}

/// The user's computers, what each can run on, and their accounts there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fleet {
    #[serde(default, deserialize_with = "each")]
    pub computers: Vec<Computer>,
    #[serde(default, deserialize_with = "each")]
    pub environments: Vec<Environment>,
    #[serde(default, deserialize_with = "each")]
    pub accounts: Vec<Account>,
    #[serde(default, deserialize_with = "each")]
    pub connections: Vec<Connection>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub id: SharedString,
    pub name: SharedString,
}

/// Where a CLI runs: a computer's own system, or a WSL distribution on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub id: SharedString,
    pub computer_id: SharedString,
    pub name: SharedString,
    /// `windows`, `macos`, `linux`, `wsl` or `preview`.
    pub platform: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distribution: Option<SharedString>,
    /// The Windows installation that runs this distribution's CLIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discovered_on: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: SharedString,
    pub name: SharedString,
    pub provider: Provider,
    /// `personal` or `work`.
    pub purpose: SharedString,
}

/// An account on one of the user's environments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: SharedString,
    pub environment_id: SharedString,
    pub account_id: SharedString,
    /// `existing` for the CLI's own login there, or `isolated`.
    pub profile: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context_connection_id: Option<SharedString>,
    /// `computer` or `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_terminal_login: Option<bool>,
}

/// A computer as the pickers and the sidebar name one: a WSL distribution stands as its own.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputerView {
    pub id: SharedString,
    pub computer_id: SharedString,
    pub name: SharedString,
    pub environments: Vec<Environment>,
    pub wsl: bool,
    /// The computer a distribution runs on.
    pub host_name: SharedString,
}

impl Environment {
    /// The computer it shows as (`computerViewId`).
    pub fn view_id(&self) -> &SharedString {
        if self.platform == "wsl" && self.discovered_on.is_some() {
            &self.id
        } else {
            &self.computer_id
        }
    }
}

impl Fleet {
    pub fn computer(&self, id: &str) -> Option<&Computer> {
        self.computers.iter().find(|computer| computer.id == id)
    }

    pub fn environment(&self, id: &str) -> Option<&Environment> {
        self.environments.iter().find(|place| place.id == id)
    }

    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|account| account.id == id)
    }

    pub fn connection(&self, id: &str) -> Option<&Connection> {
        self.connections
            .iter()
            .find(|connection| connection.id == id)
    }

    /// The account a connection is of.
    pub fn account_of(&self, connection: &str) -> Option<&Account> {
        self.account(&self.connection(connection)?.account_id)
    }

    /// The installation that runs the CLIs of an environment (`executionHost`).
    pub fn execution_host<'a>(&'a self, environment: &'a str) -> &'a str {
        let known = self.environment(environment);
        known
            .and_then(|known| known.discovered_on.as_deref())
            .unwrap_or(environment)
    }

    /// Each computer as the pickers name it (`computerViews`).
    pub fn computer_views(&self) -> Vec<ComputerView> {
        let mut views = Vec::new();
        for computer in &self.computers {
            let own = |place: &&Environment| place.computer_id == computer.id;
            let places = self.environments.iter().filter(own);
            let (native, apart): (Vec<_>, Vec<_>) = places
                .cloned()
                .partition(|place| *place.view_id() == computer.id);
            if !native.is_empty() || apart.is_empty() {
                views.push(ComputerView {
                    id: computer.id.clone(),
                    computer_id: computer.id.clone(),
                    name: computer.name.clone(),
                    environments: native,
                    wsl: false,
                    host_name: SharedString::default(),
                });
            }
            views.extend(apart.into_iter().map(|place| ComputerView {
                id: place.id.clone(),
                computer_id: computer.id.clone(),
                name: place.name.clone(),
                environments: vec![place],
                wsl: true,
                host_name: computer.name.clone(),
            }));
        }
        views
    }

    /// Where a connection's replies run, in words (`connectionLabel`).
    pub fn connection_label(&self, id: &str) -> String {
        let Some(connection) = self.connection(id) else {
            return "This environment · CLI login".into();
        };
        let environment = self.environment(&connection.environment_id);
        let computer = environment.and_then(|place| self.computer(&place.computer_id));
        let account = self.account(&connection.account_id);
        format!(
            "{} · {} / {}",
            account.map_or("Removed account", |account| &account.name),
            computer.map_or("Computer", |computer| &computer.name),
            environment.map_or("Environment", |place| &place.name),
        )
    }

    /// The connection whose Codex login a separate profile in WSL borrows (`lendingConnection`).
    pub fn lending(&self, connection: &Connection) -> Option<&Connection> {
        let host = self
            .environment(&connection.environment_id)?
            .discovered_on
            .as_ref()?;
        let account = self.account(&connection.account_id)?;
        if connection.profile != "isolated" || account.provider != Provider::Codex {
            return None;
        }
        self.connections.iter().find(|lending| {
            lending.account_id == connection.account_id && lending.environment_id == *host
        })
    }
}

/// What this device remembers for new chats, and its own choices.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub recent_locations: Vec<Location>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub connection_by_provider: BTreeMap<String, SharedString>,
    /// The account new chats of an agent start on, whichever was used last.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub start_by_provider: BTreeMap<String, SharedString>,
    #[serde(default)]
    pub last_provider: Provider,
    #[serde(default)]
    pub model_by_provider: BTreeMap<String, SharedString>,
    #[serde(default)]
    pub reasoning_by_provider: BTreeMap<String, BTreeMap<String, SharedString>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub distribution_accounts: BTreeMap<String, Vec<SharedString>>,
    /// New chats start on the account that has used the least.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_accounts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_excluded_connections: Option<Vec<SharedString>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_excluded: Option<Vec<SharedString>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_compact_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_folders: Option<Vec<SharedString>>,
    /// The branch last chosen for a new chat in each folder, by `Location::key`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub branch_by_folder: BTreeMap<String, LastBranch>,
}

impl Preferences {
    /// The account new chats of `provider` start on: the one named for them, else the one used last.
    pub fn starts_on(&self, provider: Provider) -> Option<&SharedString> {
        let named = self.start_by_provider.get(provider.id());
        named.or_else(|| self.connection_by_provider.get(provider.id()))
    }

    /// The branch last chosen for a new chat in the folder `at`, which another there begins with.
    pub fn last_branch(&self, at: &Location) -> Option<LastBranch> {
        self.branch_by_folder.get(&at.key()).cloned()
    }
}

/// The branch last chosen for a new chat in a folder, which the next ones there start from, in a
/// worktree or not (requested 2026-12-26: "Save/keep the latest branch I selected when creating a new
/// chat/session" and "I would like to change the branch even with worktree off").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastBranch {
    pub branch: SharedString,
    /// What the folder was on then. A chat without a worktree puts the folder on the branch while it is
    /// still there; without this it has been on the branch since, and goes on from where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputTemplate {
    pub id: SharedString,
    pub name: SharedString,
    pub body: SharedString,
}

/// The size new chats of each agent compact at by themselves; none is the CLI's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoCompactDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<u64>,
}

/// A start of the desktop app, which History groups chats by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSession {
    pub id: SharedString,
    pub environment_id: SharedString,
    pub started_at: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderIcon {
    pub environment_id: SharedString,
    pub path: SharedString,
    pub icon: SharedString,
    #[serde(default)]
    pub chosen_at: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountColor {
    pub account_id: SharedString,
    pub color: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_at: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snooze {
    pub conversation_id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message_id: Option<SharedString>,
    pub at: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub conversation_id: SharedString,
    pub at: SharedString,
}

/// The order the reader gave the sidebar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarOrder {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chats: Vec<Rank>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<Rank>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Rank>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub computers: Vec<Rank>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rank {
    pub id: SharedString,
    pub rank: SharedString,
    pub at: SharedString,
}

/// A task sent as several runs side by side, each a chat of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub id: SharedString,
    pub created_at: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// `worktree` or `standalone`.
    pub isolation: SharedString,
    pub runs: Vec<ComparisonRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one_at_a_time: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<SharedString>,
    pub at: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonRun {
    pub conversation_id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<SharedString>,
}

/// A message that waits for its chat's running reply, which the computer that runs it sends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedMessage {
    pub id: SharedString,
    pub conversation_id: SharedString,
    pub text: SharedString,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub images: Vec<super::message::Image>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub skills: Vec<SkillReference>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub mentions: Vec<Mention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mention_connection_id: Option<SharedString>,
    /// The sub-agent it is about, on whose page it was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<super::About>,
    pub from: SharedString,
    pub at: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<bool>,
}

/// The app on this computer, as the core names it (`Installation`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    pub id: SharedString,
    pub computer_id: SharedString,
    pub name: SharedString,
    pub platform: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distribution: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<bool>,
}

/// The git worktree a chat works in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<SharedString>,
    pub folder: SharedString,
    pub branch: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<SharedString>,
}

/// The chat whose agent started another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartedBy {
    pub chat_id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<SharedString>,
    /// It stands among the user's chats as one of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<bool>,
}

/// A chat's fields beside its messages.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Head {
    #[serde(default)]
    pub id: SharedString,
    #[serde(default)]
    pub title: SharedString,
    /// `pending`, `generated` or `fallback`.
    #[serde(default)]
    pub title_status: Option<SharedString>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub settings: super::message::ChatSettings,
    #[serde(default, deserialize_with = "maybe")]
    pub location: Option<Location>,
    #[serde(default, deserialize_with = "maybe")]
    pub worktree: Option<Worktree>,
    #[serde(default, deserialize_with = "maybe")]
    pub started_by: Option<StartedBy>,
    #[serde(default)]
    pub forked: bool,
    #[serde(default)]
    pub forked_from: Vec<SharedString>,
    #[serde(default)]
    pub created_at: SharedString,
    #[serde(default)]
    pub updated_at: SharedString,
    #[serde(default)]
    pub history_revision: Option<u64>,
    /// The messages a rewind took out, which it can put back.
    #[serde(default, deserialize_with = "maybe")]
    pub rewind: Option<Rewind>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rewind {
    #[serde(default, deserialize_with = "each")]
    pub removed: Vec<super::message::Message>,
    #[serde(default)]
    pub created_at: SharedString,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn index(value: Value) -> Index {
        Index::new(value.as_object().unwrap().clone())
    }

    #[test]
    fn a_distribution_shows_as_a_computer_of_its_own() {
        let fleet: Fleet = serde_json::from_value(json!({
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "vps", "name": "VPS" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "wsl", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl",
                    "distribution": "Ubuntu", "discoveredOn": "win" },
                { "id": "lin", "computerId": "vps", "name": "Linux", "platform": "linux" },
            ],
            "accounts": [{ "id": "a", "name": "Work", "provider": "codex", "purpose": "work" }],
            "connections": [
                { "id": "c1", "environmentId": "win", "accountId": "a", "profile": "existing" },
                { "id": "c2", "environmentId": "wsl", "accountId": "a", "profile": "isolated" },
            ],
        }))
        .unwrap();
        let views = fleet.computer_views();
        let names: Vec<_> = views.iter().map(|view| view.name.as_ref()).collect();
        assert_eq!(names, ["Desktop", "WSL · Ubuntu", "VPS"]);
        assert_eq!(views[1].host_name, "Desktop");
        assert_eq!(fleet.execution_host("wsl"), "win");
        assert_eq!(fleet.execution_host("lin"), "lin");
        assert_eq!(fleet.connection_label("c1"), "Work · Desktop / Windows");
        assert_eq!(
            fleet.connection_label("gone"),
            "This environment · CLI login"
        );
        let borrowing = fleet.connection("c2").unwrap();
        assert_eq!(fleet.lending(borrowing).unwrap().id, "c1");
        assert!(fleet.lending(fleet.connection("c1").unwrap()).is_none());
    }

    #[test]
    fn what_a_later_release_adds_stays_as_it_is_saved() {
        let mut index = index(json!({
            "version": 3,
            "fleet": { "computers": [{ "id": "pc", "name": "Desktop", "later": 1 }] },
            "pins": [{ "conversationId": "a", "at": "2026-12-22T00:00:00.000Z" }, { "later": true }],
            "preferences": { "lastProvider": "claude", "modelByProvider": { "claude": "opus" } },
            "later": { "kept": true },
        }));
        assert_eq!(index.pins.len(), 1);
        assert_eq!(index.preferences.last_provider, Provider::Claude);
        assert_eq!(index.preferences.model_by_provider["claude"], "opus");
        assert!(!index.change(|_| ()));
        assert!(index.change(|raw| {
            list_of(raw, "pins").retain(|pin| pin["conversationId"] != "a");
        }));
        assert!(index.pins.is_empty());
        assert_eq!(index.raw()["pins"], json!([{ "later": true }]));
        assert_eq!(index.raw()["fleet"]["computers"][0]["later"], 1);
        assert_eq!(index.raw()["later"], json!({ "kept": true }));
    }
}
