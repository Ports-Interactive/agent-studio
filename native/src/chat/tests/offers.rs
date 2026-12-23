//! What the shown chat offers or shows as something beside its messages changes.
use super::*;
use crate::{history, model::accounts::ProviderStatus};

/// A finished plan of Codex's is offered to be implemented once its account can run it, though nothing
/// of the reply changes then.
#[gpui_kit::test]
fn a_plan_is_offered_once_its_chat_can_go_on(cx: &mut TestAppContext) {
    let settings = json!({ "provider": "codex", "planMode": true, "connectionId": "own" });
    let plan = json!({ "id": "p", "revision": 1, "text": "Add a greeting.", "complete": true,
        "truncated": false });
    let reply = message(
        "reply",
        "assistant",
        "",
        json!({ "settings": settings, "proposedPlans": [plan] }),
    );
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "PC", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "PC" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "a", "name": "Codex", "provider": "codex",
                "purpose": "personal" }],
            "connections": [{ "id": "own", "environmentId": "here", "accountId": "a",
                "profile": "existing" }],
        },
        "accounts": { "statuses": { "own": { "installed": true, "auth": "login" } } },
        "conversations": [{
            "id": "chat", "title": "A chat", "settings": settings,
            "createdAt": "2026-12-22T09:00:00.000Z", "updatedAt": "2026-12-22T09:00:00.000Z",
            "messages": [message("asked", "user", "Plan it", json!({})), reply],
        }],
    });
    let mut shown = open(workspace, Place::Chat("chat".into()), cx);
    assert!(shown.place("proposal/reply/p").is_some());
    assert!(shown.place("implement/reply").is_none(), "nobody signed in");
    let learns = |auth: &str, shown: &mut Shown| {
        let status = json!({ "id": "codex", "installed": true, "auth": auth });
        let status: ProviderStatus = serde_json::from_value(status).unwrap();
        let accounts = shown.model().accounts;
        accounts.update(shown.cx, |accounts, cx| {
            accounts.learn(&"own".into(), status, cx);
        });
        settle(shown.cx);
    };
    learns("ready", &mut shown);
    assert!(shown.place("implement/reply").is_some());
    learns("login", &mut shown);
    assert!(shown.place("implement/reply").is_none());
}

/// Who rewinds a chat while reading further up sees where it goes on from, and so does who takes that
/// back.
#[gpui_kit::test]
fn a_rewound_chat_shows_its_end(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown
        .app
        .answers("release_conversation", |_| Ok(Value::Null));
    let reads_from_the_top = |shown: &mut Shown| {
        shown.column().with(|column| {
            column.turns_up();
            column.scroll_to(0.);
        });
        shown.cx.update(|window, _| window.refresh());
        settle(shown.cx);
        assert!(!shown.follows());
    };
    reads_from_the_top(&mut shown);
    shown
        .cx
        .update(|_, cx| history::rewind(&"one".into(), Some(&"one-u20".into()), cx));
    settle(shown.cx);
    assert!(shown.follows());
    assert!(shown.row("one-a19/heading").is_some(), "{:?}", shown.rows());
    reads_from_the_top(&mut shown);
    shown
        .cx
        .update(|_, cx| history::undo_rewind(&"one".into(), cx));
    settle(shown.cx);
    assert!(shown.follows());
    assert!(shown.row("one-a29/heading").is_some(), "{:?}", shown.rows());
}
