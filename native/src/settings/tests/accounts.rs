//! What new chats begin with, and which accounts take part in balancing, as
//! tests/account-balance.spec.ts changes them.
use super::*;
use crate::{
    model::{
        ChatSettings, Place,
        next::{Picked, Start},
    },
    settings::{include, takes_new_chats},
};

/// Two accounts of Claude and one of Codex on this computer.
fn with_accounts() -> Value {
    let mut workspace = computer();
    let account = |id: &str, name: &str, provider: &str| json!({ "id": id, "name": name, "provider": provider, "purpose": "personal" });
    let connection = |id: &str, account: &str| json!({ "id": id, "environmentId": "win", "accountId": account, "profile": "isolated" });
    workspace["fleet"]["accounts"] = json!([
        account("a", "Personal", "claude"),
        account("b", "Work", "claude"),
        account("x", "ChatGPT", "codex"),
    ]);
    workspace["fleet"]["connections"] = json!([
        connection("one", "a"),
        connection("two", "b"),
        connection("three", "x")
    ]);
    let ready = |id: &str, provider: &str| {
        json!({ "connectionId": id, "id": provider, "provider": provider, "installed": true,
            "auth": "ready" })
    };
    workspace["accounts"] = json!({ "statuses": {
        "one": ready("one", "claude"), "two": ready("two", "claude"),
        "three": ready("three", "codex"),
    } });
    workspace
}

#[gpui_kit::test]
fn new_chats_begin_with_a_model_on_the_account_last_used_or_the_least_used(
    cx: &mut TestAppContext,
) {
    let mut workspace = with_accounts();
    workspace["accounts"]["models"] = json!({ "one": [
        { "id": "opus", "name": "Opus" }, { "id": "fable", "name": "Fable" }] });
    let (Behind { app, .. }, cx) = open("agents", workspace, cx);
    let preference =
        |name: &str, cx: &mut VisualTestContext| settings(cx)["preferences"].get(name).cloned();
    let model = cx.update(|_, cx| cx.model().clone());
    let next = &model.next;
    next.update(cx, |next, cx| next.start(Start::default(), cx));
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    let balanced =
        |cx: &mut VisualTestContext| next.read_with(cx, |next, _| next.scratches()[0].balanced);

    choose("begins-with", "Fable", cx);
    let kept = settings(cx)["preferences"].clone();
    assert_eq!(
        (&kept["lastProvider"], &kept["modelByProvider"]["claude"]),
        (&json!("claude"), &json!("fable"))
    );

    assert!(!is_there("balanced", cx));
    choose("balance", "The least used account", cx);
    assert_eq!(preference("balanceAccounts", cx), Some(json!(true)));
    assert!(balanced(cx), "the new chat that is open follows at once");
    // Which of them it is chosen from is Usage's to say.
    assert!(reads(cx).iter().any(|line| line.contains("2 of 2")));
    cx.update(|_, cx| include(&["two".into()], false, cx));
    settle(cx);
    assert_eq!(
        preference("balanceExcludedConnections", cx),
        Some(json!(["two"]))
    );
    assert!(reads(cx).iter().any(|line| line.contains("1 of 2")));
    // Turned off, what was left out is kept for when it is turned on again.
    choose("balance", "The account used last", cx);
    assert_eq!(preference("balanceAccounts", cx), None);
    assert!(!balanced(cx) && !is_there("balanced", cx));
    assert_eq!(
        preference("balanceExcludedConnections", cx),
        Some(json!(["two"]))
    );
    // Or on one alone, whichever is used last.
    let account = |cx: &mut VisualTestContext| {
        next.read_with(cx, |next, _| {
            next.scratches()[0].settings.connection_id.clone()
        })
    };
    choose("balance", "Work", cx);
    assert_eq!(
        preference("startByProvider", cx),
        Some(json!({ "claude": "two" }))
    );
    assert_eq!(
        account(cx).as_deref(),
        Some("two"),
        "the new chat that is open takes it at once"
    );
    next.update(cx, |next, cx| {
        let settings = next.scratches()[0].settings.clone();
        let other = ChatSettings {
            connection_id: Some("one".into()),
            ..settings
        };
        next.change(other, Some(Picked::Agent), cx);
        next.start(Start::default(), cx);
    });
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    settle(cx);
    assert_eq!(account(cx).as_deref(), Some("two"));
    choose("balance", "The account used last", cx);
    assert_eq!(preference("startByProvider", cx), Some(json!({})));
    choose("balance", "The least used account", cx);
    click("balanced", cx);
    let place = cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Usage);

    refuse_saves(&app);
    cx.update(|_, cx| include(&["one".into()], false, cx));
    settle(cx);
    assert_eq!(
        preference("balanceExcludedConnections", cx),
        Some(json!(["two"]))
    );
    assert!(says("The setting could not be saved.", cx));
}

#[gpui_kit::test]
fn accounts_left_out_by_earlier_releases_stay_so_until_the_next_change(cx: &mut TestAppContext) {
    let mut workspace = with_accounts();
    workspace["preferences"]["balanceAccounts"] = json!(true);
    workspace["preferences"]["balanceExcluded"] = json!(["b"]);
    let (_, cx) = open("agents", workspace, cx);
    let takes = |id: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| takes_new_chats(&[id.into()], cx))
    };
    assert!(takes("one", cx) && !takes("two", cx));
    cx.update(|_, cx| include(&["one".into()], false, cx));
    settle(cx);
    let kept = settings(cx)["preferences"].clone();
    assert_eq!(kept["balanceExcludedConnections"], json!(["two", "one"]));
    assert_eq!(kept.get("balanceExcluded"), None);
    cx.update(|_, cx| include(&["two".into()], true, cx));
    settle(cx);
    let kept = settings(cx)["preferences"].clone();
    assert_eq!(kept["balanceExcludedConnections"], json!(["one"]));
}
