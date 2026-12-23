//! What works for a chat, under its row: the chats its agent started, its sub-agents, and the chats
//! of the runs it started.
use super::*;
use crate::testing::click;

const HOST: &str = "Fix the login";

/// A chat at work whose agent started a review, which runs, and an icon, which is drawn.
fn with_sub_chats() -> Vec<Value> {
    let by_mine = |more: Value| {
        let mut started = json!({ "startedBy": { "chatId": "mine" } });
        with(&mut started, more);
        started
    };
    let asked = json!({ "senders": [{ "chatId": "mine", "name": HOST }] });
    let mut review = running("review", "Review of the diff", "14:41", json!({}));
    with(&mut review, by_mine(json!({})));
    with(&mut review["messages"][0], asked.clone());
    let mut icon = chat("icon", "Icon", "14:42", by_mine(json!({})));
    with(&mut icon["messages"][0], asked);
    vec![
        chat("mine", HOST, "14:40", json!({})),
        review,
        icon,
        chat("other", "Something else", "13:00", json!({})),
    ]
}

#[gpui_kit::test]
fn a_chat_an_agent_started_lies_under_its_row(cx: &mut TestAppContext) {
    let (staged, cx) = open(workspace(with_sub_chats(), json!({})), "other", cx);
    assert_eq!(rows(cx), ["mine", "other"], "it has no row of its own");
    assert_eq!(label("tab-active", cx), "Active 2");
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
    click("started:review", cx);
    assert_eq!(shown(cx).as_deref(), Some("review"));
    assert_eq!(read("started:review", cx).unwrap()["selected"], true);
    // While one of them works, the chat stays in Active.
    point_at("chat:mine", cx);
    assert!(!has("chat:mine/archive", cx));
    click("chat:mine/fold", cx);
    assert_eq!(of_kind("started:", cx), [""; 0]);
    assert_eq!(read("chat:mine/fold", cx).unwrap()["expanded"], false);
    // Folded away, a question of one still shows on the row above.
    let question = json!({ "kind": "question", "question": { "id": "q", "revision": 1,
        "status": "pending", "questions": [] } });
    staged.says("review-run", vec![question]);
    settle(cx);
    let said = label("chat:mine", cx);
    assert!(said.contains("Review of the diff waits for you"), "{said}");
    click("chat:mine/fold", cx);
    assert_eq!(
        label("started:review", cx),
        "Review of the diff, waiting for you"
    );
}

#[gpui_kit::test]
fn a_chat_takes_those_it_started_along(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    chats[1]["messages"][1]["status"] = "complete".into();
    let (staged, cx) = open(workspace(chats, json!({})), "other", cx);
    // One put away by itself stays under its chat, behind a row of its own.
    point_at("started:review", cx);
    click("started:review/archive", cx);
    assert_eq!(of_kind("started:", cx), ["icon"]);
    assert_eq!(label("earlier:mine", cx), "1 in History");
    click("earlier:mine", cx);
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
    assert!(!has("earlier:mine", cx));
    // The chat takes both along, where they start folded under its row.
    point_at("chat:mine", cx);
    click("chat:mine/archive", cx);
    assert_eq!(rows(cx), ["other"]);
    click("tab-history", cx);
    assert_eq!(rows(cx), ["mine"]);
    assert_eq!(of_kind("started:", cx), [""; 0]);
    click("chat:mine/fold", cx);
    assert_eq!(of_kind("started:", cx).len(), 2);
    // Deleting the chat takes them too.
    ask_menu("chat:mine", cx);
    click("chat-menu/delete", cx);
    click("delete-confirm", cx);
    assert_eq!(lines(cx), ["empty"]);
    for gone in ["mine", "review", "icon"] {
        assert!(staged.chat(gone).is_none(), "{gone} is still there");
    }
}

#[gpui_kit::test]
fn a_search_finds_a_started_chat_by_its_own_name(cx: &mut TestAppContext) {
    let (staged, cx) = open(workspace(with_sub_chats(), json!({})), "other", cx);
    click("search", cx);
    cx.simulate_input("review of");
    settle(cx);
    // Its chat does not match, so it has a row of its own.
    assert_eq!(rows(cx), ["review"]);
    click("clear-search", cx);
    ask_menu("started:icon", cx);
    click("chat-menu/delete", cx);
    click("delete-confirm", cx);
    assert_eq!(of_kind("started:", cx), ["review"]);
    assert!(staged.chat("mine").is_some());
}

#[gpui_kit::test]
fn a_started_chat_can_stand_apart(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    chats[1]["startedBy"]["apart"] = true.into();
    let (_, cx) = open(workspace(chats, json!({})), "other", cx);
    assert_eq!(of_kind("started:", cx), ["icon"]);
    let mut own = rows(cx);
    own.sort();
    assert_eq!(own, ["mine", "other", "review"]);
    // With nothing listed under rows, each has one of its own.
    let subchats = |to: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::change(cx, false, |look| look.subchats = to.into()));
        settle(cx);
    };
    subchats("off", cx);
    assert_eq!(of_kind("started:", cx), [""; 0]);
    assert_eq!(rows(cx).len(), 4);
    subchats("all", cx);
    assert_eq!(rows(cx).len(), 3);
}

#[gpui_kit::test]
fn sub_agents_at_work_lie_under_their_chat(cx: &mut TestAppContext) {
    let holder = json!({ "id": "claude:agents", "revision": 1, "category": "agent",
        "name": "Agents", "status": "running", "agents": [
            { "id": "a", "name": "Explore the relay", "status": "running", "startMs": 60000,
                "model": "claude-haiku-4-5" },
            { "id": "b", "name": "Done already", "status": "complete" },
            { "id": "c", "name": "Read the docs", "status": "running" },
        ] });
    let agents = json!({ "blocks": [{ "type": "activity", "text": "Agents", "tool": holder }] });
    let chats = vec![running("mine", "Look around", "14:40", agents)];
    let (staged, cx) = open(workspace(chats, json!({})), "mine", cx);
    assert_eq!(of_kind("agent:", cx), ["mine:0", "mine:1"]);
    assert_eq!(label("agent:mine:0", cx), "Explore the relay");
    assert_eq!(label("agent:mine:1", cx), "Read the docs");
    // Settings may list the chats of runs alone.
    cx.update(|_, cx| look::change(cx, false, |look| look.subchats = "workflows".into()));
    settle(cx);
    assert_eq!(of_kind("agent:", cx), [""; 0]);
    cx.update(|_, cx| look::change(cx, false, |look| look.subchats = "all".into()));
    staged.ends("mine-run", "complete");
    settle(cx);
    assert_eq!(of_kind("agent:", cx), [""; 0], "they end with their reply");
}

#[gpui_kit::test]
fn the_chats_of_a_run_lie_under_it(cx: &mut TestAppContext) {
    let chats = vec![
        chat("mine", "My chat", "14:00", json!({})),
        running("step", "Collect the numbers", "14:20", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "mine", cx);
    let run = json!({ "kind": "run", "status": "running", "detail": "Collect the numbers",
        "createdAt": "2026-12-22T14:20:00.000Z", "definitionId": "report",
        "conversations": ["step"] });
    let flows = vec![
        flow("run", "Nightly report", run),
        flow("report", "Nightly report", json!({})),
    ];
    keeps(flows, &staged, cx);
    assert_eq!(rows(cx), ["mine"], "a run's chat is none of yours");
    assert_eq!(
        lines(cx)[..3],
        ["title:Workflows", "run:run", "worker:step"]
    );
    assert_eq!(label("run:run", cx), "Nightly report, collect the numbers");
    click("worker:step", cx);
    assert_eq!(shown(cx).as_deref(), Some("step"));
}
