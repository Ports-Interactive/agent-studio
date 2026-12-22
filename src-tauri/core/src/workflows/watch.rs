//! Watch triggers and overlapping runs (docs/WORKFLOWS.md), as src/lib/workflow-watch.ts has them. A
//! Watch trigger runs a command every so often on the computer that runs its workflow's triggered
//! runs, reads the list of items it prints and starts a run for each item that is new or changed
//! since the last look. What it saw, the runs each trigger started and the events waiting for an
//! earlier run to end are kept on that computer (`Memory`, app data `workflows/triggers.json`), so
//! a restart compares with what it saw before and changes made while it was off still start runs.
//! The window kept that file until ticket 7 of docs/RUST-MIGRATION.md, so a version is written as it
//! wrote it, to the byte (`js::json`).
use super::{
    js,
    model::{self, Overlap, RunStatus, Slot},
    templates::value_at,
};
use crate::sends::places::Place;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

/// One item of a Watch trigger's list: its id, what tells that it changed, and the item.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub version: String,
    pub item: Value,
}

fn path_of(path: &str) -> Vec<&str> {
    let path = js::trim(path);
    if path.is_empty() {
        Vec::new()
    } else {
        path.split('.').collect()
    }
}
/// A value as an id: text and numbers, as written.
fn id_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => js::trim(text).to_owned(),
        Some(Value::Number(number)) => js::json_number(number),
        _ => String::new(),
    }
}
/// A value as text that only changes when the value does: objects with their keys sorted
/// (`stableText`).
pub fn stable_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        value => js::json(value),
    }
}

/// The items a command printed (`watchItems`), or what kept them from being read: a JSON list, one
/// JSON value a line, or the one list inside a JSON object. Each needs an id at `id_path`; its
/// version is the value at `version_path`, or the whole item. An id listed twice counts once, as
/// first listed. A lone object with an id of its own is one item.
pub fn items(stdout: &str, id_path: &str, version_path: &str) -> (Vec<Item>, Option<String>) {
    let parse = |text: &str| serde_json::from_str::<Value>(text).ok();
    let text = js::trim(stdout);
    if text.is_empty() {
        return (Vec::new(), None);
    }
    let path = path_of(id_path);
    let list: Option<Vec<Value>> = match parse(text) {
        Some(Value::Array(items)) => Some(items),
        Some(whole @ Value::Object(_)) => {
            if !id_of(value_at(Some(&whole), &path)).is_empty() {
                Some(vec![whole])
            } else {
                let fields = whole
                    .as_object()
                    .into_iter()
                    .flat_map(|whole| whole.values());
                let mut lists = fields.filter_map(Value::as_array);
                let first = lists.next().cloned();
                first.filter(|_| lists.next().is_none())
            }
        }
        Some(_) => None,
        None => js::lines(text)
            .filter(|line| !js::trim(line).is_empty())
            .map(parse)
            .collect(),
    };
    let Some(list) = list else {
        return (Vec::new(), Some("Its output is not a JSON list.".into()));
    };
    let mut ids = HashSet::new();
    let mut found = Vec::new();
    let mut missing = 0;
    for item in list {
        let id = id_of(value_at(Some(&item), &path));
        if id.is_empty() {
            missing += 1;
            continue;
        }
        if !ids.insert(id.clone()) {
            continue;
        }
        let version = path_of(version_path);
        let version = match value_at(Some(&item), &version) {
            None | Some(Value::Null) => String::new(),
            Some(version) => stable_text(version),
        };
        found.push(Item { id, version, item });
    }
    let problem = (missing > 0).then(|| {
        let what = if missing == 1 {
            "item has"
        } else {
            "items have"
        };
        let id = if id_path.is_empty() { "id" } else { id_path };
        format!("{missing} {what} no {id}.")
    });
    (found, problem)
}

/// What changed since the last look, `seen` (none the first time): items that are new or whose
/// version differs, each with the version it had before, empty for a new one (`watchChanges`). The
/// first look starts runs only for a trigger told to start them for items already listed.
pub fn changes<'a>(
    seen: Option<&BTreeMap<String, String>>,
    items: &'a [Item],
    initial: bool,
) -> Vec<(&'a Item, String)> {
    let Some(seen) = seen else {
        let listed = items.iter().filter(|_| initial);
        return listed.map(|item| (item, String::new())).collect();
    };
    items
        .iter()
        .filter(|item| seen.get(&item.id) != Some(&item.version))
        .map(|item| (item, seen.get(&item.id).cloned().unwrap_or_default()))
        .collect()
}

/// The settings of a Watch trigger that make it watch anew when they change (`watchSignature`).
pub fn signature(watch: &model::Watch) -> String {
    let place = watch.location.clone().unwrap_or_default();
    let Place {
        environment_id,
        path,
        ..
    } = place;
    js::json(&json!([
        environment_id,
        path,
        watch.shell.word(),
        watch.script,
        watch.id,
        watch.version
    ]))
}

/// What a Watch trigger saw last.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    /// The version of each item listed at the last look, by id, under the settings `signature`
    /// names: what the next look compares with.
    pub seen: BTreeMap<String, String>,
    pub signature: String,
    /// The last look, the settings it used, how many items it read and why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked_with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub run_id: String,
    pub at: String,
}

/// What an event hands the run it starts.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Handed {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

/// An event waiting for the run its trigger started before to end.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    /// `<workflow>:<trigger step>:<item>`, the runs that go one at a time.
    pub track: String,
    pub definition_id: String,
    pub node_id: String,
    pub run_id: String,
    pub trigger: Handed,
    /// Who its run says started it (`Actor`), as written.
    pub actor: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Slot>,
    pub at: String,
}

/// What this computer keeps of its triggers.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Memory {
    version: u64,
    /// By `<workflow>:<trigger step>`.
    pub watches: BTreeMap<String, Watched>,
    /// The run each trigger, and item, started last, by track.
    pub runs: BTreeMap<String, Started>,
    pub queue: Vec<Queued>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            version: 1,
            watches: BTreeMap::new(),
            runs: BTreeMap::new(),
            queue: Vec::new(),
        }
    }
}

impl Memory {
    /// What the file held, or nothing: unreadable memory starts afresh, and watches look again as
    /// when they began.
    pub fn read(text: Option<&str>) -> Self {
        text.and_then(|text| serde_json::from_str(text).ok())
            .and_then(|saved: Value| model::document("memory", &saved).ok())
            .unwrap_or_default()
    }
}

/// The runs of one trigger, or of one item of a Watch trigger, that go one at a time (`trackOf`).
pub fn track_of(definition: &str, node: &str, item: &str) -> String {
    format!("{definition}:{node}:{item}")
}

/// Whether a run a trigger started last still goes on: by its state, or, before the store lists it,
/// for the two minutes after it was started (`stillGoing`).
pub fn still_going(started: &Started, listed: Option<Option<RunStatus>>, now: i64) -> bool {
    match listed {
        Some(status) => status.is_some_and(RunStatus::active),
        None => js::parse_date(&started.at).is_some_and(|at| now - at < 120_000),
    }
}

/// What an overlapping event does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Start,
    Queue,
    Skip,
}

/// What an overlapping event does: start its run, wait for the earlier one, or start none
/// (`overlapVerdict`).
pub fn verdict(overlap: Overlap, going: bool, waiting: bool) -> Verdict {
    match overlap {
        Overlap::Parallel => Verdict::Start,
        // Events already waiting keep their order.
        Overlap::Queue if going || waiting => Verdict::Queue,
        Overlap::Skip if going => Verdict::Skip,
        _ => Verdict::Start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_s_output_is_read_as_its_items() {
        let ids = |text: &str| {
            let (items, problem) = items(text, "id", "");
            let ids: Vec<String> = items.into_iter().map(|item| item.id).collect();
            (ids.join(","), problem.unwrap_or_default())
        };
        assert_eq!(ids(r#"[{"id": 1}, {"id": "b"}, {"id": 1}]"#).0, "1,b");
        assert_eq!(ids("{\"id\": 1}\n{\"id\": 2}\r\n").0, "1,2");
        assert_eq!(ids(r#"{"items": [{"id": 3}], "count": 1}"#).0, "3");
        // A lone object with an id of its own is one item.
        assert_eq!(ids(r#"{"id": 9, "labels": ["a"]}"#).0, "9");
        assert_eq!(ids("  "), (String::new(), String::new()));
        assert_eq!(ids("nope").1, "Its output is not a JSON list.");
        assert_eq!(ids("5").1, "Its output is not a JSON list.");
        assert_eq!(
            ids(r#"[{"id": 1}, {}]"#),
            ("1".into(), "1 item has no id.".into())
        );
        let (found, _) = items(r#"[{"n": {"id": 1}, "b": 2, "a": [1.0]}]"#, "n.id", "");
        assert_eq!(found[0].version, r#"{"a":[1],"b":2,"n":{"id":1}}"#);
        let (found, _) = items(r#"[{"id": 1, "at": "x"}, {"id": 2}]"#, "id", "at");
        assert_eq!(
            (found[0].version.as_str(), found[1].version.as_str()),
            ("x", "")
        );
    }

    #[test]
    fn items_that_are_new_or_changed_start_runs() {
        let (items, _) = items(r#"[{"id":"a","v":1},{"id":"b","v":1}]"#, "id", "v");
        assert!(changes(None, &items, false).is_empty());
        assert_eq!(changes(None, &items, true).len(), 2);
        let seen = BTreeMap::from([("a".to_string(), "1".to_string()), ("b".into(), "0".into())]);
        let changed = changes(Some(&seen), &items, false);
        assert_eq!(changed.len(), 1);
        assert_eq!(
            (changed[0].0.id.as_str(), changed[0].1.as_str()),
            ("b", "0")
        );
    }

    #[test]
    fn a_memory_the_window_wrote_is_read_and_written_alike() {
        let text = r#"{"version":1,"watches":{"d:n":{"seen":{"a":"1"},"signature":"[\"\",\"\",\"bash\",\"x\",\"id\",\"\"]","checkedAt":"t","items":1}},"runs":{"d:n:a":{"runId":"r","at":"t"}},"queue":[{"track":"d:n:a","definitionId":"d","nodeId":"n","runId":"r","trigger":{"kind":"watch","payload":null},"actor":{"kind":"trigger","nodeId":"n","trigger":"watch"},"at":"t"}]}"#;
        let memory = Memory::read(Some(text));
        assert_eq!(memory.watches["d:n"].seen["a"], "1");
        assert_eq!(memory.queue.len(), 1);
        assert_eq!(Memory::read(Some("{")), Memory::default());
        assert_eq!(
            Memory::read(Some(&serde_json::to_string(&memory).unwrap())),
            memory
        );
    }

    #[test]
    fn overlapping_runs_start_wait_or_are_skipped() {
        assert_eq!(verdict(Overlap::Parallel, true, true), Verdict::Start);
        assert_eq!(verdict(Overlap::Queue, false, true), Verdict::Queue);
        assert_eq!(verdict(Overlap::Queue, false, false), Verdict::Start);
        assert_eq!(verdict(Overlap::Skip, true, false), Verdict::Skip);
        assert_eq!(verdict(Overlap::Skip, false, true), Verdict::Start);
        let started = Started {
            run_id: "r".into(),
            at: js::iso(1_000_000),
        };
        assert!(still_going(&started, None, 1_100_000));
        assert!(!still_going(&started, None, 1_130_000));
        assert!(still_going(
            &started,
            Some(Some(RunStatus::Paused)),
            9_000_000
        ));
        assert!(!still_going(
            &started,
            Some(Some(RunStatus::Failed)),
            1_000_000
        ));
    }
}
