//! How long the window's thread takes over a reply longer than anybody's, 15,000 blocks of calls,
//! comments and reasoning: as it opens, as it reports more, as its reader opens its work, and once it
//! ended. Run by hand, since the numbers are the computer's:
//! `cargo test --lib --features pictures,checks -- work::measures --ignored --nocapture`.
use super::pieces;
use crate::{
    chat::{
        Of,
        measures::{Bench, say},
    },
    model::{HasModel, Place},
};
use gpui_kit::SharedString;
use serde_json::{Value, json};
use std::time::Instant;

const BLOCKS: usize = 15_000;
const RUN: &str = "run";

fn call(id: usize, revision: u64, status: &str) -> Value {
    let more = match id % 5 {
        0 => json!({ "name": "Edit", "operation": "edit",
            "path": format!("C:\\studio\\src\\module_{}.rs", id % 400) }),
        1 => json!({ "name": "Grep", "operation": "grep", "query": format!("fn part_{id}") }),
        2 => json!({ "name": "Run command", "operation": "command", "commandRun": true,
            "command": format!("cargo test --lib module_{}", id % 90), "shell": "bash",
            "output": { "lines": 40, "bytes": 2400, "exitCode": 0 } }),
        _ => json!({ "name": "Read", "operation": "read",
            "path": format!("C:\\studio\\src\\module_{}.rs", id % 700) }),
    };
    let mut call = json!({ "id": format!("call-{id}"), "revision": revision, "category": "tool",
        "status": status, "facts": [{ "label": "Lines read", "value": "120" }], "sources": [],
        "agents": [], "elapsedMs": 900 });
    let more = more.as_object().cloned().unwrap();
    call.as_object_mut().unwrap().extend(more);
    call
}

/// A chat with a reply of `BLOCKS` blocks: groups of `long` calls with something said between them.
fn chat(id: &str, status: &str, long: usize) -> Value {
    let block = |at: usize| {
        if at % (long + 1) == long {
            return match at % 2 {
                0 => json!({ "type": "reasoning", "id": format!("r{at}"), "revision": 1,
                    "text": "The module reads its size too early.", "truncated": false }),
                _ => json!({ "type": "activity", "text": "I will read the next module.",
                    "progress": { "id": format!("p{at}"), "revision": 1 } }),
            };
        }
        let call = call(at, 1, "complete");
        json!({ "type": "activity", "text": call["name"], "tool": call })
    };
    let edits: Vec<Value> = (0..BLOCKS)
        .filter(|at| at % 5 == 0 && at % (long + 1) != long)
        .map(|at| {
            json!({ "id": format!("call-{at}"), "files": [{ "kind": "modified",
                "path": format!("C:\\studio\\src\\module_{}.rs", at % 400),
                "hunks": [{ "oldStart": 10, "oldLines": 2, "newStart": 10, "newLines": 3,
                    "lines": [" a", "-b", "+c", "+d"] }] }] })
        })
        .collect();
    json!({
        "id": id, "title": id, "createdAt": "2026-12-22T09:00:00.000Z",
        "updatedAt": "2026-12-22T09:00:00.000Z", "settings": { "provider": "claude" },
        "messages": [
            { "id": format!("{id}-asks"), "role": "user", "status": "complete",
                "createdAt": "2026-12-22T09:00:00.000Z",
                "blocks": [{ "type": "markdown", "text": "Rework every module" }] },
            { "id": format!("{id}-reply"), "role": "assistant", "status": status, "runId": RUN,
                "createdAt": "2026-12-22T09:00:00.000Z",
                "settings": { "provider": "claude", "model": "opus" },
                "fileChanges": { "revision": 1, "edits": edits },
                "blocks": (0..BLOCKS).map(block).collect::<Vec<_>>() },
        ],
    })
}

/// Has the reply of `chat` send `sent` comparisons on its way, all through its work. A comment places
/// every second of them, and the others stand below their calls.
fn sends(chat: &mut Value, sent: usize) {
    let reply = &mut chat["messages"][1];
    let groups = (0..sent).map(|number| {
        let (id, at) = (format!("pair-{number}"), number * (BLOCKS / sent));
        reply["blocks"][at] = json!({ "type": "activity", "text": "compare_files", "tool": {
            "id": format!("claude:{id}"), "name": "mcp__agent_studio__compare_files", "revision": 1,
            "category": "tool", "status": "complete" } });
        if number % 2 == 1 {
            let text = format!("Round {number}:\n\n<!-- files:{id} -->\n\nThe next one begins.");
            reply["blocks"][at + 1] = json!({ "type": "activity", "text": text,
                "progress": { "id": format!("round-{number}"), "revision": 1 } });
        }
        let file = |index: usize| {
            json!({ "index": index, "name": format!("{id}-{index}.png"), "mediaType": "image/png",
                "bytes": 4000, "width": 960, "height": 640 })
        };
        json!({ "id": id, "revision": 1, "runId": RUN, "toolId": id, "compare": true,
            "caption": format!("Round {number}"), "files": [file(0), file(1)] })
    });
    let groups: Vec<Value> = groups.collect();
    reply["sentFiles"] = groups.into();
}

fn of(id: &str, bench: &mut Bench) -> Of {
    let id = SharedString::from(id.to_owned());
    let chat = bench.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| workspace.hold(&id, cx))
    });
    Of {
        chat: chat.expect("the chat is there"),
        message: format!("{id}-reply").into(),
        chat_id: id,
        last: true,
        read_only: false,
    }
}

/// How long the pieces of the reply take, in milliseconds, and how many they are.
fn made(of: &Of, bench: &mut Bench) -> (f64, usize) {
    bench.update(|_, cx| {
        let began = Instant::now();
        let count = pieces(of, cx).len();
        (began.elapsed().as_secs_f64() * 1000., count)
    })
}

fn tell(what: &str, (took, count): (f64, usize)) {
    println!("{what:<44} {took:.2} ms, {count} pieces");
}

/// Has the reply report `count` events one after another, and answers how long its pieces took and the
/// frame after each.
fn reports(
    of: &Of,
    count: usize,
    bench: &mut Bench,
    event: impl Fn(usize) -> Value,
) -> [Vec<f64>; 2] {
    let mut times = [Vec::new(), Vec::new()];
    for at in 0..count {
        bench
            .app
            .says(RUN, vec![json!({ "kind": "tool", "tool": event(at) })]);
        bench.cx.run_until_parked();
        times[0].push(made(of, bench).0);
        times[1].push(bench.frame());
    }
    times
}

fn runs(long: usize, sent: usize) {
    println!("— {BLOCKS} blocks, {long} calls to a group, {sent} comparisons sent on the way");
    let live = json!([{ "runId": RUN, "conversationId": "long", "ended": false }]);
    let mut chat = chat("long", "running", long);
    if sent > 0 {
        sends(&mut chat, sent);
    }
    let workspace = json!({ "conversations": [chat], "answers": { "live_runs": live } });
    let mut bench = Bench::open(workspace, Place::NewChat);
    bench.frames(10);
    let of = of("long", &mut bench);
    tell("its pieces, made for the first time", made(&of, &mut bench));
    tell("and again with nothing new", made(&of, &mut bench));
    bench.go(Place::Chat("long".into()));
    println!("{:<44} {:.2} ms", "the chat's first frame", bench.frame());
    bench.frames(60);
    say("the chat, still", bench.frames(120));
    let begins = |at: usize| call(BLOCKS + at, 1, "running");
    let [pieces, frames] = reports(&of, 100, &mut bench, begins);
    say("pieces as a call begins", pieces);
    say("the frame after", frames);
    let goes_on = |at: usize| {
        let mut call = call(BLOCKS + 99, 2 + at as u64, "running");
        call["elapsedMs"] = json!(1000 * at);
        call
    };
    let [pieces, frames] = reports(&of, 100, &mut bench, goes_on);
    say("pieces as a call goes on", pieces);
    say("the frame after", frames);
    let ends = |at: usize| call(BLOCKS + at, 200, "complete");
    let [pieces, frames] = reports(&of, 100, &mut bench, ends);
    say("pieces as a call ends", pieces);
    say("the frame after", frames);
}

#[test]
#[ignore = "measures frames, whose numbers are the computer's"]
fn a_running_reply_of_15000_blocks() {
    runs(12, 0);
    runs(12, 40);
    runs(BLOCKS, 0);
}

#[test]
#[ignore = "measures frames, whose numbers are the computer's"]
fn work_history_of_15000_blocks() {
    for long in [12, BLOCKS] {
        println!("— ended, {BLOCKS} blocks, {long} calls to a group");
        let workspace = json!({ "conversations": [chat("long", "complete", long)] });
        let mut bench = Bench::open(workspace, Place::NewChat);
        bench.frames(10);
        let of = of("long", &mut bench);
        tell("its pieces while closed", made(&of, &mut bench));
        bench.go(Place::Chat("long".into()));
        println!("{:<44} {:.2} ms", "the chat's first frame", bench.frame());
        println!("{:<44} {:.2} ms", "its second", bench.frame());
        bench.frames(60);
        let lane: SharedString = "/history".into();
        let open = |name: &str, bench: &mut Bench| {
            let (of, name) = (of.clone(), SharedString::from(name.to_owned()));
            bench.update(|_, cx| super::opened::set_open(&of, &lane, &name, true, cx));
        };
        open("history", &mut bench);
        tell("its pieces once it is opened", made(&of, &mut bench));
        println!("{:<44} {:.2} ms", "the frame after", bench.frame());
        open("tools:call-0", &mut bench);
        tell(
            "its pieces with the first group open",
            made(&of, &mut bench),
        );
        println!("{:<44} {:.2} ms", "the frame after", bench.frame());
        open("tool:call-7", &mut bench);
        tell("its pieces with a call open in it", made(&of, &mut bench));
        println!("{:<44} {:.2} ms", "the frame after", bench.frame());
        let times = bench.scrolls(60, true);
        let mut slowest: Vec<usize> = (0..times.len()).collect();
        slowest.sort_by(|a, b| times[*b].total_cmp(&times[*a]));
        let slowest = slowest.iter().take(4);
        let slowest: Vec<String> = slowest
            .map(|at| format!("{at}: {:.1}", times[*at]))
            .collect();
        say("scrolling up through it", times);
        println!("{:<44} {}", "its slowest frames", slowest.join(", "));
    }
}
