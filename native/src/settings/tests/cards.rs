//! The pages of Settings but for the accounts of new chats.
use super::*;
#[cfg(windows)]
use crate::{active, testing::pressed};
use crate::{
    identity::{PRODUCT_NAME, VERSION},
    model::{Location, Place, next::Start},
    settings::{Tells, changelog, tells_of},
    testing::{dead, focused, silent},
    updates::{Channel, Phase},
};
use std::{cell::RefCell, time::Duration};

/// tests/desktop-notifications.spec.ts
#[gpui_kit::test]
fn alerts_are_tried_muted_and_turned_off(cx: &mut TestAppContext) {
    const SENT: &str = "A test is on its way.";
    let (Behind { app, .. }, cx) = open("alerts", computer(), cx);
    app.answers("desktop_notification", |_| Ok(Value::Null));
    click("test", cx);
    let notice = app.asked("desktop_notification")[0]["notice"].clone();
    assert_eq!(notice["kind"], "test");
    assert!(notice["tag"].as_str().unwrap().starts_with("test:"));
    assert!(says(SENT, cx));

    app.answers("set_desktop_notifications", |asked| Ok(asked.clone()));
    app.answers("desktop_notification_settings", |_| {
        Ok(json!({ "enabled": true, "sound": false }))
    });
    click("chime", cx);
    let asked = app.asked("set_desktop_notifications");
    assert_eq!(asked, [json!({ "enabled": true, "sound": false })]);
    click("tells", cx);
    let asked = app.asked("set_desktop_notifications");
    assert_eq!(asked[1], json!({ "enabled": false, "sound": false }));
    app.answers("desktop_notification", |_| {
        panic!("nothing is sent while it is off")
    });
    click("test", cx);

    // What went wrong with an alert since is said a moment later.
    app.answers("desktop_notification_settings", |_| {
        Ok(json!({ "enabled": false, "sound": false, "lastError": "Nothing plays sound." }))
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    settle(cx);
    assert!(says("Nothing plays sound.", cx));
}

/// What is not told of stays so for this device.
#[gpui_kit::test]
fn what_is_told_of_is_chosen_one_by_one(cx: &mut TestAppContext) {
    let (_, cx) = open("alerts", computer(), cx);
    let told = |what, cx: &mut VisualTestContext| cx.update(|_, cx| tells_of(what, cx));
    let all = [Tells::Asks, Tells::Ends, Tells::Workflows];
    assert!(all.into_iter().all(|what| told(what, cx)));
    click("tells/ends", cx);
    assert!(!told(Tells::Ends, cx) && told(Tells::Asks, cx) && told(Tells::Workflows, cx));
    let kept = cx.update(|_, cx| {
        let device = cx.model().device.read(cx);
        device.get("agent-studio.alerts").map(str::to_owned)
    });
    assert!(
        kept.is_some_and(|kept| kept.contains("ends")),
        "this device keeps it"
    );
    click("tells/ends", cx);
    assert!(told(Tells::Ends, cx));
}

/// tests/background.spec.ts
#[gpui_kit::test]
fn the_app_runs_on_in_the_tray_until_that_is_turned_off(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["window_behavior"] = json!({ "closeToTray": true, "starts": false });
    let (Behind { window, .. }, cx) = open("computer", workspace, cx);
    click("close-to-tray", cx);
    assert!(!window.behavior.borrow().close_to_tray);
    click("start-with-computer", cx);
    assert_eq!(window.behavior.borrow().starts, Some(true));
    // A choice that could not be kept leaves the switch as it was.
    *window.refuses.borrow_mut() = Some("Cannot save the tray setting".into());
    click("close-to-tray", cx);
    assert!(says("Cannot save the tray setting", cx));
    *window.refuses.borrow_mut() = None;
    click("close-to-tray", cx);
    assert!(window.behavior.borrow().close_to_tray);
    assert!(!says("Cannot save the tray setting", cx));
}

#[gpui_kit::test]
fn a_computer_without_a_tray_says_that_closing_quits(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["window_behavior"] =
        json!({ "closeToTray": true, "unavailable": "No tray here." });
    let (Behind { window, .. }, cx) = open("computer", workspace, cx);
    assert!(reads(cx).iter().any(|line| line.contains("No tray here.")));
    click("close-to-tray", cx);
    assert!(
        window.behavior.borrow().close_to_tray,
        "it cannot be changed"
    );
    assert!(!is_there("start-with-computer", cx));
}

/// This device keeps the choice. Find leads to it by its name, and by what it is for.
#[cfg(windows)]
#[gpui_kit::test]
fn a_computer_is_kept_active_once_that_is_chosen(cx: &mut TestAppContext) {
    let (_, cx) = open("about", computer(), cx);
    for words in ["active", "slack"] {
        // Its row is out of the list while that shows what was found.
        cx.update(|_, cx| frame::go_setting("about", cx));
        settle(cx);
        assert!(!is_there("keep-active", cx));
        click("find-setting", cx);
        keys("ctrl-a", cx);
        cx.simulate_input(words);
        settle(cx);
        assert!(is_there("keep-active", cx), "{words}");
    }
    let on = |cx: &mut VisualTestContext| pressed(cx).iter().any(|own| own == active::NAME);
    let kept = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let device = cx.model().device.read(cx);
            device.get("agent-studio.active").map(str::to_owned)
        })
    };
    assert!(!on(cx) && kept(cx).is_none(), "it is off unless chosen");
    click("keep-active", cx);
    assert!(on(cx) && kept(cx).as_deref() == Some("on"));
    click("keep-active", cx);
    assert!(!on(cx) && kept(cx).is_none());
}

/// What could not be kept would be as before at the next start: it says so until it is.
#[cfg(windows)]
#[gpui_kit::test]
fn a_choice_this_computer_cannot_keep_says_so(cx: &mut TestAppContext) {
    const UNSAVED: &str = "Cannot keep this device's settings.";
    let (Behind { app, .. }, cx) = open("computer", computer(), cx);
    let unkept = |cx: &mut VisualTestContext| reads(cx).iter().any(|own| own.contains(UNSAVED));
    app.answers("change_device_settings", |_| Err(UNSAVED.into()));
    let below = place("heavy", cx);
    click("keep-active", cx);
    assert!(unkept(cx));
    assert_eq!(place("heavy", cx), below, "what stands beneath it moved");
    app.answers("change_device_settings", |_| Ok(Value::Null));
    // It is tried again by itself.
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(cx);
    assert!(!unkept(cx));
}

/// tests/reservations.spec.ts
#[gpui_kit::test]
fn a_measurement_waits_as_long_as_chosen(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open("computer", computer(), cx);
    app.answers("set_pc_settings", |asked| Ok(asked["settings"].clone()));
    choose("lull", "10 minutes", cx);
    let asked = app.asked("set_pc_settings");
    assert_eq!(asked[0]["settings"]["lullMinutes"], 10.);
    app.answers("set_pc_settings", |_| Err("Not here.".into()));
    choose("lull", "At once", cx);
    assert!(says("Not here.", cx));
}

#[gpui_kit::test]
fn chats_take_no_more_of_the_computer_than_chosen(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open("computer", computer(), cx);
    let suits = json!({ "heavy": 8, "freeGb": 8 });
    app.answers("set_pc_settings", move |asked| {
        let mut settings = asked["settings"].clone();
        settings["suits"] = suits.clone();
        Ok(settings)
    });
    choose("heavy", "6", cx);
    choose("free", "12 GB", cx);
    // Each keeps what the others say.
    let asked = app.asked("set_pc_settings");
    let last = &asked.last().unwrap()["settings"];
    assert_eq!(
        *last,
        json!({ "lullMinutes": 3.0, "heavy": 6, "freeGb": 12.0 })
    );
    // Any small number, and what lies between the usual sizes.
    choose("heavy", "3", cx);
    choose("free", "6 GB", cx);
    choose("heavy", "Automatic: 8", cx);
    let asked = app.asked("set_pc_settings");
    assert!(asked.last().unwrap()["settings"]["heavy"].is_null());
}

/// tests/worktrees.spec.ts
#[gpui_kit::test]
fn worktrees_go_back_to_the_apps_own_folder(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["worktree_folder"] =
        json!({ "chosen": "D:\\Trees", "path": "D:\\Trees\\agent-studio-worktrees" });
    let (Behind { app, .. }, cx) = open("computer", workspace, cx);
    app.answers("set_worktree_folder", |_| Err("The folder is gone.".into()));
    click("default-folder", cx);
    assert!(says("The folder is gone.", cx) && is_there("default-folder", cx));
    app.answers("set_worktree_folder", |_| {
        Ok(json!({ "path": "C:\\Data\\worktrees" }))
    });
    click("default-folder", cx);
    let asked = app.asked("set_worktree_folder");
    assert_eq!(asked[1], json!({ "folder": null }));
    assert!(is_there("change-folder", cx) && !is_there("default-folder", cx));
    // Another is chosen as a chat's folder is.
    click("change-folder", cx);
    assert_eq!(over(cx), 1);
}

/// A chat that is sent before its folder was read again goes to no folder of before.
#[gpui_kit::test]
fn a_new_chat_goes_where_worktrees_are_kept_from_then_on(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["worktree_folder"] =
        json!({ "chosen": "D:\\Trees", "path": "D:\\Trees\\agent-studio-worktrees" });
    workspace["preferences"]["worktreeFolders"] = json!(["pc/win/win/C:\\code"]);
    let (Behind { app, .. }, cx) = open("computer", workspace, cx);
    app.answers("set_worktree_folder", |_| {
        Ok(json!({ "path": "C:\\Data\\worktrees" }))
    });
    let kept_in = |folder: &str| {
        json!({ "repository": true, "current": "main", "branches": [{ "name": "main" }],
            "apart": { "before": format!("{folder}\\code\\"), "after": "" } })
    };
    let before = kept_in("D:\\Trees\\agent-studio-worktrees");
    let old = before.clone();
    app.answers("manage_repository", move |_| Ok(old.clone()));
    // Where the worktree of a chat that is sent now is to be, once that is known.
    type Told = Rc<RefCell<Option<String>>>;
    let starts = |cx: &mut VisualTestContext| -> Told {
        cx.update(|_, cx| {
            let model = cx.model().clone();
            let start = Start {
                location: Some(Location {
                    computer_id: "pc".into(),
                    environment_id: "win".into(),
                    path: "C:\\code".into(),
                    ..Location::default()
                }),
                ..Start::default()
            };
            model.next.update(cx, |next, cx| next.start(start, cx));
            model.nav.update(cx, |nav, cx| nav.go(Place::NewChat, cx));
            crate::worktrees::look_again(cx);
        });
        settle(cx);
        let told = Told::default();
        let tells = told.clone();
        cx.update(|_, cx| {
            let start = crate::worktrees::prepare("Fix it", cx);
            cx.spawn(async move |_| {
                let start = start.await.unwrap().unwrap();
                *tells.borrow_mut() = Some(start.location.path.to_string());
            })
            .detach();
        });
        settle(cx);
        told
    };
    let goes_to = |told: &Told, folder: &str| {
        let told = told.borrow();
        told.as_ref().is_some_and(|path| path.starts_with(folder))
    };
    assert!(goes_to(&starts(cx), "D:\\Trees\\"));
    app.holds("manage_repository");
    assert!(goes_to(&starts(cx), "D:\\Trees\\"), "it was read before");
    cx.update(|_, cx| frame::go_setting("computer", cx));
    settle(cx);
    click("default-folder", cx);
    let told = starts(cx);
    // The reading that was under way comes to its end, and tells of before.
    app.release("manage_repository", Ok(before));
    settle(cx);
    assert_eq!(*told.borrow(), None, "its computer is asked first");
    app.release("manage_repository", Ok(kept_in("C:\\Data\\worktrees")));
    settle(cx);
    assert!(goes_to(&told, "C:\\Data\\worktrees\\code\\fix-it-"));
}

/// tests/app-updates.spec.ts
#[gpui_kit::test]
fn updates_follow_the_channel_and_restart_when_asked(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["app_update_status"] =
        json!({ "phase": "current", "channel": "stable", "ahead": true });
    let (Behind { window, .. }, cx) = open("computer", workspace, cx);
    let looks = |what, cx: &mut VisualTestContext| is_there(what, cx);
    assert!(looks("check-clis", cx) && !looks("check-for-updates", cx));
    go("about", cx);
    assert!(looks("check-for-updates", cx) && !looks("check-clis", cx));
    let stands =
        |stands: &str, cx: &mut VisualTestContext| is_there(&format!("status: {stands}"), cx);
    assert!(stands("Stays until a newer stable release", cx));
    click("check-for-updates", cx);
    choose("channel", "Beta", cx);
    assert_eq!(*window.asked.borrow(), ["check", "beta"]);
    assert!(stands("Looks for updates…", cx));
    // A refused change keeps the channel and says why.
    *window.refuses.borrow_mut() = Some("An update is being installed.".into());
    choose("channel", "Stable", cx);
    assert!(says("An update is being installed.", cx));

    let phase = |phase, cx: &mut VisualTestContext| {
        window.updates.update(cx, |status, cx| {
            assert_eq!(status.channel, Channel::Beta);
            status.phase = phase;
            status.version = Some("3.0.0".parse().unwrap());
            status.notes = Some("- Faster sync".into());
            cx.notify();
        });
        settle(cx);
    };
    phase(Phase::Ready, cx);
    assert!(stands("3.0.0 is ready", cx));
    let brings =
        |cx: &mut VisualTestContext| reads(cx).iter().any(|line| line.contains("Faster sync"));
    assert!(!brings(cx));
    click("notes", cx);
    assert!(brings(cx));
    *window.refuses.borrow_mut() = Some("The update could not be installed.".into());
    click("restart-to-update", cx);
    assert_eq!(window.asked.borrow().last(), Some(&"restart"));
    assert!(says("The update could not be installed.", cx));
    phase(Phase::Unavailable, cx);
    assert!(!is_there("restart-to-update", cx) && !is_there("check-for-updates", cx));
    assert!(!is_there("channel", cx));
}

/// Each state of an update is told under the version, beside what can be done in it.
#[gpui_kit::test]
fn every_state_of_an_update_says_where_it_stands(cx: &mut TestAppContext) {
    const WHY: &str = "The server did not answer.";
    let (Behind { window, .. }, cx) = open("about", computer(), cx);
    for (phase, stands, does, usable) in [
        (Phase::Unavailable, WHY, "", false),
        (Phase::Idle, "Has not looked for updates yet", "check", true),
        (Phase::Checking, "Looks for updates…", "check", false),
        (Phase::Current, "Up to date", "check", true),
        (Phase::Downloading, "Loads 3.0.0, 25%", "check", false),
        (Phase::Ready, "3.0.0 is ready", "restart", true),
        (Phase::Installing, "Installs 3.0.0…", "restart", false),
        (Phase::Failed, "The update failed", "check", true),
    ] {
        window.updates.update(cx, |status, cx| {
            let reason = matches!(phase, Phase::Unavailable | Phase::Failed);
            (status.phase, status.message) = (phase, reason.then_some(WHY));
            status.version = Some("3.0.0".parse().unwrap());
            (status.downloaded, status.total) = (Some(25), Some(100));
            cx.notify();
        });
        settle(cx);
        let read = reads(cx);
        assert!(read.iter().any(|line| line.ends_with(stands)), "{read:#?}");
        assert_eq!(says(WHY, cx), phase == Phase::Failed, "{stands}");
        assert_eq!(is_there("channel", cx), !does.is_empty(), "{stands}");
        assert_eq!(dead(cx), Vec::<String>::new(), "{stands}");
        for (name, asks) in [
            ("check-for-updates", "check"),
            ("restart-to-update", "restart"),
        ] {
            assert_eq!(is_there(name, cx), does == asks, "{stands}");
            if does == asks {
                window.asked.borrow_mut().clear();
                click(name, cx);
                assert_eq!(window.asked.borrow().contains(&asks), usable, "{stands}");
            }
        }
    }
}

/// The keyboard stays on a control, whatever an update tells of itself meanwhile.
#[gpui_kit::test]
fn the_keyboard_stays_where_it_is_as_an_update_goes_on(cx: &mut TestAppContext) {
    let (Behind { window, .. }, cx) = open("about", computer(), cx);
    for _ in 0..20 {
        if focused(cx).as_deref() == Some("channel") {
            break;
        }
        keys("tab", cx);
    }
    for percent in [1, 2] {
        window.updates.update(cx, |status, cx| {
            status.phase = Phase::Downloading;
            (status.downloaded, status.total) = (Some(percent), Some(100));
            cx.notify();
        });
        settle(cx);
        assert_eq!(focused(cx).as_deref(), Some("channel"));
    }
}

#[gpui_kit::test]
fn an_update_waits_for_the_replies_of_this_computer(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["app_update_status"] =
        json!({ "phase": "ready", "version": "3.0.0", "repliesRunning": true });
    let (Behind { window, .. }, cx) = open("about", workspace, cx);
    let why = "3.0.0 is ready. Once the replies running here have finished";
    assert!(reads(cx).iter().any(|line| line.contains(why)));
    click("restart-to-update", cx);
    assert!(window.asked.borrow().is_empty());
}

#[gpui_kit::test]
fn clis_are_updated_when_asked_and_switched_one_by_one(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open("computer", computer(), cx);
    let updates = |gemini: bool, statuses: Value| {
        json!({ "automatic": { "claude": true, "codex": true, "gemini": gemini },
            "statuses": statuses })
    };
    let off = updates(false, json!([]));
    app.answers("set_cli_auto_update", move |_| Ok(off.clone()));
    click("update-gemini", cx);
    let asked = app.asked("set_cli_auto_update");
    assert_eq!(asked, [json!({ "provider": "gemini", "automatic": false })]);
    app.answers("check_cli_updates", |_| Err("Another check runs.".into()));
    click("check-clis", cx);
    assert!(says("Another check runs.", cx));
    let checking = json!([{ "provider": "codex", "environmentId": "win", "phase": "checking" }]);
    let checking = updates(false, checking);
    app.answers("check_cli_updates", move |_| Ok(checking.clone()));
    click("check-clis", cx);
    assert!(!says("Another check runs.", cx));
    click("check-clis", cx);
    let asked = app.asked("check_cli_updates").len();
    assert_eq!(asked, 2, "one is under way");
}

/// tests/claude-instructions.spec.ts and codex-instructions.spec.ts
#[gpui_kit::test]
fn instructions_are_edited_saved_and_reset(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open("agents", computer(), cx);
    click("save-claude", cx);
    assert!(!is_there("reset-claude", cx), "it is the app's own");
    let saves = app.asked("change_workspace").len();
    assert_eq!(saves, 0, "there is nothing to save");
    fill("text-claude", "Run tests in the foreground.", cx);
    click("save-claude", cx);
    let kept = "Run tests in the foreground.";
    assert_eq!(settings(cx)["claudeInstructions"], kept);
    assert_eq!(app.settings()["claudeInstructions"], kept);
    assert!(says("Saved for the next reply.", cx));
    // No text at all is a choice too, and the app's own is none.
    fill("text-claude", "", cx);
    click("save-claude", cx);
    assert_eq!(settings(cx)["claudeInstructions"], "");
    click("reset-claude", cx);
    assert_eq!(settings(cx).get("claudeInstructions"), None);
    assert!(!is_there("reset-claude", cx));
    click("tab/Codex", cx);
    fill("text-codex", "Test first.", cx);
    click("save-codex", cx);
    assert_eq!(settings(cx)["codexInstructions"], "Test first.");
    click("reset-codex", cx);
    assert_eq!(settings(cx).get("codexInstructions"), None);
    assert!(!is_there("reset-codex", cx));
    // What is typed for one stays as the other is looked at.
    fill("text-codex", "Not saved yet", cx);
    click("tab/Claude", cx);
    click("tab/Codex", cx);
    click("save-codex", cx);
    assert_eq!(settings(cx)["codexInstructions"], "Not saved yet");
}

#[gpui_kit::test]
fn instructions_changed_elsewhere_are_replaced_only_on_purpose(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open("agents", computer(), cx);
    click("tab/Codex", cx);
    let elsewhere = |text: &'static str, cx: &mut VisualTestContext| {
        let workspace = cx.update(|_, cx| cx.model().workspace.clone());
        workspace.update(cx, |workspace, cx| {
            let change = |raw: &mut serde_json::Map<String, Value>| {
                raw.insert("codexInstructions".into(), text.into());
            };
            workspace.change_settings(change, cx);
        });
        settle(cx);
    };
    // A draft nobody edited follows.
    elsewhere("From the phone.", cx);
    click("text-codex", cx);
    keys("end !", cx);
    click("save-codex", cx);
    assert_eq!(settings(cx)["codexInstructions"], "From the phone.!");

    fill("text-codex", "Mine.", cx);
    elsewhere("From the phone again.", cx);
    click("save-codex", cx);
    let refused = "These instructions changed on another device. Save again to replace them with \
                   your text.";
    assert!(says(refused, cx));
    assert_eq!(settings(cx)["codexInstructions"], "From the phone again.");
    // What could not be saved is taken back, and the text stays.
    refuse_saves(&app);
    click("save-codex", cx);
    let unsaved = "The instructions could not be saved. Your text is still here; try again.";
    assert!(says(unsaved, cx));
    assert_eq!(settings(cx)["codexInstructions"], "From the phone again.");
    app.answers("change_workspace", |_| Ok(json!(0)));
    click("save-codex", cx);
    assert_eq!(settings(cx)["codexInstructions"], "Mine.");
}

/// tests/auto-compact-defaults.spec.ts
#[gpui_kit::test]
fn new_chats_compact_at_the_size_chosen_for_their_agent(cx: &mut TestAppContext) {
    let (_, cx) = open("agents", computer(), cx);
    let model = cx.update(|_, cx| cx.model().clone());
    let next = &model.next;
    next.update(cx, |next, cx| next.start(Start::default(), cx));
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    let of_chat = |cx: &mut VisualTestContext| {
        next.read_with(cx, |next, _| {
            next.scratches()[0].settings.auto_compact_tokens
        })
    };
    choose("compact-claude", "1M tokens", cx);
    let sizes = json!({ "claude": 1_000_000 });
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    // The new chat not sent yet still had the size before.
    assert_eq!(of_chat(cx), Some(1_000_000));

    choose("compact-codex", "Another size…", cx);
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    fill("size", "none", cx);
    click("use-size", cx);
    assert!(is_there("size", cx), "that is no size");
    fill("size", "300001", cx);
    keys("enter", cx);
    let sizes = json!({ "claude": 1_000_000, "codex": 300_001 });
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    assert!(!is_there("size", cx));
    assert_eq!(of_chat(cx), Some(1_000_000));

    choose("compact-claude", "Automatic", cx);
    let sizes = json!({ "codex": 300_001 });
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    assert_eq!(of_chat(cx), None);
}

/// tests/idle-compact.spec.ts
#[gpui_kit::test]
fn idle_chats_compact_from_the_size_chosen(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open("agents", computer(), cx);
    choose("compact-idle", "From 300K tokens", cx);
    assert_eq!(settings(cx)["preferences"]["idleCompactTokens"], 300_000);
    choose("compact-idle", "Never", cx);
    assert_eq!(settings(cx)["preferences"].get("idleCompactTokens"), None);
    refuse_saves(&app);
    choose("compact-idle", "From 100K tokens", cx);
    assert_eq!(settings(cx)["preferences"].get("idleCompactTokens"), None);
    assert!(says("The setting could not be saved.", cx));
}

#[gpui_kit::test]
fn chats_of_other_apps_are_imported_from_here(cx: &mut TestAppContext) {
    let (_, cx) = open("data", computer(), cx);
    assert_eq!(over(cx), 0);
    click("import", cx);
    assert_eq!(over(cx), 1);
}

#[gpui_kit::test]
fn an_export_holds_every_chat_with_the_workflows(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["conversations"] = json!([{ "id": "a", "title": "A chat", "messages": [],
        "settings": { "provider": "claude", "model": "", "reasoning": "", "instructions": "" } }]);
    workspace["queuedMessages"] = json!([{ "id": "q", "conversationId": "a", "text": "Later",
        "from": "win", "at": "2026-12-22T10:00:00.000Z" }]);
    let (Behind { app, .. }, cx) = open("data", workspace, cx);
    app.answers("workflow_store", |asked| {
        Ok(match asked["request"]["op"].as_str() {
            Some("list") => json!({ "docs": [{ "id": "flow", "seq": 4 }] }),
            _ => json!({ "docs": [{ "id": "flow", "seq": 4, "body": "{}" }], "events": {} }),
        })
    });
    app.answers("export_workspace", |_| {
        Ok(json!({ "path": "C:\\Downloads\\studio.json", "missingImages": 1 }))
    });
    click("export", cx);
    let asked = &app.asked("export_workspace")[0];
    assert_eq!(asked["saved"], true);
    let whole = &asked["workspace"];
    assert_eq!(whole["version"], 3);
    assert_eq!(whole["conversations"], json!([{ "id": "a" }]));
    let queued = whole.get("queuedMessages");
    assert_eq!(queued, None, "those wait for this workspace's computers");
    let store = json!({ "docs": [{ "id": "flow", "body": "{}" }], "events": {} });
    assert_eq!(whole["workflowStore"], store);
    let nav = cx.update(|_, cx| cx.model().nav.clone());
    let told = nav.read_with(cx, |nav, _| nav.notice().cloned()).unwrap();
    assert!(told.starts_with("Workspace exported to C:\\Downloads\\studio.json."));
}

/// tests/about.spec.ts
#[gpui_kit::test]
fn about_opens_the_running_release_and_shows_the_rest_when_asked(cx: &mut TestAppContext) {
    let (_, cx) = open("about", computer(), cx);
    let releases = changelog::read();
    let change = releases[0].groups[0].changes[0].replace('`', "");
    let brings = |cx: &mut VisualTestContext| {
        reads(cx)
            .iter()
            .filter(|line| line.contains(&change))
            .count()
    };
    // The first is this version, which is open.
    assert_eq!(brings(cx), 1);
    let release = |at: usize| format!("release/{}", releases[at].version);
    assert!(is_there(&release(4), cx) && !is_there(&release(5), cx));
    click(&format!("release/{VERSION}"), cx);
    assert_eq!(brings(cx), 0);
    click("rest", cx);
    assert!(is_there(&release(releases.len() - 1), cx));
    click("rest", cx);
    assert!(!is_there(&release(5), cx));
}

/// What the pages say in plain text is there for a screen reader too, under headings it can go by.
#[gpui_kit::test]
fn assistive_technology_reads_what_the_pages_say(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["cli_update_status"]["statuses"] = json!([{ "provider": "codex",
        "environmentId": "win", "phase": "updated", "previous": "1.0.0", "version": "1.1.0" }]);
    let (_, cx) = open("computer", workspace, cx);
    let title = format!("{PRODUCT_NAME} {VERSION}");
    for (page, lines) in [
        (
            "computer",
            &[
                "This computer",
                "C:\\Data\\worktrees",
                "CLI updates",
                "Update Codex by itself",
                "1.1.0",
            ][..],
        ),
        (
            "agents",
            &["Instructions for every chat", "Compact idle chats"],
        ),
        ("alerts", &["Tell me on this computer", "A chat needs me"]),
        ("data", &["Sync", "Bring chats in", "Export everything"]),
        ("about", &[&title, "Up to date"]),
    ] {
        go(page, cx);
        let read = reads(cx);
        for line in lines {
            assert!(
                read.iter().any(|read| read.contains(line)),
                "{page}, {line}: {read:#?}"
            );
        }
        assert_eq!(silent(cx), Vec::<String>::new(), "{page}");
        assert_eq!(dead(cx), Vec::<String>::new(), "{page}");
    }
}
