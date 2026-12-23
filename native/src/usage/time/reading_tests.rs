//! What a time report tells, of replies few enough to follow by hand (src/lib/time-report.test.ts).
//! `differential_tests` has more of them, made at random, beside 1.x's own code.
use super::{
    kinds::Kind,
    reading::{report, waited},
    report::Report,
    words::{makeup, share},
};
use crate::model::Message;
use serde_json::{Value, json};

fn call(id: &str, more: Value) -> Value {
    let mut tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Bash",
        "status": "complete", "facts": [], "sources": [], "agents": [] });
    let more = more.as_object().unwrap().clone();
    tool.as_object_mut().unwrap().extend(more);
    json!({ "type": "activity", "text": tool["name"], "tool": tool })
}

fn ran(command: &str, elapsed_ms: u64) -> Value {
    json!({ "command": command, "commandRun": true, "elapsedMs": elapsed_ms })
}

fn with(mut one: Value, more: Value) -> Value {
    let more = more.as_object().unwrap().clone();
    one.as_object_mut().unwrap().extend(more);
    one
}

fn note(id: &str, text: &str) -> Value {
    json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } })
}

fn asked(text: &str) -> Value {
    json!({ "id": "u", "role": "user", "status": "complete", "createdAt": "",
        "blocks": [{ "type": "markdown", "text": text }] })
}

fn reply(more: Value, blocks: Vec<Value>) -> Value {
    let reply = json!({ "id": "a", "role": "assistant", "status": "complete", "createdAt": "",
        "runId": "r", "blocks": blocks });
    with(reply, more)
}

/// A reply of so many milliseconds that spent them so.
fn spending(ms: u64, spent: Value) -> Value {
    json!({ "durationMs": ms,
        "timeSpent": { "version": 1, "revision": 1, "runId": "r", "spent": spent } })
}

fn of(messages: Vec<Value>) -> Report {
    let read = |message| serde_json::from_value(message).unwrap();
    let messages: Vec<Message> = messages.into_iter().map(read).collect();
    report(&messages, Some("C:\\repo"))
}

#[test]
fn a_reply_is_shared_out_by_what_it_waited_on_and_by_who_spent_it() {
    let spent = json!({ "commands": 55_000, "thinking": 25_000, "waiting": 9000, "calls": 6000,
        "user": 3000, "startup": 2000, "later": 0 });
    let report = of(vec![reply(spending(100_000, spent), Vec::new())]);
    let parts: Vec<_> = report
        .parts
        .iter()
        .map(|part| (part.kind, share(part.share)))
        .collect();
    let expected = [
        (Kind::Commands, "55%"),
        (Kind::Thinking, "25%"),
        (Kind::Waiting, "9%"),
        (Kind::Calls, "6%"),
        (Kind::User, "3%"),
        (Kind::Startup, "2%"),
    ];
    assert_eq!(
        parts,
        expected.map(|(kind, share)| (kind, share.to_owned()))
    );
    let families = makeup(&report.families);
    assert_eq!(
        families,
        "Model 40%, Commands and tools 55%, On hold 3%, Overhead 2%"
    );
}

#[test]
fn a_chats_replies_are_named_by_what_was_asked_and_tell_what_was_not_recorded() {
    let status = |status: &str, more: Value| with(more, json!({ "status": status }));
    let thought = spending(30_000, json!({ "thinking": 20_000, "writing": 10_000 }));
    let messages = vec![
        asked("## Fix the **build**\nIt fails on CI."),
        reply(thought, Vec::new()),
        // Saved before time was recorded.
        reply(json!({ "durationMs": 50_000 }), Vec::new()),
        asked("Release it"),
        // Cut off a while after its last reading; a kind this release does not know is Other.
        reply(
            status("cancelled", spending(90_000, json!({ "later": 60_000 }))),
            Vec::new(),
        ),
        // Neither a duration nor a reading.
        reply(json!({ "status": "error" }), Vec::new()),
        reply(
            status("running", spending(5000, json!({ "thinking": 5000 }))),
            Vec::new(),
        ),
    ];
    let report = of(messages);
    let parts: Vec<_> = report
        .parts
        .iter()
        .map(|part| (part.kind, part.ms))
        .collect();
    let expected = [
        (Kind::Other, 60_000.),
        (Kind::Thinking, 20_000.),
        (Kind::Writing, 10_000.),
        // It says the least, whatever its size.
        (Kind::Unrecorded, 80_000.),
    ];
    assert_eq!(parts, expected);
    assert_eq!(
        (report.ms, report.replies, report.missing),
        (170_000., 3, 1)
    );
    let list = report
        .list
        .iter()
        .map(|reply| (&*reply.label, reply.ms, makeup(&reply.makeup)));
    let expected = [
        ("Fix the build", 30_000., "Model 100%".to_owned()),
        ("Fix the build", 50_000., "Not recorded 100%".to_owned()),
        (
            "Release it",
            90_000.,
            "Overhead 67%, Not recorded 33%".to_owned(),
        ),
    ];
    assert_eq!(list.collect::<Vec<_>>(), expected);
    // A chart of one reply's time needs one reply.
    assert!(report.timeline.is_none());
}

#[test]
fn steps_and_notes_have_the_time_until_the_next_one() {
    let spent = json!({ "waiting": 10_000, "thinking": 30_000, "commands": 50_000,
        "writing": 10_000 });
    let mut more = spending(100_000, spent);
    let ledger = json!({
        "timeline": { "kinds": ["waiting", "thinking", "commands", "writing", "later"],
            "runs": [0, 10_000, 1, 30_000, 2, 50_000, 3, 10_000, 4, 0] },
        "steps": [
            { "at": 5000, "title": "Implement the fix" }, { "at": 45_000, "title": "Run the tests" },
            { "at": 85_000 }, { "at": 90_000, "title": "Implement the fix" }, { "at": 95_000 },
        ],
        "notes": [{ "at": 8000, "id": "m1" }, { "at": 40_000, "id": "m2" },
            { "at": 90_000, "id": "gone" }],
    });
    more["timeSpent"] = with(more["timeSpent"].take(), ledger);
    let notes = vec![
        note(
            "m1",
            "**Reading** the `build` script first.\nThen the rest.",
        ),
        note("m2", "- Running the tests"),
    ];
    let message = reply(more, notes);
    let report = of(vec![asked("Fix it"), message.clone()]);
    let steps = report.steps.iter();
    let steps = steps.map(|step| (&*step.title, step.ms, step.stretches, makeup(&step.makeup)));
    let expected = [
        (
            "Implement the fix",
            45_000.,
            2,
            "Model 89%, Commands and tools 11%".to_owned(),
        ),
        (
            "Run the tests",
            40_000.,
            1,
            "Commands and tools 100%".to_owned(),
        ),
        (
            "Outside the plan",
            15_000.,
            1,
            "Model 67%, Commands and tools 33%".to_owned(),
        ),
    ];
    assert_eq!(steps.collect::<Vec<_>>(), expected);
    let notes = report
        .notes
        .iter()
        .map(|note| (&*note.title, note.start, note.ms, note.rest));
    let expected = [
        ("Before the first note", 0., 8000., true),
        ("Reading the build script first.", 8000., 32_000., false),
        ("Running the tests", 40_000., 50_000., false),
        ("Note", 90_000., 10_000., false),
    ];
    assert_eq!(notes.collect::<Vec<_>>(), expected);
    let timeline = report.timeline.as_ref().unwrap();
    let slices = timeline
        .slices
        .iter()
        .map(|slice| (slice.kind, slice.start, slice.ms));
    let expected = [
        (Kind::Waiting, 0., 10_000.),
        (Kind::Thinking, 10_000., 30_000.),
        (Kind::Commands, 40_000., 50_000.),
        (Kind::Writing, 90_000., 10_000.),
    ];
    assert_eq!(slices.collect::<Vec<_>>(), expected);
    let spans = timeline
        .steps
        .iter()
        .map(|span| (&*span.title, span.start, span.ms));
    let expected = [
        ("Implement the fix", 5000., 40_000.),
        ("Run the tests", 45_000., 40_000.),
        ("Implement the fix", 90_000., 5000.),
    ];
    assert_eq!(spans.collect::<Vec<_>>(), expected);
    // Of a chat, each step names its reply.
    let chat = of(vec![
        message,
        reply(json!({ "durationMs": 1000 }), Vec::new()),
    ]);
    assert!(chat.steps.iter().all(|step| step.reply == 1) && chat.timeline.is_none());
}

#[test]
fn sub_agents_have_their_own_calls_and_commands_are_told_by_what_they_did() {
    let agent = |id: &str, name: &str, more: Value| with(json!({ "id": id, "name": name }), more);
    let first = json!({ "status": "complete", "startMs": 10_000, "elapsedMs": 60_000 });
    let group = json!({ "category": "agent", "name": "Sub-agents", "agents": [
        agent("a1", "Explore the relay", first),
        agent("a2", "Review the diff", json!({ "status": "error", "elapsedMs": 5000 })),
        agent("a3", "Watch the build", json!({ "status": "running", "background": true })),
        agent("a4", "Nested", json!({ "status": "complete", "parentId": "a1", "elapsedMs": 9 })),
    ] });
    let under = |parent: &str, more: Value| with(more, json!({ "parentId": parent }));
    let grep = json!({ "name": "Grep", "operation": "grep", "query": "x", "startMs": 22_000,
        "elapsedMs": 20_000, "status": "error" });
    let calls = vec![
        call("group", group),
        // The first sub-agent's calls: two overlap, and one failed.
        call(
            "c1",
            with(
                under("a1", ran("npm test", 20_000)),
                json!({ "startMs": 12_000 }),
            ),
        ),
        call("c2", under("a1", grep)),
        call("c3", under("a2", ran("git diff", 1500))),
        call("c4", ran("npm test", 120_000)),
        call("c5", ran("cargo build", 15_000)),
        call("c6", ran("git status", 300)),
    ];
    let mut more = spending(200_000, json!({ "agents": 65_000, "commands": 135_000 }));
    more["timeSpent"]["timeline"] =
        json!({ "kinds": ["agents", "commands"], "runs": [0, 65_000, 1, 135_000] });
    let report = of(vec![reply(more, calls)]);
    let agents = report.agents.iter().map(|agent| {
        let made = makeup(&agent.makeup);
        (
            &*agent.name,
            agent.ms,
            agent.calls,
            agent.failed,
            made,
            agent.outcome(),
        )
    });
    let half = "Model 50%, Commands and tools 50%".to_owned();
    let most = "Model 70%, Commands and tools 30%".to_owned();
    let expected = [
        ("Explore the relay", Some(60_000.), 2, 1, half, None),
        ("Review the diff", Some(5000.), 1, 0, most, Some("Failed")),
        (
            "Watch the build",
            None,
            0,
            0,
            String::new(),
            Some("In background"),
        ),
    ];
    assert_eq!(agents.collect::<Vec<_>>(), expected);
    let spans = &report.timeline.as_ref().unwrap().agents;
    assert_eq!(spans.len(), 1, "of those whose time is known");
    let commands = report
        .commands
        .iter()
        .map(|group| (group.name(), group.ms, group.count));
    let expected = [
        ("Tests", 140_000., 2),
        ("Builds and checks", 15_000., 1),
        ("Git", 1800., 2),
    ];
    assert_eq!(commands.collect::<Vec<_>>(), expected);
}

#[test]
fn calls_that_did_the_same_are_one_by_their_own_time() {
    let write = json!({ "name": "Write", "path": "C:\\repo\\src\\big.ts", "elapsedMs": 41_000,
        "writeMs": 40_000 });
    let question = json!({ "name": "AskUserQuestion", "elapsedMs": 90_000, "writeMs": 2000 });
    let tests = |elapsed, more: Value| with(ran("npm test", elapsed), more);
    let first = vec![
        call("a", tests(120_000, json!({ "writeMs": 500 }))),
        call("b", tests(100_000, json!({ "status": "error" }))),
        call("c", write),
        // The user's time, never the call's.
        call("e", question),
        // Went on in the background, still runs, or ran in no time that was recorded.
        call("f", tests(70_000, json!({ "background": true }))),
        call("g", tests(70_000, json!({ "status": "running" }))),
        call("h", json!({ "command": "cargo build", "commandRun": true })),
        // Held back behind the calls before it, which ran meanwhile.
        call(
            "i",
            with(
                ran("node look.mjs", 121_000),
                json!({ "writeMs": 400, "waitMs": 110_000 }),
            ),
        ),
    ];
    let report = of(vec![
        reply(json!({ "durationMs": 400_000 }), first),
        reply(
            json!({ "durationMs": 10_000 }),
            vec![call("j", ran("npm test", 30_500))],
        ),
    ]);
    let ran = report
        .ran
        .iter()
        .map(|call| (&*call.title, call.ms, call.count, call.failed));
    let expected = [
        ("npm test", 250_000., 3, 1),
        ("node look.mjs", 10_600., 1, 0),
        ("Write", 1000., 1, 0),
    ];
    assert_eq!(ran.collect::<Vec<_>>(), expected);
    let written = report
        .written
        .iter()
        .map(|call| (&*call.title, call.detail.as_deref(), call.ms));
    let expected = [
        ("Write", Some("src/big.ts"), 40_000.),
        ("AskUserQuestion", None, 2000.),
    ];
    assert_eq!(written.collect::<Vec<_>>(), expected);
    assert!(report.has_details());
    assert!(!of(vec![reply(json!({ "durationMs": 5000 }), Vec::new())]).has_details());
}

#[test]
fn measurements_tell_what_ran_beside_them() {
    let release = |id: &str, facts: Value| {
        call(
            id,
            json!({ "name": "Release the computer", "elapsedMs": 200, "facts": facts }),
        )
    };
    let clean = json!([{ "label": "Measurement", "value": "Clean" }]);
    let beside = json!([{ "label": "Measurement", "value": "Ran beside other heavy work" },
        { "label": "Ran beside", "value": "npm test\nchrome.exe" }]);
    let spent = json!({ "held": 10_000, "slot": 20_000, "turn": 5000, "commands": 25_000 });
    let blocks = vec![release("one", clean), release("two", beside)];
    let report = of(vec![reply(spending(60_000, spent), blocks)]);
    let made = report
        .measurements
        .iter()
        .map(|made| (made.clean, made.beside.as_deref()));
    assert_eq!(
        made.collect::<Vec<_>>(),
        [(true, None), (false, Some("npm test\nchrome.exe"))]
    );
    let says = super::words::measurements(&report.measurements);
    assert_eq!(says, "2 measurements, 1 beside other heavy work");
    assert_eq!(
        super::words::measurements(&report.measurements[..1]),
        "1 measurement, all clean"
    );
}

#[test]
fn the_panel_under_a_reply_needs_none_of_its_calls() {
    let spent = json!({ "commands": 55_000, "thinking": 45_000 });
    let message = reply(
        spending(100_000, spent),
        vec![call("a", ran("npm test", 55_000))],
    );
    let message: Message = serde_json::from_value(message).unwrap();
    let (short, whole) = (
        waited(&message),
        report(std::slice::from_ref(&message), None),
    );
    assert_eq!(short.parts, whole.parts);
    assert!(short.ran.is_empty() && !whole.ran.is_empty());
}

#[test]
#[ignore = "how long a reply of many calls takes to read"]
fn a_reply_of_ten_thousand_calls() {
    let call = |n: usize| {
        let command = format!("cd app && npx vitest run src/lib/part-{n}.test.ts --reporter dot");
        json!({ "type": "activity", "text": "Bash", "tool": {
            "id": format!("t{n}"), "revision": 1, "category": "tool", "name": "Bash",
            "status": "complete", "command": command, "commandRun": true,
            "elapsedMs": 1200, "startMs": n * 1300, "writeMs": 300,
        } })
    };
    let blocks: Vec<_> = (0..10_000).map(call).collect();
    let message = json!({ "id": "a", "role": "assistant", "status": "complete",
        "createdAt": "", "durationMs": 13_000_000, "blocks": blocks });
    let message: Message = serde_json::from_value(message).unwrap();
    let began = std::time::Instant::now();
    let report = report(&[message], Some("C:/work"));
    println!("{:?} for {} rows", began.elapsed(), report.ran.len());
}
