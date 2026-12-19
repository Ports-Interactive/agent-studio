//! First replies to imported Codex chats. The synthetic CLI forks by
//! ID, so assert the actual lineage on disk as well as the wire method.
use super::*;

fn run(chat: &str, terminal: &str, imported: &Value) -> Value {
    let mut input = request("codex", chat, terminal, "CLI TEST MESSAGE 2");
    input["request"]["agent"]["model"] = json!("fixture");
    input["request"]["location"] = imported["location"].clone();
    input["request"]["messages"] = json!([
        {"role":"user","text":"CLI TEST MESSAGE 1"},
        {"role":"assistant","text":"Checking for pears."},
        {"role":"user","text":"CLI TEST MESSAGE 2"}
    ]);
    input
}

pub(super) fn exercise(
    host: &Client,
    root: &Path,
    workspace: &Value,
    window: &Receiver<(String, Value)>,
    terminal: &str,
    managed: &str,
) {
    let place = workspace["fleet"]["environments"][0]["id"]
        .as_str()
        .unwrap();
    let project = root.join("projects/Revise");
    fs::create_dir_all(&project).unwrap();
    let private = root.join("profiles/codex").join(managed);
    let shadow = root.join("profiles/codex").join(terminal);
    let external = root.join(HOME).join(".codex");
    let fresh = id();
    let file = rollout(&fresh);
    let data = write_rollout(&private, &file, &fresh, None);
    fs::write(private.join(".history-fixture"), &fresh).unwrap();

    let source = format!("codex:{place}:{managed}");
    let listing = call(host, "list_importable_chats", json!({"source":source}));
    let entry = &listing["chats"][0];
    assert_eq!(listing["chats"].as_array().unwrap().len(), 1);
    assert!(entry["session"]
        .as_str()
        .is_some_and(|key| !key.is_empty() && key != fresh));
    let chat = id();
    let result = call(
        host,
        "import_chat",
        json!({"key":entry["key"],"conversationId":chat,"connectionId":terminal}),
    );
    assert_eq!(result["connectionId"], terminal);
    let binding: Value =
        serde_json::from_slice(&fs::read(root.join(format!("imports/{chat}.json"))).unwrap())
            .unwrap();
    assert_eq!(binding["session"], fresh);
    assert_eq!(binding["source"]["connectionId"], managed);
    let input = run(&chat, terminal, &result);
    let (feed, ticket) = begin(host, window, &input, managed, false);
    assert!(!external.join(&file).exists());
    host.decide_transfer(ticket.clone(), Decision::AllowOnce)
        .unwrap();
    closed(host, window, &ticket);
    let events = complete(feed);
    assert!(events.iter().any(|event| event["id"] == "studio-import"));
    assert_eq!(fs::read(external.join(&file)).unwrap(), data);
    assert_eq!(fs::read(private.join(&file)).unwrap(), data);
    assert!(!shadow.join(&file).exists());
    let latest = || {
        crate::profile::records(&external, "thread/fork")
            .pop()
            .unwrap()["from"]
            .clone()
    };
    assert_eq!(latest(), fresh);
    // Normal continuation needs neither an import prompt nor a copy.
    let resumed = thread(&external);
    complete(host.request("run_agent", continuation(&input, "CLI TEST MESSAGE 3")));
    assert_eq!(thread(&external), resumed);

    // Device import captured exactly one private transcript. The original
    // may be gone when the selected terminal login is asked to continue it.
    for (missing, archived) in [(false, false), (false, true), (true, false)] {
        let session = id();
        let rollout = format!("sessions/rollout-2026-12-19T04-18-00-{session}.jsonl");
        let original_path = if archived {
            rollout.replacen("sessions/", "archived_sessions/", 1)
        } else {
            rollout.clone()
        };
        let origin = root.join("fixture-history/.codex").join(&original_path);
        fs::create_dir_all(origin.parent().unwrap()).unwrap();
        let meta = json!({"type":"session_meta","payload":{"id":session,"source":"cli","cwd":project,"timestamp":"2026-12-19T04:18:00.000Z"}});
        let content = json!({"type":"event_msg","payload":{"type":"user_message","message":"Inspect the orchard"}});
        let data = format!("{meta}\n{content}\n");
        fs::write(&origin, &data).unwrap();
        let (reader, _) = host.device_history().unwrap();
        let rows = reader.list(&format!("codex:{place}:default")).unwrap();
        let entry = &rows["chats"][0];
        assert_eq!(rows["chats"].as_array().unwrap().len(), 1);
        assert_eq!(entry["archived"].as_bool().unwrap_or(false), archived);
        assert!(entry["session"]
            .as_str()
            .is_some_and(|key| !key.is_empty() && key != session));
        assert_eq!(entry["connectionId"], terminal);
        let chat = id();
        let imported = reader
            .import(json!({"key":entry["key"],"conversationId":chat,"connectionId":terminal}))
            .unwrap();
        drop(reader);
        let record: Value =
            serde_json::from_slice(&fs::read(root.join(format!("imports/{chat}.json"))).unwrap())
                .unwrap();
        assert_eq!(record["session"], session);
        assert!(record["source"]["connectionId"].is_null());
        let kept = root
            .join("imports")
            .join(record["path"].as_str().unwrap())
            .parent()
            .unwrap()
            .to_owned();
        assert!(kept.starts_with(root.join("imports/device")));
        assert_eq!(fs::read_to_string(kept.join(&rollout)).unwrap(), data);
        let moved = origin.with_extension("kept");
        fs::rename(&origin, &moved).unwrap();
        if missing {
            fs::rename(&kept, kept.with_extension("moved")).unwrap();
        }
        let input = run(&chat, terminal, &imported);
        select(host, &input, terminal);
        let feed = host.request("run_agent", input);
        let wire = broadcast(window, TRANSFER_EVENT);
        let TransferNotice::Open {
            ticket,
            source,
            destination,
            ..
        } = serde_json::from_value(wire).unwrap()
        else {
            panic!("No import choice")
        };
        assert_eq!(destination.connection, terminal);
        assert!(destination.terminal);
        assert!(!external.join(&rollout).exists());
        if missing {
            assert_eq!(source, TransferSource::MissingImport);
            assert!(host
                .decide_transfer(ticket.clone(), Decision::AllowOnce)
                .is_err());
            host.decide_transfer(ticket.clone(), Decision::SavedMessages)
                .unwrap();
        } else {
            assert_eq!(source, TransferSource::StudioImport);
            host.decide_transfer(ticket.clone(), Decision::AllowOnce)
                .unwrap();
        }
        closed(host, window, &ticket);
        let events = complete(feed);
        if missing {
            assert!(events
                .iter()
                .any(|row| row["id"] == "studio-session-bootstrap"));
            assert!(!events.iter().any(|row| row["id"] == "studio-import"));
            assert!(!external.join(&rollout).exists());
            assert_ne!(latest(), session);
            assert_eq!(
                crate::profile::records(&external, "turn/start")
                    .pop()
                    .unwrap()["receivedInitial"],
                true
            );
        } else {
            assert_eq!(fs::read_to_string(external.join(&rollout)).unwrap(), data);
            assert_eq!(fs::read_to_string(kept.join(&rollout)).unwrap(), data);
            assert_eq!(latest(), session);
        }
        if archived {
            // New private snapshots are active only inside the reader.
            // No external archive has been moved or modified.
            assert!(!external.join(&original_path).exists());
        }
        assert!(!shadow.join(&rollout).exists());
        assert!(!origin.exists());
        assert_eq!(fs::read_to_string(moved).unwrap(), data);
    }
    call(host, "save_workspace", json!({"workspace":workspace}));
}
