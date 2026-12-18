//! One projection of a definition, static run or dynamic mission for both GPUI targets.
//! Resolve IDs once, outside the render and animation paths.
use super::{
    catalog::Catalog,
    labels::{icon_key, join, nonempty, step, string},
    layout::{self, Link, Pos, Rect, Vertex, WIDTH, pos},
};
use std::collections::{HashMap, HashSet};
use studio_workflow::{
    Activation, GraphIssue, RunAgent, WorkflowGraph, WorkflowIndex, WorkflowRun, node_spec,
};

/// The order also chooses the first status on a step with parallel activations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(super) enum State {
    Attention,
    Running,
    Waiting,
    Queued,
    Failed,
    Stopped,
    Done,
    Skipped,
    Planned,
    #[default]
    Idle,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Attention => "Waiting for you",
            Self::Running => "Running",
            Self::Waiting => "Waiting",
            Self::Queued => "Queued",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Done => "Done",
            Self::Skipped => "Skipped",
            Self::Planned => "Planned",
        }
    }
    pub fn child(status: &str) -> Self {
        match status {
            "running" => Self::Running,
            "paused" => Self::Waiting,
            "completed" => Self::Done,
            "failed" => Self::Failed,
            _ => Self::Stopped,
        }
    }
    pub fn item(status: &str) -> Self {
        match status {
            "running" => Self::Running,
            "blocked" | "waiting" => Self::Waiting,
            "queued" => Self::Queued,
            "failed" | "lost" => Self::Failed,
            "stopped" | "cancelled" => Self::Stopped,
            "done" => Self::Done,
            "skipped" => Self::Skipped,
            "planned" => Self::Planned,
            _ => Self::Idle,
        }
    }
    pub fn activation(a: &Activation) -> Self {
        match a.status.as_str() {
            "waiting" if a.wait_for.as_deref() == Some("question") => Self::Attention,
            "running" if a.job.is_some() && a.wait.is_some() => Self::Waiting,
            status => Self::item(status),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Destination {
    Chat(String),
    Run(String),
}
#[derive(Clone, Default, Debug)]
pub(super) struct Row {
    pub label: String,
    pub state: State,
    pub detail: String,
    pub open: Option<Destination>,
}
#[derive(Clone, Default, Debug)]
pub(super) struct Card {
    pub id: String,
    pub kind: String,
    pub icon: String,
    pub at: Pos,
    pub title: String,
    pub subtitle: String,
    pub state: State,
    pub status: String,
    pub rows: Vec<Row>,
    pub input: bool,
    pub ports: &'static [&'static str],
    pub error_used: bool,
    pub count: String,
    pub issue: bool,
    pub open: Option<Destination>,
    pub unreached: bool,
}
impl Card {
    pub fn text_height(&self) -> f64 {
        if self.subtitle.is_empty() {
            0.
        } else if self.subtitle.chars().take(35).count() > 34 || self.subtitle.contains('\n') {
            38.
        } else {
            22.
        }
    }
    pub fn rows_top(&self) -> f64 {
        50. + self.text_height()
    }
    pub fn size(&self) -> Pos {
        let extra = if !self.rows.is_empty() {
            11. + 30. * self.rows.len() as f64
        } else if matches!(self.open, Some(Destination::Chat(_))) {
            30.
        } else {
            0.
        };
        pos(WIDTH, 46. + self.text_height() + extra)
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(self.at, self.size())
    }
    pub fn incoming(&self) -> Pos {
        self.at + pos(WIDTH * 0.5, 0.)
    }
    pub fn outgoing(&self, port: &str) -> Pos {
        let size = self.size();
        self.at
            + if port == "error" {
                pos(WIDTH, size.y / 2.)
            } else {
                pos(WIDTH * layout::port_slot(&self.kind, port), size.y)
            }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Edge {
    pub id: String,
    pub from: usize,
    pub port: String,
    pub to: usize,
    pub active: bool,
}
#[derive(Clone, Default, Debug)]
pub(super) struct Graph {
    pub cards: Vec<Card>,
    pub edges: Vec<Edge>,
    pub lookup: HashMap<String, usize>,
}

pub(super) fn item_number(scope: &str) -> Option<usize> {
    scope
        .rsplit('#')
        .next()?
        .parse::<usize>()
        .ok()?
        .checked_add(1)
}

impl Graph {
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.lookup.get(id).map(|i| &self.cards[*i])
    }
    pub fn definition(
        g: &WorkflowGraph,
        issues: &[GraphIssue],
        catalog: &Catalog,
        index: &WorkflowIndex,
    ) -> Self {
        let mut blocking = HashMap::new();
        for issue in issues.iter().filter(|i| i.blocking) {
            if let Some(id) = &issue.node_id {
                blocking.entry(id).or_insert(&issue.message);
            }
        }
        let mut out = Graph::default();
        for n in &g.nodes {
            let issue = blocking.get(&n.id);
            out.lookup.insert(n.id.clone(), out.cards.len());
            out.cards.push(Card {
                id: n.id.clone(),
                at: Pos::from(&n.position),
                kind: n.kind.clone(),
                icon: icon_key(n),
                title: n.label().into(),
                subtitle: issue.map_or_else(|| step(n, catalog, index), |s| s.to_string()),
                input: node_spec(&n.kind).is_none_or(|s| s.input),
                ports: studio_workflow::node_ports(&n.kind),
                issue: issue.is_some(),
                ..Default::default()
            });
        }
        for edge in &g.edges {
            let (Some(&from), Some(&to)) =
                (out.lookup.get(&edge.source), out.lookup.get(&edge.target))
            else {
                continue;
            };
            if edge.source_port == "error" {
                out.cards[from].error_used = true
            }
            out.edges.push(Edge {
                id: edge.id.clone(),
                from,
                port: edge.source_port.clone(),
                to,
                active: false,
            });
        }
        out
    }

    pub fn run(run: &WorkflowRun, catalog: &Catalog, index: &WorkflowIndex) -> Self {
        if run.mode == "dynamic" {
            return Self::mission(run, catalog);
        }
        let mut graph = Self::definition(&run.graph, &[], catalog, index);
        let mut groups = vec![vec![]; graph.cards.len()];
        let children: HashMap<_, _> = run.children.iter().map(|c| (&c.run_id, c)).collect();
        for a in &run.activations {
            if let Some(&i) = graph.lookup.get(&a.node_id) {
                groups[i].push(a)
            }
        }
        let reflow = layout::sideways(&run.graph).then(|| layout::arranged(&run.graph));
        for (i, card) in graph.cards.iter_mut().enumerate() {
            if let Some(at) = &reflow {
                card.at = at[i]
            }
            let group = &groups[i];
            let Some(&active) = group.iter().min_by_key(|a| State::activation(a)) else {
                card.unreached = !run.active();
                continue;
            };
            card.state = State::activation(active);
            card.status = active
                .wait
                .clone()
                .unwrap_or_else(|| card.state.label().into());
            if let Some(reason) = active.wait.as_ref().or(active.error.as_ref()) {
                card.subtitle = reason.clone()
            }
            if let Some(progress) = group.iter().find_map(|a| a.iteration.as_ref()) {
                card.count = format!("{}/{}", progress.finished.len(), progress.items.len())
            } else if group.len() > 1 {
                card.count = format!("×{}", group.len())
            }
            // Preserve first appearance order, showing each chat's latest attempt.
            let mut latest = Vec::new();
            let mut seen = HashMap::new();
            for &a in group {
                if let Some(id) = &a.conversation_id {
                    if let Some(&i) = seen.get(id) {
                        latest[i] = (id, a)
                    } else {
                        seen.insert(id, latest.len());
                        latest.push((id, a));
                    }
                }
            }
            for (id, a) in latest {
                let chat = catalog.chats.get(id);
                let live = chat.and_then(|c| c.activity.as_ref());
                let label = item_number(&a.scope)
                    .map(|n| format!("Item {n}"))
                    .or_else(|| {
                        chat.and_then(|c| c.title.rsplit(" · ").next())
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "Chat".into());
                card.rows.push(Row {
                    label,
                    state: if live.is_some() {
                        State::Running
                    } else {
                        State::activation(a)
                    },
                    detail: live
                        .or(a.wait.as_ref())
                        .or(a.error.as_ref())
                        .cloned()
                        .unwrap_or_default(),
                    open: Some(Destination::Chat(id.clone())),
                });
            }
            for a in group {
                if let Some(child) = a.child_run_id.as_ref().and_then(|id| children.get(id)) {
                    card.rows.push(Row {
                        label: child.title.clone(),
                        state: State::child(&child.status),
                        open: Some(Destination::Run(child.run_id.clone())),
                        ..Default::default()
                    });
                }
            }
        }
        for edge in &mut graph.edges {
            edge.active = matches!(graph.cards[edge.to].state, State::Running | State::Queued)
        }
        graph
    }

    fn mission(run: &WorkflowRun, catalog: &Catalog) -> Self {
        let session = run
            .sessions
            .iter()
            .rev()
            .find(|s| s.ended_at.is_none())
            .or_else(|| run.sessions.last());
        let activity = session
            .and_then(|s| catalog.chats.get(&s.conversation_id))
            .and_then(|c| c.activity.as_deref());
        let state = if run.status == "running" && activity.is_none() {
            State::Idle
        } else {
            State::child(&run.status)
        };
        let status = activity.unwrap_or_else(|| {
            if run.status == "paused" {
                "Paused"
            } else if run.active() {
                "Waiting for events"
            } else {
                state.label()
            }
        });
        let mut graph = Self::default();
        let mut pending = Vec::<(String, String, usize, bool)>::new();
        let mut add = |mut card: Card, sources: Vec<String>| {
            let index = graph.cards.len();
            if card.icon.is_empty() {
                card.icon = card.kind.clone()
            }
            if card.status.is_empty() {
                card.status = card.state.label().into()
            }
            graph.lookup.insert(card.id.clone(), index);
            for from in sources {
                let active = card.state == State::Running
                    || (card.kind == "ask" && card.state == State::Attention);
                pending.push((format!("{from}→{}", card.id), from, index, active));
            }
            if index > 0 {
                card.input = true
            }
            graph.cards.push(card);
        };
        let mut rows = vec![];
        if run.sessions.len() > 1 {
            rows.push(Row {
                label: format!("Session {}", run.sessions.len()),
                detail: format!("{} earlier", run.sessions.len() - 1),
                ..Default::default()
            });
        }
        add(
            Card {
                id: "orchestrator".into(),
                kind: "orchestrator".into(),
                title: "Orchestrator".into(),
                subtitle: session
                    .map(|s| {
                        join([
                            catalog.computer_name(&s.environment_id),
                            catalog.account_name(s.connection_id.as_deref()),
                        ])
                    })
                    .unwrap_or_else(|| "Starting".into()),
                rows,
                state,
                status: status.into(),
                ports: &["out"],
                open: session.map(|s| Destination::Chat(s.conversation_id.clone())),
                ..Default::default()
            },
            vec![],
        );
        let tasks: HashSet<_> = run.tasks.iter().map(|t| t.id.as_str()).collect();
        let mut assigned: HashMap<&str, Vec<Row>> = HashMap::new();
        let mut independent = vec![];
        for agent in run.agents.iter().filter(|a| a.role != "orchestrator") {
            if let Some(task) = agent.task_id.as_deref().filter(|t| tasks.contains(t)) {
                assigned
                    .entry(task)
                    .or_default()
                    .push(agent_row(agent, catalog));
            } else {
                independent.push(agent)
            }
        }
        let dependencies = |ids: &[String], known: &HashSet<&str>, prefix: &str| {
            let mut deps = ids
                .iter()
                .filter(|id| known.contains(id.as_str()))
                .map(|id| format!("{prefix}:{id}"))
                .collect::<Vec<_>>();
            if deps.is_empty() {
                deps.push("orchestrator".into())
            }
            deps
        };
        for task in &run.tasks {
            let rows = assigned.remove(task.id.as_str()).unwrap_or_default();
            let state = if rows.iter().any(|r| r.state == State::Attention) {
                State::Attention
            } else if rows.iter().any(|r| r.state == State::Running) {
                State::Running
            } else if !run.active() && matches!(task.status.as_str(), "running" | "blocked") {
                State::Stopped
            } else {
                State::item(&task.status)
            };
            add(
                Card {
                    id: format!("task:{}", task.id),
                    kind: "task".into(),
                    title: nonempty(&task.title, &task.id).into(),
                    subtitle: nonempty(&task.result, nonempty(&task.description, &task.phase))
                        .into(),
                    state,
                    rows,
                    ports: &["out"],
                    unreached: !run.active() && state == State::Planned,
                    ..Default::default()
                },
                dependencies(&task.depends_on, &tasks, "task"),
            );
        }
        let worker_ids: HashSet<_> = independent
            .iter()
            .map(|a| a.conversation_id.as_str())
            .collect();
        for agent in independent {
            let row = agent_row(agent, catalog);
            add(
                Card {
                    id: format!("agent:{}", agent.conversation_id),
                    kind: "agent".into(),
                    title: row.label,
                    subtitle: join([
                        catalog.computer_name(&agent.environment_id),
                        catalog.account_name(agent.connection_id.as_deref()),
                        &agent.model,
                    ]),
                    state: row.state,
                    status: row.detail,
                    open: row.open,
                    ports: &["out"],
                    ..Default::default()
                },
                dependencies(&agent.after, &worker_ids, "agent"),
            );
        }
        for q in run.questions.iter().filter(|q| q.source == "orchestrator") {
            let state = match q.status.as_str() {
                "pending" => State::Attention,
                "answered" => State::Done,
                _ => State::Stopped,
            };
            add(
                Card {
                    id: format!("question:{}", q.id),
                    kind: "ask".into(),
                    title: "Question".into(),
                    subtitle: q
                        .questions
                        .iter()
                        .map(|v| string(&v["question"]))
                        .collect::<Vec<_>>()
                        .join(" / "),
                    state,
                    ..Default::default()
                },
                vec!["orchestrator".into()],
            );
        }
        for c in &run.children {
            add(
                Card {
                    id: format!("workflow:{}", c.run_id),
                    kind: "workflow".into(),
                    title: c.title.clone(),
                    subtitle: "Workflow run".into(),
                    state: State::child(&c.status),
                    open: Some(Destination::Run(c.run_id.clone())),
                    ..Default::default()
                },
                vec!["orchestrator".into()],
            );
        }
        for (id, from, to, active) in pending {
            if let Some(&from) = graph.lookup.get(&from) {
                graph.edges.push(Edge {
                    id,
                    from,
                    port: "out".into(),
                    to,
                    active,
                })
            }
        }
        let nodes = graph
            .cards
            .iter()
            .map(|c| Vertex {
                id: &c.id,
                size: pos(
                    WIDTH,
                    74. + if c.subtitle.is_empty() { 0. } else { 18. } + c.rows.len() as f64 * 30.,
                ),
            })
            .collect::<Vec<_>>();
        let links = graph.edges.iter().map(|edge| Link {
            source: &graph.cards[edge.from].id,
            target: &graph.cards[edge.to].id,
            slot: 0.5,
        });
        let positions = layout::layered(&nodes, links, pos(32., 56.));
        for (card, at) in graph.cards.iter_mut().zip(positions) {
            card.at = at
        }
        graph
    }
}

fn agent_row(agent: &RunAgent, catalog: &Catalog) -> Row {
    let chat = catalog.chats.get(&agent.conversation_id);
    let mut state = State::item(&agent.status);
    if state == State::Running && chat.is_some_and(|c| c.asking) {
        state = State::Attention
    }
    let detail = chat
        .and_then(|c| c.activity.clone())
        .or_else(|| agent.wait.clone())
        .unwrap_or_else(|| {
            if state == State::Done {
                catalog.computer_name(&agent.environment_id).into()
            } else {
                String::new()
            }
        });
    Row {
        label: agent.title.clone(),
        state,
        detail,
        open: Some(Destination::Chat(agent.conversation_id.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::super::catalog::ChatInfo;
    use super::*;
    use studio_workflow::{
        ChildRun, CommandJob, MissionTask, OrchestratorSession, RunQuestion, WorkflowNode,
    };
    #[test]
    fn gate_and_question_precedence_and_chat_attempt_deduplication() {
        let mut run = WorkflowRun {
            status: "completed".into(),
            ..Default::default()
        };
        for id in ["agent", "end"] {
            run.graph.nodes.push(WorkflowNode {
                id: id.into(),
                kind: id.into(),
                ..Default::default()
            })
        }
        let mut a = Activation {
            node_id: "agent".into(),
            conversation_id: Some("one".into()),
            status: "running".into(),
            wait: Some("Slot".into()),
            job: Some(CommandJob::default()),
            ..Default::default()
        };
        assert_eq!(State::activation(&a), State::Waiting);
        run.activations.push(a.clone());
        a.scope = "each#3".into();
        a.status = "waiting".into();
        a.wait_for = Some("question".into());
        a.child_run_id = Some("child".into());
        run.activations.push(a);
        run.children.push(ChildRun {
            run_id: "child".into(),
            title: "Nested".into(),
            status: "failed".into(),
            ..Default::default()
        });
        let g = Graph::run(&run, &Catalog::default(), &WorkflowIndex::default());
        let card = g.card("agent").unwrap();
        assert_eq!(card.state, State::Attention);
        assert_eq!(card.count, "×2");
        assert_eq!(card.rows.len(), 2);
        assert_eq!(card.rows[0].label, "Item 4");
        assert_eq!(card.rows[1].state, State::Failed);
        assert!(g.card("end").unwrap().unreached);
    }
    #[test]
    fn mission_attaches_current_session_tasks_children_and_free_workers() {
        let mut catalog = Catalog::default();
        catalog.chats.insert(
            "a".into(),
            ChatInfo {
                asking: true,
                ..Default::default()
            },
        );
        let mut run = WorkflowRun {
            mode: "dynamic".into(),
            status: "running".into(),
            ..Default::default()
        };
        for id in ["one", "two"] {
            run.sessions.push(OrchestratorSession {
                conversation_id: id.into(),
                ended_at: (id == "one").then(String::new),
                ..Default::default()
            });
            run.tasks.push(MissionTask {
                id: id.into(),
                depends_on: vec!["one".into()].into_iter().filter(|v| v != id).collect(),
                status: "planned".into(),
                ..Default::default()
            });
        }
        for id in ["a", "b", "c"] {
            run.agents.push(RunAgent {
                conversation_id: id.into(),
                status: "running".into(),
                task_id: (id == "a").then(|| "two".into()),
                after: vec!["b".into()].into_iter().filter(|v| v != id).collect(),
                ..Default::default()
            });
        }
        run.questions.push(RunQuestion {
            id: "q".into(),
            status: "pending".into(),
            source: "orchestrator".into(),
            ..Default::default()
        });
        run.children.push(ChildRun {
            run_id: "r".into(),
            ..Default::default()
        });
        let g = Graph::run(&run, &catalog, &WorkflowIndex::default());
        assert_eq!(
            g.card("orchestrator").unwrap().open,
            Some(Destination::Chat("two".into()))
        );
        assert_eq!(g.card("task:two").unwrap().state, State::Attention);
        assert!(g.card("agent:a").is_none());
        assert!(g.card("agent:c").unwrap().at.y > g.card("agent:b").unwrap().at.y);
        assert_eq!(g.card("question:q").unwrap().state, State::Attention);
        assert_eq!(
            g.card("workflow:r").unwrap().open,
            Some(Destination::Run("r".into()))
        );
    }
}
