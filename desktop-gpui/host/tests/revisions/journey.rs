//! Real service, local CLI protocol fixtures and a new disposable project.
//! Commands never take an existing profile or application data directory.
#[path = "device.rs"]
mod device;

use crate::{call, complete, error, id, request, support};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::{fs, path::Path};
use studio_domain::{Meta, Properties, Status};
use studio_host::Client;
use studio_revisions::{Catalog, FileTarget, Listing, Source};

const STAMP: &str = "2026-12-17T13:42:01.000Z";
const LEAF: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";

fn write_claude(root: &Path, cwd: &Path, account: &str, session: &str) {
    let dir = root
        .join("profiles/claude")
        .join(account)
        .join("projects/orchard");
    fs::create_dir_all(&dir).unwrap();
    let first = id();
    let records = [
        json!({"type":"user","uuid":first,"parentUuid":null,"isSidechain":false,"sessionId":session,
            "message":{"role":"user","content":"When do pears ripen?"},"timestamp":STAMP,"cwd":cwd,"entrypoint":"cli"}),
        json!({"type":"assistant","uuid":id(),"parentUuid":first,"isSidechain":false,"sessionId":session,"cwd":cwd,
            "timestamp":"2026-12-17T13:42:09.000Z","effort":"high","message":{"id":"a1","model":"claude-opus-4-7","role":"assistant",
            "content":[{"type":"text","text":"Usually late summer."}],"usage":{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":5}}}),
        json!({"type":"ai-title","aiTitle":"Pear harvest","sessionId":session}),
    ];
    let data = records.iter().map(|r| format!("{r}\n")).collect::<String>();
    fs::write(dir.join(format!("{session}.jsonl")), data).unwrap();
}

pub(super) fn prepare(area: &Path) {
    assert!(area.is_absolute(), "Pick an absolute QA directory.");
    fs::create_dir_all(area).unwrap();
    assert!(
        fs::read_dir(area).unwrap().next().is_none(),
        "Use a fresh QA directory."
    );
    let root = area.join("profile");
    let cli = area.join("cli");
    support::stage(&cli);
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    let install = call(&host, "get_installation", json!({}));
    let mut workspace = crate::profile::workspace(&install);
    let connections = workspace["preferences"]["connectionByProvider"].clone();
    let codex = connections["codex"].as_str().unwrap();
    let claude = connections["claude"].as_str().unwrap();
    let other = workspace["fleet"]["connections"][1]["id"].clone();
    let project = root.join("projects/Revise");
    let session = id();
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("fruit.txt"), "Peach\n").unwrap();
    fs::write(project.join("leaf.txt"), "Green\n").unwrap();
    let leaf = STANDARD.decode(LEAF).unwrap();
    fs::write(project.join("leaf.png"), &leaf).unwrap();
    // This is valid too. Its location must keep it out of the imported prompt.
    fs::write(root.join("not-a-project.png"), leaf).unwrap();
    let codex_dir = root.join("profiles/codex").join(codex);
    fs::create_dir_all(codex_dir.join("sessions")).unwrap();
    fs::write(codex_dir.join(".history-fixture"), id()).unwrap();
    write_claude(&root, &project, claude, &session);
    call(&host, "save_workspace", json!({"workspace":workspace}));
    let chat = id();
    let location =
        json!({"computerId":install["computerId"],"environmentId":install["id"],"path":project});
    let mut input = request("codex", &chat, codex, "Update the fruit list [file-edits]");
    let run = input["request"]["runId"].clone();
    input["request"]["location"] = location.clone();
    input["request"]["agent"]["model"] = json!("fixture");
    input["request"]["agent"]["reasoning"] = json!("medium");
    let events = complete(host.request("run_agent", input));
    let changes = events
        .iter()
        .rev()
        .find_map(|e| e.get("fileChanges"))
        .expect("missing file edits");
    let settings = json!({"provider":"codex","connectionId":codex,"model":"fixture","reasoning":"medium","instructions":""});
    let mut image = call(&host, "store_chat_image", json!(LEAF));
    image["id"] = json!(id());
    image["name"] = json!("leaf.png");
    let prompt = id();
    workspace["conversations"] = json!([{
        "id":chat,"title":"Season notes","titleStatus":"generated","settings":settings,
        "location":location,"createdAt":STAMP,"updatedAt":STAMP,"archived":false,
        "messages":[
            {"id":id(),"role":"user","blocks":[{"type":"markdown","text":"What is growing?"}],"status":"complete","createdAt":STAMP},
            {"id":id(),"role":"assistant","blocks":[{"type":"markdown","text":"The pear trees."}],"runId":id(),"settings":settings,"status":"complete","createdAt":STAMP},
            {"id":prompt,"role":"user","blocks":[{"type":"markdown","text":"Update the fruit list [file-edits]"}],"images":[image],"status":"complete","createdAt":STAMP},
            {"id":id(),"role":"assistant","runId":run,"blocks":[{"type":"markdown","text":"Codex answer"}],
               "settings":settings,"status":"complete","createdAt":STAMP,"fileChanges":changes}
        ]
    }]);
    call(&host, "save_workspace", json!({"workspace":workspace}));
    assert!(
        root.join("undo")
            .join(format!("{}.json", run.as_str().unwrap()))
            .is_file(),
        "missing checkpoint"
    );
    host.shutdown();
    fs::write(
        area.join("history.json"),
        json!({
            "profile":root,"cli":cli,"project":project,"chat":chat,"prompt":prompt,"run":run,
            "codex":codex,"claude":claude,"other":other,"session":session
        })
        .to_string(),
    )
    .unwrap();
}

fn load(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn imports(host: &Client, root: &Path, fixture: &Value) {
    let mut workspace = call(host, "load_workspace", json!({}));
    let meta: Meta = serde_json::from_value(workspace.clone()).unwrap();
    let mut catalog = Catalog::default();
    assert!(catalog.begin_read());
    let sources = catalog.sources(Source::parse(call(host, "list_import_sources", json!({}))));
    assert!(sources.len() >= 5);
    for source in &sources {
        let answer = call(host, "list_importable_chats", json!({"source":source.id}));
        assert_eq!(answer["source"], source.id);
        let list = Listing::parse(source.clone(), answer).unwrap();
        assert!(catalog.listed(source, Ok(list), &meta.fleet));
    }
    assert!(catalog.failures().next().is_none());
    assert_eq!(catalog.visible().len(), 2);
    assert_eq!(catalog.selection(), (0, 2));
    assert!(!error(
        host,
        "import_chat",
        json!({"conversationId":id(),"key":"unknown"})
    )
    .is_empty());
    catalog.choose_visible();
    let mut next = catalog.start();
    let mut claude = None;
    while let Some(job) = next {
        let mut changed = job.args();
        changed["connectionId"] = json!(id());
        assert!(!error(host, "import_chat", changed).is_empty());
        let raw = call(host, "import_chat", job.args());
        let imported = job.convert(raw, &meta, 123).unwrap();
        let chat = imported.chat;
        assert!(chat.archived());
        assert_eq!(chat.id, job.id);
        assert_eq!(chat.settings.connection_id, job.connection);
        let record = root.join("imports").join(format!("{}.json", chat.id));
        assert!(record.is_file());
        assert!(error(host, "import_chat", job.args()).contains("new conversation"));
        match chat.title.as_str() {
            "Pear harvest" => {
                assert_eq!(chat.messages.len(), 2);
                assert_eq!(chat.settings.model, "opus");
                assert_eq!(chat.messages[1].text(), "Usually late summer.");
                assert_eq!(load(&record)["session"], fixture["session"]);
                assert!(imported.notes.is_empty());
                claude = Some(chat.clone());
            }
            "Prune pear trees" => {
                assert_eq!(chat.messages.len(), 4);
                assert_eq!(chat.messages[0].list("images").len(), 1);
                let hash = &chat.messages[0].list("images")[0]["hash"];
                assert_eq!(call(host, "read_chat_image", json!({"hash":hash})), LEAF);
                assert_eq!(chat.messages[1].text(), "Three green and two yellow.");
                assert_eq!(
                    chat.messages[1].list("steering")[0]["text"],
                    "Include yellow"
                );
                assert_eq!(chat.messages[1].get("durationMs"), 9308);
                assert_eq!(chat.messages[3].status, Status::Cancelled);
                assert_eq!(imported.notes.len(), 1);
            }
            _ => panic!("unexpected local history"),
        }
        workspace["conversations"]
            .as_array_mut()
            .unwrap()
            .push(json!(chat));
        call(host, "save_workspace", json!({"workspace":workspace}));
        next = catalog.finished(&job, Ok(imported.notes.len()));
    }
    assert_eq!(catalog.progress().saved, 2);
    assert_eq!(catalog.progress().notes, 1);
    assert_eq!(catalog.selection(), (0, 0));
    let mut marked = 0;
    for source in sources {
        let rows = call(host, "list_importable_chats", json!({"source":source.id}));
        for row in rows["chats"].as_array().unwrap() {
            if row["imported"] == true {
                marked += 1;
                assert!(row["conversationId"].is_string());
            }
        }
    }
    assert_eq!(marked, 2);
    let imported = claude.unwrap();
    let connection = fixture["claude"].as_str().unwrap();
    let profile = root.join("profiles/claude").join(connection);
    let source = profile
        .join("projects/orchard")
        .join(format!("{}.jsonl", fixture["session"].as_str().unwrap()));
    let original = fs::read(&source).unwrap();
    let mut run = request("claude", &imported.id, connection, "One more question");
    run["request"]["agent"]["model"] = json!("opus");
    run["request"]["location"] = json!(imported.location);
    run["request"]["messages"] = json!([
        {"role":"user","text":imported.messages[0].text()},
        {"role":"assistant","text":imported.messages[1].text()},
        {"role":"user","text":"One more question"}
    ]);
    run["request"]["lastReply"] = json!({"runId":imported.messages[1].run_id});
    complete(host.request("run_agent", run));
    let continued = crate::profile::records(&profile, "user").pop().unwrap();
    assert_eq!(continued["resumed"], true);
    assert_ne!(continued["session"], fixture["session"]);
    assert_eq!(fs::read(source).unwrap(), original);
}

fn undo(host: &Client, root: &Path, fixture: &Value) {
    let chat: studio_domain::Chat =
        serde_json::from_value(call(host, "load_workspace", json!({}))["conversations"][0].clone())
            .unwrap();
    let target = FileTarget::read(&chat, None).unwrap();
    assert_eq!(target.run, fixture["run"]);
    let preview = target.args(&chat, false).unwrap();
    let apply = target.args(&chat, true).unwrap();
    let project = Path::new(fixture["project"].as_str().unwrap());
    let fruit = project.join("fruit.txt");
    let leaf = project.join("leaf.txt");
    let mut stale = apply.clone();
    stale["connectionId"] = fixture["other"].clone();
    assert!(error(host, "undo_files", stale).contains("selected account changed"));
    let check = call(host, "undo_files", preview.clone());
    assert_eq!(check["undone"], false);
    assert_eq!(check["files"], json!(["fruit.txt", "leaf.txt"]));
    let path = root.join("undo").join(format!("{}.json", target.run));
    let mut forged = load(&path);
    let original = forged.clone();
    let temporary = project.parent().unwrap().parent().unwrap();
    forged["root"] = json!(temporary.canonicalize().unwrap());
    fs::write(&path, forged.to_string()).unwrap();
    assert!(error(host, "undo_files", apply.clone()).contains("test profile"));
    fs::write(&path, original.to_string()).unwrap();
    fs::write(&leaf, "Changed\n").unwrap();
    assert!(error(host, "undo_files", apply.clone()).contains("changed since"));
    assert_eq!(fs::read_to_string(&fruit).unwrap(), "Peach\n");
    fs::write(&leaf, "Green\n").unwrap();
    assert_eq!(call(host, "undo_files", apply.clone())["undone"], true);
    assert_eq!(call(host, "undo_files", apply)["undone"], true);
    assert_eq!(call(host, "undo_files", preview)["undone"], true);
    assert_eq!(fs::read_to_string(fruit).unwrap(), "Pear\n");
    assert!(!leaf.exists());
    let saved = &call(host, "load_workspace", json!({}))["conversations"][0];
    assert_eq!(saved["historyRevision"], 1);
    assert_eq!(saved["messages"][3]["filesUndone"], true);
}

fn browse_fixture(host: &Client, root: &Path) {
    let home = root.join("home");
    let projects = home.join("Projects");
    fs::create_dir_all(projects.join(".git")).unwrap();
    fs::write(home.join("file.txt"), "not a folder").unwrap();
    let environment = call(host, "get_installation", json!({}))["id"].clone();
    let browse = |path: &str| json!({"environmentId":environment,"path":path});
    let listing = call(host, "list_folders", browse(""));
    assert_eq!(listing["path"], json!(home));
    let places = listing["places"].as_array().unwrap();
    assert!(places
        .iter()
        .any(|p| p["kind"] == "home" && p["path"] == json!(home)));
    assert!(places
        .iter()
        .any(|p| p["kind"] == "folder" && p["path"] == json!(projects)));
    let entries = listing["entries"].as_array().unwrap();
    assert!(entries
        .iter()
        .any(|e| e["name"] == "Projects" && e["repository"] == true));
    assert!(!entries.iter().any(|e| e["name"] == "file.txt"));
    let sibling = root.parent().unwrap().join("other-project");
    fs::create_dir(&sibling).unwrap();
    assert!(
        error(host, "list_folders", browse(sibling.to_str().unwrap())).contains("test profile")
    );
    assert!(error(
        host,
        "list_folders",
        json!({"environmentId":id(),"path":""})
    )
    .contains("isolated"));
}

pub(super) fn device(area: &Path) {
    prepare(area);
    device::stage(area);
}

pub(super) fn journey() {
    let area = tempfile::tempdir().unwrap();
    prepare(area.path());
    let data = load(&area.path().join("history.json"));
    let root = area.path().join("profile");
    let cli = area.path().join("cli");
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    browse_fixture(&host, &root);
    imports(&host, &root, &data);
    undo(&host, &root, &data);
    host.shutdown();
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    let saved = call(&host, "load_workspace", json!({}));
    assert_eq!(saved["conversations"].as_array().unwrap().len(), 3);
    assert_eq!(
        saved["conversations"][0]["messages"][3]["filesUndone"],
        true
    );
    host.shutdown();
    println!("Passed isolated import, fork and Undo checkpoint journeys.");
    device::journey(area.path());
}
