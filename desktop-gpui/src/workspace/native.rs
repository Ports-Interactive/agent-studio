//! Desktop transport. Initial reads, provider calls and writes never run on the GPUI thread.
use super::{Opened, Signal};
use async_channel::Sender;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::mpsc, thread};
#[cfg(test)]
use studio_domain::Fleet;
use studio_domain::{Drafts, Event as RunEvent, Patch, PatchWriter, Run, millis};
use studio_host::{Client, Reply};
pub(super) use studio_service::storage::call;
use studio_service::storage::{CLOSED, install, read_workspace, recover, save, saved_chat};
#[cfg(test)]
use studio_service::storage::{missed_replies, owned_here};

pub struct Native {
    pub client: Client,
    pub server: bool,
    pub start_id: Option<String>,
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
struct Startup {
    window: Opened,
    incoming: mpsc::Receiver<(String, Value)>,
    missed: Vec<Value>,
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
            let signal = if name == studio_host::TRANSFER_EVENT {
                let Ok(notice) = serde_json::from_value(value) else {
                    continue;
                };
                Signal::Transfer(Box::new(notice))
            } else {
                Signal::App(name, value)
            };
            if tx.try_send(signal).is_err() {
                return;
            }
        }
        emit(&tx, Signal::Disconnected);
    }
    pub(super) fn reconnect(&self, environment: String) -> Result<(), String> {
        let client = self.client.clone();
        let tx = self.events.clone();
        worker("host-recovery", move || {
            match client.reconnect_desktop(&environment) {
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
        let incoming = client.desktop_events()?;
        let installation = call(&client, "get_installation", json!({}))?;
        let (mut store, index) = read_workspace(&client)?;
        let warning = index.warning();
        let environment_id = install(&mut store, &installation)?;
        let server = installation["server"].as_bool().unwrap_or(false);
        let (follow, missed) = recover(&mut store, &client, &environment_id, server)?;
        let start_id = if server {
            None
        } else {
            let session = call(&client, "app_session", json!({}))?;
            store.desktop_session(&environment_id, &session)?;
            session["id"].as_str().map(str::to_owned)
        };
        let drafts = Drafts::open(call(&client, "load_drafts", json!({}))?, millis())?;
        let (writes, queue) = mpsc::channel();
        let window = super::window::WindowLink::start(path, &client, &events)?;
        index.reconcile(&client, &store);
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
            start_id,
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
                            let event = RunEvent::from_wire(value);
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
