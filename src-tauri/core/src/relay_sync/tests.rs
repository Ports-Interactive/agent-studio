//! Two computers' apps syncing their chats through a relay with no window at all, as a server
//! will (docs/decisions/one-core.md): what one saves reaches the other, a reply going on
//! makes no conflict copy, edits on both sides keep both, and a deletion goes everywhere.
//!
//! The relay here answers the routes the sync uses as relay/server.ts does: revisions that move
//! with each upload, an upload refused when another came first, chats in the order asked for. So it
//! does those of the devices' presence and requests, for the tests of devices.rs. It keeps the work and the
//! pages of chats as pieces (relay/pieces.ts). `RELAY_BEFORE_PIECES=1` runs all of this with one that knows
//! of none, as an older relay.
use super::{json::list_of, *};
use crate::chat_files::{Found, CHECKPOINT, WORKSPACE};
use crate::{chats as changes, workspace_file};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod cut;
mod random;
mod unheard;

pub(crate) const TOKEN: &str = "a-pairing-key-of-at-least-32-characters";
/// The interface the tests change chats from, as the desktop window does.
const WINDOW: u64 = 1;

/// What another device writes meanwhile.
type Writes = Box<dyn FnOnce(&mut Held) + Send>;
/// What is done as each request comes, by its path, and again once it is answered, with its status.
type Acts = Arc<StdMutex<dyn FnMut(&mut Held, &str, Option<u16>) + Send>>;

#[derive(Default)]
pub(crate) struct Held {
    /// The last heartbeat of each device, and how many it sent.
    pub peers: BTreeMap<String, (Value, usize)>,
    /// The requests devices sent each other, by id.
    pub jobs: BTreeMap<String, Value>,
    /// How often each request was asked about and updated by the computer that does it.
    pub told: BTreeMap<String, (usize, usize)>,
    /// The relay answers nobody, as while the network is gone.
    pub down: bool,
    /// What stands before it answers in its place, as Caddy does while the relay starts again.
    pub away: bool,
    /// Its release takes no request anew that it does not know.
    pub older: bool,
    /// The computers whose network is gone: they get no answer, and count as offline.
    pub unheard: HashSet<String>,
    /// It takes a while to answer what changed.
    pub slow: bool,
    /// Heartbeats with readings of accounts are refused, as of an account it does not know yet.
    pub unknown_account: bool,
    /// Updates of requests it refuses with this status.
    pub refuses: Option<u16>,
    /// The workflow store, for relays that keep one.
    pub workflows: Option<Arc<crate::workflows::store::Store>>,
    revision: u64,
    meta_revision: u64,
    meta: Map<String, Value>,
    chats: BTreeMap<String, (u64, Value)>,
    /// Uploads refused because another came first, and those taken.
    refused: usize,
    patches: usize,
    /// Another device's upload lands just before the next one, and the chats and queued messages it
    /// brings.
    race: bool,
    overtakes: Vec<Value>,
    overtaking_queue: Option<Value>,
    /// How many chats an answer holds, as the relay's budget for one cuts it, and all without it.
    pub answers: Option<usize>,
    /// Another device writes while an answer with chats is on its way.
    busy: bool,
    /// The chat whose reply goes on there while an answer with chats is on its way.
    moving: Option<String>,
    /// Chats asked for never come, as where the network is gone meanwhile.
    pub broken: bool,
    /// A chat that every answer leaves for a later one.
    pub late: Option<&'static str>,
    /// It does not know when a chat's settings were chosen, and drops that, as an older one.
    drops_choices: bool,
    /// What another device writes just before a request of this path is answered.
    pub meanwhile: Option<(&'static str, Writes)>,
    acts: Option<Acts>,
    /// How many uploads it takes before one fails, and with which status, 500 where none is named.
    pub fails_after: Option<usize>,
    pub fails_with: Option<u16>,
    /// It takes the next upload, whose sender hears nothing of it: the connection ends without an answer.
    pub loses_answer: bool,
    unanswered: bool,
    /// The network holds back so many uploads, each until the next one comes or, with `keeps_back`, until
    /// it is told to bring it, and their senders hear nothing of them either.
    pub holds_back: Option<usize>,
    held_back: Option<(String, Value)>,
    pub keeps_back: bool,
    /// The sender of the next upload ends before it hears of it.
    pub ends_sender: bool,
    ends: bool,
    /// The uploads it took of each device that had a name, unless it is an older one.
    took: BTreeMap<String, Vec<Value>>,
    pub forgets_uploads: bool,
    /// It knows of no pieces, as an older one. Those it keeps, how many an answer has at most, how often it
    /// was asked for some, and the bytes of the uploads it was sent.
    before_pieces: bool,
    pieces: pieces::Pieces,
    pieces_at_once: Option<usize>,
    pieces_asked: usize,
    uploaded: usize,
    /// The chats asked for, sent and removed, and the manifests read.
    asked: Vec<String>,
    pub sent: Vec<String>,
    removed: Vec<String>,
    manifests: usize,
}

impl Held {
    /// Another device publishes a chat.
    pub fn publish(&mut self, chat: Value) {
        self.revision += 1;
        self.keep(chat);
    }
    /// Keeps a chat at the revision it has now, cut into pieces.
    fn keep(&mut self, mut chat: Value) {
        let id = chat["id"].as_str().unwrap().to_owned();
        if !self.before_pieces {
            let before = self.chats.get(&id).map(|(_, chat)| chat);
            chat = pieces::cut(chat, &[before], &mut self.pieces);
        }
        self.chats.insert(id, (self.revision, chat));
    }
    /// A chat it holds, whole.
    fn whole(&self, id: &str) -> Option<Value> {
        let (_, chat) = self.chats.get(id)?;
        Some(pieces::whole(chat, &self.pieces).expect("every piece it names"))
    }
    /// Another device deletes a chat.
    pub fn forget(&mut self, id: &str) {
        self.revision += 1;
        self.chats.remove(id);
    }
    /// Another device changes a setting.
    fn set(&mut self, field: &str, value: Value) {
        self.revision += 1;
        self.meta_revision = self.revision;
        self.meta.insert(field.into(), value);
    }
    /// Another device leaves these messages queued.
    pub fn queue(&mut self, messages: Value) {
        self.set("queuedMessages", messages);
    }
}

/// A relay with the routes the sync speaks.
pub(crate) struct Relay {
    pub url: String,
    pub held: Arc<StdMutex<Held>>,
    /// Told as the sender of an upload is to end (`Held::ends_sender`).
    ended: Arc<tokio::sync::Notify>,
}

impl Relay {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://127.0.0.1:{}/",
            listener.local_addr().unwrap().port()
        );
        let held = Arc::new(StdMutex::new(Held {
            before_pieces: std::env::var_os("RELAY_BEFORE_PIECES").is_some(),
            meta: json!({"fleet": {"computers": [], "environments": [], "accounts": [], "connections": []}})
                .as_object()
                .unwrap()
                .clone(),
            ..Held::default()
        }));
        let state = held.clone();
        let ended = Arc::new(tokio::sync::Notify::new());
        let ends = ended.clone();
        tokio::spawn(async move {
            loop {
                let mut stream = match listener.accept().await {
                    Ok((stream, _)) => stream,
                    Err(error) => {
                        eprintln!("The stand-in relay could not take a connection: {error}");
                        continue;
                    }
                };
                let (state, ends) = (state.clone(), ends.clone());
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let mut buffer = [0u8; 65536];
                    // It stays for what follows, as the real relay's does. With one for each request a test
                    // of many syncs opened thousands, and on a busy computer one took over 15 seconds.
                    loop {
                        bytes.clear();
                        // The head, then as much body as it names.
                        let (head, length) = loop {
                            let read = stream.read(&mut buffer).await.unwrap_or(0);
                            if read == 0 {
                                return;
                            }
                            bytes.extend_from_slice(&buffer[..read]);
                            if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                                let head = String::from_utf8_lossy(&bytes[..end]).to_string();
                                let length = head
                                    .lines()
                                    .find_map(|line| {
                                        let (name, value) = line.split_once(':')?;
                                        name.eq_ignore_ascii_case("content-length")
                                            .then(|| value.trim().parse::<usize>().ok())?
                                    })
                                    .unwrap_or(0);
                                bytes.drain(..end + 4);
                                break (head, length);
                            }
                        };
                        while bytes.len() < length {
                            let read = stream.read(&mut buffer).await.unwrap_or(0);
                            if read == 0 {
                                break;
                            }
                            bytes.extend_from_slice(&buffer[..read]);
                        }
                        let mut words = head.split_whitespace();
                        let (method, path) =
                            (words.next().unwrap_or(""), words.next().unwrap_or(""));
                        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                        if state.lock().unwrap().down {
                            return;
                        }
                        if state.lock().unwrap().away {
                            let nobody = b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                            let _ = stream.write_all(nobody).await;
                            let _ = stream.shutdown().await;
                            return;
                        }
                        if ["/v1/state/patch", "/v1/pieces/keep"].contains(&path) {
                            state.lock().unwrap().uploaded += bytes.len();
                        }
                        while path == "/v1/state/revision" && state.lock().unwrap().slow {
                            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                        }
                        let actor = head
                            .lines()
                            .find_map(|line| line.strip_prefix("x-environment-id: "))
                            .unwrap_or_default();
                        if state.lock().unwrap().unheard.contains(actor) {
                            return;
                        }
                        let routed = workflows(&state, method, path, &body)
                            .or_else(|| devices(&state, actor, method, path, &body));
                        let (status, answer) = match routed {
                            Some(answer) => answer,
                            None => acted_upon(&state, actor, method, path, body),
                        };
                        let (ended, unanswered) = {
                            let mut held = state.lock().unwrap();
                            let held = &mut *held;
                            (
                                std::mem::take(&mut held.ends),
                                std::mem::take(&mut held.unanswered),
                            )
                        };
                        if ended {
                            ends.notify_one();
                            return std::future::pending().await;
                        }
                        if unanswered {
                            return;
                        }
                        let text = answer.to_string();
                        let response = format!(
                        "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{text}",
                        text.len()
                    );
                        if stream.write_all(response.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        Self { url, held, ended }
    }
    /// What the network held back comes now.
    fn brings_what_was_held_back(&self) {
        let mut held = self.held.lock().unwrap();
        let (sender, late) = held.held_back.take().expect("an upload held back");
        answer(&mut held, &sender, "POST", "/v1/state/patch", late);
    }
    /// Runs a poll, unless its app ends in the middle of it.
    async fn polled(&self, app: &App, urgent: bool) -> Option<Result<Outcome, String>> {
        tokio::select! {
            polled = poll(app, urgent) => Some(polled),
            () = self.ended.notified() => None,
        }
    }
    pub fn chat(&self, id: &str) -> Option<Value> {
        self.held.lock().unwrap().whole(id)
    }
    /// The computers and accounts the workspace holds.
    pub fn keep_fleet(&self, fleet: Value) {
        self.held.lock().unwrap().set("fleet", fleet);
    }
    /// Another device publishes a chat, or lets one go.
    pub fn publish(&self, chat: Value) {
        self.held.lock().unwrap().publish(chat);
    }
    pub fn forget(&self, id: &str) {
        self.held.lock().unwrap().forget(id);
    }
    pub fn queues(&self, messages: Value) {
        self.held.lock().unwrap().queue(messages);
    }
    /// The messages it holds queued.
    pub fn queued(&self) -> Vec<Value> {
        let held = self.held.lock().unwrap();
        list_of(held.meta.get("queuedMessages")).to_vec()
    }
    pub fn job(&self, id: &str) -> Value {
        self.held.lock().unwrap().jobs[id].clone()
    }
    /// The relay started again: it has the chats, and none of what it kept in memory.
    pub fn starts_again(&self) {
        let mut held = self.held.lock().unwrap();
        held.jobs.clear();
        held.peers.clear();
        held.away = false;
    }
}

/// The routes of the workflow store, as relay/server.ts answers them (relay/workflows.ts), for the
/// tests of workflows/: the same store a computer keeps of its own, which answers alike.
fn workflows(
    state: &StdMutex<Held>,
    method: &str,
    path: &str,
    body: &Value,
) -> Option<(u16, Value)> {
    let path = path.strip_prefix("/v1/workflows/")?;
    let store = state.lock().unwrap().workflows.clone()?;
    let unknown = || Some((404, json!({"error": "Unknown relay operation."})));
    let answer = match (method, path) {
        ("POST", "list") => store.list(body["since"].as_u64().unwrap_or(0)),
        ("POST", "read") => {
            let ids: Vec<String> = serde_json::from_value(body["ids"].clone()).unwrap_or_default();
            let events = serde_json::from_value(body["events"].clone()).unwrap_or_default();
            store.read(&ids, &events)
        }
        ("PUT", id) => {
            let mut write = body.clone();
            write["id"] = id.into();
            serde_json::from_value(write)
                .map_err(|error| error.to_string())
                .and_then(|write| store.put(write))
        }
        ("POST", path) => match path.rsplit_once('/') {
            Some((id, "delete")) => store.remove(id, body["expected"].as_u64().unwrap_or(0)),
            Some((id, "lease")) => {
                let holder = body["holder"].as_str().unwrap_or_default();
                let ttl = body["ttlMs"].as_i64().unwrap_or(0);
                store.lease(id, holder, ttl, body["release"] == true)
            }
            _ => return unknown(),
        },
        _ => return unknown(),
    };
    Some(match answer {
        Ok(answer) if answer["ok"] == false => (409, answer),
        Ok(answer) => (200, answer),
        Err(error) => (400, json!({ "error": error })),
    })
}

/// The routes of the devices' presence and requests, as relay/server.ts answers them: a heartbeat
/// keeps the requests it names alive, a request is handed over once, and only the computer it is
/// for updates one that has not ended.
fn devices(
    state: &StdMutex<Held>,
    actor: &str,
    method: &str,
    path: &str,
    body: &Value,
) -> Option<(u16, Value)> {
    let mut held = state.lock().unwrap();
    let ended = |job: &Value| !matches!(job["status"].as_str(), Some("queued" | "running"));
    Some(match (method, path) {
        ("POST", "/v1/heartbeat") => {
            assert_eq!(body["environmentId"], actor);
            for id in body["running"].as_array().unwrap() {
                assert!(uuid::Uuid::parse_str(id.as_str().unwrap()).is_ok());
            }
            let readings = body["accountUpdates"].as_array().unwrap();
            if held.unknown_account && !readings.is_empty() {
                let error = "Account updates belong to another execution host.";
                return Some((403, json!({ "error": error })));
            }
            let beats = held.peers.get(actor).map_or(0, |(_, beats)| *beats);
            held.peers.insert(actor.into(), (body.clone(), beats + 1));
            let peers = held.peers.iter().map(|(id, (peer, beats))| {
                let mut peer = peer.clone();
                peer["online"] = (!held.unheard.contains(id)).into();
                peer["seenAt"] = (*beats).into();
                peer
            });
            (200, peers.collect())
        }
        ("GET", "/v1/jobs") => {
            let mut work = Vec::new();
            for job in held.jobs.values_mut() {
                if job["target"] == actor && job["status"] == "queued" {
                    job["status"] = "running".into();
                    work.push(job.clone());
                }
            }
            (200, work.into())
        }
        ("POST", "/v1/jobs") => {
            let target = body["target"].as_str().unwrap();
            if !held.peers.contains_key(target) {
                let error =
                    json!({"code": "host_offline", "error": "That environment is offline."});
                return Some((409, error));
            }
            let mut job = body.clone();
            job["status"] = "queued".into();
            job["events"] = json!([]);
            job["cancel"] = false.into();
            held.jobs
                .insert(body["id"].as_str().unwrap().into(), job.clone());
            (200, job)
        }
        _ => {
            let path = path.strip_prefix("/v1/jobs/")?;
            let (id, cancel) = match path.strip_suffix("/cancel") {
                Some(id) => (id, true),
                None => (path, false),
            };
            if !held.jobs.contains_key(id) {
                let anew = body
                    .get("request")
                    .filter(|_| method == "PUT" && !held.older);
                let Some(mut job) = anew.cloned() else {
                    return Some((404, json!({"error": "Request is no longer available."})));
                };
                assert!(job["args"]["request"].get("messages").is_none());
                (job["id"], job["target"], job["cancel"]) = (id.into(), actor.into(), false.into());
                (job["status"], job["events"]) = ("running".into(), json!([]));
                held.jobs.insert(id.into(), job);
            }
            let refuses = held.refuses;
            if held.jobs[id]["target"] == actor {
                let told = held.told.entry(id.into()).or_default();
                match method {
                    "GET" => told.0 += 1,
                    _ => told.1 += 1,
                }
            }
            let job = held.jobs.get_mut(id).unwrap();
            if cancel {
                job["cancel"] = true.into();
                if job["status"] == "queued" {
                    job["status"] = "cancelled".into();
                }
            } else if method == "PUT" {
                if ended(job) || job["target"] != actor {
                    return Some((404, json!({"error": "Unknown relay operation."})));
                }
                if let Some(status) = refuses.filter(|_| body["status"] == "complete") {
                    return Some((status, json!({"error": "Too much."})));
                }
                assert!(body.get("error").is_none_or(Value::is_string));
                for key in ["status", "events", "result", "error"] {
                    if let Some(value) = body.get(key) {
                        job[key] = value.clone();
                    }
                }
            }
            (200, job.clone())
        }
    })
}

const INSTANCE: &str = "4b8d26e0-15ce-4900-ae44-5605b0b336f8";

fn manifest(held: &Held, actor: &str) -> Value {
    let chats: Map<String, Value> = held
        .chats
        .iter()
        .map(|(id, (revision, _))| (id.clone(), json!(revision)))
        .collect();
    let mut answer = json!({"instanceId": INSTANCE, "revision": held.revision, "metaRevision": held.meta_revision, "chats": chats});
    if let Some(took) = held.took.get(actor) {
        answer["took"] = took.clone().into();
    }
    answer
}

fn acted_upon(
    state: &StdMutex<Held>,
    actor: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (u16, Value) {
    let mut held = state.lock().unwrap();
    if let Some((_, writes)) = held.meanwhile.take_if(|(route, _)| *route == path) {
        writes(&mut held);
    }
    let Some(acts) = held.acts.clone() else {
        return answer(&mut held, actor, method, path, body);
    };
    acts.lock().unwrap()(&mut held, path, None);
    let (status, answer) = answer(&mut held, actor, method, path, body);
    acts.lock().unwrap()(&mut held, path, Some(status));
    (status, answer)
}
fn answer(held: &mut Held, actor: &str, method: &str, path: &str, body: Value) -> (u16, Value) {
    if path == "/v1/state/patch" {
        held.ends = std::mem::take(&mut held.ends_sender);
    }
    match (method, path) {
        ("GET", "/v1/state/revision") => {
            let mut answer = json!({"instanceId": INSTANCE, "workspaceId": "owner", "revision": held.revision, "images": 1, "light": 1, "pages": 1});
            if !held.drops_choices {
                answer["choices"] = 1.into();
            }
            if !held.before_pieces {
                answer["pieces"] = 1.into();
            }
            // A relay that keeps the workflows names its store by its revision.
            if let Some(store) = &held.workflows {
                answer["workflows"] = store
                    .list(u64::MAX)
                    .map_or(Value::Null, |list| list["revision"].clone());
            }
            (200, answer)
        }
        ("GET", "/v1/state/manifest") => {
            held.manifests += 1;
            (200, manifest(held, actor))
        }
        ("GET", "/v1/state/meta") => {
            let mut answer = manifest(held, actor);
            answer["meta"] = Value::Object(held.meta.clone());
            (200, answer)
        }
        ("POST", "/v1/state/chats") if held.broken => (500, json!({"error": "Broken."})),
        ("POST", "/v1/state/chats") => {
            let mut answer = manifest(held, actor);
            let revisions = answer["chats"].clone();
            answer.as_object_mut().unwrap().remove("chats");
            answer["chatRevisions"] = revisions;
            for id in body["ids"].as_array().into_iter().flatten() {
                held.asked.push(id.as_str().unwrap_or("").to_owned());
            }
            let mut found: Vec<(&str, Value)> = body["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| {
                    let id = id.as_str()?;
                    if body["pieces"] != true {
                        return Some((id, held.whole(id)?));
                    }
                    assert!(
                        !held.before_pieces,
                        "asked for names of a relay that has none"
                    );
                    held.chats.get(id).map(|(_, chat)| (id, chat.clone()))
                })
                .collect();
            found.sort_by_key(|(id, _)| Some(*id) == held.late);
            let most = found
                .iter()
                .filter(|(id, _)| Some(*id) != held.late)
                .count();
            let rest = found.split_off(held.answers.unwrap_or(usize::MAX).min(most));
            answer["rest"] = rest.into_iter().map(|(id, _)| id).collect();
            answer["chats"] = found.into_iter().map(|(_, chat)| chat).collect();
            if held.busy {
                held.revision += 1;
            }
            if let Some(id) = held.moving.clone() {
                held.revision += 1;
                let revision = held.revision;
                let (at, chat) = held.chats.get_mut(&id).unwrap();
                *at = revision;
                chat["messages"][1]["blocks"][0]["text"] = format!("Step {revision:03}").into();
            }
            (200, answer)
        }
        ("POST", "/v1/pieces/missing") if !held.before_pieces => {
            let all = list_of(body.get("hashes")).iter();
            let missing = all.filter(|hash| !held.pieces.has(hash.as_str().unwrap()));
            let missing: Vec<&Value> = missing.collect();
            (200, json!({ "missing": missing }))
        }
        ("POST", "/v1/pieces/keep") if !held.before_pieces => {
            for (hash, piece) in body["pieces"].as_object().unwrap() {
                if pieces::hash(piece) != *hash {
                    return (400, json!({"error": "Not what its name says."}));
                }
                held.pieces.insert(hash.clone(), piece.clone());
            }
            (200, json!({}))
        }
        ("POST", "/v1/pieces") if !held.before_pieces => {
            held.pieces_asked += 1;
            let hashes = list_of(body.get("hashes"));
            let (now, rest) = hashes.split_at(
                held.pieces_at_once
                    .map_or(hashes.len(), |most| most.min(hashes.len())),
            );
            let found = now.iter().filter_map(|hash| {
                let hash = hash.as_str().unwrap();
                Some((hash.to_owned(), held.pieces.get(hash)?.clone()))
            });
            let found: Map<String, Value> = found.collect();
            (200, json!({"pieces": found, "gone": [], "rest": rest}))
        }
        ("POST", "/v1/state/patch") if held.holds_back.is_some_and(|left| left > 0) => {
            held.holds_back = held.holds_back.map(|left| left - 1);
            held.held_back = Some((actor.to_owned(), body));
            held.unanswered = true;
            (500, Value::Null)
        }
        ("POST", "/v1/state/patch") if held.fails_after == Some(0) => {
            held.fails_after = None;
            (held.fails_with.unwrap_or(500), json!({"error": "Broken."}))
        }
        ("POST", "/v1/state/patch") => {
            held.fails_after = held.fails_after.map(|left| left - 1);
            if let Some((sender, late)) = held.held_back.take_if(|_| !held.keeps_back) {
                answer(held, &sender, method, path, late);
            }
            if std::mem::take(&mut held.race) {
                held.revision += 1;
            }
            for chat in std::mem::take(&mut held.overtakes) {
                held.revision += 1;
                let revision = held.revision;
                let id = chat["id"].as_str().unwrap().to_owned();
                held.chats.insert(id, (revision, chat));
            }
            let names = body["pieces"] == true;
            assert!(
                !names || !held.before_pieces,
                "names for a relay that has none"
            );
            if let Some(queue) = held.overtaking_queue.take() {
                held.queue(queue);
            }
            if body["revision"].as_u64() != Some(held.revision) {
                held.refused += 1;
                return (409, manifest(held, actor));
            }
            let chats = list_of(body.get("upsert")).iter();
            let named = chats.flat_map(|chat| pieces::names(chat).into_keys());
            let lacks: HashSet<&str> = named.filter(|hash| !held.pieces.has(hash)).collect();
            if !lacks.is_empty() {
                assert!(names, "names from an app that sends none");
                return (422, json!({"error": "It lacks some.", "lacks": lacks}));
            }
            held.patches += 1;
            held.revision += 1;
            let revision = held.revision;
            if let Some(meta) = body.get("meta").and_then(Value::as_object) {
                held.meta = meta.clone();
                held.meta_revision = revision;
            }
            for chat in body["upsert"].as_array().into_iter().flatten() {
                let id = chat["id"].as_str().unwrap().to_owned();
                held.sent.push(id.clone());
                let mut chat = chat.clone();
                if held.drops_choices {
                    chat.as_object_mut().unwrap().remove("chosenAt");
                }
                if names {
                    held.chats.insert(id, (revision, chat));
                } else {
                    held.keep(chat);
                }
            }
            for id in body["remove"].as_array().into_iter().flatten() {
                held.removed.push(id.as_str().unwrap().to_owned());
                held.chats.remove(id.as_str().unwrap());
            }
            if let Some(upload) = body.get("upload").filter(|_| !held.forgets_uploads) {
                let took = held.took.entry(actor.to_owned()).or_default();
                took.push(upload.clone());
            }
            held.unanswered = std::mem::take(&mut held.loses_answer);
            (200, manifest(held, actor))
        }
        ("POST", "/v1/images/missing") => (200, json!({"missing": []})),
        _ => (404, json!({"error": "Not found."})),
    }
}

/// A computer's app, with no window, its data in a folder of its own.
struct Computer {
    app: App,
    _folder: tempfile::TempDir,
}

impl Computer {
    async fn new(relay: &Relay, chats: &[Value]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let app = App::headless(folder.path());
        crate::manage_states(&app);
        let workspace = json!({
            "version": 3,
            "preferences": {"lastProvider": "claude", "modelByProvider": {}, "reasoningByProvider": {}},
            "fleet": {"computers": [], "environments": [], "accounts": [], "connections": []},
            "conversations": chats,
        });
        crate::with_workspace(&app, |root, held| {
            workspace_file::save_whole(root, held, workspace)
        })
        .unwrap();
        let environment = crate::profiles::installation(&app).unwrap().id;
        app.state::<crate::relay::Relay>()
            .pair_unsaved(&relay.url, TOKEN, &environment)
            .await
            .unwrap();
        Self {
            app,
            _folder: folder,
        }
    }
    async fn sync(&self) -> Outcome {
        poll(&self.app, true).await.unwrap()
    }
    /// From here on an upload carries so little that several go in one sync.
    async fn takes_uploads_of(&self, bytes: usize) {
        let sync = self.app.state::<Sync>();
        sync.poller.lock().await.budget = Some(bytes);
    }
    /// Syncs until nothing is left for the next poll.
    async fn sync_all(&self) {
        for _ in 0..10 {
            if self.sync().await.left == 0 {
                return;
            }
        }
        panic!("the sync did not finish");
    }
    fn saved(&self) -> Vec<Value> {
        crate::with_workspace(&self.app, |root, held| {
            workspace_file::read_whole(root, held)
        })
        .unwrap()
        .unwrap()["conversations"]
            .as_array()
            .unwrap()
            .clone()
    }
    fn chat(&self, id: &str) -> Option<Value> {
        self.saved().into_iter().find(|chat| chat["id"] == id)
    }
    /// Saves these conversations, as a window asks for changes: what changed whole.
    fn change(&self, chats: &[Value]) {
        let changes: Vec<Value> = chats
            .iter()
            .map(|chat| json!({"id": chat["id"], "whole": chat}))
            .collect();
        self.ask(self.index(), &changes).unwrap();
    }
    fn index(&self) -> Value {
        index_of(&self.app)
    }
    fn ask(&self, index: Value, asked: &[Value]) -> Result<changes::Changed, String> {
        ask(&self.app, index, asked)
    }
    /// As `ask`, while the disk takes nothing.
    fn ask_in_vain(&self, index: Value, asked: &[Value]) {
        use crate::chat_files::tests::STEPS;
        STEPS.set(0);
        let failed = self.ask(index, asked);
        STEPS.set(usize::MAX);
        assert!(failed.is_err());
    }
    /// Its window opens the chats, each as it is saved now.
    fn opens(&self) {
        let sync = self.app.state::<Sync>();
        sync.views.lock().unwrap().of(WINDOW).opened();
    }
}

/// The app's workspace beside its conversations.
fn index_of(app: &App) -> Value {
    let mut index = crate::with_workspace(app, workspace_file::read_whole)
        .unwrap()
        .unwrap();
    index.as_object_mut().unwrap().remove("conversations");
    index
}
/// Asks the app for these changes of conversations as its window does, which names no others.
fn ask(app: &App, index: Value, asked: &[Value]) -> Result<changes::Changed, String> {
    let asked = changes::Asked {
        index,
        order: asked
            .iter()
            .map(|change| change["id"].as_str().unwrap().to_owned())
            .collect(),
        changes: asked
            .iter()
            .map(|change| serde_json::value::to_raw_value(change).unwrap())
            .collect(),
        staged: None,
        adopted: Vec::new(),
        adopted_meta: None,
    };
    let sync = app.state::<Sync>();
    crate::with_workspace(app, |root, held| {
        changes::change(root, held, asked, Some((&sync, WINDOW)), None)
    })
}

const CHAT: &str = "a0000000-0000-4000-8000-000000000001";
const RUN: &str = "c0000000-0000-4000-8000-000000000001";

fn message(id: &str, role: &str, text: &str, status: &str) -> Value {
    let mut message = json!({
        "id": id, "role": role, "blocks": [{"type": "markdown", "text": text}],
        "status": status, "createdAt": "2026-12-20T00:00:00.000Z",
    });
    if role == "assistant" {
        message["runId"] = RUN.into();
    }
    message
}

fn chat(id: &str, title: &str, messages: Vec<Value>) -> Value {
    json!({
        "id": id,
        "settings": {"provider": "claude", "model": "opus", "reasoning": "", "instructions": ""},
        "title": title,
        "createdAt": "2026-12-20T00:00:00.000Z",
        "updatedAt": "2026-12-20T00:00:00.000Z",
        "messages": messages,
    })
}

const ASK: &str = "b0000000-0000-4000-8000-000000000001";
const REPLY: &str = "b0000000-0000-4000-8000-000000000002";

/// What the app that runs a reply says of it stands, however another device has it, and what that one
/// changed in the chat otherwise stays.
#[test]
fn a_reply_another_device_took_for_ended_is_as_its_own_computer_has_it() {
    let copy = |status: &str, error: Option<&str>, steps: usize| {
        let mut reply = message("reply", "assistant", "", status);
        let step = |at: usize| {
            let progress = json!({"id": at.to_string(), "revision": 1});
            json!({"type": "activity", "text": "", "progress": progress})
        };
        reply["blocks"] = (0..steps).map(step).collect();
        reply["runId"] = "run".into();
        if let Some(error) = error {
            reply["error"] = error.into();
        }
        let asked = message("asked", "user", "Go", "complete");
        chat(
            "a0000000-0000-4000-8000-000000000001",
            "A chat",
            vec![asked, reply],
        )
    };
    let own = |_: &str, run: &str| run == "run";
    let merged = |base: &Value, local: &Value, remote: &Value, runs_here: bool| {
        let options = chats::Options {
            own_run: runs_here.then_some(&own as chats::OwnRun),
            ..Default::default()
        };
        let mut merged = chats::merge(&[base], &[local], &[remote], &options);
        assert_eq!(merged.len(), 1);
        let title = merged[0]["title"].as_str().unwrap().to_owned();
        let reply = merged[0]["messages"][1].take();
        let steps = reply["blocks"].as_array().unwrap().len();
        let error = reply["error"].as_str().unwrap_or("-");
        format!(
            "{} {error} {steps} {title}",
            reply["status"].as_str().unwrap()
        )
    };
    let base = copy("running", None, 1);
    let mut lost = copy("error", Some("The relay does not answer."), 1);
    lost["title"] = "Renamed there".into();
    // It says nothing new meanwhile, or goes on, or ends: stopped, failed for a reason of its own, or done.
    let lost_with = |steps: usize| format!("error The relay does not answer. {steps}");
    for (local, here, elsewhere) in [
        (copy("running", None, 1), "running - 1", lost_with(1)),
        (copy("running", None, 2), "running - 2", lost_with(2)),
        (copy("cancelled", None, 2), "cancelled - 2", lost_with(2)),
        (
            copy("error", Some("Overloaded"), 2),
            "error Overloaded 2",
            "error Overloaded 2".into(),
        ),
        (
            copy("complete", None, 2),
            "complete - 2",
            "complete - 2".into(),
        ),
    ] {
        // One side changed the title, and that one alone where the other changed nothing.
        let title = if local == base {
            "Renamed there"
        } else {
            "A chat"
        };
        assert_eq!(
            merged(&base, &local, &lost, true),
            format!("{here} {title}")
        );
        assert_eq!(
            merged(&base, &local, &lost, false),
            format!("{elsewhere} {title}")
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn chats_sync_between_two_computers_without_a_window() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![
            message(ASK, "user", "Do it", "complete"),
            message(REPLY, "assistant", "Wor", "running"),
        ],
    );
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    let server = Computer::new(&relay, &[]).await;
    // The desktop publishes the chat it holds, and the server takes it in.
    desktop.sync_all().await;
    assert_eq!(relay.chat(CHAT), Some(first.clone()));
    let outcome = server.sync().await;
    assert_eq!(outcome.changed, [CHAT]);
    assert_eq!(server.chat(CHAT), Some(first.clone()));
    // The reply goes on on the desktop, and the server, which holds an earlier step of it, takes
    // the later one without a conflict copy.
    let mut later = first.clone();
    later["messages"][1]["blocks"][0]["text"] = "Working on it".into();
    desktop.change(std::slice::from_ref(&later));
    desktop.sync().await;
    server.sync().await;
    assert_eq!(server.saved(), [later.clone()]);
    // Moved to History on the server, while the reply ends on the desktop: both changes stand
    // everywhere.
    let mut archived = later.clone();
    archived["archived"] = true.into();
    server.change(std::slice::from_ref(&archived));
    let mut ended = later.clone();
    ended["messages"][1]["status"] = "complete".into();
    ended["messages"][1]["blocks"][0]["text"] = "Working on it. Done.".into();
    desktop.change(std::slice::from_ref(&ended));
    server.sync().await;
    desktop.sync().await;
    server.sync().await;
    for computer in [&desktop, &server] {
        let saved = computer.saved();
        assert_eq!(saved.len(), 1, "no conflict copy");
        assert_eq!(saved[0]["archived"], true);
        assert_eq!(saved[0]["messages"][1]["status"], "complete");
    }
    assert_eq!(relay.chat(CHAT).unwrap()["archived"], true);
    // The same message edited on both sides keeps both: the relay's, and this computer's as a
    // conflict copy, on both computers.
    let mut here = desktop.chat(CHAT).unwrap();
    here["messages"][0]["blocks"][0]["text"] = "Do it now".into();
    let mut there = server.chat(CHAT).unwrap();
    there["messages"][0]["blocks"][0]["text"] = "Do it later".into();
    desktop.change(std::slice::from_ref(&here));
    server.change(std::slice::from_ref(&there));
    desktop.sync().await;
    server.sync().await;
    desktop.sync().await;
    for computer in [&desktop, &server] {
        let saved = computer.saved();
        assert_eq!(saved.len(), 2, "the chat and its conflict copy");
        let copy = saved.iter().find(|chat| chat["id"] != CHAT).unwrap();
        assert!(copy["title"].as_str().unwrap().ends_with("(conflict copy)"));
    }
    // Deleted on the desktop, it goes from the relay and from the server.
    let kept: Vec<Value> = desktop
        .saved()
        .into_iter()
        .filter(|chat| chat["id"] != CHAT)
        .collect();
    desktop.change(&kept);
    desktop.sync().await;
    assert!(relay.chat(CHAT).is_none());
    server.sync().await;
    assert!(server.chat(CHAT).is_none());
    assert_eq!(server.saved().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_reads_only_what_moved_since_its_checkpoint() {
    let relay = Relay::start().await;
    let chats: Vec<Value> = (1..=5)
        .map(|n| {
            chat(
                &format!("a0000000-0000-4000-8000-00000000000{n}"),
                &format!("Chat {n}"),
                vec![],
            )
        })
        .collect();
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    let patches = relay.held.lock().unwrap().patches;
    // The same app, started again: its checkpoint names the relay's revisions, so a poll that
    // finds nothing moved sends nothing.
    let restarted = App::headless(desktop.app.path().app_local_data_dir().unwrap().as_path());
    crate::manage_states(&restarted);
    let environment = crate::profiles::installation(&restarted).unwrap().id;
    restarted
        .state::<crate::relay::Relay>()
        .pair_unsaved(&relay.url, TOKEN, &environment)
        .await
        .unwrap();
    let outcome = poll(&restarted, false).await.unwrap();
    assert!(outcome.changed.is_empty());
    assert_eq!(relay.held.lock().unwrap().patches, patches);
    let _ = Path::new("");
}

/// The app started again on its data folder, paired with `relay`.
async fn started_again(app: &App, relay: &Relay) -> App {
    let restarted = App::headless(app.path().app_local_data_dir().unwrap().as_path());
    crate::manage_states(&restarted);
    let environment = crate::profiles::installation(&restarted).unwrap().id;
    restarted
        .state::<crate::relay::Relay>()
        .pair_unsaved(&relay.url, TOKEN, &environment)
        .await
        .unwrap();
    restarted
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workspace_whose_list_is_gone_deletes_no_chat() {
    let relay = Relay::start().await;
    let ids: Vec<String> = (1..=3)
        .map(|n| format!("a0000000-0000-4000-8000-00000000000{n}"))
        .collect();
    let chats: Vec<Value> = ids.iter().map(|id| chat(id, "Chat", vec![])).collect();
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    let root = desktop.app.path().app_local_data_dir().unwrap();
    // The list goes while the chats' files and the checkpoint stay, as a restore cut short leaves
    // them: no window opens such a workspace, and neither the sync nor anything else of the app
    // writes a list over the chats or takes them for deleted.
    std::fs::remove_file(root.join("workspace.json")).unwrap();
    let restarted = started_again(&desktop.app, &relay).await;
    let refused = poll(&restarted, false).await.unwrap_err();
    assert!(refused.contains("workspace.json is missing"), "{refused}");
    let registered = crate::with_workspace(&restarted, |root, held| {
        workspace_file::change_own(root, held, None, |_, index| {
            let mut index = index.clone();
            index.insert("lastAgent".into(), "claude".into());
            Ok(workspace_file::Edited {
                text: None,
                index: Some(index),
            })
        })
    });
    assert!(registered.is_err());
    let new = "a0000000-0000-4000-8000-000000000009";
    let added = crate::with_workspace(&restarted, |root, held| {
        workspace_file::add(root, held, new, chat(new, "New", vec![]).to_string())
    });
    assert!(added.is_err());
    assert!(!root.join("workspace.json").exists());
    assert!(WORKSPACE.holds_files(&root));
    assert_eq!(relay.held.lock().unwrap().chats.len(), 3);
    // With the chats' files gone too, the checkpoint left names chats this computer no longer
    // holds: they are taken in again, as a new computer takes them, and none is deleted.
    std::fs::remove_dir_all(root.join("chats")).unwrap();
    let again = started_again(&desktop.app, &relay).await;
    for _ in 0..10 {
        if poll(&again, true).await.unwrap().left == 0 {
            break;
        }
    }
    assert_eq!(relay.held.lock().unwrap().chats.len(), 3);
    let taken = crate::with_workspace(&again, workspace_file::read_whole)
        .unwrap()
        .unwrap();
    let mut held: Vec<&str> = taken["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chat| chat["id"].as_str().unwrap())
        .collect();
    held.sort_unstable();
    assert_eq!(held, ids);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_refused_for_another_devices_goes_out_again_at_once() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![message(ASK, "user", "Do it", "complete")],
    );
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    desktop.sync_all().await;
    // Another device writes something else between this computer's read and its upload.
    let mut changed = first.clone();
    changed["title"] = "Mine".into();
    desktop.change(std::slice::from_ref(&changed));
    relay.held.lock().unwrap().race = true;
    let sent = desktop.sync().await;
    assert!(sent.changed.is_empty());
    assert_eq!(relay.held.lock().unwrap().refused, 1);
    assert_eq!(relay.chat(CHAT).unwrap()["title"], "Mine");
    // Nothing is left to do.
    let patches = relay.held.lock().unwrap().patches;
    desktop.sync().await;
    assert_eq!(relay.held.lock().unwrap().patches, patches);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_written_there_during_an_upload_waits_and_is_read_next() {
    let relay = Relay::start().await;
    let mut chats = numbered(3);
    chats[1] = replied(&chats[1], "running");
    let ids: Vec<String> = chats
        .iter()
        .map(|chat| chat["id"].as_str().unwrap().to_owned())
        .collect();
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    // One chat gets another title here and a reply ends in the second. As that goes out, another
    // device moves the second to History and changes the third.
    let with = |chat: &Value, key: &str, value: Value| {
        let mut chat = chat.clone();
        chat[key] = value;
        chat
    };
    let mine = with(&chats[0], "title", "Mine".into());
    let ended = replied(&chats[1], "complete");
    desktop.change(&[mine, ended, chats[2].clone()]);
    relay.held.lock().unwrap().overtakes = vec![
        with(&chats[1], "archived", true.into()),
        with(&chats[2], "title", "Theirs".into()),
    ];
    desktop.sync().await;
    assert_eq!(
        relay.chat(&ids[0]).unwrap()["title"],
        "Mine",
        "sent at once"
    );
    let there = relay.chat(&ids[1]).unwrap();
    assert_eq!(
        there["messages"][1]["status"], "running",
        "not written over"
    );
    assert_eq!(desktop.chat(&ids[2]).unwrap()["title"], "Chat 3");
    // Neither is taken for read: the next poll reads both, and what waited goes with it.
    desktop.sync().await;
    assert_eq!(desktop.chat(&ids[2]).unwrap()["title"], "Theirs");
    for chat in [relay.chat(&ids[1]), desktop.chat(&ids[1])] {
        let chat = chat.unwrap();
        assert_eq!(chat["archived"], true);
        assert_eq!(chat["messages"][1]["status"], "complete");
    }
    assert_eq!(relay.held.lock().unwrap().chats.len(), 3);
    assert_eq!(desktop.saved().len(), 3);
    let restarted = started_again(&desktop.app, &relay).await;
    let outcome = poll(&restarted, false).await.unwrap();
    assert!(outcome.changed.is_empty() && outcome.left == 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_of_a_later_upload_written_there_meanwhile_is_not_written_over() {
    let relay = Relay::start().await;
    // Two of its chats take an upload each.
    let chats: Vec<Value> = numbered(3)
        .iter()
        .map(|chat| replied(chat, "running"))
        .collect();
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    desktop.takes_uploads_of(3_000).await;
    let large = |chat: &Value| {
        let mut chat = replied(chat, "complete");
        chat["messages"][1]["blocks"][0]["text"] = "text ".repeat(400).into();
        chat
    };
    desktop.change(&[large(&chats[0]), large(&chats[1]), chats[2].clone()]);
    // As the first goes out, another device moves the second to History.
    let id_of = |chat: &Value| chat["id"].as_str().unwrap().to_owned();
    let mut there = chats[1].clone();
    there["archived"] = true.into();
    relay.held.lock().unwrap().overtakes = vec![there];
    desktop.sync().await;
    let second = relay.chat(&id_of(&chats[1])).unwrap();
    assert_eq!(second["archived"], true, "not written over");
    assert_eq!(second["messages"][1]["status"], "running");
    let first = relay.chat(&id_of(&chats[0])).unwrap();
    assert_eq!(first["messages"][1]["status"], "complete", "again at once");
    desktop.sync().await;
    let second = relay.chat(&id_of(&chats[1])).unwrap();
    assert_eq!(second["archived"], true);
    assert_eq!(second["messages"][1]["status"], "complete");
    assert_eq!(desktop.saved().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_do_not_go_again_while_a_chat_that_changed_here_is_yet_to_be_read() {
    let relay = Relay::start().await;
    let chats: Vec<Value> = numbered(2)
        .iter()
        .map(|chat| replied(chat, "running"))
        .collect();
    let asked = chats[0]["id"].as_str().unwrap().to_owned();
    let phone = Computer::new(&relay, &chats).await;
    phone.sync_all().await;
    // A message is queued with its chat's next model, and another chat goes to History. Both replies
    // move on there, and an answer holds one chat: the other, which moved last.
    let mut changed = chats.clone();
    changed[0]["settings"]["model"] = "haiku".into();
    changed[1]["archived"] = true.into();
    phone.queues(&changed, queue(&asked));
    relay.publish(replied(&chats[0], "complete"));
    relay.publish(replied(&chats[1], "complete"));
    {
        let mut held = relay.held.lock().unwrap();
        held.answers = Some(1);
        held.busy = true;
    }
    phone.sync().await;
    let there = |relay: &Relay| {
        let queued = queued(relay.held.lock().unwrap().meta.get("queuedMessages"));
        let model = relay.chat(&asked).unwrap()["settings"]["model"].clone();
        (queued, model.as_str().unwrap().to_owned())
    };
    assert_eq!(there(&relay), (0, "opus".into()));
    phone.sync_all().await;
    phone.sync().await;
    assert_eq!(there(&relay), (1, "haiku".into()));
    assert_eq!(phone.saved().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_taken_in_are_in_the_checkpoint_whatever_was_written_meanwhile() {
    let relay = Relay::start().await;
    let chats = numbered(3);
    let laptop = Computer::new(&relay, &chats).await;
    laptop.sync_all().await;
    // One chat changes there and one here, as another device queues a message, which this poll does
    // not read.
    let asked = chats[0]["id"].as_str().unwrap();
    relay.publish(chat_titled(&chats[1], "Theirs"));
    laptop.change(&[
        chat_titled(&chats[0], "Mine"),
        chats[1].clone(),
        chats[2].clone(),
    ]);
    relay.held.lock().unwrap().overtaking_queue = Some(queue(asked));
    laptop.sync().await;
    // The next one does, and sends a template made here, as another chat is written there.
    let mut index = laptop.index();
    index["inputTemplates"] =
        json!([{"id": "f0000000-0000-4000-8000-000000000002", "name": "Mine", "body": "Do it"}]);
    let kept: Vec<Value> = laptop
        .saved()
        .iter()
        .map(|chat| json!({"id": chat["id"], "whole": chat}))
        .collect();
    laptop.ask(index, &kept).unwrap();
    relay.held.lock().unwrap().overtakes = vec![chat_titled(&chats[2], "Theirs")];
    laptop.sync().await;
    assert_eq!(queued(laptop.index().get("queuedMessages")), 1);
    // The message is sent elsewhere, and this computer starts again: it does not come back.
    {
        let mut held = relay.held.lock().unwrap();
        held.revision += 1;
        held.meta_revision = held.revision;
        held.meta.insert("queuedMessages".into(), json!([]));
    }
    let restarted = started_again(&laptop.app, &relay).await;
    sync_until_done(&restarted).await;
    let held = relay.held.lock().unwrap();
    assert_eq!(queued(held.meta.get("queuedMessages")), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_refused_wait_with_the_chats_that_changed_with_them() {
    let relay = Relay::start().await;
    let mut chats = numbered(2);
    chats[0] = replied(&chats[0], "running");
    let asked = chats[0]["id"].as_str().unwrap().to_owned();
    let phone = Computer::new(&relay, &chats).await;
    phone.sync_all().await;
    let there = |relay: &Relay| {
        let queued = queued(relay.held.lock().unwrap().meta.get("queuedMessages"));
        let model = relay.chat(&asked).unwrap()["settings"]["model"].clone();
        (queued, model.as_str().unwrap().to_owned())
    };
    // A message is queued with its chat's next model, whose reply ends there as both go out.
    let mut chosen = chats.clone();
    chosen[0]["settings"]["model"] = "haiku".into();
    phone.queues(&chosen, queue(&asked));
    relay.held.lock().unwrap().overtakes = vec![replied(&chats[0], "complete")];
    phone.sync().await;
    assert_eq!(there(&relay), (0, "opus".into()));
    phone.sync().await;
    assert_eq!(there(&relay), (1, "haiku".into()));
    // So do they where another chat alone is written meanwhile: more may have changed here since.
    let mut chosen = phone.saved();
    let chat = chosen.iter_mut().find(|chat| chat["id"] == asked).unwrap();
    chat["settings"]["model"] = "sonnet".into();
    phone.queues(&chosen, json!([]));
    relay.held.lock().unwrap().overtakes = vec![chat_titled(&chats[1], "Theirs")];
    phone.sync().await;
    assert_eq!(there(&relay), (1, "haiku".into()));
    phone.sync().await;
    assert_eq!(there(&relay), (0, "sonnet".into()));
    // Settings written there meanwhile hold neither chats back that go without settings, nor are
    // they taken for read.
    phone.sync().await;
    let mut renamed = phone.saved();
    for chat in &mut renamed {
        chat["title"] = "Mine".into();
    }
    phone.change(&renamed);
    relay.held.lock().unwrap().overtaking_queue = Some(queue(&asked));
    phone.sync().await;
    assert_eq!(relay.chat(&asked).unwrap()["title"], "Mine");
    assert_eq!(queued(phone.index().get("queuedMessages")), 0);
    phone.sync().await;
    assert_eq!(queued(phone.index().get("queuedMessages")), 1);
}

/// Chats the relay holds, each changed after the one before.
fn numbered(count: usize) -> Vec<Value> {
    (1..=count)
        .map(|n| {
            let id = format!("a0000000-0000-4000-8000-{n:012}");
            chat(&id, &format!("Chat {n}"), vec![])
        })
        .collect()
}

/// A relay that holds `there` and sends two chats at a time, while another device writes as each
/// answer is on its way, as one with replies running does every few seconds.
async fn busy_relay(there: &[Value]) -> Relay {
    let relay = Relay::start().await;
    for chat in there {
        relay.publish(chat.clone());
    }
    let mut held = relay.held.lock().unwrap();
    held.answers = Some(2);
    held.busy = true;
    drop(held);
    relay
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_computer_sends_a_reply_that_ends_on_it_before_it_has_every_chat() {
    let there = numbered(8);
    let relay = busy_relay(&there).await;
    let laptop = Computer::new(&relay, &[]).await;
    assert_eq!(laptop.sync().await.left, 6);
    // A reply ends in the newest chat, which the first part brought.
    let id = there[7]["id"].as_str().unwrap().to_owned();
    let mut taken = laptop.saved();
    let ended = taken.iter_mut().find(|chat| chat["id"] == id).unwrap();
    ended["messages"] = json!([
        message(ASK, "user", "Do it", "complete"),
        message(REPLY, "assistant", "Done.", "complete"),
    ]);
    let ended = ended.clone();
    laptop.change(&taken);
    let outcome = laptop.sync().await;
    assert_eq!(
        relay.chat(&id),
        Some(ended.clone()),
        "sent before the next part was read"
    );
    assert_eq!(outcome.left, 4, "and that part read all the same");
    // The rest comes as before, with nothing lost, doubled or taken for deleted on either side.
    laptop.sync_all().await;
    assert_eq!(laptop.saved().len(), 8);
    assert_eq!(laptop.chat(&id), Some(ended));
    let held = relay.held.lock().unwrap();
    assert_eq!(held.chats.len(), 8);
    assert!(held.removed.is_empty());
    assert_eq!(held.sent, [id]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_that_moves_on_elsewhere_holds_back_no_other() {
    let mut there = numbered(8);
    there[7] = replied(&there[7], "running");
    there[6] = replied(&there[6], "running");
    let relay = busy_relay(&there).await;
    let id_of = |chat: &Value| chat["id"].as_str().unwrap().to_owned();
    let (ends, moves) = (id_of(&there[6]), id_of(&there[7]));
    relay.held.lock().unwrap().moving = Some(moves.clone());
    let laptop = Computer::new(&relay, &[]).await;
    assert_eq!(laptop.sync().await.left, 6);
    // One chat goes to History here while its reply goes on there, and a reply ends here in another.
    let change = |id: &str, change: &dyn Fn(&mut Value)| {
        let mut taken = laptop.saved();
        change(taken.iter_mut().find(|chat| chat["id"] == id).unwrap());
        laptop.change(&taken);
    };
    change(&moves, &|chat| chat["archived"] = true.into());
    change(&ends, &|chat| *chat = replied(chat, "complete"));
    laptop.sync().await;
    assert_eq!(
        relay.chat(&ends).unwrap()["messages"][1]["status"],
        "complete"
    );
    laptop.sync_all().await;
    // Nor once that one alone is left to read, and has to be read before its own change goes.
    change(&ends, &|chat| chat["title"] = "Renamed here".into());
    laptop.sync().await;
    assert_eq!(relay.chat(&ends).unwrap()["title"], "Renamed here");
    // Both changes to it stand once it rests, and no copy of it is made.
    relay.held.lock().unwrap().moving = None;
    laptop.sync_all().await;
    laptop.sync().await;
    let both = relay.chat(&moves).unwrap();
    assert_eq!(both["archived"], true);
    assert_ne!(both["messages"][1]["blocks"][0]["text"], "Working on it");
    assert_eq!(laptop.chat(&moves), Some(both));
    assert_eq!(relay.held.lock().unwrap().chats.len(), 8);
}

/// The chat with a reply that runs, or ended.
fn replied(chat: &Value, status: &str) -> Value {
    let mut chat = chat.clone();
    chat["messages"] = json!([
        message(ASK, "user", "Do it", "complete"),
        message(REPLY, "assistant", "Working on it", status),
    ]);
    chat
}
fn chat_titled(chat: &Value, title: &str) -> Value {
    let mut chat = chat.clone();
    chat["title"] = title.into();
    chat
}
/// The messages queued in some settings.
fn queued(settings: Option<&Value>) -> usize {
    settings.and_then(Value::as_array).map_or(0, Vec::len)
}
fn queue(chat: &str) -> Value {
    json!([{
        "id": "d0000000-0000-4000-8000-000000000001", "conversationId": chat, "text": "Next",
        "from": "d0000000-0000-4000-8000-000000000002", "at": "2026-12-29T00:00:00.000Z",
    }])
}
#[test]
fn a_merge_keeps_when_the_settings_it_keeps_were_chosen() {
    let base = chat(CHAT, "Chat", vec![]);
    let chosen = |model: &str, at: &str| {
        let mut chat = base.clone();
        chat["settings"]["model"] = model.into();
        if !at.is_empty() {
            chat["chosenAt"] = at.into();
        }
        chat
    };
    let merged = |base: &Value, here: &Value, there: &Value| {
        let merged = chats::merge(&[base], &[here], &[there], &chats::Options::default());
        let told = |chat: &Value| {
            let model = chat["settings"]["model"].as_str().unwrap().to_owned();
            (model, crate::sends::queue::choice(chat).to_owned())
        };
        merged.iter().map(told).collect::<Vec<_>>()
    };
    let is = |model: &str, at: &str| (model.to_owned(), at.to_owned());
    let (once, never) = (chosen("opus", "1"), chosen("opus", ""));
    // A choice comes with its time, from either side.
    let later = chosen("haiku", "2");
    assert_eq!(merged(&once, &later, &once), [is("haiku", "2")]);
    assert_eq!(merged(&once, &once, &later), [is("haiku", "2")]);
    // The same settings chosen again, or that came through a relay or an app that does not know when,
    // are no edit beside another one, and keep the latest time.
    let mut renamed = never.clone();
    renamed["title"] = "Renamed there".into();
    let back = chosen("opus", "2");
    assert_eq!(merged(&once, &back, &renamed), [is("opus", "2")]);
    assert_eq!(merged(&once, &once, &renamed), [is("opus", "1")]);
    // Never does one get the time of another, also where the two sides chose otherwise.
    assert_eq!(
        merged(&once, &chosen("opus", "3"), &later),
        [is("haiku", "2")]
    );
    let both = merged(&once, &chosen("haiku", "3"), &chosen("sonnet", "2"));
    assert_eq!(both, [is("sonnet", "2"), is("haiku", "3")]);
    // Others that come without a later time were chosen after all that is known.
    let at = |second: u32| format!("2026-12-20T14:00:0{second}.000Z");
    let known = chosen("opus", &at(1));
    for untimed in [chosen("haiku", ""), chosen("haiku", &at(1))] {
        let after = [is("haiku", "2026-12-20T14:00:01.001Z")];
        assert_eq!(merged(&known, &known, &untimed), after);
        assert_eq!(merged(&known, &untimed, &known), after);
        let after = [is("haiku", "2026-12-20T14:00:02.001Z")];
        assert_eq!(merged(&known, &chosen("opus", &at(2)), &untimed), after);
    }
    let first = [is("haiku", "1970-01-01T00:00:00.001Z")];
    assert_eq!(merged(&never, &never, &chosen("haiku", "")), first);
    // Not so what a sync brings over a change made here meanwhile: chosen elsewhere, it is as old as it
    // says.
    let (read, now) = (chosen("sonnet", "2"), chosen("sonnet", "3"));
    let brought = chats::merge_since(&[&read], &[&now], &[&chosen("haiku", "1")]);
    assert_eq!(crate::sends::queue::choice(&brought[0]), "1");
    assert_eq!(
        (brought.len(), &brought[0]["settings"]["model"]),
        (1, &json!("haiku"))
    );
    // So it is where a reply went on beside the choice.
    let with_reply = |chat: &Value, step: &str| {
        let mut chat = replied(chat, "running");
        chat["messages"][1]["blocks"][0]["text"] = step.into();
        chat
    };
    let (first, second) = (with_reply(&once, "Step 1"), with_reply(&once, "Step 2"));
    let elsewhere = with_reply(&later, "Step 1");
    for (here, there) in [(&second, &elsewhere), (&elsewhere, &second)] {
        assert_eq!(merged(&first, here, there), [is("haiku", "2")]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_goes_with_the_first_model_where_its_writer_went_back_to_it() {
    let relay = Relay::start().await;
    let mut chats = numbered(1);
    let phone = Computer::new(&relay, &chats).await;
    phone.sync_all().await;
    // Another model, a message, and the first one again, all before the next sync.
    let mut messages = queue(chats[0]["id"].as_str().unwrap());
    messages[0]["settings"] = chats[0]["settings"].clone();
    messages[0]["settings"]["model"] = "haiku".into();
    messages[0]["chosenAt"] = "2026-12-20T14:00:01.000Z".into();
    chats[0]["chosenAt"] = "2026-12-20T14:00:02.000Z".into();
    phone.queues(&chats, messages);
    phone.sync().await;
    let there = relay.chat(chats[0]["id"].as_str().unwrap()).unwrap();
    let waits = &relay.queued()[0];
    let at = crate::sends::queue::choice(&there);
    let goes = crate::sends::queue::goes_with(waits, &there["settings"], at);
    assert_eq!(goes["model"], "opus");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_that_drops_when_settings_were_chosen_is_not_told_again() {
    let relay = Relay::start().await;
    relay.held.lock().unwrap().drops_choices = true;
    let mut chats = numbered(1);
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    chats[0]["settings"]["model"] = "haiku".into();
    chats[0]["chosenAt"] = "2026-12-20T14:00:01.000Z".into();
    desktop.change(&chats);
    desktop.sync().await;
    // It kept the model alone, and another device renames the chat.
    let mut there = relay.chat(chats[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(there["settings"]["model"], "haiku");
    assert!(there.get("chosenAt").is_none());
    there["title"] = "Renamed there".into();
    relay.publish(there);
    let patches = relay.held.lock().unwrap().patches;
    desktop.sync().await;
    assert_eq!(relay.held.lock().unwrap().patches, patches);
    let here = &desktop.saved()[0];
    assert_eq!(here["title"], "Renamed there");
    assert_eq!(here["chosenAt"], "2026-12-20T14:00:01.000Z");
}

impl Computer {
    /// Saves these chats, all it holds, and the messages queued with them.
    fn queues(&self, chats: &[Value], queued: Value) {
        let mut index = self.index();
        index["queuedMessages"] = queued;
        self.saves(index, chats);
    }
    fn saves(&self, index: Value, chats: &[Value]) {
        saves(&self.app, index, chats);
    }
}
/// Saves these chats, all the app holds, with the workspace beside them.
fn saves(app: &App, index: Value, chats: &[Value]) {
    let whole = |chat: &Value| json!({"id": chat["id"], "whole": chat});
    let changes: Vec<Value> = chats.iter().map(whole).collect();
    ask(app, index, &changes).unwrap();
}

/// The chats of the messages the relay holds queued, each with the model it runs them with.
fn queued_there(relay: &Relay) -> Vec<(String, String)> {
    let queue = relay.queued();
    let chats = queue.iter().map(|message| {
        let chat = message["conversationId"].as_str().unwrap();
        let model = relay.chat(chat).unwrap()["settings"]["model"].clone();
        (chat.to_owned(), model.as_str().unwrap().to_owned())
    });
    chats.collect()
}

/// Chats that take an upload each where one carries 3 kB, their reply running.
fn large(count: usize) -> Vec<Value> {
    let mut chats: Vec<Value> = numbered(count)
        .iter()
        .map(|chat| replied(chat, "running"))
        .collect();
    for chat in &mut chats {
        chat["messages"][0]["blocks"][0]["text"] = "text ".repeat(400).into();
    }
    chats
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_relay_took_before_an_upload_that_failed_stays_so() {
    let relay = Relay::start().await;
    let mut chats = large(2);
    let desktop = Computer::new(&relay, &numbered(2)).await;
    desktop.sync_all().await;
    desktop.takes_uploads_of(3_000).await;
    // The first chat gets another model and a message, which go with it, and the second does not go.
    let asked = chats[0]["id"].as_str().unwrap().to_owned();
    chats[0]["settings"]["model"] = "haiku".into();
    desktop.queues(&chats, queue(&asked));
    relay.held.lock().unwrap().fails_after = Some(1);
    assert!(poll(&desktop.app, true).await.is_err());
    assert_eq!(queued_there(&relay), [(asked.clone(), "haiku".into())]);
    // The computer that runs the chat sends the message, and the user goes back to the model before
    // and queues another.
    relay.queues(json!([]));
    chats[0]["settings"]["model"] = "opus".into();
    let mut index = desktop.index();
    let mut second = queue(&asked)[0].clone();
    second["id"] = "d0000000-0000-4000-8000-000000000012".into();
    index["queuedMessages"].as_array_mut().unwrap().push(second);
    desktop.saves(index, &chats);
    desktop.sync_all().await;
    desktop.sync().await;
    assert_eq!(queued_there(&relay), [(asked, "opus".into())]);
    let id = &relay.queued()[0]["id"];
    assert_eq!(id, "d0000000-0000-4000-8000-000000000012");
    assert_eq!(queued(desktop.index().get("queuedMessages")), 1);
    assert_eq!(relay.held.lock().unwrap().chats.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_poll_stands_though_a_computer_gets_another_name_here_and_there() {
    let relay = Relay::start().await;
    let chats = numbered(1);
    let named = |name: &str| {
        let laptop = json!({"id": "f0000000-0000-4000-8000-000000000003", "name": name});
        json!({"computers": [laptop], "environments": [], "accounts": [], "connections": []})
    };
    relay.keep_fleet(named("Laptop"));
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    // The poll reads its other name there and sends a message, as its user names it once more.
    relay.keep_fleet(named("Work"));
    desktop.queues(&chats, queue(chats[0]["id"].as_str().unwrap()));
    let (app, name) = (desktop.app.clone(), named("Personal"));
    let names = Box::new(move |_: &mut Held| {
        let mut index = index_of(&app);
        index["fleet"] = name;
        saves(&app, index, &chats);
    });
    relay.held.lock().unwrap().meanwhile = Some(("/v1/state/patch", names));
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 1);
    // The computer that runs the chat sends the message on, which does not come back.
    relay.queues(json!([]));
    desktop.sync_all().await;
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 0);
    let fleet = relay.held.lock().unwrap().meta["fleet"].clone();
    for fleet in [&fleet, &desktop.index()["fleet"]] {
        assert_eq!(fleet["computers"][0]["name"], "Personal");
    }
}

/// A computer that sent a message queued here in a poll that could not write its checkpoint, whose
/// place a folder took meanwhile.
async fn sent_without_a_checkpoint(relay: &Relay) -> Computer {
    let chats = numbered(2);
    let desktop = Computer::new(relay, &chats).await;
    desktop.sync_all().await;
    // It takes in a computer there, for which it writes the checkpoint at once.
    let laptop = json!({"id": "f0000000-0000-4000-8000-000000000003", "name": "Laptop"});
    relay.keep_fleet(
        json!({"computers": [laptop], "environments": [], "accounts": [], "connections": []}),
    );
    desktop.queues(&chats, queue(chats[0]["id"].as_str().unwrap()));
    let root = desktop.app.path().app_local_data_dir().unwrap();
    let (file, kept) = (root.join("sync-state.json"), root.join("kept.json"));
    let (place, aside) = (file.clone(), kept.clone());
    let writes = Box::new(move |_: &mut Held| {
        std::fs::rename(&place, aside).unwrap();
        std::fs::create_dir_all(place.join("in the way")).unwrap();
    });
    relay.held.lock().unwrap().meanwhile = Some(("/v1/state/patch", writes));
    assert!(poll(&desktop.app, true).await.is_err());
    assert_eq!(relay.queued().len(), 1);
    std::fs::remove_dir_all(&file).unwrap();
    std::fs::rename(kept, &file).unwrap();
    desktop
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_without_a_checkpoint_is_not_queued_again() {
    let relay = Relay::start().await;
    let desktop = sent_without_a_checkpoint(&relay).await;
    // The computer that runs its chat sends it on.
    relay.queues(json!([]));
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 0);
    assert_eq!(queued(desktop.index().get("queuedMessages")), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkpoint_that_could_not_be_written_is_written_once_the_relay_rests() {
    let relay = Relay::start().await;
    let desktop = sent_without_a_checkpoint(&relay).await;
    poll(&desktop.app, false).await.unwrap();
    // The app starts again, after the message was sent on: it goes by that checkpoint.
    relay.queues(json!([]));
    let restarted = started_again(&desktop.app, &relay).await;
    sync_until_done(&restarted).await;
    assert_eq!(relay.queued().len(), 0);
    assert_eq!(queued(desktop.index().get("queuedMessages")), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_goes_and_comes_with_the_settings_its_chat_got() {
    let mut there = numbered(2);
    there[0] = replied(&there[0], "running");
    let relay = Relay::start().await;
    for chat in &there {
        relay.publish(chat.clone());
    }
    let id_of = |chat: &Value| chat["id"].as_str().unwrap().to_owned();
    let (asked, other) = (id_of(&there[0]), id_of(&there[1]));
    let phone = Computer::new(&relay, &[]).await;
    phone.sync_all().await;
    let of_relay = |relay: &Relay| queued(relay.held.lock().unwrap().meta.get("queuedMessages"));
    let broken = |state: bool| relay.held.lock().unwrap().broken = state;
    let model = |chat: Option<Value>| chat.unwrap()["settings"]["model"].clone();
    // Its user changes a chat's next model and queues a message, as the chat's reply ends there.
    let mut chats = phone.saved();
    for chat in chats.iter_mut().filter(|chat| chat["id"] == asked) {
        chat["settings"]["model"] = "haiku".into();
    }
    phone.queues(&chats, queue(&asked));
    relay.publish(replied(&there[0], "complete"));
    // The chat has to be read first, and while it does not come the message does not go.
    broken(true);
    assert!(poll(&phone.app, true).await.is_err());
    assert_eq!(of_relay(&relay), 0);
    broken(false);
    phone.sync().await;
    assert_eq!(of_relay(&relay), 1);
    assert_eq!(model(relay.chat(&asked)), "haiku");
    // The other way round: both change there, and something else changes here.
    let mut chats = phone.saved();
    for chat in chats.iter_mut().filter(|chat| chat["id"] == other) {
        chat["messages"] = json!([message(ASK, "user", "Do it", "complete")]);
    }
    phone.change(&chats);
    let mut changed = relay.chat(&asked).unwrap();
    changed["settings"]["model"] = "sonnet".into();
    relay.publish(changed);
    relay.queues(json!([]));
    broken(true);
    assert!(poll(&phone.app, true).await.is_err());
    assert_eq!(queued(phone.index().get("queuedMessages")), 1);
    broken(false);
    phone.sync().await;
    assert_eq!(queued(phone.index().get("queuedMessages")), 0);
    assert_eq!(model(phone.chat(&asked)), "sonnet");
    assert_eq!(
        relay.chat(&other).unwrap()["messages"][0]["id"],
        ASK,
        "and what changed here is there"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_waits_for_its_chat_while_parts_are_left() {
    let mut there = numbered(8);
    there[7] = replied(&there[7], "running");
    let relay = busy_relay(&there).await;
    let laptop = Computer::new(&relay, &[]).await;
    laptop.sync().await;
    // The newest gets another model and a queued message here, its reply ends there, and it does not
    // come.
    let asked = there[7]["id"].as_str().unwrap();
    let mut chats = laptop.saved();
    for chat in chats.iter_mut().filter(|chat| chat["id"] == asked) {
        chat["settings"]["model"] = "haiku".into();
    }
    laptop.queues(&chats, queue(asked));
    relay.publish(replied(&there[7], "complete"));
    relay.held.lock().unwrap().broken = true;
    assert!(poll(&laptop.app, true).await.is_err());
    let of_relay = |relay: &Relay| queued(relay.held.lock().unwrap().meta.get("queuedMessages"));
    assert_eq!(of_relay(&relay), 0);
    relay.held.lock().unwrap().broken = false;
    laptop.sync_all().await;
    laptop.sync().await;
    assert_eq!(of_relay(&relay), 1);
    let chat = relay.chat(asked).unwrap();
    assert_eq!(chat["settings"]["model"], "haiku");
    assert_eq!(chat["messages"][1]["status"], "complete");
    assert_eq!(laptop.saved().len(), 8);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_deleted_here_goes_there_before_every_chat_came() {
    let there = numbered(8);
    let relay = busy_relay(&there).await;
    let laptop = Computer::new(&relay, &[]).await;
    laptop.sync().await;
    // Its first part brought two, of which the user deletes one: nothing else changes.
    let deleted = there[7]["id"].as_str().unwrap();
    let mut kept = laptop.saved();
    kept.retain(|chat| chat["id"] != deleted);
    laptop.change(&kept);
    let outcome = laptop.sync().await;
    assert!(relay.chat(deleted).is_none());
    assert_eq!(outcome.left, 4, "and the next part came all the same");
    laptop.sync_all().await;
    assert_eq!(relay.held.lock().unwrap().removed, [deleted]);
    assert_eq!(laptop.saved().len(), 7);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_waits_to_go_counts_as_left_when_the_last_part_is_read() {
    let relay = busy_relay(&numbered(4)).await;
    // More chats of its own than two uploads look at.
    let own: Vec<Value> = (0..140)
        .map(|n| chat(&format!("e0000000-0000-4000-8000-{n:012}"), "Mine", vec![]))
        .collect();
    let laptop = Computer::new(&relay, &own).await;
    laptop.sync().await;
    let outcome = laptop.sync().await;
    assert_eq!(laptop.saved().len(), 144, "it has every chat");
    let unsent = 144 - relay.held.lock().unwrap().chats.len();
    assert!(unsent > 0);
    assert_eq!(outcome.left, unsent, "so the next poll follows at once");
    laptop.sync_all().await;
    assert_eq!(relay.held.lock().unwrap().chats.len(), 144);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_this_version_cannot_read_is_named_though_others_go_on() {
    let there = numbered(8);
    let relay = busy_relay(&there).await;
    let laptop = Computer::new(&relay, &[]).await;
    laptop.sync().await;
    // Both chats it has change here, and a later release wrote one of them there.
    let mut taken = laptop.saved();
    for chat in &mut taken {
        chat["messages"] = json!([message(ASK, "user", "Do it", "complete")]);
    }
    laptop.change(&taken);
    let mut newer = there[7].clone();
    newer["messages"] = json!([message(REPLY, "user", "Later", "paused")]);
    relay.publish(newer.clone());
    let id = newer["id"].as_str().unwrap();
    let outcome = laptop.sync().await;
    assert!(
        outcome.notice.contains("needs a newer version"),
        "{:?}",
        outcome.notice
    );
    assert_eq!(
        outcome.left, 6,
        "it had a place in the part, and is counted once"
    );
    assert_eq!(relay.chat(id), Some(newer.clone()), "left as it is there");
    assert_eq!(
        relay.chat(there[6]["id"].as_str().unwrap()).unwrap()["messages"][0]["id"],
        ASK
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_goes_out_though_a_poll_before_could_not_read_the_workspace() {
    let relay = Relay::start().await;
    let first = chat(CHAT, "Plan", vec![]);
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    desktop.sync_all().await;
    let mut changed = first.clone();
    changed["title"] = "Mine".into();
    desktop.change(std::slice::from_ref(&changed));
    let list = desktop.app.path().app_local_data_dir().unwrap();
    let (list, away) = (list.join("workspace.json"), list.join("away.json"));
    std::fs::rename(&list, &away).unwrap();
    assert!(poll(&desktop.app, true).await.is_err());
    std::fs::rename(&away, &list).unwrap();
    desktop.sync().await;
    assert_eq!(relay.chat(CHAT).unwrap()["title"], "Mine");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_this_version_cannot_read_is_neither_taken_in_nor_deleted() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![message(ASK, "user", "Do it", "complete")],
    );
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    desktop.sync_all().await;
    // A later release wrote a status this one does not know.
    let mut newer = first.clone();
    newer["messages"][0]["status"] = "paused".into();
    {
        let mut held = relay.held.lock().unwrap();
        held.revision += 1;
        let revision = held.revision;
        held.chats.insert(CHAT.into(), (revision, newer.clone()));
    }
    let outcome = desktop.sync().await;
    assert!(
        outcome.notice.contains("newer version"),
        "{}",
        outcome.notice
    );
    assert_eq!(desktop.chat(CHAT), Some(first.clone()));
    assert_eq!(relay.chat(CHAT), Some(newer.clone()));
    // Changed here meanwhile, it still waits: nothing goes over the relay's copy.
    let mut mine = first.clone();
    mine["title"] = "Mine".into();
    desktop.change(std::slice::from_ref(&mine));
    desktop.sync().await;
    assert_eq!(relay.chat(CHAT), Some(newer));
    assert_eq!(desktop.chat(CHAT), Some(mine));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_the_window_builds_on_a_copy_the_sync_replaced_keeps_both() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![
            message(ASK, "user", "Do it", "complete"),
            message(REPLY, "assistant", "Wor", "running"),
        ],
    );
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    let phone = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    phone.sync_all().await;
    // The window of the desktop reads the chat.
    desktop
        .app
        .state::<Sync>()
        .views
        .lock()
        .unwrap()
        .of(WINDOW)
        .opened();
    // The phone moves it to History, and the desktop's sync saves that.
    let mut archived = first.clone();
    archived["archived"] = true.into();
    phone.change(std::slice::from_ref(&archived));
    phone.sync().await;
    let outcome = desktop.sync().await;
    assert_eq!(outcome.changed, [CHAT]);
    assert_eq!(desktop.chat(CHAT).unwrap()["archived"], true);
    // The desktop's window, which still holds the chat as it read it, records more of the
    // reply: a change building on that copy, which would put the chat back in Active.
    let mut later = first.clone();
    later["messages"][1]["blocks"][0]["text"] = "Working".into();
    desktop.change(std::slice::from_ref(&later));
    let saved = desktop.chat(CHAT).unwrap();
    assert_eq!(saved["archived"], true, "the sync's change stands");
    assert_eq!(
        saved["messages"][1]["blocks"][0]["text"], "Working",
        "and the window's"
    );
    // And it goes out as one.
    desktop.sync().await;
    phone.sync().await;
    assert_eq!(phone.chat(CHAT), Some(saved));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_copy_of_a_window_s_change_stays_through_its_next_one() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![message(ASK, "user", "Do it", "complete")],
    );
    let other_id = "a0000000-0000-4000-8000-000000000002";
    let other = chat(other_id, "Other", vec![]);
    let desktop = Computer::new(&relay, &[first.clone(), other.clone()]).await;
    let phone = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    phone.sync_all().await;
    desktop
        .app
        .state::<Sync>()
        .views
        .lock()
        .unwrap()
        .of(WINDOW)
        .opened();
    // The phone edits the message, and the desktop's sync saves that.
    let mut there = first.clone();
    there["messages"][0]["blocks"][0]["text"] = "Do it later".into();
    phone.change(&[there, other.clone()]);
    phone.sync().await;
    desktop.sync().await;
    // The desktop's window, which holds the chat as it read it, edits the same message otherwise:
    // both stand, the window's as a conflict copy.
    let mut here = first.clone();
    here["messages"][0]["blocks"][0]["text"] = "Do it now".into();
    desktop.change(&[here.clone(), other.clone()]);
    assert_eq!(desktop.saved().len(), 3);
    // Its next change, of the other chat, whose order cannot name the conflict copy it has yet to
    // take, keeps that copy.
    let mut renamed = other.clone();
    renamed["title"] = "Renamed".into();
    desktop.change(&[here, renamed]);
    assert_eq!(desktop.saved().len(), 3, "the conflict copy stays");
    assert_eq!(desktop.chat(other_id).unwrap()["title"], "Renamed");
}

/// A chat as the native window's lists hold it, without the work of its replies and their pages, and a
/// change of its fields beside its messages.
fn listed(chat: &Value) -> Value {
    serde_json::from_str(&crate::light::listed(chat.to_string()).text).unwrap()
}
fn head_of(chat: &Value) -> Value {
    let mut head = chat.clone();
    head["messages"] = json!([]);
    json!({"id": chat["id"], "head": head})
}

/// `chat` rewound to before the message `at`, as its `revision`th history.
fn rewound(chat: &Value, at: usize, revision: u64, when: &str) -> Value {
    let mut chat = chat.clone();
    let mut removed = chat["messages"].as_array_mut().unwrap().split_off(at);
    if let Some(earlier) = chat["rewind"]["removed"].as_array() {
        removed.extend(earlier.iter().cloned());
    }
    chat["rewind"] = json!({"removed": removed, "createdAt": when});
    chat["historyRevision"] = revision.into();
    chat["updatedAt"] = when.into();
    chat
}

/// A chat of two replies, each with work and a page.
fn worked() -> Value {
    let mut messages = Vec::new();
    for (n, run) in ["1", "2"].into_iter().enumerate() {
        let id = |of: &str| format!("b0000000-0000-4000-8000-0000000000{n}{of}");
        messages.push(message(&id("a"), "user", "Do it", "complete"));
        let mut reply = message(&id("b"), "assistant", "Done", "complete");
        reply["runId"] = format!("c0000000-0000-4000-8000-00000000000{run}").into();
        reply["blocks"].as_array_mut().unwrap().insert(
            0,
            json!({"type": "reasoning", "id": "r", "text": "Hm", "revision": 1, "truncated": false}),
        );
        reply["artifacts"] = json!([{"id": "x", "revision": 1, "title": "Report",
            "language": "html", "source": "<p>Page</p>"}]);
        messages.push(reply);
    }
    chat(CHAT, "Plan", messages)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_light_copy_of_a_chat_rewound_again_elsewhere_loses_nothing_of_it() {
    let relay = Relay::start().await;
    let once = rewound(&worked(), 2, 1, "2026-12-20T01:00:00.000Z");
    assert_eq!(super::schema::conversation_problem(&once), None);
    let desktop = Computer::new(&relay, std::slice::from_ref(&once)).await;
    let phone = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    phone.sync_all().await;
    desktop.opens();
    // The phone rewinds it further, and the desktop's sync saves that.
    let mut twice = rewound(&once, 1, 2, "2026-12-20T02:00:00.000Z");
    phone.change(std::slice::from_ref(&twice));
    phone.sync().await;
    desktop.sync().await;
    assert_eq!(desktop.chat(CHAT), Some(twice.clone()));
    // The desktop's window, which still lists the chat as it was, moves it to History.
    let mut held = listed(&once);
    held["archived"] = true.into();
    desktop.ask(desktop.index(), &[head_of(&held)]).unwrap();
    twice["archived"] = true.into();
    assert_eq!(desktop.saved(), [twice.clone()]);
    desktop.sync().await;
    phone.sync().await;
    assert_eq!(phone.saved(), [twice]);
}

/// A window that starts reads each chat a moment after it opened the list of them, and moves those of
/// the last session to History at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_rewound_elsewhere_as_a_window_opened_it_is_put_away_as_it_is() {
    let relay = Relay::start().await;
    let first = worked();
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    let phone = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    phone.sync_all().await;
    desktop.opens();
    let mut later = rewound(&first, 2, 1, "2026-12-20T01:00:00.000Z");
    phone.change(std::slice::from_ref(&later));
    phone.sync().await;
    desktop.sync().await;
    // It read the chat after the sync saved it.
    let mut held = listed(&later);
    held["archived"] = true.into();
    desktop.ask(desktop.index(), &[head_of(&held)]).unwrap();
    later["archived"] = true.into();
    assert_eq!(desktop.saved(), [later]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_merged_with_the_sync_s_is_not_lost_with_a_save_that_fails() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![message(ASK, "user", "Do it", "complete")],
    );
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    let phone = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    phone.sync_all().await;
    desktop.opens();
    let before = desktop.index();
    // The phone answers in the chat and pins it, and the desktop's sync saves both.
    let mut there = first.clone();
    let more = "b0000000-0000-4000-8000-000000000009";
    there["messages"]
        .as_array_mut()
        .unwrap()
        .push(message(more, "user", "And this", "complete"));
    let pin = json!({"conversationId": CHAT, "at": "2026-12-20T00:00:00.000Z"});
    let mut pinned = phone.index();
    pinned["pins"] = json!([pin]);
    phone
        .ask(pinned, &[json!({"id": CHAT, "whole": there})])
        .unwrap();
    phone.sync().await;
    desktop.sync().await;
    // Its window, which holds neither yet, changes the chat and queues a message, while the disk is
    // full.
    let mut mine = first.clone();
    mine["titleStatus"] = "generated".into();
    mine["title"] = "Mine".into();
    let mut asked = before.clone();
    asked["queuedMessages"] = json!([{"id": "d0000000-0000-4000-8000-000000000001",
        "conversationId": CHAT, "text": "Next", "from": "e0000000-0000-4000-8000-000000000001",
        "at": "2026-12-20T00:00:00.000Z"}]);
    for _ in 0..2 {
        desktop.ask_in_vain(asked.clone(), &[head_of(&mine)]);
    }
    assert_eq!(desktop.chat(CHAT).unwrap()["title"], "Plan");
    // It asks again once there is room.
    let changed = desktop.ask(asked.clone(), &[head_of(&mine)]).unwrap();
    assert!(changed.told.meta, "the window is to take the phone's pin");
    let index = desktop.index();
    assert_eq!(index["queuedMessages"], asked["queuedMessages"]);
    assert_eq!(index["pins"], json!([pin]));
    let chats = desktop.saved();
    let titles: Vec<&str> = chats
        .iter()
        .filter_map(|chat| chat["title"].as_str())
        .collect();
    assert!(
        titles.iter().any(|title| title.starts_with("Mine")),
        "{titles:?}"
    );
    let said = chats
        .iter()
        .any(|chat| chat["messages"].as_array().unwrap().len() == 2);
    assert!(said, "what the phone said stays");
    // Both are merged once.
    assert_eq!(desktop.ask(index, &[head_of(&mine)]).unwrap().bytes, 0);
}

/// The relay itself (relay/server.ts), started with node from the repository's root for a test.
pub(crate) struct RealRelay {
    pub url: String,
    pub port: u16,
    child: std::process::Child,
    data: tempfile::TempDir,
}

impl RealRelay {
    pub fn start() -> Self {
        let data = tempfile::tempdir().unwrap();
        // The Viewer it serves, which these tests never open.
        let web = data.path().join("web");
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(web.join("index.html"), "<!doctype html>").unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            port,
            child: Self::run(data.path(), port),
            data,
        }
    }
    fn run(data: &Path, port: u16) -> std::process::Child {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut child = std::process::Command::new("node")
            .arg("relay/start.ts")
            .current_dir(&root)
            .env("AGENT_STUDIO_RELAY_TOKEN", TOKEN)
            .env("AGENT_STUDIO_RELAY_PORT", port.to_string())
            .env("AGENT_STUDIO_RELAY_DATA", data.join("relay"))
            .env("AGENT_STUDIO_WEB_DIR", data.join("web"))
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("node, to run the relay");
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        std::io::BufRead::read_line(&mut out, &mut line).unwrap();
        assert!(
            line.contains("listening"),
            "the relay did not start: {line}"
        );
        child
    }
    /// Ends the relay, as an update of its server does.
    pub fn stop(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
    /// Starts it over the same data, where it stood before.
    pub fn start_again(&mut self) {
        self.child = Self::run(self.data.path(), self.port);
    }
}

impl Drop for RealRelay {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// A computer's app on a data folder of its own, paired with `url`.
async fn computer_at(folder: &Path, url: &str) -> App {
    let app = App::headless(folder);
    crate::manage_states(&app);
    let environment = crate::profiles::installation(&app).unwrap().id;
    app.state::<crate::relay::Relay>()
        .pair_unsaved(url, TOKEN, &environment)
        .await
        .unwrap();
    app
}

/// Polls until nothing is left for the next poll, and gives how many polls that took.
async fn sync_until_done(app: &App) -> usize {
    for polls in 1..=1000 {
        if poll(app, false).await.unwrap().left == 0 {
            return polls;
        }
    }
    panic!("the sync did not finish");
}

/// Each saved conversation's text, by id.
fn saved_texts(app: &App) -> BTreeMap<String, String> {
    let root = app.path().app_local_data_dir().unwrap();
    let Found::Listed(listed) = WORKSPACE.read(&root).unwrap() else {
        panic!("a listed workspace");
    };
    listed
        .chats
        .iter()
        .map(|chat| (chat.id.clone(), WORKSPACE.text(&root, chat).unwrap()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts relay/server.ts with node: cargo test -p agent-studio-core real_relay -- --ignored"]
async fn chats_sync_through_the_real_relay() {
    let relay = RealRelay::start();
    let first = chat(
        CHAT,
        "Plan",
        vec![
            message(ASK, "user", "Do it", "complete"),
            message(REPLY, "assistant", "Wor", "running"),
        ],
    );
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desktop = computer_at(one.path(), &relay.url).await;
    crate::with_workspace(&desktop, |root, held| {
        workspace_file::save_whole(
            root,
            held,
            json!({
                "version": 3,
                "preferences": {"lastProvider": "claude", "modelByProvider": {}, "reasoningByProvider": {}},
                "fleet": {"computers": [], "environments": [], "accounts": [], "connections": []},
                "conversations": [first.clone()],
            }),
        )
    })
    .unwrap();
    let server = computer_at(two.path(), &relay.url).await;
    sync_until_done(&desktop).await;
    sync_until_done(&server).await;
    let texts = saved_texts(&server);
    let taken: Value = serde_json::from_str(&texts[CHAT]).unwrap();
    assert!(
        json_same(&taken, &first),
        "the relay stores what it was sent"
    );
    // A reply that goes on on one side and a move to History on the other stand everywhere.
    let mut later = first.clone();
    later["messages"][1]["blocks"][0]["text"] = "Working on it".into();
    later["messages"][1]["status"] = "complete".into();
    let mut archived = first.clone();
    archived["archived"] = true.into();
    for (app, chat) in [(&desktop, &later), (&server, &archived)] {
        let mut index = crate::with_workspace(app, workspace_file::read_whole)
            .unwrap()
            .unwrap();
        index.as_object_mut().unwrap().remove("conversations");
        let asked = changes::Asked {
            index,
            order: vec![CHAT.into()],
            changes: vec![
                serde_json::value::to_raw_value(&json!({"id": CHAT, "whole": chat})).unwrap(),
            ],
            staged: None,
            adopted: Vec::new(),
            adopted_meta: None,
        };
        let sync = app.state::<Sync>();
        crate::with_workspace(app, |root, held| {
            changes::change(root, held, asked, Some((&sync, WINDOW)), None)
        })
        .unwrap();
    }
    sync_until_done(&server).await;
    sync_until_done(&desktop).await;
    sync_until_done(&server).await;
    for app in [&desktop, &server] {
        let texts = saved_texts(app);
        assert_eq!(texts.len(), 1);
        let chat: Value = serde_json::from_str(&texts[CHAT]).unwrap();
        assert_eq!(chat["archived"], true);
        assert_eq!(chat["messages"][1]["status"], "complete");
    }
}

/// The app changes a chat it holds itself, as the record of a reply does.
async fn changes_own(app: &App, id: &str, change: impl FnOnce(&mut Value) + Send + 'static) {
    let changed = changes::change_own(app, Some(id), changes::By::App, move |text, _| {
        let mut chat: Value = serde_json::from_str(text).map_err(|_| "Unreadable chat")?;
        change(&mut chat);
        let text = Some(chat.to_string());
        Ok((workspace_file::Edited { text, index: None }, ()))
    });
    assert!(changed.await.unwrap().is_some(), "it holds {id}");
}

/// The chat `id` as this app saved it.
fn saved_chat(app: &App, id: &str) -> Option<Value> {
    let root = app.path().app_local_data_dir().unwrap();
    let Found::Listed(listed) = WORKSPACE.read(&root).unwrap() else {
        return None;
    };
    let entry = listed.chats.iter().find(|chat| chat.id == id)?;
    serde_json::from_str(&WORKSPACE.text(&root, entry).ok()?).ok()
}

/// Waits for what the other apps do meanwhile.
async fn until(what: &str, done: impl Fn() -> bool) {
    let since = std::time::Instant::now();
    while !done() {
        assert!(since.elapsed().as_secs() < 60, "never {what}");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// Messages queued on a laptop for a chat that runs on another computer, each right after the laptop
/// chose another model for the chat, whose reply ends as the message comes, while a third device
/// writes all the time: how many run with the model from before, and how long they take.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts relay/server.ts with node: cargo test -p agent-studio-core messages_queued_elsewhere_run -- --ignored --nocapture"]
async fn messages_queued_elsewhere_run_with_their_model_through_the_real_relay() {
    use crate::sends::{self, tests as stage, tests::CHAT};
    const ROUNDS: usize = 30;
    let relay = RealRelay::start();
    let mut host = stage::Theater::open();
    // So large that its uploads wait for turns.
    let long = stage::said(&"text ".repeat(600_000));
    host.save(&[stage::chat(CHAT, &[long])], |_| {});
    let link = host.app.state::<crate::relay::Relay>();
    link.pair_unsaved(&relay.url, TOKEN, &host.computer)
        .await
        .unwrap();
    sync_until_done(&host.app).await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let laptop = computer_at(one.path(), &relay.url).await;
    sync_until_done(&laptop).await;
    let third = computer_at(two.path(), &relay.url).await;
    sync_until_done(&third).await;
    let small = &numbered(1)[0];
    let busy = small["id"].as_str().unwrap().to_owned();
    crate::with_workspace(&third, |root, held| {
        workspace_file::add(root, held, &busy, small.to_string())
    })
    .unwrap();
    // What went wrong in the polls beside, and how many changes the relay took of the third device.
    let told = Arc::new(StdMutex::new((Vec::new(), 0)));
    let every = |app: &App, wait: u64, writes: Option<String>| {
        let (app, told) = (app.clone(), told.clone());
        tokio::spawn(async move {
            let mut step = 0;
            loop {
                step += 1;
                if let Some(chat) = &writes {
                    changes_own(&app, chat, move |chat| {
                        chat["title"] = format!("Step {step}").into()
                    })
                    .await;
                }
                let polled = poll(&app, writes.is_some()).await;
                // What the relay did not take of a chat is marked again.
                let marks = app.state::<Sync>().marks.lock().unwrap().clone();
                let taken = writes
                    .as_ref()
                    .is_some_and(|chat| marks.chats.is_some_and(|chats| !chats.contains(chat)));
                match polled {
                    Ok(_) => told.lock().unwrap().1 += usize::from(taken),
                    Err(error) => told.lock().unwrap().0.push(error),
                }
                tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            }
        })
    };
    let beside = [
        every(&host.app, 300, None),
        every(&laptop, 300, None),
        every(&third, 700, Some(busy)),
    ];
    sends::keep_sending(&host.app);
    let laptop_id = crate::profiles::installation(&laptop).unwrap().id;
    let (mut wrong, mut took) = (0, Vec::new());
    for round in 0..ROUNDS {
        let new = || uuid::Uuid::new_v4().to_string();
        let ask = json!({
            "conversationId": CHAT, "message": stage::said(&format!("Message {round}")),
            "replyId": new(), "runId": new(),
        });
        let ask = serde_json::from_value(ask).unwrap();
        sends::send(&host.app, host.window(), ask).await.unwrap();
        let played = host.next().await;
        let run = played.request.run_id.clone();
        until("running on the laptop", || {
            let chat = saved_chat(&laptop, CHAT);
            chat.is_some_and(|chat| {
                chat["messages"].as_array().unwrap().last().unwrap()["runId"] == run
            })
        })
        .await;
        let model = ["sonnet", "haiku", "opus"][round % 3];
        let mut next = queue(CHAT)[0].clone();
        next["id"] = new().into();
        next["text"] = format!("Queued {round}").into();
        next["from"] = laptop_id.clone().into();
        let id = next["id"].clone();
        let chosen =
            changes::change_own(&laptop, Some(CHAT), changes::By::App, move |text, index| {
                let mut chat: Value = serde_json::from_str(text).unwrap();
                chat["settings"]["model"] = model.into();
                let now = sends::limits::iso(crate::diagnostics::now_ms() as i64);
                chat["chosenAt"] = now.clone().into();
                next["settings"] = chat["settings"].clone();
                next["chosenAt"] = now.into();
                let mut index = index.clone();
                index.insert("queuedMessages".into(), json!([next]));
                let text = Some(chat.to_string());
                let index = Some(index);
                Ok((workspace_file::Edited { text, index }, ()))
            });
        assert!(chosen.await.unwrap().is_some());
        let since = std::time::Instant::now();
        poll(&laptop, true).await.unwrap();
        until("on the other computer", || {
            json::list_of(host.saved().get("queuedMessages"))
                .iter()
                .any(|message| message["id"] == id)
        })
        .await;
        played.completes();
        let answers = host.next().await;
        took.push(since.elapsed().as_secs_f64());
        wrong += usize::from(answers.request.agent.model != model);
        answers.completes();
        host.ends(CHAT, "complete").await;
    }
    for task in beside {
        task.abort();
    }
    took.sort_by(f64::total_cmp);
    let (errors, writes) = &*told.lock().unwrap();
    eprintln!(
        "{wrong} of {ROUNDS} ran with the model from before; they began after {:.1} s in the middle and {:.1} s at most, beside {writes} writes of the third device",
        took[ROUNDS / 2],
        took[ROUNDS - 1]
    );
    assert_eq!(wrong, 0);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(*writes >= ROUNDS, "the third device wrote {writes} times");
    // Each went once, in its place.
    let asked = host.chat(CHAT)["messages"].as_array().unwrap().clone();
    let asked = asked.iter().filter(|message| message["role"] == "user");
    let asked: Vec<String> = asked.skip(1).map(json::message_text).collect();
    let due = (0..ROUNDS).flat_map(|n| [format!("Message {n}"), format!("Queued {n}")]);
    assert_eq!(asked, due.collect::<Vec<_>>());
}

/// A reply ends on a computer that takes in a large workspace for the first time, while another
/// one writes all the time, as with replies running: that one has the end well before the first has
/// every chat.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts relay/server.ts with node: cargo test -p agent-studio-core a_reply_that_ends_during -- --ignored --nocapture"]
async fn a_reply_that_ends_during_a_first_sync_comes_through_the_real_relay() {
    let relay = RealRelay::start();
    // 180 MB, which the relay sends in six parts or so. The newest holds the reply.
    let mut there = numbered(61);
    for (n, chat) in there.iter_mut().enumerate().skip(1) {
        let id = format!("b0000000-0000-4000-8000-{n:012}");
        chat["messages"] = json!([message(&id, "user", &"text ".repeat(600_000), "complete")]);
    }
    let id_of = |chat: &Value| chat["id"].as_str().unwrap().to_owned();
    let (busy, newest) = (id_of(&there[0]), id_of(&there[60]));
    there[60]["messages"] = json!([
        message(ASK, "user", "Do it", "complete"),
        message(REPLY, "assistant", "Wor", "running"),
    ]);
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desktop = computer_at(one.path(), &relay.url).await;
    let workspace = json!({
        "version": 3,
        "preferences": {"lastProvider": "claude", "modelByProvider": {}, "reasoningByProvider": {}},
        "fleet": {"computers": [], "environments": [], "accounts": [], "connections": []},
        "conversations": there,
    });
    crate::with_workspace(&desktop, |root, held| {
        workspace_file::save_whole(root, held, workspace)
    })
    .unwrap();
    sync_until_done(&desktop).await;
    // The newest is the last the relay heard of.
    changes_own(&desktop, &newest, |chat| chat["title"] = "Newest".into()).await;
    sync_until_done(&desktop).await;
    let laptop = computer_at(two.path(), &relay.url).await;
    for _ in 0..3 {
        poll(&laptop, false).await.unwrap();
        if saved_chat(&laptop, &newest).is_some() {
            break;
        }
    }
    let writer = tokio::spawn({
        let desktop = desktop.clone();
        async move {
            let mut step = 0;
            loop {
                step += 1;
                changes_own(&desktop, &busy, move |chat| {
                    chat["title"] = format!("Step {step}").into()
                })
                .await;
                poll(&desktop, true).await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    });
    changes_own(&laptop, &newest, |chat| {
        chat["messages"][1] = message(REPLY, "assistant", "Working on it. Done.", "complete");
    })
    .await;
    let ended = std::time::Instant::now();
    let arrives = tokio::spawn({
        let desktop = desktop.clone();
        async move {
            let there = || saved_chat(&desktop, &newest).unwrap()["messages"][1]["status"].clone();
            while there() != "complete" {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            ended.elapsed()
        }
    });
    let polls = sync_until_done(&laptop).await;
    let synced = ended.elapsed();
    // It polls on for a while, as every app does, should the end not be there by then.
    for _ in 0..10 {
        if arrives.is_finished() {
            break;
        }
        poll(&laptop, false).await.unwrap();
        tokio::time::sleep(POLL_EVERY).await;
    }
    writer.abort();
    assert!(arrives.is_finished(), "the end never came");
    let arrived = arrives.await.unwrap();
    eprintln!("the end came after {arrived:?}, and every chat after {synced:?} in {polls} polls");
    assert!(arrived < synced / 2, "{arrived:?} of {synced:?}");
    assert_eq!(saved_texts(&laptop).len(), 61);
    assert_eq!(saved_texts(&desktop).len(), 61);
}

/// A copy of real chats, as this computer's app holds them, taken in whole by a computer that
/// never synced, through the real relay: `RELAY_SYNC_REAL=<a copy of app data, its chats/,
/// workspace.json and images/> cargo test --release -p agent-studio-core real_chats_sync --
/// --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "syncs a copy of real chats from RELAY_SYNC_REAL through relay/server.ts"]
async fn real_chats_sync_whole_to_a_new_computer() {
    let Ok(real) = std::env::var("RELAY_SYNC_REAL") else {
        return;
    };
    let relay = RealRelay::start();
    // The copy, without its own checkpoint, which names another relay anyway.
    let copy = tempfile::tempdir().unwrap();
    let list = "workspace.json";
    std::fs::copy(Path::new(&real).join(list), copy.path().join(list)).unwrap();
    for folder in ["chats", "images"] {
        let target = copy.path().join(folder);
        std::fs::create_dir_all(&target).unwrap();
        for entry in std::fs::read_dir(Path::new(&real).join(folder))
            .unwrap()
            .flatten()
        {
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
    let empty = tempfile::tempdir().unwrap();
    let desktop = computer_at(copy.path(), &relay.url).await;
    let before = saved_texts(&desktop);
    let started = std::time::Instant::now();
    let polls = sync_until_done(&desktop).await;
    eprintln!(
        "{} chats published in {polls} polls, {:?}",
        before.len(),
        started.elapsed()
    );
    // Publishing changed none of them here.
    assert_eq!(
        saved_texts(&desktop),
        before,
        "the copy's chats stay as they were"
    );
    let other = computer_at(empty.path(), &relay.url).await;
    let started = std::time::Instant::now();
    let polls = sync_until_done(&other).await;
    eprintln!(
        "taken in by a new computer in {polls} polls, {:?}",
        started.elapsed()
    );
    let taken = saved_texts(&other);
    assert_eq!(taken.len(), before.len(), "every chat, and no copy of one");
    let mut differing = Vec::new();
    for (id, text) in &before {
        let (Ok(mine), Some(Ok(theirs))) = (
            serde_json::from_str::<Value>(text),
            taken.get(id).map(|t| serde_json::from_str::<Value>(t)),
        ) else {
            differing.push(id.clone());
            continue;
        };
        if !json_same(&mine, &theirs) {
            differing.push(id.clone());
        }
    }
    assert!(
        differing.is_empty(),
        "{} chats differ: {:?}",
        differing.len(),
        &differing[..differing.len().min(10)]
    );
    // Both computers poll again and find nothing to do.
    for app in [&desktop, &other] {
        let outcome = poll(app, false).await.unwrap();
        assert!(outcome.changed.is_empty() && outcome.removed.is_empty() && outcome.left == 0);
    }
}

/// Copies a folder of the real data, files alone.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

/// The first start of this version on a computer whose window synced its chats: the app resumes
/// from the checkpoint the window wrote, against a relay holding what that checkpoint names at the
/// revisions it names, and reads none of it again, removes nothing on either side and sends only
/// what changed here since: `RELAY_SYNC_REAL=<a copy of app data with workspace.json, chats/,
/// images/, sync-state.json and sync-chats/> cargo test --release -p agent-studio-core
/// real_checkpoint -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "resumes the sync of a copy of real chats from RELAY_SYNC_REAL from its own checkpoint"]
async fn a_real_checkpoint_the_window_wrote_resumes_the_sync() {
    let Ok(real) = std::env::var("RELAY_SYNC_REAL") else {
        return;
    };
    let real = Path::new(&real);
    let copy = tempfile::tempdir().unwrap();
    let root = copy.path();
    for file in ["workspace.json", "sync-state.json"] {
        std::fs::copy(real.join(file), root.join(file)).unwrap();
    }
    for folder in ["chats", "images", "sync-chats"] {
        copy_folder(&real.join(folder), &root.join(folder));
    }
    let relay = Relay::start().await;
    // The relay holds what the checkpoint does, at its revisions.
    let Found::Listed(checkpoint) = CHECKPOINT.read(root).unwrap() else {
        panic!("a listed checkpoint");
    };
    let revisions = checkpoint.rest["revisions"].clone();
    {
        let mut held = relay.held.lock().unwrap();
        held.revision = revisions["revision"].as_u64().unwrap();
        held.meta_revision = revisions["metaRevision"].as_u64().unwrap();
        held.meta = checkpoint.rest["base"].as_object().unwrap().clone();
        for entry in &checkpoint.chats {
            let text = CHECKPOINT.text(root, entry).unwrap();
            let revision = revisions["chats"][&entry.id].as_u64().unwrap();
            held.chats.insert(
                entry.id.clone(),
                (revision, serde_json::from_str(&text).unwrap()),
            );
        }
    }
    // The checkpoint names the relay the copy synced with, and now this one.
    let path = root.join("sync-state.json");
    let mut list: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    list["rest"]["url"] = relay.url.trim_end_matches('/').into();
    list["rest"]["instanceId"] = INSTANCE.into();
    // Written as the app writes a list, its version first, which tells it from a whole file.
    let mut text = format!(
        r#"{{"version":{},"saves":{},"chats":{}"#,
        list["version"], list["saves"], list["chats"]
    );
    if let Some(missing) = list.get("missing") {
        text.push_str(&format!(r#","missing":{missing}"#));
    }
    text.push_str(&format!(r#","rest":{}}}"#, list["rest"]));
    std::fs::write(&path, text).unwrap();
    assert!(matches!(CHECKPOINT.read(root).unwrap(), Found::Listed(_)));
    let Found::Listed(here) = WORKSPACE.read(root).unwrap() else {
        panic!("a listed workspace");
    };
    let unsynced: HashSet<String> =
        workspace_file::unsynced(root, &here.chats, &checkpoint.chats, &Default::default())
            .into_iter()
            .collect();
    let desktop = computer_at(root, &relay.url).await;
    let before = saved_texts(&desktop);
    let started = std::time::Instant::now();
    let polls = sync_until_done(&desktop).await;
    let after = saved_texts(&desktop);
    let rewritten = before
        .iter()
        .filter(|(id, text)| after.get(*id) != Some(*text))
        .count();
    {
        let held = relay.held.lock().unwrap();
        eprintln!(
        "{} chats resumed in {polls} polls, {:?}: {} changed here since the checkpoint, {} sent, {} asked for, {} removed there, {} saved again here, {} new here, {} manifests",
        before.len(),
        started.elapsed(),
        unsynced.len(),
        held.sent.len(),
        held.asked.len(),
        held.removed.len(),
        rewritten,
        after.len() - before.len().min(after.len()),
        held.manifests,
    );
        assert!(held.removed.is_empty(), "nothing removed from the relay");
        assert!(
            before.keys().all(|id| after.contains_key(id)),
            "nothing removed here"
        );
        assert!(
            held.asked.is_empty(),
            "nothing the checkpoint holds read again"
        );
        assert!(
            held.sent.iter().all(|id| unsynced.contains(id)),
            "only what changed here since the checkpoint sent"
        );
        assert!(
            checkpoint
                .chats
                .iter()
                .all(|entry| held.chats.contains_key(&entry.id)),
            "every chat still on the relay"
        );
    }
    // And a poll after finds nothing to do.
    let outcome = poll(&desktop, false).await.unwrap();
    assert!(outcome.changed.is_empty() && outcome.removed.is_empty() && outcome.left == 0);
}
