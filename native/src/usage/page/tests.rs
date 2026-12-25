//! What a user reads and does on Limits and Time, over accounts and replies a test plays.
use crate::{
    format, frame,
    model::{HasModel, Model, Place, staged::Staged},
    testing::{choose, click, dead, described, reads, settle, silent, stage_page},
    usage,
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const NOW: &str = "2026-12-22T15:00:00.000Z";

fn now() -> i64 {
    format::parse(NOW).unwrap()
}

/// A limit that starts again `days` from now.
fn limit(id: &str, label: &str, used: f64, minutes: f64, days: f64) -> Value {
    let resets = now() as f64 / 1000. + days * 86_400.;
    json!({ "id": id, "label": label, "usedPercent": used, "windowMinutes": minutes,
        "resetsAt": resets, "model": if id == "fable" { json!("fable") } else { Value::Null } })
}

/// Three accounts of Claude, one of them on a server alone, and one of Codex.
fn workspace() -> Value {
    let account = |id: &str, name: &str, provider: &str| json!({ "id": id, "name": name, "provider": provider, "purpose": "personal" });
    let connection = |id: &str, account: &str, place: &str| json!({ "id": id, "accountId": account, "environmentId": place, "profile": "isolated" });
    let read = |provider: &str, windows: Value| json!({ "provider": provider, "checkedAt": now() / 1000, "windows": windows });
    let ready = |provider: &str| json!({ "id": provider, "installed": true, "auth": "ready" });
    json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "far", "name": "Server" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "lin", "computerId": "far", "name": "Linux", "platform": "linux" },
            ],
            "accounts": [account("a", "Personal", "claude"), account("b", "Work", "claude"),
                account("c", "Away", "claude"), account("x", "ChatGPT", "codex")],
            "connections": [connection("a1", "a", "win"), connection("b1", "b", "win"),
                connection("c1", "c", "lin"), connection("x1", "x", "win")],
        },
        "accounts": {
            "statuses": { "a1": ready("claude"), "b1": ready("claude"), "c1": ready("claude"),
                "x1": ready("codex") },
            "usage": {
                "a1": read("claude", json!([limit("week", "Weekly", 20., 10_080., 3.),
                    limit("fable", "Fable weekly", 60., 10_080., 3.)])),
                "b1": read("claude", json!([limit("week", "Weekly", 100., 10_080., 1.)])),
                "c1": read("claude", json!([limit("week", "Weekly", 40., 10_080., 3.)])),
                "x1": read("codex", json!([limit("month", "30-day", 71., 43_200., 9.)])),
            },
        },
        "preferences": { "lastProvider": "claude", "balanceAccounts": true },
        "conversations": [{ "id": "one", "title": "On the first account", "messages": [],
            "settings": { "provider": "claude", "model": "opus", "connectionId": "a1" },
            "createdAt": NOW, "updatedAt": NOW }],
    })
}

fn open<'a>(
    page: &'static str,
    workspace: Value,
    cx: &'a mut TestAppContext,
) -> (Staged, &'a mut VisualTestContext) {
    let staged = cx.update(|cx| {
        format::set_locale("en-US");
        let staged = Model::stage(workspace, now(), cx);
        frame::go_usage(page, cx);
        staged
    });
    (staged, stage_page(cx, usage::page))
}

/// The accounts as the table has them.
fn accounts(cx: &mut VisualTestContext) -> Vec<String> {
    let mut rows = crate::testing::places("limits/pool/", cx);
    rows.sort_by(|(_, one), (_, other)| one.top().partial_cmp(&other.top()).unwrap());
    rows.into_iter()
        .map(|(name, _)| name.trim_start_matches("limits/pool/").to_owned())
        .collect()
}

#[track_caller]
fn is_read(text: &str, cx: &mut VisualTestContext) {
    let read = reads(cx);
    assert!(
        read.iter().any(|line| line.contains(text)),
        "nothing reads {text}: {read:#?}"
    );
}

#[gpui_kit::test]
fn every_account_stands_with_its_limits(cx: &mut TestAppContext) {
    let (_, cx) = open("limits", workspace(), cx);
    assert_eq!(accounts(cx), ["a", "b", "c", "x"]);
    for text in [
        "Weekly",
        "Fable weekly",
        "30-day",
        "20%",
        "100%",
        "Back ",
        "Overall",
    ] {
        is_read(text, cx);
    }
    assert_eq!(silent(cx), Vec::<String>::new());
    assert_eq!(dead(cx), Vec::<String>::new());
    // Those of one computer, and the least used first.
    click("tab/Server", cx);
    assert_eq!(accounts(cx), ["c"]);
    click("tab/All", cx);
    choose("limits/order", "Least used first", cx);
    assert_eq!(
        accounts(cx),
        ["c", "a", "b", "x"],
        "by the limit that would stop each first"
    );
}

#[gpui_kit::test]
fn an_account_tells_more_and_is_left_out_of_new_chats(cx: &mut TestAppContext) {
    let (staged, cx) = open("limits", workspace(), cx);
    let overall = |cx: &mut VisualTestContext| {
        let mut told = described(cx).into_iter().chain(reads(cx));
        told.find(|line| line.contains("Average of"))
    };
    let before = overall(cx);
    click("limits/a", cx);
    is_read("On the first account", cx);
    click("limits/chat/one", cx);
    let shown = cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(shown, Place::Chat("one".into()));
    cx.update(|_, cx| frame::go_usage("limits", cx));
    settle(cx);
    click("limits/pool/a", cx);
    let kept = staged.settings()["preferences"]["balanceExcludedConnections"].clone();
    assert_eq!(kept, json!(["a1"]));
    assert_ne!(overall(cx), before, "it counts no more");
    click("limits/pool/a", cx);
    let kept = staged.settings()["preferences"]
        .get("balanceExcludedConnections")
        .cloned();
    assert_eq!(kept, None);
}

#[gpui_kit::test]
fn time_is_told_over_every_chat(cx: &mut TestAppContext) {
    let mut workspace = workspace();
    let minutes = 60_000_u64;
    let chat = |id: &str, title: &str, day: &str, took: u64| {
        let at = format!("2026-12-{day}T10:00:00.000Z");
        let spent = json!({ "thinking": took / 2, "commands": took / 4, "user": took / 8,
            "held": took / 8 });
        json!({ "id": id, "title": title, "createdAt": at, "updatedAt": at,
            "settings": { "provider": "claude", "model": "opus", "connectionId": "a1" },
            "messages": [{ "id": format!("{id}-said"), "role": "assistant", "status": "complete",
                "runId": format!("{id}-run"), "createdAt": at, "durationMs": took, "blocks": [],
                "settings": { "provider": "claude", "model": "opus", "connectionId": "a1" },
                "timeSpent": { "version": 1, "revision": 1, "runId": format!("{id}-run"),
                    "spent": spent } }] })
    };
    workspace["conversations"] = json!([
        chat("long", "The long one", "21", 80 * minutes),
        chat("short", "The short one", "22", 40 * minutes),
        chat("old", "An old one", "02", 800 * minutes),
    ]);
    let (_, cx) = open("time", workspace, cx);
    for text in [
        "All replies",
        "2h",
        "Model 50%",
        "Commands 25%",
        "Waiting 25%",
        "Longest chats",
    ] {
        is_read(text, cx);
    }
    let lines = |cx: &mut VisualTestContext| {
        let read = reads(cx).into_iter();
        let named = |line: &String| {
            ["long one", "short one", "old one"]
                .iter()
                .any(|own| line.contains(own))
        };
        read.filter(named).count()
    };
    assert_eq!(lines(cx), 2, "of the last seven days");
    assert_eq!(silent(cx), Vec::<String>::new());
    click("tab/All", cx);
    assert_eq!(lines(cx), 3);
    is_read("An old one", cx);
}
