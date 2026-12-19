use super::*;
use std::fs;

fn qa_profile() -> tempfile::TempDir {
    let area = tempfile::tempdir().unwrap();
    fs::write(area.path().join(".studio-gpui"), "agent-studio/2").unwrap();
    fs::write(area.path().join(".studio-qa"), "").unwrap();
    area
}
fn receive<T>(inbox: &Receiver<T>) -> T {
    inbox
        .recv_timeout(Duration::from_secs(10))
        .expect("window service response")
}

#[test]
fn lifecycle_preserves_one_profile_and_never_opens_a_real_window() {
    let area = qa_profile();
    let root = area.path();
    let shell = Shell::start(root, Options::default()).unwrap();
    let foreground = shell.events();
    let observed = shell.events();
    assert!(shell.window_behavior().unavailable.is_some());
    assert!(shell.request_close());
    assert!(shell.attach(0).is_err());
    assert_eq!(shell.set_badge(3).unwrap_err(), ISOLATED);
    for selection in [
        shell.pick_files(),
        shell.pick_folder(),
        shell.save_file("fixture.txt"),
    ] {
        assert_eq!(receive(&selection).unwrap_err(), ISOLATED);
    }

    #[cfg(windows)]
    {
        assert!(Shell::start(root, Options::isolated()).is_err());
        assert!(!activate_existing(qa_profile().path()));
        let hidden = shell.0.core.worker.load(Ordering::Acquire);
        assert!(system::valid(hidden));
        assert!(!system::foreground(hidden));
        shell.attach(hidden).unwrap();
        assert!(activate_existing(root));
        assert_eq!(receive(&foreground), Event::Show);
        assert_eq!(receive(&observed), Event::Show);
        shell.detach(hidden);
        assert_eq!(shell.0.core.window(), 0);
    }
    shell.heartbeat(true, Some("private-chat-id"));
    assert_eq!(shell.open_chat().as_deref(), Some("private-chat-id"));
    shell.record_stall(
        Duration::from_secs(25),
        vec![PendingCall::new("save_workspace", Duration::from_secs(10)).unwrap()],
    );
    let off = shell.set_close_to_tray(false);
    let on = shell.set_close_to_tray(true);
    assert!(!receive(&off).unwrap().close_to_tray);
    assert!(receive(&on).unwrap().close_to_tray);
    assert!(shell.request_close());
    shell.reload();
    assert_eq!(receive(&foreground), Event::Reload);
    assert_eq!(receive(&observed), Event::Reload);
    shell.show();
    assert_eq!(receive(&foreground), Event::Show);
    assert_eq!(receive(&observed), Event::Show);
    let status = receive(&shell.set_close_to_tray(false)).unwrap();
    assert!(!status.close_to_tray);
    let second = shell.clone();
    shell.quit();
    second.quit();
    assert_eq!(receive(&foreground), Event::Quit);
    assert_eq!(receive(&observed), Event::Quit);
    assert!(shell.request_close());
    // Saving failed while Quit was pending. Do not strand the window or
    // suppress commands from the next launch and the second Quit.
    lock(&shell.0.core.flags).hidden = true;
    shell.cancel_quit();
    assert_eq!(receive(&foreground), Event::Show);
    assert_eq!(receive(&observed), Event::Show);
    shell.reload();
    assert_eq!(receive(&foreground), Event::Reload);
    assert_eq!(receive(&observed), Event::Reload);
    second.quit();
    assert_eq!(receive(&foreground), Event::Quit);
    assert_eq!(receive(&observed), Event::Quit);
    shell.shutdown();
    second.shutdown();
    assert!(receive(&second.set_close_to_tray(true)).is_err());
    assert!(matches!(
        foreground.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    assert!(!activate_existing(root));

    let mut seen = false;
    let mut minutes = false;
    for entry in fs::read_dir(root.join("diagnostics")).unwrap() {
        let path = entry.unwrap().path();
        assert_eq!(
            path.extension().unwrap(),
            "json",
            "isolated runs never dump memory"
        );
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("private-chat-id"));
        let report: serde_json::Value = serde_json::from_str(&text).unwrap();
        match report["kind"].as_str().unwrap() {
            "windowCalls" => {
                assert_eq!(report["calls"][0]["command"], "save_workspace");
                assert_eq!(report["calls"][0]["waitedMs"], 10000);
                seen = true;
            }
            "windowMinutes" => {
                assert!(report["samples"].as_array().unwrap().len() >= 2);
                minutes = true;
            }
            other => panic!("unexpected report {other}"),
        }
    }
    assert!(seen && minutes);
    let restored = Shell::start(root, Options::isolated()).unwrap();
    assert!(!restored.window_behavior().close_to_tray);
    restored.shutdown();
}

#[test]
fn refused_settings_writes_do_not_change_the_session() {
    let area = qa_profile();
    let root = area.path();
    let shell = Shell::start(root, Options::isolated()).unwrap();
    fs::create_dir(root.join("tray.json")).unwrap();
    assert!(receive(&shell.set_close_to_tray(false)).is_err());
    assert!(shell.window_behavior().close_to_tray);
    shell.shutdown();
}
