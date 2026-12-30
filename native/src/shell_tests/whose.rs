//! The page of a sub-agent and what it has in common with a chat an agent started: the line under the
//! head, the steps from one to the next, their list and their rows, in the whole window.
use super::{chat, chats_of, keyboard::walk, on, open};
use crate::{
    frame,
    look::{self, arranged::Tab},
    model::{HasModel, Place},
    testing::{self, click, keys, place, places, reads, settle},
};
use gpui_kit::{Modifiers, MouseButton, SharedString, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const RUN: &str = "at-work";

fn agent(id: &str, name: &str, status: &str, more: Value) -> Value {
    let mut agent = json!({ "id": id, "agentId": format!("agent-{id}"), "name": name,
        "status": status, "task": format!("Look at the {id}.\nTell what you find."),
        "model": "claude-haiku-4-5", "reasoning": "high", "startMs": 1_000,
        "elapsedMs": 120_000 });
    let more = more.as_object().cloned().unwrap_or_default();
    agent.as_object_mut().unwrap().extend(more);
    agent
}

fn call(id: &str, by: &str, at: u64) -> Value {
    json!({ "type": "activity", "text": "", "tool": { "id": id, "category": "tool", "revision": 1,
        "name": "Bash", "operation": "command", "commandRun": true, "status": "complete",
        "command": format!("npm run {id}"), "detail": format!("npm run {id}"), "parentId": by,
        "startMs": at, "elapsedMs": 900 } })
}

/// A long report, whose beginning names it.
fn report(of: &str) -> String {
    format!(
        "Report of the {of}.\n\n{}",
        "It goes on for some lines.\n\n".repeat(60)
    )
}

/// A chat whose reply runs with three sub-agents, one of them done, and two chats its agent started, of which
/// one replies.
fn tides() -> Value {
    let said =
        |id: &str, text: &str| json!({ "id": id, "text": text, "complete": true, "after": 0 });
    let agents = json!([
        agent(
            "wind",
            "Wind at night",
            "running",
            json!({ "messages": [said("m1", "I look at the wind.")] })
        ),
        agent(
            "maps",
            "Old maps",
            "complete",
            json!({ "startMs": 2_000, "result": report("maps") })
        ),
        agent("rocks", "Rocks", "running", json!({ "startMs": 3_000 })),
    ]);
    let holder = json!({ "type": "activity", "text": "Sub-agents", "tool": { "id": "claude:agents",
        "name": "Sub-agents", "category": "agent", "revision": 1, "status": "running",
        "agents": agents } });
    let mut tides = chat("tides", "14:00", json!({}));
    let reply = &mut tides["messages"][1];
    reply["status"] = "running".into();
    reply["runId"] = RUN.into();
    reply["blocks"] = json!([
        holder,
        call("wind-1", "wind", 4_000),
        call("rocks-1", "rocks", 5_000)
    ]);
    let helper = |id: &str, title: &str, status: &str| {
        let more = json!({ "title": title, "startedBy": { "chatId": "tides", "runId": RUN } });
        let mut own = chat(id, "14:10", more);
        own["messages"][0]["senders"] = json!([{ "chatId": "tides", "name": "Tides" }]);
        (own["messages"][1]["status"], own["messages"][1]["runId"]) = (status.into(), id.into());
        own
    };
    let chats = vec![
        tides,
        helper("birds", "Birds", "running"),
        helper("fish", "Fish", "complete"),
        chat("other", "13:00", json!({})),
    ];
    let live = json!([{ "runId": RUN, "conversationId": "tides" },
        { "runId": "birds", "conversationId": "birds" }]);
    chats_of(chats, json!({ "answers": { "live_runs": live } }))
}

fn of_tides(id: &str) -> Place {
    Place::Agent {
        chat: "tides".into(),
        id: id.to_owned().into(),
    }
}

fn a_chat(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

fn at(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
}

/// What the line under the head says, and where among all that works there it is.
fn line(cx: &mut VisualTestContext) -> Option<String> {
    let line = place("chat/whose", cx)?;
    let texts = cx.update(|window, _| window.drawn_texts());
    let mut own: Vec<_> = texts
        .iter()
        .filter(|(_, at)| line.contains(&at.center()))
        .collect();
    own.sort_by(|(_, one), (_, other)| one.left().as_f32().total_cmp(&other.left().as_f32()));
    let words: Vec<String> = own.iter().map(|(text, _)| text.to_string()).collect();
    Some(words.join(" "))
}

/// The rows under the chat, by the names of their lines.
fn under(cx: &mut VisualTestContext) -> Vec<String> {
    let mut rows = places("agent:tides", cx);
    rows.extend(places("started:", cx));
    rows.sort_by(|(_, one), (_, other)| one.top().as_f32().total_cmp(&other.top().as_f32()));
    let named = rows.into_iter().map(|(name, _)| name);
    named.filter(|name| !name.contains("/")).collect()
}

/// Whether assistive technology is told that the row called `name` is the one that shows.
fn selected(name: &str, cx: &mut VisualTestContext) -> bool {
    let tree = super::tree(cx);
    let nodes = tree["nodes"].as_object().unwrap().values();
    let mut named = nodes.filter(|node| {
        let label = node["aria"]["label"].as_str().unwrap_or_default();
        label.split(", ").next() == Some(name) && node["aria"]["role"] == "Button"
    });
    named.any(|node| node["aria"]["selected"] == true)
}

#[gpui_kit::test]
fn a_sub_agent_shows_as_a_chat_that_says_whose_it_is(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), a_chat("tides"), cx);
    assert_eq!(line(cx), None, "a chat of its user's works for none");
    click("agent:tides:tides-said:wind", cx);
    assert_eq!(at(cx), of_tides("wind"));
    assert_eq!(line(cx).as_deref(), Some("Sub-agent of Tides 1 of 3"));
    let read = reads(cx);
    let says = |text: &str| read.iter().any(|line| line.contains(text));
    for text in [
        "Look at the wind.",
        "I look at the wind.",
        "npm run wind-1",
        "Haiku 4.5",
    ] {
        assert!(says(text), "{text}: {read:#?}");
    }
    let chat = place("messages/box", cx).expect("the chat");
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let mut here = texts.filter(|(_, at)| chat.contains(&at.center()));
    let others = here.any(|(text, _)| text.contains("rocks-1"));
    assert!(!others, "what others did is no part of it");
    let named = read
        .iter()
        .any(|line| line.starts_with("Tab ") && line.contains("Wind at night"));
    assert!(named, "{read:#?}");
    // Its name is its chat's agent's to give.
    assert!(place("name", cx).is_none());
    click("whose/back", cx);
    assert_eq!(at(cx), a_chat("tides"));
}

/// The arrows go around all that works under the chat, its sub-agents first and then its sub-chats, and the
/// one that shows is among them though it is over.
#[gpui_kit::test]
fn the_arrows_go_on_to_what_else_works_there(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), of_tides("wind"), cx);
    for (to, says) in [
        (of_tides("rocks"), "Sub-agent of Tides 2 of 3"),
        (a_chat("birds"), "Sub-chat of Tides 3 of 3"),
        (of_tides("wind"), "Sub-agent of Tides 1 of 3"),
    ] {
        click("whose/next", cx);
        assert_eq!(at(cx), to);
        assert_eq!(line(cx).as_deref(), Some(says));
    }
    click("whose/before", cx);
    assert_eq!(at(cx), a_chat("birds"));
    cx.update(|_, cx| super::go(of_tides("maps"), cx));
    settle(cx);
    assert_eq!(line(cx).as_deref(), Some("Sub-agent of Tides 2 of 4"));
    cx.update(|_, cx| super::go(a_chat("fish"), cx));
    settle(cx);
    assert_eq!(line(cx).as_deref(), Some("Sub-chat of Tides 4 of 4"));
}

#[gpui_kit::test]
fn all_that_works_there_is_listed_by_what_it_is(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), a_chat("birds"), cx);
    click("whose/list", cx);
    let read = reads(cx);
    let from = read
        .iter()
        .position(|line| line.ends_with("Sub-agents"))
        .expect("its groups");
    let words = |line: &String| {
        line.split_once(' ')
            .map_or("", |(_, words)| words)
            .to_owned()
    };
    let listed: Vec<String> = read[from..].iter().map(words).take(8).collect();
    let expected = [
        "Sub-agents",
        "Wind at night",
        "Rocks",
        "Sub-chats",
        "Birds",
        "Finished",
        "Fish",
        "Old maps",
    ];
    assert_eq!(listed, expected);
    click("menu/agent:maps", cx);
    assert_eq!(at(cx), of_tides("maps"));
    assert!(place("menu/agent:maps", cx).is_none());
}

/// One that is over opens where its report begins, and one at work at its end.
#[gpui_kit::test]
fn one_that_is_over_opens_at_its_report(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), of_tides("maps"), cx);
    let top = place("chat", cx).expect("the chat").top();
    let texts = cx.update(|window, _| window.drawn_texts());
    let begins = texts
        .iter()
        .find(|(text, _)| text.starts_with("Report of the maps."));
    let begins = begins.expect("the report begins in sight").1.top();
    assert!(
        begins - top < gpui_kit::px(200.),
        "{begins:?} below {top:?}"
    );
}

/// The list marks its row, where it stands though it is over, and leads to it in a tab of its own as well.
#[gpui_kit::test]
fn its_row_is_marked_and_leads_to_it(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), a_chat("tides"), cx);
    let working = [
        "agent:tides:tides-said:wind",
        "agent:tides:tides-said:rocks",
        "started:birds",
    ];
    assert_eq!(under(cx), working);
    cx.update(|_, cx| super::go(of_tides("maps"), cx));
    settle(cx);
    let own = "agent:tides:tides-said:maps";
    assert_eq!(under(cx), [working[0], own, working[1], working[2]]);
    assert!(selected("Old maps", cx) && !selected("Tides", cx));
    // Gone from there it is among what has finished again, in Work.
    cx.update(|_, cx| super::go(a_chat("other"), cx));
    settle(cx);
    assert_eq!(under(cx), working);
    // The middle button opens either in a tab of its own.
    let tabs = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.model().nav.read(cx).tabs().len());
    for (row, opens, count) in [
        (working[1], of_tides("rocks"), 2),
        (working[2], a_chat("birds"), 3),
    ] {
        let row = place(row, cx).unwrap().center();
        cx.simulate_mouse_down(row, MouseButton::Middle, Modifiers::default());
        cx.simulate_mouse_up(row, MouseButton::Middle, Modifiers::default());
        settle(cx);
        assert_eq!((at(cx), tabs(cx)), (opens, count));
    }
    // Closed, the page of a sub-agent leads back to its chat.
    keys("ctrl-w", cx);
    assert_eq!(at(cx), of_tides("rocks"));
    keys("ctrl-w", cx);
    assert_eq!(at(cx), a_chat("tides"));
}

/// With none of them listed the row of its chat says where one is.
#[gpui_kit::test]
fn where_none_is_listed_its_chat_is_marked(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), of_tides("wind"), cx);
    cx.update(|_, cx| look::set("row.subs", "off", cx));
    settle(cx);
    assert!(under(cx).is_empty());
    assert!(selected("Tides", cx));
}

#[gpui_kit::test]
fn its_menu_does_what_can_be_done_with_it(cx: &mut TestAppContext) {
    let (staged, cx) = open(tides(), of_tides("wind"), cx);
    staged.answers("stop_background_work", |_| Ok(Value::Null));
    click("more", cx);
    // It shows in its tab already.
    assert!(place("menu/Open in a tab", cx).is_none());
    click("menu/Copy its task", cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|own| own.text()));
    assert_eq!(
        copied.as_deref(),
        Some("Look at the wind.\nTell what you find.")
    );
    click("more", cx);
    click("menu/Stop", cx);
    let asked = &staged.asked("stop_background_work")[0];
    let of = (&asked["conversationId"], &asked["id"]);
    assert_eq!(of, (&json!("tides"), &json!("agent-wind")));
    click("more", cx);
    click("menu/Go to its chat", cx);
    assert_eq!(at(cx), a_chat("tides"));
    // One that is over has nothing to stop, and opens beside its chat from its row in Work.
    let row = place("agent:tides:tides-said:rocks", cx).unwrap().center();
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
    settle(cx);
    click("menu/Open in a tab", cx);
    assert_eq!(at(cx), of_tides("rocks"));
}

/// A later reply that writes to one it finds there wakes it, and starts none.
#[gpui_kit::test]
fn its_chat_says_that_it_was_woken(cx: &mut TestAppContext) {
    let mut own = chat("later", "14:20", json!({}));
    let holder = |agents: Value| {
        json!({ "type": "activity", "text": "", "tool": { "id": "claude:agents", "revision": 1,
            "name": "Sub-agents", "category": "agent", "status": "complete", "agents": agents } })
    };
    let done = |id: &str| {
        agent(
            id,
            id,
            "complete",
            json!({ "result": format!("Report of {id}.") }),
        )
    };
    let said = json!({ "type": "markdown", "text": "Done." });
    let messages = own["messages"].as_array_mut().unwrap();
    messages[1]["blocks"] = json!([holder(json!([done("maps")])), said]);
    for (id, agents) in [
        ("woken", json!([done("maps")])),
        ("both", json!([done("maps"), done("coast")])),
    ] {
        let mut later = messages[1].clone();
        (later["id"], later["runId"]) = (id.into(), id.into());
        later["blocks"] = json!([holder(agents), said]);
        messages.push(later);
    }
    let (_, cx) = open(chats_of(vec![own], json!({})), a_chat("later"), cx);
    for (reply, says) in [
        ("later-said", "Started 1 agent"),
        ("woken", "Woke 1 agent"),
        ("both", "Started 1 agent, woke 1"),
    ] {
        click(&format!("{reply}/work//history"), cx);
        let read = reads(cx);
        assert!(
            read.iter().any(|line| line.ends_with(says)),
            "{says}: {read:#?}"
        );
        click(&format!("{reply}/work//history"), cx);
    }
}

/// What a call of it looked at and printed is its chat's reply's to give, and opens there as in any chat.
#[gpui_kit::test]
fn what_it_looked_at_shows_and_opens(cx: &mut TestAppContext) {
    let mut workspace = tides();
    let mut seen = call("coast", "maps", 6_000);
    let tool = seen["tool"].as_object_mut().unwrap();
    for field in ["command", "commandRun", "detail"] {
        tool.remove(field);
    }
    tool.extend(
        json!({ "name": "View image", "operation": "viewImage", "path": "C:\\atlas\\coast.png",
        "output": { "lines": 0, "bytes": 0, "images": 1 } })
        .as_object()
        .unwrap()
        .clone(),
    );
    let blocks = &mut workspace["conversations"][0]["messages"][1]["blocks"];
    blocks.as_array_mut().unwrap().push(seen);
    let (staged, cx) = open(workspace, of_tides("maps"), cx);
    staged.answers("read_tool_output_image", |_| {
        Ok(crate::viewers::tests::picture(1200, 750))
    });
    let part = |name: &str| format!("tides-said/maps/work//{name}");
    click(&part("history"), cx);
    let small = part("came/coast/image-0/open");
    assert!(
        place(&small, cx).is_some(),
        "{:#?}",
        places("tides-said/maps", cx)
    );
    let asked = &staged.asked("read_tool_output_image")[0];
    assert_eq!(
        (&asked["runId"], &asked["toolId"]),
        (&json!(RUN), &json!("coast"))
    );
    click(&small, cx);
    let shown = crate::viewers::tests::viewer_shows(cx);
    assert_eq!(shown, Some(("coast.png".into(), Some(0), 1)));
}

/// What its user wrote on its page to be passed on is told so in its chat, as is what the agent there wrote to
/// it: a press on either leads to it.
#[gpui_kit::test]
fn its_chat_says_what_is_about_it(cx: &mut TestAppContext) {
    let mut workspace = tides();
    let messages = &mut workspace["conversations"][0]["messages"];
    messages[0]["about"] = json!({ "id": "rocks", "name": "Rocks", "agentId": "agent-rocks" });
    let wrote = |id: &str, to: &str, says: &str| {
        json!({ "type": "activity", "text": "", "tool": { "id": id, "category": "tool", "revision": 1,
            "name": "Message agent", "operation": "sendMessage", "status": "complete", "detail": says,
            "facts": [{ "label": "Sub-agent", "value": to }] } })
    };
    // One that nobody here is called keeps its line, and takes no other's place.
    let blocks = messages[1]["blocks"].as_array_mut().unwrap();
    blocks.push(wrote("to-nobody", "agent-nobody", "Lost words"));
    blocks.push(wrote("to-rocks", "agent-rocks", "Basalt too"));
    let (_, cx) = open(workspace, a_chat("tides"), cx);
    let read = reads(cx);
    let says = |text: &str| read.iter().position(|line| line.contains(text));
    for text in ["Button About Rocks", "Button To Rocks"] {
        assert!(says(text).is_some(), "{read:#?}");
    }
    assert!(says("Lost words") < says("Basalt too"), "{read:#?}");
    let leads = |of: &str, cx: &mut VisualTestContext| {
        let all = places("", cx).into_iter().map(|(name, _)| name);
        let own: Vec<String> = all.filter(|name| name.contains(of)).collect();
        assert_eq!(own.len(), 1, "{own:?}");
        click(&own[0], cx);
        assert_eq!(at(cx), of_tides("rocks"));
        click("whose/back", cx);
        assert_eq!(at(cx), a_chat("tides"));
    };
    leads("/about/", cx);
    leads("told/to-rocks/open", cx);
}

/// The panel beside it is its chat's, and what opens there leaves the page where it is.
#[gpui_kit::test]
fn the_panel_stays_its_chats(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), a_chat("tides"), cx);
    cx.update(|window, cx| {
        if !cx
            .model()
            .frame
            .read(cx)
            .shows_panel("tides", frame::Fit::of(window), cx)
        {
            frame::toggle_panel(window, cx);
        }
    });
    settle(cx);
    click("crew/agent:maps", cx);
    assert_eq!(at(cx), of_tides("maps"));
    assert!(place("crew/chat:birds", cx).is_some());
    click("tab/Details", cx);
    assert_eq!(at(cx), of_tides("maps"));
    click("side-panel", cx);
    assert!(place("panel", cx).is_none());
}

/// The chat that makes a workflow has the graph of that around it, and so no room for the panel. The page of a sub-agent
/// of it has none around it, nor has the chat of one of its steps, so there the panel stands as beside any other.
#[gpui_kit::test]
fn the_panel_stands_beside_what_has_no_graph_around_it(cx: &mut TestAppContext) {
    let mut flows = super::workspace("workflows");
    let agents = json!([agent(
        "maps",
        "Old maps",
        "complete",
        json!({ "result": "Read." })
    )]);
    let holder = json!({ "type": "activity", "text": "Sub-agents", "tool": { "id": "claude:agents",
        "name": "Sub-agents", "category": "agent", "revision": 1, "status": "complete",
        "agents": agents } });
    let mut all: Vec<SharedString> = Vec::new();
    for chat in flows["conversations"].as_array_mut().unwrap() {
        all.push(chat["id"].as_str().unwrap().to_owned().into());
        let messages = chat["messages"].as_array_mut().unwrap().iter_mut();
        if let Some(reply) = messages.rev().find(|own| own["role"] == "assistant") {
            let blocks = reply["blocks"].as_array_mut().unwrap();
            blocks.push(holder.clone());
        }
    }
    let (_, cx) = open(flows, Place::NewChat, cx);
    let of_one = |makes: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let own = |id: &&SharedString| {
                let is_here = cx.model().workspace.read(cx).row(id).is_some();
                let is_of = crate::workflows::of_chat(id, cx).is_some();
                let is_made = crate::workflows::made_at(&a_chat(id), cx).is_some();
                is_here && is_of && is_made == makes
            };
            let id = all.iter().find(own).cloned();
            id.expect("a workflow has one, and so has a run")
        })
    };
    let (id, step) = (of_one(true, cx), of_one(false, cx));
    cx.update(|_, cx| crate::sidebar::open(&id, cx));
    settle(cx);
    let over = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| crate::panel::stands(window, cx).map(|(_, over)| over))
    };
    assert_ne!(over(cx), Some(false), "its graph has the room there");
    cx.update(|_, cx| crate::chat::open_agent(&id, &"maps".into(), false, cx));
    settle(cx);
    if over(cx).is_none() {
        cx.update(|window, cx| frame::toggle_panel(window, cx));
        settle(cx);
    }
    assert_eq!(over(cx), Some(false));
    let (panel, page) = (
        place("panel", cx).unwrap(),
        place("chat/whose", cx).unwrap(),
    );
    assert!(panel.left() >= page.right());
    cx.update(|window, cx| frame::toggle_panel(window, cx));
    settle(cx);
    assert_eq!(over(cx), None);
    cx.update(|_, cx| crate::sidebar::open(&step, cx));
    settle(cx);
    if over(cx).is_none() {
        cx.update(|window, cx| frame::toggle_panel(window, cx));
        settle(cx);
    }
    assert_eq!(over(cx), Some(false));
    assert!(place("panel", cx).is_some());
    // What a reply of it made stands there as wide as any does.
    let made = |cx: &mut VisualTestContext| cx.update(|window, cx| frame::lay(window, cx).made);
    assert!(!made(cx));
    cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held(&step).unwrap();
        let mut replies = chat.read(cx).messages.iter().filter(|own| own.is_reply());
        let visual = format!("{}/one", replies.next().unwrap().id);
        frame::show_in_panel(Tab::Results, Some(frame::At::of("visual", visual)), cx);
    });
    settle(cx);
    assert!(made(cx));
}

/// What the panel tells of a moment of its chat, or of one of its replies, leads into that.
#[gpui_kit::test]
fn what_the_panel_tells_of_its_chat_leads_there(cx: &mut TestAppContext) {
    let mut workspace = tides();
    let chat = &mut workspace["conversations"][0];
    let mut messages: Vec<Value> = Vec::new();
    for nth in 0..20 {
        let text = |text: String| json!([{ "type": "markdown", "text": text }]);
        messages.push(
            json!({ "id": format!("asked-{nth}"), "role": "user", "status": "complete",
            "blocks": text(format!("Question {nth}")) }),
        );
        messages.push(
            json!({ "id": format!("said-{nth}"), "role": "assistant", "status": "complete",
            "runId": format!("run-{nth}"), "durationMs": 60_000,
            "blocks": text(format!("Answer {nth}{}", "\n\nIt goes on.".repeat(20))) }),
        );
    }
    let last = chat["messages"].as_array().unwrap().clone();
    messages.extend(last);
    chat["messages"] = messages.into();
    let (_, cx) = open(workspace, of_tides("maps"), cx);
    cx.update(|_, cx| {
        let time = frame::At::new("time");
        frame::show_in_panel(Tab::Work, Some(time), cx);
    });
    settle(cx);
    assert_eq!(at(cx), of_tides("maps"));
    click("time/line/tides-said", cx);
    assert_eq!(at(cx), a_chat("tides"));
    // One further up, whose words show where it begins, and nothing of those after it.
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(of_tides("maps"), cx));
    });
    settle(cx);
    cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held("tides").unwrap();
        let of = crate::chat::Of {
            chat,
            chat_id: "tides".into(),
            message: "said-3".into(),
            last: false,
            read_only: false,
        };
        crate::chat::go_to_reply(&of, cx);
    });
    settle(cx);
    assert_eq!(at(cx), a_chat("tides"));
    let read = reads(cx);
    let says = |text: &str| read.iter().any(|line| line.contains(text));
    assert!(says("Answer 3") && !says("Answer 9"), "{read:#?}");
}

/// What its chat used opens in the place of its page, and that is there again once it is put away.
#[gpui_kit::test]
fn what_its_chat_used_opens_over_its_page(cx: &mut TestAppContext) {
    const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--atlas\\memory\\wind.md";
    let mut workspace = tides();
    let reads_it = json!({ "type": "activity", "text": "", "tool": { "id": "r", "revision": 1,
        "category": "tool", "name": "Read", "operation": "read", "status": "complete", "path": KEPT,
        "startMs": 100, "elapsedMs": 100 } });
    let blocks = &mut workspace["conversations"][0]["messages"][1]["blocks"];
    blocks.as_array_mut().unwrap().push(reads_it);
    let (staged, cx) = open(workspace, of_tides("maps"), cx);
    staged.answers("manage_memories", |_| {
        Ok(
            json!([{ "path": KEPT, "version": "1", "modified": 1, "begins": "It turns at noon.",
            "tokens": 5, "text": "It turns at noon." }]),
        )
    });
    cx.update(|_, cx| {
        let memory = frame::At::of("memory", format!("tides-said/{KEPT}"));
        frame::show_in_panel(Tab::Context, Some(memory), cx);
    });
    settle(cx);
    let says = |text: &str, cx: &mut VisualTestContext| {
        let read = reads(cx);
        read.iter().any(|line| line.contains(text))
    };
    assert!(place("opened", cx).is_some() && says("It turns at noon.", cx));
    assert!(place("message", cx).is_none() && says("Back to the sub-agent", cx));
    assert_eq!(at(cx), of_tides("maps"));
    // Nothing is written in a message box nobody sees.
    let is_empty = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::composer::is_empty(cx));
    keys("x", cx);
    assert!(is_empty(cx));
    click("opened/back", cx);
    assert!(place("opened", cx).is_none());
    assert!(place("message", cx).is_some() && place("chat/whose", cx).is_some());
    assert_eq!(at(cx), of_tides("maps"));
    keys("x", cx);
    assert!(!is_empty(cx));
}

/// A rewind that takes its reply back takes it, too: its page says so, and has nothing to write in.
#[gpui_kit::test]
fn one_whose_reply_is_gone_says_so(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), of_tides("nobody"), cx);
    let read = reads(cx);
    let says = |text: &str| read.iter().any(|line| line.contains(text));
    assert!(
        says("This sub-agent is no longer in its chat."),
        "{read:#?}"
    );
    assert!(place("message", cx).is_none());
    assert_eq!(on(cx).as_deref().unwrap_or(""), "");
}

/// Everything on the page of a sub-agent, and of a chat that works for another, is read aloud, and the keyboard comes
/// to each control, which says what it is.
#[test]
fn it_is_read_aloud_and_used_by_the_keyboard() {
    let waits = json!({ "id": "waits", "text": "Only the night." });
    let queued = json!({ "id": "queued", "conversationId": "tides", "text": "Newer ones too?",
        "from": "win", "at": "2026-12-22T14:40:00.000Z", "about": { "id": "maps", "name": "Old maps" } });
    for (at, says) in [
        (
            of_tides("wind"),
            ["Button Back into the box", "Button Stop"],
        ),
        (of_tides("maps"), ["Button Go there", "Button 2 of 4"]),
        (a_chat("birds"), ["Button Sub-chat of Tides", "Button Stop"]),
    ] {
        let mut workspace = tides();
        let holder = &mut workspace["conversations"][0]["messages"][1]["blocks"][0]["tool"];
        holder["agents"][0]["told"] = json!([waits]);
        workspace["queuedMessages"] = json!([queued]);
        let mut cx = TestAppContext::single();
        let (_, cx) = open(workspace, at.clone(), &mut cx);
        let page = place("chat/head", cx).unwrap().left();
        // What it does now is told without how long that has gone on, which would be news every second.
        let mut silent = testing::silent_from(page, cx);
        silent.retain(|own| !own.starts_with(char::is_numeric) || !own.ends_with('s'));
        assert_eq!(silent, [""; 0], "{at:?}");
        assert_eq!(testing::dead(cx), [""; 0], "{at:?}");
        let way: Vec<String> = walk(cx).into_iter().flatten().collect();
        for control in &way {
            let named = control
                .split_once(' ')
                .is_some_and(|(_, name)| !name.is_empty());
            assert!(
                named && !control.ends_with("(out of sight)"),
                "{at:?}: {control:?}"
            );
        }
        for control in says {
            assert!(way.iter().any(|own| own == control), "{control}: {way:#?}");
        }
    }
}

/// What stands for it in the window goes on while its chat is no longer held: its tab has its name, and what opens in
/// the panel of its chat opens beside it.
#[gpui_kit::test]
fn its_tab_and_its_panel_stay(cx: &mut TestAppContext) {
    let mut workspace = tides();
    // The window holds a chat whose reply runs, and lets go of any other.
    workspace["conversations"][0]["messages"][1]["status"] = "complete".into();
    workspace["answers"]["live_runs"] = json!([]);
    let chats = workspace["conversations"].as_array_mut().unwrap();
    chats.extend(["c1", "c2", "c3", "c4", "c5", "c6"].map(|id| chat(id, "12:00", json!({}))));
    let (staged, cx) = open(workspace, a_chat("other"), cx);
    cx.update(|_, cx| {
        crate::chat::open_agent(&"tides".into(), &"maps".into(), true, cx);
    });
    settle(cx);
    let behind = cx.update(|_, cx| cx.model().nav.read(cx).behind().clone());
    assert_eq!(behind, a_chat("tides"), "whatever showed before it");
    let named = |cx: &mut VisualTestContext| {
        let read = reads(cx);
        read.iter()
            .any(|line| line.starts_with("Tab ") && line.contains("Old maps"))
    };
    assert!(named(cx));
    staged.holds("adopt_chats");
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(a_chat("other"), cx));
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            for id in ["c1", "c2", "c3", "c4", "c5", "c6"] {
                let other = workspace.hold(id, cx).unwrap();
                workspace.shown(&other, cx);
            }
        });
    });
    settle(cx);
    let held = cx.update(|_, cx| cx.model().workspace.read(cx).held("tides").is_some());
    assert!(!held && named(cx));
}

/// Whose a chat an agent started is stands in that line alone, and in the head of one that stands apart.
#[gpui_kit::test]
fn a_sub_chat_says_so_once(cx: &mut TestAppContext) {
    for apart in [false, true] {
        let cx = &mut TestAppContext::single();
        let mut workspace = tides();
        workspace["conversations"][2]["startedBy"]["apart"] = apart.into();
        let (_, cx) = open(workspace, a_chat("fish"), cx);
        assert_eq!(line(cx).is_some(), !apart);
        let read = reads(cx);
        let chip = read.iter().any(|line| line.contains("Started by Tides"));
        assert_eq!(chip, apart, "{read:#?}");
    }
    let _ = cx;
}

/// What its user wrote to it is theirs as any message is, and no steering of a reply.
#[gpui_kit::test]
fn what_it_was_told_stands_as_its_users_words(cx: &mut TestAppContext) {
    let mut workspace = tides();
    let holder = &mut workspace["conversations"][0]["messages"][1]["blocks"][0]["tool"];
    let told = json!({ "id": "t", "text": "Only the night.", "after": 1, "said": 1 });
    holder["agents"][0]["told"] = json!([told]);
    let (_, cx) = open(workspace, of_tides("wind"), cx);
    let read = reads(cx);
    assert!(read.iter().any(|line| line == "Group You"), "{read:#?}");
    assert!(!read.iter().any(|line| line.contains("Steer")), "{read:#?}");
}

/// Its chat deleted, its page goes with that.
#[gpui_kit::test]
fn it_goes_with_its_chat(cx: &mut TestAppContext) {
    let (_, cx) = open(tides(), of_tides("wind"), cx);
    let chat = SharedString::from("tides");
    let theirs = cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            nav.replace(&Place::Chat(chat.clone()), a_chat("other"), cx);
            nav.tabs()
                .iter()
                .any(|tab| tab.place.of_chat() == Some(&chat))
        })
    });
    settle(cx);
    assert!(!theirs);
    assert_eq!(at(cx), a_chat("other"));
}
