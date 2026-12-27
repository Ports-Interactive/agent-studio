//! What a user and a screen's own page do with it, over a computer that keeps screens and a browser that
//! draws nothing (tests/screens.spec.ts and screen-groups.spec.ts).
mod keeper;
mod tree;

use super::{shelves::Shelves, *};
use crate::{
    kit,
    model::{HasModel, Letter, Model, Place, staged::Staged, user_message},
    testing::{button, click, disabled, focused, keys, place, reads, settle, stage},
    web::{
        Told,
        tests::{Browsing, Opened},
    },
};
use gpui_kit::{
    IntoElement, Modifiers, ParentElement, Pixels, Point, ScrollHandle, Styled, TestAppContext,
    VisualTestContext, div, px,
};
use keeper::{Keeper, screen};
use serde_json::{Value, json};
use std::rc::Rc;

/// A window that shows a screen or a chat, with the sidebar's tree beside it.
struct Window_<'a> {
    staged: Staged,
    keeper: Keeper,
    browsing: Browsing,
    cx: &'a mut VisualTestContext,
}

fn workspace() -> Value {
    let chat = |id: &str, title: &str| {
        json!({ "id": id, "title": title, "messages": [],
            "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
            "settings": { "provider": "claude", "connectionId": "own" } })
    };
    json!({
        "installation": { "id": "here", "computerId": "here", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "here", "name": "Desktop" }, { "id": "away", "name": "Laptop" }],
            "environments": [
                { "id": "here", "computerId": "here", "name": "Windows", "platform": "windows" },
                { "id": "away", "computerId": "away", "name": "macOS", "platform": "macos" },
            ],
            "accounts": [{ "id": "work", "name": "Work", "provider": "claude",
                "purpose": "work" }],
            "connections": [{ "id": "own", "environmentId": "here", "accountId": "work",
                "profile": "existing" }],
        },
        "conversations": [chat("chat", "Make a page"), chat("other", "Another chat")],
    })
}

/// What the tab is searched for, for a test to say.
#[derive(Default)]
struct Search(SharedString);

impl gpui_kit::Global for Search {}

/// The window over a computer that keeps `screens`, in front of the chat that made them.
fn open(screens: Vec<Value>, cx: &mut TestAppContext) -> Window_<'_> {
    let keeper = Keeper::new(screens);
    let staged = cx.update(|cx| Model::stage(workspace(), 1_797_951_600_000, cx));
    keeper.stand(&staged);
    let browsing = cx.update(|cx| {
        let browsing = Browsing::stand_in(cx);
        cx.set_global(Search::default());
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("chat".into()), cx));
        crate::testing::shows_at_once(cx);
        begin(cx);
        browsing
    });
    let scroll = ScrollHandle::new();
    let (_, cx) = stage(cx, move |window, cx| {
        scrolled_by(&scroll, cx);
        let nav = cx.model().nav.clone();
        let place = nav.read(cx).place().clone();
        let shown = match place {
            Place::Screen { environment, id } => {
                page(environment, id, window, cx).into_any_element()
            }
            _ => button("write", "Write").into_any_element(),
        };
        let over: Vec<_> = nav.read(cx).over().map(|(_, view)| view.clone()).collect();
        let search = cx.global::<Search>().0.clone();
        let tree = found(&search, window, cx);
        let list = crate::ui::scroll_box("list")
            .track(&scroll)
            .w(px(260.))
            .h_full();
        let whole = div()
            .size_full()
            .flex()
            .child(list.child(el("div.rows").put(tree)))
            .child(div().flex().flex_col().flex_1().child(shown));
        let page = kit::page(cx).put(whole);
        let page = over.into_iter().fold(page, |page, view| page.put(view));
        page.into_any_element()
    });
    settle(cx);
    Window_ {
        staged,
        keeper,
        browsing,
        cx,
    }
}

const PAGE: &str = "<h1>My pull requests</h1>";

fn prs() -> Value {
    let mut screen = screen("prs", "My pull requests", PAGE);
    screen["description"] = "PRs I opened this week".into();
    screen
}

impl Window_<'_> {
    fn go(&mut self, to: Place) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        settle(self.cx);
    }

    /// Opens the screen by its row, and has its page load.
    fn open_screen(&mut self, id: &str, html: &str) -> Rc<Opened> {
        click(&format!("screen:{id}"), self.cx);
        let page = self.browsing.of(html);
        self.browsing.load(self.cx);
        page
    }

    fn is(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    /// What assistive technology reads, on one line.
    fn text(&mut self) -> String {
        reads(self.cx).join("\n")
    }

    fn shown(&mut self) -> Place {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).place().clone())
    }

    /// The page calls `method`, and what it is answered at once.
    fn calls(&mut self, page: &Opened, id: &str, method: &str, parts: Value) -> Option<Value> {
        let mut call = json!({ "id": id, "method": method });
        let parts = parts.as_object().cloned().unwrap_or_default();
        call.as_object_mut().unwrap().extend(parts);
        page.say(
            Told::Said(json!({ "type": "screen", "call": call })),
            self.cx,
        );
        self.answer(page, id)
    }

    fn answer(&mut self, page: &Opened, id: &str) -> Option<Value> {
        settle(self.cx);
        let answers = page.heard("answer").into_iter();
        let mut own = answers.filter(|answer| answer["id"] == id);
        own.next().map(|answer| match answer["ok"] == true {
            true => answer["value"].clone(),
            false => answer["error"].clone(),
        })
    }

    fn count(&mut self) -> Option<usize> {
        self.cx
            .update(|_, cx| Some(Shelves::get(cx)?.read(cx).screens().count()))
    }

    /// Where the open menu has the entry `name`.
    fn entry(&mut self, name: &str) -> Option<Point<Pixels>> {
        let menu = place("menu", self.cx)?;
        let texts = self.cx.update(|window, _| window.drawn_texts()).into_iter();
        // What lies under it is drawn before it.
        let mut within = texts
            .rev()
            .filter(|(text, at)| text == name && menu.contains(&at.center()));
        within.next().map(|(_, at)| at.center())
    }

    /// Presses the entry `name` of the open menu.
    fn chooses(&mut self, name: &str) {
        let at = self
            .entry(name)
            .unwrap_or_else(|| panic!("the menu has no {name}"));
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.cx.simulate_click(at, Modifiers::default());
        settle(self.cx);
    }

    /// Opens the menu of the shown screen's head and presses `name` there.
    fn asks_of_it(&mut self, name: &str) {
        click("screen/more", self.cx);
        self.chooses(name);
    }
}

#[gpui_kit::test]
fn a_screen_runs_what_its_page_asks_for_at_once(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    assert_eq!(window.count(), Some(1));
    let page = window.open_screen("prs", PAGE);
    let text = window.text();
    assert!(text.contains("Heading My pull requests"), "{text}");
    // It has run nothing yet, and says nothing of jobs.
    assert!(!text.contains("Jobs"), "{text}");
    let shows = page.heard("show");
    assert_eq!(shows[0]["page"]["screen"]["title"], "My pull requests");
    assert_eq!(shows[0]["page"]["shell"], "powershell");
    // Nothing waits for an approval: its commands run as it opens.
    let action = json!({ "action": "list_prs", "params": { "since": "2026-09-28" },
        "keep": false });
    let job = window.calls(&page, "0@a", "start", action).unwrap();
    assert_eq!(
        window.keeper.asked("start"),
        [json!({ "op": "start", "id": "prs", "action": "list_prs",
            "params": { "since": "2026-09-28" }, "keep": false })]
    );
    assert!(window.text().contains("Button Jobs 1, 1 running"));
    // What it prints reaches the page as it does, and the job is let go of once the page has its end.
    let output = json!({ "job": job["id"], "after": 0, "wait": true });
    assert_eq!(window.calls(&page, "1@a", "output", output.clone()), None);
    window.keeper.prints("stdout", "[{\"number\":12}]");
    let printed = window.answer(&page, "1@a").unwrap();
    assert_eq!(printed["chunks"][0]["text"], "[{\"number\":12}]");
    window.keeper.ends(0);
    let rest = json!({ "job": job["id"], "after": printed["next"], "wait": true });
    let end = window.calls(&page, "2@a", "output", rest).unwrap();
    assert_eq!(end["job"]["state"], "done");
    assert_eq!(window.keeper.jobs(), 0);
    let text = window.text();
    assert!(!text.contains("Jobs"), "{text}");
}

#[gpui_kit::test]
fn a_page_keeps_values_and_begins_chats_in_its_folder(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    let page = window.open_screen("prs", PAGE);
    let filter = json!({ "key": "filter", "value": { "state": "open" } });
    assert_eq!(window.calls(&page, "0", "save", filter), Some(Value::Null));
    let key = json!({ "key": "filter" });
    let kept = window.calls(&page, "1", "load", key.clone());
    assert_eq!(kept, Some(json!({ "state": "open" })));
    assert_eq!(
        window.keeper.values("prs"),
        json!({ "filter": { "state": "open" } })
    );
    // A page whose browser ended opens again with what it saved.
    page.say(Told::Ended, window.cx);
    let again = window.browsing.of(PAGE);
    window.browsing.load(window.cx);
    let values = &again.heard("show")[0]["page"]["values"];
    assert_eq!(*values, json!({ "filter": { "state": "open" } }));
    // Nothing in its place takes a value away.
    let none = json!({ "key": "filter", "value": null });
    window.calls(&again, "0", "save", none);
    assert_eq!(window.calls(&again, "1", "load", key), Some(Value::Null));
    let ask = json!({ "text": "Review pull request #12", "send": false });
    assert_eq!(window.calls(&again, "2", "chat", ask), Some(Value::Null));
    assert_eq!(window.shown(), Place::NewChat);
    let folder = window.cx.update(|_, cx| {
        let location = cx.model().next.read(cx).scratch().unwrap().location.clone();
        location.unwrap().path
    });
    assert_eq!(folder, "D:\\Projects\\studio");
}

#[gpui_kit::test]
fn a_page_calls_tools_where_and_as_whom_it_says(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    let page = window.open_screen("prs", PAGE);
    let issues = json!({ "content": [], "structuredContent": { "issues": [1, 2] } });
    window.keeper.tool("list_issues", Ok(issues.clone()));
    let refused = "Sign in to the MCP server claude.ai Linear for this account first.";
    window.keeper.tool("list_projects", Err(refused.into()));
    window.keeper.holds_tools();
    let call = json!({ "server": "linear", "tool": "list_issues",
        "arguments": { "state": "open" } });
    for id in ["0", "1"] {
        assert_eq!(window.calls(&page, id, "mcp", call.clone()), None);
    }
    // The bar says what it waits for, once however often that is.
    assert!(window.text().contains("Status Calling list_issues\n"));
    window.keeper.goes_on();
    assert_eq!(window.answer(&page, "1"), Some(issues));
    assert!(!window.text().contains("Calling"));
    let call = json!({ "server": "claude.ai Linear", "tool": "list_projects", "arguments": {},
        "where": "windows", "account": "Work" });
    assert_eq!(window.calls(&page, "2", "mcp", call), Some(json!(refused)));
    assert_eq!(
        window.keeper.asked("mcp").last().unwrap(),
        &json!({ "op": "mcp", "id": "prs", "server": "claude.ai Linear",
            "tool": "list_projects", "arguments": {}, "where": "windows", "account": "Work" })
    );
    let answer = window.calls(&page, "3", "servers", json!({ "where": "wsl" }));
    assert_eq!(answer.unwrap()["accounts"], json!(["Work"]));
    let question = json!({ "prompt": "Summarize ENG-12", "model": "sonnet" });
    let answer = window.calls(&page, "4", "ask", question);
    assert_eq!(answer, Some("An answer".into()));
    let copied = window.calls(&page, "5", "copy", json!({ "text": "ENG-12" }));
    assert_eq!(copied, Some(Value::Null));
    let held = window.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(held.as_deref(), Some("ENG-12"));
    let link = "https://linear.app/team/issue/ENG-12";
    window.calls(&page, "6", "open", json!({ "url": link }));
    assert_eq!(window.cx.opened_url().as_deref(), Some(link));
}

#[gpui_kit::test]
fn a_screen_goes_on_while_a_chat_is_shown(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    let page = window.open_screen("prs", PAGE);
    let build = json!({ "action": "build", "params": {}, "keep": false });
    let job = window.calls(&page, "0", "start", build).unwrap();
    let output = json!({ "job": job["id"], "after": 0, "wait": true });
    window.calls(&page, "1", "output", output);
    window.asks_of_it("Change it in its chat");
    assert_eq!(window.shown(), Place::Chat("chat".into()));
    // Its row tells that something runs for it, and what it prints reaches it out of sight.
    assert!(window.text().contains("Button My pull requests, 1 running"));
    window.keeper.prints("stdout", "Compiling 2/2\n");
    let printed = window.answer(&page, "1").unwrap();
    assert_eq!(printed["chunks"][0]["text"], "Compiling 2/2\n");
    // Out of sight it begins no chat.
    let ask = json!({ "text": "Do something", "send": true });
    let told = window.calls(&page, "2", "chat", ask);
    let refused = "studio.chat works while the screen is shown.";
    assert_eq!(told, Some(refused.into()));
    assert_eq!(window.shown(), Place::Chat("chat".into()));
    click("screen:prs", window.cx);
    assert_eq!(window.browsing.count(), 1, "it is the page it was");
}

#[gpui_kit::test]
fn a_page_loads_anew_as_its_reader_asks_and_for_each_revision(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    let page = window.open_screen("prs", PAGE);
    window.keeper.holds_tools();
    let call = json!({ "server": "linear", "tool": "list_issues", "arguments": {} });
    window.calls(&page, "0", "mcp", call);
    click("screen/reload", window.cx);
    window.browsing.load(window.cx);
    assert!(!window.text().contains("Calling"));
    // The page before it is gone, and so is what it waited for.
    let again = window.browsing.of(PAGE);
    window.keeper.goes_on();
    settle(window.cx);
    assert!(again.heard("answer").is_empty());
    // A chat saves it again.
    const NEWER: &str = "<h1>Newer</h1>";
    window.keeper.saves("prs", NEWER);
    window.cx.update(|_, cx| {
        let letter = Letter {
            message: Some(Value::Object(user_message("Make it blue"))),
            ..Letter::default()
        };
        let replies = cx.model().replies.clone();
        replies.update(cx, |replies, cx| {
            replies.send(&"chat".into(), letter, cx).detach();
        });
    });
    settle(window.cx);
    let asked = window.staged.asked("send_message");
    let run = asked[0]["ask"]["runId"].as_str().unwrap().to_owned();
    let card = json!({ "id": "prs", "revision": 2, "title": "My pull requests",
        "environmentId": "here" });
    window
        .staged
        .says(&run, vec![json!({ "kind": "screen", "screen": card })]);
    settle(window.cx);
    window.browsing.load(window.cx);
    window.browsing.of(NEWER);
    // One made anew is listed too.
    window
        .keeper
        .adds(screen("work", "Daily work log", "<h1>Log</h1>"));
    let card = json!({ "id": "work", "revision": 1, "title": "Daily work log",
        "environmentId": "here" });
    window
        .staged
        .says(&run, vec![json!({ "kind": "screen", "screen": card })]);
    settle(window.cx);
    assert_eq!(window.count(), Some(2));
}

#[gpui_kit::test]
fn a_screen_is_deleted_once_that_is_confirmed(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.open_screen("prs", PAGE);
    window.asks_of_it("Delete");
    let text = window.text();
    assert!(text.contains("Dialog Delete “My pull requests”?"), "{text}");
    assert!(
        text.contains("It goes from Desktop, with its jobs."),
        "{text}"
    );
    keys("escape", window.cx);
    assert!(!window.is("sure"));
    assert_eq!(window.count(), Some(1));
    // Its row in the list has the same menu.
    window.asks("screen:prs");
    window.chooses("Delete");
    click("sure/yes", window.cx);
    assert_eq!(window.keeper.asked("delete").len(), 1);
    assert_eq!(window.shown(), Place::Now);
    assert_eq!(window.count(), Some(0));
    assert!(window.is("screens/empty") && window.text().contains("No screens"));
}

#[gpui_kit::test]
fn a_screen_that_stays_says_why_it_was_not_deleted(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.open_screen("prs", PAGE);
    let why = "Cannot delete this screen.";
    window.keeper.refuses(Some(why));
    window.asks_of_it("Delete");
    click("sure/yes", window.cx);
    let told = window
        .cx
        .update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    assert_eq!(told.as_deref(), Some(why));
    assert!(matches!(window.shown(), Place::Screen { .. }));
    assert_eq!(window.count(), Some(1));
}

#[gpui_kit::test]
fn a_screen_gets_another_name_while_its_page_goes_on(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.open_screen("prs", PAGE);
    window.asks_of_it("Rename");
    assert!(window.is("name") && window.text().contains("Dialog Name of the screen"));
    // What it had is chosen, and gives way to what is written.
    window.cx.simulate_input("Reviews");
    window.keeper.refuses(Some("Cannot save this screen."));
    click("name/yes", window.cx);
    assert!(window.text().contains("Alert Cannot save this screen."));
    window.keeper.refuses(None);
    keys("enter", window.cx);
    assert!(!window.is("name"));
    let text = window.text();
    assert!(text.contains("Heading Reviews"), "{text}");
    assert!(text.contains("Button Reviews"), "{text}");
    let asked = window.keeper.asked("rename");
    assert_eq!(
        asked[1],
        json!({ "op": "rename", "id": "prs", "title": "Reviews" })
    );
    assert_eq!(window.browsing.count(), 1, "it is the page it was");
    // A name of nothing is none, and Escape leaves the one it has.
    window.asks("screen:prs");
    window.chooses("Rename");
    crate::testing::choose_all(window.cx);
    keys("backspace", window.cx);
    assert!(disabled(window.cx).contains(&"Button Rename".to_owned()));
    keys("escape", window.cx);
    assert_eq!(window.keeper.asked("rename").len(), 2);
}

#[gpui_kit::test]
fn the_jobs_of_a_screen_are_followed_stopped_and_removed(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.keeper.starts("prs", "build");
    window.keeper.prints("stdout", "Step 1\n");
    window.open_screen("prs", PAGE);
    // Jobs that went on while nothing showed them are counted as it opens.
    assert!(window.text().contains("Button Jobs 1, 1 running"));
    click("screen/jobs", window.cx);
    let text = window.text();
    assert!(text.contains("Button build, Running, 1m 00s"), "{text}");
    assert!(text.contains("Log Step 1"), "{text}");
    let asked = window.keeper.asked("output").last().cloned().unwrap();
    assert_eq!(
        (&asked["peek"], &asked["wait"]),
        (&json!(true), &json!(true))
    );
    // It is followed as it prints, by its last lines.
    window
        .keeper
        .prints("stdout", "Step 2\nStep 3\nerror: Step 4\n");
    settle(window.cx);
    let text = window.text();
    assert!(text.contains("Log Step 2\nStep 3\nerror: Step 4"), "{text}");
    // A press on its name shows all of it, which the keyboard comes to and scrolls.
    click("job:job1", window.cx);
    let text = window.text();
    let all = "Paragraph Step 1\nStep 2\nStep 3\nerror: Step 4\n";
    assert!(
        text.contains(all) && text.contains("Document Job output"),
        "{text}"
    );
    window.keeper.prints("stderr", "warning: Step 5\n");
    settle(window.cx);
    assert!(window.text().contains("error: Step 4\nwarning: Step 5\n"));
    click("job:job1", window.cx);
    assert!(!window.text().contains("Document Job output"));
    click("job:job1/stop", window.cx);
    let text = window.text();
    assert!(text.contains("Button build, Stopped, 0s"), "{text}");
    assert!(!text.contains("1 running"), "{text}");
    click("job:job1/remove", window.cx);
    assert!(window.text().contains("No jobs."));
    assert_eq!(window.keeper.jobs(), 0);
    // They are listed again while it is open, and its button closes it.
    window.keeper.starts("prs", "test");
    for _ in 0..4 {
        settle(window.cx);
    }
    assert!(window.text().contains("Button test, Running"));
    window.keeper.ends(101);
    settle(window.cx);
    let text = window.text();
    assert!(text.contains("Button test, Exit 101, 1m 05s"), "{text}");
    click("screen/jobs", window.cx);
    assert!(!window.is("menu"));
    // Opened from the keyboard it has that, until Escape gives it back.
    keys("enter", window.cx);
    assert!(window.is("menu"));
    keys("escape", window.cx);
    assert!(!window.is("menu"));
    assert_eq!(focused(window.cx).as_deref(), Some("screen/jobs"));
}

/// Of a long log its end is read, and all of it once that is asked for.
#[gpui_kit::test]
fn a_long_log_is_read_whole_as_it_is_opened(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.keeper.starts("prs", "build");
    for part in 0..4 {
        let lines: String = (0..500)
            .map(|line| format!("{part}: line {line}\n"))
            .collect();
        window.keeper.prints("stdout", &lines);
    }
    window.keeper.ends(0);
    window.open_screen("prs", PAGE);
    click("screen/jobs", window.cx);
    let asked = window.keeper.asked("output").pop().unwrap();
    assert!(asked["after"].as_u64().unwrap() > 0, "{asked}");
    let text = window.text();
    assert!(
        text.contains("Log 3: line 497\n3: line 498\n3: line 499"),
        "{text}"
    );
    click("job:job1", window.cx);
    let asked = window.keeper.asked("output").pop().unwrap();
    assert_eq!(asked["after"], 0);
    assert!(window.text().contains("3: line 499\n"));
}

/// A press in a log chooses a place in its text and opens nothing: what is printed next is followed.
#[gpui_kit::test]
fn a_log_that_was_pressed_is_followed_still(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.keeper.starts("prs", "build");
    let lines = |part: usize| -> String {
        let line = |line| format!("{part}: line {line}\n");
        (0..100).map(line).collect()
    };
    window.keeper.prints("stdout", &lines(0));
    window.open_screen("prs", PAGE);
    click("screen/jobs", window.cx);
    click("job:job1", window.cx);
    for part in 1..4 {
        let text = place("job:job1/printed", window.cx).expect("it shows");
        window
            .cx
            .simulate_click(text.center(), Modifiers::default());
        window.cx.run_until_parked();
        window.keeper.prints("stdout", &lines(part));
        (0..8).for_each(|_| settle(window.cx));
        let text = window.text();
        assert!(text.contains(&format!("{part}: line 99\n")), "{text}");
    }
}

/// A computer that holds no request until there is more is asked now and then, not without end.
#[gpui_kit::test]
fn a_job_with_nothing_new_is_asked_after_now_and_then(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.keeper.is_hasty();
    window.keeper.starts("prs", "build");
    window.open_screen("prs", PAGE);
    click("screen/jobs", window.cx);
    let before = window.keeper.asked("output").len();
    settle(window.cx);
    let asked = window.keeper.asked("output").len() - before;
    assert!((1..=3).contains(&asked), "{asked}");
    window.keeper.prints("stdout", "Step 1\n");
    settle(window.cx);
    assert!(window.text().contains("Log Step 1"));
}

#[gpui_kit::test]
fn a_menu_goes_with_its_screen(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.keeper.starts("prs", "build");
    window.open_screen("prs", PAGE);
    for opens in ["screen/jobs", "screen/more"] {
        let screen = window.shown();
        click(opens, window.cx);
        assert!(window.is("menu"), "{opens}");
        window.go(Place::Chat("other".into()));
        assert!(!window.is("menu"), "{opens}");
        window.go(screen);
    }
}

/// A job begun for the screen elsewhere, as by another device, shows as its list tells of it.
#[gpui_kit::test]
fn a_job_another_device_began_is_counted(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.open_screen("prs", PAGE);
    assert!(!window.text().contains("Jobs"));
    window.keeper.starts("prs", "build");
    window.cx.update(|_, cx| {
        let shelves = Shelves::of(cx);
        shelves.update(cx, |shelves, cx| {
            shelves.refresh(&["here".into()], true, cx)
        });
    });
    settle(window.cx);
    assert!(window.text().contains("Button Jobs 1, 1 running"));
}

#[gpui_kit::test]
fn a_computer_that_is_not_there_says_so(cx: &mut TestAppContext) {
    let mut window = open(vec![], cx);
    let keeper = Keeper::new(vec![{
        let mut own = screen("far", "Builds", PAGE);
        own["environmentId"] = "away".into();
        own
    }]);
    keeper.stand_apart(&window.staged);
    let screen = Place::Screen {
        environment: "away".into(),
        id: "far".into(),
    };
    window.go(screen);
    let text = window.text();
    assert!(text.contains("Laptop is offline."), "{text}");
    assert!(keeper.asked("read").is_empty());
    // Its computer comes: it opens, in the shell that has.
    let peers = json!({ "peers": [{ "environmentId": "away", "online": true }], "work": [] });
    window
        .staged
        .answers("relay_devices", move |_| Ok(peers.clone()));
    for _ in 0..10 {
        settle(window.cx);
    }
    let page = window.browsing.of(PAGE);
    window.browsing.load(window.cx);
    assert_eq!(page.heard("show")[0]["page"]["shell"], "bash");
    let text = window.text();
    assert!(
        text.contains("Heading Builds") && !text.contains("offline"),
        "{text}"
    );
    // The tab was open meanwhile, and lists its screens too.
    assert_eq!(window.count(), Some(1));
}

#[gpui_kit::test]
fn a_screen_that_cannot_be_read_says_why(cx: &mut TestAppContext) {
    let mut window = open(vec![], cx);
    let screen = Place::Screen {
        environment: "here".into(),
        id: "gone".into(),
    };
    window.go(screen);
    let text = window.text();
    assert!(text.contains("Alert This screen is gone."), "{text}");
    assert!(!text.contains("Opening screen"), "{text}");
}
