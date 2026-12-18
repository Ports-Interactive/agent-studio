//! A real Client, service process and CLI pipes, using only synthetic workspaces and
//! protocol fixtures. This executable is also the helper process under test.
mod support;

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
    if support::fixture() || studio_host::run_helper() {
        return;
    }
    let mut args = env::args_os().skip(1);
    if let Some(dir) = args
        .next()
        .filter(|arg| arg == "--stage")
        .and_then(|_| args.next())
    {
        support::stage(Path::new(&dir));
        return;
    }
    // Verify the child cannot inherit even a synthetic launcher secret.
    env::set_var("STUDIO_HOST_MUST_NOT_INHERIT", "synthetic");
    let area = tempfile::tempdir().unwrap();
    let cli = area.path().join("cli fixtures");
    let profile = area.path().join("profile Á");
    fs::create_dir(&cli).unwrap();
    let host = Client::start_with_cli_dir(&profile, &cli).unwrap();
    assert!(host.connected());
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
    assert!(error(&host, "unregistered", json!({})).contains("Unrecognized"));
    assert!(error(&host, "run_agent", json!({})).contains("request"));

    let saved = persistence(&host, &profile);
    host.shutdown();
    assert!(!host.connected());
    assert!(error(&host, "get_installation", json!({})).contains("stopped"));

    support::stage(&cli);
    let host = Client::start_with_cli_dir(&profile, &cli).unwrap();
    assert_eq!(call(&host, "get_installation", json!({})), installation);
    assert_eq!(call(&host, "load_workspace", json!({})), saved);
    assert_eq!(
        call(&host, "load_drafts", json!({}))["drafts"][0]["text"],
        "Queued"
    );
    providers(&host, &installation, &profile);
    host.shutdown();
    println!("Passed native service journeys with synthetic profiles and CLI fixtures.");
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
    let mut events = vec![];
    loop {
        match next(&reply) {
            Reply::Event(event) => events.push(event),
            Reply::Done(result) => {
                assert_eq!(
                    result.unwrap_or_else(|e| panic!("run_agent: {e} {events:?}")),
                    "complete"
                );
                return events;
            }
        }
    }
}

fn providers(host: &Client, installation: &Value, root: &Path) {
    let (connection, account, chat) = (id(), id(), id());
    let workspace = json!({
        "version":3,"preferences":{},
        "fleet":{
            "environments":[installation],
            "accounts":[{"id":account,"provider":"codex"}],
            "connections":[{"id":connection,"environmentId":installation["id"],"accountId":account,
                "profile":"isolated","sharedContext":"none"}]
        },
        "conversations":[{"id":chat,"title":"Test","messages":[]}]
    });
    call(host, "save_workspace", json!({"workspace":workspace}));
    let profile = root.join("profiles/codex").join(&connection);
    assert!(!profile.exists(), "provider launched on startup");
    assert!(error(
        host,
        "run_agent",
        request("claude", &chat, &connection, "wrong")
    )
    .contains("do not match"));
    let run = request(
        "codex",
        &chat,
        &connection,
        "CLI TEST MESSAGE 1\n$quotes ' \"",
    );
    let events = complete(host.request("run_agent", run));
    assert!(profile.exists());
    assert!(events.iter().any(|value| value["kind"] == "activity"));
    assert!(
        events
            .iter()
            .any(|value| value["kind"] == "text" && value["text"] == "Codex answer"),
        "{events:?}"
    );
    call(
        host,
        "release_conversation",
        json!({"conversationId":chat,"closed":true}),
    );
}
