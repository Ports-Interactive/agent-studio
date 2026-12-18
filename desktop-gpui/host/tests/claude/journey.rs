use super::*;

pub(super) fn claude_journey(host: &Client, connection: &str, profile: &Path) {
    let account = json!({"provider":"claude","connectionId":connection});
    let status = call(host, "detect_connection", account.clone());
    assert_eq!(status["auth"], "ready", "{status}");
    assert_eq!(status["account"], "claude@example.invalid");
    let models = call(host, "list_models", account);
    let opus = models["claude"]
        .as_array()
        .unwrap()
        .iter()
        .find(|model| model["id"] == "opus")
        .unwrap();
    assert_eq!(opus["fastMode"], true, "{opus}");
    assert_eq!(opus["name"], "Opus 5");
    let usage = call(
        host,
        "read_usage",
        json!({"provider":"claude","model":"opus","connectionId":connection,"force":true}),
    );
    assert_eq!(usage["windows"][0]["usedPercent"], 14.5, "{usage}");
    let events = host.events();
    let waiting = call(
        host,
        "sign_in",
        json!({"provider":"claude","connectionId":connection,"remote":true}),
    );
    assert_eq!(waiting["codeExpected"], true, "{waiting}");
    assert_eq!(broadcast(&events, "studio-sign-in"), waiting);
    assert!(error(
        host,
        "sign_in_code",
        json!({"id":waiting["id"],"code":"test#other"})
    )
    .contains("another sign-in"));
    let checking = call(
        host,
        "sign_in_code",
        json!({"id":waiting["id"],"code":"test#test-state"}),
    );
    assert_eq!(checking["phase"], "waiting");
    assert_eq!(broadcast(&events, "studio-sign-in"), checking);
    assert_eq!(broadcast(&events, "studio-sign-in")["phase"], "connected");
    assert_eq!(crate::profile::records(profile, "login")[0]["remote"], true);

    let chat = id();
    let mut run = request("claude", &chat, connection, "CLI TEST MESSAGE 1");
    run["request"]["agent"]["model"] = json!("opus");
    run["request"]["agent"]["planMode"] = json!(true);
    run["request"]["agent"]["fastMode"] = json!(true);
    let events = complete(host.request("run_agent", run.clone()));
    assert!(
        events
            .iter()
            .any(|e| e["kind"] == "text" && e["text"] == "Claude answer"),
        "{events:?}"
    );
    let first = crate::profile::records(profile, "user").pop().unwrap();
    assert_eq!(first["mode"], "plan");
    assert_eq!(first["human"], true);
    assert_eq!(first["receivedInitial"], true);
    assert_eq!(first["resumed"], false);
    let mut second = continuation(&run, "CLI TEST MESSAGE 2");
    second["request"]["agent"]["model"] = json!("sonnet");
    complete(host.request("run_agent", second.clone()));
    let parked = crate::profile::records(profile, "user").pop().unwrap();
    assert_eq!(parked["pid"], first["pid"]);
    assert_eq!(parked["session"], first["session"]);
    assert_eq!(parked["model"], "claude-sonnet-5");
    assert_eq!(parked["receivedInitial"], false);
    call(
        host,
        "release_conversation",
        json!({"conversationId":chat,"closed":true}),
    );
    let mut third = continuation(&second, "CLI TEST MESSAGE 3");
    third["request"]["agent"]["planMode"] = json!(false);
    complete(host.request("run_agent", third.clone()));
    let restarted = crate::profile::records(profile, "user").pop().unwrap();
    assert_eq!(restarted["resumed"], true, "{restarted}");
    assert_ne!(restarted["pid"], first["pid"]);
    assert_eq!(restarted["mode"], "bypassPermissions");
    assert_eq!(restarted["session"], first["session"]);
    let mut compact = continuation(&third, "/compact");
    compact["request"]["compact"] = json!(true);
    let events = complete(host.request("run_agent", compact));
    assert!(
        events
            .iter()
            .any(|event| event["compaction"]["status"] == "complete"),
        "{events:?}"
    );
    steer_and_stop(host, "claude", connection);
    for choice in ["Approve", "Decline", "Stop"] {
        let mut run = request("claude", &id(), connection, "[approval]");
        run["request"]["agent"]["model"] = json!("opus");
        run["request"]["agent"]["planMode"] = json!(true);
        let stream = host.request("run_agent", run.clone());
        let pending = until(&stream, "question");
        let question = &pending["question"];
        assert_eq!(question["planApproval"]["action"], "exit");
        assert_eq!(
            question["planApproval"]["text"],
            "# Review changes\n\n1. Inspect the saved draft.\n2. Verify the result."
        );
        let run_id = &run["request"]["runId"];
        if choice == "Stop" {
            call(
                host,
                "cancel_run",
                json!({"runId":run_id,"waitForCompletion":true}),
            );
            finish(stream, "cancelled");
            continue;
        }
        let answer = |decision: &str| {
            json!({"runId":run_id,"connectionId":connection,
            "answer":{"requestId":question["id"],"answers":[{"id":"approval","values":[decision]}]}})
        };
        assert!(!error(host, "answer_question", answer("yes")).is_empty());
        call(host, "answer_question", answer(choice));
        let events = complete(stream);
        let expected = if choice == "Approve" {
            "Plan approved."
        } else {
            "What should change in the plan?"
        };
        assert!(events.iter().any(|e| e["question"]["status"] == "answered"));
        assert!(events.iter().any(|e| e["text"] == expected), "{events:?}");
    }
}
