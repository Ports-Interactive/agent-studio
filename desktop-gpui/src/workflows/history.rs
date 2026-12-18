//! A stable, filterable run history. Keep references to the run's values,
//! instead of cloning step outputs or resolving every message on update.
use super::{
    cards::{State, item_number},
    labels::{count, icon_key},
};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};
use studio_domain::Chat;
use studio_workflow::{Activation, StepOutput, WorkflowEvent, WorkflowRun};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Step(usize),
    Event(usize),
}
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub id: String,
    pub at: String,
    pub icon: String,
    pub title: String,
    pub detail: String,
    pub state: State,
    pub card: Option<String>,
    pub source: Source,
    pub item: Option<usize>,
    pub again: usize,
    pub chat: Option<String>,
    pub message: Option<String>,
    pub child: Option<String>,
}
impl Entry {
    pub fn activation<'a>(&self, run: &'a WorkflowRun) -> Option<&'a Activation> {
        if let Source::Step(index) = self.source {
            run.activations.get(index)
        } else {
            None
        }
    }
    pub fn line<'a>(
        &'a self,
        run: &'a WorkflowRun,
        reply: impl Fn(&str) -> Option<&'a Chat>,
    ) -> Cow<'a, str> {
        if !self.detail.is_empty() {
            return Cow::Borrowed(&self.detail);
        }
        let Some(step) = self.activation(run).filter(|step| step.status == "done") else {
            return Cow::Borrowed("");
        };
        let Some(output) = step
            .output
            .as_ref()
            .filter(|o| o.port.as_deref() != Some("error"))
        else {
            return Cow::Borrowed("");
        };
        let text = output_text(output, reply);
        let mut lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
        let mut first = lines.next().unwrap_or_default();
        // A pretty-printed object or array otherwise offers just one opening
        // bracket as the entire preview. The expanded output remains exact.
        if matches!(first, "{" | "[") {
            first = lines
                .find(|s| !matches!(*s, "{" | "[" | "}" | "]"))
                .unwrap_or(first);
        }
        if matches!(first, "" | "{}" | "[]") {
            Cow::Borrowed("")
        } else {
            Cow::Owned(first.into())
        }
    }
}
pub(super) fn output_text<'a>(
    o: &'a StepOutput,
    reply: impl Fn(&str) -> Option<&'a Chat>,
) -> Cow<'a, str> {
    if let Some(value) = &o.text {
        return Cow::Borrowed(value);
    }
    if let Some(reference) = &o.reference
        && let Some(m) = reply(&reference.conversation_id)
            .and_then(|chat| chat.messages.iter().find(|m| m.id == reference.message_id))
    {
        return Cow::Owned(m.text());
    }
    Cow::Owned(
        o.json
            .as_ref()
            .and_then(|v| serde_json::to_string_pretty(v).ok())
            .unwrap_or_default(),
    )
}
fn step_detail(a: &Activation, state: State) -> String {
    if matches!(a.status.as_str(), "waiting") || state == State::Waiting {
        return a.wait.clone().unwrap_or_default();
    }
    if a.status == "failed" {
        return a.error.clone().unwrap_or_default();
    }
    let port = a.output.as_ref().and_then(|o| o.port.as_deref());
    if let Some(id @ ("true" | "false" | "approved" | "rejected" | "error" | "done")) = port {
        return studio_workflow::port_label(id).into();
    }
    a.iteration
        .as_ref()
        .map(|l| count(l.items.len(), "item"))
        .unwrap_or_default()
}
pub(super) fn timeline(run: &WorkflowRun, events: &[WorkflowEvent]) -> Vec<Entry> {
    let mission = run.mode == "dynamic";
    let mut entries = Vec::with_capacity(events.len() + run.activations.len());
    if !mission {
        let nodes: HashMap<_, _> = run.graph.nodes.iter().map(|n| (&n.id, n)).collect();
        let mut activations = run.activations.iter().enumerate().collect::<Vec<_>>();
        activations.sort_by_key(|(_, a)| a.started_at.as_ref().unwrap_or(&a.created_at));
        let mut times = HashMap::new();
        for (i, a) in activations {
            let node = nodes.get(&a.node_id);
            let n = times.entry((&a.node_id, &a.scope)).or_insert(0);
            let state = State::activation(a);
            entries.push(Entry {
                id: a.id.clone(),
                at: a.started_at.as_ref().unwrap_or(&a.created_at).clone(),
                icon: node.map_or_else(|| "step".into(), |n| icon_key(n)),
                title: node.map_or("A removed step", |n| n.label()).into(),
                detail: step_detail(a, state),
                state,
                card: Some(a.node_id.clone()),
                source: Source::Step(i),
                item: item_number(&a.scope),
                again: *n,
                chat: a.conversation_id.clone(),
                message: a.reply_id.clone(),
                child: a.child_run_id.clone(),
            });
            *n += 1;
        }
    }
    let tasks: HashSet<_> = run.tasks.iter().map(|t| &t.id).collect();
    let agents: HashMap<_, _> = run.agents.iter().map(|a| (&a.conversation_id, a)).collect();
    let children: HashSet<_> = run.children.iter().map(|c| &c.run_id).collect();
    let mut first_driver = true;
    for (i, event) in events.iter().enumerate() {
        let kind = event.kind.as_str();
        if kind == "driver" && first_driver {
            first_driver = false;
            continue;
        }
        if kind == "step"
            || (!mission
                && !matches!(
                    kind,
                    "command" | "driver" | "account" | "completed" | "failed" | "stopped"
                ))
        {
            continue;
        }
        let field = |id: &str| {
            event
                .extra
                .get(id)
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let child = field("runId");
        let agent = event.conversation_id.as_ref().and_then(|id| agents.get(id));
        let task = agent
            .and_then(|a| a.task_id.as_ref())
            .or(event.task_id.as_ref());
        let card = if !mission {
            None
        } else if kind == "session" || agent.is_some_and(|a| a.role == "orchestrator") {
            Some("orchestrator".into())
        } else if let Some(id) = task.filter(|t| tasks.contains(t)) {
            Some(format!("task:{id}"))
        } else if let Some(agent) = agent {
            Some(format!("agent:{}", agent.conversation_id))
        } else {
            child
                .as_ref()
                .filter(|id| children.contains(id))
                .map(|id| format!("workflow:{id}"))
        };
        let failed = event.text.match_indices(" failed").any(|(offset, s)| {
            event.text[offset + s.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
        });
        let state = if kind == "failed" || (mission && (kind == "error" || failed)) {
            State::Failed
        } else if kind == "completed"
            || (mission && kind == "agent" && event.text.ends_with(" finished"))
        {
            State::Done
        } else {
            State::Idle
        };
        entries.push(Entry {
            id: format!("event:{}", event.seq),
            at: event.at.clone(),
            icon: format!("event:{kind}"),
            title: event.text.clone(),
            detail: String::new(),
            state,
            card,
            source: Source::Event(i),
            item: None,
            again: 0,
            chat: event.conversation_id.clone(),
            message: field("messageId"),
            child,
        });
    }
    if !mission {
        entries.sort_by(|a, b| a.at.cmp(&b.at))
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use studio_domain::Message;
    use studio_workflow::{MissionTask, ReplyReference, RunAgent};
    fn event(n: u64, kind: &str) -> WorkflowEvent {
        WorkflowEvent {
            seq: n,
            kind: kind.into(),
            at: format!("t{n}"),
            ..Default::default()
        }
    }
    #[test]
    fn repeats_count_per_item_after_ordering_by_start_time() {
        let mut run = WorkflowRun::default();
        for (i, scope) in [(4, "n#1"), (3, "n#0"), (2, "n#1")] {
            run.activations.push(Activation {
                id: i.to_string(),
                started_at: Some(format!("t{i}")),
                scope: scope.into(),
                node_id: "a".into(),
                ..Default::default()
            });
        }
        let result = timeline(
            &run,
            &[
                event(1, "driver"),
                event(5, "driver"),
                event(6, "step"),
                event(7, "completed"),
            ],
        );
        assert_eq!(
            result.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["2", "3", "4", "event:5", "event:7"]
        );
        assert_eq!(result[2].again, 1);
        assert_eq!(result[2].item, Some(2));
        assert_eq!(result[2].activation(&run).unwrap().id, "4");
        assert_eq!(result[4].state, State::Done);
    }
    #[test]
    fn referenced_outputs_resolve_lazily_and_empty_text_wins() {
        let mut chat = Chat::new(Default::default(), None, 1);
        chat.messages
            .push(Arc::new(Message::user("hello".into(), 1)));
        let mut output = StepOutput {
            reference: Some(ReplyReference {
                conversation_id: chat.id.clone(),
                message_id: chat.messages[0].id.clone(),
            }),
            json: Some(42.into()),
            ..Default::default()
        };
        assert_eq!(output_text(&output, |_| None), "42");
        assert_eq!(output_text(&output, |_| Some(&chat)), "hello");
        output.text = Some(String::new());
        assert_eq!(output_text(&output, |_| Some(&chat)), "");
    }
    #[test]
    fn collapsed_json_shows_the_first_value_and_preserves_the_expanded_text() {
        let step = StepOutput {
            json: Some(serde_json::json!({"city":"São Paulo"})),
            ..Default::default()
        };
        let run = WorkflowRun {
            activations: vec![Activation {
                id: "start".into(),
                status: "done".into(),
                output: Some(step.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let entries = timeline(&run, &[]);
        assert_eq!(entries[0].line(&run, |_| None), r#""city": "São Paulo""#);
        assert_eq!(
            output_text(&step, |_| None),
            "{\n  \"city\": \"São Paulo\"\n}"
        );
    }
    #[test]
    fn events_belong_to_the_visible_worker_or_its_parent_task() {
        let run = WorkflowRun {
            mode: "dynamic".into(),
            tasks: vec![MissionTask {
                id: "a".into(),
                ..Default::default()
            }],
            agents: vec![RunAgent {
                conversation_id: "x".into(),
                task_id: Some("a".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut agent = event(1, "agent");
        agent.conversation_id = Some("x".into());
        agent.text = "Worker failed.".into();
        let log = timeline(&run, &[agent, event(2, "session"), event(3, "step")]);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].card.as_deref(), Some("task:a"));
        assert_eq!(log[0].state, State::Failed);
        assert_eq!(log[1].card.as_deref(), Some("orchestrator"));
    }
}
