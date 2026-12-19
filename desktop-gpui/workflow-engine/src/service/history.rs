//! Per-computer trigger history. Keep the current workspace at the top level to
//! interoperate with 1.x. Archive other bindings separately so reconnecting to a
//! different workspace cannot erase a queued event or run a foreign command.
use super::*;
use crate::store::{read_file, write_file};
use serde::{Deserialize, Serialize};

const FILE: &str = "triggers.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Observation {
    pub seen: BTreeMap<String, String>,
    pub signature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looked_with: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Started {
    pub run_id: String,
    pub at: String,
}

impl Started {
    pub fn active(&self, index: &WorkflowIndex, now: u64) -> bool {
        if let Some(s) = index.summaries.get(&self.run_id) {
            return s.active();
        }
        parse_time(&self.at).is_some_and(|at| now.saturating_sub(at) < 120_000)
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(
        default,
        deserialize_with = "crate::model::present_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub payload: Option<crate::WorkflowValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

impl Event {
    pub fn trigger(&self, node_id: &str) -> RunTrigger {
        RunTrigger {
            node_id: node_id.into(),
            kind: self.kind.clone(),
            text: self.text.clone(),
            payload: self.payload.clone(),
            key: self.key.clone(),
            previous: self.previous.clone(),
            headers: None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Queued {
    pub track: String,
    pub definition_id: String,
    pub node_id: String,
    pub run_id: String,
    pub trigger: Event,
    pub actor: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<ScheduleSlot>,
    pub at: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Record {
    pub watches: BTreeMap<String, Observation>,
    pub runs: BTreeMap<String, Started>,
    pub queue: Vec<Queued>,
    pub alert_receipts: HashSet<String>,
    #[serde(flatten)]
    extra: serde_json::Map<String, Value>,
}
impl Record {
    fn import(&mut self, old: Self) {
        self.alert_receipts.extend(old.alert_receipts);
        for (key, value) in old.watches {
            self.watches.entry(key).or_insert(value);
        }
        for (key, value) in old.runs {
            self.runs.entry(key).or_insert(value);
        }
        for job in old.queue {
            if !self.queue.iter().any(|j| j.run_id == job.run_id) {
                self.queue.push(job);
            }
        }
        for (key, value) in old.extra {
            self.extra.entry(key).or_insert(value);
        }
    }
    fn empty(&self) -> bool {
        self.watches.is_empty()
            && self.runs.is_empty()
            && self.queue.is_empty()
            && self.alert_receipts.is_empty()
            && self.extra.is_empty()
    }
}

// The top level retains 1.x keys. A flattened Record would force
// Serde to recursively buffer an entire queued Watch event before it
// reached its raw payload deserializer. Read those known fields directly.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryFile {
    version: u8,
    #[serde(default)]
    studio_scope: String,
    #[serde(default)]
    prior_scopes: BTreeMap<String, Record>,
    #[serde(default)]
    watches: BTreeMap<String, Observation>,
    #[serde(default)]
    runs: BTreeMap<String, Started>,
    #[serde(default)]
    queue: Vec<Queued>,
    #[serde(default)]
    alert_receipts: HashSet<String>,
    #[serde(flatten)]
    extra: serde_json::Map<String, Value>,
}
impl From<HistoryFile> for History {
    fn from(file: HistoryFile) -> Self {
        Self {
            version: file.version,
            studio_scope: file.studio_scope,
            prior_scopes: file.prior_scopes,
            record: Record {
                watches: file.watches,
                runs: file.runs,
                queue: file.queue,
                alert_receipts: file.alert_receipts,
                extra: file.extra,
            },
            dirty: false,
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "HistoryFile")]
pub(super) struct History {
    version: u8,
    #[serde(default)]
    studio_scope: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    prior_scopes: BTreeMap<String, Record>,
    #[serde(flatten)]
    pub record: Record,
    #[serde(skip)]
    pub dirty: bool,
}

impl History {
    pub async fn load(
        context: &Context,
        store: &WorkflowStore,
        migrated: bool,
    ) -> Result<Self, String> {
        let mut state = match read_file(&context.platform.client, FILE).await? {
            Some(data) => serde_json::from_str(&data)
                .map_err(|_| "The workflow trigger history is unreadable. The file was kept.")?,
            None => Self {
                version: 1,
                ..Default::default()
            },
        };
        if state.version != 1 {
            return Err("Unsupported workflow trigger history.".into());
        }
        let scope = store.relay().map_or_else(
            || "local".into(),
            |relay| {
                let b = relay.binding();
                derived_id(&format!(
                    "studio-workflow:{}:{}:{}",
                    b.origin, b.instance_id, b.workspace_id
                ))
            },
        );
        state.select(scope, migrated);
        Ok(state)
    }
    fn select(&mut self, scope: String, migrated: bool) {
        if self.studio_scope != scope {
            if !self.studio_scope.is_empty() {
                let old = std::mem::take(&mut self.record);
                if !old.empty() {
                    self.prior_scopes.insert(self.studio_scope.clone(), old);
                }
                self.record = self.prior_scopes.remove(&scope).unwrap_or_default();
            }
            self.studio_scope = scope;
            self.dirty = self.dirty || !self.record.empty() || !self.prior_scopes.is_empty();
        }
        if migrated
            && self.studio_scope != "local"
            && let Some(old) = self.prior_scopes.remove("local")
        {
            self.record.import(old);
            self.dirty = true;
        }
    }
    pub async fn save(&mut self, context: &Context) -> Result<(), String> {
        if self.dirty {
            write_file(&context.platform.client, FILE, self).await?;
            self.dirty = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_queued_json_null_does_not_turn_into_missing_data() {
        for (wire, present) in [
            (r#"{"kind":"watch","payload":null}"#, true),
            (r#"{"kind":"watch"}"#, false),
        ] {
            let event: Event = serde_json::from_str(wire).unwrap();
            assert_eq!(event.trigger("start").payload.is_some(), present);
            let restored = serde_json::to_value(&event).unwrap();
            assert_eq!(restored.get("payload").is_some(), present);
            if present {
                assert!(restored["payload"].is_null());
            }
        }
    }

    #[test]
    fn nested_watch_jobs_survive_restarting_in_another_private_workspace() {
        let branch = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
        let text = format!(
            r#"{{"version":1,"studioScope":"a","queue":[{{"track":"d:s:","definitionId":"d","nodeId":"s","runId":"r","trigger":{{"kind":"watch","payload":{branch}}},"actor":{{}},"at":"today"}}]}}"#
        );
        let mut initial: History = serde_json::from_str(&text).unwrap();
        let queued = initial.record.queue[0].trigger.clone();
        initial.select("b".into(), false);
        assert!(initial.record.queue.is_empty());
        let saved = serde_json::to_string(&initial).unwrap();
        let mut resumed: History = serde_json::from_str(&saved).unwrap();
        assert!(resumed.record.queue.is_empty());
        resumed.select("a".into(), false);
        assert_eq!(resumed.record.queue.len(), 1);
        assert_eq!(resumed.record.queue[0].trigger.payload, queued.payload);
        assert_eq!(
            resumed.record.queue[0]
                .trigger
                .trigger("s")
                .payload
                .unwrap()
                .compact(),
            branch
        );
    }

    #[test]
    fn v1_records_follow_a_local_migration_but_never_a_different_workspace() {
        let mut history:History=serde_json::from_value(json!({
            "version":1,"watches":{"definition:step":{"seen":{"a":"1"},"signature":"x","checkedAt":"when"}},
            "queue":[{"track":"d:s:","definitionId":"d","nodeId":"s","runId":"r","trigger":{"kind":"chat","payload":{"x":true}},"actor":{},"at":"today"}],
            "runs":{"d:s:":{"runId":"r","at":"2026-11-25T11:59:30Z"}},
            "alertReceipts":["alert"],"otherSetting":42
        })).unwrap();
        history.select("local".into(), false);
        history.select("paired".into(), true);
        let at = parse_time("2026-11-25T12:00:00Z").unwrap();
        let mut index = WorkflowIndex::default();
        assert!(history.record.runs["d:s:"].active(&index, at));
        assert!(!history.record.runs["d:s:"].active(&index, at + 120_000));
        for (s, active) in [("paused", true), ("running", true), ("completed", false)] {
            index.summaries.insert(
                "r".into(),
                WorkflowSummary {
                    status: Some(s.into()),
                    ..Default::default()
                },
            );
            assert_eq!(history.record.runs["d:s:"].active(&index, at), active);
        }
        history.select("foreign".into(), false);
        assert!(history.record.empty());
        let mut restored = serde_json::from_value::<History>(json!(history)).unwrap();
        restored.select("paired".into(), false);
        assert_eq!(restored.record.queue.len(), 1);
        assert_eq!(
            restored.record.queue[0].trigger.payload,
            Some(json!({"x":true}).into())
        );
        assert_eq!(restored.record.watches["definition:step"].seen["a"], "1");
        assert!(restored.record.alert_receipts.contains("alert"));
        assert_eq!(json!(restored)["otherSetting"], 42);
        restored.select("local".into(), false);
        assert!(restored.record.empty());
    }
}
