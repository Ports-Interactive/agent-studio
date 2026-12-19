//! A local owner may copy exactly one session. The synthetic CLI reports
//! thread and session IDs, and the test supplies only those fixture records.
use super::*;
use studio_host::{TransferDecision as Decision, TransferNotice, TransferSource, TRANSFER_EVENT};

#[path = "import_transfer.rs"]
mod imported;
#[path = "recover.rs"]
mod recover;

fn thread(dir: &Path) -> String {
    crate::profile::records(dir, "turn/start").pop().unwrap()["threadId"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn write_rollout(
    dir: &Path,
    relative: &Path,
    session: &str,
    parent: Option<(&str, usize)>,
) -> Vec<u8> {
    let target = dir.join(relative);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    let mut meta = json!({"id":session});
    if let Some((base, end)) = parent {
        meta["history_mode"] = json!("paginated");
        meta["history_base"] =
            json!({"thread_id":base,"end_byte_offset":end,"end_ordinal_exclusive":1});
    }
    let data = format!("{}\n", json!({"type":"session_meta","payload":meta})).into_bytes();
    fs::write(target, &data).unwrap();
    data
}

fn rollout(session: &str) -> std::path::PathBuf {
    format!("sessions/2026/12/19/rollout-2026-12-19-{session}.jsonl").into()
}
fn switched(last: &Value, connection: &str) -> Value {
    let mut follow = continuation(last, "CLI TEST MESSAGE 2");
    follow["connectionId"] = json!(connection);
    follow["request"]["accountSwitch"] = json!(true);
    follow
}
fn select(host: &Client, input: &Value, account: &str) {
    let mut workspace = call(host, "load_workspace", json!({}));
    let request = &input["request"];
    workspace["conversations"] = json!([{
        "id":request["conversationId"],"settings":{"connectionId":account,"provider":request["agent"]["provider"]},
        "messages":[{"id":id(),"role":"assistant","status":"running","runId":request["runId"]}]
    }]);
    call(host, "save_workspace", json!({"workspace":workspace}));
}

fn begin(
    host: &Client,
    window: &Receiver<(String, Value)>,
    input: &Value,
    original: &str,
    from_terminal: bool,
) -> (Receiver<Reply>, String) {
    select(host, input, input["connectionId"].as_str().unwrap());
    let run = host.request("run_agent", input.clone());
    let wire = broadcast(window, TRANSFER_EVENT);
    assert!(!wire.to_string().contains(HOME));
    let TransferNotice::Open {
        ticket,
        source: TransferSource::Account(source),
        run: requested,
        destination,
        provider,
        chat,
    } = serde_json::from_value(wire).unwrap()
    else {
        panic!("no transfer")
    };
    assert_eq!(chat, input["request"]["conversationId"]);
    assert_eq!(requested, input["request"]["runId"]);
    assert_eq!(source.connection, original);
    assert_eq!(source.terminal, from_terminal);
    assert_eq!(destination.connection, input["connectionId"]);
    assert_eq!(destination.terminal, !from_terminal);
    assert_eq!(provider, input["request"]["agent"]["provider"]);
    assert_ne!(source.account, destination.account);
    (run, ticket)
}
fn settled(feed: &Receiver<Reply>) -> Result<Value, String> {
    loop {
        match next(feed) {
            Reply::Done(result) => return result,
            Reply::Event(event) => assert!(
                matches!(
                    event["kind"].as_str(),
                    Some("activity" | "progress" | "accountusage" | "timespent")
                ),
                "unexpected provider output: {event:?}"
            ),
        }
    }
}
fn closed(host: &Client, window: &Receiver<(String, Value)>, ticket: &str) {
    assert_eq!(
        broadcast(window, TRANSFER_EVENT),
        json!({"kind":"closed","ticket":ticket})
    );
    assert!(host
        .decide_transfer(ticket.to_owned(), Decision::AllowOnce)
        .is_err());
}

pub(super) fn exercise(
    host: &Client,
    root: &Path,
    workspace: &Value,
    terminal: &str,
    owner: &str,
    managed: &str,
    claude: &str,
) {
    let window = host.desktop_events().unwrap();
    let ordinary = host.events();
    let remote = host.port().events();
    let external = root.join(HOME).join(".codex");
    let private = root.join("profiles/codex").join(managed);
    let start = |account: &str| {
        let mut original = request("codex", &id(), account, "CLI TEST MESSAGE 1");
        original["request"]["agent"]["model"] = json!("fixture");
        complete(host.request("run_agent", original.clone()));
        original
    };
    let retry = |request: &Value| {
        let mut request = request.clone();
        request["request"]["runId"] = json!(id());
        request
    };
    let original = start(terminal);
    let current = thread(&external);
    let relative = rollout(&current);
    let attempt = switched(&original, managed);

    // Neither the ordinary host port nor any relay subscriber can approve
    // a transfer, including one whose opaque ticket has become known.
    let (feed, ticket) = begin(host, &window, &attempt, terminal, true);
    assert!(!private.join(&relative).exists());
    let spoof = json!({"kind":"transfer","ticket":ticket,"choice":"allowOnce"});
    assert!(error(host, "native_terminal_login", spoof.clone()).contains("Unrecognized"));
    assert!(done(&host.port().request("native_terminal_login", spoof))
        .unwrap_err()
        .contains("Unrecognized"));
    assert!(host.decide_transfer(id(), Decision::AllowOnce).is_err());
    host.decide_transfer(ticket.clone(), Decision::Cancel)
        .unwrap();
    finish(feed, "cancelled");
    closed(host, &window, &ticket);

    let stop = retry(&attempt);
    let (feed, ticket) = begin(host, &window, &stop, terminal, true);
    call(
        host,
        "cancel_run",
        json!({"runId":stop["request"]["runId"],"waitForCompletion":true}),
    );
    finish(feed, "cancelled");
    closed(host, &window, &ticket);

    let (feed, ticket) = begin(host, &window, &retry(&attempt), terminal, true);
    host.set_terminal_permissions(terminal, owner, "codex", None)
        .unwrap();
    host.set_terminal_permissions(
        terminal,
        owner,
        "codex",
        Some(TerminalPermissions::default()),
    )
    .unwrap();
    assert!(settled(&feed).unwrap_err().contains("changed"));
    closed(host, &window, &ticket);
    assert!(!private.join(&relative).exists());

    // Editing the selected connection while the dialog is visible must
    // invalidate the original choice even though both logins still work.
    for decision in [Decision::AllowOnce, Decision::SavedMessages] {
        let stale = retry(&attempt);
        let (feed, ticket) = begin(host, &window, &stale, terminal, true);
        select(host, &stale, terminal);
        host.decide_transfer(ticket.clone(), decision).unwrap();
        assert!(settled(&feed).unwrap_err().contains("changed"));
        closed(host, &window, &ticket);
        assert!(!private.join(&relative).exists());
    }
    let approve = |input: &Value, from: &str, external: bool| {
        let (feed, ticket) = begin(host, &window, input, from, external);
        host.decide_transfer(ticket.clone(), Decision::AllowOnce)
            .unwrap();
        closed(host, &window, &ticket);
        feed
    };
    // Missing or damaged source records cannot silently downgrade to a
    // fresh chat. The same binding can be retried after a failed attempt.
    assert!(settled(&approve(&retry(&attempt), terminal, true))
        .unwrap_err()
        .contains("could not be found"));
    let parent = id();
    let first = rollout(&parent);
    let prefix = write_rollout(&external, &first, &parent, None);
    let extended = [prefix.as_slice(), b"{\"type\":\"later_record\"}\n"].concat();
    fs::write(external.join(&first), &extended).unwrap();
    let data = write_rollout(
        &external,
        &relative,
        &current,
        Some((&parent, prefix.len())),
    );
    fs::write(external.join(&relative), &data[..data.len() - 1]).unwrap();
    assert!(settled(&approve(&retry(&attempt), terminal, true))
        .unwrap_err()
        .contains("unfinished record"));
    assert!(!private.join(&first).exists());
    fs::write(external.join(&relative), &data).unwrap();
    let target = private.join(&relative);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, "Existing account history").unwrap();
    assert!(settled(&approve(&retry(&attempt), terminal, true))
        .unwrap_err()
        .contains("different transcript"));
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "Existing account history"
    );
    assert!(!private.join(&first).exists());
    fs::remove_file(&target).unwrap();
    let duplicate = private.join("sessions").join(relative.file_name().unwrap());
    fs::write(&duplicate, "Other day").unwrap();
    assert!(settled(&approve(&retry(&attempt), terminal, true))
        .unwrap_err()
        .contains("different rollout"));
    assert_eq!(fs::read_to_string(&duplicate).unwrap(), "Other day");
    fs::remove_file(&duplicate).unwrap();
    let alias = external.join("unrelated.log");
    fs::hard_link(external.join(&relative), &alias).unwrap();
    assert!(settled(&approve(&retry(&attempt), terminal, true)).is_err());
    assert_eq!(fs::read(&alias).unwrap(), data);
    assert!(!target.exists());
    fs::remove_file(&alias).unwrap();

    // A collision in the archive is still a duplicate thread ID even
    // though the selected account has no active rollout for this thread.
    let archive = private
        .join("archived_sessions")
        .join(relative.file_name().unwrap());
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&archive, &data).unwrap();
    assert!(settled(&approve(&retry(&attempt), terminal, true))
        .unwrap_err()
        .contains("different rollout"));
    assert!(!target.exists());
    assert!(!private.join(&first).exists());
    assert_eq!(fs::read(&archive).unwrap(), data);
    fs::remove_file(&archive).unwrap();

    let accepted = retry(&attempt);
    complete(approve(&accepted, terminal, true));
    assert_eq!(fs::read(&target).unwrap(), data);
    assert_eq!(fs::read(private.join(&first)).unwrap(), prefix);
    assert_eq!(fs::read(external.join(&first)).unwrap(), extended);
    assert_eq!(
        crate::profile::records(&private, "thread/fork")
            .pop()
            .unwrap()["from"],
        current
    );
    assert_eq!(
        crate::profile::records(&private, "turn/start")
            .pop()
            .unwrap()["receivedInitial"],
        false
    );
    // The reverse transfer needs a new local decision and stages into
    // the effective login's sessions tree, never the private shadow.
    let source = thread(&private);
    let to = rollout(&source);
    let back_data = write_rollout(&private, &to, &source, None);
    let back = switched(&accepted, terminal);
    complete(approve(&back, managed, false));
    assert_eq!(fs::read(external.join(&to)).unwrap(), back_data);
    assert!(!root
        .join("profiles/codex")
        .join(terminal)
        .join(&to)
        .exists());
    assert_eq!(
        crate::profile::records(&external, "thread/fork")
            .pop()
            .unwrap()["from"],
        source
    );
    complete(host.request("run_agent", continuation(&back, "CLI TEST MESSAGE 3")));

    let without = start(terminal);
    let declined = switched(&without, managed);
    let (feed, ticket) = begin(host, &window, &declined, terminal, true);
    host.decide_transfer(ticket.clone(), Decision::SavedMessages)
        .unwrap();
    let events = complete(feed);
    closed(host, &window, &ticket);
    assert!(events
        .iter()
        .any(|row| row["kind"] == "activity"
            && row["text"] == "Waiting for confirmation on the desktop"));
    assert!(!events.iter().any(|row| row.to_string().contains(&ticket)));
    assert!(events
        .iter()
        .any(|row| row["id"] == "studio-session-bootstrap"
            && row["text"].as_str().unwrap().contains("saved messages")));
    assert_eq!(
        crate::profile::records(&private, "turn/start")
            .pop()
            .unwrap()["receivedInitial"],
        true
    );
    assert_eq!(fs::read(external.join(&relative)).unwrap(), data);
    // A retired terminal profile does not become a silent transfer
    // instruction from account balancing or an authenticated peer.
    let disconnected = start(terminal);
    let bound = thread(&external);
    let relative = rollout(&bound);
    let retained = write_rollout(&external, &relative, &bound, None);
    host.set_terminal_permissions(terminal, owner, "codex", None)
        .unwrap();
    let mut implicit = switched(&disconnected, managed);
    implicit["request"]["accountSwitch"] = json!(false);
    select(host, &implicit, managed);
    assert!(settled(&host.request("run_agent", implicit))
        .unwrap_err()
        .contains("previous account profile"));
    let selected = switched(&disconnected, managed);
    select(host, &selected, managed);
    let feed = host.request("run_agent", selected.clone());
    let wire = broadcast(&window, TRANSFER_EVENT);
    let TransferNotice::Open {
        ticket,
        destination,
        source: TransferSource::Retired,
        run,
        ..
    } = serde_json::from_value(wire).unwrap()
    else {
        panic!("No saved-message confirmation")
    };
    assert_eq!(destination.connection, managed);
    assert_eq!(run, selected["request"]["runId"]);
    assert!(host
        .decide_transfer(ticket.clone(), Decision::AllowOnce)
        .is_err());
    host.decide_transfer(ticket.clone(), Decision::SavedMessages)
        .unwrap();
    let events = complete(feed);
    closed(host, &window, &ticket);
    assert!(events
        .iter()
        .any(|row| row["id"] == "studio-session-bootstrap"));
    assert_eq!(
        crate::profile::records(&private, "turn/start")
            .pop()
            .unwrap()["receivedInitial"],
        true
    );
    assert_eq!(fs::read(external.join(&relative)).unwrap(), retained);
    assert!(!private.join(&relative).exists());
    host.set_terminal_permissions(
        terminal,
        owner,
        "codex",
        Some(TerminalPermissions::default()),
    )
    .unwrap();

    imported::exercise(host, root, workspace, &window, terminal, managed);
    delegated_claude(host, root, workspace, claude, &window);
    recover::exercise(host, root, workspace, claude, &window);
    for receiver in [remote, ordinary, window] {
        assert!(!receiver.try_iter().any(|(name, _)| name == TRANSFER_EVENT));
    }
}

fn delegated_claude(
    host: &Client,
    root: &Path,
    workspace: &Value,
    terminal: &str,
    window: &Receiver<(String, Value)>,
) {
    let mut current = workspace.clone();
    let account = id();
    let managed = id();
    let environment = current["fleet"]["environments"][0]["id"].clone();
    current["fleet"]["accounts"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":account,"provider":"claude","name":"Second Claude","purpose":"personal"
        }));
    current["fleet"]["connections"].as_array_mut().unwrap().push(json!({
        "id":managed,"accountId":account,"environmentId":environment,"profile":"isolated","sharedContext":"none"
    }));
    call(host, "save_workspace", json!({"workspace":current}));
    let approved = root.join(HOME).join(".claude");
    let shadow = root.join("profiles/claude").join(terminal);
    let private = root.join("profiles/claude").join(&managed);
    fs::create_dir_all(shadow.join("projects")).unwrap();
    let chat = id();
    let original = request("claude", &chat, terminal, "CLI TEST MESSAGE 1");
    complete(host.request("run_agent", original.clone()));
    let latest = |profile: &Path| crate::profile::records(profile, "user").pop().unwrap();
    let session = latest(&approved)["session"].clone();
    let release = || {
        call(
            host,
            "release_conversation",
            json!({"conversationId":chat,"closed":true}),
        )
    };
    release();
    let second = continuation(&original, "CLI TEST MESSAGE 2");
    complete(host.request("run_agent", second.clone()));
    // The empty shadow must not cause a scan of personal projects or
    // turn a valid native resume into a fresh display-only conversation.
    let resumed = latest(&approved);
    assert_eq!(resumed["resumed"], true);
    assert_eq!(resumed["session"], session);
    assert_eq!(resumed["receivedInitial"], false);
    let session = session.as_str().unwrap();
    let relative = PathBuf::from(format!("projects/selected/{session}.jsonl"));
    let original_file = approved.join(&relative);
    fs::create_dir_all(original_file.parent().unwrap()).unwrap();
    let data = format!("{}\n", json!({"type":"assistant","sessionId":session}));
    fs::write(&original_file, &data).unwrap();
    fs::create_dir_all(shadow.join("projects/selected")).unwrap();
    fs::write(shadow.join(&relative), "Incorrect shadow profile").unwrap();
    let moved = switched(&second, &managed);
    let (feed, ticket) = begin(host, window, &moved, terminal, true);
    host.decide_transfer(ticket.clone(), Decision::AllowOnce)
        .unwrap();
    closed(host, window, &ticket);
    complete(feed);
    let transferred = latest(&private);
    assert_eq!(transferred["resumed"], true);
    assert_eq!(transferred["receivedInitial"], false);
    assert_eq!(fs::read_to_string(&original_file).unwrap(), data);
    assert_eq!(
        fs::read_to_string(shadow.join(&relative)).unwrap(),
        "Incorrect shadow profile"
    );
    release();
    fs::create_dir_all(private.join("projects")).unwrap();
    let events = complete(host.request("run_agent", continuation(&moved, "CLI TEST MESSAGE 4")));
    assert!(events
        .iter()
        .any(|event| event["id"] == "studio-session-missing"));
    assert_eq!(latest(&private)["resumed"], false);
    call(host, "save_workspace", json!({"workspace":workspace}));
}
