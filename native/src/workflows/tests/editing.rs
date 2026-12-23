//! Editing a workflow on its graph: its steps and connections, their settings and its own, and what
//! others save meanwhile.
use super::*;
use agent_studio_core::workflows::model::Node;
use gpui_kit::point;

fn node<'a>(definition: &'a Definition, id: &str) -> &'a Node {
    let mut nodes = definition.graph.nodes.iter();
    nodes
        .find(|node| node.id == id)
        .unwrap_or_else(|| panic!("there is no step {id}"))
}

#[gpui_kit::test]
fn a_step_is_added_after_the_one_chosen_and_saved_by_itself(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("add-step");
    shown.click("graph-menu/Notify");
    // Its settings show, and nothing leads to it while no step was chosen.
    assert!(shown.has("step-settings") && !shown.has("graph-menu"));
    let saved = shown.definition("Ship a change");
    let notify = saved.graph.nodes.last().unwrap().clone();
    assert_eq!((&*notify.kind, &*notify.key), ("notify", "notify_1"));
    assert_eq!(saved.graph.edges.len(), 9);
    shown.write(&format!("step/{}/title of it", notify.id), "Tell them");
    // The next one follows the step whose settings show.
    shown.click("add-step");
    shown.click("graph-menu/Wait");
    let saved = shown.definition("Ship a change");
    assert_eq!(node(&saved, &notify.id).title, "Tell them");
    let wait = saved.graph.nodes.last().unwrap();
    let edge = saved.graph.edges.last().unwrap();
    assert_eq!((&edge.source, &edge.target), (&notify.id, &wait.id));
    assert!(wait.position.y > notify.position.y);
}

#[gpui_kit::test]
fn a_step_is_copied_and_deleted_from_its_menu(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.menu("card/check");
    shown.click("graph-menu/Duplicate");
    let saved = shown.definition("Ship a change");
    let copy = saved.graph.nodes.last().unwrap().clone();
    assert_eq!(
        (&*copy.title, &*copy.key),
        ("Anything left to fix?", "condition_1")
    );
    assert_eq!(copy.config, node(&saved, "check").config);
    shown.menu("card/check");
    shown.click("graph-menu/Delete");
    // Its connections go with it.
    let saved = shown.definition("Ship a change");
    assert!(!saved.graph.nodes.iter().any(|node| node.id == "check"));
    let with = |id: &str| {
        let mut edges = saved.graph.edges.iter();
        edges.any(|edge| edge.source == id || edge.target == id)
    };
    assert!(!with("check") && with("draft"));
    // A workflow keeps its last trigger, whose Delete nothing presses.
    shown.menu("card/start");
    shown.click("graph-menu/Delete");
    shown.keys("escape");
    assert!(!shown.has("graph-menu"));
    node(&shown.definition("Ship a change"), "start");
}

#[gpui_kit::test]
fn a_card_dragged_stays_where_it_was_put(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let before = node(&shown.definition("Ship a change"), "files").position;
    let (from, none) = (
        shown.place("card/files").unwrap().center(),
        Modifiers::default(),
    );
    let to = from + point(px(65.), px(-26.));
    shown.cx.simulate_mouse_move(from, None, none);
    shown.cx.simulate_mouse_down(from, MouseButton::Left, none);
    for share in [0.3, 0.7, 1.] {
        let at = from + (to - from) * share;
        shown
            .cx
            .simulate_mouse_move(at, Some(MouseButton::Left), none);
    }
    shown.cx.simulate_mouse_up(to, MouseButton::Left, none);
    settle(shown.cx);
    let after = node(&shown.definition("Ship a change"), "files").position;
    // The graph shows at 65% of its size.
    let near = |got: f64, want: f64| (got - want).abs() < 1.5;
    assert!(
        near(after.x, before.x + 100.) && near(after.y, before.y - 40.),
        "{after:?}"
    );
}

#[gpui_kit::test]
fn a_value_is_written_where_the_keyboard_was(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("card/post");
    shown.write("step/post/question", "Post ");
    shown.click("value/draft.output");
    shown.cx.simulate_input("?");
    settle(shown.cx);
    let saved = shown.definition("Ship a change");
    assert_eq!(
        node(&saved, "post").config["question"],
        "Post {{draft.output}}?"
    );
}

#[gpui_kit::test]
fn what_an_agent_saves_meanwhile_is_kept(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.write("workflow-name", "Ship it");
    assert_eq!(shown.definition("Ship a change").name, "Ship it");
    // It shows what the agent saved while nothing was edited here.
    let id = shown.id("Ship a change");
    shown.changes(&id, |body| {
        body["graph"]["nodes"][1]["title"] = "Draft it".into()
    });
    shown.click("card/draft");
    assert!(shown.reads("Draft it"));
    // Both edited since: what each changed is kept.
    let flows = shown.cx.update(|_, cx| cx.model().flows.clone());
    shown.cx.simulate_input("x");
    shown.click("step/draft/title of it");
    choose_all(shown.cx);
    shown.cx.simulate_input("Mine");
    let read = shown
        .store
        .read(&[id.to_string()], &BTreeMap::new())
        .unwrap();
    let mut body = read["docs"][0]["body"].clone();
    body["graph"]["nodes"][2]["title"] = "Theirs".into();
    let write = Write {
        id: id.to_string(),
        kind: DocKind::Definition,
        expected: read["docs"][0]["revision"].as_u64(),
        body,
        events: Vec::new(),
    };
    assert_eq!(shown.store.put(write).unwrap()["ok"], true);
    settle(shown.cx);
    flows.update(shown.cx, |flows, cx| flows.refresh(cx));
    settle(shown.cx);
    let saved = shown.definition("Ship a change");
    assert_eq!(saved.graph.nodes[1].title, "Mine");
    assert_eq!(saved.graph.nodes[2].title, "Theirs");
}

#[gpui_kit::test]
fn a_workflows_settings_say_where_it_runs_and_whether_by_itself(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("settings");
    shown.click("automatic");
    assert_eq!(shown.definition("Ship a change").automatic, Some(false));
    assert!(shown.reads("Automatic runs off"));
    shown.click("automatic");
    assert_eq!(shown.definition("Ship a change").automatic, None);
    // The laptop no longer goes on with it.
    let laptop = shown.cx.update(|_, cx| {
        let drivers = super::super::pickers::drivers(cx);
        drivers
            .iter()
            .find(|driver| driver.name == "Laptop")
            .unwrap()
            .id
            .clone()
    });
    shown.click(&format!("driver/{laptop}"));
    let saved = shown.definition("Ship a change");
    assert!(
        !saved.elsewhere || saved.continue_on == Some(Vec::new()),
        "{saved:?}"
    );
    // A step's settings take the place of the workflow's.
    shown.click("card/draft");
    assert!(shown.has("step-settings") && !shown.has("workflow-settings"));
}

#[gpui_kit::test]
fn a_workflow_is_deleted_with_its_chat_only_when_asked(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("settings");
    shown.click("delete-workflow");
    shown.click("cancel");
    assert!(shown.has("workflow-settings"));
    shown.click("delete-workflow");
    shown.click("confirm");
    let read = shown
        .store
        .read(&[shown.id("Ship a change").to_string()], &BTreeMap::new());
    assert_eq!(read.unwrap()["docs"].as_array().unwrap().len(), 0);
    // The window goes on to a new chat.
    assert_eq!(shown.at(), Place::NewChat);
    assert!(!shown.has("Workflow steps"));
}

#[gpui_kit::test]
fn a_key_nobody_can_name_is_told(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("card/test");
    // It is saved as it is typed, and edited on though nothing reads it so.
    shown.write("step/test/key of it", "Test It");
    assert!(shown.has("step-settings") && shown.has("Workflow steps"));
    shown.write("step/test/key of it", "check");
    assert!(shown.reads("1 to fix"), "another step has that key");
    shown.write("step/test/key of it", "tested");
    assert!(!shown.reads("1 to fix"));
    let key = |shown: &Shown, id: &str| node(&shown.definition("Ship a change"), id).key.clone();
    assert_eq!(key(&shown, "test"), "tested");
    // What names a step by its key does not follow it, as in 1.x.
    shown.click("card/draft");
    shown.write("step/draft/key of it", "drafted");
    assert_eq!(key(&shown, "draft"), "drafted");
    assert!(shown.reads("Fix it: choose the step whose chat it uses."));
}

#[gpui_kit::test]
fn a_codex_step_takes_persistent_as_the_last_of_its_models_levels(cx: &mut TestAppContext) {
    let codex = "9ffc24af-4138-4bb3-86a8-f17038a2c9af";
    let offers = workspace(|workspace| {
        let model = |id: &str, persistent: bool| {
            json!({
                "id": id, "name": id, "reasoningLevels": ["low", "high"], "persistent": persistent,
            })
        };
        let (astra, sol) = (model("gpt-6.3-astra", true), model("gpt-6.2-sol", false));
        workspace["accounts"]["models"] = json!({ codex: [model("", false), astra, sol] });
    });
    let mut shown = open(offers, cx);
    shown.go("Ship a change");
    shown.click("card/draft");
    let pick = |shown: &mut Shown, field: &str, id: &str| {
        shown.click(&format!("step/draft/{field}"));
        shown.click(&format!("step/draft/{field}/options/{id}"));
    };
    let saved = |shown: &Shown| {
        let config = node(&shown.definition("Ship a change"), "draft")
            .config
            .clone();
        (
            config["reasoning"].clone(),
            config.get("persistent").cloned(),
        )
    };
    pick(&mut shown, "provider", "codex");
    pick(&mut shown, "connectionId", codex);
    pick(&mut shown, "model", "gpt-6.3-astra");
    pick(&mut shown, "reasoning", "high");
    pick(&mut shown, "reasoning", "persistent");
    assert_eq!(saved(&shown), ("high".into(), Some(true.into())));
    // A level of the model's takes its place, and so does a model without it.
    pick(&mut shown, "reasoning", "low");
    assert_eq!(saved(&shown), ("low".into(), None));
    pick(&mut shown, "reasoning", "persistent");
    pick(&mut shown, "model", "gpt-6.2-sol");
    assert_eq!(saved(&shown), ("low".into(), None));
    shown.click("step/draft/reasoning");
    let mut offers = |level: &str| shown.has(&format!("step/draft/reasoning/options/{level}"));
    assert!(offers("high") && !offers("persistent"));
}

#[gpui_kit::test]
fn a_webhooks_address_is_copied_and_made_anew(cx: &mut TestAppContext) {
    // A relay that takes webhooks says which revision its store of workflows is at.
    let paired = workspace(|workspace| {
        let answers = &mut workspace["answers"];
        answers["relay_resume"] = "https://relay.example".into();
        answers["relay_sync"] = json!({ "left": 0, "notice": "", "probe": { "workflows": 3 } });
    });
    let mut shown = open(paired, cx);
    shown.go("Every trigger");
    shown.click("card/webhook");
    let secret = |shown: &Shown| {
        let config = node(&shown.definition("Every trigger"), "webhook")
            .config
            .clone();
        config["webhook"]["secret"].as_str().unwrap().to_owned()
    };
    let (id, before) = (shown.id("Every trigger"), secret(&shown));
    shown.click("step/webhook/webhook/copy");
    let copied = shown
        .cx
        .read_from_clipboard()
        .and_then(|copied| copied.text());
    let address = format!("https://relay.example/v1/hooks/{id}/webhook/{before}");
    assert_eq!(copied.as_deref(), Some(&*address));
    shown.click("step/webhook/webhook/renew");
    assert_ne!(secret(&shown), before);
}
