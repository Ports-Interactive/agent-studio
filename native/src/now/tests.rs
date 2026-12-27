//! What a user sees and does on Now, in the whole window over an app a test plays.
use super::*;
use crate::{
    format, look,
    model::{Model, staged::Staged},
    shell::Shell,
    testing::{choose, click, dead, place, reads, settle, silent, stage},
};
use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};

const NOW: &str = "2026-12-22T15:00:00.000Z";

fn with(value: &mut Value, more: Value) {
    let more = more.as_object().cloned().unwrap_or_default();
    value.as_object_mut().unwrap().extend(more);
}

/// A chat of the project studio whose last reply began at `at` on the day the tests take place, with
/// `reply` in place of what that has.
fn chat(id: &str, title: &str, at: &str, reply: Value) -> Value {
    let at = format!("2026-12-22T{at}:00.000Z");
    let settings = json!({ "provider": "claude", "model": "opus", "connectionId": "mine" });
    let mut said = json!({
        "id": format!("{id}-said"), "role": "assistant", "status": "complete",
        "runId": format!("{id}-run"), "createdAt": at, "durationMs": 1000, "settings": settings,
        "blocks": [{ "type": "markdown", "text": "The first line.\n\nIt is done." }],
    });
    with(&mut said, reply);
    json!({
        "id": id, "title": title, "titleStatus": "generated", "createdAt": at, "updatedAt": at,
        "settings": settings,
        "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\Projects\\studio" },
        "messages": [
            { "id": format!("{id}-asked"), "role": "user", "status": "complete", "createdAt": at,
                "blocks": [{ "type": "markdown", "text": title }] },
            said,
        ],
    })
}

fn runs(more: Value) -> Value {
    let mut reply = json!({ "status": "running", "blocks": [], "durationMs": null });
    with(&mut reply, more);
    reply
}

/// What a reply asks: a question with two answers.
fn question() -> Value {
    let options = json!([{ "label": "Disk", "description": "" }, { "label": "Memory" }]);
    json!([{ "id": "ask", "revision": 1, "status": "pending", "questions": [
        { "id": "where", "header": "Where", "question": "Where does it keep them?",
            "options": options }] }])
}

/// The window over these chats, showing Now, whose app runs the replies that run.
fn open(
    chats: Vec<Value>,
    more: Value,
    cx: &mut TestAppContext,
) -> (Staged, &mut VisualTestContext) {
    format::set_locale("en-US");
    let live = chats
        .iter()
        .filter(|chat| chat["messages"][1]["status"] == "running");
    let live = live.map(|chat| {
        json!({ "runId": chat["messages"][1]["runId"], "conversationId": chat["id"], "job": false,
            "ended": false, "seq": 0 })
    });
    let live: Vec<Value> = live.collect();
    let connection = |id: &str, account: &str| json!({ "id": id, "environmentId": "win", "accountId": account, "profile": "isolated" });
    let ready = json!({ "id": "claude", "installed": true, "auth": "ready" });
    let mut workspace = json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [
                { "id": "me", "name": "Personal", "provider": "claude", "purpose": "personal" },
                { "id": "it", "name": "Work", "provider": "claude", "purpose": "work" },
            ],
            "connections": [connection("mine", "me"), connection("its", "it")],
        },
        "accounts": { "statuses": { "mine": ready, "its": ready } },
        "answers": { "live_runs": live, "resource_usage": null },
        "conversations": chats,
    });
    with(&mut workspace, more);
    let staged = cx.update(|cx| {
        look::init(&Default::default(), None, cx);
        let staged = Model::stage(workspace, format::parse(NOW).unwrap(), cx);
        for name in [
            "answer_question",
            "desktop_notification",
            "release_conversation",
        ] {
            staged.answers(name, |_| Ok(Value::Null));
        }
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
        staged
    });
    let mut shell = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        shell.clone().into_any_element()
    });
    cx.simulate_resize(size(px(1400.), px(1200.)));
    settle(cx);
    (staged, cx)
}

/// The chats of the column `name`, as they stand in it.
fn column(name: &str, cx: &mut VisualTestContext) -> Vec<String> {
    let column = place(&format!("now/{name}"), cx).expect("its column is there");
    let mut tiles = crate::testing::places("now/tile/", cx);
    tiles.retain(|(_, at)| column.contains(&at.center()));
    tiles.sort_by(|(_, one), (_, other)| one.top().partial_cmp(&other.top()).unwrap());
    tiles
        .into_iter()
        .map(|(name, _)| name.trim_start_matches("now/tile/").to_owned())
        .collect()
}

fn shown(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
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
fn each_chat_stands_where_what_it_does_has_it(cx: &mut TestAppContext) {
    let limited = json!({ "status": "error", "error": "You've hit your limit",
        "usageLimit": { "revision": 1, "text": "You've hit your limit" },
        "autoContinue": { "at": "2026-12-22T18:30:00.000Z", "changedAt": "2026-12-22T14:00:00.000Z" } });
    let plan = json!({ "revision": 1, "steps": [
        { "id": "1", "title": "Read", "status": "complete" },
        { "id": "2", "title": "Write", "status": "running" }] });
    let chats = vec![
        chat(
            "asks",
            "Which store",
            "14:50",
            runs(json!({ "questions": question() })),
        ),
        chat(
            "works",
            "Move the store",
            "14:55",
            runs(json!({ "plan": plan })),
        ),
        chat("ends", "Name the store", "14:58", runs(json!({}))),
        chat("fails", "Test the store", "14:57", runs(json!({}))),
        chat("waits", "Empty the store", "14:00", limited),
        chat("rests", "An old one", "09:00", json!({})),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    assert_eq!(column("needs", cx), ["asks"]);
    assert_eq!(column("done", cx), [""; 0], "what ended before is no news");
    staged.ends("ends-run", "complete");
    staged.ends("fails-run", "error");
    settle(cx);
    let mut needs = column("needs", cx);
    needs.sort();
    assert_eq!(needs, ["asks", "fails"]);
    assert_eq!(column("work", cx), ["works"]);
    assert_eq!(column("wait", cx), ["waits"]);
    assert_eq!(column("done", cx), ["ends"]);
    for text in [
        "Needs you",
        "Move the store",
        "studio",
        "Usage limit, back",
        "Its answer is ready.",
    ] {
        is_read(text, cx);
    }
    // Its plan leads to where that shows.
    assert!(place("now/plan/works", cx).is_some());
    assert_eq!(silent(cx), Vec::<String>::new());
    assert_eq!(dead(cx), Vec::<String>::new());

    // As a list they stand one under another, in the same order.
    cx.update(|_, cx| look::set("now.kind", "list", cx));
    settle(cx);
    let top = |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap();
    let (needs, works) = (top("now/needs", cx), top("now/work", cx));
    assert!(works.top() >= needs.bottom() && works.left() == needs.left());
}

#[gpui_kit::test]
fn a_question_is_answered_in_place(cx: &mut TestAppContext) {
    let chats = vec![chat(
        "asks",
        "Which store",
        "14:50",
        runs(json!({ "questions": question() })),
    )];
    let (staged, cx) = open(chats, json!({}), cx);
    is_read("Where does it keep them?", cx);
    let options = crate::testing::places("question/", cx);
    let first = options.iter().find(|(name, _)| name.ends_with("/option-0"));
    let first = first
        .unwrap_or_else(|| panic!("no answer in {options:#?}"))
        .0
        .clone();
    click(&first, cx);
    let send = first.replace("/option-0", "/send");
    if place(&send, cx).is_some() {
        click(&send, cx);
    }
    let answered = staged.asked("answer_question");
    assert_eq!(answered.len(), 1, "{answered:?}");
    assert!(answered[0].to_string().contains("Disk"), "{answered:?}");
    assert_eq!(shown(cx), Place::Now, "it is answered here");
    click("now/open/asks", cx);
    assert_eq!(shown(cx), Place::Chat("asks".into()));
}

/// What a chat does is told as its agent goes on from one thing to the next, and not with every word.
#[gpui_kit::test]
fn a_chat_that_works_tells_what_it_does(cx: &mut TestAppContext) {
    let chats = vec![chat("works", "Move the store", "14:55", runs(json!({})))];
    let (staged, cx) = open(chats, json!({}), cx);
    is_read("Thinking", cx);
    let runs = json!({ "id": "call", "revision": 1, "category": "tool", "name": "Bash",
        "status": "running", "operation": "command", "commandRun": true, "command": "npm test",
        "facts": [], "sources": [], "agents": [] });
    staged.says("works-run", vec![json!({ "kind": "tool", "tool": runs })]);
    settle(cx);
    is_read("npm test", cx);
    let writes =
        |text: &str| staged.says("works-run", vec![json!({ "kind": "text", "text": text })]);
    writes("It keeps");
    settle(cx);
    is_read("Writing", cx);
    crate::ui::drawn();
    writes(" them.");
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let drew = crate::ui::drawn();
    assert_eq!(drew.get("now/board"), None, "{drew:?}");
}

/// A plan is approved here, and what should change of it is written in its chat.
#[gpui_kit::test]
fn a_plan_is_approved_in_place_or_changed_in_its_chat(cx: &mut TestAppContext) {
    let plan = |id: &str| {
        json!([{ "id": id, "revision": 1, "status": "pending",
            "planApproval": { "action": "exit", "text": "# Keep them apart\n1. Read\n2. Write" },
            "questions": [{ "id": "approval", "header": "Plan mode", "question": "Approve?",
                "multiSelect": false, "options": [{ "label": "Approve", "description": "" },
                    { "label": "Decline", "description": "" }] }] }])
    };
    let chats = vec![
        chat(
            "one",
            "Move the store",
            "14:55",
            runs(json!({ "questions": plan("first") })),
        ),
        chat(
            "two",
            "Name the store",
            "14:58",
            runs(json!({ "questions": plan("second") })),
        ),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    is_read("Keep them apart", cx);
    let named = |end: &str, cx: &mut VisualTestContext| {
        let names = crate::testing::places("", cx)
            .into_iter()
            .map(|(name, _)| name);
        let mut names = names.filter(|name| name.ends_with(end));
        names.next().unwrap_or_else(|| panic!("there is no {end}"))
    };
    let approve = named("first/approve", cx);
    click(&approve, cx);
    assert_eq!(staged.asked("answer_question").len(), 1);
    assert_eq!(shown(cx), Place::Now);
    let change = named("second/change", cx);
    click(&change, cx);
    assert_eq!(shown(cx), Place::Chat("two".into()));
}

#[gpui_kit::test]
fn one_that_failed_is_tried_again_and_one_that_finished_is_put_away(cx: &mut TestAppContext) {
    let chats = vec![
        chat("fails", "Test the store", "14:57", runs(json!({}))),
        chat("ends", "Name the store", "14:58", runs(json!({}))),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    staged.ends("fails-run", "error");
    staged.ends("ends-run", "complete");
    settle(cx);
    click("now/again/fails", cx);
    assert_eq!(
        staged.asked("send_message")[0]["ask"]["conversationId"],
        "fails"
    );
    assert_eq!(shown(cx), Place::Now);
    click("now/away/ends", cx);
    assert_eq!(staged.chat("ends").unwrap()["archived"], true);
    assert_eq!(column("done", cx), [""; 0]);
}

#[gpui_kit::test]
fn a_chat_at_its_limit_goes_on_with_another_account(cx: &mut TestAppContext) {
    let limited = json!({ "status": "error", "error": "You've hit your limit",
        "usageLimit": { "revision": 1, "text": "You've hit your limit" },
        "autoContinue": { "at": "2026-12-22T18:30:00.000Z", "changedAt": "2026-12-22T14:00:00.000Z" },
        "plan": { "revision": 1, "steps": [
            { "id": "a", "title": "Read", "status": "complete" },
            { "id": "b", "title": "Empty", "status": "running" },
        ] } });
    let chats = vec![chat("waits", "Empty the store", "14:00", limited)];
    let (staged, cx) = open(chats, json!({}), cx);
    // It tells how far it came as one at work does.
    assert!(place("now/plan/waits", cx).is_some());
    choose("now/account/waits", "Work", cx);
    let sent = staged.asked("send_message");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["ask"]["message"]["sentBy"], "limit");
    assert_eq!(
        staged.chat("waits").unwrap()["settings"]["connectionId"],
        "its"
    );
}

#[gpui_kit::test]
fn what_happened_is_told_until_the_app_ends(cx: &mut TestAppContext) {
    let chats = vec![
        chat("first", "Move the store", "14:55", runs(json!({}))),
        chat("second", "Name the store", "14:58", runs(json!({}))),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    let told = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let feed = feed(cx);
            let news = feed.read(cx).news().iter();
            news.map(|own| own.says.to_string()).collect::<Vec<_>>()
        })
    };
    assert_eq!(told(cx), [""; 0], "nothing happened yet");
    staged.ends("first-run", "error");
    settle(cx);
    let questions = question().as_array().unwrap().clone();
    let asked = json!({ "kind": "question", "question": questions[0] });
    staged.says("second-run", vec![asked.clone()]);
    settle(cx);
    // The same question, told again, is no more news.
    staged.says("second-run", vec![asked]);
    settle(cx);
    assert_eq!(told(cx), ["asks you", "failed"]);
    let message = json!({ "id": 7, "from": "first", "to": "second", "sentAt": 0 });
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell(
            "studio-pc",
            &json!({ "revision": 2, "messages": [message] }),
            cx,
        );
    });
    settle(cx);
    assert_eq!(told(cx)[0], "wrote to “Name the store”");
    is_read("What happened", cx);
    click("now/news/2", cx);
    assert_eq!(shown(cx), Place::Chat("first".into()));
}

#[gpui_kit::test]
fn the_computer_is_turned_off_once_all_finish_where_that_is_asked(cx: &mut TestAppContext) {
    let chats = vec![chat("works", "Move the store", "14:55", runs(json!({})))];
    let (staged, cx) = open(chats, json!({}), cx);
    for call in ["set_shutdown_watch", "shutdown_watch"] {
        staged.answers(call, |_| Ok(json!({ "running": [] })));
    }
    let on = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let shutdown = sidebar::shutdown(cx);
            shutdown.read(cx).is_on()
        })
    };
    click("shut-down", cx);
    assert!(on(cx));
    click("shut-down", cx);
    assert!(!on(cx));
    // The field that finds everything does the same.
    for turned in [true, false] {
        crate::testing::keys("ctrl-k", cx);
        cx.simulate_input("shut down");
        settle(cx);
        crate::testing::keys("enter", cx);
        assert_eq!(on(cx), turned);
    }
}

#[gpui_kit::test]
fn a_run_stands_among_what_works_until_it_is_stopped(cx: &mut TestAppContext) {
    let chats = vec![chat("rests", "An old one", "09:00", json!({}))];
    let (staged, cx) = open(chats, json!({}), cx);
    let run = |id: &str, status: &str, more: Value| {
        let mut run = json!({ "id": id, "kind": "run", "revision": 1, "updatedAt": NOW,
            "title": format!("Run {id}"), "mode": "dynamic", "status": status,
            "createdAt": "2026-12-22T14:30:00.000Z" });
        with(&mut run, more);
        run
    };
    let docs = json!({ "revision": 1, "now": 0, "removed": [], "leases": {}, "store": "local",
        "docs": [
            run("asks", "running", json!({ "questions": 1, "detail": "Which one?" })),
            run("works", "running", json!({ "detail": "Checks the letters" })),
            run("held", "paused", json!({})),
            run("over", "completed", json!({})),
        ] });
    staged.answers("workflow_store", move |_| Ok(docs.clone()));
    cx.update(|_, cx| {
        let told = json!({ "mode": "local", "revision": 1 });
        cx.model()
            .client
            .clone()
            .tell("studio-workflows", &told, cx);
    });
    settle(cx);
    assert_eq!(column("needs", cx), ["asks"]);
    assert_eq!(column("work", cx), ["works"]);
    assert_eq!(column("wait", cx), ["held"]);
    assert_eq!(column("done", cx), [""; 0], "what came of it is told below");
    is_read("Checks the letters", cx);
    is_read("Paused", cx);
    assert!(place("now/resume/held", cx).is_some() && place("now/stop/held", cx).is_some());
    assert_eq!(silent(cx), Vec::<String>::new());
    assert_eq!(dead(cx), Vec::<String>::new());
    // It is asked about before it is stopped, with the replies it runs.
    click("now/stop/works", cx);
    is_read("Stop this run?", cx);
    click("ends/no", cx);
    click("now/open/works", cx);
    assert_eq!(shown(cx), Place::Workflow("works".into()));
}

/// The two at the top lead to where they are told in full, and go where Customize takes them away.
#[gpui_kit::test]
fn the_computer_and_the_accounts_show_at_a_glance(cx: &mut TestAppContext) {
    let gigabyte = f64::from(1 << 30);
    let usage = json!({ "at": 0, "cores": 8, "cpu": { "total": 30, "studio": 10 },
        "memory": { "total": 64. * gigabyte, "used": 32. * gigabyte, "studio": gigabyte } });
    let more = json!({ "answers": { "resource_usage": usage, "live_runs": [] } });
    let (_, cx) = open(
        vec![chat("rests", "An old one", "09:00", json!({}))],
        more,
        cx,
    );
    is_read("CPU", cx);
    // Its graphics cannot be read here, and are left out.
    assert!(!reads(cx).iter().any(|line| line.contains("Graphics")));
    click("now/computer", cx);
    assert_eq!(shown(cx), Place::Usage);
    let page = cx.update(|_, cx| cx.model().frame.read(cx).usage.to_string());
    assert_eq!(page, "computer");
}
