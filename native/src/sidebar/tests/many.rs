//! The sidebar over thousands of chats.
use super::*;
use crate::{
    sidebar::board::Board,
    testing::{click, wheel},
};
use std::time::Instant;

/// Three thousand chats over sixty folders, of which the newest forty are in Active.
fn many(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let mut chats: Vec<Value> = (0..3000)
        .map(|at| {
            let day = 21 - at / 300;
            let used = format!("2026-12-{day:02}T{:02}:{:02}", 23 - at % 24, at % 60);
            let path = format!("C:\\Projects\\folder-{}", at % 60);
            let more = json!({ "archived": at >= 40, "location": at_folder(&path) });
            let title = format!("Chat {at} about something of its own");
            chat(&format!("c{at}"), &title, &used, more)
        })
        .collect();
    chats.push(running("busy", "Busy chat", "14:50", json!({})));
    let sessions: Vec<Value> = (1..22)
        .map(|day| {
            json!({ "id": format!("s{day}"), "environmentId": "win",
                "startedAt": format!("2026-12-{day:02}T08:00:00.000Z") })
        })
        .collect();
    open(
        workspace(chats, json!({ "appSessions": sessions })),
        "c0",
        cx,
    )
}

#[gpui_kit::test]
fn only_the_lines_near_the_screen_are_drawn(cx: &mut TestAppContext) {
    let (staged, cx) = many(cx);
    click("tab-history", cx);
    assert_eq!(label("tab-history", cx), "History 2960");
    let drawn = rows(cx).len();
    assert!((10..60).contains(&drawn), "{drawn} rows are drawn");
    // A reply that streams works no group out again.
    let grouped = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| lists(cx).update(cx, |lists, cx| lists.board(cx).borrow().grouped))
    };
    let before = grouped(cx);
    for _ in 0..5 {
        staged.says(
            "busy-run",
            vec![json!({ "kind": "text", "text": "More words. " })],
        );
        settle(cx);
    }
    assert_eq!(grouped(cx), before);
}

#[gpui_kit::test]
fn the_wheel_turns_the_list_over_a_rows_buttons_too(cx: &mut TestAppContext) {
    let (_, cx) = many(cx);
    let row = format!("chat:{}", rows(cx)[2]);
    let top = |cx: &mut VisualTestContext| place(&row, cx).unwrap().top();
    let before = top(cx);
    point_at(&row, cx);
    wheel(&format!("{row}/archive"), 30., cx);
    assert_eq!(before - top(cx), px(30.));
}

/// Prints how long it takes: `cargo test … how_long_it_takes -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore = "it measures"]
fn how_long_it_takes(cx: &mut TestAppContext) {
    fn time(name: &str, times: u32, mut act: impl FnMut()) {
        let began = Instant::now();
        for _ in 0..times {
            act();
        }
        let each = began.elapsed().as_secs_f64() * 1000. / f64::from(times);
        println!("{name}: {each:.2} ms");
    }
    let (_, cx) = many(cx);
    let lists = cx.update(|_, cx| lists(cx));
    cx.update(|_, cx| {
        time("everything worked out", 50, || {
            Board::default().look(&"".into(), cx);
        });
        time("a look that finds nothing new", 200, || {
            lists.update(cx, |lists, cx| lists.board(cx));
        });
        let workspace = cx.model().workspace.clone();
        let mut at = 0;
        time("a look after a chat was used", 50, || {
            at += 1;
            let used = format!("2026-12-22T14:{at:02}:00.000Z");
            workspace.update(cx, |workspace, cx| {
                let use_it = |raw: &mut serde_json::Map<String, Value>| {
                    raw.insert("updatedAt".into(), used.into());
                };
                workspace.change_chat("c5", use_it, cx);
            });
            lists.update(cx, |lists, cx| lists.board(cx));
        });
    });
    let mut looked = std::time::Duration::ZERO;
    for _ in 0..20 {
        settle(cx);
        cx.update(|_, cx| {
            let began = Instant::now();
            super::super::look_again(cx);
            looked += began.elapsed();
        });
    }
    let each = looked.as_secs_f64() * 1000. / 20.;
    println!("what waits, finished and alerts: {each:.2} ms");
    for tab in ["tab-active", "tab-history"] {
        click(tab, cx);
        time(&format!("a frame of the whole window, {tab}"), 50, || {
            cx.update(|window, cx| {
                lists.update(cx, |_, cx| cx.notify());
                window.refresh();
                window.draw(cx).clear(cx);
            });
        });
    }
}
