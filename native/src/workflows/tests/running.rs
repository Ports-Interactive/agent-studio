//! Runs: starting one, following it, answering what it asks, trying a step and deleting one.
use super::*;
use agent_studio_core::workflows::model::{Author, CommandKind, QuestionStatus, RunStatus};

/// A chat of the user's whose agent starts runs.
const CHAT: &str = "c0000000-0000-4000-8000-0000000000c1";

#[gpui_kit::test]
fn a_run_starts_with_what_it_is_given(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    // What was written a moment ago is part of it.
    shown.write("flow-name", "Ship it");
    shown.click("run");
    // Its first question has the keyboard.
    choose_all(shown.cx);
    shown.cx.simulate_input("The toolbar");
    settle(shown.cx);
    shown.click("run/yes");
    let run = shown.new_runs().pop().expect("it was started");
    let started = shown.run(&run);
    assert_eq!(started.title, "Ship it");
    assert_eq!(started.inputs["topic"], "The toolbar");
    assert_eq!(started.trigger.as_ref().unwrap().node_id, "start");
    // It shows in its workflow's place.
    assert!(shown.has("What the run did"));
    shown.click("back");
    assert!(shown.has("The graph"));
}

#[gpui_kit::test]
fn a_run_with_nothing_to_ask_starts_at_once(cx: &mut TestAppContext) {
    let mut shown = show("Every step", cx);
    shown.click("run");
    assert!(!shown.has("run/yes"), "nothing is asked");
    let run = shown.new_runs().pop().expect("it was started");
    assert_eq!(
        shown.run(&run).definition.as_ref().unwrap().name,
        "Every step"
    );
    assert!(shown.has("What the run did"));
}

#[gpui_kit::test]
fn a_step_is_tried_alone_with_the_values_of_the_last_run(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/draft");
    shown.click("try");
    let run = shown.new_runs().pop().expect("it runs");
    let tried = shown.run(&run);
    let kinds: Vec<&str> = tried.graph.nodes.iter().map(|node| &*node.kind).collect();
    assert_eq!(kinds, ["start", "agent"]);
    assert_eq!(tried.trigger.as_ref().unwrap().kind, "try");
    // What its texts name is what the last run had, handed over beside them.
    let last = shown.run(&shown.id("Ship a change, completed"));
    let topic = &last.inputs["topic"];
    assert!(
        tried.inputs.values().any(|value| value == topic),
        "{:?}",
        tried.inputs
    );
    assert!(shown.beside("Works with the values of the last run."));
    assert!(shown.has("The graph"), "the workflow still shows");
}

#[gpui_kit::test]
fn a_run_is_paused_and_stopped(cx: &mut TestAppContext) {
    // It waits for nobody.
    let goes = workspace(|workspace| {
        let docs = workspace["answers"]["workflow_store"]["docs"]
            .as_array_mut()
            .unwrap();
        for doc in docs.iter_mut().filter(|doc| doc["kind"] == "run") {
            doc["body"]["questions"] = json!([]);
        }
    });
    let mut shown = open(goes, cx);
    shown.go("Check a change, running");
    let run = shown.id("Check a change, running");
    shown.click("Pause");
    let kinds = |shown: &Shown| -> Vec<CommandKind> {
        shown
            .run(&run)
            .commands
            .iter()
            .map(|command| command.kind)
            .collect()
    };
    assert_eq!(kinds(&shown), [CommandKind::Pause]);
    // Stopping it is asked about first.
    shown.click("Stop");
    shown.click("ends/no");
    assert_eq!(kinds(&shown).len(), 1);
    shown.click("Stop");
    shown.click("ends/yes");
    assert_eq!(kinds(&shown), [CommandKind::Pause, CommandKind::Stop]);
}

#[gpui_kit::test]
fn a_chat_knows_the_runs_its_agent_started(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    let runs = ["Ship a change, completed", "Check a change, running"].map(|name| shown.id(name));
    for run in &runs {
        shown.changes(run, |body| {
            body["createdBy"] = json!({ "kind": "agent", "conversationId": CHAT });
        });
    }
    let started = shown
        .cx
        .update(|_, cx| crate::workflows::started_by(CHAT, cx));
    let mut ids: Vec<_> = started.iter().map(|run| run.id.clone()).collect();
    assert!(
        started.is_sorted_by_key(|run| run.began),
        "the first one first"
    );
    ids.sort();
    let mut own = runs.to_vec();
    own.sort();
    assert_eq!(ids, own);
    let waits = started.iter().find(|run| run.id == runs[1]).unwrap();
    assert!(waits.asks && waits.status == "running");
}

#[gpui_kit::test]
fn an_approval_is_given_beside_the_run(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    assert!(!shown.has("Pause"), "it does nothing that could be held");
    shown.click("yes");
    is_approved(&mut shown);
}

#[gpui_kit::test]
fn an_approval_is_given_on_its_card(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    shown.click("post/yes");
    is_approved(&mut shown);
}

/// The approval of the run that shows was given, and nothing waits any more.
#[track_caller]
fn is_approved(shown: &mut Shown) {
    let run = shown.id("Check a change, running");
    let answered = shown.run(&run).questions[0].clone();
    assert_eq!(answered.status, QuestionStatus::Answered);
    assert_eq!(answered.answers.unwrap()[0].values, ["Post"]);
    assert!(!shown.has("waits"), "nothing waits any more");
}

#[gpui_kit::test]
fn a_question_of_one_with_a_goal_is_answered_as_a_replys(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    let run = shown.id("Make the sound effects, running");
    shown.stretch();
    assert!(shown.has("waits"));
    assert!(shown.reads("Realistic footsteps, or the soft ones?"));
    let asked = shown.run(&run).questions[0].id.clone();
    shown.click(&format!("question/{asked}/option-1"));
    shown.click(&format!("question/{asked}/send"));
    let answered = shown.run(&run).questions[0].clone();
    assert_eq!(answered.status, QuestionStatus::Answered);
    assert_eq!(answered.answers.unwrap()[0].values, ["Soft"]);
    assert!(!shown.has("waits"), "nothing waits any more");
}

#[gpui_kit::test]
fn what_a_step_did_opens_where_it_stands(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change, completed", cx);
    shown.stretch();
    let run = shown.run(&shown.id("Ship a change, completed"));
    let step = &run.activations[1];
    let before = shown.place(&step.id).expect("it is listed");
    let head = before.origin + gpui_kit::point(px(120.), px(18.));
    shown.press_at(head);
    let after = shown.place(&step.id).expect("it stays");
    assert_eq!(before.top(), after.top());
    assert!(after.size.height > before.size.height);
    assert!(shown.beside("Its chat"));
    // Its card stands out on the graph, and a card opens what it did last.
    shown.press_at(head);
    assert_eq!(
        shown.place(&step.id).unwrap().size.height,
        before.size.height
    );
    shown.click(&format!("card/{}", step.node_id));
    assert!(shown.beside("Its chat"));
}

#[gpui_kit::test]
fn a_failed_run_goes_on_from_the_step_that_failed(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change, failed", cx);
    shown.stretch();
    let id = shown.id("Ship a change, failed");
    let before = shown.run(&id);
    let failed = before
        .activations
        .iter()
        .rfind(|step| step.status == agent_studio_core::workflows::model::Stage::Failed);
    let failed = failed.expect("a step failed").clone();
    shown.click("again");
    let after = shown.run(&id);
    let asked = after.commands.last().expect("it was asked to");
    assert_eq!(asked.kind, CommandKind::Retry);
    assert_eq!(asked.activation_id.as_deref(), Some(&*failed.id));
    // A computer takes up what is in progress alone.
    assert_eq!((after.status, &after.ended_at), (RunStatus::Running, &None));
}

#[gpui_kit::test]
fn a_run_that_ended_is_run_again_with_what_it_was_given(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change, completed", cx);
    let given = shown
        .run(&shown.id("Ship a change, completed"))
        .inputs
        .clone();
    shown.presses("This run");
    let at = shown.text_at("Run again", None).expect("it can be");
    shown.press_at(at);
    let run = shown.new_runs().pop().expect("it was started");
    let again = shown.run(&run).inputs.clone();
    assert!(
        given
            .iter()
            .all(|(name, value)| again.get(name) == Some(value)),
        "{again:?}"
    );
}

#[gpui_kit::test]
fn a_card_that_stands_for_a_run_leads_to_it(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    shown.stretch();
    let run = shown.run(&shown.id("Make the sound effects, running"));
    let child = run.children[0].run_id.clone();
    shown.menu(&format!("card/workflow:{child}"));
    shown.chooses("Its run");
    assert_eq!(shown.at(), Place::Workflow(child.into()));
}

#[gpui_kit::test]
fn the_notes_of_a_run_are_written_changed_and_deleted(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    let run = shown.id("Make the sound effects, running");
    shown.stretch();
    shown.click("Note");
    shown.click("note/title");
    shown.cx.simulate_input("Length");
    shown.keys("tab");
    shown.cx.simulate_input("Under a second.");
    shown.click("save");
    let note = |shown: &Shown| {
        let run = shown.run(&run);
        run.notes
            .iter()
            .find(|note| note.title == "Length")
            .cloned()
    };
    let written = note(&shown).expect("it was written");
    assert_eq!(
        (&*written.text, written.author),
        ("Under a second.", Author::User)
    );
    shown.click(&format!("note/{}/delete", written.id));
    assert_eq!(note(&shown).unwrap().deleted, Some(true));
}

#[gpui_kit::test]
fn an_ended_run_is_deleted_and_its_workflow_shows_again(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change, failed", cx);
    shown.stretch();
    shown.click("delete");
    shown.click("ends/yes");
    let gone = shown.id("Ship a change, failed").to_string();
    let read = shown.store.read(&[gone], &BTreeMap::new()).unwrap();
    assert_eq!(read["docs"].as_array().unwrap().len(), 0);
    assert!(shown.has("The graph"));
}

/// An entry shows the reply it names of a chat the window does not hold, which has gone on since.
#[gpui_kit::test]
fn a_step_tells_a_reply_its_chat_went_on_from(cx: &mut TestAppContext) {
    let mut named = None;
    let gone_on = workspace(|workspace| {
        let chats = workspace["conversations"].as_array_mut().unwrap();
        let own = chats
            .iter_mut()
            .find(|chat| chat["title"] == "Rename the settings page");
        let chat = own.expect("the workspace has it");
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
    shown.go("Ship a change, completed");
    shown.stretch();
    shown.click("card/draft");
    settle(shown.cx);
    assert!(shown.beside("Renamed it."), "what it gave is that answer");
    assert!(!shown.beside("Another answer."));
}
