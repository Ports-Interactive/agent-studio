//! The window's rules for what a reply's events do to its message and this module's, on the same
//! messages and events (docs/decisions/one-core.md): each case of a file holds a message as it was,
//! an event, what `applyRunEvent` (src/lib/activity.ts) answered and the message it left.
//! `node scripts/reply-record-cases.mjs <file.jsonl>` records those the window's unit tests apply;
//! then `REPLY_RECORD_CASES=<file.jsonl> cargo test -p agent-studio-core
//! reply_record::differential -- --ignored`. `REPLY_RECORD_DIFFERENCES` names a file for the cases
//! that differ, each with what this module gave.
use super::apply::{apply, Applied, Places};
use crate::relay_sync::json::same;
use serde_json::Value;
use std::io::{BufRead, Write};

#[test]
#[ignore = "Opt-in: compares the window's recorded cases (REPLY_RECORD_CASES) with this module"]
fn the_window_and_the_app_apply_a_reply_s_events_alike() {
    let Ok(path) = std::env::var("REPLY_RECORD_CASES") else {
        eprintln!("REPLY_RECORD_CASES names no file of cases");
        return;
    };
    let cases = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut differences = std::env::var("REPLY_RECORD_DIFFERENCES")
        .ok()
        .map(|path| std::fs::File::create(path).unwrap());
    let (mut alike, mut differ) = (0usize, 0usize);
    for (number, line) in cases.lines().enumerate() {
        let line = line.unwrap();
        if line.is_empty() || line == r#"{"skipped":true}"# {
            continue;
        }
        let case: Value = serde_json::from_str(&line).unwrap();
        let Value::Object(mut message) = case["before"].clone() else {
            continue;
        };
        let applied = apply(&mut message, &mut Places::default(), &case["event"]);
        let message = Value::Object(message);
        let clock = case["answer"] == "clock";
        if same(&message, &case["after"]) && (applied == Applied::Clock) == clock {
            alike += 1;
            continue;
        }
        differ += 1;
        if let Some(file) = &mut differences {
            let difference = serde_json::json!({
                "line": number + 1,
                "event": case["event"],
                "window": {"answer": case["answer"], "message": case["after"]},
                "app": {"applied": format!("{applied:?}"), "message": message},
                "before": case["before"],
            });
            writeln!(file, "{difference}").unwrap();
        }
    }
    eprintln!("{alike} events applied alike, {differ} otherwise");
    assert!(alike > 0, "the file holds cases");
    assert_eq!(
        differ, 0,
        "the app applies events otherwise than the window"
    );
}
