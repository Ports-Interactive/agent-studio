//! How the composer stands: the chat or the new chat it writes in, what that chat's reply does now,
//! and what keeps its next message from going.
use super::{
    drafts::saved::Key,
    mentions, queue,
    talk::{self, Talk},
};
use crate::{
    client::Host,
    history,
    model::{
        Chat, ChatSettings, Flow, Goal, HasModel, Location, Message, Provider, Row, accounts,
        limits, settings::QueuedMessage,
    },
    workflows,
};
use gpui_kit::{App, SharedString};

/// The reply that runs in the composer's chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Running {
    /// None for one the chat does not name yet.
    pub run: Option<SharedString>,
    pub provider: Provider,
    pub connection: Option<SharedString>,
    /// It compacts the chat, and takes nothing meanwhile.
    pub compact: bool,
    /// Codex's Persistent mode: what is sent reaches it, and wakes it while it rests.
    pub persistent: bool,
    pub rests: bool,
    /// It only waits for background work, so a message sent now goes at once.
    pub waits: bool,
    pub stopping: bool,
}

/// What stands in the next message's way, as the line over the composer says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hint {
    /// The computer of this name is offline.
    Offline(SharedString),
    /// The computer has nowhere to run a chat, or none is chosen.
    NoEnvironment,
    NoComputer,
    /// The agent is not there, on this account.
    SetUp(Provider, Option<SharedString>),
    /// The account's computer cannot be reached.
    Disconnected,
    /// The chat's account is no longer connected.
    Gone,
    /// The agents of this computer are still looked for, or the other computers are yet to be heard of, a
    /// moment after a start.
    Checking,
    /// The account of this name asks for its sign-in.
    SignIn(SharedString, Option<SharedString>),
    Unverified(Provider, Option<SharedString>),
}

impl Hint {
    pub fn says(&self) -> SharedString {
        match self {
            Self::Offline(name) => format!("{name} is offline.").into(),
            Self::NoEnvironment => "Nothing on this computer can run a chat.".into(),
            Self::NoComputer => "Choose a computer.".into(),
            Self::Disconnected => "The computer is offline, or the relay is.".into(),
            Self::Gone => "This account is not there any more.".into(),
            Self::Checking => "Goes as soon as its agent is found.".into(),
            Self::SetUp(provider, _) => format!("{} is not set up here.", provider.name()).into(),
            Self::SignIn(name, _) => format!("{name} is signed out.").into(),
            Self::Unverified(provider, _) => format!("{} does not answer.", provider.name()).into(),
        }
    }

    /// What is wrong with who answers, in words that others follow.
    pub fn wrong(&self) -> Option<SharedString> {
        let is_wrong = !matches!(
            self,
            Self::NoEnvironment | Self::NoComputer | Self::Checking
        );
        is_wrong.then(|| self.says().trim_end_matches('.').to_owned().into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub key: Key,
    /// None for a new chat.
    pub chat: Option<SharedString>,
    /// The sub-agent of that chat on whose page it stands.
    pub talk: Option<Talk>,
    /// The new chat's own id.
    pub scratch: Option<SharedString>,
    pub flow: Option<Flow>,
    pub settings: ChatSettings,
    pub location: Option<Location>,
    /// Where the mentions chosen now are chosen (`mentions::scope`).
    pub scope: SharedString,
    pub forked: bool,
    pub running: Option<Running>,
    pub hint: Option<Hint>,
    /// Its account can answer its lists, whatever else is in the way.
    pub available: bool,
    /// The next message can go, where no reply runs.
    pub ready: bool,
    pub read_only: bool,
    /// The chat was rewound, which can still be taken back.
    pub rewound: bool,
    pub can_compact: bool,
    /// Another account answers the next message than the last.
    pub switched: bool,
    pub queue: Vec<QueuedMessage>,
}

/// Whether a Claude reply with the settings `next` keeps the process of one with `last`: the model
/// changes in the running process, and the rest needs another (`sameProcess`).
fn same_process(last: &ChatSettings, next: &ChatSettings) -> bool {
    let part = |settings: &ChatSettings| ChatSettings {
        model: SharedString::default(),
        max_thinking_tokens: None,
        instructions: SharedString::default(),
        persistent: None,
        plan_mode: settings.plan_mode.filter(|plans| *plans),
        fallback_model: settings.fallback_model.clone().filter(|it| !it.is_empty()),
        output_schema: settings.output_schema.clone().filter(|it| !it.is_empty()),
        ..settings.clone()
    };
    part(last) == part(next)
}

/// Whether the reply that runs in the chat `chat` only waits for background work, and gives way at once to what is
/// sent there.
pub(super) fn gives_way(chat: &str, cx: &App) -> bool {
    let row = cx.model().workspace.read(cx).row(chat);
    let running = row.and_then(|row| Running::of(row, false));
    running.is_some_and(|running| running.waits)
}

impl Running {
    fn of(row: &Row, stopping: bool) -> Option<Self> {
        let messages = row.tail().rev();
        // The newest, as a reply that takes over another runs beside it until that one ends.
        let reply = messages
            .filter(|message| message.is_reply())
            .find(|message| message.is_running())?;
        let settings = reply.settings.as_deref();
        let provider = settings.map_or(row.settings.provider, |settings| settings.provider);
        let waits = provider == Provider::Claude
            && !reply.compact
            && row.last().is_some_and(|last| last.id == reply.id)
            && reply.background_wait.is_some_and(|wait| wait > 0)
            && settings.is_some_and(|settings| same_process(settings, &row.settings));
        Some(Self {
            run: reply.run_id.clone(),
            provider,
            connection: settings.and_then(|settings| settings.connection_id.clone()),
            compact: reply.compact || reply.idle_compact,
            persistent: provider == Provider::Codex && settings.is_some_and(ChatSettings::persists),
            rests: reply.rests().is_some(),
            waits,
            stopping,
        })
    }

    /// Codex takes images, skills and mentions into a turn under way; the other agents only text.
    pub fn carries(&self) -> bool {
        self.provider == Provider::Codex
    }

    /// Whether a message can reach it as it runs.
    pub fn steers(&self) -> bool {
        self.run.is_some() && !self.compact && !self.stopping
    }
}

/// How the account of `settings` stands, on whichever computer runs it.
fn status<'a>(settings: &ChatSettings, cx: &'a App) -> Option<&'a accounts::ProviderStatus> {
    let accounts = cx.model().accounts.read(cx);
    match &settings.connection_id {
        Some(connection) => accounts.status(connection, cx),
        None => {
            let mut clis = accounts.clis.iter();
            clis.find(|cli| cli.id == settings.provider.id())
        }
    }
}

/// What a message to `settings` at `location` waits for. `saved`: the chat has messages already,
/// so it keeps its agent.
pub fn hint(
    settings: &ChatSettings,
    location: Option<&Location>,
    computer: &str,
    saved: bool,
    cx: &App,
) -> Option<Hint> {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let (fleet, accounts) = (&workspace.settings().fleet, model.accounts.read(cx));
    let views = fleet.computer_views();
    let view = views.iter().find(|view| view.id == computer);
    if let Some(view) = view {
        let mut places = view.environments.iter();
        if !places.any(|place| accounts.is_online(&place.id, cx)) {
            return Some(match accounts.knows_others(cx) {
                true => Hint::Offline(view.name.clone()),
                false => Hint::Checking,
            });
        }
    }
    if location.is_none() && !saved {
        return Some(match view {
            Some(_) => Hint::NoEnvironment,
            None => Hint::NoComputer,
        });
    }
    let (provider, connection) = (settings.provider, settings.connection_id.clone());
    if !saved && connection.is_none() && view.is_some_and(|view| view.wsl) {
        return Some(Hint::SetUp(provider, None));
    }
    let known = connection.as_ref().and_then(|id| fleet.connection(id));
    let Some(status) = status(settings, cx) else {
        let elsewhere = known.is_some_and(|known| workspace.host_of(Some(&known.id)) != Host::Here);
        return Some(match () {
            () if elsewhere && accounts.knows_others(cx) => Hint::Disconnected,
            () if elsewhere => Hint::Checking,
            () if connection.is_some() && known.is_none() => Hint::Gone,
            () => Hint::Checking,
        });
    };
    if !status.installed && !status.check_failed {
        return Some(Hint::SetUp(provider, connection));
    }
    if status.auth == "ready" {
        return None;
    }
    if status.auth != "login" {
        return Some(Hint::Unverified(provider, connection));
    }
    // Its name as the Agent picker lists it: with the account's where there are several.
    let beside = match (location, &view) {
        (Some(location), _) => fleet.connections_at(location, Some(provider)).len(),
        (None, _) => 0,
    };
    let account = known.and_then(|known| fleet.account(&known.account_id));
    let name = match account.filter(|_| beside > 1) {
        Some(account) => format!("{} · {}", provider.name(), account.name).into(),
        None => provider.name().into(),
    };
    Some(Hint::SignIn(name, connection))
}

/// Whether the account of `settings` can answer a message at `location` (`readyToSend`): it is connected
/// there, signed in and within reach. `saved`: the chat has messages already.
pub fn answers(
    settings: &ChatSettings,
    location: Option<&Location>,
    saved: bool,
    cx: &App,
) -> bool {
    let model = cx.model();
    let (workspace, link) = (model.workspace.read(cx), model.link.read(cx));
    let fleet = &workspace.settings().fleet;
    let there = match location {
        None => saved,
        Some(location) => {
            let own = settings.connection_id.is_some()
                || workspace.host_of_environment(&location.environment_id) == Host::Here;
            let connected = || {
                let mut connections = fleet.connections_at(location, None).into_iter();
                connections.any(|known| Some(&known.id) == settings.connection_id.as_ref())
            };
            own && (saved && !location.has_folder() || connected())
        }
    };
    let host = workspace.host_of(settings.connection_id.as_deref());
    // Another computer is asked through the relay.
    let reached = host == Host::Here || (link.is_paired() && link.error.is_none());
    workspace.is_ready()
        && there
        && reached
        && status(settings, cx).is_some_and(accounts::ProviderStatus::is_ready)
}

/// Whether the chat `chat` can take a message now (`canSendQueued`).
pub fn can_send(chat: &str, cx: &App) -> bool {
    !history::is_changing(chat, cx) && takes(chat, cx)
}

/// The same of the message its history changes for.
pub(super) fn takes(chat: &str, cx: &App) -> bool {
    let model = cx.model();
    let Some(row) = model.workspace.read(cx).row(chat) else {
        return false;
    };
    row.running().is_none()
        && !model.replies.read(cx).is_stopping(chat, cx)
        && !workflows::read_only(chat, cx)
        && answers(&row.settings, row.location.as_ref(), true, cx)
}

impl Standing {
    /// None while there is nothing to write in: the workspace is being read, or no new chat was
    /// begun.
    pub fn of(cx: &App) -> Option<Self> {
        let model = cx.model();
        let (workspace, next) = (model.workspace.read(cx), model.next.read(cx));
        if !workspace.is_ready() {
            return None;
        }
        let chat = next.chat(cx);
        let row = match &chat {
            Some(chat) => Some(workspace.row(chat)?),
            None => None,
        };
        let scratch = match row {
            Some(_) => None,
            None => Some(next.scratch()?),
        };
        let talk = talk::shown(cx).map(|(chat, id)| Talk::of(&chat, &id, cx));
        let (settings, location) = (next.settings(cx), next.location(cx));
        let key = match (&chat, scratch) {
            (Some(chat), _) => match &talk {
                Some(talk) => Key::agent(chat, &talk.known.id),
                None => Key::chat(chat),
            },
            (None, Some(scratch)) => Key::scratch(&scratch.id),
            (None, None) => return None,
        };
        let id = scratch.map(|scratch| scratch.id.clone());
        let own = id.clone().unwrap_or_default();
        let scope = mentions::scope(&settings, location.as_ref(), chat.as_deref(), &own);
        let saved = row.is_some();
        let stopping = chat
            .as_ref()
            .is_some_and(|chat| model.replies.read(cx).is_stopping(chat, cx));
        let running = row.and_then(|row| Running::of(row, stopping));
        let ready = running.is_none() && answers(&settings, location.as_ref(), saved, cx);
        let connection = settings.connection_id.as_deref();
        let last = row.and_then(Row::latest_reply);
        let answered = last.and_then(|reply| reply.settings.as_ref()?.connection_id.clone());
        // A message on its way ends the rewind once it went.
        let rewound = running.is_none() && row.is_some_and(|row| row.rewind.is_some());
        let compacts = matches!(settings.provider, Provider::Claude | Provider::Codex);
        let read_only = chat
            .as_ref()
            .is_some_and(|chat| workflows::read_only(chat, cx));
        let changing = chat
            .as_ref()
            .is_some_and(|chat| history::is_changing(chat, cx));
        let ready = ready && !changing;
        Some(Self {
            key,
            talk,
            scratch: id,
            flow: scratch.and_then(|scratch| scratch.flow.clone()),
            hint: hint(&settings, location.as_ref(), &next.computer(cx), saved, cx),
            available: model
                .accounts
                .read(cx)
                .can_ask(settings.provider, connection, cx),
            can_compact: ready
                && !read_only
                && !rewound
                && compacts
                && last.is_some()
                && answered == settings.connection_id,
            switched: answered.is_some()
                && connection.is_some()
                && answered.as_deref() != connection,
            ready: ready && !read_only,
            forked: row.is_some_and(|row| row.forked),
            queue: chat
                .as_ref()
                .map(|chat| queue::of(workspace.settings(), chat))
                .unwrap_or_default(),
            scope: scope.into(),
            chat,
            settings,
            location,
            running,
            read_only,
            rewound,
        })
    }

    /// Whether who answers is still looked for, as a moment after a start.
    pub fn looks(&self) -> bool {
        self.hint == Some(Hint::Checking)
    }

    /// Whether it makes a workflow with its first message.
    pub fn begins_flow(&self) -> bool {
        self.flow.as_ref().is_some_and(|flow| flow.id.is_none())
    }
}

/// The goal of a Codex chat as its latest reply that told of one left it (`chatGoal`).
pub fn goal(chat: &Chat) -> Option<&Goal> {
    let told = |message: &&Message| message.is_reply() && message.goal.is_some();
    let goal = chat.messages.iter().rev().find(told)?.goal.as_ref()?;
    let stands = goal.cleared != Some(true) && !goal.objective.trim().is_empty();
    (chat.settings.provider == Provider::Codex && stands).then_some(goal)
}

/// Whether something went wrong with `reply` that waits for its user. After a usage limit its chat goes on
/// by itself.
pub fn has_failed(reply: &Message) -> bool {
    reply.status == crate::model::Status::Error && limits::limit_of(reply).is_none()
}

/// Whether the reply `reply` is a plan Codex proposed in Plan mode that nothing followed yet
/// (`implementablePlan`).
pub fn is_plan(reply: &Message) -> bool {
    let settings = reply.settings.as_deref();
    let planned = settings.is_some_and(|it| it.provider == Provider::Codex && it.plans());
    let mut plans = reply.proposed_plans.iter();
    reply.is_reply()
        && reply.status == crate::model::Status::Complete
        && planned
        && plans.any(|plan| plan.complete && !plan.text.trim().is_empty())
}
