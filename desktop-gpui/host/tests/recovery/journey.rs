//! Lose a reply after a durable write and again at the end of a real CLI
//! fixture turn. Only the isolated child exits. Never terminate another PID.
use crate::{call, done, error, id, next, profile, request};
use serde_json::{json, Value};
use std::{
    fs,
    time::{Duration, Instant},
};
use studio_host::{Client, Reply};

pub fn journey() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("profile");
    let bin = area.path().join("cli");
    crate::support::stage(&bin);
    let start = || Client::start_with_cli_dir(&root, &bin);
    let mark = |s: &str| fs::File::create_new(bin.join(s)).unwrap();
    let args = json!({"visible":true, "chat":"private-stub"});
    // Ordinary fixtures cannot be faulted by an argument or runtime selector.
    let normal = start().unwrap();
    let setup = profile::workspace(&call(&normal, "get_installation", json!({})));
    call(&normal, "save_workspace", json!({"workspace":setup}));
    drop(mark("panic-native_window"));
    call(&normal, "native_window", args.clone());
    drop(mark(".studio-recovery"));
    call(&normal, "native_window", args.clone());
    normal.shutdown();

    let host = start().unwrap();
    let installation = call(&host, "get_installation", json!({}));
    let expected = installation["id"].as_str().unwrap();
    let workspace = call(&host, "load_workspace", json!({}));
    let connection = workspace["preferences"]["connectionByProvider"]["codex"]
        .as_str()
        .unwrap();
    let peer = host.clone();
    let original_port = host.port();
    let original_pid = host.process_id();
    let events = host.events();
    assert!(peer
        .reconnect(expected)
        .unwrap_err()
        .contains("still connected"));

    let panic_error = error(&host, "native_window", args.clone());
    assert!(panic_error.contains("Agent Studio hit an internal error"));
    assert!(panic_error.contains("Synthetic host panic"));
    assert_eq!(call(&host, "native_window", args.clone()), Value::Null);
    let files = fs::read_dir(root.join("diagnostics")).unwrap();
    let report = files
        .filter_map(Result::ok)
        .find(|file| file.file_name().to_string_lossy().ends_with("-panic.json"))
        .expect("panic report");
    let report = fs::read_to_string(report.path()).unwrap();
    assert!(!report.contains("private-stub"));
    let row: Value = serde_json::from_str(&report).unwrap();
    assert_eq!(row["processId"], original_pid);
    assert_eq!(row["endedApp"], false);
    assert_eq!(row["kind"], "panic");

    drop(mark("hold-native_window"));
    let held = original_port.request("native_window", args);
    let now = Instant::now();
    while !bin.join("held-native_window").exists() {
        assert!(
            now.elapsed() < Duration::from_secs(10),
            "fixture did not start"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(call(&peer, "get_installation", json!({})), installation);
    let pending = peer.pending_calls();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].0, "native_window");
    assert!(pending[0].1 > Duration::ZERO);
    fs::remove_file(bin.join("hold-native_window")).unwrap();
    assert_eq!(done(&held), Ok(Value::Null));
    assert!(peer.pending_calls().is_empty());

    let drafts =
        json!({"version":1,"drafts":[{"key":"new","text":"last pending edit","updatedAt":10}]});
    drop(mark("lose-save_drafts"));
    let first = host.request("save_drafts", json!({"drafts":drafts}));
    let second = host.request("save_drafts", json!({"drafts":{"version":1,"drafts":[]}}));
    for lost in [first, second] {
        assert!(done(&lost).unwrap_err().contains("stopped"));
        assert!(lost.recv().is_err());
    }
    assert!(!host.connected());
    assert!(events.recv_timeout(Duration::from_secs(5)).is_err());
    assert!(start().err().unwrap().contains("already open"));

    let identity = root.join("installation.json");
    let bytes = fs::read(&identity).unwrap();
    fs::remove_file(&identity).unwrap();
    assert!(peer.reconnect(expected).is_err());
    assert!(!identity.exists());
    fs::write(&identity, bytes).unwrap();
    assert!(peer
        .reconnect(&id())
        .unwrap_err()
        .contains("another installation"));
    drop(mark("fail-open_workspace"));
    assert!(peer
        .reconnect(expected)
        .unwrap_err()
        .contains("Synthetic host failure"));
    assert!(!peer.connected());
    let _listener = peer.reconnect(expected).unwrap();
    assert!(host.connected());
    assert_ne!(host.process_id(), original_pid);
    assert_eq!(host.process_id(), peer.process_id());
    assert_eq!(call(&host, "load_drafts", json!({})), drafts);
    assert_eq!(call(&host, "load_workspace", json!({})), workspace);
    assert_eq!(call(&host, "app_session", json!({}))["reloaded"], true);

    let launch = request("codex", &id(), connection, "A single fixture turn");
    let stale = original_port.request("run_agent", launch.clone());
    assert!(done(&stale).unwrap_err().contains("stopped"));
    let invocations = || {
        fs::read_dir(&bin)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("turn-"))
            .count()
    };
    assert_eq!(invocations(), 0);
    drop(mark("lose-run_agent"));
    let reply = host.request("run_agent", launch);
    let mut progress = false;
    loop {
        match next(&reply) {
            Reply::Event(_) => progress = true,
            Reply::Done(Err(message)) => {
                assert!(message.contains("stopped"));
                break;
            }
            Reply::Done(Ok(_)) => panic!("expected a lost acknowledgement"),
        }
    }
    assert!(progress);
    let _events = host.reconnect(expected).unwrap();
    assert_eq!(call(&peer, "live_runs", json!({})), json!([]));
    assert_eq!(invocations(), 1);
    assert_eq!(call(&host, "load_drafts", json!({})), drafts);
    peer.shutdown();
    host.shutdown();
    assert!(host.reconnect(expected).is_err());
    let restarted = start().unwrap();
    assert_eq!(call(&restarted, "load_drafts", json!({})), drafts);
    assert_eq!(invocations(), 1);
    restarted.shutdown();
    rapid_relaunch(&root, &bin, connection);
    window_report(&root, &bin);
    println!("Verified native host crash, manual reconnect and single delivery.");
}

fn window_report(root: &std::path::Path, bin: &std::path::Path) {
    let host = Client::start_with_cli_dir(root, bin).unwrap();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    host.monitor_window();
    let caught = std::panic::catch_unwind(|| panic!("Never record this private text"));
    std::panic::set_hook(previous);
    assert!(caught.is_err());
    let files = fs::read_dir(root.join("diagnostics")).unwrap();
    let event = files
        .filter_map(Result::ok)
        .filter_map(|f| serde_json::from_slice::<Value>(&fs::read(f.path()).ok()?).ok())
        .find(|row| row["processId"] == std::process::id() && row["kind"] == "panic")
        .unwrap();
    let text = event.to_string();
    assert!(text.contains("journey.rs"));
    assert!(
        !text.contains("Never record")
            && !text.contains("recovery/")
            && !text.contains("recovery\\")
    );
    host.shutdown();
}

fn rapid_relaunch(root: &std::path::Path, bin: &std::path::Path, connection: &str) {
    let start = || Client::start_with_cli_dir(root, bin);
    // An independent writer that has no window lease remains protected.
    let foreign = fs::File::options()
        .read(true)
        .write(true)
        .open(root.join("host.lock"))
        .unwrap();
    foreign.try_lock().unwrap();
    assert!(start().err().unwrap().contains("already open"));
    drop(foreign);

    let old = start().unwrap();
    call(&old, "open_workspace", json!({}));
    let turn = old.request("run_agent", request("codex", &id(), connection, "[hold]"));
    assert_eq!(crate::until(&turn, "progress")["text"], "Waiting for input");
    let drafts = json!({"version":1,"drafts":[{"key":"new","text":"last write before exit","updatedAt":20}]});
    fs::File::create_new(bin.join("hold-save_drafts")).unwrap();
    let busy = old.request("save_drafts", json!({"drafts":drafts}));
    let started = Instant::now();
    while !bin.join("held-save_drafts").exists() {
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    // This read uses no storage. A hung disk must not prevent the reload
    // command from restoring a live editor and its one existing stream.
    call(&old, "native_reload", json!({"preserveFeeds":true}));
    assert_eq!(call(&old, "app_session", json!({}))["reloaded"], true);
    drop(old); // abrupt window loss, no graceful Client::shutdown
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        scope.spawn(move || send.send(start()).unwrap());
        let at = Instant::now();
        let waiting = bin.join("waiting-for-retirement");
        while !waiting.exists() && at.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pending = receive.try_recv();
        fs::remove_file(bin.join("hold-save_drafts")).unwrap();
        assert!(waiting.exists(), "new helper skipped the retiring writer");
        assert!(matches!(pending, Err(std::sync::mpsc::TryRecvError::Empty)));
        let fresh = receive
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .unwrap();
        assert_eq!(done(&busy), Ok(Value::Null));
        assert_eq!(call(&fresh, "load_drafts", json!({})), drafts);
        assert_eq!(call(&fresh, "live_runs", json!({})), json!([]));
        assert!(start().err().unwrap().contains("already open"));
        fresh.shutdown();
    });
}
