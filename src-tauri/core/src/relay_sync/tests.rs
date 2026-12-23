//! Two computers' apps syncing their chats through a relay with no window at all, as a server
//! will (docs/RUST-MIGRATION.md, ticket 3): what one saves reaches the other, a reply going on
//! makes no conflict copy, edits on both sides keep both, and a deletion goes everywhere.
//!
//! The relay here answers the routes the sync uses as relay/server.ts does: revisions that move
//! with each upload, an upload refused when another came first, chats in the order asked for. So it
//! does those of the devices' presence and requests, for the tests of devices.rs.
use super::*;
use crate::chat_files::{Found, CHECKPOINT, WORKSPACE};
use crate::{chats as changes, workspace_file};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) const TOKEN: &str = "a-pairing-key-of-at-least-32-characters";
/// The interface the tests change chats from, as the desktop window does.
const WINDOW: u64 = 1;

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
    /// Another device's upload lands just before the next one.
    race: bool,
    /// The chats asked for, sent and removed, and the manifests read.
    asked: Vec<String>,
    sent: Vec<String>,
    removed: Vec<String>,
    manifests: usize,
}

/// A relay with the routes the sync speaks.
pub(crate) struct Relay {
    pub url: String,
    pub held: Arc<StdMutex<Held>>,
}

impl Relay {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://127.0.0.1:{}/",
            listener.local_addr().unwrap().port()
        );
        let held = Arc::new(StdMutex::new(Held {
            meta: json!({"fleet": {"computers": [], "environments": [], "accounts": [], "connections": []}})
                .as_object()
                .unwrap()
                .clone(),
            ..Held::default()
        }));
        let state = held.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let state = state.clone();
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let mut buffer = [0u8; 65536];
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
                    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
                    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                    if state.lock().unwrap().down {
                        return;
                    }
                    while path == "/v1/state/revision" && state.lock().unwrap().slow {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    }
                    let actor = head
                        .lines()
                        .find_map(|line| line.strip_prefix("x-environment-id: "))
                        .unwrap_or_default();
                    let routed = workflows(&state, method, path, &body)
                        .or_else(|| devices(&state, actor, method, path, &body));
                    let (status, answer) = match routed {
                        Some(answer) => answer,
                        None => answer(&state, method, path, body),
                    };
                    let text = answer.to_string();
                    let response = format!(
                        "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                        text.len()
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self { url, held }
    }
    pub fn chat(&self, id: &str) -> Option<Value> {
        self.held
            .lock()
            .unwrap()
            .chats
            .get(id)
            .map(|(_, chat)| chat.clone())
    }
    /// The computers and accounts the workspace holds.
    pub fn keep_fleet(&self, fleet: Value) {
        let mut held = self.held.lock().unwrap();
        held.revision += 1;
        held.meta_revision = held.revision;
        held.meta.insert("fleet".into(), fleet);
    }
    /// Another device publishes a chat, or lets one go.
    pub fn publish(&self, chat: Value) {
        let mut held = self.held.lock().unwrap();
        held.revision += 1;
        let revision = held.revision;
        let id = chat["id"].as_str().unwrap().to_owned();
        held.chats.insert(id, (revision, chat));
    }
    pub fn forget(&self, id: &str) {
        let mut held = self.held.lock().unwrap();
        held.revision += 1;
        held.chats.remove(id);
    }
    pub fn job(&self, id: &str) -> Value {
        self.held.lock().unwrap().jobs[id].clone()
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
            let peers = held.peers.values().map(|(peer, _)| {
                let mut peer = peer.clone();
                peer["online"] = true.into();
                peer["seenAt"] = 1.into();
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
                return Some((404, json!({"error": "Request is no longer available."})));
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

fn manifest(held: &Held) -> Value {
    let chats: Map<String, Value> = held
        .chats
        .iter()
        .map(|(id, (revision, _))| (id.clone(), json!(revision)))
        .collect();
    json!({"instanceId": INSTANCE, "revision": held.revision, "metaRevision": held.meta_revision, "chats": chats})
}

fn answer(state: &StdMutex<Held>, method: &str, path: &str, body: Value) -> (u16, Value) {
    let mut held = state.lock().unwrap();
    match (method, path) {
        ("GET", "/v1/state/revision") => {
            let mut answer = json!({"instanceId": INSTANCE, "workspaceId": "owner", "revision": held.revision, "images": 1, "light": 1, "pages": 1});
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
            (200, manifest(&held))
        }
        ("GET", "/v1/state/meta") => {
            let mut answer = manifest(&held);
            answer["meta"] = Value::Object(held.meta.clone());
            (200, answer)
        }
        ("POST", "/v1/state/chats") => {
            let mut answer = manifest(&held);
            let revisions = answer["chats"].clone();
            answer.as_object_mut().unwrap().remove("chats");
            answer["chatRevisions"] = revisions;
            answer["rest"] = json!([]);
            for id in body["ids"].as_array().into_iter().flatten() {
                held.asked.push(id.as_str().unwrap_or("").to_owned());
            }
            let chats: Vec<Value> = body["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| held.chats.get(id.as_str()?).map(|(_, chat)| chat.clone()))
                .collect();
            answer["chats"] = Value::Array(chats);
            (200, answer)
        }
        ("POST", "/v1/state/patch") => {
            if std::mem::take(&mut held.race) {
                held.revision += 1;
            }
            if body["revision"].as_u64() != Some(held.revision) {
                held.refused += 1;
                return (409, manifest(&held));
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
                held.chats.insert(id, (revision, chat.clone()));
            }
            for id in body["remove"].as_array().into_iter().flatten() {
                held.removed.push(id.as_str().unwrap().to_owned());
                held.chats.remove(id.as_str().unwrap());
            }
            (200, manifest(&held))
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
    /// The workspace beside its conversations.
    fn index(&self) -> Value {
        let mut index = crate::with_workspace(&self.app, workspace_file::read_whole)
            .unwrap()
            .unwrap();
        index.as_object_mut().unwrap().remove("conversations");
        index
    }
    /// Asks for these changes of conversations as its window does, which names no others.
    fn ask(&self, index: Value, asked: &[Value]) -> Result<changes::Changed, String> {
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
            adopted_meta: false,
        };
        let sync = self.app.state::<Sync>();
        crate::with_workspace(&self.app, |root, held| {
            changes::change(root, held, asked, Some((&sync, WINDOW)), None)
        })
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
async fn an_upload_refused_for_another_devices_goes_out_with_the_next_poll() {
    let relay = Relay::start().await;
    let first = chat(
        CHAT,
        "Plan",
        vec![message(ASK, "user", "Do it", "complete")],
    );
    let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
    desktop.sync_all().await;
    // Another device writes between this computer's read and its upload.
    let mut changed = first.clone();
    changed["title"] = "Mine".into();
    desktop.change(std::slice::from_ref(&changed));
    relay.held.lock().unwrap().race = true;
    let refused = desktop.sync().await;
    assert!(refused.changed.is_empty());
    assert_eq!(relay.held.lock().unwrap().refused, 1);
    assert_eq!(relay.chat(CHAT).unwrap()["title"], "Plan");
    // The next poll reads what that device stored and sends the change again.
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
    child: std::process::Child,
    _data: tempfile::TempDir,
}

impl RealRelay {
    pub fn start() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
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
        let mut child = std::process::Command::new("node")
            .arg("relay/start.ts")
            .current_dir(&root)
            .env("AGENT_STUDIO_RELAY_TOKEN", TOKEN)
            .env("AGENT_STUDIO_RELAY_PORT", port.to_string())
            .env("AGENT_STUDIO_RELAY_DATA", data.path().join("relay"))
            .env("AGENT_STUDIO_WEB_DIR", &web)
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
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            child,
            _data: data,
        }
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
            adopted_meta: false,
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
    let unsynced: HashSet<String> = workspace_file::unsynced(root, &here.chats, &checkpoint.chats)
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
