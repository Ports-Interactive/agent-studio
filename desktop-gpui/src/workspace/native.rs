//! Desktop transport. Initial reads, provider calls and writes never run on the GPUI thread.
use super::{Opened, Signal};
use async_channel::Sender;
use serde_json::{Value, json};
use std::{collections::HashSet, path::PathBuf, sync::mpsc, thread};
use studio_domain::{
    Chat, Computer, Drafts, Environment, Fields, Fleet, Meta, Patch, PatchWriter, Properties, Run,
    Store, decode, millis, uuid,
};
use studio_host::{Client, Reply};

const CLOSED: &str = "The Agent Studio host stopped answering.";
const BATCH_BYTES: u64 = 16 * 1024 * 1024;

pub struct Native {
    pub client: Client,
    pub server: bool,
    pub window: super::window::WindowLink,
    writes: mpsc::Sender<Write>,
    events: Sender<Signal>,
}

enum Write {
    Save(Patch),
    Drafts(Drafts),
    Close,
}

fn emit(tx: &Sender<Signal>, signal: Signal) {
    let _ = tx.try_send(signal);
}
/// Only the opt-in test build can start an isolated terminal login check.
pub(super) fn installed_verification() -> Option<&'static str> {
    static FLAG: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FLAG.get_or_init(|| {
        if cfg!(feature = "verify-installed") {
            std::env::var("STUDIO_GPUI_VERIFY_INSTALLED").ok()
        } else {
            None
        }
    })
    .as_deref()
}
pub(super) fn call(client: &Client, name: &str, args: Value) -> Result<Value, String> {
    for reply in client.request(name, args) {
        if let Reply::Done(result) = reply {
            return result;
        }
    }
    Err(CLOSED.into())
}

struct Startup {
    window: Opened,
    incoming: mpsc::Receiver<(String, Value)>,
    missed: Vec<Value>,
}

// A parked process may have received mail while this window was reloading.
// Attach recorded turns in conversation order first, then deliver just the
// unrecorded turns through the same ownership checks as a new host event.
fn missed_replies(runs: Value, followed: &[String]) -> Vec<Value> {
    let Value::Array(items) = runs else {
        return vec![];
    };
    let known = followed.iter().map(String::as_str).collect::<HashSet<_>>();
    items
        .into_iter()
        .filter(|run| {
            run["job"] != true
                && (run["peer"].is_object() || run["report"].is_object())
                && run["conversationId"].is_string()
                && run["runId"].as_str().is_some_and(|id| !known.contains(id))
        })
        .collect()
}
// A local restart interrupts detached local turns, including v1/v2 workspaces
// from before connection ids existed. Preserve replies owned by another host.
// Only the historical message knows which connection issued this reply. A
// folder's execution environment can differ from the folder's own environment.
fn owned_here(
    fleet: &Fleet,
    environment: &str,
    server: bool,
    connection: Option<&str>,
    location: Option<&str>,
    fallback: Option<&str>,
) -> bool {
    let target = |id| fleet.connection(id).map(|c| c.environment_id.as_str());
    let owner = connection
        .and_then(target)
        .or(location)
        .or_else(|| fallback.and_then(target));
    match owner.and_then(|id| fleet.environment(id)) {
        Some(owner) => fleet.host_of(&owner.id) == environment,
        None => !server,
    }
}

fn recover(
    store: &mut Store,
    host: &Client,
    environment: &str,
    server: bool,
) -> Result<(Vec<String>, Vec<Value>), String> {
    let runs = call(host, "live_runs", json!({}))?;
    let attached: HashSet<(&str, &str)> = runs
        .as_array()
        .ok_or("Invalid reply feed.")?
        .iter()
        .filter_map(|run| Some((run["conversationId"].as_str()?, run["runId"].as_str()?)))
        .collect();
    let pending = store
        .chats()
        .filter(|c| c.string("titleStatus") == "pending" || c.running().is_some())
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let mut follow = Vec::new();
    let meta = store.meta.clone();
    for id in pending {
        let mut chat = store.get(&id).expect("pending").clone();
        let fallback = chat.settings.connection_id.clone();
        let location = chat.location.as_ref().map(|l| l.target().to_owned());
        let changed = chat.recover(|message| {
            let connection = message
                .settings
                .as_ref()
                .and_then(|s| s.connection_id.as_deref());
            owned_here(
                &meta.fleet,
                environment,
                server,
                connection,
                location.as_deref(),
                fallback.as_deref(),
            ) && !message
                .run_id
                .as_deref()
                .is_some_and(|run| attached.contains(&(id.as_str(), run)))
        });
        if changed {
            if chat.running().is_none() {
                store.hold(&id);
            }
            *store.edit(&id).expect("pending") = chat;
        }
        let active = store
            .get(&id)
            .expect("pending")
            .messages
            .iter()
            .filter(|m| m.running())
            .filter_map(|m| m.run_id.clone())
            .collect::<Vec<_>>();
        for run in active {
            if attached.contains(&(id.as_str(), &run)) {
                if store.is_light(&id) {
                    store.hydrate(saved_chat(host, &id)?)?;
                }
                store.follow(&id, &run)?;
                follow.push(run);
            }
        }
    }
    let missed = missed_replies(runs, &follow);
    Ok((follow, missed))
}

fn saved_chat(client: &Client, id: &str) -> Result<Chat, String> {
    let mut values = call(client, "read_saved_chats", json!({"ids":[id]}))?;
    let value = values.get_mut(0).ok_or("Saved chat unavailable.")?.take();
    let chat: Chat = decode(value)?;
    if chat.id != id {
        return Err("Saved conversation changed.".into());
    }
    chat.validate()?;
    Ok(chat)
}

fn read_workspace(client: &Client) -> Result<(Store, Option<String>), String> {
    let mut file = call(client, "open_workspace", json!({}))?;
    if file.get("fresh").is_some() {
        return Ok((Store::default(), None));
    }
    if let Some(whole) = file.get_mut("whole") {
        if whole.is_null() {
            return Ok((Store::default(), None));
        }
        let mut workspace = Store::open(whole.take())?;
        workspace.mark_all();
        return Ok((workspace, None));
    }
    let parts = file
        .get_mut("parts")
        .ok_or("Unrecognized workspace response.")?;
    let meta: Meta = decode(parts["rest"].take())?;
    let mut store = Store::from_meta(meta)?;
    let records: Vec<(String, u64)> = decode(parts["chats"].take())?;
    let light = parts["light"] == true;
    let mut start = 0;
    while start < records.len() {
        // Batches control temporary copies, never the size or number of chats.
        let mut end = start;
        let mut bytes = 0u64;
        while end < records.len()
            && (start == end || bytes.saturating_add(records[end].1) <= BATCH_BYTES)
        {
            bytes = bytes.saturating_add(records[end].1);
            end += 1;
        }
        let ids = records[start..end]
            .iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        let mut list = call(
            client,
            "read_workspace_chats",
            json!({"read":parts["read"],"ids":ids,"light":light}),
        )?;
        let rows = list
            .as_array_mut()
            .filter(|r| r.len() == ids.len())
            .ok_or("The saved chat list changed. Reload the workspace.")?;
        for (mut row, expected) in rows.drain(..).zip(ids) {
            let (chat, kept): (Chat, Vec<String>) = if light {
                (decode(row["chat"].take())?, decode(row["kept"].take())?)
            } else {
                (decode(row)?, Vec::new())
            };
            if &chat.id != expected {
                return Err("The saved chat order changed.".into());
            }
            store.load(chat, kept)?;
        }
        start = end;
    }
    let warning = parts["lost"]
        .as_u64()
        .filter(|n| *n > 0)
        .map(|n| format!("{n} missing chats. Check the disk and sync checkpoint."));
    Ok((store, warning))
}

fn install(store: &mut Store, record: &Value) -> Result<String, String> {
    let id = record["id"].as_str().ok_or("Missing installation ID.")?;
    let computer = record["computerId"]
        .as_str()
        .ok_or("Missing computer ID.")?;
    uuid(id)?;
    uuid(computer)?;
    let name = record["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .unwrap_or("This computer");
    let platform = record["platform"].as_str().ok_or("Missing platform.")?;
    if !store.meta.fleet.computers.iter().any(|c| c.id == computer) {
        store.meta_mut().fleet.computers.push(Computer {
            id: computer.into(),
            name: name.into(),
            extra: Fields::new(),
        });
    }
    if let Some(env) = store.meta.fleet.environment(id) {
        if env.computer_id != computer || env.platform != platform {
            return Err("This installation belongs to a different computer.".into());
        }
    } else {
        let mut extra = Fields::new();
        if let Some(distribution) = record.get("distribution") {
            extra.insert("distribution".into(), distribution.clone());
        }
        store.meta_mut().fleet.environments.push(Environment {
            id: id.into(),
            name: name.into(),
            computer_id: computer.into(),
            platform: platform.into(),
            extra,
        });
    }
    Ok(id.to_owned())
}

fn save(client: &Client, writer: &mut PatchWriter, patch: &Patch) -> Result<(), String> {
    writer.encode(patch, BATCH_BYTES as usize, |name, bytes| {
        for reply in client.request_json(name, bytes) {
            if let Reply::Done(result) = reply {
                return result.map(|_| ());
            }
        }
        Err(CLOSED.into())
    })
}

pub(super) fn worker(name: &str, run: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name(format!("studio-{name}"))
        .spawn(run)
        .map(|_| ())
        .map_err(|e| format!("Cannot start {name}. {e}"))
}

impl Native {
    pub fn start(tx: Sender<Signal>) -> Result<(), String> {
        worker("host-events", move || {
            let start = match Self::open(tx.clone()) {
                Ok(start) => start,
                Err(e) => {
                    emit(&tx, Signal::Opened(Err(e)));
                    return;
                }
            };
            // Subscribe as soon as the client exists, but use one sender for
            // these notifications. No host event may precede its workspace.
            emit(&tx, Signal::Opened(Ok(Box::new(start.window))));
            for item in start.missed {
                emit(&tx, Signal::App("studio-peer-reply".into(), item));
            }
            Self::forward(tx, start.incoming);
        })
    }
    fn forward(tx: Sender<Signal>, incoming: mpsc::Receiver<(String, Value)>) {
        for (name, value) in incoming {
            if tx.try_send(Signal::App(name, value)).is_err() {
                return;
            }
        }
        emit(&tx, Signal::Disconnected);
    }
    pub(super) fn reconnect(&self, environment: String) -> Result<(), String> {
        let client = self.client.clone();
        let tx = self.events.clone();
        worker("host-recovery", move || {
            match client.reconnect(&environment) {
                Ok(events) => {
                    emit(&tx, Signal::Reconnected(Ok(())));
                    Self::forward(tx, events);
                }
                Err(e) => emit(&tx, Signal::Reconnected(Err(e))),
            }
        })
    }
    fn open(events: Sender<Signal>) -> Result<Startup, String> {
        let path =
            crate::profile_dir().ok_or("Set a separate Agent Studio 2.0 profile directory.")?;
        let installed = installed_verification();
        let client = match std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR") {
            Some(_) if installed.is_some() => return Err("Choose one verification mode.".into()),
            Some(directory) if std::env::var_os("STUDIO_GPUI_PROFILE").is_some() => {
                Client::start_with_cli_dir(path, &PathBuf::from(directory))?
            }
            Some(_) => return Err("Choose a new profile directory for provider fixtures.".into()),
            None if installed.is_some() => {
                let provider = installed.unwrap_or_default();
                if std::env::var_os("STUDIO_GPUI_PROFILE").is_none()
                    || !matches!(provider, "codex" | "claude" | "gemini")
                {
                    return Err("Use one provider and a fresh test profile.".into());
                }
                let client = Client::start_with_installed_clis(path)?;
                let existing = call(&client, "load_workspace", json!({}))?;
                if existing.is_null() {
                    call(
                        &client,
                        "prepare_installed_workspace",
                        json!({"providers":[provider]}),
                    )?;
                } else if existing["fleet"]["accounts"]
                    .as_array()
                    .is_none_or(|a| a.len() != 1 || a[0]["provider"] != provider)
                {
                    return Err("Use the provider that created this test profile.".into());
                }
                client
            }
            None => Client::start(path)?,
        };
        let opened = Self::initialize(events, path, client.clone());
        if opened.is_err() {
            // Retry must not race the old profile writer on its way out.
            client.shutdown();
        }
        opened
    }
    fn initialize(
        events: Sender<Signal>,
        path: &std::path::Path,
        client: Client,
    ) -> Result<Startup, String> {
        let incoming = client.events();
        let installation = call(&client, "get_installation", json!({}))?;
        let (mut store, warning) = read_workspace(&client)?;
        let environment_id = install(&mut store, &installation)?;
        let server = installation["server"].as_bool().unwrap_or(false);
        let (follow, missed) = recover(&mut store, &client, &environment_id, server)?;
        if !server {
            store.desktop_session(&environment_id, &call(&client, "app_session", json!({}))?)?;
        }
        let drafts = Drafts::open(call(&client, "load_drafts", json!({}))?, millis())?;
        let (writes, queue) = mpsc::channel();
        let window = super::window::WindowLink::start(path, &client, &events)?;
        let shell = window.shell.clone();
        let writer = client.clone();
        let tx = events.clone();
        worker("persistence", move || {
            let mut encoder = PatchWriter::default();
            for write in queue {
                match write {
                    Write::Save(patch) => {
                        let revision = patch.revision;
                        emit(
                            &tx,
                            Signal::Saved(revision, save(&writer, &mut encoder, &patch)),
                        );
                    }
                    Write::Drafts(drafts) => {
                        let mut args = json!({});
                        args["drafts"] = drafts.saved(millis());
                        emit(
                            &tx,
                            Signal::DraftsSaved(
                                drafts.revision(),
                                call(&writer, "save_drafts", args).map(|_| ()),
                            ),
                        );
                    }
                    Write::Close => break,
                }
            }
            shell.shutdown();
            writer.shutdown();
            emit(&tx, Signal::Closed);
        })?;
        let native = Self {
            server,
            client,
            window,
            writes,
            events,
        };
        Ok(Startup {
            incoming,
            missed,
            window: Opened {
                store,
                drafts,
                environment_id,
                follow,
                warning,
                native,
            },
        })
    }
    pub fn save(&self, patch: Patch) -> Result<(), String> {
        self.writes
            .send(Write::Save(patch))
            .map_err(|_| CLOSED.into())
    }
    pub fn drafts(&self, drafts: Drafts) -> Result<(), String> {
        self.writes
            .send(Write::Drafts(drafts))
            .map_err(|_| CLOSED.into())
    }
    pub fn close(&self) -> Result<(), String> {
        self.writes.send(Write::Close).map_err(|_| CLOSED.into())
    }
    pub fn read(&self, id: String) -> Result<(), String> {
        let host = self.client.clone();
        let events = self.events.clone();
        worker("retrieve", move || {
            let result = saved_chat(&host, &id);
            emit(&events, Signal::Full(id, result.map(Box::new)));
        })
    }
    pub fn request(&self, ticket: String, method: &str, args: Value) -> Result<(), String> {
        let channel = self.client.request(method, args);
        let events = self.events.clone();
        worker("response", move || {
            for reply in channel {
                match reply {
                    Reply::Event(data) => emit(&events, Signal::App(ticket.clone(), data)),
                    Reply::Done(result) => {
                        emit(&events, Signal::Result(ticket, result));
                        return;
                    }
                }
            }
            emit(&events, Signal::Result(ticket, Err(CLOSED.into())));
        })
    }
    pub fn run(&self, run_id: String, prepared: Option<Run>) -> Result<(), String> {
        // Preparing an oversized conversation can outlive a failed host.
        // Binding now prevents that call reaching a replacement child.
        let client = self.client.port();
        let events = self.events.clone();
        worker("reply", move || {
            let result = (|| {
                let channel = if let Some(run) = prepared {
                    let args = run.args()?;
                    let input = args["request"]["messages"]
                        .as_array()
                        .ok_or("Missing conversation history.")?;
                    let estimate =
                        studio_domain::estimated_tokens(&run.chat.settings.instructions, input);
                    emit(&events, Signal::Estimate(run_id.clone(), estimate));
                    client.request("run_agent", args)
                } else {
                    client.request("follow_run", json!({"runId":run_id}))
                };
                for reply in channel {
                    match reply {
                        Reply::Event(value) => {
                            let event = decode(value);
                            if events.try_send(Signal::Run(run_id.clone(), event)).is_err() {
                                return Err(CLOSED.into());
                            }
                        }
                        Reply::Done(result) => return result,
                    }
                }
                Err(CLOSED.into())
            })();
            emit(&events, Signal::Finished(run_id, result));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Fleet, missed_replies, owned_here};
    use serde_json::json;

    #[test]
    fn restart_recovers_orphans_without_ending_another_hosts_work() {
        let fleet: Fleet = serde_json::from_value(json!({
            "computers": [], "accounts": [],
            "environments": [
                {"id":"here","name":"Local","computerId":"this","platform":"windows"},
                {"id":"wsl","name":"Linux","computerId":"this","platform":"wsl","discoveredOn":"here"},
                {"id":"away","name":"Remote","computerId":"other","platform":"linux"}
            ],
            "connections": [
                {"id":"local","environmentId":"wsl","accountId":"a","profile":"cli"},
                {"id":"remote","environmentId":"away","accountId":"a","profile":"cli"}
            ]
        })).unwrap();
        assert!(owned_here(&fleet, "here", false, None, None, None));
        assert!(!owned_here(&fleet, "here", true, None, None, None));
        for server in [false, true] {
            let local = |connection, location, next| {
                owned_here(&fleet, "here", server, connection, location, next)
            };
            assert!(local(Some("local"), Some("away"), Some("remote")));
            assert!(!local(Some("remote"), Some("here"), Some("local")));
            assert!(local(Some("deleted"), Some("wsl"), None));
            assert!(!local(None, Some("away"), Some("local")));
            assert!(!local(None, None, Some("remote")));
        }
    }

    #[test]
    fn replays_missed_peer_and_report_in_arrival_order_only() {
        let peer = json!({"runId":"new","conversationId":"c","peer":{"text":"mail"}});
        let report = json!({"runId":"later","conversationId":"c","report":{"text":"done"}});
        let items = json!([
            {"runId":"known","conversationId":"c","peer":{}},
            peer,
            {"runId":"normal","conversationId":"c"},
            {"runId":"job","job":true,"conversationId":"c","peer":{}},
            {"runId":"missing","peer":{}},
            report,
        ]);
        assert_eq!(missed_replies(items, &["known".into()]), vec![peer, report]);
    }
}
