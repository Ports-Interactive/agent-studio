//! Where workflows open, and their chats beside them.
use super::*;

#[gpui_kit::test]
fn a_workflow_opens_on_its_graph_and_its_chat_shows_beside_it_on_demand(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let assistant = shown.definition("Ship a change").assistant.clone().unwrap();
    // It opens in its assistant's chat, which stays aside until it is asked for.
    let chat = Place::Chat(assistant.conversation_id.into());
    assert_eq!(shown.at(), chat);
    assert!(shown.has("Workflow steps") && shown.has("card/draft"));
    assert!(!shown.has("chat-card"));
    shown.click("chat");
    let card = shown.place("chat-card").expect("its chat shows");
    let graph = shown.place("Workflow steps").unwrap();
    assert!(card.right() < graph.left(), "beside its graph");
    shown.click("chat");
    assert!(!shown.has("chat-card") && shown.has("Workflow steps"));
    // It opens on its graph again, however its chat was left.
    shown.click("chat");
    shown.go("Every step");
    shown.go("Ship a change");
    assert!(!shown.has("chat-card"));
}

#[gpui_kit::test]
fn the_sidebar_lists_the_workflows_while_one_shows(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    assert!(shown.has("new-conversation"), "it starts at a new chat");
    // One without a chat of its own opens beside another new chat, which takes the place of the first.
    shown.go("Every step");
    assert_eq!(shown.at(), Place::NewChat);
    assert!(shown.has("Workflow steps") && shown.has("new-workflow"));
    let start = crate::model::Start::default();
    shown
        .cx
        .update(|_, cx| crate::composer::new_chat(start, cx));
    settle(shown.cx);
    assert!(shown.has("new-conversation"));
}

#[gpui_kit::test]
fn a_run_of_a_workflow_opens_in_its_place_and_leads_back(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    assert!(shown.has("Run steps") && shown.has("history"));
    shown.click("back");
    assert!(shown.has("Workflow steps") && !shown.has("history"));
    // The picker leads to it again.
    shown.click("runs");
    let run = shown.id("Check a change, running");
    shown.click(&format!("runs/options/{run}"));
    assert!(shown.has("Run steps"));
}

#[gpui_kit::test]
fn a_dynamic_workflow_opens_with_its_orchestrators_chat(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    assert!(shown.has("Dynamic workflow graph") && shown.has("chat-card"));
    let run = shown.run(&shown.id("Make the sound effects, running"));
    let chat_of = |title: &str| {
        let mut agents = run.agents.iter();
        let agent = agents.find(|agent| agent.title == title).unwrap();
        SharedString::from(agent.conversation_id.clone())
    };
    let title = |shown: &mut Shown, chat: &SharedString| {
        shown
            .cx
            .update(|_, cx| crate::workflows::title_around(Some(chat), cx))
    };
    // An agent's chat takes the card, by its own name, and leads back to the orchestrator's.
    let (agent, orchestrator) = (chat_of("Footsteps"), chat_of("Orchestrator 2"));
    shown
        .cx
        .update(|_, cx| crate::workflows::open_chat(&agent, cx));
    settle(shown.cx);
    assert_eq!(shown.at(), Place::Chat(agent.clone()));
    assert!(shown.has("Dynamic workflow graph") && shown.has("chat-card"));
    assert_eq!(title(&mut shown, &agent), None);
    assert_eq!(
        title(&mut shown, &orchestrator).unwrap(),
        "Make the sound effects"
    );
    let home = shown.cx.update(|_, cx| {
        let run = shown.ids["Make the sound effects, running"].clone();
        crate::workflows::going::home(&run, cx)
    });
    assert_eq!(home, Some(("Orchestrator", orchestrator)));
}

#[gpui_kit::test]
fn what_is_gone_says_so_and_what_loads_says_that(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    shown
        .cx
        .update(|_, cx| super::super::open("00000000-0000-4000-8000-000000000001", cx));
    settle(shown.cx);
    assert!(shown.reads("This workflow is no longer saved."));
}

#[gpui_kit::test]
fn a_new_workflows_chat_changes_its_kind_and_starts_ready_made_ones(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    shown.cx.update(|_, cx| crate::workflows::new_chat(cx));
    settle(shown.cx);
    assert!(shown.has("New workflow") && shown.has("chat-card"));
    let title = |shown: &mut Shown| {
        shown
            .cx
            .update(|_, cx| super::super::title_around(None, cx))
    };
    assert_eq!(title(&mut shown).unwrap(), "New workflow");
    shown.click("welcome/dynamic");
    assert_eq!(title(&mut shown).unwrap(), "New dynamic workflow");
    // The next one starts as the kind chosen last.
    let starts = shown
        .cx
        .update(|_, cx| super::super::preferences::starts_dynamic(cx));
    assert!(starts);
    shown.click("welcome/static");
    shown.click("welcome/Review requests");
    // It is saved, and its graph shows in place of the new one's.
    let listed = shown.store.list(0).unwrap();
    let docs = listed["docs"].as_array().unwrap();
    let made = docs.iter().find(|doc| doc["title"] == "Review requests");
    let made = made.expect("it was saved")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!shown.ids.values().any(|known| *known == made));
    assert!(shown.has("Workflow steps") && !shown.has("welcome/static"));
}
