//! A dynamic workflow's graph (`missionCards`): its orchestrator, and what that leads to: the tasks of
//! its plan with the agents at work on them, agents on their own, its questions and the workflows it
//! ran.
use super::{
    CARD_WIDTH, Card, CardKind, CardRow, CardStatus, Cards, Chats, Link, Opens, Tint, child_status,
    port, said, shared,
};
use crate::workflows::words::{Names, dotted};
use agent_studio_core::workflows::{
    layout::{self, layered},
    model::{Agent, AgentStatus, Asker, QuestionStatus, Role, Run, RunStatus, TaskStatus},
};
use gpui_kit::SharedString;
use std::collections::HashSet;

fn agent_status(agent: &Agent, chats: &dyn Chats) -> CardStatus {
    match agent.status {
        AgentStatus::Running if chats.asks(&agent.conversation_id) => CardStatus::Attention,
        AgentStatus::Running => CardStatus::Running,
        AgentStatus::Waiting => CardStatus::Waiting,
        AgentStatus::Done => CardStatus::Done,
        AgentStatus::Failed | AgentStatus::Lost => CardStatus::Failed,
        AgentStatus::Stopped => CardStatus::Stopped,
    }
}

/// A task's own state: one still going when its run ended stopped there.
fn task_status(status: TaskStatus, ended: bool) -> CardStatus {
    match status {
        TaskStatus::Cancelled => CardStatus::Stopped,
        TaskStatus::Running | TaskStatus::Blocked if ended => CardStatus::Stopped,
        TaskStatus::Running => CardStatus::Running,
        TaskStatus::Blocked => CardStatus::Waiting,
        TaskStatus::Planned => CardStatus::Planned,
        TaskStatus::Done => CardStatus::Done,
        TaskStatus::Failed => CardStatus::Failed,
        TaskStatus::Skipped => CardStatus::Skipped,
    }
}

/// The card a dynamic workflow's orchestrator has in its graph.
pub const ORCHESTRATOR: &str = "orchestrator";

/// The orchestrator's card, saying where it runs.
pub fn orchestrator_card(place: String) -> Card {
    Card {
        id: ORCHESTRATOR.into(),
        kind: CardKind::Orchestrator,
        icon: "brain-circuit",
        tint: Tint::Accent,
        title: "Orchestrator".into(),
        subtitle: place.into(),
        ports: vec![port("out")],
        ..Card::default()
    }
}

/// A dynamic workflow's graph: its orchestrator, plan, agents, questions and workflows, laid out
/// (`missionCards`).
pub fn mission_cards(run: &Run, chats: &dyn Chats, names: &dyn Names) -> Cards {
    let ended = !run.status.active();
    let mut graph = Cards {
        cards: vec![orchestrator(run, chats, names)],
        links: Vec::new(),
    };
    let row = |agent: &Agent| {
        let status = agent_status(agent, chats);
        let place = || {
            names
                .computer(&agent.environment_id)
                .map(SharedString::from)
        };
        CardRow {
            id: shared(&agent.conversation_id),
            label: shared(&agent.title),
            status,
            detail: chats
                .doing(&agent.conversation_id)
                .or_else(|| said(&agent.wait))
                .or_else(|| place().filter(|_| status == CardStatus::Done))
                .unwrap_or_default(),
            opens: Some(Opens::Chat(shared(&agent.conversation_id))),
        }
    };
    let workers = || {
        run.agents
            .iter()
            .filter(|agent| agent.role != Role::Orchestrator)
    };
    let tasks: HashSet<&str> = run.tasks.iter().map(|task| task.id.as_str()).collect();
    for task in &run.tasks {
        let own = workers().filter(|agent| agent.task_id.as_deref() == Some(&task.id));
        let rows: Vec<CardRow> = own.map(row).collect();
        let any = |status: CardStatus| rows.iter().any(|row| row.status == status);
        let status = if any(CardStatus::Attention) {
            CardStatus::Attention
        } else if any(CardStatus::Running) {
            CardStatus::Running
        } else {
            task_status(task.status, ended)
        };
        let told = [&task.result, &task.description, &task.phase];
        let told = told.into_iter().find(|text| !text.is_empty());
        let id = format!("task:{}", task.id);
        graph.cards.push(Card {
            id: shared(&id),
            kind: CardKind::Task,
            icon: "list-todo",
            tint: Tint::Info,
            title: shared(if task.title.is_empty() {
                &task.id
            } else {
                &task.title
            }),
            subtitle: told.map(shared).unwrap_or_default(),
            status,
            status_text: status.text().into(),
            rows,
            ports: vec![port("out")],
            input: true,
            unreached: ended && status == CardStatus::Planned,
            ..Card::default()
        });
        let before = task
            .depends_on
            .iter()
            .filter(|id| tasks.contains(id.as_str()));
        let before: Vec<(&str, String)> = before
            .map(|id| (id.as_str(), format!("task:{id}")))
            .collect();
        graph.follow(&before, &task.id, &id, status == CardStatus::Running);
    }
    let apart = |agent: &&Agent| {
        agent
            .task_id
            .as_deref()
            .is_none_or(|task| !tasks.contains(task))
    };
    for agent in workers().filter(apart) {
        let row = row(agent);
        let id = format!("agent:{}", agent.conversation_id);
        let account = agent.connection_id.as_deref();
        graph.cards.push(Card {
            id: shared(&id),
            kind: CardKind::Agent,
            icon: "bot",
            tint: Tint::Info,
            title: shared(&agent.title),
            subtitle: dotted([
                names.computer(&agent.environment_id).unwrap_or_default(),
                account.and_then(|id| names.account(id)).unwrap_or_default(),
                agent.model.clone(),
            ])
            .into(),
            status: row.status,
            status_text: match row.detail.is_empty() {
                true => row.status.text().into(),
                false => row.detail,
            },
            ports: vec![port("out")],
            input: true,
            chat: Some(shared(&agent.conversation_id)),
            ..Card::default()
        });
        let shown = |id: &&String| {
            workers()
                .filter(apart)
                .any(|agent| agent.conversation_id == **id)
        };
        let before = agent.after.iter().filter(shown);
        let before: Vec<(&str, String)> = before
            .map(|id| (id.as_str(), format!("agent:{id}")))
            .collect();
        let running = row.status == CardStatus::Running;
        graph.follow(&before, &agent.conversation_id, &id, running);
    }
    let asked = run.questions.iter();
    for question in asked.filter(|question| question.source == Asker::Orchestrator) {
        let status = match question.status {
            QuestionStatus::Pending => CardStatus::Attention,
            QuestionStatus::Answered => CardStatus::Done,
            QuestionStatus::Cancelled => CardStatus::Stopped,
        };
        let card = Card {
            id: format!("question:{}", question.id).into(),
            kind: CardKind::Question,
            icon: "message-circle-question-mark",
            tint: Tint::Warning,
            title: "Question".into(),
            subtitle: question.asks().into(),
            stands_for: Some(shared(&question.id)),
            ..Card::default()
        };
        graph.leaf(
            card,
            format!("q-{}", question.id),
            status,
            status == CardStatus::Attention,
        );
    }
    for child in &run.children {
        let status = child_status(child.status);
        let card = Card {
            id: format!("workflow:{}", child.run_id).into(),
            kind: CardKind::Workflow,
            icon: "workflow",
            title: shared(&child.title),
            subtitle: "Workflow run".into(),
            stands_for: Some(shared(&child.run_id)),
            ..Card::default()
        };
        graph.leaf(
            card,
            format!("w-{}", child.run_id),
            status,
            status == CardStatus::Running,
        );
    }
    graph.lay_out();
    graph
}

fn orchestrator(run: &Run, chats: &dyn Chats, names: &dyn Names) -> Card {
    let session = run.session();
    let doing = session.and_then(|session| chats.doing(&session.conversation_id));
    let status = match run.status {
        RunStatus::Completed => CardStatus::Done,
        RunStatus::Failed => CardStatus::Failed,
        RunStatus::Stopped => CardStatus::Stopped,
        RunStatus::Paused => CardStatus::Waiting,
        RunStatus::Running if doing.is_some() => CardStatus::Running,
        RunStatus::Running => CardStatus::Idle,
    };
    let place = session.map_or_else(
        || "Starting".into(),
        |session| {
            let account = session.connection_id.as_deref();
            dotted([
                names.computer(&session.environment_id).unwrap_or_default(),
                account.and_then(|id| names.account(id)).unwrap_or_default(),
            ])
        },
    );
    let sessions = run.sessions.len();
    let rows = (sessions > 1).then(|| CardRow {
        id: "sessions".into(),
        label: format!("Session {sessions}").into(),
        status: CardStatus::Idle,
        detail: format!("{} earlier", sessions - 1).into(),
        opens: None,
    });
    Card {
        status,
        status_text: doing.unwrap_or_else(|| match run.status {
            RunStatus::Paused => "Paused".into(),
            RunStatus::Running => "Waiting for events".into(),
            _ => status.text().into(),
        }),
        rows: rows.into_iter().collect(),
        chat: session.map(|session| shared(&session.conversation_id)),
        ..orchestrator_card(place)
    }
}

impl Cards {
    /// Connects the card `to`, of the task or agent `id`, to what it follows, or to the
    /// orchestrator where it follows nothing.
    fn follow(&mut self, before: &[(&str, String)], id: &str, to: &str, active: bool) {
        let link = |id: String, source: &str| Link {
            id: id.into(),
            source: shared(source),
            port: "out".into(),
            target: shared(to),
            active,
        };
        if before.is_empty() {
            self.links.push(link(format!("o-{id}"), ORCHESTRATOR));
        }
        for (from, card) in before {
            self.links.push(link(format!("{from}-{id}"), card));
        }
    }

    /// Adds a card nothing follows, which the orchestrator leads to.
    fn leaf(&mut self, card: Card, id: String, status: CardStatus, active: bool) {
        self.links.push(Link {
            id: id.into(),
            source: ORCHESTRATOR.into(),
            port: "out".into(),
            target: card.id.clone(),
            active,
        });
        self.cards.push(Card {
            status,
            status_text: status.text().into(),
            input: true,
            ..card
        });
    }

    fn lay_out(&mut self) {
        /// The room between the cards of a row, and between the rows.
        const GAPS: (f64, f64) = (32.0, 56.0);
        let cards: Vec<layout::Card> = self
            .cards
            .iter()
            .map(|card| layout::Card {
                id: &card.id,
                width: CARD_WIDTH,
                height: card.usual_height(),
            })
            .collect();
        let links: Vec<layout::Connection> = self
            .links
            .iter()
            .map(|link| layout::Connection {
                source: &link.source,
                target: &link.target,
                slot: 0.5,
            })
            .collect();
        let places = layered(&cards, &links, GAPS);
        for card in &mut self.cards {
            card.at = places.get(&*card.id).copied().unwrap_or(card.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::{
        cards::tests::{Quiet, Talking, find, link},
        fixtures::{AT, agent, id, run, task},
        words::Nameless,
    };
    use serde_json::json;

    #[test]
    fn a_dynamic_workflow_shows_its_plan_agents_questions_and_workflows() {
        let session = |chat: &str, more: serde_json::Value| {
            let mut whole = json!({ "conversationId": chat, "environmentId": "#pc", "startedAt": AT,
                "reason": "start" });
            whole
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            whole
        };
        let mut whole = json!({
            "mode": "dynamic",
            "mission": { "text": "Ship it", "orchestrator": { "provider": "claude" } },
            "sessions": [session("#first", json!({ "endedAt": AT })), session("#busy", json!({}))],
            "agents": [
                agent("busy", "orchestrator", "running", json!({})),
                agent("asks", "worker", "running", json!({ "taskId": "build" })),
                agent("apart", "worker", "done", json!({})),
                agent("next", "worker", "waiting", json!({ "after": ["#apart", "#gone"],
                    "wait": "Until 14:00" })),
            ],
            "tasks": [task("build", "running", &[]), task("check", "planned", &["build", "gone"]),
                task("skip", "skipped", &[])],
            "questions": [{ "id": "#q", "revision": 0, "status": "pending", "source": "orchestrator",
                "createdAt": AT, "questions": [{ "id": "a", "question": "Which one?" }] }],
            "children": [{ "runId": "#child", "revision": 1, "title": "Sounds", "status": "completed" }],
        });
        let graph = mission_cards(&run(whole.clone()), &Talking, &Nameless);
        let first = find(&graph, ORCHESTRATOR);
        assert_eq!(first.status, CardStatus::Running);
        assert_eq!(first.status_text, "Editing main.rs");
        assert_eq!(first.rows[0].label, "Session 2");
        assert_eq!(first.rows[0].detail, "1 earlier");
        assert_eq!(
            find(&graph, "task:build").status,
            CardStatus::Attention,
            "its agent asks"
        );
        assert_eq!(find(&graph, "task:check").status, CardStatus::Planned);
        assert_eq!(link(&graph, "build-check").source, "task:build");
        assert_eq!(link(&graph, "o-build").source, ORCHESTRATOR);
        let (apart, next) = (id("apart"), id("next"));
        assert_eq!(
            find(&graph, &format!("agent:{next}")).status_text,
            "Until 14:00"
        );
        let after = link(&graph, &format!("{apart}-{next}"));
        assert_eq!(after.source, format!("agent:{apart}"));
        assert_eq!(
            find(&graph, &format!("question:{}", id("q"))).subtitle,
            "Which one?"
        );
        assert!(link(&graph, &format!("q-{}", id("q"))).active);
        let child = find(&graph, &format!("workflow:{}", id("child")));
        assert_eq!(child.status, CardStatus::Done);
        assert!(find(&graph, "task:check").at.y > find(&graph, "task:build").at.y);
        whole["status"] = json!("completed");
        whole["endedAt"] = json!(AT);
        let graph = mission_cards(&run(whole), &Quiet, &Nameless);
        assert_eq!(find(&graph, "task:skip").status_text, "Skipped");
        assert!(!find(&graph, "task:skip").unreached && find(&graph, "task:check").unreached);
    }
}
