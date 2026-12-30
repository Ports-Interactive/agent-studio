//! What draws the things that were opened beside each chat, for the app's life: a chat shown again has
//! them as its reader left them. Which of them stands in the side panel is the frame's to say
//! (`frame::Panel`); what the replies open there by themselves is in reports.rs.
use super::{
    Beside,
    artifact::ArtifactViewer,
    file::{self, FileViewer},
    found::Found,
    opens::{ReplyOpens, newest_page},
    page::PageViewer,
    subagent::Conversation,
};
use crate::{
    frame::{At, Fit},
    model::{Came, Chat, HasModel, PublishedArtifact, Reading, Told, Workspace},
    web::{self, WebPage},
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Window};
use std::collections::{HashMap, HashSet};

/// What draws something of a chat.
#[derive(Clone)]
pub enum Viewer {
    /// A page a reply showed or wrote, or a visual.
    Artifact(Entity<ArtifactViewer>),
    /// One on claude.ai.
    Page(Entity<PageViewer>),
    File(Entity<FileViewer>),
    Agent(Entity<Conversation>),
}

impl Viewer {
    pub fn title(&self, cx: &App) -> SharedString {
        match self {
            Self::Artifact(own) => own.read(cx).title().clone(),
            Self::Page(own) => own.read(cx).page.title.clone(),
            Self::File(own) => own.read(cx).title.clone(),
            Self::Agent(own) => own.read(cx).name(cx),
        }
    }

    /// The page it shows, where it is one.
    pub fn page(&self, cx: &App) -> Option<Entity<WebPage>> {
        match self {
            Self::Artifact(own) => Some(own.read(cx).page.clone()),
            Self::Page(own) => Some(own.read(cx).web.clone()),
            Self::File(_) | Self::Agent(_) => None,
        }
    }
}

pub struct SidePanels {
    /// By the chat, and by what the panel knows each by.
    viewers: HashMap<SharedString, HashMap<SharedString, Viewer>>,
    pub(super) opens: ReplyOpens,
    /// The revisions the message of a reply held before the window followed it, by the message.
    pub(super) held: HashMap<SharedString, HashMap<SharedString, u64>>,
    /// The chat the window shows.
    pub(super) on_screen: Option<SharedString>,
    /// The window is too narrow for a panel beside the chat, as it was last drawn.
    pub slim: bool,
    /// Whether the window shows claude.ai's pages itself.
    pub shows_sites: bool,
    /// The claude.ai artifacts a reply opened in the browser.
    pub(super) in_browser: HashSet<SharedString>,
}

struct Kept(Entity<SidePanels>);

impl Global for Kept {}

/// The chat `id` as the window holds it whole.
pub fn whole(id: &SharedString, cx: &mut App) -> Option<Entity<Chat>> {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| workspace.hold(id, cx))
}

/// Whether the side panel of the chat `chat` shows something a reply made. Where all chats have the one
/// panel, what is another's leaves this one its tab. One that is still read may have it.
pub fn shows_made(chat: &str, cx: &App) -> bool {
    let model = cx.model();
    let at = model.frame.read(cx).panel(chat, cx).at;
    let Some((at, what)) = at.filter(At::is_made).and_then(|at| {
        let what = Beside::of(&at)?;
        Some((at, what))
    }) else {
        return false;
    };
    let is_known = |sides: Entity<SidePanels>| sides.read(cx).known(chat, &at).is_some();
    SidePanels::get(cx).is_some_and(is_known)
        || model.workspace.read(cx).held(chat).is_none_or(|held| {
            let held = held.read(cx);
            held.reading == Reading::Reading || held.message(what.message()).is_some()
        })
}

impl SidePanels {
    /// The app's own, made as something first needs it.
    pub fn of(cx: &mut App) -> Entity<Self> {
        match Self::get(cx) {
            Some(own) => own,
            None => Self::begin(cx),
        }
    }

    pub fn get(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Kept>().map(|kept| kept.0.clone())
    }

    /// Begins with nothing open, over the model the app has now.
    pub fn begin(cx: &mut App) -> Entity<Self> {
        let model = cx.model().clone();
        let own = cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(&model.replies, Self::hear).detach();
            cx.subscribe(&model.workspace, Self::follow_changes)
                .detach();
            cx.observe(&model.nav, |own, nav, cx| {
                let chat = nav.read(cx).chat().cloned();
                if own.on_screen != chat {
                    own.on_screen = chat.clone();
                    if let Some(chat) = chat {
                        own.follow(&chat, cx);
                    }
                    cx.notify();
                }
            })
            .detach();
            cx.subscribe(&model.nav, |own, _, _: &Came, cx| own.keep_one_page(cx))
                .detach();
            Self {
                viewers: HashMap::new(),
                opens: ReplyOpens::default(),
                held: HashMap::new(),
                on_screen: model.nav.read(cx).chat().cloned(),
                slim: false,
                shows_sites: web::shows_sites(),
                in_browser: HashSet::new(),
            }
        });
        cx.set_global(Kept(own.clone()));
        own
    }

    /// What draws `at` of the chat `chat`: the same one for as long as the chat is there, also once a
    /// rewind took its message back. None for what the chat never held.
    pub fn viewer(
        &mut self,
        chat: &SharedString,
        at: &At,
        cx: &mut Context<Self>,
    ) -> Option<Viewer> {
        let what = Beside::of(at)?;
        if let Some(known) = self.viewers.get(chat).and_then(|own| own.get(&at.id)) {
            let known = known.clone();
            if let Viewer::Agent(own) = &known {
                let held = whole(chat, cx)?;
                return own.read(cx).is_held(held.read(cx)).then_some(known);
            }
            return Some(known);
        }
        let held = whole(chat, cx)?;
        let message = held.read(cx).message(what.message())?.clone();
        let viewer = match what {
            Beside::Subagent { message: of, agent } => {
                let own = Conversation::new(chat, of, agent, cx);
                if !own.read(cx).is_held(held.read(cx)) {
                    return None;
                }
                Viewer::Agent(own)
            }
            Beside::Artifact { id, .. } => {
                let found = Found::of(&message, &id)?;
                Viewer::Artifact(ArtifactViewer::new(chat, &held, found, cx))
            }
            Beside::Visual { id, .. } => {
                let found = Found::visual(&message, &id)?;
                Viewer::Artifact(ArtifactViewer::new(chat, &held, found, cx))
            }
            Beside::Page { message: of, id } => {
                let account = self.account(chat, &of, cx)?;
                Viewer::Page(PageViewer::new(&held, &id, account, cx)?)
            }
            Beside::File {
                message: of,
                group,
                place,
            } => {
                let shown = file::Shown {
                    message: of,
                    group,
                    place,
                };
                Viewer::File(FileViewer::new(chat, shown, &message, cx)?)
            }
        };
        let own = self.viewers.entry(chat.clone()).or_default();
        own.insert(at.id.clone(), viewer.clone());
        if matches!(viewer, Viewer::Page(_)) {
            // Not while the window is drawn, as which it is made.
            let sides = cx.entity();
            cx.defer(move |cx| sides.update(cx, |sides, cx| sides.keep_one_page(cx)));
        }
        Some(viewer)
    }

    /// What draws `at` of the chat, where that was made.
    pub fn known(&self, chat: &str, at: &At) -> Option<&Viewer> {
        self.viewers.get(chat)?.get(&at.id)
    }

    /// All that was opened in the chat.
    pub(super) fn all_of(&self, chat: &str) -> impl Iterator<Item = &Viewer> {
        self.viewers.get(chat).into_iter().flat_map(HashMap::values)
    }

    fn follow_changes(&mut self, _: Entity<Workspace>, told: &Told, cx: &mut Context<Self>) {
        match told {
            Told::Taken(ids) => {
                for id in ids {
                    self.catch_up(id, cx);
                    self.follow(id, cx);
                }
            }
            Told::Read(id) => {
                self.catch_up(id, cx);
                self.follow(id, cx);
            }
            Told::Removed(ids) => {
                let frame = cx.model().frame.clone();
                for id in ids {
                    self.viewers.remove(id);
                    self.opens.forget(id);
                    frame.update(cx, |frame, _| frame.forget(id));
                }
                cx.notify();
            }
            Told::Opened | Told::Settings => {}
        }
    }

    /// Has the pages of a chat that were opened go on to their latest, by whichever reply and device
    /// that came. Each stays as it is through a rewind, whether the chat still has it or not.
    pub(super) fn follow(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let Some(held) = cx.model().workspace.read(cx).held(chat) else {
            return;
        };
        let known = self.viewers.get(chat).into_iter().flat_map(HashMap::values);
        for shown in known {
            match shown {
                Viewer::File(_) | Viewer::Agent(_) => {}
                Viewer::Artifact(viewer) => {
                    viewer.update(cx, |viewer, cx| viewer.follow(&held, cx));
                }
                Viewer::Page(viewer) => {
                    viewer.update(cx, |viewer, cx| viewer.follow(&held, cx));
                }
            }
        }
    }

    /// Has the other chats that have the claude.ai artifact `id` open load it again, which a reply of
    /// `chat` published (reported on 2026-12-27: "if I have the artifact opened and then the agent updates
    /// it, it keeps showing the older version"). An artifact is private to the account that published it, so
    /// an agent on another account has a chat it starts there publish it, and several chats can work on one
    /// page. claude.ai's own page follows for a reader who has not used it, and otherwise holds the version
    /// it has for up to 20 minutes.
    pub(super) fn renew_elsewhere(&self, chat: &SharedString, id: &str, cx: &mut Context<Self>) {
        let others = self.viewers.iter().filter(|(of, _)| *of != chat);
        for shown in others.flat_map(|(_, own)| own.values()) {
            if let Viewer::Page(viewer) = shown
                && viewer.read(cx).page.id == id
            {
                viewer.update(cx, |viewer, cx| viewer.outdated(cx));
            }
        }
    }

    /// Of each account's claude.ai pages one stays loaded: the one the window shows. The others show
    /// their last picture until they load again.
    pub(super) fn keep_one_page(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.on_screen.clone() else {
            return;
        };
        let Some(at) = cx.model().frame.read(cx).panel(&chat, cx).at else {
            return;
        };
        let Some(Viewer::Page(shown)) = self.known(&chat, &at).cloned() else {
            return;
        };
        let all = self.viewers.values().flat_map(HashMap::values);
        let others: Vec<_> = all
            .filter_map(|own| match own {
                Viewer::Page(own) => Some(own),
                _ => None,
            })
            .filter(|other| **other != shown && other.read(cx).account == shown.read(cx).account)
            .map(|other| other.read(cx).web.clone())
            .filter(|web| web.read(cx).is_live())
            .collect();
        for web in others {
            web.update(cx, |web, cx| web.close(cx));
        }
    }

    /// The account whose claude.ai session shows what the reply `message` published, where the
    /// window shows such pages.
    pub fn account(
        &self,
        chat: &SharedString,
        message: &str,
        cx: &mut App,
    ) -> Option<SharedString> {
        if !self.shows_sites {
            return None;
        }
        let held = whole(chat, cx)?;
        let held = held.read(cx);
        let own = held.message(message)?.settings.as_deref();
        let connection = own.unwrap_or(&held.settings).connection_id.clone()?;
        let settings = cx.model().workspace.read(cx).settings();
        let connection = settings.fleet.connection(&connection)?;
        Some(connection.account_id.clone())
    }

    /// Notes whether the window has room for a panel beside its chat.
    pub fn lay_out(&mut self, window: &Window) {
        self.slim = Fit::of(window).slim();
    }
}

/// The page `id` as the chat `chat` has it last.
pub fn published(chat: &SharedString, id: &str, cx: &mut App) -> Option<PublishedArtifact> {
    let held = whole(chat, cx)?;
    let newest = newest_page(&held.read(cx).messages, id);
    newest.map(|(page, _)| page.clone())
}
