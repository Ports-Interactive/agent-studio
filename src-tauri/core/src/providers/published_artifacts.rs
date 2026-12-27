//! Artifacts a Claude reply publishes to claude.ai with Claude Code's own Artifact tools
//! (requested 2026-10-21, in place of Agent Studio's show_artifact for Claude chats). A headless
//! CLI offers those tools only when its launch sets `CLAUDE_CODE_ARTIFACT` (`ENV`), and publishes
//! with its own claude.ai login, so Agent Studio reads no credential. The reply keeps a card for
//! each artifact its parent calls published, wrote to or opened, from the call's structured
//! result: the artifact's id, link and title, never the page. A Claude chat publishes its pages by
//! default and works on top of them (`artifacts::guidance`). Each reply counts its own revisions
//! from one, so a later reply's card can read revision 1 of an artifact already at 3
//! (`newestPage` in `src/lib/side-panels.ts`).
//!
//! A card also asks the window to show its artifact (`open`) whenever the agent makes one, updates
//! it or makes another (requested 2026-12-06): every publish does, where Claude Code's terminal
//! opens the first one alone, and so does an open call. Some pages show what is written to them as
//! it changes (`Live`), and a reply writes to them many times: an artifact's store, and the
//! documents of claude.ai's docs connector, which are artifacts too and which the terminal opens
//! as they are made (`openCreatedDoc` in 2.1.337). The reply asks for such a page at its first
//! write, then only once another page took its place or the reader wrote, and the window leaves
//! one it already shows loaded.
//!
//! What a page may use, such as its store, comes with a version of its own (`Made::Declared`), which
//! an agent makes some seconds after it published the page: a window that shows it loads it again,
//! or it would go on with the version that has no store.
//!
//! Claude Code also serves a login these tools as the claude-artifacts MCP server, and then bars
//! its built-in Artifact tool (`isBuiltInArtifactBarredForThisLogin`): this computer's login had
//! only the server's tools from 2.1.337 on 2026-12-05, and its chats' pages made no card until
//! this module read them too (`SERVER`). Their answers carry the built-in tool's fields as JSON in
//! a text block.
use crate::protocol::RunEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// What a Claude chat's launch adds to its environment: the Artifact tools, which a headless
/// session leaves out unless asked (`sdk_default_off` in Claude Code 2.1.306), without the
/// automatic comment replies a parked process would make unseen.
pub const ENV: [(&str, &str); 2] = [
    ("CLAUDE_CODE_ARTIFACT", "1"),
    ("CLAUDE_CODE_ARTIFACT_COMMENTS_AUTOREACT", "0"),
];

/// The built-in tool that publishes, opens and lists artifacts.
const TOOL: &str = "Artifact";
/// The built-in tool that reads and writes an artifact's store.
const STORE: &str = "ArtifactData";
/// The prefix of the claude-artifacts MCP server's tools, which take the built-in tools' place.
const SERVER: &str = "mcp__claude-artifacts__";
/// The prefix of the tools of claude.ai's docs connector.
const DOCS: &str = "mcp__claude_ai_Claude_Docs__";

/// What a call of the claude-artifacts MCP server's tools does, named as the built-in tools'
/// actions are (`artifactActions` in `src/lib/tool-presentation.ts`). Its guide, assets,
/// capabilities and watches have no such action.
fn mcp_action(tool: &str) -> Option<&'static str> {
    Some(match tool {
        // The tools Claude Code itself counts as publishing an artifact (`publishesArtifact`).
        "publish_version" | "publish_files" | "edit_version" | "copy_file" | "create_from_type" => {
            "publish"
        }
        "get_artifact" | "read_artifact" | "read_shared_artifact" => "read",
        "list_artifacts" => "list",
        "delete_artifact" => "delete",
        "pin_artifact" => "pin",
        "unpin_artifact" => "unpin",
        "list_files" => "list_files",
        "read_file" => "read_file",
        "list_types" => "list_types",
        "describe_type" => "describe_type",
        "read_comments" | "read_all_comments" => "comments",
        "reply_comment" | "reply_shared_comment" => "reply",
        "resolve_comment" => "resolve",
        "db_get" | "db_list" | "db_query" => "read_db",
        "db_write" | "db_str_replace" => "write_db",
        _ => return None,
    })
}

/// Whether a tool is one of Claude Code's own artifact tools, which act on claude.ai: a built-in
/// one, or an MCP tool that does what one of them does.
pub fn is_artifact_tool(name: &str) -> bool {
    matches!(name, TOOL | STORE | "ArtifactComments")
        || name.strip_prefix(SERVER).and_then(mcp_action).is_some()
}

/// The action of a call of the claude-artifacts MCP server, which its tool names; a built-in
/// tool's call names its own in its input.
pub fn mcp_tool_action(name: &str) -> Option<&'static str> {
    name.strip_prefix(SERVER).and_then(mcp_action)
}

/// A finished call's structured answer: a built-in tool's own (`tool_use_result`), or the JSON
/// object the text of an MCP tool's result holds, which Claude Code 2.1.337 reports as
/// `[{"type":"text","text":"{…}"}]`, read from the result block when the CLI reports none beside
/// it.
pub fn answer<'a>(name: &str, result: &'a Value, block: &Value) -> Option<Cow<'a, Value>> {
    if !name.starts_with(SERVER) {
        return Some(Cow::Borrowed(result));
    }
    mcp_answer(result)
        .or_else(|| mcp_answer(&block["content"]))
        .map(Cow::Owned)
}
fn mcp_answer(result: &Value) -> Option<Value> {
    match result {
        // The object a text starts with, which the docs connector follows with prose.
        Value::String(text) => serde_json::Deserializer::from_str(text)
            .into_iter::<Value>()
            .next()?
            .ok()
            .filter(Value::is_object),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block["type"] == "text")
            .find_map(|block| mcp_answer(&block["text"])),
        Value::Object(fields) => fields
            .get("structuredContent")
            .filter(|answer| answer.is_object())
            .cloned()
            .or_else(|| fields.get("content").and_then(mcp_answer)),
        _ => None,
    }
}

/// What a parent call that has not finished asks for.
enum Call {
    /// An action of the built-in tool.
    BuiltIn(String),
    /// A publish through the MCP server, and the title its input gives the artifact.
    Publish(Made, Option<String>),
    /// A read or a listing through that server, which names artifacts and their titles.
    Read,
    /// A write to what a page shows as it changes.
    Write(Live),
    /// A question or a plan, which the reader answers.
    Question,
}
impl Call {
    fn of(name: &str, input: &Value) -> Option<Self> {
        if let Some(live) = Live::of(name, input) {
            return Some(Self::Write(live));
        }
        if name == TOOL {
            let action = input["action"].as_str().unwrap_or("publish");
            return Some(Self::BuiltIn(action.into()));
        }
        if matches!(
            name,
            "AskUserQuestion"
                | "EnterPlanMode"
                | "ExitPlanMode"
                | "mcp__agent_studio__studio_ask_user"
        ) {
            return Some(Self::Question);
        }
        let tool = name.strip_prefix(SERVER)?;
        if tool == "declare_capabilities" {
            return Some(Self::Publish(Made::Declared, None));
        }
        match mcp_action(tool)? {
            "publish" => {
                let made = match tool {
                    "create_from_type" => Made::FromType,
                    "copy_file" => Made::Copy,
                    _ => Made::Version,
                };
                let title = input["title"].as_str().and_then(one_line);
                Some(Self::Publish(made, title))
            }
            "read" | "list" => Some(Self::Read),
            _ => None,
        }
    }
}

/// What a publish through the claude-artifacts MCP server makes, by its tool.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    /// A new artifact, or a new version of one.
    Version,
    /// A new artifact made from a type.
    FromType,
    /// A version that only adds a file copied from another artifact, which fills no page.
    Copy,
    /// A version that only says what the page may use, with the content of the last.
    Declared,
}

/// A write to what a page shows as it changes, so a window that shows the page need not load it
/// again.
enum Live {
    /// To an artifact's store, through the built-in tool, whose answer names the artifact.
    Store,
    /// To the store of the artifact its input names, through the MCP server.
    ServerStore(String),
    /// A new document of the docs connector, by the name its input gives it.
    NewDocument(Option<String>),
    /// To the document its input names.
    Document(String),
}
impl Live {
    fn of(name: &str, input: &Value) -> Option<Self> {
        if name == STORE {
            return Some(Self::Store);
        }
        if mcp_tool_action(name) == Some("write_db") {
            return artifact_id(&input["slug"]).map(Self::ServerStore);
        }
        let tool = name.strip_prefix(DOCS)?;
        let document = &input["container"];
        if tool == "batch" && document["create"].is_object() {
            let name = document["create"]["name"].as_str();
            return Some(Self::NewDocument(name.and_then(one_line)));
        }
        // A comment leaves the document as it is.
        let edits = |operation: &Value| {
            let object = operation["object"].as_str();
            object
                .or_else(|| operation["ref"]["object"].as_str())
                .is_some_and(|object| object != "utterance")
        };
        let edited = match tool {
            "batch" => input["batch"]
                .as_array()
                .is_some_and(|all| all.iter().any(edits)),
            "create" | "update" | "delete" => edits(input),
            _ => false,
        };
        edited
            .then(|| artifact_id(&document["id"]))
            .flatten()
            .map(Self::Document)
    }
    /// The artifact a finished write changed, and the title it gave it, or none when it changed
    /// nothing, as a read of a store does.
    fn changed(self, answer: &Value) -> Option<(String, Option<String>)> {
        match self {
            Self::Store => (answer["db_write"]["committed"] == true)
                .then(|| artifact_id(&answer["written"]["url"]))
                .flatten()
                .map(|id| (id, None)),
            Self::ServerStore(id) => (answer["committed"] != false).then_some((id, None)),
            // As Claude Code tells a document it made (`docsCreatedSlugOf`): the one the answer
            // frames is the one it says it minted.
            Self::NewDocument(name) => {
                let id = artifact_id(&answer["frame"]["slug"])?;
                let minted = answer["created"]["minted"].as_str()?;
                (answer["created"]["verdict"] == "allow" && minted.ends_with(&id))
                    .then_some((id, name))
            }
            Self::Document(id) => (answer["verdict"] == "allow").then_some((id, None)),
        }
    }
}

/// The titles of the artifacts this app has seen named, by id, while it runs: a publish of a page
/// that exists in patch mode answers without one (each of the 8 such answers in this computer's
/// chats of 2026-12-05), as a write to a page's store or a document does, so its card takes the
/// title the page had, from that reply's earlier calls or from an earlier reply's, rather than
/// reading "Untitled artifact".
fn titles() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    static TITLES: std::sync::OnceLock<std::sync::Mutex<HashMap<String, String>>> =
        std::sync::OnceLock::new();
    TITLES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// Keeps the titles an answer names: its own artifact's, or those of the artifacts it lists.
fn remember_titles(answer: &Value) {
    let listed = answer["artifacts"].as_array().into_iter().flatten();
    for artifact in std::iter::once(answer).chain(listed) {
        if let (Some((id, _)), Some(title)) = (
            named(artifact),
            artifact["title"].as_str().and_then(one_line),
        ) {
            titles().insert(id, title);
        }
    }
}
/// A title as a card shows it: one line, or none when it is blank.
fn one_line(title: &str) -> Option<String> {
    let title: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    Some(title.trim().to_string()).filter(|title| !title.is_empty())
}
/// The id and link of the artifact an answer names: its `artifact_id`, or the one its link
/// carries, which its slug, when it reports one, must be.
fn named(result: &Value) -> Option<(String, &str)> {
    let url = result["url"].as_str().filter(|url| valid_url(url))?;
    let id = match result.get("artifact_id") {
        Some(id) => id
            .as_str()
            .filter(|id| uuid::Uuid::parse_str(id).is_ok() && id.len() == 36)?
            .to_ascii_lowercase(),
        None => link_id(url)?,
    };
    // An answer whose slug is not its link's names no one artifact, as Claude Code's own summary
    // of a conversation's pages also finds.
    if result["slug"]
        .as_str()
        .is_some_and(|slug| !slug.eq_ignore_ascii_case(&id))
    {
        return None;
    }
    Some((id, url))
}

/// A claude.ai artifact as the saved reply keeps it (`src/lib/published-artifacts.ts`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublishedArtifact {
    pub id: String,
    pub revision: u64,
    pub url: String,
    pub title: String,
}

/// An artifact's own link on claude.ai: `/artifact/<short id>` or `/code/artifact/<uuid>`.
pub fn valid_url(url: &str) -> bool {
    if let Some(id) = url.strip_prefix(SHORT_LINK) {
        return id.len() == 22 && id.bytes().all(|digit| DIGITS.contains(&digit));
    }
    url.strip_prefix(LONG_LINK)
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok() && id.len() == 36)
}
const SHORT_LINK: &str = "https://claude.ai/artifact/";
const LONG_LINK: &str = "https://claude.ai/code/artifact/";
/// The digits of base 58, in which a short link writes an artifact's id.
const DIGITS: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// The id an artifact's link carries: the UUID itself under `/code`, or written in base 58 in a
/// short link. Claude Code reports no `artifact_id` for a page it made from an Artifact type
/// (2.1.308 and 2.1.317), only the link.
fn link_id(url: &str) -> Option<String> {
    if let Some(short) = url.strip_prefix(SHORT_LINK) {
        let mut value = 0u128;
        for byte in short.bytes() {
            let digit = DIGITS.iter().position(|digit| *digit == byte)?;
            value = value.checked_mul(58)?.checked_add(digit as u128)?;
        }
        return Some(uuid::Uuid::from_u128(value).to_string());
    }
    url.strip_prefix(LONG_LINK).map(str::to_ascii_lowercase)
}
/// The short link of an artifact known only by its id, as a write to its store or a document is.
fn short_link(id: &str) -> Option<String> {
    let mut value = uuid::Uuid::parse_str(id).ok()?.as_u128();
    let mut digits = ['1'; 22];
    for digit in digits.iter_mut().rev() {
        *digit = DIGITS[(value % 58) as usize].into();
        value /= 58;
    }
    Some(SHORT_LINK.chars().chain(digits).collect())
}
/// The id of the artifact a field names, by that id or by its link.
fn artifact_id(name: &Value) -> Option<String> {
    let name = name.as_str()?;
    if valid_url(name) {
        return link_id(name);
    }
    uuid::Uuid::parse_str(name)
        .ok()
        .filter(|_| name.len() == 36)
        .map(|id| id.to_string())
}

/// The cards of one reply, from its parent's calls of the artifact tools.
#[derive(Default)]
pub struct PublishedArtifacts {
    /// Each parent call by id, with what it asked for.
    calls: HashMap<String, Call>,
    cards: Vec<PublishedArtifact>,
    /// The titles of the artifacts the chat's earlier replies made cards of, by id.
    earlier: HashMap<String, String>,
    /// Pages made from an Artifact type that open on their first write, so the reader does not
    /// first see them empty.
    waiting: HashSet<String>,
    /// The artifact the reply last asked the window to show, until the reader writes.
    shown: Option<String>,
}
impl PublishedArtifacts {
    /// The cards of a reply to `messages`. The chat's earlier replies end with a line for each of
    /// theirs (`publishedHistory` in `src/lib/published-artifacts.ts`), whose titles outlive this
    /// app's own memory of them.
    pub fn after(messages: &[super::ChatMessage]) -> Self {
        let replies = messages
            .iter()
            .filter(|message| message.role == "assistant");
        let earlier = replies
            .flat_map(|reply| {
                reply.text.rsplit("\n\n").map_while(|line| {
                    line.strip_prefix("[Artifact on claude.ai: ")?
                        .strip_suffix(']')?
                        .rsplit_once(" — ")
                })
            })
            .filter(|(_, url)| valid_url(url))
            .filter_map(|(title, url)| Some((link_id(url)?, one_line(title)?)))
            .collect();
        Self {
            earlier,
            ..Self::default()
        }
    }
    /// Whether this reply published or opened an artifact, so a card alone is a complete answer.
    pub fn has_artifacts(&self) -> bool {
        !self.cards.is_empty()
    }
    /// Claude reports a parent call before it runs and its result, with the tool's structured
    /// answer beside it, when it finishes. Only successful results make a card.
    pub fn observe_claude(&mut self, value: &Value) -> Vec<RunEvent> {
        if !value["parent_tool_use_id"].is_null() {
            return vec![];
        }
        let content = &value["message"]["content"];
        let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
        if value["type"] == "assistant" {
            for block in blocks.iter().filter(|block| block["type"] == "tool_use") {
                let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
                    continue;
                };
                if let Some(call) = Call::of(name, &block["input"]) {
                    self.calls.insert(id.into(), call);
                }
            }
            return vec![];
        }
        if value["type"] != "user" {
            return vec![];
        }
        // Each result line answers one call; the structured answer belongs to that one alone.
        let results: Vec<_> = blocks
            .iter()
            .filter(|b| b["type"] == "tool_result")
            .collect();
        let block = match results[..] {
            [block] => block,
            // A message the reply took, such as a steer, may ask about a page its reader closed:
            // the next write to it asks for it again.
            [] if !content.is_null() => {
                self.shown = None;
                return vec![];
            }
            _ => return vec![],
        };
        let Some(call) = block["tool_use_id"]
            .as_str()
            .and_then(|id| self.calls.remove(id))
        else {
            return vec![];
        };
        if block["is_error"] == true {
            return vec![];
        }
        let result = &value["tool_use_result"];
        let answer = match call {
            Call::BuiltIn(_) | Call::Write(Live::Store) => Cow::Borrowed(result),
            // An MCP tool answers with JSON in its text.
            _ => Cow::Owned(
                mcp_answer(result)
                    .or_else(|| mcp_answer(&block["content"]))
                    .unwrap_or_default(),
            ),
        };
        self.finished(call, &answer).into_iter().collect()
    }
    fn finished(&mut self, call: Call, answer: &Value) -> Option<RunEvent> {
        match call {
            Call::BuiltIn(action) => match action.as_str() {
                "publish" => self.published(Made::Version, answer, None),
                "open" if answer["opened"] == true => {
                    let (id, url) = named(answer)?;
                    self.waiting.remove(&id);
                    let title = answer["title"].as_str().and_then(one_line);
                    // Opening a page changes nothing it shows.
                    Some(self.card(id, url.into(), title, true, true))
                }
                _ => {
                    remember_titles(answer);
                    None
                }
            },
            Call::Publish(made, title) => self.published(made, answer, title),
            Call::Read => {
                remember_titles(answer);
                None
            }
            Call::Write(live) => {
                let (id, title) = live.changed(answer)?;
                self.waiting.remove(&id);
                if self.shown.as_ref() == Some(&id) {
                    return None;
                }
                let url = short_link(&id)?;
                Some(self.card(id, url, title, true, true))
            }
            Call::Question => {
                self.shown = None;
                None
            }
        }
    }
    /// The card of a publish, which asks for its page. One made from a type that keeps what its
    /// pages hold in files is empty until its first write, and asks then, as Claude Code opens it;
    /// a file copied in before that is none. A call repeated after it made the page asks for
    /// nothing, nor does one that says what the page may use, which shows nothing new.
    fn published(&mut self, made: Made, answer: &Value, asked: Option<String>) -> Option<RunEvent> {
        let (id, url) = named(answer)?;
        let waits = match &answer["auto_open"] {
            Value::Null => made == Made::FromType && answer["content"]["kept_in"] == "files",
            when => when == "after_first_write",
        };
        let open = if answer["already_created"] == true || made == Made::Declared {
            false
        } else if waits {
            self.waiting.insert(id.clone());
            false
        } else if made == Made::Copy && self.waiting.contains(&id) {
            false
        } else {
            self.waiting.remove(&id);
            true
        };
        let title = answer["title"].as_str().and_then(one_line).or(asked);
        // A repeated call changed nothing, so a window that shows the page leaves it loaded.
        let live = answer["already_created"] == true;
        Some(self.card(id, url.into(), title, open, live))
    }
    /// The artifact's card in this reply, at its next revision. Its title is the one the answer
    /// names or the call asked for, else the one the artifact had when this app, or else this
    /// chat, last saw it named.
    fn card(
        &mut self,
        id: String,
        url: String,
        title: Option<String>,
        open: bool,
        live: bool,
    ) -> RunEvent {
        let title = match title {
            Some(title) => {
                titles().insert(id.clone(), title.clone());
                title
            }
            None => titles()
                .get(&id)
                .or_else(|| self.earlier.get(&id))
                .cloned()
                .unwrap_or_else(|| "Untitled artifact".into()),
        };
        if open {
            self.shown = Some(id.clone());
        }
        let index = self.cards.iter().position(|card| card.id == id);
        let card = PublishedArtifact {
            revision: index.map_or(1, |i| self.cards[i].revision + 1),
            id,
            url,
            title,
        };
        match index {
            Some(i) => self.cards[i] = card.clone(),
            None => self.cards.push(card.clone()),
        }
        RunEvent::PublishedArtifact {
            published_artifact: card,
            open,
            live,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "61f14ff2-c402-429d-ad1b-42de9c796ca9";
    const URL: &str = "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax";

    fn call(id: &str, input: Value, parent: Value) -> Value {
        json!({"type":"assistant","parent_tool_use_id":parent,"message":{"content":[{"type":"tool_use","id":id,"name":"Artifact","input":input}]}})
    }
    fn result(id: &str, answer: Value, error: bool) -> Value {
        json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":id,"is_error":error,"content":"Published"}]},"tool_use_result":answer})
    }
    // The answers Claude Code 2.1.306 gave for a real publish and open on 2026-10-21.
    fn published(updated: bool) -> Value {
        json!({"url":URL,"path":"C:\\Temp\\test-page.html","artifact_id":ID,"title":"Agent Studio publish test","updated":updated,"owned":true,"icon":"test","audience":"owner","seq":1,"version":"1792592971-ea59","contract":"0.0.0","liveSubscription":"publish_context"})
    }
    fn cards(events: Vec<RunEvent>) -> Vec<(PublishedArtifact, bool)> {
        events
            .into_iter()
            .map(|event| match event {
                RunEvent::PublishedArtifact {
                    published_artifact,
                    open,
                    ..
                } => (published_artifact, open),
                _ => panic!("card"),
            })
            .collect()
    }

    #[test]
    fn every_publish_makes_a_card_that_asks_for_its_page() {
        let mut seen = PublishedArtifacts::default();
        assert!(seen
            .observe_claude(&call(
                "t1",
                json!({"file_path":"C:\\Temp\\test-page.html"}),
                Value::Null
            ))
            .is_empty());
        let made = cards(seen.observe_claude(&result("t1", published(false), false)));
        assert_eq!(
            made,
            vec![(
                PublishedArtifact {
                    id: ID.into(),
                    revision: 1,
                    url: URL.into(),
                    title: "Agent Studio publish test".into(),
                },
                true
            )]
        );
        assert!(seen.has_artifacts());
        // Publishing it again updates the same card and asks for the page again (requested
        // 2026-12-06), and so does opening it.
        seen.observe_claude(&call(
            "t2",
            json!({"action":"publish","file_path":"x"}),
            Value::Null,
        ));
        let again = cards(seen.observe_claude(&result("t2", published(true), false)));
        assert_eq!((again[0].0.revision, again[0].1), (2, true));
        seen.observe_claude(&call("t3", json!({"action":"open","url":URL}), Value::Null));
        let opened = cards(seen.observe_claude(&result(
            "t3",
            json!({"opened":true,"url":URL,"artifact_id":ID,"title":"Agent Studio publish test","owned":true}),
            false,
        )));
        assert_eq!((opened[0].0.revision, opened[0].1), (3, true));
        // The structured answer is the event's only source: the event names nothing else.
        let event = |open, live| {
            let published_artifact = opened[0].0.clone();
            serde_json::to_value(RunEvent::PublishedArtifact {
                published_artifact,
                open,
                live,
            })
            .unwrap()
        };
        let card = json!({"id":ID,"revision":3,"url":URL,"title":"Agent Studio publish test"});
        assert_eq!(
            event(false, false),
            json!({"kind":"publishedartifact","publishedArtifact":card})
        );
        assert_eq!(
            event(true, true),
            json!({"kind":"publishedartifact","publishedArtifact":card,"open":true,"live":true})
        );
    }

    #[test]
    fn a_page_made_from_a_type_is_known_by_its_link() {
        // The answer Claude Code 2.1.317 gave for a real publish from a type on 2026-11-03, whose
        // only name for the artifact is its link.
        let made = |extra: Value| {
            let mut answer = json!({"created_from_type":true,"url":URL,"version":"1793738723-8370","owned":true,"title":"Billing report","type":{"url":"https://claude.ai/artifact/Rp9naXUCj2xozpUkyQy19W","release":"1793735263-07c8"},"own_files":[],"type_files":["index.html"],"provisioned":true,"liveSubscription":"none","instructions":"Fill it in","instructions_chars":10});
            answer
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            answer
        };
        let input = json!({"type_url":"https://claude.ai/artifact/Rp9naXUCj2xozpUkyQy19W","title":"Billing report"});
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&call("t1", input.clone(), Value::Null));
        let shown = cards(seen.observe_claude(&result(
            "t1",
            made(json!({"auto_open":"at_create"})),
            false,
        )));
        // The link decodes to the id a file's publish reports for it, so both are one card.
        assert_eq!(shown[0].0.id, ID);
        assert!(shown[0].1);
        seen.observe_claude(&call("t2", json!({"file_path":"x"}), Value::Null));
        let filled = cards(seen.observe_claude(&result("t2", published(true), false)));
        assert_eq!((filled[0].0.revision, filled[0].1), (2, true));
        assert_eq!(seen.cards.len(), 1);

        // Asked to wait, it opens on its first write.
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&call("t1", input.clone(), Value::Null));
        let shown = cards(seen.observe_claude(&result(
            "t1",
            made(json!({"auto_open":"after_first_write"})),
            false,
        )));
        assert!(!shown[0].1);
        seen.observe_claude(&call("t2", json!({"file_path":"x"}), Value::Null));
        assert!(cards(seen.observe_claude(&result("t2", published(true), false)))[0].1);

        // A call repeated after it already made the page opens nothing, and loads nothing again.
        let mut seen = PublishedArtifacts::default();
        let made = made(json!({"already_created":true}));
        let (_, open, live) = run(&mut seen, "Artifact", input, made).unwrap();
        assert_eq!((open, live), (false, true));
    }

    #[test]
    fn a_link_carries_the_artifacts_id() {
        assert_eq!(link_id(URL).as_deref(), Some(ID));
        // Base 58 pads a small value with its zero digit, to the 22 digits a link always has.
        assert_eq!(
            link_id("https://claude.ai/artifact/1111111111111111111112").as_deref(),
            Some("00000000-0000-0000-0000-000000000001")
        );
        assert_eq!(
            link_id(&format!(
                "https://claude.ai/code/artifact/{}",
                ID.to_uppercase()
            ))
            .as_deref(),
            Some(ID)
        );
        // Past 128 bits, it names nothing.
        assert_eq!(
            link_id("https://claude.ai/artifact/zzzzzzzzzzzzzzzzzzzzzz"),
            None
        );
        assert_eq!(link_id("https://example.com/artifact/x"), None);
        // An id alone makes the same link, its zero digits included.
        for (id, url) in [
            (ID, URL),
            (
                "00000000-0000-0000-0000-000000000001",
                "https://claude.ai/artifact/1111111111111111111112",
            ),
            (DOC, DOC_URL),
        ] {
            assert_eq!(short_link(id).as_deref(), Some(url));
            assert!(valid_url(url));
            assert_eq!(artifact_id(&json!(id)).as_deref(), Some(id));
            assert_eq!(artifact_id(&json!(url)).as_deref(), Some(id));
        }
        assert_eq!(artifact_id(&json!("D6UUK2MDNtEQ65Mn61b3ax")), None);
        assert_eq!(artifact_id(&Value::Null), None);
    }

    #[test]
    fn only_the_parents_successful_publishes_and_opens_make_cards() {
        let mut seen = PublishedArtifacts::default();
        // A sub-agent's call, a failed call, an unknown call and other actions make none.
        seen.observe_claude(&call("child", json!({}), json!("agent")));
        assert!(seen
            .observe_claude(&result("child", published(false), false))
            .is_empty());
        seen.observe_claude(&call("failed", json!({}), Value::Null));
        assert!(seen
            .observe_claude(&result("failed", published(false), true))
            .is_empty());
        assert!(seen
            .observe_claude(&result("unknown", published(false), false))
            .is_empty());
        seen.observe_claude(&call("list", json!({"action":"list"}), Value::Null));
        assert!(seen
            .observe_claude(&result("list", json!({"artifacts":[],"total":4}), false))
            .is_empty());
        // A call of another Artifact tool makes none.
        seen.observe_claude(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"other","name":"ArtifactComments","input":{}}]}}));
        assert!(seen
            .observe_claude(&result("other", published(false), false))
            .is_empty());
        // An answer naming another site, or a malformed id, is refused.
        for answer in [
            json!({"url":"https://example.com/artifact/D6UUK2MDNtEQ65Mn61b3ax","artifact_id":ID}),
            json!({"url":URL,"artifact_id":"not-a-uuid"}),
            json!({"url":"https://claude.ai/artifact/short","artifact_id":ID}),
        ] {
            seen.observe_claude(&call("odd", json!({}), Value::Null));
            assert!(seen
                .observe_claude(&result("odd", answer, false))
                .is_empty());
        }
        assert!(!seen.has_artifacts());
        // A line answering two calls at once leaves its structured answer unattributed.
        seen.observe_claude(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"a","name":"Artifact","input":{}},{"type":"tool_use","id":"b","name":"Artifact","input":{}}]}}));
        let both = json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"a"},{"type":"tool_result","tool_use_id":"b"}]},"tool_use_result":published(false)});
        assert!(seen.observe_claude(&both).is_empty());
        // A result without a title gets one, on one line.
        seen.observe_claude(&call("untitled", json!({}), Value::Null));
        let untitled = cards(seen.observe_claude(&result(
            "untitled",
            json!({"url":URL,"artifact_id":ID.to_uppercase(),"title":"Two\nlines"}),
            false,
        )));
        assert_eq!(untitled[0].0.title, "Two lines");
        assert_eq!(untitled[0].0.id, ID);
    }

    fn mcp_call(id: &str, tool: &str, input: Value, parent: Value) -> Value {
        json!({"type":"assistant","parent_tool_use_id":parent,"message":{"content":[{"type":"tool_use","id":id,"name":format!("mcp__claude-artifacts__{tool}"),"input":input}]}})
    }
    /// An MCP tool's result: its answer as JSON in a text block, reported beside the result block
    /// and in it, as Claude Code 2.1.337 did.
    fn mcp_result(id: &str, answer: &Value, error: bool) -> Value {
        let text = json!([{"type":"text","text":answer.to_string()}]);
        json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":id,"is_error":error,"content":text}]},"tool_use_result":text})
    }
    // The answer Claude Code 2.1.337 gave for a real publish_files of a new page on 2026-12-06,
    // with this module's id and link, at the version it names.
    fn mcp_published(seq: u64) -> Value {
        json!({"contract":"0.0.0","favicon":"","folder_audience":"owner","history":["1796524848-9f7f"],"icon":"Chart","minContract":"0.0.0","own_file_count":5,"preferredContract":"0.2.103","read":"owner","seq":seq,"slug":ID,"title":"Agent Studio publish test","updated_at":"2026-12-06T02:40:48Z","url":URL,"version":"1796524848-9f7f","wake":{"reason":"no_address","state":"not_armed"}})
    }

    #[test]
    fn a_publish_through_the_mcp_server_makes_the_same_card() {
        let mut seen = PublishedArtifacts::default();
        let files = json!({"files":[{"as":"index.html","path":"C:\\Temp\\report\\index.html"}],"title":"Agent Studio publish test","icon":"chart"});
        assert!(seen
            .observe_claude(&mcp_call("t1", "publish_files", files, Value::Null))
            .is_empty());
        // A first publish makes the artifact and asks for it.
        let made = cards(seen.observe_claude(&mcp_result("t1", &mcp_published(1), false)));
        assert_eq!(
            made,
            vec![(
                PublishedArtifact {
                    id: ID.into(),
                    revision: 1,
                    url: URL.into(),
                    title: "Agent Studio publish test".into(),
                },
                true
            )]
        );
        assert!(seen.has_artifacts());
        // Each later version of it, by its slug or by an edit or a copied file, updates the same
        // card and asks for it again.
        for (id, tool, input) in [
            (
                "t2",
                "publish_version",
                json!({"slug":ID,"base_version":"1796524848-9f7f","content":"<!DOCTYPE html>"}),
            ),
            (
                "t3",
                "edit_version",
                json!({"slug":ID,"base_version":"1","edits":[{"old_text":"a","new_text":"b"}]}),
            ),
            (
                "t4",
                "copy_file",
                json!({"slug":ID,"base_version":"2","from_slug":"x","from_path":"a.png","as":"a.png"}),
            ),
            (
                "t5",
                "publish_files",
                json!({"slug":URL,"base_version":"3","files":[]}),
            ),
        ] {
            seen.observe_claude(&mcp_call(id, tool, input, Value::Null));
            let again = cards(seen.observe_claude(&mcp_result(id, &mcp_published(2), false)));
            assert_eq!(again.len(), 1, "{tool}");
            assert!(again[0].1, "{tool}");
        }
        assert_eq!(seen.cards.len(), 1);
        assert_eq!(seen.cards[0].revision, 5);
        // A result the CLI reports only in its block still makes the card.
        seen.observe_claude(&mcp_call(
            "t6",
            "publish_version",
            json!({"slug":ID}),
            Value::Null,
        ));
        let mut only_block = mcp_result("t6", &mcp_published(3), false);
        only_block
            .as_object_mut()
            .unwrap()
            .remove("tool_use_result");
        assert_eq!(cards(seen.observe_claude(&only_block))[0].0.revision, 6);
    }

    #[test]
    fn a_page_made_from_a_type_through_the_mcp_server_opens_once_filled() {
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&mcp_call(
            "t1",
            "create_from_type",
            json!({"slug":"2cd180e1-ecb6-5156-82c8-41224ae6346e","title":"Billing report"}),
            Value::Null,
        ));
        // As the server answered on 2026-12-05 for a type that keeps its pages in files.
        let made = json!({"slug":ID,"url":URL,"version":"1","title":"Billing report","content":{"index":"project/canvas.json","kept_in":"files"}});
        let shown = cards(seen.observe_claude(&mcp_result("t1", &made, false)));
        // The type's slug in its input is not the new artifact's: the card is the new one's, and
        // it waits for the page's first write to open, which a file copied in is not.
        assert_eq!((shown[0].0.id.as_str(), shown[0].1), (ID, false));
        for (id, tool, opens) in [
            ("t2", "copy_file", false),
            ("t3", "publish_files", true),
            ("t4", "copy_file", true),
        ] {
            seen.observe_claude(&mcp_call(id, tool, json!({"slug":ID}), Value::Null));
            let filled = cards(seen.observe_claude(&mcp_result(id, &mcp_published(2), false)));
            assert_eq!(filled[0].1, opens, "{id}");
        }
        // One whose answer says when it opens is opened as it says, and one of a type that keeps
        // its pages elsewhere opens as it is made.
        for answer in [
            json!({"slug":ID,"url":URL,"content":{"kept_in":"files"},"auto_open":"at_create"}),
            json!({"slug":ID,"url":URL,"content":{"kept_in":"database"}}),
            json!({"slug":ID,"url":URL}),
        ] {
            let mut seen = PublishedArtifacts::default();
            let input = json!({"slug":"x","title":"Billing report"});
            seen.observe_claude(&mcp_call("t1", "create_from_type", input, Value::Null));
            let shown = cards(seen.observe_claude(&mcp_result("t1", &answer, false)));
            assert!(shown[0].1, "{answer}");
            assert_eq!(shown[0].0.title, "Billing report");
        }
    }

    #[test]
    fn what_a_page_may_use_makes_a_version_that_opens_nothing() {
        let mut seen = PublishedArtifacts::default();
        let files = json!({"files":[{"as":"index.html","path":"C:\\Temp\\report\\index.html"}]});
        seen.observe_claude(&mcp_call("t1", "publish_files", files, Value::Null));
        assert!(cards(seen.observe_claude(&mcp_result("t1", &mcp_published(1), false)))[0].1);
        // As the server answered on 2026-12-25, with this module's id and link.
        let declared = json!({"appliedOver":"1796524848-9f7f","capabilities":{"db":{}},"contract":"0.2.112","favicon":"","folder_audience":"owner","history":["1796524853-8d71","1796524848-9f7f"],"icon":"Chart","minContract":"0.0.0","own_file_count":5,"preferredContract":"0.2.112","read":"owner","seq":2,"slug":ID,"title":"Agent Studio publish test","updated_at":"2026-12-06T02:40:53Z","url":URL,"version":"1796524853-8d71","wake":{"reason":"no_address","state":"not_armed"}});
        let declare = |seen: &mut PublishedArtifacts, id: &str, error: bool| {
            let input =
                json!({"slug":ID,"base_version":"1796524848-9f7f","capabilities":{"db":{}}});
            seen.observe_claude(&mcp_call(id, "declare_capabilities", input, Value::Null));
            seen.observe_claude(&mcp_result(id, &declared, error))
        };
        // A page that shows loads again, and does not follow this by itself: the version it has open may
        // use nothing. One its reader closed stays closed, as it shows nothing new.
        match &declare(&mut seen, "t2", false)[..] {
            [RunEvent::PublishedArtifact {
                published_artifact,
                open,
                live,
            }] => {
                assert_eq!(published_artifact.id, ID);
                assert_eq!(published_artifact.revision, 2);
                assert_eq!((*open, *live), (false, false));
            }
            other => panic!("{other:?}"),
        }
        // One refused declares nothing.
        assert!(declare(&mut seen, "t3", true).is_empty());
        assert_eq!(seen.cards[0].revision, 2);
        // A page made from a type goes on waiting for its first write.
        let mut seen = PublishedArtifacts::default();
        let input = json!({"slug":"x","title":"Billing report"});
        seen.observe_claude(&mcp_call("t1", "create_from_type", input, Value::Null));
        let made = json!({"slug":ID,"url":URL,"content":{"kept_in":"files"}});
        seen.observe_claude(&mcp_result("t1", &made, false));
        assert_eq!(declare(&mut seen, "t2", false).len(), 1);
        assert!(seen.waiting.contains(ID));
    }

    // The app's memory of titles is shared, so each test that reads one back has ids of its own.
    const DOC: &str = "3f2a6c58-9b1e-4d07-8c42-5e7d90a1b3c6";
    const DOC_URL: &str = "https://claude.ai/artifact/8oQ77SyVjsx1iauVYeYH5P";

    /// Runs a parent call to its answer, and tells the card it makes, whether it asks for the page
    /// and whether the page follows the change by itself.
    fn run(
        seen: &mut PublishedArtifacts,
        tool: &str,
        input: Value,
        answer: Value,
    ) -> Option<(PublishedArtifact, bool, bool)> {
        assert!(seen.observe_claude(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"call","name":tool,"input":input}]}})).is_empty());
        let mut events = seen.observe_claude(&result("call", answer, false));
        assert!(events.len() < 2);
        events.pop().map(|event| match event {
            RunEvent::PublishedArtifact {
                published_artifact,
                open,
                live,
            } => (published_artifact, open, live),
            _ => panic!("card"),
        })
    }
    /// An answer of the docs connector: JSON, then prose about it.
    fn document(answer: Value) -> Value {
        json!([{"type":"text","text":format!("{answer}\n\nOpen it NOW, before you fill any section.")}])
    }

    #[test]
    fn a_write_to_a_pages_store_asks_for_the_page_once() {
        // The answer Claude Code gave for a real write, and for a read, which changes nothing.
        let stored = |committed: bool| json!({"written":{"url":URL},"owned":true,"db_write":{"op":"str_replace","collection":"files","doc_id":"index.html","field":"text","committed":committed,"version":3}});
        let edit = json!({"action":"str_replace","url":URL,"collection":"files"});
        let mut seen = PublishedArtifacts::default();
        let read = json!({"db_read":{"op":"list","docs":[]}});
        assert!(run(&mut seen, STORE, json!({"action":"list","url":URL}), read).is_none());
        assert!(run(&mut seen, STORE, edit.clone(), stored(false)).is_none());
        let (card, open, live) = run(&mut seen, STORE, edit.clone(), stored(true)).unwrap();
        assert_eq!((card.id.as_str(), card.url.as_str()), (ID, URL));
        assert_eq!((card.revision, open, live), (1, true, true));
        // The page it shows follows the rest.
        assert!(run(&mut seen, STORE, edit.clone(), stored(true)).is_none());

        // Another page takes its place, and the next write brings it back.
        let other = "https://claude.ai/artifact/Uim1t7QoyLuurAYWq6bkE7";
        let publish = json!({"url":other,"title":"Another page"});
        assert!(run(&mut seen, TOOL, json!({"file_path":"x"}), publish).is_some());
        let (card, open, live) = run(&mut seen, STORE, edit.clone(), stored(true)).unwrap();
        assert_eq!((card.revision, open, live), (2, true, true));

        // So does a write after the reader wrote or answered, who may have closed it; a line of a
        // sub-agent's is not theirs.
        let message = |parent: Value| json!({"type":"user","isReplay":true,"parent_tool_use_id":parent,"message":{"role":"user","content":"Make it shorter"}});
        assert!(seen.observe_claude(&message(json!("agent"))).is_empty());
        assert!(run(&mut seen, STORE, edit.clone(), stored(true)).is_none());
        assert!(seen.observe_claude(&message(Value::Null)).is_empty());
        assert_eq!(
            run(&mut seen, STORE, edit.clone(), stored(true))
                .unwrap()
                .0
                .revision,
            3
        );
        assert!(run(&mut seen, STORE, edit.clone(), stored(true)).is_none());
        assert!(run(
            &mut seen,
            "AskUserQuestion",
            json!({}),
            json!({"answers":{}})
        )
        .is_none());
        assert!(run(&mut seen, STORE, edit, stored(true)).is_some());

        // Through the MCP server its input names the page, by id or link, whatever it answers.
        let written = json!([{"type":"text","text":"{\"results\":[{\"version\":4}]}"}]);
        for (tool, slug) in [("db_write", ID), ("db_str_replace", URL)] {
            let tool = format!("{SERVER}{tool}");
            let mut seen = PublishedArtifacts::default();
            let (card, open, live) =
                run(&mut seen, &tool, json!({"slug":slug}), written.clone()).unwrap();
            assert_eq!((card.id.as_str(), card.url.as_str()), (ID, URL));
            assert_eq!((open, live), (true, true));
            assert!(run(&mut seen, &tool, json!({"slug":"x"}), written.clone()).is_none());
        }
    }

    #[test]
    fn the_first_write_to_a_new_pages_store_opens_it() {
        const LINK: &str = "https://claude.ai/artifact/1111111111111111111112";
        let mut seen = PublishedArtifacts::default();
        let made = json!({"created_from_type":true,"url":LINK,"title":"Billing report","auto_open":"after_first_write"});
        let (_, open, _) = run(
            &mut seen,
            TOOL,
            json!({"type_url":"x","title":"Billing report"}),
            made,
        )
        .unwrap();
        assert!(!open);
        let stored = json!({"written":{"url":LINK},"db_write":{"op":"set","committed":true}});
        let (card, open, _) = run(&mut seen, STORE, json!({"action":"set"}), stored).unwrap();
        assert_eq!(
            (card.revision, card.title.as_str(), open),
            (2, "Billing report", true)
        );
    }

    #[test]
    fn a_document_opens_as_it_is_made_and_as_a_reply_first_edits_it() {
        let batch = format!("{DOCS}batch");
        let update = format!("{DOCS}update");
        let frame = json!({"slug":DOC,"url":DOC_URL,"artifactUrl":DOC_URL});
        // The answers of the docs connector on 2026-12-03, with made-up ids.
        let made = document(
            json!({"verdict":"allow","acks":[{"verdict":"allow","minted":"ba1245b4-cbfd"}],"created":{"verdict":"allow","minted":DOC,"bound":true},"frame":frame}),
        );
        let edited =
            document(json!({"verdict":"allow","rev":6,"session":"m0y0","xml":"<doc op='0'/>"}));
        let create = json!({"container":{"kind":"project","create":{"name":"Quarterly\nplan","doc":{"markdown":"# Quarterly plan"}}},"batch":[]});
        let edit = json!({"ref":{"object":"node","id":"d978499e-59b0"},"engine":"prose","container":{"kind":"project","id":DOC},"payload":{"ops":[]}});

        let mut seen = PublishedArtifacts::default();
        let (card, open, live) = run(&mut seen, &batch, create.clone(), made).unwrap();
        assert_eq!(
            (card.id.as_str(), card.url.as_str(), card.title.as_str()),
            (DOC, DOC_URL, "Quarterly plan")
        );
        assert_eq!((card.revision, open, live), (1, true, true));
        assert!(seen.has_artifacts());
        // It fills in place, so its sections ask for nothing more.
        assert!(run(&mut seen, &update, edit.clone(), edited.clone()).is_none());

        // A later reply's first edit asks for it once, under the name it was made with.
        let mut later = PublishedArtifacts::default();
        let (card, open, live) = run(&mut later, &update, edit.clone(), edited.clone()).unwrap();
        assert_eq!(
            (card.url.as_str(), card.title.as_str()),
            (DOC_URL, "Quarterly plan")
        );
        assert_eq!((card.revision, open, live), (1, true, true));
        assert!(run(&mut later, &update, edit.clone(), edited.clone()).is_none());

        // A refused edit, a comment, a read and a document that was not made ask for nothing.
        let comment =
            json!({"object":"utterance","container":{"kind":"project","id":DOC},"payload":{}});
        let comments = json!({"container":{"kind":"project","id":DOC},"batch":[{"verb":"create","object":"utterance"}]});
        let denied = document(json!({"verdict":"deny"}));
        for (tool, input, answer) in [
            ("update", edit.clone(), denied.clone()),
            ("create", comment, edited.clone()),
            ("batch", comments, edited.clone()),
            ("read", edit.clone(), edited.clone()),
            ("batch", create.clone(), denied),
            (
                "batch",
                create,
                document(json!({"created":{"verdict":"allow","minted":ID},"frame":frame})),
            ),
        ] {
            let mut seen = PublishedArtifacts::default();
            let tool = format!("{DOCS}{tool}");
            assert!(
                run(&mut seen, &tool, input.clone(), answer).is_none(),
                "{tool} {input}"
            );
        }
        // A batch that edits the document beside a comment does.
        let both = json!({"container":{"kind":"project","id":DOC},"batch":[{"verb":"create","object":"utterance"},{"verb":"update","ref":{"object":"node","id":"n"}}]});
        assert!(run(&mut PublishedArtifacts::default(), &batch, both, edited).is_some());
    }

    #[test]
    fn an_earlier_replys_card_names_a_page_the_app_no_longer_knows() {
        // As a chat reads after the app started again (`publishedHistory`).
        const PAGE: &str = "c4d81b7e-2f60-4a39-9e15-07b6d2f4a853";
        const LINK: &str = "https://claude.ai/artifact/RJpH4i4EDfCyrWcK6v6heS";
        const OTHER: &str = "https://claude.ai/artifact/Uim1t7QoyLuurAYWq6bkE7";
        let messages: Vec<crate::providers::ChatMessage> = serde_json::from_value(json!([
            {"role":"assistant","text":format!("Here it is.\n\n[Artifact on claude.ai: Plan — {LINK}]")},
            {"role":"assistant","text":format!("[Artifact on claude.ai: Quoted — {OTHER}]\n\nRenamed it.\n\n[Artifact on claude.ai: Plan — week 2 — {LINK}]\n\n[Artifact on claude.ai: Notes — https://example.com]")},
            {"role":"user","text":format!("[Artifact on claude.ai: Not this — {LINK}]")},
        ]))
        .unwrap();
        let mut seen = PublishedArtifacts::after(&messages);
        assert_eq!(seen.earlier.len(), 1);
        let patch = json!([{"type":"text","text":json!({"slug":PAGE,"url":LINK,"version":"2"}).to_string()}]);
        let (card, ..) = run(
            &mut seen,
            &format!("{SERVER}publish_files"),
            json!({"slug":PAGE,"mode":"patch","files":[]}),
            patch,
        )
        .unwrap();
        assert_eq!(card.title, "Plan — week 2");
        assert!(!titles().contains_key(PAGE));
    }

    #[test]
    fn only_the_mcp_servers_successful_publishes_make_cards() {
        let mut seen = PublishedArtifacts::default();
        let none = |seen: &mut PublishedArtifacts, tool: &str, parent: Value, answer: Value| {
            seen.observe_claude(&mcp_call("c", tool, json!({}), parent));
            seen.observe_claude(&mcp_result("c", &answer, false))
                .is_empty()
        };
        // Reading, listing or guiding names an artifact without publishing it.
        for tool in ["get_artifact", "read_artifact", "list_artifacts", "guide"] {
            assert!(
                none(&mut seen, tool, Value::Null, mcp_published(1)),
                "{tool}"
            );
        }
        // A sub-agent's publish, and an answer naming another artifact than its link, make none.
        assert!(none(
            &mut seen,
            "publish_files",
            json!("agent"),
            mcp_published(1)
        ));
        let mut other = mcp_published(1);
        other["slug"] = "00000000-0000-0000-0000-000000000001".into();
        assert!(none(&mut seen, "publish_files", Value::Null, other));
        // Nor does a failed publish, or an answer whose text is no JSON object.
        seen.observe_claude(&mcp_call("f", "publish_files", json!({}), Value::Null));
        assert!(seen
            .observe_claude(&mcp_result("f", &mcp_published(1), true))
            .is_empty());
        seen.observe_claude(&mcp_call("t", "publish_files", json!({}), Value::Null));
        let text = json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"t","content":[{"type":"text","text":URL}]}]},"tool_use_result":[{"type":"text","text":URL}]});
        assert!(seen.observe_claude(&text).is_empty());
        assert!(!seen.has_artifacts());
    }

    #[test]
    fn a_publish_answered_without_a_title_keeps_the_one_the_page_had() {
        // Pages no other test names, since the titles this app has seen outlive a reply.
        const PAGE: &str = "5b0c7e2e-4c1a-4d2b-9f3e-6a7b8c9d0e1f";
        const LINK: &str = "https://claude.ai/artifact/CF6mZddQQQndpLNYwPcMR8";
        let answer = |page: &str, link: &str, title: Option<&str>| {
            let mut answer = json!({"slug":page,"url":link,"version":"2","seq":2});
            if let Some(title) = title {
                answer["title"] = title.into();
            }
            answer
        };
        let patch = json!({"slug":PAGE,"base_version":"1","mode":"patch","files":[]});
        // A reply that reads the page before patching it, whose answer names no title, as each
        // patch of claude-artifacts' publish_files did on 2026-12-05.
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&mcp_call(
            "r",
            "get_artifact",
            json!({"slug":PAGE}),
            Value::Null,
        ));
        let read = answer(PAGE, LINK, Some("Pixel Looks"));
        assert!(seen
            .observe_claude(&mcp_result("r", &read, false))
            .is_empty());
        seen.observe_claude(&mcp_call("p", "publish_files", patch.clone(), Value::Null));
        let patched =
            cards(seen.observe_claude(&mcp_result("p", &answer(PAGE, LINK, None), false)));
        assert_eq!(patched[0].0.title, "Pixel Looks");
        // So does a list of the user's artifacts, through either tool.
        for (tool, title) in [(TOOL, "Pixel Looks 2"), ("list_artifacts", "Pixel Looks")] {
            let list =
                json!({"artifacts":[{"url":LINK,"title":title},{"title":"No link"}],"total":2});
            let (name, list) = match tool {
                TOOL => (TOOL.to_string(), list),
                _ => (
                    format!("{SERVER}{tool}"),
                    json!([{"type":"text","text":list.to_string()}]),
                ),
            };
            assert!(run(&mut seen, &name, json!({"action":"list"}), list).is_none());
            assert_eq!(titles()[PAGE], title);
        }
        // A later reply's patch keeps it without reading; a title its call gives replaces it.
        let mut later = PublishedArtifacts::default();
        later.observe_claude(&mcp_call("p", "publish_files", patch, Value::Null));
        let kept = cards(later.observe_claude(&mcp_result("p", &answer(PAGE, LINK, None), false)));
        assert_eq!(kept[0].0.title, "Pixel Looks");
        let renamed = json!({"slug":PAGE,"title":"Pixel looks, night\nand day","files":[]});
        later.observe_claude(&mcp_call("t", "publish_files", renamed, Value::Null));
        let named = cards(later.observe_claude(&mcp_result("t", &answer(PAGE, LINK, None), false)));
        assert_eq!(named[0].0.title, "Pixel looks, night and day");
        assert_eq!(titles()[PAGE], "Pixel looks, night and day");
        // A page this app never saw named reads as untitled.
        let (other, other_link) = (
            "9d8c7b6a-5f4e-4d3c-8b2a-1f0e9d8c7b6a",
            "https://claude.ai/artifact/LTNvSXpHLMNv2Y8eDstSVw",
        );
        later.observe_claude(&mcp_call(
            "u",
            "edit_version",
            json!({"slug":other}),
            Value::Null,
        ));
        let untitled =
            cards(later.observe_claude(&mcp_result("u", &answer(other, other_link, None), false)));
        assert_eq!(untitled[0].0.title, "Untitled artifact");
    }

    #[test]
    fn knows_the_mcp_servers_artifact_tools_and_answers() {
        for (tool, action) in [
            ("publish_files", Some("publish")),
            ("create_from_type", Some("publish")),
            ("get_artifact", Some("read")),
            ("list_artifacts", Some("list")),
            ("db_str_replace", Some("write_db")),
            ("reply_shared_comment", Some("reply")),
            ("guide", None),
            ("upload_asset", None),
        ] {
            let name = format!("mcp__claude-artifacts__{tool}");
            assert_eq!(mcp_tool_action(&name), action, "{tool}");
            assert_eq!(is_artifact_tool(&name), action.is_some(), "{tool}");
        }
        assert!(is_artifact_tool("Artifact") && is_artifact_tool("ArtifactData"));
        assert!(!is_artifact_tool("mcp__other__publish_files") && !is_artifact_tool("Read"));
        assert_eq!(mcp_tool_action("ArtifactComments"), None);
        // A built-in tool's answer is its own; an MCP tool's is the JSON its text holds, from
        // its structured content first.
        let built_in = published(false);
        assert_eq!(
            answer("Artifact", &built_in, &Value::Null).as_deref(),
            Some(&built_in)
        );
        let name = "mcp__claude-artifacts__get_artifact";
        let text = json!([{"type":"image"},{"type":"text","text":"Read it"},{"type":"text","text":"{\"url\":\"u\"}"}]);
        assert_eq!(
            answer(name, &text, &Value::Null).as_deref(),
            Some(&json!({"url":"u"}))
        );
        assert_eq!(
            answer(name, &Value::Null, &json!({"content":text})).as_deref(),
            Some(&json!({"url":"u"}))
        );
        let structured = json!({"content":text,"structuredContent":{"url":"s"}});
        assert_eq!(
            answer(name, &structured, &Value::Null).as_deref(),
            Some(&json!({"url":"s"}))
        );
        assert_eq!(answer(name, &json!("[1]"), &Value::Null), None);
    }

    #[test]
    fn knows_claude_ai_artifact_links() {
        assert!(valid_url(URL));
        assert!(valid_url(&format!("https://claude.ai/code/artifact/{ID}")));
        for url in [
            "http://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax",
            "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3a0",
            "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax?x=1",
            "https://claude.ai/code/artifact/not-a-uuid",
            "https://claude.ai.example.com/artifact/D6UUK2MDNtEQ65Mn61b3ax",
        ] {
            assert!(!valid_url(url), "{url}");
        }
    }
}
