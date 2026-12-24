//! What works for a chat, under its row: the chats its agent started, its sub-agents, and the chats
//! of the runs it started.
use super::*;
use crate::testing::click;

const HOST: &str = "Fix the login";

/// A chat whose agent started a review, which runs, and an icon, which is drawn.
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
    assert_eq!(of_kind("started:", cx), ["review"], "one that works");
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
fn one_leaves_as_its_work_ends_but_for_what_its_reader_does_there(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    // Its user went on with it, whose answer is theirs to read.
    let more = json!([
        { "id": "theirs", "role": "user", "status": "complete", "createdAt": NOW, "blocks": [] },
        { "id": "answers", "role": "assistant", "status": "running", "runId": "answers-run",
            "createdAt": NOW, "blocks": [] },
    ]);
    let icon = chats[2]["messages"].as_array_mut().unwrap();
    icon.extend(more.as_array().unwrap().clone());
    let (staged, cx) = open(workspace(chats, json!({})), "other", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    let told = |staged: &Staged| -> Vec<Value> {
        let asked = staged.asked("desktop_notification").into_iter();
        asked
            .map(|asked| asked["notice"]["conversationId"].clone())
            .collect()
    };
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
    staged.ends("review-run", "complete");
    settle(cx);
    assert_eq!(of_kind("started:", cx), ["icon"]);
    // Nothing works for its chat any more, which has finished and says so.
    assert_eq!(told(&staged), ["mine"]);
    // What it answered its user waits there until they read it, and leaves once they went on.
    staged.ends("answers-run", "complete");
    settle(cx);
    assert_eq!(label("started:icon", cx), "Icon, new reply");
    assert_eq!(told(&staged), ["mine", "icon"]);
    click("started:icon", cx);
    assert_eq!(label("started:icon", cx), "Icon");
    click("chat:other", cx);
    assert_eq!(of_kind("started:", cx), [""; 0]);
    assert!(!has("chat:mine/fold", cx), "nothing lies there");
}

#[gpui_kit::test]
fn a_chat_takes_those_it_started_along(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    chats[1]["messages"][1]["status"] = "complete".into();
    let (staged, cx) = open(workspace(chats, json!({})), "review", cx);
    // The one on screen shows under its chat, and is put away by itself.
    assert_eq!(of_kind("started:", cx), ["review"]);
    point_at("started:review", cx);
    click("started:review/archive", cx);
    assert_eq!(shown(cx).as_deref(), Some("mine"));
    assert_eq!(of_kind("started:", cx), [""; 0]);
    // The chat takes the other along.
    point_at("chat:mine", cx);
    click("chat:mine/archive", cx);
    assert_eq!(rows(cx), ["other"]);
    assert_eq!(staged.chat("icon").unwrap()["archived"], true);
    click("tab-history", cx);
    assert_eq!(rows(cx), ["mine"]);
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
    // Where both do, it lies under its chat, at work or not.
    click("search", cx);
    cx.simulate_input("i");
    settle(cx);
    assert_eq!(rows(cx), ["mine", "other"]);
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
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
    assert_eq!(of_kind("started:", cx), [""; 0]);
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
    assert_eq!(
        of_kind("agent:", cx),
        ["mine:mine-said:a", "mine:mine-said:c"]
    );
    assert_eq!(label("agent:mine:mine-said:a", cx), "Explore the relay");
    assert_eq!(label("agent:mine:mine-said:c", cx), "Read the docs");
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

/// The keys of what the open list of Sub-chats holds, from its top.
fn listed(cx: &mut VisualTestContext) -> Vec<String> {
    place("", cx);
    let measures = cx.update(|_, cx| cx.global::<Measures>().0.clone());
    let mut found: Vec<(f32, String)> = measures
        .into_iter()
        .filter_map(|(name, bounds)| {
            let key = name.strip_prefix("sub-chats/options/")?;
            key.contains(':')
                .then(|| (bounds.origin.y.as_f32(), key.to_owned()))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, key)| key).collect()
}

#[gpui_kit::test]
fn sub_chats_list_all_a_chat_started_for_good(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    let agents = json!({ "id": "claude:agents", "revision": 1, "category": "agent",
        "name": "Agents", "status": "complete", "agents": [
            { "id": "a", "name": "Explore the relay", "status": "complete", "startMs": 0 } ] });
    let blocks = json!([{ "type": "activity", "text": "Agents", "tool": agents }]);
    chats[0]["messages"][1]["blocks"] = blocks;
    chats.push(chat("sword", "Draw the sword", "14:30", json!({})));
    let (staged, cx) = open(workspace(chats, json!({})), "other", cx);
    let run = json!({ "kind": "run", "status": "completed", "createdAt": "2026-12-22T14:20:00.000Z",
        "endedAt": "2026-12-22T14:31:00.000Z", "caller": "mine", "definitionId": "art",
        "conversations": ["sword"] });
    let flows = vec![flow("run", "Art", run), flow("art", "Art", json!({}))];
    keeps(flows, &staged, cx);
    assert!(!has("sub-chats", cx), "that chat started nothing");
    click("chat:mine", cx);
    click("sub-chats", cx);
    assert_eq!(
        listed(cx),
        [
            "chat:review",
            "chat:icon",
            "run:run",
            "chat:sword",
            "agent:mine-said:a"
        ]
    );
    for group in ["Chats", "Workflows", "Sub-agents"] {
        assert!(has(&format!("group:{group}"), cx), "{group}");
    }
    let said =
        |key: &str, cx: &mut VisualTestContext| label(&format!("sub-chats/options/{key}"), cx);
    assert_eq!(
        said("chat:review", cx),
        "Review of the diff, Running · 19m 0s"
    );
    assert!(said("chat:icon", cx).starts_with("Icon, Finished · "));
    assert!(said("run:run", cx).starts_with("Art, Finished · "));
    // A sub-agent opens beside the chat, whose actions then fold, and is marked as the list opens
    // again.
    click("sub-chats/options/agent:mine-said:a", cx);
    assert!(has("subagent-panel", cx));
    click("actions", cx);
    click("sub-chats", cx);
    let marked = read("sub-chats/options/agent:mine-said:a", cx).unwrap();
    assert_eq!(marked["selected"], true);
    // A chat that ended opens, under its chat while it shows.
    click("sub-chats/options/chat:icon", cx);
    assert_eq!(shown(cx).as_deref(), Some("icon"));
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
    assert!(!has("sub-chats", cx) && !has("sub-chats/popover", cx));
    // A run's opens in its workflow, and so does the run.
    click("chat:mine", cx);
    click("subagent-panel/close", cx);
    click("sub-chats", cx);
    click("sub-chats/options/chat:sword", cx);
    assert_eq!(shown(cx).as_deref(), Some("sword"));
    assert_eq!(read("mode-workflow", cx).unwrap()["selected"], true);
}

#[gpui_kit::test]
fn a_run_a_chat_started_stands_there_between_its_chats(cx: &mut TestAppContext) {
    let chats = vec![
        chat("mine", "My chat", "14:00", json!({})),
        running("step", "Draw the sword", "14:20", json!({})),
        chat("before", "Pick the colors", "14:10", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "mine", cx);
    let run = json!({ "kind": "run", "status": "running", "createdAt": "2026-12-22T14:20:00.000Z",
        "caller": "mine", "definitionId": "art", "conversations": ["before", "step"] });
    let flows = vec![flow("run", "Art", run), flow("art", "Art", json!({}))];
    keeps(flows, &staged, cx);
    let under =
        |cx: &mut VisualTestContext| [of_kind("worker:", cx), of_kind("waiting:", cx)].concat();
    assert_eq!(under(cx), ["step"], "the one at work");
    staged.ends("step-run", "complete");
    settle(cx);
    assert_eq!(under(cx), ["run"]);
    assert_eq!(label("waiting:run", cx), "Art, running");
}
