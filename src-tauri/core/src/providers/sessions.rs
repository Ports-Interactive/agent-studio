//! Host-local bindings to CLI-owned transcripts. Never accept a transcript ID or
//! path from a renderer/relay, and never put native transcripts in workspace sync.
//!
//! A rewind and a fork go on in a copy of Claude's transcript cut at a reply (`find_cut`). Claude Code's own
//! `--resume-session-at` answers "No message found" for one from before a compaction (2.1.318), and a fork
//! of a compacted session leaves out what came before, so the ones before it are kept too (`ancestors`).
use super::RunRequest;
use crate::canonical::Sorted;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

pub const STALE_HISTORY: &str =
    "This conversation changed in another window or on another device. Wait for it to sync, then send again.";

/// What a message another chat's session sent this chat's begins with in a run request's history
/// (`peerHistory` in `src/lib/peer-replies.ts`). The chat's own session received it in a turn of
/// its own, which became a reply of the chat (`peer_replies`).
pub(crate) const PEER_MESSAGE: &str = "\n\nMessage from another chat (earlier context):\n";
/// What the report of background work that began a turn of the chat's session begins with in a
/// run request's history (`reportHistory` in `src/lib/peer-replies.ts`): the session received it
/// by itself too, in a turn that became a reply of the chat (`peer_replies`).
pub(crate) const REPORT_MESSAGE: &str = "\n\nBackground work reported (earlier context):\n";
/// What a file Undo adds to a reply's saved text (`historyFor` in `src/lib/domain.ts`).
pub(crate) const FILES_UNDONE_MARK: &str = "\n\n[The user undid this response’s recorded file edits after the response. Check the current files before continuing.]";
/// The notes a session that kept its context reads once, in the words the Claude app uses.
const FILES_UNDONE_NOTE: &str = "The user restored files to how they were at an earlier point in this conversation, without rewinding the conversation to that point. Edits described in messages after that point may no longer be on disk. Check git status or the diff before relying on them, and do not redo those edits unless the user asks.";
/// What a session reads once whose user took such a restore back again.
const FILES_BACK_NOTE: &str = "The user had restored files to how they were at an earlier point in this conversation, and has now put your edits back. They are on disk again. Check git status or the diff before relying on them.";
const REWOUND_NOTE: &str = "The user rewound this conversation to an earlier point. Files on disk were not reverted, so edits from the discarded turns may still be present; check git status or the diff before assuming file contents.";
const FORKED_NOTE: &str = "This session is a fork of another conversation, resumed at this point of its transcript. The working tree may not match what the transcript implies (it can hold changes made after this point, or lack uncommitted ones); check git status or the diff before assuming file contents.";
const FORK_FOLDER_NOTE: &str = "This fork works in a new folder of its own. Paths in earlier messages and tool results may name the folder of the chat it was forked from, whose files are not here.";
/// What a session reads once whose chat moved to a worktree of the folder it worked in.
const MOVED_NOTE: &str = "The user moved this conversation to a git worktree of its own, and it works there from now on. Paths in earlier messages and tool results name the folder it worked in before. Changes that were not committed stayed there: check git status here before relying on them.";
/// What a session begun before 2026-11-19 reads once: Agent Studio's guidance asked it to
/// delegate independent work to sub-agents until then (requested 2026-11-19: prefer one agent to
/// sub-agents, and give neither agent an instruction to use them).
const SUB_AGENTS_NOTE: &str = "Agent Studio no longer asks you to delegate work to sub-agents. If earlier guidance in this conversation asked you to delegate independent work to sub-agents as needed, that request no longer applies.";
/// What the reply says when a rewind could not keep its session's context.
pub(crate) const REWIND_REPLAYED: &str = "Starting a new native session from the retained messages after a rewind. Earlier tool details and compacted context are not carried over.";

/// The reply a message follows, as its request names it. Its run id is the id of the user message
/// that started it in a Claude transcript (`stdin_payload`).
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastReply {
    pub run_id: String,
    /// The ids of its accepted steering, which are entries of their own in the transcript.
    #[serde(default)]
    pub steering: Vec<String>,
}

/// The Codex thread and turn that answered a reply, which a later fork goes through.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyTurn {
    run: String,
    thread: String,
    turn: String,
}

/// The sessions a rewound chat or a new fork can continue from, and the reply it continues after.
#[derive(Clone)]
struct Cut {
    sources: Vec<Record>,
    reply: LastReply,
    fork: bool,
}

/// The Codex thread and turn this reply's thread forks through.
#[derive(Clone)]
pub struct NativeFork {
    pub thread: String,
    pub turn: String,
    pub cwd: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(default)]
    history_revision: u64,
    version: u32,
    scope: String,
    // Version 2 also records the account and location parts of the scope separately, so a
    // deliberate account switch (same computer and folder, another profile) can be told
    // apart from a chat that was moved. Version 1 bindings carry only the combined scope.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    account: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    location: String,
    id: String,
    history: Vec<String>,
    instructions: String,
    received: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    shared_context: String,
    /// Whether its session has the current rule for pages, in its first message or the reply's
    /// context. A binding written before 2026-11-03 has not, and its transcript says otherwise.
    #[serde(default)]
    pages_rule: bool,
    /// Whether its session has the guidance that asks for no sub-agents, in its first message or
    /// the reply's context (`SUB_AGENTS_NOTE`). A binding written before 2026-11-19 has not.
    #[serde(default)]
    sub_agents_rule: bool,
    /// Whether its session has the guidance on reserving the computer for a measurement
    /// (`reservations::tools::GUIDANCE`), in its first message or the reply's context. A binding
    /// written before 2026-11-25 has not: a Claude session begun before Agent Studio 1.4.0 never
    /// read it, though its process has the tools.
    #[serde(default)]
    reservations_rule: bool,
    /// The sessions this chat's history ran in before this one, nearest first. A fork of a
    /// compacted Claude session leaves out what came before the compaction, which stays there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ancestors: Vec<String>,
    /// Which Codex turn answered each reply.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    turns: Vec<ReplyTurn>,
    /// The revision of a rewind whose message reads as a retry of what it discarded, until the
    /// reply that sends it starts its session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rewound_at: Option<u64>,
    /// A file Undo happened since the session's last reply started. A stopped reply's edits can be
    /// undone too, and no saved text tells of those.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    files_undone: bool,
    /// The replies whose edits that Undo took back, so that one brought back before the session heard of it
    /// is not told of. A run an earlier release undid has no name here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    undone_runs: Vec<String>,
    /// Edits the session was told are undone came back since its last reply started.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    files_back: bool,
    /// The messages this session received by itself since its last reply started, in turns its
    /// parked CLI began on its own (`peer_replies`): those other chats' sessions sent it and the
    /// reports of its background work. Each is the fingerprint of a user message of that text, as a
    /// copy of the chat holds it once an earlier release left out who sent it or what it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    peer_messages: Vec<String>,
    /// The replies of the chat that took over a turn its sessions began for a report of background
    /// work, by run: the id of that turn's first message of the model's own, which no message
    /// precedes on the CLI's output. A fork through the reply before one ends ahead of the report
    /// (`find_cut`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reports: Vec<String>,
    /// The folder it ran in last, where that was a worktree chats have by turns (worktrees/slots.rs) and not the
    /// chat's own, which `location` tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    /// The one its agent knows, where it was sent to another and has yet to answer: until then it may not have read
    /// of that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    knows: Option<String>,
}
impl Record {
    /// Whether the session may still hold the earlier rule for pages.
    fn before_pages_rule(&self) -> bool {
        !self.received || !self.pages_rule
    }
    /// Whether the session may still hold the earlier request to delegate work to sub-agents.
    fn before_sub_agents_rule(&self) -> bool {
        !self.received || !self.sub_agents_rule
    }
    /// Whether the session may never have read how to reserve the computer.
    fn before_reservations_rule(&self) -> bool {
        !self.received || !self.reservations_rule
    }
    /// This session and the ones before it, nearest first.
    fn lineage(&self) -> Vec<String> {
        std::iter::once(self.id.clone())
            .chain(self.ancestors.iter().cloned())
            .collect()
    }
}

#[derive(Clone)]
pub struct Session {
    path: PathBuf,
    // An OS lock is released even if the app crashes. Clones retain ownership.
    _lock: Arc<File>,
    record: Record,
    /// The turns of Codex this reply began so far: one toward a goal takes several.
    begun: Arc<std::sync::Mutex<Vec<ReplyTurn>>>,
    pub resumed: bool,
    pub retry: bool,
    /// The selected account differs from the bound one: fork its latest native history
    /// into the selected profile, preserving the source and the conversation's folder.
    pub switched_account: bool,
    /// A rewind replaced the history since the binding was written, and this reply starts a new
    /// session from the saved messages unless `prepare_transfer` forks the old one (`cut`).
    pub history_rewritten: bool,
    /// Where this reply's session continues from, until `prepare_transfer` forks it.
    cut: Option<Cut>,
    pub native_fork: Option<NativeFork>,
    /// What this reply's context tells a session that kept its context, once.
    pub notes: Vec<&'static str>,
    /// The same of the folder it works in, where its agent knows another (`told`).
    note_of_folder: Option<String>,
    pub instructions_changed: bool,
    /// The session began under the earlier rule for pages, so this reply's context carries the
    /// current one (`artifacts::pages_rule_changed`), once.
    pub pages_rule_changed: bool,
    /// The session began before chats could reserve the computer, so this reply's context carries
    /// the guidance (`reservations::tools::guidance_added`), once.
    pub reservations_rule_changed: bool,
    pub shared_context_changed: bool,
    pub unconfirmed_message: Option<usize>,
    /// The messages of the chat that its session never received, which this reply's context
    /// carries: those whose replies could not start, and what answered them elsewhere.
    pub missed: Vec<usize>,
    transfer_from: Option<Record>,
    transfer_file: Option<Arc<tempfile::TempPath>>,
    pub transfer_path: Option<String>,
    /// The folder the chat worked in when its session was bound, where it moved to a worktree of that
    /// since: this reply forks the session into the worktree, as it does into another account.
    moved_from: Option<crate::folders::ChatLocation>,
    /// The chat's worktree went to another chat as it was closed, and it has another one now: this reply forks the
    /// session into that in the same way.
    took_another: bool,
    /// The folder its agent knows, until it read of the one it works in.
    knows: Option<String>,
    /// This reply is a message its agent reads, with what its context tells beside that: not a command of its CLI's,
    /// such as a goal, a review or to compact.
    tells: bool,
    /// The folder a moved Codex thread goes on in, which it would otherwise take from where it was.
    pub moved_to: Option<String>,
    /// The first reply of a chat imported from a CLI session, which forks that session.
    import: Option<crate::imports::Record>,
    /// The imported session is no longer on this computer, so the reply starts a new session
    /// from the imported messages.
    pub import_missing: bool,
    /// The bound Claude transcript is gone, deleted by Claude Code's cleanup or by hand, so the
    /// reply starts a new session from the saved messages (`verify_transcript`).
    pub transcript_missing: bool,
}

/// Who a conversation runs as and where, as its bindings record it.
struct Identity {
    /// Both parts together. Version 1 bindings hold only this one.
    scope: Fingerprint,
    account: Fingerprint,
    /// What must not change for a conversation: provider, execution environment, app installation
    /// namespace, and folder. Accounts are excluded on purpose.
    location: Fingerprint,
}

/// The fingerprint of an identity's fields. Its encoding must stay as it is: the bindings of every
/// release compare against it.
pub struct Fingerprint {
    /// What is saved.
    pub text: String,
    /// What 2.0.0 saved for the same fields, which it wrote in another order (`canonical`).
    beta: String,
}
impl Fingerprint {
    /// Of these fields, given in the order 2.0.0 wrote them.
    pub(crate) fn of(fields: &[(&'static str, Value)]) -> Result<Self, String> {
        let sorted: BTreeMap<_, _> = fields.iter().map(|(k, v)| (k, Sorted(v))).collect();
        Ok(Self {
            text: fingerprint(&sorted)?,
            beta: fingerprint(&AsGiven(fields))?,
        })
    }
    /// Whether a saved fingerprint is of these fields.
    pub fn matches(&self, saved: &str) -> bool {
        saved == self.text || saved == self.beta
    }
    #[cfg(test)]
    pub(crate) fn as_2_0_0_saved_it(&self) -> String {
        self.beta.clone()
    }
    /// Turns what 2.0.0 saved for these fields into what every other release does.
    fn settle(&self, saved: &mut String) {
        if *saved == self.beta {
            saved.clone_from(&self.text);
        }
    }
}

struct AsGiven<'a>(&'a [(&'static str, Value)]);
impl Serialize for AsGiven<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, value)| (name, value)))
    }
}

fn fingerprint(value: &impl Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(value).map_err(|_| "Cannot encode session identity")?;
    Ok(uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, &bytes).to_string())
}
/// The fingerprints a binding written before the image store recorded for this history: each
/// image with its bytes inline as base64, read from the image store. `None` when the history has
/// no images or this computer does not hold one of them.
fn inline_history(root: &Path, request: &RunRequest) -> Option<Vec<String>> {
    if request
        .messages
        .iter()
        .all(|message| message.images.is_empty())
    {
        return None;
    }
    let images = root.join("images");
    request
        .messages
        .iter()
        .map(|message| {
            let mut inline = message.clone();
            for image in &mut inline.images {
                if image.data.is_none() {
                    let bytes = crate::chat_images::read(&images, image.hash.as_deref()?).ok()?;
                    image.data = Some(STANDARD.encode(bytes));
                }
                image.hash = None;
                image.bytes = None;
            }
            fingerprint(&inline).ok()
        })
        .collect()
}

fn inherited_profile(provider: &str) -> Option<String> {
    std::env::var_os(if provider == "codex" {
        "CODEX_HOME"
    } else {
        "CLAUDE_CONFIG_DIR"
    })
    .map(|p| p.to_string_lossy().into_owned())
}

impl Identity {
    fn of(
        profile: &crate::profiles::Profile,
        inherited: Option<String>,
        provider: &str,
        location: Option<&crate::folders::ChatLocation>,
    ) -> Result<Self, String> {
        // In the order 2.0.0 wrote them.
        let fields = [
            ("provider", json!(provider)),
            ("connection", json!(profile.id)),
            ("profile", json!(profile.root)),
            ("isolated", json!(profile.isolated)),
            ("distribution", json!(profile.distribution)),
            ("folderDistribution", json!(profile.folder_distribution)),
            ("namespace", json!(profile.namespace)),
            ("location", json!(location)),
            ("inheritedProfile", json!(inherited)),
        ];
        let scope = Fingerprint::of(&fields)?;
        let (account, location): (Vec<_>, Vec<_>) = fields.into_iter().partition(|(name, _)| {
            matches!(
                *name,
                "connection" | "profile" | "isolated" | "inheritedProfile"
            )
        });
        Ok(Self {
            scope,
            account: Fingerprint::of(&account)?,
            location: Fingerprint::of(&location)?,
        })
    }
    /// Reads a binding 2.0.0 wrote for this identity, or for another account of its place, as every
    /// other release would have written it. The chat's next reply saves it so.
    fn settle(&self, record: &mut Record) {
        self.scope.settle(&mut record.scope);
        self.account.settle(&mut record.account);
        self.location.settle(&mut record.location);
    }
}

fn identity(
    provider: &str,
    location: Option<&crate::folders::ChatLocation>,
) -> Result<Identity, String> {
    Identity::of(
        &crate::profiles::current(),
        inherited_profile(provider),
        provider,
        location,
    )
}

/// The combined scope.
pub(crate) fn scope(
    provider: &str,
    location: Option<&crate::folders::ChatLocation>,
) -> Result<String, String> {
    Ok(identity(provider, location)?.scope.text)
}

/// The part of the scope that must not change for a conversation (`Identity::location`).
pub fn location_scope(
    provider: &str,
    location: Option<&crate::folders::ChatLocation>,
) -> Result<Fingerprint, String> {
    Ok(identity(provider, location)?.location)
}

fn valid(record: &Record) -> bool {
    matches!(record.version, 1 | 2)
        && uuid::Uuid::parse_str(&record.id).is_ok()
        && !record.history.is_empty()
        && (record.version == 1 || (!record.account.is_empty() && !record.location.is_empty()))
}

/// Whether a history holds all a session received. A file Undo only adds its mark to a reply the
/// session already holds, so that reply still counts as received.
fn holds_received(
    received: &[String],
    history: &[String],
    messages: &[super::ChatMessage],
) -> Result<bool, String> {
    if history.len() < received.len() {
        return Ok(false);
    }
    for (index, seen) in received.iter().enumerate() {
        if &history[index] != seen
            && !marked_since(seen, &messages[index])?
            && !unmarked_since(seen, &messages[index])?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether the session received `message` before edits of it were undone.
fn marked_since(seen: &str, message: &super::ChatMessage) -> Result<bool, String> {
    if !message.text.contains(FILES_UNDONE_MARK) {
        return Ok(false);
    }
    let mut unmarked = message.clone();
    unmarked.text = unmarked.text.replacen(FILES_UNDONE_MARK, "", 1);
    Ok(fingerprint(&unmarked)? == seen)
}

/// Whether the session received `message` while edits of it were undone that came back since. The mark
/// stood after the reply's own text, before what the history adds to it.
fn unmarked_since(seen: &str, message: &super::ChatMessage) -> Result<bool, String> {
    if message.role != "assistant" || message.text.contains(FILES_UNDONE_MARK) {
        return Ok(false);
    }
    let added = crate::sends::request::ADDED.iter();
    let mut places: Vec<usize> = added
        .flat_map(|added| message.text.match_indices(added).map(|(at, _)| at))
        .collect();
    places.push(message.text.len());
    for at in places {
        let mut marked = message.clone();
        marked.text.insert_str(at, FILES_UNDONE_MARK);
        if fingerprint(&marked)? == seen {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The sessions of the chats a fork was copied from, nearest chat first, on this computer and in
/// this folder. Conversation ids from a request only ever name a binding here.
fn fork_sources(directory: &Path, request: &RunRequest, identity: &Identity) -> Vec<Record> {
    request
        .forked_from
        .iter()
        .filter_map(|id| {
            let id = uuid::Uuid::parse_str(id).ok()?;
            let bytes = std::fs::read(directory.join(format!("{id}.json"))).ok()?;
            let mut record: Record = serde_json::from_slice(&bytes).ok()?;
            identity.settle(&mut record);
            (valid(&record)
                && (record.scope == identity.scope.text || other_account(&record, identity)))
            .then_some(record)
        })
        .collect()
}

fn write_record(path: &Path, record: &Record) -> Result<(), String> {
    let directory = path
        .parent()
        .ok_or("Cannot prepare native session binding")?;
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "Cannot prepare native session binding")?;
    file.write_all(
        &serde_json::to_vec(record).map_err(|_| "Cannot encode native session binding")?,
    )
    .map_err(|_| "Cannot save native session binding")?;
    file.as_file()
        .sync_all()
        .map_err(|_| "Cannot flush native session binding")?;
    file.persist(path)
        .map_err(|_| "Cannot replace native session binding")?;
    Ok(())
}

/// A version 2 binding for the same computer and folder under another account.
// A terminal login turned into a separate profile keeps its connection id while its earlier
// native history stays in the terminal directory, so that directory is also a transfer source.
/// Whether two profile roots are the same directory, as two accounts linked to this computer's
/// Claude directory report it.
fn same_directory(a: &Path, b: &Path) -> bool {
    let normal = |p: &Path| {
        let text = p.to_string_lossy().replace('/', "\\");
        let text = text.trim_end_matches('\\').to_string();
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    normal(a) == normal(b)
}
fn source_variants(profile: crate::profiles::Profile) -> Vec<crate::profiles::Profile> {
    let mut variants = vec![profile.clone()];
    if profile.isolated {
        variants.push(crate::profiles::Profile {
            root: None,
            isolated: false,
            shared_source: None,
            shared_error: None,
            ..profile
        });
    }
    variants
}

fn other_account(record: &Record, identity: &Identity) -> bool {
    record.version >= 2
        && record.scope != identity.scope.text
        && record.location == identity.location.text
        && record.account != identity.account.text
}

/// The folder a binding was made in, where its chat moved to a worktree of that since, under any
/// account. This computer's own record of the worktree says what it was made from, never the request.
fn moved_from(
    root: &Path,
    record: &Record,
    provider: &str,
    location: Option<&crate::folders::ChatLocation>,
) -> Result<Option<crate::folders::ChatLocation>, String> {
    let from = root
        .parent()
        .zip(location)
        .and_then(|(data, location)| crate::worktrees::chats::made_from(data, location));
    let Some(from) = from.filter(|_| record.version >= 2) else {
        return Ok(None);
    };
    let before = identity(provider, Some(&from))?;
    Ok(before.location.matches(&record.location).then_some(from))
}

/// What a session reads once that works in the folder `now` and knows another: the worktree its chat had before, or the
/// chat's own folder, which leads to the one it has.
fn folder_note(known: &str, now: &str, names: Option<&crate::worktrees::names::Names>) -> String {
    let own = names.and_then(|names| names.in_own(known));
    let became = match &own {
        Some(own) => format!("its folder {own} leads to another worktree since"),
        None => format!("its worktree {known} can be another one's since, whose files are there then: never read or change anything there"),
    };
    let known = own.as_deref().unwrap_or(known);
    format!("This conversation was closed for a while, and {became}. It works in {now} from now on, on the same branch and with everything it had committed. What git ignores and no build made came along. Paths of {known} in earlier messages and tool results mean {now} now.")
}

impl Record {
    /// The folder its agent knows and what it is to read of the one `request` works in, where these differ, and whether
    /// its session ran in another than that.
    fn of_folder(&self, request: &RunRequest) -> (Option<(String, String)>, bool) {
        // One of the chat's own is as `location` says.
        let own = request.location.as_ref().map(|own| own.path.as_str());
        let Some((ran, now)) = self.folder.as_deref().or(own).zip(request.folder()) else {
            return (None, false);
        };
        let took_another = ran != now;
        // Whether it read of the last one is not known.
        let known = self.knows.as_deref().filter(|known| *known != now);
        let known = known.or(took_another.then_some(ran));
        let note = known.map(|known| {
            let note = folder_note(known, &now, request.names.as_deref());
            (known.to_owned(), note)
        });
        (note, took_another)
    }
}

/// Records for the conversation's native session that files the reply `run` edited were undone, or came
/// `back`, which its next reply is told once; `left`: some of that reply's files are undone still. A
/// conversation without a session has nothing to tell.
pub fn note_files(
    root: &Path,
    conversation: &str,
    run: &str,
    back: bool,
    left: bool,
) -> Result<(), String> {
    let conversation =
        uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
    let path = root
        .join("native-sessions")
        .join(format!("{conversation}.json"));
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(());
    };
    let mut record: Record =
        serde_json::from_slice(&bytes).map_err(|_| "The native session binding is unreadable")?;
    let untold = record.undone_runs.iter().position(|known| known == run);
    match (back, untold) {
        (false, untold) => {
            if record.files_undone && record.undone_runs.is_empty() {
                record.undone_runs.push(String::new());
            }
            if untold.is_none() {
                record.undone_runs.push(run.into());
            }
            record.files_undone = true;
        }
        (true, Some(at)) if !left => {
            record.undone_runs.remove(at);
            record.files_undone = !record.undone_runs.is_empty();
        }
        (true, Some(_)) => {}
        (true, None) => record.files_back = true,
    }
    write_record(&path, &record)
}

/// Records what the conversation's native session received by itself in a turn its parked CLI
/// began on its own, which became a reply of the chat (`peer_replies`): another chat's session's
/// message, or the report of its background work, whose reply's run is `report`. The next reply
/// counts the message as received however the chat's history holds it, since an app or relay of
/// an earlier release leaves out who sent it or what it is and keeps it as an ordinary message,
/// and a fork through the reply before a report ends ahead of it. A conversation without a session
/// has nothing to record.
pub fn note_own_turn(
    root: &Path,
    conversation: &str,
    text: &str,
    report: Option<&str>,
) -> Result<(), String> {
    let conversation =
        uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
    let path = root
        .join("native-sessions")
        .join(format!("{conversation}.json"));
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(());
    };
    let mut record: Record =
        serde_json::from_slice(&bytes).map_err(|_| "The native session binding is unreadable")?;
    let plain = fingerprint(&crate::providers::ChatMessage {
        role: "user".into(),
        text: text.into(),
        images: Vec::new(),
        skills: Vec::new(),
        mentions: Vec::new(),
        visualizations: Vec::new(),
        artifacts: Vec::new(),
        interim: Vec::new(),
    })?;
    if !record.peer_messages.contains(&plain) {
        record.peer_messages.push(plain);
    }
    if let Some(run) = report.filter(|run| !record.reports.iter().any(|known| known == run)) {
        record.reports.push(run.to_owned());
    }
    write_record(&path, &record)
}

/// Read an existing binding without creating a session, taking its run lock, or changing history.
pub fn bound_id(
    root: &Path,
    conversation: &str,
    provider: &str,
    location: Option<&crate::folders::ChatLocation>,
) -> Result<Option<String>, String> {
    use std::io::Read;
    let conversation =
        uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
    let file = match File::open(
        root.join("native-sessions")
            .join(format!("{conversation}.json")),
    ) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read the native session binding".into()),
    };
    let mut bytes = Vec::new();
    (&file)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the native session binding")?;
    let mut record: Record =
        serde_json::from_slice(&bytes).map_err(|_| "The native session binding is unreadable")?;
    let identity = identity(provider, location)?;
    identity.settle(&mut record);
    if !valid(&record) {
        return Err("The native session binding is unreadable".into());
    }
    if other_account(&record, &identity) {
        return Err("This conversation's native session belongs to its previously selected account. Send a message to start a session for the selected account.".into());
    }
    if moved_from(root, &record, provider, location)?.is_some() {
        return Err("This conversation's native session is still in the folder it worked in before. Send a message to go on in its worktree.".into());
    }
    if record.scope != identity.scope.text {
        return Err(
            "The native session does not match this conversation's account, computer, and folder"
                .into(),
        );
    }
    Ok(Some(record.id))
}

/// The sessions a chat ran in.
#[derive(Clone, Debug)]
pub struct Bound {
    /// The one it goes on in first, whichever account that was of, then those before it.
    pub sessions: Vec<String>,
    /// The revision of the chat's history the last of its replies went with.
    pub revision: u64,
    /// The turns of Codex each run of a reply began, by the run and then the turn.
    pub turns: Vec<(String, String)>,
    /// The replies that took over a turn their CLI began by itself, by what its record calls the first answer in that.
    pub reports: Vec<String>,
}

/// The sessions the history of a chat ran in. None for a chat that has none yet, or whose binding nobody can
/// read.
pub fn bound(root: &Path, conversation: &str) -> Option<Bound> {
    let path = root
        .join("native-sessions")
        .join(format!("{conversation}.json"));
    let record: Record = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let mut sessions: Vec<String> = Vec::new();
    for id in record.lineage() {
        if !sessions.contains(&id) {
            sessions.push(id);
        }
    }
    let turns = record.turns.into_iter();
    Some(Bound {
        sessions,
        revision: record.history_revision,
        turns: turns.map(|own| (own.run, own.turn)).collect(),
        reports: record.reports,
    })
}

impl Session {
    pub fn prepare(root: &Path, request: &RunRequest) -> Result<Option<Self>, String> {
        let Some(conversation) = &request.conversation_id else {
            return Ok(None);
        };
        // A Gemini chat's session is Antigravity's over the Agent Client Protocol (`gemini_acp`).
        if !request.tools_enabled()
            || !matches!(
                request.agent.provider.as_str(),
                "claude" | "codex" | "gemini"
            )
        {
            return Ok(None);
        }
        let conversation =
            uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
        let identity = identity(&request.agent.provider, request.location.as_ref())?;
        let history = request
            .messages
            .iter()
            .map(fingerprint)
            .collect::<Result<Vec<_>, _>>()?;
        let instructions = fingerprint(&request.agent.instructions)?;
        let shared_context = if request.shared_context.source.is_empty() {
            String::new()
        } else {
            fingerprint(&request.shared_context)?
        };
        let directory = root.join("native-sessions");
        std::fs::create_dir_all(&directory)
            .map_err(|_| "Cannot create native session directory")?;
        let path = directory.join(format!("{conversation}.json"));
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(format!("{conversation}.lock")))
            .map_err(|_| "Cannot open native session lock")?;
        lock.try_lock().map_err(|_| {
            "This conversation is already running in another app window. Wait for it to finish."
        })?;
        let mut previous: Option<Record> = match std::fs::read(&path) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes).map_err(|_| {
                "Native session binding is unreadable. It was preserved; start a new conversation."
            })?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("Cannot read native session binding".into()),
        };
        if let Some(previous) = previous.as_mut() {
            identity.settle(previous);
        }
        // A binding written before the image store fingerprinted each image with its bytes
        // inline. A history that continues it once its images read as they were then is the same
        // history, and the binding records references from this reply on.
        if let Some(previous) = previous.as_mut() {
            if !history.starts_with(&previous.history) {
                if let Some(inline) = inline_history(root, request) {
                    if inline.starts_with(&previous.history) {
                        previous.history = history[..previous.history.len()].to_vec();
                    }
                }
            }
        }
        // A chat imported from a CLI session has no binding until its first reply binds one.
        let import = match &previous {
            Some(_) => None,
            None => crate::imports::record(root, &conversation.to_string())?,
        };
        if import
            .as_ref()
            .is_some_and(|i| i.source.provider != request.agent.provider)
        {
            return Err("This chat was imported for another agent.".into());
        }
        let mut switched_account = false;
        let mut moved = None;
        let (mut of_folder, mut took_another) = (None, false);
        let mut history_rewritten = false;
        // The history is what the session received, as a retried message's is.
        let mut repeats = false;
        let mut files_undone = false;
        let mut files_back = false;
        let mut missed = Vec::new();
        if import.is_some() {
            // Its first reply forks the imported session, unless a rewind since the import
            // replaced the history that session holds.
            if request.history_revision > 0 {
                history_rewritten = true;
            } else {
                switched_account = true;
            }
        }
        if let Some(previous) = &previous {
            if !valid(previous) {
                return Err("Native session binding is invalid. It was preserved; start a new conversation.".into());
            }
            if previous.scope != identity.scope.text {
                // A version 2 binding proves only the account changed. Version 1 bindings
                // cannot tell an account switch from a moved chat, so they require the
                // renderer's explicit account-switch request instead of guessing.
                let provider = &request.agent.provider;
                moved = moved_from(root, previous, provider, request.location.as_ref())?;
                if !(other_account(previous, &identity)
                    || moved.is_some()
                    || (previous.version == 1 && request.account_switch))
                {
                    return Err("This conversation's native session belongs to a different account, computer, or folder. Start a new conversation there.".into());
                }
                switched_account = true;
            }
            // Its worktree can have gone to another chat meanwhile.
            if moved.is_none() {
                (of_folder, took_another) = previous.of_folder(request);
                switched_account |= took_another;
            }
            if request.history_revision < previous.history_revision {
                return Err(STALE_HISTORY.into());
            }
            let continues = holds_received(&previous.history, &history, &request.messages)?;
            repeats = continues && history.len() == previous.history.len();
            files_undone = previous.files_undone
                || request.messages.iter().enumerate().any(|(index, message)| {
                    message.text.contains(FILES_UNDONE_MARK)
                        && previous.history.get(index) != Some(&history[index])
                });
            files_back = previous.files_back;
            for (index, seen) in previous.history.iter().enumerate().take(history.len()) {
                files_back |=
                    &history[index] != seen && unmarked_since(seen, &request.messages[index])?;
            }
            // Ordinary follow-ups add the previous final answer (or answered
            // question context after interruption), followed by one human input. A message
            // another chat sent came to the session itself, before the reply it began. The reply
            // to any other one never started here, and what answered it elsewhere goes with it.
            if continues {
                // What a reply leaves of a turn its session took part in, beside its answer.
                let own_turns = [
                    "\n\nUser question responses (earlier context):\n",
                    "\n\nUser steering accepted during this reply (earlier context):\n",
                    PEER_MESSAGE,
                    REPORT_MESSAGE,
                ];
                let earlier = &request.messages[..request.messages.len().saturating_sub(1)];
                let mut unseen = false;
                for (index, m) in earlier.iter().enumerate().skip(previous.history.len()) {
                    if m.role != "assistant" {
                        unseen = !own_turns.iter().any(|own| m.text.starts_with(own))
                            && !previous.peer_messages.contains(&history[index]);
                    }
                    if unseen {
                        missed.push(index);
                    }
                }
            }
            if request.history_revision == previous.history_revision {
                if !continues {
                    return Err("This conversation's history differs from its native session. Start a new conversation to keep the histories separate.".into());
                }
            } else {
                // Rewind and file Undo advance the history revision. Unless the retained
                // history still holds all the native session received (Undo rewind, file Undo),
                // its transcript holds discarded context: the reply continues from a fork that
                // ends before it, or from the retained messages in a fresh session. A rewound
                // message sent again unchanged reads like a retry, which only the rewind tells
                // apart, also once that send failed to start.
                let rewound =
                    request.rewound || previous.rewound_at == Some(request.history_revision);
                history_rewritten = !continues || !missed.is_empty() || (repeats && rewound);
                if repeats && request.rewound {
                    let mut marked = previous.clone();
                    marked.rewound_at = Some(request.history_revision);
                    write_record(&path, &marked)?;
                }
            }
        }
        if request.compact && history_rewritten {
            return Err("Send a message before compacting. After a rewind, the next reply starts a new native session.".into());
        }
        if request.compact && (moved.is_some() || took_another) {
            return Err("Send a message in the worktree before compacting.".into());
        }
        if request.compact && (previous.is_none() || switched_account) {
            return Err("Send a message with this account first to establish its native session before compacting.".into());
        }
        if request.compact && !missed.is_empty() {
            return Err(
                "Send a message before compacting. The last one has not reached the agent.".into(),
            );
        }
        if history_rewritten {
            missed.clear();
        }
        // Retrying the same request under another account still continues the earlier
        // attempt's work instead of treating it as a new independent task.
        let retry = repeats && !history_rewritten;
        let sources = if history_rewritten {
            previous.clone().into_iter().collect()
        } else if previous.is_none() && import.is_none() {
            fork_sources(&directory, request, &identity)
        } else {
            Vec::new()
        };
        let fork = !history_rewritten;
        if fork && !sources.is_empty() {
            files_undone = request
                .messages
                .iter()
                .any(|message| message.text.contains(FILES_UNDONE_MARK));
        }
        let cut = request
            .last_reply
            .clone()
            .filter(|_| !sources.is_empty())
            .map(|reply| Cut {
                sources,
                reply,
                fork,
            });
        let prior = previous.clone();
        let previous = previous.filter(|_| !history_rewritten);
        let import = import.filter(|_| switched_account);
        let transfer_from = previous.clone().filter(|_| switched_account).or_else(|| {
            import.as_ref().map(|import| Record {
                history_revision: 0,
                version: 2,
                scope: String::new(),
                account: String::new(),
                location: String::new(),
                id: import.session.clone(),
                history: vec![],
                instructions: String::new(),
                received: true,
                shared_context: String::new(),
                pages_rule: true,
                sub_agents_rule: true,
                reservations_rule: true,
                ancestors: Vec::new(),
                turns: Vec::new(),
                rewound_at: None,
                files_undone: false,
                undone_runs: Vec::new(),
                files_back: false,
                peer_messages: Vec::new(),
                reports: Vec::new(),
                folder: None,
                knows: None,
            })
        });
        let shared_context_changed = previous
            .as_ref()
            .is_some_and(|p| p.shared_context != shared_context);
        // Allocate a destination identity; prepare_transfer must succeed before sending.
        let previous = previous.filter(|_| !switched_account);
        let ancestors = match (&previous, &prior) {
            (Some(same), _) => same.ancestors.clone(),
            (None, Some(replaced)) => replaced.lineage(),
            (None, None) => Vec::new(),
        };
        let (turns, reports) = prior
            .map(|record| (record.turns, record.reports))
            .unwrap_or_default();
        let (knows, note_of_folder) = of_folder.unzip();
        Ok(Some(Self {
            path,
            _lock: Arc::new(lock),
            begun: Arc::default(),
            resumed: previous.is_some(),
            retry,
            switched_account,
            history_rewritten,
            cut,
            native_fork: None,
            notes: [
                files_undone.then_some(FILES_UNDONE_NOTE),
                files_back.then_some(FILES_BACK_NOTE),
                previous
                    .as_ref()
                    .is_some_and(Record::before_sub_agents_rule)
                    .then_some(SUB_AGENTS_NOTE),
            ]
            .into_iter()
            .flatten()
            .collect(),
            note_of_folder,
            shared_context_changed,
            transfer_from,
            transfer_file: None,
            transfer_path: None,
            moved_from: moved,
            took_another,
            knows,
            tells: !request.compact && request.goal.is_none() && request.review.is_none(),
            moved_to: None,
            import,
            import_missing: false,
            transcript_missing: false,
            instructions_changed: previous
                .as_ref()
                .is_some_and(|p| !p.received || p.instructions != instructions),
            pages_rule_changed: previous.as_ref().is_some_and(Record::before_pages_rule),
            reservations_rule_changed: previous
                .as_ref()
                .is_some_and(Record::before_reservations_rule),
            unconfirmed_message: previous
                .as_ref()
                .filter(|p| !p.received)
                .map(|p| p.history.len() - 1),
            missed,
            record: Record {
                history_revision: request.history_revision,
                version: 2,
                scope: identity.scope.text,
                account: identity.account.text,
                location: identity.location.text,
                id: previous
                    .map(|p| p.id)
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                history,
                instructions,
                received: false,
                shared_context,
                pages_rule: true,
                sub_agents_rule: true,
                reservations_rule: true,
                ancestors,
                turns,
                rewound_at: None,
                files_undone: false,
                undone_runs: Vec::new(),
                files_back: false,
                peer_messages: Vec::new(),
                reports,
                folder: request.names.as_ref().and_then(|_| request.folder()),
                knows: None,
            },
        }))
    }

    pub fn id(&self) -> &str {
        &self.record.id
    }
    pub fn transfer_id(&self) -> Option<&str> {
        self.transfer_path
            .as_ref()
            .and(self.transfer_from.as_ref())
            .map(|record| record.id.as_str())
    }

    /// Resolve the previous profile from the host's registry, never a caller-supplied path.
    /// The caller releases its old parked process before taking this immutable snapshot.
    pub async fn prepare_transfer(
        &mut self,
        app: &crate::App,
        request: &RunRequest,
    ) -> Result<(), String> {
        if let Some(cut) = self.cut.take() {
            self.continue_from_cut(app, request, &cut).await;
        }
        let Some(previous) = self.transfer_from.clone().filter(|_| !self.forked()) else {
            return Ok(());
        };
        // Antigravity keeps each profile's sessions in that profile's own store, so no account
        // switch carries one over: the reply starts a new session from the saved messages.
        if request.agent.provider == "gemini" {
            self.transfer_from = None;
            self.switched_account = false;
            // The account's own goes on in whatever folder it is resumed in (probed with agy 1.5.28).
            if self.took_another() && previous.scope == self.record.scope {
                self.record.id = previous.id.clone();
                self.goes_on_as(&previous);
            }
            return Ok(());
        }
        if let Some(import) = self.import.clone() {
            return self.prepare_import(app, request, import).await;
        }
        let provider = &request.agent.provider;
        let selected = crate::profiles::current();
        let place = self.moved_from.as_ref().or(request.location.as_ref());
        let source = source_profile(app, request, place, &previous.scope)
            .await?
            .ok_or("The previous account profile is unavailable. Reconnect it before transferring this chat; its saved history was preserved.")?;
        let target = crate::context::native_profile_root(provider).await?;
        // Accounts linked to the same Claude directory (`linking`) read the same transcripts: the
        // chosen account continues the session where it is, and nothing is copied. Claude Code looks
        // for a session by the folder it runs in, so one of another folder is given by its file.
        if provider == "claude" && !self.moved() && same_directory(&source, &target) {
            self.record.id = previous.id.clone();
            self.goes_on_as(&previous);
            return Ok(());
        }
        if provider == "claude" {
            // A transcript Claude Code's cleanup deleted leaves the saved messages to continue.
            let (config, id) = (source.clone(), previous.id.clone());
            let present =
                crate::panics::spawn_blocking_tokio(move || claude_transcript(&config, &id, None))
                    .await
                    .ok()
                    .flatten();
            if present == Some(false) {
                self.transfer_from = None;
                self.start_over();
                return Ok(());
            }
        }
        let snapshot = snapshot_off_thread(source, target, provider, &previous.id, None).await?;
        let native =
            crate::shared_context::native_path(&snapshot, selected.distribution.as_deref())?;
        self.transfer_path = Some(native);
        self.transfer_file = Some(Arc::new(snapshot));
        self.goes_on_as(&previous);
        Ok(())
    }

    /// The reply goes on in the session `previous` tells of, or in a copy of that, elsewhere than it ran.
    fn goes_on_as(&mut self, previous: &Record) {
        self.resumed = true;
        // Refresh conversation instructions while leaving provider-native history intact.
        self.instructions_changed = true;
        self.pages_rule_changed = previous.before_pages_rule();
        self.reservations_rule_changed = previous.before_reservations_rule();
        self.withdraw_sub_agents(previous.before_sub_agents_rule());
        self.unconfirmed_message = (!previous.received).then_some(previous.history.len() - 1);
        self.tells_of_move();
    }

    /// Whether the chat works in another folder than its session was in: in a worktree of that one, or in another
    /// one than before.
    pub fn moved(&self) -> bool {
        self.moved_from.is_some() || self.took_another
    }

    /// Whether that is another worktree than the one it had before.
    pub fn took_another(&self) -> bool {
        self.took_another
    }

    /// What the reply says as its session goes on somewhere else, or begins anew though the chat has `messages` already,
    /// after what that is known by.
    pub fn says(&self, messages: usize) -> Option<(&'static str, String)> {
        if self.resumed && !self.switched_account && !self.took_another {
            return None;
        }
        if let Some(provider) = self.imported() {
            let app = if provider == "codex" {
                "Codex"
            } else {
                "Claude Code"
            };
            let text = if self.import_missing {
                format!("The {app} session this chat was imported from is no longer on this computer, so this reply continues from the imported messages. Earlier tool details are not carried over.")
            } else {
                format!("Continuing this imported chat from its {app} session, with its tool results and context. Agent Studio continues a copy, so the original stays as it was in {app}.")
            };
            return Some(("studio-import", text));
        }
        let (id, text) = if self.transcript_missing {
            ("studio-session-missing", "Claude Code no longer has this chat's earlier session on this computer (it removes sessions unused for a while), so this reply continues from the saved messages. Earlier tool details and compacted context are not carried over.")
        } else if self.history_rewritten {
            if messages <= 1 {
                return None;
            }
            ("studio-session-rewound", REWIND_REPLAYED)
        } else if self.took_another && self.resumed {
            ("studio-moved", "Going on in another worktree, on this chat's branch, with its tool results and context.")
        } else if self.took_another {
            (
                "studio-moved",
                "Going on in another worktree, on this chat's branch, from its saved messages.",
            )
        } else if self.moved() {
            ("studio-moved", "Going on in this chat's worktree, with its tool results and context. Live terminals and background processes stay behind.")
        } else if self.switched_account {
            ("studio-account-switch", "Continuing the latest native conversation history under the selected account. Saved tool results and compacted context are carried forward; live terminals and background processes are not restarted.")
        } else if messages > 1 {
            ("studio-session-bootstrap", "Continuing this older chat from its saved messages. Native session history is retained from this reply onward; earlier unrecorded tool details are unavailable.")
        } else {
            return None;
        };
        Some((id, text.to_owned()))
    }

    /// Has its agent read that the chat moved to a worktree.
    fn tells_of_move(&mut self) {
        if self.moved_from.is_some() {
            self.notes.push(MOVED_NOTE);
        }
    }

    /// What this reply's context tells a session of the folder it works in, which knows another. One that begins from
    /// the saved messages knows none: these name the chat's own.
    pub fn told(&self) -> Option<&String> {
        self.note_of_folder.as_ref().filter(|_| self.resumed)
    }

    /// Whether this reply's session starts as a fork made for a rewind or a forked chat.
    fn forked(&self) -> bool {
        self.native_fork.is_some() || (self.resumed && self.transfer_path.is_some())
    }

    /// Tells a session that may hold the earlier request to delegate work to sub-agents, once,
    /// that it no longer applies.
    fn withdraw_sub_agents(&mut self, earlier: bool) {
        if earlier && !self.notes.contains(&SUB_AGENTS_NOTE) {
            self.notes.push(SUB_AGENTS_NOTE);
        }
    }

    /// Continues a rewound chat or a new fork from the end of the reply it follows, in a fork of
    /// the native session that holds it. When none can, the reply starts a new session from the
    /// saved messages: nothing here fails the reply.
    async fn continue_from_cut(&mut self, app: &crate::App, request: &RunRequest, cut: &Cut) {
        let provider = &request.agent.provider;
        // A rewound or forked Gemini chat starts a new session from the saved messages: its
        // replies record no point to fork Antigravity's session at yet.
        if provider == "gemini" {
            return;
        }
        let Ok(target) = crate::context::native_profile_root(provider).await else {
            return;
        };
        for record in &cut.sources {
            let source = if record.scope == self.record.scope {
                Some(target.clone())
            } else if provider == "claude" {
                let place = self.moved_from.as_ref().or(request.location.as_ref());
                source_profile(app, request, place, &record.scope)
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            let Some(source) = source else {
                continue;
            };
            if self
                .fork_source(source, target.clone(), request, record, cut)
                .await
            {
                return;
            }
        }
    }

    /// `continue_from_cut` for this account's own sessions, which need no account registry.
    #[cfg(test)]
    pub(crate) async fn fork_here(&mut self, request: &RunRequest) {
        let Some(cut) = self.cut.take() else {
            return;
        };
        let target = crate::context::native_profile_root(&request.agent.provider)
            .await
            .unwrap();
        for record in &cut.sources {
            if self
                .fork_source(target.clone(), target.clone(), request, record, &cut)
                .await
            {
                return;
            }
        }
    }

    /// Forks one source session: a Claude transcript copied up to the end of the reply, which
    /// holds nothing that came after it, or a Codex thread through the reply's turn. Another
    /// account takes only the Claude copy, since a Codex fork goes through the whole rollout.
    async fn fork_source(
        &mut self,
        source: PathBuf,
        target: PathBuf,
        request: &RunRequest,
        record: &Record,
        cut: &Cut,
    ) -> bool {
        if request.agent.provider == "codex" {
            let turn = record
                .turns
                .iter()
                .rev()
                .find(|turn| turn.run == cut.reply.run_id)
                .filter(|_| record.scope == self.record.scope);
            let Some(turn) = turn else {
                return false;
            };
            self.native_fork = Some(NativeFork {
                thread: turn.thread.clone(),
                turn: turn.turn.clone(),
                cwd: None,
            });
        } else {
            let (sessions, reply) = (record.lineage(), cut.reply.clone());
            let reports = record.reports.clone();
            let snapshot = crate::panics::spawn_blocking_tokio(move || {
                cut_snapshot(&source, &target, &sessions, &reply, &reports)
            })
            .await;
            let Ok(Ok(Some(snapshot))) = snapshot else {
                return false;
            };
            let distribution = crate::profiles::current().distribution;
            let Ok(native) = crate::shared_context::native_path(&snapshot, distribution.as_deref())
            else {
                return false;
            };
            self.transfer_path = Some(native);
            self.transfer_file = Some(Arc::new(snapshot));
            self.transfer_from = Some(record.clone());
        }
        self.resumed = true;
        self.history_rewritten = false;
        self.switched_account = record.scope != self.record.scope;
        self.instructions_changed = record.instructions != self.record.instructions;
        self.pages_rule_changed = !record.pages_rule;
        self.reservations_rule_changed = !record.reservations_rule;
        self.shared_context_changed = record.shared_context != self.record.shared_context;
        self.unconfirmed_message = None;
        // The chat a fork was copied from may have worked in another worktree of theirs.
        if self.moved_from.is_none() {
            let (note, took_another) = record.of_folder(request);
            (self.knows, self.note_of_folder) = note.unzip();
            self.took_another = took_another;
        }
        self.notes
            .push(if cut.fork { FORKED_NOTE } else { REWOUND_NOTE });
        if cut.fork && request.location.is_none() {
            self.notes.push(FORK_FOLDER_NOTE);
        }
        self.tells_of_move();
        self.withdraw_sub_agents(!record.sub_agents_rule);
        self.record.ancestors = record.lineage();
        self.record.turns = record.turns.clone();
        true
    }

    /// The folder a Codex fork runs in, which it would otherwise take from the thread it forks.
    pub fn set_fork_folder(&mut self, cwd: Option<String>) {
        if let Some(fork) = self.native_fork.as_mut() {
            fork.cwd = cwd;
        } else if self.moved() && self.transfer_path.is_some() {
            self.moved_to = cwd;
        }
    }

    /// Codex refused the fork, as when its thread is gone: the reply starts a new session from
    /// the saved messages.
    pub fn fork_refused(&mut self) {
        let rewound = self.notes.contains(&REWOUND_NOTE);
        self.native_fork = None;
        self.notes.clear();
        self.resumed = false;
        self.history_rewritten = rewound;
        self.instructions_changed = false;
        self.pages_rule_changed = false;
        self.reservations_rule_changed = false;
        self.shared_context_changed = false;
        self.record.id = uuid::Uuid::new_v4().to_string();
    }

    /// Antigravity refused to resume the bound session, as when it no longer holds it: the reply
    /// starts a new session from the saved messages, as after a refused Codex fork.
    pub fn resume_refused(&mut self) {
        self.fork_refused();
    }

    /// Whether this reply is the first of a chat imported from a CLI session.
    pub fn imported(&self) -> Option<&str> {
        self.import.as_ref().map(|i| i.source.provider.as_str())
    }

    /// Forks an imported chat's session from the source the import recorded on this computer,
    /// into the selected account's profile, leaving the original as it was. A session that is
    /// no longer there leaves this reply to start a new one from the imported messages.
    async fn prepare_import(
        &mut self,
        app: &crate::App,
        request: &RunRequest,
        import: crate::imports::Record,
    ) -> Result<(), String> {
        let source = match crate::imports::source_root(app, &import.source).await {
            Ok(source) => source,
            Err(_) => return self.import_unavailable(),
        };
        let target = crate::context::native_profile_root(&request.agent.provider).await?;
        self.fork_import(source, target, request, import).await
    }

    /// Copies the imported session from its source profile into the selected one, where the
    /// reply forks it.
    pub(crate) async fn fork_import(
        &mut self,
        source: PathBuf,
        target: PathBuf,
        request: &RunRequest,
        import: crate::imports::Record,
    ) -> Result<(), String> {
        let provider = &request.agent.provider;
        let selected = crate::profiles::current();
        let found = {
            let (source, provider, id) = (source.clone(), provider.clone(), import.session.clone());
            let path = import.path.clone();
            crate::panics::spawn_blocking_tokio(move || match path {
                // The very transcript the chat was imported from.
                Some(relative) => Ok(crate::imports::transcript_in(
                    &source,
                    &source.join(relative),
                    &id,
                )),
                None => crate::native_instructions::find_record(&source, &provider, &id),
            })
            .await
            .map_err(|_| "Cannot read the imported session")??
        };
        let Some(found) = found else {
            return self.import_unavailable();
        };
        let snapshot =
            snapshot_off_thread(source, target, provider, &import.session, Some(found)).await?;
        self.transfer_path = Some(crate::shared_context::native_path(
            &snapshot,
            selected.distribution.as_deref(),
        )?);
        self.transfer_file = Some(Arc::new(snapshot));
        self.resumed = true;
        self.instructions_changed = !request.agent.instructions.trim().is_empty();
        Ok(())
    }

    fn import_unavailable(&mut self) -> Result<(), String> {
        self.transfer_from = None;
        self.import_missing = true;
        Ok(())
    }

    /// Claude Code deletes a transcript some time after its last write (`retention`), and the
    /// Claude app, the terminal or the user may as well. A reply that would resume a Claude session
    /// whose transcript is gone starts a new session from the saved messages instead, as after a
    /// rewind, and reports whether it did. Only a transcript known to be missing counts: when the
    /// profile's transcripts cannot be read, the CLI resumes as before. `cwd` is the folder the
    /// CLI runs in, which names the transcript's folder.
    pub async fn verify_transcript(
        &mut self,
        exe: &crate::providers::Executable,
        cwd: Option<String>,
    ) -> bool {
        if exe.provider != "claude" || !self.resumed || self.transfer_path.is_some() {
            return false;
        }
        let Ok(config) = crate::context::resolved_profile_root(exe).await else {
            return false;
        };
        let id = self.id().to_string();
        let present = crate::panics::spawn_blocking_tokio(move || {
            claude_transcript(&config, &id, cwd.as_deref())
        })
        .await
        .ok()
        .flatten();
        if present != Some(false) {
            return false;
        }
        self.start_over();
        true
    }

    /// A new native session, bootstrapped from the saved messages, replaces the bound one.
    fn start_over(&mut self) {
        self.resumed = false;
        self.transcript_missing = true;
        self.instructions_changed = false;
        self.pages_rule_changed = false;
        self.reservations_rule_changed = false;
        self.shared_context_changed = false;
        self.unconfirmed_message = None;
        self.record.id = uuid::Uuid::new_v4().to_string();
    }

    // Persist immediately when the provider confirms its parent identity, before
    // forwarding further output, so stopped/failed replies can resume as well.
    pub fn bind(&self, id: &str, received: bool) -> Result<(), String> {
        self.write_binding(id, received, None)
    }

    /// Binds a Codex thread whose turn has started, recording that turn for this reply so a later
    /// rewind or fork can go through it.
    pub fn bind_turn(&self, thread: &str, run: &str, turn: &str) -> Result<(), String> {
        self.write_binding(
            thread,
            true,
            Some(ReplyTurn {
                run: run.into(),
                thread: thread.into(),
                turn: turn.into(),
            }),
        )
    }

    fn write_binding(
        &self,
        id: &str,
        received: bool,
        turn: Option<ReplyTurn>,
    ) -> Result<(), String> {
        uuid::Uuid::parse_str(id)
            .map_err(|_| "The provider returned an invalid native session identity")?;
        if self.resumed
            && self.transfer_path.is_none()
            && self.native_fork.is_none()
            && id != self.id()
        {
            return Err(
                "The provider did not resume the requested native session. The reply was stopped."
                    .into(),
            );
        }
        let mut record = self.record.clone();
        record.id = id.into();
        record.received = received;
        // Until the session answers, what it had missed may not have reached it either.
        if let Some(first) = (self.missed.first()).filter(|_| self.resumed && !received) {
            record.history.truncate(*first);
            record.received = self.unconfirmed_message.is_none();
        }
        let has_read = !self.resumed || received && self.tells;
        record.knows = self.knows.clone().filter(|_| !has_read);
        // Each write has all of them, whatever it is for.
        let mut begun = (self.begun.lock()).unwrap_or_else(std::sync::PoisonError::into_inner);
        let is_known = |turn: &ReplyTurn| begun.iter().any(|own| own.turn == turn.turn);
        let new = turn.filter(|turn| !is_known(turn));
        begun.extend(new);
        record.turns.extend(begun.iter().cloned());
        write_record(&self.path, &record)
    }
}

/// The directory of the account a binding's scope names, found in the host's own registry, for a chat
/// in `location`. `None` when no connection on this computer matches it.
async fn source_profile(
    app: &crate::App,
    request: &RunRequest,
    location: Option<&crate::folders::ChatLocation>,
    scope: &str,
) -> Result<Option<PathBuf>, String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let unreadable = "Cannot read account registry";
    let fleet = crate::saved::fleet(&root, unreadable, unreadable)?;
    let provider = &request.agent.provider;
    let selected = crate::profiles::current();
    let mut candidates = vec![None];
    candidates.extend(
        fleet["connections"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["id"].as_str().map(|id| Some(id.to_string()))),
    );
    for connection in candidates {
        let Ok(mut profile) = crate::profiles::resolve(app, provider, connection.as_deref()) else {
            continue;
        };
        profile.folder_distribution = selected.folder_distribution.clone();
        for variant in source_variants(profile) {
            let matches = crate::profiles::scope(variant.clone(), async {
                identity(provider, location).is_ok_and(|i| i.scope.matches(scope))
            })
            .await;
            if matches {
                return crate::profiles::scope(variant, async {
                    crate::context::native_profile_root(provider).await
                })
                .await
                .map(Some);
            }
        }
    }
    Ok(None)
}

/// Whether a transcript entry starts another reply of the chat: a message the user sent, a
/// message another session sent the idle CLI (`peer_replies`; one a reply reads while it runs is
/// an attachment of that reply), or a slash command, which Claude Code records without an origin,
/// a compaction it asked for ahead of its command. The reply's own steering is a message too, of
/// that reply.
fn starts_reply(entry: &serde_json::Value, steering: &[String]) -> bool {
    match entry["type"].as_str() {
        Some("user") => {
            if entry["uuid"]
                .as_str()
                .is_some_and(|id| steering.iter().any(|input| input == id))
            {
                return false;
            }
            let content = &entry["message"]["content"];
            let text = content.as_str().or_else(|| content[0]["text"].as_str());
            matches!(entry["origin"]["kind"].as_str(), Some("human" | "peer"))
                || text.is_some_and(|text| text.starts_with("<command-"))
        }
        Some("system") => {
            entry["subtype"] == "compact_boundary"
                && entry["compactMetadata"]["trigger"] == "manual"
        }
        _ => false,
    }
}

/// Whether a transcript entry is part of the conversation so far, rather than what Claude Code or
/// Agent Studio put ahead of the next message (attachments, a reply's context, command output).
fn in_conversation(entry: &serde_json::Value) -> bool {
    match entry["type"].as_str() {
        Some("assistant") => true,
        Some("user") => {
            let tool_result = entry["message"]["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_result"));
            tool_result || entry["origin"].is_object() || entry["isCompactSummary"] == true
        }
        Some("system") => entry["subtype"] == "compact_boundary",
        _ => false,
    }
}

/// Whether a transcript entry is a message of no person's that begins a turn of the CLI's own,
/// such as the report of background work (`origin.kind` `task-notification`). It begins a reply of
/// the chat when the turn's first message of the model's own is one of `reports`; otherwise its
/// turn went unseen, or belongs to the reply that waited for that work.
fn reported(entry: &serde_json::Value) -> bool {
    entry["type"] == "user"
        && entry["origin"]["kind"]
            .as_str()
            .is_some_and(|kind| !matches!(kind, "human" | "peer"))
        && !entry["message"]["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_result"))
}

/// Where a copy of a Claude transcript ends to hold what the session held when `reply` ended:
/// `None` when the reply is not in this transcript, `Some(None)` when nothing came after it. The
/// transcript is append-only and a fork begins a new one, so what comes before that place in the
/// file is the conversation as it stood then, compactions included. `reports` are the chat's
/// replies that took over a turn its CLI began for its background work (`Record::reports`).
fn find_cut(
    path: &Path,
    reply: &LastReply,
    reports: &[String],
) -> Result<Option<Option<u64>>, String> {
    use std::io::{BufRead, BufReader};
    let file = File::open(path).map_err(|_| "Cannot read the native transcript")?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut line = Vec::new();
    let (mut offset, mut kept, mut found, mut cut) = (0u64, 0u64, false, None);
    // Where the conversation stood before a report, until the turn it began shows whose it is.
    let mut before_report = None;
    loop {
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .map_err(|_| "Cannot read the native transcript")?;
        // A line still being written comes after any place a finished reply can end.
        if read == 0 || !line.ends_with(b"\n") {
            break;
        }
        offset += read as u64;
        let Ok(entry) = serde_json::from_slice::<serde_json::Value>(&line) else {
            continue;
        };
        if entry["isSidechain"] == true {
            continue;
        }
        if entry["uuid"] == reply.run_id.as_str() {
            found = true;
            cut = None;
            kept = offset;
            before_report = None;
            continue;
        }
        if found && cut.is_none() {
            if starts_reply(&entry, &reply.steering) {
                cut = Some(kept);
            } else if reported(&entry) {
                before_report.get_or_insert(kept);
            } else if entry["type"] == "assistant" {
                let uuid = entry["uuid"].as_str().unwrap_or_default();
                if let Some(at) = before_report.take() {
                    if reports.iter().any(|run| run == uuid) {
                        cut = Some(at);
                    }
                }
            }
        }
        if in_conversation(&entry) {
            kept = offset;
        }
    }
    Ok(found.then_some(cut))
}

/// A copy of the nearest session's transcript that holds `reply`, ending where that reply ended.
fn cut_snapshot(
    source: &Path,
    target: &Path,
    sessions: &[String],
    reply: &LastReply,
    reports: &[String],
) -> Result<Option<tempfile::TempPath>, String> {
    std::fs::create_dir_all(target).map_err(|_| "Cannot access the selected profile")?;
    for id in sessions {
        let Some(path) = crate::native_instructions::find_record(source, "claude", id)? else {
            continue;
        };
        let Some(end) = find_cut(&path, reply, reports)? else {
            continue;
        };
        let copy = read_transcript(source, target, "claude", id, Some(path), end)?;
        return Ok(Some(copy.copy.into_temp_path()));
    }
    Ok(None)
}

/// A transcript, or the recorded prefix of a history ancestor, validated as it is copied into
/// the destination profile.
struct Transcript {
    path: PathBuf,
    copy: tempfile::NamedTempFile,
    len: u64,
    base: Option<(String, u64)>,
    prefix: bool,
}
/// `path` names the transcript when the caller already found it; otherwise it is found by id.
/// The copy streams, so an account switch or an import carries a session whole, however long.
fn read_transcript(
    source: &Path,
    target: &Path,
    provider: &str,
    id: &str,
    path: Option<PathBuf>,
    prefix: Option<u64>,
) -> Result<Transcript, String> {
    use std::io::{BufRead, BufReader, BufWriter, Read};
    let path = match path {
        Some(path) => path,
        None => crate::native_instructions::find_record(source, provider, id)?.ok_or(
            "The previous native transcript or its history ancestor is unavailable. No display-history fallback was sent.",
        )?,
    };
    if prefix == Some(0) {
        return Err("The native history boundary is invalid".into());
    }
    let mut copy = tempfile::Builder::new()
        .prefix("studio-transfer-")
        .suffix(".jsonl")
        .tempfile_in(target)
        .map_err(|_| "Cannot prepare the native transcript snapshot")?;
    let file = File::open(&path).map_err(|_| "Cannot read the bound native transcript")?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file.take(prefix.unwrap_or(u64::MAX)));
    let mut writer = BufWriter::with_capacity(1024 * 1024, copy.as_file_mut());
    let mut line = Vec::new();
    let mut len = 0u64;
    let mut verified = false;
    let mut base = None;
    loop {
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .map_err(|_| "Cannot read the bound native transcript")?;
        if read == 0 {
            break;
        }
        len += read as u64;
        if !line.ends_with(b"\n") {
            if prefix.is_some_and(|size| len != size) {
                return Err(
                    "The native history ancestor is shorter than its recorded boundary".into(),
                );
            }
            return Err(
                "The native transcript has an unfinished record. Retry after its writer finishes."
                    .into(),
            );
        }
        if !line.iter().all(u8::is_ascii_whitespace) {
            let record: serde_json::Value = serde_json::from_slice(&line).map_err(|_| {
                "The native transcript is malformed; no partial history was transferred"
            })?;
            if provider == "codex" && record["type"] == "session_meta" {
                if verified || record["payload"]["id"] != id {
                    return Err("The native transcript identity does not match its binding".into());
                }
                verified = true;
                let meta = &record["payload"];
                if !meta["history_base"].is_null() {
                    let parent = meta["history_base"]["thread_id"]
                        .as_str()
                        .filter(|id| uuid::Uuid::parse_str(id).is_ok())
                        .ok_or("The native history ancestor identity is invalid")?;
                    let end = meta["history_base"]["end_byte_offset"]
                        .as_u64()
                        .ok_or("The native history ancestor boundary is invalid")?;
                    if meta["history_mode"] != "paginated"
                        || meta["history_base"]["end_ordinal_exclusive"]
                            .as_u64()
                            .is_none()
                        || meta["forked_from_id"]
                            .as_str()
                            .is_some_and(|id| id != parent)
                    {
                        return Err(
                            "The native history lineage is unsupported or inconsistent".into()
                        );
                    }
                    base = Some((parent.into(), end));
                }
            } else if provider == "claude" {
                if let Some(session) = record["sessionId"].as_str() {
                    if session != id {
                        return Err(
                            "The native transcript identity does not match its binding".into()
                        );
                    }
                    verified = true;
                }
            }
        }
        writer
            .write_all(&line)
            .map_err(|_| "Cannot write the native transcript snapshot")?;
    }
    if prefix.is_some_and(|size| len != size) {
        return Err("The native history ancestor is shorter than its recorded boundary".into());
    }
    if len == 0 {
        return Err(
            "The native transcript has an unfinished record. Retry after its writer finishes."
                .into(),
        );
    }
    if !verified {
        return Err("The native transcript has no verified session identity".into());
    }
    writer
        .flush()
        .map_err(|_| "Cannot write the native transcript snapshot")?;
    drop(writer);
    copy.as_file()
        .sync_all()
        .map_err(|_| "Cannot flush the native transcript snapshot")?;
    Ok(Transcript {
        path,
        copy,
        len,
        base,
        prefix: prefix.is_some(),
    })
}

/// Whether a file already in the destination holds exactly the copied transcript, or begins
/// with the copied prefix of an ancestor.
fn same_history(existing: &Path, record: &Transcript) -> Result<bool, String> {
    use std::io::{BufReader, Read};
    let unreadable = "Cannot inspect the existing native transcript";
    let file = File::open(existing).map_err(|_| unreadable)?;
    let size = file.metadata().map_err(|_| unreadable)?.len();
    if size < record.len || (!record.prefix && size != record.len) {
        return Ok(false);
    }
    let mut left = BufReader::new(file.take(record.len));
    let mut right = BufReader::new(File::open(record.copy.path()).map_err(|_| unreadable)?);
    let (mut a, mut b) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    loop {
        let read = left.read(&mut a).map_err(|_| unreadable)?;
        if read == 0 {
            return Ok(right.read(&mut b[..1]).map_err(|_| unreadable)? == 0);
        }
        right.read_exact(&mut b[..read]).map_err(|_| unreadable)?;
        if a[..read] != b[..read] {
            return Ok(false);
        }
    }
}

fn transcript_snapshot(
    source: &Path,
    target: &Path,
    provider: &str,
    id: &str,
    path: Option<PathBuf>,
) -> Result<tempfile::TempPath, String> {
    std::fs::create_dir_all(target).map_err(|_| "Cannot access the selected profile")?;
    let current = read_transcript(source, target, provider, id, path, None)?;
    let mut records = vec![current];
    let mut visited = std::collections::HashSet::from([id.to_string()]);
    while let Some((parent, end)) = records.last().and_then(|r| r.base.clone()) {
        if !visited.insert(parent.clone()) {
            return Err("The native history lineage is cyclic".into());
        }
        let record = read_transcript(source, target, provider, &parent, None, Some(end))?;
        records.push(record);
    }
    if provider == "codex" {
        // Native forks retain paginated ancestry. Keep each verified ancestor in the
        // destination profile for later resume/fork, including only its recorded prefix.
        // The random snapshot remains temporary; CLI-owned imported rollouts remain.
        let source_root = source
            .canonicalize()
            .map_err(|_| "Cannot resolve source profile")?;
        let mut imports = Vec::new();
        for record in records.iter().rev() {
            let relative = record
                .path
                .strip_prefix(&source_root)
                .map_err(|_| "Transcript is outside its source profile")?;
            let destination = target.join(relative);
            if destination.exists() {
                // A chat continuing in the profile it came from forks its own rollout.
                if destination.canonicalize().ok().as_ref() == Some(&record.path) {
                    continue;
                }
                if !same_history(&destination, record)? {
                    return Err("A different transcript already exists in the selected profile. Both copies were preserved.".into());
                }
            } else {
                imports.push((destination, record));
            }
        }
        // Validate the entire lineage and existing destinations before writing any import.
        for (destination, record) in imports {
            std::fs::create_dir_all(destination.parent().unwrap())
                .map_err(|_| "Cannot prepare native session storage")?;
            let mut file = tempfile::NamedTempFile::new_in(destination.parent().unwrap())
                .map_err(|_| "Cannot stage native history")?;
            std::io::copy(
                &mut File::open(record.copy.path()).map_err(|_| "Cannot write native history")?,
                file.as_file_mut(),
            )
            .map_err(|_| "Cannot write native history")?;
            file.as_file()
                .sync_all()
                .map_err(|_| "Cannot flush native history")?;
            file.persist_noclobber(&destination).map_err(|_| {
                "Cannot stage the native transcript without replacing existing history"
            })?;
        }
    }
    Ok(records.swap_remove(0).copy.into_temp_path())
}

/// Copies a transcript off the async runtime: an imported session can be hundreds of megabytes.
async fn snapshot_off_thread(
    source: PathBuf,
    target: PathBuf,
    provider: &str,
    id: &str,
    path: Option<PathBuf>,
) -> Result<tempfile::TempPath, String> {
    let (provider, id) = (provider.to_string(), id.to_string());
    crate::panics::spawn_blocking_tokio(move || {
        transcript_snapshot(&source, &target, &provider, &id, path)
    })
    .await
    .map_err(|_| "Cannot copy the native transcript".to_string())?
}

/// Whether the Claude profile at `config` holds the transcript of session `id`, kept as
/// `projects/<folder>/<id>.jsonl` where the folder is named after the one the CLI ran in, every
/// character but ASCII letters and digits turned into `-`. That name is tried first, then every
/// project folder, since a folder can be moved or named differently. `None` when the projects
/// folder cannot be read.
fn claude_transcript(config: &Path, id: &str, cwd: Option<&str>) -> Option<bool> {
    let projects = config.join("projects");
    let name = format!("{id}.jsonl");
    if let Some(cwd) = cwd {
        let folder: String = cwd
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        // Claude Code shortens longer names with a hash this does not compute.
        if folder.len() <= 200 && projects.join(folder).join(&name).is_file() {
            return Some(true);
        }
    }
    for entry in std::fs::read_dir(&projects).ok()? {
        if entry.ok()?.path().join(&name).is_file() {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_transfers_keep_paginated_ancestors_and_their_exact_recorded_prefixes() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let parent = uuid::Uuid::new_v4().to_string();
        let child = uuid::Uuid::new_v4().to_string();
        let directory = source.path().join("sessions/2026/09/20");
        std::fs::create_dir_all(&directory).unwrap();
        let name = |id: &str| format!("rollout-2026-09-20-{id}.jsonl");
        let ancestor = format!(
            "{}\n{}\n",
            json!({"type":"session_meta","payload":{"id":parent}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","output":"tool-only context"}})
        );
        let source_bytes = format!(
            "{ancestor}{}\n",
            json!({"type":"response_item","payload":{"type":"message","content":"later branch content excluded"}})
        );
        std::fs::write(directory.join(name(&parent)), &source_bytes).unwrap();
        let leaf = format!(
            "{}\n",
            json!({"type":"session_meta","payload":{"id":child,"history_mode":"paginated","forked_from_id":parent,"history_base":{"thread_id":parent,"end_byte_offset":ancestor.len(),"end_ordinal_exclusive":2}}})
        );
        std::fs::write(directory.join(name(&child)), &leaf).unwrap();
        let temporary =
            transcript_snapshot(source.path(), target.path(), "codex", &child, None).unwrap();
        drop(temporary);
        let imported = target.path().join("sessions/2026/09/20");
        assert_eq!(
            std::fs::read_to_string(imported.join(name(&parent))).unwrap(),
            ancestor
        );
        assert_eq!(
            std::fs::read_to_string(imported.join(name(&child))).unwrap(),
            leaf
        );
        assert_eq!(
            std::fs::read_to_string(directory.join(name(&parent))).unwrap(),
            source_bytes
        );
        // A subsequent transfer can resolve the entire native lineage from the recipient.
        let next = tempfile::tempdir().unwrap();
        transcript_snapshot(target.path(), next.path(), "codex", &child, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(next.path().join("sessions/2026/09/20").join(name(&parent)))
                .unwrap(),
            ancestor
        );
        // Existing longer original histories are preserved when returning to their account.
        transcript_snapshot(target.path(), source.path(), "codex", &child, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(directory.join(name(&parent))).unwrap(),
            source_bytes
        );
        std::fs::remove_file(directory.join(name(&parent))).unwrap();
        let missing_target = tempfile::tempdir().unwrap();
        assert!(
            transcript_snapshot(source.path(), missing_target.path(), "codex", &child, None,)
                .unwrap_err()
                .contains("ancestor is unavailable")
        );
        assert_eq!(std::fs::read_dir(missing_target.path()).unwrap().count(), 0);
    }

    #[test]
    fn codex_rejects_cyclic_or_incomplete_lineage_before_importing_anything() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let directory = source.path().join("sessions/2026/09/20");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("rollout-2026-09-20-{id}.jsonl"));
        let row = json!({"type":"session_meta","payload":{"id":id,"history_mode":"paginated","history_base":{"thread_id":id,"end_byte_offset":1,"end_ordinal_exclusive":1}}});
        std::fs::write(path, format!("{row}\n")).unwrap();
        assert!(
            transcript_snapshot(source.path(), target.path(), "codex", &id, None,)
                .unwrap_err()
                .contains("cyclic")
        );
        assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn account_transfer_snapshots_only_the_bound_complete_transcript() {
        for provider in ["codex", "claude"] {
            let source = tempfile::tempdir().unwrap();
            let target = tempfile::tempdir().unwrap();
            let id = uuid::Uuid::new_v4().to_string();
            let parent = source.path().join(if provider == "codex" {
                "sessions/2026/09/20"
            } else {
                "projects/fixture"
            });
            std::fs::create_dir_all(&parent).unwrap();
            let path = parent.join(if provider == "codex" {
                format!("rollout-2026-09-20-{id}.jsonl")
            } else {
                format!("{id}.jsonl")
            });
            let record = if provider == "codex" {
                json!({"type":"session_meta","payload":{"id":id}})
            } else {
                json!({"type":"user","sessionId":id,"message":{"content":"fixture"}})
            };
            let bytes = format!("{record}\n");
            std::fs::write(&path, &bytes).unwrap();
            std::fs::write(target.path().join("auth.json"), "do-not-copy-or-change").unwrap();
            let snapshot =
                transcript_snapshot(source.path(), target.path(), provider, &id, None).unwrap();
            assert_eq!(std::fs::read(&snapshot).unwrap(), bytes.as_bytes());
            assert_eq!(std::fs::read(&path).unwrap(), bytes.as_bytes());
            assert_eq!(
                std::fs::read_to_string(target.path().join("auth.json")).unwrap(),
                "do-not-copy-or-change"
            );
            let snapshot_path = snapshot.to_path_buf();
            drop(snapshot);
            assert!(!snapshot_path.exists());
            std::fs::write(&path, record.to_string()).unwrap();
            assert!(
                transcript_snapshot(source.path(), target.path(), provider, &id, None,)
                    .unwrap_err()
                    .contains("unfinished")
            );
            std::fs::write(&path, "{broken}\n").unwrap();
            assert!(
                transcript_snapshot(source.path(), target.path(), provider, &id, None,)
                    .unwrap_err()
                    .contains("malformed")
            );
            let foreign = bytes.replace(&id, &uuid::Uuid::new_v4().to_string());
            std::fs::write(&path, foreign).unwrap();
            assert!(
                transcript_snapshot(source.path(), target.path(), provider, &id, None,)
                    .unwrap_err()
                    .contains("identity")
            );
        }
    }

    #[tokio::test]
    async fn transferred_sessions_keep_native_context_and_disable_removed_shared_sources() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let a = profile("claude");
        let mut b = a.clone();
        b.id = uuid::Uuid::new_v4().to_string();
        r.shared_context.source = "shared-source".into();
        crate::profiles::scope(a, async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), true).unwrap();
        })
        .await;
        r.messages.extend([
            message("assistant", "READY"),
            message("user", "Recall tool output"),
        ]);
        r.shared_context = Default::default();
        let mut switched = crate::profiles::scope(b, async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        switched.resumed = true;
        switched.transfer_path = Some("host-owned-snapshot.jsonl".into());
        assert!(switched.shared_context_changed);
        r.native_session = Some(switched);
        let context = r.native_context().unwrap();
        assert!(context.contains("sharing is now disabled"));
        assert!(!context.contains("READY") && !context.contains("earlier context only"));
        assert!(!r.native_image_message(0));
        let returned = uuid::Uuid::new_v4().to_string();
        r.native_session
            .as_ref()
            .unwrap()
            .bind(&returned, false)
            .unwrap();
        assert_eq!(saved(r.native_session.as_ref().unwrap()).id, returned);
    }

    #[test]
    fn a_linked_account_whose_servers_changed_is_not_told_that_it_shares_nothing() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.shared_context.source = "computer".into();
        r.shared_context.native = true;
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(session.id(), true).unwrap();
        drop(session);
        r.messages
            .extend([message("assistant", "READY"), message("user", "Continue")]);
        r.shared_context.mcp_digest = 7;
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().shared_context_changed);
        let context = r.native_context().unwrap_or_default();
        assert!(!context.contains("sharing is now disabled"), "{context}");
    }

    #[tokio::test]
    async fn a_terminal_login_made_separate_is_detected_as_an_account_switch_with_its_old_source() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let terminal = profile("codex");
        let mut separate = terminal.clone();
        separate.root = Some(PathBuf::from("C:/profiles/codex/separate"));
        separate.isolated = true;
        crate::profiles::scope(terminal.clone(), async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), true).unwrap();
        })
        .await;
        r.messages
            .extend([message("assistant", "READY"), message("user", "Continue")]);
        let switched = crate::profiles::scope(separate.clone(), async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(switched.switched_account);
        let variants = source_variants(separate.clone());
        assert_eq!(variants.len(), 2);
        assert!(variants[1].root.is_none() && !variants[1].isolated);
        assert_eq!(variants[1].id, separate.id);
        let previous = saved(&switched).scope;
        let reproduced = crate::profiles::scope(variants[1].clone(), async {
            identity(&r.agent.provider, None).unwrap().scope.text
        })
        .await;
        assert_eq!(reproduced, previous);
        assert_eq!(source_variants(terminal).len(), 1);
    }
    #[test]
    fn a_session_s_request_without_messages_makes_its_input_without_ending_the_app() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
        r.messages.clear();
        for resumed in [false, true] {
            session.resumed = resumed;
            r.native_session = Some(session);
            let input = r.stdin_payload();
            let last: serde_json::Value =
                serde_json::from_str(input.lines().last().unwrap()).unwrap();
            assert_eq!(last["message"]["content"][0]["text"], "");
            session = r.native_session.take().unwrap();
        }
    }
    #[test]
    fn a_binding_from_before_the_image_store_continues_once_its_images_are_references() {
        let root = tempfile::tempdir().unwrap();
        let png = STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=")
            .unwrap();
        let mut r = request();
        r.messages[0] = serde_json::from_value(json!({"role":"user","text":"Look","images":[{"id":uuid::Uuid::new_v4(),"name":"shot.png","mediaType":"image/png","data":STANDARD.encode(&png)}]})).unwrap();
        // A reply sent while images traveled inline records the binding.
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(session.id(), true).unwrap();
        let bound = session.id().to_string();
        drop(session);
        // The image then moves into the store, and the next reply names it by hash.
        let stored = crate::chat_images::store(&root.path().join("images"), &png).unwrap();
        let image = &mut r.messages[0].images[0];
        (image.data, image.hash, image.bytes) =
            (None, Some(stored.hash.clone()), Some(stored.bytes));
        r.messages.push(message("assistant", "A small square"));
        r.messages.push(message("user", "And now?"));
        let resumed = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(resumed.resumed);
        assert_eq!(resumed.id(), bound);
        resumed.bind(resumed.id(), true).unwrap();
        drop(resumed);
        // The binding now records references, so it continues without the bytes.
        std::fs::remove_file(root.path().join("images").join(&stored.hash)).unwrap();
        r.messages.push(message("assistant", "Still a square"));
        r.messages.push(message("user", "Once more"));
        let again = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(again.resumed);
        assert_eq!(again.id(), bound);
    }
    fn imported(root: &Path, request: &RunRequest, provider: &str) -> String {
        let session = uuid::Uuid::new_v4().to_string();
        crate::imports::write_record(
            root,
            request.conversation_id.as_deref().unwrap(),
            &crate::imports::Record {
                version: 1,
                source: crate::imports::Source {
                    provider: provider.into(),
                    environment_id: uuid::Uuid::new_v4().to_string(),
                    connection_id: None,
                },
                session: session.clone(),
                imported_at: 1,
                path: None,
            },
        )
        .unwrap();
        session
    }
    #[test]
    fn an_imported_chat_forks_its_own_session_on_its_first_reply_only() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.messages = vec![
            message("user", "Imported question"),
            message("assistant", "Imported answer"),
            message("user", "Next"),
        ];
        let source = imported(root.path(), &r, "claude");
        let mut first = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(first.switched_account && !first.resumed && !first.history_rewritten);
        assert_eq!(first.imported(), Some("claude"));
        assert_ne!(first.id(), source, "The fork gets its own session");
        // As prepare_transfer leaves it once the source transcript is copied.
        first.resumed = true;
        first.transfer_path = Some("host-owned-snapshot.jsonl".into());
        assert_eq!(first.transfer_id(), Some(source.as_str()));
        r.native_session = Some(first);
        let context = r.native_context().unwrap();
        assert!(
            context.contains("began in Claude Code")
                && context.contains(super::super::visualize::POINTER)
        );
        assert!(!context.contains("Imported question") && !context.contains("Imported answer"));
        assert_eq!(r.native_user_text(), "Next");
        let first = r.native_session.take().unwrap();
        let fork = uuid::Uuid::new_v4().to_string();
        first.bind(&fork, true).unwrap();
        drop(first);
        // Later replies resume the fork; the import no longer applies.
        r.messages
            .extend([message("assistant", "Answer"), message("user", "More")]);
        let later = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(later.resumed && !later.switched_account && later.imported().is_none());
        assert_eq!(later.id(), fork);
    }
    #[test]
    fn an_imported_codex_thread_keeps_its_own_tools_and_a_rewind_starts_over() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.agent.provider = "codex".into();
        imported(root.path(), &r, "codex");
        let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.resumed = true;
        session.transfer_path = Some("host-owned-snapshot.jsonl".into());
        r.native_session = Some(session);
        let context = r.native_context().unwrap();
        assert!(context.contains("began in Codex"));
        assert!(!context.contains(super::super::visualize::POINTER));
        // Naming a fence's shell needs no tool, so the thread learns it too.
        assert!(context.contains(crate::console::GUIDANCE));
        // A rewind before the first reply replaced the history the imported session holds.
        let mut rewound = request();
        imported(root.path(), &rewound, "claude");
        rewound.history_revision = 1;
        let fresh = Session::prepare(root.path(), &rewound).unwrap().unwrap();
        assert!(fresh.history_rewritten && !fresh.switched_account && !fresh.resumed);
        assert!(fresh.imported().is_none());
        // An import belongs to its own agent.
        let mut other = request();
        imported(root.path(), &other, "claude");
        other.agent.provider = "codex".into();
        assert!(Session::prepare(root.path(), &other).is_err());
    }
    #[tokio::test]
    async fn an_import_forks_within_its_own_profile_and_starts_over_when_the_session_is_gone() {
        for provider in ["claude", "codex"] {
            let root = tempfile::tempdir().unwrap();
            let store = tempfile::tempdir().unwrap();
            let mut r = request();
            r.agent.provider = provider.into();
            r.messages = vec![
                message("user", "Earlier question"),
                message("assistant", "Earlier answer"),
                message("user", "Next"),
            ];
            let id = imported(root.path(), &r, provider);
            let (folder, name, record) = if provider == "codex" {
                (
                    "sessions/2026/09/20",
                    format!("rollout-2026-09-20-{id}.jsonl"),
                    json!({"type":"session_meta","payload":{"id":id}}),
                )
            } else {
                (
                    "projects/C--work",
                    format!("{id}.jsonl"),
                    json!({"type":"user","sessionId":id,"message":{"content":"Imported"}}),
                )
            };
            let directory = store.path().join(folder);
            std::fs::create_dir_all(&directory).unwrap();
            let original = format!("{record}\n");
            std::fs::write(directory.join(&name), &original).unwrap();
            let import = crate::imports::record(root.path(), r.conversation_id.as_deref().unwrap())
                .unwrap()
                .unwrap();
            let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
            // Continuing with the account whose profile holds the chat.
            session
                .fork_import(
                    store.path().to_path_buf(),
                    store.path().to_path_buf(),
                    &r,
                    import.clone(),
                )
                .await
                .unwrap();
            assert!(session.resumed && !session.import_missing);
            assert_eq!(session.transfer_id(), Some(id.as_str()));
            let snapshot = session.transfer_path.clone().unwrap();
            assert_eq!(std::fs::read_to_string(&snapshot).unwrap(), original);
            // The original stays as it was, with no second copy beside it.
            assert_eq!(
                std::fs::read_to_string(directory.join(&name)).unwrap(),
                original
            );
            assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
            drop(session);
            assert!(!Path::new(&snapshot).exists(), "The copy is temporary");
            // A session no longer on this computer leaves the reply to start over.
            std::fs::remove_file(directory.join(&name)).unwrap();
            let mut gone = Session::prepare(root.path(), &r).unwrap().unwrap();
            gone.fork_import(
                store.path().to_path_buf(),
                store.path().to_path_buf(),
                &r,
                import,
            )
            .await
            .unwrap();
            assert!(gone.import_missing && !gone.resumed && gone.transfer_id().is_none());
            r.native_session = Some(gone);
            assert!(r.native_context().unwrap().contains("Earlier question"));
        }
    }
    #[tokio::test]
    async fn a_moved_claude_session_forks_the_very_file_it_was_imported_from() {
        let root = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        for (folder, text) in [("C--old", "Old copy"), ("C--new", "Imported copy")] {
            let directory = store.path().join("projects").join(folder);
            std::fs::create_dir_all(&directory).unwrap();
            let record = json!({"type":"user","sessionId":id,"message":{"content":text}});
            std::fs::write(directory.join(format!("{id}.jsonl")), format!("{record}\n")).unwrap();
        }
        let source = crate::imports::Source {
            provider: "claude".into(),
            environment_id: uuid::Uuid::new_v4().to_string(),
            connection_id: None,
        };
        for (path, found) in [
            (format!("projects/C--new/{id}.jsonl"), true),
            ("projects/../escape.jsonl".to_string(), false),
            (
                format!("projects/C--new/{}.jsonl", uuid::Uuid::new_v4()),
                false,
            ),
        ] {
            let mut r = request();
            r.messages = vec![
                message("user", "Earlier question"),
                message("assistant", "Earlier answer"),
                message("user", "Next"),
            ];
            let record = crate::imports::Record {
                version: 1,
                source: source.clone(),
                session: id.clone(),
                imported_at: 1,
                path: Some(path),
            };
            let conversation = r.conversation_id.clone().unwrap();
            crate::imports::write_record(root.path(), &conversation, &record).unwrap();
            let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
            session
                .fork_import(
                    store.path().to_path_buf(),
                    store.path().to_path_buf(),
                    &r,
                    record,
                )
                .await
                .unwrap();
            assert_eq!(session.resumed, found);
            assert_eq!(session.import_missing, !found);
            if found {
                let copy =
                    std::fs::read_to_string(session.transfer_path.as_ref().unwrap()).unwrap();
                assert!(copy.contains("Imported copy") && !copy.contains("Old copy"));
            }
        }
    }
    fn request() -> RunRequest {
        serde_json::from_value(json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"","instructions":"Private guidance"},"messages":[{"role":"user","text":"Private request"}]})).unwrap()
    }
    fn message(role: &str, text: &str) -> super::super::ChatMessage {
        serde_json::from_value(json!({"role":role,"text":text})).unwrap()
    }
    fn profile(provider: &str) -> crate::profiles::Profile {
        crate::profiles::Profile {
            id: uuid::Uuid::new_v4().to_string(),
            provider: provider.into(),
            namespace: "sessions-test".into(),
            ..Default::default()
        }
    }
    fn saved(session: &Session) -> Record {
        serde_json::from_slice(&std::fs::read(&session.path).unwrap()).unwrap()
    }
    fn entry(kind: &str, content: serde_json::Value) -> serde_json::Value {
        json!({"type":kind,"uuid":uuid::Uuid::new_v4(),"message":{"role":kind,"content":content}})
    }
    fn human(id: &str, text: &str) -> serde_json::Value {
        json!({"type":"user","uuid":id,"origin":{"kind":"human"},"message":{"role":"user","content":[{"type":"text","text":text}]}})
    }
    fn answer(text: &str) -> serde_json::Value {
        entry("assistant", json!([{"type":"text","text":text}]))
    }
    fn tool_result(text: &str) -> serde_json::Value {
        entry(
            "user",
            json!([{"type":"tool_result","tool_use_id":"t","content":text}]),
        )
    }
    fn reply_context(text: &str) -> serde_json::Value {
        entry("user", json!([{"type":"text","text":text}]))
    }
    fn attachment() -> serde_json::Value {
        json!({"type":"attachment","uuid":uuid::Uuid::new_v4(),"attachment":{"type":"skill_listing"}})
    }
    fn boundary(trigger: &str) -> serde_json::Value {
        json!({"type":"system","subtype":"compact_boundary","uuid":uuid::Uuid::new_v4(),"parentUuid":null,"compactMetadata":{"trigger":trigger}})
    }
    fn summary(text: &str) -> serde_json::Value {
        let mut line = entry("user", json!(text));
        line["isCompactSummary"] = json!(true);
        line
    }
    /// A Claude transcript as the CLI writes it, one line an entry, each naming its session.
    fn transcript_text(session: &str, entries: &[serde_json::Value]) -> String {
        entries
            .iter()
            .map(|entry| {
                let mut entry = entry.clone();
                entry["sessionId"] = json!(session);
                format!("{entry}\n")
            })
            .collect()
    }
    fn write_transcript(store: &Path, session: &str, entries: &[serde_json::Value]) -> PathBuf {
        let folder = store.join("projects/C--work");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{session}.jsonl"));
        std::fs::write(&path, transcript_text(session, entries)).unwrap();
        path
    }
    fn after(run: &str, steering: &[&str]) -> LastReply {
        LastReply {
            run_id: run.into(),
            steering: steering.iter().map(|id| id.to_string()).collect(),
        }
    }
    /// What a copy cut for `reply` holds of a transcript of `entries`.
    fn kept_text(entries: &[serde_json::Value], reply: &LastReply) -> Option<String> {
        kept_with(entries, reply, &[])
    }
    /// The same, for a chat whose replies `reports` took over turns begun for background work.
    fn kept_with(
        entries: &[serde_json::Value],
        reply: &LastReply,
        reports: &[String],
    ) -> Option<String> {
        let store = tempfile::tempdir().unwrap();
        let session = uuid::Uuid::new_v4().to_string();
        let path = write_transcript(store.path(), &session, entries);
        let snapshot =
            cut_snapshot(store.path(), store.path(), &[session], reply, reports).unwrap()?;
        let kept = std::fs::read_to_string(&snapshot).unwrap();
        // The original stays whole, with no copy of the transcript beside it.
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().lines().count(),
            entries.len()
        );
        Some(kept)
    }
    #[test]
    fn a_copy_ends_where_the_reply_it_continues_after_ended() {
        let (kept, removed) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let entries = [
            reply_context("First reply's context"),
            human(&kept, "Read the file"),
            attachment(),
            entry(
                "assistant",
                json!([{"type":"tool_use","id":"t","name":"Read","input":{}}]),
            ),
            tool_result("TOOL-ONLY-CODEWORD"),
            answer("Done"),
            attachment(),
            reply_context("NEXT-REPLY-CONTEXT"),
            attachment(),
            human(&removed, "DISCARDED-MESSAGE"),
            answer("DISCARDED-ANSWER"),
        ];
        let copy = kept_text(&entries, &after(&kept, &[])).unwrap();
        assert!(copy.contains("TOOL-ONLY-CODEWORD") && copy.contains("Done"));
        for later in [
            "NEXT-REPLY-CONTEXT",
            "DISCARDED-MESSAGE",
            "DISCARDED-ANSWER",
        ] {
            assert!(!copy.contains(later), "{later} came through");
        }
        assert_eq!(copy.lines().count(), 6, "Up to its last answer");
        // Nothing after the reply keeps the transcript whole, trailing entries included.
        let whole = kept_text(&entries[..7], &after(&kept, &[])).unwrap();
        assert_eq!(whole.lines().count(), 7);
        // A reply this transcript does not hold is not cut for at all.
        assert!(kept_text(&entries, &after(&uuid::Uuid::new_v4().to_string(), &[])).is_none());
    }
    #[test]
    fn a_message_another_session_sent_the_idle_cli_begins_a_reply_of_its_own() {
        let ids: Vec<String> = (0..3).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        let (kept, received, next) = (&ids[0], &ids[1], &ids[2]);
        let peer = json!({"type":"user","uuid":received,"isMeta":true,"origin":{"kind":"peer","from":"uds:x","name":"Builder"},"message":{"role":"user","content":"Another Claude session sent a message:\nPEER-MESSAGE"}});
        let entries = [
            human(kept, "Start"),
            answer("KEPT-ANSWER"),
            peer,
            answer("PEER-ANSWER"),
            human(next, "Then this"),
            answer("NEXT-ANSWER"),
        ];
        // A rewind to the reply before it holds neither the message nor its reply.
        let copy = kept_text(&entries, &after(kept, &[])).unwrap();
        assert!(copy.contains("KEPT-ANSWER"));
        assert!(!copy.contains("PEER-MESSAGE") && !copy.contains("PEER-ANSWER"));
        // Its reply is named by the message's id, and ends before the user's next message.
        let copy = kept_text(&entries, &after(received, &[])).unwrap();
        assert!(copy.contains("PEER-MESSAGE") && copy.contains("PEER-ANSWER"));
        assert!(!copy.contains("NEXT-ANSWER"));
    }
    /// What Claude Code 2.1.348 records for a report of background work that begins a turn.
    fn report(text: &str) -> serde_json::Value {
        json!({"type":"user","uuid":uuid::Uuid::new_v4(),"origin":{"kind":"task-notification","producer":"session-task"},"message":{"role":"user","content":format!("<task-notification><summary>{text}</summary></task-notification>")}})
    }
    fn answer_as(id: &str, text: &str) -> serde_json::Value {
        let mut line = answer(text);
        line["uuid"] = json!(id);
        line
    }
    #[test]
    fn a_report_of_background_work_begins_a_reply_once_the_chat_took_its_turn() {
        let ids: Vec<String> = (0..4).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        let (kept, first, second, next) = (&ids[0], &ids[1], &ids[2], &ids[3]);
        let entries = [
            human(kept, "Watch the pull request"),
            answer("KEPT-ANSWER"),
            report("REPORT-ONE"),
            attachment(),
            answer_as(first, "FIRST-REPORT-ANSWER"),
            tool_result("FIRST-REPORT-TOOL"),
            answer("FIRST-REPORT-END"),
            report("REPORT-TWO"),
            answer_as(second, "SECOND-REPORT-ANSWER"),
            human(next, "Then this"),
            answer("NEXT-ANSWER"),
        ];
        let reports = vec![first.clone(), second.clone()];
        // A fork through the reply before them holds neither report nor its reply.
        let copy = kept_with(&entries, &after(kept, &[]), &reports).unwrap();
        assert!(copy.contains("KEPT-ANSWER"));
        for later in [
            "REPORT-ONE",
            "FIRST-REPORT-ANSWER",
            "REPORT-TWO",
            "NEXT-ANSWER",
        ] {
            assert!(!copy.contains(later), "{later} came through");
        }
        assert_eq!(copy.lines().count(), 2);
        // A report's reply is named by its first message of the model's own: it holds its report
        // and its work, and ends before the next report.
        let copy = kept_with(&entries, &after(first, &[]), &reports).unwrap();
        for held in [
            "REPORT-ONE",
            "FIRST-REPORT-ANSWER",
            "FIRST-REPORT-TOOL",
            "FIRST-REPORT-END",
        ] {
            assert!(copy.contains(held), "{held} was cut");
        }
        assert!(!copy.contains("REPORT-TWO") && !copy.contains("SECOND-REPORT-ANSWER"));
        // The last ends before the user's next message.
        let copy = kept_with(&entries, &after(second, &[]), &reports).unwrap();
        assert!(copy.contains("SECOND-REPORT-ANSWER") && !copy.contains("NEXT-ANSWER"));
        // A turn no reply took, or one a reply waited for, stays with the reply before it.
        let copy = kept_with(&entries, &after(kept, &[]), &[]).unwrap();
        assert!(copy.contains("FIRST-REPORT-END") && copy.contains("SECOND-REPORT-ANSWER"));
        assert!(!copy.contains("NEXT-ANSWER"));
    }
    #[test]
    fn a_report_of_background_work_reached_the_session_itself() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let conversation = r.conversation_id.clone().unwrap();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        drop(session);
        let text = "Background command \"CI\" completed (exit code 0)";
        r.messages.extend([
            message("assistant", "Watching."),
            message(
                "user",
                &format!("{REPORT_MESSAGE}{}", json!({ "text": text })),
            ),
            message("assistant", "CI passed."),
            message("user", "Next"),
        ]);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(session.resumed && !session.history_rewritten && !session.retry);
        drop(session);
        // Also once an app or relay of an earlier release keeps it as an ordinary message.
        r.messages[2] = message("user", text);
        let unrecorded = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert_eq!(unrecorded.missed, [2, 3]);
        drop(unrecorded);
        let run = uuid::Uuid::new_v4().to_string();
        note_own_turn(root.path(), &conversation, text, Some(&run)).unwrap();
        note_own_turn(root.path(), &conversation, text, Some(&run)).unwrap();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(session.resumed && !session.history_rewritten && session.missed.is_empty());
        // The reply's run stays named for later forks, once a reply bound the session again.
        session.bind(&id, true).unwrap();
        drop(session);
        let record: serde_json::Value = serde_json::from_slice(
            &std::fs::read(
                root.path()
                    .join("native-sessions")
                    .join(format!("{conversation}.json")),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(record["reports"], json!([run]));
        assert!(record.get("peer_messages").is_none());
    }
    #[test]
    fn a_message_another_chat_sent_reached_the_session_itself() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        drop(session);
        r.messages.extend([
            message("assistant", "First answer"),
            message(
                "user",
                &format!("{PEER_MESSAGE}{}", json!({"from":"Builder","text":"Done"})),
            ),
            message("assistant", "Thanks, noted."),
            message("user", "Next"),
        ]);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(session.resumed && !session.history_rewritten && !session.retry);
        assert_eq!(session.id(), id);
    }
    #[test]
    fn a_message_another_chat_sent_still_counts_as_received_once_its_sender_is_left_out() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let conversation = r.conversation_id.clone().unwrap();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        drop(session);
        // An app or relay of an earlier release keeps it as an ordinary message.
        r.messages.extend([
            message("assistant", "First answer"),
            message("user", "Your build is done."),
            message("assistant", "Thanks, noted."),
            message("user", "Next"),
        ]);
        let unrecorded = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert_eq!(unrecorded.missed, [2, 3]);
        drop(unrecorded);
        note_own_turn(root.path(), &conversation, "Your build is done.", None).unwrap();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(session.resumed && !session.history_rewritten && !session.retry);
        assert!(session.missed.is_empty());
        assert_eq!(session.id(), id);
        // What the session received is in the history it binds from then on.
        session.bind(&id, true).unwrap();
        drop(session);
        let record: serde_json::Value = serde_json::from_slice(
            &std::fs::read(
                root.path()
                    .join("native-sessions")
                    .join(format!("{conversation}.json")),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(record.get("peer_messages").is_none());
        // A chat without a session has nothing to record.
        let other = uuid::Uuid::new_v4().to_string();
        note_own_turn(root.path(), &other, "Hello", None).unwrap();
        assert!(!root
            .path()
            .join("native-sessions")
            .join(format!("{other}.json"))
            .exists());
    }
    #[test]
    fn a_reply_keeps_its_steering_and_retries_go_with_the_attempt_they_retry() {
        let ids: Vec<String> = (0..4).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        let (kept, steer, first, retry) = (&ids[0], &ids[1], &ids[2], &ids[3]);
        let entries = [
            human(kept, "Start"),
            answer("Working"),
            human(steer, "STEERING-IT-TOOK"),
            answer("LAST-OF-THE-REPLY"),
            human(first, "DISCARDED-FIRST-ATTEMPT"),
            answer("A partial answer"),
            human(retry, "Continue the previous request"),
            answer("RETRIED-ANSWER"),
        ];
        let copy = kept_text(&entries, &after(kept, &[steer.as_str()])).unwrap();
        assert!(copy.contains("STEERING-IT-TOOK") && copy.contains("LAST-OF-THE-REPLY"));
        assert!(!copy.contains("DISCARDED-FIRST-ATTEMPT") && !copy.contains("RETRIED-ANSWER"));
        // Steering the reply did not record reads as the next message, which keeps less.
        let copy = kept_text(&entries, &after(kept, &[])).unwrap();
        assert!(copy.contains("Working") && !copy.contains("STEERING-IT-TOOK"));
        // A retried reply's own id is its last attempt: what came before it stays.
        let copy = kept_text(&entries, &after(retry, &[])).unwrap();
        assert_eq!(copy.lines().count(), entries.len());
        assert!(copy.contains("DISCARDED-FIRST-ATTEMPT"));
    }
    #[test]
    fn a_copy_goes_back_across_compactions_and_keeps_those_it_follows() {
        let ids: Vec<String> = (0..4).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        let (first, compact, third, fourth) = (&ids[0], &ids[1], &ids[2], &ids[3]);
        let mut command = entry("user", json!("<command-name>/compact</command-name>"));
        command["uuid"] = json!(compact);
        let mut caveat = entry(
            "user",
            json!("<local-command-caveat>Caveat</local-command-caveat>"),
        );
        caveat["isMeta"] = json!(true);
        let entries = [
            human(first, "First"),
            tool_result("BEFORE-COMPACTION-RESULT"),
            answer("First answer"),
            // A /compact reply, as Claude Code records one.
            boundary("manual"),
            summary("MANUAL-SUMMARY"),
            caveat,
            command,
            entry(
                "user",
                json!("<local-command-stdout>Compacted</local-command-stdout>"),
            ),
            attachment(),
            human(third, "Third"),
            answer("Third answer"),
            // A compaction during a reply belongs to that reply.
            boundary("auto"),
            summary("AUTOMATIC-SUMMARY"),
            answer("Third, after compacting"),
            human(fourth, "FOURTH-MESSAGE"),
            answer("Fourth answer"),
        ];
        // From before the /compact: the context as it stood, with no summary.
        let copy = kept_text(&entries, &after(first, &[])).unwrap();
        assert!(copy.contains("BEFORE-COMPACTION-RESULT"));
        assert!(!copy.contains("MANUAL-SUMMARY") && !copy.contains("Third"));
        // From the /compact reply: its summary, nothing after its command.
        let copy = kept_text(&entries, &after(compact, &[])).unwrap();
        assert!(copy.contains("MANUAL-SUMMARY") && !copy.contains("Compacted"));
        assert!(!copy.contains("Third"));
        // From a reply that compacted on its way: all of it.
        let copy = kept_text(&entries, &after(third, &[])).unwrap();
        assert!(copy.contains("AUTOMATIC-SUMMARY") && copy.contains("Third, after compacting"));
        assert!(!copy.contains("FOURTH-MESSAGE"));
    }
    #[test]
    fn a_copy_comes_from_the_nearest_session_holding_the_reply() {
        let store = tempfile::tempdir().unwrap();
        let (older, newer) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let (kept, later) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        write_transcript(
            store.path(),
            &older,
            &[
                human(&kept, "Kept"),
                answer("OLDER-SESSION"),
                human(&later, "Gone"),
            ],
        );
        // The session forked from it starts at a compaction, without the reply.
        write_transcript(
            store.path(),
            &newer,
            &[boundary("auto"), summary("Summary"), human(&later, "Later")],
        );
        let sessions = [newer.clone(), older.clone()];
        let snapshot = cut_snapshot(
            store.path(),
            store.path(),
            &sessions,
            &after(&kept, &[]),
            &[],
        )
        .unwrap()
        .unwrap();
        let copy = std::fs::read_to_string(&snapshot).unwrap();
        assert!(copy.contains("OLDER-SESSION") && !copy.contains("Gone"));
        // The nearest one wins when both hold it.
        let snapshot = cut_snapshot(
            store.path(),
            store.path(),
            &sessions,
            &after(&later, &[]),
            &[],
        )
        .unwrap()
        .unwrap();
        assert!(std::fs::read_to_string(&snapshot)
            .unwrap()
            .contains("Summary"));
        // Neither holds it, and a session whose transcript is gone is passed over.
        let gone = [uuid::Uuid::new_v4().to_string(), newer];
        let run = uuid::Uuid::new_v4().to_string();
        assert!(
            cut_snapshot(store.path(), store.path(), &gone, &after(&run, &[]), &[])
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn a_line_still_being_written_never_reaches_a_copy() {
        let store = tempfile::tempdir().unwrap();
        let (session, kept) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let later = uuid::Uuid::new_v4().to_string();
        let path = write_transcript(
            store.path(),
            &session,
            &[
                human(&kept, "Kept"),
                answer("Answer"),
                human(&later, "The next reply"),
            ],
        );
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("{\"type\":\"assistant\",\"partial");
        std::fs::write(&path, text).unwrap();
        let snapshot = cut_snapshot(
            store.path(),
            store.path(),
            &[session],
            &after(&kept, &[]),
            &[],
        )
        .unwrap()
        .unwrap();
        let copy = std::fs::read_to_string(&snapshot).unwrap();
        assert_eq!(copy.lines().count(), 2);
        assert!(!copy.contains("partial"));
    }
    #[tokio::test]
    async fn a_rewound_chat_continues_from_a_fork_that_holds_nothing_discarded() {
        let root = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let mut r = request();
        let first_run = r.run_id.clone();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        let second_run = uuid::Uuid::new_v4().to_string();
        r.messages.extend([
            message("assistant", "Kept answer"),
            message("user", "Discarded"),
        ]);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(&original, true).unwrap();
        drop(session);
        write_transcript(
            store.path(),
            &original,
            &[
                human(&first_run, "Private request"),
                tool_result("TOOL-ONLY-CODEWORD"),
                answer("Kept answer"),
                reply_context("Later context"),
                human(&second_run, "DISCARDED"),
                answer("DISCARDED-ANSWER"),
            ],
        );
        // Rewound to before "Discarded", then a new question.
        r.history_revision = 1;
        r.messages.last_mut().unwrap().text = "A new question".into();
        r.last_reply = Some(after(&first_run, &[]));
        let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(session.history_rewritten && !session.resumed);
        let cut = session.cut.take().unwrap();
        let record = cut.sources[0].clone();
        assert!(
            session
                .fork_source(
                    store.path().to_path_buf(),
                    store.path().to_path_buf(),
                    &r,
                    &record,
                    &cut
                )
                .await
        );
        assert!(session.resumed && !session.history_rewritten && !session.retry);
        assert_ne!(session.id(), original);
        assert_eq!(session.notes, [REWOUND_NOTE]);
        let copy = std::fs::read_to_string(session.transfer_path.as_ref().unwrap()).unwrap();
        assert!(copy.contains("TOOL-ONLY-CODEWORD") && !copy.contains("DISCARDED"));
        // The reply reads only its message and the note, no replay of the retained ones.
        r.native_session = Some(session);
        let context = r.native_context().unwrap();
        assert!(context.contains("rewound this conversation"));
        assert!(!context.contains("Kept answer") && !context.contains("earlier context only"));
        assert_eq!(r.native_user_text(), "A new question");
        assert!(!r.native_image_message(0));
        // Its fork becomes the chat's session and remembers the one it came from.
        let session = r.native_session.take().unwrap();
        let fork = uuid::Uuid::new_v4().to_string();
        session.bind(&fork, true).unwrap();
        let bound = saved(&session);
        assert_eq!(
            (bound.id.as_str(), bound.ancestors.clone()),
            (fork.as_str(), vec![original.clone()])
        );
        drop(session);
        r.messages
            .extend([message("assistant", "New answer"), message("user", "More")]);
        let next = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(next.resumed && next.notes.is_empty() && next.cut.is_none());
        assert_eq!(next.id(), fork);
        drop(next);
        // A rewind to a reply the sessions do not hold replays the saved messages, with no error.
        r.history_revision = 2;
        r.messages.truncate(2);
        r.messages.push(message("user", "Elsewhere"));
        r.last_reply = Some(after(&uuid::Uuid::new_v4().to_string(), &[]));
        let mut replayed = Session::prepare(root.path(), &r).unwrap().unwrap();
        let cut = replayed.cut.take().unwrap();
        let record = cut.sources[0].clone();
        assert!(
            !replayed
                .fork_source(
                    store.path().to_path_buf(),
                    store.path().to_path_buf(),
                    &r,
                    &record,
                    &cut
                )
                .await
        );
        assert!(replayed.history_rewritten && !replayed.resumed && replayed.notes.is_empty());
        r.native_session = Some(replayed);
        assert!(r.native_context().unwrap().contains("Kept answer"));
    }
    #[tokio::test]
    async fn another_account_takes_a_rewound_claude_copy_but_no_codex_rollout() {
        let root = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let (first, mut second) = (profile("claude"), profile("claude"));
        second.root = Some(target.path().to_path_buf());
        let mut r = request();
        let kept = r.run_id.clone();
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Discarded")]);
        let original = crate::profiles::scope(first.clone(), async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), true).unwrap();
            s.id().to_string()
        })
        .await;
        write_transcript(
            store.path(),
            &original,
            &[
                human(&kept, "Kept"),
                answer("Answer"),
                human(&uuid::Uuid::new_v4().to_string(), "DISCARDED"),
            ],
        );
        r.history_revision = 1;
        r.messages.last_mut().unwrap().text = "New".into();
        r.last_reply = Some(after(&kept, &[]));
        let (forked, session) = crate::profiles::scope(second.clone(), async {
            let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
            let cut = session.cut.take().unwrap();
            let record = cut.sources[0].clone();
            let forked = session
                .fork_source(
                    store.path().to_path_buf(),
                    target.path().to_path_buf(),
                    &r,
                    &record,
                    &cut,
                )
                .await;
            (forked, session)
        })
        .await;
        assert!(forked && session.resumed && session.switched_account);
        let copy = std::fs::read_to_string(session.transfer_path.as_ref().unwrap()).unwrap();
        assert!(copy.contains("Answer") && !copy.contains("DISCARDED"));
        assert!(session
            .transfer_path
            .as_ref()
            .unwrap()
            .contains(&*target.path().to_string_lossy()));
    }
    #[tokio::test]
    async fn a_forks_first_reply_continues_from_its_source_at_the_reply_it_was_copied_through() {
        let root = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let mut source = request();
        let kept = source.run_id.clone();
        let session = Session::prepare(root.path(), &source).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        write_transcript(
            store.path(),
            &original,
            &[
                human(&kept, "Private request"),
                tool_result("TOOL-ONLY-CODEWORD"),
                answer("Source answer"),
                human(
                    &uuid::Uuid::new_v4().to_string(),
                    "A-LATER-MESSAGE-OF-THE-SOURCE",
                ),
            ],
        );
        // The source chat, then the fork, whose first message follows the copied reply.
        let mut fork = request();
        fork.forked = true;
        fork.forked_from = vec![source.conversation_id.take().unwrap()];
        fork.last_reply = Some(after(&kept, &[]));
        fork.messages.extend([
            message("assistant", "Source answer"),
            message("user", "From the fork"),
        ]);
        let mut session = Session::prepare(root.path(), &fork).unwrap().unwrap();
        assert!(!session.resumed && !session.history_rewritten);
        assert_ne!(session.id(), original);
        let cut = session.cut.take().unwrap();
        assert!(cut.fork);
        let record = cut.sources[0].clone();
        assert!(
            session
                .fork_source(
                    store.path().to_path_buf(),
                    store.path().to_path_buf(),
                    &fork,
                    &record,
                    &cut
                )
                .await
        );
        let copy = std::fs::read_to_string(session.transfer_path.as_ref().unwrap()).unwrap();
        assert!(copy.contains("TOOL-ONLY-CODEWORD") && !copy.contains("A-LATER-MESSAGE"));
        // A Standalone fork works in a folder of its own, which the model is told.
        assert_eq!(session.notes, [FORKED_NOTE, FORK_FOLDER_NOTE]);
        fork.native_session = Some(session);
        let context = fork.native_context().unwrap();
        assert!(context.contains("a fork of another conversation"));
        assert!(!context.contains("Source answer") && !context.contains("earlier context only"));
        let session = fork.native_session.take().unwrap();
        let bound = uuid::Uuid::new_v4().to_string();
        session.bind(&bound, true).unwrap();
        assert_eq!(saved(&session).ancestors, std::slice::from_ref(&original));
        drop(session);
        // Later replies of the fork go on in its own session.
        fork.messages
            .extend([message("assistant", "Fork answer"), message("user", "Next")]);
        let later = Session::prepare(root.path(), &fork).unwrap().unwrap();
        assert!(later.resumed && later.cut.is_none() && later.notes.is_empty());
        assert_eq!(later.id(), bound);
        // A source that is not a conversation here, or names no binding, gives no fork.
        let mut other = request();
        other.forked = true;
        other.forked_from = vec!["../other".into(), uuid::Uuid::new_v4().to_string()];
        other.last_reply = Some(after(&kept, &[]));
        assert!(Session::prepare(root.path(), &other)
            .unwrap()
            .unwrap()
            .cut
            .is_none());
        // A source in another folder is not this fork's to continue.
        let mut moved = request();
        moved.forked_from = fork.forked_from.clone();
        moved.last_reply = Some(after(&kept, &[]));
        moved.location = Some(
            serde_json::from_value(
                json!({"computerId":uuid::Uuid::new_v4(),"environmentId":uuid::Uuid::new_v4(),"path":"C:/elsewhere"}),
            )
            .unwrap(),
        );
        assert!(Session::prepare(root.path(), &moved)
            .unwrap()
            .unwrap()
            .cut
            .is_none());
    }
    #[tokio::test]
    async fn a_codex_rewind_and_fork_go_through_the_turn_that_answered_the_reply() {
        let root = tempfile::tempdir().unwrap();
        let unused = tempfile::tempdir().unwrap();
        let mut r = request();
        r.agent.provider = "codex".into();
        let kept = r.run_id.clone();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let thread = uuid::Uuid::new_v4().to_string();
        session.bind(&thread, false).unwrap();
        // One toward a goal takes several, each told of twice, and is bound for other things meanwhile.
        for turn in ["turn-zero", "turn-zero", "turn-one", "turn-one"] {
            session.bind_turn(&thread, &kept, turn).unwrap();
        }
        session.bind(&thread, true).unwrap();
        let turns = saved(&session).turns.into_iter().map(|own| own.turn);
        assert_eq!(turns.collect::<Vec<_>>(), ["turn-zero", "turn-one"]);
        drop(session);
        // A later reply's binding keeps the earlier turn.
        r.messages
            .extend([message("assistant", "Kept"), message("user", "Discarded")]);
        r.run_id = uuid::Uuid::new_v4().to_string();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(&thread, false).unwrap();
        session.bind_turn(&thread, &r.run_id, "turn-two").unwrap();
        assert_eq!(saved(&session).turns.len(), 3);
        let id = r.conversation_id.clone().unwrap();
        let told = bound(root.path(), &id).unwrap().turns.into_iter();
        let runs = [&kept, &kept, &r.run_id];
        assert!(told.map(|(run, _)| run).eq(runs.into_iter().cloned()));
        drop(session);
        // Rewound to before "Discarded".
        r.history_revision = 1;
        r.messages.last_mut().unwrap().text = "New".into();
        r.last_reply = Some(after(&kept, &[]));
        let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let cut = session.cut.take().unwrap();
        let record = cut.sources[0].clone();
        assert!(
            session
                .fork_source(
                    unused.path().to_path_buf(),
                    unused.path().to_path_buf(),
                    &r,
                    &record,
                    &cut
                )
                .await
        );
        let fork = session.native_fork.clone().unwrap();
        assert_eq!(
            (fork.thread.as_str(), fork.turn.as_str()),
            (thread.as_str(), "turn-one")
        );
        assert!(session.resumed && session.transfer_path.is_none());
        assert_eq!(session.notes, [REWOUND_NOTE]);
        session.set_fork_folder(Some("C:/work".into()));
        assert_eq!(
            session.native_fork.as_ref().unwrap().cwd.as_deref(),
            Some("C:/work")
        );
        // A refused fork starts over from the saved messages.
        session.fork_refused();
        assert!(session.native_fork.is_none() && !session.resumed);
        assert!(session.history_rewritten && session.notes.is_empty());
        drop(session);
        // A reply answered before turns were recorded has none to go through.
        let unrecorded = uuid::Uuid::new_v4().to_string();
        r.last_reply = Some(after(&unrecorded, &[]));
        let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let cut = session.cut.take().unwrap();
        let record = cut.sources[0].clone();
        assert!(
            !session
                .fork_source(
                    unused.path().to_path_buf(),
                    unused.path().to_path_buf(),
                    &r,
                    &record,
                    &cut
                )
                .await
        );
        assert!(session.native_fork.is_none());
        drop(session);
        // A Codex fork takes its whole rollout along, so another account never gets one.
        let mut other = request();
        other.agent.provider = "codex".into();
        other
            .messages
            .extend([message("assistant", "Kept"), message("user", "Discarded")]);
        crate::profiles::scope(profile("codex"), async {
            let session = Session::prepare(root.path(), &other).unwrap().unwrap();
            let thread = uuid::Uuid::new_v4().to_string();
            session.bind(&thread, false).unwrap();
            session.bind_turn(&thread, &kept, "turn-one").unwrap();
        })
        .await;
        other.history_revision = 1;
        other.messages.last_mut().unwrap().text = "New".into();
        other.last_reply = Some(after(&kept, &[]));
        let (forked, switched, fork) = crate::profiles::scope(profile("codex"), async {
            let mut session = Session::prepare(root.path(), &other).unwrap().unwrap();
            let cut = session.cut.take().unwrap();
            let record = cut.sources[0].clone();
            let forked = session
                .fork_source(
                    unused.path().to_path_buf(),
                    unused.path().to_path_buf(),
                    &other,
                    &record,
                    &cut,
                )
                .await;
            (forked, session.switched_account, session.native_fork)
        })
        .await;
        assert!(!forked && switched && fork.is_none());
    }
    #[tokio::test]
    async fn a_claude_session_whose_transcript_was_cleaned_up_starts_over_from_the_saved_messages()
    {
        let root = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let account = crate::profiles::Profile {
            root: Some(config.path().to_path_buf()),
            isolated: true,
            ..profile("claude")
        };
        let exe = crate::providers::Executable {
            provider: "claude".into(),
            program: "claude".into(),
            prefix: vec![],
            wsl: None,
        };
        crate::profiles::scope(account, async {
            let mut r = request();
            let first = Session::prepare(root.path(), &r).unwrap().unwrap();
            first.bind(first.id(), true).unwrap();
            let id = first.id().to_string();
            drop(first);
            r.messages.push(message("assistant", "Earlier answer"));
            r.messages.push(message("user", "Next"));
            // Without a projects folder nothing proves the transcript gone: the CLI resumes.
            let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
            assert!(!session.verify_transcript(&exe, None).await);
            assert!(session.resumed && session.id() == id);
            drop(session);
            // Where the CLI keeps it, under the folder it ran in or any other.
            let folder = config.path().join("projects").join("C--work-my-app");
            std::fs::create_dir_all(&folder).unwrap();
            let transcript = folder.join(format!("{id}.jsonl"));
            std::fs::write(&transcript, "{}\n").unwrap();
            let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
            for cwd in [Some("C:\\work\\my app"), Some("D:\\moved"), None] {
                assert!(!session.verify_transcript(&exe, cwd.map(Into::into)).await);
            }
            assert!(session.resumed && !session.transcript_missing && session.id() == id);
            // A Codex session or an account switch's copy is never checked this way.
            let codex = crate::providers::Executable {
                provider: "codex".into(),
                ..exe.clone()
            };
            std::fs::remove_file(&transcript).unwrap();
            assert!(!session.verify_transcript(&codex, None).await);
            session.transfer_path = Some("host-owned-snapshot.jsonl".into());
            assert!(!session.verify_transcript(&exe, None).await);
            drop(session);
            // Once Claude Code's cleanup deleted it, the reply starts a new session from the
            // saved messages, as after a rewind.
            let mut session = Session::prepare(root.path(), &r).unwrap().unwrap();
            assert!(
                session
                    .verify_transcript(&exe, Some("C:\\work\\my app".into()))
                    .await
            );
            assert!(session.transcript_missing && !session.resumed && !session.history_rewritten);
            assert_ne!(session.id(), id);
            assert!(session.unconfirmed_message.is_none() && !session.instructions_changed);
            let fresh = session.id().to_string();
            session.bind(&fresh, true).unwrap();
            assert_eq!(saved(&session).id, fresh);
            r.native_session = Some(session);
            assert!(r.native_context().unwrap().contains("Earlier answer"));
        })
        .await;
    }
    #[test]
    fn a_claude_transcript_is_found_by_its_folder_name_or_by_looking_through_every_folder() {
        let config = tempfile::tempdir().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        assert_eq!(claude_transcript(config.path(), &id, None), None);
        let long = format!("/home/me/{}", "deep/".repeat(60));
        let named: String = long
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        // Claude Code shortens names past 200 characters with a hash.
        let folder = config
            .path()
            .join("projects")
            .join(format!("{}-1x2y3z", &named[..200]));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(
            claude_transcript(config.path(), &id, Some(&long)),
            Some(false)
        );
        std::fs::write(folder.join(format!("{id}.jsonl")), "{}\n").unwrap();
        assert_eq!(
            claude_transcript(config.path(), &id, Some(&long)),
            Some(true)
        );
        assert_eq!(
            claude_transcript(
                config.path(),
                &uuid::Uuid::new_v4().to_string(),
                Some(&long)
            ),
            Some(false)
        );
    }
    #[test]
    fn manual_compaction_requires_an_existing_binding_and_cannot_switch_accounts() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.compact = true;
        r.messages[0].text = "/compact".into();
        assert!(Session::prepare(root.path(), &r).is_err());
        r.compact = false;
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(session.id(), true).unwrap();
        let before = std::fs::read(&session.path).unwrap();
        let path = session.path.clone();
        drop(session);
        r.compact = true;
        assert!(Session::prepare(root.path(), &r).unwrap().unwrap().resumed);
        let mut previous: Record = serde_json::from_slice(&before).unwrap();
        previous.account = "another-account".into();
        previous.scope = "another-scope".into();
        std::fs::write(&path, serde_json::to_vec(&previous).unwrap()).unwrap();
        let foreign = std::fs::read(&path).unwrap();
        r.account_switch = true;
        assert!(Session::prepare(root.path(), &r).is_err());
        assert_eq!(std::fs::read(path).unwrap(), foreign);
    }
    #[tokio::test]
    async fn inspection_is_read_only_and_checks_the_same_profile_scope_as_execution() {
        let root = tempfile::tempdir().unwrap();
        let r = request();
        assert_eq!(
            bound_id(
                root.path(),
                r.conversation_id.as_deref().unwrap(),
                "claude",
                None
            )
            .unwrap(),
            None
        );
        assert!(!root.path().join("native-sessions").exists());
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(session.id(), true).unwrap();
        let before = std::fs::read(&session.path).unwrap();
        assert_eq!(
            bound_id(
                root.path(),
                r.conversation_id.as_deref().unwrap(),
                "claude",
                None
            )
            .unwrap()
            .as_deref(),
            Some(session.id())
        );
        assert!(bound_id(
            root.path(),
            r.conversation_id.as_deref().unwrap(),
            "codex",
            None
        )
        .is_err());
        let other = crate::profiles::Profile {
            id: "other-profile".into(),
            ..Default::default()
        };
        let error = crate::profiles::scope(other, async {
            bound_id(
                root.path(),
                r.conversation_id.as_deref().unwrap(),
                "claude",
                None,
            )
        })
        .await
        .unwrap_err();
        assert!(error.contains("previously selected account"), "{error}");
        assert_eq!(std::fs::read(&session.path).unwrap(), before);
    }
    #[test]
    fn disk_resume_reuses_id_without_storing_conversation_content() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(!session.resumed);
        assert!(!session.switched_account);
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        let saved = std::fs::read_to_string(&session.path).unwrap();
        assert!(!saved.contains("Private"));
        assert!(
            Session::prepare(root.path(), &r).is_err(),
            "Concurrent writers must be excluded"
        );
        drop(session);
        r.messages
            .extend([message("assistant", "Done"), message("user", "Continue")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        let resumed = r.native_session.as_ref().unwrap();
        assert!(resumed.resumed);
        assert_eq!(resumed.id(), id);
        assert!(!resumed.retry);
        assert_eq!(r.native_context(), None);
        assert_eq!(r.native_user_text(), "Continue");
        assert!(resumed
            .bind(&uuid::Uuid::new_v4().to_string(), true)
            .is_err());
    }

    #[test]
    fn rewound_history_starts_fresh_and_rejects_stale_revisions() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        r.messages[0].text = "A replacement message".into();
        assert!(Session::prepare(root.path(), &r).is_err());
        r.history_revision = 1;
        let next = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(!next.resumed);
        assert_ne!(next.id(), original);
        next.bind(next.id(), true).unwrap();
        drop(next);
        r.history_revision = 0;
        assert!(Session::prepare(root.path(), &r).is_err());
        r.history_revision = 1;
        r.messages.push(message("assistant", "New answer"));
        r.messages.push(message("user", "Continue"));
        assert!(Session::prepare(root.path(), &r).unwrap().unwrap().resumed);
    }
    #[test]
    fn undoing_a_rewind_resumes_the_session_that_received_the_same_history() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        // Rewind and Undo rewind advanced the revision twice but restored the same history.
        r.history_revision = 2;
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Continue")]);
        let resumed = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(resumed.resumed && !resumed.history_rewritten);
        assert_eq!(resumed.id(), original);
        resumed.bind(&original, true).unwrap();
        drop(resumed);
    }
    #[test]
    fn a_file_undo_keeps_the_session_and_tells_its_next_reply_once() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Continue")]);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        // A file Undo marks a reply the session already holds and advances the revision.
        r.history_revision = 1;
        r.messages[1].text = format!("Answer{FILES_UNDONE_MARK}");
        r.messages
            .extend([message("assistant", "Done"), message("user", "Next")]);
        let kept = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(kept.resumed && !kept.history_rewritten && !kept.retry);
        assert_eq!(kept.id(), original);
        assert_eq!(kept.notes, [FILES_UNDONE_NOTE]);
        r.native_session = Some(kept);
        assert!(r.native_context().unwrap().contains("restored files"));
        assert_eq!(r.native_user_text(), "Next");
        let kept = r.native_session.take().unwrap();
        kept.bind(&original, true).unwrap();
        drop(kept);
        // The session has now been told.
        r.messages
            .extend([message("assistant", "Again"), message("user", "More")]);
        let told = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(told.resumed && told.notes.is_empty());
        told.bind(&original, true).unwrap();
        drop(told);
        // Undoing a stopped reply's edits marks no saved text: the host records it instead.
        let chat = r.conversation_id.clone().unwrap();
        note_files(root.path(), &chat, "stopped", false, true).unwrap();
        r.history_revision = 2;
        r.messages.push(message("user", "After stopping"));
        let stopped = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(stopped.resumed && !stopped.history_rewritten);
        assert_eq!(stopped.notes, [FILES_UNDONE_NOTE]);
        // A mark that hides a changed reply is still a different history.
        let other = tempfile::tempdir().unwrap();
        let mut r = request();
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Continue")]);
        let session = Session::prepare(other.path(), &r).unwrap().unwrap();
        session.bind(session.id(), true).unwrap();
        drop(session);
        r.history_revision = 1;
        r.messages[1].text = format!("Another answer{FILES_UNDONE_MARK}");
        let changed = Session::prepare(other.path(), &r).unwrap().unwrap();
        assert!(changed.history_rewritten && !changed.resumed);
    }
    #[test]
    fn edits_that_came_back_keep_the_session_which_hears_of_them_once() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let chat = r.conversation_id.clone().unwrap();
        // The mark stands before what a history adds to a reply's own text.
        let answered = format!("{}[]", crate::sends::request::ADDED[0]);
        let undone = format!("Answer{FILES_UNDONE_MARK}{answered}");
        r.messages
            .extend([message("assistant", &undone), message("user", "Continue")]);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        r.history_revision = 1;
        r.messages[1].text = format!("Answer{answered}");
        r.messages
            .extend([message("assistant", "Done"), message("user", "Next")]);
        let back = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(back.resumed && !back.history_rewritten);
        assert_eq!(back.notes, [FILES_BACK_NOTE]);
        back.bind(&original, true).unwrap();
        drop(back);
        let mut next = |text: &str| {
            r.messages
                .extend([message("assistant", "So"), message("user", text)]);
            let session = Session::prepare(root.path(), &r).unwrap().unwrap();
            assert!(session.resumed);
            let notes = session.notes.clone();
            session.bind(&original, true).unwrap();
            notes
        };
        assert!(next("Told").is_empty());
        // One brought back before the session heard of it is nothing to tell, but for what of it is left.
        note_files(root.path(), &chat, "a", false, true).unwrap();
        note_files(root.path(), &chat, "a", true, false).unwrap();
        assert!(next("None of it").is_empty());
        note_files(root.path(), &chat, "a", false, true).unwrap();
        note_files(root.path(), &chat, "b", false, true).unwrap();
        note_files(root.path(), &chat, "a", true, true).unwrap();
        note_files(root.path(), &chat, "b", true, false).unwrap();
        assert_eq!(next("Some of it"), [FILES_UNDONE_NOTE]);
        // It heard of that one, and hears that it came back.
        note_files(root.path(), &chat, "a", true, false).unwrap();
        assert_eq!(next("Back"), [FILES_BACK_NOTE]);
        assert!(next("Told again").is_empty());
    }
    #[test]
    fn a_rewound_message_sent_again_is_no_retry_even_after_a_failed_start() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.messages
            .extend([message("assistant", "Kept"), message("user", "Sent twice")]);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let original = session.id().to_string();
        session.bind(&original, true).unwrap();
        drop(session);
        // Without a rewind the same history is a retry in the same session.
        let retried = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(retried.retry && retried.resumed);
        drop(retried);
        // Rewound and sent again unchanged, it leaves what that reply did behind.
        r.history_revision = 1;
        r.rewound = true;
        r.last_reply = Some(LastReply {
            run_id: uuid::Uuid::new_v4().to_string(),
            steering: vec![],
        });
        let rewound = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(rewound.history_rewritten && !rewound.retry && !rewound.resumed);
        assert!(rewound.cut.is_some());
        assert_ne!(rewound.id(), original);
        drop(rewound);
        // That send never started. The page's retry no longer says a rewind came first.
        r.rewound = false;
        let again = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(again.history_rewritten && !again.retry);
        let bound = again.id().to_string();
        again.bind(&bound, true).unwrap();
        drop(again);
        // Once its session started, the same history is a retry again, in that session.
        let later = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(later.retry && later.resumed && !later.history_rewritten);
        assert_eq!(later.id(), bound);
    }
    #[tokio::test]
    async fn without_its_reply_rewound_history_starts_fresh_and_is_never_compacted() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let first = profile("claude");
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        r.messages.extend([
            message("assistant", "Kept answer"),
            message("user", "Discarded"),
        ]);
        crate::profiles::scope(first, async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), true).unwrap();
        })
        .await;
        // Rewound to before "Discarded", then a new question under another account.
        r.history_revision = 1;
        r.messages.last_mut().unwrap().text = "A new question".into();
        let mut compact = r.clone();
        compact.compact = true;
        compact.messages.last_mut().unwrap().text = "/compact".into();
        let error = crate::profiles::scope(second.clone(), async {
            Session::prepare(root.path(), &compact).err().unwrap()
        })
        .await;
        assert!(error.contains("before compacting"), "{error}");
        let switched = crate::profiles::scope(second, async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(switched.switched_account && switched.history_rewritten);
        assert!(!switched.resumed && switched.transfer_from.is_none());
        // The fresh session receives the retained messages instead of the old transcript.
        r.native_session = Some(switched);
        let context = r.native_context().unwrap();
        assert!(context.contains("Private request") && context.contains("Kept answer"));
        assert_eq!(r.native_user_text(), "A new question");
    }
    #[test]
    fn retries_preserve_partial_work_and_unconfirmed_input_is_explicit() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(session.id(), false).unwrap();
        drop(session);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().retry);
        assert!(r
            .native_user_text()
            .contains("do not blindly repeat completed side effects"));
        assert!(r.native_image_message(0));
        r.native_session = None;
        r.messages.push(message("user", "Where did you stop?"));
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r
            .native_context()
            .unwrap()
            .contains("before acknowledgment"));
        assert!(r.native_image_message(0));
    }
    #[test]
    fn rejects_changed_history() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(session.id(), true).unwrap();
        drop(session);
        r.messages[0].text = "Edited history".into();
        assert!(Session::prepare(root.path(), &r).is_err());
    }
    /// A reply that could not start leaves its message in the chat, as each one 2.0.0 refused did
    /// (2026-12-24). Every later message was refused for it, for good.
    #[test]
    fn messages_whose_replies_never_started_reach_the_session_with_the_next_one() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        drop(session);
        r.messages.extend([
            message("assistant", "First answer"),
            message("user", "Missed question"),
            message("assistant", "Answered elsewhere"),
            message("user", "Next"),
        ]);
        // A compaction carries no context, so it would leave them out.
        let mut compact = r.clone();
        compact.compact = true;
        compact.messages.last_mut().unwrap().text = "/compact".into();
        let refused = Session::prepare(root.path(), &compact);
        assert!(refused.is_err_and(|e| e.contains("before compacting")));
        // Interrupted before the session answered, they may not have reached it still.
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        session.bind(&id, false).unwrap();
        drop(session);
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(session.resumed && !session.retry && session.id() == id);
        assert_eq!(session.missed, [2, 3]);
        session.bind(&id, true).unwrap();
        r.native_session = Some(session);
        let context = r.native_context().unwrap();
        assert!(context.contains("Missed question") && context.contains("Answered elsewhere"));
        assert!(!context.contains("First answer") && !context.contains("Private request"));
        assert!(!context.contains("Next"));
        assert_eq!(r.native_user_text(), "Next");
        // Its images are read and sent, as those of no other earlier message are.
        assert!(r.native_image_message(2) && !r.native_image_message(0));
        r.native_session = None;
        r.messages.extend([
            message("assistant", "Second answer"),
            message("user", "More"),
        ]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().missed.is_empty());
        assert_eq!(r.native_context(), None);
    }
    #[test]
    fn isolated_conversations_and_changed_provider_do_not_share_sessions() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        let id = session.id().to_string();
        session.bind(&id, true).unwrap();
        drop(session);
        r.agent.provider = "codex".into();
        assert!(Session::prepare(root.path(), &r).is_err());
        r.account_switch = true;
        assert!(
            Session::prepare(root.path(), &r).is_err(),
            "The agent itself never changes within a conversation"
        );
        r.conversation_id = Some(uuid::Uuid::new_v4().to_string());
        let other = Session::prepare(root.path(), &r).unwrap().unwrap();
        assert!(!other.resumed);
        assert_ne!(other.id(), id);
    }
    #[test]
    fn malformed_bindings_fail_closed_and_legacy_callers_stay_ephemeral() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let session = Session::prepare(root.path(), &r).unwrap().unwrap();
        std::fs::write(&session.path, "{}").unwrap();
        drop(session);
        assert!(Session::prepare(root.path(), &r).is_err());
        r.account_switch = true;
        assert!(Session::prepare(root.path(), &r).is_err());
        r.conversation_id = None;
        assert!(Session::prepare(root.path(), &r).unwrap().is_none());
    }
    /// The identity of every chat's binding, which each release compares with those before it saved.
    #[test]
    fn identities_read_as_every_release_saved_them() {
        let profile = crate::profiles::Profile {
            id: "11111111-1111-4111-8111-111111111111".into(),
            provider: "claude".into(),
            root: Some(PathBuf::from("C:/studio/profiles/claude/one")),
            isolated: true,
            folder_distribution: Some("Ubuntu".into()),
            namespace: "com.example.studio".into(),
            ..Default::default()
        };
        let location = json!({"path":"C:/work/app","environmentId":"33333333-3333-4333-8333-333333333333","computerId":"22222222-2222-4222-8222-222222222222"});
        let location = serde_json::from_value(location).unwrap();
        let identity = Identity::of(&profile, None, "claude", Some(&location)).unwrap();
        // Worked out by hand: the fields sorted by name, then in the order 2.0.0 wrote them.
        for (print, saved, by_2_0_0) in [
            (
                identity.scope,
                "887accc6-649b-55c8-b482-254a681962cd",
                "2b770c76-3d13-5dcd-9308-5c355dbbabd9",
            ),
            (
                identity.account,
                "df68e708-7bc5-59a7-9877-f4a6c40ba2bf",
                "f82b232f-79fe-5de9-9fe8-1ffd0b9f4318",
            ),
            (
                identity.location,
                "20c03f66-b6f6-5ea7-aae8-7adcbbbd7b05",
                "f0108db6-3ee1-5bc1-b6a0-8855027070b7",
            ),
        ] {
            assert_eq!(
                (print.text.as_str(), print.beta.as_str()),
                (saved, by_2_0_0)
            );
            assert!(print.matches(saved) && print.matches(by_2_0_0) && !print.matches("other"));
        }
    }
    /// 2.0.0 took every chat of 1.x for one of another place (reported 2026-12-24), as 1.x and any
    /// later release would take those it answered itself.
    #[tokio::test]
    async fn a_chat_2_0_0_answered_goes_on_in_its_session_under_any_account_of_its_place() {
        let root = tempfile::tempdir().unwrap();
        let app = crate::App::headless(root.path());
        let here = crate::profiles::installation(&app).unwrap().id;
        let [account, first, second] = std::array::from_fn(|_| uuid::Uuid::new_v4().to_string());
        let connection = |id: &str| json!({"id":id,"environmentId":here,"accountId":account,"profile":"isolated","sharedContext":"none"});
        let fleet = json!({"accounts":[{"id":account,"provider":"claude"}],"connections":[connection(&first),connection(&second)]});
        let workspace = json!({"conversations":[],"fleet":fleet}).to_string();
        std::fs::write(root.path().join("workspace.json"), workspace).unwrap();
        let profile = |id: &str| crate::profiles::resolve(&app, "claude", Some(id)).unwrap();
        let mut r = request();
        let conversation = r.conversation_id.clone().unwrap();
        let answered = after(&r.run_id, &[]);
        let (bound, scope) = crate::profiles::scope(profile(&first), async {
            let session = Session::prepare(root.path(), &r).unwrap().unwrap();
            session.bind(session.id(), true).unwrap();
            let identity = identity("claude", None).unwrap();
            let mut record = saved(&session);
            record.scope = identity.scope.as_2_0_0_saved_it();
            record.account = identity.account.as_2_0_0_saved_it();
            record.location = identity.location.as_2_0_0_saved_it();
            write_record(&session.path, &record).unwrap();
            (record.id, record.scope)
        })
        .await;
        r.messages
            .extend([message("assistant", "READY"), message("user", "Continue")]);
        // Another account takes it on, from the profile of the one that answered it.
        crate::profiles::scope(profile(&second), async {
            let switched = Session::prepare(root.path(), &r).unwrap().unwrap();
            assert!(switched.switched_account && !switched.resumed);
            let source = source_profile(&app, &r, r.location.as_ref(), &scope)
                .await
                .unwrap();
            assert_eq!(source, profile(&first).root);
            let error = bound_id(root.path(), &conversation, "claude", None).unwrap_err();
            assert!(error.contains("previously selected account"), "{error}");
        })
        .await;
        crate::profiles::scope(profile(&first), async {
            // A folder it never ran in is still another chat's.
            let mut moved = r.clone();
            moved.location = Some(serde_json::from_value(json!({"computerId":uuid::Uuid::new_v4(),"environmentId":uuid::Uuid::new_v4(),"path":"C:/other"})).unwrap());
            assert!(Session::prepare(root.path(), &moved).is_err());
            // A fork of it goes on from its session.
            let mut fork = r.clone();
            fork.conversation_id = Some(uuid::Uuid::new_v4().to_string());
            fork.forked_from = vec![conversation.clone()];
            fork.last_reply = Some(answered);
            let forked = Session::prepare(root.path(), &fork).unwrap().unwrap();
            assert_eq!(forked.cut.unwrap().sources[0].id, bound);
            // It goes on itself, and is saved as the other releases read it.
            let found = bound_id(root.path(), &conversation, "claude", None).unwrap();
            assert_eq!(found.as_deref(), Some(bound.as_str()));
            let resumed = Session::prepare(root.path(), &r).unwrap().unwrap();
            assert!(resumed.resumed && !resumed.switched_account);
            assert_eq!(resumed.id(), bound);
            resumed.bind(&bound, true).unwrap();
            let (record, identity) = (saved(&resumed), identity("claude", None).unwrap());
            assert_eq!(record.scope, identity.scope.text);
            assert_eq!(record.account, identity.account.text);
            assert_eq!(record.location, identity.location.text);
        })
        .await;
    }
    /// This computer's record of a worktree made from `folder` at `root`, in the app data `data`.
    fn worktree(data: &Path, environment: &str, folder: &str, root: &str) {
        let records = data.join("chat-worktrees");
        std::fs::create_dir_all(&records).unwrap();
        let record = json!({"version":1,"environmentId":environment,"folder":folder,"prefix":"","repository":format!("{folder}/.git"),"start":"0123456789abcdef","root":root,"branch":"agent-studio/fix"});
        let file = records.join(format!("{}.json", uuid::Uuid::new_v4()));
        std::fs::write(file, record.to_string()).unwrap();
    }

    /// A chat moved to a worktree of its folder goes on there with all its session holds, as under
    /// another account, and one that says so of any other folder does not.
    #[tokio::test]
    async fn a_chat_moved_to_a_worktree_takes_its_session_along() {
        for provider in ["claude", "codex"] {
            let data = tempfile::tempdir().unwrap();
            let app = crate::App::headless(data.path());
            let here = crate::profiles::installation(&app).unwrap().id;
            let [account, connection] = std::array::from_fn(|_| uuid::Uuid::new_v4().to_string());
            let fleet = json!({"accounts":[{"id":account,"provider":provider}],"connections":[{"id":connection,"environmentId":here,"accountId":account,"profile":"isolated","sharedContext":"none"}]});
            let workspace = json!({"conversations":[],"fleet":fleet}).to_string();
            std::fs::write(data.path().join("workspace.json"), workspace).unwrap();
            let root = data.path().join("chat-runtime");
            let place = |path: &str| -> Option<crate::folders::ChatLocation> {
                Some(
                    serde_json::from_value(
                        json!({"computerId":here,"environmentId":here,"path":path}),
                    )
                    .unwrap(),
                )
            };
            worktree(data.path(), &here, "C:/work", "C:/trees/work/fix");
            let mut r = request();
            r.agent.provider = provider.into();
            r.location = place("C:/work");
            let conversation = r.conversation_id.clone().unwrap();
            let own = crate::profiles::resolve(&app, provider, Some(&connection)).unwrap();
            let store = own.root.clone().unwrap();
            crate::profiles::scope(own, async {
                let session = Session::prepare(&root, &r).unwrap().unwrap();
                session.bind(session.id(), true).unwrap();
                let first = session.id().to_owned();
                drop(session);
                if provider == "claude" {
                    write_transcript(&store, &first, &[human("one", "Private request")]);
                } else {
                    let folder = store.join("sessions/2026/12/25");
                    std::fs::create_dir_all(&folder).unwrap();
                    let line = json!({"type":"session_meta","payload":{"id":first}});
                    let file = folder.join(format!("rollout-2026-12-25-{first}.jsonl"));
                    std::fs::write(file, format!("{line}\n")).unwrap();
                }
                r.messages
                    .extend([message("assistant", "READY"), message("user", "Continue")]);
                r.location = place("C:/other");
                assert!(
                    Session::prepare(&root, &r).is_err(),
                    "a folder it was never in"
                );
                r.location = place("C:/trees/work/fix");
                let asked = bound_id(&root, &conversation, provider, r.location.as_ref());
                let error = asked.unwrap_err();
                assert!(error.contains("worktree"), "{error}");
                let mut moved = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(moved.moved() && moved.switched_account && !moved.resumed);
                moved.prepare_transfer(&app, &r).await.unwrap();
                assert!(moved.resumed && moved.transfer_path.is_some());
                assert_eq!(moved.transfer_id(), Some(first.as_str()));
                assert_ne!(moved.id(), first);
                assert!(moved.notes.contains(&MOVED_NOTE));
                moved.set_fork_folder(Some("C:/trees/work/fix".into()));
                assert_eq!(moved.moved_to.as_deref(), Some("C:/trees/work/fix"));
                let second = moved.id().to_owned();
                moved.bind(&second, true).unwrap();
                drop(moved);
                // From then on it is a session of the worktree like any other.
                r.messages
                    .extend([message("assistant", "Again"), message("user", "More")]);
                let resumed = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(resumed.resumed && !resumed.moved() && !resumed.switched_account);
                assert_eq!(resumed.id(), second);
            })
            .await;
        }
    }

    /// Antigravity resumes a session in any folder, so it is told of the new one as any other. One begun from the saved
    /// messages, as where that is refused, never knew the worktree of before: they name the chat's own folder.
    #[tokio::test]
    async fn a_gemini_chat_that_gets_another_worktree_goes_on_there() {
        use crate::worktrees::{names::Names, Place};
        let data = tempfile::tempdir().unwrap();
        let app = crate::App::headless(data.path());
        let root = data.path().join("chat-runtime");
        let (chat, one, two) = ("C:/trees/app/fix", "C:/trees/app/1", "C:/trees/app/2");
        let names = |at: &str| Names::new(&Place::Here, chat, at, &[one.into()]).map(Arc::new);
        let mut r = request();
        r.agent.provider = "gemini".into();
        let place = json!({"computerId": "pc", "environmentId": "pc", "path": chat});
        r.location = Some(serde_json::from_value(place).unwrap());
        r.names = names(one);
        let first = Session::prepare(&root, &r).unwrap().unwrap();
        let id = first.id().to_owned();
        first.bind(&id, true).unwrap();
        drop(first);
        r.messages
            .extend([message("assistant", "Done"), message("user", "Continue")]);
        r.names = names(two);
        let mut later = Session::prepare(&root, &r).unwrap().unwrap();
        later.prepare_transfer(&app, &r).await.unwrap();
        assert!(later.resumed && later.took_another() && later.id() == id);
        let told = later.told().unwrap().clone();
        assert!(told.contains(one) && told.contains(two), "{told}");
        let says = later.says(3).unwrap();
        assert!(says.1.ends_with("with its tool results and context."));
        assert_eq!(later.transfer_id(), None);
        later.bind(&id, false).unwrap();
        drop(later);
        // It was stopped before its agent read that, and then its session is refused.
        let mut again = Session::prepare(&root, &r).unwrap().unwrap();
        assert_eq!((again.resumed, again.told()), (true, Some(&told)));
        assert_eq!(again.says(3), None);
        again.resume_refused();
        assert!(!again.resumed && again.told().is_none());
        again.bind(again.id(), false).unwrap();
        drop(again);
        let last = Session::prepare(&root, &r).unwrap().unwrap();
        assert!(last.resumed && last.told().is_none());
    }

    /// Its worktree went to another chat while it was closed (worktrees/slots.rs): its session goes on where the
    /// chat works now, and its agent reads once what became of the paths it knows.
    #[tokio::test]
    async fn a_chat_that_gets_another_worktree_takes_its_session_along() {
        use crate::worktrees::{names::Names, Place};
        for provider in ["claude", "codex"] {
            let data = tempfile::tempdir().unwrap();
            let app = crate::App::headless(data.path());
            let here = crate::profiles::installation(&app).unwrap().id;
            let [account, connection] = std::array::from_fn(|_| uuid::Uuid::new_v4().to_string());
            let fleet = json!({"accounts":[{"id":account,"provider":provider}],"connections":[{"id":connection,"environmentId":here,"accountId":account,"profile":"isolated","sharedContext":"none"}]});
            let workspace = json!({"conversations":[],"fleet":fleet}).to_string();
            std::fs::write(data.path().join("workspace.json"), workspace).unwrap();
            let root = data.path().join("chat-runtime");
            let (chat, one, two) = ("C:/trees/app/fix", "C:/trees/app/1", "C:/trees/app/2");
            let names = |at: &str| {
                let names = Names::new(&Place::Here, chat, at, &[one.to_owned()]);
                names.map(Arc::new)
            };
            let mut r = request();
            r.agent.provider = provider.into();
            r.location = Some(
                serde_json::from_value(json!({"computerId":here,"environmentId":here,"path":chat}))
                    .unwrap(),
            );
            r.names = names(one);
            assert_eq!(r.folder().as_deref(), Some(one));
            let own = crate::profiles::resolve(&app, provider, Some(&connection)).unwrap();
            let store = own.root.clone().unwrap();
            crate::profiles::scope(own, async {
                let writes = |id: &str| match provider {
                    "claude" => {
                        write_transcript(&store, id, &[human("one", "Private request")]);
                    }
                    _ => {
                        let folder = store.join("sessions/2026/12/29");
                        std::fs::create_dir_all(&folder).unwrap();
                        let line = json!({"type":"session_meta","payload":{"id":id}});
                        let file = folder.join(format!("rollout-2026-12-29-{id}.jsonl"));
                        std::fs::write(file, format!("{line}\n")).unwrap();
                    }
                };
                let goes_on = |r: &mut RunRequest| {
                    r.messages
                        .extend([message("assistant", "READY"), message("user", "Continue")]);
                };
                let session = Session::prepare(&root, &r).unwrap().unwrap();
                session.bind(session.id(), true).unwrap();
                let first = session.id().to_owned();
                drop(session);
                writes(&first);
                // While it keeps its worktree there is nothing to tell, nor when it comes back to that.
                goes_on(&mut r);
                let resumed = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(resumed.resumed && !resumed.moved() && resumed.told().is_none());
                drop(resumed);
                r.names = names(two);
                r.compact = true;
                let compacts = Session::prepare(&root, &r).err().unwrap();
                assert!(compacts.contains("before compacting"), "{compacts}");
                r.compact = false;
                let mut moved = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(moved.moved() && moved.took_another() && !moved.resumed);
                moved.prepare_transfer(&app, &r).await.unwrap();
                assert!(moved.resumed && moved.transfer_path.is_some());
                assert_eq!(moved.transfer_id(), Some(first.as_str()));
                assert!(moved.notes.is_empty(), "{:?}", moved.notes);
                let told = moved.told().unwrap().clone();
                assert!(
                    told.contains(&format!("its worktree {one} can be")),
                    "{told}"
                );
                assert!(
                    told.contains(&format!("It works in {two} from now on")),
                    "{told}"
                );
                moved.set_fork_folder(r.folder());
                assert_eq!(moved.moved_to.as_deref(), Some(two));
                let second = moved.id().to_owned();
                assert_ne!(second, first);
                r.native_session = Some(moved.clone());
                assert!(r.native_context().unwrap().contains(&told));
                r.native_session = None;
                // It was stopped once its thread was made there and before its agent read any of it.
                moved.bind(&second, false).unwrap();
                drop(moved);
                writes(&second);
                let again = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(again.resumed && !again.moved() && again.id() == second);
                assert_eq!(again.told(), Some(&told));
                again.bind(&second, false).unwrap();
                drop(again);
                // A command of the CLI's tells its agent nothing of it, and neither account knows better than the other.
                r.goal = serde_json::from_value(json!({"action": "resume"})).ok();
                assert!(r.goal.is_some());
                let goal = Session::prepare(&root, &r).unwrap().unwrap();
                goal.bind(&second, true).unwrap();
                drop(goal);
                r.goal = None;
                let other = crate::profiles::Profile {
                    id: uuid::Uuid::new_v4().to_string(),
                    ..crate::profiles::current()
                };
                let mut switched = crate::profiles::scope(other, async {
                    Session::prepare(&root, &r).unwrap().unwrap()
                })
                .await;
                assert!(switched.switched_account && !switched.moved() && !switched.resumed);
                switched.goes_on_as(&switched.transfer_from.clone().unwrap());
                assert_eq!(switched.told(), Some(&told));
                drop(switched);
                // It would get one more worktree before it ever did.
                let three = "C:/trees/app/3";
                r.names = names(three);
                let mut last = Session::prepare(&root, &r).unwrap().unwrap();
                last.prepare_transfer(&app, &r).await.unwrap();
                let once = last.told().unwrap().clone();
                assert!(
                    once.contains(one) && once.contains(three) && !once.contains(two),
                    "{once}"
                );
                drop(last);
                r.names = names(two);
                let again = Session::prepare(&root, &r).unwrap().unwrap();
                again.bind(&second, true).unwrap();
                drop(again);
                goes_on(&mut r);
                let resumed = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(resumed.resumed && !resumed.moved() && resumed.told().is_none());
                assert_eq!(resumed.id(), second);
                drop(resumed);
                // Its project's chats have each a worktree of their own again.
                r.names = None;
                let mut moved = Session::prepare(&root, &r).unwrap().unwrap();
                assert!(moved.took_another());
                moved.prepare_transfer(&app, &r).await.unwrap();
                let told = moved.told().unwrap();
                assert!(told.contains(&format!("It works in {chat} from")), "{told}");
                let id = moved.id().to_owned();
                moved.bind(&id, true).unwrap();
                drop(moved);
                writes(&id);
                // And by turns once more: its own folder leads to the one it gets, and is nobody else's.
                goes_on(&mut r);
                r.names = names(two);
                let mut moved = Session::prepare(&root, &r).unwrap().unwrap();
                moved.prepare_transfer(&app, &r).await.unwrap();
                let told = json!({"text": moved.told().unwrap()}).to_string();
                let told = r.names.as_ref().unwrap().inward(&told).into_owned();
                let leads = format!(
                    "its folder {chat} leads to another worktree since. It works in {two} from"
                );
                assert!(told.contains(&leads) && !told.contains("never"), "{told}");
                assert!(told.contains(&format!("Paths of {chat} in")), "{told}");
            })
            .await;
        }
    }

    #[tokio::test]
    async fn environment_and_folder_changes_cannot_resume_or_switch_each_other() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.account_switch = true;
        let profile = profile("claude");
        crate::profiles::scope(profile.clone(), async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), true).unwrap();
        })
        .await;
        let mut other = profile.clone();
        other.distribution = Some("Different Ubuntu".into());
        assert!(
            crate::profiles::scope(other, async { Session::prepare(root.path(), &r).is_err() })
                .await
        );
        let mut other = profile.clone();
        other.namespace = "another-installation".into();
        assert!(
            crate::profiles::scope(other, async { Session::prepare(root.path(), &r).is_err() })
                .await
        );
        let mut moved = r.clone();
        moved.location = Some(serde_json::from_value(json!({"computerId":uuid::Uuid::new_v4(),"environmentId":uuid::Uuid::new_v4(),"path":"C:/other"})).unwrap());
        assert!(
            crate::profiles::scope(profile.clone(), async {
                Session::prepare(root.path(), &moved).is_err()
            })
            .await
        );
        let mut elsewhere = profile.clone();
        elsewhere.id = uuid::Uuid::new_v4().to_string();
        assert!(
            crate::profiles::scope(elsewhere, async {
                Session::prepare(root.path(), &moved).is_err()
            })
            .await,
            "Another account at another folder is a moved chat, not an account switch"
        );
    }
    #[tokio::test]
    async fn account_switches_prepare_a_new_destination_and_keep_the_latest_binding() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let first = profile("claude");
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        let first_id = crate::profiles::scope(first.clone(), async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), true).unwrap();
            s.id().to_string()
        })
        .await;
        r.messages
            .extend([message("assistant", "Done"), message("user", "Continue")]);
        // A version 2 binding recognizes the same location under another account by itself.
        assert!(!r.account_switch);
        let mut switched = crate::profiles::scope(second.clone(), async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(switched.switched_account);
        assert!(!switched.resumed && !switched.retry && !switched.instructions_changed);
        assert_eq!(switched.unconfirmed_message, None);
        let second_id = switched.id().to_string();
        assert_ne!(second_id, first_id);
        // Simulate the verified snapshot step; the native smoke exercises it end to end.
        switched.resumed = true;
        switched.transfer_path = Some("host-owned-transcript.jsonl".into());
        switched.instructions_changed = true;
        r.native_session = Some(switched);
        let context = r.native_context().unwrap();
        assert!(!context.contains("Private request") && !context.contains("Done"));
        assert_eq!(r.native_user_text(), "Continue");
        assert!(!r.native_image_message(0));
        assert_eq!(r.stdin_payload().lines().count(), 2);
        let switched = r.native_session.take().unwrap();
        switched.bind(&second_id, true).unwrap();
        let record = saved(&switched);
        assert_eq!(record.version, 2);
        assert!(!record.account.is_empty() && !record.location.is_empty());
        drop(switched);
        // The old account's binding is gone: inspection under it reports the switch.
        let conversation = r.conversation_id.clone().unwrap();
        let error = crate::profiles::scope(first.clone(), async {
            bound_id(root.path(), &conversation, "claude", None).unwrap_err()
        })
        .await;
        assert!(error.contains("previously selected account"), "{error}");
        assert_eq!(
            crate::profiles::scope(second.clone(), async {
                bound_id(root.path(), &conversation, "claude", None).unwrap()
            })
            .await
            .as_deref(),
            Some(second_id.as_str())
        );
        // Later replies resume the new account's own session.
        r.messages
            .extend([message("assistant", "Again"), message("user", "More")]);
        let resumed = crate::profiles::scope(second.clone(), async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(resumed.resumed && !resumed.switched_account);
        assert_eq!(resumed.id(), second_id);
        drop(resumed);
        // Switching back never resumes the first account's stale transcript.
        let back = crate::profiles::scope(first, async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(back.switched_account && !back.resumed);
        assert_ne!(back.id(), first_id);
        assert_ne!(back.id(), second_id);
    }
    #[tokio::test]
    async fn retrying_under_another_account_continues_the_interrupted_attempt() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let first = profile("codex");
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        crate::profiles::scope(first, async {
            let s = Session::prepare(root.path(), &r).unwrap().unwrap();
            s.bind(s.id(), false).unwrap();
        })
        .await;
        r.native_session =
            crate::profiles::scope(second, async { Session::prepare(root.path(), &r).unwrap() })
                .await;
        let session = r.native_session.as_ref().unwrap();
        assert!(session.switched_account && session.retry && !session.resumed);
        assert!(r
            .native_user_text()
            .contains("do not blindly repeat completed side effects"));
        assert!(
            r.native_context().unwrap().contains("earlier context only"),
            "A fresh session still receives the (empty) saved history framing"
        );
    }
    #[tokio::test]
    async fn legacy_bindings_switch_accounts_only_on_an_explicit_request() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let first = profile("claude");
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        let legacy_scope =
            crate::profiles::scope(first.clone(), async { scope("claude", None).unwrap() }).await;
        let directory = root.path().join("native-sessions");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("{}.json", r.conversation_id.as_ref().unwrap()));
        let legacy_id = uuid::Uuid::new_v4().to_string();
        std::fs::write(
            &path,
            json!({"version":1,"scope":legacy_scope,"id":legacy_id,"history":[fingerprint(&r.messages[0]).unwrap()],"instructions":fingerprint(&r.agent.instructions).unwrap(),"received":true}).to_string(),
        )
        .unwrap();
        let conversation = r.conversation_id.clone().unwrap();
        // The legacy binding still resumes under its own account and cannot name the other one.
        let resumed = crate::profiles::scope(first.clone(), async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(resumed.resumed && !resumed.switched_account);
        assert_eq!(resumed.id(), legacy_id);
        drop(resumed);
        let error = crate::profiles::scope(second.clone(), async {
            bound_id(root.path(), &conversation, "claude", None).unwrap_err()
        })
        .await;
        assert!(error.contains("does not match"), "{error}");
        assert!(
            crate::profiles::scope(second.clone(), async {
                Session::prepare(root.path(), &r).is_err()
            })
            .await,
            "A mismatch without an explicit switch still fails closed"
        );
        r.account_switch = true;
        let switched = crate::profiles::scope(second.clone(), async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(switched.switched_account && !switched.resumed);
        assert_ne!(switched.id(), legacy_id);
        switched.bind(switched.id(), true).unwrap();
        assert_eq!(saved(&switched).version, 2);
        let switched_id = switched.id().to_string();
        drop(switched);
        // Once upgraded, the explicit request is no longer needed to detect the account.
        r.account_switch = false;
        r.messages
            .extend([message("assistant", "Done"), message("user", "Continue")]);
        let back = crate::profiles::scope(first, async {
            Session::prepare(root.path(), &r).unwrap().unwrap()
        })
        .await;
        assert!(back.switched_account);
        assert_ne!(back.id(), switched_id);
    }
    #[test]
    fn a_session_begun_under_the_earlier_rule_for_pages_reads_the_current_one_once() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let note = crate::artifacts::pages_rule_changed();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        // A new session reads the rule with its first message, and is never told again.
        assert!(r
            .stdin_payload()
            .contains("publish it right away with Claude Code's own artifact tools"));
        assert!(!r.stdin_payload().contains(&note));
        let s = r.native_session.take().unwrap();
        assert!(!s.pages_rule_changed);
        s.bind(s.id(), true).unwrap();
        let binding = s.path.clone();
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Next")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(!r.native_session.as_ref().unwrap().pages_rule_changed);
        assert_eq!(r.stdin_payload().lines().count(), 1);
        r.native_session = None;
        // A binding as earlier releases wrote it says nothing of the rule.
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&binding).unwrap()).unwrap();
        assert_eq!(record["pages_rule"], true);
        record.as_object_mut().unwrap().remove("pages_rule");
        std::fs::write(&binding, serde_json::to_vec(&record).unwrap()).unwrap();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        let payload = r.stdin_payload();
        let lines: Vec<serde_json::Value> = payload
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["shouldQuery"], false);
        assert!(lines[0].get("origin").is_none());
        assert_eq!(lines[0]["message"]["content"][0]["text"], note.as_str());
        assert_eq!(lines[1]["origin"]["kind"], "human");
        // Only the note: it brings back no history.
        assert!(!payload.contains("Answer"));
        // Another agent's session never hears of it, and the binding remembers either way.
        r.agent.provider = "codex".into();
        assert!(r.native_context().is_none());
        r.agent.provider = "claude".into();
        // Told once, it is told no more.
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), true).unwrap();
        assert!(saved(&s).pages_rule);
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Again")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(!r.native_session.as_ref().unwrap().pages_rule_changed);
        assert_eq!(r.stdin_payload().lines().count(), 1);
        // A message that never arrived may have carried it, so the next reply carries it again.
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), false).unwrap();
        drop(s);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().pages_rule_changed);
    }

    #[test]
    fn a_claude_session_begun_before_reservations_hears_how_to_reserve_once() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        let note = crate::reservations::tools::guidance_added();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        // A new session reads the guidance with its first message, and is never told again.
        let first = r.stdin_payload();
        assert!(first.contains(crate::reservations::tools::GUIDANCE));
        assert!(!first.contains("added this guidance"));
        let s = r.native_session.take().unwrap();
        assert!(!s.reservations_rule_changed);
        s.bind(s.id(), true).unwrap();
        let binding = s.path.clone();
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Next")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(!r.native_session.as_ref().unwrap().reservations_rule_changed);
        assert_eq!(r.stdin_payload().lines().count(), 1);
        r.native_session = None;
        // A binding as earlier releases wrote it says nothing of the guidance.
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&binding).unwrap()).unwrap();
        assert_eq!(record["reservations_rule"], true);
        record.as_object_mut().unwrap().remove("reservations_rule");
        std::fs::write(&binding, serde_json::to_vec(&record).unwrap()).unwrap();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        let lines: Vec<serde_json::Value> = r
            .stdin_payload()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["shouldQuery"], false);
        assert_eq!(lines[0]["message"]["content"][0]["text"], note.as_str());
        // A Codex thread keeps the tools it started with, so it has none to hear of.
        r.agent.provider = "codex".into();
        assert!(r.native_context().is_none());
        r.agent.provider = "claude".into();
        // Told once, it is told no more.
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), true).unwrap();
        assert!(saved(&s).reservations_rule);
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Again")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(!r.native_session.as_ref().unwrap().reservations_rule_changed);
        assert_eq!(r.stdin_payload().lines().count(), 1);
        // A message that never arrived may have carried it, so the next reply carries it again.
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), false).unwrap();
        drop(s);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().reservations_rule_changed);
    }

    #[test]
    fn a_session_once_asked_to_delegate_to_sub_agents_hears_once_that_it_no_longer_applies() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        // A new session's guidance asks for no sub-agents, and it is never told of the change.
        let first = r.stdin_payload();
        assert!(first.contains("load applicable skills, and search the web"));
        assert!(!first.contains("delegate") && !first.contains(SUB_AGENTS_NOTE));
        let s = r.native_session.take().unwrap();
        assert!(s.notes.is_empty());
        s.bind(s.id(), true).unwrap();
        let binding = s.path.clone();
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Next")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().notes.is_empty());
        r.native_session = None;
        // A binding as earlier releases wrote it says nothing of the rule.
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&binding).unwrap()).unwrap();
        assert_eq!(record["sub_agents_rule"], true);
        record.as_object_mut().unwrap().remove("sub_agents_rule");
        std::fs::write(&binding, serde_json::to_vec(&record).unwrap()).unwrap();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert_eq!(r.native_session.as_ref().unwrap().notes, [SUB_AGENTS_NOTE]);
        let lines: Vec<serde_json::Value> = r
            .stdin_payload()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["shouldQuery"], false);
        assert_eq!(lines[0]["message"]["content"][0]["text"], SUB_AGENTS_NOTE);
        // Codex hears it too, ahead of the message.
        r.agent.provider = "codex".into();
        assert_eq!(r.native_context().as_deref(), Some(SUB_AGENTS_NOTE));
        r.agent.provider = "claude".into();
        // Told once, it is told no more.
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), true).unwrap();
        assert!(saved(&s).sub_agents_rule);
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Again")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert!(r.native_session.as_ref().unwrap().notes.is_empty());
        assert_eq!(r.stdin_payload().lines().count(), 1);
        // A message that never arrived may have carried it, so the next reply carries it again.
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), false).unwrap();
        drop(s);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert_eq!(r.native_session.as_ref().unwrap().notes, [SUB_AGENTS_NOTE]);
    }

    #[test]
    fn claude_bootstraps_once_and_changes_instructions_without_replaying_history() {
        let root = tempfile::tempdir().unwrap();
        let mut r = request();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        let first: Vec<serde_json::Value> = r
            .stdin_payload()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(first.len(), 2);
        assert_eq!(first[0]["shouldQuery"], false);
        assert!(first[0].get("origin").is_none());
        assert_eq!(first[1]["origin"]["kind"], "human");
        let s = r.native_session.take().unwrap();
        s.bind(s.id(), true).unwrap();
        drop(s);
        r.messages
            .extend([message("assistant", "Answer"), message("user", "Next")]);
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        assert_eq!(r.stdin_payload().lines().count(), 1);
        assert!(!r.stdin_payload().contains("Private request"));
        r.native_session = None;
        r.agent.instructions = "New instructions".into();
        r.native_session = Session::prepare(root.path(), &r).unwrap();
        let payload = r.stdin_payload();
        assert_eq!(payload.lines().count(), 2);
        assert!(payload.contains("New instructions"));
        assert!(!payload.contains("Private request"));
    }
}
