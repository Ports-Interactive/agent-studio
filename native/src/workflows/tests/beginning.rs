//! How chats become workflows': a new one's first message, and a chat of the user's.
use super::*;
use crate::{
    composer,
    model::{Flow, Provider, Scratch},
    workflows,
};
use agent_studio_core::workflows::model::{Mode, RunStatus};
use std::cell::RefCell;

/// Makes the workflow of the new chat shown, whose first message is `text`, without its chat.
fn begin(shown: &mut Shown, text: &str) -> workflows::Begun {
    let done: Rc<RefCell<Option<Result<workflows::Begun, String>>>> = Rc::default();
    let says = done.clone();
    shown.cx.update(|_, cx| {
        let scratch: Scratch = cx.model().next.read(cx).scratch().unwrap().clone();
        let binding = workflows::bind(&scratch, text, cx).expect("it can");
        let begun = binding.begun.clone();
        let made = binding.make(cx);
        cx.spawn(async move |_| {
            *says.borrow_mut() = Some(made.await.map(|()| begun));
        })
        .detach();
    });
    settle(shown.cx);
    let begun = done.borrow_mut().take();
    begun.expect("it answered").expect("it began")
}

fn new_workflow(cx: &mut TestAppContext) -> Shown<'_> {
    let shown = open(workspace(|_| {}), cx);
    shown.cx.update(|_, cx| workflows::new_chat(cx));
    settle(shown.cx);
    shown
}

#[gpui_kit::test]
fn a_new_chats_first_message_makes_a_static_workflow(cx: &mut TestAppContext) {
    let mut shown = new_workflow(cx);
    let begun = begin(&mut shown, "Review my pull requests\nevery hour");
    let chat = begun.chat.expect("the chat becomes its assistant");
    assert!(begun.run.is_none());
    let listed = shown.store.list(0).unwrap();
    let docs = listed["docs"].as_array().unwrap();
    let made = docs
        .iter()
        .find(|doc| doc["title"] == "Review my pull requests");
    let made = made.expect("it is named by the first line")["id"]
        .as_str()
        .unwrap();
    assert!(
        begun.instructions.contains(made),
        "its assistant knows which it is of"
    );
    let body = shown.body(made);
    let assistant = body.definition().unwrap().assistant.clone().unwrap();
    assert_eq!(assistant.conversation_id, *chat);
    // Its graph starts with a trigger by hand, and its chat is out of the user's lists at once.
    assert_eq!(body.definition().unwrap().graph.nodes[0].kind, "start");
    let owned = shown.cx.update(|_, cx| {
        let role = workflows::role(&chat, cx) == Some(workflows::Role::Assistant);
        (
            workflows::owns(&chat, cx),
            workflows::read_only(&chat, cx),
            role,
        )
    });
    assert_eq!(owned, (true, false, true));
}

#[gpui_kit::test]
fn a_new_chats_first_message_makes_a_dynamic_workflow(cx: &mut TestAppContext) {
    let mut shown = new_workflow(cx);
    shown.cx.update(|_, cx| workflows::choose_kind(true, cx));
    let begun = begin(&mut shown, "Find why the sidebar jumps.");
    let (chat, run) = (begun.chat.unwrap(), begun.run.unwrap());
    let made = shown.run(&run);
    assert_eq!(
        (made.mode, made.status),
        (Mode::Dynamic, RunStatus::Running)
    );
    assert_eq!(
        made.mission.as_ref().unwrap().text,
        "Find why the sidebar jumps."
    );
    // Its agent at first is Claude at its highest reasoning.
    let agent = &made.mission.as_ref().unwrap().orchestrator;
    assert_eq!((&*agent.provider, &*agent.reasoning), ("claude", "max"));
    // Its chat is the user's to write in, out of their lists, and its messages go to the run.
    shown.drives(&run, &chat);
    let after = shown.cx.update(|_, cx| {
        (
            workflows::role(&chat, cx),
            workflows::owns(&chat, cx),
            workflows::read_only(&chat, cx),
        )
    });
    let role = Some(workflows::Role::Orchestrator(run));
    assert_eq!(after, (role, true, false));
}

/// Sends `text` from the composer of the new chat shown, which may hold it already.
fn sends(shown: &mut Shown, text: &'static str) {
    shown.cx.update(|_, cx| {
        if composer::is_empty(cx) {
            composer::insert(text, cx);
        }
    });
    settle(shown.cx);
    shown.cx.update(|_, cx| composer::send(cx));
    settle(shown.cx);
}

/// What the composer shown holds, and what the window tells.
fn left(shown: &mut Shown) -> (String, Option<String>) {
    let text = shown.cx.update(|_, cx| composer::text(cx));
    let told = shown.cx.update(|_, cx| {
        let notice = cx.model().nav.read(cx).notice();
        notice.map(|notice| notice.to_string())
    });
    (text, told)
}

/// The documents the store holds.
fn docs(shown: &Shown) -> usize {
    let listed = shown.store.list(0).unwrap();
    listed["docs"].as_array().unwrap().len()
}

fn chats(shown: &Shown) -> usize {
    let held = shown.app.settings()["conversations"].clone();
    held.as_array().unwrap().len()
}

/// What was written is in its chat or still in its composer, whichever of the steps fails that make a
/// workflow of it, and the workflow is made once.
fn begins_with_its_message_saved(dynamic: bool, cx: &mut TestAppContext) {
    let ready = |held: &mut Value| {
        let statuses = held["accounts"]["statuses"].as_object_mut().unwrap();
        for status in statuses.values_mut() {
            status["auth"] = "ready".into();
        }
    };
    let mut shown = open(workspace(ready), cx);
    shown.cx.update(|_, cx| {
        workflows::new_chat(cx);
        workflows::choose_kind(dynamic, cx);
    });
    settle(shown.cx);
    let (docs_before, chats_before) = (docs(&shown), chats(&shown));
    let text = "Watch the builds";
    // Neither the chat nor its message can be saved.
    let full = |_: &Value| Err("The disk is full.".into());
    shown.app.answers("change_workspace", full);
    sends(&mut shown, text);
    let told = "The message was not sent: The disk is full.";
    assert_eq!(left(&mut shown), (text.into(), Some(told.into())));
    assert_eq!(
        docs(&shown),
        docs_before,
        "nothing runs without its message"
    );
    shown.app.goes_on("change_workspace");
    // The workflow itself cannot.
    let store = shown.store.clone();
    let writes = move |asked: &Value| match asked["request"]["op"] == "put" {
        true => Err("The store is full.".into()),
        false => answer(&store, asked),
    };
    shown.app.answers("workflow_store", writes);
    sends(&mut shown, text);
    let told = "The store is full.";
    assert_eq!(left(&mut shown), (text.into(), Some(told.into())));
    assert_eq!(chats(&shown), chats_before, "no chat of it stays");
    assert!(shown.app.asked("send_message").is_empty());
    // Both can again.
    let store = shown.store.clone();
    let writes = move |asked: &Value| answer(&store, asked);
    shown.app.answers("workflow_store", writes);
    sends(&mut shown, text);
    assert_eq!(left(&mut shown).0, "");
    assert_eq!(docs(&shown), docs_before + 1);
    let asked = shown.app.asked("send_message");
    assert_eq!(asked.len(), 1);
    let chat = asked[0]["ask"]["conversationId"].as_str().unwrap();
    let messages = shown.app.chat(chat).unwrap()["messages"].clone();
    let messages = messages.as_array().unwrap();
    assert_eq!(messages[0]["blocks"][0]["text"], text);
    assert_eq!(messages.len(), 2, "it is there once, with its reply");
}

#[gpui_kit::test]
fn a_static_workflow_begins_with_its_message_saved(cx: &mut TestAppContext) {
    begins_with_its_message_saved(false, cx);
}

#[gpui_kit::test]
fn a_dynamic_workflow_begins_with_its_message_saved(cx: &mut TestAppContext) {
    begins_with_its_message_saved(true, cx);
}

#[gpui_kit::test]
fn a_dynamic_workflow_of_another_computer_starts_its_chat_there(cx: &mut TestAppContext) {
    let mut shown = new_workflow(cx);
    shown.cx.update(|_, cx| {
        workflows::choose_kind(true, cx);
        let drivers = workflows::pickers::drivers(cx);
        let laptop = drivers
            .iter()
            .find(|driver| driver.name == "Laptop")
            .unwrap();
        let chosen = agent_studio_core::workflows::model::DriverChoice {
            preferred: laptop.id.to_string(),
            elsewhere: true,
            continue_on: None,
        };
        let flows = cx.model().flows.clone();
        flows.update(cx, |flows, cx| flows.choose_driver(chosen, cx));
    });
    let begun = begin(&mut shown, "Clean the logs.");
    assert!(begun.chat.is_none(), "no chat starts here");
    let made = shown.run(&begun.run.unwrap());
    assert!(made.agents.is_empty());
}

/// The chat of the user's in the pictures' workspace.
fn own_chat(shown: &mut Shown) -> SharedString {
    shown.cx.update(|_, cx| {
        let workspace = cx.model().workspace.read(cx);
        let mut rows = workspace.rows();
        let row = rows.find(|row| row.title == "Rename the settings page");
        row.expect("the workspace has it").id.clone()
    })
}

#[gpui_kit::test]
fn a_chat_becomes_the_assistant_of_a_workflow(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    let chat = own_chat(&mut shown);
    let can = shown
        .cx
        .update(|_, cx| workflows::convertible(&chat, cx))
        .unwrap();
    assert!(can.dynamic && !can.busy);
    shown
        .cx
        .update(|_, cx| workflows::convert(&chat, "", false, cx));
    settle(shown.cx);
    let asked = shown.app.asked("send_message");
    let ask = &asked.last().expect("the workflow writes to it")["ask"];
    assert_eq!(ask["message"]["sentBy"], "workflow");
    let after = shown.cx.update(|_, cx| {
        let of = workflows::of_chat(&chat, cx).expect("it belongs to one now");
        (workflows::title(&of, cx), workflows::convertible(&chat, cx))
    });
    assert_eq!(after, ("Rename the settings page".into(), None));
    // Its chat shows beside the graph it is to build, in a tab of its panel.
    shown.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
    });
    settle(shown.cx);
    assert!(shown.has("The graph") && shown.has("chat"));
    // Words are found in it as in any chat.
    shown.cx.update(|_, cx| crate::chat::open_find(cx));
    settle(shown.cx);
    assert!(shown.has("find-close"));
}

#[gpui_kit::test]
fn a_chat_becomes_the_orchestrator_of_what_it_asked_for(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    let chat = own_chat(&mut shown);
    shown
        .cx
        .update(|_, cx| workflows::convert(&chat, "", true, cx));
    settle(shown.cx);
    let run = shown.new_runs().pop().expect("it was started");
    let made = shown.run(&run);
    let goal = &made.mission.as_ref().unwrap().text;
    assert_eq!(goal, "Rename the settings page to Preferences.");
    // Its first message says which run it drives, though the app has yet to tell.
    let asked = shown.app.asked("send_message");
    let ask = &asked.last().expect("the workflow writes to it")["ask"];
    assert_eq!(ask["mission"]["runId"], *run);
}

#[gpui_kit::test]
fn what_a_workflows_chat_goes_with_is_remembered_apart(cx: &mut TestAppContext) {
    let mut shown = new_workflow(cx);
    let usual = |shown: &mut Shown| {
        shown.cx.update(|_, cx| {
            let preferences = &cx.model().workspace.read(cx).settings().preferences;
            serde_json::to_value(preferences).unwrap_or_default()
        })
    };
    let before = usual(&mut shown);
    shown.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            next.choose_agent(Provider::Codex, None, cx);
            next.choose_reasoning("high", cx);
        });
    });
    settle(shown.cx);
    assert_eq!(usual(&mut shown), before, "new chats start as they did");
    let kept = shown.cx.update(|_, cx| workflows::agent(None, cx));
    assert_eq!((kept.provider, &*kept.reasoning), (Provider::Codex, "high"));
    // A chat left without a word goes, and the next one starts with what was chosen.
    shown.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            let open = next.scratch().unwrap().id.clone();
            next.change_scratch(&open, |scratch| scratch.flow = None, cx);
        });
        workflows::new_chat(cx);
        let next = cx.model().next.read(cx);
        let scratch = next.scratch().unwrap();
        assert_eq!(
            scratch.flow,
            Some(Flow {
                mission: false,
                id: None
            })
        );
        assert_eq!(scratch.settings.provider, Provider::Codex);
        assert_eq!(scratch.settings.reasoning, "high");
    });
}
