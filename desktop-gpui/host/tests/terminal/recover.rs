//! The Studio binding is retained until a new CLI explicitly confirms its
//! identity. No process is relaunched merely because an earlier one failed.
use super::*;

fn invoke(host: &Client, account: &str, last: &Value) -> (String, Receiver<Reply>) {
    let mut input = last.clone();
    let run = id();
    input["request"]["runId"] = json!(run);
    select(host, &input, account);
    (run, host.request("run_agent", input))
}
fn refused(host: &Client, root: &Path, account: &str, input: &Value, session: &str, mode: &str) {
    let marker = root.join(HOME).join(".fixture-no-resume");
    fs::write(&marker, format!("{session} {mode}")).unwrap();
    let (_, feed) = invoke(host, account, input);
    let mut chunks = Vec::new();
    loop {
        match next(&feed) {
            Reply::Event(event) => {
                assert_ne!(
                    event["kind"], "text",
                    "a refused response cannot publish a final reply"
                );
                if event["kind"] == "progress" && event["id"] == "fixture" {
                    chunks.push(event["text"].clone());
                }
                assert_ne!(event["id"], "studio-session-bootstrap");
            }
            Reply::Done(result) => {
                let message = result.unwrap_err();
                assert_eq!(
                    message.contains("Retry to start a new session"),
                    matches!(mode, "stderr" | "result"),
                    "{mode} {message}"
                );
                assert!(!message.contains(session));
                break;
            }
        }
    }
    assert!(!marker.exists());
    assert_eq!(
        chunks,
        if mode == "partial" {
            vec![json!("Partial answer")]
        } else {
            vec![]
        }
    );
}

pub(super) fn exercise(
    host: &Client,
    root: &Path,
    workspace: &Value,
    account: &str,
    window: &Receiver<(String, Value)>,
) {
    let home = root.join(HOME).join(".claude");
    let owner = workspace["fleet"]["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|connection| connection["id"] == account)
        .unwrap()["accountId"]
        .as_str()
        .unwrap();
    let permission = |allow: bool| {
        host.set_terminal_permissions(
            account,
            owner,
            "claude",
            allow.then_some(TerminalPermissions::default()),
        )
        .unwrap()
    };
    let initial = || {
        let chat = id();
        let mut original = request("claude", &chat, account, "CLI TEST MESSAGE 1");
        original["request"]["agent"]["model"] = json!("opus");
        complete(host.request("run_agent", original.clone()));
        call(
            host,
            "release_conversation",
            json!({"conversationId":chat,"closed":true}),
        );
        let path = root.join(format!("native-sessions/{chat}.json"));
        let native: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        (
            native["id"].as_str().unwrap().to_owned(),
            path,
            continuation(&original, "CLI TEST MESSAGE 2"),
        )
    };
    // A wrong session or even a partial reply rules recovery out. A
    // deliberate retry reuses the same session without a confirmation.
    for mode in ["wrong", "partial"] {
        let (id, path, input) = initial();
        refused(host, root, account, &input, &id, mode);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap()["id"],
            id
        );
        complete(invoke(host, account, &input).1);
        let latest = crate::profile::records(&home, "user").pop().unwrap();
        assert_eq!(latest["resumed"], true);
        assert_eq!(latest["session"], id);
    }

    let (id, path, input) = initial();
    let before = fs::read(&path).unwrap();
    let users = || crate::profile::records(&home, "user");
    let count = users().len();
    let unchanged = || {
        assert_eq!(
            fs::read(&path).unwrap(),
            before,
            "old native binding changed before confirmation"
        );
        assert_eq!(users().len(), count, "a prompt was sent without approval");
    };
    let prompt = |mode: &str| {
        refused(host, root, account, &input, &id, mode);
        unchanged();
        let (attempt, feed) = invoke(host, account, &input);
        let wire = broadcast(window, TRANSFER_EVENT);
        assert!(!wire.to_string().contains(&id));
        let TransferNotice::Open {
            ticket,
            provider,
            run,
            chat,
            source: TransferSource::MissingSession,
            destination,
        } = serde_json::from_value(wire).unwrap()
        else {
            panic!("missing recovery offer")
        };
        assert_eq!(attempt, run);
        assert_eq!(provider, "claude");
        assert_eq!(chat, input["request"]["conversationId"]);
        assert_eq!(destination.connection, account);
        assert_eq!(destination.account, owner);
        assert!(destination.terminal);
        assert!(host
            .decide_transfer(ticket.clone(), Decision::AllowOnce)
            .is_err());
        unchanged();
        (ticket, feed)
    };

    let (ticket, feed) = prompt("stderr");
    host.decide_transfer(ticket.clone(), Decision::Cancel)
        .unwrap();
    closed(host, window, &ticket);
    finish(feed, "cancelled");
    unchanged();

    let (ticket, feed) = prompt("result");
    permission(false);
    permission(true);
    closed(host, window, &ticket);
    assert!(settled(&feed).unwrap_err().contains("changed"));
    assert!(host
        .decide_transfer(ticket, Decision::SavedMessages)
        .is_err());
    unchanged();

    let (ticket, feed) = prompt("stderr");
    let changed = crate::id();
    select(host, &input, &changed);
    host.decide_transfer(ticket.clone(), Decision::SavedMessages)
        .unwrap();
    closed(host, window, &ticket);
    assert!(settled(&feed).unwrap_err().contains("changed"));
    unchanged();

    // A grant withdrawn between refusal and retry retires the receipt
    // irreversibly, even if the user immediately granted it again.
    refused(host, root, account, &input, &id, "result");
    permission(false);
    permission(true);
    let (ticket, feed) = prompt("result");
    host.decide_transfer(ticket.clone(), Decision::SavedMessages)
        .unwrap();
    closed(host, window, &ticket);
    let events = complete(feed);
    assert!(events.iter().any(|e| e["id"] == "studio-session-bootstrap"));
    let launched = users();
    assert_eq!(launched.len(), count + 1);
    let last = launched.last().unwrap();
    assert_eq!(last["resumed"], false);
    // The original message belongs in Claude's context-only frame and
    // must never be seen as an additional human submission.
    assert_eq!(last["receivedInitial"], false);
    let context = crate::profile::records(&home, "context").pop().unwrap();
    assert_eq!(context["session"], last["session"]);
    assert_eq!(context["receivedInitial"], true);
    assert_eq!(context["receivedFollowup"], false);
    assert_ne!(last["session"], id);
    let after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(after["id"], last["session"]);
    assert_eq!(after["received"], true);

    // An edited message is a different request, not a retry.
    let (id, _, mut changed) = initial();
    refused(host, root, account, &changed, &id, "stderr");
    changed["request"]["messages"][2]["text"] = json!("CLI TEST MESSAGE 3");
    complete(invoke(host, account, &changed).1);
    let last = users().pop().unwrap();
    assert_eq!(last["session"], id);
    assert_eq!(last["resumed"], true);
    call(host, "save_workspace", json!({"workspace":workspace}));
}
