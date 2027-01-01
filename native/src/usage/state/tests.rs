//! What goes on with the accounts' use whatever the window shows: which readings are asked for by
//! themselves, what this device keeps of them, and when the estimates are worked out again.
use super::state;
use crate::{
    format::{self, Millis},
    model::{
        HasModel, Letter, Model, Provider, Sent, accounts::UsageKey, staged::Staged, user_message,
    },
    usage::{
        self, kept,
        testing::{limit, reading},
    },
};
use gpui_kit::{SharedString, TestAppContext};
use serde_json::{Value, json};
use std::time::Duration;

const CHAT: &str = "00000000-0000-4000-8000-000000000001";
const OTHER: &str = "00000000-0000-4000-8000-000000000002";

fn now() -> Millis {
    format::parse("2026-12-22T15:00:00.000Z").unwrap()
}

fn chat(id: &str, connection: &str, more: Value) -> Value {
    let mut chat = json!({
        "id": id, "title": "A chat", "messages": [],
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "",
            "connectionId": connection },
    });
    let more = more.as_object().cloned().unwrap_or_default();
    chat.as_object_mut().unwrap().extend(more);
    chat
}

/// Two Claude accounts of this computer, and a chat of each.
fn workspace(device: Value) -> Value {
    let accounts = ["one", "two"].map(|id| {
        json!({ "id": format!("account {id}"), "name": id, "provider": "claude",
            "purpose": "work" })
    });
    let connections = ["one", "two"].map(|id| {
        json!({ "id": id, "environmentId": "here", "accountId": format!("account {id}"),
            "profile": "existing" })
    });
    let signed_in = json!({ "id": "claude", "installed": true, "version": "2.1.340",
        "auth": "ready", "detail": "Signed in", "location": null, "account": "one@example.com" });
    json!({
        "version": 3,
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": accounts, "connections": connections,
        },
        "conversations": [chat(CHAT, "one", json!({})), chat(OTHER, "two", json!({}))],
        "accounts": {
            "clis": [signed_in], "statuses": { "one": signed_in, "two": signed_in },
        },
        "device": device,
    })
}

fn stage(workspace: Value, cx: &mut TestAppContext) -> (Staged, Model) {
    let staged = cx.update(|cx| {
        let staged = Model::stage(workspace, now(), cx);
        staged.answers("read_usage", |asked| {
            let at = now() as f64 / 1000.;
            let used = if asked["connectionId"] == "one" {
                40.
            } else {
                10.
            };
            let resets = json!(at + 200_000.);
            let week = limit("seven_day", "Weekly", Some(used), resets, 10_080., None);
            let read = reading(Provider::Claude, at - 30., vec![week]);
            Ok(serde_json::to_value(read).unwrap())
        });
        usage::start(cx);
        staged
    });
    let model = cx.update(|cx| cx.model().clone());
    cx.run_until_parked();
    (staged, model)
}

/// Lets `seconds` go by.
fn wait(seconds: u64, cx: &mut TestAppContext) {
    for _ in 0..seconds {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
}

fn key(connection: &str, model: &str) -> UsageKey {
    UsageKey {
        provider: Provider::Claude,
        connection: Some(connection.to_owned().into()),
        model: model.to_owned().into(),
    }
}

/// How often the limits of an account were read, under each model.
fn reads(staged: &Staged, connection: &str) -> usize {
    let asked = staged.asked("read_usage");
    asked
        .iter()
        .filter(|asked| asked["connectionId"] == connection)
        .count()
}

/// The app has `chat` as another device left it.
fn saves(staged: &Staged, model: &Model, chat: Value, cx: &mut TestAppContext) {
    let id = chat["id"].clone();
    let change = json!({ "changes": [{ "id": id, "whole": chat }], "order": [CHAT, OTHER],
        "index": staged.settings() });
    cx.update(|cx| {
        let saved = model.client.call::<Value>("change_workspace", change);
        cx.background_executor().spawn(saved).detach();
        let told = json!({ "chats": [id], "removed": [], "meta": false });
        model.client.tell("studio-sync", &told, cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn an_account_is_read_again_after_a_reply_used_it(cx: &mut TestAppContext) {
    let (staged, model) = stage(workspace(Value::Null), cx);
    assert_eq!(
        (reads(&staged, "one"), reads(&staged, "two")),
        (0, 0),
        "nothing asks at a start"
    );
    let held = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold(CHAT, cx));
    let _held = held.unwrap();
    let letter = Letter {
        message: Some(Value::Object(user_message("Go on."))),
        model_name: "Opus 5.5".into(),
        ..Letter::default()
    };
    let id: SharedString = CHAT.into();
    let sending = model
        .replies
        .update(cx, |replies, cx| replies.send(&id, letter, cx));
    let Ok(Sent::Sent { run }) = sending.await else {
        panic!("it went");
    };
    cx.run_until_parked();
    assert_eq!(reads(&staged, "one"), 0);
    staged.ends(&run, "complete");
    wait(1, cx);
    assert_eq!((reads(&staged, "one"), reads(&staged, "two")), (1, 0));
    let of_reply = staged.asked("read_usage").pop().unwrap();
    assert_eq!(of_reply["model"], "opus", "as the reply asked for it");
}

/// Each chat reads its account for its own model, and all of them show the one account.
#[gpui_kit::test]
fn an_account_can_be_read_or_not_whichever_model_it_was_asked_for(cx: &mut TestAppContext) {
    let (staged, model) = stage(workspace(Value::Null), cx);
    let reads = |of: &str, cx: &mut TestAppContext| {
        let accounts = &model.accounts;
        accounts.update(cx, |accounts, cx| {
            accounts.read_usage(&key("one", of), true, cx)
        });
        cx.run_until_parked();
        accounts.read_with(cx, |accounts, _| {
            ["", "opus", "sonnet"].map(|of| accounts.usage(&key("one", of)).error.is_some())
        })
    };
    assert_eq!(reads("", cx), [false; 3]);
    staged.answers("read_usage", |_| Err("Offline".into()));
    assert_eq!(reads("opus", cx), [true; 3]);
    let week = limit("seven_day", "Weekly", Some(40.), json!(null), 10_080., None);
    let read = serde_json::to_value(reading(Provider::Claude, 1., vec![week])).unwrap();
    staged.answers("read_usage", move |_| Ok(read.clone()));
    assert_eq!(reads("sonnet", cx), [false; 3]);
}

#[gpui_kit::test]
fn a_title_made_with_an_account_has_it_read_again(cx: &mut TestAppContext) {
    let mut started = workspace(Value::Null);
    started["conversations"][1] = chat(OTHER, "two", json!({ "titleStatus": "pending" }));
    let (staged, model) = stage(started, cx);
    let titled = |status: &str, connection: &str, id: &str| {
        chat(
            id,
            connection,
            json!({ "title": "Named", "titleStatus": status }),
        )
    };
    // One the user named, and one that already had its name.
    saves(&staged, &model, titled("custom", "one", CHAT), cx);
    saves(&staged, &model, titled("generated", "one", CHAT), cx);
    assert_eq!(reads(&staged, "one"), 0);
    saves(&staged, &model, titled("generated", "two", OTHER), cx);
    assert_eq!(reads(&staged, "two"), 1);
    saves(&staged, &model, titled("generated", "two", OTHER), cx);
    assert_eq!(reads(&staged, "two"), 1);
}

#[gpui_kit::test]
fn this_device_keeps_the_readings_for_its_next_start(cx: &mut TestAppContext) {
    let (_, model) = stage(workspace(Value::Null), cx);
    let read = |model: &Model, key: &UsageKey, cx: &mut TestAppContext| {
        model
            .accounts
            .update(cx, |accounts, cx| accounts.read_usage(key, true, cx));
        cx.run_until_parked();
    };
    read(&model, &key("one", ""), cx);
    let kept = |name: &str, model: &Model, cx: &mut TestAppContext| {
        let device = model
            .device
            .read_with(cx, |device, _| device.get(name).map(str::to_owned));
        device.unwrap_or_default()
    };
    assert_eq!(
        kept(kept::READINGS, &model, cx),
        "",
        "with those that come meanwhile"
    );
    wait(2, cx);
    let readings = kept(kept::READINGS, &model, cx);
    let shown = kept(kept::SHOWN, &model, cx);
    assert!(
        readings.contains("claude::one") && shown.contains("weekly"),
        "{readings} {shown}"
    );

    let device = json!({ kept::READINGS: readings, kept::SHOWN: shown });
    let (staged, model) = stage(workspace(device), cx);
    let usage = |model: &Model, cx: &mut TestAppContext| {
        let accounts = &model.accounts;
        accounts.read_with(cx, |accounts, _| {
            accounts.usage(&key("one", "")).value.unwrap()
        })
    };
    let kept_one = usage(&model, cx);
    assert!(kept_one.kept, "it says that it is from an earlier start");
    assert_eq!(kept_one.windows[0].used_percent, Some(40.));
    assert_eq!(reads(&staged, "one"), 0);
    // An account never read here waits in the places its agent's others showed.
    let expects = cx.update(|cx| super::expected(Provider::Claude, &"two".into(), cx));
    assert_eq!(expects.map(|slots| slots.len()), Some(1));
    read(&model, &key("one", ""), cx);
    assert!(!usage(&model, cx).kept);
}

#[gpui_kit::test]
fn estimates_begin_five_seconds_apart_and_only_for_something_new(cx: &mut TestAppContext) {
    let (staged, model) = stage(workspace(Value::Null), cx);
    let version = |cx: &mut TestAppContext| cx.update(|cx| state(cx).read(cx).version);
    assert_eq!(version(cx), 1, "the first at once");
    let with = |cost: u64| {
        let reply = json!({ "id": "a1", "role": "assistant", "status": "complete", "runId": "r1",
            "blocks": [], "createdAt": "2026-12-22T14:00:00.000Z", "durationMs": 240_000,
            "settings": { "provider": "claude", "model": "opus", "connectionId": "one" },
            "usage": { "revision": cost, "scope": "reply", "model": "claude-opus-5-5",
                "costUsd": cost } });
        chat(CHAT, "one", json!({ "messages": [reply] }))
    };
    saves(&staged, &model, with(1), cx);
    saves(&staged, &model, with(2), cx);
    assert_eq!(version(cx), 1);
    wait(5, cx);
    assert_eq!(version(cx), 2, "both together");
    // What tells nothing of any use is no reason for another.
    let mut renamed = with(2);
    renamed["title"] = "Renamed".into();
    saves(&staged, &model, renamed, cx);
    wait(6, cx);
    assert_eq!(version(cx), 2);
    saves(&staged, &model, with(3), cx);
    wait(5, cx);
    assert_eq!(version(cx), 3);
}

#[gpui_kit::test]
fn a_cost_report_is_worked_out_while_it_shows(cx: &mut TestAppContext) {
    let (_, _model) = stage(workspace(Value::Null), cx);
    let usage = cx.update(state);
    let costs = |cx: &mut TestAppContext| {
        usage.read_with(cx, |usage, _| usage.costs().map(std::sync::Arc::as_ptr))
    };
    assert!(costs(cx).is_none(), "nobody looks at them");
    usage.update(cx, |usage, cx| usage.reports(cx));
    cx.run_until_parked();
    let first = costs(cx);
    assert!(first.is_some());
    wait(70, cx);
    assert_ne!(costs(cx), first, "replies run and the hour goes on");
    usage.update(cx, |usage, _| usage.closed());
    assert!(costs(cx).is_none());
}

#[gpui_kit::test]
fn what_an_accounts_cli_tells_shows_at_once_and_another_login_forgets_it(cx: &mut TestAppContext) {
    let (staged, model) = stage(workspace(Value::Null), cx);
    let all = key("one", "");
    model
        .accounts
        .update(cx, |accounts, cx| accounts.read_usage(&all, true, cx));
    cx.run_until_parked();
    let tells = |revision: u64, logins: u64, used: f64, cx: &mut TestAppContext| {
        // The app's CLIs tell of now, whatever the time of the test is.
        let at = format::now() as f64 / 1000.;
        let five = limit(
            "five_hour",
            "5-hour",
            Some(used),
            json!(at + 9000.),
            300.,
            None,
        );
        let update = json!({
            "connectionId": "one", "epoch": "a start", "revision": revision,
            "accountChanged": logins, "authMode": null, "planType": null,
            "creditsCheckedAt": null, "limitStatus": null,
            "snapshot": reading(Provider::Claude, at, vec![five]),
        });
        cx.update(|cx| model.client.tell("studio-account-update", &update, cx));
    };
    let shares = |cx: &mut TestAppContext| -> Vec<(String, Option<f64>)> {
        let held = model
            .accounts
            .read_with(cx, |accounts, _| accounts.usage(&all).value);
        let windows = held.into_iter().flat_map(|held| held.windows);
        let mut shares: Vec<_> = windows
            .map(|window| (window.id.to_string(), window.used_percent))
            .collect();
        shares.sort_by(|one, other| one.0.cmp(&other.0));
        shares
    };
    let five = |used: f64| ("five_hour".to_owned(), Some(used));
    let week = |used: f64| ("seven_day".to_owned(), Some(used));
    tells(1, 0, 55., cx);
    assert_eq!(
        shares(cx),
        [five(55.), week(40.)],
        "the limits it does not name stand"
    );
    tells(1, 0, 70., cx);
    assert_eq!(shares(cx)[0], five(55.), "told twice");
    let before = reads(&staged, "one");
    tells(2, 1, 5., cx);
    cx.run_until_parked();
    wait(1, cx);
    assert_eq!(
        reads(&staged, "one"),
        before + 1,
        "its new login is another account's"
    );
    assert_eq!(shares(cx), [week(40.)], "which was read whole");
}
