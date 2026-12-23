//! What a workflow's graph shows (src/lib/workflow-view.ts): a card for each step, plan task, agent
//! or question with its state, and the connections between them. A run's cards read their chats'
//! live state, so an agent's card says what it does now.
mod mission;

pub use mission::{ORCHESTRATOR, mission_cards, orchestrator_card};

use super::{
    steps::{node_ports, port_label, step_icon, takes_input},
    words::{Names, step_summary},
};
use agent_studio_core::workflows::{
    layout,
    model::{Activation, Definition, Graph, Issue, Position, Run, RunStatus, Stage, WaitFor},
};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// How wide every card is; how tall it is comes of what it holds.
pub const CARD_WIDTH: f64 = 248.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CardStatus {
    #[default]
    Idle,
    Planned,
    Queued,
    Running,
    Waiting,
    /// It waits for the user.
    Attention,
    Done,
    /// It settled without running.
    Skipped,
    Failed,
    Stopped,
}

impl CardStatus {
    pub fn text(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Planned => "Planned",
            Self::Queued => "Queued",
            Self::Running => "Running",
            Self::Waiting => "Waiting",
            Self::Attention => "Waiting for you",
            Self::Done => "Done",
            Self::Skipped => "Skipped",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardKind {
    #[default]
    Step,
    Orchestrator,
    Task,
    Agent,
    Question,
    /// A run of another workflow.
    Workflow,
}

/// The color a card's icon stands in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
    Plain,
    /// What starts or leads.
    Accent,
    /// An agent's work.
    Info,
    /// What turns to the user.
    Warning,
}

/// What a row of a card opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Chat(SharedString),
    Run(SharedString),
}

/// A chat or a run a card's step or task has.
#[derive(Clone, Debug, PartialEq)]
pub struct CardRow {
    pub id: SharedString,
    pub label: SharedString,
    pub status: CardStatus,
    pub detail: SharedString,
    pub opens: Option<Opens>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub id: SharedString,
    pub label: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub id: SharedString,
    pub at: Position,
    pub kind: CardKind,
    pub icon: &'static str,
    pub tint: Tint,
    pub title: SharedString,
    pub subtitle: SharedString,
    pub status: CardStatus,
    pub status_text: SharedString,
    pub rows: Vec<CardRow>,
    pub ports: Vec<Port>,
    /// Whether a connection leaves its error port, which shows then.
    pub fails_over: bool,
    /// Whether a connection may lead to it.
    pub input: bool,
    pub count: SharedString,
    /// What keeps its workflow from running.
    pub issue: SharedString,
    pub chat: Option<SharedString>,
    /// The run or the question it stands for.
    pub stands_for: Option<SharedString>,
    /// A step the ended run never reached, or a task it never began.
    pub unreached: bool,
    /// A trigger, of which a workflow keeps at least one.
    pub trigger: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: SharedString,
    pub source: SharedString,
    pub port: SharedString,
    pub target: SharedString,
    /// What it leads to works now.
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cards {
    pub cards: Vec<Card>,
    pub links: Vec<Link>,
}

/// What a run's cards read of its chats now.
pub trait Chats {
    /// What the chat's running reply does, in a few words, or none while none runs.
    fn doing(&self, chat: &str) -> Option<SharedString>;
    /// Whether its reply waits for an answer.
    fn asks(&self, chat: &str) -> bool;
    fn title(&self, chat: &str) -> Option<SharedString>;
}

fn tint(kind: &str) -> Tint {
    match kind {
        "start" => Tint::Accent,
        "agent" | "screen" => Tint::Info,
        "ask" | "confirm" | "notify" => Tint::Warning,
        _ => Tint::Plain,
    }
}

fn shared(text: impl Into<String>) -> SharedString {
    text.into().into()
}

fn port(id: &str) -> Port {
    Port {
        id: shared(id),
        label: port_label(id),
    }
}

/// The card of a graph's step, before what a run did with it.
fn step(graph: &Graph, at: usize, names: &dyn Names) -> Card {
    let node = &graph.nodes[at];
    let mut leaving = graph.edges.iter().filter(|edge| edge.source == node.id);
    Card {
        id: shared(&node.id),
        at: node.position,
        kind: CardKind::Step,
        icon: step_icon(node),
        tint: tint(&node.kind),
        title: shared(node.name()),
        subtitle: step_summary(node, names).into(),
        ports: node_ports(&node.kind).iter().map(|id| port(id)).collect(),
        fails_over: leaving.any(|edge| edge.source_port == "error"),
        input: takes_input(node),
        trigger: node.kind == "start",
        ..Card::default()
    }
}

fn links(graph: &Graph, active: impl Fn(&str) -> bool) -> Vec<Link> {
    let links = graph.edges.iter().map(|edge| Link {
        id: shared(&edge.id),
        source: shared(&edge.source),
        port: shared(&edge.source_port),
        target: shared(&edge.target),
        active: active(&edge.target),
    });
    links.collect()
}

/// A saved workflow's graph, as the editor shows it (`definitionCards`).
pub fn definition_cards(definition: &Definition, issues: &[Issue], names: &dyn Names) -> Cards {
    let graph = &definition.graph;
    let cards = (0..graph.nodes.len()).map(|at| {
        let mut card = step(graph, at, names);
        let mut issues = issues.iter();
        let blocks = issues
            .find(|issue| issue.blocking && issue.node_id.as_deref() == Some(&graph.nodes[at].id));
        card.issue = blocks
            .map(|issue| shared(&issue.message))
            .unwrap_or_default();
        card
    });
    Cards {
        cards: cards.collect(),
        links: links(graph, |_| false),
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

pub fn activation_status(activation: &Activation) -> CardStatus {
    match activation.status {
        Stage::Waiting if activation.wait_for == Some(WaitFor::Question) => CardStatus::Attention,
        Stage::Waiting => CardStatus::Waiting,
        Stage::Running if gated(activation) => CardStatus::Waiting,
        Stage::Running => CardStatus::Running,
        Stage::Queued => CardStatus::Queued,
        Stage::Done => CardStatus::Done,
        Stage::Failed => CardStatus::Failed,
        Stage::Stopped => CardStatus::Stopped,
        Stage::Skipped => CardStatus::Skipped,
    }
}

pub fn child_status(status: RunStatus) -> CardStatus {
    match status {
        RunStatus::Running => CardStatus::Running,
        RunStatus::Paused => CardStatus::Waiting,
        RunStatus::Completed => CardStatus::Done,
        RunStatus::Failed => CardStatus::Failed,
        RunStatus::Stopped => CardStatus::Stopped,
    }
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

/// A static run's graph: its steps with what each did, and does now (`staticRunCards`).
pub fn static_run_cards(run: &Run, chats: &dyn Chats, names: &dyn Names) -> Cards {
    let placed = flows_sideways(&run.graph).then(|| layout::arrange(&run.graph));
    let mut by_node: HashMap<&str, Vec<&Activation>> = HashMap::new();
    for activation in &run.activations {
        by_node
            .entry(&activation.node_id)
            .or_default()
            .push(activation);
    }
    let none = Vec::new();
    let mut cards = Vec::with_capacity(run.graph.nodes.len());
    for (at, node) in run.graph.nodes.iter().enumerate() {
        let activations = by_node.get(node.id.as_str()).unwrap_or(&none);
        let order = [
            CardStatus::Attention,
            CardStatus::Running,
            CardStatus::Waiting,
            CardStatus::Queued,
            CardStatus::Failed,
            CardStatus::Stopped,
            CardStatus::Done,
            CardStatus::Skipped,
        ];
        let of = |status: CardStatus| {
            let mut activations = activations.iter();
            activations.find(|activation| activation_status(activation) == status)
        };
        let current = order
            .into_iter()
            .find_map(|status| Some((status, of(status)?)));
        let status = current.map_or(CardStatus::Idle, |(status, _)| status);
        let current = current.map(|(_, activation)| activation);
        let wait = current.and_then(|activation| said(&activation.wait));
        let error = current.and_then(|activation| said(&activation.error));
        let mut card = step(&run.graph, at, names);
        if let Some(place) = placed.as_ref().and_then(|placed| placed.get(&node.id)) {
            card.at = *place;
        }
        if let Some(said) = wait.clone().or(error) {
            card.subtitle = said;
        }
        card.status = status;
        card.status_text = wait.unwrap_or_else(|| status.text().into());
        card.rows = chat_rows(activations, chats);
        for activation in activations {
            let child = activation.child_run_id.as_ref();
            let child = child.and_then(|id| run.children.iter().find(|child| child.run_id == *id));
            card.rows.extend(child.map(|child| CardRow {
                id: shared(&child.run_id),
                label: shared(&child.title),
                status: child_status(child.status),
                detail: SharedString::default(),
                opens: Some(Opens::Run(shared(&child.run_id))),
            }));
        }
        let mut loops = activations.iter().filter_map(|one| one.repeats.as_ref());
        card.count = match loops.next() {
            Some(repeats) => format!("{}/{}", repeats.finished.len(), repeats.items.len()).into(),
            None if activations.len() > 1 => format!("×{}", activations.len()).into(),
            None => SharedString::default(),
        };
        card.unreached = !run.status.active() && activations.is_empty();
        cards.push(card);
    }
    let going: HashSet<SharedString> = cards
        .iter()
        .filter(|card| matches!(card.status, CardStatus::Running | CardStatus::Queued))
        .map(|card| card.id.clone())
        .collect();
    Cards {
        links: links(&run.graph, |target| going.contains(target)),
        cards,
    }
}

/// The chats of a step, each with how its latest run in it stands.
fn chat_rows(activations: &[&Activation], chats: &dyn Chats) -> Vec<CardRow> {
    let mut of_chats: Vec<(&String, &Activation)> = Vec::new();
    for activation in activations {
        let Some(chat) = activation
            .conversation_id
            .as_ref()
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        match of_chats.iter_mut().find(|(known, _)| *known == chat) {
            Some(known) => known.1 = activation,
            None => of_chats.push((chat, activation)),
        }
    }
    let rows = of_chats.into_iter().map(|(chat, activation)| {
        let doing = chats.doing(chat);
        let label = match item_of(activation) {
            Some(item) => format!("Item {item}").into(),
            None => {
                let title = chats.title(chat).unwrap_or_default();
                let last = title.rsplit(" · ").next().filter(|part| !part.is_empty());
                last.map_or_else(|| "Chat".into(), shared)
            }
        };
        CardRow {
            id: shared(chat),
            label,
            status: match doing {
                Some(_) => CardStatus::Running,
                None => activation_status(activation),
            },
            detail: doing
                .or_else(|| said(&activation.wait))
                .or_else(|| said(&activation.error))
                .unwrap_or_default(),
            opens: Some(Opens::Chat(shared(chat))),
        }
    });
    rows.collect()
}

/// Whether steps were laid out from left to right, as before graphs flowed downwards (2026-10-19):
/// most connections run sideways rather than down (`flowsSideways`).
pub fn flows_sideways(graph: &Graph) -> bool {
    let places: HashMap<&str, Position> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.position))
        .collect();
    let (mut sideways, mut down) = (0, 0);
    for edge in &graph.edges {
        let ends = (
            places.get(edge.source.as_str()),
            places.get(edge.target.as_str()),
        );
        let (Some(from), Some(to)) = ends else {
            continue;
        };
        if edge.source == edge.target {
            continue;
        }
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        if dx > dy.abs() {
            sideways += 1;
        } else if dy > 0.0 {
            down += 1;
        }
    }
    sideways > down
}

impl Card {
    /// About how tall it is, for laying cards out, so that what a line of it says never moves the
    /// others (`cardHeight`).
    fn usual_height(&self) -> f64 {
        let subtitle = if self.subtitle.is_empty() { 0.0 } else { 18.0 };
        74.0 + subtitle + self.rows.len() as f64 * 30.0
    }

    /// Whether `other` is drawn as it is, wherever each lies.
    pub fn draws_as(&self, other: &Self) -> bool {
        let here = Self {
            at: self.at,
            ..other.clone()
        };
        *self == here
    }

    /// The ports along its bottom, in order: what a failure leaves by is at its side.
    pub fn outputs(&self) -> impl Iterator<Item = &Port> {
        self.ports.iter().filter(|port| port.id != "error")
    }

    pub fn has_error_port(&self) -> bool {
        self.ports.iter().any(|port| port.id == "error")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::{
        fixtures::{AT, activation, definition, edge, id, node, run},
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
        fn title(&self, _: &str) -> Option<SharedString> {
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
        fn title(&self, chat: &str) -> Option<SharedString> {
            (chat == id("busy")).then(|| "Flow · Draft".into())
        }
    }

    pub fn find<'a>(graph: &'a Cards, id: &str) -> &'a Card {
        let mut cards = graph.cards.iter();
        cards
            .find(|card| card.id == id)
            .unwrap_or_else(|| panic!("no card {id}"))
    }

    pub fn link<'a>(graph: &'a Cards, id: &str) -> &'a Link {
        let mut links = graph.links.iter();
        links
            .find(|link| link.id == id)
            .unwrap_or_else(|| panic!("no connection {id}"))
    }

    #[test]
    fn the_editors_cards_say_what_keeps_a_workflow_from_running() {
        let definition = definition(json!({ "graph": {
            "nodes": [node("start", "start", 0., 0.), node("write", "agent", 0., 160.)],
            "edges": [edge("start", "out", "write"), edge("write", "error", "start")],
        } }));
        let issues = graph_issues(&definition.graph);
        let graph = definition_cards(&definition, &issues, &Nameless);
        assert_eq!(graph.cards[0].issue, "");
        assert_eq!(graph.cards[1].issue, "write: write a prompt.");
        assert!(graph.cards[1].fails_over && graph.cards[1].has_error_port());
        assert_eq!(graph.cards[1].outputs().count(), 1);
        assert!(graph.cards[0].trigger && !graph.cards[0].input);
        assert!(graph.links.iter().all(|link| !link.active));
    }

    #[test]
    fn a_runs_cards_show_what_each_step_did_and_does() {
        let run = run(json!({
            "graph": {
                "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 160.),
                    node("each", "loop", 0., 320.), node("list", "command", 0., 480.),
                    node("other", "end", 0., 640.)],
                "edges": [edge("start", "out", "draft"), edge("draft", "out", "each")],
            },
            "activations": [
                activation(1, "start", "done", json!({})),
                activation(2, "draft", "running", json!({ "conversationId": "#busy" })),
                activation(3, "draft", "failed", json!({ "conversationId": "#old", "scope": "x#2",
                    "error": "It broke." })),
                activation(4, "each", "running", json!({ "loop": { "items": ["a", "b", "c"],
                    "next": 2, "done": 1, "outputs": ["x"], "parallel": false, "finished": [0] } })),
                activation(5, "list", "running", json!({ "wait": "Waiting for the computer",
                    "job": { "environmentId": "#pc", "id": "#job" } })),
            ],
        }));
        let graph = static_run_cards(&run, &Talking, &Nameless);
        assert_eq!(find(&graph, "start").status, CardStatus::Done);
        let draft = find(&graph, "draft");
        assert_eq!(
            (draft.status, draft.count.as_ref()),
            (CardStatus::Running, "×2")
        );
        assert_eq!(draft.rows[0].label, "Draft");
        assert_eq!(draft.rows[0].detail, "Editing main.rs");
        assert_eq!(draft.rows[1].label, "Item 3");
        assert_eq!(draft.rows[1].detail, "It broke.");
        assert_eq!(draft.rows[1].status, CardStatus::Failed);
        assert_eq!(find(&graph, "each").count, "1/3");
        // It waits at its computer's reservations gate.
        let list = find(&graph, "list");
        assert_eq!(list.status, CardStatus::Waiting);
        assert_eq!(list.status_text, "Waiting for the computer");
        assert!(!find(&graph, "other").unreached, "the run goes on");
        assert!(link(&graph, "start-draft").active && link(&graph, "draft-each").active);
    }

    #[test]
    fn what_an_ended_run_never_reached_stands_back() {
        let run = run(json!({
            "status": "completed", "endedAt": AT,
            // Laid out sideways, as before graphs flowed downwards.
            "graph": {
                "nodes": [node("start", "start", 0., 0.), node("a", "end", 328., 0.),
                    node("b", "end", 656., 0.)],
                "edges": [edge("start", "out", "a"), edge("a", "out", "b")],
            },
            "activations": [activation(1, "start", "done", json!({}))],
        }));
        let graph = static_run_cards(&run, &Quiet, &Nameless);
        assert!(!graph.cards[0].unreached && graph.cards[1].unreached);
        assert!(graph.cards[1].at.y > graph.cards[0].at.y, "laid out again");
        assert!(!flows_sideways(&Graph::default()));
    }
}
