//! The server as its service runs it on Linux (docs/RUST-MIGRATION.md, ticket 8): started with no
//! display, nor any other setting but its own, it holds its data folder and ends with code 0, as a
//! window's close does, once its service stops it.
#![cfg(unix)]
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < until, "never {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The server on a home of its own, paired with a relay nothing answers at.
fn server(home: &Path) -> Child {
    std::fs::write(
        home.join("relay.key"),
        "a-pairing-key-of-at-least-32-characters",
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_agent-studio-server"))
        .env_clear()
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("PATH", "/usr/bin:/bin")
        .env("AGENT_STUDIO_RELAY_URL", "http://127.0.0.1:9")
        .env("AGENT_STUDIO_RELAY_KEY_FILE", home.join("relay.key"))
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn ends_as_a_window_s_close_does_when_its_service_stops_it() {
    let home = tempfile::tempdir().unwrap();
    let mut first = server(home.path());
    let data = home.path().join("data").join("com.vinicius.agentstudio");
    // Its start registered this computer in a workspace of its own, its data folder held.
    until("its workspace", || data.join("workspace.json").exists());
    // A second server on the same data refuses to start.
    let second = server(home.path()).wait_with_output().unwrap();
    assert_eq!(second.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&second.stderr).contains("Another Agent Studio server runs"));
    let stopped = Command::new("kill")
        .args(["-TERM", &first.id().to_string()])
        .status()
        .unwrap();
    assert!(stopped.success());
    let mut ended = None;
    until("its end", || {
        ended = first.try_wait().unwrap();
        ended.is_some()
    });
    assert_eq!(ended.unwrap().code(), Some(0));
}
