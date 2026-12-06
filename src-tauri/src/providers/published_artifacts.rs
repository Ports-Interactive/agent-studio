//! Artifacts a Claude reply publishes to claude.ai with Claude Code's own Artifact tools
//! (requested 2026-10-21, in place of Agent Studio's show_artifact for Claude chats). A headless
//! CLI offers those tools only when its launch sets `CLAUDE_CODE_ARTIFACT` (`ENV`), and publishes
//! with its own claude.ai login, so Agent Studio reads no credential. The reply keeps a card for
//! each artifact its parent calls published or opened, from the call's structured result: the
//! artifact's id, link and title, never the page. A new artifact and an open call also ask the
//! window that runs the reply to open the link, as the CLI's terminal opens the browser. A Claude
//! chat publishes its pages by default and works on top of them (`artifacts::guidance`). Each
//! reply counts its own revisions from one, so a later reply's card can read revision 1 of an
//! artifact already at 3 (`newestPage` in `src/lib/side-panels.ts`).
//!
//! Claude Code also serves a login these tools as the claude-artifacts MCP server, and then bars
//! its built-in Artifact tool (`isBuiltInArtifactBarredForThisLogin`): this computer's login had
//! only the server's tools from 2.1.337 on 2026-12-05, and its chats' pages made no card until
//! this module read them too (`SERVER`). Their answers carry the built-in tool's fields as JSON in
//! a text block, and the call itself says whether it made the artifact, as the CLI's own summary
//! of the pages a conversation created or updated reads it.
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
/// The prefix of the claude-artifacts MCP server's tools, which take the built-in tools' place.
const SERVER: &str = "mcp__claude-artifacts__";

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
    matches!(name, "Artifact" | "ArtifactComments" | "ArtifactData")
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
        Value::String(text) => serde_json::from_str::<Value>(text)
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

/// A parent call that has not finished.
struct Call {
    /// What it asked for, as the built-in tool names it.
    action: String,
    /// A call of the MCP server, whose text holds its answer.
    mcp: bool,
    /// What a publishing call of the MCP server makes, which its answer leaves out.
    made: Option<Made>,
    /// The title its input gives the artifact.
    title: Option<String>,
}

/// The titles of the artifacts this app has seen named, by id, while it runs: a publish of a page
/// that exists in patch mode answers without one (each of the 8 such answers in this computer's
/// chats of 2026-12-05), so its card takes the title the page had, from that reply's earlier
/// calls or from an earlier reply's, rather than reading "Untitled artifact".
fn titles() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    static TITLES: std::sync::OnceLock<std::sync::Mutex<HashMap<String, String>>> =
        std::sync::OnceLock::new();
    TITLES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
/// What a publishing call of the claude-artifacts MCP server makes, by its tool and input, as
/// Claude Code tells a page it created from one it updated.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    /// A new artifact: publish_version or publish_files without a slug.
    New,
    /// A new artifact made from a type, which stays empty until its first write.
    FromType,
    /// A new version of an artifact that already exists.
    Update,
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
    if let Some(id) = url.strip_prefix("https://claude.ai/artifact/") {
        return id.len() == 22
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() && !b"0OIl".contains(&b));
    }
    url.strip_prefix("https://claude.ai/code/artifact/")
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok() && id.len() == 36)
}

/// The id an artifact's link carries: the UUID itself under `/code`, or written in base 58 in a
/// short link. Claude Code reports no `artifact_id` for a page it made from an Artifact type
/// (2.1.308 and 2.1.317), only the link.
fn link_id(url: &str) -> Option<String> {
    if let Some(short) = url.strip_prefix("https://claude.ai/artifact/") {
        const DIGITS: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
        let mut value = 0u128;
        for byte in short.bytes() {
            let digit = DIGITS.iter().position(|digit| *digit == byte)?;
            value = value.checked_mul(58)?.checked_add(digit as u128)?;
        }
        return Some(uuid::Uuid::from_u128(value).to_string());
    }
    url.strip_prefix("https://claude.ai/code/artifact/")
        .map(str::to_ascii_lowercase)
}

/// The cards of one reply, from its parent's calls of the artifact tools.
#[derive(Default)]
pub struct PublishedArtifacts {
    /// Each parent call by id, with what it asked for.
    calls: HashMap<String, Call>,
    cards: Vec<PublishedArtifact>,
    /// Pages made from an Artifact type that open on their first write, so the reader does not
    /// first see them empty.
    opens_on_write: HashSet<String>,
}
impl PublishedArtifacts {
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
        let Some(blocks) = value["message"]["content"].as_array() else {
            return vec![];
        };
        if value["type"] == "assistant" {
            for block in blocks {
                if block["type"] != "tool_use" {
                    continue;
                }
                let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
                    continue;
                };
                let input = &block["input"];
                let call = match name.strip_prefix(SERVER) {
                    None if name == TOOL => Call {
                        action: input["action"].as_str().unwrap_or("publish").into(),
                        mcp: false,
                        made: None,
                        title: None,
                    },
                    Some(tool) if mcp_action(tool) == Some("publish") => {
                        // A publish without the slug of an artifact makes one.
                        let new = match &input["slug"] {
                            Value::Null => true,
                            Value::String(slug) => slug.is_empty(),
                            _ => false,
                        };
                        let made = match tool {
                            "create_from_type" => Made::FromType,
                            "publish_version" | "publish_files" if new => Made::New,
                            _ => Made::Update,
                        };
                        Call {
                            action: "publish".into(),
                            mcp: true,
                            made: Some(made),
                            // A type's slug and title are the type's, not its new page's.
                            title: (made != Made::FromType)
                                .then(|| input["title"].as_str().and_then(one_line))
                                .flatten(),
                        }
                    }
                    // A read names the artifact's title, which a later publish may leave out.
                    Some(tool) if mcp_action(tool) == Some("read") => Call {
                        action: "read".into(),
                        mcp: true,
                        made: None,
                        title: None,
                    },
                    _ => continue,
                };
                self.calls.insert(id.into(), call);
            }
            return vec![];
        }
        // Each result line answers one call; the structured answer belongs to that one alone.
        let results: Vec<_> = blocks
            .iter()
            .filter(|b| b["type"] == "tool_result")
            .collect();
        if value["type"] != "user" || results.len() != 1 {
            return vec![];
        }
        let block = results[0];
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
        // An MCP tool answers with JSON in its text.
        let mut answer = if call.mcp {
            match mcp_answer(result).or_else(|| mcp_answer(&block["content"])) {
                Some(answer) => Cow::Owned(answer),
                None => return vec![],
            }
        } else {
            Cow::Borrowed(result)
        };
        if call.action == "read" {
            if let (Some((id, _)), Some(title)) =
                (named(&answer), answer["title"].as_str().and_then(one_line))
            {
                titles().insert(id, title);
            }
            return vec![];
        }
        // It leaves to its call whether it made the artifact and that a page made from a type
        // opens once it is filled.
        if let Some(made) = call.made {
            let answer = answer.to_mut();
            if answer.get("updated").is_none() {
                answer["updated"] = (made == Made::Update).into();
            }
            if made == Made::FromType && answer.get("auto_open").is_none() {
                answer["auto_open"] = "after_first_write".into();
            }
        }
        self.card(&call.action, &answer, call.title)
            .into_iter()
            .collect()
    }
    fn card(&mut self, action: &str, result: &Value, asked: Option<String>) -> Option<RunEvent> {
        let (id, url) = named(result)?;
        // A new artifact opens, as the CLI's own first publish does; so does an open call. One made
        // from a type may ask to open on its first write instead, and one that already existed
        // is not new.
        let open = match action {
            "publish" if result["auto_open"] == "after_first_write" => {
                self.opens_on_write.insert(id.clone());
                false
            }
            "publish" if result["already_created"] == true => false,
            "publish" => result["updated"] != true || self.opens_on_write.remove(&id),
            "open" if result["opened"] == true => true,
            _ => return None,
        };
        // The title the answer names, else the one the call asked for, else the one the artifact
        // had when this app last saw it named.
        let title = match result["title"].as_str().and_then(one_line).or(asked) {
            Some(title) => {
                titles().insert(id.clone(), title.clone());
                title
            }
            None => titles()
                .get(&id)
                .cloned()
                .unwrap_or_else(|| "Untitled artifact".into()),
        };
        let index = self.cards.iter().position(|card| card.id == id);
        let card = PublishedArtifact {
            revision: index.map_or(1, |i| self.cards[i].revision + 1),
            id,
            url: url.into(),
            title: title.into(),
        };
        match index {
            Some(i) => self.cards[i] = card.clone(),
            None => self.cards.push(card.clone()),
        }
        Some(RunEvent::PublishedArtifact {
            published_artifact: card,
            open,
        })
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
                } => (published_artifact, open),
                _ => panic!("card"),
            })
            .collect()
    }

    #[test]
    fn a_publish_makes_a_card_that_a_new_artifact_opens() {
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
        // Publishing it again updates the same card and opens nothing; opening it opens it.
        seen.observe_claude(&call(
            "t2",
            json!({"action":"publish","file_path":"x"}),
            Value::Null,
        ));
        let again = cards(seen.observe_claude(&result("t2", published(true), false)));
        assert_eq!((again[0].0.revision, again[0].1), (2, false));
        seen.observe_claude(&call("t3", json!({"action":"open","url":URL}), Value::Null));
        let opened = cards(seen.observe_claude(&result(
            "t3",
            json!({"opened":true,"url":URL,"artifact_id":ID,"title":"Agent Studio publish test","owned":true}),
            false,
        )));
        assert_eq!((opened[0].0.revision, opened[0].1), (3, true));
        // The structured answer is the event's only source: the event names nothing else.
        let event = serde_json::to_value(RunEvent::PublishedArtifact {
            published_artifact: opened[0].0.clone(),
            open: false,
        })
        .unwrap();
        assert_eq!(
            event,
            json!({"kind":"publishedartifact","publishedArtifact":{"id":ID,"revision":3,"url":URL,"title":"Agent Studio publish test"}})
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
        assert_eq!((filled[0].0.revision, filled[0].1), (2, false));
        assert_eq!(seen.cards.len(), 1);

        // Asked to wait, it opens on its first write, once.
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&call("t1", input.clone(), Value::Null));
        let shown = cards(seen.observe_claude(&result(
            "t1",
            made(json!({"auto_open":"after_first_write"})),
            false,
        )));
        assert!(!shown[0].1);
        for (id, opens) in [("t2", true), ("t3", false)] {
            seen.observe_claude(&call(id, json!({"file_path":"x"}), Value::Null));
            let filled = cards(seen.observe_claude(&result(id, published(true), false)));
            assert_eq!(filled[0].1, opens);
        }

        // A call repeated after it already made the page opens nothing.
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&call("t1", input, Value::Null));
        let again =
            cards(seen.observe_claude(&result("t1", made(json!({"already_created":true})), false)));
        assert!(!again[0].1);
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
        // A first publish, without a slug, makes the artifact, which opens.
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
        // card and opens nothing.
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
            assert!(!again[0].1, "{tool}");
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
        let made = json!({"slug":ID,"url":URL,"version":"1","title":"Billing report"});
        let shown = cards(seen.observe_claude(&mcp_result("t1", &made, false)));
        // The type's slug in its input is not the new artifact's: the card is the new one's, and
        // it waits for the page's first write to open.
        assert_eq!((shown[0].0.id.as_str(), shown[0].1), (ID, false));
        for (id, opens) in [("t2", true), ("t3", false)] {
            seen.observe_claude(&mcp_call(
                id,
                "publish_files",
                json!({"slug":ID,"files":[]}),
                Value::Null,
            ));
            let filled = cards(seen.observe_claude(&mcp_result(id, &mcp_published(2), false)));
            assert_eq!(filled[0].1, opens);
        }
        // One whose answer says when it opens is opened as it says.
        let mut seen = PublishedArtifacts::default();
        seen.observe_claude(&mcp_call(
            "t1",
            "create_from_type",
            json!({"slug":"x"}),
            Value::Null,
        ));
        let at_create =
            json!({"slug":ID,"url":URL,"title":"Billing report","auto_open":"at_create"});
        assert!(cards(seen.observe_claude(&mcp_result("t1", &at_create, false)))[0].1);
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
