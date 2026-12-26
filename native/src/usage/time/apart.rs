//! Tells what a reply read apart from its commands and tools where its computer did not yet
//! (`tellReading` in src/lib/time-report.ts): the ledgers of replies from before 2026-12-26, whose
//! version is the first, count a command that only looks as a command and a read as a tool. How much of
//! the two was reading is told by the times the reply's own calls took. What was saved stays as it is.
use super::reading::WAITS;
use crate::model::{ActivityStatus, Category, Message, Timeline, Tool};
use gpui_kit::SharedString;

/// A call of the reply's own agent that ended.
struct Own {
    /// It ran a command, whose time counted as that and not as a tool's.
    command: bool,
    reads: bool,
    ms: u64,
    /// When it began, where that is known.
    start: Option<u64>,
}

impl Own {
    fn of(tool: &Tool) -> Option<Self> {
        let counts = !matches!(tool.category, Category::Agent | Category::Hook)
            && tool.background != Some(true)
            && tool.status != ActivityStatus::Running
            && tool.parent_id.as_deref().is_none_or(str::is_empty)
            && !WAITS.contains(&tool.name.as_ref());
        let elapsed = tool.elapsed_ms.filter(|_| counts)?;
        // Until it ran, the model wrote it and the calls before it in its message ran.
        let wrote = tool.write_ms.unwrap_or(0).min(elapsed);
        let before = wrote + tool.wait_ms.unwrap_or(0).min(elapsed - wrote);
        Some(Self {
            command: tool.command_run == Some(true),
            reads: tool.act().is_some(),
            ms: elapsed - before,
            start: tool.start_ms.map(|start| start + before),
        })
    }
}

/// Has `message` tell its time with what it read apart (`Message::time`).
pub fn tell_reading(message: &mut Message) {
    let old = |message: &Message| {
        let ledger = message.time_spent.as_deref();
        !message.is_running() && ledger.is_some_and(|ledger| ledger.version < 2)
    };
    if !old(message) {
        return;
    }
    let calls: Vec<Own> = message.tools().filter_map(Own::of).collect();
    let mut told = message.time_spent.clone().unwrap_or_default();
    let mut reading = 0;
    for (kind, command) in [("commands", true), ("tools", false)] {
        let of = |reads: bool| {
            let calls = calls.iter().filter(|call| call.command == command);
            let calls = calls.filter(|call| call.reads || !reads);
            calls.map(|call| call.ms).sum::<u64>() as f64
        };
        let (all, read) = (of(false), of(true));
        let Some(ms) = told.spent.get_mut(kind).filter(|ms| **ms > 0 && read > 0.) else {
            continue;
        };
        let own = ((*ms as f64 * read / all).round() as u64).min(*ms);
        *ms -= own;
        reading += own;
    }
    if reading == 0 {
        return;
    }
    told.spent.retain(|_, ms| *ms > 0);
    *told.spent.entry("reading".into()).or_default() += reading;
    if let Some(timeline) = &mut told.timeline {
        tell(timeline, &calls);
    }
    message.time_told = Some(told);
}

/// A stretch goes to reading where that took more of it than the other calls did.
fn tell(timeline: &mut Timeline, calls: &[Own]) {
    let runs = timeline.runs.as_chunks::<2>().0;
    let mut ends: Vec<u64> = Vec::with_capacity(runs.len());
    for [_, ms] in runs {
        ends.push(ends.last().unwrap_or(&0) + ms);
    }
    let mut told = vec![(0, 0); ends.len()];
    for call in calls {
        let Some(from) = call.start else { continue };
        let to = from + call.ms;
        for at in ends.partition_point(|end| *end <= from)..ends.len() {
            let begins = if at == 0 { 0 } else { ends[at - 1] };
            if begins >= to {
                break;
            }
            let over = to.min(ends[at]) - from.max(begins);
            let (read, other) = &mut told[at];
            *(if call.reads { read } else { other }) += over;
        }
    }
    let place = |kinds: &[SharedString], name: &str| kinds.iter().position(|kind| kind == name);
    let of = ["commands", "tools"].map(|name| place(&timeline.kinds, name));
    let reading = place(&timeline.kinds, "reading").unwrap_or(timeline.kinds.len());
    let mut found = false;
    for (run, (read, other)) in timeline.runs.as_chunks_mut::<2>().0.iter_mut().zip(told) {
        if read > other && of.contains(&Some(run[0] as usize)) {
            run[0] = reading as u64;
            found = true;
        }
    }
    if found && reading == timeline.kinds.len() {
        timeline.kinds.push("reading".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn ran(id: &str, command: &str, start: u64, took: u64) -> Value {
        json!({ "type": "activity", "text": "", "tool": { "id": id, "name": "Bash",
            "category": "tool", "status": "complete", "command": command, "commandRun": true,
            "startMs": start, "elapsedMs": took } })
    }

    fn reply(version: u64, status: &str) -> Message {
        serde_json::from_value(json!({
            "id": "r", "role": "assistant", "status": status, "createdAt": "",
            "blocks": [ran("a", "rg -n foo", 5_000, 1_000), ran("b", "npm test", 12_000, 6_000),
                ran("c", "cat a.rs", 18_000, 3_000)],
            "timeSpent": { "version": version, "revision": 1, "runId": "r",
                "spent": { "commands": 8_000, "thinking": 12_000 },
                "timeline": { "kinds": ["thinking", "commands"],
                    "runs": [0, 5_000, 1, 1_000, 0, 6_000, 1, 5_000, 0, 1_000, 1, 2_000] } },
        }))
        .unwrap()
    }

    #[test]
    fn the_calls_of_an_old_reply_tell_what_it_read() {
        let mut old = reply(1, "complete");
        tell_reading(&mut old);
        let time = old.time().unwrap();
        let spent: Vec<_> = time.spent.iter().map(|(kind, ms)| (&**kind, *ms)).collect();
        assert_eq!(
            spent,
            [
                ("commands", 4_800),
                ("reading", 3_200),
                ("thinking", 12_000)
            ]
        );
        let timeline = time.timeline.as_ref().unwrap();
        assert_eq!(timeline.kinds, ["thinking", "commands", "reading"]);
        let runs = [0, 5_000, 2, 1_000, 0, 6_000, 1, 5_000, 0, 1_000, 2, 2_000];
        assert_eq!(timeline.runs, runs);
        // What was saved of it stays, and so does what its computer tells by itself or has yet to tell.
        assert_eq!(old.time_spent, reply(1, "complete").time_spent);
        for (version, status) in [(2, "complete"), (1, "running")] {
            let mut own = reply(version, status);
            tell_reading(&mut own);
            assert_eq!(own.time_told, None);
        }
    }
}
