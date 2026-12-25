//! What a user does with what opens beside a chat, and what its replies open by themselves, in a window
//! that is never shown (tests/side-panels.spec.ts, artifact-opens.spec.ts, artifact-cards.spec.ts and
//! subagent-panel.spec.ts).
mod reader;

use super::*;
use crate::{
    chat::Of,
    model::{HasModel, Letter, Model, Place, Sent, staged::Staged, user_message},
    testing::{click, focused, keys, place, reads, settle, shows_at_once, stage},
    ui::{Button, others_open},
    web::{Told, tests::Browsing},
};
use gpui_kit::{
    AppContext as _, IntoElement, Modifiers, MouseButton, ParentElement, Pixels, Styled,
    TestAppContext, VisualTestContext, div, point, px, size,
};
use serde_json::{Value, json};

const ACCOUNT: &str = "00000000-0000-4000-8000-0000000000aa";

/// A window on the chats of a workspace: the last reply's cards, under a button for the keyboard to
/// be on, with what is beside them.
struct Window_<'a> {
    staged: Staged,
    browsing: Browsing,
    cx: &'a mut VisualTestContext,
}

fn chat(id: &str, title: &str, messages: Value) -> Value {
    json!({
        "id": id, "title": title, "messages": messages,
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "connectionId": "own" },
    })
}

/// A chat whose replies another computer runs.
fn far(messages: Value) -> Value {
    let mut chat = chat("far", "Far", messages);
    chat["settings"]["connectionId"] = "theirs".into();
    chat
}

/// The window of three chats, the first of which it shows, holding `messages`.
fn open(messages: Value, cx: &mut TestAppContext) -> Window_<'_> {
    let workspace = json!({
        "installation": { "id": "here", "computerId": "here", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "here", "name": "Desktop" }, { "id": "away", "name": "Laptop" }],
            "environments": [
                { "id": "here", "computerId": "here", "name": "Desktop", "platform": "windows" },
                { "id": "away", "computerId": "away", "name": "Laptop", "platform": "macos" },
            ],
            "accounts": [{ "id": ACCOUNT, "name": "Work", "provider": "claude",
                "purpose": "work" }],
            "connections": [
                { "id": "own", "environmentId": "here", "accountId": ACCOUNT,
                    "profile": "existing" },
                { "id": "theirs", "environmentId": "away", "accountId": ACCOUNT,
                    "profile": "existing" },
            ],
        },
        "conversations": [chat("first", "First", messages), chat("second", "Second", json!([])),
            far(json!([]))],
    });
    let staged = cx.update(|cx| Model::stage(workspace, 1_797_951_600_000, cx));
    let browsing = cx.update(|cx| {
        let browsing = Browsing::stand_in(cx);
        shows_at_once(cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("first".into()), cx));
        begin(cx);
        SidePanels::of(cx).update(cx, |sides, _| sides.shows_sites = true);
        browsing
    });
    let mut panels = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let panels = panels
            .get_or_insert_with(|| cx.new(|cx| Panels::new(window, cx)))
            .clone();
        let nav = cx.model().nav.clone();
        let Some(shown) = nav.read(cx).chat().cloned() else {
            return div().child("Another page").into_any_element();
        };
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold(&shown, cx));
        let held = held.expect("the workspace has it");
        let last = held.read(cx).messages.last().map(|last| last.id.clone());
        let pieces = last.map(|message| {
            let of = Of {
                chat: held.clone(),
                chat_id: shown.clone(),
                message,
                last: true,
                read_only: false,
            };
            let made = cards(&of, cx).into_iter();
            let mut all: Vec<crate::chat::Piece> = made.map(|(_, piece)| piece).collect();
            let records = of.read(cx).map(|message| message.artifacts.clone());
            for record in records.into_iter().flatten() {
                all.extend(card(&of, &record.id, cx));
            }
            all
        });
        let drawn: Vec<_> = pieces
            .into_iter()
            .flatten()
            .map(|piece| (piece.draw)(window, cx))
            .collect();
        let card = div()
            .size_full()
            .child(Button::new("write", "Write"))
            .children(drawn);
        div()
            .size_full()
            .flex()
            .child(beside(&panels, card, window, cx))
            .into_any_element()
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    settle(cx);
    Window_ {
        staged,
        browsing,
        cx,
    }
}

const REPORT: &str = "00000000-0000-4000-8000-000000000001";
const NOTES: &str = "00000000-0000-4000-8000-000000000002";

fn address(id: &str) -> String {
    format!("https://claude.ai/code/artifact/{id}")
}

/// A claude.ai artifact as the host reports it each time the reply publishes it.
fn publish(id: &str, revision: u64, title: &str) -> Value {
    json!({ "kind": "publishedartifact", "open": true, "publishedArtifact": {
        "id": id, "revision": revision, "url": address(id), "title": title } })
}

fn page_of(id: &str, revision: u64) -> String {
    format!("<h1>{id} {revision}</h1>")
}

/// A page the reply shows with its show_artifact tool.
fn show(id: &str, revision: u64, title: &str) -> Value {
    json!({ "kind": "artifact", "artifact": { "id": id, "revision": revision, "title": title,
        "language": "html", "source": page_of(id, revision) } })
}

const VIEWER: &str = "artifact-viewer";
const PAGE: &str = "claude-page-viewer";
const AGENT: &str = "subagent-panel";

impl Window_<'_> {
    /// Sends a message in the chat `chat`, whose reply runs until the test ends it.
    fn ask(&mut self, chat: &str) -> SharedString {
        let id = SharedString::from(chat.to_owned());
        let sending = self.cx.update(|_, cx| {
            let replies = cx.model().replies.clone();
            let letter = Letter {
                message: Some(Value::Object(user_message("Do it"))),
                ..Letter::default()
            };
            replies.update(cx, |replies, cx| replies.send(&id, letter, cx))
        });
        settle(self.cx);
        match futures::executor::block_on(sending) {
            Ok(Sent::Sent { run }) => run,
            other => panic!("it did not go: {other:?}"),
        }
    }

    fn says(&mut self, run: &str, events: Vec<Value>) {
        self.staged.says(run, events);
        settle(self.cx);
    }

    fn ends(&mut self, run: &str, status: &str) {
        self.staged.ends(run, status);
        settle(self.cx);
    }

    fn goes(&mut self, to: Place) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        settle(self.cx);
    }

    fn goes_to(&mut self, chat: &str) {
        self.goes(Place::Chat(chat.to_owned().into()));
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    fn is_shown(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    fn is_wide(&mut self, wide: f32) {
        self.cx.simulate_resize(size(px(wide), px(900.)));
        settle(self.cx);
    }

    /// Whether `panel` stands beside the chat rather than over the window.
    fn is_docked(&mut self, panel: &'static str) -> bool {
        let shown = self.is_shown(panel);
        shown && !self.cx.update(|_, cx| others_open(&[], cx))
    }

    fn is_large(&mut self, panel: &'static str) -> bool {
        self.is_shown(panel) && self.cx.update(|_, cx| others_open(&[], cx))
    }

    #[track_caller]
    fn is_read(&mut self, text: &str) {
        let lines = reads(self.cx);
        let words = |line: &String| line.split_once(' ').map(|(_, words)| words.to_owned());
        let found = lines
            .iter()
            .any(|line| words(line).as_deref() == Some(text));
        assert!(found, "nothing reads {text}: {lines:#?}");
    }

    fn reads(&mut self, text: &str) -> bool {
        let lines = reads(self.cx);
        lines.iter().any(|line| line.ends_with(text))
    }
}

/// Each chat keeps its own side panel while others are shown, which comes back without the keyboard.
#[gpui_kit::test]
fn each_chat_keeps_its_own_panel(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    window.ends(&run, "complete");
    assert!(window.is_docked(VIEWER));
    // A chat without a panel has none.
    window.goes_to("second");
    assert!(!window.is_shown(VIEWER));
    let run = window.ask("second");
    window.says(&run, vec![show("clock", 1, "Clock")]);
    window.is_read("Clock");
    window.click("write");
    window.goes_to("first");
    window.is_read("Counter");
    assert!(!window.reads("Clock"));
    assert_eq!(
        focused(window.cx),
        None,
        "the panel leaves the keyboard alone"
    );
    // Closing one closes it for its chat alone.
    window.click("artifact-viewer/close");
    assert!(!window.is_shown(VIEWER));
    window.goes_to("second");
    assert!(window.is_docked(VIEWER));
    window.goes_to("first");
    assert!(!window.is_shown(VIEWER));
    // A page of the window's hides it, and leads back to it.
    window.goes_to("second");
    window.goes(Place::Settings);
    assert!(!window.is_shown(VIEWER));
    window.goes_to("second");
    assert!(window.is_docked(VIEWER));
    // What lies over the window belongs to the moment: it closes when its chat is left.
    window.click("artifact-viewer/turn");
    assert!(window.is_large(VIEWER));
    window.goes_to("first");
    window.goes_to("second");
    assert!(!window.is_shown(VIEWER));
}

#[gpui_kit::test]
fn an_artifact_opens_as_its_reply_makes_it_changes_it_or_makes_another(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.click("write");
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Quarterly report")]);
    assert!(window.is_docked(PAGE));
    window.is_read("Quarterly report");
    // It names the account whose session it is in.
    window.is_read("Work");
    let web = window.browsing.of(&address(REPORT));
    web.say(Told::Shown, window.cx);
    // Changed, it loads again where it is.
    window.says(&run, vec![publish(REPORT, 2, "Quarterly report, checked")]);
    window.is_read("Quarterly report, checked");
    assert_eq!(web.heard("load again").len(), 1);
    // Another takes its place.
    window.says(&run, vec![publish(NOTES, 1, "Release notes")]);
    window.is_read("Release notes");
    assert!(!window.reads("Quarterly report, checked") || window.is_docked(PAGE));
    // A page of the reply's own follows the same rule, and the reply's end leaves it there.
    window.says(&run, vec![show("counter", 1, "Counter")]);
    assert!(window.is_docked(VIEWER));
    assert!(!window.is_shown(PAGE));
    window.browsing.load(window.cx);
    window.browsing.of(&page_of("counter", 1));
    window.says(&run, vec![show("counter", 2, "Counter")]);
    window.browsing.load(window.cx);
    window.browsing.of(&page_of("counter", 2));
    window.ends(&run, "complete");
    assert!(window.is_docked(VIEWER));
    assert_eq!(window.cx.opened_url(), None, "nothing went to the browser");
}

#[gpui_kit::test]
fn one_the_reader_closed_stays_closed_until_they_write_again(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report 1")]);
    window.click("claude-page-viewer/close");
    window.says(&run, vec![publish(REPORT, 2, "Report 2")]);
    assert!(!window.is_shown(PAGE));
    window.is_read("Report 2 claude.ai");
    // Another is not the one they closed.
    window.says(&run, vec![publish(NOTES, 1, "Release notes")]);
    window.is_read("Release notes");
    assert!(window.is_docked(PAGE));
    // A steer asks for what comes next.
    window.click("claude-page-viewer/close");
    let steer = json!({ "kind": "steering", "steering": {
        "id": "00000000-0000-4000-8000-0000000000b1", "runId": run, "text": "Go on",
        "sequence": 1 } });
    window.says(&run, vec![steer]);
    assert!(!window.is_shown(PAGE));
    window.says(&run, vec![publish(REPORT, 3, "Report 3")]);
    assert!(window.is_docked(PAGE));
    // So does an answer.
    window.click("claude-page-viewer/close");
    let answered = json!({ "kind": "question", "question": {
        "id": "00000000-0000-4000-8000-0000000000b2", "revision": 2, "status": "answered",
        "questions": [], "answers": {} } });
    window.says(&run, vec![answered, publish(REPORT, 4, "Report 4")]);
    assert!(window.is_docked(PAGE));
    // And the next message, whose reply counts its revisions from one.
    window.click("claude-page-viewer/close");
    window.ends(&run, "complete");
    let run = window.ask("first");
    assert!(!window.is_shown(PAGE));
    window.says(&run, vec![publish(REPORT, 1, "Report 5")]);
    window.is_read("Report 5");
}

#[gpui_kit::test]
fn one_opens_beside_its_own_chat_while_the_reader_is_elsewhere(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.goes_to("second");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    assert!(!window.is_shown(VIEWER));
    window.goes_to("first");
    assert!(window.is_docked(VIEWER));
    window.is_read("Counter");
    window.goes(Place::Settings);
    let more = vec![show("counter", 2, "Counter"), show("clock", 1, "Clock")];
    window.says(&run, more);
    window.goes_to("first");
    window.is_read("Clock");
}

#[gpui_kit::test]
fn one_read_large_stays_and_the_next_waits_behind_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    window.browsing.load(window.cx);
    let opened = window.browsing.count();
    window.click("artifact-viewer/turn");
    assert!(window.is_large(VIEWER));
    assert_eq!(focused(window.cx), None, "the keyboard came by a press");
    let next = vec![show("clock", 1, "Clock"), publish(REPORT, 1, "Report")];
    window.says(&run, next);
    window.is_read("Counter");
    assert!(window.is_large(VIEWER));
    assert_eq!(
        window.browsing.count(),
        opened,
        "the page went on as it was"
    );
    // Closing it shows the latest beside the chat.
    keys("escape", window.cx);
    assert!(!window.is_shown(VIEWER));
    assert!(window.is_docked(PAGE));
    window.click("claude-page-viewer/close");
    assert!(!window.is_shown(PAGE));
}

#[gpui_kit::test]
fn a_window_without_room_shows_one_over_the_chat(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.is_wide(1000.);
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    assert!(window.is_large(VIEWER));
    // What comes next waits behind what they read.
    window.says(&run, vec![show("clock", 1, "Clock")]);
    window.is_read("Counter");
    window.click("artifact-viewer/close");
    window.is_read("Clock");
    window.click("artifact-viewer/close");
    assert!(!window.is_shown(VIEWER));
    // One its reply opened beside the chat goes while there is no room for it.
    window.is_wide(1400.);
    window.says(&run, vec![show("map", 1, "Map")]);
    assert!(window.is_docked(VIEWER));
    window.is_wide(1000.);
    assert!(!window.is_shown(VIEWER));
    window.is_wide(1400.);
    assert!(window.is_docked(VIEWER));
    // One the reader opened stays with them, as a drawer.
    window.click("artifact-viewer/turn");
    window.click("artifact-viewer/turn");
    window.is_wide(1000.);
    assert!(window.is_large(VIEWER));
}

#[gpui_kit::test]
fn a_page_written_in_the_answer_opens_once_its_reply_completes(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let written = |title: &str| {
        let text = format!("Here it is.\n\n```html {title}\n<h1>{title}</h1>\n```\n\nTry it.");
        json!({ "kind": "text", "text": text })
    };
    let run = window.ask("first");
    window.says(&run, vec![written("Counter")]);
    assert!(!window.is_shown(VIEWER));
    window.ends(&run, "complete");
    assert!(window.is_docked(VIEWER));
    window.is_read("Counter");
    window.click("artifact-viewer/close");
    // A stopped reply delivered nothing, and html it only explains is code.
    let run = window.ask("first");
    window.says(&run, vec![written("Clock")]);
    window.ends(&run, "cancelled");
    assert!(!window.is_shown(VIEWER));
    let run = window.ask("first");
    let snippet = "Use flexbox:\n\n```html\n<div>Hi</div>\n```";
    window.says(&run, vec![json!({ "kind": "text", "text": snippet })]);
    // It still opens as an artifact from beneath the answer.
    window.is_read("HTML artifact 1 Open HTML");
    window.ends(&run, "complete");
    assert!(!window.is_shown(VIEWER));
}

#[gpui_kit::test]
fn one_that_follows_what_is_written_to_it_stays_loaded(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    let live = |revision: u64| {
        let mut event = publish(REPORT, revision, &format!("Tracker {revision}"));
        event["live"] = true.into();
        event
    };
    window.says(&run, vec![live(1)]);
    window.is_read("Tracker 1");
    let web = window.browsing.of(&address(REPORT));
    web.say(Told::Shown, window.cx);
    window.says(&run, vec![live(2)]);
    window.is_read("Tracker 2");
    assert!(web.heard("load again").is_empty());
    window.says(&run, vec![publish(REPORT, 3, "Tracker 3")]);
    window.is_read("Tracker 3");
    assert_eq!(web.heard("load again").len(), 1);
}

/// A window that begins anew hears all of its reply again, and opens only what comes from then on.
#[gpui_kit::test]
fn what_a_message_held_before_is_no_news(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    window.cx.update(|_, cx| {
        begin(cx);
        SidePanels::of(cx).update(cx, |sides, _| sides.shows_sites = true);
        // The app tells the window of the reply again.
        let replies = cx.model().replies.clone();
        let chat = SharedString::from("first");
        replies.update(cx, |_, cx| {
            cx.emit(crate::model::ReplyTold::Began { chat });
        });
    });
    settle(window.cx);
    assert!(!window.is_shown(PAGE));
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    assert!(!window.is_shown(PAGE));
    window.says(&run, vec![publish(REPORT, 2, "Annual report")]);
    window.is_read("Annual report");
    assert!(window.is_docked(PAGE));
}

/// Where the window shows no claude.ai pages one goes to the browser, once.
#[gpui_kit::test]
fn a_page_goes_to_the_browser_where_the_window_shows_none(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.cx.update(|_, cx| {
        SidePanels::of(cx).update(cx, |sides, _| sides.shows_sites = false);
    });
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    assert_eq!(window.cx.opened_url(), Some(address(REPORT)));
    window.is_read("Report Open on claude.ai");
    window.says(&run, vec![publish(NOTES, 1, "Notes")]);
    assert_eq!(window.cx.opened_url(), Some(address(NOTES)));
    // Each time is another tab: the same one opens no second time by itself.
    window.says(&run, vec![publish(REPORT, 2, "Report")]);
    assert_eq!(window.cx.opened_url(), Some(address(NOTES)));
    assert!(!window.is_shown(PAGE));
}

/// A page that could not open says why where it would be, and Reload tries again.
#[gpui_kit::test]
fn a_page_that_cannot_open_says_why(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    let web = window.browsing.of(&address(REPORT));
    let opened = window.browsing.count();
    web.say(Told::Failed("claude.ai did not start.".into()), window.cx);
    window.click("claude-page-viewer/reload");
    assert_eq!(window.browsing.count(), opened + 1);
    window.click("claude-page-viewer/browser");
    assert_eq!(window.cx.opened_url(), Some(address(REPORT)));
}

/// A reply another computer runs tells this window of itself with the chat alone, as that is synced.
#[gpui_kit::test]
fn what_a_reply_makes_on_another_computer_opens_too(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.goes_to("far");
    let run = window.ask("far");
    let comes = |window: &mut Window_, status: &str, revision: u64, title: &str| {
        let card = publish(REPORT, revision, title)["publishedArtifact"].clone();
        let chat = far(
            json!([{ "id": "reply", "role": "assistant", "status": status,
            "runId": run, "createdAt": "", "blocks": [], "publishedArtifacts": [card] }]),
        );
        let taken = json!({ "chats": [{ "id": "far", "file": title, "chat": chat }] });
        let staged = window.staged.clone();
        staged.answers("adopt_chats", move |_| Ok(taken.clone()));
        window.cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, _| workspace.read_again(&"far".into()));
        });
        settle(window.cx);
    };
    comes(&mut window, "running", 1, "Report");
    window.is_read("Report");
    assert!(window.is_docked(PAGE));
    // What the reader closed stays closed, and what came before is no news.
    window.click("claude-page-viewer/close");
    comes(&mut window, "running", 2, "Annual report");
    comes(&mut window, "complete", 2, "Annual report");
    assert!(!window.is_shown(PAGE));
}
