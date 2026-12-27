//! Where workflows open, and what stands beside their graphs.
use super::*;
use crate::{
    look,
    panels::{self, Beside},
    workflows::Tab,
};

fn tab(shown: &mut Shown) -> Tab {
    shown
        .cx
        .update(|_, cx| cx.model().flows.read(cx).beside.tab)
}

#[gpui_kit::test]
fn a_workflow_is_a_page_whose_chat_is_a_tab_beside_its_graph(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let id = shown.id("Ship a change");
    let page = Place::Workflow(id);
    assert_eq!(shown.at(), page);
    let (graph, side) = (shown.place("The graph"), shown.place("workflow-side"));
    assert!(
        graph.unwrap().right() <= side.unwrap().left(),
        "one beside the other"
    );
    // The chat that makes it shows in the same tab of the window, which stays that workflow's.
    let tabs = |shown: &mut Shown| {
        shown
            .cx
            .update(|_, cx| cx.model().nav.read(cx).tabs().len())
    };
    let before = tabs(&mut shown);
    shown.presses("Chat");
    let assistant = shown.definition("Ship a change").assistant.clone().unwrap();
    assert_eq!(shown.at(), Place::Chat(assistant.conversation_id.into()));
    assert!(shown.has("The graph") && shown.has("chat"));
    assert_eq!(tabs(&mut shown), before);
    shown.presses("Runs");
    assert_eq!(shown.at(), page);
    assert_eq!((tab(&mut shown), tabs(&mut shown)), (Tab::Runs, before));
}

/// What stands beside a graph is as wide as the side panel with what it tells, whatever the chat of the workflow
/// has open where it shows by itself.
#[gpui_kit::test]
fn the_panel_beside_a_graph_is_none_of_an_artifact(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let assistant = shown.definition("Ship a change").assistant.clone().unwrap();
    let chat = SharedString::from(assistant.conversation_id);
    let wide = |shown: &mut Shown| shown.place("workflow-side").unwrap().size.width;
    shown.cx.update(|_, cx| {
        look::change(cx, |own| {
            (own.panel.width, own.panel.made.width) = (420., 640.);
        });
    });
    settle(shown.cx);
    assert_eq!(wide(&mut shown), px(420.));
    shown.presses("Chat");
    assert_eq!(shown.at(), Place::Chat(chat.clone()));
    shown.cx.update(|_, cx| {
        let held = cx.model().workspace.read(cx).held(&chat).unwrap();
        let message = held.read(cx).messages.last().unwrap().id.clone();
        let page = Beside::Artifact {
            message,
            id: "page".into(),
        };
        let (tab, at) = page.at();
        panels::show(&chat, tab, Some(at), cx);
        assert!(panels::shows_made(&chat, cx));
    });
    settle(shown.cx);
    assert_eq!(wide(&mut shown), px(420.));
}

#[gpui_kit::test]
fn one_without_a_chat_gets_one_as_that_is_asked_for(cx: &mut TestAppContext) {
    let mut shown = show("Every step", cx);
    shown.presses("Chat");
    assert_eq!(shown.at(), Place::NewChat);
    assert!(shown.has("The graph"));
    let of = shown.cx.update(|_, cx| {
        let next = cx.model().next.read(cx);
        next.scratch().unwrap().flow.clone().unwrap().id
    });
    assert_eq!(of, Some(shown.id("Every step")));
    // Back at its steps nothing of that is left in the way.
    shown.presses("Workflow");
    assert_eq!(shown.at(), Place::Workflow(shown.id("Every step")));
}

#[gpui_kit::test]
fn the_panel_is_put_away_and_brought_back(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let wide = shown.place("The graph").unwrap().size.width;
    shown.click("side/close");
    assert!(!shown.has("workflow-side"));
    assert!(shown.place("The graph").unwrap().size.width > wide);
    // A step that is chosen brings it.
    shown.click("card/draft");
    assert!(shown.has("workflow-side") && shown.beside("Who works, and where"));
    // In a window with no room for both it lies over the graph, once it is asked for.
    shown.cx.simulate_resize(size(px(820.), px(860.)));
    settle(shown.cx);
    shown.click("side");
    assert!(!shown.has("workflow-side"));
    shown.click("side");
    let (graph, side) = (shown.place("The graph"), shown.place("workflow-side"));
    assert!(graph.unwrap().right() > side.unwrap().left());
}

#[gpui_kit::test]
fn a_run_of_a_workflow_shows_in_its_place_and_leads_back(cx: &mut TestAppContext) {
    let mut shown = show("Check a change, running", cx);
    assert_eq!(shown.at(), Place::Workflow(shown.id("Check a change")));
    assert!(shown.has("What the run did") && shown.beside("This run"));
    shown.click("back");
    assert!(shown.has("The graph") && shown.beside("What it is for"));
    // The list of its runs leads to it again.
    shown.presses("Runs");
    let run = shown.id("Check a change, running");
    shown.click(&run);
    assert!(shown.has("What the run did"));
}

#[gpui_kit::test]
fn one_that_pursues_a_goal_shows_that_and_its_tasks(cx: &mut TestAppContext) {
    let mut shown = show("Make the sound effects, running", cx);
    shown.stretch();
    assert!(shown.has("card/goal") && shown.has("card/orchestrator"));
    for says in [
        "Goal",
        "Leads",
        "Tasks",
        "Beside the tasks",
        "What it did",
        "Notes",
    ] {
        assert!(shown.beside(says), "{says}");
    }
    let run = shown.run(&shown.id("Make the sound effects, running"));
    let chat_of = |title: &str| {
        let mut agents = run.agents.iter();
        let agent = agents.find(|agent| agent.title == title).unwrap();
        SharedString::from(agent.conversation_id.clone())
    };
    // The chat of the one that leads is beside its graph, that of one it started a page of its own.
    let title = |shown: &mut Shown, chat: &SharedString| {
        shown
            .cx
            .update(|_, cx| crate::workflows::title_around(Some(chat), cx))
    };
    let (agent, leads) = (chat_of("Footsteps"), chat_of("Orchestrator 2"));
    assert_eq!(title(&mut shown, &agent), None);
    assert_eq!(title(&mut shown, &leads).unwrap(), "Make the sound effects");
    shown.presses("Chat");
    assert_eq!(shown.at(), Place::Chat(leads));
    shown
        .cx
        .update(|_, cx| crate::workflows::open_chat(&agent, cx));
    settle(shown.cx);
    assert_eq!(shown.at(), Place::Chat(agent));
    assert!(!shown.has("What the run did"));
}

#[gpui_kit::test]
fn what_is_gone_says_so(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    let gone = "00000000-0000-4000-8000-000000000001";
    shown.cx.update(|_, cx| super::super::open(gone, cx));
    settle(shown.cx);
    assert!(shown.reads("This workflow is gone."));
}

#[gpui_kit::test]
fn a_new_workflow_is_asked_for_and_made_by_its_chat(cx: &mut TestAppContext) {
    let ready = |held: &mut Value| {
        for status in held["accounts"]["statuses"]
            .as_object_mut()
            .unwrap()
            .values_mut()
        {
            status["auth"] = "ready".into();
        }
    };
    let mut shown = open(workspace(ready), cx);
    shown.cx.update(super::super::new);
    settle(shown.cx);
    // Nothing is made of nothing.
    let off = crate::testing::disabled(shown.cx);
    assert!(off.iter().any(|line| line == "Button Make it"), "{off:#?}");
    shown.cx.simulate_input("Watch the builds");
    settle(shown.cx);
    shown.click("make/yes");
    assert!(!shown.has("make/yes"));
    let asked = shown.app.asked("send_message");
    let text = &asked[0]["ask"]["message"]["blocks"][0]["text"];
    assert_eq!(text, "Watch the builds");
    let listed = shown.store.list(0).unwrap();
    let docs = listed["docs"].as_array().unwrap();
    let made = docs.iter().find(|doc| doc["title"] == "Watch the builds");
    assert!(made.is_some(), "it is named by what was asked");
    // Its graph shows with that chat beside it.
    assert!(shown.has("The graph") && matches!(shown.at(), Place::Chat(_)));
}

#[gpui_kit::test]
fn a_ready_made_one_is_there_at_once(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    shown.cx.update(super::super::new);
    settle(shown.cx);
    shown.click("Review requests");
    let listed = shown.store.list(0).unwrap();
    let docs = listed["docs"].as_array().unwrap();
    let made = docs.iter().find(|doc| doc["title"] == "Review requests");
    let made = made.expect("it was saved")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(shown.at(), Place::Workflow(made.into()));
    assert!(shown.has("The graph"));
}

#[gpui_kit::test]
fn a_chat_becomes_a_workflow_by_the_name_it_is_given(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    let chat = shown.cx.update(|_, cx| {
        let workspace = cx.model().workspace.read(cx);
        let row = workspace
            .rows()
            .find(|row| row.title == "Rename the settings page");
        row.unwrap().id.clone()
    });
    shown.cx.update(|window, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
        super::super::make_of_shown(window, cx);
    });
    settle(shown.cx);
    choose_all(shown.cx);
    shown.cx.simulate_input("Settle the settings");
    shown.keys("enter");
    let of = shown.cx.update(|_, cx| {
        let of = super::super::of_chat(&chat, cx).expect("it belongs to one now");
        super::super::title(&of, cx)
    });
    assert_eq!(of, "Settle the settings");
}
