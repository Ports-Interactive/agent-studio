//! Editing state for one saved definition. Edits remain local until a
//! compare-and-set succeeds. A save or network update may race the next edit.
use super::layout::{self, GAP_X, GAP_Y, HEIGHT, Pos, WIDTH, flow_ports, pos};
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{iso, new_id};
use studio_workflow::{
    AgentChoice, GraphIssue, WorkflowAction, WorkflowDefinition, WorkflowEdge, WorkflowNode,
    fresh_key, fresh_node_id, graph_issues, merge_definition, new_node, node_ports, node_spec,
    restart_schedules, trigger_of, webhook_secret,
};

pub(super) struct Draft {
    pub id: String,
    pub body: WorkflowDefinition,
    pub revision: u64,
    pub dirty: bool,
    pub error: Option<String>,
    base: WorkflowDefinition,
    sent: Option<WorkflowDefinition>,
    incoming: Option<(u64, WorkflowDefinition)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Outlet {
    pub node: String,
    pub port: String,
}

pub(super) fn local_id() -> String {
    new_id()[..8].to_owned()
}

fn edge(outlet: &Outlet, to: &str) -> WorkflowEdge {
    WorkflowEdge {
        id: format!("e{}", local_id()),
        source: outlet.node.clone(),
        source_port: outlet.port.clone(),
        target: to.to_owned(),
    }
}

impl Draft {
    pub fn new(id: &str, revision: u64, base: WorkflowDefinition) -> Self {
        let mut body = base.clone();
        if layout::sideways(&body.graph) {
            layout::arrange(&mut body.graph);
        }
        Self {
            id: id.to_owned(),
            revision,
            body,
            base,
            dirty: false,
            error: None,
            sent: None,
            incoming: None,
        }
    }
    pub fn saving(&self) -> bool {
        self.sent.is_some()
    }
    pub fn changed(&mut self) {
        self.error = None;
        self.dirty = true;
    }
    pub fn issues(&self) -> Vec<GraphIssue> {
        graph_issues(&self.body.graph)
    }
    pub fn automatic(&mut self, on: bool, now: u64) {
        if (self.body.automatic != Some(false)) == on {
            return;
        }
        self.body.automatic = (!on).then_some(false);
        if on {
            restart_schedules(&mut self.body, &iso(now));
        }
        self.changed();
    }
    /// Handle an agent save or an edit from another device. During a local
    /// save, wait for its receipt so the local delta can be measured from
    /// precisely the version that was sent.
    pub fn observe(&mut self, revision: u64, body: WorkflowDefinition) -> bool {
        if revision <= self.revision {
            return false;
        }
        if self.saving() {
            if self.incoming.as_ref().is_none_or(|(r, _)| revision > *r) {
                self.incoming = Some((revision, body));
            }
            return false;
        }
        if self.dirty {
            self.body = merge_definition(&self.base, &self.body, &body);
            self.revision = revision;
            self.base = body;
        } else {
            *self = Self::new(&self.id, revision, body);
        }
        true
    }
    pub fn save(&mut self, default_driver: &str, now: u64) -> Option<WorkflowAction> {
        if !self.dirty || self.saving() {
            return None;
        }
        let mut body = self.body.clone();
        self.sent = Some(self.body.clone());
        self.error = None;
        body.updated_at = iso(now);
        body.updated_by = json!({"kind":"user"});
        if body.runs_on.is_empty()
            && body
                .graph
                .nodes
                .iter()
                .any(|n| n.kind == "start" && trigger_of(n) != "manual")
        {
            body.runs_on = default_driver.into();
        }
        Some(WorkflowAction::Save {
            id: self.id.clone(),
            expected: Some(self.revision),
            base: Some(Box::new(self.base.clone())),
            body: Box::new(body),
        })
    }
    pub fn receipt(&mut self, result: &Result<Value, String>) -> Result<(), String> {
        let Some(sent) = self.sent.take() else {
            return Err("No save is pending.".into());
        };
        let decoded = result.as_ref().map_err(Clone::clone).and_then(|value| {
            if value["action"] != "save" || value["id"] != self.id {
                return Err("Unexpected save receipt.".into());
            }
            let revision = value["revision"]
                .as_u64()
                .filter(|&rev| rev > self.revision)
                .ok_or_else(|| "Missing saved revision.".to_string())?;
            let body = studio_domain::decode::<WorkflowDefinition>(value["body"].clone())?;
            Ok((revision, body))
        });
        match decoded {
            Ok((revision, body)) => {
                self.dirty = self.body != sent;
                self.body = if self.dirty {
                    merge_definition(&sent, &self.body, &body)
                } else {
                    body.clone()
                };
                self.base = body;
                self.revision = revision;
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error);
                self.dirty = true;
            }
        }
        if let Some((revision, body)) = self.incoming.take() {
            self.observe(revision, body);
        }
        self.error.clone().map_or(Ok(()), Err)
    }
    pub fn node(&self, id: &str) -> Option<&WorkflowNode> {
        self.body.graph.nodes.iter().find(|n| n.id == id)
    }
    pub fn patch(&mut self, id: &str, update: impl FnOnce(&mut WorkflowNode)) -> bool {
        let Some(node) = self.body.graph.nodes.iter_mut().find(|n| n.id == id) else {
            return false;
        };
        update(node);
        self.changed();
        true
    }
    pub fn can_remove(&self, id: &str) -> bool {
        self.node(id).is_some_and(|node| {
            node.kind != "start"
                || self
                    .body
                    .graph
                    .nodes
                    .iter()
                    .any(|n| n.id != id && n.kind == "start")
        })
    }
    pub fn remove<'a>(
        &mut self,
        nodes: impl IntoIterator<Item = &'a str>,
        edges: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let mut nodes: HashSet<_> = nodes.into_iter().collect();
        let edges: HashSet<_> = edges.into_iter().collect();
        let graph = &mut self.body.graph;
        let mut triggers = graph.nodes.iter().filter(|n| n.kind == "start");
        if let Some(first) = triggers.next()
            && triggers.all(|n| nodes.contains(n.id.as_str()))
        {
            nodes.remove(first.id.as_str());
        }
        let before = (graph.nodes.len(), graph.edges.len());
        graph.nodes.retain(|node| !nodes.contains(node.id.as_str()));
        graph.edges.retain(|e| {
            !edges.contains(e.id.as_str())
                && !nodes.contains(e.source.as_str())
                && !nodes.contains(e.target.as_str())
        });
        let changed = before != (graph.nodes.len(), graph.edges.len());
        if changed {
            self.changed();
        }
        changed
    }
    pub fn connect(&mut self, outlet: &Outlet, target: &str) -> bool {
        if outlet.node == target
            || self
                .node(&outlet.node)
                .is_none_or(|n| !node_ports(&n.kind).contains(&outlet.port.as_str()))
            || self
                .node(target)
                .and_then(|n| node_spec(&n.kind))
                .is_none_or(|s| !s.input)
            || self.body.graph.edges.iter().any(|e| {
                e.source == outlet.node && e.source_port == outlet.port && e.target == target
            })
        {
            return false;
        }
        self.body.graph.edges.push(edge(outlet, target));
        self.changed();
        true
    }
    pub fn duplicate(&mut self, id: &str) -> Result<String, String> {
        let mut node = self.node(id).ok_or("Step no longer exists.")?.clone();
        node.position.x += 40.;
        node.position.y += 40.;
        node.id = fresh_node_id();
        node.key = fresh_key(
            &node.kind,
            self.body.graph.nodes.iter().map(|n| n.key.as_str()),
        );
        if let Some(schedules) = node
            .config
            .get_mut("schedules")
            .and_then(Value::as_array_mut)
        {
            for schedule in schedules.iter_mut().filter(|s| s.is_object()) {
                schedule["id"] = local_id().into();
            }
        }
        if node.config["webhook"]["secret"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        {
            node.config["webhook"]["secret"] = webhook_secret()?.into();
        }
        let id = node.id.clone();
        self.body.graph.nodes.push(node);
        self.changed();
        Ok(id)
    }
    pub fn add(
        &mut self,
        kind: &str,
        at: Option<Pos>,
        selected: Option<&str>,
        outlet: Option<&Outlet>,
        agent: &AgentChoice,
    ) -> Result<String, String> {
        let source_id = outlet.map(|o| o.node.as_str()).or(selected);
        let source = source_id.and_then(|id| self.node(id));
        let default_port = source
            .and_then(|n| node_spec(&n.kind))
            .and_then(|s| s.ports.first().copied());
        let port = outlet.map(|o| o.port.as_str()).or(default_port);
        let at = at.unwrap_or_else(|| {
            if let Some(n) = source {
                let ports = flow_ports(&n.kind);
                let count = ports.clone().count();
                let index = ports.clone().position(|p| Some(p) == port);
                let column = match (port, index) {
                    (Some("error"), _) => 1.,
                    (_, Some(i)) if count > 1 => i as f64 - (count - 1) as f64 / 2.,
                    _ => 0.,
                };
                return Pos::from(&n.position) + pos(column * (WIDTH + GAP_X), HEIGHT + GAP_Y);
            }
            self.body
                .graph
                .nodes
                .iter()
                .reduce(|a, b| if a.position.y < b.position.y { b } else { a })
                .map_or_else(Pos::default, |n| {
                    Pos::from(&n.position) + pos(0., HEIGHT + GAP_Y)
                })
        });
        let mut n = new_node(kind, at.into(), &self.body.graph)?;
        if kind == "start" {
            n.title = "Manual".into();
        }
        if matches!(kind, "agent" | "screen") {
            n.config["provider"] = json!(agent.provider);
            n.config["model"] = json!(agent.model);
            n.config["reasoning"] = json!(agent.reasoning);
            n.config["connectionId"] = json!(agent.connection_id);
        }
        let id = n.id.clone();
        let link = match (source, port) {
            (Some(n), Some(port)) if node_spec(kind).is_some_and(|s| s.input) => Some(Outlet {
                node: n.id.clone(),
                port: port.to_owned(),
            }),
            _ => None,
        };
        self.body.graph.nodes.push(n);
        if let Some(source) = link {
            self.connect(&source, &id);
        }
        self.changed();
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, Outlet, pos};
    use serde_json::json;
    use studio_workflow::{AgentChoice, WorkflowAction, new_definition};

    fn setup() -> Draft {
        Draft::new(
            "definition",
            3,
            new_definition("Review", json!({"kind":"user"}), 0).unwrap(),
        )
    }
    #[test]
    fn branches_follow_ports_and_deleting_everything_retains_one_trigger() {
        let mut draft = setup();
        let agent = AgentChoice::default();
        let start = draft.body.graph.nodes[0].id.clone();
        let cond = draft
            .add("condition", None, Some(&start), None, &agent)
            .unwrap();
        let port = Outlet {
            node: cond.clone(),
            port: "false".into(),
        };
        let yes = draft.add("end", None, Some(&cond), None, &agent).unwrap();
        let no = draft.add("end", None, None, Some(&port), &agent).unwrap();
        assert_eq!(draft.node(&yes).unwrap().position.x, -144.);
        assert_eq!(draft.node(&no).unwrap().position.x, 144.);
        assert_eq!(draft.body.graph.edges.len(), 3);
        assert!(!draft.connect(&port, &start));
        assert!(!draft.connect(&port, &cond));
        assert!(!draft.connect(&port, &no));
        assert!(!draft.can_remove(&start));
        let extra = draft
            .add("start", Some(pos(360., 0.)), Some(&start), None, &agent)
            .unwrap();
        assert!(draft.can_remove(&start));
        assert!(draft.remove([start.as_str(), &cond, &yes, &no, &extra], []));
        assert_eq!(draft.body.graph.nodes.len(), 1);
        assert!(draft.body.graph.edges.is_empty());
        assert_eq!(draft.body.graph.nodes[0].id, start);
        assert!(!draft.remove([start.as_str()], []));
    }
    #[test]
    fn duplicate_rotates_trigger_identifiers_and_resuming_restarts_schedules() {
        let mut draft = setup();
        let start = draft.body.graph.nodes[0].id.clone();
        draft.patch(&start,|node|node.config=json!({"trigger":"schedule","schedules":[{"id":"schedule","since":"old"}],"webhook":{"secret":"synthetic"}}));
        let copy = draft.duplicate(&start).unwrap();
        let n = draft.node(&copy).unwrap();
        assert_ne!(n.key, "start");
        assert_ne!(n.config["schedules"][0]["id"], "schedule");
        assert!(
            n.config["webhook"]["secret"]
                .as_str()
                .is_some_and(|s| s != "synthetic" && !s.is_empty())
        );
        assert_eq!(n.position.x, 40.);
        draft.automatic(false, 0);
        draft.automatic(true, 42);
        for n in &draft.body.graph.nodes {
            assert_eq!(
                n.config["schedules"][0]["since"],
                "1970-01-01T00:00:00.042Z"
            );
        }
        let WorkflowAction::Save { body, .. } = draft.save("desktop", 42).unwrap() else {
            panic!()
        };
        assert_eq!(body.runs_on, "desktop");
    }
    #[test]
    fn concurrent_edits_rebase_across_receipts_and_remote_arrivals() {
        let mut d = setup();
        d.body.name = "First edit".into();
        d.changed();
        let WorkflowAction::Save {
            mut body, expected, ..
        } = d.save("here", 8).unwrap()
        else {
            panic!()
        };
        assert_eq!(expected, Some(3));
        assert!(d.save("here", 9).is_none());
        d.body.name = "Second edit".into();
        d.changed();
        body.description = "Changed by assistant".into();
        let mut remote = body.clone();
        remote.graph.nodes[0].notes = "Another machine".into();
        assert!(!d.observe(5, *remote));
        assert!(!d.observe(4, body.as_ref().clone()));
        d.receipt(&Ok(
            json!({"action":"save","id":"definition","revision":4,"body":body}),
        ))
        .unwrap();
        assert_eq!(d.revision, 5);
        assert_eq!(d.body.name, "Second edit");
        assert_eq!(d.body.description, "Changed by assistant");
        assert_eq!(d.body.graph.nodes[0].notes, "Another machine");
        assert!(d.dirty);
        let WorkflowAction::Save { body, expected, .. } = d.save("here", 9).unwrap() else {
            panic!()
        };
        assert_eq!(expected, Some(5));
        d.receipt(&Ok(
            json!({"action":"save","id":"definition","revision":6,"body":body}),
        ))
        .unwrap();
        assert!(!d.dirty);
        assert!(!d.saving());
    }
    #[test]
    fn an_outage_keeps_the_draft_retryable() {
        let mut d = setup();
        d.body.description = "Keep this".into();
        d.changed();
        d.save("here", 0).unwrap();
        assert!(d.receipt(&Err("Offline".into())).is_err());
        assert!(d.dirty);
        assert_eq!(d.error.as_deref(), Some("Offline"));
        let WorkflowAction::Save { body, expected, .. } = d.save("here", 9).unwrap() else {
            panic!()
        };
        assert_eq!(expected, Some(3));
        assert_eq!(body.description, "Keep this");
    }
}
