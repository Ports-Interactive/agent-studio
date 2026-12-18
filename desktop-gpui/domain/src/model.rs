use crate::{iso, new_id};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, sync::Arc};

pub type Fields = Map<String, Value>;

/// Additional records stay in their original wire form. Version 3 is additive and a
/// change to a chat title must not silently remove a message field from a newer host.
pub trait Properties {
    fn fields(&self) -> &Fields;
    fn get(&self, key: &str) -> &Value {
        self.fields().get(key).unwrap_or(&Value::Null)
    }
    fn string(&self, key: &str) -> &str {
        self.get(key).as_str().unwrap_or_default()
    }
    fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or_default()
    }
    fn list(&self, key: &str) -> &[Value] {
        self.get(key).as_array().map_or(&[], Vec::as_slice)
    }
}

macro_rules! properties {
    ($($ty:ty),*) => {$(
        impl Properties for $ty { fn fields(&self)->&Fields { &self.extra } }
    )*};
}
properties!(
    Settings,
    Location,
    Message,
    Chat,
    Meta,
    Queued,
    Connection,
    Account,
    Environment
);

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Codex,
    Claude,
    Gemini,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::Codex, Self::Claude, Self::Gemini];
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub provider: Provider,
    pub model: String,
    pub reasoning: String,
    pub instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(flatten)]
    pub extra: Fields,
}
impl Settings {
    pub fn toggle(&mut self, key: &str) {
        if self.flag(key) {
            self.extra.remove(key);
        } else {
            self.extra.insert(key.into(), Value::Bool(true));
        }
    }
    pub fn for_provider(preferences: &Value, provider: Provider) -> Self {
        let p = provider.id();
        let model = preferences["modelByProvider"][p]
            .as_str()
            .unwrap_or_default();
        let fallback = if provider == Provider::Gemini && !model.is_empty() {
            "medium"
        } else {
            ""
        };
        Self {
            provider,
            model: model.into(),
            reasoning: preferences["reasoningByProvider"][p][model]
                .as_str()
                .unwrap_or(fallback)
                .into(),
            connection_id: preferences["connectionByProvider"][p]
                .as_str()
                .map(str::to_owned),
            ..Self::default()
        }
    }
    pub fn remember(&self, preferences: &mut Value, account: bool) {
        let p = self.provider.id();
        preferences["modelByProvider"][p] = json!(self.model);
        preferences["reasoningByProvider"][p][&self.model] = json!(self.reasoning);
        if account {
            preferences["lastProvider"] = json!(p);
            if let Some(id) = &self.connection_id {
                preferences["connectionByProvider"][p] = json!(id);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub computer_id: String,
    pub environment_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_environment_id: Option<String>,
    pub path: String,
    #[serde(flatten)]
    pub extra: Fields,
}
impl Location {
    pub fn target(&self) -> &str {
        self.execution_environment_id
            .as_deref()
            .unwrap_or(&self.environment_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Computer {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub extra: Fields,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub computer_id: String,
    pub platform: String,
    #[serde(flatten)]
    pub extra: Fields,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub provider: Provider,
    pub purpose: String,
    #[serde(flatten)]
    pub extra: Fields,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    pub environment_id: String,
    pub account_id: String,
    pub profile: String,
    #[serde(flatten)]
    pub extra: Fields,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Fleet {
    pub computers: Vec<Computer>,
    pub environments: Vec<Environment>,
    pub accounts: Vec<Account>,
    pub connections: Vec<Connection>,
    #[serde(flatten)]
    pub extra: Fields,
}
impl Fleet {
    pub fn connection(&self, id: &str) -> Option<&Connection> {
        self.connections.iter().find(|item| item.id == id)
    }
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|item| item.id == id)
    }
    pub fn owner(&self, connection_id: &str) -> Option<&Account> {
        self.account(&self.connection(connection_id)?.account_id)
    }
    pub fn environment(&self, id: &str) -> Option<&Environment> {
        self.environments.iter().find(|item| item.id == id)
    }
    pub fn validate_selection(
        &self,
        settings: &Settings,
        location: Option<&Location>,
    ) -> Result<&Connection, String> {
        let selected = settings
            .connection_id
            .as_deref()
            .and_then(|id| self.connection(id))
            .ok_or("Choose an account in Connections.")?;
        let Some(account) = self.account(&selected.account_id) else {
            return Err("Account unavailable.".into());
        };
        if account.provider != settings.provider {
            return Err("Choose an account for this agent.".into());
        }
        if !self
            .environments
            .iter()
            .any(|e| e.id == selected.environment_id)
        {
            return Err("Computer unavailable.".into());
        }
        if let Some(loc) = location {
            let env = self
                .environment(&loc.environment_id)
                .ok_or("Folder unavailable.")?;
            let execution = self
                .environment(loc.target())
                .ok_or("Computer unavailable.")?;
            if env.computer_id != loc.computer_id
                || execution.computer_id != loc.computer_id
                || (env.id != execution.id
                    && !(execution.platform == "windows"
                        && env.platform == "wsl"
                        && env.string("discoveredOn") == execution.id))
                || selected.environment_id != execution.id
            {
                return Err("Choose an account on this computer.".into());
            }
        }
        Ok(selected)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Running,
    Complete,
    Error,
    Cancelled,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Revision {
    pub id: String,
    pub revision: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    Markdown {
        text: String,
        #[serde(flatten)]
        extra: Fields,
    },
    Activity {
        text: String,
        #[serde(
            default,
            deserialize_with = "read_tool",
            skip_serializing_if = "Option::is_none"
        )]
        tool: Option<Arc<Value>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        progress: Option<Revision>,
        #[serde(skip_serializing_if = "Option::is_none")]
        order: Option<u64>,
        #[serde(flatten)]
        extra: Fields,
    },
    Reasoning {
        id: String,
        revision: u64,
        text: String,
        #[serde(flatten)]
        extra: Fields,
    },
}
pub(crate) fn normalize_tool(tool: &mut Value) -> bool {
    let Some(obj) = tool.as_object_mut() else {
        return false;
    };
    for key in ["facts", "sources", "agents"] {
        if !obj
            .entry(key)
            .or_insert_with(|| Value::Array(vec![]))
            .is_array()
        {
            return false;
        }
    }
    true
}
fn read_tool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Arc<Value>>, D::Error> {
    let mut tool = Value::deserialize(d)?;
    if !normalize_tool(&mut tool) {
        return Err(serde::de::Error::custom("Invalid tool record."));
    }
    Ok(Some(Arc::new(tool)))
}
impl Block {
    pub fn markdown(text: String) -> Self {
        Self::Markdown {
            text,
            extra: Fields::new(),
        }
    }
    pub fn text(&self) -> &str {
        match self {
            Self::Markdown { text, .. }
            | Self::Activity { text, .. }
            | Self::Reasoning { text, .. } => text,
        }
    }
    pub fn tool(&self) -> Option<&Value> {
        if let Self::Activity { tool, .. } = self {
            tool.as_deref()
        } else {
            None
        }
    }
    pub fn progress_id(&self) -> Option<&str> {
        if let Self::Activity {
            progress: Some(progress),
            ..
        } = self
        {
            Some(&progress.id)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub blocks: Vec<Arc<Block>>,
    pub status: Status,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(flatten)]
    pub extra: Fields,
}
impl Message {
    pub fn user(text: String, at: u64) -> Self {
        Self {
            id: new_id(),
            role: Role::User,
            blocks: vec![Arc::new(Block::markdown(text))],
            status: Status::Complete,
            created_at: iso(at),
            settings: None,
            run_id: None,
            extra: Fields::new(),
        }
    }
    pub fn reply(settings: Settings, at: u64) -> Self {
        Self {
            id: new_id(),
            role: Role::Assistant,
            blocks: vec![],
            status: Status::Running,
            created_at: iso(at),
            settings: Some(settings),
            run_id: Some(new_id()),
            extra: Fields::new(),
        }
    }
    pub fn text(&self) -> String {
        self.blocks
            .iter()
            .filter_map(|b| {
                if let Block::Markdown { text, .. } = b.as_ref() {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
    pub fn running(&self) -> bool {
        self.role == Role::Assistant && self.status == Status::Running
    }
    pub fn finish(&mut self, status: Status, error: Option<&str>, duration: Option<u64>) {
        self.status = status;
        self.extra.remove("resting");
        self.extra.remove("backgroundWait");
        if let Some(error) = error {
            self.extra.insert("error".into(), json!(error));
        }
        if let Some(ms) = duration {
            self.extra.insert("durationMs".into(), json!(ms));
        }
    }
    fn validate(&self) -> Result<(), String> {
        uuid(&self.id)?;
        if let Some(id) = &self.run_id {
            uuid(id)?;
        }
        for key in [
            "steering",
            "elicitations",
            "sentFiles",
            "extraSentFiles",
            "laterSentFiles",
            "accountUsage",
        ] {
            let Some(value) = self.extra.get(key) else {
                continue;
            };
            let entries = if key == "accountUsage" {
                std::slice::from_ref(value)
            } else {
                value
                    .as_array()
                    .ok_or_else(|| format!("Invalid {key}."))?
                    .as_slice()
            };
            if entries.iter().any(|x| {
                self.role != Role::Assistant
                    || x["runId"].as_str() != self.run_id.as_deref()
                    || self.run_id.is_none()
            }) {
                return Err(format!("Mismatched {key} for reply."));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    pub settings: Settings,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    pub messages: Vec<Arc<Message>>,
    #[serde(flatten)]
    pub extra: Fields,
}
pub const INTERRUPTED: &str = "This response was interrupted when the app closed.";
pub const COPIED: &str = "This response went on in the original chat.";
pub const ABANDONED: &str = "This response is no longer running.";
impl Chat {
    pub fn new(settings: Settings, location: Option<Location>, at: u64) -> Self {
        Self {
            id: new_id(),
            title: String::new(),
            created_at: iso(at),
            updated_at: iso(at),
            settings,
            location,
            messages: Vec::new(),
            extra: Fields::new(),
        }
    }
    pub fn running(&self) -> Option<&Message> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.running())
            .map(Arc::as_ref)
    }
    pub fn active_run(&self) -> Option<&str> {
        self.running()?.run_id.as_deref()
    }
    pub fn implementable_plan(&self, reply: &str) -> bool {
        self.settings.provider == Provider::Codex
            && self.messages.last().is_some_and(|m| {
                m.id == reply
                    && m.role == Role::Assistant
                    && m.status == Status::Complete
                    && m.settings
                        .as_ref()
                        .is_some_and(|s| s.provider == Provider::Codex && s.flag("planMode"))
                    && m.list("proposedPlans").iter().any(|plan| {
                        plan["complete"] == true
                            && plan["text"].as_str().is_some_and(|v| !v.trim().is_empty())
                    })
            })
    }
    pub fn archived(&self) -> bool {
        self.flag("archived")
    }
    pub fn validate(&self) -> Result<(), String> {
        uuid(&self.id)?;
        let mut ids = HashSet::new();
        for m in &self.messages {
            m.validate()?;
            if !ids.insert(&m.id) {
                return Err("Duplicate message.".into());
            }
        }
        Ok(())
    }
    /// Leave true live and remote runs alone. A takeover is the sole allowed overlap.
    pub fn recover(&mut self, mut lost: impl FnMut(&Message) -> bool) -> bool {
        let mut changed = false;
        if self.string("titleStatus") == "pending" {
            self.extra.insert("titleStatus".into(), json!("fallback"));
            changed = true;
        }
        let mut next: Option<Option<String>> = None;
        for item in self.messages.iter_mut().rev() {
            if item.role != Role::Assistant {
                continue;
            }
            if item.running()
                && (next
                    .as_ref()
                    .is_some_and(|takeover| takeover.as_ref() != Some(&item.id))
                    || lost(item))
            {
                Arc::make_mut(item).finish(Status::Cancelled, Some(INTERRUPTED), None);
                changed = true;
            }
            next = Some(if item.running() {
                item.get("tookOver").as_str().map(str::to_owned)
            } else {
                None
            });
        }
        changed
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    pub id: String,
    pub conversation_id: String,
    pub text: String,
    pub from: String,
    pub at: String,
    #[serde(flatten)]
    pub extra: Fields,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub version: u32,
    pub fleet: Fleet,
    pub preferences: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queued_messages: Option<Vec<Queued>>,
    #[serde(flatten)]
    pub extra: Fields,
}
impl Default for Meta {
    fn default() -> Self {
        Self {
            version: 3,
            fleet: Fleet::default(),
            preferences: json!({"lastProvider":"codex","modelByProvider":{},"reasoningByProvider":{}}),
            queued_messages: None,
            extra: Fields::new(),
        }
    }
}
pub const SHARED: &[&str] = &[
    "workflows",
    "inputTemplates",
    "claudeInstructions",
    "codexInstructions",
    "autoCompactDefaults",
    "appSessions",
    "folderIcons",
    "accountColors",
    "snoozes",
    "pins",
    "sidebarOrder",
    "comparisons",
];
impl Meta {
    pub fn shared(&self) -> Value {
        let mut meta = json!({"fleet":self.fleet});
        if let Some(queue) = &self.queued_messages {
            meta["queuedMessages"] = json!(queue);
        }
        for &key in SHARED {
            if let Some(v) = self.extra.get(key) {
                meta[key] = v.clone();
            }
        }
        meta
    }
    pub fn apply_shared(&mut self, value: &Value) -> Result<(), String> {
        let mut fresh = Self {
            fleet: decode(value["fleet"].clone())?,
            ..Self::default()
        };
        if let Some(queue) = value.get("queuedMessages") {
            fresh.queued_messages = Some(decode(queue.clone())?);
        }
        for &key in SHARED {
            if let Some(v) = value.get(key) {
                fresh.extra.insert(key.into(), v.clone());
            }
        }
        fresh.validate()?;
        self.fleet = fresh.fleet;
        self.queued_messages = fresh.queued_messages;
        self.extra.retain(|k, _| !SHARED.contains(&k.as_str()));
        self.extra.extend(fresh.extra);
        Ok(())
    }
    pub fn settings(&self) -> Settings {
        let provider = decode(self.preferences["lastProvider"].clone()).unwrap_or_default();
        self.defaults_for(provider)
    }
    pub fn defaults_for(&self, provider: Provider) -> Settings {
        let mut settings = Settings::for_provider(&self.preferences, provider);
        if provider != Provider::Gemini
            && let Some(size) = self.get("autoCompactDefaults")[provider.id()]
                .as_u64()
                .filter(|v| *v > 0)
        {
            settings
                .extra
                .insert("autoCompactTokens".into(), json!(size));
        }
        settings
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 3 {
            return Err(format!("Unsupported workspace version {}.", self.version));
        }
        if !self.preferences["modelByProvider"].is_object()
            || !self.preferences["reasoningByProvider"].is_object()
            || decode::<Provider>(self.preferences["lastProvider"].clone()).is_err()
        {
            return Err("Invalid preferences.".into());
        }
        let mut ids = HashSet::new();
        for item in self.queued_messages.iter().flatten() {
            uuid(&item.id)?;
            uuid(&item.conversation_id)?;
            uuid(&item.from)?;
            if !ids.insert(&item.id) {
                return Err("Duplicate queued message.".into());
            }
        }
        Ok(())
    }
}

pub fn uuid(id: &str) -> Result<(), String> {
    uuid::Uuid::parse_str(id)
        .map(|_| ())
        .map_err(|_| "Invalid workspace identifier.".into())
}
pub fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}
