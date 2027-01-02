//! One poll of the relay (`syncIncremental` in src/lib/transport.ts, which the Viewer still runs):
//! what moved on either side since the baseline both last agreed on is read, merged, sent and
//! saved, a part at a time, as the relay's per-conversation revisions tell.
//!
//! - The baseline is the sync checkpoint (`sync-state.json` and `sync-chats/`), with the copies of
//!   what changed in it since it was last written held here until it is written again.
//! - This computer's copy of each chat is its saved file: what the window changed reaches the
//!   sync once the window saved it, and each change it asks for marks its chats (`Marks`).
//! - A chat here is cut into pieces as the relay keeps it, and compared, merged and sent by their names
//!   (pieces.rs): what changed in it goes over, and nothing that the relay has. So is the baseline kept.
//! - A chat the merge changed here is saved over the copy the merge read from, merged again with
//!   one the window saved meanwhile, and the window hears of it (`window.rs`).
//! - The relay refuses what a poll sends once any device wrote since the poll began, which reading a
//!   part of a sync leaves time for. What did not move there meanwhile is sent again at once: a
//!   computer that synced for the first time kept a reply that had ended on it until it held every
//!   chat (2026-12-28).
use super::{
    chats,
    json::{same, same_opt, text},
    pieces::{self, Pieces},
    schema, settings, Marks, Outcome, Sync, RELAY_REPLACED,
};
use crate::chat_files::{Entry, Found, Listed, CHECKPOINT, WORKSPACE};
use crate::sends::{letter, queue};
use crate::{relay, App};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::time::{Duration, Instant};

/// How much one upload carries before the rest goes in the next, in bytes of JSON.
const UPLOAD_BUDGET: usize = 48_000_000;
/// How many conversations a poll asks the relay for; it answers with 32 MB of them or so.
const ASKED_AT_ONCE: usize = 100;
/// How much of the pieces that the relay lacks one request brings it, in bytes of JSON: it checks each and
/// answers nobody else meanwhile.
const PIECES_AT_ONCE: usize = 8_000_000;
/// How many conversations the relay did not move a poll reads from the files to compare.
const READ_AT_ONCE: usize = 64;
/// How many conversations of a checkpoint from before pieces a poll cuts into them.
const CUT_AT_ONCE: usize = 64;
/// A conversation's uploads take at most a third of the time and average at most this many bytes a
/// second, and a poll within `TURN_SLACK` of a turn takes it.
const PUBLISH_SHARE: f64 = 2.0;
const PUBLISH_RATE: f64 = 512_000.0;
const TURN_SLACK: Duration = Duration::from_secs(1);
/// How often a poll sends again what the relay refused since another device wrote first, unless the
/// upload took longer than `RESEND_WITHIN` and would likely be refused again. What is refused still
/// goes with the next poll.
const RESENDS: usize = 2;
const RESEND_WITHIN: Duration = Duration::from_secs(3);
/// How often the checkpoint is written while only replies move on.
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(60);
const TOO_LARGE: &str = "This workspace change is too large to sync.";
const SENT_NONE: &str = "The relay sent none of the conversations it was asked for.";
const NO_PIECES: &str = "The relay sent none of the parts of a chat it was asked for.";
const PIECE_GONE: &str = "A part of a chat is neither on the relay nor on this computer.";
const UNREADABLE: &str = "The saved workspace could not be read for the sync.";
const FILE_GONE: &str = "The file of a chat is gone.";

/// The relay's revisions: of the workspace, the replicated settings and each conversation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Manifest {
    instance: String,
    revision: u64,
    meta_revision: u64,
    chats: HashMap<String, u64>,
    /// The last uploads it took of this computer that had a name. An older relay says nothing of them.
    took: Vec<String>,
}

impl Manifest {
    fn read(body: &Value) -> Option<Self> {
        let count = |value: &Value| value.as_u64();
        let took = super::json::list(body, "took").iter();
        Some(Self {
            instance: body
                .get("instanceId")?
                .as_str()
                .filter(|s| !s.is_empty())?
                .to_owned(),
            revision: count(body.get("revision")?)?,
            meta_revision: count(body.get("metaRevision")?)?,
            chats: body
                .get("chats")?
                .as_object()?
                .iter()
                .map(|(id, revision)| Some((id.clone(), count(revision)?)))
                .collect::<Option<_>>()?,
            took: took
                .filter_map(|name| Some(name.as_str()?.to_owned()))
                .collect(),
        })
    }
}

/// An upload, from before it goes until the checkpoint holds what the relay took of it. Its answer may be
/// lost, the app may end, or what came with that sync not be saved here, and what it carried would pass for
/// changed on both sides from then on: a message that was sent or taken back came back, and a chat was
/// doubled.
struct Sent {
    /// By which the relay says that it took it.
    name: String,
    /// Whether it did, once that is known.
    taken: Option<bool>,
    /// What it carried, as this computer has it: its own copies, and those it was merged with once they are
    /// saved here. Taken for what both sides had before that, the merge would let an older copy here pass
    /// for the newer one, and undo what came from elsewhere.
    own: Own,
}

/// What this computer changed, but for replies that merely moved on, which a merge reconciles by itself.
#[derive(Default)]
struct Own {
    meta: Option<Value>,
    chats: Vec<(String, Arc<String>)>,
    removed: Vec<String>,
}

impl Own {
    fn is_empty(&self) -> bool {
        self.meta.is_none() && self.chats.is_empty() && self.removed.is_empty()
    }
    /// Whether `later` carries the same, however far the replies in it went on since.
    fn alike(&self, later: &Self) -> bool {
        let same_text = |was: &str, now: &str| {
            let replies = |was, now| chats::only_replies_moved(Some(was), now);
            was == now || matches!((parse(was), parse(now)), (Ok(a), Ok(b)) if replies(&a, &b))
        };
        let mut chats = self.chats.iter().zip(&later.chats);
        same_opt(self.meta.as_ref(), later.meta.as_ref())
            && self.removed == later.removed
            && self.chats.len() == later.chats.len()
            && chats.all(|(was, now)| was.0 == now.0 && same_text(&was.1, &now.1))
    }
}

impl Sent {
    /// As the checkpoint keeps it.
    fn written(&self) -> Value {
        let own = &self.own;
        let chats = own
            .chats
            .iter()
            .map(|(id, text)| serde_json::json!([id, text.as_str()]));
        serde_json::json!({
            "name": self.name, "taken": self.taken, "meta": own.meta,
            "chats": chats.collect::<Vec<_>>(), "removed": own.removed,
        })
    }
    fn read(written: &Value) -> Option<Self> {
        let texts = |field: &str| written.get(field)?.as_array().map(|list| list.iter());
        let words = |value: &Value| value.as_str().map(str::to_owned);
        let chat = |chat: &Value| Some((words(chat.get(0)?)?, Arc::new(words(chat.get(1)?)?)));
        Some(Self {
            name: words(written.get("name")?)?,
            // One that the relay refused may have gone again since.
            taken: written.get("taken")?.as_bool().filter(|taken| *taken),
            own: Own {
                meta: written.get("meta").filter(|meta| meta.is_object()).cloned(),
                chats: texts("chats")?.map(chat).collect::<Option<_>>()?,
                removed: texts("removed")?.map(words).collect::<Option<_>>()?,
            },
        })
    }
}

/// The copy both sides last agreed on, and the relay revisions it came from.
pub(super) struct Baseline {
    /// The relay revision of the whole baseline, while it is the relay's own at that revision.
    revision: Option<u64>,
    /// The revision that last changed each conversation the baseline holds; -1 where not known.
    chats: HashMap<String, i64>,
    meta_revision: u64,
    /// Whether `chats` are the relay's own revisions at `revision`.
    manifest: bool,
    /// The replicated settings.
    meta: Value,
    /// The conversations, in order.
    ids: Vec<String>,
    /// Those that changed since the checkpoint was written.
    unwritten: HashMap<String, Unwritten>,
    /// The marks of this computer's files that hold a conversation as both sides have it
    /// (`Entry::mark`), by which a start knows what changed here without reading either copy.
    agreed: HashMap<String, Value>,
    /// Whether the conversations name their pieces, as the relay keeps them, and those that the checkpoint
    /// may hold whole still, from before it did.
    names: bool,
    older: Vec<String>,
    /// The revision the written checkpoint holds, and when all of it was written.
    written: Option<u64>,
    written_at: Option<Instant>,
    /// Whether the checkpoint's files, with `unwritten`, hold this baseline.
    saved: bool,
}

/// A conversation the checkpoint's files hold otherwise than the baseline.
#[derive(Clone)]
struct Unwritten {
    /// Its text, or `None` for one the baseline no longer holds.
    text: Option<Arc<String>>,
    /// The revision at which the files hold it, where only its replies moved on since, so that it may stay
    /// at that for a while. Every other goes with the next write.
    filed: Option<i64>,
}

impl Baseline {
    fn empty() -> Self {
        Self {
            revision: None,
            chats: HashMap::new(),
            meta_revision: 0,
            manifest: false,
            meta: empty_meta(),
            ids: Vec::new(),
            unwritten: HashMap::new(),
            agreed: HashMap::new(),
            names: false,
            older: Vec::new(),
            written: None,
            written_at: None,
            saved: false,
        }
    }
    /// The conversations, each with the save of this computer's that holds it as both sides have it.
    fn agreed_saves(&self) -> crate::sync_state::Agreed {
        let save = |id: &String| crate::sync_state::save_of(self.agreed.get(id)?);
        self.ids.iter().map(|id| (id.clone(), save(id))).collect()
    }
    /// The revision at which the checkpoint's files hold a conversation of which only the replies moved on.
    fn filed(&self, id: &str) -> Option<i64> {
        match self.unwritten.get(id) {
            Some(unwritten) => unwritten.filed,
            None => self.chats.get(id).copied(),
        }
    }
    /// Takes out a conversation that this computer lost and nobody deleted: a file of it is gone. The relay
    /// has it, and a poll reads what the baseline lacks.
    fn misses(&mut self, id: &str) {
        if self.chats.remove(id).is_none() && !self.ids.iter().any(|held| held == id) {
            return;
        }
        self.ids.retain(|held| held != id);
        self.agreed.remove(id);
        let none = Unwritten {
            text: None,
            filed: None,
        };
        self.unwritten.insert(id.into(), none);
        self.revision = None;
        self.manifest = false;
        self.written = None;
        self.written_at = None;
    }
    /// Takes in what both sides have since the relay took it. At which revision it has it is not known, so a
    /// poll reads it anew.
    fn takes(&mut self, own: Own) {
        let unwritten = |text| Unwritten { text, filed: None };
        for (id, text) in own.chats {
            self.agreed.remove(&id);
            self.unwritten.insert(id.clone(), unwritten(Some(text)));
            if !self.ids.contains(&id) {
                self.ids.push(id.clone());
            }
            self.chats.insert(id, -1);
        }
        for id in own.removed {
            self.ids.retain(|own| *own != id);
            self.chats.remove(&id);
            self.unwritten.insert(id, unwritten(None));
        }
        if let Some(meta) = own.meta {
            self.meta = meta;
            self.meta_revision = 0;
        }
        // The checkpoint holds none of it yet.
        self.written = None;
        self.written_at = None;
    }
}

fn empty_meta() -> Value {
    serde_json::json!({"fleet": {"computers": [], "environments": [], "accounts": [], "connections": []}})
}

/// The relay this sync speaks to.
pub(super) struct Link {
    generation: u64,
    url: String,
    instance: String,
}

/// What the relay says it knows, with its revision.
#[derive(Clone, Copy, Default)]
struct Knows {
    /// Whether it keeps images in its image store.
    images: bool,
    /// Whether it keeps when a chat's settings were chosen (sends/queue.rs).
    choices: bool,
    /// Whether it keeps the work and the pages of chats as pieces, which they can name (pieces.rs).
    pieces: bool,
}

impl Knows {
    fn read(answer: &Value) -> Self {
        let knows = |name: &str| answer.get(name).and_then(Value::as_u64) == Some(1);
        Self {
            images: knows("images"),
            choices: knows("choices"),
            pieces: knows("pieces"),
        }
    }
}

/// A copy of the relay's that is not taken in: this version can't read it, or a part of it is gone.
struct Refused {
    /// The revision it was read at.
    revision: u64,
    lacks: Option<Lacks>,
}
/// What the relay lost of a chat: a piece that was gone, and whose it is. Any device can send that again, with
/// another chat too, and this one is whole then without having moved.
struct Lacks {
    title: String,
    piece: String,
}

/// What a poll keeps between polls.
#[derive(Default)]
pub struct Poller {
    link: Option<Link>,
    baseline: Option<Baseline>,
    /// When each conversation's next upload may go, and when it last went.
    turns: HashMap<String, Instant>,
    /// Conversations that wait for images the relay lacks.
    held: HashSet<String>,
    /// The relay's copies that are not taken in, each until its chat moves on.
    refused: HashMap<String, Refused>,
    /// Conversations polls read since the first one of a sync cut in parts.
    caught_up: HashSet<String>,
    /// The uploads that the baseline does not hold, in the order they went, and whether the checkpoint has
    /// yet to name one, or to let one go.
    sent: Vec<Sent>,
    unfiled: bool,
    left: usize,
    first_look: bool,
    revision_route: bool,
    knows: Knows,
    /// What an upload carries at most, which tests of several make little.
    #[cfg(test)]
    pub(super) budget: Option<usize>,
}
impl Poller {
    fn upload_budget(&self) -> usize {
        #[cfg(test)]
        if let Some(budget) = self.budget {
            return budget;
        }
        UPLOAD_BUDGET
    }
    /// Notes an upload before it goes, and names it. One that the relay did not take and that goes again is
    /// written down already.
    fn sends(&mut self, own: Own) -> String {
        self.sent
            .retain(|sent| sent.taken == Some(true) || sent.own.alike(&own));
        if let Some(sent) = self.sent.iter_mut().find(|sent| sent.taken != Some(true)) {
            sent.taken = None;
            return sent.name.clone();
        }
        let name = uuid::Uuid::new_v4().to_string();
        self.sent.push(Sent {
            name: name.clone(),
            taken: None,
            own,
        });
        self.unfiled = true;
        name
    }
    /// What became of the upload that went last, if it had a name.
    fn heard(&mut self, name: Option<&String>, taken: bool) {
        for sent in &mut self.sent {
            if Some(&sent.name) == name {
                sent.taken = Some(taken);
            }
        }
    }
    /// Whether nobody knows yet if the relay took an upload, which `manifest` doesn't say either.
    fn wonders(&self, manifest: &Manifest) -> bool {
        let mut sent = self.sent.iter();
        sent.any(|sent| sent.taken.is_none() && !manifest.took.contains(&sent.name))
    }
    /// Lets go of what the relay refused, unless it `went` with this poll: the next may send it as it is.
    fn forgets(&mut self, went: Option<&String>) {
        let before = self.sent.len();
        self.sent
            .retain(|sent| sent.taken != Some(false) || Some(&sent.name) == went);
        self.unfiled |= self.sent.len() < before;
    }
    /// Takes into the baseline what the relay took and no poll could record.
    fn hears(&mut self, manifest: &Manifest) {
        for mut sent in std::mem::take(&mut self.sent) {
            let took = manifest.took.contains(&sent.name);
            if !*sent.taken.get_or_insert(took) {
                self.sent.push(sent);
            } else if let Some(baseline) = &mut self.baseline {
                baseline.takes(sent.own);
            }
        }
    }
}

/// What a poll took of what changed here, handed back unless it published: it may end early, as where
/// a file cannot be read.
struct Taken<'a> {
    sync: &'a Sync,
    marks: Marks,
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        let marks = std::mem::replace(&mut self.marks, Marks::none());
        self.sync.restore(marks);
    }
}

/// A relay request and its answer: the status and the body.
async fn ask(
    state: &relay::Relay,
    method: &str,
    path: &str,
    body: Option<Vec<u8>>,
) -> Result<(u64, Value), String> {
    let answer = relay::request(state, method, path, body).await?;
    let Value::Object(mut answer) = answer else {
        return Err("Relay returned an invalid response".into());
    };
    let status = answer.get("status").and_then(Value::as_u64).unwrap_or(0);
    Ok((status, answer.remove("body").unwrap_or(Value::Null)))
}
fn refusal(status: u64, body: &Value, fallback: &str) -> String {
    body.get("error")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{fallback} ({status})."))
}

/// The lists of this computer's workspace and of the checkpoint, read together.
struct Lists {
    here: Listed,
    there: Option<Listed>,
    /// No workspace is saved here: what the relay holds is taken in, as a new computer does.
    fresh: bool,
}

fn read_lists(app: &App) -> Result<(PathBuf, Lists), String> {
    crate::with_storage(app, |root, state| {
        // Files of releases up to 1.5.0 become lists first, which tell their conversations apart.
        crate::workspace_file::listed(root, &mut state.workspace)?;
        let (here, fresh) = match WORKSPACE.read(root).map_err(|_| UNREADABLE)? {
            Found::Listed(listed) => (listed, false),
            // A computer that never saved a workspace starts one with what it takes in, and one
            // whose list is gone beside its chats syncs nothing until it is back (`fresh_list`).
            Found::Nothing => (crate::workspace_file::fresh_list(root)?, true),
            Found::Whole => return Err(UNREADABLE.into()),
        };
        // A checkpoint beside no workspace names chats this computer no longer holds, each of which
        // a merge would take for deleted here and delete everywhere: they are taken in instead.
        let there = match CHECKPOINT.read(root).map_err(|_| UNREADABLE)? {
            Found::Listed(listed) if !fresh => Some(listed),
            _ => None,
        };
        Ok((root.to_owned(), Lists { here, there, fresh }))
    })
}

/// A saved conversation's text, read again from a newer list when a save removed its file meanwhile, and the
/// mark of the file it is from. Nothing where its file is gone or was cut short.
fn saved_text(app: &App, root: &Path, entry: &Entry) -> Result<Option<(String, Value)>, String> {
    use std::io::ErrorKind::{InvalidData, NotFound};
    let read = |entry: &Entry| match WORKSPACE.text(root, entry) {
        Ok(text) => Ok(Some((text, entry.mark()))),
        Err(error) if matches!(error.kind(), NotFound | InvalidData) => Ok(None),
        Err(_) => Err(UNREADABLE.to_owned()),
    };
    if let Some(found) = read(entry)? {
        return Ok(Some(found));
    }
    let (_, lists) = read_lists(app)?;
    let mut now = lists.here.chats.iter();
    let now = now.find(|chat| chat.id == entry.id).ok_or(UNREADABLE)?;
    read(now)
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|_| UNREADABLE.into())
}

/// The replicated settings of a saved workspace's index or a checkpoint's baseline.
fn shared_meta(rest: &Map<String, Value>) -> Value {
    let mut meta = Map::new();
    for key in settings::FIELDS {
        if let Some(value) = rest.get(key).filter(|v| !v.is_null()) {
            meta.insert(key.into(), value.clone());
        }
    }
    if !meta.contains_key("fleet") {
        meta.insert("fleet".into(), empty_meta()["fleet"].clone());
    }
    Value::Object(meta)
}

/// The origin a pairing names, as a checkpoint written by the window names it.
fn origin(url: &str) -> String {
    url.trim_end_matches('/').to_owned()
}

impl Poller {
    /// The baseline of a connection, from the checkpoint when it was written for this relay.
    fn start(&mut self, app: &App, link: Link, restoring: bool) -> Result<(), String> {
        // No chat that stands as both sides had it is read from here on, so a file that is gone is found now.
        crate::with_workspace(app, |root, held| {
            crate::workspace_file::mend(root, held, None)
        })?;
        let (_, lists) = read_lists(app)?;
        let mut baseline = Baseline::empty();
        let mut resumed = false;
        if let Some(listed) = &lists.there {
            let rest = &listed.rest;
            let url = rest.get("url").and_then(Value::as_str).map(origin);
            let instance = rest.get("instanceId").and_then(Value::as_str);
            if url.as_deref() == Some(link.url.as_str()) {
                if instance != Some(link.instance.as_str()) {
                    if restoring {
                        return Err(RELAY_REPLACED.into());
                    }
                } else {
                    resumed = true;
                }
            }
            if resumed {
                baseline.meta = shared_meta(
                    rest.get("base")
                        .and_then(Value::as_object)
                        .unwrap_or(&Map::new()),
                );
                baseline.ids = listed.chats.iter().map(|chat| chat.id.clone()).collect();
                baseline.saved = true;
                let agreed = rest.get("agreed").and_then(Value::as_object);
                let agreed = agreed.into_iter().flatten();
                baseline.agreed = agreed
                    .map(|(id, mark)| (id.clone(), mark.clone()))
                    .collect();
                baseline.names = rest.get("cut") == Some(&Value::Bool(true));
                let sent = rest.get("sent").and_then(Value::as_array);
                self.sent = sent.into_iter().flatten().filter_map(Sent::read).collect();
                let revisions = rest.get("revisions");
                let revision = revisions
                    .and_then(|r| r.get("revision"))
                    .and_then(Value::as_u64);
                let named: Option<HashMap<String, i64>> = revisions
                    .and_then(|r| r.get("chats"))
                    .and_then(Value::as_object)
                    .map(|chats| {
                        chats
                            .iter()
                            .filter_map(|(id, rev)| Some((id.clone(), rev.as_i64()?)))
                            .collect()
                    });
                let meta_revision = revisions
                    .and_then(|r| r.get("metaRevision"))
                    .and_then(Value::as_u64);
                match (revision, named, meta_revision) {
                    (Some(revision), Some(chats), Some(meta_revision)) => {
                        // Revisions that do not name exactly the baseline's conversations came
                        // from a checkpoint written without the relay's own.
                        baseline.manifest = chats.len() == baseline.ids.len()
                            && baseline.ids.iter().all(|id| chats.contains_key(id));
                        baseline.revision = Some(revision);
                        baseline.written = Some(revision);
                        baseline.chats = chats;
                        baseline.meta_revision = meta_revision;
                    }
                    _ => {
                        baseline.chats = baseline.ids.iter().map(|id| (id.clone(), -1)).collect();
                    }
                }
            }
        }
        self.first_look = !resumed;
        self.baseline = Some(baseline);
        self.link = Some(link);
        self.turns.clear();
        self.held.clear();
        self.refused.clear();
        self.caught_up.clear();
        self.left = 0;
        self.revision_route = true;
        Ok(())
    }
}

/// Whether this computer runs the reply of `message` and holds no run for it, so that only its
/// restart's interruption tells how the reply ended (`deadRunHere` in src/lib/transport.ts).
fn dead_run(app: &App, fleet: &Value, host: &str, conversation: &Value, message: &Value) -> bool {
    let Some(run) = message
        .get("runId")
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
    else {
        return false;
    };
    let connection_id = message
        .get("settings")
        .and_then(|s| s.get("connectionId"))
        .and_then(Value::as_str);
    crate::sends::places::runs_on(fleet, conversation.get("location"), connection_id, host)
        && !crate::runner::live(app, run)
}

/// What a poll looks at, given what each side reports (`involvedChats` in incremental-sync.ts).
fn involved(
    manifest: &Manifest,
    baseline: &Baseline,
    local_ids: &[String],
    changed_here: Option<&HashSet<String>>,
) -> (Vec<String>, Vec<String>, bool) {
    let mut order: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |id: &str, order: &mut Vec<String>| {
        if seen.insert(id.to_owned()) {
            order.push(id.to_owned());
        }
    };
    let mut moved: Vec<&String> = manifest.chats.keys().collect();
    moved.sort();
    for id in moved {
        if baseline.chats.get(id) != Some(&(manifest.chats[id] as i64)) {
            add(id, &mut order);
        }
    }
    let mut gone: Vec<&String> = baseline
        .chats
        .keys()
        .filter(|id| !manifest.chats.contains_key(*id))
        .collect();
    gone.sort();
    for id in gone {
        add(id, &mut order);
    }
    let fetch: Vec<String> = order
        .iter()
        .filter(|id| manifest.chats.contains_key(*id))
        .cloned()
        .collect();
    match changed_here {
        None => {
            for id in local_ids.iter().chain(&baseline.ids) {
                add(id, &mut order);
            }
        }
        Some(changed) => {
            let mut changed: Vec<&String> = changed.iter().collect();
            changed.sort();
            for id in changed {
                add(id, &mut order);
            }
            let here: HashSet<&String> = local_ids.iter().collect();
            for id in &baseline.ids {
                if !here.contains(id) {
                    add(id, &mut order);
                }
            }
        }
    }
    (
        order,
        fetch,
        manifest.meta_revision != baseline.meta_revision,
    )
}

/// The images a conversation names in the image store, by hash.
fn image_hashes(conversation: &Value) -> Vec<String> {
    let removed = conversation
        .get("rewind")
        .and_then(|r| r.get("removed"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    super::json::messages(conversation)
        .iter()
        .chain(removed)
        .flat_map(|message| super::json::list(message, "images"))
        .filter(|image| image.get("data").is_none())
        .filter_map(|image| image.get("hash").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

fn titles<'a>(chats: impl Iterator<Item = &'a str>) -> String {
    let named: Vec<String> = chats.map(|title| format!("“{title}”")).collect();
    named.join(", ")
}

/// A JSON list of texts already written.
fn joined(texts: &[&str]) -> String {
    let mut out = String::with_capacity(texts.iter().map(|t| t.len() + 1).sum::<usize>() + 2);
    out.push('[');
    for (index, text) in texts.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(text);
    }
    out.push(']');
    out
}

/// One poll. `urgent` publishes what changed here without waiting for a conversation's turn.
pub(super) async fn poll(app: &App, sync: &Sync, urgent: bool) -> Result<Outcome, String> {
    let mut poller = sync.poller.lock().await;
    let relay = app.state::<relay::Relay>();
    let Some((url, generation, restoring)) = relay.link() else {
        poller.link = None;
        poller.baseline = None;
        return Err("Connect to the relay first".into());
    };
    let url = origin(&url);
    let mut outcome = Outcome::default();
    // A new connection reads the relay's identity, and the checkpoint written for it.
    if poller
        .link
        .as_ref()
        .is_none_or(|link| link.generation != generation)
    {
        let (status, body) = ask(&relay, "GET", "v1/state/revision", None).await?;
        if status != 200 {
            if status == 404 {
                outcome.whole = true;
                return Ok(outcome);
            }
            return Err(refusal(status, &body, "Relay request failed"));
        }
        let instance = body
            .get("instanceId")
            .and_then(Value::as_str)
            .ok_or("Relay protocol version is not supported.")?
            .to_owned();
        let link = Link {
            generation,
            url: url.clone(),
            instance,
        };
        let app_copy = app.clone();
        let mut fresh = Poller::default();
        let started = crate::panics::spawn_blocking(move || {
            fresh.start(&app_copy, link, restoring).map(|()| fresh)
        })
        .await
        .map_err(|_| UNREADABLE)?;
        if started.is_err() {
            sync.verified.store(0, Ordering::SeqCst);
        }
        *poller = started?;
        // The relay holds this computer's workspace, so it may hear of it from here on, however
        // long this poll takes (devices.rs).
        sync.verified.store(generation, Ordering::SeqCst);
    }
    let mut result = run(app, sync, &mut poller, &relay, urgent, &mut outcome).await;
    if result.as_ref().is_err_and(|error| error == FILE_GONE) {
        // The list names that file no more, and the chat is read from the relay.
        result = run(app, sync, &mut poller, &relay, urgent, &mut outcome).await;
    }
    match &result {
        Ok(()) if !outcome.whole => sync.verified.store(generation, Ordering::SeqCst),
        // A relay without per-conversation revisions is the window's to speak to.
        Ok(()) => sync.verified.store(0, Ordering::SeqCst),
        Err(error) if error == RELAY_REPLACED => sync.verified.store(0, Ordering::SeqCst),
        Err(_) => {}
    }
    sync.settle();
    if result.is_ok() {
        // The revision answer names the relay's workflow store (workflows/supervisor.rs).
        crate::workflows::probed(app, generation, outcome.probe.as_ref());
    }
    result.map(|()| {
        outcome.left = poller.left;
        outcome
    })
}

#[allow(clippy::too_many_lines)]
async fn run(
    app: &App,
    sync: &Sync,
    poller: &mut Poller,
    relay: &relay::Relay,
    urgent: bool,
    outcome: &mut Outcome,
) -> Result<(), String> {
    let instance = poller
        .link
        .as_ref()
        .map(|l| l.instance.clone())
        .unwrap_or_default();
    let baseline = poller.baseline.as_ref().ok_or(UNREADABLE)?;
    // Most polls find the relay where the baseline came from, as its small revision says.
    let mut manifest: Option<Manifest> = None;
    if baseline.manifest && poller.revision_route {
        let (status, body) = ask(relay, "GET", "v1/state/revision", None).await?;
        if status != 200 && status != 404 {
            return Err(refusal(status, &body, "Relay request failed"));
        }
        if status == 200 {
            poller.knows = Knows::read(&body);
            outcome.probe = Some(body.clone());
        }
        match (
            status,
            body.get("instanceId").and_then(Value::as_str),
            body.get("revision").and_then(Value::as_u64),
        ) {
            (200, Some(found), Some(revision)) => {
                if found != instance {
                    return Err(RELAY_REPLACED.into());
                }
                if Some(revision) == baseline.revision {
                    manifest = Some(Manifest {
                        instance: instance.clone(),
                        revision,
                        meta_revision: baseline.meta_revision,
                        chats: baseline
                            .chats
                            .iter()
                            .filter(|(_, rev)| **rev >= 0)
                            .map(|(id, rev)| (id.clone(), *rev as u64))
                            .collect(),
                        took: Vec::new(),
                    });
                }
            }
            _ => poller.revision_route = false,
        }
    }
    let manifest = match manifest {
        Some(manifest) => manifest,
        None => {
            if outcome.probe.is_none() {
                let (status, body) = ask(relay, "GET", "v1/state/revision", None).await?;
                if status == 200 {
                    poller.knows = Knows::read(&body);
                    outcome.probe = Some(body);
                }
            }
            let (status, body) = ask(relay, "GET", "v1/state/manifest", None).await?;
            if status == 404 {
                outcome.whole = true;
                return Ok(());
            }
            if status != 200 {
                return Err(refusal(status, &body, "Relay request failed"));
            }
            let Some(manifest) = Manifest::read(&body) else {
                outcome.whole = true;
                return Ok(());
            };
            manifest
        }
    };
    if manifest.instance != instance {
        return Err(RELAY_REPLACED.into());
    }
    let manifest = if poller.wonders(&manifest) {
        // It may come as long as the relay stands at the revision it names, whatever its user did since. One
        // that carries nothing moves the relay past that, and its answer says whether the other came.
        let nothing = format!(r#"{{"revision":{}}}"#, manifest.revision);
        match upload(relay, nothing, &instance).await {
            Ok(Answer::Took(found) | Answer::Moved(Some(found))) => found,
            Ok(_) => return Err("Relay returned an invalid response".into()),
            Err(failed) => return Err(failed.error),
        }
    } else {
        manifest
    };
    poller.hears(&manifest);
    let host = crate::profiles::installation(app)
        .map(|i| i.id)
        .unwrap_or_default();
    // What this poll publishes of what changed here.
    let mut taken = Taken {
        sync,
        marks: sync.take(),
    };
    let first = poller.first_look;
    if first {
        taken.marks.chats = None;
    }
    poller.first_look = false;
    let (root, lists) = {
        let app = app.clone();
        crate::panics::spawn_blocking(move || read_lists(&app))
            .await
            .map_err(|_| UNREADABLE)??
    };
    // A workspace gone since the connection began leaves a baseline of chats this computer no longer
    // holds, which a merge would take for deleted here: the sync begins again from nothing.
    if lists.fresh
        && poller
            .baseline
            .as_ref()
            .is_some_and(|baseline| !baseline.ids.is_empty() || !baseline.chats.is_empty())
    {
        poller.baseline = Some(Baseline::empty());
        poller.sent.clear();
        taken.marks.chats = None;
    }
    if let Some(baseline) = &mut poller.baseline {
        let names = std::mem::replace(&mut baseline.names, poller.knows.pieces);
        if baseline.names && !names {
            baseline.older = baseline.ids.clone();
        }
        // One whose file is gone was deleted by nobody, whatever a merge would make of it.
        let listed: HashSet<&String> = lists.here.chats.iter().map(|chat| &chat.id).collect();
        for id in lists.here.gone().filter(|id| !listed.contains(id)) {
            baseline.misses(id);
        }
    }
    let baseline = poller.baseline.as_ref().ok_or(UNREADABLE)?;
    // Where nothing names what changed here, as after a start of the app, the files tell: those
    // saved otherwise than the checkpoint holds them, and those whose baseline it does not hold yet.
    if taken.marks.chats.is_none() && !first && baseline.saved {
        if let Some(there) = &lists.there {
            let agreed = baseline.agreed.clone();
            let (here, there, root) = (lists.here.chats.clone(), there.chats.clone(), root.clone());
            let changed = crate::panics::spawn_blocking(move || {
                crate::workspace_file::unsynced(&root, &here, &there, &agreed)
            })
            .await
            .map_err(|_| UNREADABLE)?;
            let mut chats: HashSet<String> = changed.into_iter().collect();
            chats.extend(baseline.unwritten.keys().cloned());
            // The files of the others hold what the checkpoint does, which the next start need not find out.
            let same = lists.here.chats.iter();
            let same = same.filter(|chat| !chats.contains(&chat.id));
            let found: Vec<(String, Value)> = same
                .map(|chat| (chat.id.clone(), chat.mark()))
                .filter(|(id, mark)| baseline.agreed.get(id) != Some(mark))
                .collect();
            if let Some(baseline) = poller.baseline.as_mut().filter(|_| !found.is_empty()) {
                baseline.agreed.extend(found);
                baseline.written = None;
            }
            taken.marks.chats = Some(chats);
        }
    }
    let baseline = poller.baseline.as_ref().ok_or(UNREADABLE)?;
    let mut changes = Marks {
        chats: taken.marks.chats.clone(),
        meta: taken.marks.meta,
    };
    if let Some(chats) = &taken.marks.chats {
        let now = Instant::now();
        let moved =
            |id: &str| manifest.chats.get(id).map(|r| *r as i64) != baseline.chats.get(id).copied();
        let waits = |id: &str| {
            !urgent && !moved(id) && poller.turns.get(id).is_some_and(|turn| now < *turn)
        };
        let (later, now_chats): (HashSet<String>, HashSet<String>) =
            chats.iter().cloned().partition(|id| waits(id));
        changes.chats = Some(now_chats);
        if !later.is_empty() {
            sync.restore(Marks {
                chats: Some(later),
                meta: false,
            });
        }
    }
    let mut published = false;
    let result = publish(
        app,
        sync,
        poller,
        relay,
        &manifest,
        &root,
        lists,
        &changes,
        &host,
        outcome,
        &mut published,
    )
    .await;
    if published {
        taken.marks = Marks::none();
    }
    result?;
    // Once nothing is left but what can't be read.
    if poller.left <= poller.refused.len() && !urgent {
        cut_older(app, poller, &root).await?;
    }
    Ok(())
}

/// Cuts some of the conversations that the checkpoint holds whole, as one from before pieces does, which took
/// as much room on the disk as all chats. They stay at the revision they are at.
async fn cut_older(app: &App, poller: &mut Poller, root: &Path) -> Result<(), String> {
    let (Some(link), Some(baseline)) = (&poller.link, &mut poller.baseline) else {
        return Ok(());
    };
    if baseline.older.is_empty() {
        return Ok(());
    }
    let from = baseline.older.len().saturating_sub(CUT_AT_ONCE);
    let some: HashSet<String> = baseline.older[from..].iter().cloned().collect();
    let root = root.to_owned();
    let cut = crate::panics::spawn_blocking(move || {
        let Ok(Found::Listed(listed)) = CHECKPOINT.read(&root) else {
            return Vec::new();
        };
        let some = listed.chats.iter().filter(|chat| some.contains(&chat.id));
        let cut = some.filter_map(|chat| {
            let text = CHECKPOINT.text(&root, chat).ok()?;
            let named = pieces::cut(parse(&text).ok()?, &[], &mut Pieces::default());
            let named = serde_json::to_string(&named).ok()?;
            (named.len() < text.len()).then(|| (chat.id.clone(), Arc::new(named)))
        });
        cut.collect::<Vec<_>>()
    });
    let cut = cut.await.map_err(|_| UNREADABLE)?;
    baseline.older.truncate(from);
    for (id, text) in cut {
        // What changed since stands.
        if baseline.ids.contains(&id) {
            baseline.unwritten.entry(id).or_insert(Unwritten {
                text: Some(text),
                filed: None,
            });
        }
    }
    let (url, instance) = (link.url.clone(), link.instance.clone());
    write_checkpoint(app, baseline, &poller.sent, &url, &instance, false).await
}

/// An upload that failed, and whether the relay may have taken it all the same.
struct Failed {
    error: String,
    unheard: bool,
}

/// What the relay answered an upload: its revisions once it took it, or those that made it refuse, if it
/// named them, or the pieces it lacks of those the chats name.
enum Answer {
    Took(Manifest),
    Moved(Option<Manifest>),
    Lacks(Vec<String>),
}

/// Uploads a patch.
async fn upload(relay: &relay::Relay, body: String, instance: &str) -> Result<Answer, Failed> {
    let failed = |error: &str, unheard| Failed {
        error: error.into(),
        unheard,
    };
    let answer = ask(relay, "POST", "v1/state/patch", Some(body.into_bytes())).await;
    let (status, answer) = answer.map_err(|error| failed(&error, true))?;
    let told = Manifest::read(&answer);
    if told.as_ref().is_some_and(|told| told.instance != instance) {
        return Err(failed(RELAY_REPLACED, false));
    }
    let lacks = texts(answer.get("lacks"));
    match status {
        200 => told
            .map(Answer::Took)
            .ok_or(failed("Relay returned an invalid response", true)),
        409 => Ok(Answer::Moved(told)),
        413 => Err(failed(TOO_LARGE, false)),
        422 if !lacks.is_empty() => Ok(Answer::Lacks(lacks)),
        // What stands before the relay may answer in its place, as where that takes long.
        _ => {
            let error = refusal(status, &answer, "Workspace sync failed");
            Err(failed(&error, status >= 500))
        }
    }
}

/// The texts of a JSON list.
fn texts(list: Option<&Value>) -> Vec<String> {
    let all = super::json::list_of(list).iter();
    all.filter_map(|text| text.as_str().map(str::to_owned))
        .collect()
}

/// Reads these pieces from the relay into `held`, but for those that it does not have, or not as they are
/// named.
async fn read_pieces(
    relay: &relay::Relay,
    mut hashes: Vec<String>,
    held: &mut Pieces,
) -> Result<(), String> {
    while !hashes.is_empty() {
        let body = serde_json::to_vec(&serde_json::json!({ "hashes": hashes }));
        let body = body.map_err(|_| UNREADABLE)?;
        let (status, mut answer) = ask(relay, "POST", "v1/pieces", Some(body)).await?;
        if status != 200 {
            return Err(refusal(status, &answer, "Relay request failed"));
        }
        // It answers with a part of them, and names the others.
        let rest = texts(answer.get("rest"));
        if rest.len() >= hashes.len() {
            return Err(NO_PIECES.into());
        }
        hashes = rest;
        if let Some(Value::Object(pieces)) = answer.get_mut("pieces").map(Value::take) {
            for (hash, piece) in pieces {
                if pieces::hash(&piece) == hash {
                    held.insert(hash, piece);
                }
            }
        }
    }
    Ok(())
}

/// Which of these pieces the relay lacks.
async fn lacked(relay: &relay::Relay, hashes: &[String]) -> Result<HashSet<String>, String> {
    let mut lacking = HashSet::new();
    for some in hashes.chunks(10_000) {
        let body = serde_json::to_vec(&serde_json::json!({ "hashes": some }));
        let body = body.map_err(|_| UNREADABLE)?;
        let (status, answer) = ask(relay, "POST", "v1/pieces/missing", Some(body)).await?;
        if status != 200 {
            return Err(refusal(status, &answer, "Workspace sync failed"));
        }
        lacking.extend(texts(answer.get("missing")));
    }
    Ok(lacking)
}

/// Brings the relay these pieces.
async fn send_pieces(
    relay: &relay::Relay,
    hashes: Vec<String>,
    held: &Pieces,
) -> Result<(), String> {
    let mut hashes = hashes.into_iter().peekable();
    while hashes.peek().is_some() {
        let mut body = String::from(r#"{"pieces":{"#);
        while body.len() < PIECES_AT_ONCE {
            let Some(hash) = hashes.next() else {
                break;
            };
            let piece = held.get(&hash).ok_or(PIECE_GONE)?;
            if !body.ends_with('{') {
                body.push(',');
            }
            body.push_str(&format!(r#""{hash}":"#));
            body.push_str(&pieces::json(piece));
        }
        body.push_str("}}");
        let body = Some(body.into_bytes());
        let (status, answer) = ask(relay, "POST", "v1/pieces/keep", body).await?;
        if status != 200 {
            return Err(refusal(status, &answer, "Workspace sync failed"));
        }
    }
    Ok(())
}

/// Has a chat read again that the relay had lost a part of, once it has the piece that was gone.
async fn found_again(relay: &relay::Relay, poller: &mut Poller) -> Result<(), String> {
    if !poller.knows.pieces {
        // An older relay gives its chats whole.
        poller.refused.retain(|_, refused| refused.lacks.is_none());
    }
    let lacks = |refused: &Refused| Some(refused.lacks.as_ref()?.piece.clone());
    let hashes: Vec<String> = poller.refused.values().filter_map(lacks).collect();
    if !hashes.is_empty() {
        let still = lacked(relay, &hashes).await?;
        let waits = |refused: &Refused| lacks(refused).is_none_or(|piece| still.contains(&piece));
        poller.refused.retain(|_, refused| waits(refused));
    }
    Ok(())
}

/// Which of the messages `brought` to a merge their chats hold as they are saved here, for the chats that
/// are no part of it.
async fn held_here(
    root: &Path,
    brought: &HashMap<String, Vec<String>>,
    merged: &[Value],
) -> Result<HashSet<String>, String> {
    let mut asked = brought.clone();
    asked.retain(|id, _| !merged.iter().any(|chat| chat["id"] == **id));
    if asked.is_empty() {
        return Ok(HashSet::new());
    }
    let root = root.to_owned();
    let held = crate::panics::spawn_blocking(move || {
        let mut held = HashSet::new();
        for (chat, messages) in asked {
            if let Some(chat) = WORKSPACE.find(&root, &chat).ok().flatten() {
                held.extend(messages.into_iter().filter(|id| letter::holds(&chat, id)));
            }
        }
        held
    });
    held.await.map_err(|_| UNREADABLE.into())
}

/// The copies of the chats a poll looks at.
#[derive(Default)]
struct Copies {
    /// As both sides last agreed on them.
    base: HashMap<String, Value>,
    /// As this computer has them, as text too, with the marks of their files.
    local: HashMap<String, Value>,
    texts: HashMap<String, Arc<String>>,
    marks: HashMap<String, Value>,
    /// As the relay sent them.
    fetched: HashMap<String, Value>,
    /// What they name, as far as it is here.
    work: Pieces,
    /// Whether the checkpoint lacks one, and whether the file of one is gone.
    lost: bool,
    gone: bool,
}

/// The merge of what a poll looks at, and what it sends, saves and keeps as its baseline.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
async fn publish(
    app: &App,
    sync: &Sync,
    poller: &mut Poller,
    relay: &relay::Relay,
    relayed: &Manifest,
    root: &Path,
    lists: Lists,
    changes: &Marks,
    host: &str,
    outcome: &mut Outcome,
    published: &mut bool,
) -> Result<(), String> {
    found_again(relay, poller).await?;
    let instance = relayed.instance.clone();
    let local_ids: Vec<String> = lists.here.chats.iter().map(|c| c.id.clone()).collect();
    let local_entries: HashMap<String, Entry> = lists
        .here
        .chats
        .iter()
        .map(|c| (c.id.clone(), c.clone()))
        .collect();
    let checkpoint_entries: HashMap<String, Entry> = lists
        .there
        .as_ref()
        .map(|there| {
            there
                .chats
                .iter()
                .map(|c| (c.id.clone(), c.clone()))
                .collect()
        })
        .unwrap_or_default();
    let baseline = poller.baseline.as_ref().ok_or(UNREADABLE)?;
    let (involved, mut fetch, meta_moved) =
        involved(relayed, baseline, &local_ids, changes.chats.as_ref());
    let settings_involved = meta_moved || changes.meta || changes.chats.is_none();
    if involved.is_empty() && !settings_involved {
        // A checkpoint skipped while things were moving catches up once they stop.
        let behind = baseline.written != baseline.revision;
        let baseline = poller.baseline.as_mut().ok_or(UNREADABLE)?;
        baseline.revision = Some(relayed.revision);
        baseline.manifest = true;
        poller.left = 0;
        poller.caught_up.clear();
        poller.forgets(None);
        *published = true;
        if behind || poller.unfiled {
            let link = poller.link.as_ref().ok_or(UNREADABLE)?;
            let (url, instance) = (link.url.clone(), link.instance.clone());
            write_checkpoint(
                app,
                poller.baseline.as_mut().unwrap(),
                &poller.sent,
                &url,
                &instance,
                true,
            )
            .await?;
            poller.unfiled = false;
        }
        return Ok(());
    }
    let local_meta = shared_meta(&lists.here.rest);
    let mut remote_meta = baseline.meta.clone();
    if meta_moved {
        let (status, body) = ask(relay, "GET", "v1/state/meta", None).await?;
        if status != 200 {
            return Err(refusal(status, &body, "Relay request failed"));
        }
        if body.get("instanceId").and_then(Value::as_str) != Some(instance.as_str()) {
            return Err(RELAY_REPLACED.into());
        }
        let meta = body.get("meta").cloned().unwrap_or(Value::Null);
        if let Some(problem) = schema::settings_problem(&meta) {
            return Err(format!(
                "The relay's settings cannot be read by this version of Agent Studio ({problem})."
            ));
        }
        remote_meta = meta;
    }
    // What was changed here comes first, then the newest; what moved again since these polls read
    // it comes last. The settings come before all of them where there is more than one answer.
    let here_changed = |id: &str| changes.chats.as_ref().is_some_and(|c| c.contains(id));
    let turn = |id: &str| {
        if here_changed(id) {
            0
        } else if poller.caught_up.contains(id) {
            2
        } else {
            1
        }
    };
    fetch.sort_by(|a, b| {
        turn(a)
            .cmp(&turn(b))
            .then_with(|| relayed.chats[b].cmp(&relayed.chats[a]))
    });
    // A copy that was not taken in waits until the relay holds another, or all of it.
    let refused_now: HashSet<String> = fetch
        .iter()
        .filter(|id| {
            let refused = poller.refused.get(*id).map(|refused| &refused.revision);
            refused == relayed.chats.get(*id)
        })
        .cloned()
        .collect();
    fetch.retain(|id| !refused_now.contains(id));
    let settings_first = meta_moved && poller.left == 0 && fetch.len() > ASKED_AT_ONCE;
    let asked: Vec<String> = if settings_first {
        Vec::new()
    } else {
        fetch.iter().take(ASKED_AT_ONCE).cloned().collect()
    };
    let mut left: HashSet<String> = fetch[asked.len()..].iter().cloned().collect();
    left.extend(refused_now.iter().cloned());
    let mut fetched: HashMap<String, Value> = HashMap::new();
    // Whether chats name their work and their pages here, as the relay keeps them.
    let names = poller.knows.pieces;
    if !asked.is_empty() {
        let mut body = serde_json::json!({ "ids": asked });
        if names {
            body["pieces"] = true.into();
        }
        let body = serde_json::to_vec(&body).map_err(|_| UNREADABLE)?;
        let (status, answer) = ask(relay, "POST", "v1/state/chats", Some(body)).await?;
        if status != 200 {
            return Err(refusal(status, &answer, "Relay request failed"));
        }
        if answer.get("instanceId").and_then(Value::as_str) != Some(instance.as_str()) {
            return Err(RELAY_REPLACED.into());
        }
        let Value::Object(mut answer) = answer else {
            return Err("Relay returned an invalid response".into());
        };
        let chats = match answer.remove("chats") {
            Some(Value::Array(chats)) => chats,
            _ => return Err("Relay returned an invalid response".into()),
        };
        let wanted: HashSet<&String> = asked.iter().collect();
        let mut sent_any = false;
        for chat in chats {
            let Some(id) = chat.get("id").and_then(Value::as_str).map(str::to_owned) else {
                continue;
            };
            if !wanted.contains(&id) {
                continue;
            }
            sent_any = true;
            // What it names is looked at once it is here.
            let itself = if names {
                Cow::Owned(pieces::checked(&chat, &|_| false, &Pieces::default()))
            } else {
                Cow::Borrowed(&chat)
            };
            if schema::conversation_problem(&itself).is_some() {
                // Not merged, saved or taken for deleted: it waits for a copy this version reads.
                if let Some(&revision) = relayed.chats.get(&id) {
                    let lacks = None;
                    poller
                        .refused
                        .insert(id.clone(), Refused { revision, lacks });
                }
                left.insert(id);
                continue;
            }
            poller.refused.remove(&id);
            fetched.insert(id, chat);
        }
        let rest: Vec<String> = answer
            .get("rest")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .filter(|id| wanted.contains(id) && !fetched.contains_key(id))
            .collect();
        if !rest.is_empty() && !sent_any {
            return Err(SENT_NONE.into());
        }
        left.extend(rest);
    }
    let baseline = poller.baseline.as_ref().ok_or(UNREADABLE)?;
    let base_held: HashSet<&String> = baseline.ids.iter().collect();
    let moved_there: HashSet<&String> = fetch.iter().chain(&refused_now).collect();
    // The conversations this poll looks at: what moved there that came, and up to so many more.
    let mut part: Vec<String> = Vec::new();
    let mut reading = 0;
    let mut sending = 0usize;
    let budget = poller.upload_budget();
    for id in &involved {
        if left.contains(id) {
            continue;
        }
        if moved_there.contains(id) {
            // One the relay names and did not send has nothing to be merged with. Taken for one this computer
            // deleted, it would go everywhere, and merged with the baseline's copy it would go over what others
            // wrote in it since. It was deleted meanwhile, as the next poll finds.
            if !fetched.contains_key(id) {
                if base_held.contains(id) {
                    left.insert(id.clone());
                }
                continue;
            }
        } else if sending > budget || reading >= READ_AT_ONCE {
            left.insert(id.clone());
            continue;
        } else {
            reading += 1;
            sending += local_entries
                .get(id)
                .map(|e| e.size() as usize)
                .unwrap_or(0);
        }
        part.push(id.clone());
    }
    // Each side's copy of them, read from the files and the checkpoint, and what they name.
    let Copies {
        base: base_chats,
        local: local_chats,
        texts: local_texts,
        marks,
        mut work,
        mut fetched,
        lost,
        gone,
    } = {
        let app = app.clone();
        let root = root.to_owned();
        let part = part.clone();
        let unwritten: HashMap<String, Option<Arc<String>>> = part
            .iter()
            .filter_map(|id| {
                let unwritten = baseline.unwritten.get(id)?;
                Some((id.clone(), unwritten.text.clone()))
            })
            .collect();
        let held: HashSet<String> = base_held.iter().map(|id| (*id).clone()).collect();
        crate::panics::spawn_blocking(move || -> Result<_, String> {
            let mut copies = Copies::default();
            for id in &part {
                let there = fetched.get(id);
                let mut own = None;
                if let Some(entry) = local_entries.get(id) {
                    let Some((text, mark)) = saved_text(&app, &root, entry)? else {
                        copies.gone = true;
                        continue;
                    };
                    own = Some(parse(&text)?);
                    copies.marks.insert(id.clone(), mark);
                    copies.texts.insert(id.clone(), Arc::new(text));
                }
                if held.contains(id) {
                    let text = match unwritten.get(id) {
                        Some(text) => text.clone(),
                        None => checkpoint_entries
                            .get(id)
                            .and_then(|entry| CHECKPOINT.text(&root, entry).ok())
                            .map(Arc::new),
                    };
                    let copy = text.map(|text| parse(&text)).transpose()?;
                    copies.lost |= copy.is_none() && !matches!(unwritten.get(id), Some(None));
                    let copy = match copy {
                        Some(copy) if names => Some(pieces::cut(copy, &[there], &mut copies.work)),
                        // The relay is an older one again, which knows nothing of what this names.
                        Some(copy) if !pieces::names(&copy).is_empty() => {
                            Some(pieces::whole_by(&copy, &[own.as_ref(), there]))
                        }
                        copy => copy,
                    };
                    copies.base.extend(copy.map(|copy| (id.clone(), copy)));
                }
                if let Some(mut chat) = own {
                    if names {
                        let as_held = [copies.base.get(id), there];
                        chat = pieces::cut(chat, &as_held, &mut copies.work);
                        let text = serde_json::to_string(&chat).map_err(|_| UNREADABLE)?;
                        copies.texts.insert(id.clone(), Arc::new(text));
                    }
                    copies.local.insert(id.clone(), chat);
                }
            }
            copies.fetched = fetched;
            Ok(copies)
        })
        .await
        .map_err(|_| UNREADABLE)??
    };
    if gone {
        let app = app.clone();
        let agreed = baseline.agreed_saves();
        let mended = crate::panics::spawn_blocking(move || {
            crate::with_workspace(&app, |root, held| {
                crate::workspace_file::mend(root, held, Some(&agreed))
            })
        });
        let mended = mended.await.map_err(|_| UNREADABLE)??;
        return Err(if mended { FILE_GONE } else { UNREADABLE }.into());
    }
    // A baseline the checkpoint no longer completes is given up: merged without it, a conversation
    // both sides hold would pass for one each of them added.
    if lost {
        let link = poller.link.take();
        if let Some(link) = link {
            *poller = Poller::default();
            poller.link = Some(link);
            poller.baseline = Some(Baseline::empty());
            poller.first_look = true;
        }
        sync.restore(Marks {
            chats: None,
            meta: true,
        });
        return Err("The sync checkpoint is being rebuilt.".into());
    }
    // What the relay's copies name and this computer does not have, of what it takes to merge and save them.
    // One poll takes so much of it in, the newest first, and leaves the other chats for the next.
    let mut came: HashSet<String> = HashSet::new();
    if names {
        let lacks = |id: &String, fetched: &HashMap<String, Value>, work: &Pieces| {
            let (base, own) = (base_chats.get(id), local_chats.get(id));
            let held = relayed.chats.contains_key(id);
            let there = fetched.get(id).or(base.filter(|_| held));
            // Of one that is there as it was a merge takes this computer's copy. Deleted here it goes, whatever
            // it held, and no page of it is looked into.
            let moved = there.is_some_and(|there| !same_opt(base, Some(there)));
            let there = there.filter(|_| own.is_some() || moved);
            there.map_or(Vec::new(), |there| pieces::lacking(own, there, work, moved))
        };
        let mut coming = 0;
        let mut later: HashSet<String> = HashSet::new();
        let first = asked.iter().filter(|id| part.contains(id));
        let others = part.iter().filter(|id| !fetched.contains_key(*id));
        for id in first.chain(others) {
            let mut wanted = lacks(id, &fetched, &work);
            // What another chat of this poll needs as well comes once.
            wanted.retain(|(hash, _)| !came.contains(hash));
            let bytes: usize = wanted.iter().map(|(_, bytes)| bytes).sum();
            if bytes > 0 && coming > 0 && coming + bytes > budget {
                later.insert(id.clone());
                continue;
            }
            coming += bytes;
            came.extend(wanted.into_iter().map(|(hash, _)| hash));
        }
        read_pieces(relay, came.iter().cloned().collect(), &mut work).await?;
        for id in &part {
            let Some(chat) = fetched.get(id).filter(|_| !later.contains(id)) else {
                continue;
            };
            let checked = pieces::checked(chat, &|hash| came.contains(hash), &work);
            let lacks = lacks(id, &fetched, &work).into_iter().next();
            if lacks.is_none() && schema::conversation_problem(&checked).is_none() {
                continue;
            }
            if let Some(&revision) = relayed.chats.get(id) {
                let title = text(chat, "title").unwrap_or_default();
                let lacks = lacks.map(|(piece, _)| Lacks {
                    title: title.to_owned(),
                    piece,
                });
                poller
                    .refused
                    .insert(id.clone(), Refused { revision, lacks });
            }
            later.insert(id.clone());
        }
        part.retain(|id| !later.contains(id));
        fetched.retain(|id, _| !later.contains(id));
        left.extend(later);
    }
    let remote_chat = |id: &str| -> Option<&Value> {
        fetched.get(id).or_else(|| {
            relayed
                .chats
                .contains_key(id)
                .then(|| base_chats.get(id))
                .flatten()
        })
    };
    let fleet = local_meta.get("fleet").cloned().unwrap_or(Value::Null);
    let dead =
        |conversation: &Value, message: &Value| dead_run(app, &fleet, host, conversation, message);
    let records = app.try_state::<crate::reply_record::Records>();
    let own = |chat: &str, run: &str| {
        let records = records.as_ref();
        records.is_some_and(|records| records.recorded(chat, run))
    };
    let options = chats::Options {
        dead_run: Some(&dead),
        own_run: Some(&own),
        ..chats::Options::default()
    };
    let copies = |id: &str| [base_chats.get(id), local_chats.get(id), remote_chat(id)];
    let opened: Vec<[Option<Value>; 3]> = part
        .iter()
        .filter(|_| names)
        .map(|id| pieces::opened(copies(id), &work))
        .collect();
    let list = |copy: usize| -> Vec<&Value> {
        let all = part.iter().enumerate();
        all.filter_map(|(at, id)| match opened.get(at) {
            Some(opened) => opened[copy].as_ref(),
            None => copies(id)[copy],
        })
        .collect()
    };
    let base_meta = poller.baseline.as_ref().unwrap().meta.clone();
    let merged = chats::merge(&list(0), &list(1), &list(2), &options);
    let mut merged_meta = settings::merge(&base_meta, &local_meta, &remote_meta)?;
    let brought = queue::brought(&base_meta, &merged_meta);
    let held = held_here(root, &brought, &merged).await?;
    let sent = queue::sent_before(&brought, &merged, |_, message| held.contains(message));
    if let Some(rest) = queue::without(&merged_meta, &sent) {
        merged_meta = rest;
    }
    let merged_meta = Value::Object(merged_meta);
    // What to send the relay, and what to save here.
    let mut result: Vec<(String, Value)> = Vec::new();
    for mut chat in merged {
        if let Some(id) = chat.get("id").and_then(Value::as_str).map(str::to_owned) {
            if names {
                let as_held = [remote_chat(&id), local_chats.get(&id)];
                chat = pieces::cut(chat, &as_held, &mut work);
            }
            result.push((id, chat));
        }
    }
    let result_ids: HashSet<String> = result.iter().map(|(id, _)| id.clone()).collect();
    let mut invalid: Vec<String> = Vec::new();
    let mut send: Vec<(String, Arc<String>)> = Vec::new();
    let mut apply: Vec<(String, Value)> = Vec::new();
    for (id, chat) in &result {
        // A relay that does not keep when its settings were chosen is not told that alone: it would come
        // back without it as often as the reply goes on.
        let alike = if poller.knows.choices {
            same
        } else {
            chats::same_but_when_chosen
        };
        let to_send = !remote_chat(id).is_some_and(|remote| alike(remote, chat));
        let to_apply = !local_chats.get(id).is_some_and(|local| same(local, chat));
        if !to_send && !to_apply {
            continue;
        }
        let to_check = if names {
            let known = base_chats.get(id).map(pieces::names).unwrap_or_default();
            let new = |hash: &str| !known.contains_key(hash) && !came.contains(hash);
            Cow::Owned(pieces::checked(chat, &new, &work))
        } else {
            Cow::Borrowed(chat)
        };
        if let Some(problem) = schema::conversation_problem(&to_check) {
            invalid.push(format!("{id}: {problem}"));
            continue;
        }
        if to_send {
            // The saved text goes as it is where the merge kept this computer's copy.
            let text = match (local_chats.get(id), local_texts.get(id)) {
                (Some(local), Some(text)) if same(local, chat) => text.clone(),
                _ => Arc::new(serde_json::to_string(chat).map_err(|_| UNREADABLE)?),
            };
            send.push((id.clone(), text));
        }
        if to_apply {
            // This computer's files hold chats whole.
            let whole = if names {
                pieces::whole(chat, &work).map_err(|_| PIECE_GONE)?
            } else {
                chat.clone()
            };
            apply.push((id.clone(), whole));
        }
    }
    let remove: Vec<String> = part
        .iter()
        .filter(|id| relayed.chats.contains_key(*id) && !result_ids.contains(*id))
        .cloned()
        .collect();
    let forget: Vec<String> = part
        .iter()
        .filter(|id| local_chats.contains_key(*id) && !result_ids.contains(*id))
        .cloned()
        .collect();
    let send_meta = (!settings::same_meta(&remote_meta, &merged_meta)).then(|| merged_meta.clone());
    let apply_meta = (!settings::same_meta(&local_meta, &merged_meta)).then(|| merged_meta.clone());
    if let Some(meta) = send_meta.as_ref().or(apply_meta.as_ref()) {
        if let Some(problem) = schema::settings_problem(meta) {
            return Err(format!("The merged settings are not valid ({problem})."));
        }
    }
    // Conversations naming images the relay lacks wait, and the relay keeps its last copy.
    let mut held: HashSet<String> = HashSet::new();
    {
        let named: Vec<(String, Vec<String>)> = send
            .iter()
            .map(|(id, _)| {
                let chat = result
                    .iter()
                    .find(|(r, _)| r == id)
                    .map(|(_, c)| c)
                    .unwrap();
                (id.clone(), image_hashes(chat))
            })
            .filter(|(_, hashes)| !hashes.is_empty())
            .collect();
        if !named.is_empty() {
            let lacking: Option<HashSet<String>> = if poller.knows.images {
                let wanted: Vec<String> = named.iter().flat_map(|(_, h)| h.clone()).collect();
                Some(
                    crate::chat_images::upload(app, wanted)
                        .await?
                        .into_iter()
                        .collect(),
                )
            } else {
                None
            };
            for (id, hashes) in named {
                if lacking
                    .as_ref()
                    .is_none_or(|lacking| hashes.iter().any(|h| lacking.contains(h)))
                {
                    held.insert(id);
                }
            }
        }
    }
    send.retain(|(id, _)| !held.contains(id));
    // Why an upload failed. What came from the relay is saved here and recorded all the same, as is what
    // it took before: the next poll would take that for changed here since, queue again a message that was
    // sent meanwhile, and take the choice they made for another device's.
    let mut failed: Option<String> = None;
    // The pieces that the chats to send name and the relay lacks, each with its bytes, by the first chat that
    // names it: two of them can share one, as a fork does with what it came from.
    let mut brings: HashMap<&String, Vec<(&str, usize)>> = HashMap::new();
    if names {
        let goes: HashSet<&String> = send.iter().map(|(id, _)| id).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        for (id, chat) in result.iter().filter(|(id, _)| goes.contains(id)) {
            let known = remote_chat(id).map(pieces::names).unwrap_or_default();
            let new = pieces::names(chat).into_iter();
            let new = new.filter(|(hash, _)| !known.contains_key(hash) && seen.insert(hash));
            brings.insert(id, new.collect());
        }
        let all: Vec<String> = seen.into_iter().map(str::to_owned).collect();
        match lacked(relay, &all).await {
            Ok(lacks) => brings
                .values_mut()
                .for_each(|new| new.retain(|(hash, _)| lacks.contains(*hash))),
            Err(error) => failed = Some(error),
        }
    }
    let size = |id: &String, text: &str| -> usize {
        let brought = brings.get(id).into_iter().flatten();
        text.len() + brought.map(|(_, bytes)| bytes).sum::<usize>()
    };
    // Uploads in turns of about the budget, a larger conversation in one of its own, and removals a
    // thousand at a time.
    let mut batches: Vec<Vec<(String, Arc<String>)>> = Vec::new();
    let mut full = 0;
    for item in send.iter().cloned() {
        let bytes = size(&item.0, &item.1);
        if batches.last().is_some_and(|b| !b.is_empty()) && full + bytes > budget {
            batches.push(Vec::new());
            full = 0;
        }
        if batches.is_empty() {
            batches.push(Vec::new());
        }
        full += bytes;
        batches.last_mut().unwrap().push(item);
    }
    let removals: Vec<&[String]> = remove.chunks(1000).collect();
    let rounds = batches
        .len()
        .max(removals.len())
        .max(usize::from(send_meta.is_some()));
    // Nothing goes to a relay that did not say what it lacks.
    let rounds = if failed.is_none() { rounds } else { 0 };
    // The relay's revisions of what this poll read, with those of what the relay took from it since.
    // Once it refused any of that, its newest too, which name what other devices wrote meanwhile.
    let mut seen = relayed.clone();
    let mut newest: Option<Manifest> = None;
    let mut accepted: HashSet<String> = HashSet::new();
    let mut meta_sent = false;
    let mut refusals = 0;
    // Where it may have come all the same, its name and what it carried as merged.
    let mut unheard: Option<(String, Own)> = None;
    let mut went: Option<String> = None;
    // A chat that changed here otherwise than by its replies, as this computer has it.
    let own_text = |id: &str| {
        let local = local_chats.get(id)?;
        let changed = !chats::only_replies_moved(base_chats.get(id), local);
        local_texts.get(id).filter(|_| changed)
    };
    let link = poller.link.as_ref().ok_or(UNREADABLE)?;
    let (url, instance) = (link.url.clone(), link.instance.clone());
    'rounds: for round in 0..rounds {
        let meta = send_meta.as_ref().filter(|_| round == 0);
        let mut upsert: Vec<&(String, Arc<String>)> =
            batches.get(round).into_iter().flatten().collect();
        let mut gone: Vec<&String> = removals.get(round).copied().into_iter().flatten().collect();
        // What the chats name goes before they do, and what the relay then says it lacks.
        let mut pieces: Vec<String> = upsert
            .iter()
            .filter_map(|(id, _)| brings.get(id))
            .flatten()
            .map(|(hash, _)| (*hash).to_owned())
            .collect();
        let mut lacked = false;
        let began = Instant::now();
        loop {
            // What moved there since this poll read it waits for the next one, in every upload.
            if let Some(newest) = &newest {
                let stays = |id: &String| newest.chats.get(id) == seen.chats.get(id);
                upsert.retain(|(id, _)| stays(id));
                gone.retain(|id| stays(id));
            }
            if meta.is_none() && upsert.is_empty() && gone.is_empty() {
                break;
            }
            if !pieces.is_empty() {
                if let Err(error) = send_pieces(relay, std::mem::take(&mut pieces), &work).await {
                    failed = Some(error);
                    break 'rounds;
                }
            }
            let revision = newest.as_ref().unwrap_or(&seen).revision;
            let texts = upsert.iter();
            let texts = texts.filter_map(|(id, _)| Some((id.clone(), own_text(id)?.clone())));
            let own = Own {
                meta: meta.map(|_| local_meta.clone()),
                chats: texts.collect(),
                removed: gone.iter().map(|id| (*id).clone()).collect(),
            };
            let name = (!own.is_empty()).then(|| poller.sends(own));
            went = name.clone().or(went);
            // It is written down before it goes. One that the disk refuses goes all the same: a full one
            // would keep every message here.
            let baseline = poller.baseline.as_mut().ok_or(UNREADABLE)?;
            if poller.unfiled {
                let write = write_checkpoint(app, baseline, &poller.sent, &url, &instance, false);
                poller.unfiled = write.await.is_err();
            }
            let mut body = format!(r#"{{"revision":{revision}"#);
            if let Some(name) = &name {
                body.push_str(&format!(r#","upload":"{name}""#));
            }
            if names {
                body.push_str(r#","pieces":true"#);
            }
            if let Some(meta) = meta {
                body.push_str(r#","meta":"#);
                body.push_str(&serde_json::to_string(meta).map_err(|_| UNREADABLE)?);
            }
            if !upsert.is_empty() {
                body.push_str(r#","upsert":"#);
                body.push_str(&joined(
                    &upsert.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(),
                ));
            }
            if !gone.is_empty() {
                body.push_str(r#","remove":"#);
                body.push_str(&serde_json::to_string(&gone).map_err(|_| UNREADABLE)?);
            }
            body.push('}');
            let started = Instant::now();
            let answer = match upload(relay, body, &instance).await {
                Ok(answer) => answer,
                Err(failure) if failure.error == RELAY_REPLACED => return Err(failure.error),
                Err(failure) => {
                    failed = Some(failure.error);
                    if !failure.unheard {
                        poller.heard(name.as_ref(), false);
                        break 'rounds;
                    }
                    // With the copies that this merge made, which this computer has yet to save.
                    let told = |id: &str| own_text(id).is_some() || !local_chats.contains_key(id);
                    let chats = upsert.into_iter().filter(|(id, _)| told(id));
                    let merged = Own {
                        meta: meta.cloned(),
                        chats: chats.cloned().collect(),
                        removed: gone.into_iter().cloned().collect(),
                    };
                    unheard = name.map(|name| (name, merged));
                    break 'rounds;
                }
            };
            poller.heard(name.as_ref(), matches!(answer, Answer::Took(_)));
            let answered = match answer {
                Answer::Took(answered) => answered,
                // Another device wrote first: what this poll read stands, and what it sends goes
                // again. With settings it all waits for the next poll: they belong with the chats
                // that changed with them, of which more may have moved or changed since.
                Answer::Moved(found) => {
                    refusals += 1;
                    let slow = started.elapsed() >= RESEND_WITHIN;
                    let again = meta.is_none() && !slow && refusals <= RESENDS;
                    let Some(found) = found.filter(|_| again) else {
                        break 'rounds;
                    };
                    newest = Some(found);
                    continue;
                }
                // It cut its copy otherwise, as one that it had from before pieces, or lost some.
                Answer::Lacks(hashes) => {
                    if std::mem::replace(&mut lacked, true) {
                        failed = Some(PIECE_GONE.into());
                        break 'rounds;
                    }
                    pieces = hashes;
                    continue;
                }
            };
            // When each conversation's next turn comes: its share of this upload's time is by size.
            let ended = Instant::now();
            let took = ended.duration_since(began);
            let sent: usize = upsert.iter().map(|(id, text)| size(id, text)).sum();
            for (id, text) in &upsert {
                let bytes = size(id, text) as f64;
                let share = took.as_secs_f64() * bytes / sent.max(1) as f64;
                let next = Duration::from_secs_f64(PUBLISH_SHARE * share)
                    .max(Duration::from_secs_f64(bytes / PUBLISH_RATE).saturating_sub(took));
                poller.turns.insert(
                    id.clone(),
                    (ended + next).checked_sub(TURN_SLACK).unwrap_or(ended),
                );
                accepted.insert(id.clone());
            }
            for id in &gone {
                poller.turns.remove(*id);
                accepted.insert((*id).clone());
            }
            meta_sent |= meta.is_some();
            if newest.is_none() {
                // Nobody else wrote since this poll read.
                seen = answered;
                break;
            }
            for (id, _) in &upsert {
                if let Some(revision) = answered.chats.get(id) {
                    seen.chats.insert(id.clone(), *revision);
                }
            }
            for id in &gone {
                seen.chats.remove(*id);
            }
            newest = Some(answered);
            break;
        }
    }
    // What other devices wrote meanwhile is yet to be read, and the baseline does not name it.
    let behind = newest.as_ref().is_some_and(|newest| {
        seen.meta_revision != newest.meta_revision || seen.chats != newest.chats
    });
    let revision = newest.as_ref().unwrap_or(&seen).revision;
    *published = true;
    let held_chats: Vec<&Value> = result
        .iter()
        .filter(|(id, _)| held.contains(id))
        .map(|(_, chat)| chat)
        .collect();
    poller.held = held.clone();
    let mut notices = Vec::new();
    if !held_chats.is_empty() {
        let names = titles(held_chats.iter().filter_map(|chat| text(chat, "title")));
        notices.push(if poller.knows.images {
            format!(
                "{names} {} the relay does not have yet. {} once the computer that attached them is connected.",
                if held_chats.len() == 1 { "names images" } else { "name images" },
                if held_chats.len() == 1 { "It syncs" } else { "They sync" }
            )
        } else {
            format!(
                "{names} {} on this device. {}",
                if held_chats.len() == 1 { "stays" } else { "stay" },
                relay::OLD_RELAY
            )
        });
    }
    // Those that are not taken in, as long as that lasts.
    let waits = poller.refused.iter();
    let waits = waits.filter(|(id, refused)| relayed.chats.get(*id) == Some(&refused.revision));
    let (lacking, unreadable): (Vec<_>, Vec<_>) = waits
        .map(|(_, refused)| refused.lacks.as_ref())
        .partition(Option::is_some);
    if !unreadable.is_empty() || !invalid.is_empty() {
        let count = unreadable.len() + invalid.len();
        notices.push(format!(
            "{count} {} not synced: {} a newer version of Agent Studio.",
            if count == 1 { "chat is" } else { "chats are" },
            if count == 1 { "it needs" } else { "they need" }
        ));
    }
    if !lacking.is_empty() {
        let mut lost: Vec<&str> = lacking
            .iter()
            .flatten()
            .map(|lacks| &*lacks.title)
            .collect();
        lost.sort_unstable();
        let it = if lost.len() == 1 { "it" } else { "them" };
        notices.push(format!(
            "The relay has lost a part of {}, which waits for a computer that has all of {it} to change {it}.",
            titles(lost.into_iter()),
        ));
    }
    outcome.notice = notices.join(" ");
    // What the relay did not take is tried again on the next poll.
    let invalid_ids: HashSet<String> = invalid
        .iter()
        .filter_map(|p| p.split(':').next().map(str::to_owned))
        .collect();
    let mut unsent: HashSet<String> = held.clone();
    unsent.extend(invalid_ids.iter().cloned());
    unsent.extend(
        send.iter()
            .map(|(id, _)| id.clone())
            .filter(|id| !accepted.contains(id)),
    );
    let unremoved: Vec<String> = remove
        .iter()
        .filter(|id| !accepted.contains(*id))
        .cloned()
        .collect();
    let meta_unsent = send_meta.is_some() && !meta_sent;
    // What this poll did not look at still counts as changed here, where it did.
    let here: HashSet<&String> = local_ids.iter().collect();
    let waiting: Vec<String> = left
        .iter()
        .filter(|id| match &changes.chats {
            Some(chats) => chats.contains(*id),
            None => here.contains(id),
        })
        .cloned()
        .collect();
    if !unsent.is_empty() || !waiting.is_empty() || meta_unsent {
        let mut chats: HashSet<String> = unsent.iter().cloned().collect();
        chats.extend(waiting);
        sync.restore(Marks {
            chats: Some(chats),
            meta: meta_unsent,
        });
    }
    // Saved here: what the merge changed, merged again over a copy the window saved meanwhile.
    let apply: Vec<(String, Value)> = apply
        .into_iter()
        .filter(|(id, _)| !invalid_ids.contains(id))
        .collect();
    let mut read = Cow::Borrowed(&local_chats);
    if names {
        let changes = apply.iter().map(|(id, _)| id).chain(&forget);
        let whole = changes.filter_map(|id| Some((id.clone(), local_chats.get(id)?)));
        let whole = whole.map(|(id, chat)| Ok((id, pieces::whole(chat, &work)?)));
        read = Cow::Owned(
            whole
                .collect::<Result<_, String>>()
                .map_err(|_| PIECE_GONE)?,
        );
    }
    let saved = super::store::apply(
        app,
        sync,
        &read,
        apply.clone(),
        forget.clone(),
        apply_meta.clone(),
        &local_meta,
    )
    .await?;
    for id in &saved.again {
        sync.mark(id);
    }
    outcome.changed = saved.written.clone();
    outcome.removed = saved.removed.clone();
    outcome.meta = saved.meta;
    // The relay still holds its own copy of what it did not take.
    let mut next: HashMap<String, Value> = result.into_iter().collect();
    for id in unsent.iter().chain(&unremoved) {
        match remote_chat(id) {
            Some(remote) => {
                next.insert(id.clone(), remote.clone());
            }
            None => {
                next.remove(id);
            }
        }
    }
    let baseline = poller.baseline.as_mut().ok_or(UNREADABLE)?;
    // The baseline after this poll: what it did not look at in place, what it merged over that.
    let touched: HashSet<&String> = part.iter().collect();
    let mut ids: Vec<String> = Vec::with_capacity(baseline.ids.len());
    let mut placed: HashSet<String> = HashSet::new();
    for id in &baseline.ids {
        if !touched.contains(id) || next.contains_key(id) {
            ids.push(id.clone());
            placed.insert(id.clone());
        }
    }
    let mut added: Vec<&String> = next.keys().filter(|id| !placed.contains(*id)).collect();
    added.sort();
    for id in added {
        ids.push(id.clone());
    }
    let mut unwritten = baseline.unwritten.clone();
    for id in &part {
        let was = base_chats.get(id);
        let now_there = next.get(id);
        let differs = match (was, now_there) {
            (Some(was), Some(now)) => !same(was, now),
            (None, None) => false,
            _ => true,
        };
        if differs {
            let text = match now_there {
                Some(chat) => Some(match (local_chats.get(id), local_texts.get(id)) {
                    (Some(local), Some(text)) if same(local, chat) => text.clone(),
                    _ => Arc::new(serde_json::to_string(chat).map_err(|_| UNREADABLE)?),
                }),
                None => None,
            };
            let replies = now_there.is_some_and(|chat| chats::only_replies_moved(was, chat));
            let filed = baseline.filed(id).filter(|_| replies);
            unwritten.insert(id.clone(), Unwritten { text, filed });
        }
    }
    for (id, chat) in &next {
        if !touched.contains(id) {
            let text = serde_json::to_string(chat).map_err(|_| UNREADABLE)?;
            let text = Some(Arc::new(text));
            unwritten.insert(id.clone(), Unwritten { text, filed: None });
        }
    }
    // Which files here hold what both sides have now.
    let mut agreed = baseline.agreed.clone();
    for id in &part {
        let mark = if apply.iter().any(|(applied, _)| applied == id) {
            saved.marks.get(id).filter(|_| !unsent.contains(id))
        } else {
            let (here, both) = (local_chats.get(id), next.get(id));
            marks
                .get(id)
                .filter(|_| here.is_some() && same_opt(here, both))
        };
        match mark {
            Some(mark) => agreed.insert(id.clone(), mark.clone()),
            None => agreed.remove(id),
        };
    }
    // What is left is at the revision it was last read at, if it was.
    let mut revisions: HashMap<String, i64> = seen
        .chats
        .iter()
        .map(|(id, r)| (id.clone(), *r as i64))
        .collect();
    for id in &left {
        match baseline.chats.get(id) {
            Some(revision) => {
                revisions.insert(id.clone(), *revision);
            }
            None => {
                revisions.remove(id);
            }
        }
    }
    let complete = left.is_empty() && !behind;
    let mut next_baseline = Baseline {
        revision: complete.then_some(revision),
        chats: revisions,
        meta_revision: seen.meta_revision,
        manifest: complete,
        meta: if meta_unsent {
            remote_meta
        } else {
            merged_meta
        },
        ids,
        unwritten,
        agreed,
        names,
        older: std::mem::take(&mut baseline.older),
        written: baseline.written,
        written_at: baseline.written_at,
        saved: baseline.saved,
    };
    let due = next_baseline.unwritten.len() > READ_AT_ONCE
        || next_baseline
            .written_at
            .is_none_or(|at| at.elapsed() >= CHECKPOINT_INTERVAL);
    let behind =
        next_baseline.revision != next_baseline.written || !next_baseline.unwritten.is_empty();
    // A change other than replies moving on goes into the checkpoint now: after a restart, what
    // changed since it looks edited here, which doubled a chat that another device went on with.
    // Settings taken in may leave the baseline at no revision, as it was before them.
    let mut changed = next_baseline.unwritten.values();
    let structural = changed.any(|chat| chat.filed.is_none())
        || !settings::same_meta(&base_meta, &next_baseline.meta);
    // The baseline holds what the relay said it took, and this computer what came with it.
    poller.sent.retain(|sent| sent.taken != Some(true));
    poller.forgets(went.as_ref());
    if let Some((name, merged)) = unheard {
        let sent = poller.sent.iter_mut().find(|sent| sent.name == name);
        if let Some(sent) = sent {
            sent.own = merged;
            poller.unfiled = true;
        }
    }
    let mut kept = Ok(());
    if structural || due && behind || poller.unfiled {
        // What the relay took is taken, whatever the disk does. A later poll writes it again.
        let (sent, whole) = (&poller.sent, due && behind);
        kept = write_checkpoint(app, &mut next_baseline, sent, &url, &instance, whole).await;
        poller.unfiled &= kept.is_err();
    }
    poller.baseline = Some(next_baseline);
    poller.caught_up.extend(fetched.keys().cloned());
    poller.left = left.len();
    if left.is_empty() {
        poller.caught_up.clear();
    }
    failed.map_or(kept, Err)
}

/// Writes the checkpoint: the baseline's settings and revisions, the uploads it does not hold yet, and
/// its conversations, those that changed since it was last written anew. Unless it is written `whole`, the
/// ones of which only the replies moved on stay as the files hold them until a later write: each of their
/// texts is megabytes, and one of a dozen chats at work changes otherwise at any time.
async fn write_checkpoint(
    app: &App,
    baseline: &mut Baseline,
    sent: &[Sent],
    url: &str,
    instance: &str,
    whole: bool,
) -> Result<(), String> {
    // Files that hold nothing of the baseline yet hold none of them either.
    let whole = whole || !baseline.saved;
    let mut waiting = baseline.unwritten.clone();
    waiting.retain(|_, chat| !whole && chat.filed.is_some());
    let mut rest = Map::new();
    rest.insert("url".into(), url.into());
    rest.insert("instanceId".into(), instance.into());
    rest.insert("base".into(), baseline.meta.clone());
    if !sent.is_empty() {
        rest.insert("sent".into(), sent.iter().map(Sent::written).collect());
    }
    // Those that stay as the files hold them are not what this computer's files have.
    let agreed = baseline.agreed.iter();
    let agreed = agreed.filter(|(id, _)| !waiting.contains_key(*id));
    let agreed: Map<String, Value> = agreed
        .map(|(id, mark)| (id.clone(), mark.clone()))
        .collect();
    rest.insert("agreed".into(), agreed.into());
    if baseline.names && baseline.older.is_empty() {
        rest.insert("cut".into(), true.into());
    }
    let revision = baseline.revision.filter(|_| waiting.is_empty());
    if revision.is_some() || !baseline.unwritten.is_empty() || !baseline.ids.is_empty() {
        let revisions = baseline.chats.iter().filter_map(|(id, revision)| {
            let revision = waiting.get(id).map_or(Some(*revision), |chat| chat.filed)?;
            (revision >= 0).then(|| (id.clone(), Value::from(revision)))
        });
        let chats: Map<String, Value> = revisions.collect();
        // It is at revision 0 while any wait, as while a sync cut in parts has any left, so that the
        // next start reads on.
        rest.insert(
            "revisions".into(),
            serde_json::json!({"revision": revision.unwrap_or(0), "chats": chats, "metaRevision": baseline.meta_revision}),
        );
    }
    let ids = baseline.ids.clone();
    let written = baseline.unwritten.iter();
    let texts: HashMap<String, Arc<String>> = written
        .filter(|(id, _)| !waiting.contains_key(*id))
        .filter_map(|(id, chat)| chat.text.clone().map(|text| (id.clone(), text)))
        .collect();
    let app = app.clone();
    crate::panics::spawn_blocking(move || {
        crate::with_sync_state(&app, |root, held| {
            crate::sync_state::store_list(root, held, &rest, &ids, &texts)
        })
    })
    .await
    .map_err(|_| "Cannot save sync checkpoint")??;
    if waiting.is_empty() {
        baseline.written_at = Some(Instant::now());
    }
    baseline.unwritten = waiting;
    baseline.written = revision;
    baseline.saved = true;
    Ok(())
}
