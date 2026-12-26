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
    assert_eq!(of_kind("started:", cx), ["review"], "one that works");
    click("started:review", cx);
    assert_eq!(shown(cx).as_deref(), Some("review"));
    assert_eq!(read("started:review", cx).unwrap()["selected"], true);
    // While one of them works, the chat stays in Active.
    point_at("chat:mine", cx);
    assert!(!has("chat:mine/archive", cx));
    // What it asks is its own to say, and Now counts it.
    let question = json!({ "kind": "question", "question": { "id": "q", "revision": 1,
        "status": "pending", "questions": [] } });
    staged.says("review-run", vec![question]);
    settle(cx);
    assert_eq!(
        label("started:review", cx),
        "Review of the diff, waits for you"
    );
    let waits = "Fix the login, waits for Review of the diff";
    assert_eq!(label("chat:mine", cx), waits);
    let now = "Now, 1 needs you, 0 working, 1 waiting, 0 finished";
    assert_eq!(label("now", cx), now);
}

#[gpui_kit::test]
fn what_lies_under_a_chat_folds_away(cx: &mut TestAppContext) {
    let (_, cx) = open(workspace(with_sub_chats(), json!({})), "other", cx);
    ask_menu("chat:mine", cx);
    click("menu/Sub-chats", cx);
    assert_eq!(of_kind("started:", cx), [""; 0]);
    let waits = "Fix the login, waits for Review of the diff";
    assert_eq!(label("chat:mine", cx), format!("{waits}, 1 folded below"));
    // One with nothing under it offers nothing of the kind.
    ask_menu("chat:other", cx);
    assert!(!has("menu/Sub-chats", cx));
    crate::testing::keys("escape", cx);
    // What is opened from elsewhere shows where it lies.
    cx.update(|_, cx| go(Place::Chat("review".into()), cx));
    settle(cx);
    assert_eq!(of_kind("started:", cx), ["review"]);
    assert_eq!(label("chat:mine", cx), waits);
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
    click("list/history", cx);
    assert_eq!(rows(cx), ["mine"]);
    // Deleting the chat takes them too.
    ask_menu("chat:mine", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert_eq!(lines(cx), ["empty"]);
    for gone in ["mine", "review", "icon"] {
        assert!(staged.chat(gone).is_none(), "{gone} is still there");
    }
}

#[gpui_kit::test]
fn one_snoozed_by_itself_leaves_its_chat_for_history(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    chats[1]["messages"][1]["status"] = "complete".into();
    let (staged, cx) = open(workspace(chats, json!({})), "review", cx);
    assert_eq!(of_kind("started:", cx), ["review"]);
    ask_menu("started:review", cx);
    click("menu/Snooze", cx);
    assert_eq!(staged.chat("mine").unwrap()["archived"], json!(null));
    assert_eq!((rows(cx).len(), of_kind("started:", cx).len()), (2, 0));
    click("list/history", cx);
    assert_eq!(lines(cx), ["snoozed", "chat:review"]);
    // Snoozed no more, it lies under its chat again, where it shows once it works.
    ask_menu("chat:review", cx);
    click("menu/Do not snooze", cx);
    assert_eq!(lines(cx), ["empty"]);
}

#[gpui_kit::test]
fn a_search_finds_a_started_chat_by_its_own_name(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    for chat in &mut chats {
        chat["archived"] = true.into();
        chat["messages"][1]["status"] = "complete".into();
    }
    let (staged, cx) = open(workspace(chats, json!({})), "", cx);
    seek("review of", cx);
    // Its chat does not match, so it has a row of its own.
    assert_eq!(rows(cx), ["review"]);
    // Where both do, it lies under its chat, at work or not.
    testing::choose_all(cx);
    cx.simulate_input("i");
    settle(cx);
    assert_eq!(rows(cx), ["mine", "other"]);
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
    ask_menu("started:icon", cx);
    click("menu/Delete", cx);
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
        cx.update(|_, cx| look::set("row.subs", to, cx));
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
    cx.update(|_, cx| look::set("row.subs", "chats", cx));
    settle(cx);
    assert_eq!(of_kind("agent:", cx), [""; 0]);
    cx.update(|_, cx| look::set("row.subs", "all", cx));
    staged.ends("mine-run", "complete");
    settle(cx);
    assert_eq!(of_kind("agent:", cx), [""; 0], "they end with their reply");
}

#[gpui_kit::test]
fn the_chats_of_a_run_lie_under_its_workflow(cx: &mut TestAppContext) {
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
    click("list/flows", cx);
    assert_eq!(
        lines(cx),
        ["workflow:report", "worker:step", "new-workflow"]
    );
    let said = "Nightly report, collect the numbers";
    assert_eq!(label("workflow:report", cx), said);
    click("worker:step", cx);
    assert_eq!(shown(cx).as_deref(), Some("step"));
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
