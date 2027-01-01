//! What one does with the context and the limits of a chat in its side panel, in a window that is never
//! shown.
use crate::{
    model::{HasModel, Provider, accounts::UsageKey, staged::Staged},
    panel::tests::{Desk, NOW, chat, open_with, reply, workspace},
    testing::{choose_all, described, keys, reads, settle},
    usage::{
        self,
        testing::{limit, reading},
    },
};
use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use std::rc::Rc;

/// An account of whose week more is used than expected by now, one with more room, and a chat that is nearly
/// full.
fn nearly_full() -> Value {
    let full = reply(
        "said",
        json!({
            "createdAt": "2026-12-22T14:50:00.000Z",
            "usage": { "revision": 1, "scope": "reply", "model": "claude-opus-5-5",
                "input": 361_000, "contextInput": 361_000, "contextWindow": 400_000, "output": 900 },
        }),
    );
    let at = NOW as f64 / 1000.;
    let day = 86_400.;
    let week = |used: f64| {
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
                Some(used),
                json!(at + 3. * day),
                10_080.,
                None,
            ),
        ];
        serde_json::to_value(reading(Provider::Claude, at - 30., windows)).unwrap()
    };
    let mut all = workspace(vec![chat("first", "First", json!([full]))], json!({}));
    all["accounts"]["usage"] = json!({ "own": week(90.), "spare": week(12.) });
    all
}

fn open(workspace: Value, cx: &mut TestAppContext) -> Desk<'_> {
    let desk = open_with(
        workspace,
        "first",
        |_| {},
        Rc::new(|_, _, _| Vec::new()),
        cx,
    );
    desk.cx.update(|_, cx| usage::start(cx));
    settle(desk.cx);
    desk
}

/// Its instruments say how full both are, and each leads to all that is known of it.
#[gpui_kit::test]
fn its_instruments_lead_to_all_that_is_known(cx: &mut TestAppContext) {
    let mut desk = open(nearly_full(), cx);
    for text in ["90%", "33% over", "361K of 400K", "Week"] {
        desk.is_seen(text);
    }
    desk.click("tile/context");
    desk.is_seen("361K");
    desk.is_told("the context");
    desk.click("tab/Work");
    desk.click("tile/limits");
    for text in [
        "Work",
        "Weekly",
        "57% expected",
        "33% over pace",
        "50% expected",
        "30% under pace",
        "Spare",
        // The one of its limits that would stop it first.
        "30% under",
    ] {
        desk.is_seen(text);
    }
    desk.is_told("the limits");
    desk.click("all-accounts");
    let place = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, crate::model::Place::Usage);
}

/// Pointing at the instrument says all of its limits, and one judgement of the reading stands for it, for the line
/// under the message box and for the accounts to go on with.
#[gpui_kit::test]
fn an_account_that_cannot_be_read_has_only_what_it_last_reported(cx: &mut TestAppContext) {
    let mut desk = open(nearly_full(), cx);
    let told = |desk: &mut Desk, says: &str| {
        let told = described(desk.cx);
        let found = told.iter().any(|own| own.contains(says));
        assert!(found, "nobody is told {says}: {told:#?}");
    };
    told(&mut desk, "Weekly: 90% used, 57% expected by ");
    told(
        &mut desk,
        "5-hour: 20% used, 50% expected by now, 30% under pace.",
    );
    // The reading for the chat's own model fails.
    desk.staged.answers("read_usage", |_| Err("Offline".into()));
    let settings = desk
        .cx
        .update(|_, cx| cx.model().next.read(cx).settings(cx));
    let key = UsageKey::of(&settings);
    desk.cx.update(|_, cx| {
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| accounts.read_usage(&key, true, cx));
    });
    settle(desk.cx);
    told(&mut desk, "Weekly: Last reported 90% used. Resets ");
    desk.is_seen("last reported");
    let line = desk
        .cx
        .update(|_, cx| usage::limits_of(&settings, false, cx));
    let says = line.iter().map(|own| (own.stand.old, own.stand.expected()));
    assert_eq!(says.collect::<Vec<_>>(), [(true, None); 2]);
}

/// Another account of the computer takes the chat over from its next message on.
#[gpui_kit::test]
fn the_chat_goes_on_with_an_account_that_has_more_room(cx: &mut TestAppContext) {
    let mut desk = open(nearly_full(), cx);
    desk.click("tile/limits");
    desk.click("go-on/spare");
    let on = desk
        .cx
        .update(|_, cx| cx.model().next.read(cx).settings(cx).connection_id);
    assert_eq!(on.as_deref(), Some("spare"));
    desk.is_seen("Spare");
    assert!(desk.is_shown("go-on/own"));
}

#[gpui_kit::test]
fn compacting_sends_the_chat_its_command(cx: &mut TestAppContext) {
    let mut desk = open(nearly_full(), cx);
    desk.click("tile/context");
    desk.click("compact-now");
    // Nobody knows what goes, and it is asked all the same.
    assert_eq!(desk.staged.asked("send_message").len(), 0);
    desk.click("compact/do");
    let asked = desk.staged.asked("send_message");
    assert_eq!(asked.len(), 1);
    let ask = &asked[0]["ask"];
    assert_eq!(ask["conversationId"], "first");
    assert_eq!(ask["message"]["blocks"][0]["text"], "/compact");
    // Its reply runs now, which has to end first.
    desk.click("compact-now");
    assert_eq!(desk.staged.asked("send_message").len(), 1);
}

/// When it is compacted while it is idle is said of a chat that is, and none is of a workflow, of which it is said
/// how long its cache is kept and nothing is offered.
#[gpui_kit::test]
fn a_chat_says_when_it_is_compacted_while_idle(cx: &mut TestAppContext) {
    let mut all = nearly_full();
    all["preferences"] = json!({ "idleCompactTokens": 100_000 });
    let chat = &mut all["conversations"][0];
    chat["settings"]["autoCompactTokens"] = 200_000.into();
    let reply = &mut chat["messages"][0];
    reply["settings"]["autoCompactTokens"] = 200_000.into();
    reply["usage"]["cache"] = json!({ "at": "2026-12-22T14:50:00.000Z", "ttl": 3600 });
    let mut desk = open(all, cx);
    desk.click("tile/context");
    // At nine tenths of the hour its cache is kept.
    let due = crate::format::time(NOW + 44 * 60_000, crate::format::Look::Time);
    let says = |desk: &mut Desk| desk.sees().contains(&due);
    assert!(says(&mut desk), "{due}: {:#?}", desk.sees());
    let acts = ["compact-now", "compact/automatic"];
    assert!(acts.iter().all(|act| desk.is_shown(act)));
    desk.is_of_a_run("first");
    assert!(!says(&mut desk));
    assert!(!acts.iter().any(|act| desk.is_shown(act)));
    desk.is_seen("until ");
}

#[gpui_kit::test]
fn the_size_to_compact_at_is_chosen_or_typed(cx: &mut TestAppContext) {
    let mut desk = open(nearly_full(), cx);
    let tokens = |desk: &mut Desk| {
        desk.cx
            .update(|_, cx| cx.model().next.read(cx).settings(cx).auto_compact_tokens)
    };
    desk.click("tile/context");
    desk.click("compact-at");
    // Automatic, 100K, 200K.
    keys("down down enter", desk.cx);
    assert_eq!(tokens(&mut desk), Some(200_000));
    desk.click("compact-at");
    keys("end enter", desk.cx);
    assert_eq!(tokens(&mut desk), Some(200_000), "until another is applied");
    desk.click("custom-size");
    choose_all(desk.cx);
    desk.cx.simulate_input("120000");
    settle(desk.cx);
    desk.click("apply-size");
    assert_eq!(tokens(&mut desk), Some(120_000));
    assert!(!desk.is_shown("custom-size"));
    desk.click("compact-at");
    keys("home enter", desk.cx);
    assert_eq!(tokens(&mut desk), None);
}

/// As `nearly_full`, of an account of Codex with credits that reset a week used up.
fn codex() -> Value {
    let mut all = nearly_full();
    let at = NOW as f64 / 1000.;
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
    all["accounts"]["usage"] = json!({ "own": read });
    all["accounts"]["statuses"]["own"]["id"] = "codex".into();
    all["fleet"]["accounts"][0]["provider"] = "codex".into();
    let chat = &mut all["conversations"][0];
    chat["settings"]["provider"] = "codex".into();
    chat["messages"][0]["settings"]["provider"] = "codex".into();
    all
}

#[gpui_kit::test]
fn a_reset_credit_goes_once_after_a_confirmation_however_often_it_is_tried(
    cx: &mut TestAppContext,
) {
    let mut desk = open(codex(), cx);
    desk.staged
        .answers("manage_account", |_| Err("The connection was lost.".into()));
    let redeems = |staged: &Staged| {
        let asked = staged.asked("manage_account").into_iter();
        let redeems = asked.filter(|asked| asked["input"]["action"] == "consumeResetCredit");
        let keys = redeems.map(|asked| asked["input"]["idempotencyKey"].clone());
        keys.collect::<Vec<_>>()
    };
    let says = |words: &str, desk: &mut Desk| {
        let read = reads(desk.cx);
        let found = read.iter().any(|line| line.contains(words));
        assert!(found, "{words} in {read:#?}");
    };
    desk.click("tile/limits");
    says("Use a reset credit", &mut desk);
    desk.is_told("limits that can be reset");
    desk.click("limits/reset");
    desk.is_told("whether to use one");
    says(
        "The limits of Work start again now. One credit stays.",
        &mut desk,
    );
    desk.click("sure/no");
    assert!(redeems(&desk.staged).is_empty(), "it asks first");
    desk.click("limits/reset");
    desk.click("sure/yes");
    says("The connection was lost.", &mut desk);
    // Its outcome is not known: the next try is the same one, and uses no second credit.
    desk.staged.answers("manage_account", |_| {
        Ok(json!({ "outcome": "alreadyRedeemed" }))
    });
    let read = desk.staged.asked("read_usage").len();
    says("Retry the reset", &mut desk);
    desk.click("limits/reset");
    says("No second credit is used.", &mut desk);
    desk.click("sure/yes");
    says("This reset was already applied.", &mut desk);
    let tries = redeems(&desk.staged);
    assert_eq!(tries.len(), 2);
    assert_eq!(tries[0], tries[1]);
    assert_eq!(
        desk.staged.asked("read_usage").len(),
        read + 1,
        "its limits are read again"
    );
    says("Use a reset credit", &mut desk);
}
