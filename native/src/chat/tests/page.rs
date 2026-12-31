//! The page of a chat: its head, with its name, its project and the pieces its user put there, and how it
//! stands beside a workflow.
use super::*;
use crate::look;
#[gpui_kit::test]
fn a_chat_is_renamed_in_its_head(cx: &mut TestAppContext) {
    let mut chat = long("one", 1);
    chat["titleStatus"] = "pending".into();
    let used = chat["updatedAt"].clone();
    let mut shown = open(
        json!({ "conversations": [chat] }),
        Place::Chat("one".into()),
        cx,
    );
    click("name", shown.cx);
    assert!(shown.place("naming").is_some());
    choose_all(shown.cx);
    shown.cx.simulate_input("The tide");
    keys("enter", shown.cx);
    assert!(shown.place("naming").is_none());
    let named = shown.app.chat("one").unwrap();
    assert_eq!(named["title"], "The tide");
    // No agent names it any more, and it keeps its place among the others.
    assert_eq!(named["titleStatus"], "generated");
    assert_eq!(named["updatedAt"], used);
    // Escape leaves it as it was, and so does an empty name.
    click("name", shown.cx);
    choose_all(shown.cx);
    shown.cx.simulate_input("Another");
    keys("escape", shown.cx);
    click("name", shown.cx);
    choose_all(shown.cx);
    keys("backspace enter", shown.cx);
    assert_eq!(shown.app.chat("one").unwrap()["title"], "The tide");
}

/// Whatever leads elsewhere while a name is written, as a key does with the keyboard in its field still.
#[gpui_kit::test]
fn a_name_is_saved_as_its_writer_goes_elsewhere(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1), long("two", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    click("name", shown.cx);
    choose_all(shown.cx);
    shown.cx.simulate_input("The tide");
    shown.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("two".into()), cx));
    });
    settle(shown.cx);
    assert!(shown.place("naming").is_none());
    let title = |id: &str| shown.app.chat(id).unwrap()["title"].clone();
    assert_eq!(title("one"), "The tide");
    assert_ne!(title("two"), "The tide");
}

/// The field lies over the text it is for, and grows with what is written in it.
#[gpui_kit::test]
fn a_name_stands_where_it_stood_while_it_is_changed(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    // Short of room its project gives way for it.
    shown
        .cx
        .simulate_resize(gpui_kit::size(px(1400.), px(800.)));
    settle(shown.cx);
    let stood = shown.place("name").unwrap();
    click("name", shown.cx);
    assert_eq!(shown.place("naming"), Some(stood));
    keys("end", shown.cx);
    shown.cx.simulate_input(" and the wind");
    settle(shown.cx);
    let grown = shown.place("naming").unwrap();
    assert_eq!(
        (grown.origin, grown.size.height),
        (stood.origin, stood.size.height)
    );
    assert!(grown.size.width > stood.size.width + px(40.));
    keys("enter", shown.cx);
    assert_eq!(shown.place("name"), Some(grown));
}

/// Its field has a menu of its own, for what is pasted into the name.
#[gpui_kit::test]
fn a_name_is_still_changed_as_the_menu_of_its_field_opens(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    click("name", shown.cx);
    let at = shown.place("naming").unwrap().center();
    for (down, button) in [(true, MouseButton::Right), (false, MouseButton::Right)] {
        match down {
            true => shown
                .cx
                .simulate_mouse_down(at, button, Modifiers::default()),
            false => shown.cx.simulate_mouse_up(at, button, Modifiers::default()),
        }
    }
    settle(shown.cx);
    assert!(shown.place("naming").is_some());
    keys("escape", shown.cx);
    assert!(shown.place("naming").is_some(), "only the menu goes");
    keys("escape", shown.cx);
    assert!(shown.place("naming").is_none());
}

#[gpui_kit::test]
fn the_head_has_the_pieces_its_user_put_there(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    assert!(shown.place("archive").is_some() && shown.place("more").is_some());
    assert!(shown.place("find").is_none());
    shown
        .cx
        .update(|_, cx| look::set("head", json!(["find", "more"]), cx));
    settle(shown.cx);
    assert!(shown.place("archive").is_none());
    click("find", shown.cx);
    settle(shown.cx);
    assert!(shown.place("find-close").is_some(), "the finder opened");
}

/// What was pressed with the right button is what one may customize; the button of the menu is no such part.
#[gpui_kit::test]
fn the_menu_of_the_head_customizes_what_was_pressed(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    let customizes = |shown: &mut Shown<'_>| {
        let all = reads(shown.cx);
        assert!(
            all.iter().any(|line| line.starts_with("MenuItem Rename")),
            "{all:#?}"
        );
        all.iter().any(|line| line == "MenuItem Customize this")
    };
    click("more", shown.cx);
    settle(shown.cx);
    assert!(!customizes(&mut shown));
    keys("escape", shown.cx);
    let head = shown.place("chat/head").unwrap().center();
    let right = gpui_kit::MouseButton::Right;
    shown
        .cx
        .simulate_mouse_down(head, right, Default::default());
    shown.cx.simulate_mouse_up(head, right, Default::default());
    settle(shown.cx);
    assert!(customizes(&mut shown));
}

#[gpui_kit::test]
fn a_limited_chat_says_when_it_goes_on_and_can_be_kept_from_it(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(204).into()), cx);
    let reply = shown.app.chat(&id(204)).unwrap()["messages"][1]["id"].clone();
    let reply = reply.as_str().unwrap().to_owned();
    assert!(shown.place(&format!("{reply}/limit")).is_some());
    let cancel = format!("{reply}/limit/cancel");
    click(&cancel, shown.cx);
    let plan = shown.app.chat(&id(204)).unwrap()["messages"][1]["autoContinue"].clone();
    assert_eq!(plan["off"], true);
    assert!(shown.place(&cancel).is_none(), "it no longer goes on");
}

/// Beside a workflow's graph the chat is a part of its page, which has the head and the side panel.
#[gpui_kit::test]
fn a_chat_beside_a_workflows_graph_has_no_head_of_its_own(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    let lies_beside = |beside: bool, shown: &mut Shown<'_>| {
        shown
            .page
            .update(shown.cx, |page, cx| page.lies_beside(beside, cx));
        settle(shown.cx);
    };
    assert!(shown.place("chat/head").is_some());
    lies_beside(true, &mut shown);
    assert!(shown.place("chat/head").is_none());
    assert!(shown.place("message-box").is_some());
    lies_beside(false, &mut shown);
    assert!(shown.place("chat/head").is_some());
}

/// What a reply is sending has a card, with a line below it that says so, until the files are there.
#[gpui_kit::test]
fn what_is_sent_has_a_card_until_it_is_there(cx: &mut TestAppContext) {
    let sends = |status: &str| {
        let input = json!({ "files": ["/shots/one.png", "/shots/two.png"] }).to_string();
        json!([{ "type": "activity", "text": "", "tool": {
            "id": "claude:sent", "revision": 1, "category": "tool", "status": status,
            "name": "mcp__agent_studio__send_files", "input": input,
            "facts": [], "sources": [], "agents": [],
        } }])
    };
    let mut chat = long("sends", 1);
    chat["messages"][1]["blocks"] = sends("running");
    chat["messages"][1]["status"] = "running".into();
    let workspace = json!({ "version": 3, "conversations": [chat] });
    let shown = open(workspace, Place::Chat("sends".into()), cx);
    let told = reads(shown.cx);
    for line in ["Status 2 pictures, Sending", "Status Sending 2 pictures"] {
        assert!(told.iter().any(|told| told == line), "{line}: {told:#?}");
    }
    let done = sends("complete");
    shown.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let chat = workspace.update(cx, |workspace, cx| workspace.hold("sends", cx).unwrap());
        chat.update(cx, |chat, cx| {
            chat.messages[1].blocks = serde_json::from_value(done).unwrap();
            chat.messages[1].changes += 1;
            cx.notify();
        });
    });
    settle(shown.cx);
    let told = reads(shown.cx);
    let sends = told.iter().any(|told| told.contains("Sending"));
    assert!(!sends, "{told:#?}");
}

/// A call that ran for a second.
fn ran(at: usize) -> Value {
    json!({ "type": "activity", "text": "", "tool": { "id": format!("call-{at}"), "revision": 1,
        "category": "tool", "name": "Bash", "status": "complete", "command": "npm test",
        "startMs": at * 1000, "elapsedMs": 1000 } })
}

/// The `/compact` that asks for a compaction and the reply it is, the app's own while the chat was `idle` or its
/// user's.
fn compaction(id: &str, idle: bool, status: &str) -> [Value; 2] {
    let done = status == "complete";
    let marker = json!({ "id": "k", "revision": 1, "status": status, "trigger": "manual",
        "preTokens": 906_400 });
    let own = json!({ "compact": true, "idleCompact": idle, "status": status, "blocks": [],
        "compactions": [marker], "durationMs": done.then_some(76_000) });
    [
        message(
            &format!("{id}-asked"),
            "user",
            "/compact",
            json!({ "idleCompact": idle }),
        ),
        message(id, "assistant", "", own),
    ]
}

impl Shown<'_> {
    /// The app saved the chat `one` with its messages changed so from how it began, and tells the window of it.
    fn becomes(&mut self, change: impl FnOnce(&mut Vec<Value>)) {
        let mut chat = self.app.chat("one").expect("the app has the chat");
        change(chat["messages"].as_array_mut().unwrap());
        let file = self.app.asked("adopt_chats").len().to_string();
        let taken = json!({ "chats": [{ "id": "one", "file": file, "chat": chat }] });
        self.app.answers("adopt_chats", move |_| Ok(taken.clone()));
        self.cx.update(|_, cx| {
            let client = cx.model().client.clone();
            client.tell("studio-sync", &json!({ "chats": ["one"] }), cx);
        });
        settle(self.cx);
    }

    /// The texts within what is called `name`, from its left to its right, but those of more than one kind.
    fn texts(&mut self, name: &str) -> Vec<String> {
        let within = self
            .place(name)
            .unwrap_or_else(|| panic!("there is no {name}"));
        let texts = self.cx.update(|window, _| window.drawn_texts()).into_iter();
        let mut texts: Vec<_> = texts
            .filter(|(_, at)| within.contains(&at.center()))
            .collect();
        texts.sort_by_key(|(_, at)| at.left());
        texts.into_iter().map(|(text, _)| text).collect()
    }
}

/// A compaction is a row that tells of itself. What the line over the message box says stays that of the reply before
/// it, the time that took, what it changed and its plan, while one runs and once it is done: the app's own, which
/// comes to a chat at rest, and one its user asked for.
#[gpui_kit::test]
fn the_line_of_the_last_reply_stays_through_a_compaction(cx: &mut TestAppContext) {
    let mut chat = long("one", 1);
    let step = |id: &str| json!({ "id": id, "title": id, "status": "complete" });
    let hunk = json!({ "oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 2,
        "lines": ["+one", "+two"] });
    let worked = json!({
        "durationMs": 754_000,
        "plan": { "revision": 1, "steps": [step("Read it"), step("Mend it")] },
        "fileChanges": { "revision": 1, "edits": [{ "id": "e", "files": [
            { "path": "C:/studio/tide.ts", "kind": "modified", "hunks": [hunk] }] }] },
        "timeSpent": { "version": 2, "revision": 1, "runId": "run-one-a0",
            "spent": { "thinking": 500_000, "commands": 254_000 },
            "timeline": { "kinds": ["thinking", "commands"], "runs": [0, 500_000, 1, 254_000] } },
    });
    let reply = chat["messages"][1].as_object_mut().unwrap();
    reply.extend(worked.as_object().cloned().unwrap());
    let mut shown = open(
        json!({ "conversations": [chat] }),
        Place::Chat("one".into()),
        cx,
    );
    // What the side panel tells is not said twice.
    shown
        .cx
        .update(|_, cx| look::change(cx, |own| own.panel.open = false));
    settle(shown.cx);
    // Its time, the file it changed and the steps of its plan.
    let line = shown.texts("strip");
    assert_eq!(line, ["12m 34s", "1", "2/2"]);
    for idle in [true, false] {
        for status in ["running", "complete"] {
            shown.becomes(|messages| messages.extend(compaction("compacts", idle, status)));
            // Its own row is there.
            assert!(shown.place("compacts/compaction").is_some());
            assert_eq!(shown.texts("strip"), line, "{status}, idle: {idle}");
        }
    }
    // The next reply has it.
    shown.becomes(|messages| {
        messages.extend(compaction("compacts", true, "complete"));
        let took = json!({ "durationMs": 5_000 });
        messages.push(message("next", "assistant", "Done.", took));
    });
    assert_eq!(shown.texts("strip"), ["5s"]);
}

/// A chat of which nothing but a compaction is known has no such line.
#[gpui_kit::test]
fn a_compaction_has_no_line_of_its_own(cx: &mut TestAppContext) {
    let mut chat = long("one", 0);
    chat["messages"] = compaction("compacts", false, "complete")
        .into_iter()
        .collect();
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    assert!(shown.place("compacts/compaction").is_some());
    assert!(shown.place("strip").is_none());
}

/// Who read further up as a reply worked is told how much came since, whatever compacts the chat then.
#[gpui_kit::test]
fn what_came_meanwhile_is_still_new_after_a_compaction(cx: &mut TestAppContext) {
    let mut chat = long("one", 30);
    let reply = &mut chat["messages"][59];
    reply["status"] = "running".into();
    reply["blocks"] = json!([ran(0)]);
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.wheel(-900.);
    let ends = |messages: &mut Vec<Value>| {
        let reply = messages.last_mut().unwrap();
        reply["blocks"] = (0..4).map(ran).collect();
        reply["status"] = "complete".into();
    };
    shown.becomes(ends);
    // The chat's own words lie beneath it.
    let news = |shown: &mut Shown| shown.texts("jump-to-latest").pop();
    assert_eq!(news(&mut shown).as_deref(), Some("3 new"));
    shown.becomes(|messages| {
        ends(messages);
        messages.extend(compaction("compacts", true, "complete"));
    });
    assert_eq!(news(&mut shown).as_deref(), Some("3 new"));
}
