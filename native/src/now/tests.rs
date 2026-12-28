//! What a user sees and does on Now, in the whole window over an app a test plays.
use super::*;
use crate::{
    format, look,
    model::{Model, staged::Staged},
    shell::Shell,
    testing::{choose, click, dead, focused, keys, place, reads, settle, silent, stage},
};
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use std::cell::RefCell;

const NOW: &str = "2026-12-22T15:00:00.000Z";

type Frame = Vec<(Option<Standing>, SharedString)>;

thread_local!(static FILM: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) });

/// Notes where the board has each chat every time it is drawn: what stands somewhere for a frame alone is gone by
/// when a test has settled.
pub(super) fn films(all: &[(Option<Standing>, SharedString, sidebar::Light)]) {
    let frame: Frame = all.iter().map(|own| (own.0, own.1.clone())).collect();
    let mut ids: Vec<&SharedString> = frame.iter().map(|own| &own.1).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), frame.len(), "one stands there twice: {frame:?}");
    FILM.with_borrow_mut(|film| film.push(frame));
}

/// Where the chat `id` stood in turn since this was asked last, by the name of its column: `gone` is for a frame that
/// had it nowhere.
fn went(id: &str) -> Vec<&'static str> {
    let stood = |frame: Frame| match frame.into_iter().find(|own| own.1 == id) {
        Some((Some(what), _)) => column_of(what).0,
        Some((None, _)) => "read",
        None => "gone",
    };
    let mut stood: Vec<_> = FILM.take().into_iter().map(stood).collect();
    stood.dedup();
    stood
}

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
    let last = |chat: &Value| {
        chat["messages"]
            .as_array()
            .unwrap()
            .last()
            .cloned()
            .unwrap()
    };
    let live = chats
        .iter()
        .filter(|chat| last(chat)["status"] == "running");
    let live = live.map(|chat| {
        json!({ "runId": last(chat)["runId"], "conversationId": chat["id"], "job": false,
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

fn go(to: Place, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(to, cx));
    });
    settle(cx);
}

/// The reader opens the chat `id` from here, and comes back.
fn looks_into(id: &str, cx: &mut VisualTestContext) {
    click(&format!("now/open/{id}"), cx);
    assert_eq!(shown(cx), Place::Chat(id.to_owned().into()));
    go(Place::Now, cx);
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

/// A chat that was read is not done with: it stays, beneath what is new, until it is put away.
#[gpui_kit::test]
fn a_chat_that_was_read_stays_until_it_is_put_away(cx: &mut TestAppContext) {
    let chats = vec![
        chat("ends", "Name the store", "14:58", runs(json!({}))),
        chat("fails", "Test the store", "14:57", runs(json!({}))),
        chat("stops", "Empty the store", "14:56", runs(json!({}))),
        chat("rests", "An old one", "09:00", json!({})),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    assert_eq!(
        column("read", cx),
        ["rests"],
        "what ended before is no news"
    );
    staged.ends("ends-run", "complete");
    staged.ends("fails-run", "error");
    staged.ends("stops-run", "cancelled");
    settle(cx);
    assert_eq!(column("done", cx), ["ends", "stops"]);
    assert_eq!(column("read", cx), ["rests"]);
    // Whatever became of them, they stand as the list has them.
    for id in ["stops", "ends", "fails"] {
        looks_into(id, cx);
    }
    assert_eq!(column("needs", cx), [""; 0]);
    assert_eq!(column("done", cx), [""; 0]);
    assert_eq!(column("read", cx), ["ends", "fails", "stops", "rests"]);
    is_read("Move Name the store to history", cx);
    // They are no news still: the line that leads here counts none, and the app's icon has them as read.
    is_read("Now, 0 need you, 0 working, 0 waiting, 0 finished", cx);
    let waiting = cx.update(|_, cx| *sidebar::waiting_chats(cx).read(cx));
    assert_eq!((waiting.unread, waiting.read), (0, 4));
    assert_eq!(silent(cx), Vec::<String>::new());
    assert_eq!(dead(cx), Vec::<String>::new());

    // Under what is new, as columns and as a list.
    let below = |cx: &mut VisualTestContext| {
        let [new, read] = ["now/done", "now/read"].map(|name| place(name, cx).unwrap());
        assert!(read.top() >= new.bottom() && read.left() == new.left());
        assert_eq!(read.right(), new.right());
    };
    below(cx);
    cx.update(|_, cx| look::set("now.kind", "list", cx));
    settle(cx);
    below(cx);

    // One that goes on works again, and is news again as it ends.
    cx.update(|_, cx| crate::composer::say(&"rests".into(), "Go on", cx));
    settle(cx);
    assert_eq!(column("work", cx), ["rests"]);
    let run = staged.asked("send_message")[0]["ask"]["runId"].clone();
    staged.ends(run.as_str().unwrap(), "complete");
    settle(cx);
    assert_eq!(column("done", cx), ["rests"]);
    assert_eq!(column("read", cx), ["ends", "fails", "stops"]);
}

/// The page stays as a chat is put away and as that is taken back, also with the one that was read last, whose room
/// it took: it leads back to that as before.
#[gpui_kit::test]
fn a_chat_goes_and_comes_back_while_the_page_stays(cx: &mut TestAppContext) {
    let old = |id: &str, at: &str| chat(id, id, at, json!({}));
    let chats = vec![old("a", "12:00"), old("b", "11:00"), old("c", "10:00")];
    let (staged, cx) = open(chats, json!({}), cx);
    looks_into("b", cx);
    let away = |id: &str| staged.chat(id).unwrap()["archived"] == true;
    for id in ["a", "b"] {
        click(&format!("now/away/{id}"), cx);
        assert!(away(id));
        assert_eq!(shown(cx), Place::Now);
        assert!(!column("read", cx).contains(&id.to_owned()));
        click("toast-way", cx);
        assert!(!away(id));
        assert_eq!(shown(cx), Place::Now, "it is back in the list, and no more");
        assert_eq!(column("read", cx), ["a", "b", "c"]);
    }
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close_tab(nav.tab(), cx));
    });
    settle(cx);
    assert_eq!(shown(cx), Place::Chat("b".into()));
}

/// Whoever looks into one chat after another comes back to where they were on the page.
#[gpui_kit::test]
fn the_page_is_where_it_was_left(cx: &mut TestAppContext) {
    let old = |at: usize| {
        chat(
            &format!("c{at}"),
            "An old one",
            &format!("09:{:02}", 40 - at),
            json!({}),
        )
    };
    let (_, cx) = open((0..30).map(old).collect(), json!({}), cx);
    let top = |cx: &mut VisualTestContext| place("now/tile/c15", cx).unwrap().top();
    let first = top(cx);
    crate::testing::wheel("now/tile/c8", 300., cx);
    let left = top(cx);
    assert_eq!(first - left, px(300.));
    looks_into("c15", cx);
    assert_eq!(top(cx), left);
    // What takes the place of one that goes comes up to it, and nothing else moves.
    click("now/away/c15", cx);
    assert_eq!(place("now/tile/c16", cx).unwrap().top(), left);
}

/// Whoever puts one away by the pointer has the page stay under it, though the button the keyboard goes on to lies
/// partly out of view: the name of that chat is longer. By the keyboard it comes into view.
#[gpui_kit::test]
fn the_page_stays_under_the_pointer_as_one_goes(cx: &mut TestAppContext) {
    let long = "Move everything the store keeps on the disk into the memory of the computer";
    let old = |at: usize| {
        let title = if at % 2 == 1 { long } else { "Short" };
        chat(
            &format!("c{at}"),
            title,
            &format!("09:{:02}", 40 - at),
            json!({}),
        )
    };
    let (_, cx) = open((0..30).map(old).collect(), json!({}), cx);
    // For whom what takes the keyboard comes into view whatever pressed: Windows says so of many programs.
    cx.simulate_accessibility_activation();
    let bounds = |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap();
    // The button of one with a short name lies at the lower edge of the page, to a whole pixel.
    let edge = |id: &str, cx: &mut VisualTestContext| {
        let below =
            bounds(&format!("now/away/{id}"), cx).bottom() - bounds("now-page", cx).bottom();
        crate::testing::wheel("now/tile/c2", below.as_f32().ceil(), cx);
        bounds(&format!("now/tile/{id}"), cx).top()
    };
    let top = edge("c20", cx);
    click("now/away/c20", cx);
    assert_eq!(bounds("now/tile/c21", cx).top(), top);
    assert!(bounds("now/away/c21", cx).bottom() > bounds("now-page", cx).bottom());
    keys("shift-tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("now/away/c21"));
    assert!(bounds("now/away/c21", cx).bottom() <= bounds("now-page", cx).bottom());
}

/// A chat in a worktree is told by the project the list has it under, not by the folder it works in.
#[gpui_kit::test]
fn a_chat_in_a_worktree_is_told_by_its_project(cx: &mut TestAppContext) {
    let mut apart = chat("apart", "Move the store", "12:00", json!({}));
    apart["location"]["path"] = "C:\\Trees\\move-the-store-1a2b3c".into();
    apart["worktree"] = json!({ "id": "w", "folder": "C:\\Projects\\studio", "branch": "x" });
    let (_, cx) = open(vec![apart], json!({}), cx);
    let tile = place("now/tile/apart", cx).unwrap();
    let texts = cx.update(|window, _| window.drawn_texts());
    let texts = texts
        .into_iter()
        .filter(|(_, at)| tile.contains(&at.center()));
    let texts: Vec<String> = texts.map(|(text, _)| text.to_string()).collect();
    assert_eq!(texts, ["Move the store", "studio"]);
}

/// The keyboard goes on from a chat that is put away to the one in its place, from what is new to what was read.
#[gpui_kit::test]
fn chats_that_ended_are_put_away_one_after_another(cx: &mut TestAppContext) {
    let old = |id: &str, at: &str| chat(id, id, at, json!({}));
    let chats = vec![
        chat("new", "new", "13:00", runs(json!({}))),
        old("a", "12:00"),
        old("b", "11:00"),
        old("c", "10:00"),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    staged.ends("new-run", "complete");
    settle(cx);
    // The message box of the chat it leads back to takes nothing out of sight.
    looks_into("c", cx);
    assert_eq!(column("done", cx), ["new"]);
    // By the pointer the next one's is under it, and the keyboard is there too.
    click("now/away/new", cx);
    assert_eq!(column("done", cx), [""; 0]);
    assert_eq!(column("read", cx), ["a", "b", "c"]);
    keys("shift-tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("now/away/a"));
    keys("tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("now/away/b"));
    keys("enter", cx);
    assert_eq!(column("read", cx), ["a", "c"]);
    assert_eq!(focused(cx).as_deref(), Some("now/away/c"));
    keys("enter", cx);
    assert_eq!(column("read", cx), ["a"]);
    assert_eq!(
        focused(cx).as_deref(),
        Some("now/away/a"),
        "the one before the last"
    );
    keys("enter", cx);
    assert!(place("now/read", cx).is_none(), "nothing is said of none");
    let away = |id: &str| staged.chat(id).unwrap()["archived"] == true;
    assert!(["new", "a", "b", "c"].into_iter().all(away));
    assert_eq!(shown(cx), Place::Now);
}

/// What works for a chat keeps it from being put away, and is no chat of its own here.
#[gpui_kit::test]
fn one_whose_chats_still_work_is_not_put_away(cx: &mut TestAppContext) {
    let mut review = chat("review", "Review it", "14:41", runs(json!({})));
    review["startedBy"] = json!({ "chatId": "mine" });
    let mut drawn = chat("drawn", "Draw it", "14:42", json!({}));
    drawn["startedBy"] = json!({ "chatId": "mine" });
    let chats = vec![
        chat(
            "mine",
            "Name the store",
            "14:40",
            json!({ "status": "cancelled" }),
        ),
        review,
        drawn,
        chat("other", "Another", "13:00", json!({})),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    assert_eq!(column("read", cx), ["mine", "other"]);
    assert!(place("now/away/mine", cx).is_none() && place("now/away/other", cx).is_some());
    staged.ends("review-run", "complete");
    settle(cx);
    assert!(place("now/away/mine", cx).is_some());
    click("now/away/mine", cx);
    let away = |id: &str| staged.chat(id).unwrap()["archived"] == true;
    assert!(["mine", "review", "drawn"].into_iter().all(away));
    assert_eq!(column("read", cx), ["other"]);
}

/// What came of a reply that ended is told by the next look at it, a tenth of a second later at most: its chat works
/// until then, and is in no frame among those that were read.
#[gpui_kit::test]
fn a_chat_that_ends_is_never_told_of_as_read(cx: &mut TestAppContext) {
    let plan = json!({ "revision": 1, "steps": [
        { "id": "1", "title": "Read", "status": "complete" },
        { "id": "2", "title": "Write", "status": "running" }] });
    let chats = vec![
        chat(
            "ends",
            "Name the store",
            "14:58",
            runs(json!({ "plan": plan })),
        ),
        chat("fails", "Test the store", "14:57", runs(json!({}))),
        chat("stops", "Empty the store", "14:56", runs(json!({}))),
        chat("far", "Move the store", "14:55", runs(json!({}))),
        chat("seen", "Keep the store", "14:54", runs(json!({}))),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    let looked_at = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
    };
    let ways = [
        ("ends", "complete", "done"),
        ("fails", "error", "needs"),
        ("stops", "cancelled", "done"),
    ];
    for (id, status, to) in ways {
        looked_at(cx);
        went(id);
        staged.ends(&format!("{id}-run"), status);
        cx.run_until_parked();
        assert!(column("work", cx).contains(&id.to_owned()), "{id} is due");
        let light = cx.update(|_, cx| sidebar::light_of(&id.into(), cx));
        assert_eq!(light.plan.is_some(), id == "ends", "with its steps, if any");
        settle(cx);
        assert_eq!(went(id), ["work", to], "{id}");
    }
    // One another computer ran waits for its word on whether a Monitor goes on there, for so long at most.
    cx.update(|_, cx| {
        let background = cx.model().background.clone();
        background.update(cx, |background, cx| {
            for id in ["far", "seen"] {
                background.await_word(id.into(), cx);
            }
        });
    });
    for id in ["far", "seen"] {
        staged.ends(&format!("{id}-run"), "complete");
    }
    settle(cx);
    assert_eq!(column("work", cx), ["far", "seen"]);
    // Whoever looks into one meanwhile has read it by the time that word is there.
    looks_into("seen", cx);
    went("far");
    assert_eq!(column("work", cx), ["far", "seen"]);
    cx.executor().advance_clock(Duration::from_secs(16));
    settle(cx);
    let film = FILM.with_borrow(Clone::clone);
    assert_eq!(went("far"), ["work", "done"]);
    FILM.set(film);
    assert_eq!(went("seen"), ["work", "read"]);
    // Opened, it is read from the first frame on in which it shows here again.
    click("now/open/far", cx);
    went("far");
    go(Place::Now, cx);
    assert_eq!(went("far"), ["read"]);
}

/// A card that tells of what a chat holds has it read once, however often the page is drawn: also of a run of a
/// comparison, which has no card of its own, on another computer, for which nothing else reads it. And one that failed
/// is read by the time it is tried again, though nobody opened it since.
#[gpui_kit::test]
fn a_card_has_its_chat_read_once(cx: &mut TestAppContext) {
    // More than the window keeps whole, of which the last ones are not.
    let old = |at: usize| {
        chat(
            &format!("c{at}"),
            "An old one",
            &format!("09:0{at}"),
            json!({}),
        )
    };
    let mut chats: Vec<Value> = (0..6).map(old).collect();
    let mut far = chat("b", "Compare parsers", "14:50", json!({}));
    far["settings"]["connectionId"] = "theirs".into();
    far["messages"][1]["settings"]["connectionId"] = "theirs".into();
    let failed = json!({ "status": "error", "error": "It broke." });
    chats.extend([
        chat("a", "Compare parsers", "14:50", json!({})),
        far,
        chat("fails", "Test the store", "14:57", failed),
    ]);
    let runs = ["a", "b"].map(|id| json!({ "conversationId": id, "worktree": 0, "branch": id }));
    let more = json!({
        "comparisons": [{ "id": "k", "createdAt": NOW, "at": NOW, "isolation": "worktree",
            "runs": runs }],
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "vps", "name": "Server" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "server", "computerId": "vps", "name": "Linux", "platform": "linux" },
            ],
            "accounts": [{ "id": "me", "name": "Personal", "provider": "claude",
                "purpose": "personal" }],
            "connections": [
                { "id": "mine", "environmentId": "win", "accountId": "me", "profile": "isolated" },
                { "id": "theirs", "environmentId": "server", "accountId": "me",
                    "profile": "isolated" },
            ],
        },
    });
    let (staged, cx) = open(chats, more, cx);
    // A row of two lines says what its chat does as well, and holds it for that.
    cx.update(|_, cx| look::set("row.lines", 1, cx));
    looks_into("c0", cx);
    let is_held = |id: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.model().workspace.read(cx).held(id).is_some())
    };
    assert!(!is_held("b", cx) && !is_held("fails", cx));
    let read = |id: &str| {
        let asked = staged.asked("adopt_chats");
        let whole = asked.iter().filter_map(|asked| asked["whole"].as_array());
        whole.filter(|ids| ids.contains(&json!(id))).count()
    };

    // The sync brings that the other run goes on there.
    let mut synced = staged.chat("b").unwrap();
    let again = json!({ "id": "again", "role": "assistant", "status": "running", "blocks": [],
        "runId": "again-run", "createdAt": NOW, "settings": synced["settings"] });
    synced["messages"]
        .as_array_mut()
        .unwrap()
        .push(again.clone());
    let taken = json!({ "chats": [{ "id": "b", "file": "synced", "chat": synced }] });
    staged.answers("adopt_chats", move |_| Ok(taken.clone()));
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-sync", &json!({ "chats": ["b"] }), cx);
    });
    settle(cx);
    assert_eq!(column("work", cx), ["a"]);
    settle(cx);
    assert!(is_held("b", cx));
    assert_eq!(read("b"), 1);

    staged.goes_on("adopt_chats");
    cx.update(|_, cx| {
        let watch = sidebar::pending_watch(cx);
        watch.update(cx, |watch, cx| watch.holds_unread(vec!["fails".into()], cx));
    });
    settle(cx);
    assert_eq!(column("needs", cx), ["fails"]);
    assert!(is_held("fails", cx));
    settle(cx);
    assert_eq!(read("fails"), 1);
    click("now/again/fails", cx);
    let sent = staged.asked("send_message");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["ask"]["conversationId"], "fails");

    // Its reply ended there: no card reads it any more, and none keeps it.
    let mut synced = staged.chat("b").unwrap();
    let mut ended = again;
    with(
        &mut ended,
        json!({ "status": "complete", "durationMs": 1000 }),
    );
    synced["messages"].as_array_mut().unwrap().push(ended);
    let taken = json!({ "chats": [{ "id": "b", "file": "later", "chat": synced }] });
    staged.answers("adopt_chats", move |_| Ok(taken.clone()));
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-sync", &json!({ "chats": ["b"] }), cx);
    });
    settle(cx);
    cx.executor().advance_clock(Duration::from_secs(16));
    settle(cx);
    assert_eq!(column("done", cx), ["a"]);
    assert!(!is_held("b", cx));
}

/// The app compacts a chat at rest by itself, an hour after it was used: that moves it nowhere, whether it was read or
/// not, and is no work to count.
#[gpui_kit::test]
fn one_the_app_compacts_by_itself_stays_where_it_is(cx: &mut TestAppContext) {
    let chats = vec![
        chat("new", "new", "14:58", runs(json!({}))),
        chat("read", "read", "14:00", json!({})),
    ];
    let (staged, cx) = open(chats, json!({}), cx);
    staged.ends("new-run", "complete");
    settle(cx);
    let stand = |cx: &mut VisualTestContext| {
        assert_eq!(column("done", cx), ["new"]);
        assert_eq!(column("read", cx), ["read"]);
        is_read("Now, 0 need you, 0 working, 0 waiting, 1 finished", cx);
    };
    stand(cx);
    for status in ["running", "complete"] {
        went("");
        for id in ["new", "read"] {
            let mut synced = staged.chat(id).unwrap();
            let messages = synced["messages"].as_array_mut().unwrap();
            messages.truncate(2);
            let reply = json!({ "status": status, "idleCompact": true, "compact": true });
            let synced = then(synced, json!({ "idleCompact": true }), reply);
            let file = format!("{id}-{status}");
            let taken = json!({ "chats": [{ "id": id, "file": file, "chat": synced }] });
            staged.answers("adopt_chats", move |_| Ok(taken.clone()));
            cx.update(|_, cx| {
                let client = cx.model().client.clone();
                client.tell("studio-sync", &json!({ "chats": [id] }), cx);
            });
            settle(cx);
        }
        let ran = cx.update(|_, cx| {
            let workspace = cx.model().workspace.read(cx);
            workspace.row("read").unwrap().running().is_some()
        });
        assert_eq!(ran, status == "running");
        stand(cx);
        let film = FILM.with_borrow(Clone::clone);
        assert_eq!(went("new"), ["done"]);
        FILM.set(film);
        assert_eq!(went("read"), ["read"]);
    }
}

/// A comparison stands by the run that speaks for it, whose steps, limit and failure are told, and it is read with
/// all of its runs.
#[gpui_kit::test]
fn a_comparison_is_read_once_all_of_its_runs_were(cx: &mut TestAppContext) {
    let compared = |at: usize| {
        let ids = [format!("a{at}"), format!("b{at}")];
        let runs = ids.map(|id| json!({ "conversationId": id, "worktree": 0, "branch": id }));
        json!({ "id": format!("k{at}"), "createdAt": NOW, "at": NOW, "isolation": "worktree",
            "runs": runs })
    };
    let limited = json!({ "status": "error", "error": "You've hit your limit",
        "usageLimit": { "revision": 1, "text": "You've hit your limit" },
        "autoContinue": { "at": "2026-12-22T18:30:00.000Z", "changedAt": "2026-12-22T14:00:00.000Z" },
        "plan": { "revision": 1, "steps": [{ "id": "a", "title": "Read", "status": "complete" },
            { "id": "b", "title": "Empty", "status": "running" }] } });
    let chats = vec![
        chat("a1", "Compare parsers", "14:50", json!({})),
        chat("b1", "Compare parsers", "14:50", runs(json!({}))),
        chat("a2", "Compare stores", "14:00", json!({})),
        chat("b2", "Compare stores", "14:00", limited),
    ];
    let more = json!({ "comparisons": [compared(1), compared(2)] });
    let (staged, cx) = open(chats, more, cx);
    assert_eq!(column("work", cx), ["a1"]);
    assert_eq!(column("wait", cx), ["a2"]);
    for shown in ["now/plan/b2", "now/account/b2"] {
        assert!(
            place(shown, cx).is_some(),
            "{shown}: of the run at its limit"
        );
    }
    staged.ends("b1-run", "error");
    settle(cx);
    assert_eq!(column("needs", cx), ["a1"], "its last run failed unseen");
    // Another of its runs that works tells of it still, though this one is tried again.
    let by = |cx: &mut VisualTestContext| {
        let light = cx.update(|_, cx| sidebar::light_of(&"a1".into(), cx));
        light.by.unwrap()
    };
    cx.update(|_, cx| crate::composer::say(&"a1".into(), "Go on", cx));
    settle(cx);
    staged.holds("change_workspace");
    cx.update(|_, cx| crate::composer::retry(&"b1".into(), cx));
    settle(cx);
    assert_eq!(by(cx), "a1");
    staged.release("change_workspace", Err("The disk is full.".into()));
    settle(cx);
    staged.goes_on("change_workspace");
    let run = staged.asked("send_message")[0]["ask"]["runId"].clone();
    staged.ends(run.as_str().unwrap(), "complete");
    settle(cx);
    assert_eq!(by(cx), "b1");
    click("now/again/b1", cx);
    let sent = staged.asked("send_message");
    assert_eq!(
        sent[1]["ask"]["conversationId"], "b1",
        "the one that failed"
    );
    let run = sent[1]["ask"]["runId"].as_str().unwrap().to_owned();
    staged.ends(&run, "complete");
    settle(cx);
    assert_eq!(column("done", cx), ["a1"]);
    looks_into("a1", cx);
    assert_eq!(column("done", cx), [""; 0]);
    assert_eq!(column("read", cx), ["a1"]);
}

/// What its agent started goes along with a chat, and the keyboard to the next one that is left.
#[gpui_kit::test]
fn the_keyboard_goes_to_no_chat_that_leaves_too(cx: &mut TestAppContext) {
    let old = |id: &str, at: &str| chat(id, id, at, json!({}));
    let mut child = old("child", "11:00");
    child["startedBy"] = json!({ "chatId": "parent" });
    let chats = vec![old("parent", "12:00"), child, old("other", "10:00")];
    let (staged, cx) = open(chats, json!({}), cx);
    cx.update(|_, cx| look::set("row.subs", "off", cx));
    settle(cx);
    assert_eq!(column("read", cx), ["parent", "child", "other"]);
    let away = |id: &str| staged.chat(id).unwrap()["archived"] == true;
    click("now/away/parent", cx);
    assert_eq!(column("read", cx), ["other"]);
    assert!(away("parent") && away("child") && !away("other"));
    // The next press of the keyboard is for it, whatever shows of where that is.
    keys("enter", cx);
    assert!(away("other"));
}

/// Ctrl and the middle button open a chat beside the page, as they do in the list.
#[gpui_kit::test]
fn a_chat_opens_in_a_tab_of_its_own_where_that_is_asked(cx: &mut TestAppContext) {
    let old = |id: &str, at: &str| chat(id, id, at, json!({}));
    let chats = vec![old("a", "12:00"), old("b", "11:00")];
    let (_, cx) = open(chats, json!({}), cx);
    let tabs = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let tabs = cx.model().nav.read(cx).tabs().iter();
            tabs.map(|tab| tab.place.clone()).collect::<Vec<_>>()
        })
    };
    assert_eq!(tabs(cx), [Place::Now]);
    let head = place("now/open/a", cx).unwrap().center();
    let apart = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(head, apart);
    settle(cx);
    let a = Place::Chat("a".into());
    assert_eq!(
        (shown(cx), tabs(cx)),
        (a.clone(), vec![Place::Now, a.clone()])
    );
    go(Place::Now, cx);
    let head = place("now/open/b", cx).unwrap().center();
    cx.simulate_mouse_down(head, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(head, MouseButton::Middle, Modifiers::default());
    settle(cx);
    let b = Place::Chat("b".into());
    assert_eq!((shown(cx), tabs(cx)), (b.clone(), vec![Place::Now, b, a]));
}

/// The failed reply goes before the next one is there: the chat works in between, from the press on, and is not told
/// of as one that was read. Where that cannot be saved it needs its user again.
#[gpui_kit::test]
fn one_that_is_tried_again_goes_straight_to_what_works(cx: &mut TestAppContext) {
    let chats = vec![chat("fails", "Test the store", "14:57", runs(json!({})))];
    let (staged, cx) = open(chats, json!({}), cx);
    staged.ends("fails-run", "error");
    settle(cx);
    staged.holds("send_message");
    for why in [Some("The disk is full."), None] {
        staged.holds("change_workspace");
        went("fails");
        click("now/again/fails", cx);
        assert_eq!(column("work", cx), ["fails"]);
        match why {
            Some(why) => staged.release("change_workspace", Err(why.into())),
            // As the app does it, which has the chat without that reply then.
            None => staged.goes_on("change_workspace"),
        }
        // Before any time passes, though the app has yet to take the message.
        cx.run_until_parked();
        let (to, sent) = match why {
            Some(_) => (vec!["needs", "work", "needs"], 0),
            None => (vec!["needs", "work"], 1),
        };
        assert_eq!(went("fails"), to);
        assert_eq!(staged.asked("send_message").len(), sent);
        settle(cx);
        assert_eq!(went("fails"), to[to.len() - 1..]);
    }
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

/// What a reply tells of its plan: its steps by their titles, and how each stands.
fn plan(steps: &[(&str, &str)]) -> Value {
    let step =
        |(title, status): &(&str, &str)| json!({ "id": title, "title": title, "status": status });
    let steps: Vec<Value> = steps.iter().map(step).collect();
    json!({ "plan": { "revision": 1, "steps": steps } })
}

/// The chat `id`, whose first reply left a plan in the middle.
fn begun(id: &str) -> Value {
    let left = plan(&[
        ("Read it", "complete"),
        ("Write it", "running"),
        ("Test it", "pending"),
    ]);
    chat(id, id, "14:00", left)
}

/// The same chat after one more turn, which `asked` began.
fn then(mut own: Value, asked: Value, reply: Value) -> Value {
    let id = own["id"].as_str().unwrap().to_owned();
    let messages = own["messages"].as_array_mut().unwrap();
    let next = chat(&format!("{id}-{}", messages.len() / 2), &id, "14:30", reply);
    let mut turn = next["messages"].as_array().unwrap().clone();
    with(&mut turn[0], asked);
    messages.extend(turn);
    own
}

/// A chat shows how far it is with its plan while it waits as well, whichever turn it waits in: one its agent
/// began by itself goes on with the plan it had, and so does one after a limit. What its user asks for is new.
#[gpui_kit::test]
fn a_chat_keeps_its_steps_through_whatever_it_waits_for(cx: &mut TestAppContext) {
    let none = || json!({});
    let report = || json!({ "fromWork": { "kind": "monitor" } });
    let compacts = || json!({ "idleCompact": true });
    let chats = vec![
        // Its Monitor woke it twice, and watches on.
        then(then(begun("watches"), report(), none()), report(), none()),
        then(begun("acts"), report(), runs(none())),
        then(begun("builds"), json!({ "sentBy": "limit" }), runs(none())),
        then(begun("asked"), none(), runs(none())),
        then(begun("compacted"), compacts(), runs(compacts())),
    ];
    let (_, cx) = open(chats, json!({}), cx);
    let tell = |event: &str, told: Value, cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.model().client.clone().tell(event, &told, cx));
        settle(cx);
    };
    let watches = |runs: Value, cx: &mut VisualTestContext| {
        let told = json!({ "kind": "snapshot", "conversationId": "watches", "monitored": true,
            "runs": runs });
        tell(agent_studio_core::background_work::EVENT, told, cx);
    };
    let watch = json!({ "id": "watch", "runId": "watches-2-run", "kind": "monitor",
        "label": "The checks", "elapsedMs": 1000 });
    watches(json!([watch]), cx);
    let slot = json!({ "conversationId": "builds", "label": "Build", "since": 0, "why": "slots" });
    tell("studio-pc", json!({ "revision": 1, "slots": [slot] }), cx);
    let sorted = |name: &str, cx: &mut VisualTestContext| {
        let mut chats = column(name, cx);
        chats.sort();
        chats
    };
    assert_eq!(sorted("wait", cx), ["builds", "watches"]);
    assert_eq!(sorted("work", cx), ["acts", "asked"]);
    assert_eq!(sorted("read", cx), ["compacted"]);
    let keeps = |id: &str, cx: &mut VisualTestContext| {
        let bar = place(&format!("now/plan/{id}"), cx).is_some();
        let light = cx.update(|_, cx| sidebar::light_of(&id.to_owned().into(), cx));
        let ring = light.ring().map(|plan| (plan.count, plan.total));
        assert_eq!(ring, bar.then_some((2, 3)), "the ring of {id}");
        bar
    };
    for id in ["watches", "acts", "builds"] {
        assert!(keeps(id, cx), "{id}");
    }
    // The app compacts a chat at rest by itself.
    for id in ["asked", "compacted"] {
        assert!(!keeps(id, cx), "{id}");
    }
    // At work without a reply it is as far: while a build it left runs, and as its Monitor has reported.
    let work =
        json!({ "conversationId": "watches", "weight": "build", "label": "Build", "since": 1 });
    for (revision, works) in [(2, json!([work])), (3, json!([]))] {
        watches(json!([]), cx);
        tell(
            "studio-pc",
            json!({ "revision": revision, "works": works }),
            cx,
        );
        assert!(column("work", cx).contains(&"watches".into()));
        assert!(keeps("watches", cx), "{works}");
    }
    // It leads to where the same steps are told.
    click("now/plan/watches", cx);
    assert_eq!(shown(cx), Place::Chat("watches".into()));
    is_read("Write it, In progress", cx);
    // In the chat the card of what goes on has them too, and so has the line below it, which leaves to the side
    // panel what that tells.
    cx.update(|_, cx| look::set("chat.work", "steps", cx));
    for (id, keeps) in [("acts", true), ("asked", false)] {
        cx.update(|_, cx| sidebar::open(&id.into(), cx));
        settle(cx);
        assert!(place("strip/plan", cx).is_none());
        cx.update(|window, cx| crate::frame::toggle_panel(window, cx));
        settle(cx);
        let steps = place(&format!("{id}-1-said/now/plan"), cx);
        assert_eq!(steps.is_some(), keeps, "the card of {id}");
        assert_eq!(place("strip/plan", cx).is_some(), keeps, "the line of {id}");
    }
    // Until there is another, what was asked before had this plan, which is over.
    cx.update(|_, cx| crate::frame::show_in_panel(look::arranged::Tab::Work, None, cx));
    settle(cx);
    is_read("Write it, Not confirmed complete", cx);
}

/// The steps of a comparison are those of the run that does what it says, and not of its first, whose place it
/// has: of the one that works, that a Monitor keeps, and that waits for a build slot, which starts at once there.
#[gpui_kit::test]
fn a_comparison_shows_the_steps_of_the_run_it_is_about(cx: &mut TestAppContext) {
    let steps = || plan(&[("Write it", "running"), ("Test it", "pending")]);
    let read = || plan(&[("Read it", "complete")]);
    let chats = vec![
        chat("works", "One works", "14:00", read()),
        chat("works-2", "One works", "14:00", runs(steps())),
        chat("watches", "One is watched", "13:00", read()),
        chat("watches-2", "One is watched", "13:00", steps()),
        // Its first holds a turn, for which it waits for nothing.
        chat("builds", "One waits", "12:00", runs(read())),
        chat("builds-2", "One waits", "12:00", runs(steps())),
        chat("leads", "The first works", "11:00", runs(steps())),
        // Its second is watched meanwhile, and its third is over.
        chat("leads-2", "The first works", "11:00", steps()),
        chat("leads-3", "The first works", "11:00", steps()),
    ];
    let compared = ["works", "watches", "builds", "leads"].map(|id| {
        let run = |id: &str| json!({ "conversationId": id, "worktree": 0, "branch": id });
        let ids = chats.iter().filter_map(|chat| chat["id"].as_str());
        let runs: Vec<Value> = ids.filter(|own| own.starts_with(id)).map(run).collect();
        json!({ "id": id, "createdAt": NOW, "at": NOW, "isolation": "worktree", "runs": runs })
    });
    let (staged, cx) = open(chats, json!({ "comparisons": compared }), cx);
    let watched = |id: &str| {
        let watch = json!({ "id": "watch", "runId": format!("{id}-run"), "kind": "monitor",
            "label": "The checks", "elapsedMs": 1000 });
        let told = json!({ "kind": "snapshot", "conversationId": id, "monitored": true,
            "runs": [watch] });
        (agent_studio_core::background_work::EVENT, told)
    };
    let slot = json!({ "id": "slot", "conversationId": "builds-2", "label": "Build", "since": 0,
        "why": "slots" });
    let turn = json!({ "id": "turn", "name": "pipeline", "landing": false, "conversationId": "builds",
        "purpose": "Run it", "askedAt": 1, "grantedAt": 2 });
    let told = [
        watched("watches-2"),
        watched("leads-2"),
        (
            "studio-pc",
            json!({ "revision": 1, "slots": [slot], "turns": [turn] }),
        ),
    ];
    for (event, told) in told {
        cx.update(|_, cx| cx.model().client.clone().tell(event, &told, cx));
        settle(cx);
    }
    assert_eq!(column("work", cx), ["works", "leads"]);
    assert_eq!(column("wait", cx), ["watches", "builds"]);
    is_read("Waiting for a build slot", cx);
    for (id, by) in [
        ("works", "works-2"),
        ("watches", "watches-2"),
        ("builds", "builds-2"),
        ("leads", "leads"),
    ] {
        assert!(place(&format!("now/plan/{by}"), cx).is_some(), "{id}");
        let light = cx.update(|_, cx| sidebar::light_of(&id.to_owned().into(), cx));
        let ring = light.ring().map(|plan| (plan.count, plan.total));
        assert_eq!(ring, Some((1, 2)), "{id}");
    }
    staged.answers("pc_run_now", |_| Ok(Value::Null));
    click("now/run/builds-2", cx);
    assert_eq!(staged.asked("pc_run_now").len(), 1);
    // They lead to that run, beside which its steps are told. The first stands among the others, with no panel.
    let goes = |to: Place, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        settle(cx);
    };
    click("now/plan/works-2", cx);
    assert_eq!(shown(cx), Place::Chat("works-2".into()));
    is_read("Write it, In progress", cx);
    goes(Place::Now, cx);
    click("now/plan/leads", cx);
    assert_eq!(shown(cx), Place::Chat("leads".into()));
    assert!(
        !reads(cx)
            .iter()
            .any(|line| line.contains("Write it, In progress"))
    );
    // Each tells of itself there, whichever run the comparison's light is about.
    for (id, says) in [
        ("leads-2", "Write it, In progress"),
        ("leads-3", "Write it, Not confirmed complete"),
    ] {
        goes(Place::Chat(id.into()), cx);
        cx.update(|_, cx| crate::frame::show_in_panel(look::arranged::Tab::Work, None, cx));
        settle(cx);
        is_read(says, cx);
    }
}
