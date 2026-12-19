//! Private ACP session replay and profile transitions on a synthetic Windows login.
use super::*;
fn log(profile: &Path, method: &str) -> Vec<Value> {
    crate::profile::records(profile, &format!("session/{method}"))
}
fn stable_error(feed: &Receiver<Reply>, detail: &str) {
    loop {
        match next(feed) {
            Reply::Event(frame) => {
                assert_ne!(frame["id"], "studio-session-missing");
                assert_ne!(frame["kind"], "text");
            }
            Reply::Done(answer) => {
                let error = answer.unwrap_err();
                assert!(error.contains(detail), "{detail} {error}");
                break;
            }
        }
    }
}
pub(super) fn exercise(host: &Client, root: &Path, workspace: &Value, terminal: &str) {
    let dir = root.join(HOME).join(".gemini");
    let chat = id();
    let mut first = request("gemini", &chat, terminal, "CLI TEST MESSAGE 1");
    first["request"]["agent"]["model"] = json!("gemini-4-neon");
    complete(host.request("run_agent", first.clone()));
    let session = log(&dir, "prompt").pop().unwrap()["session"].clone();
    let id_before = session.as_str().unwrap();
    let file = root.join(format!("native-sessions/{chat}.json"));
    let old = fs::read(&file).unwrap();
    let records = log(&dir, "prompt").len();
    let creates = log(&dir, "new").len();
    let next = continuation(&first, "CLI TEST MESSAGE 2");
    let scenario = |mode: &str, last: &Value| {
        let mut run = last.clone();
        run["request"]["runId"] = json!(id());
        let marker = dir.join(".fixture-resume");
        assert!(!marker.exists());
        fs::write(marker, format!("{id_before} {mode}")).unwrap();
        let feed = host.request("run_agent", run.clone());
        (feed, run)
    };
    for (mode, detail) in [
        ("login", "login needs attention"),
        ("busy", "Please retry later"),
        ("model", "Unknown model ID"),
        ("quota", "You have exhausted your quota on this model."),
        ("bad-error", "Check its login"),
        ("wrong", "Session not found"),
        ("both", "Session not found"),
        ("bad-result", "did not confirm the session"),
        ("empty", "did not confirm the session"),
        ("other", "did not resume the requested native session"),
    ] {
        let (feed, _) = scenario(mode, &next);
        stable_error(&feed, detail);
        assert_eq!(log(&dir, "resume").pop().unwrap()["mode"], mode);
        assert_eq!(fs::read(&file).unwrap(), old);
        assert_eq!(log(&dir, "prompt").len(), records);
        assert_eq!(log(&dir, "new").len(), creates);
    }
    // A successful resume can omit sessionId. Extra fields are allowed.
    let (feed, second) = scenario("omitted", &next);
    let events = complete(feed);
    assert!(!events.iter().any(|e| e["id"] == "studio-session-missing"));
    assert_eq!(log(&dir, "prompt").pop().unwrap()["session"], session);
    assert_eq!(log(&dir, "prompt").pop().unwrap()["receivedPrior"], false);
    assert_eq!(log(&dir, "new").len(), creates);

    let (feed, third) = scenario("missing", &continuation(&second, "CLI TEST MESSAGE 3"));
    let events = complete(feed);
    assert_eq!(
        events
            .iter()
            .filter(|e| e["id"] == "studio-session-missing")
            .count(),
        1
    );
    let restored = log(&dir, "prompt").pop().unwrap();
    assert_ne!(restored["session"], session);
    assert_eq!(restored["receivedPrior"], true);
    assert_eq!(restored["receivedInitial"], false);
    assert_eq!(log(&dir, "new").len(), creates + 1);
    assert_eq!(log(&dir, "prompt").len(), records + 2);

    let mut changed = workspace.clone();
    let owner = id();
    let managed = id();
    let computer = workspace["fleet"]["environments"][0]["id"].clone();
    changed["fleet"]["accounts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":owner,"name":"Second Gemini","provider":"gemini","purpose":"personal"}));
    changed["fleet"]["connections"]
        .as_array_mut()
        .unwrap()
        .push(
            json!({"id":managed,"environmentId":computer,"accountId":owner,"profile":"isolated"}),
        );
    call(host, "save_workspace", json!({"workspace":changed}));
    let path = root.join("home/.gemini/agent-studio").join(&managed);
    let switch = |last: &Value, destination: &str, folder: &Path| {
        let mut moved = continuation(last, "Continue on this account");
        moved["request"]["accountSwitch"] = json!(true);
        moved["connectionId"] = json!(destination);
        let events = complete(host.request("run_agent", moved.clone()));
        assert_eq!(
            events
                .iter()
                .filter(|e| e["id"] == "studio-session-bootstrap")
                .count(),
            1
        );
        let prompt = log(folder, "prompt").pop().unwrap();
        assert_eq!(prompt["receivedPrior"], true);
        assert_eq!(prompt["receivedInitial"], false);
        assert_eq!(
            prompt["session"],
            log(folder, "new").pop().unwrap()["session"]
        );
        (moved, prompt["session"].clone())
    };
    let (fourth, private) = switch(&third, &managed, &path);
    assert_ne!(private, restored["session"]);
    assert!(log(&path, "resume").is_empty());
    assert_eq!(log(&dir, "prompt").len(), records + 2);
    let fifth = continuation(&fourth, "Return to the same Gemini session");
    complete(host.request("run_agent", fifth.clone()));
    assert_eq!(log(&path, "resume").pop().unwrap()["session"], private);
    assert_eq!(log(&path, "prompt").pop().unwrap()["receivedPrior"], false);
    let (_, back) = switch(&fifth, terminal, &dir);
    for prior in [&session, &restored["session"], &private] {
        assert_ne!(&back, prior);
    }
    assert_eq!(log(&dir, "new").len(), creates + 2);
    assert_eq!(log(&path, "prompt").len(), 2);
    call(host, "save_workspace", json!({"workspace":workspace}));
}
