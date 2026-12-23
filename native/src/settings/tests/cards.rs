//! The cards from Notifications to About, but for New chats' accounts.
use super::*;
use crate::{
    identity::VERSION,
    model::{Place, next::Start},
    settings::changelog,
    updates::{Channel, Phase},
};
use std::time::Duration;

/// tests/desktop-notifications.spec.ts
#[gpui_kit::test]
fn alerts_are_tried_muted_and_turned_off(cx: &mut TestAppContext) {
    const SENT: &str = "Test sent. Check your desktop notifications.";
    let (Behind { app, .. }, cx) = open(computer(), cx);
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
    click("chime/box", cx);
    let asked = app.asked("set_desktop_notifications");
    assert_eq!(asked, [json!({ "enabled": true, "sound": false })]);
    assert!(!says(SENT, cx), "a change puts it away");
    click("disable", cx);
    let asked = app.asked("set_desktop_notifications");
    assert_eq!(asked[1], json!({ "enabled": false, "sound": false }));
    assert!(is_there("enable", cx) && !is_there("test", cx));

    // What went wrong with an alert since is said a moment later.
    app.answers("desktop_notification_settings", |_| {
        Ok(json!({ "enabled": false, "sound": false, "lastError": "Nothing plays sound." }))
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    settle(cx);
    assert!(says("Nothing plays sound.", cx));
}

/// tests/background.spec.ts
#[gpui_kit::test]
fn the_app_runs_on_in_the_tray_until_that_is_turned_off(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["window_behavior"] = json!({ "closeToTray": true, "starts": false });
    let (Behind { window, .. }, cx) = open(workspace, cx);
    click("close-to-tray/box", cx);
    assert!(!window.behavior.borrow().close_to_tray);
    click("start-with-computer/box", cx);
    assert_eq!(window.behavior.borrow().starts, Some(true));
    // A choice that could not be kept leaves the switch as it was.
    *window.refuses.borrow_mut() = Some("Cannot save the tray setting".into());
    click("close-to-tray/box", cx);
    assert!(says("Cannot save the tray setting", cx));
    *window.refuses.borrow_mut() = None;
    click("close-to-tray/box", cx);
    assert!(window.behavior.borrow().close_to_tray);
    assert!(!says("Cannot save the tray setting", cx));
}

#[gpui_kit::test]
fn a_computer_without_a_tray_says_that_closing_quits(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["window_behavior"] =
        json!({ "closeToTray": true, "unavailable": "No tray here." });
    let (Behind { window, .. }, cx) = open(workspace, cx);
    assert!(says("No tray here.", cx));
    click("close-to-tray/box", cx);
    assert!(
        window.behavior.borrow().close_to_tray,
        "it cannot be changed"
    );
    assert!(!is_there("start-with-computer/box", cx));
}

/// tests/reservations.spec.ts
#[gpui_kit::test]
fn a_measurement_waits_as_long_as_chosen(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open(computer(), cx);
    app.answers("set_pc_settings", |asked| Ok(asked["settings"].clone()));
    choose("lull", "10", cx);
    let asked = app.asked("set_pc_settings");
    assert_eq!(asked[0]["settings"]["lullMinutes"], 10.);
    app.answers("set_pc_settings", |_| Err("Not here.".into()));
    choose("lull", "0", cx);
    assert!(says("Not here.", cx));
}

/// tests/worktrees.spec.ts
#[gpui_kit::test]
fn worktrees_go_back_to_the_apps_own_folder(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["worktree_folder"] =
        json!({ "chosen": "D:\\Trees", "path": "D:\\Trees\\agent-studio-worktrees" });
    let (Behind { app, .. }, cx) = open(workspace, cx);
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

/// tests/app-updates.spec.ts
#[gpui_kit::test]
fn updates_follow_the_channel_and_restart_when_asked(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["app_update_status"] =
        json!({ "phase": "current", "channel": "stable", "ahead": true });
    let (Behind { window, .. }, cx) = open(workspace, cx);
    let stays = format!("Stays on {VERSION} until a newer stable release.");
    assert!(says(&stays, cx));
    click("check-for-updates", cx);
    click("channel/beta", cx);
    assert_eq!(*window.asked.borrow(), ["check", "beta"]);
    assert!(says("Checking for updates…", cx));
    // A refused change keeps the channel and says why.
    *window.refuses.borrow_mut() = Some("An update is being installed.".into());
    click("channel/stable", cx);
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
    assert!(says("Version 3.0.0 is ready.", cx));
    *window.refuses.borrow_mut() = Some("The update could not be installed.".into());
    click("restart-to-update", cx);
    assert_eq!(window.asked.borrow().last(), Some(&"restart"));
    assert!(says("The update could not be installed.", cx));
    phase(Phase::Unavailable, cx);
    assert!(!is_there("restart-to-update", cx) && !is_there("check-for-updates", cx));
    assert!(!is_there("channel/beta", cx));
}

#[gpui_kit::test]
fn an_update_waits_for_the_replies_of_this_computer(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["app_update_status"] =
        json!({ "phase": "ready", "version": "3.0.0", "repliesRunning": true });
    let (Behind { window, .. }, cx) = open(workspace, cx);
    click("restart-to-update", cx);
    assert!(window.asked.borrow().is_empty());
}

#[gpui_kit::test]
fn clis_are_updated_when_asked_and_switched_one_by_one(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open(computer(), cx);
    let updates = |gemini: bool, statuses: Value| {
        json!({ "automatic": { "claude": true, "codex": true, "gemini": gemini },
            "statuses": statuses })
    };
    let off = updates(false, json!([]));
    app.answers("set_cli_auto_update", move |_| Ok(off.clone()));
    click("update-gemini/box", cx);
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
    let (Behind { app, .. }, cx) = open(computer(), cx);
    click("save-claude", cx);
    click("reset-claude", cx);
    let saves = app.asked("change_workspace").len();
    assert_eq!(saves, 0, "there is nothing to save");
    fill("text-claude", "Run tests in the foreground.", cx);
    click("save-claude", cx);
    let kept = "Run tests in the foreground.";
    assert_eq!(settings(cx)["claudeInstructions"], kept);
    assert_eq!(app.settings()["claudeInstructions"], kept);
    assert!(says("Saved for the next Claude reply.", cx));
    // No text at all is a choice too, and the app's own is none.
    fill("text-claude", "", cx);
    assert!(!says("Saved for the next Claude reply.", cx));
    click("save-claude", cx);
    assert_eq!(settings(cx)["claudeInstructions"], "");
    click("reset-claude", cx);
    assert_eq!(settings(cx).get("claudeInstructions"), None);
    assert!(says("Restored the default instructions.", cx));

    fill("text-codex", "Test first.", cx);
    click("save-codex", cx);
    assert_eq!(settings(cx)["codexInstructions"], "Test first.");
    click("reset-codex", cx);
    assert_eq!(settings(cx).get("codexInstructions"), None);
    assert!(says("Codex chats get no added instructions.", cx));
}

#[gpui_kit::test]
fn instructions_changed_elsewhere_are_replaced_only_on_purpose(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open(computer(), cx);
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
    keys("ctrl-end !", cx);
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
    let (_, cx) = open(computer(), cx);
    let model = cx.update(|_, cx| cx.model().clone());
    let next = &model.next;
    next.update(cx, |next, cx| next.start(Start::default(), cx));
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    let of_chat = |cx: &mut VisualTestContext| {
        next.read_with(cx, |next, _| {
            next.scratches()[0].settings.auto_compact_tokens
        })
    };
    choose("compact-claude", "1000000", cx);
    let sizes = json!({ "claude": 1_000_000 });
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    // The new chat not sent yet still had the size before.
    assert_eq!(of_chat(cx), Some(1_000_000));

    choose("compact-codex", "custom", cx);
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    fill("compact-codex/size", "none", cx);
    click("compact-codex/apply", cx);
    assert!(is_there("compact-codex/size", cx), "that is no size");
    fill("compact-codex/size", "300000", cx);
    keys("up", cx);
    click("compact-codex/apply", cx);
    let sizes = json!({ "claude": 1_000_000, "codex": 300_001 });
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    assert!(!is_there("compact-codex/size", cx));
    assert_eq!(of_chat(cx), Some(1_000_000));

    choose("compact-claude", "auto", cx);
    let sizes = json!({ "codex": 300_001 });
    assert_eq!(settings(cx)["autoCompactDefaults"], sizes);
    assert_eq!(of_chat(cx), None);
}

/// tests/idle-compact.spec.ts
#[gpui_kit::test]
fn idle_chats_compact_from_the_size_chosen(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open(computer(), cx);
    choose("idle-size", "300000", cx);
    assert_eq!(settings(cx)["preferences"]["idleCompactTokens"], 300_000);
    choose("idle-size", "off", cx);
    assert_eq!(settings(cx)["preferences"].get("idleCompactTokens"), None);
    refuse_saves(&app);
    choose("idle-size", "100000", cx);
    assert_eq!(settings(cx)["preferences"].get("idleCompactTokens"), None);
    assert!(says("The setting could not be saved.", cx));
}

#[gpui_kit::test]
fn chats_of_other_apps_are_imported_from_here(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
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
    let (Behind { app, .. }, cx) = open(workspace, cx);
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
    let (_, cx) = open(computer(), cx);
    let height = |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap().size.height;
    // The first is this version, which is open.
    assert!(height("release/0", cx) > height("release/1", cx) * 2.);
    assert!(is_there("release/4", cx) && !is_there("release/5", cx));
    click(&format!("release-{VERSION}"), cx);
    assert!(height("release/0", cx) < height("release/1", cx) * 2.);
    click("rest", cx);
    let last = changelog::read().len() - 1;
    assert!(is_there(&format!("release/{last}"), cx));
    click("rest", cx);
    assert!(!is_there("release/5", cx));
}

/// What the cards say in plain text is there for a screen reader too, under headings it can go by.
#[gpui_kit::test]
fn assistive_technology_reads_what_the_cards_say(cx: &mut TestAppContext) {
    let mut workspace = computer();
    workspace["answers"]["cli_update_status"]["statuses"] = json!([{ "provider": "codex",
        "environmentId": "win", "phase": "updated", "previous": "1.0.0", "version": "1.1.0" }]);
    let (_, cx) = open(workspace, cx);
    let read = reads(cx);
    let count = |line: &str| read.iter().filter(|read| *read == line).count();
    for line in [
        "Region Appearance",
        "Heading Appearance",
        "Heading Colors",
        "Label Graphite",
        "Label Enabled on this computer",
        "Label C:\\Data\\worktrees",
        &format!("Label Current version {VERSION}"),
        "ListItem Codex Windows 1.1.0 Updated from 1.0.0 to 1.1.0.",
        "Heading Changelog",
        &format!("Label Agent Studio {VERSION}"),
    ] {
        assert_eq!(count(line), 1, "{line}: {read:#?}");
    }
    let changes = &changelog::read()[0].groups[0].changes;
    let change = changes[0].replace('`', "");
    assert_eq!(count(&format!("ListItem {change}")), 1);
}
