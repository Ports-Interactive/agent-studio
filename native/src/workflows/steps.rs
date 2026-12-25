//! The steps a static workflow is drawn with (`nodeCatalog` in src/lib/workflow-model.ts): what each
//! type is called and shows, what its ports are called, and how a new step and a new workflow are
//! made. What a step runs, and which settings it takes, is the core's.
use super::graph::Family;
use crate::model::new_id;
use agent_studio_core::workflows::model::{
    Actor, Definition, Edge, Graph, Node, OnError, Overlap, Position, TriggerKind, fresh_key,
    fresh_node_id, parsed_config, ports, trigger_of,
};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// A type of step.
#[derive(Debug, PartialEq, Eq)]
pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub family: Family,
    /// The menu of steps lists it. The others are made of another in its settings.
    pub listed: bool,
}

const fn kind_of(
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    family: Family,
) -> Kind {
    Kind {
        id,
        label,
        icon,
        family,
        listed: true,
    }
}

const fn unlisted(kind: Kind) -> Kind {
    Kind {
        listed: false,
        ..kind
    }
}

/// Every type, in the order the menu of steps lists them.
pub const KINDS: [Kind; 18] = [
    kind_of("agent", "Agent", "bot", Family::Agents),
    kind_of("message", "Message", "message-circle", Family::Agents),
    kind_of("read", "Read a chat", "book-open", Family::Agents),
    kind_of("ask", "Ask me", "message-circle-question-mark", Family::You),
    kind_of("confirm", "Confirm", "circle-check", Family::You),
    kind_of("notify", "Tell me", "bell", Family::You),
    kind_of("condition", "If", "split", Family::Order),
    kind_of("loop", "For each", "repeat", Family::Order),
    kind_of("merge", "Wait for all", "git-merge", Family::Order),
    kind_of("wait", "Wait", "hourglass", Family::Order),
    kind_of("set", "Values", "braces", Family::Order),
    kind_of("end", "End", "flag", Family::Order),
    kind_of("command", "Command", "terminal", Family::Computer),
    kind_of("screen", "Screen", "layout-dashboard", Family::Computer),
    unlisted(kind_of(
        "screenAction",
        "Screen",
        "layout-dashboard",
        Family::Computer,
    )),
    unlisted(kind_of(
        "screenData",
        "Screen",
        "layout-dashboard",
        Family::Computer,
    )),
    kind_of("workflow", "Workflow", "workflow", Family::Computer),
    kind_of("start", "Start", "play", Family::Start),
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.id == id)
}

/// The icon of a step type this version does not know.
const UNKNOWN: &str = "circle-dashed";

pub fn trigger_icon(kind: TriggerKind) -> &'static str {
    match kind {
        TriggerKind::Manual => "play",
        TriggerKind::Schedule => "clock",
        TriggerKind::Chat => "message-square",
        TriggerKind::Workflow => "workflow",
        TriggerKind::Webhook => "webhook",
        TriggerKind::Computer => "laptop",
        TriggerKind::Usage => "gauge",
        TriggerKind::Watch => "terminal",
    }
}

/// What a trigger's kind is called.
pub fn trigger_name(kind: TriggerKind) -> &'static str {
    match kind {
        TriggerKind::Manual => "By hand",
        TriggerKind::Schedule => "Time",
        TriggerKind::Chat => "Chat",
        TriggerKind::Workflow => "Workflow",
        TriggerKind::Webhook => "Web call",
        TriggerKind::Computer => "Computer",
        TriggerKind::Usage => "Limit",
        TriggerKind::Watch => "Command",
    }
}

/// Every kind of trigger, in the order they are chosen from.
pub const TRIGGERS: [TriggerKind; 8] = [
    TriggerKind::Manual,
    TriggerKind::Schedule,
    TriggerKind::Chat,
    TriggerKind::Workflow,
    TriggerKind::Webhook,
    TriggerKind::Computer,
    TriggerKind::Usage,
    TriggerKind::Watch,
];

/// The icon of a step: a trigger shows its kind's.
pub fn step_icon(node: &Node) -> &'static str {
    if node.kind == "start" {
        return trigger_icon(trigger_of(node));
    }
    kind(&node.kind).map_or(UNKNOWN, |kind| kind.icon)
}

/// The icon of something a run's history records.
pub fn event_icon(kind: &str) -> &'static str {
    match kind {
        "started" => "play",
        "session" => "brain-circuit",
        "plan" => "list-todo",
        "agent" => "bot",
        "question" => "message-circle-question-mark",
        "note" => "sticky-note",
        "wait" => "hourglass",
        "workflow" => "workflow",
        "computer" => "monitor",
        "usage" => "gauge",
        "account" => "arrow-left-right",
        "error" => "circle-alert",
        "command" => "sliders-horizontal",
        "driver" => "laptop",
        "notify" => "bell",
        "completed" => "circle-check",
        "failed" => "circle-x",
        "stopped" => "circle-stop",
        _ => UNKNOWN,
    }
}

/// What a trigger does while an earlier run of it goes on.
pub fn overlap_label(overlap: Overlap) -> &'static str {
    match overlap {
        Overlap::Parallel => "Start another",
        Overlap::Skip => "Skip",
        Overlap::Queue => "Wait for it",
    }
}

/// The ports a step offers, whatever its type (`nodePorts`).
pub fn node_ports(kind: &str) -> &'static [&'static str] {
    ports(kind).unwrap_or(&["out"])
}

/// Whether a connection may lead to a step.
pub fn takes_input(node: &Node) -> bool {
    node.kind != "start"
}

/// A step's settings as they read with everything filled in, as the settings panel edits them.
pub fn settings(kind: &str, config: &Map<String, Value>) -> Map<String, Value> {
    let read = |config: Map<String, Value>| {
        let parsed = parsed_config(kind, &Value::Object(config))?.ok()?;
        parsed.as_object().cloned()
    };
    read(config.clone())
        .or_else(|| read(Map::new()))
        .unwrap_or_default()
}

/// A new step of type `kind`, under a key no other step has.
pub fn new_node(kind: &'static Kind, position: Position, taken: &HashSet<String>) -> Node {
    Node {
        id: fresh_node_id(&new_id()),
        key: fresh_key(kind.id, taken),
        kind: kind.id.into(),
        title: kind.label.into(),
        position,
        config: settings(kind.id, &Map::new()),
        on_error: OnError::Stop,
        retries: 0,
        retry_delay: 0.0,
        notes: String::new(),
    }
}

/// A new workflow, which a run by hand starts.
pub fn new_definition(name: &str, actor: Actor, now: &str) -> Definition {
    let start = kind("start").expect("a trigger is a step");
    let start = Node {
        key: "start".into(),
        title: "Start".into(),
        ..new_node(start, Position::default(), &HashSet::new())
    };
    Definition {
        name: name.into(),
        description: String::new(),
        graph: Graph {
            nodes: vec![start],
            edges: Vec::new(),
        },
        runs_on: String::new(),
        elsewhere: true,
        continue_on: None,
        assistant: None,
        automatic: None,
        created_at: now.into(),
        updated_at: now.into(),
        created_by: actor.clone(),
        updated_by: actor,
    }
}

pub fn new_edge(source: &str, port: &str, target: &str) -> Edge {
    Edge {
        id: format!("e{}", &new_id()[..8]),
        source: source.into(),
        source_port: port.into(),
        target: target.into(),
    }
}

/// The keys the steps of a workflow have.
pub fn keys(graph: &Graph) -> HashSet<String> {
    graph.nodes.iter().map(|node| node.key.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::has_icon;
    use agent_studio_core::workflows::model::{read_definition, trigger_config};

    #[test]
    fn every_step_has_an_icon_and_ports() {
        for kind in &KINDS {
            assert!(has_icon(kind.icon), "{}", kind.icon);
            assert!(ports(kind.id).is_some(), "{}", kind.id);
        }
        for event in [
            "started",
            "session",
            "plan",
            "agent",
            "question",
            "note",
            "wait",
            "workflow",
            "computer",
            "usage",
            "account",
            "error",
            "command",
            "driver",
            "notify",
            "completed",
            "failed",
            "stopped",
            "other",
        ] {
            assert!(has_icon(event_icon(event)), "{event}");
        }
        for trigger in [
            "manual", "schedule", "chat", "workflow", "webhook", "computer", "usage", "watch",
        ] {
            let config = serde_json::json!({ "trigger": trigger });
            let node = Node {
                config: config.as_object().unwrap().clone(),
                ..new_node(kind("start").unwrap(), Position::default(), &HashSet::new())
            };
            assert_eq!(trigger_of(&node).word(), trigger);
            assert!(has_icon(step_icon(&node)), "{trigger}");
        }
    }

    #[test]
    fn a_new_workflow_is_one_the_store_reads() {
        let actor = Actor::User {
            environment_id: None,
        };
        let made = new_definition("Flow", actor, "2026-12-22T10:00:00.000Z");
        let read = read_definition(&serde_json::to_value(&made).unwrap());
        assert_eq!(read.as_ref(), Some(&made));
        assert_eq!(trigger_of(&made.graph.nodes[0]), TriggerKind::Manual);
        let taken = HashSet::from(["screen_action_1".to_owned()]);
        let step = new_node(kind("screenAction").unwrap(), Position::default(), &taken);
        assert_eq!(
            (step.key.as_str(), step.title.as_str()),
            ("screen_action_2", "Screen")
        );
        assert!(!step.config.is_empty(), "its settings are filled in");
        // Reading a trigger's kind of settings is the core's.
        let watch: serde_json::Value = trigger_config("watch", &Map::new());
        assert!(watch.is_object());
    }
}
