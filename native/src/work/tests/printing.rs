//! What a command prints while it runs, for a reader who has it open: read from its computer for as long
//! as it shows, at its end as that moves on, and in its place until its result is there.
use super::*;
use crate::{
    look::{self, HasLook},
    testing::drawn,
};

const ASKS: &str = "read_live_output";
const RESULT: &str = "read_tool_output";

fn begun(cx: &mut TestAppContext) -> Shown<'_> {
    open(vec![asked("ask"), reply("running", vec![], json!({}))], cx)
}

/// A command that runs, whose line says what it is for.
fn runs(more: Value) -> Value {
    let what = json!({ "detail": "See what changed" });
    tool(command("t", "npm run all", with(what, more)))
}

/// What a computer answers of one that printed `lines`, and `line` of the next, `from` where those
/// that ended do.
fn prints(lines: &str, line: &str, from: usize) -> Value {
    json!({ "lines": lines, "line": line, "from": from, "seen": from + line.len(), "known": true,
        "over": false })
}

fn unknown() -> Value {
    json!({ "lines": "", "line": "", "from": 0, "seen": 0, "known": false, "over": false })
}

fn result(stdout: &str) -> Value {
    json!({ "truncated": false, "images": [], "imagesOmitted": 0,
        "stdout": { "text": stdout, "bytes": stdout.len(), "complete": true },
        "stderr": { "text": "", "bytes": 0, "complete": true } })
}

fn ended(stdout: &str) -> Value {
    json!({ "status": "complete", "revision": 5, "output": { "lines": stdout.lines().count(),
        "bytes": stdout.len(), "exitCode": 0 } })
}

impl Shown<'_> {
    /// Its computer answers the ask that waits.
    fn printed(&mut self, answer: Value) {
        self.app.release(ASKS, Ok(answer));
        settle(self.cx);
    }

    /// Whether the row so numbered of what it printed is in sight.
    fn draws(&mut self, at: usize) -> bool {
        let row = format!("\"row {at};\" at");
        drawn(self.cx).iter().any(|text| text.starts_with(&row))
    }

    fn asks(&self) -> Vec<Value> {
        self.app.asked(ASKS)
    }
}

#[gpui_kit::test]
fn an_open_command_shows_what_it_prints_as_it_does(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    shown.app.holds(ASKS);
    shown.says(vec![runs(json!({}))]);
    shown.passes(4);
    assert!(shown.asks().is_empty(), "nobody looks at it");
    shown.click(&part("tool:t"));
    let first = &shown.asks()[0];
    assert_eq!(
        (&first["runId"], &first["toolId"], &first["connectionId"]),
        (&json!(RUN), &json!("t"), &json!("c1"))
    );
    assert!(first["after"].is_null(), "what there is of it already");
    shown.printed(prints("one\n", "tw", 4));
    shown.is_read("Output text: one\ntw");
    // The next is asked for from the line that was not whole on.
    let next = &shown.asks()[1];
    assert_eq!(
        next["after"],
        json!({ "from": 4, "seen": 6, "known": true })
    );
    shown.printed(prints("two\nthree\n", "", 14));
    shown.is_read("Output text: one\ntwo\nthree");
    // Its lines stay until its result was read, which then has their place.
    shown.app.holds(RESULT);
    shown.says(vec![runs(ended("one\ntwo\nthree\nfour\n"))]);
    shown.is_read("Output text: one\ntwo\nthree");
    assert!(!shown.reads("four"));
    shown
        .app
        .release(RESULT, Ok(result("one\ntwo\nthree\nfour\n")));
    settle(shown.cx);
    shown.is_read("Output text: one\ntwo\nthree\nfour");
    // Nothing is asked of a command that ended.
    let mut last = prints("", "", 14);
    last["over"] = true.into();
    shown.printed(last);
    let count = shown.asks().len();
    shown.passes(30);
    assert_eq!(shown.asks().len(), count);
    shown.is_read("Output text: one\ntwo\nthree\nfour");
}

#[gpui_kit::test]
fn a_command_is_read_only_while_it_shows(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    shown.app.holds(ASKS);
    shown.says(vec![runs(json!({}))]);
    shown.passes(4);
    shown.click(&part("tool:t"));
    shown.printed(prints("one\n", "", 4));
    // Closed, the ask on its way is the last.
    shown.click(&part("tool:t"));
    shown.printed(prints("two\n", "", 8));
    let count = shown.asks().len();
    shown.passes(30);
    assert_eq!(shown.asks().len(), count);
    // Opened again it has what it had at once, and goes on from there.
    shown.click(&part("tool:t"));
    shown.is_read("Output text: one\ntwo");
    assert_eq!(shown.asks().last().unwrap()["after"]["from"], 8);
    // Another chat lets go of it, and it is read anew as its chat shows again.
    shown.go("other");
    shown.printed(prints("three\n", "", 14));
    let count = shown.asks().len();
    shown.passes(30);
    assert_eq!(shown.asks().len(), count);
    shown.go(CHAT);
    assert!(shown.asks().len() > count);
}

#[gpui_kit::test]
fn a_command_nobody_can_watch_says_so(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.app.holds(ASKS);
    let goes_on = |ms: u64| json!({ "elapsedMs": ms, "revision": 1 + ms });
    shown.says(vec![runs(goes_on(1000))]);
    shown.click(&part("tool:t"));
    let late = "What it prints comes once it ends.";
    assert!(!shown.reads(late), "its computer has yet to say");
    // Claude Code says after some seconds where one prints.
    shown.printed(unknown());
    assert!(!shown.reads(late), "it may come yet");
    shown.says(vec![runs(goes_on(12_000))]);
    shown.is_read(late);
    shown.printed(prints("", "", 0));
    shown.is_read("Nothing printed yet.");
    assert!(!shown.reads(late));
    shown.printed(prints("one\n", "", 4));
    shown.is_read("Output text: one");
    assert!(!shown.reads("Nothing printed yet."));
    // A computer of an earlier release has no such answer, and is asked once.
    let slow = json!({ "detail": "Wait for it", "elapsedMs": 60_000 });
    shown.says(vec![tool(command("other", "npm run other", slow))]);
    shown.click(&part("tool:other"));
    let count = shown.asks().len();
    let own = |asked: &Value| asked["toolId"] == "other";
    let of = shown.asks().iter().filter(|asked| own(asked)).count();
    assert_eq!(of, 1);
    // The first ask that waits is the first command's.
    shown.printed(prints("two\n", "", 8));
    shown.app.release(ASKS, Err("Unknown request.".into()));
    settle(shown.cx);
    shown.is_read(late);
    shown.passes(10);
    let of = shown.asks().iter().filter(|asked| own(asked)).count();
    assert_eq!(of, 1, "{count} asks before");
}

#[gpui_kit::test]
fn a_command_in_the_background_shows_what_it_prints_too(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let launch = "Command running in background with ID: b1.";
    let aside = |more| {
        let own = json!({ "background": true, "revision": 2,
            "output": { "lines": 1, "bytes": launch.len() } });
        runs(with(own, more))
    };
    shown
        .app
        .answers(RESULT, move |_| Ok(result("Ready.\nBye.\n")));
    shown
        .app
        .answers(ASKS, |_| Ok(prints("Listening.\n", "", 11)));
    shown.says(vec![aside(json!({}))]);
    shown.click(&part("tool:t"));
    shown.is_read("Running in the background.");
    shown.is_read("Output text: Listening.");
    // Once it ended its result is read, which is another than its launch had.
    shown.says(vec![aside(json!({ "status": "complete", "revision": 3,
        "output": { "lines": 2, "bytes": 12, "exitCode": 0 } }))]);
    shown.is_read("Output text: Ready.\nBye.");
    shown.is_read("Ran in the background.");
}

#[gpui_kit::test]
fn what_nobody_knows_of_work_beside_a_reply_is_asked_once(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let launch = "Command running in background with ID: b1.";
    shown.app.answers(RESULT, move |_| Ok(result(launch)));
    shown.app.answers(ASKS, |_| Ok(unknown()));
    shown.says(vec![runs(json!({ "background": true, "revision": 2,
        "output": { "lines": 1, "bytes": launch.len() } }))]);
    shown.click(&part("tool:t"));
    shown.is_read(launch);
    shown.passes(30);
    assert_eq!(shown.asks().len(), 1);
}

#[gpui_kit::test]
fn read_as_it_happens_a_command_shows_the_end_of_what_it_prints(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let lines: String = (1..=9).map(|at| format!("line {at}\n")).collect();
    let printed = lines.clone();
    shown
        .app
        .answers(ASKS, move |_| Ok(prints(&printed, "", printed.len())));
    shown.says(vec![runs(json!({}))]);
    shown.is_read("line 5\nline 6\nline 7\nline 8\nline 9");
    assert!(!shown.reads("line 4"));
    // What only reads is not for the chat's reader.
    let looks = tool(command("look", "cat notes.txt", json!({})));
    shown.says(vec![runs(ended(&lines)), looks]);
    let of = |asked: &Value| asked["toolId"] == "look";
    assert!(!shown.asks().iter().any(of));
}

#[gpui_kit::test]
fn a_long_output_stays_at_its_end_until_its_reader_scrolls_up(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.app.holds(ASKS);
    shown.says(vec![runs(json!({}))]);
    shown.click(&part("tool:t"));
    let lines = |from: usize, to: usize| -> String {
        (from..to).map(|at| format!("row {at};\n")).collect()
    };
    let mut told = lines(0, 60);
    shown.printed(prints(&told, "", told.len()));
    assert!(shown.draws(59) && !shown.draws(0));
    let more = lines(60, 90);
    told.push_str(&more);
    shown.printed(prints(&more, "", told.len()));
    assert!(shown.draws(89) && !shown.draws(59));
    // Whoever reads further up stays there, whatever comes.
    let boxed = part("in/t/output/held");
    testing::wheel(&boxed, -200., shown.cx);
    assert!(!shown.draws(89));
    let more = lines(90, 95);
    told.push_str(&more);
    shown.printed(prints(&more, "", told.len()));
    assert!(shown.draws(78) && !shown.draws(94));
    // Back at its end, it goes on with it.
    testing::wheel(&boxed, 5000., shown.cx);
    assert!(shown.draws(94));
    let more = lines(95, 99);
    told.push_str(&more);
    shown.printed(prints(&more, "", told.len()));
    assert!(shown.draws(98));
    // Its result has its place, and its reader theirs.
    let all = told.clone();
    shown.app.answers(RESULT, move |_| Ok(result(&all)));
    shown.says(vec![runs(ended(&told))]);
    assert!(shown.draws(98) && !shown.draws(0));
    shown.is_read("Show all 99 lines");
}

/// As its reader opens the command the agent is on, at the end of a chat that follows it.
#[gpui_kit::test]
fn a_chat_goes_on_with_the_command_opened_at_its_end(cx: &mut TestAppContext) {
    let before = "What was said before.\n\n".repeat(80);
    let earlier = json!({ "id": "earlier", "runId": "earlier" });
    let earlier = reply("complete", vec![answer(&before)], earlier);
    let running = reply("running", vec![], json!({}));
    let mut shown = open(vec![asked("first"), earlier, asked("ask"), running], cx);
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    shown.app.holds(ASKS);
    shown.says(vec![runs(json!({}))]);
    shown.passes(4);
    shown.click(&part("tool:t"));
    let mut told = String::new();
    // Whether the last of the lines comes into sight, for which the chat moves on slowly.
    let mut prints_to = |shown: &mut Shown, from: usize, to: usize| {
        let more: String = (from..to).map(|at| format!("row {at};\n")).collect();
        told.push_str(&more);
        shown.printed(prints(&more, "", told.len()));
        (0..20).any(|_| {
            shown.passes(0);
            shown.draws(to - 1)
        })
    };
    assert!(prints_to(&mut shown, 0, 12), "its first lines");
    assert!(
        prints_to(&mut shown, 12, 17),
        "and those it prints further on"
    );
    // Its reader goes up, and stays there.
    testing::wheel(&part("tool:t"), -400., shown.cx);
    assert!(!shown.draws(16));
    assert!(!prints_to(&mut shown, 17, 60));
}

#[gpui_kit::test]
fn a_command_that_was_stopped_keeps_what_was_seen_of_it(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.app.answers(ASKS, |_| Ok(prints("half\n", "", 5)));
    shown.says(vec![runs(json!({}))]);
    shown.click(&part("tool:t"));
    shown.is_read("Output text: half");
    shown.ends("cancelled");
    if !shown.has(&part("tool:t")) {
        shown.click(&part("history"));
    }
    shown.is_read("Output text: half");
    assert!(!shown.reads("Its output was not recorded."));
}

/// The squares a chat shows for tests: of those that passed how many are in the color of work and how many in that of what
/// went well, how many failed and how many are to come. Of one on its way from one color to another none counts.
fn squares(cx: &mut VisualTestContext) -> [usize; 4] {
    let look = cx.update(|_, cx| cx.look());
    let mixed = |color: [f32; 3], share: f32| {
        let ground = gpui_kit::Rgba::from(look.bg);
        let ground = [ground.r, ground.g, ground.b].map(|own| own * 255.);
        [0, 1, 2].map(|at| color[at] * share + ground[at] * (1. - share))
    };
    let whole = |color: gpui_kit::Hsla| {
        let own = gpui_kit::Rgba::from(color);
        [own.r, own.g, own.b].map(|own| own * 255.)
    };
    let kinds = [
        mixed([142., 189., 245.], 0.84),
        mixed(whole(look.success), 0.78),
        whole(look.danger_solid),
        whole(look.surface_3),
    ];
    cx.update(|window, _| {
        let (mut count, mut known) = ([0; 4], Vec::new());
        for quad in &window.rendered_scene().quads {
            let side = quad
                .bounds
                .size
                .map(|own| own.as_f32() / window.scale_factor());
            let Some(color) = quad.background.as_solid().map(whole) else {
                continue;
            };
            let is = |kind: &[f32; 3]| (0..3).all(|at| (kind[at] - color[at]).abs() < 1.);
            // In a box with round corners it is drawn in several parts.
            if (side.width, side.height) == (11., 11.)
                && let Some(at) = kinds.iter().position(is)
                && !known.contains(&quad.bounds)
            {
                count[at] += 1;
                known.push(quad.bounds);
            }
        }
        count
    })
}

/// They are blue while they run and green once they are over, each at its place, whether its reader has what commands print
/// shown as it comes or not.
#[gpui_kit::test]
fn tests_come_in_one_by_one_and_turn_green_as_they_are_over(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    shown.app.holds(ASKS);
    shown.app.holds(RESULT);
    let tests = |more: Value| tool(command("t", "cargo test", more));
    shown.says(vec![tests(json!({}))]);
    shown.passes(4);
    assert_eq!(shown.asks().len(), 1, "they show without a press");
    assert_eq!(squares(shown.cx), [0; 4]);
    let first = "running 5 tests\ntest a ... ok\ntest b ... FAILED\n";
    shown.printed(prints(first, "test c ...", first.len()));
    assert_eq!(squares(shown.cx), [1, 0, 1, 3]);
    for text in ["1 passed", "1 failed", "of 5"] {
        shown.is_read(text);
    }
    let more = "test c ... ok\n";
    shown.printed(prints(more, "test d ... ok", first.len() + more.len()));
    assert_eq!(squares(shown.cx), [3, 0, 1, 1]);
    // Once they are over they stay as they were seen until what was printed is read, and turn from there.
    let all = format!(
        "{first}{more}test d ... ok\ntest e ... ok\n\nfailures:\n\n---- b stdout ----\nthread 'b' panicked at \
         src/b.rs:4:5:\nexpected 2, got 3\n\ntest result: FAILED. 4 passed; 1 failed; 0 ignored"
    );
    shown.says(vec![tests(ended(&all))]);
    assert_eq!(squares(shown.cx), [3, 0, 1, 1]);
    shown.app.release(RESULT, Ok(result(&all)));
    for _ in 0..5 {
        shown.cx.executor().advance_clock(Duration::from_millis(50));
        shown.cx.run_until_parked();
        shown.cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
    }
    assert_eq!(squares(shown.cx), [0, 0, 1, 0], "on their way");
    settle(shown.cx);
    assert_eq!(squares(shown.cx), [0, 4, 1, 0]);
    shown.is_read("4 passed");
    shown.is_read("✗ b");
    assert!(!shown.reads("of 5"));
}

/// What a runner does not say shows nothing, and another command is read by nobody who did not open it.
#[gpui_kit::test]
fn only_tests_are_counted(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    shown.app.holds(ASKS);
    shown.says(vec![runs(json!({}))]);
    shown.passes(4);
    assert!(shown.asks().is_empty());
    shown.says(vec![tool(command("own", "npm test", json!({})))]);
    let quiet = "> studio@1.0.0 test\n> vitest run\n\n";
    shown.printed(prints(quiet, "", quiet.len()));
    assert_eq!(squares(shown.cx), [0; 4]);
    assert!(!shown.reads("passed"));
    let told = " ✓ src/a.test.ts (12 tests) 34ms\n";
    shown.printed(prints(told, "", quiet.len() + told.len()));
    assert_eq!(squares(shown.cx), [12, 0, 0, 0]);
    shown.is_read("12 passed");
}
