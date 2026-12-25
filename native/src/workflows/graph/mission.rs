//! The graph of a dynamic workflow: its goal, who leads, and what that hands out: the tasks of its plan
//! with who works on them, agents of their own and the workflows it ran.
use super::{
    Card, Cards, Chats, Family, Lies, Link, Opens, Status, Way, Went, child_status,
    says::{Bit, Part, Who},
};
use crate::{
    format,
    model::Provider,
    workflows::words::{Names, dotted},
};
use agent_studio_core::workflows::{
    js,
    model::{Agent, AgentStatus, Asker, Role, Run, RunStatus, TaskStatus},
};
use gpui_kit::SharedString;
use std::collections::HashSet;

/// The cards every dynamic workflow has: its goal, and who leads.
pub const GOAL: &str = "goal";
pub const LEAD: &str = "orchestrator";

/// More letters than a card shows of a goal, whose panel shows all of it.
const SHOWN: usize = 420;

fn shared(text: impl Into<String>) -> SharedString {
    text.into().into()
}

pub fn agent_status(agent: &Agent, chats: &dyn Chats) -> Status {
    match agent.status {
        AgentStatus::Running if chats.asks(&agent.conversation_id) => Status::Attention,
        AgentStatus::Running => Status::Running,
        AgentStatus::Waiting => Status::Waiting,
        AgentStatus::Done => Status::Done,
        AgentStatus::Failed | AgentStatus::Lost => Status::Failed,
        AgentStatus::Stopped => Status::Stopped,
    }
}

/// A task's own state: one still going when its run ended stopped there.
fn task_status(status: TaskStatus, ended: bool) -> Status {
    match status {
        TaskStatus::Cancelled => Status::Stopped,
        TaskStatus::Running | TaskStatus::Blocked if ended => Status::Stopped,
        TaskStatus::Running => Status::Running,
        TaskStatus::Blocked => Status::Waiting,
        TaskStatus::Planned => Status::Planned,
        TaskStatus::Done => Status::Done,
        TaskStatus::Failed => Status::Failed,
        TaskStatus::Skipped => Status::Skipped,
    }
}

fn down() -> Vec<Way> {
    vec![Way {
        port: "out".into(),
        name: SharedString::default(),
        took: None,
    }]
}

fn link(source: &str, target: &str, went: Went) -> Link {
    Link {
        id: format!("{source}-{target}").into(),
        source: shared(source),
        port: "out".into(),
        target: shared(target),
        went,
    }
}

fn first_two(goal: &str, lead: Card) -> Cards {
    let goal = js::head(goal.trim(), SHOWN);
    Cards {
        cards: vec![
            Card {
                id: GOAL.into(),
                icon: "target",
                family: Family::Start,
                title: "Goal".into(),
                says: match goal.is_empty() {
                    true => vec![Part::Missing("What should be reached?")],
                    false => vec![Part::Goal(goal.to_owned().into())],
                },
                ways: down(),
                ..Card::default()
            },
            Card {
                id: LEAD.into(),
                icon: "waypoints",
                family: Family::Order,
                title: "Leads".into(),
                ways: down(),
                ..lead
            },
        ],
        links: vec![link(GOAL, LEAD, Went::Plain)],
        lies: Lies::Goal,
    }
}

/// A dynamic workflow about to be made: `place` says where it will run.
pub fn draft_cards(who: Option<Who>, place: String) -> Cards {
    let mut says: Vec<Part> = who.into_iter().map(Part::Who).collect();
    if !place.is_empty() {
        says.push(Part::Small(place.into()));
    }
    first_two(
        "",
        Card {
            says,
            ..Card::default()
        },
    )
}

/// Who an agent of a run is.
pub fn who_of(agent: &Agent, names: &dyn Names) -> Who {
    let provider = Provider::of(&agent.provider).unwrap_or(Provider::Claude);
    Who {
        provider,
        model: names.model(provider, &agent.model),
        folder: None,
    }
}

/// When an agent began, while it goes on.
fn began(agent: &Agent) -> Option<i64> {
    format::parse(&agent.started_at)
}

/// What a card says of the agent at work on it, or that worked on it last.
fn told(agent: &Agent, status: Status, chats: &dyn Chats, names: &dyn Names) -> Vec<Part> {
    let chat = agent.conversation_id.as_str();
    let mut says = vec![Part::Who(who_of(agent, names))];
    if status.goes_on() {
        let wait = agent
            .wait
            .as_ref()
            .filter(|wait| !wait.is_empty())
            .map(shared);
        says.extend(chats.doing(chat).or(wait).map(Part::Small));
    } else if let Some(last) = chats.last(chat).filter(|_| status == Status::Done) {
        // What came of it stands for who did it.
        let bits = vec![Bit::Text(js::head(last.trim(), SHOWN).to_owned().into())];
        says = vec![Part::Text(bits)];
    }
    says
}

pub fn mission_cards(run: &Run, chats: &dyn Chats, names: &dyn Names) -> Cards {
    let ended = !run.status.active();
    let goal = run.mission.as_ref().map(|mission| mission.text.as_str());
    let mut graph = first_two(goal.unwrap_or_default(), lead(run, chats, names));
    graph.cards[0].status = Status::Ready;
    graph.links[0].went = Went::Done;
    let workers = || {
        run.agents
            .iter()
            .filter(|agent| agent.role != Role::Orchestrator)
    };
    let went = |status: Status| match status {
        Status::Planned | Status::Idle | Status::Ready => Went::Ahead,
        _ => Went::Done,
    };
    let tasks: HashSet<&str> = run.tasks.iter().map(|task| task.id.as_str()).collect();
    for task in &run.tasks {
        let own = workers().filter(|agent| agent.task_id.as_deref() == Some(&task.id));
        let own: Vec<(&Agent, Status)> = own
            .map(|agent| (agent, agent_status(agent, chats)))
            .collect();
        let any = |status: Status| own.iter().rev().find(|(_, own)| *own == status);
        let at_work = any(Status::Attention).or_else(|| any(Status::Running));
        let shown = at_work.or(own.last());
        let status = at_work.map_or_else(|| task_status(task.status, ended), |(_, status)| *status);
        let mut says = match shown {
            Some((agent, own)) => {
                let own = if at_work.is_some() { *own } else { status };
                told(agent, own, chats, names)
            }
            None => Vec::new(),
        };
        // What its orchestrator says came of it, before what the agent said last.
        let result = task.result.trim();
        if !result.is_empty() && !status.goes_on() {
            says.retain(|part| !matches!(part, Part::Text(_)));
            says.insert(
                0,
                Part::Text(vec![Bit::Text(js::head(result, SHOWN).to_owned().into())]),
            );
        } else if own.is_empty() && !task.description.trim().is_empty() {
            let about = js::head(task.description.trim(), SHOWN).to_owned();
            says.push(Part::Text(vec![Bit::Text(about.into())]));
        }
        let id = format!("task:{}", task.id);
        let title = if task.title.is_empty() {
            &task.id
        } else {
            &task.title
        };
        graph.cards.push(Card {
            id: shared(&id),
            icon: "bot",
            family: Family::Agents,
            title: shared(title),
            says,
            ways: down(),
            status,
            began: shown
                .and_then(|(agent, _)| began(agent))
                .filter(|_| status.goes_on()),
            count: match own.len() {
                0 | 1 => SharedString::default(),
                count => format!("{count}×").into(),
            },
            opens: shown.map(|(agent, _)| Opens::Chat(shared(&agent.conversation_id))),
            input: true,
            ..Card::default()
        });
        let before = task
            .depends_on
            .iter()
            .filter(|id| tasks.contains(id.as_str()));
        let before: Vec<String> = before.map(|id| format!("task:{id}")).collect();
        graph.follow(&before, &id, went(status));
    }
    let apart = |agent: &&Agent| {
        let task = agent.task_id.as_deref();
        task.is_none_or(|task| !tasks.contains(task))
    };
    let alone: HashSet<&str> = workers()
        .filter(apart)
        .map(|agent| agent.conversation_id.as_str())
        .collect();
    for agent in workers().filter(apart) {
        let status = agent_status(agent, chats);
        let id = format!("agent:{}", agent.conversation_id);
        graph.cards.push(Card {
            id: shared(&id),
            icon: "bot",
            family: Family::Agents,
            title: shared(&agent.title),
            says: told(agent, status, chats, names),
            ways: down(),
            status,
            began: began(agent).filter(|_| status.goes_on()),
            opens: Some(Opens::Chat(shared(&agent.conversation_id))),
            input: true,
            ..Card::default()
        });
        let before = agent.after.iter().filter(|id| alone.contains(id.as_str()));
        let before: Vec<String> = before.map(|id| format!("agent:{id}")).collect();
        graph.follow(&before, &id, went(status));
    }
    for child in &run.children {
        let status = child_status(child.status);
        let id = format!("workflow:{}", child.run_id);
        let output = child
            .output
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let says = match output {
            Some(text) => vec![Part::Text(vec![Bit::Text(
                js::head(text, SHOWN).to_owned().into(),
            )])],
            None => vec![Part::Small("Workflow".into())],
        };
        graph.cards.push(Card {
            id: shared(&id),
            icon: "workflow",
            family: Family::Computer,
            title: shared(&child.title),
            says,
            ways: down(),
            status,
            opens: Some(Opens::Run(shared(&child.run_id))),
            input: true,
            ..Card::default()
        });
        graph.links.push(link(LEAD, &id, went(status)));
    }
    graph
}

fn lead(run: &Run, chats: &dyn Chats, names: &dyn Names) -> Card {
    let session = run.session();
    let chat = session.map(|session| session.conversation_id.as_str());
    let doing = chat.and_then(|chat| chats.doing(chat));
    let mut own = run
        .questions
        .iter()
        .filter(|asked| asked.source == Asker::Orchestrator);
    let asks = own.any(|asked| asked.pending()) || chat.is_some_and(|chat| chats.asks(chat));
    let status = match run.status {
        RunStatus::Completed => Status::Done,
        RunStatus::Failed => Status::Failed,
        RunStatus::Stopped => Status::Stopped,
        RunStatus::Paused => Status::Held,
        RunStatus::Running if asks => Status::Attention,
        RunStatus::Running if doing.is_some() => Status::Running,
        RunStatus::Running => Status::Ready,
    };
    let choice = run.mission.as_ref().map(|mission| &mission.orchestrator);
    let who = choice
        .map(|choice| super::choice_of(choice, names))
        .map(|who| Who {
            folder: run
                .mission
                .as_ref()
                .and_then(|mission| names.folder(mission.location.as_ref()?)),
            ..who
        });
    let place = session.map_or_else(
        || "Starting".to_owned(),
        |session| {
            let account = session.connection_id.as_deref();
            dotted([
                names.computer(&session.environment_id).unwrap_or_default(),
                account.and_then(|id| names.account(id)).unwrap_or_default(),
            ])
        },
    );
    let mut says: Vec<Part> = who.into_iter().map(Part::Who).collect();
    let line = doing.unwrap_or_else(|| place.into());
    if !line.is_empty() {
        says.push(Part::Small(line));
    }
    Card {
        says,
        status,
        count: match run.sessions.len() {
            0 | 1 => SharedString::default(),
            count => format!("{count}×").into(),
        },
        why: match run.status {
            RunStatus::Failed => shared(&run.detail),
            _ => SharedString::default(),
        },
        opens: chat.map(|chat| Opens::Chat(shared(chat))),
        ..Card::default()
    }
}

impl Cards {
    /// Connects the card `to` to what it follows, or to who leads where it follows nothing.
    fn follow(&mut self, before: &[String], to: &str, went: Went) {
        if before.is_empty() {
            self.links.push(link(LEAD, to, went));
        }
        for from in before {
            self.links.push(link(from, to, went));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::{
        fixtures::{AT, agent, id, run, task},
        graph::cards::tests::{Quiet, Talking, find, link},
        words::Nameless,
    };
    use serde_json::json;

    #[test]
    fn a_dynamic_workflow_shows_its_goal_who_leads_and_what_that_hands_out() {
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
            "children": [{ "runId": "#child", "revision": 1, "title": "Sounds", "status": "completed" }],
        });
        let graph = mission_cards(&run(whole.clone()), &Talking, &Nameless);
        assert_eq!(find(&graph, GOAL).says, [Part::Goal("Ship it".into())]);
        let first = find(&graph, LEAD);
        assert_eq!(first.status, Status::Running);
        assert_eq!(
            first.says.last(),
            Some(&Part::Small("Editing main.rs".into()))
        );
        assert_eq!(first.count, "2×");
        assert_eq!(
            find(&graph, "task:build").status,
            Status::Attention,
            "its agent asks"
        );
        assert_eq!(find(&graph, "task:check").status, Status::Planned);
        assert_eq!(link(&graph, "task:build-task:check").went, Went::Ahead);
        assert_eq!(link(&graph, "orchestrator-task:build").went, Went::Done);
        let (apart, next) = (id("apart"), id("next"));
        let waits = find(&graph, &format!("agent:{next}"));
        assert_eq!(waits.says.last(), Some(&Part::Small("Until 14:00".into())));
        let said = &find(&graph, &format!("agent:{apart}")).says[0];
        assert_eq!(*said, Part::Text(vec![Bit::Text("Found two.".into())]));
        link(&graph, &format!("agent:{apart}-agent:{next}"));
        let child = find(&graph, &format!("workflow:{}", id("child")));
        assert_eq!(child.status, Status::Done);
        assert_eq!(child.opens, Some(Opens::Run(id("child").into())));
        whole["status"] = json!("completed");
        whole["endedAt"] = json!(AT);
        let graph = mission_cards(&run(whole), &Quiet, &Nameless);
        assert_eq!(find(&graph, "task:skip").status, Status::Skipped);
        assert_eq!(find(&graph, LEAD).status, Status::Done);
    }
}
