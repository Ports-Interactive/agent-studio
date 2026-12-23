//! What one does with the panel under the composer.
use crate::{
    format::{self, Millis},
    model::{HasModel, Model, Place, Provider, staged::Staged},
    testing::{click, keys, place, reads, settle, stage},
    usage::{
        self,
        testing::{limit, reading},
    },
};
use gpui_kit::{
    IntoElement, ParentElement, SharedString, Styled, TestAppContext, VisualTestContext, div, px,
};
use serde_json::{Value, json};

const FULL: &str = "00000000-0000-4000-8000-000000000001";
const FRESH: &str = "00000000-0000-4000-8000-000000000002";

fn now() -> Millis {
    format::parse("2026-12-22T15:00:00.000Z").unwrap()
}

fn chat(id: &str, tokens: u64, status: &str) -> Value {
    let settings = json!({ "provider": "claude", "model": "opus", "reasoning": "",
        "instructions": "", "connectionId": "one" });
    let message = |id: &str, role: &str| {
        json!({ "id": format!("{id}-{role}"), "role": role, "status": "complete",
            "createdAt": "2026-12-22T14:50:00.000Z",
            "blocks": [{ "type": "markdown", "text": "Go on." }] })
    };
    let mut reply = message(id, "assistant");
    let more = json!({ "status": status, "runId": format!("run {id}"), "settings": settings,
        "durationMs": 60_000,
        "usage": { "revision": 1, "scope": "reply", "model": "claude-opus-5-5", "input": tokens,
            "contextInput": tokens, "contextWindow": 400_000, "output": 900 } });
    reply
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    json!({
        "id": id, "title": "A chat", "messages": [message(id, "user"), reply],
        "createdAt": "2026-12-22T14:50:00.000Z", "updatedAt": "2026-12-22T14:50:00.000Z",
        "settings": settings,
    })
}

/// An account whose week is ahead of an even use of it, and its chats: one nearly full.
fn workspace(status: &str) -> Value {
    let signed_in = json!({ "id": "claude", "installed": true, "version": "2.1.340",
        "auth": "ready", "detail": "Signed in", "location": null, "account": "one@example.com" });
    let at = now() as f64 / 1000.;
    let day = 86_400.;
    let windows = vec![
        limit(
            "five_hour",
            "5-hour",
            Some(20.),
            json!(at + 9000.),
            300.,
            None,
        ),
        limit(
            "seven_day",
            "Weekly",
            Some(90.),
            json!(at + 3. * day),
            10_080.,
            None,
        ),
    ];
    let usage = serde_json::to_value(reading(Provider::Claude, at - 30., windows)).unwrap();
    json!({
        "version": 3,
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "a", "name": "Main", "provider": "claude", "purpose": "work" }],
            "connections": [{ "id": "one", "environmentId": "here", "accountId": "a",
                "profile": "existing" }],
        },
        "conversations": [chat(FULL, 361_000, status), chat(FRESH, 12_000, "complete")],
        "accounts": {
            "clis": [signed_in], "statuses": { "one": signed_in }, "usage": { "one": usage },
        },
    })
}

/// The panel of the chat the window shows, below and above a box as high as the composer.
fn open(workspace: Value, cx: &mut TestAppContext) -> (Staged, Model, &mut VisualTestContext) {
    let staged = cx.update(|cx| {
        format::set_locale("en-US");
        let staged = Model::stage(workspace, now(), cx);
        usage::start(cx);
        staged
    });
    let model = cx.update(|cx| cx.model().clone());
    go(&model, FULL, cx);
    let settings = cx.update(|cx| model.next.read(cx).settings(cx));
    let key = crate::model::accounts::UsageKey::of(&settings);
    model
        .accounts
        .update(cx, |accounts, cx| accounts.read_usage(&key, true, cx));
    cx.run_until_parked();
    let (_, cx) = stage(cx, |window, cx| {
        let nav = cx.model().nav.clone();
        let chat = nav.read(cx).chat().cloned();
        let workspace = cx.model().workspace.clone();
        // The chat's page holds it while it shows.
        let held = window.use_keyed_state(chat.unwrap_or_default(), cx, |_, cx| {
            let chat = nav.read(cx).chat().cloned();
            chat.and_then(|chat| workspace.update(cx, |all, cx| all.hold(&chat, cx)))
        });
        let _ = held;
        let panel = usage::panel(window, cx);
        let details = usage::details(px(20.), None, window, cx);
        let composer = div()
            .absolute()
            .left(px(0.))
            .bottom(px(0.))
            .w_full()
            .px(px(20.))
            .child(div().h(px(60.)))
            .children(panel)
            .children(details);
        let over: Vec<_> = nav.read(cx).over().map(|(_, view)| view.clone()).collect();
        let window = div().relative().size_full().child(composer);
        window.children(over).into_any_element()
    });
    (staged, model, cx)
}

fn go(model: &Model, chat: &'static str, cx: &mut TestAppContext) {
    let place = Place::Chat(SharedString::from(chat));
    model.nav.update(cx, |nav, cx| nav.go(place, cx));
}

fn shows(name: &str, cx: &mut VisualTestContext) -> bool {
    place(name, cx).is_some()
}

#[gpui_kit::test]
fn the_details_open_from_any_of_its_bars_and_close(cx: &mut TestAppContext) {
    let (_, model, cx) = open(workspace("complete"), cx);
    assert!(!shows("usage-details", cx));
    click("usage/context", cx);
    assert!(shows("usage-details", cx));
    // They stay open from one chat to the next, which they tell of then.
    let place = Place::Chat(SharedString::from(FRESH));
    model.nav.update(cx, |nav, cx| nav.go(place, cx));
    settle(cx);
    assert!(shows("usage-details", cx));
    click("usage/seven_day", cx);
    assert!(!shows("usage-details", cx));
    click("usage/five_hour", cx);
    assert!(shows("usage-details", cx));
    keys("escape", cx);
    assert!(!shows("usage-details", cx));
    // As `/usage` does.
    cx.update(|_, cx| usage::expand(cx));
    settle(cx);
    assert!(shows("usage-details", cx));
}

#[gpui_kit::test]
fn it_is_read_aloud_with_its_pace(cx: &mut TestAppContext) {
    let (_, _, cx) = open(workspace("complete"), cx);
    let read = reads(cx);
    let has = |words: &str| {
        let found = read.iter().any(|line| line.contains(words));
        assert!(found, "{words} in {read:#?}");
    };
    has("Show context usage details. Nearly full");
    has("Context used 361,000 tokens, 90.3% used");
    has("Show 5-hour usage details. Below pace");
    has("Show Weekly usage details. Ahead of pace");
    has("Weekly limit used 90% used, recommended 57.1% by ");
    click("usage/context", cx);
    let read = reads(cx);
    let says = |words: &str| {
        let found = read.iter().any(|line| line.starts_with(words));
        assert!(found, "{words} in {read:#?}");
    };
    says("Label Claude usage");
    says("Label 361K / 400K");
    says("Label 39K tokens left");
    says("Heading Weekly");
    says("Label 90% used");
    says("Label Resets Friday, ");
    says("Label Budget: 2.5%/day");
    says("Label Output tokens 900");
}

#[gpui_kit::test]
fn compacting_sends_the_chat_its_command(cx: &mut TestAppContext) {
    let (staged, _, cx) = open(workspace("complete"), cx);
    click("usage/context", cx);
    click("compact-context", cx);
    let asked = staged.asked("send_message");
    assert_eq!(asked.len(), 1);
    let ask = &asked[0]["ask"];
    assert_eq!(ask["conversationId"], FULL);
    assert_eq!(ask["message"]["blocks"][0]["text"], "/compact");
    // Its reply runs now, which has to end first.
    click("compact-context", cx);
    assert_eq!(staged.asked("send_message").len(), 1);
}

#[gpui_kit::test]
fn the_size_to_compact_at_is_chosen_or_typed(cx: &mut TestAppContext) {
    let (_, model, cx) = open(workspace("complete"), cx);
    let tokens = |cx: &mut VisualTestContext| {
        let next = &model.next;
        next.read_with(cx, |next, cx| next.settings(cx).auto_compact_tokens)
    };
    click("usage/context", cx);
    click("auto-compact", cx);
    click("auto-compact/options/200000", cx);
    assert_eq!(tokens(cx), Some(200_000));
    click("auto-compact", cx);
    click("auto-compact/options/custom", cx);
    assert_eq!(tokens(cx), Some(200_000), "until another is applied");
    click("custom-size", cx);
    crate::testing::choose_all(cx);
    cx.simulate_input("120000");
    settle(cx);
    click("apply-size", cx);
    assert_eq!(tokens(cx), Some(120_000));
    assert!(!shows("custom-size", cx));
    click("auto-compact", cx);
    click("auto-compact/options/auto", cx);
    assert_eq!(tokens(cx), None);
}

/// As `workspace`, of an account of Codex with credits that reset a week used up.
fn codex() -> Value {
    let mut workspace = workspace("complete");
    let at = now() as f64 / 1000.;
    let used_up = limit(
        "secondary",
        "Weekly",
        Some(100.),
        json!(at + 9000.),
        10_080.,
        None,
    );
    let mut read = serde_json::to_value(reading(Provider::Codex, at - 30., vec![used_up])).unwrap();
    read["credits"] = json!({ "kind": "codex", "balance": 4, "resetCredits": 2 });
    workspace["accounts"]["usage"]["one"] = read;
    workspace["accounts"]["statuses"]["one"]["id"] = "codex".into();
    workspace["accounts"]["clis"][0]["id"] = "codex".into();
    workspace["fleet"]["accounts"][0]["provider"] = "codex".into();
    for chat in workspace["conversations"].as_array_mut().unwrap() {
        chat["settings"]["provider"] = "codex".into();
        for message in chat["messages"].as_array_mut().unwrap() {
            if message["role"] == "assistant" {
                message["settings"]["provider"] = "codex".into();
            }
        }
    }
    workspace
}

#[gpui_kit::test]
fn a_reset_credit_goes_once_after_a_confirmation_however_often_it_is_tried(
    cx: &mut TestAppContext,
) {
    let (staged, _, cx) = open(codex(), cx);
    staged.answers("manage_account", |_| Err("The connection was lost.".into()));
    let redeems = |staged: &Staged| {
        let asked = staged.asked("manage_account").into_iter();
        let redeems = asked.filter(|asked| asked["input"]["action"] == "consumeResetCredit");
        let keys = redeems.map(|asked| asked["input"]["idempotencyKey"].clone());
        keys.collect::<Vec<_>>()
    };
    let says = |words: &str, cx: &mut VisualTestContext| {
        let read = reads(cx);
        let found = read.iter().any(|line| line.contains(words));
        assert!(found, "{words} in {read:#?}");
    };
    click("usage/context", cx);
    says("Use a reset credit", cx);
    // It is the last of what there is.
    click("usage-details/context", cx);
    keys("end", cx);
    click("usage-account/reset", cx);
    click("cancel", cx);
    assert!(redeems(&staged).is_empty(), "it asks first");
    click("usage-account/reset", cx);
    click("use", cx);
    says("The connection was lost.", cx);
    // Its outcome is not known: the next try is the same one, and uses no second credit.
    staged.answers("manage_account", |_| {
        Ok(json!({ "outcome": "alreadyRedeemed" }))
    });
    let read = staged.asked("read_usage").len();
    says("Retry usage reset", cx);
    click("usage-account/reset", cx);
    click("use", cx);
    says("This reset was already applied.", cx);
    let tries = redeems(&staged);
    assert_eq!(tries.len(), 2);
    assert_eq!(tries[0], tries[1]);
    assert_eq!(
        staged.asked("read_usage").len(),
        read + 1,
        "its limits are read again"
    );
    says("Use a reset credit", cx);
}
