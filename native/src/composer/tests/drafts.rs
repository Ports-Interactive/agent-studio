//! What was written and not sent (tests/drafts.spec.ts): it waits in its chat, through a restart of
//! the app and what other devices do.
use super::*;
use crate::{composer, sidebar};

fn two() -> Value {
    workspace(vec![
        chat(ONE, "First", codex(), json!({})),
        chat(TWO, "Second", claude(), json!({})),
    ])
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

/// The drafts file of a device that wrote `text` in the chat `id`.
fn written(id: &str, text: &str) -> Value {
    json!({ "version": 1, "drafts": [{ "key": format!("chat:{id}"), "text": text,
        "updatedAt": 1_790_000_000_000_i64 }] })
}

#[gpui_kit::test]
fn each_chat_keeps_its_unsent_draft(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    stand.fill("Unsent reply for the first chat");
    stand.chat(TWO);
    assert_eq!(stand.text(), "");
    stand.fill("Unsent reply for the second chat");
    stand.chat(ONE);
    assert_eq!(stand.text(), "Unsent reply for the first chat");
    // A page and back leaves it, and it is no part of the workspace.
    stand.go(Place::Settings);
    stand.chat(ONE);
    assert_eq!(stand.text(), "Unsent reply for the first chat");
    let both = [
        "Unsent reply for the first chat",
        "Unsent reply for the second chat",
    ];
    assert_eq!(stand.saved(), both);
    assert!(!stand.app.settings().to_string().contains("Unsent reply"));
    stand.press("enter");
    assert_eq!(stand.last_text(), both[0]);
    assert_eq!(stand.text(), "");
    assert_eq!(stand.saved(), both[1..]);
    // A deleted chat takes its draft along.
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.remove_chats(&[TWO.into()], cx);
        });
    });
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_new_chat_takes_the_keyboard_where_its_user_has_it_so(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("fast");
    stand.new_chat();
    stand.types("a");
    assert_eq!(stand.text(), "a");
    stand
        .cx
        .update(|_, cx| crate::look::set("do.plus", json!(false), cx));
    stand.click("fast");
    stand.new_chat();
    stand.types("b");
    assert_eq!(stand.text(), "", "what had it keeps it");
    stand.cx.update(|_, cx| composer::focus(cx));
    settle(stand.cx);
    stand.types("b");
    assert_eq!(stand.text(), "b");
}

#[gpui_kit::test]
fn a_draft_opens_with_the_caret_behind_it(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    stand.fill("One");
    stand.chat(TWO);
    stand.fill("Two");
    stand.press("home");
    assert_eq!(stand.caret(), 0);
    stand.chat(ONE);
    assert_eq!(stand.caret(), 3);
}

#[gpui_kit::test]
fn a_draft_shows_in_the_open_chat_once_the_drafts_are_read(cx: &mut TestAppContext) {
    let mut stand = open_with(two(), at(ONE), |app| app.holds("load_drafts"), cx);
    assert_eq!(stand.text(), "");
    // What was typed before them follows what was there.
    stand.click("message");
    stand.types("and now");
    let file = written(ONE, "What was there");
    stand.app.release("load_drafts", Ok(file.clone()));
    stand.app.answers("load_drafts", move |_| Ok(file.clone()));
    settle(stand.cx);
    assert_eq!(stand.text(), "What was there\n\nand now");
}

/// An app that ends while the drafts are still read waits for that, with what was typed meanwhile.
#[gpui_kit::test]
fn what_is_typed_before_the_drafts_are_read_is_saved_as_the_app_ends(cx: &mut TestAppContext) {
    let mut stand = open_with(two(), at(ONE), |app| app.holds("load_drafts"), cx);
    stand.click("message");
    stand.types("and now");
    let ended = Rc::new(std::cell::Cell::new(false));
    let ends = ended.clone();
    stand.cx.update(|_, cx| {
        let saved = composer::saved(cx);
        cx.spawn(async move |_| {
            saved.await;
            ends.set(true);
        })
        .detach();
    });
    settle(stand.cx);
    assert!(!ended.get(), "nothing is read yet");
    stand.app.answers("save_drafts", |_| Ok(Value::Null));
    stand.app.holds("save_drafts");
    let file = written(ONE, "What was there");
    stand.app.release("load_drafts", Ok(file.clone()));
    stand.app.answers("load_drafts", move |_| Ok(file.clone()));
    assert_eq!(stand.saved(), ["What was there\n\nand now"]);
    assert!(!ended.get(), "it is not saved yet");
    stand.app.lets_go("save_drafts");
    settle(stand.cx);
    assert!(ended.get());
}

#[gpui_kit::test]
fn a_new_chat_waits_until_it_is_sent(cx: &mut TestAppContext) {
    let mut stand = open(two(), Place::NewChat, cx);
    assert!(stand.scratches().is_empty(), "nothing is written in it");
    stand.fill("First idea\nwith its details");
    let first = stand
        .cx
        .update(|_, cx| cx.model().next.read(cx).scratch().unwrap().id.clone());
    stand.new_chat();
    assert_eq!(stand.text(), "");
    stand.fill("Second idea");
    assert_eq!(stand.scratches(), ["First idea", "Second idea"]);
    // Each keeps its own text.
    let open = |stand: &mut Stand, id: SharedString| {
        stand.cx.update(|_, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.open(&id, How::Here, cx));
        });
        settle(stand.cx);
    };
    open(&mut stand, first.clone());
    assert_eq!(stand.text(), "First idea\nwith its details");
    // One left empty is gone.
    stand.new_chat();
    stand.chat(ONE);
    assert_eq!(stand.scratches(), ["First idea", "Second idea"]);
    let saved = stand.saved();
    assert_eq!(saved, ["First idea\nwith its details", "Second idea"]);

    // The open one that is discarded is emptied where it is; another goes.
    open(&mut stand, first.clone());
    stand.cx.update(|_, cx| composer::discard(&first, cx));
    settle(stand.cx);
    assert_eq!(stand.text(), "");
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.scratches(), ["Second idea"]);
    stand.fill("Keep typing here");
    let second = stand.cx.update(|_, cx| {
        let mut scratches = cx.model().next.read(cx).scratches().iter();
        let found = scratches.find(|scratch| scratch.title == "Second idea");
        found.unwrap().id.clone()
    });
    stand.cx.update(|_, cx| composer::discard(&second, cx));
    assert_eq!(stand.saved(), ["Keep typing here"]);
    assert_eq!(stand.text(), "Keep typing here");
}

/// Two new chats that were never sent: that of `ONE` was written last.
fn two_unsent() -> Value {
    let scratch = |id: &str, text: &str, at: i64| {
        json!({ "key": format!("scratch:{id}"), "text": text, "updatedAt": at,
            "scratch": { "computerId": HERE, "location": folder(), "settings": claude(),
                "createdAt": at } })
    };
    json!({ "version": 1, "drafts": [
        scratch(ONE, "Written last", 1_790_000_000_002_i64),
        scratch(TWO, "Written before", 1_790_000_000_001_i64),
    ] })
}

/// A start of which the drafts are read before the tabs or after, where the tabs `showed` something the last time and
/// one of them had the new chat `TWO`, which was come to from `ONE`. Answers what shows then, and what leads back.
fn starts(showed: &str, drafts_first: bool, cx: &mut TestAppContext) -> (String, Vec<Value>) {
    let mut stand = open_with(two(), Place::NewChat, |app| app.holds("load_drafts"), cx);
    let new = json!({ "page": "start" });
    let before = json!({ "page": "start", "shows": ONE });
    let of = |place: Value, page: &str, way: Value, shows: bool| json!({ "place": place, "page": page, "way": way, "shows": shows });
    let chat = json!({ "page": "chat", "id": ONE });
    let tabs = json!({ "version": 2, "tabs": [
        of(new, TWO, json!([before]), showed == "new"),
        of(chat, "", json!([]), showed == "chat"),
    ] });
    stand.cx.update(|_, cx| {
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, _| frame.before = Some(tabs.to_string()));
    });
    let reads = |stand: &mut Stand| {
        stand.app.release("load_drafts", Ok(two_unsent()));
        settle(stand.cx);
    };
    if drafts_first {
        reads(&mut stand);
    }
    stand.cx.update(|_, cx| crate::frame::open_again(cx));
    settle(stand.cx);
    if !drafts_first {
        reads(&mut stand);
    }
    let kept = stand.cx.update(|_, cx| {
        let kept = cx.model().nav.read(cx).write_tabs(|_| true);
        serde_json::from_str::<Value>(&kept).unwrap()
    });
    let mut tabs = kept["tabs"].as_array().unwrap().iter();
    let shows = tabs.find(|own| own["shows"] == true).unwrap();
    (stand.text(), shows["way"].as_array().unwrap().clone())
}

/// A tab that showed a new chat shows that one again, though another was written in since.
#[gpui_kit::test]
fn a_start_shows_the_new_chat_that_showed(cx: &mut TestAppContext) {
    let (text, way) = starts("new", true, cx);
    assert_eq!(text, "Written before");
    assert_eq!(way, [json!({ "page": "start", "shows": ONE })]);
}

#[gpui_kit::test]
fn so_it_does_where_the_tabs_are_there_before_the_drafts(cx: &mut TestAppContext) {
    let (text, way) = starts("new", false, cx);
    assert_eq!(text, "Written before");
    assert_eq!(way, [json!({ "page": "start", "shows": ONE })]);
}

/// Where a chat showed, it goes on with the one written last, which leads back to the one that was in its tab.
#[gpui_kit::test]
fn a_start_from_a_chat_goes_on_with_the_new_chat_written_last(cx: &mut TestAppContext) {
    let (text, way) = starts("chat", true, cx);
    assert_eq!(text, "Written last");
    assert_eq!(way, [json!({ "page": "start", "shows": TWO })]);
}

#[gpui_kit::test]
fn a_start_goes_on_with_the_new_chat_written_last(cx: &mut TestAppContext) {
    let mut workspace = workspace(vec![]);
    workspace["answers"]["load_drafts"] = two_unsent();
    let mut stand = open_page(workspace, Place::NewChat, cx);
    assert_eq!(stand.text(), "Written last");
    let settings = stand
        .cx
        .update(|_, cx| cx.model().next.read(cx).settings(cx));
    assert_eq!(settings.connection_id.as_deref(), Some(CLAUDE));
    assert_eq!(stand.scratches().len(), 2);
}

#[gpui_kit::test]
fn new_carries_the_rest_of_its_line_into_another_chat(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(TWO), cx);
    stand.fill("/new Third idea");
    stand.press("enter");
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.text(), "Third idea");
    assert_eq!(stand.scratches(), ["Third idea"]);
    // It goes on from the chat it was typed in, whose draft is empty.
    let settings = stand
        .cx
        .update(|_, cx| cx.model().next.read(cx).settings(cx));
    assert_eq!(settings.connection_id.as_deref(), Some(CLAUDE));
    stand.chat(TWO);
    assert_eq!(stand.text(), "");
}

/// Another device deletes the chat `id`, or this one does.
pub(super) fn deletes(stand: &mut Stand, id: &str, here: bool) {
    let id = SharedString::from(id.to_owned());
    if here {
        stand.cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            let gone = [id];
            workspace.update(cx, |workspace, cx| workspace.remove_chats(&gone, cx));
            // Whoever deletes a chat says what shows after it.
            sidebar::leaves(&gone[0], &gone, cx);
        });
    } else {
        stand.app.answers("adopt_chats", move |asked| {
            let gone = json!({ "id": id, "file": "", "chat": null, "kept": [] });
            assert!(asked.to_string().contains(&*id));
            Ok(json!({ "chats": [gone] }))
        });
        stand.cx.update(|_, cx| {
            let client = cx.model().client.clone();
            let changed = json!({ "chats": [], "removed": [ONE], "meta": false });
            client.tell("studio-sync", &changed, cx);
        });
    }
    settle(stand.cx);
}

#[gpui_kit::test]
fn what_is_written_in_a_chat_another_device_deletes_stays(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    stand.fill("Half a thought");
    deletes(&mut stand, ONE, false);
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.text(), "Half a thought");
    assert_eq!(stand.saved(), ["Half a thought"]);
}

#[gpui_kit::test]
fn it_stays_as_well_where_the_chat_s_page_opens_the_new_chat(cx: &mut TestAppContext) {
    let mut stand = open_page(two(), at(ONE), cx);
    stand.fill("Half a thought");
    deletes(&mut stand, ONE, false);
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.text(), "Half a thought");
    assert_eq!(stand.saved(), ["Half a thought"]);
    // Its user's own deletion takes it along.
    stand.chat(TWO);
    stand.fill("Another");
    deletes(&mut stand, TWO, true);
    assert_eq!(stand.place(), Place::Now, "no chat is left");
    assert_eq!(stand.saved(), ["Half a thought"]);
}

#[gpui_kit::test]
fn what_is_written_in_a_chat_its_user_deletes_goes(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    stand.fill("Half a thought");
    deletes(&mut stand, ONE, true);
    assert_eq!(stand.place(), at(TWO), "the next chat takes its place");
    assert_eq!(stand.text(), "");
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn closing_waits_for_a_draft_typed_a_moment_earlier(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    stand.click("message");
    stand.types("a");
    stand.cx.simulate_input("bc");
    stand.cx.run_until_parked();
    let over = Rc::new(std::cell::Cell::new(false));
    let told = over.clone();
    stand.cx.update(|_, cx| {
        let saved = composer::saved(cx);
        cx.spawn(async move |_| {
            saved.await;
            told.set(true);
        })
        .detach();
    });
    // The clock stands still: nothing waits for the next save.
    stand.cx.run_until_parked();
    assert!(over.get());
    let last = stand.app.asked("save_drafts").pop().unwrap();
    assert_eq!(last["drafts"]["drafts"][0]["text"], "abc");
}

#[gpui_kit::test]
fn what_others_put_in_the_composer_joins_what_is_there(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    assert!(stand.cx.update(|_, cx| composer::is_empty(cx)));
    stand.cx.update(|_, cx| composer::insert("A quote", cx));
    settle(stand.cx);
    assert_eq!(stand.text(), "A quote");
    assert_eq!(stand.caret(), 7);
    stand.cx.update(|_, cx| composer::insert("And more", cx));
    settle(stand.cx);
    stand
        .cx
        .update(|_, cx| composer::prepend("Use the skill. ", cx));
    settle(stand.cx);
    assert_eq!(stand.text(), "Use the skill. A quote\n\nAnd more");
    assert!(!stand.cx.update(|_, cx| composer::is_empty(cx)));
    // Each is a step to undo, as its user's own typing is.
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    stand.press(undo);
    assert_eq!(stand.text(), "A quote\n\nAnd more");
    stand.types("!");
    let (text, caret) = (stand.text(), stand.caret());
    assert_eq!(&text[caret - 1..caret], "!", "it has the keyboard");
}

#[gpui_kit::test]
fn the_text_grows_with_what_is_written_and_then_scrolls(cx: &mut TestAppContext) {
    let mut stand = open(two(), at(ONE), cx);
    let height = |stand: &mut Stand| place("message", stand.cx).unwrap().size.height;
    // It has room for three lines from the start, and on a card for one.
    let three = height(&mut stand);
    stand
        .cx
        .update(|_, cx| crate::look::set("composer", json!("card"), cx));
    settle(stand.cx);
    let rest = height(&mut stand);
    assert!(three > rest * 2.);
    stand.fill("One\nTwo\nThree");
    assert_eq!(height(&mut stand), three);
    stand.fill(&"A line\n".repeat(6));
    assert!(height(&mut stand) > three);
    stand.fill(&"A line\n".repeat(80));
    let full = height(&mut stand);
    assert!(full > three && full <= px(220.), "{full}");
    stand.fill("");
    assert_eq!(height(&mut stand), rest);
    // A new chat has room for more in every shape.
    stand.new_chat();
    assert!(height(&mut stand) >= three);
}
