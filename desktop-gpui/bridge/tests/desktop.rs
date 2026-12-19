//! A synthetic desktop consumer of the public GPUI API. Only the test executable
//! can be the Codex fixture. Host processes use an exclusively owned profile.
#[cfg(target_family = "wasm")]
fn main() {}
#[cfg(not(target_family = "wasm"))]
#[rustfmt::skip]
#[path = "../../host/tests/support/mod.rs"]
mod support;
#[cfg(not(target_family = "wasm"))]
use platform::*;
#[cfg(not(target_family = "wasm"))]
fn id() -> String {
    studio_domain::new_id()
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    if support::fixture(|_, _| panic!("terminal profile in isolated relay test"))
        || studio_host::run_helper()
    {
        return;
    }
    if std::env::args().any(|v| v == "--pipe") {
        serve();
        return;
    }
    let result = std::process::Command::new("node")
        .arg("tests/native.mjs")
        .arg(std::env::current_exe().unwrap())
        .env_remove("AGENT_STUDIO_RELAY_TOKEN")
        .env_remove("AGENT_STUDIO_RELAY_DATA")
        .status()
        .unwrap();
    assert!(result.success(), "isolated native bridge journey");
}

#[cfg(not(target_family = "wasm"))]
mod platform {
    use super::{id, support};
    use serde_json::{Value, json};
    use std::io::{self, BufRead, IsTerminal, Write};
    use std::time::Duration;
    use studio_bridge::{Bridge, BridgeEvent as E, Command as C};
    use studio_domain::{Event, Status, Store, decode, millis};
    use studio_host::{Client, Reply};

    fn print(value: Value) {
        let mut writer = io::stdout().lock();
        writeln!(&mut writer, "{value}").unwrap();
        writer.flush().unwrap();
    }
    fn call(client: &Client, name: &str, args: Value) -> Value {
        match client
            .request(name, args)
            .recv_timeout(Duration::from_secs(40))
            .unwrap()
        {
            Reply::Done(answer) => answer.unwrap_or_else(|msg| panic!("{name} failed: {msg}")),
            Reply::Event(_) => panic!("unexpected host event"),
        }
    }
    fn workspace(installation: &Value, connection: &str, chat: &str) -> Store {
        let account = id();
        let timestamp = studio_domain::iso(millis());
        let settings = json!({"provider":"codex","model":"","reasoning":"","instructions":"","connectionId":connection});
        let mut environment = installation.clone();
        environment["name"] = "Loopback".into();
        let mut preferences = studio_domain::Meta::default().preferences;
        preferences["modelByProvider"]["codex"] = json!("native device choice");
        Store::open(json!({
            "version":3,"preferences":preferences,
            "fleet":{
                "computers":[{"id":installation["computerId"],"name":"Desk"}],
                "environments":[environment],
                "accounts":[{"id":account,"name":"Fixture","purpose":"work","provider":"codex"}],
                "connections":[{"id":connection,"environmentId":installation["id"],"accountId":account,"profile":"isolated","sharedContext":"none"}]
            },
            "conversations":[{"id":chat,"title":"Test from desktop","settings":settings,"createdAt":timestamp,"updatedAt":timestamp,
                "messages":[{"id":id(),"role":"assistant","status":"complete","settings":settings,"createdAt":timestamp,
                    "blocks":[{"type":"activity","text":"Read local file"},{"type":"markdown","text":"Hello"}]}]}]
        })).unwrap()
    }
    fn save(client: &Client, store: &mut Store, bridge: Option<&Bridge>) {
        if let Some(patch) = store.patch() {
            call(client, "save_workspace_patch", patch.args());
            store.saved(patch.revision);
            if let Some(bridge) = bridge {
                bridge.send(C::Publish(patch)).unwrap();
            }
        }
    }
    pub fn serve() {
        assert!(!io::stdin().is_terminal() && !io::stdout().is_terminal());
        let mut input = String::new();
        io::stdin().read_line(&mut input).unwrap();
        let first: Value = serde_json::from_str(&input).unwrap();
        drop(input);
        let tmp = tempfile::Builder::new()
            .prefix("qa-bridge-")
            .tempdir_in("target")
            .unwrap();
        let root = tmp.path().join("profile");
        let cli = tmp.path().join("cli");
        support::stage(&cli);
        let client = Client::start_with_cli_dir(&root, &cli).unwrap();
        let install = call(&client, "get_installation", json!({}));
        let environment = install["id"].as_str().unwrap().to_owned();
        let connection = id();
        let seed = id();
        let mut store = workspace(&install, &connection, &seed);
        store.mark_all();
        let full = store.patch().unwrap();
        save(&client, &mut store, None);
        let (bridge, events) = Bridge::isolated(client.clone(), environment.clone(), root);
        let sessions = bridge.sessions();
        assert!(sessions.try_recv().unwrap().is_none());
        let mut observed = None;
        bridge.send(C::Seed(full)).unwrap();
        bridge.send(C::Presence(json!({"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":"Fixture","version":"1.2.3"}],"running":[]}))).unwrap();
        bridge
            .send(C::Pair {
                origin: first["origin"].as_str().unwrap().to_owned(),
                key: first["key"].as_str().unwrap().to_owned(),
            })
            .unwrap();
        print(
            json!({"kind":"opened","environment":environment,"connection":connection,"seed":seed}),
        );
        let controller = bridge.clone();
        let query = client.clone();
        std::thread::spawn(move || {
            for line in io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                let message: Value = serde_json::from_str(&line).unwrap();
                let command = match message["op"].as_str().unwrap_or_default() {
                    "stop" => break,
                    "logout" => C::Disconnect,
                    op @ ("admin" | "admin-logout") => {
                        use studio_relay::administration::{Answer, Failure, Request};
                        let result = controller.administer(Request::Read);
                        if op == "admin-logout" {
                            controller.send(C::Disconnect).unwrap();
                        }
                        let verdict = match tokio::runtime::Builder::new_current_thread()
                            .build()
                            .unwrap()
                            .block_on(result)
                        {
                            Ok(Answer::List(rows)) if !rows.is_empty() => "visible",
                            Ok(Answer::Hidden) => "hidden",
                            Err(Failure::AccessLost) => "retired",
                            Err(Failure::Unavailable) => "unavailable",
                            _ => panic!("unexpected administration response"),
                        };
                        print(json!({"kind":"admin","verdict":verdict}));
                        continue;
                    }
                    "pair" => C::Pair {
                        origin: message["origin"].as_str().unwrap().to_owned(),
                        key: message["key"].as_str().unwrap().to_owned(),
                    },
                    "read" => {
                        let saved =
                            call(&query, "read_saved_chats", json!({"ids":[message["chat"]]}));
                        let baseline = call(
                            &query,
                            "read_checkpoint_chats",
                            json!({"ids":[message["chat"]]}),
                        );
                        print(json!({"kind":"read","saved":saved[0],"baseline":baseline[0]}));
                        continue;
                    }
                    "request" => C::Request {
                        id: message["id"].as_str().unwrap().into(),
                        method: message["method"].as_str().unwrap().into(),
                        args: message["args"].clone(),
                    },
                    "hydrate" => C::Hydrate(message["chat"].as_str().unwrap().into()),
                    "draft" => C::Draft {
                        key: message["key"].as_str().unwrap().into(),
                        text: message["text"].as_str().unwrap().into(),
                        updated_at: millis(),
                        revision: 1,
                        details: Value::Null,
                    },
                    "cancel" => C::Cancel(message["id"].as_str().unwrap().into()),
                    "flush" => C::Flush,
                    "confirm" => {
                        let result = tokio::runtime::Builder::new_current_thread()
                            .build()
                            .unwrap()
                            .block_on(controller.flush_confirmed());
                        print(json!({"kind":"confirmed","ok":result.is_ok()}));
                        continue;
                    }
                    _ => panic!("unknown test instruction"),
                };
                if controller.send(command).is_err() {
                    return;
                }
            }
            let _ = controller.send(C::Shutdown);
        });
        while let Ok(event) = events.recv_blocking() {
            match event {
                E::Ready { environment_id, .. } => {
                    assert_eq!(environment_id, environment);
                    let session = sessions.try_recv().unwrap().unwrap();
                    assert_eq!(session.environment(), environment);
                    assert!(session.is_connected());
                    let late = bridge.sessions().try_recv().unwrap().unwrap();
                    assert_eq!(session.binding(), late.binding());
                    observed = Some(session);
                    print(json!({"kind":"ready"}));
                }
                E::Connection { phase, detail } => {
                    if phase == studio_bridge::Phase::SigningOut {
                        assert!(sessions.try_recv().unwrap().is_none());
                        assert!(!observed.take().unwrap().is_connected());
                    }
                    print(json!({"kind":"phase","value":format!("{phase:?}"),"detail":detail}))
                }
                E::Error(message) => print(json!({"kind":"error","message":message})),
                E::Changes {
                    changes_id,
                    meta,
                    upsert,
                    remove,
                    drafts,
                    kept,
                } => {
                    assert!(kept.is_empty());
                    let mut changed = Vec::new();
                    if let Some(meta) = meta {
                        assert!(meta.get("preferences").is_none());
                        store.meta_mut().apply_shared(&meta).unwrap();
                        assert_eq!(
                            store.meta.preferences["modelByProvider"]["codex"],
                            "native device choice"
                        );
                    }
                    for row in upsert {
                        changed.push(row.id.clone());
                        if let Some(old) = store.edit(&row.id) {
                            *old = row.as_ref().clone();
                        } else {
                            store.insert(row.as_ref().clone()).unwrap();
                        }
                    }
                    for id in &remove {
                        store.remove(id).unwrap();
                    }
                    save(&client, &mut store, None);
                    if changes_id != 0 {
                        bridge.send(C::SavedLocal(changes_id)).unwrap();
                    }
                    print(
                        json!({"kind":"changes","upsert":changed,"remove":remove,"drafts":drafts,"changesId":changes_id}),
                    );
                }
                E::Presence(items) => print(json!({"kind":"presence","count":items.len()})),
                E::Full(row) => print(json!({"kind":"full","id":row.id,"title":row.title})),
                E::HydrationFailed { id, error } => {
                    print(json!({"kind":"failed","id":id,"message":error}))
                }
                E::Follow { chat_id, run_id } => {
                    assert_eq!(
                        store.get(&chat_id).unwrap().active_run(),
                        Some(run_id.as_str())
                    );
                    store.follow(&chat_id, &run_id).unwrap();
                    print(json!({"kind":"follow","chat":chat_id,"id":run_id}));
                }
                E::RunEvent { run_id, event } => {
                    let parsed: Event = decode(event.clone()).unwrap();
                    store.apply(&run_id, parsed);
                    print(json!({"kind":"event","id":run_id,"event":event["kind"]}));
                }
                E::Finished { run_id, result } => {
                    let status = match &result {
                        Ok(value) if *value == "cancelled" => Status::Cancelled,
                        Ok(_) => Status::Complete,
                        Err(_) => Status::Error,
                    };
                    let chat = store
                        .finish(
                            &run_id,
                            status,
                            result.as_ref().err().map(String::as_str),
                            None,
                            millis(),
                        )
                        .unwrap();
                    let answer = store.get(&chat).unwrap().messages.last().unwrap().text();
                    save(&client, &mut store, Some(&bridge));
                    print(
                        json!({"kind":"finished","id":run_id,"answer":answer,"status":status,"error":result.err()}),
                    );
                }
                E::Response { id, result } => print(
                    json!({"kind":"response","id":id,"ok":result.is_ok(),"error":result.err()}),
                ),
                _ => {}
            }
        }
        client.shutdown();
    }
}
