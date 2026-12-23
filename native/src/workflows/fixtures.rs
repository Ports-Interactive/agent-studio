//! Workflows and runs for the tests, by the schemas the store reads them with.
use agent_studio_core::workflows::{
    js,
    model::{Definition, Run, document},
};
use serde_json::{Value, json};

pub const AT: &str = "2026-12-22T10:00:00.000Z";

/// The id something called `name` has: documents name everything by one.
pub fn id(name: &str) -> String {
    js::derived_id(name)
}

/// `value` with each text `#name` in it made the id of `name`.
pub fn named(value: Value) -> Value {
    match value {
        Value::String(text) => match text.strip_prefix('#') {
            Some(name) if !name.starts_with('{') => id(name).into(),
            _ => text.into(),
        },
        Value::Array(items) => items.into_iter().map(named).collect(),
        Value::Object(fields) => {
            let fields = fields.into_iter().map(|(name, value)| (name, named(value)));
            Value::Object(fields.collect())
        }
        value => value,
    }
}

/// `whole` with the fields of `more`.
fn with(mut whole: Value, more: Value) -> Value {
    if let (Some(whole), Value::Object(more)) = (whole.as_object_mut(), more) {
        whole.extend(more);
    }
    whole
}

/// A run body: a static one that goes on since `AT`, and what `more` says.
pub fn run_body(more: Value) -> Value {
    named(with(
        json!({
            "mode": "static", "title": "Flow", "status": "running", "createdAt": AT,
            "updatedAt": AT, "startedAt": AT, "createdBy": { "kind": "user" },
            "driver": { "preferred": "#pc", "elsewhere": true },
        }),
        more,
    ))
}

pub fn run(more: Value) -> Run {
    document("run", &run_body(more)).unwrap_or_else(|problem| panic!("{problem}"))
}

pub fn definition_body(more: Value) -> Value {
    named(with(
        json!({
            "name": "Flow", "createdAt": AT, "updatedAt": AT, "createdBy": { "kind": "user" },
            "updatedBy": { "kind": "user" }, "graph": { "nodes": [], "edges": [] },
        }),
        more,
    ))
}

pub fn definition(more: Value) -> Definition {
    document("definition", &definition_body(more)).unwrap_or_else(|problem| panic!("{problem}"))
}

pub fn node(id: &str, kind: &str, x: f64, y: f64) -> Value {
    json!({ "id": id, "key": id, "type": kind, "title": id, "position": { "x": x, "y": y } })
}

pub fn edge(source: &str, port: &str, target: &str) -> Value {
    json!({ "id": format!("{source}-{target}"), "source": source, "sourcePort": port, "target": target })
}

/// A step's run, `second` seconds into its workflow's.
pub fn activation(second: u32, node: &str, status: &str, more: Value) -> Value {
    let whole = json!({
        "id": format!("#activation {second}"), "revision": 1, "nodeId": node, "status": status,
        "attempts": 1, "createdAt": AT, "startedAt": format!("2026-12-22T10:00:{second:02}.000Z"),
    });
    with(whole, more)
}

pub fn agent(name: &str, role: &str, status: &str, more: Value) -> Value {
    let whole = json!({
        "conversationId": format!("#{name}"), "revision": 1, "role": role, "title": name,
        "environmentId": "#pc", "provider": "claude", "status": status, "startedAt": AT,
    });
    with(whole, more)
}

pub fn task(name: &str, status: &str, after: &[&str]) -> Value {
    json!({ "id": name, "revision": 1, "title": name, "status": status, "dependsOn": after,
        "createdAt": AT, "updatedAt": AT })
}
