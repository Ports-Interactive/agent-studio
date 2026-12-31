//! Typed reads of the saved workspace (chat_files.rs), for commands that need only the account
//! registry or a few fields of a conversation. Deserializing into these types lets serde skip
//! everything else, chiefly conversation history, without building a `Value` tree of it.
//!
//! A workspace that still holds its conversations itself is read whole for any of this, so the
//! registry is kept in memory as the file holds it. Until 2026-12-07 every lookup of an account read
//! the file again: 907 MB by then, for 0.8 seconds and as much memory each time. The two dozen
//! account checks of a start did so at once, which took 23 GB, and each message sent did three or
//! four times over before its CLI started (docs/standards/performance.md).
use crate::chat_files::{Found, WORKSPACE};
use crate::parts::Split;
use crate::protocol::plan::{self, Plans, Step};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{value::RawValue, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// The whole file of a workspace that holds its conversations itself. It has no size limit: a
/// reader that stopped short would silently drop the conversations past its bound and report the
/// file as unreadable.
fn bytes(root: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(root.join("workspace.json"))
}

/// What tells a workspace file from the one that replaces it: its size and when it was written.
type Stamp = (u64, SystemTime);

fn stamp(root: &Path) -> Option<Stamp> {
    let file = std::fs::metadata(root.join("workspace.json")).ok()?;
    Some((file.len(), file.modified().ok()?))
}

/// The registry of each app data folder's workspace file, with the file it came from. The app has
/// one such folder, and its tests many.
static FLEETS: Mutex<BTreeMap<PathBuf, (Stamp, Value)>> = Mutex::new(BTreeMap::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the registry of the workspace file in `root`, which was just written or read.
pub fn keep_fleet(root: &Path, fleet: Option<&Value>) {
    if let Some(stamp) = stamp(root) {
        let fleet = fleet.cloned().unwrap_or_default();
        lock(&FLEETS).insert(root.into(), (stamp, fleet));
    }
}

/// The registry kept for `root`, while its file is the one it came from.
fn kept_fleet(root: &Path) -> Option<Value> {
    let stamp = stamp(root)?;
    let fleets = lock(&FLEETS);
    let (from, fleet) = fleets.get(root)?;
    (*from == stamp).then(|| fleet.clone())
}

/// The computer and account registry (`fleet`) as saved in `root`'s workspace file.
pub fn fleet(root: &Path, missing: &str, unreadable: &str) -> Result<Value, String> {
    #[derive(Deserialize)]
    struct Saved {
        #[serde(default)]
        fleet: Value,
    }
    // The first of the lookups that come at once reads the file for all of them.
    static READING: Mutex<()> = Mutex::new(());
    if let Some(fleet) = kept_fleet(root) {
        return Ok(fleet);
    }
    let _reading = lock(&READING);
    if let Some(fleet) = kept_fleet(root) {
        return Ok(fleet);
    }
    let read = stamp(root);
    let fleet = match WORKSPACE.read(root) {
        Ok(Found::Listed(mut listed)) => listed.rest.remove("fleet").unwrap_or_default(),
        Ok(Found::Whole) => {
            let bytes = bytes(root).map_err(|_| missing)?;
            parse::<Saved>(&bytes)
                .map(|saved| saved.fleet)
                .ok_or(unreadable)?
        }
        Ok(Found::Nothing) => return Err(missing.into()),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
            return Err(unreadable.into())
        }
        Err(_) => return Err(missing.into()),
    };
    // A file replaced meanwhile is read again by the next lookup.
    if read.is_some() && read == stamp(root) {
        keep_fleet(root, Some(&fleet));
    }
    Ok(fleet)
}

/// The fields of a saved conversation that commands check requests against. Messages keep
/// only their role, status and run; their content is skipped.
#[derive(Deserialize)]
pub struct Conversation {
    #[serde(default)]
    pub id: Value,
    #[serde(default, rename = "historyRevision")]
    pub history_revision: Value,
    #[serde(default)]
    pub settings: Value,
    #[serde(default)]
    pub location: Value,
    #[serde(default)]
    pub worktree: Value,
    pub messages: Option<Vec<Message>>,
}
#[derive(Deserialize)]
pub struct Message {
    #[serde(default)]
    pub role: Value,
    #[serde(default)]
    pub status: Value,
    #[serde(default, rename = "runId")]
    pub run_id: Value,
}
/// The saved conversation of this id, or `None` without one that can be read.
pub fn conversation(root: &Path, id: &str) -> Option<Conversation> {
    if WORKSPACE.is_whole(root) {
        return conversations(&bytes(root).ok()?)?
            .into_iter()
            .find(|conversation| conversation.id == id);
    }
    serde_json::from_str(&WORKSPACE.find(root, id).ok()??).ok()
}
/// The text of a saved conversation, or `None` without one that can be read.
pub fn text(root: &Path, id: &str) -> Option<String> {
    WORKSPACE.find(root, id).ok()?
}
/// What `T` has of the saved conversation of this id, or `None` without one that can be read.
pub fn read<T: DeserializeOwned>(root: &Path, id: &str) -> Option<T> {
    if !WORKSPACE.is_whole(root) {
        return serde_json::from_str(&WORKSPACE.find(root, id).ok()??).ok();
    }
    #[derive(Deserialize)]
    struct Saved {
        #[serde(default)]
        conversations: Vec<Value>,
    }
    let all = parse::<Saved>(&bytes(root).ok()?)?.conversations;
    let own = all.into_iter().find(|own| own["id"] == id)?;
    serde_json::from_value(own).ok()
}
/// The plans the replies of a saved conversation made. A reply is passed over but for its plan. Until 2.0.3 one whose
/// agent changed tasks of an earlier reply told of none: after it nobody knows how those before it stand.
pub fn plans(root: &Path, id: &str) -> Option<Plans> {
    #[derive(Deserialize)]
    struct Planned<'a> {
        #[serde(borrow, default)]
        messages: Vec<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct Reply {
        plan: Option<Plan>,
    }
    #[derive(Deserialize)]
    struct Plan {
        steps: Vec<Step>,
    }
    #[derive(Deserialize)]
    struct Work {
        #[serde(default)]
        blocks: Vec<Block>,
    }
    #[derive(Deserialize)]
    struct Block {
        tool: Option<Call>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Call {
        name: String,
        status: String,
        parent_id: Option<String>,
    }
    /// Whether its own agent changed a task, rather than one that helps it, or in vain.
    fn changed_tasks(reply: &str) -> bool {
        let is_named = reply.contains(r#""name":"TaskUpdate""#);
        let work = is_named.then(|| serde_json::from_str::<Work>(reply).ok());
        let blocks = work.flatten().map(|work| work.blocks).unwrap_or_default();
        let mut calls = blocks.into_iter().filter_map(|block| block.tool);
        calls.any(|call| {
            call.name == "TaskUpdate" && call.status == "complete" && call.parent_id.is_none()
        })
    }
    let text = WORKSPACE.find(root, id).ok()??;
    let chat: Planned = serde_json::from_str(&text).ok()?;
    let mut plans = Plans::new();
    for message in chat.messages {
        let reply = serde_json::from_str::<Reply>(message.get()).ok();
        match reply.and_then(|reply| reply.plan) {
            Some(plan) if plan.steps.is_empty() => {}
            Some(own) => {
                plan::replace(&mut plans, &own.steps);
                plans.push(own.steps.into());
            }
            None if changed_tasks(message.get()) => plans.clear(),
            None => {}
        }
    }
    Some(plans)
}
/// The title of a saved conversation.
pub fn title(root: &Path, id: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Titled {
        title: Option<String>,
    }
    let titled: Titled = serde_json::from_str(&WORKSPACE.find(root, id).ok()??).ok()?;
    titled.title
}
/// The chat whose agent started a saved conversation, if one did. None for one that is not saved.
pub fn starter(root: &Path, id: &str) -> Option<Option<String>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Started {
        started_by: Option<By>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct By {
        chat_id: String,
    }
    let started: Started = serde_json::from_str(&WORKSPACE.find(root, id).ok()??).ok()?;
    Some(started.started_by.map(|by| by.chat_id))
}
/// The ids of the saved conversations.
pub fn ids(root: &Path) -> HashSet<String> {
    match WORKSPACE.read(root) {
        Ok(Found::Listed(listed)) => listed.chats.into_iter().map(|chat| chat.id).collect(),
        Ok(Found::Whole) => bytes(root)
            .ok()
            .and_then(|bytes| conversations(&bytes))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|conversation| conversation.id.as_str().map(String::from))
            .collect(),
        _ => HashSet::new(),
    }
}
/// The ids of the saved conversations, each with whether its file is gone for now. `None` unless their list could be
/// read: whoever it did not name then must never pass for deleted.
pub fn named(root: &Path) -> Option<HashMap<String, bool>> {
    let listed = match WORKSPACE.read(root).ok()? {
        Found::Listed(listed) => listed,
        Found::Whole => {
            // One that holds no such list tells of nobody, whatever else it is.
            #[derive(Deserialize)]
            struct Saved {
                version: u64,
                conversations: Vec<Conversation>,
            }
            let saved: Saved = parse(&bytes(root).ok()?)?;
            if saved.version >= crate::chat_files::VERSION {
                return None;
            }
            let ids = saved.conversations.into_iter();
            let ids = ids.map(|own| own.id.as_str().map(String::from));
            return ids.map(|id| Some((id?, false))).collect();
        }
        Found::Nothing => return None,
    };
    let gone = listed.missing().map(|id| (id.to_owned(), true));
    let mut named: HashMap<String, bool> = gone.collect();
    named.extend(listed.chats.into_iter().map(|chat| (chat.id, false)));
    Some(named)
}
/// Hands the text of every saved conversation to `visit`, and returns everything else the workspace
/// holds. `None` unless all of it could be read: what was not must never pass for gone.
pub fn each(root: &Path, mut visit: impl FnMut(&str)) -> Option<Map<String, Value>> {
    if WORKSPACE.is_whole(root) {
        let file: Split = parse(&bytes(root).ok()?)?;
        for conversation in &file.conversations {
            visit(conversation.get());
        }
        return Some(file.rest);
    }
    WORKSPACE.each(root, visit).ok()?
}
/// The conversations of a workspace file's contents, or `None` if it is unreadable.
fn conversations(bytes: &[u8]) -> Option<Vec<Conversation>> {
    #[derive(Deserialize)]
    struct Saved {
        conversations: Option<Vec<Conversation>>,
    }
    parse::<Saved>(bytes).map(|saved| saved.conversations.unwrap_or_default())
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    // Skipped strings are not decoded, but a file with invalid text anywhere stays unreadable.
    std::str::from_utf8(bytes).ok()?;
    serde_json::from_slice(bytes).ok()
}

/// Looks for what no saved chat names any more, such as the images of deleted ones. Each reads
/// every chat, and what is found goes only once it is an hour old, so once an hour is enough.
pub struct Sweep(Mutex<Option<Instant>>);
impl Default for Sweep {
    fn default() -> Self {
        Self::new()
    }
}
impl Sweep {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }
    /// Whether to look now.
    pub fn due(&self, now: Instant) -> bool {
        let mut last = lock(&self.0);
        let due = last.is_none_or(|last| now.duration_since(last) >= Duration::from_secs(3600));
        if due {
            *last = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn saved(workspace: &Value) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("workspace.json"),
            serde_json::to_vec(workspace).unwrap(),
        )
        .unwrap();
        root
    }
    // Written by the app, keys are sorted, so conversations come before the registry.
    fn workspace() -> Value {
        json!({
            "conversations": [
                {"id": "chat", "historyRevision": 3, "settings": {"provider": "claude", "connectionId": "one"},
                 "location": {"computerId": "host", "environmentId": "env", "path": "/project"},
                 "messages": [
                    {"id": "m1", "role": "user", "status": "complete",
                     "blocks": [{"type": "markdown", "text": "{\"fleet\":{\"connections\":[]}} \\\" \u{1F600}"}]},
                    {"id": "m2", "role": "assistant", "status": "running", "runId": "run",
                     "fileChanges": {"edits": [{"id": "e", "files": [{"path": "a", "kind": "added",
                        "hunks": [{"oldStart": 0, "oldLines": 0, "newStart": 1, "newLines": 1, "lines": ["+\"fleet\": 1e300"]}]}]}],
                        "limited": false, "revision": 1},
                     "settings": {"fleet": {"connections": [{"id": "nested"}]}}}
                 ]},
                {"id": "standalone", "settings": {}, "title": "No messages"}
            ],
            "fleet": {
                "accounts": [{"id": "a", "provider": "codex"}],
                "computers": [{"id": "host", "name": "Host"}],
                "connections": [{"id": "one", "accountId": "a", "environmentId": "env", "profile": "isolated"}],
                "environments": [{"id": "env", "computerId": "host", "platform": "windows"}]
            },
            "preferences": {},
            "version": 3
        })
    }

    #[test]
    fn reads_the_registry_a_whole_parse_would_find_without_history() {
        let workspace = workspace();
        let root = saved(&workspace);
        let whole: Value =
            serde_json::from_slice(&std::fs::read(root.path().join("workspace.json")).unwrap())
                .unwrap();
        let fleet = super::fleet(root.path(), "missing", "unreadable").unwrap();
        assert_eq!(fleet, whole["fleet"]);
        assert_eq!(fleet["connections"][0]["id"], "one");
        let bare = saved(&json!({"version": 3, "conversations": []}));
        assert_eq!(
            super::fleet(bare.path(), "missing", "unreadable"),
            Ok(Value::Null)
        );
    }

    #[test]
    fn unreadable_files_stay_unreadable() {
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(
            super::fleet(empty.path(), "missing", "unreadable"),
            Err("missing".into())
        );
        let text = serde_json::to_string(&workspace()).unwrap();
        // Files a whole-file parse rejected, most damaged only in history the typed reads skip.
        let mut undecodable = text.clone().into_bytes();
        undecodable[text.find("No messages").unwrap()] = 0xff;
        for broken in [
            text.as_bytes()[..text.len() - 1].to_vec(),
            text.replace("\"id\":\"m1\"", "\"id\":m1").into_bytes(),
            text.replace("No messages", "No \\x messages").into_bytes(),
            text.replace("No messages", "No\u{1}messages").into_bytes(),
            undecodable,
            format!("{text} {{}}").into_bytes(),
            b"[".to_vec(),
        ] {
            assert!(serde_json::from_slice::<Value>(&broken).is_err());
            std::fs::write(empty.path().join("workspace.json"), &broken).unwrap();
            assert_eq!(
                super::fleet(empty.path(), "missing", "unreadable"),
                Err("unreadable".into())
            );
            assert!(conversations(&broken).is_none());
        }
    }

    #[test]
    fn keeps_the_registry_until_its_file_is_replaced() {
        let root = saved(&workspace());
        let name = |fleet: Value| fleet["computers"][0]["name"].clone();
        let look = || super::fleet(root.path(), "missing", "unreadable").map(name);
        assert_eq!(look(), Ok("Host".into()));
        // What a lookup finds comes from memory: it finds what is kept, whatever the file holds.
        keep_fleet(root.path(), Some(&json!({"computers": [{"name": "Kept"}]})));
        assert_eq!(look(), Ok("Kept".into()));
        // Another app data folder is none of its business.
        let other = saved(&workspace());
        assert_eq!(
            super::fleet(other.path(), "missing", "unreadable").map(name),
            Ok("Host".into())
        );
        // A file that takes its place is read again, unreadable or gone ones included.
        let file = root.path().join("workspace.json");
        let mut renamed = workspace();
        renamed["fleet"]["computers"][0]["name"] = "Another host".into();
        std::fs::write(&file, serde_json::to_vec(&renamed).unwrap()).unwrap();
        assert_eq!(look(), Ok("Another host".into()));
        assert_eq!(look(), Ok("Another host".into()));
        std::fs::write(&file, "[").unwrap();
        assert_eq!(look(), Err("unreadable".into()));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(look(), Err("missing".into()));
        // Without a file there is nothing to keep.
        keep_fleet(root.path(), Some(&json!({"computers": []})));
        assert_eq!(look(), Err("missing".into()));
        // A workspace without a registry has an empty one.
        std::fs::write(&file, r#"{"version":3,"conversations":[]}"#).unwrap();
        keep_fleet(root.path(), None);
        assert_eq!(look(), Ok(Value::Null));
    }

    #[test]
    fn lookups_that_come_at_once_all_find_the_registry() {
        let root = saved(&workspace());
        std::thread::scope(|scope| {
            let lookups: Vec<_> = (0..24)
                .map(|_| scope.spawn(|| super::fleet(root.path(), "missing", "unreadable")))
                .collect();
            for lookup in lookups {
                assert_eq!(lookup.join().unwrap(), Ok(workspace()["fleet"].clone()));
            }
        });
    }

    /// Whoever removes what belongs to no chat asks first who there is.
    #[test]
    fn everybody_is_named_or_nobody() {
        let root = saved(&workspace());
        let of = |ids: &[(&str, bool)]| {
            let all = ids.iter().map(|(id, gone)| (id.to_string(), *gone));
            Some(all.collect::<HashMap<_, _>>())
        };
        assert_eq!(
            named(root.path()),
            of(&[("chat", false), ("standalone", false)])
        );
        let list = root.path().join("workspace.json");
        let one = |id: &str| json!([{"id": id, "file": format!("{id}.1.json"), "bytes": 1}]);
        let (chats, missing) = (
            one("6f1c1a52-7d0b-4a0e-9c1f-1f1f1f1f1f1f"),
            one("7f1c1a52-7d0b-4a0e-9c1f-1f1f1f1f1f1f"),
        );
        let split =
            format!(r#"{{"version":4,"saves":1,"chats":{chats},"missing":{missing},"rest":{{}}}}"#);
        std::fs::write(&list, split).unwrap();
        let ids = [&chats, &missing].map(|own| own[0]["id"].as_str().unwrap().to_owned());
        assert_eq!(named(root.path()), of(&[(&ids[0], false), (&ids[1], true)]));
        let unread = format!(r#"{{"chats":{chats},"version":4,"saves":1,"rest":{{}}}}"#);
        for unreadable in [
            "{",
            "",
            "[]",
            "{}",
            r#"{"version":3}"#,
            r#"{"version":3,"conversations":null}"#,
            r#"{"version":5,"conversations":[],"chats":[]}"#,
            &unread,
        ] {
            std::fs::write(&list, unreadable).unwrap();
            assert_eq!(named(root.path()), None, "{unreadable}");
        }
        std::fs::remove_file(&list).unwrap();
        assert_eq!(named(root.path()), None);
    }

    #[test]
    fn sweeps_once_an_hour() {
        let sweep = Sweep::new();
        let start = Instant::now();
        let after = |minutes: u64| start + Duration::from_secs(minutes * 60);
        assert!(sweep.due(start));
        assert!(!sweep.due(after(1)) && !sweep.due(after(59)));
        assert!(sweep.due(after(60)));
        assert!(!sweep.due(after(61)));
        assert!(sweep.due(after(300)));
    }

    #[test]
    fn conversations_keep_request_checks_and_skip_content() {
        let workspace = workspace();
        let list = conversations(&serde_json::to_vec(&workspace).unwrap()).unwrap();
        assert_eq!(list.len(), 2);
        let (chat, standalone) = (&list[0], &list[1]);
        let whole = &workspace["conversations"];
        for (typed, whole) in list.iter().zip(whole.as_array().unwrap()) {
            assert_eq!(typed.id, whole["id"]);
            assert_eq!(typed.history_revision, whole["historyRevision"]);
            assert_eq!(typed.settings, whole["settings"]);
            assert_eq!(typed.location, whole["location"]);
        }
        assert_eq!(chat.history_revision.as_u64(), Some(3));
        let messages = chat.messages.as_ref().unwrap();
        assert_eq!(messages.len(), 2);
        assert!(messages[0].role == "user" && messages[0].run_id.is_null());
        assert!(messages[1].status == "running" && messages[1].run_id == "run");
        assert!(standalone.messages.is_none() && standalone.location.is_null());
        assert!(conversations(br#"{"version":3}"#).unwrap().is_empty());
        assert!(conversations(br#"{"conversations":null}"#)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn finds_the_plans_the_replies_of_a_conversation_made() {
        let steps = |id: &str, status: &str| json!([{"id": id, "title": "Read", "status": status, "activeForm": "Reading"}]);
        let mut workspace = workspace();
        workspace["conversations"][0]["messages"] = json!([
            {"id": "u", "role": "user", "blocks": []},
            {"id": "x", "role": "assistant", "plan": {"revision": 1, "steps": steps("1", "pending")}},
            // What this one made of that, 2.0.3 did not tell.
            {"id": "y", "role": "assistant", "blocks": [{"type": "markdown", "text": "Done"},
                {"type": "activity", "text": "", "tool": {"id": "claude:1", "name": "TaskUpdate", "status": "complete"}}]},
            {"id": "a", "role": "assistant", "plan": {"revision": 3, "steps": steps("2", "running")}},
            // One that failed changed nothing, and one of an agent that helps is no task of its own.
            {"id": "z", "role": "assistant", "blocks": [
                {"type": "activity", "text": "", "tool": {"id": "claude:2", "name": "TaskUpdate", "status": "error"}},
                {"type": "activity", "text": "", "tool": {"id": "claude:3", "name": "TaskUpdate", "status": "complete",
                    "parentId": "claude:4"}}]},
            {"id": "b", "role": "assistant", "plan": {"revision": 1, "steps": []}},
            {"id": "c", "role": "assistant", "plan": "another version's"},
            {"id": "d", "role": "assistant", "plan": {"revision": 1, "explanation": "x", "steps": steps("3", "running")}},
            // The later of two that have a task in common stands for both.
            {"id": "f", "role": "assistant", "plan": {"revision": 1, "steps": steps("3", "complete")}},
            {"id": "e", "role": "assistant", "status": "running", "blocks": []}
        ]);
        let root = tempfile::tempdir().unwrap();
        let mut held = Default::default();
        crate::workspace_file::save_whole(root.path(), &mut held, workspace).unwrap();
        let found = plans(root.path(), "chat").unwrap();
        let told: Vec<&str> = found.iter().map(|plan| plan[0].status.as_str()).collect();
        assert_eq!(told, ["running", "complete"]);
        assert_eq!(found[0][0].active_form.as_deref(), Some("Reading"));
        assert_eq!(plans(root.path(), "standalone"), Some(vec![]));
        assert_eq!(plans(root.path(), "other"), None);
    }

    #[test]
    fn reads_the_same_whether_conversations_have_files_of_their_own() {
        let workspace = workspace();
        let inside = saved(&workspace);
        let filed = tempfile::tempdir().unwrap();
        let mut held = Default::default();
        crate::workspace_file::save_whole(filed.path(), &mut held, workspace.clone()).unwrap();
        for root in [inside.path(), filed.path()] {
            assert_eq!(
                super::fleet(root, "missing", "unreadable"),
                Ok(workspace["fleet"].clone())
            );
            assert_eq!(
                ids(root),
                HashSet::from(["chat".to_string(), "standalone".into()])
            );
            let chat = conversation(root, "chat").unwrap();
            assert!(chat.id == "chat" && chat.history_revision.as_u64() == Some(3));
            assert_eq!(chat.messages.unwrap().len(), 2);
            assert!(conversation(root, "standalone").unwrap().messages.is_none());
            assert!(conversation(root, "other").is_none());
            let mut chats = vec![];
            let rest = each(root, |text| {
                chats.push(serde_json::from_str::<Value>(text).unwrap())
            });
            assert_eq!(Value::Array(chats), workspace["conversations"]);
            assert_eq!(rest.unwrap()["fleet"], workspace["fleet"]);
        }
        assert_eq!(
            title(filed.path(), "standalone").as_deref(),
            Some("No messages")
        );
        assert_eq!(title(filed.path(), "chat"), None);
        assert_eq!(title(filed.path(), "other"), None);
        // With one of them gone, the others never pass for all of them.
        let folder = filed.path().join("chats");
        let file = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap();
        std::fs::remove_file(file.path()).unwrap();
        assert!(each(filed.path(), |_| {}).is_none());
        // Nor does nothing at all.
        let empty = tempfile::tempdir().unwrap();
        assert!(each(empty.path(), |_| {}).is_none());
        assert!(ids(empty.path()).is_empty() && conversation(empty.path(), "chat").is_none());
    }

    #[test]
    fn reads_a_workspace_past_the_former_twenty_megabyte_limit() {
        let root = tempfile::tempdir().unwrap();
        let padding = "x".repeat(25_000_000);
        let saved = format!(
            r#"{{"fleet":{{"computers":[{{"id":"a"}}]}},"conversations":[{{"id":"c","messages":[{{"role":"user","text":"{padding}"}}]}}]}}"#
        );
        std::fs::write(root.path().join("workspace.json"), &saved).unwrap();
        let read = bytes(root.path()).unwrap();
        assert_eq!(read.len(), saved.len());
        assert!(read.len() > 20_000_000);
        // Both the registry and the conversations survive a file past the old limit.
        assert_eq!(
            fleet(root.path(), "missing", "unreadable").unwrap()["computers"][0]["id"],
            "a"
        );
        let chats = conversations(&read).unwrap();
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].messages.as_ref().unwrap().len(), 1);
    }
}
