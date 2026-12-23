//! What the toolbar's pickers offer (`agentOptions`, `computers` and `savedLocations` in 1.x's page):
//! the user's computers and how each stands, the folders chats worked in there, and the agents
//! with their accounts. A chat keeps its computer, folder and agent; its account may change.
use crate::{
    client::Host,
    look::HasLook,
    model::{
        ChatSettings, HasModel, Location, Provider, folder_name, places,
        settings::{Environment, Fleet},
    },
    ui::{Choice, account_color, icon, provider_color, provider_glyph},
};
use gpui_kit::{App, Hsla, SharedString};
use std::rc::Rc;

/// The id of the choices that are no folder.
pub const STANDALONE: &str = "standalone";
pub const BROWSE: &str = "browse";
const STANDALONE_HINT: &str = "Standalone chat without a project folder";

/// An agent as the picker offers it: one of its accounts where the computer has several.
#[derive(Clone, Debug)]
pub struct Agent {
    pub id: SharedString,
    pub provider: Provider,
    pub connection: Option<SharedString>,
    pub name: SharedString,
    /// The color that marks its account, where the picker names it.
    pub color: Option<Hsla>,
    /// Its account has to be signed in to first.
    pub signs_in: bool,
    detail: Option<&'static str>,
}

/// What the toolbar shows of the chat, or the new one, that the window shows.
pub struct Offers {
    pub chat: Option<SharedString>,
    pub settings: ChatSettings,
    pub computer: SharedString,
    /// The project folder it belongs to: for a chat in a worktree the one it was started in.
    pub folder: Option<Location>,
}

/// All the toolbar offers, worked out once for as long as nothing it is made of changes: the folders
/// alone are looked for in every chat.
pub struct Offered {
    pub offers: Offers,
    pub computers: Rc<Vec<Choice>>,
    pub offline: bool,
    /// The folders chats worked in on this computer, and as the picker lists them.
    pub known: Rc<Vec<Location>>,
    pub folders: Rc<Vec<Choice>>,
    /// The agents with their accounts, and as the picker lists them.
    pub agents: Rc<Vec<Agent>>,
    pub choices: Rc<Vec<Choice>>,
    /// The agent chosen, by its place among them.
    chosen: Option<usize>,
}

impl Offered {
    pub fn now(cx: &App) -> Self {
        let offers = Offers::now(cx);
        let known = offers.known_folders(cx);
        let agents = offers.agents(cx);
        let settings = &offers.settings;
        let chosen = agents.iter().position(|agent| {
            agent.provider == settings.provider && agent.connection == settings.connection_id
        });
        Self {
            computers: Rc::new(offers.computers(cx)),
            offline: offers.computer_is_offline(cx),
            folders: Rc::new(offers.folders(&known, cx)),
            known: Rc::new(known),
            choices: Rc::new(choices(&agents)),
            agents: Rc::new(agents),
            chosen,
            offers,
        }
    }

    /// The agent chosen.
    pub fn chosen(&self) -> Option<&Agent> {
        self.agents.get(self.chosen?)
    }
}

impl Offers {
    fn now(cx: &App) -> Self {
        let model = cx.model();
        let next = model.next.read(cx);
        let chat = next.chat(cx);
        let row = chat
            .as_ref()
            .and_then(|id| model.workspace.read(cx).row(id));
        Self {
            settings: next.settings(cx),
            computer: next.computer(cx),
            folder: match row {
                Some(row) => row.project(),
                None => next.location(cx),
            },
            chat,
        }
    }

    fn fleet<'a>(&self, cx: &'a App) -> &'a Fleet {
        &cx.model().workspace.read(cx).settings().fleet
    }

    /// Whether a computer answers now: one of its environments does.
    fn is_online(&self, environments: &[Environment], cx: &App) -> bool {
        let accounts = cx.model().accounts.read(cx);
        let mut places = environments.iter();
        places.any(|place| accounts.is_online(&place.id, cx))
    }

    fn computer_is_offline(&self, cx: &App) -> bool {
        let views = self.fleet(cx).computer_views();
        let mut views = views.iter();
        let own = views.find(|view| view.id == self.computer);
        own.is_some_and(|own| !self.is_online(&own.environments, cx))
    }

    pub fn has_computer(&self, cx: &App) -> bool {
        let views = self.fleet(cx).computer_views();
        views.iter().any(|view| view.id == self.computer)
    }

    fn computers(&self, cx: &App) -> Vec<Choice> {
        let views = self.fleet(cx).computer_views();
        let known = views.iter().any(|view| view.id == self.computer);
        let mut choices: Vec<Choice> = views
            .iter()
            .map(|view| {
                let choice = Choice::new(view.id.clone(), view.name.clone());
                let on = view.wsl.then(|| format!("On {}", view.host_name));
                match (self.is_online(&view.environments, cx), on) {
                    (true, None) => choice,
                    (true, Some(on)) => choice.detail(on),
                    (false, None) => choice.detail("Offline"),
                    (false, Some(on)) => choice.detail(format!("Offline · {on}")),
                }
            })
            .collect();
        if !self.computer.is_empty() && !known {
            choices.push(Choice::new(self.computer.clone(), "Unavailable computer"));
        }
        choices
    }

    /// The id of the folder chosen.
    pub fn folder_id(&self) -> SharedString {
        match &self.folder {
            Some(folder) if folder.has_folder() => folder.key().into(),
            Some(_) => STANDALONE.into(),
            None => BROWSE.into(),
        }
    }

    /// What the folder's button says at rest: all of its path.
    pub fn folder_hint(&self) -> Option<SharedString> {
        let folder = self.folder.as_ref()?;
        Some(match folder.has_folder() {
            true => folder.path.clone(),
            false => STANDALONE_HINT.into(),
        })
    }

    /// The folders chats worked in on this computer.
    fn known_folders(&self, cx: &App) -> Vec<Location> {
        let workspace = cx.model().workspace.read(cx);
        let settings = workspace.settings();
        places::known(
            &settings.fleet,
            &settings.preferences,
            workspace.rows(),
            &self.computer,
        )
    }

    /// The icon of a folder, as the sidebar has it.
    fn folder_icon(&self, folder: &Location, cx: &App) -> SharedString {
        let settings = cx.model().workspace.read(cx).settings();
        let mut icons = settings.folder_icons.iter();
        let own = icons
            .find(|icon| icon.environment_id == folder.environment_id && icon.path == folder.path);
        let own = own.map(|own| own.icon.clone());
        own.filter(|name| crate::assets::has_icon(name))
            .unwrap_or("folder".into())
    }

    /// The icon on the folder's button.
    pub fn own_folder_icon(&self, cx: &App) -> SharedString {
        match &self.folder {
            Some(folder) if !folder.has_folder() => "message-circle".into(),
            Some(folder) => self.folder_icon(folder, cx),
            None => "folder".into(),
        }
    }

    fn folders(&self, known: &[Location], cx: &App) -> Vec<Choice> {
        let fleet = self.fleet(cx);
        let mut choices = Vec::new();
        if fleet.standalone_at(&self.computer).is_some() {
            choices.push(
                Choice::new(STANDALONE, "Standalone")
                    .icon(icon("message-circle", 16.))
                    .hint(STANDALONE_HINT),
            );
        }
        let folder = |folder: &Location| {
            Choice::new(folder.key(), folder_name(&folder.path).to_owned())
                .icon(icon(self.folder_icon(folder, cx), 16.))
                .hint(folder.path.clone())
        };
        for known in known.iter().filter(|known| known.has_folder()) {
            let place = fleet.environment(&known.environment_id);
            let place = place.map_or("Environment".into(), |place| place.name.clone());
            choices.push(folder(known).detail(place));
        }
        if let Some(own) = self.folder.as_ref().filter(|own| own.has_folder())
            && !choices.iter().any(|choice| choice.id == own.key())
        {
            choices.push(folder(own));
        }
        choices.push(Choice::new(BROWSE, "Browse folders…").icon(icon("folder-search", 16.)));
        choices
    }

    /// The accounts of `provider` that can be chosen here, each by its connection: those whose CLI is
    /// there, and the chat's own whatever became of it. On this computer one can be chosen while its
    /// check still runs.
    fn accounts_of(&self, provider: Provider, cx: &App) -> Vec<SharedString> {
        let model = cx.model();
        let (accounts, workspace) = (model.accounts.read(cx), model.workspace.read(cx));
        let fleet = self.fleet(cx);
        let next = model.next.read(cx);
        let offered = match next.location(cx) {
            Some(location) => {
                let offered = fleet.connections_at(&location, Some(provider));
                offered.into_iter().cloned().collect::<Vec<_>>()
            }
            None => {
                let views = fleet.computer_views();
                let mut views = views.into_iter();
                let places = views.find(|view| view.id == self.computer);
                let places = places.map(|view| view.environments).unwrap_or_default();
                let mut offered = fleet.connections.clone();
                offered.retain(|connection| {
                    let account = fleet.account(&connection.account_id);
                    account.is_some_and(|account| account.provider == provider)
                        && places
                            .iter()
                            .any(|place| place.id == connection.environment_id)
                });
                offered
            }
        };
        let can_choose = |id: &SharedString| match accounts.status(id, cx) {
            Some(status) => status.installed,
            None => workspace.host_of(Some(id)) == Host::Here,
        };
        let own = self.settings.connection_id.as_ref();
        let ids = offered.into_iter().map(|connection| connection.id);
        ids.filter(|id| can_choose(id) || (self.chat.is_some() && own == Some(id)))
            .collect()
    }

    /// The agents of this computer: each alone, or with each of its accounts where it has several.
    fn agents(&self, cx: &App) -> Vec<Agent> {
        let accounts = cx.model().accounts.read(cx);
        let settings = cx.model().workspace.read(cx).settings();
        let look = cx.look();
        let mut agents = Vec::new();
        for provider in Provider::ALL {
            // A chat keeps its agent.
            let own = provider == self.settings.provider;
            if self.chat.is_some() && !own {
                continue;
            }
            let offered = self.accounts_of(provider, cx);
            if offered.is_empty() && !(self.chat.is_some() && own) {
                continue;
            }
            let several = offered.len() > 1;
            let status = |id: &SharedString| accounts.status(id, cx);
            if several {
                for id in offered {
                    let signs_in = status(&id).is_some_and(|status| status.needs_sign_in());
                    let detail = match status(&id) {
                        Some(status) if status.installed => None,
                        Some(_) => Some("Unavailable connection"),
                        None => Some("Checking availability…"),
                    };
                    let account = settings.fleet.account_of(&id);
                    let mut colors = settings.account_colors.iter();
                    let color = account
                        .and_then(|account| colors.find(|color| color.account_id == account.id));
                    let color = color.map(|color| color.color.as_ref());
                    agents.push(Agent {
                        id: format!("connection:{id}").into(),
                        provider,
                        name: format!(
                            "{} · {}",
                            provider.name(),
                            account.map_or("Account", |account| &account.name)
                        )
                        .into(),
                        color: Some(account_color(color, &look)),
                        signs_in,
                        detail: if signs_in {
                            Some("Sign-in needed")
                        } else {
                            detail
                        },
                        connection: Some(id),
                    });
                }
                continue;
            }
            let only = offered.into_iter().next();
            let known = only.as_ref().map(status);
            let signs_in = known.flatten().is_some_and(|status| status.needs_sign_in());
            let unavailable = only.is_none() || known.flatten().is_some_and(|it| !it.installed);
            let has_place = cx.model().next.read(cx).location(cx).is_some();
            agents.push(Agent {
                id: provider.id().into(),
                provider,
                name: provider.name().into(),
                color: None,
                signs_in,
                detail: match () {
                    () if has_place && unavailable => Some("Unavailable on this computer"),
                    () if known == Some(None) => Some("Checking availability…"),
                    () if signs_in => Some("Sign-in needed"),
                    () => None,
                },
                connection: only,
            });
        }
        agents
    }
}

/// `agents` as the picker lists them.
fn choices(agents: &[Agent]) -> Vec<Choice> {
    let choice = |agent: &Agent| {
        let choice = Choice::new(agent.id.clone(), agent.name.clone());
        let glyph = provider_glyph(agent.provider);
        let mut choice = match agent.color {
            Some(color) => choice.account(glyph, color),
            None => choice.mark(glyph, provider_color(agent.provider)),
        };
        if let Some(detail) = agent.detail {
            choice = choice.detail(detail);
        }
        if agent.signs_in {
            choice = choice
                .attention()
                .hint("Choosing this account opens Connections to sign in to it");
        }
        choice
    };
    agents.iter().map(choice).collect()
}
