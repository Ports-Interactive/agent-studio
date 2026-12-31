//! One poll of the relay (`syncIncremental` in src/lib/transport.ts, which the Viewer still runs):
//! what moved on either side since the baseline both last agreed on is read, merged, sent and
//! saved, a part at a time, as the relay's per-conversation revisions tell.
//!
//! - The baseline is the sync checkpoint (`sync-state.json` and `sync-chats/`), with the copies of
//!   what changed in it since it was last written held here until it is written again.
//! - This computer's copy of each chat is its saved file: what the window changed reaches the
//!   sync once the window saved it, and each change it asks for marks its chats (`Marks`).
//! - A chat the merge changed here is saved over the copy the merge read from, merged again with
//!   one the window saved meanwhile, and the window hears of it (`window.rs`).
//! - The relay refuses what a poll sends once any device wrote since the poll began, which reading a
//!   part of a sync leaves time for. What did not move there meanwhile is sent again at once: a
//!   computer that synced for the first time kept a reply that had ended on it until it held every
//!   chat (2026-12-28).
use super::{chats, json::same, schema, settings, Marks, Outcome, Sync, RELAY_REPLACED};
use crate::chat_files::{Entry, Found, Listed, CHECKPOINT, WORKSPACE};
use crate::{relay, App};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::time::{Duration, Instant};

/// How much one upload carries before the rest goes in the next, in bytes of JSON.
const UPLOAD_BUDGET: usize = 48_000_000;
/// How many conversations a poll asks the relay for; it answers with 32 MB of them or so.
const ASKED_AT_ONCE: usize = 100;
/// How many conversations the relay did not move a poll reads from the files to compare.
const READ_AT_ONCE: usize = 64;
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
const UNREADABLE: &str = "The saved workspace could not be read for the sync.";

/// The relay's revisions: of the workspace, the replicated settings and each conversation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Manifest {
    instance: String,
    revision: u64,
    meta_revision: u64,
    chats: HashMap<String, u64>,
}

impl Manifest {
    fn read(body: &Value) -> Option<Self> {
        let count = |value: &Value| value.as_u64();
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
    /// Those that changed since the checkpoint was written: each one's text, or `None` for one
    /// the baseline no longer holds.
    unwritten: HashMap<String, Option<Arc<String>>>,
    /// The revision the written checkpoint holds, and when it was written.
    written: Option<u64>,
    written_at: Option<Instant>,
    /// Whether the checkpoint's files, with `unwritten`, hold this baseline.
    saved: bool,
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
            written: None,
            written_at: None,
            saved: false,
        }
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

/// What a poll keeps between polls.
#[derive(Default)]
pub struct Poller {
    link: Option<Link>,
    baseline: Option<Baseline>,
    /// When each conversation's next upload may go, and when it last went.
    turns: HashMap<String, Instant>,
    /// Conversations that wait for images the relay lacks.
    held: HashSet<String>,
    /// The relay's copies this version cannot read, at the revision they were read at.
    refused: HashMap<String, u64>,
    /// Conversations polls read since the first one of a sync cut in parts.
    caught_up: HashSet<String>,
    left: usize,
    first_look: bool,
    revision_route: bool,
    /// Whether the relay keeps images in its image store.
    stores_images: bool,
    /// Whether it keeps when a chat's settings were chosen (sends/queue.rs).
    keeps_choices: bool,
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

/// A saved conversation's text, read again from a newer list when a save removed its file meanwhile.
fn saved_text(app: &App, root: &Path, entry: &Entry) -> Result<String, String> {
    match WORKSPACE.text(root, entry) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let (_, lists) = read_lists(app)?;
            let entry = lists
                .here
                .chats
                .iter()
                .find(|chat| chat.id == entry.id)
                .ok_or(UNREADABLE)?;
            WORKSPACE.text(root, entry).map_err(|_| UNREADABLE.into())
        }
        Err(_) => Err(UNREADABLE.into()),
    }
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

fn titles(app: &[&Value]) -> String {
    app.iter()
        .map(|c| format!("“{}”", c.get("title").and_then(Value::as_str).unwrap_or("")))
        .collect::<Vec<_>>()
        .join(", ")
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
    let result = run(app, sync, &mut poller, &relay, urgent, &mut outcome).await;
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
            poller.stores_images = knows(&body, "images");
            poller.keeps_choices = knows(&body, "choices");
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
                    poller.stores_images = knows(&body, "images");
                    poller.keeps_choices = knows(&body, "choices");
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
        taken.marks.chats = None;
    }
    let baseline = poller.baseline.as_ref().ok_or(UNREADABLE)?;
    // Where nothing names what changed here, as after a start of the app, the files tell: those
    // saved otherwise than the checkpoint holds them, and those whose baseline it does not hold yet.
    if taken.marks.chats.is_none() && !first && baseline.saved {
        if let Some(there) = &lists.there {
            let (here, there, root) = (lists.here.chats.clone(), there.chats.clone(), root.clone());
            let changed = crate::panics::spawn_blocking(move || {
                crate::workspace_file::unsynced(&root, &here, &there)
            })
            .await
            .map_err(|_| UNREADABLE)?;
            let mut chats: HashSet<String> = changed.into_iter().collect();
            chats.extend(baseline.unwritten.keys().cloned());
            taken.marks.chats = Some(chats);
        }
    }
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
    result
}

/// Whether the relay names something it knows in its revision answer.
fn knows(answer: &Value, name: &str) -> bool {
    answer.get(name).and_then(Value::as_u64) == Some(1)
}

/// Uploads a patch: the relay's revisions once it took it, or those that made it refuse, if it named
/// them.
async fn upload(
    relay: &relay::Relay,
    body: String,
    instance: &str,
) -> Result<Result<Manifest, Option<Manifest>>, String> {
    let (status, answer) = ask(relay, "POST", "v1/state/patch", Some(body.into_bytes())).await?;
    let told = Manifest::read(&answer);
    if told.as_ref().is_some_and(|told| told.instance != instance) {
        return Err(RELAY_REPLACED.into());
    }
    match status {
        200 => Ok(Ok(told.ok_or("Relay returned an invalid response")?)),
        409 => Ok(Err(told)),
        413 => Err(TOO_LARGE.into()),
        _ => Err(refusal(status, &answer, "Workspace sync failed")),
    }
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
        *published = true;
        if behind {
            let link = poller.link.as_ref().ok_or(UNREADABLE)?;
            let (url, instance) = (link.url.clone(), link.instance.clone());
            write_checkpoint(
                app,
                poller.baseline.as_mut().unwrap(),
                &url,
                &instance,
                true,
            )
            .await?;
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
    // A copy this version cannot read waits until the relay holds another.
    let refused_now: HashSet<String> = fetch
        .iter()
        .filter(|id| poller.refused.get(*id) == relayed.chats.get(*id))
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
    let mut unreadable: Vec<String> = Vec::new();
    if !asked.is_empty() {
        let body =
            serde_json::to_vec(&serde_json::json!({ "ids": asked })).map_err(|_| UNREADABLE)?;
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
            if let Some(problem) = schema::conversation_problem(&chat) {
                // Not merged, saved or taken for deleted: it waits for a copy this version reads.
                unreadable.push(format!("{id}: {problem}"));
                if let Some(revision) = relayed.chats.get(&id) {
                    poller.refused.insert(id.clone(), *revision);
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
            // One the relay names and did not send has nothing to be merged with: taken for one
            // this device deleted, it would go everywhere.
            if !fetched.contains_key(id) && !base_held.contains(id) {
                continue;
            }
        } else if sending > budget || reading >= READ_AT_ONCE {
            left.insert(id.clone());
            continue;
        } else {
            reading += 1;
            sending += local_entries.get(id).map(|e| e.bytes as usize).unwrap_or(0);
        }
        part.push(id.clone());
    }
    // Each side's copy of them, read from the files and the checkpoint.
    let (base_chats, local_chats, local_texts) = {
        let app = app.clone();
        let root = root.to_owned();
        let part = part.clone();
        let unwritten: HashMap<String, Option<Arc<String>>> = part
            .iter()
            .filter_map(|id| {
                baseline
                    .unwritten
                    .get(id)
                    .map(|text| (id.clone(), text.clone()))
            })
            .collect();
        let held: HashSet<String> = base_held.iter().map(|id| (*id).clone()).collect();
        crate::panics::spawn_blocking(move || -> Result<_, String> {
            let mut base = HashMap::new();
            let mut local = HashMap::new();
            let mut texts = HashMap::new();
            for id in &part {
                if held.contains(id) {
                    let text = match unwritten.get(id) {
                        Some(Some(text)) => Some(text.as_str().to_owned()),
                        Some(None) => None,
                        // One the checkpoint's files no longer hold gives the baseline up below.
                        None => checkpoint_entries
                            .get(id)
                            .and_then(|entry| CHECKPOINT.text(&root, entry).ok()),
                    };
                    if let Some(text) = text {
                        base.insert(id.clone(), parse(&text)?);
                    }
                }
                if let Some(entry) = local_entries.get(id) {
                    let text = saved_text(&app, &root, entry)?;
                    local.insert(id.clone(), parse(&text)?);
                    texts.insert(id.clone(), text);
                }
            }
            Ok((base, local, texts))
        })
        .await
        .map_err(|_| UNREADABLE)??
    };
    // A baseline the checkpoint no longer completes is given up: merged without it, a conversation
    // both sides hold would pass for one each of them added.
    if part.iter().any(|id| {
        base_held.contains(id)
            && !base_chats.contains_key(id)
            && !poller.baseline.as_ref().unwrap().unwritten.contains_key(id)
    }) {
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
    let base_list: Vec<&Value> = part.iter().filter_map(|id| base_chats.get(id)).collect();
    let local_list: Vec<&Value> = part.iter().filter_map(|id| local_chats.get(id)).collect();
    let remote_list: Vec<&Value> = part.iter().filter_map(|id| remote_chat(id)).collect();
    let base_meta = poller.baseline.as_ref().unwrap().meta.clone();
    let merged_meta = Value::Object(settings::merge(&base_meta, &local_meta, &remote_meta)?);
    let merged = chats::merge(&base_list, &local_list, &remote_list, &options);
    // What to send the relay, and what to save here.
    let mut result: Vec<(String, Value)> = Vec::new();
    for chat in merged {
        if let Some(id) = chat.get("id").and_then(Value::as_str).map(str::to_owned) {
            result.push((id, chat));
        }
    }
    let result_ids: HashSet<String> = result.iter().map(|(id, _)| id.clone()).collect();
    let mut invalid: Vec<String> = Vec::new();
    let mut send: Vec<(String, String)> = Vec::new();
    let mut apply: Vec<(String, Value)> = Vec::new();
    let keeps_choices = poller.keeps_choices;
    for (id, chat) in &result {
        // A relay that does not keep when its settings were chosen is not told that alone: it would come
        // back without it as often as the reply goes on.
        let alike = if keeps_choices {
            same
        } else {
            chats::same_but_when_chosen
        };
        let to_send = !remote_chat(id).is_some_and(|remote| alike(remote, chat));
        let to_apply = !local_chats.get(id).is_some_and(|local| same(local, chat));
        if !to_send && !to_apply {
            continue;
        }
        if let Some(problem) = schema::conversation_problem(chat) {
            invalid.push(format!("{id}: {problem}"));
            continue;
        }
        if to_send {
            // The saved text goes as it is where the merge kept this computer's copy.
            let text = match (local_chats.get(id), local_texts.get(id)) {
                (Some(local), Some(text)) if same(local, chat) => text.clone(),
                _ => serde_json::to_string(chat).map_err(|_| UNREADABLE)?,
            };
            send.push((id.clone(), text));
        }
        if to_apply {
            apply.push((id.clone(), chat.clone()));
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
            let lacking: Option<HashSet<String>> = if poller.stores_images {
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
    // Uploads in turns of about the budget, a larger conversation in one of its own, and removals a
    // thousand at a time.
    let mut batches: Vec<Vec<(String, String)>> = Vec::new();
    let mut size = 0;
    for item in send.iter().cloned() {
        if batches.last().is_some_and(|b| !b.is_empty()) && size + item.1.len() > budget {
            batches.push(Vec::new());
            size = 0;
        }
        if batches.is_empty() {
            batches.push(Vec::new());
        }
        size += item.1.len();
        batches.last_mut().unwrap().push(item);
    }
    let removals: Vec<&[String]> = remove.chunks(1000).collect();
    let rounds = batches
        .len()
        .max(removals.len())
        .max(usize::from(send_meta.is_some()));
    // The relay's revisions of what this poll read, with those of what the relay took from it since.
    // Once it refused any of that, its newest too, which name what other devices wrote meanwhile.
    let mut seen = relayed.clone();
    let mut newest: Option<Manifest> = None;
    let mut accepted: HashSet<String> = HashSet::new();
    let mut meta_sent = false;
    let mut refusals = 0;
    // Why an upload failed after the relay took others. Those are recorded all the same: the next poll
    // would take them for changed here since, queue again a message that was sent meanwhile, and take
    // the choice they made for another device's.
    let mut failed: Option<String> = None;
    'rounds: for round in 0..rounds {
        let meta = send_meta.as_ref().filter(|_| round == 0);
        let mut upsert: Vec<&(String, String)> = batches.get(round).into_iter().flatten().collect();
        let mut gone: Vec<&String> = removals.get(round).copied().into_iter().flatten().collect();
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
            let revision = newest.as_ref().unwrap_or(&seen).revision;
            let mut body = format!(r#"{{"revision":{revision}"#);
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
            let taken = match upload(relay, body, &instance).await {
                Ok(taken) => taken,
                Err(error) if accepted.is_empty() && !meta_sent || error == RELAY_REPLACED => {
                    return Err(error);
                }
                Err(error) => {
                    failed = Some(error);
                    break 'rounds;
                }
            };
            let Ok(answered) = taken else {
                // Another device wrote first: what this poll read stands, and what it sends goes
                // again. With settings it all waits for the next poll: they belong with the chats
                // that changed with them, of which more may have moved or changed since.
                refusals += 1;
                let slow = started.elapsed() >= RESEND_WITHIN;
                let again = meta.is_none() && !slow && refusals <= RESENDS;
                let found = taken.err().flatten().filter(|_| again);
                let Some(found) = found else {
                    break 'rounds;
                };
                newest = Some(found);
                continue;
            };
            // When each conversation's next turn comes: its share of this upload's time is by size.
            let ended = Instant::now();
            let took = ended.duration_since(started).as_secs_f64();
            let sent: usize = upsert.iter().map(|(_, t)| t.len()).sum();
            for (id, text) in &upsert {
                let share = took * text.len() as f64 / sent.max(1) as f64;
                let next = Duration::from_secs_f64(PUBLISH_SHARE * share).max(
                    Duration::from_secs_f64(text.len() as f64 / PUBLISH_RATE)
                        .saturating_sub(ended.duration_since(started)),
                );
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
        let names = titles(&held_chats);
        notices.push(if poller.stores_images {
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
    if !unreadable.is_empty() || !invalid.is_empty() {
        let count = unreadable.len() + invalid.len();
        notices.push(format!(
            "{count} {} not synced: {} a newer version of Agent Studio.",
            if count == 1 { "chat is" } else { "chats are" },
            if count == 1 { "it needs" } else { "they need" }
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
    let saved = super::store::apply(
        app,
        sync,
        &local_chats,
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
    // A change other than replies moving on goes into the checkpoint now: after a restart, what
    // was saved since it looks edited here.
    let structural = apply_meta.is_some()
        || apply
            .iter()
            .any(|(id, chat)| !chats::only_replies_moved(local_chats.get(id), chat));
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
        let now = next.get(id);
        let differs = match (was, now) {
            (Some(was), Some(now)) => !same(was, now),
            (None, None) => false,
            _ => true,
        };
        if differs {
            let text = match now {
                Some(chat) => Some(Arc::new(match (local_chats.get(id), local_texts.get(id)) {
                    (Some(local), Some(text)) if same(local, chat) => text.clone(),
                    _ => serde_json::to_string(chat).map_err(|_| UNREADABLE)?,
                })),
                None => None,
            };
            unwritten.insert(id.clone(), text);
        }
    }
    for (id, chat) in &next {
        if !touched.contains(id) {
            unwritten.insert(
                id.clone(),
                Some(Arc::new(
                    serde_json::to_string(chat).map_err(|_| UNREADABLE)?,
                )),
            );
        }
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
        written: baseline.written,
        written_at: baseline.written_at,
        saved: baseline.saved,
    };
    let due = structural
        || next_baseline.unwritten.len() > READ_AT_ONCE
        || next_baseline
            .written_at
            .is_none_or(|at| at.elapsed() >= CHECKPOINT_INTERVAL);
    // Settings taken in move neither of these where the baseline names no revision before nor after.
    let behind =
        next_baseline.revision != next_baseline.written || !next_baseline.unwritten.is_empty();
    let mut kept = Ok(());
    if structural || due && behind {
        let link = poller.link.as_ref().ok_or(UNREADABLE)?;
        let (url, instance) = (link.url.clone(), link.instance.clone());
        // What the relay took is taken, whatever the disk does. A later poll writes it again.
        kept = write_checkpoint(app, &mut next_baseline, &url, &instance, structural).await;
    }
    poller.baseline = Some(next_baseline);
    poller.caught_up.extend(fetched.keys().cloned());
    poller.left = left.len();
    if left.is_empty() {
        poller.caught_up.clear();
    }
    failed.map_or(kept, Err)
}

/// Writes the checkpoint: the baseline's settings and revisions, and its conversations, those
/// that changed since it was last written anew.
async fn write_checkpoint(
    app: &App,
    baseline: &mut Baseline,
    url: &str,
    instance: &str,
    _now: bool,
) -> Result<(), String> {
    let mut rest = Map::new();
    rest.insert("url".into(), url.into());
    rest.insert("instanceId".into(), instance.into());
    rest.insert("base".into(), baseline.meta.clone());
    if let Some(revision) = baseline.revision {
        let chats: Map<String, Value> = baseline
            .chats
            .iter()
            .filter(|(_, r)| **r >= 0)
            .map(|(id, r)| (id.clone(), Value::from(*r)))
            .collect();
        rest.insert(
            "revisions".into(),
            serde_json::json!({"revision": revision, "chats": chats, "metaRevision": baseline.meta_revision}),
        );
    } else if !baseline.unwritten.is_empty() || !baseline.ids.is_empty() {
        // A sync cut in parts is at revision 0 while any are left, so the next start reads on.
        let chats: Map<String, Value> = baseline
            .chats
            .iter()
            .filter(|(_, r)| **r >= 0)
            .map(|(id, r)| (id.clone(), Value::from(*r)))
            .collect();
        rest.insert(
            "revisions".into(),
            serde_json::json!({"revision": 0, "chats": chats, "metaRevision": baseline.meta_revision}),
        );
    }
    let ids = baseline.ids.clone();
    let texts: HashMap<String, Arc<String>> = baseline
        .unwritten
        .iter()
        .filter_map(|(id, text)| text.clone().map(|t| (id.clone(), t)))
        .collect();
    let app = app.clone();
    crate::panics::spawn_blocking(move || {
        crate::with_sync_state(&app, |root, held| {
            crate::sync_state::store_list(root, held, &rest, &ids, &texts)
        })
    })
    .await
    .map_err(|_| "Cannot save sync checkpoint")??;
    baseline.unwritten.clear();
    baseline.written = baseline.revision;
    baseline.written_at = Some(Instant::now());
    baseline.saved = true;
    Ok(())
}
