//! Agent-authored graphs accept node references by key or id. Normalize them
//! once, preserving the editor's saved geometry, protected fields and clocks.
use super::*;
use jiff::tz::TimeZone;
use studio_domain::{iso, new_id};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: Option<String>,
    key: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    title: Option<String>,
    config: Option<serde_json::Map<String, Value>>,
    position: Option<Point>,
    on_error: Option<String>,
    retries: Option<u64>,
    retry_delay: Option<f64>,
    notes: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edge {
    id: Option<String>,
    source: String,
    source_port: Option<String>,
    target: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    id: Option<String>,
    revision: Option<u64>,
    name: String,
    description: Option<String>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    automatic: Option<bool>,
}
fn check_hours(key: &str, config: &mut Value) -> Result<(), String> {
    let Some(fields) = config.as_object_mut() else {
        return Ok(());
    };
    let Some(mut raw) = fields.remove("hours").filter(|v| !v.is_null()) else {
        return Ok(());
    };
    if raw.is_object() && text(&raw["timezone"]).is_empty() {
        raw["timezone"] = json!(TimeZone::system().iana_name().unwrap_or("UTC"));
    }
    let hours=studio_domain::decode::<TriggerHours>(raw).ok().filter(TriggerHours::valid)
        .ok_or_else(||format!("The hours of {key} do not read. Days are 0 to 6 (0 for Sunday), from and to are HH:MM."))?;
    if TimeZone::get(&hours.timezone).is_err() {
        return Err(format!(
            "The hours of {key} name a time zone this computer does not know: {}.",
            hours.timezone
        ));
    }
    fields.insert("hours".into(), json!(hours));
    Ok(())
}
fn normalize(
    nodes: Vec<Node>,
    edges: Vec<Edge>,
) -> Result<(WorkflowGraph, Vec<GraphIssue>), String> {
    let arrange = nodes.iter().any(|n| n.position.is_none());
    let mut graph = WorkflowGraph::default();
    let mut issues = vec![];
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    let mut names = HashMap::new();
    for input in nodes {
        if input.kind.is_empty() {
            return Err("A step needs a type.".into());
        }
        let id = input
            .id
            .as_ref()
            .filter(|id| node_id_valid(id) && !ids.contains(*id))
            .cloned()
            .unwrap_or_else(fresh_node_id);
        ids.insert(id.clone());
        let proposed = [
            input.key.as_deref(),
            input.title.as_deref(),
            input.id.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find(|v| !v.is_empty())
        .unwrap_or(&input.kind);
        let key = input
            .key
            .as_ref()
            .filter(|k| node_key_valid(k) && !keys.contains(*k))
            .cloned()
            .unwrap_or_else(|| key_from(proposed, keys.iter().map(String::as_str)));
        keys.insert(key.clone());
        for name in [input.id, input.key, Some(id.clone()), Some(key.clone())]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
        {
            names.insert(name, id.clone());
        }
        let mut node = WorkflowNode {
            id,
            key,
            kind: input.kind,
            title: input.title.unwrap_or_default(),
            position: input.position.unwrap_or_default(),
            config: Value::Object(input.config.unwrap_or_default()),
            retries: input.retries.unwrap_or_default(),
            notes: input.notes.unwrap_or_default(),
            ..Default::default()
        };
        if let Some(value) = input.retry_delay {
            node.retry_delay = value;
        }
        if let Some(value) = input.on_error {
            node.on_error = value;
        }
        if node.kind == "start" {
            check_hours(&node.key, &mut node.config)?;
        }
        if node_spec(&node.kind).is_some() {
            match crate::graph::parse_node(&node.kind, &node.config)? {
                Some(config) => node.config = config,
                None => issues.push(GraphIssue {
                    node_id: Some(node.id.clone()),
                    message: format!("{} has invalid {} settings.", node.label(), node.kind),
                    blocking: true,
                    ..Default::default()
                }),
            }
        }
        graph.nodes.push(node);
    }
    let mut edge_ids = HashSet::new();
    for edge in edges {
        let (Some(source), Some(target)) = (names.get(&edge.source), names.get(&edge.target))
        else {
            issues.push(GraphIssue {
                message: format!(
                    "A connection names a missing step: {} to {}.",
                    edge.source, edge.target
                ),
                blocking: true,
                ..Default::default()
            });
            continue;
        };
        let id = edge
            .id
            .filter(|id| !id.is_empty() && !edge_ids.contains(id))
            .unwrap_or_else(|| format!("e{}", &new_id()[..8]));
        edge_ids.insert(id.clone());
        graph.edges.push(WorkflowEdge {
            id,
            source: source.clone(),
            target: target.clone(),
            source_port: edge
                .source_port
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "out".into()),
        });
    }
    graph.validate()?;
    if arrange {
        layout::arrange(&mut graph);
    }
    issues.extend(graph_issues(&graph));
    Ok((graph, issues))
}
fn retain_clocks(
    graph: &mut WorkflowGraph,
    before: &WorkflowDefinition,
    at: &str,
) -> Result<(), String> {
    for node in graph.nodes.iter_mut().filter(|n| n.kind == "start") {
        let old = before
            .graph
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .and_then(|n| node_config("start", &n.config).ok())
            .unwrap_or_default();
        if trigger_of(node) == "webhook" && text(&node.config["webhook"]["secret"]).len() < 16 {
            let previous = text(&old["webhook"]["secret"]);
            let secret = if previous.len() >= 16 {
                previous.into()
            } else {
                webhook_secret()?
            };
            if !node.config["webhook"].is_object() {
                node.config["webhook"] = json!({});
            }
            node.config["webhook"]["secret"] = secret.into();
        }
        let changed = node.config["hours"] != old["hours"];
        if !changed && trigger_of(node) != "schedule" {
            continue;
        }
        if let Some(schedules) = node.config["schedules"].as_array_mut() {
            for schedule in schedules.iter_mut().filter(|s| s.is_object()) {
                let retained = crate::summary::list(&old["schedules"])
                    .iter()
                    .find(|s| s["id"] == schedule["id"])
                    .and_then(|s| s["since"].as_str());
                if changed {
                    schedule["since"] = json!(at);
                } else if schedule["since"].is_null() {
                    schedule["since"] = json!(retained.unwrap_or(at));
                }
            }
        }
    }
    Ok(())
}
impl Save {
    pub(super) async fn save(
        self,
        store: &mut WorkflowStore,
        actor: Value,
        local: &str,
        now: u64,
        call_id: &str,
    ) -> Result<String, String> {
        let (mut graph, issues) = normalize(self.nodes, self.edges)?;
        let at = iso(now);
        let mut expected = None;
        let mut def = if let Some(id) = self.id.as_deref() {
            let current = store
                .one(id)
                .await?
                .filter(|d| d.kind == "definition")
                .ok_or("No saved workflow has that id. Omit id to create one.")?;
            if let Some(previous) = self.revision
                && previous != current.revision
            {
                return Err(format!(
                    "This workflow changed since revision {previous} (now {}). Read it again with workflow_read.",
                    current.revision
                ));
            }
            expected = Some(current.revision);
            current.definition()?
        } else {
            WorkflowDefinition {
                created_at: at.clone(),
                created_by: actor.clone(),
                ..Default::default()
            }
        };
        retain_clocks(&mut graph, &def, &at)?;
        let restart = def.automatic == Some(false) && self.automatic == Some(true);
        let automatic = self.automatic.unwrap_or(def.automatic != Some(false));
        def.name = self.name.trim().to_owned();
        if let Some(description) = self.description {
            def.description = description;
        }
        def.graph = graph;
        def.updated_at = at.clone();
        def.updated_by = actor;
        if def.runs_on.is_empty()
            && def
                .graph
                .nodes
                .iter()
                .any(|n| n.kind == "start" && trigger_of(n) != "manual")
        {
            def.runs_on = local.into();
        }
        def.automatic = (!automatic).then_some(false);
        if restart {
            restart_schedules(&mut def, &at);
        }
        def.validate()?;
        let id = self
            .id
            .unwrap_or_else(|| derived_id(&format!("workflow-definition:{call_id}")));
        let result = store
            .put(&id, "definition", expected, &json!(def), &[])
            .await?;
        let PutResult::Written { doc, .. } = result else {
            return Err(
                "This workflow changed meanwhile. Read it again with workflow_read.".into(),
            );
        };
        let steps = def
            .graph
            .nodes
            .iter()
            .map(|n| json!({"id":n.id,"key":n.key,"type":n.kind}))
            .collect::<Vec<_>>();
        let issues = issues
            .iter()
            .map(|i| {
                format!(
                    "{}: {}",
                    if i.blocking { "Blocks running" } else { "Note" },
                    i.message
                )
            })
            .collect::<Vec<_>>();
        Ok(serde_json::to_string_pretty(
            &json!({"id":id,"revision":doc.revision,"steps":steps,"issues":issues}),
        )
        .expect("JSON"))
    }
}

#[cfg(test)]
mod tests;
