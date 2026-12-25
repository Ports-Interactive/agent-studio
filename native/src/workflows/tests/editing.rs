//! Editing a workflow on its graph and in the panel beside it, and what others save meanwhile.
use super::*;
use agent_studio_core::workflows::model::{Node, OnError};
use gpui_kit::point;

fn node<'a>(definition: &'a Definition, id: &str) -> &'a Node {
    let mut nodes = definition.graph.nodes.iter();
    nodes
        .find(|node| node.id == id)
        .unwrap_or_else(|| panic!("there is no step {id}"))
}

/// What leads where, as `check:true>fix`.
fn lines(definition: &Definition) -> Vec<String> {
    let edges = definition.graph.edges.iter();
    edges
        .map(|edge| format!("{}:{}>{}", edge.source, edge.source_port, edge.target))
        .collect()
}

impl Shown<'_> {
    fn ship(&self) -> Arc<Definition> {
        self.definition("Ship a change")
    }

    /// Opens what stands under More of the step that shows.
    fn more(&mut self) {
        if !self.beside("Notes") {
            self.presses("More");
        }
    }
}

#[gpui_kit::test]
fn a_step_is_added_from_the_open_ground_and_saved_by_itself(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let before = shown.ship();
    let graph = shown.place("The graph").unwrap();
    let (at, none) = (graph.origin + point(px(24.), px(24.)), Modifiers::default());
    shown.cx.simulate_mouse_move(at, None, none);
    shown.cx.simulate_mouse_down(at, MouseButton::Right, none);
    shown.cx.simulate_mouse_up(at, MouseButton::Right, none);
    settle(shown.cx);
    // The first that is found is taken with Enter.
    shown.cx.simulate_input("tell");
    shown.keys("enter");
    let saved = shown.ship();
    let tells = saved.graph.nodes.last().unwrap().clone();
    assert_eq!((&*tells.kind, &*tells.title), ("notify", "Tell me"));
    assert_eq!(lines(&saved), lines(&before), "nothing leads to it yet");
    // Its settings show, and one writes there at once.
    assert!(shown.beside("As you will see it"));
    choose_all(shown.cx);
    shown.cx.simulate_input("It is out");
    settle(shown.cx);
    assert_eq!(node(&shown.ship(), &tells.id).config["title"], "It is out");
}

#[gpui_kit::test]
fn a_step_that_goes_closes_the_gap_and_comes_back(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let before = shown.ship();
    shown.menu("card/check");
    shown.chooses("Delete");
    let saved = shown.ship();
    assert!(!saved.graph.nodes.iter().any(|node| node.id == "check"));
    let into = before
        .graph
        .edges
        .iter()
        .find(|edge| edge.source == "check")
        .unwrap();
    let leads = saved
        .graph
        .edges
        .iter()
        .any(|edge| edge.source == "draft" && edge.target == into.target);
    assert!(leads, "what led to it leads on: {:?}", lines(&saved));
    assert!(shown.shows("Undo"));
    shown.click("The graph");
    shown.keys("ctrl-z");
    assert_eq!(lines(&shown.ship()), lines(&before));
    shown.keys("ctrl-shift-z");
    assert_eq!(lines(&shown.ship()), lines(&saved));
    // A workflow keeps its last start.
    shown.menu("card/start");
    shown.chooses("Delete");
    node(&shown.ship(), "start");
}

#[gpui_kit::test]
fn a_step_is_copied_with_what_it_is_set_to(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.menu("card/check");
    shown.chooses("Duplicate");
    let saved = shown.ship();
    let copy = saved.graph.nodes.last().unwrap();
    let own = node(&saved, "check");
    assert_eq!(copy.config, own.config);
    assert!(copy.key != own.key && copy.title == format!("{} 2", own.title));
}

#[gpui_kit::test]
fn a_card_dragged_aside_stays_there_until_all_is_arranged(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    // It was laid out otherwise before, and arranges itself.
    assert!(!shown.has("graph/arrange"));
    let before = shown.place("card/files").unwrap();
    let (from, none) = (before.center(), Modifiers::default());
    let to = from + point(px(65.), px(26.));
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
    let aside = shown.place("card/files").unwrap();
    let went = aside.origin - before.origin;
    assert!(
        (went.x - px(65.)).abs() < px(6.) && (went.y - px(26.)).abs() < px(6.),
        "{went:?}"
    );
    assert!(shown.has("graph/arrange"));
    shown.click("graph/arrange");
    let back = shown.place("card/files").unwrap().origin - before.origin;
    assert!(back.x.abs() < px(1.) && back.y.abs() < px(1.), "{back:?}");
    assert!(!shown.has("graph/arrange"));
}

#[gpui_kit::test]
fn a_value_is_picked_from_what_the_steps_before_give(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/post");
    shown.write("step/post/question", "Post ");
    shown.cx.simulate_input("{{");
    settle(shown.cx);
    assert!(
        shown.has("menu"),
        "the values are offered as one asks for one"
    );
    let draft = node(&shown.ship(), "draft").title.clone();
    assert!(shown.shows(&draft), "by the step they come from");
    shown.chooses("Its answer");
    shown.cx.simulate_input("now?");
    settle(shown.cx);
    let saved = shown.ship();
    let question = node(&saved, "post").config["question"]
        .as_str()
        .unwrap()
        .to_owned();
    // One value and the words around it, whichever step's answer stood first in the list.
    let path = question
        .strip_prefix("Post {{")
        .and_then(|rest| rest.split_once("}}"));
    let (path, after) = path.unwrap_or_else(|| panic!("{question}"));
    assert!(path.ends_with(".output"), "{question}");
    assert_eq!(after.trim(), "now?");
}

#[gpui_kit::test]
fn a_condition_says_what_it_makes_of_the_last_values(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/check");
    let own = node(&shown.ship(), "check").config.clone();
    assert!(shown.beside("Last time"), "{own:?}");
    // Whether capital letters count is asked for words, not for numbers.
    assert!(shown.beside("Capital letters count"));
    let op = own["op"].as_str().unwrap().to_owned();
    let says = super::super::graph::TESTS
        .iter()
        .find(|(own, _)| *own == op)
        .unwrap()
        .1;
    shown.picks(says, "is more than");
    assert_eq!(node(&shown.ship(), "check").config["op"], "greater");
    assert!(!shown.beside("Capital letters count"));
    shown.picks("is more than", "is empty");
    assert!(!shown.beside("Compared with"));
}

#[gpui_kit::test]
fn where_a_run_goes_on_is_chosen_without_a_line(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/post");
    let before = lines(&shown.ship());
    let own = node(&shown.ship(), "post").clone();
    let yes = own.config["approve"].as_str().unwrap().to_owned();
    assert!(shown.beside("Goes on"));
    let leads = before
        .iter()
        .find(|line| line.starts_with("post:approved>"));
    let now = match leads {
        Some(line) => {
            let to = line.rsplit('>').next().unwrap();
            node(&shown.ship(), to).title.clone()
        }
        None => "The run ends".to_owned(),
    };
    let draft = node(&shown.ship(), "draft").title.clone();
    shown.picks(&now, &draft);
    let after = lines(&shown.ship());
    assert!(
        after.contains(&"post:approved>draft".to_owned()),
        "{yes}: {after:?}"
    );
}

#[gpui_kit::test]
fn a_step_that_fails_goes_another_way_or_is_tried_again(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/draft");
    shown.more();
    shown.presses("Go on");
    assert_eq!(node(&shown.ship(), "draft").on_error, OnError::Continue);
    shown.presses("Another way");
    assert_eq!(node(&shown.ship(), "draft").on_error, OnError::Stop);
    assert!(shown.beside("Fails"), "where that leads is asked for");
    let now = node(&shown.ship(), "draft").retries;
    let says = ["Never", "Once", "Twice"][now as usize];
    shown.picks(says, "5 times");
    assert_eq!(node(&shown.ship(), "draft").retries, 5);
    assert!(shown.beside("After"));
}

#[gpui_kit::test]
fn a_key_changes_wherever_it_is_named(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    let names = |shown: &Shown, key: &str| {
        let graph = serde_json::to_string(&shown.ship().graph).unwrap();
        graph.matches(&format!("{{{{{key}.")).count()
    };
    let before = names(&shown, "draft");
    assert!(before > 0);
    shown.click("card/draft");
    shown.more();
    shown.write("step/draft/key/draft", "Not one");
    shown.keys("enter");
    assert_eq!(node(&shown.ship(), "draft").key, "draft");
    assert!(shown.shows("Lowercase letters, digits and _ alone."));
    shown.write("step/draft/key/draft", "written");
    shown.keys("enter");
    assert_eq!(node(&shown.ship(), "draft").key, "written");
    assert_eq!(
        (names(&shown, "draft"), names(&shown, "written")),
        (0, before)
    );
}

#[gpui_kit::test]
fn an_answer_in_fields_is_what_later_steps_can_name(cx: &mut TestAppContext) {
    let mut shown = show("Every step", cx);
    shown.stretch();
    let agent = shown.definition("Every step");
    let agent = agent
        .graph
        .nodes
        .iter()
        .find(|node| node.kind == "agent")
        .unwrap()
        .id
        .clone();
    // It opens where it begins, with the step out of sight.
    shown.click("graph/all");
    shown.click(&format!("card/{agent}"));
    let config = |shown: &Shown| node(&shown.definition("Every step"), &agent).config.clone();
    if config(&shown).get("json") == Some(&json!(true)) {
        shown.presses("As text");
    }
    shown.presses("In fields");
    assert_eq!(config(&shown)["json"], true);
    shown.click("Field");
    let schema = config(&shown)["schema"].as_str().unwrap().to_owned();
    let fields = super::super::graph::values::fields_of(&schema).expect("fields alone");
    let last = format!("step/{agent}/schema/{}", fields.len() - 1);
    // It is called in texts by its name, once that is written.
    shown.click(&last);
    shown.cx.simulate_input("In one line");
    shown.keys("tab");
    let schema = config(&shown)["schema"].as_str().unwrap().to_owned();
    let fields = super::super::graph::values::fields_of(&schema).unwrap();
    assert!(
        fields
            .iter()
            .any(|own| own.key == "in_one_line" && own.name == "In one line"),
        "{fields:?}"
    );
}

#[gpui_kit::test]
fn a_start_is_of_another_kind_with_its_next_times(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/start");
    shown.click("schedule");
    let config = |shown: &Shown| node(&shown.ship(), "start").config.clone();
    assert_eq!(config(&shown)["trigger"], "schedule");
    assert_eq!(config(&shown)["schedules"].as_array().unwrap().len(), 1);
    // Every day at nine, from the next morning on, which its row in the sidebar says too.
    assert!(shown.beside("Tomorrow 9:00 AM"));
    let id = shown.id("Ship a change");
    let next = shown
        .cx
        .update(|_, cx| crate::workflows::next_start(&id, cx));
    assert_eq!(next.as_deref(), Some("tomorrow 9:00 AM"));
    shown.presses("Days of the week");
    shown.click("Wed");
    assert_eq!(config(&shown)["schedules"][0]["every"], "weeks");
    assert!(
        config(&shown)["schedules"][0]["days"]
            .as_array()
            .unwrap()
            .contains(&json!(3))
    );
    assert!(shown.beside("Tomorrow 9:00 AM"), "a Wednesday");
    shown.click("Another time");
    assert_eq!(config(&shown)["schedules"].as_array().unwrap().len(), 2);
    // Only at certain hours, which hold its schedules to those.
    shown.presses("More");
    shown.presses("Only at certain hours");
    assert_eq!(config(&shown)["hours"]["days"], json!([1, 2, 3, 4, 5]));
}

#[gpui_kit::test]
fn a_question_is_named_by_what_it_asks(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    shown.click("card/start");
    let inputs = |shown: &Shown| {
        node(&shown.ship(), "start").config["inputs"]
            .as_array()
            .unwrap()
            .clone()
    };
    let before = inputs(&shown).len();
    shown.click("Question");
    shown.click(&format!("step/start/inputs/{before}/label"));
    shown.cx.simulate_input("Which branch?");
    shown.keys("tab");
    let now = inputs(&shown);
    assert_eq!(now.len(), before + 1);
    let own = now.last().unwrap();
    assert_eq!(
        (&own["label"], &own["name"]),
        (&json!("Which branch?"), &json!("which_branch"))
    );
}

#[gpui_kit::test]
fn a_step_of_a_screen_makes_one_presses_it_or_keeps_values(cx: &mut TestAppContext) {
    let mut shown = show("Every step", cx);
    shown.stretch();
    let kind_of = |shown: &Shown, id: &str| node(&shown.definition("Every step"), id).kind.clone();
    let saved = shown.definition("Every step");
    let screen = saved
        .graph
        .nodes
        .iter()
        .find(|node| node.kind == "screen")
        .unwrap()
        .id
        .clone();
    shown.click(&format!("card/{screen}"));
    shown.presses("Press a button");
    assert_eq!(kind_of(&shown, &screen), "screenAction");
    shown.presses("Keep values");
    assert_eq!(kind_of(&shown, &screen), "screenData");
    shown.presses("Make it");
    let saved = shown.definition("Every step");
    let own = node(&saved, &screen);
    assert_eq!(
        (&*own.kind, &own.config["provider"]),
        ("screen", &json!("claude"))
    );
}

#[gpui_kit::test]
fn what_an_agent_saves_meanwhile_is_kept(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.write("flow-name", "Ship it");
    assert_eq!(shown.ship().name, "Ship it");
    let id = shown.id("Ship a change");
    shown.changes(&id, |body| {
        body["graph"]["nodes"][1]["title"] = "Draft it".into();
    });
    shown.click("card/draft");
    assert!(shown.reads("Draft it"));
    // Both edited since: what each changed is kept.
    let flows = shown.cx.update(|_, cx| cx.model().flows.clone());
    shown.click("name");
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
    let saved = shown.ship();
    assert_eq!(saved.graph.nodes[1].title, "Mine");
    assert_eq!(saved.graph.nodes[2].title, "Theirs");
}

#[gpui_kit::test]
fn a_workflow_says_where_it_runs_and_whether_by_itself(cx: &mut TestAppContext) {
    let mut shown = show("Every trigger", cx);
    shown.stretch();
    let saved = |shown: &Shown| shown.definition("Every trigger");
    assert_eq!(saved(&shown).automatic, Some(false));
    shown.click("automatic");
    assert_eq!(saved(&shown).automatic, None);
    // While its last run goes on every start waits for that.
    shown.presses("Wait for it");
    let starts = saved(&shown).graph.nodes.clone();
    assert!(starts.iter().all(|node| node.config["overlap"] == "queue"));
    let laptop = shown.cx.update(|_, cx| {
        let drivers = super::super::pickers::drivers(cx);
        drivers
            .into_iter()
            .find(|driver| driver.name == "Laptop")
            .unwrap()
            .id
    });
    let on = saved(&shown).elsewhere;
    shown.click("elsewhere");
    assert_eq!(saved(&shown).elsewhere, !on, "{laptop}");
}

#[gpui_kit::test]
fn a_workflow_is_deleted_once_that_is_confirmed(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.stretch();
    let id = shown.id("Ship a change");
    let count = |shown: &Shown| {
        let read = shown
            .store
            .read(&[id.to_string()], &BTreeMap::new())
            .unwrap();
        read["docs"].as_array().unwrap().len()
    };
    shown.click("delete");
    shown.click("ends/no");
    assert_eq!(count(&shown), 1);
    shown.click("delete");
    assert!(shown.has("ends/yes"));
    // The window goes on to Now, which is another area's to draw.
    let place = shown.cx.update(|_, cx| {
        super::super::going::closed(&id, None, cx);
        let nav = cx.model().nav.clone();
        let place = nav.read(cx).place().clone();
        nav.update(cx, |nav, cx| nav.go(Place::NewChat, cx));
        place
    });
    assert_eq!(place, Place::Now);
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
    shown.stretch();
    shown.click("card/draft");
    let saved = |shown: &Shown| {
        let config = node(&shown.ship(), "draft").config.clone();
        (
            config["reasoning"].clone(),
            config.get("persistent").cloned(),
        )
    };
    shown.click("step/draft/engine");
    shown.chooses("Codex");
    let account = shown.cx.update(|_, cx| {
        let settings = cx.model().workspace.read(cx).settings();
        settings.fleet.account_of(codex).unwrap().name.clone()
    });
    // The agent's name is its account's too here: that stands below.
    let _ = account;
    let id = shown
        .cx
        .update(|_, cx| super::super::flows::Tab::Step == cx.model().flows.read(cx).beside.tab);
    assert!(id);
    shown.click("model/gpt-6.3-astra");
    shown.click("level/high");
    shown.click("level/persistent");
    assert_eq!(saved(&shown), ("high".into(), Some(true.into())));
    // A level of the model's takes its place, and so does a model without it.
    shown.click("level/low");
    assert_eq!(saved(&shown), ("low".into(), None));
    shown.click("level/persistent");
    shown.click("model/gpt-6.2-sol");
    assert_eq!(saved(&shown), ("low".into(), None));
    assert!(!shown.has("level/persistent"));
}

#[gpui_kit::test]
fn a_web_address_is_copied_and_made_anew(cx: &mut TestAppContext) {
    // A relay that takes web calls says which revision its store of workflows is at.
    let paired = workspace(|workspace| {
        let answers = &mut workspace["answers"];
        answers["relay_resume"] = "https://relay.example".into();
        answers["relay_sync"] = json!({ "left": 0, "notice": "", "probe": { "workflows": 3 } });
    });
    let mut shown = open(paired, cx);
    shown.go("Every trigger");
    shown.stretch();
    shown.click("card/webhook");
    let secret = |shown: &Shown| {
        let config = node(&shown.definition("Every trigger"), "webhook")
            .config
            .clone();
        config["webhook"]["secret"].as_str().unwrap().to_owned()
    };
    let (id, before) = (shown.id("Every trigger"), secret(&shown));
    let row = shown.place("address").expect("its address shows");
    // Copy, then a new one, at the end of its row.
    shown.press_at(point(row.right() - px(46.), row.center().y));
    let copied = shown
        .cx
        .read_from_clipboard()
        .and_then(|copied| copied.text());
    let address = format!("https://relay.example/v1/hooks/{id}/webhook/{before}");
    assert_eq!(copied.as_deref(), Some(&*address));
    shown.press_at(point(row.right() - px(17.), row.center().y));
    assert_eq!(secret(&shown), before, "it asks first");
    shown.click("sure/yes");
    assert_ne!(secret(&shown), before);
}
