//! What a sub-agent's conversation is made of, and that it goes on as its chat does.
use super::*;
use crate::model::{Reading, chat::Saved};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const BEGAN: &str = "2026-12-28T12:00:00.000Z";

fn call(id: &str, by: Option<&str>, at: u64) -> Value {
    let mut tool = json!({ "id": id, "category": "tool", "name": "Read", "status": "complete",
        "operation": "read", "path": format!("C:\\{id}.md"), "startMs": at, "revision": 1 });
    if let Some(by) = by {
        tool["parentId"] = by.into();
    }
    json!({ "type": "activity", "text": "Read", "tool": tool })
}

fn holder(agents: Value) -> Value {
    json!({ "type": "activity", "text": "Sub-agents", "tool": { "id": "claude:agents",
        "name": "Sub-agents", "category": "agent", "revision": 1, "status": "running",
        "agents": agents } })
}

fn said(id: &str, text: &str, after: u64) -> Value {
    json!({ "id": id, "text": text, "complete": true, "after": after })
}

fn agent(id: &str, more: Value) -> Value {
    let mut agent = json!({ "id": id, "name": format!("Agent {id}"), "status": "complete",
        "task": format!("The task of {id}."), "startMs": 1_000, "elapsedMs": 60_000 });
    let more = more.as_object().cloned().unwrap_or_default();
    agent.as_object_mut().unwrap().extend(more);
    agent
}

fn reply(id: &str, status: &str, blocks: Vec<Value>, more: Value) -> Value {
    let mut reply = json!({ "id": id, "role": "assistant", "status": status, "createdAt": BEGAN,
        "runId": format!("run-{id}"), "blocks": blocks,
        "settings": { "provider": "claude", "model": "opus", "connectionId": "own" } });
    let more = more.as_object().cloned().unwrap_or_default();
    reply.as_object_mut().unwrap().extend(more);
    reply
}

fn chat(messages: Vec<Value>) -> Chat {
    let saved = json!({ "id": "chat", "title": "Tides", "createdAt": BEGAN, "messages": messages,
        "settings": { "provider": "claude", "model": "opus", "connectionId": "own" } });
    let saved: Saved = serde_json::from_value(saved).unwrap();
    let mut chat = Chat::default();
    chat.take(saved.into(), |_| false);
    chat.reading = Reading::Whole;
    chat
}

/// The conversation of the sub-agent `id` of a chat with these messages.
fn inside<'a>(
    messages: Vec<Value>,
    id: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Chat>, Inside, &'a mut VisualTestContext) {
    let cx = cx.add_empty_window();
    let (of, inside) = cx.update(|_, cx| {
        let of = cx.new(|_| chat(messages));
        let inside = Inside::new(of.clone(), id.to_owned().into(), cx);
        (of, inside)
    });
    (of, inside, cx)
}

/// What a message says and does, a word for each part.
fn parts(message: &Message) -> Vec<String> {
    let part = |block: &Block| match block {
        Block::Markdown { text } => format!("= {text}"),
        Block::Activity(own) => match &own.tool {
            Some(tool) if !tool.agents.is_empty() => {
                let names = tool.agents.iter().map(|agent| agent.name.to_string());
                format!("[{}]", names.collect::<Vec<_>>().join(", "))
            }
            Some(tool) => {
                let by = tool.parent_id.as_ref().map(|by| format!(" of {by}"));
                format!("{}{}", tool.id, by.unwrap_or_default())
            }
            None => own.text.to_string(),
        },
        Block::Reasoning(_) => "thought".into(),
    };
    message.blocks.iter().map(part).collect()
}

fn messages(inside: &Inside, cx: &mut VisualTestContext) -> Vec<Message> {
    cx.update(|_, cx| inside.chat().read(cx).messages.clone())
}

/// Its task begins it, and what it did, said and started stands in the order that came, as its own.
#[gpui_kit::test]
fn a_sub_agents_work_reads_as_a_chat_of_its_own(cx: &mut TestAppContext) {
    let reader = json!({ "model": "claude-haiku-4-5", "reasoning": "high", "startMs": 5_000,
        "messages": [said("m1", "I will read them.", 0), said("m2", "One is left.", 1),
            said("m3", "All is well.", 2)],
        "result": "All is well." });
    let checker = json!({ "parentId": "reader", "startMs": 9_000 });
    let blocks = vec![
        holder(json!([
            agent("reader", reader),
            agent("checker", checker),
            agent("other", json!({}))
        ])),
        call("mine", None, 0),
        call("one", Some("reader"), 6_000),
        call("theirs", Some("other"), 6_500),
        call("deep", Some("checker"), 9_500),
        call("two", Some("reader"), 12_000),
        json!({ "type": "markdown", "text": "Done." }),
    ];
    let edits = json!({ "revision": 3, "edits": [
        { "id": "one", "files": [{ "path": "C:\\\\one.md", "kind": "modified" }] },
        { "id": "mine", "files": [{ "path": "C:\\\\mine.md", "kind": "modified" }] },
    ] });
    let all = vec![reply(
        "r",
        "complete",
        blocks,
        json!({ "fileChanges": edits }),
    )];
    let (_, inside, cx) = inside(all, "reader", cx);
    let [task, own] = &messages(&inside, cx)[..] else {
        panic!("a task and what came of it");
    };
    assert_eq!(
        (task.role, parts(task)),
        (Role::User, vec!["= The task of reader.".into()])
    );
    assert_eq!(
        [task.id.as_ref(), own.id.as_ref()],
        ["r/reader/task", "r/reader"]
    );
    // Those it started stand where the first of them began, with what they did.
    assert_eq!(
        parts(own),
        [
            "I will read them.",
            "one",
            "One is left.",
            "[Agent checker]",
            "deep of checker",
            "two",
            "All is well.",
            "= All is well."
        ]
    );
    // Its times are its own.
    let began: Vec<_> = own.tools().map(|tool| tool.start_ms.unwrap()).collect();
    assert_eq!(began, [1_000, 4_000, 4_500, 7_000]);
    assert_eq!(own.created_at, "2026-12-28T12:00:05.000Z");
    assert_eq!(
        (own.status, own.duration_ms),
        (Status::Complete, Some(60_000.))
    );
    assert_eq!(own.model_name.as_deref(), Some("Haiku 4.5"));
    let settings = own.settings.as_ref().unwrap();
    assert_eq!(settings.connection_id.as_deref(), Some("own"));
    assert_eq!(
        (settings.model.as_ref(), settings.reasoning.as_ref()),
        ("claude-haiku-4-5", "high")
    );
    let edited = own.file_changes.as_ref().unwrap();
    assert_eq!(
        edited.edits.len(),
        1,
        "what others changed is no part of it"
    );
    cx.update(|_, cx| {
        let own = inside.chat().read(cx);
        assert_eq!(
            (own.id.as_ref(), own.title.as_ref()),
            ("chat/reader", "Agent reader")
        );
        assert_eq!(
            (own.owner().as_ref(), own.reading.clone()),
            ("chat", Reading::Whole)
        );
    });
}

/// What it said last is left to its report where that has more, so that nothing stands twice.
#[gpui_kit::test]
fn closing_messages_are_left_to_the_report_that_repeats_them(cx: &mut TestAppContext) {
    let shown = |report: &str, cx: &mut TestAppContext| {
        let reader = json!({ "messages": [said("m1", "Summary", 0), said("m2", "Part one", 1),
            said("m3", "Part two", 1)], "result": report });
        let blocks = vec![
            holder(json!([agent("reader", reader)])),
            call("one", Some("reader"), 2_000),
        ];
        let (_, inside, cx) = inside(
            vec![reply("r", "complete", blocks, json!({}))],
            "reader",
            cx,
        );
        parts(&messages(&inside, cx)[1]).join(" | ")
    };
    let whole = "Part one\n\nPart two";
    assert_eq!(shown(whole, cx), format!("Summary | one | = {whole}"));
    // What came before its last call stays, even where the report quotes it.
    assert_eq!(
        shown("Summary", cx),
        "Summary | one | Part one | Part two | = Summary"
    );
    // One that is all of the report the reply leaves out by itself, which knows by it what becomes of it.
    assert_eq!(
        shown("Part two", cx),
        "Summary | one | Part one | Part two | = Part two"
    );
}

/// What its user wrote to it stands where it read that, and what it has yet to read is no part of it.
#[gpui_kit::test]
fn what_its_user_wrote_stands_where_it_was_read(cx: &mut TestAppContext) {
    let told = json!([
        { "id": "t1", "text": "Only the harbour.", "at": BEGAN, "after": 1, "said": 1,
            "images": [{ "id": "p", "name": "map.png", "mediaType": "image/png", "size": 3 }] },
        { "id": "t2", "text": "And the wind." },
        { "id": "t3", "text": "Be brief.", "after": 1, "said": 2 },
    ]);
    let reader = json!({ "status": "running", "told": told,
        "messages": [said("m1", "I will read them.", 0), said("m2", "Understood.", 1)] });
    let blocks = vec![
        holder(json!([agent("reader", reader)])),
        call("one", Some("reader"), 2_000),
        call("two", Some("reader"), 3_000),
    ];
    let all = vec![reply("r", "running", blocks, json!({}))];
    let (of, inside, cx) = inside(all, "reader", cx);
    let own = &messages(&inside, cx)[1];
    assert_eq!(
        parts(own),
        ["I will read them.", "one", "Understood.", "two"]
    );
    let read: Vec<_> = own.steering.iter().map(|own| own.text.as_ref()).collect();
    assert_eq!(read, ["Only the harbour.", "Be brief."]);
    // Between two calls it is told apart by what it had said until then.
    assert_eq!(own.steering_places[1].after, 3);
    let place = &own.steering_places[0];
    assert_eq!(
        (place.after, place.images.clone()),
        (2, Some(vec!["p".into()]))
    );
    assert_eq!(own.images.len(), 1);
    cx.update(|_, cx| {
        let known = known(of.read(cx), "reader").unwrap();
        let unread = known.unread.iter();
        let unread: Vec<_> = unread.map(|own| own.told.text.as_ref()).collect();
        assert!(known.works);
        assert_eq!(unread, ["And the wind."]);
    });
}

/// It goes on with what its chat hears of it, and nothing else of the chat moves it.
#[gpui_kit::test]
fn it_goes_on_as_its_chat_does(cx: &mut TestAppContext) {
    let with = |messages: Value, calls: &[&str], status: &str, words: &str| {
        let more = json!({ "status": status, "messages": messages,
            "result": (status == "complete").then_some("All is well.") });
        let mut blocks = vec![holder(json!([agent("reader", more)]))];
        let calls = calls.iter().zip(2..);
        blocks.extend(calls.map(|(id, at)| call(id, Some("reader"), at * 1_000)));
        blocks.push(json!({ "type": "markdown", "text": words }));
        reply("r", "running", blocks, json!({}))
    };
    let one = json!([said("m1", "I will read them.", 0)]);
    let first = with(one.clone(), &["one"], "running", "It reads.");
    let (of, mut inside, cx) = inside(vec![first], "reader", cx);
    let mut becomes = |message: Value, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            of.update(cx, |of, _| {
                let mut now: Message = serde_json::from_value(message).unwrap();
                now.changes = of.messages[0].changes + 1;
                of.messages[0] = now;
            });
            inside.follow(cx);
            let own = inside.chat().read(cx).messages[1].clone();
            (own.changes, own.status, parts(&own).len())
        })
    };
    // The words of its chat's own reply are none of its.
    let same = with(one.clone(), &["one"], "running", "It still reads.");
    assert_eq!(becomes(same, cx), (0, Status::Running, 2));
    let two = with(one.clone(), &["one", "two"], "running", "It still reads.");
    assert_eq!(becomes(two, cx), (1, Status::Running, 3));
    let over = with(one, &["one", "two"], "complete", "It still reads.");
    assert_eq!(becomes(over, cx), (2, Status::Complete, 4));
}

/// One that was woken up again has all it was given and did, and one a rewind took is there no more.
#[gpui_kit::test]
fn one_that_was_woken_again_has_all_of_it(cx: &mut TestAppContext) {
    let of_task = |id: &str, task: &str, result: &str| {
        let blocks = vec![holder(json!([agent(
            "reader",
            json!({ "task": task, "result": result })
        )]))];
        reply(id, "complete", blocks, json!({}))
    };
    let between = reply(
        "other",
        "complete",
        vec![holder(json!([agent("else", json!({}))]))],
        json!({}),
    );
    let all = vec![
        of_task("r1", "Read them.", "Read."),
        between,
        of_task("r2", "Once more.", "Read again."),
    ];
    let (of, mut inside, cx) = inside(all, "reader", cx);
    let texts = |inside: &Inside, cx: &mut VisualTestContext| -> Vec<String> {
        messages(inside, cx).iter().flat_map(parts).collect()
    };
    assert_eq!(
        texts(&inside, cx),
        ["= Read them.", "= Read.", "= Once more.", "= Read again."]
    );
    cx.update(|_, cx| {
        let chat = of.read(cx);
        assert_eq!(known(chat, "reader").unwrap().message, "r2");
        let ids: Vec<_> = all_ids(chat);
        assert_eq!(
            ids,
            ["reader", "else"],
            "each once, in the order they were started"
        );
    });
    for (left, had) in [(2, 2), (0, 0)] {
        cx.update(|_, cx| {
            of.update(cx, |of, _| of.messages.truncate(left));
            inside.follow(cx);
        });
        assert_eq!(texts(&inside, cx).len(), had);
    }
}

/// What its user wrote on its page for the agent of its chat to pass on stands there in their own words, of which
/// the record of that agent's message has a summary alone.
#[gpui_kit::test]
fn one_woken_with_its_users_words_has_them(cx: &mut TestAppContext) {
    let about = |id: &str| json!({ "id": id, "name": format!("Agent {id}") });
    let asks = |id: &str, text: &str, of: &str| {
        json!({ "id": id, "role": "user", "status": "complete", "createdAt": BEGAN,
            "blocks": [{ "type": "markdown", "text": text }], "about": about(of) })
    };
    let letter = |id: &str, to: &str, at: u64, status: &str| {
        json!({ "type": "activity", "text": "", "tool": { "id": id, "category": "tool", "revision": 1,
            "name": "Message agent", "operation": "sendMessage", "status": status, "startMs": at,
            "facts": [{ "label": "Sub-agent", "value": to }] } })
    };
    // One that says whom it went to is no other's of the same name.
    let namesake = {
        let mut own = letter("namesake", "Agent reader", 500, "complete");
        own["tool"]["toAgent"] = "a9".into();
        own
    };
    let woken = |id: &str, summary: &str, letters: Vec<Value>, more: Value| {
        let calls = [
            call("one", Some("reader"), 2_000),
            call("two", Some("reader"), 9_000),
        ];
        // What reached it by itself stands among what was passed on.
        let told = json!([{ "id": "t", "text": "To it itself.", "after": 2, "said": 0 }]);
        let told = if id == "c" { told } else { json!([]) };
        let known = json!({ "task": summary, "agentId": "a1", "told": told });
        let record = vec![holder(json!([agent("reader", known)]))];
        reply(
            id,
            "complete",
            [letters, record, calls.to_vec()].concat(),
            more,
        )
    };
    let steer = |id: &str, sequence: u64, text: &str| json!({ "id": id, "runId": "run-c", "sequence": sequence, "text": text });
    let place =
        |id: &str, after: u64, of: &str| json!({ "id": id, "after": after, "about": about(of) });
    // Those the reply was told ahead of the message that woke it, in the order they were sent and not in that of
    // their names; one for another; one that came as it worked; and one its agent never passed on.
    let steered = json!({
        "steering": [steer("s9", 1, "And the west coast."), steer("s2", 2, "For another."),
            steer("s1", 3, "In that order."), steer("s3", 4, "And quickly."), steer("s4", 5, "Never told.")],
        "steeringPlaces": [place("s1", 0, "reader"), place("s2", 0, "writer"), place("s3", 2, "reader"),
            place("s4", 7, "reader"), place("s9", 0, "reader")],
    });
    let to_it = |at: u64| letter(&format!("l{at}"), "a1", at, "complete");
    // One that works already as its chat writes to it was woken by another sub-agent.
    let woken_by_another = {
        let known = json!({ "task": "Asked by another", "agentId": "a1" });
        let blocks = vec![
            holder(json!([agent("reader", known)])),
            call("three", Some("reader"), 2_000),
            to_it(3_000),
            call("four", Some("reader"), 9_000),
        ];
        let told = json!({ "steering": [steer("s5", 1, "While you are at it.")],
            "steeringPlaces": [place("s5", 2, "reader")] });
        reply("g", "complete", blocks, told)
    };
    let mut pictured = asks("f-asked", "", "reader");
    pictured["images"] =
        json!([{ "id": "p", "name": "map.png", "mediaType": "image/png", "size": 3 }]);
    let c = vec![
        namesake,
        to_it(1_000),
        letter("else", "writer", 1_500, "complete"),
        letter("lost", "a1", 1_600, "error"),
        to_it(5_000),
    ];
    let all = vec![
        asks("a-asked", "Never its words", "reader"),
        woken("a", "Its first task", vec![], json!({})),
        asks("b-asked", "Look at the east coast.", "reader"),
        woken("b", "Forward the question", vec![to_it(1_000)], json!({})),
        asks("c-asked", "Not about it.", "writer"),
        woken("c", "Forward the west", c, steered),
        woken("d", "A thought of its chat", vec![to_it(1_000)], json!({})),
        asks("e-asked", "Look once more.", "reader"),
        woken(
            "e",
            "By another name",
            vec![letter("n", "tides", 1_000, "complete")],
            json!({}),
        ),
        // A picture stays with the agent of the chat, which says what it is to do with it.
        pictured,
        woken("f", "A map to look at", vec![to_it(1_000)], json!({})),
        woken_by_another,
    ];
    let (_, inside, cx) = inside(all, "reader", cx);
    let own = messages(&inside, cx);
    let tasks = own.iter().filter(|own| own.role == Role::User);
    let expected = [
        "Its first task",
        "Look at the east coast.",
        "And the west coast.\n\nIn that order.",
        "A thought of its chat",
        // Nothing says that its agent passed anything on to this one.
        "By another name",
        "A map to look at",
        "Asked by another",
    ];
    assert_eq!(tasks.map(|own| own.text()).collect::<Vec<_>>(), expected);
    // What was passed on as it worked stands where that was, and nothing else is among its work.
    let heard = |own: &Message| -> Vec<(String, u64)> {
        let places = own.steering_places.iter().map(|place| place.after);
        let texts = own.steering.iter().map(|own| own.text.to_string());
        texts.zip(places).collect()
    };
    let worked: Vec<_> = own
        .iter()
        .filter(|own| own.role == Role::Assistant)
        .collect();
    let all: Vec<_> = worked.iter().map(|own| heard(own)).collect();
    let c = vec![
        ("And quickly.".to_owned(), 1),
        ("To it itself.".to_owned(), 2),
    ];
    let g = vec![("While you are at it.".to_owned(), 1)];
    assert_eq!(all, [vec![], vec![], c, vec![], vec![], vec![], g]);
}

/// Words wait with its chat until the agent there wrote to that very one, and that arrived.
#[gpui_kit::test]
fn what_waits_with_its_chat_waits_for_a_message_to_it(cx: &mut TestAppContext) {
    let sent = |to: Option<&str>, status: &str| {
        let facts = to.map(|to| json!([{ "label": "Recipient", "value": to }]));
        json!({ "type": "activity", "text": "", "tool": { "id": "sent", "category": "tool", "revision": 1,
            "name": "Message", "operation": "sendMessage", "status": status,
            "facts": facts.unwrap_or(json!([])) } })
    };
    let asks = |text: &str, images: Value| {
        json!({ "id": "asked", "role": "user", "status": "complete", "createdAt": BEGAN,
            "blocks": [{ "type": "markdown", "text": text }], "images": images,
            "about": { "id": "reader", "name": "Agent reader" } })
    };
    let waits_for = |asked: Value, letter: Value| {
        let named = json!({ "agentId": "a1" });
        let before = reply(
            "r1",
            "complete",
            vec![holder(json!([agent("reader", named)]))],
            json!({}),
        );
        let all = vec![
            before,
            asked,
            reply("r2", "running", vec![letter], json!({})),
        ];
        let known = known(&chat(all), "reader").unwrap();
        known
            .passing
            .iter()
            .map(|(_, text)| text.to_string())
            .collect::<Vec<_>>()
    };
    let waits = |letter: Value| waits_for(asks("Look at the ebb.", json!([])), letter);
    let _ = cx;
    // One to another chat, which names no sub-agent, one to another sub-agent, and two that did not arrive.
    for (to, status) in [
        (None, "complete"),
        (Some("a2"), "complete"),
        (Some("a1"), "running"),
        (Some("a1"), "error"),
    ] {
        assert_eq!(
            waits(sent(to, status)),
            ["Look at the ebb."],
            "{to:?} {status}"
        );
    }
    for to in ["a1", "Agent reader", "reader"] {
        assert!(waits(sent(Some(to), "complete")).is_empty(), "{to}");
    }
    let mut namesake = sent(Some("Agent reader"), "complete");
    namesake["tool"]["toAgent"] = "a9".into();
    assert_eq!(waits(namesake.clone()), ["Look at the ebb."]);
    namesake["tool"]["toAgent"] = "a1".into();
    assert!(waits(namesake).is_empty());
    // A picture alone waits as words do.
    let picture = json!([{ "id": "p", "name": "map.png", "mediaType": "image/png", "size": 3 }]);
    let waiting = waits_for(asks("", picture), sent(None, "complete"));
    assert_eq!(waiting, ["1 image"]);
}

/// What it ended without reading stays with it as it is woken again, and says where it is.
#[gpui_kit::test]
fn what_it_never_read_is_known_for_good(cx: &mut TestAppContext) {
    let told = |id: &str, text: &str| json!([{ "id": id, "text": text }]);
    let of = |id: &str, status: &str, own: &str, more: Value| {
        let mut known = json!({ "status": own });
        known
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        reply(
            id,
            status,
            vec![holder(json!([agent("reader", known)]))],
            json!({}),
        )
    };
    let all = vec![
        of(
            "r1",
            "cancelled",
            "cancelled",
            json!({ "told": told("t1", "Too late.") }),
        ),
        of(
            "r2",
            "running",
            "running",
            json!({ "told": told("t2", "In time.") }),
        ),
    ];
    let mut chat = chat(all);
    let mut records = Records::default();
    let unread = |known: Known| {
        let own = known.unread.into_iter();
        own.map(|own| {
            (
                own.told.text.to_string(),
                own.waits,
                own.run.unwrap().to_string(),
            )
        })
        .collect::<Vec<_>>()
    };
    let late = ("Too late.".to_owned(), false, "run-r1".to_owned());
    let both = [
        late.clone(),
        ("In time.".to_owned(), true, "run-r2".to_owned()),
    ];
    assert_eq!(unread(records.known(&chat, "reader").unwrap()), both);
    // Looked at again it tells what changed, and what is gone.
    chat.messages[0].changes += 1;
    chat.messages[0].blocks = vec![];
    assert_eq!(unread(records.known(&chat, "reader").unwrap()), both[1..]);
    chat.messages.remove(1);
    assert!(records.known(&chat, "reader").is_none());
    let _ = cx;
}

/// Whom one that another sub-agent started works for shows though nobody recorded what it was to do.
#[gpui_kit::test]
fn one_without_a_task_says_who_started_it(cx: &mut TestAppContext) {
    let crew = json!([
        agent("reader", json!({})),
        agent("deep", json!({ "parentId": "reader", "task": null }))
    ]);
    let all = vec![reply("r", "complete", vec![holder(crew)], json!({}))];
    let (_, inside, cx) = inside(all, "deep", cx);
    let own = messages(&inside, cx);
    assert_eq!(own.len(), 2);
    assert_eq!(
        (own[0].senders[0].name.as_ref(), own[0].text()),
        ("Agent reader", String::new())
    );
}

/// Codex names the model of one as it starts it, and not as it is woken again.
#[gpui_kit::test]
fn one_woken_again_runs_on_what_it_did(cx: &mut TestAppContext) {
    let of = |id: &str, more: Value| {
        reply(
            id,
            "complete",
            vec![holder(json!([agent("reader", more)]))],
            json!({}),
        )
    };
    let all = vec![
        of(
            "a",
            json!({ "model": "claude-haiku-5-5", "reasoning": "high" }),
        ),
        of("b", json!({})),
        of(
            "c",
            json!({ "model": "claude-opus-5-6", "reasoning": "max" }),
        ),
        of("d", json!({ "reasoning": "low" })),
    ];
    let (chat, inside, cx) = inside(all, "reader", cx);
    let own = messages(&inside, cx).into_iter();
    let ran = own.filter(|own| own.role == Role::Assistant).map(|own| {
        let settings = own.settings.unwrap();
        format!("{} {}", own.model_name.unwrap(), settings.reasoning)
    });
    let expected = [
        "Haiku 5.5 high",
        "Haiku 5.5 high",
        "Opus 5.6 max",
        "Opus 5.6 low",
    ];
    assert_eq!(ran.collect::<Vec<_>>(), expected);
    chat.read_with(cx, |chat, _| {
        for own in [known(chat, "reader").unwrap(), all_of(chat).remove(0)] {
            assert_eq!(own.message, "d");
            assert_eq!(own.model.as_deref(), Some("Opus 5.6"));
            assert_eq!(own.level.as_deref(), Some("low"));
        }
    });
}

fn all_of(chat: &Chat) -> Vec<Known> {
    all(chat)
}

/// Claude Code tells of one that was stopped by its name, which is no report.
#[gpui_kit::test]
fn one_that_was_stopped_reports_nothing(cx: &mut TestAppContext) {
    let stopped = |result: &str| {
        let own = agent("reader", json!({ "status": "cancelled", "result": result }));
        reply(result, "complete", vec![holder(json!([own]))], json!({}))
    };
    let all = vec![stopped("Agent reader"), stopped("Two coasts are done.")];
    let (_, inside, cx) = inside(all, "reader", cx);
    let own = messages(&inside, cx).into_iter();
    let texts = own
        .filter(|own| own.role == Role::Assistant)
        .map(|own| own.text());
    assert_eq!(texts.collect::<Vec<_>>(), ["", "Two coasts are done."]);
    // How each ended is told with it.
    let ended = cx.update(|_, cx| {
        inside
            .chat()
            .read(cx)
            .ended
            .values()
            .copied()
            .collect::<Vec<_>>()
    });
    assert_eq!(ended, ["Stopped", "Stopped"]);
}

/// One the reply before left at work goes on for the one that took it over, and no longer than that.
#[gpui_kit::test]
fn one_that_was_taken_over_works_as_long_as_that_runs(cx: &mut TestAppContext) {
    let own = vec![holder(json!([agent(
        "reader",
        json!({ "status": "running" })
    )]))];
    let after = |status: &str| reply("later", status, Vec::new(), json!({ "tookOver": "r" }));
    let mut chat = chat(vec![
        reply("r", "complete", own, json!({})),
        after("running"),
    ]);
    let mut records = Records::default();
    assert!(records.known(&chat, "reader").unwrap().works);
    let mut over: Message = serde_json::from_value(after("complete")).unwrap();
    over.changes = chat.messages[1].changes + 1;
    chat.messages[1] = over;
    assert!(!records.known(&chat, "reader").unwrap().works);
    let _ = cx;
}

fn all_ids(chat: &Chat) -> Vec<String> {
    all(chat).iter().map(|own| own.id.to_string()).collect()
}

/// One that failed says why, as a reply does, and one its chat still waits for goes on.
#[gpui_kit::test]
fn it_stands_as_its_own_record_has_it(cx: &mut TestAppContext) {
    let own = |status: &str, more: Value, of: &str, cx: &mut TestAppContext| {
        let mut record = json!({ "status": status, "result": "It broke." });
        let more = more.as_object().cloned().unwrap_or_default();
        record.as_object_mut().unwrap().extend(more);
        let blocks = vec![holder(json!([agent("reader", record)]))];
        let after = reply("later", "running", Vec::new(), json!({ "tookOver": "r" }));
        let all = vec![reply("r", of, blocks, json!({})), after];
        let (_, inside, cx) = inside(all, "reader", cx);
        let own = messages(&inside, cx).remove(1);
        (
            own.status,
            own.error.map(|error| error.to_string()),
            own.duration_ms.is_some(),
        )
    };
    let none = json!({});
    let broke = Some("It broke.".into());
    assert_eq!(
        own("error", none.clone(), "complete", cx),
        (Status::Error, broke, true)
    );
    assert_eq!(
        own("cancelled", none.clone(), "running", cx),
        (Status::Cancelled, None, true)
    );
    // Left running by a reply that a later one took over, it goes on for that.
    assert_eq!(
        own("running", none, "complete", cx),
        (Status::Running, None, false)
    );
}

/// The row of its chat lists those at work, and the one that shows on its page where it was started.
#[test]
fn a_row_lists_those_at_work_and_the_one_that_shows() {
    let of =
        |id: &str, status: &str, at: u64| agent(id, json!({ "status": status, "startMs": at }));
    let agents = json!([
        of("first", "running", 1_000),
        of("over", "complete", 2_000),
        of("last", "running", 3_000),
    ]);
    let chat = chat(vec![reply("r", "running", vec![holder(agents)], json!({}))]);
    let row = chat.row();
    let shown = |open: Option<&str>| -> Vec<String> {
        let open = open.and_then(|id| known(&chat, id));
        let own = listed(&row, open.as_ref()).into_iter();
        own.map(|(agent, works)| format!("{}{}", agent.id, if works { "" } else { ", over" }))
            .collect()
    };
    assert_eq!(shown(None), ["first", "last"]);
    assert_eq!(shown(Some("over")), ["first", "over, over", "last"]);
    assert_eq!(shown(Some("last")), ["first", "last"]);
    assert_eq!(shown(Some("gone")), ["first", "last"]);
}

/// All that the sub-agents of the user's own chats did, said and came to is in their conversations, each thing
/// once, and how long it takes to make one. `REAL_CHATS` names the app's data, or a copy, of which this only reads.
#[test]
#[ignore = "reads the user's chats, which REAL_CHATS names"]
fn what_real_sub_agents_did_is_all_there() {
    use crate::model::read;
    use std::{fs, path::PathBuf, time::Instant};
    let folder = std::env::var("REAL_CHATS").expect("REAL_CHATS names the app's data");
    let files = fs::read_dir(PathBuf::from(folder).join("chats")).unwrap();
    let (mut records, mut calls, mut slowest) = (0, 0, (0., String::new(), 0));
    let mut wrong: Vec<String> = Vec::new();
    for file in files {
        let path = file.unwrap().path();
        let text = fs::read_to_string(&path).unwrap_or_default();
        let Some(saved) = read::json::<Saved>(&text) else {
            continue;
        };
        let mut chat = Chat::default();
        chat.take(saved.into(), |_| false);
        for message in chat.messages.iter().filter(|own| own.is_reply()) {
            for holder in message.tools().filter(|tool| !tool.agents.is_empty()) {
                for agent in &holder.agents {
                    records += 1;
                    let named = format!("{} {} {}", chat.id, message.id, agent.id);
                    let found = Found { holder, agent };
                    let began = Instant::now();
                    let carried = is_carried(&chat.messages, &message.id);
                    let beside = Beside {
                        carried,
                        ..Beside::default()
                    };
                    let Made { task, reply, .. } = conversation(message, found, beside);
                    let took = began.elapsed().as_secs_f64() * 1000.;
                    let own = message.tools();
                    let mut own: Vec<&str> = own
                        .filter(|tool| tool.parent_id.as_ref() == Some(&agent.id))
                        .map(|tool| tool.id.as_ref())
                        .collect();
                    calls += own.len();
                    if took > slowest.0 {
                        slowest = (took, named.clone(), own.len());
                    }
                    let shown = reply.tools().filter(|tool| tool.parent_id.is_none());
                    let shown = shown.filter(|tool| tool.agents.is_empty());
                    let mut shown: Vec<&str> = shown.map(|tool| tool.id.as_ref()).collect();
                    own.sort_unstable();
                    shown.sort_unstable();
                    if own != shown {
                        wrong.push(format!(
                            "{named}: {} calls, {} shown",
                            own.len(),
                            shown.len()
                        ));
                    }
                    let mut texts: Vec<String> = Vec::new();
                    for block in &reply.blocks {
                        texts.push(match block {
                            Block::Activity(own) => own.text.trim().to_owned(),
                            Block::Markdown { text } => text.trim().to_owned(),
                            _ => continue,
                        });
                    }
                    texts.extend(reply.error.iter().map(|error| error.trim().to_owned()));
                    let says = |text: &str| texts.iter().any(|own| own.contains(text.trim()));
                    for said in agent.messages.iter().flatten() {
                        if !says(&said.text) {
                            wrong.push(format!("{named}: a message is gone"));
                        }
                    }
                    let runs = reply.status == Status::Running;
                    let result = subagents::result(agent).filter(|_| !runs);
                    if result.is_some_and(|result| !says(&result)) {
                        wrong.push(format!("{named}: its report is gone"));
                    }
                    let tasked = agent
                        .task
                        .as_ref()
                        .is_some_and(|task| !task.trim().is_empty());
                    if tasked != task.is_some() {
                        wrong.push(format!("{named}: its task is gone"));
                    }
                }
            }
        }
        for known in all(&chat) {
            let id = known.id.clone();
            assert_eq!(
                super::known(&chat, &id).map(|own| own.message),
                Some(known.message)
            );
        }
    }
    println!("{records} records of sub-agents with {calls} calls, the slowest {slowest:?}");
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
