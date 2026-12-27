//! What a user does with what opens beside a chat, and what its replies open by themselves, in a window
//! that is never shown (tests/side-panels.spec.ts, artifact-opens.spec.ts, artifact-cards.spec.ts and
//! subagent-panel.spec.ts).
mod reader;
mod rewinds;
mod sizes;

use super::*;
use crate::{
    chat::Of,
    model::{HasModel, Place},
    panel::tests::{Desk, chat, open_with, workspace},
    testing::{keys, settle},
    web::Told,
};
use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use std::rc::Rc;

/// A chat whose replies another computer runs.
fn far(messages: Value) -> Value {
    let mut chat = chat("far", "Far", messages);
    chat["settings"]["connectionId"] = "theirs".into();
    chat
}

/// The cards of the last reply of the chat that shows, as the chat draws them.
fn cards(
    shown: &SharedString,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> Vec<gpui_kit::AnyElement> {
    let Some(held) = cx.model().workspace.read(cx).held(shown) else {
        return Vec::new();
    };
    let last = held.read(cx).messages.last().map(|last| last.id.clone());
    let Some(message) = last else {
        return Vec::new();
    };
    let of = Of {
        chat: held,
        chat_id: shown.clone(),
        message,
        last: true,
        read_only: false,
    };
    let made = super::cards(&of, cx).into_iter();
    let mut all: Vec<crate::chat::Piece> = made.map(|(_, piece)| piece).collect();
    let records = of.read(cx).map(|message| message.artifacts.clone());
    for record in records.into_iter().flatten() {
        all.extend(card(&of, &record.id, cx));
    }
    all.into_iter()
        .map(|piece| (piece.draw)(window, cx))
        .collect()
}

/// The window of three chats, the first of which it shows, holding `messages`.
fn open(messages: Value, cx: &mut TestAppContext) -> Desk<'_> {
    let chats = vec![
        chat("first", "First", messages),
        chat("second", "Second", json!([])),
        far(json!([])),
    ];
    open_with(
        workspace(chats, json!({})),
        "first",
        |_| {},
        Rc::new(cards),
        cx,
    )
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
fn show_(id: &str, revision: u64, title: &str) -> Value {
    json!({ "kind": "artifact", "artifact": { "id": id, "revision": revision, "title": title,
        "language": "html", "source": page_of(id, revision) } })
}

impl Desk<'_> {
    /// The name of the page inside the side panel of the chat that shows.
    fn page(&mut self) -> Option<String> {
        let at = self.at().1?;
        let shown = self.is_shown("panel");
        self.cx.update(|_, cx| {
            let chat = cx.model().nav.read(cx).chat().cloned()?;
            let sides = SidePanels::of(cx);
            let viewer = sides.update(cx, |sides, cx| sides.viewer(&chat, &at, cx))?;
            shown.then(|| viewer.title(cx).to_string())
        })
    }

    #[track_caller]
    fn shows(&mut self, page: impl Into<Option<&'static str>>) {
        assert_eq!(self.page().as_deref(), page.into());
    }

    fn opens(&mut self, what: Beside) {
        self.cx
            .update(|_, cx| super::open(&"first".into(), what, cx));
        settle(self.cx);
    }
}

/// Each chat keeps what its own side panel shows while others are looked at.
#[gpui_kit::test]
fn each_chat_keeps_its_own_page(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    window.ends(&run, "complete");
    window.shows("Counter");
    window.goes_to("second");
    window.shows(None);
    let run = window.ask("second");
    window.says(&run, vec![show_("clock", 1, "Clock")]);
    window.shows("Clock");
    window.goes_to("first");
    window.shows("Counter");
    assert_eq!(
        crate::testing::focused(window.cx),
        None,
        "the keyboard stays where it was"
    );
    // Going back from one leaves the other chat's there.
    window.click("panel/back");
    window.shows(None);
    window.goes_to("second");
    window.shows("Clock");
    // A page of the window's own hides it, and leads back to it.
    window.goes(Place::Settings);
    assert!(!window.is_shown("panel"));
    window.goes_to("second");
    window.shows("Clock");
}

#[gpui_kit::test]
fn an_artifact_opens_as_its_reply_makes_it_changes_it_or_makes_another(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Quarterly report")]);
    window.shows("Quarterly report");
    // It names the account whose session it is in.
    window.is_seen("Work");
    let web = window.browsing.of(&address(REPORT));
    web.say(Told::Shown, window.cx);
    // Changed, it loads again where it is.
    window.says(&run, vec![publish(REPORT, 2, "Quarterly report, checked")]);
    window.shows("Quarterly report, checked");
    assert_eq!(web.heard("load again").len(), 1);
    // Another takes its place.
    window.says(&run, vec![publish(NOTES, 1, "Release notes")]);
    window.shows("Release notes");
    // A page of the reply's own follows the same rule, and the reply's end leaves it there.
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    window.shows("Counter");
    window.browsing.load(window.cx);
    window.browsing.of(&page_of("counter", 1));
    window.says(&run, vec![show_("counter", 2, "Counter")]);
    window.browsing.load(window.cx);
    window.browsing.of(&page_of("counter", 2));
    window.ends(&run, "complete");
    window.shows("Counter");
    assert_eq!(window.cx.opened_url(), None, "nothing went to the browser");
}

/// A panel its reader closed stays closed, whatever its replies make.
#[gpui_kit::test]
fn a_panel_the_reader_closed_stays_closed(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report 1")]);
    window.shows("Report 1");
    window.click("panel/close");
    window.says(&run, vec![publish(REPORT, 2, "Report 2")]);
    window.says(&run, vec![publish(NOTES, 1, "Release notes")]);
    assert!(!window.is_shown("panel"));
    // Its card says it is there all the same.
    window.is_read("Report 2 Page");
    // What they open themselves is theirs, and nothing takes its place.
    let message = message_of(&mut window);
    window.opens(Beside::Page {
        message,
        id: REPORT.into(),
    });
    window.shows("Report 2");
    window.says(&run, vec![publish(NOTES, 2, "Release notes")]);
    window.shows("Report 2");
    window.click("panel/back");
    window.says(&run, vec![publish(NOTES, 3, "Release notes 3")]);
    window.shows("Release notes 3");
}

/// The last reply of the first chat.
fn message_of(window: &mut Desk) -> SharedString {
    window.cx.update(|_, cx| {
        let held = cx.model().workspace.read(cx).held("first").unwrap();
        let held = held.read(cx);
        held.messages
            .iter()
            .rev()
            .find(|message| message.is_reply())
            .unwrap()
            .id
            .clone()
    })
}

/// Nothing opens by itself where one said so under What it does.
#[gpui_kit::test]
fn pages_open_by_themselves_only_where_one_wants_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.arranges(|own| own.acts.pages = false);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    window.shows(None);
    window.arranges(|own| own.acts.pages = true);
    window.says(&run, vec![publish(REPORT, 2, "Report 2")]);
    window.shows("Report 2");
}

/// What the reader has open inside the panel stays while a reply makes something else.
#[gpui_kit::test]
fn what_the_reader_opened_stays(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.click("tile/time");
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    assert_eq!(window.at().1.map(|at| at.kind), Some("time"));
    window.click("panel/back");
    window.says(&run, vec![show_("counter", 2, "Counter")]);
    window.shows("Counter");
}

#[gpui_kit::test]
fn one_opens_beside_its_own_chat_while_the_reader_is_elsewhere(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.goes_to("second");
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    window.shows(None);
    window.goes_to("first");
    window.shows("Counter");
    window.goes(Place::Settings);
    let more = vec![show_("counter", 2, "Counter"), show_("clock", 1, "Clock")];
    window.says(&run, more);
    window.goes_to("first");
    window.shows("Clock");
}

/// One read as large as the window stays there, and the next waits beside the chat.
#[gpui_kit::test]
fn one_read_large_stays_and_the_next_waits_behind_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    window.browsing.load(window.cx);
    window.click("page/large");
    assert!(window.is_shown("page-viewer"));
    window.is_told("a page as large as the window");
    window.says(&run, vec![show_("clock", 1, "Clock")]);
    assert!(window.is_shown("page-viewer"));
    keys("escape", window.cx);
    assert!(!window.is_shown("page-viewer"));
    window.shows("Clock");
}

/// Without room beside the page nothing lies over what the reader does: it waits until they look.
#[gpui_kit::test]
fn a_window_without_room_is_left_alone(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.is_wide(700.);
    let run = window.ask("first");
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    assert!(!window.is_shown("panel"));
    window
        .cx
        .update(|window, cx| crate::frame::toggle_panel(window, cx));
    settle(window.cx);
    window.shows("Counter");
    window.is_wide(1400.);
    window.shows("Counter");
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
    window.shows(None);
    window.ends(&run, "complete");
    window.shows("Counter");
    window.click("panel/back");
    // A stopped reply delivered nothing, and html it only explains is code.
    let run = window.ask("first");
    window.says(&run, vec![written("Clock")]);
    window.ends(&run, "cancelled");
    window.shows(None);
    let run = window.ask("first");
    let snippet = "Use flexbox:\n\n```html\n<div>Hi</div>\n```";
    window.says(&run, vec![json!({ "kind": "text", "text": snippet })]);
    window.ends(&run, "complete");
    window.shows(None);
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
    window.shows("Tracker 1");
    let web = window.browsing.of(&address(REPORT));
    web.say(Told::Shown, window.cx);
    window.says(&run, vec![live(2)]);
    window.shows("Tracker 2");
    assert!(web.heard("load again").is_empty());
    window.says(&run, vec![publish(REPORT, 3, "Tracker 3")]);
    window.shows("Tracker 3");
    assert_eq!(web.heard("load again").len(), 1);
}

/// A window that begins anew hears all of its reply again, and opens only what comes from then on.
#[gpui_kit::test]
fn what_a_message_held_before_is_no_news(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    window.click("panel/back");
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
    window.shows(None);
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    window.shows(None);
    window.says(&run, vec![publish(REPORT, 2, "Annual report")]);
    window.shows("Annual report");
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
    window.is_read("Report Page");
    window.says(&run, vec![publish(NOTES, 1, "Notes")]);
    assert_eq!(window.cx.opened_url(), Some(address(NOTES)));
    // Each time is another tab: the same one opens no second time by itself.
    window.says(&run, vec![publish(REPORT, 2, "Report")]);
    assert_eq!(window.cx.opened_url(), Some(address(NOTES)));
    window.shows(None);
}

/// A page that could not open says why where it would be, and is asked for again.
#[gpui_kit::test]
fn a_page_that_cannot_open_says_why(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![publish(REPORT, 1, "Report")]);
    let web = window.browsing.of(&address(REPORT));
    let opened = window.browsing.count();
    web.say(Told::Failed("claude.ai did not start.".into()), window.cx);
    window.click("page/again");
    assert_eq!(window.browsing.count(), opened + 1);
    window.click("page/browser");
    assert_eq!(window.cx.opened_url(), Some(address(REPORT)));
}

/// A reply another computer runs tells this window of itself with the chat alone, as that is synced.
#[gpui_kit::test]
fn what_a_reply_makes_on_another_computer_opens_too(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.goes_to("far");
    let run = window.ask("far");
    let comes = |window: &mut Desk, status: &str, revision: u64, title: &str| {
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
    window.shows("Report");
    // A panel the reader closed stays closed, and what came before is no news.
    window.click("panel/close");
    comes(&mut window, "running", 2, "Annual report");
    comes(&mut window, "complete", 2, "Annual report");
    assert!(!window.is_shown("panel"));
}

/// A file is read beside its chat, opened as large as the window from there, and saved.
#[gpui_kit::test]
fn a_file_beside_its_chat_is_opened_large_and_saved(cx: &mut TestAppContext) {
    let file = json!({ "index": 0, "name": "notes.md", "mediaType": "text/markdown", "bytes": 12 });
    let group = json!({ "id": "notes", "revision": 1, "runId": "run-one", "toolId": "call",
        "files": [file] });
    let one = crate::panel::tests::reply("one", json!({ "laterSentFiles": [group] }));
    let mut window = open(json!([one]), cx);
    window.staged.answers("read_tool_output_document", |_| {
        Ok(json!({ "text": "Tides turn.", "bytes": 12, "complete": true }))
    });
    window
        .staged
        .answers("read_tool_output_file", |_| Err("It is gone.".into()));
    window.click("tab/Results");
    window.click("made/one/notes/0");
    window.is_seen("Tides turn.");
    window.is_told("a file beside its chat");
    window.click("page/save");
    window.is_seen("It was not saved: It is gone.");
    window.click("page/large");
    assert!(window.is_shown("file-viewer"));
    window.is_told("the file as large as the window");
    keys("escape", window.cx);
    window.shows("notes.md");
}
