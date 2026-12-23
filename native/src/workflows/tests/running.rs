//! Runs: starting one, following it, answering what it asks, and deleting it.
use super::*;
use agent_studio_core::workflows::model::{Author, CommandKind, QuestionStatus};

#[gpui_kit::test]
fn a_run_starts_with_what_it_is_given(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("run");
    shown.write("start/topic", "The toolbar");
    shown.click("start/run");
    let run = shown.new_runs().pop().expect("it was started");
    let started = shown.run(&run);
    assert_eq!(started.inputs["topic"], "The toolbar");
    assert_eq!(started.inputs["details"], "");
    assert_eq!(started.trigger.as_ref().unwrap().node_id, "start");
    // It shows in its workflow's place, its history aside until it is asked for.
    assert!(shown.has("Run steps") && !shown.has("history"));
    shown.click("history-tool");
    assert!(shown.has("history"));
    shown.click("back");
    assert!(shown.has("Workflow steps"));
}

#[gpui_kit::test]
fn a_run_with_nothing_to_choose_starts_at_once(cx: &mut TestAppContext) {
    // One computer, and a trigger that asks for nothing.
    let alone = workspace(|workspace| {
        let fleet = &mut workspace["fleet"];
        fleet["environments"].as_array_mut().unwrap().truncate(1);
        fleet["computers"].as_array_mut().unwrap().truncate(1);
    });
    let mut shown = open(alone, cx);
    shown.go("Every step");
    shown.click("run");
    assert!(!shown.has("start/run"), "nothing is asked");
    let run = shown.new_runs().pop().expect("it was started");
    assert_eq!(
        shown.run(&run).definition.as_ref().unwrap().name,
        "Every step"
    );
    assert!(shown.has("Run steps"));
}

#[gpui_kit::test]
fn a_run_is_paused_and_stopped(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    let run = shown.id("Check a change, running");
    shown.click("pause");
    let kinds = |shown: &Shown| -> Vec<CommandKind> {
        let run = shown.run(&run);
        run.commands.iter().map(|command| command.kind).collect()
    };
    assert_eq!(kinds(&shown), [CommandKind::Pause]);
    // Stopping it is asked about first.
    shown.click("stop");
    shown.click("cancel");
    assert_eq!(kinds(&shown).len(), 1);
    shown.click("stop");
    shown.click("confirm");
    assert_eq!(kinds(&shown), [CommandKind::Pause, CommandKind::Stop]);
}

#[gpui_kit::test]
fn an_approval_is_given_where_the_run_shows(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    let run = shown.id("Check a change, running");
    let asked = shown.run(&run).questions[0].id.clone();
    assert!(shown.has("needs-you"));
    shown.click(&format!("confirm/{asked}/true"));
    let answered = shown.run(&run).questions[0].clone();
    assert_eq!(answered.status, QuestionStatus::Answered);
    assert_eq!(answered.answers.unwrap()[0].values, ["Post"]);
    assert!(!shown.has("needs-you"), "nothing waits any more");
}

#[gpui_kit::test]
fn a_dynamic_workflows_question_is_answered_as_a_replys(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    let run = shown.id("Make the sound effects, running");
    shown.stretch();
    assert!(shown.has("needs-you"));
    assert!(shown.reads("Realistic footsteps, or the soft ones?"));
    let asked = shown.run(&run).questions[0].id.clone();
    shown.click(&format!("question/{asked}/option-1"));
    shown.click(&format!("question/{asked}/send"));
    let answered = shown.run(&run).questions[0].clone();
    assert_eq!(answered.status, QuestionStatus::Answered);
    assert_eq!(answered.answers.unwrap()[0].values, ["Soft"]);
    assert!(!shown.has("needs-you"), "nothing waits any more");
}

#[gpui_kit::test]
fn an_entry_of_a_history_opens_where_it_is(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change, completed", cx);
    shown.click("history-tool");
    let run = shown.run(&shown.id("Ship a change, completed"));
    let entry = format!("entry/{}", run.activations[1].id);
    let before = shown.place(&entry).expect("it is listed");
    shown.click(&entry);
    assert!(shown.reads("Open chat"));
    let after = shown.place(&entry).expect("it stays in sight");
    assert_eq!(before.top(), after.top());
}

/// An entry shows the reply it names of a chat the window does not hold, which has gone on since.
#[gpui_kit::test]
fn an_entry_tells_a_reply_its_chat_went_on_from(cx: &mut TestAppContext) {
    let (mut named, mut others) = (None, Vec::new());
    let gone_on = workspace(|workspace| {
        let chats = workspace["conversations"].as_array_mut().unwrap();
        let (own, rest): (Vec<_>, Vec<_>) = chats
            .iter_mut()
            .partition(|chat| chat["title"] == "Rename the settings page");
        let ids = rest.iter().map(|chat| chat["id"].as_str().unwrap());
        others.extend(ids.map(|id| SharedString::from(id.to_owned())));
        let chat = own.into_iter().next().expect("the workspace has it");
        let reply = chat["messages"][1]["id"].clone();
        named = Some(json!({ "conversationId": chat["id"], "messageId": reply }));
        chat["messages"][1]["blocks"] = json!([{ "type": "markdown", "text": "Renamed it." }]);
        let more = |id: &str, role: &str, text: &str| {
            json!({ "id": id, "role": role, "status": "complete",
                "createdAt": "2026-12-22T14:02:00.000Z",
                "blocks": [{ "type": "markdown", "text": text }] })
        };
        let messages = chat["messages"].as_array_mut().unwrap();
        messages.push(more("later-1", "user", "Go on."));
        messages.push(more("later-2", "assistant", "Another answer."));
        let docs = workspace["answers"]["workflow_store"]["docs"].as_array_mut();
        for doc in docs.unwrap().iter_mut().filter(|doc| doc["kind"] == "run") {
            for step in doc["body"]["activations"]
                .as_array_mut()
                .into_iter()
                .flatten()
            {
                if step["nodeId"] == "draft" {
                    step["output"] = json!({ "ref": named, "json": { "files": ["row.rs"] } });
                }
            }
        }
    });
    let mut shown = open(gone_on, cx);
    // The chats held whole are the few shown last, of which it is none.
    for another in others {
        shown.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Chat(another), cx));
        });
        settle(shown.cx);
    }
    shown.go("Ship a change, completed");
    shown.stretch();
    let held = |shown: &mut Shown| {
        shown
            .cx
            .update(|_, cx| cx.model().workspace.read(cx).held_count())
    };
    let before = held(&mut shown);
    let chat = named.unwrap()["conversationId"]
        .as_str()
        .unwrap()
        .to_owned();
    let is_held = shown
        .cx
        .update(|_, cx| cx.model().workspace.read(cx).held(&chat).is_some());
    assert!(!is_held, "nothing else shows it");
    shown.click("history-tool");
    let answer = "Renamed it.";
    assert!(shown.reads(answer), "its line begins with the reply");
    assert_eq!(held(&mut shown), before, "the chat was let go again");
    let run = shown.run(&shown.id("Ship a change, completed"));
    shown.click(&format!("entry/{}", run.activations[1].id));
    assert!(shown.reads("Output") && !shown.reads("Another answer."));
    let told = crate::testing::reads(shown.cx);
    let told = told.iter().filter(|line| line.contains(answer)).count();
    assert_eq!(told, 2, "the line and what it opens to");
}

/// An agent at work that has not answered yet shows what it was asked to do.
#[gpui_kit::test]
fn an_entry_tells_the_task_of_a_chat_nothing_holds(cx: &mut TestAppContext) {
    let asked = workspace(|workspace| {
        for chat in workspace["conversations"].as_array_mut().unwrap() {
            if chat["title"] == "Footsteps" {
                chat["messages"][0]["sentBy"] = "workflow".into();
            }
        }
    });
    let mut shown = open(asked, cx);
    shown.go("Make the sound effects, running");
    shown.stretch();
    if !shown.has("history") {
        shown.click("history-tool");
    }
    assert!(!shown.reads("Make the footsteps."));
    let lines = crate::testing::reads(shown.cx);
    let entry = shown.place("entry/event:6").is_some();
    assert!(entry, "{lines:#?}");
    shown.click("entry/event:6");
    assert!(shown.reads("Task") && shown.reads("Make the footsteps."));
}

/// What an opened entry shows of a chat is read first, and comes after the press: a history that shows its
/// end leaves the entry where it was.
#[gpui_kit::test]
fn what_an_entry_waited_for_leaves_it_in_place(cx: &mut TestAppContext) {
    let (mut footsteps, says) = (Value::Null, "Make the footsteps.");
    let asked = workspace(|workspace| {
        for chat in workspace["conversations"].as_array_mut().unwrap() {
            if chat["title"] == "Footsteps" {
                chat["messages"][0]["sentBy"] = "workflow".into();
                let task = format!("{says}\n\n").repeat(40);
                chat["messages"][0]["blocks"][0]["text"] = task.into();
                // The window holds a chat whose reply runs, and reads it for no entry.
                chat["messages"][1]["status"] = "complete".into();
                footsteps = chat.clone();
            }
        }
        workspace["answers"]["live_runs"] = json!([]);
    });
    let mut shown = open(asked, cx);
    shown.go("Make the sound effects, running");
    if !shown.has("history") {
        shown.click("history-tool");
    }
    // All of it shows, with room below for what an entry opens at first, and not for what comes.
    shown.stretch();
    let entry = "entry/event:6";
    let named = crate::testing::places("entry/", shown.cx);
    let last = named.iter().map(|(_, place)| place.bottom()).max();
    let (last, end) = (last.unwrap(), shown.place("history").unwrap().bottom());
    let high = px(1800.) - (end - last) + px(150.);
    shown.cx.simulate_resize(size(px(1440.), high));
    settle(shown.cx);
    let before = shown.place(entry).expect("it is listed");
    shown.app.holds("adopt_chats");
    shown.click(entry);
    assert!(!shown.reads(says));
    assert_eq!(shown.place(entry).unwrap().top(), before.top());
    let read = json!({ "id": footsteps["id"], "file": "staged", "chat": footsteps, "kept": [] });
    let read = Ok(json!({ "chats": [read] }));
    shown.app.release("adopt_chats", read);
    settle(shown.cx);
    assert!(shown.reads(says));
    let after = shown.place(entry).expect("it stays in sight");
    assert_eq!(after.top(), before.top());
}

#[gpui_kit::test]
fn an_agents_chat_opens_beside_its_run(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    let run = shown.run(&shown.id("Check a change, running"));
    let mut steps = run.activations.iter();
    let step = steps.find(|step| step.conversation_id.is_some());
    let step = step.expect("an agent works on it");
    shown.stretch();
    shown.click(&format!("entry/{}", step.id));
    shown.click(&format!("{}/Open chat", step.id));
    let chat = step.conversation_id.clone().unwrap();
    assert_eq!(shown.at(), Place::Chat(chat.into()));
    assert!(shown.has("chat-card") && shown.has("Run steps"));
}

#[gpui_kit::test]
fn a_card_that_stands_for_a_run_leads_to_it(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    let run = shown.run(&shown.id("Make the sound effects, running"));
    let child = run.children[0].run_id.clone();
    // The orchestrator's chat makes room for it.
    shown.click("chat");
    shown.menu(&format!("card/workflow:{child}"));
    shown.click("graph-menu/Open run");
    assert_eq!(shown.at(), Place::Workflow(child.into()));
}

#[gpui_kit::test]
fn a_card_shows_its_own_history_until_all_of_it_is_asked_for(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    let run = shown.run(&shown.id("Check a change, running"));
    let entry = |at: usize| format!("entry/{}", run.activations[at].id);
    assert!(shown.has(&entry(4)) && shown.has(&entry(8)));
    shown.click("card/test");
    // Its three runs, one for each file, and none of the others, with no room left below them.
    assert!(shown.has(&entry(6)) && shown.has(&entry(7)) && shown.has(&entry(8)));
    assert!(!shown.has(&entry(4)) && shown.has("change-driver"));
    shown.click("show-all");
    assert!(shown.has(&entry(4)));
}

#[gpui_kit::test]
fn a_dynamic_workflows_notes_are_written_changed_and_deleted(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    let run = shown.id("Make the sound effects, running");
    shown.stretch();
    shown.click("notes");
    shown.click("add-note");
    shown.write("note/title", "Length");
    shown.write("note/text", "Under a second.");
    shown.click("note/save");
    let notes = shown.run(&run).notes.clone();
    let note = notes.iter().find(|note| note.title == "Length").unwrap();
    assert_eq!(
        (&*note.text, note.author),
        ("Under a second.", Author::User)
    );
    shown.click(&format!("note/{}/edit", note.id));
    shown.write("note/text", "Half a second.");
    shown.click("note/save");
    shown.click(&format!("note/{}/delete", note.id));
    let gone = shown.run(&run);
    let gone = gone.notes.iter().find(|known| known.id == note.id).unwrap();
    assert_eq!((&*gone.text, gone.deleted), ("Half a second.", Some(true)));
}

#[gpui_kit::test]
fn a_run_moves_to_another_computer(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    let run = shown.id("Make the sound effects, running");
    let laptop = shown.cx.update(|_, cx| {
        let drivers = super::super::pickers::drivers(cx);
        drivers
            .iter()
            .find(|driver| driver.name == "Laptop")
            .unwrap()
            .id
            .clone()
    });
    shown.stretch();
    shown.click("change-driver");
    shown.click("run/driver/runs-on");
    shown.click(&format!("run/driver/runs-on/options/{laptop}"));
    let run = shown.run(&run);
    let asked = run.commands.last().expect("it was asked to move");
    assert_eq!(asked.kind, CommandKind::Driver);
    assert_eq!(asked.driver.as_ref().unwrap().preferred, *laptop);
}

#[gpui_kit::test]
fn an_ended_run_is_deleted_and_its_workflow_shows_again(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change, failed", cx);
    shown.click("delete-run");
    shown.click("confirm");
    let gone = shown.id("Ship a change, failed").to_string();
    let read = shown.store.read(&[gone], &BTreeMap::new()).unwrap();
    assert_eq!(read["docs"].as_array().unwrap().len(), 0);
    assert!(shown.has("Workflow steps"));
}
