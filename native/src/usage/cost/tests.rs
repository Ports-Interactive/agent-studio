//! What the report's charts and choices do under the pointer and the keyboard.
use super::{
    chart::columns,
    colors::Tint,
    rows::{Measure, Series},
    view::{Chart, Column, Says},
};
use crate::{
    format,
    model::{HasModel, Model, Place},
    testing::{click, keys, place, reads, settle, stage},
    usage,
};
use gpui_kit::{
    IntoElement, Modifiers, MouseButton, ParentElement, Styled, TestAppContext, VisualTestContext,
    div, point, px, size,
};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

fn chart(totals: &[f64]) -> Chart {
    let columns = totals.iter().enumerate().map(|(at, total)| Column {
        mark: format!("{at}").into(),
        title: format!("Day {at}").into(),
        total: Some(*total),
        ..Column::default()
    });
    Chart {
        label: "Cost by day".into(),
        columns: columns.collect(),
        series: vec![Series {
            key: Some("one".into()),
            name: "Cost".into(),
            color: Tint::ONE,
        }],
        says: Says::Amount(Measure::Cost),
        height: 190.,
        labelled: true,
        from_start: false,
        middle: None,
    }
}

/// Which of seven columns the tip lies beside, each a hundred wide after an axis of fifty.
fn told(cx: &mut VisualTestContext) -> Option<usize> {
    let tip = place("tip", cx)?;
    let left = f32::from(tip.left()) - 50.;
    // After the column's middle while it has room, else before it.
    let after = (left - 24. - 50.) / 100.;
    let before = (left + f32::from(tip.size.width) + 24. - 50.) / 100.;
    let near = |at: f32| (at - at.round()).abs() < 0.02;
    [after, before]
        .into_iter()
        .find(|at| near(*at))
        .map(|at| at.round() as usize)
}

#[gpui_kit::test]
fn the_pointer_and_the_keys_pick_a_column(cx: &mut TestAppContext) {
    let chart = Rc::new(chart(&[3., 1., 4., 1., 5., 9., 2.]));
    let (_, cx) = stage(cx, move |_, _| {
        let chart = columns("chart", chart.clone(), [px(50.), px(0.)], px(700.));
        div().w(px(750.)).child(chart).into_any_element()
    });
    assert_eq!(told(cx), None);
    let over = |x: f32| point(px(x), px(100.));
    cx.simulate_mouse_move(over(270.), None, Modifiers::default());
    settle(cx);
    assert_eq!(told(cx), Some(2));
    cx.simulate_mouse_move(over(20.), None, Modifiers::default());
    settle(cx);
    assert_eq!(told(cx), Some(0), "the nearest one beside the axis");
    cx.simulate_mouse_move(over(820.), None, Modifiers::default());
    settle(cx);
    assert_eq!(told(cx), None, "away from it");

    // A press takes the keyboard, whose arrows go on from what it picked.
    cx.simulate_mouse_move(over(370.), None, Modifiers::default());
    cx.simulate_mouse_down(over(370.), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(over(370.), MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(told(cx), Some(3));
    keys("left", cx);
    assert_eq!(told(cx), Some(2));
    keys("left", cx);
    assert_eq!(told(cx), Some(1));
    keys("end", cx);
    assert_eq!(told(cx), Some(6));
    keys("home right", cx);
    assert_eq!(told(cx), Some(1));
    keys("escape", cx);
    assert_eq!(told(cx), None);
}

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

#[gpui_kit::test]
fn what_is_chosen_is_what_everything_tells(cx: &mut TestAppContext) {
    cx.update(|cx| {
        format::set_locale("en-US");
        Model::stage(workspace(), now(), cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Usage, cx));
    });
    let mut page = None;
    let shows = Rc::new(Cell::new(true));
    let shown = shows.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        if !shown.get() {
            page = None;
            return div().into_any_element();
        }
        let page = page.get_or_insert_with(|| usage::cost_report(window, cx));
        div().size_full().child(page.clone()).into_any_element()
    });
    cx.simulate_resize(size(px(1100.), px(1600.)));
    settle(cx);
    let week = lines(cx);
    assert!(week.contains(&"Main: $60.00, share 75%".into()), "{week:?}");
    assert!(
        week.contains(&"Fable 5.2: $20.00, share 25%".into()),
        "{week:?}"
    );
    // An account chosen, everything else is about it.
    click("account/claude:main", cx);
    let main = lines(cx);
    assert!(
        main.contains(&"Opus 5.5: $60.00, share 100%".into()),
        "{main:?}"
    );
    assert!(
        !main.iter().any(|line| line.starts_with("Fable")),
        "{main:?}"
    );
    assert!(
        main.contains(&"Other: $20.00, share 25%".into()),
        "to choose it instead: {main:?}"
    );
    // The points of a limit in place of dollars, in all and for what they cost.
    click("tile/Weekly limit", cx);
    assert!(
        lines(cx).contains(&"Main: 6%, share 60%".into()),
        "{:?}",
        lines(cx)
    );
    click("Amounts/Per $100", cx);
    let rates = lines(cx);
    assert!(
        rates.contains(&"Other: 20%, full limit $500".into()),
        "{rates:?}"
    );
    // The reader's choices are there again once the report is.
    shows.set(false);
    settle(cx);
    shows.set(true);
    settle(cx);
    assert_eq!(lines(cx), rates);
    click("account/claude:main", cx);
    click("Period/Today", cx);
    assert!(
        lines(cx).iter().all(|line| !line.starts_with("Opus")),
        "{:?}",
        lines(cx)
    );
}
