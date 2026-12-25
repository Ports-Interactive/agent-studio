//! What a chat has started: sub-agents, chats with those they started, and runs of workflows. What goes
//! on stands first, under it all that has finished, a few lines of it until one asks for the rest.
use super::{Side, ago, native};
use crate::{
    chat::open_chat,
    format::{self, Millis},
    kit::{Child, El, el, field, icon, print, tabs, time},
    look::{HasLook, arranged::Tab},
    model::{
        Agent, Chat, HasModel, Message, Provider, Row,
        started::{Standing, standing},
    },
    panels::{self, Beside},
    sidebar::{self, Light},
    ui::ModelMark,
    work::{
        self,
        outcome::{self, Outcome},
        plan::native_label,
        subagents,
    },
    workflows::{self, Listed},
};
use gpui_kit::{App, Entity, SharedString, Window, base::input::InputState};
use std::collections::{HashMap, HashSet};

/// How many that have finished show until all of them are asked for, and from how many on they have a
/// field to find one.
const FIRST: usize = 4;
const FINDS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Agent,
    Chat,
    Flow,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Agent, Self::Chat, Self::Flow];

    fn name(self) -> &'static str {
        match self {
            Self::Agent => "Agents",
            Self::Chat => "Chats",
            Self::Flow => "Workflows",
        }
    }
}

/// What opens one of them.
#[derive(Clone, Debug, PartialEq)]
enum What {
    Chat(SharedString),
    Run(SharedString),
    /// A sub-agent, by the reply that ran it and its own id.
    Agent {
        message: SharedString,
        agent: SharedString,
    },
    /// A workflow of Claude Code's own, by the reply that ran it.
    Native {
        message: SharedString,
        run: SharedString,
    },
}

impl What {
    fn key(&self) -> SharedString {
        match self {
            Self::Chat(id) => format!("crew/chat:{id}").into(),
            Self::Run(id) => format!("crew/run:{id}").into(),
            Self::Agent { message, agent } => format!("crew/agent:{message}:{agent}").into(),
            Self::Native { message, run } => format!("crew/native:{message}:{run}").into(),
        }
    }

    /// Shows it: a chat, or a workflow, in the place of `chat`, or a sub-agent in its panel.
    fn open(&self, chat: &SharedString, cx: &mut App) {
        match self {
            Self::Chat(id) if workflows::owns(id, cx) => workflows::open_chat(id, cx),
            Self::Chat(id) => open_chat(id.clone(), cx),
            Self::Run(id) => workflows::open(id, cx),
            Self::Agent { message, agent } => {
                let (message, agent) = (message.clone(), agent.clone());
                panels::open(chat, Beside::Subagent { message, agent }, cx);
            }
            Self::Native { message, run } => {
                panels::show(chat, Tab::Work, Some(native::at(message, run)), cx);
            }
        }
    }
}

/// One of them, as its row tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    what: What,
    kind: Kind,
    name: SharedString,
    on: bool,
    /// What it does, or what came of it.
    says: SharedString,
    /// When it began while it goes on, else when it ended, where that is known.
    at: Option<Millis>,
    /// How long it ran.
    took: Option<Millis>,
    /// The model it uses, and the account.
    uses: Option<(ModelMark, SharedString, Option<SharedString>)>,
    dynamic: bool,
}

/// What goes on first, then what ended last.
fn newest(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    let order = |it: &Entry| (it.on, it.at.unwrap_or_default());
    order(b).cmp(&order(a))
}

/// `text` without the marks of an answer.
fn plain(text: &str) -> SharedString {
    text.replace(['`', '*'], "").into()
}

fn of_chat(row: &Row, cx: &App) -> Entry {
    let stands = standing(row);
    let on = matches!(stands, Standing::Working | Standing::Asking);
    let reply = row.latest_reply();
    let began = reply.map_or(&row.created_at, |reply| &reply.created_at);
    let took = reply.and_then(|reply| reply.duration_ms).unwrap_or(0.) as Millis;
    let last = || {
        row.last()
            .and_then(Message::last_line)
            .map(|line| plain(&line))
    };
    let says = match stands {
        Standing::Asking => "Waits for you".into(),
        Standing::Working => work::doing_now(&row.id, cx).unwrap_or("Working".into()),
        Standing::Error => "Failed".into(),
        Standing::Cancelled => "Stopped".into(),
        Standing::Limited => "At a usage limit".into(),
        Standing::Complete | Standing::Idle => last().unwrap_or("Finished".into()),
    };
    let settings = reply
        .and_then(|reply| reply.settings.as_deref())
        .unwrap_or(&row.settings);
    let named = reply.and_then(|reply| reply.model_name.clone());
    let model = named.unwrap_or(settings.model.clone());
    Entry {
        what: What::Chat(row.id.clone()),
        kind: Kind::Chat,
        name: row.title.clone(),
        on,
        says,
        at: format::parse(began).map(|began| if on { began } else { began + took }),
        took: Some(took).filter(|took| *took > 0),
        uses: Some((
            ModelMark::of(settings.provider, &model),
            model,
            settings.connection_id.clone(),
        )),
        dynamic: false,
    }
}

fn of_run(run: &Listed) -> Entry {
    let on = run.asks || matches!(run.status.as_ref(), "running" | "paused");
    let says = match run.status.as_ref() {
        _ if run.asks => "Waits for you".into(),
        "running" if !run.detail.is_empty() => plain(&run.detail),
        "running" => "Running".into(),
        "paused" => "Paused".into(),
        "completed" => "Completed".into(),
        "failed" => "Failed".into(),
        _ => "Stopped".into(),
    };
    Entry {
        what: What::Run(run.id.clone()),
        kind: Kind::Flow,
        name: run.title.clone(),
        on,
        says,
        at: if on {
            run.began
        } else {
            run.ended.or(run.began)
        },
        took: run.ended.zip(run.began).map(|(ended, began)| ended - began),
        uses: None,
        dynamic: run.dynamic,
    }
}

/// Everything but the sub-agents: the chats the agent of `chat` started and those theirs started, and
/// the workflows they started with the chats of each.
fn chats_and_runs(chat: &str, rows: &[&Row], runs: &[Listed], cx: &App) -> Vec<Entry> {
    let by_id: HashMap<&str, &Row> = rows.iter().map(|row| (row.id.as_ref(), *row)).collect();
    let mut listed: HashSet<&str> = HashSet::from([chat]);
    // One that stands apart is listed, but what its own agent started is its own.
    let mut started: Vec<Entry> = Vec::new();
    let mut callers: Vec<&str> = vec![chat];
    let mut next = 0;
    while let Some(caller) = callers.get(next).copied() {
        next += 1;
        for row in rows {
            let by = row.started_by.as_ref().filter(|by| by.chat_id == caller);
            let Some(by) = by.filter(|_| listed.insert(&row.id)) else {
                continue;
            };
            started.push(of_chat(row, cx));
            if by.apart != Some(true) {
                callers.push(&row.id);
            }
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    let is_caller = |run: &&Listed| {
        let by = run.caller.as_deref();
        by.is_some_and(|by| callers.contains(&by))
    };
    let mut waiting: Vec<&Listed> = runs.iter().filter(is_caller).collect();
    while let Some(run) = waiting.pop() {
        if !seen.insert(&run.id) {
            continue;
        }
        started.push(of_run(run));
        for id in &run.chats {
            // A chat a step keeps for every run about its subject is listed with the first of them.
            if let Some(row) = by_id.get(id.as_ref())
                && listed.insert(&row.id)
            {
                started.push(of_chat(row, cx));
            }
        }
        waiting.extend(runs.iter().filter(|child| {
            let by = child.caller.as_ref();
            child.parent.as_ref() == Some(&run.id) || by.is_some_and(|by| run.chats.contains(by))
        }));
    }
    started
}

/// The sub-agents of a reply, with the provider whose they are: each provider's are held by one call.
fn agents_of(message: &Message) -> impl Iterator<Item = (Provider, &Agent)> {
    let held = message.tools().filter(|tool| !tool.agents.is_empty());
    let replies = held.filter(|_| message.is_reply());
    replies.flat_map(|holder| {
        let provider = holder.id.split(':').next().and_then(Provider::of);
        let provider = provider.unwrap_or(Provider::Claude);
        holder.agents.iter().map(move |agent| (provider, agent))
    })
}

/// What a sub-agent at work does now, by its latest call, or by what it said last.
fn does_now(message: &Message, agent: &Agent) -> Option<SharedString> {
    let own = |tool: &&crate::model::Tool| tool.parent_id.as_ref() == Some(&agent.id);
    let does = message.tools().rev().find(own).map(work::doing);
    does.filter(|does| !does.is_empty()).or_else(|| {
        let mut said = agent.messages.iter().flatten().rev();
        said.find_map(|own| first_line(&own.text))
    })
}

/// The first line of what was said, without its marks.
fn first_line(text: &str) -> Option<SharedString> {
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    Some(plain(line.trim().trim_start_matches(['#', '-', ' '])))
}

fn sub_agents(chat: &Chat) -> Vec<Entry> {
    let mut agents: Vec<Entry> = Vec::new();
    for message in &chat.messages {
        let began = format::parse(&message.created_at);
        let connection = message.settings.as_ref();
        let connection = connection.and_then(|settings| settings.connection_id.clone());
        for (provider, agent) in agents_of(message) {
            let came = outcome::of_agent(agent, message.status);
            let on = matches!(came, Outcome::Running | Outcome::Background);
            let from = began.map(|began| began + agent.start_ms.unwrap_or(0) as Millis);
            let took = agent.elapsed_ms.map(|took| took as Millis);
            let model = subagents::runs(agent).model;
            let result = || first_line(&subagents::result(agent)?);
            let says = match came {
                _ if on => does_now(message, agent).unwrap_or("Working".into()),
                Outcome::Complete => result().unwrap_or("Finished".into()),
                came => came.label().into(),
            };
            agents.push(Entry {
                what: What::Agent {
                    message: message.id.clone(),
                    agent: agent.id.clone(),
                },
                kind: Kind::Agent,
                name: agent.name.clone(),
                on,
                says,
                at: from.map(|from| if on { from } else { from + took.unwrap_or(0) }),
                took,
                uses: model.map(|model| {
                    let mark = ModelMark::of(provider, &model);
                    (mark, model, connection.clone())
                }),
                dynamic: false,
            });
        }
    }
    agents
}

/// The workflows Claude Code ran for the replies of the chat.
fn native_runs(chat: &Chat) -> Vec<Entry> {
    let of = |message: &Message| {
        let began = format::parse(&message.created_at);
        let runs = message
            .native_workflows
            .iter()
            .flat_map(|flows| flows.runs.clone());
        let (id, status) = (message.id.clone(), message.status);
        let entries = runs.map(move |run| {
            let label = native_label(run.status, status);
            let on = matches!(label, "Pending" | "Running" | "Paused");
            Entry {
                what: What::Native {
                    message: id.clone(),
                    run: run.id.clone(),
                },
                kind: Kind::Flow,
                name: native::name(&run),
                on,
                says: native::says(&run, status).into(),
                at: if on {
                    began
                } else {
                    native::ended(began, &run).or(began)
                },
                took: run.duration_ms.map(|took| took as Millis),
                uses: None,
                dynamic: false,
            }
        });
        entries.collect::<Vec<_>>()
    };
    chat.messages.iter().flat_map(of).collect()
}

/// All that the chat ever started.
pub fn started(id: &str, chat: Option<&Chat>, cx: &App) -> Vec<Entry> {
    let workspace = cx.model().workspace.read(cx);
    let rows: Vec<&Row> = workspace.rows().collect();
    let mut all = chats_and_runs(id, &rows, &workflows::all_runs(cx), cx);
    if let Some(chat) = chat {
        all.extend(sub_agents(chat));
        all.extend(native_runs(chat));
    }
    all.sort_by(newest);
    all
}

/// Which of those that have finished are listed.
#[derive(Default)]
pub struct Shows {
    /// The chats all of whose show.
    whole: HashSet<SharedString>,
    kind: Option<Kind>,
    finds: Option<Entity<InputState>>,
}

fn row(chat: &SharedString, one: &Entry, now: Millis, cx: &mut App) -> El {
    let light = match &one.what {
        What::Chat(id) => sidebar::light_of(id, cx),
        What::Run(id) => sidebar::flow_light_of(id, cx),
        What::Agent { .. } | What::Native { .. } => Light {
            state: Some(sidebar::LightState::Works),
            why: "Working".into(),
            mail: false,
        },
    };
    let mark: Child = match &one.uses {
        Some((mark, _, connection)) => {
            let color = connection.as_deref().and_then(|id| super::color_of(id, cx));
            // A sub-agent uses the account of its chat, which needs no frame of its own.
            let framed = one.kind != Kind::Agent && cx.own().row.account;
            print(mark, 17., color.filter(|_| framed)).into()
        }
        None if one.kind == Kind::Agent => icon("bot", 16.).into(),
        None => icon(if one.dynamic { "target" } else { "workflow" }, 16.).into(),
    };
    let secs = |ms: Millis| ms as f64 / 1000.;
    let ran = match one.on {
        true => one.at.map(|began| (now - began).max(0)),
        false => one.took,
    };
    let name = el("span.name")
        .child(el("span").child(one.name.clone()))
        .child(el("small").child(one.says.clone()));
    let (what, chat) = (one.what.clone(), chat.clone());
    let stands = match (one.on, ran.filter(|ran| *ran >= 1000)) {
        (true, ran) => ran.map(|ran| time(secs(ran))),
        (false, _) => one.at.map(|at| ago(at, now)),
    };
    let says = [
        Some(one.name.to_string()),
        Some(one.says.to_string()),
        stands,
    ];
    let says: Vec<String> = says.into_iter().flatten().collect();
    let row = el("button.line.crew-line")
        .key(what.key())
        .class_if(one.on, "on")
        .says(says.join(", "))
        .child(mark)
        .child(name)
        .press(move |_, _, cx| what.open(&chat, cx));
    let row = match ran.filter(|ran| *ran > 1000) {
        Some(ran) => row.title(format!("Took {}", time(secs(ran)))),
        None => row,
    };
    match one.on {
        true => row
            .children(
                ran.filter(|ran| *ran >= 1000)
                    .map(|ran| el("time").child(time(secs(ran)))),
            )
            .children(light.draw()),
        false => row.child(el("time").child(one.at.map_or(String::new(), |at| ago(at, now)))),
    }
}

/// The rows of what `all` holds, under their two headings.
pub fn list(
    side: &Entity<Side>,
    chat: &SharedString,
    all: Vec<Entry>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let (on, past): (Vec<Entry>, Vec<Entry>) = all.into_iter().partition(|one| one.on);
    let now = match on.is_empty() {
        true => cx.model().clock.read(cx).now(),
        false => cx.clock(),
    };
    let mut shown: Vec<Child> = Vec::new();
    let heading = |name: &'static str, count: usize| {
        el("h4")
            .child(name)
            .child(el("small").child(count.to_string()))
    };
    if !on.is_empty() {
        shown.push(heading("At work", on.len()).into());
        let rows = on.iter().map(|one| row(chat, one, now, cx));
        let rows: Vec<El> = rows.collect();
        shown.push(el("div.crew-rows").children(rows).into());
    }
    if past.is_empty() {
        return shown;
    }
    shown.push(heading("Finished", past.len()).into());
    let whole = side.read(cx).crew.whole.contains(chat);
    let finds = whole && past.len() > FINDS;
    let field_of = finds.then(|| {
        let known = side.read(cx).crew.finds.clone();
        known.unwrap_or_else(|| {
            let finds = super::finds(side, "Find", window, cx);
            side.update(cx, |side, _| side.crew.finds = Some(finds.clone()));
            finds
        })
    });
    let sought = field_of
        .as_ref()
        .map(|own| own.read(cx).value().to_lowercase());
    let sought = sought.unwrap_or_default();
    let has = |kind: &Kind| past.iter().any(|one| one.kind == *kind);
    let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(has).collect();
    let kind = side
        .read(cx)
        .crew
        .kind
        .filter(|kind| whole && kinds.contains(kind));
    let found = |one: &&Entry| {
        let model = one
            .uses
            .as_ref()
            .map(|(_, model, _)| model.as_ref())
            .unwrap_or_default();
        let text = format!("{} {} {model}", one.name, one.says).to_lowercase();
        kind.is_none_or(|kind| one.kind == kind) && text.contains(&sought)
    };
    let listed: Vec<&Entry> = past.iter().filter(found).collect();
    if let Some(finds) = field_of {
        let several = (kinds.len() > 1).then(|| {
            let count = |kind: Kind| past.iter().filter(|one| one.kind == kind).count();
            let list = kinds.iter().map(|kind| {
                let own = count(*kind).to_string();
                (Some(*kind), kind.name().into(), Some(own.into()))
            });
            let list = [(None, "All".into(), None)]
                .into_iter()
                .chain(list)
                .collect();
            let own = side.clone();
            tabs("What it started", &kind, list, move |kind, _, cx| {
                own.update(cx, |side, cx| {
                    side.crew.kind = kind;
                    cx.notify();
                });
            })
            .class("small")
        });
        let find = field(&finds, "Find what it started").key("crew/find");
        shown.push(el("div.crew-find").children(several).child(find).into());
    }
    let few = if whole {
        listed.len()
    } else {
        listed.len().min(FIRST)
    };
    let rows: Vec<El> = listed[..few]
        .iter()
        .map(|one| row(chat, one, now, cx))
        .collect();
    let none = rows
        .is_empty()
        .then(|| el("p.none").child("Nothing found."));
    shown.push(el("div.crew-rows").children(rows).children(none).into());
    if past.len() > FIRST {
        let says = match whole {
            true => "Show less".into(),
            false => format!("Show {} more", past.len() - FIRST),
        };
        let (own, chat) = (side.clone(), chat.clone());
        let more = el("button.quiet.crew-more").key("crew/more").child(says);
        let more = more.expanded(whole).press(move |_, _, cx| {
            own.update(cx, |side, cx| {
                if !side.crew.whole.remove(&chat) {
                    side.crew.whole.insert(chat.clone());
                }
                side.crew.kind = None;
                side.crew.finds = None;
                cx.notify();
            });
        });
        shown.push(more.into());
    }
    shown
}

#[cfg(test)]
mod tests;
