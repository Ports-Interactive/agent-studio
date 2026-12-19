//! A real Client, service process and CLI pipes, using only synthetic workspaces and
//! protocol fixtures. This executable is also the helper process under test.
#[path = "claude/journey.rs"]
mod claude;
#[path = "installed/journey.rs"]
mod installed;
#[path = "support/profile.rs"]
mod profile;
mod support;
#[path = "terminal/journey.rs"]
mod terminal;
#[path = "updates/journey.rs"]
mod update_settings;
use claude::claude_journey;
#[path = "gemini/journey.rs"]
mod gemini;
#[cfg(windows)]
#[path = "inventory/journey.rs"]
mod inventory;
#[path = "pages/journey.rs"]
mod pages;
#[path = "recovery/journey.rs"]
mod recovery;
#[path = "repository/journey.rs"]
mod repository;
#[path = "revisions/journey.rs"]
mod revisions;

use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::Duration,
};
use studio_host::{Client, Reply};
use uuid::Uuid;

fn main() {
    #[cfg(windows)]
    if inventory::fixture() {
        return;
    }
    if support::fixture(installed::check_launch) || studio_host::run_helper() {
        return;
    }
    let mut args = env::args_os().skip(1);
    match args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .as_deref()
    {
        Some("--stage") => {
            support::stage(Path::new(&args.next().expect("empty CLI directory")));
            return;
        }
        Some("--prepare") => {
            crate::profile::prepare(Path::new(&args.next().expect("new test folder")));
            return;
        }
        Some("--project") => {
            let profile = args.next().expect("new QA profile");
            println!("{}", repository::seed(Path::new(&profile)));
            return;
        }
        Some("--history-device") => {
            revisions::device(Path::new(&args.next().expect("new QA directory")));
            return;
        }
        Some("--history") => {
            revisions::prepare(Path::new(&args.next().expect("new QA directory")));
            return;
        }
        Some("--check-history") => {
            revisions::journey();
            return;
        }
        Some("--check-recovery") => {
            recovery::journey();
            return;
        }
        Some("--terminal-fixture") => {
            installed::test_synthetic_home();
            return;
        }
        Some("--check-terminal-login") => {
            terminal::journey();
            return;
        }
        Some("--check-terminal-fixture") => {
            installed::spawn();
            return;
        }
        _ => {}
    }
    // Verify the child cannot inherit even a synthetic launcher secret.
    env::set_var("STUDIO_HOST_MUST_NOT_INHERIT", "synthetic");
    let area = tempfile::tempdir().unwrap();
    terminal::journey();
    startup_probe(area.path());
    let cli = area.path().join("cli fixtures");
    let profile = area.path().join("profile Á");
    fs::create_dir(&cli).unwrap();
    let host = Client::start_with_cli_dir(&profile, &cli).unwrap();
    assert!(host.connected());
    updates_unavailable(&host, &profile);
    assert_ne!(host.process_id(), std::process::id());
    assert!(Client::start_with_cli_dir(&profile, &cli)
        .err()
        .unwrap()
        .contains("already open"));
    let session = call(&host, "app_session", json!({}));
    assert!(session.get("reloaded").is_none());
    let viewed = id();
    call(
        &host,
        "native_window",
        json!({"visible":true, "chat":viewed}),
    );
    call(&host, "native_reload", json!({}));
    let reloaded = call(&host, "app_session", json!({}));
    assert_eq!(reloaded["reloaded"], true);
    assert_eq!(reloaded["id"], session["id"]);
    assert_eq!(reloaded["chat"], viewed);
    let installation = call(&host, "get_installation", json!({}));
    assert!(Uuid::parse_str(installation["id"].as_str().unwrap()).is_ok());
    let cli_status = call(&host, "detect_providers", json!({}));
    assert!(cli_status
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["installed"] == false));
    assert!(error(&host, "check_cli_updates", json!({})).contains("isolated"));
    for command in [
        "relay_request",
        "site_icon",
        "upload_chat_images",
        "desktop_notification",
        "set_desktop_notifications",
        "shut_down_computer",
        "set_shutdown_watch",
    ] {
        assert!(error(&host, command, json!({})).contains("isolated"));
    }
    assert!(error(&host, "unregistered", json!({})).contains("Unrecognized"));
    assert!(error(&host, "run_agent", json!({})).contains("request"));

    repository::journey(&host, &profile, installation["id"].as_str().unwrap());
    let saved = persistence(&host, &profile);
    host.shutdown();
    assert!(!host.connected());
    assert!(error(&host, "get_installation", json!({})).contains("stopped"));
    assert!(Client::start(&profile)
        .err()
        .unwrap()
        .contains("separate profile"));
    let native_profile = area.path().join("native");
    let native = Client::start(&native_profile).unwrap();
    assert!(call(&native, "load_workspace", json!({})).is_null());
    updates_unavailable(&native, &native_profile);
    native.shutdown();
    assert!(Client::start_with_cli_dir(&native_profile, &cli)
        .err()
        .unwrap()
        .contains("separate profile"));

    support::stage(&cli);
    update_settings::journey();
    recovery::journey();
    revisions::journey();
    #[cfg(windows)]
    inventory::journey();
    let host = Client::start_with_cli_dir(&profile, &cli).unwrap();
    assert_eq!(call(&host, "get_installation", json!({})), installation);
    assert_eq!(call(&host, "load_workspace", json!({})), saved);
    assert_eq!(
        call(&host, "load_drafts", json!({}))["drafts"][0]["text"],
        "Queued"
    );
    providers(&host, &installation, &profile);
    shutdown(&host, &profile, &cli);
    installed::spawn();
    println!("Passed native service journeys with synthetic profiles and CLI fixtures.");
}

fn shutdown(host: &Client, profile: &Path, cli: &Path) {
    let defaults = call(host, "detect_providers", json!({}));
    assert!(
        defaults
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == "codex" && entry["auth"] == "ready"),
        "{defaults}"
    );
    let workspace = call(host, "load_workspace", json!({}));
    let connection = workspace["preferences"]["connectionByProvider"]["codex"]
        .as_str()
        .unwrap();
    let held = host.request("run_agent", request("codex", &id(), connection, "[hold]"));
    assert_eq!(until(&held, "progress")["text"], "Waiting for input");
    let mut saves = vec![];
    for value in ["first", "second", "final"] {
        let drafts = json!({"version":1,"drafts":[{"key":"new","text":value,"updatedAt":10}]});
        saves.push(host.request("save_drafts", json!({"drafts":drafts})));
    }
    let observer = host.clone();
    host.shutdown();
    assert!(!observer.connected());
    for save in saves {
        done(&save).expect("save before shutdown");
    }
    finish(held, "cancelled");
    observer.shutdown();
    let restarted = Client::start_with_cli_dir(profile, cli).unwrap();
    assert_eq!(call(&restarted, "live_runs", json!({})), json!([]));
    assert_eq!(
        call(&restarted, "load_drafts", json!({}))["drafts"][0]["text"],
        "final"
    );
    assert_eq!(call(&restarted, "load_workspace", json!({})), workspace);
    restarted.shutdown();
}

fn next(receiver: &Receiver<Reply>) -> Reply {
    // Fail an unresponsive test. The actual host has no deadline on work or input.
    receiver
        .recv_timeout(Duration::from_secs(60))
        .expect("native service answer")
}

fn done(receiver: &Receiver<Reply>) -> Result<Value, String> {
    match next(receiver) {
        Reply::Done(result) => result,
        Reply::Event(value) => panic!("Unexpected event {value}"),
    }
}

fn call(host: &Client, command: &str, args: Value) -> Value {
    done(&host.request(command, args)).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn error(host: &Client, command: &str, args: Value) -> String {
    done(&host.request(command, args)).expect_err("expected an error")
}

fn startup_probe(area: &Path) {
    let check = |profile: &Path, extra: &[&str]| {
        std::process::Command::new(env::current_exe().unwrap())
            .env("STUDIO_GPUI_PROFILE", profile)
            .arg("--check-startup")
            .args(extra)
            .status()
            .unwrap()
            .code()
    };
    let profile = area.join("startup probe");
    assert_eq!(check(&profile, &[]), Some(0));
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 0);
    let file = profile.join("installation.json");
    fs::write(&file, "synthetic").unwrap();
    assert_eq!(check(&profile, &[]), Some(0));
    assert_eq!(check(&file, &[]), Some(1));
    assert_eq!(check(Path::new("relative"), &[]), Some(1));
    assert_eq!(check(&profile, &["extra"]), Some(1));
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), "synthetic");
}

fn updates_unavailable(client: &Client, profile: &Path) {
    let status = call(client, "app_update_status", json!({}));
    assert_eq!(status["phase"], "unavailable");
    assert_eq!(status["channel"], "stable");
    assert!(status["currentVersion"].is_string());
    assert_eq!(status, call(client, "check_app_update", json!({})));
    assert!(!error(client, "set_app_update_channel", json!({"channel":"beta"})).is_empty());
    for relaunch in [true, false] {
        assert!(
            error(client, "install_app_update", json!({"relaunch":relaunch})).contains("No update")
        );
    }
    for command in [
        "_app_update_active",
        "_prepare_verified_app_update",
        "_resume_after_app_update",
    ] {
        assert!(error(client, command, json!({})).contains("Unrecognized"));
    }
    assert!(!profile.join("updates.json").exists());
}

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn persistence(host: &Client, root: &Path) -> Value {
    assert_eq!(
        call(host, "open_workspace", json!({})),
        json!({"fresh":{"light":true}})
    );
    assert!(call(host, "load_workspace", json!({})).is_null());
    let (a, b) = (id(), id());
    let chat = json!({"id":a,"title":"Travel","messages":[{"id":id(),"role":"user","text":"Line 1\n\nLine 2"}]});
    let extra = json!({"id":b,"title":"Working","messages":[]});
    let index = json!({"version":3,"preferences":{"custom":true},"future":{"unknown":"kept"}});
    let mut saved = index.clone();
    saved["conversations"] = json!([chat]);
    let write = host.request("save_workspace", json!({"workspace":saved}));
    let read = host.request("load_workspace", json!({}));
    assert_eq!(done(&read).unwrap(), saved, "read raced a pending save");
    assert!(done(&write).unwrap().is_null());
    let parts = call(host, "open_workspace", json!({}))["parts"].take();
    assert_eq!(parts["rest"], index);
    assert_eq!(parts["chats"][0][0], a);
    assert_eq!(
        call(
            host,
            "read_workspace_chats",
            json!({"read":parts["read"],"ids":[a]})
        ),
        json!([chat])
    );
    let light = call(
        host,
        "read_workspace_chats",
        json!({"read":parts["read"],"ids":[a],"light":true}),
    );
    assert_eq!(light[0]["chat"], chat);
    assert_eq!(light[0]["kept"], json!([]));
    assert_eq!(
        call(host, "read_saved_chats", json!({"ids":[a,b]})),
        json!([chat, null])
    );

    call(
        host,
        "stage_workspace_chats",
        json!({"save":"change","upsert":[extra]}),
    );
    assert!(!error(
        host,
        "save_workspace_patch",
        json!({"index":index,"upsert":[],"order":[a,b],"staged":"other"})
    )
    .is_empty());
    assert_eq!(call(host, "load_workspace", json!({})), saved);
    call(
        host,
        "stage_workspace_chats",
        json!({"save":"next","upsert":[extra]}),
    );
    let count = call(
        host,
        "save_workspace_patch",
        json!({"index":index,"upsert":[],"order":[b,a],"staged":"next"}),
    );
    assert!(count.is_u64());
    assert!(!error(
        host,
        "read_workspace_chats",
        json!({"read":parts["read"],"ids":[a]})
    )
    .is_empty());
    saved["conversations"] = json!([extra, chat]);
    assert_eq!(call(host, "load_workspace", json!({})), saved);

    large_patch(host, &index, &extra, &chat);
    assert_eq!(call(host, "load_workspace", json!({})), saved);

    let png = json!("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jJZwAAAAASUVORK5CYII=");
    let image = call(host, "store_chat_image", png.clone());
    assert_eq!(image["mediaType"], "image/png");
    assert_eq!(
        call(host, "read_chat_image", json!({"hash":image["hash"]})),
        png
    );
    assert!(!error(host, "store_chat_image", json!([0, 1, 2])).is_empty());
    let resource = call(
        host,
        "native_resource",
        json!({"scheme":"studio-image","path":image["hash"]}),
    );
    assert_eq!(resource["status"], 200);
    assert_eq!(resource["headers"]["content-type"], "image/png");
    assert_eq!(resource["body"], png);
    let sandbox = call(
        host,
        "native_resource",
        json!({"scheme":"studio-artifact","path":"/page"}),
    );
    assert_eq!(sandbox["status"], 200);
    assert_eq!(
        sandbox["headers"]["content-security-policy"],
        studio_host::PAGE_CSP
    );
    assert_eq!(
        studio_host::artifact_response("/").headers()["content-security-policy"],
        studio_host::FRAME_CSP
    );
    assert_eq!(studio_host::artifact_response("/arbitrary").status(), 404);
    let denied = call(
        host,
        "native_resource",
        json!({"scheme":"studio-file","path":"../workspace.json"}),
    );
    assert_eq!(denied["status"], 400);
    assert!(!error(host, "read_chat_image", json!({"hash":"../workspace.json"})).is_empty());
    let export = call(
        host,
        "export_workspace",
        json!({"workspace":saved,"saved":true}),
    );
    let path = PathBuf::from(export["path"].as_str().unwrap());
    assert!(path.starts_with(root));
    assert_eq!(path.parent(), Some(root.join("exports").as_path()));
    {
        use std::io::Write;
        let exports = root.join("exports");
        let count = fs::read_dir(&exports).unwrap().count();
        let mut partial = host.begin_workspace_export().unwrap();
        partial.write_all(b"{").unwrap();
        drop(partial);
        assert_eq!(fs::read_dir(&exports).unwrap().count(), count);
        let mut ready = host.begin_workspace_export().unwrap();
        serde_json::to_writer_pretty(&mut ready, &saved).unwrap();
        let finished = ready.finish().unwrap();
        assert_eq!(finished.parent(), Some(exports.as_path()));
        assert_ne!(finished, path);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(finished).unwrap()).unwrap(),
            saved
        );
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
        saved
    );
    assert!(call(host, "load_drafts", json!({})).is_null());
    let drafts = json!({"version":1,"drafts":[{"key":a,"text":"Queued","updatedAt":10}]});
    call(host, "save_drafts", json!({"drafts":drafts}));
    assert!(!error(host, "save_drafts", json!({"drafts":{"version":2}})).is_empty());
    assert_eq!(call(host, "load_drafts", json!({})), drafts);
    let baseline = json!({
        "url":"https://relay.invalid","instanceId":"fixture",
        "revisions":{"revision":3,"chats":{},"metaRevision":1},
        "base":{"fleet":{"computers":[]},"conversations":[chat]}
    });
    call(host, "save_sync_state", json!({"value":baseline}));
    assert_eq!(call(host, "load_sync_state", json!({})), baseline);
    let checkpoint = call(host, "open_sync_state", json!({}));
    let read = &checkpoint["parts"]["read"];
    assert_eq!(
        call(
            host,
            "read_sync_state_chats",
            json!({"read":read,"ids":[a]})
        ),
        json!([chat])
    );
    call(host, "close_sync_state", json!({"read":read}));
    assert_eq!(
        call(host, "read_checkpoint_chats", json!({"ids":[a,b]})),
        json!([chat, null])
    );
    assert_eq!(call(host, "unsynced_chats", json!({})), json!([b]));
    let name = format!("doc-{}.json", id());
    call(
        host,
        "workflow_file_write",
        json!({"name":name,"text":"{}"}),
    );
    assert_eq!(call(host, "workflow_file_read", json!({"name":name})), "{}");
    assert_eq!(call(host, "workflow_file_names", json!({})), json!([name]));
    call(host, "workflow_file_remove", json!({"name":name}));
    assert!(call(host, "workflow_file_read", json!({"name":name})).is_null());
    assert!(error(
        host,
        "workflow_file_read",
        json!({"name":"../workspace.json"})
    )
    .contains("Invalid workflow file"));
    saved
}

fn large_patch(host: &Client, index: &Value, extra: &Value, chat: &Value) {
    let order = [&extra["id"], &chat["id"]];
    let bad = host.request_json("save_workspace_patch", b"{\0broken}".to_vec());
    let malformed = host.request_json("save_workspace_patch", br#"{"upsert":"oops"}"#.to_vec());
    let mut large = chat.clone();
    let text = "First line.\nSecond line • 🚀\n\0".repeat(240_000);
    large["messages"][0]["text"] = Value::String(text);
    let body = json!({"save":"large","upsert":[large]});
    let stage = host.request_json(
        "stage_workspace_chats",
        serde_json::to_vec_pretty(&body).unwrap(),
    );
    drop(body);
    let patch = json!({"index":index,"upsert":[],"order":order,"staged":"large"});
    let save = host.request_json(
        "save_workspace_patch",
        serde_json::to_vec_pretty(&patch).unwrap(),
    );
    let read = host.request("read_saved_chats", json!({"ids":[chat["id"]]}));
    assert!(done(&bad).unwrap_err().contains("Invalid native arguments"));
    assert!(done(&malformed).is_err());
    assert!(done(&stage).unwrap().is_null());
    assert!(done(&save).unwrap().is_u64());
    assert_eq!(done(&read).unwrap()[0], large);
    // Also accept the older byte-array transport without changing raw-body semantics.
    let restore = json!({"index":index,"upsert":[chat],"order":order});
    let bytes = serde_json::to_vec(&restore).unwrap();
    assert!(call(host, "save_workspace_patch", json!(bytes)).is_u64());
}

fn request(provider: &str, chat: &str, connection: &str, text: &str) -> Value {
    json!({
        "connectionId":connection,
        "request":{
            "conversationId":chat, "runId":id(),
            "agent":{"provider":provider,"model":"","instructions":"","reasoning":""},
            "messages":[{"role":"user","text":text}]
        }
    })
}

fn complete(reply: Receiver<Reply>) -> Vec<Value> {
    finish(reply, "complete")
}

fn finish(reply: Receiver<Reply>, expected: &str) -> Vec<Value> {
    let mut events = vec![];
    loop {
        match next(&reply) {
            Reply::Event(event) => events.push(event),
            Reply::Done(result) => {
                assert_eq!(
                    result.unwrap_or_else(|e| panic!("run_agent: {e} {events:?}")),
                    expected
                );
                return events;
            }
        }
    }
}

fn providers(host: &Client, installation: &Value, root: &Path) {
    let workspace = crate::profile::workspace(installation);
    let connection = workspace["preferences"]["connectionByProvider"]["codex"]
        .as_str()
        .unwrap()
        .to_owned();
    let chat = id();
    call(host, "save_workspace", json!({"workspace":workspace}));
    let profile = root.join("profiles/codex").join(&connection);
    assert!(!profile.exists(), "provider launched on startup");
    assert!(error(
        host,
        "run_agent",
        request("claude", &chat, &connection, "wrong")
    )
    .contains("do not match"));
    let account = json!({"provider":"codex","connectionId":connection});
    let status = call(host, "detect_connection", account.clone());
    assert_eq!(status["auth"], "ready", "{status}");
    assert_eq!(status["installed"], true);
    let models = call(host, "list_models", account);
    let models = models["codex"].as_array().unwrap();
    assert_eq!(models[1]["id"], "fixture");
    assert_eq!(
        models[1]["reasoningLevels"],
        json!(["low", "medium", "high"])
    );
    assert_eq!(models[1]["persistent"], true);
    assert_eq!(models[1]["fastMode"], true);
    assert_eq!(models[2]["id"], "fixture-2");
    let usage = call(
        host,
        "read_usage",
        json!({"provider":"codex","model":"","connectionId":connection,"force":true}),
    );
    assert_eq!(usage["windows"][0]["usedPercent"], 42.0, "{usage}");
    assert_eq!(usage["windows"][1]["windowMinutes"], 10080);
    connections(host, &connection, &profile);
    let mut run = request(
        "codex",
        &chat,
        &connection,
        "CLI TEST MESSAGE 1\n$quotes ' \"",
    );
    run["request"]["agent"]["model"] = json!("fixture");
    run["request"]["agent"]["reasoning"] = json!("high");
    run["request"]["agent"]["fastMode"] = json!(true);
    run["request"]["agent"]["planMode"] = json!(true);
    let events = complete(host.request("run_agent", run.clone()));
    assert!(profile.exists());
    assert!(events.iter().any(|value| value["kind"] == "activity"));
    assert!(
        events
            .iter()
            .any(|value| value["kind"] == "text" && value["text"] == "Codex answer"),
        "{events:?}"
    );
    let first = crate::profile::records(&profile, "turn/start")
        .pop()
        .unwrap();
    assert_eq!(first["effort"], "high");
    assert_eq!(first["speed"], "fast");
    assert_eq!(first["mode"], "plan");
    assert_eq!(first["receivedInitial"], true);
    let mut second = continuation(&run, "CLI TEST MESSAGE 2");
    second["request"]["agent"]["fastMode"] = json!(false);
    complete(host.request("run_agent", second.clone()));
    let parked = crate::profile::records(&profile, "turn/start")
        .pop()
        .unwrap();
    assert_eq!(parked["pid"], first["pid"], "expected a parked process");
    assert_eq!(parked["threadId"], first["threadId"]);
    assert_eq!(parked["speed"], "default");
    assert_eq!(parked["mode"], "plan");
    assert_eq!(
        parked["receivedInitial"], false,
        "prompt history was replayed"
    );
    call(
        host,
        "release_conversation",
        json!({"conversationId":chat,"closed":true}),
    );
    let mut third = continuation(&second, "CLI TEST MESSAGE 3");
    third["request"]["agent"]["planMode"] = json!(false);
    third["request"]["agent"]["persistent"] = json!(true);
    complete(host.request("run_agent", third.clone()));
    let resumed = crate::profile::records(&profile, "thread/resume")
        .pop()
        .unwrap();
    assert_eq!(resumed["threadId"], first["threadId"]);
    assert_ne!(resumed["pid"], first["pid"]);
    assert_eq!(
        crate::profile::records(&profile, "turn/start")
            .pop()
            .unwrap()["effort"],
        "persistent"
    );

    concurrency(host, &connection);
    reload_with_active_feed(host, &connection);
    interactive(host, &connection);
    proposal_journey(host, &connection);
    pages::journey(host, &connection, root);
    let mut compact = continuation(&third, "/compact");
    compact["request"]["compact"] = json!(true);
    let events = complete(host.request("run_agent", compact));
    assert!(
        events
            .iter()
            .any(|event| event["compaction"]["status"] == "complete"),
        "{events:?}"
    );
    assert!(events
        .iter()
        .any(|event| event["text"] == "Context compacted."));
    let mut fork = continuation(&run, "Continue from this point");
    fork["request"]["conversationId"] = json!(id());
    fork["request"]["forkedFrom"] = json!([chat]);
    fork["request"]["forked"] = json!(true);
    complete(host.request("run_agent", fork));
    let branch = crate::profile::records(&profile, "thread/fork")
        .pop()
        .expect("native fork");
    assert_ne!(branch["threadId"], first["threadId"]);
    assert_eq!(branch["from"], first["threadId"]);
    assert_eq!(branch["lastTurnId"], first["turnId"]);
    let claude = workspace["preferences"]["connectionByProvider"]["claude"]
        .as_str()
        .unwrap();
    claude_journey(host, claude, &root.join("profiles/claude").join(claude));
    let gemini = workspace["preferences"]["connectionByProvider"]["gemini"]
        .as_str()
        .unwrap();
    gemini::journey(
        host,
        gemini,
        &root.join("home/.gemini/agent-studio").join(gemini),
    );
}

fn broadcast(events: &Receiver<(String, Value)>, expected: &str) -> Value {
    loop {
        let (name, event) = events
            .recv_timeout(Duration::from_secs(15))
            .expect("application event");
        if name == expected {
            return event;
        }
    }
}

fn connections(host: &Client, connection: &str, profile: &Path) {
    let events = host.events();
    let mut sign_in = json!({"provider":"codex","connectionId":connection,"remote":true});
    let waiting = call(host, "sign_in", sign_in.clone());
    assert_eq!(waiting["phase"], "waiting");
    assert_eq!(waiting["userCode"], "TEST-12345");
    assert_eq!(waiting["connectionId"], connection);
    assert_eq!(broadcast(&events, "studio-sign-in"), waiting);
    let connected = broadcast(&events, "studio-sign-in");
    assert_eq!(connected["id"], waiting["id"]);
    assert_eq!(connected["phase"], "connected");
    assert!(connected.get("url").is_none() && connected.get("userCode").is_none());
    assert_eq!(call(host, "sign_ins", json!({})), json!([]));
    // The QA opener refuses all URLs. The pending flow is still cancellable.
    sign_in["remote"] = json!(false);
    let waiting = call(host, "sign_in", sign_in);
    assert_eq!(waiting["phase"], "waiting");
    assert!(waiting.get("userCode").is_none());
    assert_eq!(call(host, "sign_ins", json!({})), json!([waiting]));
    assert_eq!(broadcast(&events, "studio-sign-in"), waiting);
    call(host, "cancel_sign_in", json!({"id":waiting["id"]}));
    assert_eq!(broadcast(&events, "studio-sign-in")["phase"], "cancelled");
    assert_eq!(call(host, "sign_ins", json!({})), json!([]));

    let body = "A private synthetic instruction.\nIt has two lines.";
    fs::write(profile.join("AGENTS.md"), body).unwrap();
    let snapshot = call(
        host,
        "read_context",
        json!({"provider":"codex","model":"fixture","connectionId":connection,"conversationId":id()}),
    );
    assert_eq!(snapshot["provider"], "codex");
    assert_eq!(snapshot["instructionLimit"], 65536, "{snapshot}");
    assert!(
        snapshot["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["name"] == "AGENTS.md" && entry["bytes"] == body.len()),
        "{snapshot}"
    );
    assert!(!snapshot.to_string().contains("synthetic instruction"));
    let settings = call(host, "pc_settings", json!({}));
    assert_eq!(settings["lullMinutes"], 3.0);
    let settings = json!({"lullMinutes":1.25});
    assert_eq!(
        call(host, "set_pc_settings", json!({"settings":settings})),
        settings
    );
    assert_eq!(call(host, "pc_settings", json!({})), settings);
    assert!(!error(
        host,
        "set_pc_settings",
        json!({"settings":{"lullMinutes":-1.0}})
    )
    .is_empty());
}

fn continuation(last: &Value, text: &str) -> Value {
    let mut next = last.clone();
    let request = &mut next["request"];
    request["lastReply"] = json!({"runId":request["runId"]});
    request["runId"] = json!(id());
    let answer = match request["agent"]["provider"].as_str().unwrap() {
        "codex" => "Codex answer",
        "claude" => "Claude answer",
        "gemini" => "Gemini answer",
        _ => unreachable!(),
    };
    let messages = request["messages"].as_array_mut().unwrap();
    messages.push(json!({"role":"assistant","text":answer}));
    messages.push(json!({"role":"user","text":text}));
    next
}

fn until(stream: &Receiver<Reply>, kind: &str) -> Value {
    let mut seen = vec![];
    loop {
        match next(stream) {
            Reply::Event(event) if event["kind"] == kind => return event,
            Reply::Event(event) => seen.push(event),
            Reply::Done(answer) => panic!("expected {kind}, got {answer:?}, after {seen:?}"),
        }
    }
}

fn steer_and_stop(host: &Client, provider: &str, connection: &str) {
    for steer in [true, false] {
        let run = request(provider, &id(), connection, "[hold]");
        let run_id = &run["request"]["runId"];
        let stream = host.request("run_agent", run.clone());
        loop {
            match next(&stream) {
                Reply::Event(event) if event["text"] == "Waiting for input" => break,
                Reply::Event(_) => {}
                Reply::Done(result) => panic!("expected an active {provider} run, got {result:?}"),
            }
        }
        if steer {
            let input = json!({"id":id(),"text":"Go on"});
            call(
                host,
                "steer_run",
                json!({"runId":run_id,"connectionId":connection,"input":input}),
            );
            let events = complete(stream);
            assert!(
                events.iter().any(|e| e["steering"]["id"] == input["id"]),
                "{events:?}"
            );
        } else {
            call(
                host,
                "cancel_run",
                json!({"runId":run_id,"waitForCompletion":true}),
            );
            finish(stream, "cancelled");
        }
    }
}

fn concurrency(host: &Client, connection: &str) {
    let (a, b) = (id(), id());
    let request_a = request("codex", &a, connection, "[hold] A");
    let request_b = request("codex", &b, connection, "[hold] B");
    let run_a = &request_a["request"]["runId"];
    let run_b = &request_b["request"]["runId"];
    let stream_a = host.request("run_agent", request_a.clone());
    let stream_b = host.request("run_agent", request_b.clone());
    for stream in [&stream_a, &stream_b] {
        assert_eq!(until(stream, "progress")["text"], "Waiting for input");
    }
    assert!(!error(
        host,
        "run_agent",
        request("codex", &a, connection, "competing")
    )
    .is_empty());
    let runs = call(host, "live_runs", json!({}));
    let previous = runs
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["ended"] == true)
        .collect::<Vec<_>>();
    assert_eq!(previous.len(), 3);
    for entry in previous {
        complete(host.request("follow_run", json!({"runId":entry["runId"]})));
    }
    let runs = call(host, "live_runs", json!({}));
    assert_eq!(runs.as_array().unwrap().len(), 2);
    assert!(runs
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["runId"] == *run_a && r["conversationId"] == a));

    let mut steering =
        json!({"runId":run_a,"connectionId":id(),"input":{"id":id(),"text":"Go on"}});
    assert!(error(host, "steer_run", steering.clone()).contains("another connection"));
    steering["connectionId"] = json!(connection);
    call(host, "native_reload", json!({}));
    let follow = host.request("follow_run", json!({"runId":run_a}));
    assert_eq!(until(&follow, "progress")["text"], "Waiting for input");
    call(host, "steer_run", steering.clone());
    let events = complete(follow);
    assert!(events
        .iter()
        .any(|value| value["kind"] == "steering"
            && value["steering"]["id"] == steering["input"]["id"]));
    assert!(events
        .iter()
        .any(|value| value["kind"] == "text" && value["text"] == "Codex answer"));
    complete(stream_a);
    call(
        host,
        "cancel_run",
        json!({"runId":run_b,"waitForCompletion":true}),
    );
    finish(stream_b, "cancelled");
    let ended = host.request("follow_run", json!({"runId":run_b}));
    assert_eq!(until(&ended, "progress")["text"], "Waiting for input");
    finish(ended, "cancelled");
    assert_eq!(call(host, "live_runs", json!({})), json!([]));

    let failed = host.request(
        "run_agent",
        request("codex", &id(), connection, "[failure]"),
    );
    loop {
        if let Reply::Done(answer) = next(&failed) {
            assert!(answer.unwrap_err().contains("could not complete"));
            break;
        }
    }
    assert!(host.connected());
}

fn reload_with_active_feed(host: &Client, connection: &str) {
    let chat = id();
    let before = call(host, "app_session", json!({}));
    call(host, "native_window", json!({"visible":true,"chat":chat}));
    let start = request("codex", &chat, connection, "[hold] rebuild");
    let run_id = start["request"]["runId"].clone();
    let stream = host.request("run_agent", start);
    assert_eq!(until(&stream, "progress")["text"], "Waiting for input");
    assert!(error(host, "native_reload", json!({"preserveFeeds":"yes"})).contains("preserveFeeds"));
    call(host, "native_reload", json!({"preserveFeeds":true}));
    let after = call(host, "app_session", json!({}));
    assert_eq!(after["reloaded"], true);
    assert_eq!(after["chat"], chat);
    assert_eq!(after["id"], before["id"]);
    assert_eq!(after["startedAt"], before["startedAt"]);
    let steering = id();
    call(
        host,
        "steer_run",
        json!({"runId":run_id,"connectionId":connection,"input":{"id":steering,"text":"Go on"}}),
    );
    // Do not subscribe through follow_run. The original channel must still
    // receive every event after the fresh GPUI view appears.
    let events = complete(stream);
    assert!(events
        .iter()
        .any(|e| e["kind"] == "steering" && e["steering"]["id"] == steering));
    assert!(events
        .iter()
        .any(|e| e["kind"] == "text" && e["text"] == "Codex answer"));
    assert!(events.iter().all(|e| e["text"] != "Waiting for input"));
}

fn interactive(host: &Client, connection: &str) {
    let request_q = request("codex", &id(), connection, "[question]");
    let stream = host.request("run_agent", request_q.clone());
    let question = until(&stream, "question");
    let waiting = &question["question"];
    assert_eq!(waiting["status"], "pending");
    let mut answer = json!({"runId":request_q["request"]["runId"],"connectionId":id(),"answer":{
        "requestId":waiting["id"],"answers":[{"id":"paint","values":["Blue"]}]
    }});
    assert!(!error(host, "answer_question", answer.clone()).is_empty());
    answer["connectionId"] = json!(connection);
    call(host, "answer_question", answer);
    let events = complete(stream);
    assert!(events
        .iter()
        .any(|event| event["question"]["status"] == "answered"));

    let form = request("codex", &id(), connection, "[form]");
    let stream = host.request("run_agent", form.clone());
    let event = until(&stream, "elicitation");
    let receipt = &event["elicitation"];
    assert!(receipt.get("message").is_none());
    let mut input = json!({"runId":form["request"]["runId"],"connectionId":connection,
        "input":{"requestId":receipt["id"]}});
    let fields = call(host, "manage_elicitation", input.clone());
    assert_eq!(fields["message"], "Enter a project");
    input["input"]["action"] = json!("accept");
    input["input"]["content"] = json!({});
    assert!(!error(host, "manage_elicitation", input.clone()).is_empty());
    input["input"]["content"] = json!({"project":"Horizon"});
    call(host, "manage_elicitation", input);
    complete(stream);

    let events = host.events();
    let work = request("codex", &id(), connection, "[workflow]");
    let stream = host.request("run_agent", work.clone());
    let pending = broadcast(&events, "studio-workflow-call");
    assert_eq!(pending["tool"], "workflow_list");
    assert_eq!(pending["runId"], work["request"]["runId"]);
    assert_eq!(
        call(host, "pending_workflow_calls", json!({})),
        json!([pending])
    );
    call(
        host,
        "answer_workflow_call",
        json!({
            "runId":pending["runId"],"connectionId":connection,"id":pending["id"],"text":"No saved workflows.","error":false
        }),
    );
    complete(stream);
    assert_eq!(call(host, "pending_workflow_calls", json!({})), json!([]));
}

fn proposal_journey(host: &Client, connection: &str) {
    for (prompt, complete) in [("[plan]", true), ("[partial-plan]", false)] {
        let mut payload = request("codex", &id(), connection, prompt);
        payload["request"]["agent"]["planMode"] = json!(true);
        let stream = host.request("run_agent", payload);
        let mut events = Vec::new();
        let result = loop {
            match next(&stream) {
                Reply::Event(event) => events.push(event),
                Reply::Done(result) => break result,
            }
        };
        let updates: Vec<_> = events
            .iter()
            .filter_map(|event| event.get("proposedPlan"))
            .collect();
        assert!(updates.len() >= 2, "{events:?}");
        assert!(updates
            .windows(2)
            .all(|items| items[0]["id"] == items[1]["id"]
                && items[0]["revision"].as_u64() < items[1]["revision"].as_u64()));
        assert!(updates
            .iter()
            .any(|item| item["text"] == "# Review changes\n\n1. Inspect the draft."));
        let last = updates.last().unwrap();
        assert_eq!(last["complete"], complete);
        assert_eq!(last["truncated"], false);
        if complete {
            assert_eq!(result.unwrap(), "complete");
            assert_eq!(
                last["text"],
                "# Review changes\n\n1. Inspect the saved draft.\n2. Verify the result."
            );
        } else {
            assert_eq!(
                result.unwrap_err(),
                "The CLI finished without a text response. Check Connections or try another model."
            );
        }
    }
}
