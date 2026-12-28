//! The work of a reply that ended, folded under Work history, and what its calls returned: read from the
//! computer that ran them as a call opens, once.
use super::*;
use crate::text::links;
use gpui_kit::{ClipboardItem, Modifiers, MouseButton, Pixels, Point, point};
use std::cell::Cell;

/// What a computer answers of a call it ran.
fn output(stdout: &str) -> Value {
    json!({ "truncated": false, "images": [], "imagesOmitted": 0,
        "stdout": { "text": stdout, "bytes": stdout.len(), "complete": true },
        "stderr": { "text": "", "bytes": 0, "complete": true } })
}

/// A command that ended, whose output its computer keeps.
fn ran(id: &str, revision: u64) -> Value {
    let kept = json!({ "status": "complete", "revision": revision,
        "output": { "lines": 2, "bytes": 30, "exitCode": 0 } });
    command(id, "git fetch", kept)
}

fn ended(cx: &mut TestAppContext) -> Shown<'_> {
    let blocks = vec![
        json!({ "type": "activity", "text": "I will read the source.",
            "progress": { "id": "plan", "revision": 1 } }),
        block(read("one", "C:\\studio\\app.ts", done(1))),
        block(ran("git", 1)),
        answer("The source is fine."),
    ];
    open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx)
}

#[gpui_kit::test]
fn work_history_opens_and_is_found_as_it_was_left(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    shown
        .app
        .answers("read_tool_output", |_| Ok(output("clean")));
    assert_eq!(shown.entries(), ["history"]);
    shown.is_read("The source is fine.");
    assert!(!shown.reads("I will read the source."));
    shown.click(&part("history"));
    let all = [
        "history",
        "progress:plan",
        "call:one",
        "call:git",
        "collapse",
    ];
    assert_eq!(shown.entries(), all);
    shown.go("other");
    shown.go(CHAT);
    assert_eq!(shown.entries(), all);
    // Closed from its end, its heading has the keyboard.
    shown.click(&part("collapse"));
    assert_eq!(shown.entries(), ["history"]);
    testing::keys("enter", shown.cx);
    assert_eq!(shown.entries(), all);
}

#[gpui_kit::test]
fn an_answer_alone_has_no_history(cx: &mut TestAppContext) {
    let blocks = vec![answer("Forty-two.")];
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    assert!(shown.entries().is_empty());
    shown.is_read("Forty-two.");
}

/// Of one line that is longer than its box Copy lies over the end of the bar. A press there is Copy's alone, and one
/// on the rest of the bar moves the line and copies nothing.
#[gpui_kit::test]
fn a_press_on_a_bar_beneath_copy_is_of_one_of_them(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    let long = output(&"It goes on for a while. ".repeat(20));
    shown
        .app
        .answers("read_tool_output", move |_| Ok(long.clone()));
    shown.click(&part("history"));
    shown.click(&part("tool:git"));
    let bar = |shown: &mut Shown| {
        let name = format!("thumb/across/{}", part("in/git/output"));
        place(&name, shown.cx).expect("the line is longer than its box")
    };
    let copied = |shown: &mut Shown| {
        let item = shown.cx.read_from_clipboard();
        item.and_then(|item| item.text()).unwrap_or_default()
    };
    let drags = |from: Point<Pixels>, by: f32, shown: &mut Shown| {
        let (to, none) = (from + point(px(by), px(0.)), Modifiers::default());
        shown.cx.simulate_mouse_move(from, None, none);
        settle(shown.cx);
        shown.cx.simulate_mouse_down(from, MouseButton::Left, none);
        shown.cx.simulate_mouse_move(to, MouseButton::Left, none);
        shown.cx.simulate_mouse_up(to, MouseButton::Left, none);
        settle(shown.cx);
    };
    let before = ClipboardItem::new_string("before".into());
    shown.cx.write_to_clipboard(before);
    let begins = bar(&mut shown);
    drags(begins.center(), 2000., &mut shown);
    let ends = bar(&mut shown);
    assert!(ends.left() > begins.left() + px(100.));
    // Beside Copy, and then beneath it.
    let along = |left: f32| point(ends.right() - px(left), ends.center().y);
    drags(along(50.), -12., &mut shown);
    assert_eq!(bar(&mut shown).left(), ends.left() - px(12.));
    assert_eq!(copied(&mut shown), "before");
    drags(along(50.), 40., &mut shown);
    assert_eq!(bar(&mut shown), ends);
    drags(along(20.), -6., &mut shown);
    assert_eq!(bar(&mut shown), ends);
    assert!(copied(&mut shown).starts_with("It goes on"));
}

#[gpui_kit::test]
fn a_result_that_cannot_be_read_says_why_and_is_asked_for_again(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    let gone = "This result was not kept on the computer that ran it.";
    shown
        .app
        .answers("read_tool_output", move |_| Err(gone.into()));
    shown.click(&part("history"));
    shown.click(&part("tool:git"));
    assert!(shown.reads(gone), "{:#?}", shown.lines());
    shown
        .app
        .answers("read_tool_output", |_| Ok(output("found")));
    shown.click(&part("in/git/retry"));
    shown.is_read("found");
    assert!(!shown.reads(gone));
}

#[gpui_kit::test]
fn a_page_that_cannot_be_opened_is_told(cx: &mut TestAppContext) {
    let opens = Rc::new(Cell::new(false));
    let search = json!({ "category": "search", "name": "Search the web", "status": "complete",
        "query": "tide tables", "sources": [{ "title": "Tides", "url": "https://tide.example/a" }] });
    let blocks = vec![block(call("web", search)), answer("Found.")];
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    let can = opens.clone();
    shown.cx.update(|_, cx| {
        cx.set_global(links::Opener(Rc::new(move |_| {
            can.get().then_some(()).ok_or("No browser.".to_owned())
        })));
    });
    shown.click(&part("history"));
    shown.is_read("Tides");
    let toast = |shown: &mut Shown| {
        shown
            .cx
            .update(|_, cx| crate::kit::over(cx).read(cx).toast().is_some())
    };
    let page = |shown: &mut Shown| {
        let places = testing::places("", shown.cx);
        let mut names = places.into_iter().map(|(name, _)| name);
        names
            .find(|name| name.contains("page"))
            .expect("the page it found")
    };
    let name = page(&mut shown);
    shown.click(&name);
    assert!(toast(&mut shown), "nothing could open it");
    opens.set(true);
    shown.passes(30);
    shown.click(&name);
    assert!(!toast(&mut shown));
}

/// It goes by the same rows, and opens as a reply's does.
#[gpui_kit::test]
fn a_sub_agents_work_reads_as_a_replys(cx: &mut TestAppContext) {
    let agents = json!({ "category": "agent", "name": "Sub-agents", "status": "complete", "agents": [
        { "id": "reader", "name": "Read the docs", "status": "complete", "result": "All is well.",
            "messages": [{ "id": "m1", "text": "I will read them.", "complete": true, "after": 0 }] },
    ] });
    let child = |more| with(json!({ "parentId": "reader", "status": "complete" }), more);
    let blocks = vec![
        block(call("agents", agents)),
        block(read("one", "C:\\studio\\one.md", child(json!({})))),
        block(read("two", "C:\\studio\\two.md", child(json!({})))),
        answer("Done."),
    ];
    let shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    let of = shown.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let chat = workspace.update(cx, |workspace, cx| workspace.hold(CHAT, cx));
        crate::chat::Of {
            chat: chat.expect("the chat is there"),
            chat_id: CHAT.into(),
            message: REPLY.into(),
            last: true,
            read_only: false,
        }
    });
    let agent = gpui_kit::SharedString::from("reader");
    let (_, cx) = stage(&mut shown.cx.cx, move |window, cx| {
        let pieces = crate::chat::agent_work(&of, &agent, cx);
        let pieces = pieces.iter().map(|piece| (piece.draw)(window, cx));
        let pieces: Vec<_> = pieces.collect();
        let page = crate::kit::page(cx);
        page.put(div().flex().flex_col().children(pieces))
            .into_any_element()
    });
    settle(cx);
    let read = testing::reads(cx);
    assert!(
        read.iter().any(|line| line.contains("I will read them.")),
        "{read:#?}"
    );
    assert!(
        read.iter().any(|line| line.contains("Read 2 files")),
        "{read:#?}"
    );
    click("reply/work/agent/reader/looks:one", cx);
    assert!(place("reply/work/agent/reader/tool:two", cx).is_some());
}
