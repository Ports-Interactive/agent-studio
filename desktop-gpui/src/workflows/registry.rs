//! Cheap projections used by both sidebar modes. The same ownership decision
//! governs visibility, composer permissions, chat counters and notifications.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use studio_workflow::{WorkflowIndex, WorkflowSummary};

/// The user can write in an assistant or the current orchestrator of their own
/// dynamic workflow. A chat a run merely wrote to keeps its ordinary composer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatRole {
    /// Exclude from Agent lists, pending counts, history and snooze actions.
    pub owned: bool,
    /// Show its transcript but no composer, settings, fork, retry or rewind.
    pub read_only: bool,
    /// The run, rather than this chat, delivers its alerts.
    pub isolated: bool,
    /// Owner of the graph to show. Empty for a chat a run merely visited.
    pub document_id: String,
    /// Run to show beside a worker chat or in an external chat's banner.
    pub run_id: Option<String>,
    /// Assistant or orchestrator to return to from this worker.
    pub home: Option<String>,
    pub orchestrator: bool,
    pub assistant: bool,
}
#[derive(Default)]
pub(super) struct Registry {
    pub index: Arc<WorkflowIndex>,
    pub roles: HashMap<String, ChatRole>,
    /// Definitions and dynamic workflows in descending creation order.
    pub library: Vec<String>,
    /// The latest active run for each saved workflow.
    pub live: HashMap<String, String>,
    /// Runs shown in Agent's Active list, ordered newest first.
    pub active: Vec<String>,
    pub waiting: bool,
    pub runs: HashMap<String, Vec<String>>,
}
pub(super) fn dynamic(s: &WorkflowSummary) -> bool {
    s.mode.as_deref() == Some("dynamic")
}
pub(super) fn started(s: &WorkflowSummary) -> &str {
    s.created_at.as_deref().unwrap_or(&s.updated_at)
}
pub(super) fn root<'a>(index: &'a WorkflowIndex, s: &'a WorkflowSummary) -> &'a WorkflowSummary {
    if s.kind == "run"
        && !dynamic(s)
        && let Some(d) = s
            .definition_id
            .as_ref()
            .and_then(|id| index.summaries.get(id))
        && d.kind == "definition"
    {
        return d;
    }
    s
}
pub(super) fn owned(s: &WorkflowSummary) -> impl Iterator<Item = &String> {
    // Legacy stores put a static step's kept chats in 'listed'.
    s.conversations.iter().chain(
        s.listed
            .iter()
            .filter(move |_| s.kind == "run" && !dynamic(s)),
    )
}
impl Registry {
    pub fn project(index: Arc<WorkflowIndex>, legacy: &HashMap<String, bool>) -> Self {
        let mut out = Self {
            index,
            ..Self::default()
        };
        let index = &out.index;
        let mut summaries = index.summaries.values().collect::<Vec<_>>();
        summaries.sort_by(|a, b| {
            started(b)
                .cmp(started(a))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        // A keyed chat can be part of multiple runs. Choose its newest run but
        // never let an unrelated reference make it writable or visible.
        for s in &summaries {
            let run = s.kind == "run";
            if !run || dynamic(s) && s.parent.is_none() {
                out.library.push(s.id.clone())
            }
            if run {
                out.waiting |= s.questions > 0;
                let background = s
                    .background
                    .or_else(|| legacy.get(&s.id).copied())
                    .unwrap_or(s.parent.is_some());
                if s.active() && s.parent.is_none() && (!background || s.questions > 0) {
                    out.active.push(s.id.clone());
                }
                if let Some(id) = &s.definition_id {
                    out.runs.entry(id.clone()).or_default().push(s.id.clone());
                    if s.active() {
                        out.live.entry(id.clone()).or_insert_with(|| s.id.clone());
                    }
                }
            }
            let parent = root(index, s);
            let home = parent.chat.as_ref().filter(|_| parent.parent.is_none());
            for chat in owned(s) {
                let row = out.roles.entry(chat.clone()).or_default();
                if row.owned {
                    continue;
                }
                let orchestrator =
                    dynamic(s) && s.parent.is_none() && s.chat.as_ref() == Some(chat);
                let read_only = run && !orchestrator;
                *row = ChatRole {
                    owned: true,
                    read_only,
                    isolated: run,
                    document_id: parent.id.clone(),
                    run_id: run.then(|| s.id.clone()),
                    home: home.filter(|&id| read_only && id != chat).cloned(),
                    orchestrator,
                    assistant: !run,
                };
            }
            if dynamic(s) {
                for chat in &s.listed {
                    out.roles.entry(chat.clone()).or_insert_with(|| ChatRole {
                        run_id: Some(s.id.clone()),
                        ..ChatRole::default()
                    });
                }
            }
        }
        // The current user-owned assistant or orchestrator always wins over
        // an older worker session, including after an orchestrator handover.
        let mut seen = HashSet::new();
        for s in summaries {
            if s.parent.is_some() {
                continue;
            }
            if let Some(id) = &s.chat
                && seen.insert(id)
            {
                out.roles.insert(
                    id.clone(),
                    ChatRole {
                        owned: true,
                        isolated: dynamic(s),
                        read_only: false,
                        document_id: s.id.clone(),
                        run_id: dynamic(s).then(|| s.id.clone()),
                        home: None,
                        orchestrator: dynamic(s),
                        assistant: s.kind == "definition",
                    },
                );
            }
        }
        out
    }
    pub(super) fn hides_chat(&self, id: &str) -> bool {
        self.roles.get(id).is_some_and(|r| r.owned || r.isolated)
    }
    pub fn active_runs(&self) -> impl Iterator<Item = &WorkflowSummary> {
        self.active
            .iter()
            .filter_map(|id| self.index.summaries.get(id))
    }
    pub fn search(&self, text: &str) -> Vec<String> {
        let needle = text.trim().to_lowercase();
        self.library
            .iter()
            .filter(|id| {
                needle.is_empty()
                    || self.index.summaries[*id]
                        .title
                        .to_lowercase()
                        .contains(&needle)
            })
            .cloned()
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn record(id: &str, at: &str) -> WorkflowSummary {
        WorkflowSummary {
            id: id.into(),
            title: id.into(),
            kind: "run".into(),
            status: Some("running".into()),
            updated_at: at.into(),
            mode: Some("static".into()),
            ..Default::default()
        }
    }
    fn index(items: Vec<WorkflowSummary>) -> Arc<WorkflowIndex> {
        Arc::new(WorkflowIndex {
            summaries: items.into_iter().map(|s| (s.id.clone(), s)).collect(),
            ..Default::default()
        })
    }
    #[test]
    fn library_is_separate_from_live_rows_and_round_trips_legacy_background_runs() {
        let mut a = record("Project", "a");
        a.kind = "definition".into();
        a.status = None;
        a.chat = Some("author".into());
        let mut b = record("First", "b");
        b.definition_id = Some(a.id.clone());
        b.listed = vec!["keyed".into()];
        let mut c = record("Second", "c");
        c.definition_id = Some(a.id.clone());
        c.conversations = vec!["keyed".into()];
        let mut d = record("Child", "d");
        d.mode = Some("dynamic".into());
        d.parent = Some(b.id.clone());
        d.questions = 1;
        let mut e = record("Background", "e");
        e.questions = 1;
        e.background = Some(true);
        let mut f = record("Project B", "f");
        f.mode = Some("dynamic".into());
        f.created_at = Some("0".into());
        let r = Registry::project(
            index(vec![a, b, c, d, e, f]),
            &HashMap::from([("First".into(), true)]),
        );
        assert_eq!(r.active, ["Background", "Second", "Project B"]);
        assert!(r.waiting);
        assert_eq!(r.search(" PROJECT "), ["Project", "Project B"]);
        assert_eq!(r.search(" b"), ["Project B"]);
        assert_eq!(r.runs["Project"], ["Second", "First"]);
        assert_eq!(r.live["Project"], "Second");
        let keyed = &r.roles["keyed"];
        assert_eq!(keyed.document_id, "Project");
        assert_eq!(keyed.run_id.as_deref(), Some("Second"));
        assert_eq!(keyed.home.as_deref(), Some("author"));
        assert!(keyed.owned && keyed.isolated && keyed.read_only);
        let assistant = &r.roles["author"];
        assert!(
            assistant.owned && assistant.assistant && !assistant.isolated && !assistant.read_only
        );
    }
    #[test]
    fn only_current_user_orchestrator_is_editable_and_external_chats_stay_listed() {
        let mut a = record("Run", "a");
        a.mode = Some("dynamic".into());
        a.chat = Some("current".into());
        a.conversations = vec!["current".into(), "old".into(), "agent".into()];
        a.listed = vec!["visited".into()];
        let mut b = a.clone();
        b.parent = Some(a.id.clone());
        b.id = "child".into();
        b.chat = Some("nested".into());
        b.conversations = vec!["nested".into()];
        let r = Registry::project(index(vec![a, b]), &HashMap::new());
        for id in ["old", "agent", "nested"] {
            assert!(r.roles[id].read_only && r.roles[id].isolated && r.roles[id].owned)
        }
        assert!(r.roles["current"].orchestrator && !r.roles["current"].read_only);
        assert_eq!(r.roles["old"].home.as_deref(), Some("current"));
        assert_eq!(r.roles["nested"].home, None);
        assert!(r.hides_chat("current") && r.hides_chat("old"));
        assert!(!r.hides_chat("visited") && !r.hides_chat("archived"));
        let external = &r.roles["visited"];
        assert!(!external.read_only && !external.owned && !external.isolated);
        assert_eq!(r.library, ["Run"]);
    }
}
