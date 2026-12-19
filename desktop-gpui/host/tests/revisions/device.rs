//! A new local user tree wholly inside the generated .studio-qa profile.
//! Both the default private reader and the opt-in device reader see actual
//! files and talk only to this test binary's protocol fixtures.
use super::*;

const ORG: &str = "df7d6408-5ea6-4299-92c1-5870eb8a2dc8";
const BIG: usize = 16 * 1024 * 1024 + 7;

fn write(path: &Path, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn desktop(home: &Path, project: &Path, org: &str, title: &str, large: bool) -> std::path::PathBuf {
    let desktop = home.join(if cfg!(windows) {
        if org == ORG {
            "local/Claude-Data/installation-A"
        } else {
            "local/Packages/Claude_fixture/LocalCache/Roaming/Claude"
        }
    } else if cfg!(target_os = "macos") {
        "Library/Application Support/Claude"
    } else {
        ".config/Claude"
    });
    let session = id();
    let root = desktop
        .join("claude-code-sessions")
        .join("synthetic-account")
        .join(org);
    write(
        &root.join(format!("local_{}.json", id())),
        json!({"cliSessionId":session,"title":title,"isArchived":true,"cwd":project}).to_string(),
    );
    // Same-shaped records with unrelated filenames are not a source.
    write(
        &root.join("settings.json"),
        json!({"cliSessionId":session,"title":"Do not open"}).to_string(),
    );
    let first = id();
    let answer = if large {
        format!("{}End of device answer", "p".repeat(BIG))
    } else {
        "Water weekly.".into()
    };
    let records = [
        json!({"type":"user","uuid":first,"parentUuid":null,"isSidechain":false,"sessionId":session,
            "message":{"role":"user","content":"How often should I water the trees?"},"timestamp":STAMP,"cwd":project,"entrypoint":"cli"}),
        json!({"type":"assistant","uuid":id(),"parentUuid":first,"isSidechain":false,"sessionId":session,"cwd":project,
            "timestamp":"2026-12-17T13:42:09.000Z","effort":"high","message":{"id":"a1","model":"claude-opus-4-7","role":"assistant",
            "content":[{"type":"text","text":answer}],"usage":{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":5}}}),
    ];
    let data = records.iter().map(|r| format!("{r}\n")).collect::<String>();
    let path = home
        .join(".claude/projects/orchard")
        .join(format!("{session}.jsonl"));
    write(&path, data);
    path
}

fn fixture(host: &Client, root: &Path) -> Value {
    assert!(root.join(".studio-qa").is_file());
    let mut workspace = call(host, "load_workspace", json!({}));
    let fleet = &mut workspace["fleet"];
    // Deliberately put a different Claude organization first in Connections.
    let account = id();
    let other = id();
    let environment = fleet["environments"][0]["id"].clone();
    fleet["accounts"].as_array_mut().unwrap().insert(
        0,
        json!({"id":account,"provider":"claude","name":"Other team","purpose":"personal"}),
    );
    fleet["connections"].as_array_mut().unwrap().insert(0,json!({"id":other,"environmentId":environment,"accountId":account,"profile":"isolated","sharedContext":"none"}));
    write(
        &root
            .join("profiles/claude")
            .join(&other)
            .join(".fixture-org"),
        id(),
    );
    call(host, "save_workspace", json!({"workspace":workspace}));
    let project = root.join("projects/Revise");
    let home = root.join("fixture-history");
    let matching = desktop(&home, &project, ORG, "Orchard on this computer", false);
    let unknown = desktop(&home, &project, &id(), "Different organization", true);
    let codex = home.join(".codex");
    let thread = id();
    let file = codex
        .join("sessions")
        .join(format!("rollout-2026-12-19T04-18-00-{thread}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":thread,"source":"cli","cwd":project,"timestamp":STAMP}});
    let first = json!({"type":"event_msg","payload":{"type":"user_message","message":"Inspect the orchard"}});
    write(&file, format!("{meta}\n{first}\n"));
    write(
        &codex.join("session_index.jsonl"),
        format!("{}\n", json!({"id":thread,"thread_name":"Device Codex"})),
    );
    write(&codex.join("auth.json"), "synthetic decoy");
    write(&codex.join("config.toml"), "synthetic decoy");
    write(&home.join(".claude/.credentials.json"), "synthetic decoy");
    json!({"matching":matching,"unknown":unknown,"file":file,"other":other,"session":thread})
}

pub(super) fn stage(area: &Path) {
    let root = area.join("profile");
    let host = Client::start_with_cli_dir(&root, &area.join("cli")).unwrap();
    let fixture = fixture(&host, &root);
    write(&area.join("device.json"), fixture.to_string());
    host.shutdown();
}

fn scan(host: &Client, meta: &Meta, device: &Value) -> (studio_host::DeviceHistory, Catalog) {
    let (reader, sources) = host.device_history().unwrap();
    let mut catalog = Catalog::default();
    assert!(catalog.begin_read());
    let sources = catalog.sources(Source::parse(sources));
    assert_eq!(sources.len(), 2);
    assert!(reader.list(&format!("claude:{}:default", id())).is_err());
    assert!(reader
        .list(&format!(
            "claude:{}:{}",
            sources[0].environment_id,
            device["other"].as_str().unwrap()
        ))
        .is_err());
    for source in sources {
        let data = reader.list(&source.id).unwrap();
        let body = data.to_string();
        assert!(!body.contains("fixture-history"));
        assert!(!body.contains(device["session"].as_str().unwrap()));
        for row in data["chats"].as_array().unwrap() {
            match row["title"].as_str().unwrap() {
                "Orchard on this computer" => {
                    assert_eq!(row["origin"], "desktop");
                    assert_eq!(row["archived"], true);
                    assert_ne!(row["connectionId"], device["other"]);
                    assert!(row["connectionId"].is_string());
                }
                "Different organization" => {
                    assert_eq!(row["origin"], "desktop");
                    assert!(row["connectionId"].is_null());
                    assert!(row["unavailable"].is_string());
                }
                "Device Codex" => assert!(row["connectionId"].is_string()),
                _ => panic!("Only device history should be visible"),
            }
        }
        let list = Listing::parse(source.clone(), data).unwrap();
        assert!(catalog.listed(&source, Ok(list), &meta.fleet));
    }
    assert_eq!(catalog.selection(), (0, 3));
    catalog.choose_visible();
    (reader, catalog)
}

fn stale(host: &Client, root: &Path, device: &Value, meta: &Meta) {
    let (reader, mut listing) = scan(host, meta, device);
    let mut next = listing.start();
    let mut broken = 0;
    while let Some(job) = next {
        if job.connection.is_some() && job.provider.name() == "Claude" {
            let file = Path::new(device["matching"].as_str().unwrap());
            let original = fs::read(file).unwrap();
            write(file, b"unfinished");
            assert!(reader.import(job.args()).is_err());
            assert!(!root
                .join("imports")
                .join(format!("{}.json", job.id))
                .exists());
            write(file, original);
            broken += 1;
        }
        next = listing.finished(&job, Err("Reset listing.".into()));
    }
    assert_eq!(broken, 1);
    let (fresh, mut second) = scan(host, meta, device);
    let job = second.start().unwrap();
    assert!(
        reader.import(job.args()).is_err(),
        "dialog keys must not cross a refresh"
    );
    let workspace = call(host, "load_workspace", json!({}));
    let mut changed = workspace.clone();
    changed["fleet"]["accounts"][0]["name"] = json!("Changed while listing");
    call(host, "save_workspace", json!({"workspace":changed}));
    assert!(fresh.import(job.args()).is_err());
    call(host, "save_workspace", json!({"workspace":workspace}));
}

pub(super) fn journey(area: &Path) {
    let root = area.join("profile");
    let cli = area.join("cli");
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    assert!(host.device_history_available());
    let command = "native_device_history";
    let args = json!({"dialog":id(),"method":"open","args":{}});
    assert!(!error(&host, command, args.clone()).is_empty());
    assert!(crate::done(&host.request_json(command, args.to_string().into_bytes())).is_err());
    let (empty, sources) = host.device_history().unwrap();
    for source in Source::parse(sources).unwrap() {
        let answer = empty.list(&source.id).unwrap();
        assert!(answer["chats"].as_array().unwrap().is_empty());
    }
    drop(empty);
    assert!(!root.join("fixture-history").exists());
    let device = fixture(&host, &root);
    let mut workspace = call(&host, "load_workspace", json!({}));
    let meta: Meta = serde_json::from_value(workspace.clone()).unwrap();
    for source in Source::parse(call(&host, "list_import_sources", json!({}))).unwrap() {
        let answer = call(&host, "list_importable_chats", json!({"source":source.id}));
        assert!(!answer.to_string().contains("Orchard on this computer"));
    }
    stale(&host, &root, &device, &meta);
    let (reader, mut catalog) = scan(&host, &meta, &device);
    let mut next = catalog.start();
    let mut resume = None;
    let mut resume_codex = None;
    let mut count = 0;
    while let Some(job) = next {
        let mut wrong = job.args();
        wrong["connectionId"] = device["other"].clone();
        assert!(reader.import(wrong).is_err());
        let mut injected = job.args();
        injected["path"] = json!(root);
        assert!(reader.import(injected).is_err());
        assert!(!error(&host, "import_chat", job.args()).is_empty());
        let data = reader.import(job.args()).unwrap();
        let imported = job.convert(data, &meta, 123).unwrap();
        let chat = imported.chat;
        let record = load(&root.join("imports").join(format!("{}.json", chat.id)));
        let marker = record["path"].as_str().unwrap();
        assert!(marker.starts_with(&format!("device/{}-", chat.id)));
        let kept = root
            .join("imports")
            .join(marker)
            .parent()
            .unwrap()
            .to_path_buf();
        assert!(kept.is_dir());
        assert!(!record.to_string().contains("fixture-history"));
        match chat.title.as_str() {
            "Orchard on this computer" => {
                let session = record["session"].as_str().unwrap();
                let retained = kept
                    .join("projects/selected")
                    .join(format!("{session}.jsonl"));
                assert_eq!(
                    fs::read(retained).unwrap(),
                    fs::read(device["matching"].as_str().unwrap()).unwrap()
                );
                assert_eq!(chat.messages.len(), 2);
                assert_eq!(
                    chat.settings.connection_id.as_deref(),
                    workspace["preferences"]["connectionByProvider"]["claude"].as_str()
                );
                resume = Some((chat.clone(), session.to_string()));
            }
            "Different organization" => {
                assert!(chat.settings.connection_id.is_none());
                let answer = chat.messages[1].text();
                assert!(answer.len() > BIG && answer.ends_with("End of device answer"));
            }
            "Device Codex" => {
                assert_eq!(chat.messages.len(), 4);
                assert_eq!(chat.messages[1].text(), "Three green and two yellow.");
                assert_eq!(chat.messages[3].status, Status::Cancelled);
                assert!(
                    chat.messages[0].list("images").is_empty(),
                    "linked files are not consented content"
                );
                assert!(imported.notes.iter().any(|s| s.contains("2 images")));
                assert!(!kept.join("auth.json").exists());
                assert_eq!(fs::read_dir(kept.join("sessions")).unwrap().count(), 1);
                resume_codex = Some(chat.clone());
            }
            _ => panic!("unexpected device title"),
        }
        workspace["conversations"]
            .as_array_mut()
            .unwrap()
            .push(json!(chat));
        call(&host, "save_workspace", json!({"workspace":workspace}));
        count += 1;
        next = catalog.finished(&job, Ok(imported.notes.len()));
    }
    assert_eq!(count, 3);
    assert!(!fs::read_dir(root.join("tmp"))
        .unwrap()
        .flatten()
        .any(|f| f.file_name().to_string_lossy().starts_with("read-history-")));
    drop(reader);
    drop(workspace);
    host.shutdown();

    // The new chat must keep working after the external user store moved.
    let file = Path::new(device["matching"].as_str().unwrap());
    let original = fs::read(file).unwrap();
    let moved = file.with_extension("moved");
    fs::rename(file, &moved).unwrap();
    let codex_file = Path::new(device["file"].as_str().unwrap());
    let rollout = fs::read(codex_file).unwrap();
    let codex_moved = codex_file.with_extension("moved");
    fs::rename(codex_file, &codex_moved).unwrap();
    let host = Client::start_with_cli_dir(&root, &cli).unwrap();
    let (chat, session) = resume.unwrap();
    let saved = call(&host, "load_workspace", json!({}));
    assert_eq!(saved["conversations"].as_array().unwrap().len(), 6);
    let connection = chat.settings.connection_id.as_deref().unwrap();
    let mut run = request("claude", &chat.id, connection, "More orchard questions");
    run["request"]["agent"]["model"] = json!("opus");
    run["request"]["location"] = json!(chat.location);
    run["request"]["messages"] = json!([
        {"role":"user","text":chat.messages[0].text()},
        {"role":"assistant","text":chat.messages[1].text()},
        {"role":"user","text":"More orchard questions"}
    ]);
    run["request"]["lastReply"] = json!({"runId":chat.messages[1].run_id});
    complete(host.request("run_agent", run));
    let continued = crate::profile::records(&root.join("profiles/claude").join(connection), "user")
        .pop()
        .unwrap();
    assert_eq!(continued["resumed"], true);
    assert_ne!(continued["session"], session);
    assert!(!file.exists());
    assert_eq!(fs::read(moved).unwrap(), original);

    let chat = resume_codex.unwrap();
    let connection = chat.settings.connection_id.as_deref().unwrap();
    let mut run = request("codex", &chat.id, connection, "Which pear variety?");
    run["request"]["agent"]["model"] = json!("fixture");
    run["request"]["location"] = json!(chat.location);
    run["request"]["messages"] = json!([
        {"role":"user","text":chat.messages[0].text()},
        {"role":"assistant","text":chat.messages[1].text()},
        {"role":"user","text":chat.messages[2].text()},
        {"role":"assistant","text":chat.messages[3].text()},
        {"role":"user","text":"Which pear variety?"}
    ]);
    run["request"]["lastReply"] = json!({"runId":chat.messages[3].run_id});
    complete(host.request("run_agent", run));
    let forks =
        crate::profile::records(&root.join("profiles/codex").join(connection), "thread/fork");
    assert_eq!(
        forks.len(),
        1,
        "use the captured Codex history, not a fresh thread"
    );
    assert_eq!(forks[0]["from"], device["session"]);
    assert_ne!(forks[0]["threadId"], device["session"]);
    assert!(!codex_file.exists());
    assert_eq!(fs::read(codex_moved).unwrap(), rollout);
    host.shutdown();
    println!("Passed opt-in device history, organization boundaries, private continuation and large transcript.");
}
