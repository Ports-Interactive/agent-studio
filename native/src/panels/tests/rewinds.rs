//! What stands beside a chat as that is rewound, as the rewind is taken back, and as the chat goes on: a
//! rewind takes messages back, and leaves what its reader looks at as it is.
use super::*;
use crate::history;

/// A message its user wrote.
fn asked(id: &str) -> Value {
    json!({ "id": id, "role": "user", "status": "complete", "createdAt": "",
        "blocks": [{ "type": "markdown", "text": "Do it" }] })
}

/// Asks for something in the first chat, whose reply reports `event` and ends, saved with what it made.
fn makes(window: &mut Desk, event: Value) {
    let (field, made) = match event.get("artifact") {
        Some(own) => ("artifacts", own.clone()),
        None => ("publishedArtifacts", event["publishedArtifact"].clone()),
    };
    let run = window.ask("first");
    window.says(&run, vec![event]);
    window.staged.records(&run, json!({ field: [made] }));
    window.ends(&run, "complete");
}

/// How many messages the first chat has.
fn count(window: &mut Desk) -> usize {
    window.cx.update(|_, cx| {
        let held = cx.model().workspace.read(cx).held("first").unwrap();
        held.read(cx).messages.len()
    })
}

/// Rewinds the first chat to before the last message its user wrote.
fn rewinds(window: &mut Desk) {
    window
        .staged
        .answers("release_conversation", |_| Ok(Value::Null));
    let before = count(window);
    window.cx.update(|_, cx| {
        let held = cx.model().workspace.read(cx).held("first").unwrap();
        let mut messages = held.read(cx).messages.iter().rev();
        let mine = messages.find(|message| !message.is_reply()).unwrap();
        let mine = mine.id.clone();
        history::rewind(&"first".into(), Some(&mine), cx);
    });
    settle(window.cx);
    assert_eq!(count(window), before - 2, "it was rewound");
}

/// Takes back what was rewound since a message went last.
fn takes_that_back(window: &mut Desk) {
    let before = count(window);
    window
        .cx
        .update(|_, cx| history::undo_rewind(&"first".into(), cx));
    settle(window.cx);
    assert!(count(window) > before, "the rewind was taken back");
}

/// An artifact on claude.ai is there as it was: it neither closes nor loads again, until the next reply
/// publishes it.
#[gpui_kit::test]
fn an_artifact_stays_through_a_rewind(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    makes(&mut window, publish(REPORT, 1, "Report"));
    makes(&mut window, publish(REPORT, 1, "Report, checked"));
    window.shows("Report, checked");
    let web = window.browsing.of(&address(REPORT));
    web.say(Told::Shown, window.cx);
    let (at, opened) = (window.at(), window.browsing.count());
    let stays = |window: &mut Desk, when: &str| {
        assert_eq!(window.page().as_deref(), Some("Report, checked"), "{when}");
        assert_eq!(window.at(), at, "{when}");
        assert!(web.heard("load again").is_empty(), "{when}");
        assert_eq!(window.browsing.count(), opened, "{when}");
    };
    rewinds(&mut window);
    stays(&mut window, "rewound");
    takes_that_back(&mut window);
    stays(&mut window, "taken back");
    rewinds(&mut window);
    stays(&mut window, "rewound again");
    let run = window.ask("first");
    stays(&mut window, "the next message went");
    window.says(&run, vec![publish(REPORT, 1, "Report, again")]);
    window.shows("Report, again");
}

/// A page of a reply's own stays at the version its reader looks at, whether they opened it or it did by
/// itself, and goes on to the next one.
#[gpui_kit::test]
fn a_page_stays_at_its_version_through_a_rewind(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    makes(&mut window, show_("notes", 1, "Notes 1"));
    makes(&mut window, show_("notes", 2, "Notes 2"));
    for by_hand in [false, true] {
        if by_hand {
            let message = message_of(&mut window);
            let id = "notes".into();
            window.opens(Beside::Artifact { message, id });
        }
        window.shows("Notes 2");
        window.browsing.load(window.cx);
        let opened = window.browsing.count();
        rewinds(&mut window);
        window.shows("Notes 2");
        window.is_told("a page whose reply was taken back");
        takes_that_back(&mut window);
        window.shows("Notes 2");
        window.browsing.of(&page_of("notes", 2));
        assert_eq!(window.browsing.count(), opened, "it runs on as it was");
    }
    rewinds(&mut window);
    let run = window.ask("first");
    window.shows("Notes 2");
    window.says(&run, vec![show_("notes", 1, "Notes 3")]);
    window.shows("Notes 3");
}

/// The message of the first reply that made something.
fn first_reply(window: &mut Desk) -> SharedString {
    window.cx.update(|_, cx| {
        let held = cx.model().workspace.read(cx).held("first").unwrap();
        let messages = &held.read(cx).messages;
        let reply = messages.iter().find(|message| message.is_reply());
        reply.unwrap().id.clone()
    })
}

/// An earlier version its reader looks at stays too, and goes on to the next one once a rewind has made
/// it the last.
#[gpui_kit::test]
fn an_earlier_version_stays_through_a_rewind(cx: &mut TestAppContext) {
    let notes = |id: &str, title: &str| {
        let own = show_("notes", 1, title)["artifact"].clone();
        crate::panel::tests::reply(id, json!({ "artifacts": [own] }))
    };
    let (one, two) = (notes("one", "Notes 1"), notes("two", "Notes 2"));
    let mut window = open(json!([asked("first"), one, asked("then"), two]), cx);
    let (message, id) = ("one".into(), "notes".into());
    window.opens(Beside::Artifact { message, id });
    window.shows("Notes 1");
    rewinds(&mut window);
    window.shows("Notes 1");
    takes_that_back(&mut window);
    window.shows("Notes 1");
    // Chosen among the versions of the page, it is looked back at whatever comes.
    window.click("page/version");
    keys("end enter", window.cx);
    window.shows("Notes 1");
    rewinds(&mut window);
    let run = window.ask("first");
    window.shows("Notes 1");
    window.says(&run, vec![show_("notes", 1, "Notes 3")]);
    window.shows("Notes 3");
}

/// A page that shows what is written to it as that changes goes on doing so after a rewind.
#[gpui_kit::test]
fn a_page_that_follows_what_is_written_to_it_stays_loaded_after_a_rewind(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let live = |title: &str| {
        let mut event = publish(REPORT, 1, title);
        event["live"] = true.into();
        event
    };
    makes(&mut window, live("Tracker 1"));
    let (message, id) = (first_reply(&mut window), REPORT.into());
    window.opens(Beside::Page { message, id });
    let web = window.browsing.of(&address(REPORT));
    web.say(Told::Shown, window.cx);
    makes(&mut window, live("Tracker 2"));
    window.shows("Tracker 2");
    rewinds(&mut window);
    window.shows("Tracker 2");
    let run = window.ask("first");
    window.says(&run, vec![live("Tracker 3")]);
    window.shows("Tracker 3");
    assert!(web.heard("load again").is_empty());
}

/// What a rewind took back is no longer what the reader has of the chat: the next page a reply makes
/// takes its place, whoever opened it.
#[gpui_kit::test]
fn what_was_taken_back_gives_way_to_the_next(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    makes(&mut window, show_("counter", 1, "Counter"));
    let (message, id) = (message_of(&mut window), "counter".into());
    window.opens(Beside::Artifact { message, id });
    rewinds(&mut window);
    window.shows("Counter");
    let run = window.ask("first");
    window.shows("Counter");
    window.says(&run, vec![show_("clock", 1, "Clock")]);
    window.shows("Clock");
}

/// So is a plan whose reply was taken back, in whose place the panel has its tabs.
#[gpui_kit::test]
fn a_plan_that_was_taken_back_gives_way_too(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    makes(&mut window, show_("counter", 1, "Counter"));
    let plan = At::of("plan", message_of(&mut window));
    window
        .cx
        .update(|_, cx| show(&"first".into(), Tab::Work, Some(plan), cx));
    settle(window.cx);
    rewinds(&mut window);
    let run = window.ask("first");
    window.says(&run, vec![show_("clock", 1, "Clock")]);
    window.shows("Clock");
}

/// One put away after a rewind stays away as that is taken back, and nothing an earlier reply made opens
/// as the chat ends with it again, whether it asked to be opened then or not.
#[gpui_kit::test]
fn nothing_opens_by_itself_as_a_chat_goes_back(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let mut quiet = publish(NOTES, 1, "Release notes");
    quiet["open"] = false.into();
    makes(&mut window, quiet);
    window.shows(None);
    makes(&mut window, show_("counter", 1, "Counter"));
    makes(&mut window, show_("clock", 1, "Clock"));
    window.shows("Clock");
    rewinds(&mut window);
    window.shows("Clock");
    rewinds(&mut window);
    window.shows("Clock");
    takes_that_back(&mut window);
    window.shows("Clock");
    for closes in ["panel/back", "panel/close"] {
        let (message, id) = (message_of(&mut window), "clock".into());
        window.opens(Beside::Artifact { message, id });
        rewinds(&mut window);
        window.shows("Clock");
        window.click(closes);
        window.shows(None);
        takes_that_back(&mut window);
        window.shows(None);
        rewinds(&mut window);
        window.shows(None);
        takes_that_back(&mut window);
    }
}

/// A file stays too, without what is asked of its reply.
#[gpui_kit::test]
fn a_file_stays_through_a_rewind(cx: &mut TestAppContext) {
    let file = json!({ "index": 0, "name": "notes.md", "mediaType": "text/markdown", "bytes": 12 });
    let group = json!({ "id": "notes", "revision": 1, "runId": "run-one", "toolId": "call",
        "files": [file] });
    let reply = crate::panel::tests::reply("one", json!({ "laterSentFiles": [group] }));
    let mut window = open(json!([asked("asked"), reply]), cx);
    window.staged.answers("read_tool_output_document", |_| {
        Ok(json!({ "text": "Tides turn.", "bytes": 12, "complete": true }))
    });
    window.click("tab/Results");
    window.click("made/one/notes/0");
    window.is_seen("Tides turn.");
    assert!(window.is_shown("page/save"));
    rewinds(&mut window);
    window.shows("notes.md");
    window.is_seen("Tides turn.");
    assert!(!window.is_shown("page/save") && !window.is_shown("page/large"));
    window.is_told("a file whose reply was taken back");
    takes_that_back(&mut window);
    window.shows("notes.md");
    assert!(window.is_shown("page/save") && window.is_shown("page/large"));
}

/// A sub-agent's work is told from its reply alone, and goes with that until the rewind is taken back.
#[gpui_kit::test]
fn a_sub_agents_work_goes_with_its_reply(cx: &mut TestAppContext) {
    let mut messages = vec![asked("asked")];
    messages.extend(reader::agents().as_array().unwrap().iter().cloned());
    let mut window = open(messages.into(), cx);
    window.opens(reader::agent("reader"));
    window.is_seen("Explore the auth flow");
    rewinds(&mut window);
    assert!(!window.reads("Explore the auth flow"));
    window.is_seen("This agent is gone.");
    takes_that_back(&mut window);
    window.is_seen("Explore the auth flow");
}
