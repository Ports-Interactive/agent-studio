//! Ready-made workflows (src/lib/workflow-presets.ts), which a new static workflow's welcome offers:
//! each a workflow saved as any other, for the user to change.
use super::steps::{kind, new_node};
use agent_studio_core::workflows::{
    layout::arrange,
    model::{Actor, Definition, Edge, Graph, Node, Position},
    prompts::reviews,
};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Reviews,
}

impl Preset {
    pub const ALL: [Self; 1] = [Self::Reviews];

    pub fn name(self) -> &'static str {
        match self {
            Self::Reviews => "Review requests",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Reviews => "git-pull-request",
        }
    }

    /// The workflow, whose hours are on the clock of `timezone`.
    pub fn definition(self, actor: Actor, now: &str, timezone: &str) -> Definition {
        match self {
            Self::Reviews => review_requests(actor, now, timezone),
        }
    }
}

/// A Watch trigger that finds the pull requests waiting for the user's review, looking only from
/// Monday to Friday, 08:00 to 20:00 on the clock of the computer that adds it, and an agent that
/// reviews each in a chat it keeps and posts what the user approves.
fn review_requests(actor: Actor, now: &str, timezone: &str) -> Definition {
    let mut taken = HashSet::new();
    let mut step = |id: &str, key: &str, title: &str, config: Value| {
        let kind = kind(id).expect("a preset is made of known steps");
        let mut node = new_node(kind, Position::default(), &taken);
        node.key = key.into();
        node.title = title.into();
        node.config
            .extend(config.as_object().cloned().unwrap_or_default());
        taken.insert(node.key.clone());
        node
    };
    let texts = reviews();
    let watch = step(
        "start",
        "prs",
        "Pull requests to review",
        json!({
            "trigger": "watch",
            "watch": {
                "shell": "bash", "script": texts.script, "timeout": 0, "every": 5,
                "unit": "minutes", "id": "url", "version": "version", "initial": true,
            },
            // A pull request's next change waits for its run before it, which may wait for you.
            "overlap": "skip",
            "hours": {
                "days": [1, 2, 3, 4, 5], "from": "08:00", "to": "20:00", "timezone": timezone,
            },
        }),
    );
    let review = step(
        "agent",
        "review",
        "Review",
        json!({
            "prompt": texts.review, "chatKey": "{{trigger.id}}",
            "title": "#{{trigger.json.number}} {{trigger.json.title}}",
        }),
    );
    let needed = step(
        "condition",
        "needed",
        "Anything to post?",
        json!({
            "left": "{{review.output}}", "op": "notContains", "right": "Nothing to post",
            "ignoreCase": true,
        }),
    );
    let approve = step(
        "confirm",
        "approve",
        "Post it?",
        json!({
            "header": "Review",
            "question": "Post your review of {{trigger.json.repository}} #{{trigger.json.number}}?",
            "approve": "Post", "reject": "Skip",
        }),
    );
    let post = step(
        "message",
        "post",
        "Post the review",
        json!({
            "target": "step", "step": "review", "text": texts.post, "mode": "next", "wait": true,
        }),
    );
    let edge = |id: &str, source: &Node, port: &str, target: &Node| Edge {
        id: id.into(),
        source: source.id.clone(),
        source_port: port.into(),
        target: target.id.clone(),
    };
    let edges = vec![
        edge("e-review", &watch, "out", &review),
        edge("e-needed", &review, "out", &needed),
        edge("e-approve", &needed, "true", &approve),
        edge("e-post", &approve, "approved", &post),
    ];
    let mut graph = Graph {
        nodes: vec![watch, review, needed, approve, post],
        edges,
    };
    let places = arrange(&graph);
    for node in &mut graph.nodes {
        node.position = places.get(&node.id).copied().unwrap_or(node.position);
    }
    Definition {
        name: Preset::Reviews.name().into(),
        description: "Reviews the pull requests waiting for you on GitHub and follows them up as \
            they change."
            .into(),
        graph,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::words::{Nameless, step_summary};
    use agent_studio_core::workflows::model::{
        AgentConfig, StartConfig, TriggerKind, config, graph_issues, read_definition, trigger_of,
    };

    #[test]
    fn review_requests_is_a_workflow_ready_to_run() {
        let actor = Actor::User {
            environment_id: Some("pc".into()),
        };
        let made =
            Preset::Reviews.definition(actor, "2026-12-22T10:00:00.000Z", "America/Sao_Paulo");
        let read = read_definition(&serde_json::to_value(&made).unwrap()).unwrap();
        assert_eq!(read, made, "the store reads it as it is");
        assert!(graph_issues(&made.graph).is_empty());
        let watch = &made.graph.nodes[0];
        assert_eq!(trigger_of(watch), TriggerKind::Watch);
        let settings: StartConfig = config(watch, "start");
        assert!(settings.watch.initial && settings.watch.script.contains("review-requested:@me"));
        assert_eq!(settings.hours.unwrap().timezone, "America/Sao_Paulo");
        assert_eq!(
            step_summary(watch, &Nameless),
            "Every 5 minutes · Mon–Fri 08:00–20:00"
        );
        let review: AgentConfig = config(&made.graph.nodes[1], "agent");
        assert!(
            review
                .prompt
                .contains("reply with exactly: Nothing to post.")
        );
        // Posting goes with the commit the draft covers.
        assert!(
            made.graph.nodes[4].config["text"]
                .as_str()
                .unwrap()
                .contains("commit_id")
        );
        let rows: Vec<f64> = made
            .graph
            .nodes
            .iter()
            .map(|node| node.position.y)
            .collect();
        assert!(
            rows.is_sorted_by(|above, below| above < below),
            "one below another"
        );
    }
}
