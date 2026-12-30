//! What works for a chat, under its row: the chats its agent started, its sub-agents, and the chats
//! of the runs it started.
use super::*;
use crate::{kit::css, testing::click};
use std::time::Duration;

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

/// A line is drawn again as its time goes on, and by itself as the pointer comes onto it: its light stays
/// in step and in line with those of the others.
#[gpui_kit::test]
fn the_lights_of_a_chat_and_of_those_under_it_go_together(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    chats[0] = running("mine", HOST, "14:40", json!({}));
    chats[3] = running("other", "Something else", "14:55", json!({}));
    let (_, cx) = open_unread(workspace(chats, json!({})), "", cx);
    let [under, away] = ["started:review", "now"].map(|name| place(name, cx).unwrap().center());
    let marks = |cx: &mut VisualTestContext| cx.update(|window, cx| window.moving_marks(cx));
    let mut before = marks(cx)[0].1;
    for step in 1..=52 {
        crate::ui::drawn();
        cx.executor().advance_clock(Duration::from_millis(100));
        match step % 10 {
            0 => cx.update(|_, cx| {
                let (clock, passed) = (cx.model().clock.clone(), step * 100);
                let now = format::parse(NOW).unwrap() + passed;
                clock.update(cx, |clock, cx| clock.put(now, cx));
            }),
            4 => cx.simulate_mouse_move(under, None, Modifiers::default()),
            7 => cx.simulate_mouse_move(away, None, Modifiers::default()),
            _ => {}
        }
        cx.run_until_parked();
        let drawn = crate::ui::drawn().remove("sidebar/line").unwrap_or(0);
        match step % 10 {
            0 => assert!(drawn >= 3, "the time of each goes on"),
            4 | 7 => assert_eq!(drawn, 1, "the one under the pointer alone"),
            _ => assert_eq!(drawn, 0, "the window moves them by itself"),
        }
        let shown: Vec<f32> = marks(cx).iter().map(|(_, shows)| *shows).collect();
        assert_eq!(shown.len(), 3, "a chat, the one under it, and another");
        assert!(
            shown.iter().all(|shows| (shows - shown[0]).abs() < 1e-3),
            "{shown:?}"
        );
        assert!(
            (shown[0] - before).abs() < 0.1,
            "{before} and then {shown:?}"
        );
        before = shown[0];
    }
    // Whatever their size, they stand in one column, and so do the times beside them.
    let middles: Vec<_> = marks(cx).iter().map(|(at, _)| at.center().x).collect();
    assert_eq!(middles, [middles[0]; 3]);
    let texts = cx.update(|window, _| window.drawn_texts());
    let is_time = |text: &str| text.ends_with("m 05s");
    let times = texts.iter().filter(|(text, _)| is_time(text));
    let ends: Vec<_> = times.map(|(_, at)| at.right()).collect();
    assert_eq!(ends, [ends[0]; 3], "{texts:?}");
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

/// What one of them asks is out of sight once they are folded away: the row they lie under says so.
#[gpui_kit::test]
fn a_question_folded_away_shows_on_the_row_above(cx: &mut TestAppContext) {
    let (staged, cx) = open(workspace(with_sub_chats(), json!({})), "other", cx);
    let question = json!({ "kind": "question", "question": { "id": "q", "revision": 1,
        "status": "pending", "questions": [] } });
    staged.says("review-run", vec![question]);
    settle(cx);
    let light = |cx: &mut VisualTestContext| {
        let light = shines("chat:mine", cx).0;
        light.map(|light| css(Hsla { a: 1., ..light }))
    };
    // Its tag and its mark, in the row of whoever asks.
    let marks = |name: &str, cx: &mut VisualTestContext| {
        let texts = shines(name, cx).1.into_iter();
        texts.filter(|text| text == "?").count()
    };
    // On a print with the sign of a sub-chat the mark has the corner above, and elsewhere the one below.
    let mark_at = |name: &str, cx: &mut VisualTestContext| {
        let row = place(name, cx).unwrap();
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let marks = texts.filter(|(text, at)| text == "?" && row.contains(&at.center()));
        let first = marks
            .map(|(_, at)| at.center())
            .reduce(|one, other| if one.x < other.x { one } else { other });
        (first.unwrap().y - row.center().y).as_f32()
    };
    assert!(mark_at("started:review", cx) < -3.);
    // Whole within its row, also where rows are low.
    for density in ["compact", "normal", "roomy"] {
        cx.update(|_, cx| look::set("density", density, cx));
        settle(cx);
        let row = place("started:review", cx).unwrap();
        let marks = cx.update(|window, _| {
            let scale = window.scale_factor();
            let quads = window.rendered_scene().quads.iter();
            let quads = quads.map(|own| own.bounds.map(|side| px(side.as_f32() / scale)));
            let round = quads.filter(|at| at.size == size(px(12.), px(12.)));
            let own: Vec<_> = round.filter(|at| row.contains(&at.center())).collect();
            own
        });
        assert!(!marks.is_empty(), "{density}");
        for own in marks {
            let whole = own.top() >= row.top() && own.bottom() <= row.bottom();
            assert!(whole, "{own:?} in {row:?}, {density}");
        }
    }
    cx.update(|_, cx| look::set("density", "normal", cx));
    settle(cx);
    assert_eq!(light(cx), None, "its own row says it");
    assert_eq!(
        (marks("chat:mine", cx), marks("started:review", cx)),
        (0, 2)
    );
    ask_menu("chat:mine", cx);
    click("menu/Sub-chats", cx);
    settle(cx);
    settle(cx);
    assert_eq!(light(cx), Some(hue(Hue::Amber)));
    assert_eq!(marks("chat:mine", cx), 2);
    assert!(mark_at("chat:mine", cx) > 3.);
    let says = "Fix the login, waits for Review of the diff, 1 folded below, \
        Review of the diff waits for you";
    assert_eq!(label("chat:mine", cx), says);
    // No message that waits for its agent takes the place of that.
    let sent = format::parse(NOW).unwrap();
    let message = json!({ "id": 1, "from": "other", "to": "mine", "sentAt": sent });
    tell("studio-pc", json!({ "messages": [message] }), cx);
    for _ in 0..40 {
        cx.executor().advance_clock(Duration::from_millis(100));
        settle(cx);
    }
    let has_mail = label("chat:mine", cx);
    assert!(
        has_mail.contains("Message from Something else"),
        "{has_mail}"
    );
    assert_eq!(marks("chat:mine", cx), 2);
}

/// So does one there that a stop cut off, but not the chat that started it: that one alone can go on by itself.
#[gpui_kit::test]
fn a_chat_cut_off_and_folded_away_shows_on_the_row_above(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    let cut = json!({ "at": "2026-12-22T14:48:00.000Z", "by": "app" });
    let ended = json!({ "status": "cancelled", "durationMs": 5, "cutOff": cut });
    with(&mut chats[1]["messages"][1], ended);
    let (_, cx) = open(workspace(chats, json!({})), "other", cx);
    assert_eq!(of_kind("started:", cx), ["review"]);
    assert_eq!(label("started:review", cx), "Review of the diff, cut off");
    assert!(has("started:review/go-on", cx) && !has("started:review/archive", cx));
    assert_eq!(label("chat:mine", cx), "Fix the login");
    ask_menu("chat:mine", cx);
    click("menu/Sub-chats", cx);
    let says = "Fix the login, 1 folded below, Review of the diff waits for you";
    assert_eq!(label("chat:mine", cx), says);
    // Since when is nothing of the chat above, and nor has that anything of its own to say meanwhile: its row is as
    // high as it is drawn.
    let told = read("chat:mine", cx).unwrap()["description"].clone();
    assert_eq!(told, "Opus \u{b7} Personal");
    let rows = |cx: &mut VisualTestContext| {
        ["chat:mine", "chat:other"].map(|name| {
            let at = place(name, cx).unwrap();
            (at.top().as_f32(), at.size.height.as_f32())
        })
    };
    let [(from, high), (next, _)] = rows(cx);
    cx.update(|_, cx| look::set("row.way.mark", json!(["says"]), cx));
    settle(cx);
    let [(from_now, high_now), (next_now, _)] = rows(cx);
    assert_eq!((next_now - from_now, high_now), (next - from, high));
}

/// While its row tells of that one, nothing of its own stands beside: neither for how long it works itself, nor what it
/// does, nor where it is.
#[gpui_kit::test]
fn a_row_that_tells_of_one_below_says_nothing_of_its_own(cx: &mut TestAppContext) {
    let mut chats = with_sub_chats();
    let cut = json!({ "at": "2026-12-22T14:48:00.000Z", "by": "app" });
    let ended = json!({ "status": "cancelled", "durationMs": 5, "cutOff": cut });
    with(&mut chats[1]["messages"][1], ended);
    chats[0] = running("mine", HOST, "14:30", json!({}));
    chats.push(chat("still", "Still", "12:00", json!({})));
    let (_, cx) = open(workspace(chats, json!({})), "other", cx);
    let texts = |cx: &mut VisualTestContext| {
        let row = place("chat:mine", cx).unwrap();
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let texts = texts.filter(|(_, at)| row.contains(&at.center()));
        texts.map(|(text, _)| text).collect::<Vec<_>>()
    };
    let works = |all: &[String]| all.iter().any(|text| text.contains("30m"));
    assert!(works(&texts(cx)), "{:?}", texts(cx));
    assert!(has("light/mine", cx));
    ask_menu("chat:mine", cx);
    click("menu/Sub-chats", cx);
    assert!(
        !has("light/mine", cx),
        "that of what works is not beside it"
    );
    let own = texts(cx);
    assert!(!works(&own) && own.contains(&"+1".to_owned()), "{own:?}");
    let highs = |cx: &mut VisualTestContext| {
        ["chat:mine", "chat:still"].map(|name| place(name, cx).unwrap().size.height)
    };
    for lines in [1, 2] {
        cx.update(|_, cx| look::set("row.lines", lines, cx));
        settle(cx);
        let own = texts(cx);
        // As much of it as its row has room for.
        let waits = own
            .iter()
            .any(|text| text.starts_with("Review of the diff wait"));
        assert_eq!(waits, lines == 2, "{own:?}");
        assert!(!works(&own) && !own.iter().any(|text| text == "Thinking"));
        let [mine, still] = highs(cx);
        assert_eq!(mine, still, "with {lines}");
    }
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
fn one_is_deleted_by_itself(cx: &mut TestAppContext) {
    let (staged, cx) = open(workspace(with_sub_chats(), json!({})), "icon", cx);
    // The one at work, and the one on screen.
    assert_eq!(of_kind("started:", cx), ["review", "icon"]);
    let ends = staged.clone();
    staged.answers("cancel_run", move |_| {
        ends.ends("review-run", "cancelled");
        Ok(Value::Null)
    });
    ask_menu("started:review", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert_eq!(of_kind("started:", cx), ["icon"]);
    assert_eq!(shown(cx).as_deref(), Some("icon"));
    assert!(staged.chat("review").is_none());
    for stays in ["mine", "icon"] {
        assert!(staged.chat(stays).is_some(), "{stays} is gone too");
    }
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
