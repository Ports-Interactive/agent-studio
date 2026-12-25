//! Sub-chats: everything the agent of a chat started, at work or ended, in a list that opens each
//! (src/lib/related.ts; asked for on 2026-12-24: "it should have a way to see the history of all
//! related workflows, chats and sub-agents so I can still see previous related chats if I wanted").
//! The sidebar shows under the chat's row only what works now. Whatever lay there is listed here for
//! as long as it exists: the chats its agent started and those they started, the workflows it or they
//! started, each with its chats, and the chat's own sub-agents.
use crate::{
    chat::{ChatPage, open_chat, message::color_of, started::uses},
    format::{self, Millis},
    look::HasLook,
    model::{
        Agent, Chat, HasModel, Message, Provider, Row,
        started::{Standing, standing},
    },
    panels::{self, Beside},
    ui::{Choice, Hinted, ModelMark, chat_uses, icon, picker},
    work::{
        outcome::{self, Outcome},
        subagents,
    },
    workflows::{self, Listed},
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// The groups of the list, in their order.
const CHATS: &str = "Chats";
const WORKFLOWS: &str = "Workflows";
const SUB_AGENTS: &str = "Sub-agents";

/// How one of them stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    Asking,
    Paused,
    Complete,
    Error,
    Cancelled,
    Limited,
    /// Nobody said how it ended.
    Unknown,
    /// A chat no reply was made in yet.
    Idle,
}

impl State {
    /// The words the list says it with.
    fn word(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Asking => "Waiting for you",
            Self::Paused => "Paused",
            Self::Complete => "Finished",
            Self::Error => "Failed",
            Self::Cancelled => "Stopped",
            Self::Limited => "Usage limit",
            Self::Unknown => "Unconfirmed",
            Self::Idle => "",
        }
    }

    fn goes_on(self) -> bool {
        matches!(self, Self::Running | Self::Asking)
    }

    fn of_chat(row: &Row) -> Self {
        match standing(row) {
            Standing::Working => Self::Running,
            Standing::Asking => Self::Asking,
            Standing::Idle => Self::Idle,
            Standing::Complete => Self::Complete,
            Standing::Error => Self::Error,
            Standing::Cancelled => Self::Cancelled,
            Standing::Limited => Self::Limited,
        }
    }

    fn of_run(run: &Listed) -> Self {
        match run.status.as_ref() {
            _ if run.asks => Self::Asking,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "completed" => Self::Complete,
            "failed" => Self::Error,
            _ => Self::Cancelled,
        }
    }

    fn of_agent(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Running | Outcome::Background => Self::Running,
            Outcome::Complete => Self::Complete,
            Outcome::Error | Outcome::Blocked => Self::Error,
            Outcome::Cancelled => Self::Cancelled,
            Outcome::Unknown | Outcome::Left => Self::Unknown,
        }
    }
}

/// What one of them is, and what opens it.
#[derive(Clone, Debug, PartialEq)]
enum What {
    Chat(SharedString),
    Run {
        id: SharedString,
        dynamic: bool,
    },
    /// A sub-agent, by the reply that ran it and its own id.
    Agent {
        message: SharedString,
        agent: SharedString,
    },
}

impl What {
    fn key(&self) -> SharedString {
        match self {
            Self::Chat(id) => format!("chat:{id}").into(),
            Self::Run { id, .. } => format!("run:{id}").into(),
            Self::Agent { message, agent } => format!("agent:{message}:{agent}").into(),
        }
    }

    /// Shows it: a chat, or a workflow, in the place of `chat`, or a sub-agent beside it.
    fn open(&self, chat: &SharedString, cx: &mut App) {
        match self {
            Self::Chat(id) if workflows::owns(id, cx) => workflows::open_chat(id, cx),
            Self::Chat(id) => open_chat(id.clone(), cx),
            Self::Run { id, .. } => workflows::open(id, cx),
            Self::Agent { message, agent } => {
                let (message, agent) = (message.clone(), agent.clone());
                panels::open(chat, Beside::Subagent { message, agent }, cx);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Related {
    what: What,
    group: &'static str,
    name: SharedString,
    state: State,
    /// Since when it runs, else when it ended, where that is known.
    at: Option<Millis>,
    /// A chat of the workflow listed above it.
    within: bool,
    /// The model it uses, by its mark and its name, and the account.
    uses: Option<(ModelMark, SharedString, Option<SharedString>)>,
}

impl Related {
    /// How it stands, and how long it has run or when it ended, on one line.
    fn detail(&self, now: Millis) -> String {
        let when = self.at.map(|at| match self.state.goes_on() {
            true => format::elapsed((now - at).max(0)),
            false => workflows::run_time(Some(&format::iso(at)), now),
        });
        let parts = [self.state.word().to_owned(), when.unwrap_or_default()];
        let said: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        said.join(" · ")
    }
}

/// What goes on first, then what ended last.
fn newest(a: &Related, b: &Related) -> std::cmp::Ordering {
    let order = |it: &Related| (it.state.goes_on(), it.at.unwrap_or_default());
    order(b).cmp(&order(a))
}

fn of_chat(row: &Row, group: &'static str, within: bool) -> Related {
    let state = State::of_chat(row);
    let reply = row.latest_reply();
    let began = reply.map_or(&row.created_at, |reply| &reply.created_at);
    let took = reply.and_then(|reply| reply.duration_ms).unwrap_or(0.) as Millis;
    Related {
        what: What::Chat(row.id.clone()),
        group,
        name: row.title.clone(),
        state,
        at: format::parse(began).map(|began| match state.goes_on() {
            true => began,
            false => began + took,
        }),
        within,
        uses: Some(uses(row, reply)),
    }
}

fn of_run(run: &Listed) -> Related {
    let state = State::of_run(run);
    let ended = (!state.goes_on() && state != State::Paused).then_some(run.ended);
    Related {
        what: What::Run {
            id: run.id.clone(),
            dynamic: run.dynamic,
        },
        group: WORKFLOWS,
        name: run.title.clone(),
        state,
        at: ended.flatten().or(run.began),
        within: false,
        uses: None,
    }
}

/// Everything but the sub-agents: the chats the agent of `chat` started and those theirs started, and
/// the workflows they started, each with its chats and the workflows it started in turn.
fn chats_and_runs(chat: &str, rows: &[&Row], runs: &[Listed]) -> Vec<Related> {
    let by_id: HashMap<&str, &Row> = rows.iter().map(|row| (row.id.as_ref(), *row)).collect();
    let mut listed: HashSet<&str> = HashSet::from([chat]);
    // One that stands apart is listed, but what its own agent started is its own.
    let mut started: Vec<Related> = Vec::new();
    let mut callers: Vec<&str> = vec![chat];
    let mut next = 0;
    while let Some(caller) = callers.get(next).copied() {
        next += 1;
        for row in rows {
            let by = row.started_by.as_ref().filter(|by| by.chat_id == caller);
            let Some(by) = by.filter(|_| listed.insert(&row.id)) else {
                continue;
            };
            started.push(of_chat(row, CHATS, false));
            if by.apart != Some(true) {
                callers.push(&row.id);
            }
        }
    }
    started.sort_by(newest);
    let is_caller = |run: &&Listed| {
        let by = run.caller.as_deref();
        by.is_some_and(|by| callers.contains(&by))
    };
    let mut roots: Vec<&Listed> = runs.iter().filter(is_caller).collect();
    roots.sort_by(|a, b| newest(&of_run(a), &of_run(b)));
    // A workflow, then its chats, then those it started, each before what follows it.
    let mut seen: HashSet<&str> = HashSet::new();
    let mut waiting: Vec<&Listed> = roots.into_iter().rev().collect();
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
                started.push(of_chat(row, WORKFLOWS, true));
            }
        }
        let below = runs.iter().filter(|child| {
            let by = child.caller.as_ref();
            child.parent.as_ref() == Some(&run.id) || by.is_some_and(|by| run.chats.contains(by))
        });
        waiting.extend(below.collect::<Vec<_>>().into_iter().rev());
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

/// Whether a chat ever ran a sub-agent.
pub(in crate::chat) fn ran_agents(chat: &Chat) -> bool {
    let mut messages = chat.messages.iter();
    messages.any(|message| agents_of(message).next().is_some())
}

fn sub_agents(chat: &Chat) -> Vec<Related> {
    let mut agents: Vec<Related> = Vec::new();
    for message in &chat.messages {
        let began = format::parse(&message.created_at);
        let connection = message.settings.as_ref();
        let connection = connection.and_then(|settings| settings.connection_id.clone());
        for (provider, agent) in agents_of(message) {
            let state = State::of_agent(outcome::of_agent(agent, message.status));
            let from = began.map(|began| began + agent.start_ms.unwrap_or(0) as Millis);
            let took = agent.elapsed_ms.unwrap_or(0) as Millis;
            let model = subagents::runs(agent).model;
            agents.push(Related {
                what: What::Agent {
                    message: message.id.clone(),
                    agent: agent.id.clone(),
                },
                group: SUB_AGENTS,
                name: agent.name.clone(),
                state,
                at: from.map(|from| match state.goes_on() {
                    true => from,
                    false => from + took,
                }),
                within: false,
                uses: model.map(|model| {
                    let mark = ModelMark::of(provider, &model);
                    (mark, model, connection.clone())
                }),
            });
        }
    }
    agents.sort_by(newest);
    agents
}

impl ChatPage {
    /// Whether the agent of the chat `id` ever started anything. Its sub-agents are known from its
    /// messages alone, which the page looked at (\`ran_agents\`).
    pub(super) fn has_related(&self, id: &str, cx: &App) -> bool {
        let mut rows = cx.model().workspace.read(cx).rows();
        let by = |row: &Row| row.started_by.as_ref().is_some_and(|by| by.chat_id == id);
        self.ran_agents || rows.any(by) || workflows::started_any(id, cx)
    }

    /// The chats, workflows and sub-agents, gathered while the list of them is open.
    fn related(&self, id: &str, cx: &App) -> Vec<Related> {
        let workspace = cx.model().workspace.read(cx);
        let rows: Vec<&Row> = workspace.rows().collect();
        let mut all = chats_and_runs(id, &rows, &workflows::all_runs(cx));
        if let Some(chat) = self.shown_chat(cx) {
            all.extend(sub_agents(chat.read(cx)));
        }
        all
    }

    /// The button of the list, which opens it.
    pub(super) fn related_button(
        &mut self,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let related = match self.actions.related {
            true => self.related(id, cx),
            false => Vec::new(),
        };
        let now = match related.iter().any(|one| one.state.goes_on()) {
            true => cx.clock(),
            false => cx.model().clock.read(cx).now(),
        };
        let is_open = |one: &&Related| match &one.what {
            What::Agent { message, agent } => {
                let (message, agent) = (message.clone(), agent.clone());
                panels::is_open(id, &Beside::Subagent { message, agent }, cx)
            }
            _ => false,
        };
        let shown = related.iter().find(is_open).map(|one| one.what.key());
        let options = related.iter().map(|one| choice(one, now));
        let options = Rc::new(options.collect::<Vec<_>>());
        let look = cx.look();
        let page = cx.entity();
        let (opens, toggles) = (page.clone(), page);
        let chat = id.clone();
        picker("sub-chats", "Sub-chats", options, shown.unwrap_or_default())
            .placeholder("Sub-chats")
            .heading("Search sub-chats")
            .hint("Sub-chats")
            .icon(icon("list-tree", 16.))
            .icon_only()
            .searchable()
            .from_end(true)
            .width(look.text_px(420.))
            .on_open(move |_, cx| {
                opens.update(cx, |page, cx| {
                    page.actions.related = true;
                    cx.notify();
                });
            })
            .on_toggle(move |open, _, cx| {
                toggles.update(cx, |page, cx| {
                    if page.actions.related != open {
                        page.actions.related = open;
                        cx.notify();
                    }
                });
            })
            .on_change(move |key, _, cx| {
                let what = related.iter().find(|one| one.what.key() == *key);
                if let Some(what) = what.map(|one| one.what.clone()) {
                    what.open(&chat, cx);
                }
            })
            .into_any_element()
    }
}

/// One of them as the list has it: what it is or uses before its name, and how it stands under it.
fn choice(one: &Related, now: Millis) -> Choice {
    let mark = one.clone();
    let choice = Choice::new(one.what.key(), one.name.clone())
        .group(one.group)
        .detail(one.detail(now))
        .sign(move |cx| sign(&mark, cx));
    match one.state {
        State::Asking => choice.attention(),
        _ => choice,
    }
}

/// What it uses, as its row under the chat shows it, or what it is (`.related-mark`).
fn sign(one: &Related, cx: &App) -> AnyElement {
    let look = cx.look();
    let mark = match (&one.uses, &one.what) {
        (Some((mark, model, connection)), _) => {
            let settings = cx.model().workspace.read(cx).settings();
            let account = connection.as_ref();
            let account = account.and_then(|id| settings.fleet.account_of(id));
            let label = match account {
                Some(account) => format!("{model} · {}", account.name),
                None => model.to_string(),
            };
            let color = connection.as_ref().map(|id| color_of(id, &look, cx));
            let color = color.filter(|_| account.is_some());
            let id = SharedString::from(format!("{}/uses", one.what.key()));
            let mark = chat_uses(mark, color, px(18.), cx);
            div().id(id).hint(label).child(mark).into_any_element()
        }
        (None, What::Run { dynamic: true, .. }) => glyph("target", cx),
        (None, What::Run { .. }) => glyph("workflow", cx),
        (None, _) => glyph("bot", cx),
    };
    div()
        .flex()
        .flex_none()
        .justify_center()
        .w(px(18.))
        .when(one.within, |this| this.ml(px(16.)))
        .child(mark)
        .into_any_element()
}

fn glyph(name: &'static str, cx: &App) -> AnyElement {
    icon(name, 15.)
        .color(cx.look().text_muted)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::chat::Saved;
    use serde_json::{Value, json};

    fn clock(minute: u32) -> String {
        format!("2026-12-24T12:{minute:02}:00.000Z")
    }

    fn at(minute: u32) -> Millis {
        format::parse(&clock(minute)).unwrap()
    }

    fn reply(minute: u32, status: &str) -> Value {
        json!({ "id": format!("reply-{minute}"), "role": "assistant", "status": status,
            "createdAt": clock(minute), "runId": format!("run-{minute}"),
            "durationMs": if status == "running" { Value::Null } else { 60_000.into() } })
    }

    fn chat(id: &str, messages: Value, by: Option<&str>) -> Value {
        let mut chat = json!({ "id": id, "title": format!("Chat {id}"), "createdAt": clock(0),
            "settings": { "provider": "claude", "model": "opus" }, "messages": messages });
        if let Some(by) = by {
            chat["startedBy"] = json!({ "chatId": by });
        }
        chat
    }

    fn row(chat: Value) -> Row {
        Row::read(serde_json::from_value::<Saved>(chat).unwrap())
    }

    fn run(id: &str, status: &str, caller: Option<&str>, chats: &[&str], ended: u32) -> Listed {
        Listed {
            id: id.to_owned().into(),
            title: format!("Run {id}").into(),
            status: status.to_owned().into(),
            caller: caller.map(|caller| caller.to_owned().into()),
            chats: chats.iter().map(|chat| (*chat).to_owned().into()).collect(),
            began: Some(at(1)),
            ended: (status != "running").then(|| at(ended)),
            ..Listed::default()
        }
    }

    fn shown(chat: &str, rows: &[Row], runs: &[Listed]) -> Vec<String> {
        let rows: Vec<&Row> = rows.iter().collect();
        let all = chats_and_runs(chat, &rows, runs);
        let line = |one: &Related| {
            let step = if one.within { "  " } else { "" };
            format!("{step}{} {}", one.what.key(), one.state.word())
        };
        all.iter().map(line).collect()
    }

    #[test]
    fn it_lists_its_chats_and_theirs_the_last_that_ended_first() {
        let mut away = chat("late", json!([reply(8, "error")]), Some("mine"));
        away["archived"] = true.into();
        // It stands among the user's chats, as does what its agent started.
        let mut apart = chat("apart", json!([reply(3, "complete")]), Some("mine"));
        apart["startedBy"]["apart"] = true.into();
        let rows = [
            chat("mine", json!([]), None),
            chat("early", json!([reply(2, "complete")]), Some("mine")),
            away,
            chat("works", json!([reply(1, "running")]), Some("mine")),
            chat("theirs", json!([reply(5, "cancelled")]), Some("early")),
            apart,
            chat("of-apart", json!([]), Some("apart")),
            chat("other", json!([]), Some("elsewhere")),
        ]
        .map(row);
        assert_eq!(
            shown("mine", &rows, &[]),
            [
                "chat:works Running",
                "chat:late Failed",
                "chat:theirs Stopped",
                "chat:apart Finished",
                "chat:early Finished",
            ]
        );
        assert!(shown("other", &rows, &[]).is_empty());
        // Copies that name each other never loop.
        let looped = [
            chat("a", json!([]), Some("b")),
            chat("b", json!([]), Some("a")),
        ]
        .map(row);
        assert_eq!(shown("a", &looped, &[]), ["chat:b "]);
    }

    #[test]
    fn it_lists_the_workflows_it_started_each_with_its_chats() {
        let rows = [
            chat("mine", json!([]), None),
            chat("review", json!([reply(2, "complete")]), Some("mine")),
            chat("sword", json!([reply(3, "complete")]), None),
            chat("shield", json!([reply(4, "running")]), None),
            chat("inner", json!([reply(5, "complete")]), None),
        ]
        .map(row);
        let child = Listed {
            parent: Some("art".into()),
            dynamic: true,
            ..run("child", "completed", None, &["inner"], 9)
        };
        let asks = Listed {
            asks: true,
            ..run("asks", "running", Some("elsewhere"), &[], 0)
        };
        let runs = [
            run("art", "completed", Some("mine"), &["sword", "gone"], 20),
            // A chat a step keeps for every run about its subject is listed once.
            run("again", "running", Some("mine"), &["shield", "sword"], 0),
            child,
            run("reviewed", "failed", Some("review"), &[], 10),
            run("yours", "completed", None, &[], 11),
            asks,
        ];
        assert_eq!(
            shown("mine", &rows, &runs),
            [
                "chat:review Finished",
                "run:again Running",
                "  chat:shield Running",
                "  chat:sword Finished",
                "run:art Finished",
                "run:child Finished",
                "  chat:inner Finished",
                "run:reviewed Failed",
            ]
        );
        assert_eq!(
            shown("elsewhere", &rows, &runs),
            ["run:asks Waiting for you"]
        );
    }

    #[test]
    fn it_lists_the_sub_agents_of_all_its_replies() {
        let with = |mut reply: Value, provider: &str, agents: Value| {
            reply["blocks"] = json!([{ "type": "activity", "text": "Agents", "tool": {
                "id": format!("{provider}:agents"), "revision": 1, "category": "agent",
                "name": "Agents", "status": "complete", "agents": agents } }]);
            reply
        };
        let mut first = with(
            reply(1, "complete"),
            "claude",
            json!([{ "id": "reads", "name": "Read", "status": "complete", "startMs": 60_000,
                "elapsedMs": 120_000, "model": "claude-haiku-4-5" }]),
        );
        first["settings"] = json!({ "provider": "claude", "model": "", "connectionId": "account" });
        let later = with(
            reply(10, "running"),
            "codex",
            json!([
                { "id": "runs", "name": "Run", "status": "running" },
                { "id": "blocked", "name": "Blocked", "status": "blocked" },
                { "id": "stopped", "name": "Stopped", "status": "cancelled" },
            ]),
        );
        let of = |messages: Value| {
            let saved: Saved = serde_json::from_value(chat("mine", messages, None)).unwrap();
            let mut chat = Chat::default();
            chat.take(saved.into(), |_| false);
            chat
        };
        let mine = of(json!([first, later]));
        let agents = sub_agents(&mine);
        let stands: Vec<String> = agents
            .iter()
            .map(|one| format!("{} {}", one.what.key(), one.state.word()))
            .collect();
        assert_eq!(
            stands,
            [
                "agent:reply-10:runs Running",
                "agent:reply-10:blocked Failed",
                "agent:reply-10:stopped Stopped",
                "agent:reply-1:reads Finished",
            ]
        );
        assert_eq!(agents[3].at, Some(at(4)));
        let (mark, model, account) = agents[3].uses.clone().unwrap();
        assert_eq!(
            (mark.provider, model.as_ref()),
            (Provider::Claude, "Haiku 4.5")
        );
        assert_eq!(account.as_deref(), Some("account"));
        assert!(agents[0].uses.is_none(), "its CLI named no model");
        assert!(ran_agents(&mine) && !ran_agents(&of(json!([reply(1, "complete")]))));
        // One left running by a reply that ended is told as nobody knows.
        let left = json!([{ "id": "left", "name": "Left", "status": "running" }]);
        let left = of(json!([with(reply(1, "error"), "claude", left)]));
        assert_eq!(sub_agents(&left)[0].state, State::Unknown);
    }

    #[test]
    fn each_says_how_it_stands_and_since_when() {
        format::set_locale("en-US");
        let of = |state: State, at: Option<Millis>| {
            let one = Related {
                what: What::Chat("a".into()),
                group: CHATS,
                name: "A".into(),
                state,
                at,
                within: false,
                uses: None,
            };
            one.detail(self::at(30))
        };
        assert_eq!(of(State::Running, Some(at(28))), "Running · 2m 0s");
        let today = of(State::Complete, Some(at(5)));
        assert!(
            today.starts_with("Finished · ") && today.ends_with(":05"),
            "{today}"
        );
        let before = format::parse("2026-12-20T12:05:00.000Z");
        let before = of(State::Error, before);
        assert!(before.starts_with("Failed · Dec 20, "), "{before}");
        assert_eq!(of(State::Limited, None), "Usage limit");
        assert_eq!(of(State::Idle, None), "");
    }
}
