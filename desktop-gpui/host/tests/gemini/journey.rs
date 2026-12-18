use super::*;

pub(super) fn journey(host: &Client, connection: &str, profile: &Path) {
    let account = json!({"provider":"gemini","connectionId":connection});
    let status = call(host, "detect_connection", account.clone());
    assert_eq!(status["auth"], "ready", "{status}");
    assert!(error(host, "sign_in", account.clone()).contains("isolated"));
    let models = call(host, "list_models", account);
    let neon = models["gemini"]
        .as_array()
        .unwrap()
        .iter()
        .find(|model| model["id"] == "gemini-4-neon")
        .unwrap_or_else(|| panic!("{models}"));
    assert_eq!(neon["reasoningLevels"], json!(["low", "medium", "high"]));
    let usage = call(
        host,
        "read_usage",
        json!({"provider":"gemini","model":"gemini-4-neon","connectionId":connection,"force":true}),
    );
    assert_eq!(usage["windows"][0]["usedPercent"], 25.0, "{usage}");
    assert_eq!(usage["windows"][1]["usedPercent"], 50.0);

    let chat = id();
    let mut run = request("gemini", &chat, connection, "CLI TEST MESSAGE 1");
    run["request"]["agent"]["model"] = json!("gemini-4-neon");
    run["request"]["agent"]["reasoning"] = json!("medium");
    run["request"]["agent"]["planMode"] = json!(true);
    let events = complete(host.request("run_agent", run.clone()));
    assert!(
        events
            .iter()
            .any(|e| e["kind"] == "text" && e["text"] == "Gemini answer"),
        "{events:?}"
    );
    let first = crate::profile::records(profile, "session/new")
        .pop()
        .unwrap();
    assert_eq!(first["servers"], 1);
    assert_eq!(
        crate::profile::records(profile, "session/set_mode")[0]["mode"],
        "plan"
    );
    assert_eq!(
        crate::profile::records(profile, "session/set_model")[0]["model"],
        "gemini-4-neon-medium"
    );
    assert_eq!(
        crate::profile::records(profile, "session/prompt")[0]["receivedInitial"],
        true
    );
    let mut second = continuation(&run, "CLI TEST MESSAGE 2");
    second["request"]["agent"]["planMode"] = json!(false);
    second["request"]["agent"]["model"] = json!("gemini-4-carbon");
    second["request"]["agent"]["reasoning"] = json!("low");
    complete(host.request("run_agent", second));
    let restarted = crate::profile::records(profile, "session/resume")
        .pop()
        .unwrap();
    assert_eq!(restarted["session"], first["session"]);
    assert_ne!(restarted["pid"], first["pid"]);
    assert_eq!(
        crate::profile::records(profile, "session/set_mode")[1]["mode"],
        "accept-edits"
    );
    assert_eq!(
        crate::profile::records(profile, "session/set_model")[1]["model"],
        "gemini-4-carbon-low"
    );
    assert_eq!(
        crate::profile::records(profile, "session/prompt")[1]["receivedInitial"],
        false
    );
    steer_and_stop(host, "gemini", connection);

    let form = request("gemini", &id(), connection, "[form]");
    let stream = host.request("run_agent", form.clone());
    let event = until(&stream, "elicitation");
    let receipt = &event["elicitation"];
    let mut input = json!({"runId":form["request"]["runId"],"connectionId":connection,"input":{"requestId":receipt["id"]}});
    let fields = call(host, "manage_elicitation", input.clone());
    assert_eq!(fields["message"], "Choose a color");
    input["input"]["action"] = json!("accept");
    input["input"]["content"] = json!({"color":"2"});
    call(host, "manage_elicitation", input);
    complete(stream);
}
