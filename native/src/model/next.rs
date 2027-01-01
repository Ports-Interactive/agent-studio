//! What the next message goes with: the agent, its account, model, reasoning and folder of the chat the
//! window shows, or of a new one that has no message yet. The toolbar and the composer both change
//! it, and what the user picks there is what new chats start with
//! (`changeSettings` and `newChat` in src/routes/+page.svelte).
use super::{
    HasModel,
    accounts::Accounts,
    message::{ChatSettings, Location, Provider},
    nav::{How, Nav, Place, Stop},
    settings::{AutoCompactDefaults, Connection, LastBranch, Preferences, list_of, object_of},
    workspace::{Workspace, new_id},
};
use crate::{
    format::{self, Millis},
    workflows,
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString};
use serde_json::{Map, Value};

/// The Reasoning slider's last stop, Codex's Persistent mode.
pub const PERSISTENT: &str = "persistent";
/// How many folders this device remembers as chosen lately.
const RECENT: usize = 30;

/// What a new chat becomes the first message of: a workflow, or a mission its agent drives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    pub mission: bool,
    /// The workflow it becomes the assistant of; none makes one.
    pub id: Option<SharedString>,
}

/// A chat that has no message yet. Each new chat is one, and those with something written in them
/// stay in the sidebar until they are sent or discarded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scratch {
    pub id: SharedString,
    /// The computer it is on, as the pickers name one.
    pub computer: SharedString,
    /// None while its computer has nowhere to run one.
    pub location: Option<Location>,
    pub settings: ChatSettings,
    pub created_at: Millis,
    /// Its account follows the accounts' usage until one is chosen.
    pub balanced: bool,
    /// The branch it starts from, and whether in a worktree of its own; none until chosen.
    pub branch: Option<SharedString>,
    pub worktree: Option<bool>,
    /// The branch last chosen in its folder when it began there, which it starts from while none is
    /// chosen for it: what is chosen for other chats meanwhile is not for this one.
    pub last_branch: Option<LastBranch>,
    pub flow: Option<Flow>,
    /// What the sidebar calls it, and whether something is written in it (composer).
    pub title: SharedString,
    pub filled: bool,
}

/// Where the user picked something, which new chats then start with. Nothing else is remembered:
/// neither a chat's own settings as it is opened or sent in, nor what the app chooses by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Agent,
    Model,
    Reasoning,
}

/// How a new chat starts. What is not said comes from what this device remembers.
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub provider: Option<Provider>,
    pub connection: Option<SharedString>,
    pub location: Option<Location>,
    pub computer: Option<SharedString>,
    /// The account was not the user's choice, as when `/new` goes on from another chat.
    pub unnamed: bool,
    /// It takes the place of a chat that leaves, or is there as the window opens: the lists and the
    /// keyboard stay where they are.
    pub quiet: bool,
    /// How the window goes to it, unless it is `quiet`: that one shows where the new chat before it did.
    pub how: How,
    pub flow: Option<Flow>,
}

impl Start {
    /// Whether its user chose the folder or the computer it begins in, which the lists then show, and
    /// goes on to write it.
    pub fn is_placed(&self) -> bool {
        !self.quiet && (self.location.is_some() || self.computer.is_some())
    }
}

/// The new chats changed, or which of them is open.
pub struct ScratchesChanged;

impl EventEmitter<ScratchesChanged> for Next {}

/// Its user goes to a new chat, begun or left before.
#[derive(Clone, Debug, PartialEq)]
pub struct WentToNew {
    /// It makes a workflow, or belongs to one.
    pub flow: bool,
    /// The computer its user chose for it, as the pickers name one, and the folder.
    pub placed: Option<(SharedString, Option<Location>)>,
}

impl EventEmitter<WentToNew> for Next {}

pub struct Next {
    workspace: Entity<Workspace>,
    accounts: Entity<Accounts>,
    nav: Entity<Nav>,
    scratches: Vec<Scratch>,
    /// The new chat the window shows while it shows one.
    open: SharedString,
    /// A new chat moved to a computer some of whose CLIs were not checked yet, with the settings it
    /// was given.
    unsettled: Option<(SharedString, ChatSettings)>,
}

/// What a new chat of `provider` starts with: what this device remembers (`settingsFor`).
pub fn settings_for(
    preferences: &Preferences,
    provider: Provider,
    sizes: &AutoCompactDefaults,
) -> ChatSettings {
    let remembered = preferences.model_by_provider.get(provider.id());
    let model = remembered.cloned().unwrap_or_default();
    let levels = preferences.reasoning_by_provider.get(provider.id());
    let reasoning = levels.and_then(|levels| levels.get(model.as_ref()));
    let usual = match provider {
        Provider::Gemini if !model.is_empty() => "medium",
        _ => "",
    };
    ChatSettings {
        connection_id: preferences.starts_on(provider).cloned(),
        provider,
        reasoning: reasoning.cloned().unwrap_or_else(|| usual.into()),
        model,
        auto_compact_tokens: match provider {
            Provider::Claude => sizes.claude,
            Provider::Codex => sizes.codex,
            Provider::Gemini => None,
        },
        ..ChatSettings::default()
    }
}

/// Remembers what was picked, in the settings as they are saved.
fn remember(raw: &mut Map<String, Value>, settings: &ChatSettings, picked: Picked) {
    let preferences = object_of(raw, "preferences");
    let provider = settings.provider.id();
    if picked == Picked::Agent {
        preferences.insert("lastProvider".into(), provider.into());
        if let Some(connection) = &settings.connection_id {
            object_of(preferences, "connectionByProvider")
                .insert(provider.into(), connection.to_string().into());
        }
        return;
    }
    if picked == Picked::Model {
        object_of(preferences, "modelByProvider")
            .insert(provider.into(), settings.model.to_string().into());
    }
    object_of(object_of(preferences, "reasoningByProvider"), provider).insert(
        settings.model.to_string(),
        settings.reasoning.to_string().into(),
    );
}

impl Next {
    pub fn new(
        workspace: &Entity<Workspace>,
        accounts: &Entity<Accounts>,
        nav: &Entity<Nav>,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.observe(accounts, |next, _, cx| {
                next.settle(cx);
                next.leave_unlisted(cx);
            })
            .detach();
            cx.subscribe_self(|next, _: &ScratchesChanged, cx| next.leave_unlisted(cx))
                .detach();
            // Each tab has one of its own, so what closes or leads back may come to another than was open last.
            cx.observe(nav, |next, nav, cx| {
                let shown = nav.read(cx).page(&Place::NewChat);
                let is_other = next.open != shown;
                // One that went meanwhile gives way to the one that is open, where there is any: as the window opens
                // it may be yet to be read.
                if is_other && (next.take_up(&shown, false, cx) || next.scratch().is_some()) {
                    next.shows(None, cx);
                }
            })
            .detach();
            Self {
                workspace: workspace.clone(),
                accounts: accounts.clone(),
                nav: nav.clone(),
                scratches: Vec::new(),
                open: SharedString::default(),
                unsettled: None,
            }
        })
    }

    /// The chat the window shows, or whose sub-agent it shows, unless it is a new one.
    pub fn chat(&self, cx: &App) -> Option<SharedString> {
        self.nav.read(cx).of_chat().cloned()
    }

    pub fn scratches(&self) -> &[Scratch] {
        &self.scratches
    }

    /// The new chat that is written, whether or not the window shows it now.
    pub fn scratch(&self) -> Option<&Scratch> {
        let mut scratches = self.scratches.iter();
        scratches.find(|scratch| scratch.id == self.open)
    }

    /// Changes the new chat `id`.
    pub fn change_scratch(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Scratch),
        cx: &mut Context<Self>,
    ) {
        if let Some(scratch) = self.scratches.iter_mut().find(|scratch| scratch.id == id) {
            let before = scratch.clone();
            change(scratch);
            if *scratch != before {
                cx.emit(ScratchesChanged);
                cx.notify();
            }
        }
    }

    /// The settings the next message goes with.
    pub fn settings(&self, cx: &App) -> ChatSettings {
        let workspace = self.workspace.read(cx);
        if let Some(chat) = self.chat(cx) {
            let row = workspace.row(&chat);
            return row.map(|row| row.settings.clone()).unwrap_or_default();
        }
        if let Some(scratch) = self.scratch() {
            return scratch.settings.clone();
        }
        let index = workspace.settings();
        settings_for(
            &index.preferences,
            index.preferences.last_provider,
            &index.auto_compact_defaults,
        )
    }

    /// Where the next message works.
    pub fn location(&self, cx: &App) -> Option<Location> {
        match self.chat(cx) {
            Some(chat) => self.workspace.read(cx).row(&chat)?.location.clone(),
            None => self.scratch()?.location.clone(),
        }
    }

    /// The computer it is on, as the pickers name one.
    pub fn computer(&self, cx: &App) -> SharedString {
        let fleet = &self.workspace.read(cx).settings().fleet;
        if let Some(location) = self.location(cx) {
            return fleet.computer_of(&location);
        }
        let scratch = self.scratch();
        scratch
            .map(|scratch| scratch.computer.clone())
            .unwrap_or_default()
    }

    fn is_running(&self, cx: &App) -> bool {
        let Some(chat) = self.chat(cx) else {
            return false;
        };
        let row = self.workspace.read(cx).row(&chat);
        row.is_some_and(|row| row.running().is_some())
    }

    /// The accounts of the chat's agent it may go on with, on the computer it works on
    /// (`switchableConnections`): none where there is no other, nor for one that a workflow's run started.
    pub fn switchable(&self, cx: &App) -> Vec<SharedString> {
        let chat = self.chat(cx);
        let Some(chat) = chat.filter(|chat| !workflows::read_only(chat, cx)) else {
            return Vec::new();
        };
        let workspace = self.workspace.read(cx);
        let Some(row) = workspace.row(&chat) else {
            return Vec::new();
        };
        let fleet = &workspace.settings().fleet;
        let Some(location) = row.listed_at(fleet, workspace.installation()) else {
            return Vec::new();
        };
        let offered = fleet.connections_at(&location, Some(row.settings.provider));
        let own = row.settings.connection_id.as_ref();
        if offered.iter().all(|offered| Some(&offered.id) == own) {
            return Vec::new();
        }
        let ids = offered.into_iter().map(|offered| offered.id.clone());
        ids.collect()
    }

    /// Sets what the next message goes with. While a reply runs only its account, model, reasoning
    /// and modes may change, and a chat keeps its agent. One that a workflow's run started keeps all that has.
    pub fn change(
        &mut self,
        settings: ChatSettings,
        picked: Option<Picked>,
        cx: &mut Context<Self>,
    ) {
        let chat = self.chat(cx);
        let own = chat.as_ref();
        if own.is_some_and(|chat| workflows::read_only(chat, cx)) {
            return;
        }
        let now = self.settings(cx);
        // The account it has already may be chosen for a new chat, which then keeps it.
        let keeps = picked == Some(Picked::Agent) && chat.is_none();
        if settings == now && !keeps {
            return;
        }
        let fixed = |settings: &ChatSettings| ChatSettings {
            connection_id: None,
            model: SharedString::default(),
            reasoning: SharedString::default(),
            fast_mode: None,
            persistent: None,
            auto_compact_tokens: None,
            plan_mode: settings.plan_mode.filter(|plans| *plans),
            ..settings.clone()
        };
        if self.is_running(cx) && fixed(&settings) != fixed(&now) {
            return;
        }
        if chat.is_some() {
            let another = settings.connection_id != now.connection_id;
            let offered = || {
                let accounts = self.switchable(cx);
                let chosen = settings.connection_id.as_ref();
                chosen.is_some_and(|id| accounts.contains(id))
            };
            if settings.provider != now.provider || (another && !offered()) {
                return;
            }
        }
        match picked {
            Some(picked) if self.is_of_workflow(cx) => workflows::remember(&settings, picked, cx),
            Some(picked) => self.workspace.update(cx, |workspace, cx| {
                workspace.change_settings(|raw| remember(raw, &settings, picked), cx);
            }),
            None => {}
        }
        match chat {
            Some(chat) => {
                let saved = serde_json::to_value(&settings).unwrap_or_default();
                let dated = |raw: &mut Map<String, Value>| {
                    raw.insert("updatedAt".into(), format::iso(format::now()).into());
                };
                self.workspace.update(cx, |workspace, cx| {
                    workspace.choose(&chat, |settings| *settings = saved, cx);
                    workspace.change_chat(&chat, dated, cx);
                });
            }
            None => {
                let open = self.open.clone();
                let change = |scratch: &mut Scratch| {
                    scratch.settings = settings;
                    // An account chosen for a new chat stays, whatever the accounts' usage.
                    if picked == Some(Picked::Agent) {
                        scratch.balanced = false;
                    }
                };
                self.change_scratch(&open, change, cx);
            }
        }
        cx.notify();
    }

    /// Whether the chat shown is a workflow's, or a new one that makes or changes one: what it goes
    /// with is remembered apart (`workflowChat`).
    fn is_of_workflow(&self, cx: &App) -> bool {
        match self.chat(cx) {
            Some(chat) => workflows::of_chat(&chat, cx).is_some(),
            None => self.scratch().is_some_and(|scratch| scratch.flow.is_some()),
        }
    }

    /// The account of `provider` a chat at `location` starts on (`preferredConnection`): `account`
    /// where it is connected there, else the one new chats start on, else the CLI's own.
    fn preferred(
        &self,
        provider: Provider,
        location: &Location,
        account: Option<&str>,
        cx: &App,
    ) -> Option<SharedString> {
        let index = self.workspace.read(cx).settings();
        let candidates = index.fleet.connections_at(location, Some(provider));
        let remembered = index.preferences.starts_on(provider);
        let accounts = self.accounts.read(cx);
        let installed = |id: &str| {
            let status = accounts.status(id, cx);
            status.is_some_and(|status| status.installed)
        };
        let find = |test: &dyn Fn(&Connection) -> bool| {
            let found = candidates.iter().find(|candidate| test(candidate));
            found.map(|found| found.id.clone())
        };
        account
            .and_then(|account| find(&|candidate| candidate.account_id == account))
            .or_else(|| find(&|candidate| Some(&candidate.id) == remembered))
            .or_else(|| {
                find(&|candidate| candidate.profile == "existing" && installed(&candidate.id))
            })
            .or_else(|| candidates.first().map(|first| first.id.clone()))
    }

    /// `settings` on another computer (`settingsAtLocation`): the same agent where it is there, with
    /// the same account where that is connected.
    pub fn settings_at(
        &self,
        settings: &ChatSettings,
        location: &Location,
        cx: &App,
    ) -> ChatSettings {
        let index = self.workspace.read(cx).settings();
        let accounts = self.accounts.read(cx);
        let there = |provider| index.fleet.connections_at(location, Some(provider));
        let is_installed = |provider: &Provider| {
            there(*provider).iter().any(|connection| {
                let status = accounts.status(&connection.id, cx);
                status.is_some_and(|status| status.installed)
            })
        };
        let all = Provider::ALL.into_iter();
        let installed: Vec<Provider> = all.clone().filter(is_installed).collect();
        let supported: Vec<Provider> = all
            .filter(|provider| !there(*provider).is_empty())
            .collect();
        let own = settings.provider;
        let provider = match () {
            () if installed.contains(&own) => own,
            () if !installed.is_empty() => installed[0],
            () if supported.contains(&own) => own,
            () => supported.first().copied().unwrap_or(own),
        };
        let account = settings.connection_id.as_ref();
        let account = account
            .and_then(|id| index.fleet.connection(id))
            .map(|connection| connection.account_id.clone());
        let kept = if provider == own {
            settings.clone()
        } else {
            settings_for(&index.preferences, provider, &index.auto_compact_defaults)
        };
        ChatSettings {
            instructions: settings.instructions.clone(),
            output_schema: settings
                .output_schema
                .clone()
                .filter(|_| provider != Provider::Gemini),
            connection_id: self.preferred(provider, location, account.as_deref(), cx),
            ..kept
        }
    }

    /// The computer the app runs on, as the pickers name it.
    fn here(&self, cx: &App) -> SharedString {
        let workspace = self.workspace.read(cx);
        let Some(here) = workspace.installation() else {
            return SharedString::default();
        };
        let place = workspace.settings().fleet.environment(&here.id);
        place
            .map_or(&here.computer_id, |place| &place.computer_id)
            .clone()
    }

    /// Has `location` offer every agent, before a chat there takes one.
    fn offer_at(location: &Location, cx: &mut App) {
        let (clis, place) = (cx.model().clis.clone(), location.execution().clone());
        clis.update(cx, |clis, cx| clis.offer(&place, cx));
    }

    /// Opens a new chat (`newChat`).
    pub fn start(&mut self, start: Start, cx: &mut Context<Self>) {
        let index = self.workspace.read(cx).settings().clone();
        let (fleet, preferences) = (&index.fleet, &index.preferences);
        let provider = start.provider.unwrap_or(preferences.last_provider);
        let mut settings = settings_for(preferences, provider, &index.auto_compact_defaults);
        let recent = preferences.recent_locations.iter().cloned();
        let mut recent = recent.map(|location| fleet.inside_distribution(location));
        let named = start.connection.as_ref();
        let named = named.and_then(|id| fleet.connection(id));
        let mut computer = start.computer.clone().unwrap_or_else(|| self.here(cx));
        let location = if let Some(connection) = named {
            settings.connection_id = Some(connection.id.clone());
            let place = fleet.environment(&connection.environment_id);
            computer = place
                .map(|place| place.view_id().clone())
                .unwrap_or_default();
            let location = recent
                .find(|location| *location.execution() == connection.environment_id)
                .or_else(|| place.map(Location::standalone));
            if let Some(alone) = location.as_ref().filter(|location| !location.has_folder()) {
                Self::offer_at(alone, cx);
            }
            location
        } else {
            let given = start.location.clone();
            let location = given
                .map(|location| fleet.inside_distribution(location))
                .or_else(|| {
                    let connected =
                        |location: &Location| !fleet.connections_at(location, None).is_empty();
                    let known = recent.find(connected);
                    known.filter(|_| start.computer.is_none())
                })
                .or_else(|| fleet.standalone_at(&computer));
            match &location {
                Some(location) => {
                    Self::offer_at(location, cx);
                    computer = fleet.computer_of(location);
                    settings = self.settings_at(&settings, location, cx);
                }
                None => settings.connection_id = None,
            }
            location
        };
        let balances = preferences.balance_accounts == Some(true);
        let balanced = balances && (named.is_none() || start.unnamed);
        if start.provider.is_some() && start.flow.is_none() {
            // Chat from Connections and `/new` name the agent and account to start with. One that
            // balancing chooses is no choice of the user's to remember.
            let remembered = ChatSettings {
                connection_id: settings.connection_id.clone().filter(|_| !balanced),
                ..settings.clone()
            };
            self.workspace.update(cx, |workspace, cx| {
                workspace.change_settings(|raw| remember(raw, &remembered, Picked::Agent), cx);
            });
        }
        let went = (!start.quiet).then(|| WentToNew {
            flow: start.flow.is_some(),
            placed: start.is_placed().then(|| {
                let given = start.location.clone();
                let given = given.map(|location| fleet.inside_distribution(location));
                (computer.clone(), given)
            }),
        });
        let last_branch = location.as_ref();
        let last_branch = last_branch.and_then(|location| preferences.last_branch(location));
        let scratch = Scratch {
            id: new_id(),
            computer,
            location,
            settings,
            created_at: format::now(),
            balanced,
            last_branch,
            flow: start.flow,
            ..Scratch::default()
        };
        self.open = scratch.id.clone();
        self.scratches.push(scratch);
        self.shows((!start.quiet).then_some(start.how), cx);
        if let Some(went) = went {
            cx.emit(went);
        }
        cx.emit(ScratchesChanged);
        cx.notify();
    }

    /// The window shows the one that is open, which its user goes to by `how`, or by nothing they did, in the place of
    /// the one before it. One left behind with nothing in it goes.
    fn shows(&mut self, how: Option<How>, cx: &mut Context<Self>) {
        let to = Stop::at(Place::NewChat, self.open.clone());
        let (open, before) = (self.open.clone(), self.nav.read(cx).page(&Place::NewChat));
        let mut others = self.scratches.iter().filter(|scratch| scratch.filled);
        let leaves = others.any(|scratch| scratch.id == before);
        self.nav.update(cx, |nav, cx| match how {
            Some(how) => nav.go_to(to, how, cx),
            None => nav.begun(&to, leaves, cx),
        });
        self.keeps(|scratch| scratch.filled || scratch.id == open, cx);
    }

    /// Lets go of all but those that `stay`, and nobody goes back to one of them. Answers whether there were any.
    fn keeps(&mut self, stay: impl Fn(&Scratch) -> bool, cx: &mut Context<Self>) -> bool {
        let gone = self.scratches.extract_if(.., |own| !stay(own));
        let gone: Vec<SharedString> = gone.map(|own| own.id).collect();
        if gone.is_empty() {
            return false;
        }
        let is_gone = |own: &Stop| own.place == Place::NewChat && gone.contains(&own.page);
        self.nav.update(cx, |nav, cx| nav.leaves_out(is_gone, cx));
        true
    }

    /// Goes back to the new chat `id` (`openScratch`), which has something written in it.
    pub fn open(&mut self, id: &str, how: How, cx: &mut Context<Self>) {
        if self.take_up(id, true, cx) {
            self.shows(Some(how), cx);
        }
    }

    /// Goes on with the new chat `id` as the window opens, or where its message came back: the lists stay where they
    /// are.
    pub fn go_on(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.take_up(id, false, cx) {
            self.shows(None, cx);
        }
    }

    /// Has the new chat `id` be the one that is open, where there is one of that. Its computer may have changed since:
    /// an account that is connected there no more gives way to one that is.
    fn take_up(&mut self, id: &str, asked: bool, cx: &mut Context<Self>) -> bool {
        let left = self.scratches.iter().find(|scratch| scratch.id == id);
        let Some(scratch) = left.cloned() else {
            return false;
        };
        let shows = self.scratch().is_some_and(|open| open.id == id) && self.chat(cx).is_none();
        self.open = scratch.id.clone();
        if shows {
            cx.notify();
            return true;
        }
        let fleet = self.workspace.read(cx).settings().fleet.clone();
        let location = match scratch.location.clone() {
            Some(location) => Some(fleet.inside_distribution(location)),
            None => fleet.standalone_at(&scratch.computer),
        };
        let runs = location
            .as_ref()
            .filter(|it| fleet.execution_of(it).is_some());
        let own = scratch.settings.connection_id.as_ref();
        let settings = match (&location, runs) {
            (None, _) => ChatSettings {
                connection_id: None,
                ..scratch.settings.clone()
            },
            (_, Some(there))
                if !fleet
                    .connections_at(there, None)
                    .iter()
                    .any(|connection| Some(&connection.id) == own) =>
            {
                self.settings_at(&scratch.settings, there, cx)
            }
            _ => scratch.settings.clone(),
        };
        let computer = match &location {
            Some(location) => fleet.computer_of(location),
            None => scratch.computer.clone(),
        };
        if let Some(there) = runs {
            Self::offer_at(there, cx);
        }
        let change = |scratch: &mut Scratch| {
            (scratch.location, scratch.computer) = (location, computer);
            scratch.settings = settings;
        };
        self.change_scratch(id, change, cx);
        if asked {
            cx.emit(WentToNew {
                flow: scratch.flow.is_some(),
                placed: None,
            });
        }
        cx.emit(ScratchesChanged);
        cx.notify();
        true
    }

    /// Has a new chat that was moved to another computer take the agent that is there, once all of its
    /// CLIs were checked, unless its settings were changed meanwhile.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let Some((id, given)) = &self.unsettled else {
            return;
        };
        let mut scratches = self.scratches.iter();
        let scratch = scratches.find(|scratch| scratch.id == *id && scratch.settings == *given);
        let Some(location) = scratch.and_then(|scratch| scratch.location.clone()) else {
            self.unsettled = None;
            return;
        };
        if self.awaits_checks(&location, cx) {
            return;
        }
        let Some((id, given)) = self.unsettled.take() else {
            return;
        };
        let settings = self.settings_at(&given, &location, cx);
        self.change_scratch(&id, |scratch| scratch.settings = settings, cx);
    }

    /// A new chat never starts on a model its account's list leaves out, which Antigravity refuses
    /// before the prompt is sent (`leaveUnlistedModel`): it takes what the CLI chooses, while this
    /// device keeps the model for the accounts that have it. Only a list its CLI gave counts.
    fn leave_unlisted(&mut self, cx: &mut Context<Self>) {
        let Some(scratch) = self.scratch().filter(|_| self.chat(cx).is_none()) else {
            return;
        };
        let settings = &scratch.settings;
        if settings.provider != Provider::Gemini || settings.model.is_empty() {
            return;
        }
        let accounts = self.accounts.read(cx);
        let listed = accounts.listed(settings.provider, settings.connection_id.as_ref());
        let mut listed = listed.into_iter().flatten().map(|model| &model.id);
        let given = listed.clone().any(|id| !id.is_empty());
        if !given || listed.any(|id| *id == settings.model) {
            return;
        }
        let id = scratch.id.clone();
        let change = |scratch: &mut Scratch| {
            scratch.settings.model = SharedString::default();
            scratch.settings.reasoning = SharedString::default();
        };
        self.change_scratch(&id, change, cx);
    }

    /// Whether some account at `location`, on this computer, was not checked yet.
    fn awaits_checks(&self, location: &Location, cx: &App) -> bool {
        let (workspace, accounts) = (self.workspace.read(cx), self.accounts.read(cx));
        let there = workspace.settings().fleet.connections_at(location, None);
        there.iter().any(|connection| {
            let id = Some(&*connection.id);
            workspace.runs_here(id) && accounts.status(&connection.id, cx).is_none()
        })
    }

    /// Lets go of the new chat `id`: it was sent, or discarded.
    pub fn drop_scratch(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.keeps(|scratch| scratch.id != id, cx) {
            cx.emit(ScratchesChanged);
            cx.notify();
        }
    }

    /// Takes back new chats kept from the last start (composer).
    pub fn restore(&mut self, scratches: Vec<Scratch>, cx: &mut Context<Self>) {
        let known: Vec<_> = self.scratches.iter().map(|held| held.id.clone()).collect();
        let new = scratches
            .into_iter()
            .filter(|scratch| !known.contains(&scratch.id));
        self.scratches.extend(new);
        cx.emit(ScratchesChanged);
        cx.notify();
    }

    /// Settings turned balancing on or off: the new chat behind it follows it at once, unless
    /// something was written in it, whose account stays.
    pub fn follow_balance(&mut self, follows: bool, cx: &mut Context<Self>) {
        let written = self.scratch().is_some_and(|scratch| scratch.filled);
        if *self.nav.read(cx).behind() != Place::NewChat || (follows && written) {
            return;
        }
        let open = self.open.clone();
        self.change_scratch(&open, |scratch| scratch.balanced = follows, cx);
    }

    /// Settings changed the account new chats start on: the new chat behind it takes that at once, unless
    /// something was written in it, whose account stays.
    pub fn follow_account(&mut self, cx: &mut Context<Self>) {
        if *self.nav.read(cx).behind() != Place::NewChat {
            return;
        }
        let open = self.scratch().filter(|scratch| !scratch.filled).cloned();
        let Some((open, location)) = open.and_then(|open| Some((open.clone(), open.location?)))
        else {
            return;
        };
        let connection = self.preferred(open.settings.provider, &location, None, cx);
        let change = |scratch: &mut Scratch| {
            scratch.balanced = false;
            scratch.settings.connection_id = connection;
        };
        self.change_scratch(&open.id, change, cx);
    }

    /// Settings changed the size new chats of `provider` compact at from `before` to `now`: those not
    /// sent yet that still had the one before take the new one.
    pub fn follow_size(
        &mut self,
        provider: Provider,
        before: Option<u64>,
        now: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let follows = |scratch: &&Scratch| {
            let settings = &scratch.settings;
            settings.provider == provider && settings.auto_compact_tokens == before
        };
        let following = self.scratches.iter().filter(follows);
        let following: Vec<_> = following.map(|scratch| scratch.id.clone()).collect();
        for id in following {
            let change = |scratch: &mut Scratch| scratch.settings.auto_compact_tokens = now;
            self.change_scratch(&id, change, cx);
        }
    }

    /// Moves the new chat to `location` (`chooseLocation`), and remembers it.
    pub fn choose_location(&mut self, location: Location, cx: &mut Context<Self>) {
        if self.chat(cx).is_some() {
            return;
        }
        let fleet = self.workspace.read(cx).settings().fleet.clone();
        let location = fleet.inside_distribution(location);
        let key = location.key();
        if self.location(cx).is_some_and(|now| now.key() == key) {
            return;
        }
        Self::offer_at(&location, cx);
        let computer = fleet.computer_of(&location);
        let mut settings = self.settings(cx);
        let open = self.open.clone();
        self.unsettled = None;
        if self.computer(cx) != computer {
            settings = self.settings_at(&settings, &location, cx);
            let waits = self.awaits_checks(&location, cx);
            self.unsettled = waits.then(|| (open.clone(), settings.clone()));
        }
        let remembered = serde_json::to_value(&location).unwrap_or_default();
        let preferences = &self.workspace.read(cx).settings().preferences;
        let last_branch = preferences.last_branch(&location);
        let change = |scratch: &mut Scratch| {
            scratch.location = Some(location);
            scratch.computer = computer;
            scratch.settings = settings;
            (scratch.branch, scratch.worktree) = (None, None);
            scratch.last_branch = last_branch;
        };
        self.change_scratch(&open, change, cx);
        self.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| {
                    let recent = list_of(object_of(raw, "preferences"), "recentLocations");
                    recent.retain(|known| {
                        let known = serde_json::from_value::<Location>(known.clone());
                        known.is_ok_and(|known| known.key() != key)
                    });
                    recent.insert(0, remembered);
                    recent.truncate(RECENT);
                },
                cx,
            );
        });
    }

    /// Moves the new chat to the computer `id`, as the pickers name one (`chooseComputer`).
    pub fn choose_computer(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if self.chat(cx).is_some() || self.computer(cx) == *id {
            return;
        }
        let fleet = &self.workspace.read(cx).settings().fleet;
        if let Some(location) = fleet.standalone_at(id) {
            return self.choose_location(location, cx);
        }
        let open = self.open.clone();
        let change = |scratch: &mut Scratch| {
            scratch.computer = id.clone();
            scratch.location = None;
            scratch.settings.connection_id = None;
            (scratch.branch, scratch.worktree) = (None, None);
            scratch.last_branch = None;
        };
        self.change_scratch(&open, change, cx);
    }

    /// Chooses the agent `provider` with the account `connection` (`selectAgent`).
    pub fn choose_agent(
        &mut self,
        provider: Provider,
        connection: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let now = self.settings(cx);
        if self.chat(cx).is_some() {
            let settings = ChatSettings {
                connection_id: connection,
                ..now
            };
            return self.change(settings, Some(Picked::Agent), cx);
        }
        let index = self.workspace.read(cx).settings();
        let kept = if provider == now.provider {
            now.clone()
        } else {
            let kept = settings_for(&index.preferences, provider, &index.auto_compact_defaults);
            let agent = workflows::agent(Some(provider), cx);
            match self.is_of_workflow(cx) {
                true => ChatSettings {
                    model: Some(agent.model)
                        .filter(|model| !model.is_empty())
                        .unwrap_or(kept.model),
                    reasoning: agent.reasoning,
                    ..kept
                },
                false => kept,
            }
        };
        let preferred = || {
            let location = self.location(cx)?;
            self.preferred(provider, &location, None, cx)
        };
        let settings = ChatSettings {
            connection_id: connection.or_else(preferred),
            instructions: now.instructions.clone(),
            output_schema: now
                .output_schema
                .clone()
                .filter(|_| provider != Provider::Gemini),
            ..kept
        };
        self.change(settings, Some(Picked::Agent), cx);
    }

    /// Chooses the model `id` (`chooseModel`), with the reasoning last chosen for it.
    pub fn choose_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let now = self.settings(cx);
        let models = self.accounts.update(cx, |accounts, cx| {
            accounts.models(now.provider, now.connection_id.as_ref(), cx)
        });
        let chosen = models.iter().find(|model| model.id == id);
        let levels = &self.workspace.read(cx).settings().preferences;
        let levels = levels.reasoning_by_provider.get(now.provider.id());
        let remembered = levels.and_then(|levels| levels.get(id)).cloned();
        let usual = chosen.map(|model| model.default_reasoning.clone());
        // A workflow's chat keeps its reasoning where the model has it, else the model's highest.
        let of_workflow = self.is_of_workflow(cx).then(|| {
            let levels = chosen
                .map(|model| &*model.reasoning_levels)
                .unwrap_or_default();
            match levels.contains(&now.reasoning) {
                true => now.reasoning.clone(),
                false => workflows::highest(levels),
            }
        });
        // Codex refuses a model its Persistent mode, unlike a Fast tier it does not offer.
        let leaves = now.persists() && !chosen.is_some_and(|model| model.persistent);
        let settings = ChatSettings {
            model: id.to_owned().into(),
            reasoning: of_workflow.or(remembered).or(usual).unwrap_or_default(),
            persistent: if leaves { Some(false) } else { now.persistent },
            ..now
        };
        self.change(settings, Some(Picked::Model), cx);
    }

    /// Chooses the level `value`, or Persistent (`chooseReasoning`), which is never remembered.
    pub fn choose_reasoning(&mut self, value: &str, cx: &mut Context<Self>) {
        let now = self.settings(cx);
        if value == PERSISTENT {
            let settings = ChatSettings {
                persistent: Some(true),
                ..now
            };
            return self.change(settings, None, cx);
        }
        let persistent = if now.persists() {
            Some(false)
        } else {
            now.persistent
        };
        let settings = ChatSettings {
            reasoning: value.to_owned().into(),
            persistent,
            ..now
        };
        self.change(settings, Some(Picked::Reasoning), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    fn stage(cx: &mut TestAppContext) -> Model {
        let status = json!({ "installed": true, "auth": "ready" });
        let here = json!({ "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" });
        let atlas = json!({ "computerId": "pc", "environmentId": "win", "path": "C:\\atlas" });
        let workspace = json!({
            "installation": here,
            "fleet": {
                "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "vps", "name": "VPS" }],
                "environments": [
                    { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                    { "id": "lin", "computerId": "vps", "name": "Linux", "platform": "linux" },
                ],
                "accounts": [
                    { "id": "a1", "name": "Personal", "provider": "claude", "purpose": "personal" },
                    { "id": "a2", "name": "Work", "provider": "claude", "purpose": "work" },
                    { "id": "a3", "name": "Codex", "provider": "codex", "purpose": "work" },
                ],
                "connections": [
                    { "id": "c1", "environmentId": "win", "accountId": "a1", "profile": "existing" },
                    { "id": "c2", "environmentId": "win", "accountId": "a2", "profile": "isolated" },
                    { "id": "c3", "environmentId": "lin", "accountId": "a3", "profile": "existing" },
                ],
            },
            "preferences": {
                "lastProvider": "claude",
                "modelByProvider": { "claude": "opus" },
                "reasoningByProvider": { "claude": { "opus": "high" } },
                "connectionByProvider": { "claude": "c2" },
                "recentLocations": [atlas],
            },
            "conversations": [{
                "id": "chat", "title": "A chat", "messages": [], "location": atlas,
                "settings": { "provider": "claude", "model": "opus", "reasoning": "high",
                    "instructions": "", "connectionId": "c1" },
            }],
            "accounts": {
                "statuses": { "c1": status, "c2": status },
                "presence": [{ "environmentId": "lin", "online": true, "connections": [
                    { "connectionId": "c3", "installed": true, "auth": "ready" },
                ] }],
            },
        });
        cx.update(|cx| {
            Model::stage(workspace, 0, cx);
            cx.model().clone()
        })
    }

    #[gpui_kit::test]
    fn a_new_chat_starts_with_what_was_picked_last(cx: &mut TestAppContext) {
        let model = stage(cx);
        let next = model.next.clone();
        next.update(cx, |next, cx| {
            next.start(Start::default(), cx);
            let settings = next.settings(cx);
            assert_eq!(settings.connection_id.as_deref(), Some("c2"));
            assert_eq!((&*settings.model, &*settings.reasoning), ("opus", "high"));
            assert_eq!(next.location(cx).unwrap().path, "C:\\atlas");
            next.choose_model("sonnet", cx);
            next.choose_reasoning("low", cx);
            next.choose_agent(Provider::Claude, Some("c1".into()), cx);
        });
        let preferences = model
            .workspace
            .read_with(cx, |workspace, _| workspace.settings().preferences.clone());
        assert_eq!(preferences.model_by_provider["claude"], "sonnet");
        assert_eq!(preferences.reasoning_by_provider["claude"]["sonnet"], "low");
        assert_eq!(preferences.reasoning_by_provider["claude"]["opus"], "high");
        assert_eq!(preferences.connection_by_provider["claude"], "c1");
        // Another computer has other agents.
        next.update(cx, |next, cx| {
            next.choose_computer(&"vps".into(), cx);
            let settings = next.settings(cx);
            assert_eq!(settings.provider, Provider::Codex);
            assert_eq!(settings.connection_id.as_deref(), Some("c3"));
            assert_eq!(next.location(cx).unwrap().path, "");
            // One left with something in it stays, and another starts beside it.
            let first = next.scratch().unwrap().id.clone();
            next.change_scratch(&first, |scratch| scratch.filled = true, cx);
            next.start(Start::default(), cx);
            next.start(Start::default(), cx);
            assert_eq!(next.scratches().len(), 2);
            next.open(&first, How::Here, cx);
            assert_eq!(next.scratches().len(), 1);
            assert_eq!(next.settings(cx).provider, Provider::Codex);
        });
        // Where a chat was to start offers every agent from then on.
        model.workspace.read_with(cx, |workspace, _| {
            let fleet = &workspace.settings().fleet;
            let names = |place: &str| -> Vec<_> {
                let there = fleet.connections.iter();
                let there = there.filter(|own| own.environment_id == place);
                there
                    .map(|own| fleet.account(&own.account_id).unwrap().name.clone())
                    .collect()
            };
            assert_eq!(
                names("lin"),
                ["Codex", "Claude CLI login", "Gemini CLI login"]
            );
            let here = ["Personal", "Work", "Codex CLI login", "Gemini CLI login"];
            assert_eq!(names("win"), here);
        });
    }

    #[gpui_kit::test]
    fn a_new_chat_begins_with_the_branch_last_chosen_in_its_folder(cx: &mut TestAppContext) {
        let model = stage(cx);
        let folder = |path: &str| Location {
            computer_id: "pc".into(),
            environment_id: "win".into(),
            path: path.to_owned().into(),
            ..Location::default()
        };
        let (atlas, borealis) = (folder("C:\\atlas"), folder("C:\\borealis"));
        let last = json!({ "branch": "2.0", "on": "main" });
        model.workspace.update(cx, |workspace, cx| {
            let keep = |raw: &mut Map<String, Value>| {
                let folders = object_of(object_of(raw, "preferences"), "branchByFolder");
                folders.insert(atlas.key(), last.clone());
            };
            workspace.change_settings(keep, cx);
        });
        let last: Option<LastBranch> = serde_json::from_value(last).unwrap();
        model.next.update(cx, |next, cx| {
            let begun = |next: &Next| next.scratch().unwrap().clone();
            next.start(Start::default(), cx);
            assert_eq!(begun(next).location.unwrap(), atlas);
            assert_eq!(begun(next).last_branch, last);
            // It is no choice of the chat's own, and each folder has its own.
            assert_eq!(begun(next).branch, None);
            next.choose_location(borealis, cx);
            assert_eq!(begun(next).last_branch, None);
            next.choose_location(atlas.clone(), cx);
            assert_eq!(begun(next).last_branch, last);
            next.choose_computer(&"vps".into(), cx);
            assert_eq!(begun(next).last_branch, None);
        });
    }

    /// Antigravity refuses a model its account does not list before the prompt is sent.
    #[gpui_kit::test]
    fn a_new_chat_leaves_a_model_its_account_does_not_list(cx: &mut TestAppContext) {
        let status = json!({ "installed": true, "auth": "ready" });
        let workspace = json!({
            "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
                "platform": "windows" },
            "fleet": {
                "computers": [{ "id": "pc", "name": "Desktop" }],
                "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                    "platform": "windows" }],
                "accounts": [{ "id": "g", "name": "Google", "provider": "gemini",
                    "purpose": "personal" }],
                "connections": [{ "id": "g1", "environmentId": "win", "accountId": "g",
                    "profile": "existing" }],
            },
            "preferences": {
                "lastProvider": "gemini", "modelByProvider": { "gemini": "flash-3.8" },
                "connectionByProvider": { "gemini": "g1" },
            },
            "accounts": { "statuses": { "g1": status } },
        });
        let model = cx.update(|cx| {
            Model::stage(workspace, 0, cx);
            cx.model().clone()
        });
        let lists = |ids: &[&str], cx: &mut TestAppContext| {
            let listed: Vec<Value> = ids
                .iter()
                .map(|id| json!({ "id": id, "name": id }))
                .collect();
            let models = json!({ "statuses": { "g1": status }, "models": { "g1": listed } });
            model
                .accounts
                .update(cx, |accounts, cx| accounts.stage(&models, cx));
            cx.run_until_parked();
        };
        let chosen = |cx: &mut TestAppContext| {
            let settings = model.next.read_with(cx, |next, cx| next.settings(cx));
            (settings.model.to_string(), settings.reasoning.to_string())
        };
        model
            .next
            .update(cx, |next, cx| next.start(Start::default(), cx));
        // A list that holds nothing but the CLI's own choice was not read yet.
        lists(&[""], cx);
        assert_eq!(chosen(cx), ("flash-3.8".into(), "medium".into()));
        lists(&["", "pro-4"], cx);
        assert_eq!(chosen(cx), (String::new(), String::new()));
        // This device keeps it for the accounts that have it.
        model.workspace.read_with(cx, |workspace, _| {
            let preferences = &workspace.settings().preferences;
            assert_eq!(preferences.model_by_provider["gemini"], "flash-3.8");
        });
        model
            .next
            .update(cx, |next, cx| next.start(Start::default(), cx));
        cx.run_until_parked();
        assert_eq!(chosen(cx).0, "");
    }

    #[gpui_kit::test]
    fn a_chat_keeps_its_agent_and_may_change_its_account(cx: &mut TestAppContext) {
        let model = stage(cx);
        model
            .nav
            .update(cx, |nav, cx| nav.go(Place::Chat("chat".into()), cx));
        model.next.update(cx, |next, cx| {
            assert_eq!(next.switchable(cx), ["c1", "c2"]);
            next.choose_agent(Provider::Claude, Some("c2".into()), cx);
            assert_eq!(next.settings(cx).connection_id.as_deref(), Some("c2"));
            let codex = ChatSettings {
                provider: Provider::Codex,
                ..next.settings(cx)
            };
            next.change(codex, None, cx);
            assert_eq!(next.settings(cx).provider, Provider::Claude);
            let plan = ChatSettings {
                plan_mode: Some(true),
                ..next.settings(cx)
            };
            next.change(plan, None, cx);
        });
        let row = model
            .workspace
            .read_with(cx, |workspace, _| workspace.row("chat").unwrap().clone());
        assert!(row.settings.plans());
    }
}
