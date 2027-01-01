//! Where workflows open, and what stands beside their graphs.
use super::*;
use crate::{
    composer, frame,
    look::{
        self,
        arranged::{Edge, Limits, SideKind},
    },
    model::{How, Start},
    panels::{self, Beside},
    workflows::{self, Tab},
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

/// How wide the window is, and what stands beside a graph in it. There that is as wide as its edge says and the
/// window has room for, and over the graph, in a narrow window, as the page.
const SIZES: [(f32, f32); 5] = [
    (1440., 400.),
    (1440., 620.),
    (900., 400.),
    (899., 400.),
    (390., 400.),
];

/// Lays the window out so, with the panel where it has to be asked for.
fn lays((wide, panel): (f32, f32), shown: &mut Shown) {
    shown
        .cx
        .update(|_, cx| look::change(cx, |own| own.panel.width = panel));
    shown.cx.simulate_resize(size(px(wide), px(900.)));
    settle(shown.cx);
    if !shown.has("workflow-side") {
        shown.click("side");
    }
}

/// How far `name` in the panel is from its left edge, and from its right.
fn aside(name: &str, shown: &mut Shown) -> [f32; 2] {
    let side = shown.place("workflow-side").unwrap();
    let own = shown.place(name);
    let own = own.unwrap_or_else(|| panic!("the panel has no {name}"));
    [own.left() - side.left(), side.right() - own.right()].map(|at| at.as_f32().round())
}

/// The message box fills the column of the panel, its text begins under the panel's head, and `row`, all that is in
/// its row, lies whole in it and in sight, each in a place of its own: from the left on, with Send at the end of its line.
fn one_can_write(at: &str, row: &[&str], shown: &mut Shown) {
    assert_eq!(aside("composer", shown), [12., 12.], "{at}");
    let [side, head, own, text] = ["workflow-side", "side-head", "composer", "message"]
        .map(|name| shown.place(name).unwrap());
    let sight = Bounds::from_corners(head.bottom_left(), side.bottom_right());
    assert!(
        text.top() >= sight.top(),
        "{at}: {text:?} is behind {head:?}"
    );
    let row: Vec<_> = row
        .iter()
        .map(|name| {
            let lies = shown.place(name);
            (*name, lies.unwrap_or_else(|| panic!("{at}: no {name}")))
        })
        .collect();
    for (index, (name, lies)) in row.iter().enumerate() {
        let whole = lies.is_contained_within(&own) && lies.is_contained_within(&sight);
        assert!(whole && lies.size.width >= px(20.), "{at}: {name} {lies:?}");
        for (other, beside) in &row[index + 1..] {
            assert!(!lies.intersects(beside), "{at}: {name} over {other}");
        }
    }
    let [first, send] = ["plus", "send"].map(|name| shown.place(name).unwrap());
    let ends = [first.left() - own.left(), own.right() - send.right()];
    let ends = ends.map(|at| at.as_f32().round());
    assert_eq!(ends, [7., 9.], "{at}: from the first tool to Send");
}

/// Arranges the window otherwise.
fn arranges(shown: &mut Shown, change: impl FnOnce(&mut look::Arranged)) {
    shown.cx.update(|_, cx| look::change(cx, change));
    settle(shown.cx);
}

fn writes(text: &'static str, shown: &mut Shown) {
    shown.cx.update(|_, cx| composer::insert(text, cx));
    settle(shown.cx);
}

#[gpui_kit::test]
fn the_settings_fill_the_panel_beside_a_graph_and_over_it(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    for at in SIZES {
        lays(at, &mut shown);
        assert_eq!(aside("flow/about", &mut shown), [16., 16.], "{at:?}");
    }
}

/// Be the chat there, or begun with its first message.
#[gpui_kit::test]
fn one_can_write_in_the_chat_of_a_workflow_however_wide_its_panel_is(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let row = ["plus", "templates", "send"];
    for name in ["Ship a change", "Every step"] {
        shown.go(name);
        lays(SIZES[0], &mut shown);
        shown.presses("Chat");
        for at in SIZES {
            lays(at, &mut shown);
            one_can_write(&format!("{name} {at:?}"), &row, &mut shown);
        }
    }
    // Without a sidebar at the right the page reaches that edge of the window.
    arranges(&mut shown, |own| {
        (own.side.kind, own.side.at) = (SideKind::Hidden, Edge::Right);
    });
    lays((880., 400.), &mut shown);
    one_can_write("no sidebar at the right", &row, &mut shown);
}

/// While a reply runs Steer stands before Send, and what waits for its end over the text, each with some of what it says.
#[gpui_kit::test]
fn one_can_write_in_the_chat_of_a_workflow_while_it_replies(cx: &mut TestAppContext) {
    let runs = |held: &mut Value| {
        let statuses = held["accounts"]["statuses"].as_object_mut().unwrap();
        for status in statuses.values_mut() {
            status["auth"] = "ready".into();
        }
        let docs = held["answers"]["workflow_store"]["docs"]
            .as_array()
            .unwrap();
        let made = docs.iter().find(|doc| doc["title"] == "Ship a change");
        let id = made.unwrap()["chat"].clone();
        let chats = held["conversations"].as_array_mut().unwrap();
        let chat = chats.iter_mut().find(|chat| chat["id"] == id).unwrap();
        let reply = chat["messages"].as_array_mut().unwrap().last_mut();
        let reply = reply.unwrap().as_object_mut().unwrap();
        reply.insert("status".into(), "running".into());
        reply.remove("durationMs");
    };
    let mut shown = open(workspace(runs), cx);
    shown.go("Ship a change");
    lays(SIZES[0], &mut shown);
    shown.presses("Chat");
    writes("Watch the builds", &mut shown);
    shown.click("send");
    assert!(shown.has("queued"), "it waits for the end of the reply");
    writes("And tell me", &mut shown);
    let waits = shown.app.settings()["queuedMessages"][0]["id"].clone();
    let waits = format!("queued/{}", waits.as_str().unwrap());
    let says = |shown: &mut Shown| {
        let row = shown.place(&waits).unwrap();
        let texts = shown.cx.update(|window, _| window.drawn_texts());
        let mut on = texts.iter().filter(|(_, own)| row.contains(&own.center()));
        on.any(|(text, _)| text.starts_with("Wat"))
    };
    let row = ["plus", "templates", "steer", "send"];
    for at in SIZES {
        lays(at, &mut shown);
        one_can_write(&format!("{at:?}"), &row, &mut shown);
        // In one line, whatever that leaves of it: several of them leave the chat its room.
        let high = shown.place(&waits).unwrap().size.height;
        assert!(says(&mut shown) && high <= px(32.), "{at:?} {high}");
    }
    // Beside a sidebar as wide as one can have it.
    arranges(&mut shown, |own| own.side.width = 450.);
    lays((900., 400.), &mut shown);
    one_can_write("beside a wide sidebar", &row, &mut shown);
    assert!(says(&mut shown));
}

/// It is written beside its empty graph, and takes what is dropped there as any chat does.
#[gpui_kit::test]
fn a_new_workflow_takes_what_is_dropped_on_its_message(cx: &mut TestAppContext) {
    use gpui_kit::{ExternalPaths, FileDropEvent, InputEvent as _};
    let mut shown = open(workspace(|_| {}), cx);
    shown.cx.update(|_, cx| workflows::new_chat(cx));
    settle(shown.cx);
    assert!(shown.has("workflow-side"));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sketch.png");
    image::RgbaImage::new(1, 1).save(&path).unwrap();
    let position = shown.place("message").unwrap().center();
    let paths = ExternalPaths(vec![path].into());
    for event in [
        FileDropEvent::Entered { position, paths },
        FileDropEvent::Pending { position },
        FileDropEvent::Submit { position },
    ] {
        let event = event.to_platform_input();
        shown
            .cx
            .update(|window, cx| _ = window.dispatch_event(event, cx));
        settle(shown.cx);
    }
    let lines = crate::testing::reads(shown.cx);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Take out sketch.png")),
        "{lines:#?}"
    );
}

/// Its message box has the computer it runs on beside its tools, of which one can have many.
#[gpui_kit::test]
fn one_can_say_what_a_new_workflow_is_for_however_wide_its_panel_is(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    arranges(&mut shown, |own| {
        own.limits = Limits::Ring;
        own.tools = ["plus", "templates", "mode", "attach"]
            .map(String::from)
            .into();
    });
    shown.cx.update(|_, cx| {
        workflows::new_chat(cx);
        workflows::choose_kind(true, cx);
    });
    settle(shown.cx);
    for at in SIZES {
        lays(at, &mut shown);
        let row = [
            "plus",
            "templates",
            "mode",
            "attach",
            "mission-driver",
            "limits",
            "send",
        ];
        one_can_write(&format!("{at:?}"), &row, &mut shown);
        // What has no room beside the tools stands below them.
        let tops = ["plus", "attach"].map(|name| shown.place(name).unwrap().top());
        assert_eq!(tops[0], tops[1], "{at:?}: the tools stand in one line");
        // What says of a kind what it is gives way where its button has no room for it. All letters are as wide as
        // one another here, and the smaller ones 12 pixels high.
        let kind = shown.place("tab/Static").unwrap();
        let texts = shown.cx.update(|window, _| window.drawn_texts());
        for (text, own) in texts.iter().filter(|(_, own)| own.intersects(&kind)) {
            let takes = px(text.chars().count() as f32 * 0.6 * 12. - 1.);
            let fits = text.contains('…') || own.size.width >= takes;
            assert!(fits, "{at:?}: {text} in {own:?}");
        }
    }
    shown.click("mission-driver");
    assert!(shown.has("menu"));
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

/// A workflow turns into its chat in the tab it is in. Nobody went anywhere by that, least of all to what was written
/// last in another.
#[gpui_kit::test]
fn its_chat_leads_back_to_nothing_written_elsewhere(cx: &mut TestAppContext) {
    let mut shown = show("Every step", cx);
    let workflow = Place::Workflow(shown.id("Every step"));
    shown
        .cx
        .update(|_, cx| composer::new_chat(Start::default(), cx));
    settle(shown.cx);
    shown.cx.simulate_input("Not sent yet");
    settle(shown.cx);
    shown.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            nav.go(Place::Now, cx);
            nav.go_as(workflow.clone(), How::Apart, cx);
        });
    });
    settle(shown.cx);
    let leads = |shown: &mut Shown| {
        let leads = shown.cx.update(|window, cx| frame::leads_back(window, cx));
        leads.map(|name| name.to_string())
    };
    for (tab, at) in [
        ("Workflow", workflow.clone()),
        ("Chat", Place::NewChat),
        ("Workflow", workflow.clone()),
    ] {
        shown.presses(tab);
        assert_eq!((shown.at(), leads(&mut shown)), (at, None));
    }
    shown.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
    });
    settle(shown.cx);
    assert_eq!(leads(&mut shown).as_deref(), Some("Not sent yet"));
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
    // What goes back in the window leads to where its reader was, which was not the workflow.
    let leads = |shown: &mut Shown| {
        let leads = shown.cx.update(|window, cx| frame::leads_back(window, cx));
        leads.map(|name| name.to_string())
    };
    assert_ne!(leads(&mut shown).as_deref(), Some("the workflow"));
    shown.click("back");
    assert!(shown.has("The graph") && shown.beside("What it is for"));
    // The list of its runs leads to it again, and from there both lead to the workflow.
    shown.presses("Runs");
    let run = shown.id("Check a change, running");
    shown.click(&run);
    assert!(shown.has("What the run did"));
    assert_eq!(leads(&mut shown).as_deref(), Some("the workflow"));
    assert!(shown.has("back"));
    // One arrow is enough where both would stand in one head.
    shown.cx.update(|_, cx| look::set("top.tabs", false, cx));
    settle(shown.cx);
    assert!(!shown.has("back"));
    shown.click("go-back");
    assert!(shown.has("The graph") && !shown.has("What the run did"));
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

impl Shown<'_> {
    /// The window goes to Now.
    fn leaves(&mut self) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
        });
        settle(self.cx);
    }
}

#[gpui_kit::test]
fn one_deleted_while_its_reader_was_elsewhere_is_gone(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    assert!(shown.has("flow-name"));
    shown.leaves();
    shown.loses("Ship a change");
    shown.hears();
    shown.go("Ship a change");
    assert!(shown.reads("This workflow is gone."));
    assert!(!shown.has("flow-name") && !shown.has("card/draft"));
}

impl Shown<'_> {
    /// Another device deletes the workflow called `name`, which the window has yet to hear.
    fn loses(&mut self, name: &str) {
        let id = self.id(name).to_string();
        let read = self
            .store
            .read(std::slice::from_ref(&id), &BTreeMap::new())
            .unwrap();
        let revision = read["docs"][0]["revision"].as_u64().unwrap();
        assert_eq!(self.store.remove(&id, revision).unwrap()["ok"], true);
    }

    /// The window hears what other devices did.
    fn hears(&mut self) {
        self.cx.update(|_, cx| {
            let flows = cx.model().flows.clone();
            flows.update(cx, |flows, cx| flows.refresh(cx));
        });
        settle(self.cx);
    }
}

/// Nobody else has it: it stays with its writer, who is told that there is nowhere to save it.
#[gpui_kit::test]
fn what_was_written_of_a_deleted_workflow_stays(cx: &mut TestAppContext) {
    const WROTE: &str = "Look closer";
    const SAYS: &str =
        "This workflow was deleted. What you wrote stays here until Agent Studio closes.";
    let mut shown = show("Ship a change", cx);
    shown.click("card/check");
    shown.loses("Ship a change");
    shown.write("name", WROTE);
    shown.hears();
    assert!(shown.shows(WROTE) && shown.reads(SAYS));
    for _ in 0..2 {
        shown.leaves();
        shown.go("Ship a change");
        assert!(shown.has("card/check") && shown.shows(WROTE));
        assert!(shown.reads(SAYS));
    }
}

/// One turned away from before it came is as any other that was left.
#[gpui_kit::test]
fn a_workflow_that_never_came_to_show_is_read_no_more(cx: &mut TestAppContext) {
    let mut shown = open(workspace(|_| {}), cx);
    shown.leaves();
    let ship = shown.id("Ship a change");
    let goes = |place: Place, shown: &mut Shown| {
        shown.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
        shown.cx.run_until_parked();
    };
    shown.app.holds("workflow_store");
    goes(Place::Workflow(ship.clone()), &mut shown);
    assert!(!shown.has("flow-name"), "it is yet to be read");
    goes(Place::Now, &mut shown);
    shown.app.lets_go("workflow_store");
    settle(shown.cx);
    let reads = |shown: &Shown| {
        let asked = shown.app.asked("workflow_store").into_iter();
        asked
            .filter(|asked| asked["request"]["op"] == "read")
            .count()
    };
    let before = reads(&shown);
    shown.changes(&ship, |body| body["description"] = "From the phone.".into());
    assert_eq!(reads(&shown), before, "nobody sees it");
}

/// Only what shows is followed. What its reader left of the others is found again all the same, and what they did
/// there can still be undone, also over what another device did to it meanwhile.
#[gpui_kit::test]
fn a_workflow_out_of_sight_is_read_no_more_and_found_as_it_was_left(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let ship = shown.id("Ship a change");
    shown.click("card/check");
    shown.write("name", "Look at it closely");
    let title = |shown: &Shown| {
        let ship = shown.definition("Ship a change");
        let mut nodes = ship.graph.nodes.iter();
        nodes.find(|node| node.id == "check").unwrap().title.clone()
    };
    assert_eq!(title(&shown), "Look at it closely");
    shown.go("Check a change");
    shown.leaves();
    let reads = |shown: &Shown| {
        let asked = shown.app.asked("workflow_store");
        let asked = asked.iter().map(|asked| &asked["request"]);
        asked.filter(|request| request["op"] == "read").count()
    };
    let before = reads(&shown);
    shown.changes(&ship, |body| body["description"] = "From the phone.".into());
    assert_eq!(reads(&shown), before, "nobody sees it");
    shown.go("Ship a change");
    assert!(reads(&shown) > before);
    assert!(shown.has("name"), "the step that was chosen still is");
    shown.click("The graph");
    shown.keys("ctrl-z");
    assert_ne!(title(&shown), "Look at it closely");
    let ship = shown.definition("Ship a change");
    assert_eq!(ship.description, "From the phone.");
}

/// Two workflows may have a step of one id, as a copy of one has: what is tried in the first holds nothing in the other.
#[gpui_kit::test]
fn a_try_holds_the_button_of_its_own_workflow_alone(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    shown.click("card/test");
    let is_held = |shown: &mut Shown| {
        let off = crate::testing::disabled(shown.cx);
        off.iter().any(|line| line == "Button Try it")
    };
    assert!(shown.has("try") && !is_held(&mut shown));
    let store = shown.store.clone();
    shown.app.answers_in_time("workflow_store", move |asked| {
        use futures::FutureExt as _;
        match asked["request"]["op"] == "put" {
            true => futures::future::pending().boxed(),
            false => futures::future::ready(answer(&store, asked)).boxed(),
        }
    });
    shown.click("try");
    assert!(is_held(&mut shown));
    shown.go("Check a change, running");
    shown.click("back");
    shown.click("card/test");
    assert!(shown.has("try") && !is_held(&mut shown));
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
