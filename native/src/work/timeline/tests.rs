use super::{
    said::{LIMIT, LIMIT_NOTE},
    *,
};
use serde_json::{Value, json};

fn comment(id: &str, text: &str) -> Value {
    json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } })
}

fn note(text: &str) -> Value {
    json!({ "type": "activity", "text": text })
}

fn thought(id: &str, text: &str) -> Value {
    json!({ "type": "reasoning", "id": id, "revision": 1, "text": text })
}

fn called(id: &str, more: Value) -> Value {
    let mut tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Read",
        "status": "complete" });
    let more = more.as_object().unwrap().clone();
    tool.as_object_mut().unwrap().extend(more);
    json!({ "type": "activity", "text": "Read", "tool": tool })
}

fn call(id: &str) -> Value {
    called(id, json!({}))
}

fn message(blocks: Value, more: Value) -> Message {
    let mut message = json!({ "id": "reply", "role": "assistant", "status": "complete",
        "runId": "run", "createdAt": "", "blocks": blocks });
    let more = more.as_object().unwrap().clone();
    message.as_object_mut().unwrap().extend(more);
    serde_json::from_value(message).unwrap()
}

fn name(message: &Message, entry: &Entry) -> String {
    let id = |at: &usize| match &message.blocks[*at] {
        Block::Activity(activity) => match &activity.tool {
            Some(tool) if tool.id != LIMIT => tool.id.to_string(),
            _ => super::note(&message.blocks[*at]).to_string(),
        },
        Block::Reasoning(reasoning) => format!("reasoning {}", reasoning.id),
        Block::Markdown { .. } => unreachable!("an answer is no work"),
    };
    match entry {
        Entry::Calls(calls) => calls.all.iter().map(id).collect::<Vec<_>>().join(","),
        Entry::Compaction(at) => format!("compaction {}", message.compactions[*at].id),
        Entry::Comment(at) | Entry::Note(at) | Entry::Reasoning(at) => id(at),
        Entry::Said(_) => unreachable!("only a sub-agent's conversation has one"),
        Entry::Shown(stand) => format!("shown {stand}"),
    }
}

/// Each part as what began it, then its groups.
fn parts(message: &Message, timeline: &Timeline) -> Vec<Vec<String>> {
    let parts = timeline.parts.iter().map(|part| {
        let began = part.steer.map(|at| message.steering[at].text.to_string());
        let groups = part.groups.iter().map(|group| name(message, &group.entry));
        std::iter::once(began.unwrap_or("start".into()))
            .chain(groups)
            .collect()
    });
    parts.collect()
}

fn told(message: &Message) -> Vec<Vec<String>> {
    parts(message, &Timeline::of(message))
}

/// The groups of a reply nobody steered.
fn groups(message: &Message) -> Vec<String> {
    let mut parts = told(message);
    assert_eq!(parts.len(), 1);
    parts.remove(0).split_off(1)
}

fn part(began: &str, entries: &[&str]) -> Vec<String> {
    let part = std::iter::once(began).chain(entries.iter().copied());
    part.map(str::to_owned).collect()
}

/// Steers by where they arrived, or none where that was not recorded.
fn steered(places: &[Option<u64>]) -> Value {
    let numbered = || places.iter().enumerate();
    let steers: Vec<Value> = numbered()
        .map(|(at, _)| {
            json!({ "id": format!("s{at}"), "text": format!("Steer {}", at + 1),
                "runId": "run", "sequence": at + 1 })
        })
        .collect();
    let places: Vec<Value> = numbered()
        .filter_map(|(at, place)| Some(json!({ "id": format!("s{at}"), "after": (*place)? })))
        .collect();
    json!({ "steering": steers, "steeringPlaces": places })
}

#[test]
fn comments_part_the_calls_and_a_group_keeps_its_name_as_calls_join_it() {
    let now = "Now I will check the changes.";
    let done = json!({ "type": "markdown", "text": "Done." });
    let one = json!([call("read1"), comment("c", now), call("run1"), done]);
    let one = message(one, json!({}));
    let more = json!([
        call("read1"),
        call("read2"),
        comment("c", now),
        call("run1"),
        done
    ]);
    let more = message(more, json!({}));
    let names = |message| -> Vec<SharedString> {
        let timeline = Timeline::of(message);
        let groups = timeline.parts[0].groups.iter();
        groups.map(|group| group.key.clone()).collect()
    };
    assert_eq!(names(&one), names(&more));
    assert_eq!(groups(&more), ["read1,read2", now, "run1"]);
    let odd = message(
        json!([note("A legacy note"), comment("0", now), done]),
        json!({}),
    );
    let names = names(&odd);
    assert_ne!(names[0], names[1]);
}

#[test]
fn reasoning_stands_between_what_came_around_it() {
    let blocks = json!([
        note("Starting the provider CLI"),
        comment("p1", "I will check the folder."),
        call("read1"),
        thought("msg1:1", "Leave the folder untouched."),
        // An older Claude reply saved the snapshot of the same block again.
        thought("msg1:0", "Leave the folder untouched."),
        call("run1"),
        call("run2"),
        thought("msg2:1", "Leave the folder untouched."),
        thought("rs_codex", "**Checking tests**"),
        comment("p2", "Done."),
        { "type": "markdown", "text": "Done." },
    ]);
    assert_eq!(
        groups(&message(blocks, json!({}))),
        [
            "I will check the folder.",
            "read1",
            "reasoning msg1:1",
            "run1,run2",
            "reasoning msg2:1",
            "reasoning rs_codex",
        ]
    );
}

#[test]
fn a_compaction_stands_where_it_began() {
    let of = |places: &[(&str, Option<u64>)]| {
        let markers: Vec<Value> = places
            .iter()
            .map(|(id, after)| {
                json!({ "id": id, "revision": 2, "status": "complete", "trigger": "auto",
                    "after": after })
            })
            .collect();
        let blocks = json!([
            // Out of sight, and counted all the same.
            note("Starting the provider CLI"),
            call("read1"),
            call("read2"),
            { "type": "markdown", "text": "Done." },
            thought("r1", "Think."),
            call("read3"),
        ]);
        groups(&message(blocks, json!({ "compactions": markers })))
    };
    // Between two calls it parts their group, as a comment does.
    assert_eq!(
        of(&[("c1", Some(2))]),
        ["read1", "compaction c1", "read2", "reasoning r1", "read3"]
    );
    assert_eq!(of(&[("c1", Some(0))])[0], "compaction c1");
    // Two at the same place keep the order they were recorded in.
    let three = [("c1", Some(3)), ("c2", Some(3)), ("c3", Some(1))];
    assert_eq!(
        of(&three),
        [
            "compaction c3",
            "read1,read2",
            "compaction c1",
            "compaction c2",
            "reasoning r1",
            "read3",
        ]
    );
    // One without a place, or past what this copy holds, follows the work.
    assert_eq!(
        of(&[("c1", None), ("c2", Some(99))])[3..],
        ["compaction c1", "compaction c2"]
    );
    // A /compact reply is its compaction.
    let compact = json!({ "compact": true, "compactions": [{ "id": "c", "revision": 1,
        "status": "complete", "trigger": "manual" }] });
    assert!(groups(&message(json!([]), compact)).is_empty());
}

#[test]
fn a_steer_divides_the_work_where_it_arrived() {
    let work = json!([
        note("Starting the provider CLI"),
        call("read1"),
        comment("p1", "Checking the handler."),
        call("run1"),
        { "type": "markdown", "text": "Done." },
        thought("r1", "Think."),
        call("edit1"),
        // The answer's own words, which only it shows.
        comment("p2", "Done."),
    ]);
    let parts = |places: &[Option<u64>]| told(&message(work.clone(), steered(places)));
    let all = [
        "read1",
        "Checking the handler.",
        "run1",
        "reasoning r1",
        "edit1",
    ];
    assert_eq!(parts(&[]), [part("start", &all)]);
    assert_eq!(
        parts(&[Some(3)]),
        [part("start", &all[..2]), part("Steer 1", &all[2..])]
    );
    assert_eq!(
        parts(&[Some(2), Some(5)]),
        [
            part("start", &all[..1]),
            part("Steer 1", &all[1..4]),
            part("Steer 2", &all[4..]),
        ]
    );
    // Before anything shown: only the note out of sight was recorded by then.
    for before in [0, 1] {
        let divided = [part("start", &[]), part("Steer 1", &all)];
        assert_eq!(parts(&[Some(before)]), divided);
    }
    assert_eq!(
        parts(&[Some(3), Some(3)]),
        [
            part("start", &all[..2]),
            part("Steer 1", &[]),
            part("Steer 2", &all[2..]),
        ]
    );
    for late in [None, Some(99)] {
        assert_eq!(parts(&[late]), [part("start", &all), part("Steer 1", &[])]);
    }
    // They keep the order they were sent in, whatever each copy counted.
    assert_eq!(
        parts(&[Some(5), Some(2)]),
        [
            part("start", &all[..4]),
            part("Steer 1", &[]),
            part("Steer 2", &all[4..]),
        ]
    );
    assert_eq!(
        parts(&[None, Some(3), None]),
        [
            part("start", &all[..2]),
            part("Steer 1", &[]),
            part("Steer 2", &all[2..]),
            part("Steer 3", &[]),
        ]
    );
    // A compaction that began where a steer arrived stays with the work before it.
    let mut both = steered(&[Some(3)]);
    both["compactions"] = json!([{ "id": "c1", "revision": 2, "status": "complete",
        "trigger": "auto", "after": 3 }]);
    assert_eq!(
        told(&message(work, both)),
        [
            part(
                "start",
                &["read1", "Checking the handler.", "compaction c1"]
            ),
            part("Steer 1", &all[2..]),
        ]
    );
}

#[test]
fn a_message_to_the_user_ends_the_work_that_led_to_it() {
    let blocks = json!([
        call("t1"),
        comment("p1", "Deploying."),
        comment("m1", "Deployed."),
        call("r1"),
        comment("m2", "Still healthy."),
    ]);
    let interim = json!({ "interim": [{ "id": "m1", "at": "one" }, { "id": "m2", "at": "two" }] });
    let sent = message(blocks.clone(), interim);
    let timeline = Timeline::of(&sent);
    let ends: Vec<_> = timeline
        .parts
        .iter()
        .map(|part| {
            let told = part.told.as_ref().map(|told| told.text.as_ref());
            (
                part.key.as_ref(),
                part.since.as_deref(),
                part.groups.len(),
                told,
            )
        })
        .collect();
    assert_eq!(
        ends,
        [
            ("", None, 2, Some("Deployed.")),
            ("after:m1", Some("one"), 1, Some("Still healthy.")),
            ("after:m2", Some("two"), 0, None),
        ]
    );
    assert_eq!(answer(&sent), "", "it shows as the message it was");
    assert_eq!(answer(&message(blocks, json!({}))), "Still healthy.");
}

#[test]
fn a_last_comment_stands_for_a_missing_answer_unless_a_steer_followed() {
    let blocks = json!([
        note("Starting the provider CLI"),
        comment("p1", "Reading the handler."),
        call("a"),
        comment("p2", "Running the tests."),
        call("b"),
    ]);
    let ends = |more: Value| answer(&message(blocks.clone(), more)).into_owned();
    assert_eq!(ends(json!({})), "Running the tests.");
    // Written after the steer, it answers it.
    assert_eq!(ends(steered(&[Some(3)])), "Running the tests.");
    assert_eq!(ends(steered(&[Some(0)])), "Running the tests.");
    // Stopped before it wrote anything after the steer, the reply has nothing to say of it.
    for places in [&[Some(4)][..], &[Some(5)], &[Some(1), Some(4)], &[None]] {
        assert_eq!(ends(steered(places)), "", "{places:?}");
    }
    assert_eq!(ends(json!({ "status": "running" })), "");
    assert_eq!(
        ends(json!({ "usageLimit": { "revision": 1, "text": "x" }, "status": "error" })),
        ""
    );
    assert_eq!(answer(&message(json!([call("a")]), json!({}))), "");
}

#[test]
fn an_older_replys_limit_is_a_note_and_a_saved_limit_line_none() {
    let limit = called(LIMIT, json!({ "name": "Activity limit reached" }));
    let reply = message(json!([call("run"), limit]), json!({}));
    assert_eq!(groups(&reply), ["run", LIMIT_NOTE]);
    assert_eq!(Timeline::of(&reply).calls, [0]);
    let line = "You've hit your session limit · resets 1:50pm";
    let blocks = json!([call("run"), comment("p", line)]);
    let stopped = json!({ "status": "error", "usage": { "model": "<synthetic>" } });
    let older = message(blocks.clone(), stopped);
    assert_eq!(limit_of(&older).unwrap(), line);
    assert_eq!(groups(&older), ["run"]);
    assert_eq!(answer(&older), "");
    assert_eq!(
        limit_of(&message(blocks, json!({ "status": "error" }))),
        None
    );
}

#[test]
fn a_sub_agents_calls_belong_to_its_conversation() {
    let holder = called(
        "agents",
        json!({ "category": "agent",
        "agents": [{ "id": "reader", "name": "Reader", "status": "running" }] }),
    );
    let own = |id| called(id, json!({ "parentId": "reader" }));
    let stray = called("stray", json!({ "parentId": "nobody" }));
    let reply = message(json!([own("early"), holder, own("late"), stray]), json!({}));
    let timeline = Timeline::of(&reply);
    let Entry::Calls(calls) = &timeline.parts[0].groups[0].entry else {
        panic!("they are calls");
    };
    assert_eq!(
        (&calls.all[..], &calls.shown[..]),
        (&[0, 1, 2, 3][..], &[1, 3][..])
    );
    assert_eq!(timeline.calls_of["reader"], [0, 2]);
    assert_eq!(timeline.agents["reader"], 1);
}

/// Whatever arrives, and in whatever order, a timeline kept up is the one worked out anew.
#[test]
fn a_timeline_kept_up_is_the_one_worked_out_anew() {
    use crate::model::events::{Event, Places, apply};
    use serde_json::value::RawValue;
    let tool = |id: String, revision: u64, more: Value| {
        let mut tool = json!({ "id": id, "revision": revision, "category": "tool",
            "name": "Bash", "status": "running" });
        let more = more.as_object().unwrap().clone();
        tool.as_object_mut().unwrap().extend(more);
        json!({ "kind": "tool", "tool": tool })
    };
    let mut state = 11_u64;
    let mut pick = |below: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695);
        (state >> 33) % below
    };
    let (mut stood, mut placed) = (0, 0);
    for trial in 0..60 {
        let mut reply = message(json!([]), json!({ "status": "running" }));
        let mut places = Places::default();
        let mut kept = Timeline::of(&reply);
        let mut anew = 0;
        for step in 0..120_u64 {
            let number = pick(step + 1);
            let event = match pick(15) {
                0 => json!({ "kind": "progress", "id": format!("p{number}"),
                    "revision": step, "text": format!("Comment {}", pick(4)) }),
                12 => json!({ "kind": "progress", "id": format!("p{number}"), "revision": step,
                    "text": format!("Look:\n\n<!-- files:g{} -->\n\nThere.", pick(4)) }),
                13 => tool(
                    format!("claude:s{}", pick(8)),
                    step,
                    json!({ "name": "mcp__agent_studio__compare_files", "status": "complete" }),
                ),
                14 => json!({ "kind": "sentfiles", "sentFiles": { "id": format!("g{}", pick(4)),
                    "revision": step + 1, "runId": "run", "toolId": format!("s{}", pick(8)),
                    "files": [{ "index": 0, "name": "a.png", "mediaType": "image/png",
                        "bytes": 1 }] } }),
                1 => json!({ "kind": "reasoning", "id": format!("r{number}"),
                    "revision": step, "text": format!("Thought {step}") }),
                2 => json!({ "kind": "activity", "text": (["Using Bash", "Restarted",
                    "Connected to Claude"][pick(3) as usize]) }),
                3 => json!({ "kind": "text", "text": format!("Comment {}", pick(5)) }),
                4 => tool(
                    format!("agents{}", pick(3)),
                    step,
                    json!({ "category": "agent",
                    "agents": [{ "id": format!("a{}", pick(3)), "name": "A",
                        "status": "running" }] }),
                ),
                5 => tool(
                    format!("c{number}"),
                    step,
                    json!({
                    "parentId": format!("a{}", pick(3)) }),
                ),
                6 if pick(6) == 0 => json!({ "kind": "compaction", "compaction": {
                    "id": format!("k{}", pick(3)), "revision": step, "status": "running",
                    "trigger": "auto" } }),
                7 if pick(8) == 0 => json!({ "kind": "steering", "steering": {
                    "id": format!("s{number}"), "text": "Go on", "runId": "run",
                    "sequence": step } }),
                8 if pick(8) == 0 => json!({ "kind": "progress", "id": format!("m{number}"),
                    "revision": step, "text": "Told", "interim": format!("{step:04}") }),
                _ => tool(format!("t{number}"), step, json!({})),
            };
            let raw = RawValue::from_string(event.to_string()).unwrap();
            apply(&mut reply, &mut places, Event::read(&raw).unwrap());
            anew += usize::from(kept.follow(&reply) != Followed::On);
            let fresh = Timeline::of(&reply);
            assert_eq!(
                parts(&reply, &kept),
                parts(&reply, &fresh),
                "trial {trial}, step {step}: {event}"
            );
            assert_eq!(kept.places, fresh.places, "trial {trial}, step {step}");
            stood += fresh.places.stands.len();
            placed += fresh.places.comments.len();
            let shown = |timeline: &Timeline| -> Vec<Vec<usize>> {
                let groups = timeline.parts.iter().flat_map(|part| &part.groups);
                groups
                    .filter_map(|group| match &group.entry {
                        Entry::Calls(calls) => Some(calls.shown.clone()),
                        _ => None,
                    })
                    .collect()
            };
            assert_eq!(shown(&kept), shown(&fresh), "trial {trial}, step {step}");
            assert_eq!(kept.calls_of, fresh.calls_of);
            assert_eq!(kept.agents, fresh.agents);
        }
        assert!(anew < 90, "most of what comes only adds to it: {anew}");
    }
    assert!(
        stood > 1000 && placed > 1000,
        "files stood in the work: {stood}, {placed}"
    );
}

#[test]
fn a_sub_agents_call_has_the_row_that_holds_it_made_again() {
    let holder = called(
        "agents",
        json!({ "category": "agent", "status": "running",
        "agents": [{ "id": "reader", "name": "Reader", "status": "running" }] }),
    );
    let own = |id| called(id, json!({ "parentId": "reader" }));
    let more = json!({ "status": "running" });
    let reply = message(
        json!([holder, comment("p", "One."), own("a")]),
        more.clone(),
    );
    let mut timeline = Timeline::of(&reply);
    let before = timeline.parts[0].groups[0].stamp;
    let reply = message(
        json!([holder, comment("p", "One."), own("a"), own("b")]),
        more,
    );
    assert_eq!(timeline.follow(&reply), Followed::On);
    assert!(timeline.parts[0].groups[0].stamp > before);
    // Another copy of the reply, with other calls.
    let other = message(json!([call("x")]), json!({ "status": "running" }));
    assert_eq!(timeline.follow(&other), Followed::Another);
}

#[test]
fn only_the_group_that_changed_is_told_apart() {
    let blocks = json!([call("a"), comment("p", "One."), call("b"), call("c")]);
    let mut reply = message(blocks, json!({ "status": "running" }));
    let mut timeline = Timeline::of(&reply);
    timeline.take_touched();
    let stamps = |timeline: &Timeline| -> Vec<u64> {
        let groups = timeline.parts[0].groups.iter();
        groups.map(|group| group.stamp).collect()
    };
    let before = stamps(&timeline);
    let Block::Activity(activity) = &mut reply.blocks[2] else {
        panic!("it is a call");
    };
    activity.tool.as_mut().unwrap().revision += 1;
    assert_eq!(timeline.follow(&reply), Followed::On);
    let after = stamps(&timeline);
    assert_eq!(before[..2], after[..2]);
    assert!(after[2] > before[2]);
    assert_eq!(timeline.take_touched(), [2]);
    assert!(timeline.take_touched().is_empty());
}
