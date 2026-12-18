//! The v1 node catalog, defaults, diagnostics and stable ids shared by editor and engine.
use crate::validation::{any_id, valid_location};
use crate::{GraphIssue, Point, WorkflowDefinition, WorkflowGraph, WorkflowNode};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use studio_domain::{iso, new_id};

#[derive(Clone, Copy, Debug)]
pub struct NodeSpec {
    pub kind: &'static str,
    pub label: &'static str,
    pub ports: &'static [&'static str],
    pub input: bool,
    pub description: &'static str,
}
pub const WORKFLOW_ACCOUNT: &str = "workflow";
pub const NODE_CATALOG: &[NodeSpec] = &[
    NodeSpec {
        kind: "start",
        label: "Trigger",
        ports: &["out"],
        input: false,
        description: "What starts a run.",
    },
    NodeSpec {
        kind: "agent",
        label: "Agent",
        ports: &["out", "error"],
        input: true,
        description: "Start a chat with an agent.",
    },
    NodeSpec {
        kind: "message",
        label: "Message",
        ports: &["out", "error"],
        input: true,
        description: "Send a message to a chat.",
    },
    NodeSpec {
        kind: "read",
        label: "Read chat",
        ports: &["out", "error"],
        input: true,
        description: "Read a chat.",
    },
    NodeSpec {
        kind: "condition",
        label: "Condition",
        ports: &["true", "false"],
        input: true,
        description: "Branch on a comparison.",
    },
    NodeSpec {
        kind: "loop",
        label: "Loop",
        ports: &["each", "done"],
        input: true,
        description: "Repeat for each item.",
    },
    NodeSpec {
        kind: "merge",
        label: "Merge",
        ports: &["out"],
        input: true,
        description: "Wait for every branch.",
    },
    NodeSpec {
        kind: "wait",
        label: "Wait",
        ports: &["out"],
        input: true,
        description: "Wait for a time.",
    },
    NodeSpec {
        kind: "ask",
        label: "Ask",
        ports: &["out"],
        input: true,
        description: "Ask you a question.",
    },
    NodeSpec {
        kind: "confirm",
        label: "Confirm",
        ports: &["approved", "rejected"],
        input: true,
        description: "Ask you to approve.",
    },
    NodeSpec {
        kind: "notify",
        label: "Notify",
        ports: &["out"],
        input: true,
        description: "Send a notification.",
    },
    NodeSpec {
        kind: "set",
        label: "Set",
        ports: &["out"],
        input: true,
        description: "Compute values.",
    },
    NodeSpec {
        kind: "command",
        label: "Command",
        ports: &["out", "error"],
        input: true,
        description: "Run a command.",
    },
    NodeSpec {
        kind: "screen",
        label: "Screen",
        ports: &["out", "error"],
        input: true,
        description: "Build or update a screen.",
    },
    NodeSpec {
        kind: "screenAction",
        label: "Screen action",
        ports: &["out", "error"],
        input: true,
        description: "Run a screen action.",
    },
    NodeSpec {
        kind: "screenData",
        label: "Screen data",
        ports: &["out", "error"],
        input: true,
        description: "Load or save screen data.",
    },
    NodeSpec {
        kind: "workflow",
        label: "Run workflow",
        ports: &["out", "error"],
        input: true,
        description: "Run another workflow.",
    },
    NodeSpec {
        kind: "end",
        label: "End",
        ports: &[],
        input: true,
        description: "End the run.",
    },
];
pub const TRIGGERS: &[(&str, &str)] = &[
    ("manual", "Manual"),
    ("schedule", "Schedule"),
    ("chat", "Chat"),
    ("workflow", "Workflow ends"),
    ("webhook", "Webhook"),
    ("computer", "Computer"),
    ("usage", "Usage reset"),
    ("watch", "Watch"),
];
pub const OVERLAPS: &[(&str, &str)] = &[
    ("parallel", "Start another"),
    ("skip", "Skip"),
    ("queue", "Wait for it"),
];
pub const CONDITIONS: &[&str] = &[
    "contains",
    "notContains",
    "equals",
    "notEquals",
    "matches",
    "greater",
    "less",
    "empty",
    "notEmpty",
    "true",
];
pub fn node_catalog() -> &'static [NodeSpec] {
    NODE_CATALOG
}
pub fn node_spec(kind: &str) -> Option<&'static NodeSpec> {
    NODE_CATALOG.iter().find(|s| s.kind == kind)
}
pub fn node_ports(kind: &str) -> &'static [&'static str] {
    node_spec(kind).map_or(&["out"], |s| s.ports)
}
pub fn port_label(port: &str) -> &str {
    match port {
        "out" => "",
        "error" => "Error",
        "true" => "True",
        "false" => "False",
        "each" => "Each",
        "done" => "Done",
        "approved" => "Approved",
        "rejected" => "Rejected",
        _ => port,
    }
}
pub fn fresh_key<'a>(kind: &str, taken: impl IntoIterator<Item = &'a str>) -> String {
    let used: HashSet<_> = taken.into_iter().collect();
    let stem =
        node_spec(kind)
            .map_or("step", |s| s.kind)
            .chars()
            .fold(String::new(), |mut text, c| {
                if c.is_ascii_uppercase() {
                    text.push('_');
                }
                text.push(c.to_ascii_lowercase());
                text
            });
    (1u64..)
        .map(|i| format!("{stem}_{i}"))
        .find(|key| !used.contains(key.as_str()))
        .expect("finite list")
}
pub fn key_from<'a>(title: &str, taken: impl IntoIterator<Item = &'a str>) -> String {
    let used: HashSet<_> = taken.into_iter().collect();
    let normalizer = icu_normalizer::DecomposingNormalizer::new_nfkd();
    let lower = title.to_lowercase();
    let decomposed = normalizer.normalize(&lower);
    let mut stem = decomposed
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if stem.is_empty() {
        stem = "step".to_owned();
    }
    if stem.starts_with(|c: char| c.is_ascii_digit()) {
        stem.insert_str(0, "s_");
    }
    stem.truncate(48);
    if !used.contains(stem.as_str()) {
        return stem;
    }
    (2u64..)
        .map(|i| format!("{stem}_{i}"))
        .find(|key| !used.contains(key.as_str()))
        .expect("finite list")
}
pub fn fresh_node_id() -> String {
    format!("n{}", &new_id().replace('-', "")[..10])
}
pub fn derived_id(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = bytes[6] & 0x0f | 0x80;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}
pub fn keyed_chat_id(workflow_id: &str, node_id: &str, key: &str) -> String {
    derived_id(&format!(
        "agent-studio-workflow-chat:{workflow_id}:{node_id}:{key}"
    ))
}
pub fn delivery_run_id(workflow_id: &str, node_id: &str, delivery: &str) -> String {
    derived_id(&format!(
        "agent-studio-workflow-delivery:{workflow_id}:{node_id}:{delivery}"
    ))
}
pub fn webhook_secret() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Could not create a webhook secret.".to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
pub fn trigger_of(node: &WorkflowNode) -> &str {
    trigger_kind(&node.config)
}
pub(crate) fn trigger_kind(c: &Value) -> &str {
    if let Some(kind) = c["trigger"]
        .as_str()
        .filter(|k| TRIGGERS.iter().any(|t| t.0 == *k))
    {
        return kind;
    }
    if c["schedules"]
        .as_array()
        .is_some_and(|list| !list.is_empty())
    {
        "schedule"
    } else {
        "manual"
    }
}
pub fn new_node(
    kind: &str,
    position: Point,
    graph: &WorkflowGraph,
) -> Result<WorkflowNode, String> {
    let spec = node_spec(kind).ok_or("Unknown step type.")?;
    Ok(WorkflowNode {
        id: fresh_node_id(),
        kind: kind.into(),
        key: fresh_key(kind, graph.nodes.iter().map(|n| n.key.as_str())),
        title: spec.label.into(),
        position,
        config: node_config(kind, &json!({}))?,
        ..Default::default()
    })
}
pub fn new_definition(name: &str, actor: Value, now: u64) -> Result<WorkflowDefinition, String> {
    let mut graph = WorkflowGraph::default();
    let mut start = new_node("start", Point::default(), &graph)?;
    start.key = "start".into();
    start.title = "Manual".into();
    graph.nodes.push(start);
    let definition = WorkflowDefinition {
        name: name.trim().into(),
        graph,
        created_at: iso(now),
        updated_at: iso(now),
        created_by: actor.clone(),
        updated_by: actor,
        ..Default::default()
    };
    definition.validate()?;
    Ok(definition)
}
fn defaults(kind: &str) -> Result<Value, String> {
    let mut config = match kind {
        "start" => json!({
            "trigger":"manual","inputs":[],"schedules":[],
            "chat":{"events":["completed"],"environmentId":"","path":"","provider":"","title":"","workflowChats":false},
            "workflow":{"workflowId":"","statuses":["completed"]},
            "webhook":{"secret":"","signing":""},
            "watch":{"shell":"bash","script":"","timeout":0,"every":5,"unit":"minutes","id":"id","version":"","initial":false},
            "overlap":"parallel","computer":{"environmentId":"","event":"online"},"usage":{"connectionId":"","provider":""}
        }),
        "agent" => {
            json!({"prompt":"","json":false,"schema":"","chat":"continue","chatKey":"","title":"","instructions":""})
        }
        "message" => {
            json!({"target":"step","step":"","conversationId":"","text":"","mode":"next","wait":true})
        }
        "read" => json!({"target":"step","step":"","conversationId":"","what":"reply","count":5}),
        "condition" => json!({"left":"","op":"contains","right":"","ignoreCase":true}),
        "loop" => json!({"items":"","parallel":false}),
        "merge" => json!({}),
        "wait" => json!({"mode":"for","amount":5,"unit":"minutes","until":""}),
        "ask" => json!({"header":"","question":"","choices":[],"multiple":false}),
        "confirm" => json!({"header":"","question":"","approve":"Approve","reject":"Reject"}),
        "notify" => json!({"title":"","text":""}),
        "set" => json!({"values":[]}),
        "command" => json!({"shell":"bash","script":"","timeout":0,"params":{}}),
        "screen" => json!({"screenTitle":"","spec":"","screenId":""}),
        "screenAction" => json!({"environmentId":"","screenId":"","action":"","params":{}}),
        "screenData" => {
            json!({"environmentId":"","screenId":"","op":"load","key":"","value":"","json":false})
        }
        "workflow" => {
            json!({"kind":"static","workflowId":"","inputs":{},"goal":"","title":"","wait":true})
        }
        "end" => json!({"output":"","status":"completed"}),
        _ => return Err("Unknown step type.".into()),
    };
    if matches!(kind, "agent" | "screen" | "workflow") {
        for (key, value) in [
            ("provider", "claude"),
            ("connectionId", ""),
            ("model", ""),
            ("reasoning", ""),
        ] {
            config[key] = value.into();
        }
    }
    Ok(config)
}
fn valid_overlay(base: &mut Value, raw: &Value) -> bool {
    let Some(fields) = base.as_object_mut() else {
        return false;
    };
    let Some(items) = raw.as_object() else {
        return false;
    };
    for (key, incoming) in items {
        match fields.get_mut(key) {
            Some(current) if current.is_object() && !current.as_object().unwrap().is_empty() => {
                if !valid_overlay(current, incoming) {
                    return false;
                }
            }
            Some(current) => {
                if std::mem::discriminant(current) != std::mem::discriminant(incoming) {
                    return false;
                }
                *current = incoming.clone();
            }
            None if matches!(key.as_str(), "persistent" | "location" | "hours") => {
                fields.insert(key.into(), incoming.clone());
            }
            _ => {}
        }
    }
    true
}

fn choice(value: &Value, key: &str, choices: &[&str]) -> bool {
    value[key].as_str().is_some_and(|v| choices.contains(&v))
}
fn location(v: &Value) -> bool {
    v.get("location").is_none_or(|l| {
        studio_domain::decode::<studio_domain::Location>(l.clone())
            .is_ok_and(|l| valid_location(&l))
    })
}
fn valid_agent(v: &Value) -> bool {
    choice(v, "provider", &["codex", "claude", "gemini"])
        && choice(
            v,
            "reasoning",
            &[
                "", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
            ],
        )
        && v["connectionId"].as_str().is_some_and(|id| {
            id.is_empty() || id == WORKFLOW_ACCOUNT || studio_domain::uuid(id).is_ok()
        })
        && v.get("persistent").is_none_or(Value::is_boolean)
        && location(v)
}
fn valid_command(v: &Value) -> bool {
    location(v) && choice(v, "shell", &["bash", "powershell"]) && v["timeout"].is_u64()
}
fn named_array(items: &mut Value, template: Value) -> bool {
    let Some(items) = items.as_array_mut() else {
        return false;
    };
    for item in items {
        let mut next = template.clone();
        if !valid_overlay(&mut next, item) || !next["name"].as_str().is_some_and(input_name) {
            return false;
        }
        *item = next;
    }
    true
}
pub fn param_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
fn input_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub(crate) fn clock_valid(time: &str) -> bool {
    let b = time.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && b[0..2].iter().chain(&b[3..]).all(u8::is_ascii_digit)
        && b[..2] < b"24"[..]
        && b[3..] < b"60"[..]
}
fn normalize_start(v: &mut Value) -> bool {
    if !TRIGGERS.iter().any(|p| v["trigger"] == p.0)
        || !OVERLAPS.iter().any(|p| v["overlap"] == p.0)
        || !named_array(
            &mut v["inputs"],
            json!({"name":"","label":"","default":"","multiline":false}),
        )
        || !valid_command(&v["watch"])
        || !v["watch"]["every"].as_u64().is_some_and(|n| n > 0)
        || !choice(&v["watch"], "unit", &["minutes", "hours"])
        || !choice(&v["computer"], "event", &["online", "offline"])
    {
        return false;
    }
    if !any_id(&v["chat"]["environmentId"])
        || !any_id(&v["computer"]["environmentId"])
        || !any_id(&v["usage"]["connectionId"])
        || !any_id(&v["workflow"]["workflowId"])
        || !choice(&v["chat"], "provider", &["", "codex", "claude", "gemini"])
        || !choice(&v["usage"], "provider", &["", "codex", "claude", "gemini"])
        || v["chat"]["events"].as_array().is_none_or(|events| {
            events.iter().any(|e| {
                !matches!(
                    e.as_str(),
                    Some("completed" | "failed" | "stopped" | "question")
                )
            })
        })
        || v["workflow"]["statuses"].as_array().is_none_or(|events| {
            events
                .iter()
                .any(|e| !matches!(e.as_str(), Some("completed" | "failed" | "stopped")))
        })
    {
        return false;
    }
    if let Some(schedules) = v["schedules"].as_array_mut() {
        for item in schedules {
            let Ok(schedule) = studio_domain::decode::<crate::Schedule>(item.take()) else {
                return false;
            };
            if !schedule.valid() {
                return false;
            }
            *item = json!(schedule);
        }
    }
    if let Some(hours) = v.get_mut("hours") {
        match studio_domain::decode::<crate::TriggerHours>(hours.take()) {
            Ok(valid) if valid.valid() => *hours = json!(valid),
            _ => {
                v.as_object_mut().unwrap().remove("hours");
            }
        }
    }
    true
}
fn valid(kind: &str, v: &mut Value) -> bool {
    if matches!(kind, "agent" | "screen" | "workflow") && !valid_agent(v) {
        return false;
    }
    for key in ["params", "inputs"] {
        if v.get(key).is_some_and(|v| {
            v.as_object()
                .is_some_and(|m| m.values().any(|value| !value.is_string()))
        }) {
            return false;
        }
    }
    match kind {
        "start" => normalize_start(v),
        "agent" => choice(v, "chat", &["continue", "new"]),
        "message" => {
            choice(v, "mode", &["next", "steer"]) && choice(v, "target", &["step", "chat"])
        }
        "read" => {
            choice(v, "what", &["reply", "messages", "chat"])
                && choice(v, "target", &["step", "chat"])
                && v["count"].as_u64().is_some_and(|n| n > 0)
        }
        "condition" => choice(v, "op", CONDITIONS),
        "wait" => {
            choice(v, "mode", &["for", "until"])
                && choice(v, "unit", &["seconds", "minutes", "hours", "days"])
                && v["amount"].as_f64().is_some_and(|n| n >= 0.0)
        }
        "ask" => v["choices"]
            .as_array()
            .is_some_and(|list| list.iter().all(Value::is_string)),
        "set" => named_array(&mut v["values"], json!({"name":"","value":"","json":false})),
        "command" => valid_command(v),
        "screenAction" => any_id(&v["environmentId"]),
        "screenData" => any_id(&v["environmentId"]) && choice(v, "op", &["load", "save"]),
        "workflow" => any_id(&v["workflowId"]) && choice(v, "kind", &["static", "dynamic"]),
        "end" => choice(v, "status", &["completed", "failed"]),
        _ => true,
    }
}
/// Interpret settings without rewriting the original record. Old invalid configurations
/// read with that step's defaults, as they do in the 1.x editor.
pub fn node_config(kind: &str, raw: &Value) -> Result<Value, String> {
    parse_node(kind, raw)?.map_or_else(|| defaults(kind), Ok)
}
pub(crate) fn parse_node(kind: &str, raw: &Value) -> Result<Option<Value>, String> {
    let mut config = defaults(kind)?;
    if valid_overlay(&mut config, raw) && valid(kind, &mut config) {
        Ok(Some(config))
    } else {
        Ok(None)
    }
}
fn node_issue(node: &WorkflowNode, message: String, blocking: bool) -> GraphIssue {
    GraphIssue {
        node_id: Some(node.id.clone()),
        message,
        blocking,
        ..Default::default()
    }
}
pub fn graph_issues(graph: &WorkflowGraph) -> Vec<GraphIssue> {
    let mut issues = Vec::new();
    let mut ids = HashMap::new();
    let mut keys = HashSet::new();
    let mut pending = Vec::new();
    for node in &graph.nodes {
        if ids.insert(node.id.as_str(), node).is_some() {
            issues.push(node_issue(
                node,
                format!("Step id {} is used twice.", node.id),
                true,
            ));
        }
        if !keys.insert(node.key.as_str()) {
            issues.push(node_issue(
                node,
                format!("The key {} is used twice.", node.key),
                true,
            ));
        }
        if node_spec(&node.kind).is_none() {
            issues.push(node_issue(
                node,
                format!("{}: unknown step type {}.", node.label(), node.kind),
                true,
            ));
        }
        if node.kind == "start" {
            pending.push(node.id.as_str());
        }
    }
    if pending.is_empty() {
        issues.push(GraphIssue {
            message: "Add a trigger.".into(),
            blocking: true,
            ..Default::default()
        });
    }
    let mut edges = HashSet::new();
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in &graph.edges {
        let mut fail = |message: String| {
            issues.push(GraphIssue {
                edge_id: Some(edge.id.clone()),
                message,
                blocking: true,
                ..Default::default()
            })
        };
        if !edges.insert(&edge.id) {
            fail("A connection is listed twice.".into())
        }
        next.entry(&edge.source).or_default().push(&edge.target);
        let (Some(source), Some(target)) =
            (ids.get(edge.source.as_str()), ids.get(edge.target.as_str()))
        else {
            fail("A connection leads to a missing step.".into());
            continue;
        };
        if !node_ports(&source.kind).contains(&edge.source_port.as_str()) {
            fail(format!(
                "{} has no {} output.",
                source.label(),
                edge.source_port
            ));
        }
        if node_spec(&target.kind).is_some_and(|s| !s.input) {
            fail(format!("{} takes no input.", target.label()));
        }
    }
    let mut reached = HashSet::new();
    while let Some(id) = pending.pop() {
        if reached.insert(id)
            && let Some(targets) = next.get(id)
        {
            pending.extend(targets);
        }
    }
    for node in &graph.nodes {
        if !reached.contains(node.id.as_str()) {
            issues.push(node_issue(
                node,
                format!("{} is not connected to a trigger.", node.label()),
                false,
            ));
        }
    }
    for node in &graph.nodes {
        let Ok(c) = node_config(&node.kind, &node.config) else {
            continue;
        };
        let blank = |key: &str| c[key].as_str().is_none_or(|s| s.trim().is_empty());
        let mut missing = |message: &str| {
            issues.push(node_issue(
                node,
                format!("{}: {message}", node.label()),
                true,
            ))
        };
        match node.kind.as_str() {
            "start" => match c["trigger"].as_str() {
                Some("schedule")
                    if !c["schedules"]
                        .as_array()
                        .is_some_and(|list| list.iter().any(|s| s["enabled"] == true)) =>
                {
                    missing("add a schedule.")
                }
                Some("webhook") if c["webhook"]["secret"].as_str().is_none_or(|s| s.len() < 16) => {
                    missing("create its webhook URL.")
                }
                Some("chat") if c["chat"]["events"].as_array().is_none_or(Vec::is_empty) => {
                    missing("choose what in a chat starts it.")
                }
                Some("workflow")
                    if c["workflow"]["statuses"]
                        .as_array()
                        .is_none_or(Vec::is_empty) =>
                {
                    missing("choose which endings start it.")
                }
                Some("watch")
                    if c["watch"]["script"]
                        .as_str()
                        .is_none_or(|s| s.trim().is_empty()) =>
                {
                    missing("write its command.")
                }
                _ => {}
            },
            "command" => {
                if blank("script") {
                    missing("write its command.");
                }
                for key in c["params"].as_object().into_iter().flat_map(|m| m.keys()) {
                    if !param_name(key) {
                        missing(&format!(
                            "name the value {key} with lowercase letters, digits and _."
                        ));
                    }
                }
            }
            "agent" if blank("prompt") => missing("write a prompt."),
            "confirm" if blank("question") => missing("write what to confirm."),
            "screen" if blank("spec") => missing("describe the screen."),
            "message" | "read" => {
                if node.kind == "message" && blank("text") {
                    missing("write the message.");
                }
                if c["target"] == "step" && !keys.contains(c["step"].as_str().unwrap_or_default()) {
                    missing(if node.kind == "message" {
                        "choose the step whose chat it uses."
                    } else {
                        "choose the step whose chat it reads."
                    });
                }
                if c["target"] == "chat" && c["conversationId"] == "" {
                    missing("choose a chat.");
                }
            }
            "loop" if blank("items") => missing("give the list of items."),
            "ask" if blank("question") => missing("write the question."),
            "wait" if c["mode"] == "until" && blank("until") => {
                missing("give the time to wait until.")
            }
            "screenAction"
                if c["environmentId"] == "" || c["screenId"] == "" || c["action"] == "" =>
            {
                missing("choose a screen and action.")
            }
            "screenData" if c["environmentId"] == "" || c["screenId"] == "" || blank("key") => {
                missing("choose a screen and key.")
            }
            "workflow" if c["kind"] == "dynamic" && blank("goal") => missing("write its goal."),
            "workflow" if c["kind"] != "dynamic" && blank("workflowId") => {
                missing("choose a workflow.")
            }
            _ => {}
        }
    }
    issues
}
