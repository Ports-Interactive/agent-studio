//! A run's history as its panel tells it (`staticTimeline` and `dynamicTimeline` in
//! src/lib/workflow-view.ts): each time a step ran, a loop's items and the steps a run returned to
//! each on their own, and what else the run recorded, in the order things happened.
use super::{
    cards::{CardStatus, ORCHESTRATOR, activation_status, gated, item_of},
    steps::{event_icon, step_icon},
};
use agent_studio_core::workflows::model::{Event, Node, Role, Run, Stage};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: SharedString,
    pub at: String,
    pub ended_at: Option<String>,
    pub icon: &'static str,
    pub title: SharedString,
    /// A line about how it went, where the entry itself does not tell.
    pub detail: SharedString,
    pub status: CardStatus,
    /// The graph's card it belongs to.
    pub card: Option<SharedString>,
    /// The step it is, by its place among the run's activations.
    pub activation: Option<usize>,
    /// The loop item it ran for, from 1.
    pub item: Option<u64>,
    /// How many times its step ran before for that item.
    pub again: usize,
    pub chat: Option<SharedString>,
    /// The reply it stands for, where the run recorded it.
    pub message: Option<SharedString>,
    pub run: Option<SharedString>,
    /// Recorded text it can show in full.
    pub text: Option<SharedString>,
}

/// What the run itself records of a static workflow.
const RUN_EVENTS: [&str; 6] = [
    "command",
    "driver",
    "account",
    "completed",
    "failed",
    "stopped",
];

/// The computer that drove a run first is where it ran: only a later one changes something.
fn first_driver(events: &[Event]) -> Option<u64> {
    let first = events.iter().find(|event| event.kind == "driver");
    first.map(|event| event.seq)
}

fn shared(text: &str) -> SharedString {
    text.to_owned().into()
}

fn about(event: &Event, name: &str) -> Option<SharedString> {
    let text = event.about.get(name)?.as_str();
    text.filter(|text| !text.is_empty()).map(shared)
}

/// What an ended run left, which the entry of its end shows.
fn result(run: &Run, event: &Event) -> Option<SharedString> {
    let output = run.output.as_deref().filter(|output| !output.is_empty());
    output.filter(|_| event.kind == "completed").map(shared)
}

fn port_word(port: &str) -> Option<&'static str> {
    Some(match port {
        "true" => "True",
        "false" => "False",
        "approved" => "Approved",
        "rejected" => "Rejected",
        "error" => "Error",
        "done" => "Done",
        _ => return None,
    })
}

/// A static run's history: each step as it ran, then the run's own events, in time order.
pub fn static_timeline(run: &Run, events: &[Event]) -> Vec<Entry> {
    let nodes: HashMap<&str, &Node> = run
        .graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut times: HashMap<(&str, &str), usize> = HashMap::new();
    let mut order: Vec<usize> = (0..run.activations.len()).collect();
    let began = |at: &usize| {
        let activation = &run.activations[*at];
        activation
            .started_at
            .as_ref()
            .unwrap_or(&activation.created_at)
    };
    order.sort_by(|a, b| began(a).cmp(began(b)));
    let mut entries: Vec<Entry> = Vec::with_capacity(order.len());
    for at in order {
        let activation = &run.activations[at];
        let node = nodes.get(activation.node_id.as_str());
        let ran = times
            .entry((&activation.node_id, &activation.scope))
            .or_default();
        let port = activation
            .output
            .as_ref()
            .and_then(|output| output.port.as_deref());
        let detail = match activation.status {
            _ if activation.status == Stage::Waiting || gated(activation) => {
                activation.wait.clone().unwrap_or_default()
            }
            Stage::Failed => activation.error.clone().unwrap_or_default(),
            _ => match (port.and_then(port_word), &activation.repeats) {
                (Some(word), _) => word.into(),
                (None, Some(repeats)) => {
                    let count = repeats.items.len();
                    format!("{count} item{}", if count == 1 { "" } else { "s" })
                }
                (None, None) => String::new(),
            },
        };
        entries.push(Entry {
            id: shared(&activation.id),
            at: began(&at).clone(),
            ended_at: activation.ended_at.clone(),
            icon: node.map_or("circle-dashed", |node| step_icon(node)),
            title: node.map_or_else(|| "A removed step".into(), |node| shared(node.name())),
            detail: detail.into(),
            status: activation_status(activation),
            card: Some(shared(&activation.node_id)),
            activation: Some(at),
            item: item_of(activation),
            again: *ran,
            chat: activation
                .conversation_id
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(shared),
            run: activation
                .child_run_id
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(shared),
            ..Entry::default()
        });
        *ran += 1;
    }
    let first = first_driver(events);
    let own = events
        .iter()
        .filter(|event| RUN_EVENTS.contains(&event.kind.as_str()) && Some(event.seq) != first);
    entries.extend(own.map(|event| Entry {
        id: format!("event:{}", event.seq).into(),
        at: event.at.clone(),
        icon: event_icon(&event.kind),
        title: shared(&event.text),
        status: match event.kind.as_str() {
            "completed" => CardStatus::Done,
            "failed" => CardStatus::Failed,
            _ => CardStatus::Idle,
        },
        text: result(run, event),
        ..Entry::default()
    }));
    entries.sort_by(|a, b| a.at.cmp(&b.at));
    entries
}

/// Whether what a run recorded says that something failed: `failed` as a word of its own.
fn says_failed(text: &str) -> bool {
    text.match_indices(" failed").any(|(at, found)| {
        let next = text[at + found.len()..].chars().next();
        next.is_none_or(|next| !(next.is_ascii_alphanumeric() || next == '_'))
    })
}

/// A dynamic workflow's history: what its orchestrator and agents did, as the run recorded it.
pub fn dynamic_timeline(run: &Run, events: &[Event]) -> Vec<Entry> {
    let tasks: HashSet<&str> = run.tasks.iter().map(|task| task.id.as_str()).collect();
    let card = |event: &Event| -> Option<SharedString> {
        let chat = about(event, "conversationId");
        let agent = chat.and_then(|chat| {
            let mut agents = run.agents.iter();
            agents.find(|agent| agent.conversation_id == *chat)
        });
        let leads = agent.is_some_and(|agent| agent.role == Role::Orchestrator);
        if leads || event.kind == "session" {
            return Some(ORCHESTRATOR.into());
        }
        let task = agent.and_then(|agent| agent.task_id.clone());
        let task = task.or_else(|| about(event, "taskId").map(|id| id.to_string()));
        if let Some(task) = task.filter(|task| tasks.contains(task.as_str())) {
            return Some(format!("task:{task}").into());
        }
        if let Some(agent) = agent {
            return Some(format!("agent:{}", agent.conversation_id).into());
        }
        let child = about(event, "runId")?;
        let known = run.children.iter().any(|known| known.run_id == *child);
        known.then(|| format!("workflow:{child}").into())
    };
    let first = first_driver(events);
    let told = events
        .iter()
        .filter(|event| event.kind != "step" && Some(event.seq) != first);
    let entries = told.map(|event| Entry {
        id: format!("event:{}", event.seq).into(),
        at: event.at.clone(),
        icon: event_icon(&event.kind),
        title: shared(&event.text),
        status: match event.kind.as_str() {
            "error" | "failed" => CardStatus::Failed,
            _ if says_failed(&event.text) => CardStatus::Failed,
            "completed" => CardStatus::Done,
            "agent" if event.text.ends_with(" finished") => CardStatus::Done,
            _ => CardStatus::Idle,
        },
        card: card(event),
        chat: about(event, "conversationId"),
        message: about(event, "messageId"),
        run: about(event, "runId"),
        text: result(run, event),
        ..Entry::default()
    });
    entries.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{AT, activation, agent, id, named, node, run, task};
    use serde_json::{Value, json};

    fn events(events: Value) -> Vec<Event> {
        serde_json::from_value(named(events)).unwrap()
    }

    #[test]
    fn each_step_is_told_as_it_ran_a_return_to_an_earlier_one_included() {
        let port = |port: &str| json!({ "output": { "port": port } });
        let run = run(json!({
            "status": "completed", "output": "v2",
            "graph": { "edges": [], "nodes": [node("start", "start", 0., 0.),
                node("draft", "agent", 0., 0.), node("check", "condition", 0., 0.),
                node("fix", "message", 0., 0.), node("end", "end", 0., 0.)] },
            "activations": [
                activation(4, "check", "done", port("false")),
                activation(1, "start", "done", json!({})),
                activation(2, "draft", "done", json!({ "conversationId": "#chat",
                    "output": { "port": "out" } })),
                activation(5, "fix", "done", json!({})),
                activation(6, "check", "done", port("true")),
                activation(7, "end", "done", json!({})),
                activation(8, "gone", "failed", json!({ "scope": "x#1", "error": "No." })),
            ],
        }));
        let history = static_timeline(
            &run,
            &events(json!([
                { "seq": 1, "at": "2026-12-22T10:00:00.000Z", "kind": "started", "text": "Started" },
                { "seq": 2, "at": "2026-12-22T10:00:01.000Z", "kind": "driver", "text": "Runs on PC" },
                { "seq": 3, "at": "2026-12-22T10:00:05.500Z", "kind": "driver", "text": "Runs on VPS" },
                { "seq": 4, "at": "2026-12-22T10:00:09.000Z", "kind": "completed", "text": "Completed" },
            ])),
        );
        let told: Vec<(&str, usize, &str)> = history
            .iter()
            .map(|entry| (entry.title.as_ref(), entry.again, entry.detail.as_ref()))
            .collect();
        assert_eq!(
            told,
            [
                ("start", 0, ""),
                ("draft", 0, ""),
                ("check", 0, "False"),
                ("fix", 0, ""),
                ("Runs on VPS", 0, ""),
                ("check", 1, "True"),
                ("end", 0, ""),
                ("A removed step", 0, "No."),
                ("Completed", 0, ""),
            ]
        );
        assert_eq!(history[1].chat.as_deref(), Some(id("chat").as_str()));
        assert_eq!(history[1].card.as_deref(), Some("draft"));
        assert_eq!(history[7].item, Some(2));
        assert_eq!(history[8].text.as_deref(), Some("v2"));
        assert_eq!(history[8].status, CardStatus::Done);
    }

    #[test]
    fn a_dynamic_workflows_events_lead_to_their_cards() {
        let run = run(json!({
            "mode": "dynamic",
            "agents": [
                agent("lead", "orchestrator", "running", json!({})),
                agent("worker", "worker", "running", json!({ "taskId": "build" })),
                agent("apart", "worker", "running", json!({})),
            ],
            "tasks": [task("build", "running", &[])],
            "children": [{ "runId": "#child", "revision": 1, "status": "running" }],
        }));
        let event = |seq: u64, kind: &str, text: &str, more: Value| {
            let mut whole = json!({ "seq": seq, "at": AT, "kind": kind, "text": text });
            whole
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            whole
        };
        let history = dynamic_timeline(
            &run,
            &events(json!([
                event(1, "driver", "Runs on PC", json!({})),
                event(2, "session", "Session 1", json!({})),
                event(3, "step", "Not told", json!({})),
                event(
                    4,
                    "agent",
                    "Builder finished",
                    json!({ "conversationId": "#worker",
                "messageId": "m" })
                ),
                event(
                    5,
                    "agent",
                    "Scout failed: no",
                    json!({ "conversationId": "#apart" })
                ),
                event(6, "plan", "Planned", json!({ "taskId": "build" })),
                event(7, "workflow", "Started x", json!({ "runId": "#child" })),
                event(
                    8,
                    "note",
                    "It failedly went",
                    json!({ "conversationId": "#gone" })
                ),
            ])),
        );
        let told: Vec<(Option<&str>, CardStatus)> = history
            .iter()
            .map(|entry| (entry.card.as_deref(), entry.status))
            .collect();
        let (apart, child) = (
            format!("agent:{}", id("apart")),
            format!("workflow:{}", id("child")),
        );
        assert_eq!(
            told,
            [
                (Some("orchestrator"), CardStatus::Idle),
                (Some("task:build"), CardStatus::Done),
                (Some(apart.as_str()), CardStatus::Failed),
                (Some("task:build"), CardStatus::Idle),
                (Some(child.as_str()), CardStatus::Idle),
                (None, CardStatus::Idle),
            ]
        );
        assert_eq!(history[1].message.as_deref(), Some("m"));
        assert_eq!(history[4].run.as_deref(), Some(id("child").as_str()));
    }
}
