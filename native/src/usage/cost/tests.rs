//! What the page of costs does under the pointer: what is chosen is what everything on it tells.
use crate::{
    format, frame,
    model::{HasModel, Model, Place},
    testing::{click, keys, place, reads, settle, silent, stage_page},
    usage,
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

fn read(at: f64, week: f64) -> Value {
    json!({ "checkedAt": at as i64, "balance": null, "extraUsed": null, "currency": null, "windows": [
        { "id": "seven_day", "label": "Weekly", "usedPercent": week,
            "resetsAt": "2026-12-25T15:00:00.000Z" }] })
}

/// Replies of two accounts: yesterday's of Opus on Main, for $60 and 6 points of its week, and one of
/// Fable on Other the day before that, for $20 and 4 points.
fn workspace() -> Value {
    let chat = |n: usize, connection: &str, model: &str, cost: f64, [from, to]: [f64; 2]| {
        let start = now() as f64 / 1000. - (n as f64 + 1.) * 86_400.;
        let settings = json!({ "provider": "claude", "model": "opus", "connectionId": connection });
        let at = format::iso((start * 1000.) as i64);
        let run = format!("run-{n}");
        json!({ "id": format!("chat-{n}"), "title": "A chat", "createdAt": at, "updatedAt": at,
            "settings": settings, "messages": [{
                "id": format!("reply-{n}"), "role": "assistant", "status": "complete",
                "createdAt": at, "runId": run, "durationMs": 7_200_000, "blocks": [],
                "settings": settings,
                "usage": { "revision": 1, "scope": "reply", "model": model, "costUsd": cost },
                "accountUsage": { "version": 1, "revision": 2, "runId": run,
                    "before": read(start, from), "after": read(start + 7200., to) },
                "timeSpent": { "version": 1, "revision": 1, "runId": run,
                    "spent": { "thinking": 7_200_000 } },
            }] })
    };
    let owned = |n: usize, name: &str| {
        let account = json!({ "id": format!("a{n}"), "name": name, "provider": "claude",
            "purpose": "work" });
        let connection = json!({ "id": format!("c{n}"), "environmentId": "e",
            "accountId": format!("a{n}"), "profile": "existing" });
        (account, connection)
    };
    let (accounts, connections): (Vec<Value>, Vec<Value>) =
        [owned(1, "Main"), owned(2, "Other")].into_iter().unzip();
    json!({
        "version": 3,
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "e", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": accounts, "connections": connections,
        },
        "conversations": [
            chat(0, "c1", "claude-opus-5-5", 60., [10., 16.]),
            chat(1, "c2", "claude-fable-5-2", 20., [50., 54.]),
        ],
    })
}

fn now() -> i64 {
    format::parse("2026-12-22T15:00:00.000Z").unwrap()
}

/// What is read aloud of the lines of a list, the accounts' or the models'.
fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    let lines = reads(cx).into_iter().filter_map(|line| {
        let line = line.strip_prefix("Button ")?.to_owned();
        line.contains(": ").then_some(line)
    });
    lines.collect()
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        format::set_locale("en-US");
        Model::stage(workspace(), now(), cx);
        frame::go_usage("costs", cx);
    });
    stage_page(cx, usage::page)
}

#[gpui_kit::test]
fn what_is_chosen_is_what_everything_tells(cx: &mut TestAppContext) {
    let cx = open(cx);
    let has = |cx: &mut VisualTestContext, line: &str| {
        let lines = lines(cx);
        assert!(
            lines.iter().any(|own| own == line),
            "{line} is not in {lines:#?}"
        );
    };
    has(cx, "Main: $60.00, Share 75%");
    has(cx, "Fable 5.2: $20.00, Share 25%");
    assert_eq!(silent(cx), Vec::<String>::new());
    // An account chosen, everything else is about it.
    click("costs/account/claude:main", cx);
    has(cx, "Opus 5.5: $60.00, Share 100%");
    assert!(
        !lines(cx).iter().any(|line| line.starts_with("Fable")),
        "{:?}",
        lines(cx)
    );
    // To choose it instead.
    has(cx, "Other: $20.00, Share 25%");
    click("only account", cx);
    has(cx, "Fable 5.2: $20.00, Share 25%");
    click("costs/account/claude:main", cx);
    // The points of a limit in place of dollars, in all and for what they cost.
    click("costs/Weekly limits", cx);
    has(cx, "Main: 6%, Share 60%");
    click("tab/Per $100", cx);
    has(cx, "Other: 20%, Full limit $500");
    let rates = lines(cx);
    // The reader's choices are there again once the page is.
    let goes = |place: Place, cx: &mut VisualTestContext| {
        let nav = cx.update(|_, cx| cx.model().nav.clone());
        nav.update(cx, |nav, cx| nav.go(place, cx));
        settle(cx);
    };
    goes(Place::NewChat, cx);
    goes(Place::Usage, cx);
    assert_eq!(lines(cx), rates);
    click("costs/account/claude:main", cx);
    click("tab/Today", cx);
    assert!(
        lines(cx).iter().all(|line| !line.starts_with("Opus")),
        "{:?}",
        lines(cx)
    );
}

/// What is read aloud of the chart that is called `name`.
fn chart(name: &str, cx: &mut VisualTestContext) -> String {
    let lines = reads(cx);
    let own = lines.iter().find(|line| line.contains(name));
    own.unwrap_or_else(|| panic!("no {name} in {lines:#?}"))
        .clone()
}

#[gpui_kit::test]
fn the_arrow_keys_read_the_charts(cx: &mut TestAppContext) {
    let cx = open(cx);
    let (time, day, week) = (
        "Estimated cost by day",
        "Estimated cost by hour of the day",
        "Estimated cost by day of the week and hour",
    );
    assert!(chart(time, cx).starts_with("Slider"));
    // The last of them, today, then the one before it, where Main spent.
    click("costs/over-time", cx);
    keys("end", cx);
    assert!(chart(time, cx).ends_with("$0"), "{}", chart(time, cx));
    keys("left", cx);
    let said = chart(time, cx);
    assert!(said.contains("$60.00"), "{said}");
    // It says so beside the column too, until it is left.
    let beside = place("costs/said", cx).expect("what the column says");
    assert!(beside.right() <= place("costs/over-time", cx).unwrap().right());
    keys("escape", cx);
    assert!(place("costs/said", cx).is_none());

    // Both replies worked for two hours from the same time of day.
    click("costs/by-hour", cx);
    keys("home", cx);
    let hours: Vec<String> = (0..24)
        .map(|_| {
            let said = chart(day, cx);
            keys("right", cx);
            said
        })
        .collect();
    let spent = hours.iter().filter(|said| said.contains("$40.00")).count();
    assert_eq!(spent, 2, "{hours:#?}");
    let made_of = hours
        .iter()
        .any(|said| said.contains("Main $30.00") && said.contains("Other $10.00"));
    assert!(made_of, "{hours:#?}");

    // The hours of the week, from the first of Monday.
    click("costs/by-week", cx);
    keys("escape", cx);
    keys("right", cx);
    let first = chart(week, cx);
    keys("right", cx);
    let second = chart(week, cx);
    keys("down", cx);
    let below = chart(week, cx);
    assert!(first.contains("Monday") && second.contains("Monday") && first != second);
    assert!(below.contains("Tuesday"), "{below}");
    assert_eq!(silent(cx), Vec::<String>::new());
}
