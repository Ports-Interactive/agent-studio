//! Run snapshots from the original window reducers through the same Rust
//! state machine on native and Wasm. All inputs are synthetic.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use studio_alerts::{Signals, Tracker};
use studio_domain::Chat;

#[derive(Deserialize)]
struct Trace {
    label: String,
    start: u64,
    changes: Vec<Snapshot>,
}
#[derive(Deserialize)]
struct Snapshot {
    now: u64,
    chats: Vec<Chat>,
    open: Option<String>,
    foreground: bool,
    single: bool,
    hidden: Vec<String>,
    assistants: Vec<String>,
    checking: Vec<String>,
    monitored: Vec<String>,
    comparisons: Vec<Value>,
    jobs: HashMap<String, String>,
    expected: Value,
}
impl Snapshot {
    fn observe(&self, tracker: &mut Tracker) -> Value {
        let signals = Signals {
            open: self.open.as_deref(),
            foreground: self.foreground,
            single: self.single,
            hidden: self.hidden.iter().map(String::as_str).collect(),
            assistants: self.assistants.iter().map(String::as_str).collect(),
            checking: self.checking.iter().map(String::as_str).collect(),
            monitored: self.monitored.iter().map(String::as_str).collect(),
            comparisons: &self.comparisons,
            run_status: self
                .jobs
                .iter()
                .map(|(id, status)| (id.as_str(), status.as_str()))
                .collect(),
            ..Default::default()
        };
        let result = tracker.observe(&self.chats, &signals, self.now);
        json!({"alerts":result.notices,"pending":result.pending,"unread":tracker.unread()})
    }
}

pub fn compare(bytes: &[u8]) -> Result<u32, String> {
    let traces: Vec<Trace> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut count = 0;
    for trace in traces {
        let mut tracker = Tracker::new(trace.start);
        for (index, step) in trace.changes.iter().enumerate() {
            let result = step.observe(&mut tracker);
            if result != step.expected {
                return Err(format!(
                    "{} at step {index}\n1.x {}\nRust {result}",
                    trace.label, step.expected
                ));
            }
            count += 1;
        }
    }
    Ok(count)
}
