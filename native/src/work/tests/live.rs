//! The work of a reply as it runs: a line for each step with what came of it, what waits and what went
//! wrong, and how what is done folds.
use super::*;
use crate::{
    look::{self, HasLook},
    testing::{focused, keys},
    work,
};

fn begun(cx: &mut TestAppContext) -> Shown<'_> {
    open(vec![asked("ask"), reply("running", vec![], json!({}))], cx)
}

/// What a computer answers of a call it ran.
fn output(stdout: &str) -> Value {
    json!({ "truncated": false, "images": [], "imagesOmitted": 0,
        "stdout": { "text": stdout, "bytes": stdout.len(), "complete": true },
        "stderr": { "text": "", "bytes": 0, "complete": true } })
}

fn returned(lines: u64) -> Value {
    json!({ "status": "complete", "revision": 2,
        "output": { "lines": lines, "bytes": 30, "exitCode": 0 } })
}

#[gpui_kit::test]
fn each_step_is_a_line_and_files_read_together_share_one(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(vec![
        comment("c", "I will look first."),
        tool(read("one", "C:\\studio\\app.ts", done(1))),
        tool(read("two", "C:\\studio\\b.ts", done(1))),
        tool(command("git", "git fetch", json!({}))),
    ]);
    assert_eq!(shown.entries(), ["progress:c", "call:one", "call:git"]);
    shown.is_read("I will look first.");
    shown.is_read("Read 2 files app.ts, b.ts");
    shown.is_read("git fetch");
    // It opens to the files, and each of those to what was read.
    shown.click(&part("looks:one"));
    assert!(shown.has(&part("tool:one")) && shown.has(&part("tool:two")));
    // What comes joins it only right after.
    shown.says(vec![tool(read("three", "C:\\studio\\c.ts", done(1)))]);
    assert_eq!(
        shown.entries(),
        ["progress:c", "call:one", "call:git", "call:three"]
    );
}

/// Reported on 2026-12-26: "many chats are actually read but show as command".
#[gpui_kit::test]
fn a_command_that_only_reads_is_a_read_that_says_which_lines(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown
        .app
        .answers("read_tool_output", |_| Ok(output("fn turns() {\n    1\n}")));
    let ran = |id: &str, run: &str, more: Value| {
        let ended =
            json!({ "status": "complete", "revision": 2, "output": { "lines": 3, "bytes": 20 } });
        tool(command(id, run, with(ended, more)))
    };
    shown.says(vec![
        ran(
            "one",
            "cd /c/studio && sed -n 12,14p src/lib/tide/ebb.rs",
            json!({}),
        ),
        ran(
            "two",
            "head -3 /c/studio/src/lib/tide/flow.rs src/lib/tide/ebb.rs",
            json!({}),
        ),
        tool(read("three", "C:\\studio\\src\\lib\\tide\\ebb.rs", done(1))),
    ]);
    // Those nobody said the purpose of stand together, each file once.
    assert_eq!(shown.entries(), ["call:one"]);
    shown.is_read("Read 2 files ebb.rs, flow.rs 1–3");
    let why = json!({ "detail": "See how the tide turns" });
    shown.says(vec![ran(
        "why",
        "cd /c/studio && sed -n 12,14p src/lib/tide/ebb.rs",
        why,
    )]);
    assert_eq!(shown.entries(), ["call:one", "call:why"]);
    shown.is_read("See how the tide turns …/tide/ebb.rs 12–14");
    assert!(
        !shown.reads("cd /c/studio"),
        "the folder it goes into says nothing"
    );
    // What it read shows once it is opened, by the numbers of its lines.
    assert!(!shown.reads("fn turns()"));
    shown.click(&part("tool:why"));
    shown.is_read("File content text: fn turns() {");
    shown.is_read("sed -n 12,14p src/lib/tide/ebb.rs");
    shown.says(vec![
        ran("find", "grep -rn turns src", json!({})),
        ran("list", "ls -la src/lib", json!({})),
        ran("ask", "git log --oneline -5 -- src/lib", json!({})),
    ]);
    shown.is_read("Searched \"turns\" in src");
    shown.is_read("Listed src/lib");
    shown.is_read("Checked git log src/lib");
}

#[gpui_kit::test]
fn a_command_shows_what_it_prints_once_it_ended(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.app.answers("read_tool_output", |_| {
        Ok(output("From github.com\n   1..2  main -> origin/main"))
    });
    shown.says(vec![tool(command("git", "git fetch", json!({})))]);
    assert!(shown.app.asked("read_tool_output").is_empty());
    shown.says(vec![tool(command("git", "git fetch", returned(2)))]);
    shown.is_read("main -> origin/main");
    let asked = shown.app.asked("read_tool_output");
    assert_eq!(asked.len(), 1, "once alone");
    assert_eq!(
        (
            &asked[0]["runId"],
            &asked[0]["toolId"],
            &asked[0]["connectionId"]
        ),
        (&json!(RUN), &json!("git"), &json!("c1"))
    );
}

/// What a step shows of itself is read as well, and is nothing its reader opened: a chat stays where they
/// opened something, and goes on with anything else.
#[gpui_kit::test]
fn what_arrives_is_its_readers_where_they_opened_the_step(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.app.holds("read_tool_output");
    let ran = |id: &str| vec![tool(command(id, "git fetch", returned(2)))];
    fn counts(shown: &mut Shown) -> [u64; 2] {
        let count = |cx: &gpui_kit::App| [work::arrived(REPLY, cx), work::came(REPLY, cx)];
        shown.cx.update(|_, cx| count(cx))
    }
    // How often each came to be more.
    fn arrives(shown: &mut Shown) -> [u64; 2] {
        let before = counts(shown);
        shown
            .app
            .release("read_tool_output", Ok(output("one\ntwo")));
        settle(shown.cx);
        let now = counts(shown);
        [now[0] - before[0], now[1] - before[1]]
    }
    shown.says(ran("first"));
    assert_eq!(arrives(&mut shown), [0, 1]);
    // One that was opened while it was still read.
    shown.says(ran("second"));
    shown.click(&part("tool:second"));
    assert_eq!(arrives(&mut shown), [1, 0]);
    shown.says(ran("third"));
    assert_eq!(arrives(&mut shown), [0, 1]);
}

/// All that a Work history holds shows for its reader opened that.
#[gpui_kit::test]
fn what_arrives_in_an_opened_history_is_its_readers(cx: &mut TestAppContext) {
    let blocks = vec![
        block(command("git", "git fetch", returned(2))),
        answer("Done."),
    ];
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    shown.app.holds("read_tool_output");
    shown.click(&part("history"));
    shown
        .app
        .release("read_tool_output", Ok(output("one\ntwo")));
    settle(shown.cx);
    shown.cx.update(|_, cx| {
        let count = [work::arrived(REPLY, cx), work::came(REPLY, cx)];
        assert_eq!(count, [1, 0]);
    });
}

#[gpui_kit::test]
fn tests_say_how_many_passed_and_which_failed(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let printed = " ✓ rests\n × turns at the ebb 5ms\n   → expected 2 to be 3\n      Tests  1 failed | 1 passed (2)";
    shown
        .app
        .answers("read_tool_output", move |_| Ok(output(printed)));
    let ended = json!({ "status": "error", "revision": 2,
        "output": { "lines": 4, "bytes": 90, "exitCode": 1 } });
    shown.says(vec![tool(command("t", "npx vitest run tide", ended))]);
    shown.is_read("turns at the ebb 5ms");
    shown.is_read("expected 2 to be 3");
    shown.is_read("1 failed");
}

#[gpui_kit::test]
fn what_failed_or_was_stopped_says_so(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let ended = |status: &str| json!({ "revision": 2, "status": status });
    shown.says(vec![
        tool(command("bad", "make all", ended("error"))),
        tool(command("cut", "make some", ended("cancelled"))),
    ]);
    shown.is_read("make all failed");
    shown.is_read("make some stopped");
}

#[gpui_kit::test]
fn the_last_line_says_what_no_step_does(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    assert!(shown.reads("Thinking") || shown.reads("Starting"));
    // A step that runs says it itself.
    shown.says(vec![tool(command("git", "git fetch", json!({})))]);
    assert!(!shown.has("reply/now"));
    shown.says(vec![tool(command("git", "git fetch", done(2)))]);
    assert!(shown.has("reply/now"));
    shown.ends("complete");
    assert!(!shown.has("reply/now"));
}

impl Shown<'_> {
    /// Its turn `turn` ended with `text`, and what it left in the background goes on: as the app tells of that.
    fn waits_with(&mut self, turn: u64, text: &str) {
        let wait = |wait: Option<u64>| json!({ "kind": "backgroundwait", "wait": wait });
        let answer = |text: &str| json!({ "kind": "text", "text": text });
        if turn > 1 {
            // What it left there told of itself, and the answer begins again.
            self.says(vec![wait(None), answer("")]);
        }
        self.says(vec![
            comment(&format!("turn-{turn}"), text),
            json!({ "kind": "activity", "text": "Waiting for background work to finish" }),
            wait(Some(turn)),
            answer(text),
        ]);
        assert!(self.has("reply/now"));
    }

    /// Where the line down the side of the work runs, from its top to its foot, in as many stretches as it has.
    fn line(&mut self) -> Vec<[f32; 2]> {
        let mut parts = self.cx.update(|window, cx| {
            let (color, scale) = (cx.look().border_strong, window.scale_factor());
            let quads = window.rendered_scene().quads.iter();
            let quads = quads.filter(|quad| quad.background.as_solid() == Some(color));
            let bounds = quads.map(|quad| quad.bounds.map(|side| side.as_f32() / scale));
            let upright = bounds.filter(|at| at.size.width < 2. && at.size.height > 2.);
            upright.collect::<Vec<_>>()
        });
        parts.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
        let column = |at: &gpui_kit::Bounds<f32>| (at.origin.x, at.size.width);
        let one = parts.iter().all(|at| column(at) == column(&parts[0]));
        assert!(one, "it leaves its column: {parts:?}");
        let mut runs: Vec<[f32; 2]> = Vec::new();
        for at in parts {
            let (top, foot) = (at.origin.y, at.origin.y + at.size.height);
            match runs.last_mut() {
                Some(run) if top <= run[1] + 0.1 => run[1] = run[1].max(foot),
                _ => runs.push([top, foot]),
            }
        }
        runs
    }
}

/// Reported on 2026-12-27: "the left line was cut (didn't reached the "waiting for background work")". It ran beside
/// the first paragraph of an answer and no other, each of which is a piece of the chat by itself.
#[gpui_kit::test]
fn the_line_beside_the_work_runs_down_to_its_last_entry(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(vec![tool(command("git", "git fetch", done(1)))]);
    let said = [
        "The first of it.",
        "The second.",
        "An item",
        "The checks run.",
    ];
    let [first, second, item, last] = said;
    let text = format!("{first}\n\n{second}\n\n- {item}\n\n```text\ncode\n```\n\n{last}");
    shown.waits_with(1, &text);
    let line = shown.line();
    assert_eq!(line.len(), 1, "it is cut: {line:?}");
    let [begins, ends] = line[0];
    let top = |name: &str, shown: &mut Shown| place(name, shown.cx).unwrap().top().as_f32();
    let entry = top(&part("call:git"), &mut shown);
    assert!((begins - entry).abs() < 1., "{line:?} from {entry}");
    let now = top("reply/now", &mut shown);
    assert!(ends > now + 20., "{line:?} to {now}");
    // All of the answer stands between the two.
    let texts = shown.cx.update(|window, _| window.drawn_texts());
    for said in said {
        let at = texts.iter().find(|(text, _)| text.contains(said));
        let (_, at) = at.unwrap_or_else(|| panic!("{said} is not drawn: {texts:?}"));
        let (top, foot) = (at.top().as_f32(), at.bottom().as_f32());
        assert!(entry < top && foot < now, "{said} from {top} to {foot}");
    }
}

/// What a turn ended with is whole, however long the reply waits then: for hours the window left out its last
/// sentence, or all of it where that was the only one, as if that were still being written.
#[gpui_kit::test]
fn a_reply_that_waits_shows_all_that_it_said(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let texts = [
        "The checks are running.",
        "The first of them passed. When the others do, I put the films on the page.",
    ];
    for turns in 1..=texts.len() {
        shown.waits_with(turns as u64, texts[turns - 1]);
        let lines = shown.lines();
        for text in &texts[..turns] {
            let said = lines.iter().filter(|line| line.contains(text)).count();
            assert_eq!(said, 1, "{text}: {lines:#?}");
        }
    }
}

#[gpui_kit::test]
fn what_is_new_comes_every_few_seconds_at_most(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    let step = |id: &str| tool(command(id, &format!("make {id}"), done(1)));
    shown.says(vec![step("a")]);
    shown.passes(4);
    let first = shown.entries();
    assert_eq!(first, ["call:a"]);
    shown.says(vec![step("b")]);
    shown.says(vec![step("c")]);
    let soon = shown.entries().len();
    assert!(soon < 3, "they do not all come at once");
    shown.passes(4);
    shown.passes(4);
    assert_eq!(shown.entries(), ["call:a", "call:b", "call:c"]);
}

#[gpui_kit::test]
fn the_steps_of_a_plan_are_headings_that_fold_by_their_reader(cx: &mut TestAppContext) {
    let blocks = vec![
        block(command(
            "a",
            "make a",
            with(done(1), json!({ "startMs": 1000, "elapsedMs": 2000 })),
        )),
        block(command(
            "b",
            "make b",
            with(done(1), json!({ "startMs": 5000, "elapsedMs": 2000 })),
        )),
    ];
    let steps = json!([{ "at": 0, "title": "Read the code" }, { "at": 4000, "title": "Fix it" }]);
    let spent = json!({ "timeSpent": { "version": 1, "revision": 1, "runId": RUN, "spent": {},
        "steps": steps } });
    let mut shown = open(vec![asked("ask"), reply("running", blocks, spent)], cx);
    let steps = |shown: &mut Shown| -> Vec<String> {
        let own = shown.entries().into_iter();
        own.map(|name| name.rsplit('/').next().unwrap_or_default().to_owned())
            .collect()
    };
    // One that is done says what it came to as the chat opens; the one worked at stays open.
    assert_eq!(steps(&mut shown), ["step-0", "step-1", "call:b"]);
    shown.is_read("Read the code Ran 1 command");
    shown.is_read("Fix it");
    shown.click(&part("stretch:/step-0"));
    assert_eq!(steps(&mut shown), ["step-0", "call:a", "step-1", "call:b"]);
    assert!(!shown.reads("Ran 1 command"));
    shown.click(&part("stretch:/step-0"));
    assert_eq!(steps(&mut shown), ["step-0", "step-1", "call:b"]);
}

#[gpui_kit::test]
fn an_opened_step_stays_open_as_the_reply_goes_on_and_ends(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let more = |revision: u64| with(done(revision), json!({ "detail": "See what changed" }));
    shown.says(vec![tool(command("git", "git diff", more(1)))]);
    let name = part("tool:git");
    keys("tab", shown.cx);
    shown.click(&name);
    let says = "Its output was not recorded.";
    assert!(shown.reads(says), "{:#?}", shown.lines());
    shown.says(vec![tool(command("git", "git diff", more(2)))]);
    assert!(shown.reads(says));
    shown.says(vec![json!({ "kind": "text", "text": "Done." })]);
    shown.ends("complete");
    // The history folds, and shows it as it was left.
    assert!(!shown.has(&name));
    shown.click(&part("history"));
    assert!(shown.reads(says));
    shown.go("other");
    shown.go(CHAT);
    assert!(shown.reads(says));
}

#[gpui_kit::test]
fn a_call_held_back_says_so_then_times_itself_alone(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let held = json!({ "waiting": true, "elapsedMs": 9000 });
    shown.says(vec![tool(command("b", "make b", held))]);
    shown.is_read("make b waits");
    let ran = json!({ "revision": 2, "status": "complete", "elapsedMs": 9000, "waitMs": 6000 });
    shown.says(vec![tool(command("b", "make b", ran))]);
    shown.is_read("make b 3s");
}

#[gpui_kit::test]
fn sub_agents_say_what_they_do_where_they_were_started(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let agent = |status: &str, revision: u64| {
        let agents = json!([{ "id": "explore", "name": "Explore the auth flow", "status": status,
            "task": "Find sessions" }]);
        let more = json!({ "category": "agent", "name": "Sub-agents", "status": status,
            "revision": revision, "agents": agents });
        tool(call("agents", more))
    };
    let child = json!({ "parentId": "explore" });
    shown.says(vec![
        agent("running", 1),
        tool(read("within", "C:\\studio\\auth\\session.ts", child)),
    ]);
    assert_eq!(
        shown.entries(),
        ["call:agents"],
        "its own steps are its own"
    );
    shown.is_read("Started 1 agent");
    shown.is_read("Explore the auth flow");
    shown.is_read("session.ts");
    shown.says(vec![agent("complete", 2)]);
    assert!(!shown.reads("session.ts"));
}

#[gpui_kit::test]
fn steps_open_from_the_keyboard_and_keep_it(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let more = with(done(1), json!({ "detail": "See what changed" }));
    shown.says(vec![tool(command("git", "git diff", more))]);
    let name = part("tool:git");
    for _ in 0..40 {
        if focused(shown.cx).as_deref() == Some(&*name) {
            break;
        }
        keys("tab", shown.cx);
    }
    assert_eq!(focused(shown.cx), Some(name.clone()));
    keys("enter", shown.cx);
    shown.is_read("Its output was not recorded.");
    assert_eq!(focused(shown.cx), Some(name));
    keys("space", shown.cx);
    assert!(!shown.reads("Its output was not recorded."));
}

#[gpui_kit::test]
fn summed_up_its_calls_are_lines_that_open_to_each(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("chat.work", "steps", cx));
    shown.says(vec![
        tool(read("one", "C:\\studio\\app.ts", done(1))),
        tool(command("git", "git fetch", done(1))),
        comment("c", "Now the tests."),
        tool(command("t", "npx vitest run", done(1))),
    ]);
    assert_eq!(shown.entries(), ["call:one", "progress:c", "call:t"]);
    shown.is_read("Read 1 file and ran 1 command");
    assert!(!shown.has(&part("tool:git")));
    shown.click(&part("work:one"));
    assert!(shown.has(&part("tool:one")) && shown.has(&part("tool:git")));
}

#[gpui_kit::test]
fn what_it_writes_to_another_chat_is_read_where_it_was_sent(cx: &mut TestAppContext) {
    let mut shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    let input = json!({ "chat": "Other", "message": "The computer is **free** now." });
    let sent = json!({ "name": "mcp__agent_studio__chat_message", "input": input.to_string() });
    shown.says(vec![
        tool(command("first", "cargo build", done(2))),
        tool(with(call("mail", sent), done(2))),
        tool(command("second", "cargo test", json!({}))),
    ]);
    shown.is_read("The computer is free now.");
    assert!(!shown.has(&part("call:mail")), "it is no line of its own");
    let words = format!("{REPLY}/sent/mail/words");
    let mut top = |name: &str| {
        place(name, shown.cx)
            .unwrap_or_else(|| panic!("no {name}"))
            .top()
    };
    let (first, second) = (top(&part("call:first")), top(&part("call:second")));
    let mail = top(&format!("{words}/open"));
    assert!(
        first < mail && mail < second,
        "{first:?} {mail:?} {second:?}"
    );
    // It folds with the work it is a part of, and leads to the chat it went to.
    shown.says(vec![tool(command("second", "cargo test", done(3)))]);
    shown.says(vec![json!({ "kind": "text", "text": "All done." })]);
    shown.ends("complete");
    assert!(!shown.reads("The computer is free now."));
    shown.click(&part("history"));
    shown.is_read("The computer is free now.");
    shown.click(&format!("{words}/open"));
    shown.is_read("Do it");
    let place = shown
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Chat("other".into()));
}
