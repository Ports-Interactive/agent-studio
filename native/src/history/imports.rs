//! Chats the Claude Code and Codex CLIs saved on this computer (src/lib/imports.ts). The app lists each
//! place they keep sessions in, an account's own profile or an environment's default one, which the
//! terminal and the desktop apps share, and reads a chosen session whole. Its first reply here forks
//! that session, so the model keeps its native context.
use crate::{
    format::{self, Millis},
    model::{Location, Provider, Role, new_id, settings::AutoCompactDefaults},
};
use agent_studio_core::{
    reply_record::apply::{self, Places},
    sends::places,
};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// A place that keeps sessions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: SharedString,
    pub provider: Provider,
    pub environment_id: SharedString,
    /// The account whose own profile it is.
    #[serde(default)]
    pub connection_id: Option<SharedString>,
}

/// What a session was started by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Desktop,
    Cli,
    Sdk,
    Ide,
    Exec,
    Studio,
    #[default]
    #[serde(other)]
    Other,
}

impl Origin {
    /// As a person would name the app (`originName`).
    pub fn name(self, provider: Provider) -> &'static str {
        let codex = provider == Provider::Codex;
        match self {
            Self::Desktop if codex => "Codex app",
            Self::Desktop => "Claude app",
            Self::Cli => "Terminal",
            Self::Sdk => "Another app",
            Self::Ide => "Editor",
            Self::Exec if codex => "codex exec",
            Self::Exec => "Script",
            Self::Studio => "Agent Studio",
            Self::Other if codex => "Codex",
            Self::Other => "Claude Code",
        }
    }
}

/// A chat as a place lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub key: SharedString,
    /// Shared by the copies of one session in several places.
    pub session: SharedString,
    pub title: SharedString,
    #[serde(default)]
    pub preview: Option<SharedString>,
    #[serde(default)]
    pub path: SharedString,
    #[serde(default)]
    pub created_at: Option<SharedString>,
    #[serde(default)]
    pub updated_at: Option<SharedString>,
    #[serde(default)]
    pub model: Option<SharedString>,
    #[serde(default)]
    pub origin: Origin,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub location: Option<Location>,
    #[serde(default)]
    pub connection_id: Option<SharedString>,
    /// Why it cannot go on here, though it can be read.
    #[serde(default)]
    pub unavailable: Option<SharedString>,
    /// The chat that holds it already, and whether that was made by importing it.
    #[serde(default)]
    pub conversation_id: Option<SharedString>,
    #[serde(default)]
    pub imported: bool,
    #[serde(skip)]
    pub provider: Provider,
    /// When it was last used, and what a search looks in.
    #[serde(skip)]
    pub used: Millis,
    #[serde(skip)]
    searched: String,
}

/// What a place answered (`SourceChats`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Found {
    #[serde(default)]
    pub chats: Vec<Listed>,
    /// It holds more than it listed.
    #[serde(default)]
    pub truncated: bool,
}

impl Found {
    /// What `provider`'s place listed, ready to be searched and sorted.
    pub fn of(mut self, provider: Provider) -> Self {
        for chat in &mut self.chats {
            let used = chat.updated_at.as_deref().and_then(format::parse);
            let preview = chat.preview.as_deref().unwrap_or_default();
            chat.searched = format!("{}\n{preview}\n{}", chat.title, chat.path).to_lowercase();
            chat.used = used.unwrap_or(0);
            chat.provider = provider;
        }
        self
    }
}

impl Listed {
    /// Whether it holds every word of `words`, in lower case, in its title, first prompt or folder.
    pub fn has(&self, words: &[String]) -> bool {
        words.iter().all(|word| self.searched.contains(word))
    }

    /// Whether it is a newer copy of the session `other` holds: used later, or as recently and
    /// longer. The Claude app's copy of a chat it ran in WSL can lag behind the one the distribution
    /// keeps by records that carry no time.
    pub fn is_newer_than(&self, other: &Self) -> bool {
        (self.used, self.bytes) > (other.used, other.bytes)
    }
}

/// Puts what a place listed among `chats`, of each session its newest copy. Answers the keys of the
/// copies others replaced, with those of the ones that did.
pub fn merge(chats: &mut Vec<Listed>, found: Vec<Listed>) -> Vec<(SharedString, SharedString)> {
    let mut places: std::collections::HashMap<SharedString, usize> = chats
        .iter()
        .enumerate()
        .map(|(at, chat)| (chat.session.clone(), at))
        .collect();
    let mut replaced = Vec::new();
    for chat in found {
        match places.get(&chat.session) {
            None => {
                places.insert(chat.session.clone(), chats.len());
                chats.push(chat);
            }
            Some(&at) if chat.is_newer_than(&chats[at]) => {
                replaced.push((chats[at].key.clone(), chat.key.clone()));
                chats[at] = chat;
            }
            Some(_) => {}
        }
    }
    replaced
}

/// A session read whole (`ImportedChat`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    title: String,
    provider: Provider,
    model: String,
    #[serde(default)]
    reasoning: String,
    /// The Codex thread was in Persistent mode, which it keeps until that is turned off.
    #[serde(default)]
    persistent: bool,
    #[serde(default)]
    location: Option<Value>,
    #[serde(default)]
    pub connection_id: Option<SharedString>,
    created_at: String,
    updated_at: String,
    messages: Vec<ImportedMessage>,
    /// What could not be read of it.
    #[serde(default)]
    pub notes: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportedMessage {
    role: Role,
    #[serde(default)]
    text: String,
    #[serde(default)]
    images: Vec<Value>,
    #[serde(default)]
    run_id: Option<String>,
    status: String,
    #[serde(default)]
    error: Option<String>,
    created_at: String,
    #[serde(default)]
    duration_ms: Option<f64>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    events: Vec<Value>,
}

/// The alias the Model picker offers for a Claude model a transcript names, so that a chat that goes on
/// here picks its line's current model as new chats do. Others stay as they are.
fn picker_model(provider: Provider, model: &str) -> &str {
    let line = model.strip_prefix("claude-").and_then(|line| {
        let (line, version) = line.split_once('-')?;
        let known = matches!(line, "opus" | "sonnet" | "fable" | "haiku");
        (known && version.starts_with(|first: char| first.is_ascii_digit())).then_some(line)
    });
    line.filter(|_| provider == Provider::Claude)
        .unwrap_or(model)
}

/// The app's own form of a time, whichever one a transcript used.
fn iso(time: &str) -> String {
    format::iso(format::parse(time).unwrap_or_else(format::now))
}

/// The chat `id` that holds the session `imported`: each prompt with its images, and each reply made
/// from the events the app decoded, as a live one is. It lies in History, from where a message moves
/// it to Active as any other. `label` is where its account's replies run, in words.
pub fn conversation(
    imported: Imported,
    id: &str,
    label: Option<String>,
    sizes: &AutoCompactDefaults,
) -> Value {
    let provider = imported.provider;
    let model = picker_model(provider, &imported.model).to_owned();
    let mut settings = Map::new();
    if let Some(connection) = &imported.connection_id {
        settings.insert("connectionId".into(), connection.as_ref().into());
    }
    settings.insert("provider".into(), provider.id().into());
    let reasoning = if model == "haiku" {
        ""
    } else {
        &imported.reasoning
    };
    settings.insert("reasoning".into(), reasoning.into());
    settings.insert("model".into(), model.into());
    if imported.persistent {
        settings.insert("persistent".into(), true.into());
    }
    settings.insert("instructions".into(), "".into());
    let messages = imported.messages.into_iter();
    let messages: Vec<Value> = messages
        .map(|message| match message.role {
            Role::User => prompt(message),
            Role::Assistant => reply(
                message,
                provider,
                &imported.model,
                &settings,
                label.as_deref(),
            ),
        })
        .collect();
    // It goes on here as a new chat does, with its agent's size to compact at.
    let size = match provider {
        Provider::Claude => sizes.claude,
        Provider::Codex => sizes.codex,
        Provider::Gemini => None,
    };
    if let Some(size) = size {
        settings.insert("autoCompactTokens".into(), size.into());
    }
    let title = imported.title.split_whitespace().collect::<Vec<_>>();
    let title = match title.is_empty() {
        true => "Imported chat".into(),
        false => title.join(" "),
    };
    let mut chat = json!({
        "id": id, "title": title, "titleStatus": "generated", "settings": settings,
        "archived": true, "createdAt": iso(&imported.created_at),
        "updatedAt": iso(&imported.updated_at), "messages": messages,
    });
    if let Some(location) = imported.location {
        chat["location"] = location;
    }
    chat
}

fn prompt(message: ImportedMessage) -> Value {
    let mut prompt = json!({
        "id": new_id().to_string(), "role": "user", "status": "complete",
        "createdAt": iso(&message.created_at),
        "blocks": [{ "type": "markdown", "text": message.text }],
    });
    if !message.images.is_empty() {
        prompt["images"] = message.images.into();
    }
    prompt
}

fn reply(
    message: ImportedMessage,
    provider: Provider,
    model: &str,
    settings: &Map<String, Value>,
    label: Option<&str>,
) -> Value {
    let ran = message.model.as_deref().unwrap_or(model);
    let mut settings = settings.clone();
    settings.insert("model".into(), picker_model(provider, ran).into());
    if let Some(reasoning) = message.reasoning {
        settings.insert("reasoning".into(), reasoning.into());
    }
    let mut reply = Map::new();
    let mut set = |name: &str, value: Value| reply.insert(name.into(), value);
    set("id", new_id().to_string().into());
    set("role", "assistant".into());
    set("settings", settings.into());
    set("modelName", places::model_name(ran).into());
    set("blocks", json!([]));
    set("status", message.status.into());
    set("createdAt", iso(&message.created_at).into());
    let more = [
        ("executionLabel", label.map(Value::from)),
        ("runId", message.run_id.map(Value::from)),
        ("durationMs", message.duration_ms.map(Value::from)),
        ("error", message.error.map(Value::from)),
    ];
    for (name, value) in more {
        if let Some(value) = value {
            set(name, value);
        }
    }
    let mut held = Places::default();
    for event in &message.events {
        apply::apply(&mut reply, &mut held, event);
    }
    Value::Object(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(key: &str, session: &str, updated: &str, bytes: u64) -> Listed {
        let chat = json!({ "key": key, "session": session, "title": format!("Title {key}"),
            "preview": "First Prompt", "path": "C:\\Projects\\Voxel", "updatedAt": updated,
            "bytes": bytes, "origin": "somethingNew" });
        let found = Found {
            chats: vec![serde_json::from_value(chat).unwrap()],
            truncated: false,
        };
        found.of(Provider::Codex).chats.remove(0)
    }

    #[test]
    fn of_a_session_its_newest_copy_stays() {
        let mut chats = Vec::new();
        let day = |day: u32| format!("2026-09-0{day}T10:00:00Z");
        merge(
            &mut chats,
            vec![listed("a", "s", &day(2), 10), listed("b", "t", &day(1), 1)],
        );
        let older = listed("older", "s", &day(1), 99);
        assert!(merge(&mut chats, vec![older]).is_empty());
        // As recent, and longer.
        let replaced = merge(&mut chats, vec![listed("longer", "s", &day(2), 11)]);
        assert_eq!(replaced, [("a".into(), "longer".into())]);
        let keys: Vec<_> = chats.iter().map(|chat| chat.key.as_ref()).collect();
        assert_eq!(keys, ["longer", "b"]);
        assert_eq!(chats[0].origin.name(Provider::Codex), "Codex");
        assert_eq!(Origin::Exec.name(Provider::Claude), "Script");
    }

    #[test]
    fn a_search_finds_every_word_wherever_it_is() {
        let chat = listed("a", "s", "", 0);
        let has = |query: &str| {
            let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
            chat.has(&words)
        };
        assert!(has("") && has("title voxel") && has("PROMPT"));
        assert!(!has("title mesher"));
        assert_eq!(chat.used, 0, "a time nobody wrote is the oldest");
    }

    #[test]
    fn a_claude_model_goes_by_its_lines_name() {
        let model = |model| picker_model(Provider::Claude, model);
        assert_eq!(model("claude-opus-5-5-20270101"), "opus");
        for other in ["claude-3-opus", "opus", "claude-opus-latest", "<synthetic>"] {
            assert_eq!(model(other), other);
        }
        assert_eq!(
            picker_model(Provider::Codex, "claude-opus-5-5"),
            "claude-opus-5-5"
        );
    }

    #[test]
    fn a_session_becomes_a_chat_with_replies_as_live_ones_have_them() {
        let run = "20000000-0000-4000-8000-000000000001";
        let imported: Imported = serde_json::from_value(json!({
            "title": " Speed up\n the mesher ", "provider": "claude", "model": "claude-opus-5-5",
            "reasoning": "high", "connectionId": "c1",
            "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\voxel" },
            "createdAt": "2026-09-01T10:00:00Z", "updatedAt": "not a time",
            "messages": [
                { "role": "user", "text": "Why?", "status": "complete",
                    "createdAt": "2026-09-01T10:00:00Z" },
                { "role": "assistant", "runId": run, "status": "complete", "durationMs": 4200,
                    "createdAt": "2026-09-01T10:00:02Z", "model": "claude-haiku-4-5",
                    "events": [
                        { "kind": "tool", "tool": { "id": "claude:t1", "revision": 2,
                            "category": "tool", "name": "Run command", "status": "complete",
                            "commandRun": true, "command": "cargo bench", "facts": [],
                            "sources": [], "agents": [] } },
                        { "kind": "text", "text": "Cache the meshes." },
                    ] },
            ],
        }))
        .unwrap();
        let sizes = AutoCompactDefaults {
            claude: Some(400_000),
            ..Default::default()
        };
        let chat = conversation(imported, "new", Some("Work · PC / Windows".into()), &sizes);
        assert_eq!(
            (&chat["id"], &chat["title"]),
            (&"new".into(), &"Speed up the mesher".into())
        );
        assert_eq!(
            (&chat["archived"], &chat["titleStatus"]),
            (&true.into(), &"generated".into())
        );
        assert_eq!(chat["createdAt"], "2026-09-01T10:00:00.000Z");
        assert!(format::parse(chat["updatedAt"].as_str().unwrap()).is_some());
        assert_eq!(chat["settings"]["model"], "opus");
        assert_eq!(chat["settings"]["autoCompactTokens"], 400_000);
        assert_eq!(chat["location"]["path"], "C:\\voxel");
        let reply = &chat["messages"][1];
        assert_eq!(
            (&reply["runId"], &reply["durationMs"]),
            (&run.into(), &4200.0.into())
        );
        assert_eq!(reply["settings"]["model"], "haiku");
        assert_eq!(reply["executionLabel"], "Work · PC / Windows");
        assert_eq!(reply["blocks"][0]["tool"]["command"], "cargo bench");
        assert_eq!(reply["blocks"][1]["text"], "Cache the meshes.");
    }
}
