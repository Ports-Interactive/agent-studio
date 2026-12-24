//! New chats: which accounts take part in balancing, as tests/account-balance.spec.ts changes them.
use super::*;
use crate::model::{Place, next::Start};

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

/// The accounts whose limits the app read, each once.
fn read(app: &Staged) -> Vec<String> {
    let asked = app.asked("read_usage").into_iter();
    let mut read: Vec<String> = asked
        .filter_map(|asked| asked["connectionId"].as_str().map(str::to_owned))
        .collect();
    read.sort();
    read.dedup();
    read
}

#[gpui_kit::test]
fn new_chats_are_balanced_between_the_accounts_ticked(cx: &mut TestAppContext) {
    let (Behind { app, .. }, cx) = open(with_accounts(), cx);
    let preference =
        |name: &str, cx: &mut VisualTestContext| settings(cx)["preferences"].get(name).cloned();
    assert!(!is_there("one/box", cx));
    assert_eq!(read(&app), Vec::<String>::new());
    let model = cx.update(|_, cx| cx.model().clone());
    let next = &model.next;
    next.update(cx, |next, cx| next.start(Start::default(), cx));
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    let balanced =
        |cx: &mut VisualTestContext| next.read_with(cx, |next, _| next.scratches()[0].balanced);

    click("balance/box", cx);
    assert_eq!(preference("balanceAccounts", cx), Some(json!(true)));
    assert!(balanced(cx), "the new chat that is open follows at once");
    assert!(is_there("one/box", cx) && is_there("two/box", cx));
    assert!(!is_there("three/box", cx), "Codex has one account alone");
    assert_eq!(read(&app), ["one", "two"]);

    click("two/box", cx);
    let left_out = Some(json!(["two"]));
    assert_eq!(preference("balanceExcludedConnections", cx), left_out);
    // Turned off, what was left out is kept for when it is turned on again.
    click("balance/box", cx);
    assert_eq!(preference("balanceAccounts", cx), None);
    assert!(!balanced(cx) && !is_there("two/box", cx));
    assert_eq!(preference("balanceExcludedConnections", cx), left_out);
    click("balance/box", cx);
    click("two/box", cx);
    assert_eq!(preference("balanceExcludedConnections", cx), None);

    refuse_saves(&app);
    click("one/box", cx);
    assert_eq!(preference("balanceExcludedConnections", cx), None);
    assert!(says("The setting could not be saved.", cx));
}

#[gpui_kit::test]
fn accounts_left_out_by_earlier_releases_stay_so_until_the_next_change(cx: &mut TestAppContext) {
    let mut workspace = with_accounts();
    workspace["preferences"]["balanceAccounts"] = json!(true);
    workspace["preferences"]["balanceExcluded"] = json!(["b"]);
    workspace["accounts"]["statuses"]["one"]["auth"] = "login".into();
    let (Behind { app, .. }, cx) = open(workspace, cx);
    // Neither one left out nor one to sign in to adds to what the accounts used.
    assert_eq!(read(&app), Vec::<String>::new());
    click("one/box", cx);
    let kept = settings(cx)["preferences"].clone();
    assert_eq!(kept["balanceExcludedConnections"], json!(["two", "one"]));
    assert_eq!(kept.get("balanceExcluded"), None);
    click("two/box", cx);
    let kept = settings(cx)["preferences"].clone();
    assert_eq!(kept["balanceExcludedConnections"], json!(["one"]));
    assert_eq!(read(&app), ["two"], "one that comes to take part is read");
}
