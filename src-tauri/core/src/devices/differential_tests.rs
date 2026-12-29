//! The window's rules for the events a relay request keeps and this module's, on the same events in
//! the same order (docs/decisions/one-core.md): each case of a file holds the events a request
//! kept, the next one and what `retainRunEvent` (src/lib/activity.ts) kept then, or with `follows`
//! the next event of the case before it. `node scripts/job-event-cases.mjs <file.jsonl>` records
//! those the window's unit tests keep, then every event those tests apply to a reply, one after the
//! other, as a long reply reports them; then `JOB_EVENT_CASES=<file.jsonl> cargo test -p
//! agent-studio-core devices::differential -- --ignored`.
use super::events::retain;
use crate::relay_sync::json::same;
use serde_json::Value;
use std::io::BufRead;

#[test]
#[ignore = "Opt-in: compares the window's recorded cases (JOB_EVENT_CASES) with this module"]
fn the_window_and_the_app_keep_a_request_s_events_alike() {
    let Ok(path) = std::env::var("JOB_EVENT_CASES") else {
        eprintln!("JOB_EVENT_CASES names no file of cases");
        return;
    };
    let cases = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let (mut alike, mut differ) = (0usize, 0usize);
    let mut kept: Vec<Value> = Vec::new();
    for (number, line) in cases.lines().enumerate() {
        let case: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if let Some(before) = case.get("before").and_then(Value::as_array) {
            kept = before.clone();
        }
        retain(&mut kept, &case["event"]);
        let after = case["after"].as_array().unwrap();
        // A case that follows the one before it tells the kinds and numbers it kept, and the event
        // in the place the last one went.
        let fits = match case.get("at") {
            None => same(&Value::Array(kept.clone()), &case["after"]),
            Some(at) => {
                let at = at.as_u64().map(|at| at as usize);
                kept.len() == case["length"].as_u64().unwrap() as usize
                    && after
                        .first()
                        .is_none_or(|event| same(&kept[at.unwrap()], event))
            }
        };
        if fits {
            alike += 1;
            continue;
        }
        differ += 1;
        if differ <= 5 {
            eprintln!("line {}: {}", number + 1, case["event"]);
        }
    }
    eprintln!("{alike} events kept alike, {differ} otherwise");
    assert!(alike > 0, "the file holds cases");
    assert_eq!(differ, 0, "the app keeps events otherwise than the window");
}
