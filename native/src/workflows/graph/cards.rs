//! The cards of a saved workflow and of a run of one: each step with what it does, or with what came of
//! it, where it stands and which way it went.
use super::{
    Asks, Card, Cards, Chats, Lies, Link, Status, Way, Went, aside, family,
    says::{self, Part, Telling},
    values::Values,
};
use crate::{
    format,
    workflows::{
        steps::{node_ports, step_icon, takes_input},
        words::Names,
    },
};
use agent_studio_core::workflows::model::{
    Activation, ConfirmConfig, Definition, Graph, Issue, MessageRef, Node, Position, Run,
    RunStatus, Stage, WaitFor, config,
};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

fn shared(text: impl Into<String>) -> SharedString {
    text.into().into()
}

/// The ways out of a step: the first goes straight down, the second to its side. One that can fail has
/// a way for that where `fails` says so.
pub fn ways(node: &Node, fails: bool) -> Vec<(&'static str, SharedString)> {
    let or = |text: String, other: &str| match text.trim() {
        "" => other.to_owned(),
        text => text.to_owned(),
    };
    match node.kind.as_str() {
        "condition" => vec![("true", "Yes".into()), ("false", "No".into())],
        "loop" => vec![("done", "After all".into()), ("each", "Each one".into())],
        "confirm" => {
            let own: ConfirmConfig = config(node, "confirm");
            vec![
                ("approved", or(own.approve, "Approve").into()),
                ("rejected", or(own.reject, "Reject").into()),
            ]
        }
        "end" => Vec::new(),
        kind if fails && node_ports(kind).contains(&"error") => {
            vec![("out", SharedString::default()), ("error", "Fails".into())]
        }
        _ => vec![("out", SharedString::default())],
    }
}

/// The steps something leaves where they fail.
fn failing(graph: &Graph) -> HashSet<&str> {
    let edges = graph
        .edges
        .iter()
        .filter(|edge| edge.source_port == "error");
    edges.map(|edge| edge.source.as_str()).collect()
}

fn card(node: &Node, fails: bool, away: (f64, f64)) -> Card {
    let ways = ways(node, fails).into_iter().map(|(port, name)| Way {
        port: port.into(),
        name,
        took: None,
    });
    Card {
        id: shared(&node.id),
        icon: step_icon(node),
        family: family(&node.kind),
        title: shared(node.name()),
        ways: ways.collect(),
        away,
        input: takes_input(node),
        start: node.kind == "start",
        ..Card::default()
    }
}

fn links(graph: &Graph, went: impl Fn(usize) -> Went) -> Vec<Link> {
    let links = graph.edges.iter().enumerate().map(|(at, edge)| Link {
        id: shared(&edge.id),
        source: shared(&edge.source),
        port: shared(&edge.source_port),
        target: shared(&edge.target),
        went: went(at),
    });
    links.collect()
}

/// A saved workflow's graph as one edits it. `fails` are the steps whose way for a failure shows though
/// nothing leaves by it yet.
pub fn definition_cards(
    definition: &Definition,
    issues: &[Issue],
    fails: &HashSet<SharedString>,
    names: &dyn Names,
) -> Cards {
    let graph = &definition.graph;
    let telling = Telling {
        graph,
        names,
        was: None,
    };
    let (away, leaves) = (aside(graph), failing(graph));
    let cards = graph.nodes.iter().map(|node| {
        let own = leaves.contains(node.id.as_str()) || fails.contains(node.id.as_str());
        let by = away.get(&node.id).copied().unwrap_or_default();
        let mut issues = issues.iter();
        let issue = issues.find(|issue| issue.blocking && issue.node_id.as_ref() == Some(&node.id));
        Card {
            says: says::says(node, &telling),
            issue: issue
                .map(|issue| shared(&issue.message))
                .unwrap_or_default(),
            ..card(node, own, by)
        }
    });
    Cards {
        cards: cards.collect(),
        links: links(graph, |_| Went::Plain),
        lies: Lies::Steps,
    }
}

/// Whether a Command step's job waits at its computer's reservations gate before it starts.
pub fn gated(activation: &Activation) -> bool {
    let waits = activation
        .wait
        .as_ref()
        .is_some_and(|wait| !wait.is_empty());
    activation.status == Stage::Running && activation.job.is_some() && waits
}

pub fn activation_status(activation: &Activation) -> Status {
    match activation.status {
        Stage::Waiting if activation.wait_for == Some(WaitFor::Question) => Status::Attention,
        Stage::Waiting => Status::Waiting,
        Stage::Running if gated(activation) => Status::Waiting,
        Stage::Running => Status::Running,
        Stage::Queued => Status::Queued,
        Stage::Done => Status::Done,
        Stage::Failed => Status::Failed,
        Stage::Stopped => Status::Stopped,
        Stage::Skipped => Status::Skipped,
    }
}

pub fn child_status(status: RunStatus) -> Status {
    super::status_of(status)
}

/// The loop item a step ran for, from 1.
pub fn item_of(activation: &Activation) -> Option<u64> {
    if activation.scope.is_empty() {
        return None;
    }
    let index = activation.scope.rsplit('#').next()?;
    index.parse::<u64>().ok().map(|index| index + 1)
}

fn said(text: &Option<String>) -> Option<SharedString> {
    let text = text.as_ref().filter(|text| !text.is_empty())?;
    Some(shared(text))
}

/// How long a step took, in milliseconds, once it ended.
pub fn took(step: &Activation) -> Option<i64> {
    let began = format::parse(step.started_at.as_ref().unwrap_or(&step.created_at))?;
    let ended = format::parse(step.ended_at.as_ref()?)?;
    Some((ended - began).max(0))
}

/// Which of a step's runs its card tells of: what goes on or went wrong before what is done.
fn current<'a>(steps: &[&'a Activation]) -> Option<(Status, &'a Activation)> {
    const ORDER: [Status; 8] = [
        Status::Attention,
        Status::Running,
        Status::Waiting,
        Status::Queued,
        Status::Failed,
        Status::Stopped,
        Status::Done,
        Status::Skipped,
    ];
    ORDER.into_iter().find_map(|status| {
        let mut steps = steps.iter().rev();
        steps
            .find(|step| activation_status(step) == status)
            .map(|step| (status, *step))
    })
}

/// The graph of a run: its steps with what came of each, and what each does now.
pub fn run_cards(run: &Run, chats: &dyn Chats, names: &dyn Names) -> Cards {
    let graph = &run.graph;
    let mut by_node: HashMap<&str, Vec<&Activation>> = HashMap::new();
    for step in &run.activations {
        by_node.entry(&step.node_id).or_default().push(step);
    }
    let replies = |from: &MessageRef| chats.said(&from.conversation_id, &from.message_id);
    let values = Values {
        run,
        replies: &replies,
    };
    let was = |path: &str| values.text(path);
    let filled = Telling {
        graph,
        names,
        was: Some(&was),
    };
    let plain = Telling {
        graph,
        names,
        was: None,
    };
    let away = if flows_sideways(graph) {
        HashMap::new()
    } else {
        aside(graph)
    };
    let leaves = failing(graph);
    let cards = graph.nodes.iter().map(|node| {
        let steps = by_node
            .get(node.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let by = away.get(&node.id).copied().unwrap_or_default();
        let mut card = card(node, leaves.contains(node.id.as_str()), by);
        let Some((status, step)) = current(steps) else {
            card.says = says::says(node, &plain);
            return card;
        };
        card.status = match status {
            Status::Running | Status::Queued | Status::Waiting
                if run.status == RunStatus::Paused =>
            {
                Status::Held
            }
            status => status,
        };
        let came = (status == Status::Done).then(|| says::came(node, step, &values, &plain));
        card.says = came.flatten().unwrap_or_else(|| says::says(node, &filled));
        if status.goes_on() {
            let chat = step.conversation_id.as_deref();
            let wait = said(&step.wait)
                .filter(|_| status != Status::Attention)
                .map(Part::Small);
            card.says.extend(says::doing(chat, chats).or(wait));
            let began = step.started_at.as_ref().unwrap_or(&step.created_at);
            card.began = format::parse(began);
        }
        if status == Status::Failed {
            card.why = said(&step.error).unwrap_or_default();
        }
        let mut loops = steps.iter().rev().filter_map(|step| step.repeats.as_ref());
        card.count = match loops.next() {
            Some(state) if state.finished.len() < state.items.len() => {
                format!("{}/{}", state.finished.len(), state.items.len()).into()
            }
            None if steps.len() > 1 => format!("{}×", steps.len()).into(),
            _ => SharedString::default(),
        };
        card.took = took(step).filter(|took| *took >= 2000);
        let left: HashSet<&str> = steps
            .iter()
            .filter_map(|step| step.output.as_ref()?.port.as_deref())
            .collect();
        for way in card.ways.iter_mut().filter(|_| !left.is_empty()) {
            way.took = Some(left.contains(&*way.port));
        }
        let mut asked = run.questions.iter().filter(|asked| asked.pending());
        let asked = asked.find(|asked| asked.activation_id.as_ref() == Some(&step.id));
        card.asks = asked.and_then(|asked| {
            let buttons = asked.confirm.as_ref()?;
            Some(Asks {
                question: shared(&asked.id),
                yes: shared(&buttons.approve),
                no: shared(&buttons.reject),
            })
        });
        card
    });
    let cards = cards.collect();
    let came = |at: usize| {
        let edge = &graph.edges[at];
        let steps = |node: &str| by_node.get(node).map(Vec::as_slice).unwrap_or_default();
        let by_it = |step: &&&Activation| {
            let from = step.from.as_ref().and_then(|from| from.edge_id.as_ref());
            from == Some(&edge.id)
        };
        if steps(&edge.target).iter().any(|step| by_it(&step)) {
            return Went::Done;
        }
        // A step several lines lead to names one of them alone.
        let left = steps(&edge.source).iter().any(|step| {
            let port = step
                .output
                .as_ref()
                .and_then(|output| output.port.as_deref());
            step.status == Stage::Done && port.unwrap_or("out") == edge.source_port
        });
        match left && !steps(&edge.target).is_empty() {
            true => Went::Done,
            false => Went::Ahead,
        }
    };
    Cards {
        cards,
        links: links(graph, came),
        lies: Lies::Steps,
    }
}

/// Whether steps were laid out from left to right, as before graphs flowed downwards (2026-10-19):
/// most connections run sideways rather than down.
pub fn flows_sideways(graph: &Graph) -> bool {
    let places: HashMap<&str, Position> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.position))
        .collect();
    let (mut sideways, mut down) = (0, 0);
    for edge in graph.edges.iter().filter(|edge| edge.source != edge.target) {
        let ends = (
            places.get(edge.source.as_str()),
            places.get(edge.target.as_str()),
        );
        let (Some(from), Some(to)) = ends else {
            continue;
        };
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        if dx > dy.abs() {
            sideways += 1;
        } else if dy > 0. {
            down += 1;
        }
    }
    sideways > down
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::workflows::{
        fixtures::{AT, activation, definition, edge, id, node, run},
        graph::says::Bit,
        words::Nameless,
    };
    use agent_studio_core::workflows::model::graph_issues;
    use serde_json::json;

    pub struct Quiet;
    impl Chats for Quiet {
        fn doing(&self, _: &str) -> Option<SharedString> {
            None
        }
        fn asks(&self, _: &str) -> bool {
            false
        }
        fn said(&self, _: &str, _: &str) -> Option<String> {
            None
        }
        fn last(&self, _: &str) -> Option<String> {
            None
        }
    }

    pub struct Talking;
    impl Chats for Talking {
        fn doing(&self, chat: &str) -> Option<SharedString> {
            (chat == id("busy")).then(|| "Editing main.rs".into())
        }
        fn asks(&self, chat: &str) -> bool {
            chat == id("asks")
        }
        fn said(&self, chat: &str, _: &str) -> Option<String> {
            (chat == id("said")).then(|| "It is done.".into())
        }
        fn last(&self, chat: &str) -> Option<String> {
            (chat == id("apart")).then(|| "Found two.".into())
        }
    }

    pub fn find<'a>(graph: &'a Cards, id: &str) -> &'a Card {
        graph.card(id).unwrap_or_else(|| panic!("no card {id}"))
    }

    pub fn link<'a>(graph: &'a Cards, id: &str) -> &'a Link {
        let mut links = graph.links.iter();
        links
            .find(|link| link.id == id)
            .unwrap_or_else(|| panic!("no connection {id}"))
    }

    fn text(card: &Card) -> String {
        let bits = |bits: &[Bit]| -> String {
            let bits = bits.iter().map(|bit| match bit {
                Bit::Text(text) | Bit::Was(text) => text.to_string(),
                Bit::Value(value) => format!("[{}]", value.name),
            });
            bits.collect()
        };
        let parts = card.says.iter().map(|part| match part {
            Part::Text(own) | Part::Test(own) => bits(own),
            Part::Missing(asks) => format!("({asks})"),
            Part::Plain(text) | Part::Code(text) | Part::Small(text) | Part::Goal(text) => {
                text.to_string()
            }
            Part::Pills(all) => all.join("|"),
            Part::Who(who) => who.model.to_string(),
        });
        parts.collect::<Vec<_>>().join(" / ")
    }

    #[test]
    fn a_step_says_what_it_does_with_values_by_their_names() {
        let more = |mut whole: serde_json::Value, config: serde_json::Value| {
            whole["config"] = config;
            whole
        };
        let definition = definition(json!({ "graph": {
            "nodes": [
                more(node("start", "start", 0., 0.), json!({ "inputs": [
                    { "name": "change", "label": "What to change" },
                    { "name": "into", "label": "Into" }] })),
                more(node("draft", "agent", 0., 0.), json!({ "provider": "claude",
                    "model": "opus", "prompt": "{{input.change}}\n\nKeep it small." })),
                more(node("passed", "condition", 0., 0.), json!({ "left": "{{draft.output}}",
                    "op": "equals", "right": "0" })),
                node("mend", "message", 0., 0.),
                more(node("morning", "start", 0., 0.), json!({ "trigger": "schedule",
                    "schedules": [{ "id": "a", "every": "weeks", "at": "07:00",
                        "days": [1, 2, 3, 4, 5], "timezone": "UTC" }] })),
            ],
            "edges": [edge("start", "out", "draft"), edge("draft", "error", "mend")],
        } }));
        let issues = graph_issues(&definition.graph);
        let graph = definition_cards(&definition, &issues, &HashSet::new(), &Nameless);
        assert_eq!(text(find(&graph, "start")), "Asks: What to change, into");
        assert_eq!(
            text(find(&graph, "draft")),
            "[What to change]\nKeep it small. / opus"
        );
        assert_eq!(text(find(&graph, "passed")), "[Its answer] is 0");
        assert_eq!(
            text(find(&graph, "mend")),
            "To a step / (What should it say?)"
        );
        assert_eq!(text(find(&graph, "morning")), "Every weekday at 7:00");
        // A way for a failure shows once something leaves by it.
        assert_eq!(find(&graph, "draft").ways.len(), 2);
        assert_eq!(find(&graph, "mend").ways.len(), 1);
        assert!(!find(&graph, "mend").issue.is_empty() && find(&graph, "start").start);
        let shown = HashSet::from(["mend".into()]);
        let graph = definition_cards(&definition, &issues, &shown, &Nameless);
        assert_eq!(find(&graph, "mend").ways[1].name, "Fails");
    }

    #[test]
    fn a_runs_cards_show_what_came_of_each_step_and_what_goes_on() {
        let run = run(json!({
            "inputs": { "topic": "The toolbar" },
            "graph": {
                "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 160.),
                    node("each", "loop", 0., 320.), node("list", "command", 0., 480.),
                    node("other", "end", 0., 640.), node("post", "confirm", 0., 800.)],
                "edges": [edge("start", "out", "draft"), edge("draft", "out", "each"),
                    edge("post", "approved", "other")],
            },
            "activations": [
                activation(1, "start", "done", json!({})),
                activation(2, "draft", "failed", json!({ "conversationId": "#old", "scope": "x#2",
                    "error": "It broke." })),
                activation(3, "draft", "running", json!({ "conversationId": "#busy" })),
                activation(4, "each", "running", json!({ "loop": { "items": ["a", "b", "c"],
                    "next": 2, "done": 1, "outputs": ["x"], "parallel": false, "finished": [0] } })),
                activation(5, "list", "running", json!({ "wait": "Waiting for the computer",
                    "job": { "environmentId": "#pc", "id": "#job" } })),
                activation(6, "post", "waiting", json!({ "waitFor": "question" })),
            ],
            "questions": [{ "id": "#q", "revision": 0, "status": "pending", "source": "step",
                "activationId": "#activation 6", "confirm": { "approve": "Post", "reject": "Skip" },
                "createdAt": AT, "questions": [{ "id": "answer", "question": "Post it?" }] }],
        }));
        let graph = run_cards(&run, &Talking, &Nameless);
        let start = find(&graph, "start");
        assert_eq!(
            (start.status, text(start).as_str()),
            (Status::Done, "The toolbar")
        );
        let draft = find(&graph, "draft");
        assert_eq!(
            (draft.status, draft.count.as_ref()),
            (Status::Running, "2×")
        );
        assert!(text(draft).ends_with("Editing main.rs") && draft.began.is_some());
        assert_eq!(find(&graph, "each").count, "1/3");
        // It waits at its computer's reservations gate.
        let list = find(&graph, "list");
        assert_eq!(list.status, Status::Waiting);
        assert!(text(list).ends_with("Waiting for the computer"));
        let post = find(&graph, "post");
        assert_eq!(post.status, Status::Attention);
        assert_eq!(post.asks.as_ref().unwrap().yes, "Post");
        assert_eq!(link(&graph, "start-draft").went, Went::Done);
        assert_eq!(link(&graph, "post-other").went, Went::Ahead);
    }

    #[test]
    fn a_step_that_ended_says_what_came_of_it() {
        let more = |mut whole: serde_json::Value, config: serde_json::Value| {
            whole["config"] = config;
            whole
        };
        let done = |second: u32, node: &str, output: serde_json::Value| {
            activation(
                second,
                node,
                "done",
                json!({ "output": output,
                "endedAt": "2026-12-22T10:01:00.000Z" }),
            )
        };
        let run = run(json!({
            "status": "completed", "endedAt": AT,
            "graph": {
                "nodes": [node("draft", "agent", 0., 0.), node("check", "command", 0., 160.),
                    more(node("passed", "condition", 0., 320.), json!({ "left": "{{check.output}}",
                        "op": "contains", "right": "0 errors" })),
                    node("end", "end", 0., 480.)],
                "edges": [edge("passed", "true", "end")],
            },
            "activations": [
                done(1, "draft", json!({ "port": "out",
                    "ref": { "conversationId": "#said", "messageId": "#m" } })),
                done(2, "check", json!({ "port": "out", "text": "one\ntwo\n0 errors\n" })),
                done(3, "passed", json!({ "port": "true" })),
            ],
        }));
        let graph = run_cards(&run, &Talking, &Nameless);
        assert!(text(find(&graph, "draft")).starts_with("It is done."));
        assert_eq!(find(&graph, "draft").took, Some(59_000));
        assert_eq!(text(find(&graph, "check")), "two\n0 errors");
        assert_eq!(text(find(&graph, "passed")), "one contains 0 errors");
        let ways: Vec<Option<bool>> = find(&graph, "passed")
            .ways
            .iter()
            .map(|way| way.took)
            .collect();
        assert_eq!(ways, [Some(true), Some(false)]);
        // What the run never reached stands back.
        assert_eq!(find(&graph, "end").status, Status::Idle);
        assert!(!flows_sideways(&Graph::default()));
    }
}
