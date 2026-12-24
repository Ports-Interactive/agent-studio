//! What each chat has open beside it, for the app's life. What its replies open there by themselves
//! is in reports.rs.
use super::{
    Beside,
    artifact::ArtifactViewer,
    file::{self, FileViewer},
    found::Found,
    opens::{ReplyOpens, newest_page},
    page::PageViewer,
    sides::{Artifact, Mode, Sides, Subagent, docks},
    subagent::Conversation,
};
use crate::{
    model::{Came, Chat, HasModel, Message, PublishedArtifact, Told, Workspace},
    viewers,
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, Pixels, SharedString, px};
use std::collections::{HashMap, HashSet};

/// What draws an artifact: one of a reply's own, or a claude.ai page. A file stands among them as one.
#[derive(Clone)]
pub enum Viewer {
    Artifact(Entity<ArtifactViewer>),
    Page(Entity<PageViewer>),
    File(Entity<FileViewer>),
}

type Shows = Sides<Viewer, Entity<Conversation>>;

pub struct SidePanels {
    pub(super) chats: HashMap<SharedString, Shows>,
    pub(super) opens: ReplyOpens,
    /// The sub-agents' conversations the reader opened in each chat, which open again where they
    /// were left.
    conversations: HashMap<SharedString, Vec<Entity<Conversation>>>,
    /// The revisions the message of a reply held before the window followed it, by the message.
    pub(super) held: HashMap<SharedString, HashMap<SharedString, u64>>,
    /// The chat the window shows.
    pub(super) on_screen: Option<SharedString>,
    /// How wide the window is, and the room its chat and what is beside it have, as last laid out.
    window: Pixels,
    room: Pixels,
    /// Something else fills the chat's place, as a comparison's runs do.
    pub filled: bool,
    /// Whether the window shows claude.ai's pages itself.
    pub shows_sites: bool,
    /// The claude.ai artifacts a reply opened in the browser.
    pub(super) in_browser: HashSet<SharedString>,
}

struct Kept(Entity<SidePanels>);

impl Global for Kept {}

/// The chat `id` as the window holds it whole.
pub(super) fn whole(id: &SharedString, cx: &mut App) -> Option<Entity<Chat>> {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| workspace.hold(id, cx))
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
                own.go(chat, cx);
            })
            .detach();
            cx.subscribe(&model.nav, |own, _, _: &Came, cx| own.leave_others(cx))
                .detach();
            Self {
                chats: HashMap::new(),
                opens: ReplyOpens::default(),
                conversations: HashMap::new(),
                held: HashMap::new(),
                on_screen: model.nav.read(cx).chat().cloned(),
                window: px(0.),
                room: px(0.),
                filled: false,
                shows_sites: cfg!(windows),
                in_browser: HashSet::new(),
            }
        });
        cx.set_global(Kept(own.clone()));
        own
    }

    /// The chat the window shows.
    pub fn chat(&self) -> Option<&SharedString> {
        self.on_screen.as_ref()
    }

    /// The window was laid out `window` wide, with `room` for its chat and what is beside it.
    pub fn lay_out(&mut self, window: Pixels, room: Pixels) {
        (self.window, self.room) = (window, room);
    }

    /// Whether a panel has room beside the chat the window shows.
    pub(super) fn has_room(&self) -> bool {
        !self.filled && docks(self.window, self.room)
    }

    /// The artifact and the sub-agent the chat on screen shows now.
    pub fn shown(
        &self,
        cx: &App,
    ) -> (
        Option<Artifact<Viewer>>,
        Option<Subagent<Entity<Conversation>>>,
    ) {
        let shown = self
            .on_screen
            .as_ref()
            .and_then(|chat| Some((chat, self.chats.get(chat)?)));
        let Some((chat, sides)) = shown else {
            return (None, None);
        };
        let artifact = sides.shown_artifact(self.has_room()).cloned();
        let subagent = sides.subagent().filter(|_| self.has_subagent(chat, cx));
        (artifact, subagent.cloned())
    }

    /// Whether the chat shows a sub-agent, which its reply still holds.
    pub(super) fn has_subagent(&self, chat: &str, cx: &App) -> bool {
        let shown = self.chats.get(chat).and_then(Sides::subagent);
        let held = cx.model().workspace.read(cx).held(chat);
        shown
            .zip(held)
            .is_some_and(|(shown, held)| shown.what.read(cx).is_held(held.read(cx)))
    }

    /// The web page of the artifact shown now.
    #[cfg(any(feature = "pictures", feature = "checks"))]
    pub fn page(&self, cx: &App) -> Option<Entity<crate::web::WebPage>> {
        match self.shown(cx).0?.what {
            Viewer::Artifact(viewer) => Some(viewer.read(cx).page.clone()),
            Viewer::Page(viewer) => Some(viewer.read(cx).web.clone()),
            Viewer::File(_) => None,
        }
    }

    /// What opened with the keyboard has it now.
    pub fn took_keyboard(&mut self) {
        let shown = self.on_screen.as_ref();
        if let Some(sides) = shown.and_then(|chat| self.chats.get_mut(chat)) {
            sides.took_keyboard();
        }
    }

    /// Whether a panel is docked beside the chat `chat` now.
    pub fn is_docked(&self, chat: &str, cx: &App) -> bool {
        let docks = docks(self.window, self.room) && self.on_screen.as_deref() == Some(chat);
        let artifact = |sides: &Shows| {
            let shown = sides.shown_artifact(self.has_room());
            shown.is_some_and(|shown| shown.mode == Mode::Panel)
        };
        docks && (self.chats.get(chat).is_some_and(artifact) || self.has_subagent(chat, cx))
    }

    pub fn is_open(&self, chat: &str, what: &Beside, cx: &App) -> bool {
        let Some(sides) = self.chats.get(chat) else {
            return false;
        };
        let has = |named: &str| {
            let artifact = sides.artifact();
            artifact.is_some_and(|shown| shown.id == named)
        };
        match what {
            Beside::Subagent { message, agent } => {
                let shown = sides.subagent().map(|shown| shown.what.read(cx));
                let is = |shown: &Conversation| shown.message == *message && shown.agent == *agent;
                shown.is_some_and(is) && self.has_subagent(chat, cx)
            }
            Beside::Artifact { message, id } => has(id) || has(&format!("{message}:artifact:{id}")),
            Beside::Visual { message, id } => has(&format!("{message}:visual:{id}")),
            Beside::Page { page, .. } => has(&page.id),
            Beside::File {
                message,
                group,
                place,
            } => {
                let (message, group, place) = (message.clone(), group.clone(), *place);
                has(&file::Shown {
                    message,
                    group,
                    place,
                }
                .id())
            }
        }
    }

    pub(super) fn sides(&mut self, chat: &SharedString) -> &mut Shows {
        self.chats.entry(chat.clone()).or_default()
    }

    /// The window goes to `chat`, whose panels it shows from its first frame on.
    fn go(&mut self, chat: Option<SharedString>, cx: &mut Context<Self>) {
        if self.on_screen == chat {
            return;
        }
        self.on_screen = chat.clone();
        if let Some(chat) = chat {
            self.follow(&chat, cx);
        }
        cx.notify();
    }

    /// The chat it went to can be seen, and the one before it no longer: what lies over a chat closes
    /// with the one it was opened in, and the panels of the others wait for theirs.
    fn leave_others(&mut self, cx: &mut Context<Self>) {
        for (id, sides) in &mut self.chats {
            if Some(id) != self.on_screen.as_ref() {
                sides.leave();
            }
        }
        self.chats.retain(|_, sides| !sides.is_empty());
        if let Some(chat) = self.on_screen.clone() {
            self.keep_one_page(&chat, cx);
        }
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
                for id in ids {
                    self.chats.remove(id);
                    self.opens.forget(id);
                    self.conversations.remove(id);
                }
                cx.notify();
            }
            Told::Opened | Told::Settings => {}
        }
    }

    /// Has what the chat shows go on to its latest, by whichever reply and device that came.
    pub(super) fn follow(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let shown = self.chats.get(chat).and_then(Sides::artifact);
        let Some(shown) = shown.map(|shown| shown.what.clone()) else {
            return;
        };
        let Some(held) = cx.model().workspace.read(cx).held(chat) else {
            return;
        };
        match shown {
            Viewer::File(_) => {}
            Viewer::Artifact(viewer) => {
                viewer.update(cx, |viewer, cx| viewer.follow(&held, cx));
            }
            Viewer::Page(viewer) => {
                let id = viewer.read(cx).page.id.clone();
                let newest = newest_page(&held.read(cx).messages, &id);
                let newest = newest.map(|(page, version)| (page.clone(), version));
                viewer.update(cx, |viewer, cx| match newest {
                    Some((page, version)) if viewer.version.as_ref() != Some(&version) => {
                        viewer.renew(page, version, cx);
                    }
                    _ => {}
                });
            }
        }
    }

    /// Of each account's claude.ai pages one stays loaded: that of `chat`, once the window shows it.
    /// The others show their last picture until they load again.
    pub(super) fn keep_one_page(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let page = |shown: &Artifact<Viewer>| match &shown.what {
            Viewer::Page(page) => Some(page.clone()),
            Viewer::Artifact(_) | Viewer::File(_) => None,
        };
        let shown = self.chats.get(chat).and_then(Sides::artifact);
        let Some(shown) = shown.and_then(page) else {
            return;
        };
        let others: Vec<_> = self
            .chats
            .values()
            .flat_map(Sides::artifacts)
            .filter_map(page)
            .filter(|other| *other != shown && other.read(cx).account == shown.read(cx).account)
            .map(|other| other.read(cx).web.clone())
            .filter(|web| web.read(cx).is_live())
            .collect();
        for web in others {
            web.update(cx, |web, cx| web.close(cx));
        }
    }

    /// The reader closed the artifact the chat on screen shows, or `opened` something else in its
    /// place: the chat's reply leaves it away until they write again.
    fn put_away(&mut self, chat: &SharedString, opened: Option<&SharedString>, cx: &App) {
        if self.on_screen.as_ref() != Some(chat) {
            return;
        }
        let held = cx.model().workspace.read(cx).held(chat);
        let reply = held.and_then(|held| {
            let mut messages = held.read(cx).messages.iter().rev();
            messages
                .find(|message| message.is_reply())
                .map(|reply| reply.id.clone())
        });
        let shown = self.chats.get(chat);
        let shown = shown.and_then(|sides| sides.shown_artifact(self.has_room()));
        let shown = shown.map(|shown| shown.id.clone());
        if let (Some(reply), Some(shown)) = (reply, shown)
            && Some(&shown) != opened
        {
            self.opens.put_away(chat, &reply, &shown);
        }
        if let Some(opened) = opened {
            self.opens.reopened(chat, opened);
        }
    }

    /// Whether the reader sees the artifact `id` in the chat `chat` now, in `mode` if that is told.
    fn is_seen(&self, chat: &SharedString, id: &str, mode: Option<Mode>) -> bool {
        let sides = self.chats.get(chat);
        let shown = sides.and_then(|sides| sides.shown_artifact(self.has_room()));
        let is =
            |shown: &Artifact<Viewer>| shown.id == id && mode.is_none_or(|mode| shown.mode == mode);
        self.on_screen.as_ref() == Some(chat) && shown.is_some_and(is)
    }

    /// The reader opens `what` in the chat `chat`.
    pub fn open(&mut self, chat: &SharedString, what: Beside, mode: Mode, cx: &mut Context<Self>) {
        let of = |message: &SharedString, cx: &mut Context<Self>| {
            let held = whole(chat, cx)?;
            held.read(cx).message(message).cloned()
        };
        match what {
            Beside::Subagent { message, agent } => {
                self.open_subagent(chat, message, agent, cx);
            }
            Beside::Artifact { message, id } => {
                let found = of(&message, cx).and_then(|message| Found::of(&message, &id));
                if let Some(found) = found {
                    self.open_artifact(chat, found, mode, cx);
                }
            }
            Beside::Visual { message, id } => {
                let found = of(&message, cx).and_then(|message| Found::visual(&message, &id));
                if let Some(found) = found {
                    self.open_artifact(chat, found, mode, cx);
                }
            }
            Beside::Page { message, page } => self.open_page(chat, &message, page, mode, cx),
            Beside::File {
                message,
                group,
                place,
            } if mode == Mode::Large => viewers::open_file(chat, &message, &group, place, cx),
            Beside::File {
                message,
                group,
                place,
            } => {
                let Some(of) = of(&message, cx) else { return };
                let shown = file::Shown {
                    message,
                    group,
                    place,
                };
                self.open_file(chat, shown, &of, cx);
            }
        }
    }

    fn open_file(
        &mut self,
        chat: &SharedString,
        shown: file::Shown,
        message: &Message,
        cx: &mut Context<Self>,
    ) {
        let id = shown.id();
        self.put_away(chat, Some(&id), cx);
        let focus = !self.is_seen(chat, &id, None);
        if !self.sides(chat).open_again(&id, None, focus) {
            let Some(viewer) = FileViewer::new(chat, shown, message, cx) else {
                return;
            };
            self.sides(chat).open(Artifact {
                id,
                mode: Mode::Panel,
                focus,
                beside: false,
                what: Viewer::File(viewer),
            });
        }
        cx.notify();
    }

    pub fn open_artifact(
        &mut self,
        chat: &SharedString,
        found: Found,
        mode: Mode,
        cx: &mut Context<Self>,
    ) {
        let id = found.artifact.id.clone();
        self.put_away(chat, Some(&id), cx);
        let focus = !self.is_seen(chat, &id, Some(mode));
        if !self.sides(chat).open_again(&id, Some(mode), focus) {
            let what = Viewer::Artifact(ArtifactViewer::new(chat, found, cx));
            self.sides(chat).open(Artifact {
                id,
                mode,
                focus,
                beside: false,
                what,
            });
        }
        cx.notify();
    }

    /// The account whose claude.ai session shows what the reply `message` published, where the
    /// window shows such pages.
    pub(super) fn account(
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

    fn open_page(
        &mut self,
        chat: &SharedString,
        message: &SharedString,
        page: PublishedArtifact,
        mode: Mode,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = self.account(chat, message, cx) else {
            return cx.open_url(&page.url);
        };
        self.put_away(chat, Some(&page.id), cx);
        let focus = !self.is_seen(chat, &page.id, None);
        if self.sides(chat).open_again(&page.id, None, focus) {
            return cx.notify();
        }
        // Its link shows the latest version, whichever reply's card opened it.
        let newest = whole(chat, cx).and_then(|held| {
            let newest = newest_page(&held.read(cx).messages, &page.id);
            newest.map(|(page, version)| (page.clone(), version))
        });
        let (page, version) = match newest {
            Some((page, version)) => (page, Some(version)),
            None => (page, None),
        };
        let id = page.id.clone();
        let what = Viewer::Page(PageViewer::new(chat, page, version, account, cx));
        self.sides(chat).open(Artifact {
            id,
            mode,
            focus: true,
            beside: false,
            what,
        });
        self.keep_one_page(chat, cx);
        cx.notify();
    }

    fn open_subagent(
        &mut self,
        chat: &SharedString,
        message: SharedString,
        agent: SharedString,
        cx: &mut Context<Self>,
    ) {
        let sides = self.chats.get(chat);
        let shown = sides.and_then(Sides::subagent);
        // Another in the place of one leaves the keyboard where the reader chose it.
        let focus = shown.is_none();
        let closes = shown.map(|shown| shown.what.read(cx).close.clone());
        if let Some(shown) = shown {
            let own = shown.what.read(cx);
            if own.message == message && own.agent == agent {
                return;
            }
        }
        let in_panel = |sides: &Shows| {
            let shown = sides.artifact();
            shown.is_some_and(|shown| shown.mode == Mode::Panel)
        };
        if sides.is_some_and(in_panel) {
            self.put_away(chat, None, cx);
        }
        let opened = self.conversations.entry(chat.clone()).or_default();
        let known = opened.iter().find(|known| {
            let known = known.read(cx);
            known.message == message && known.agent == agent
        });
        let what = known.cloned().unwrap_or_else(|| {
            let new = Conversation::new(chat, message, agent, cx);
            opened.push(new.clone());
            new
        });
        // The panel stays while another shows in it, and so does the keyboard on what closes it.
        if let Some(closes) = closes {
            what.update(cx, |own, _| own.close = closes);
        }
        self.sides(chat).open_subagent(Subagent { focus, what });
        cx.notify();
    }

    pub fn show_as(&mut self, chat: &SharedString, mode: Mode, cx: &mut Context<Self>) {
        self.sides(chat).show_as(mode);
        cx.notify();
    }

    pub fn close_artifact(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        self.put_away(chat, None, cx);
        self.sides(chat).close_artifact();
        self.chats.retain(|_, sides| !sides.is_empty());
        self.follow(chat, cx);
        cx.notify();
    }

    pub fn close_subagent(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        self.sides(chat).close_subagent();
        self.chats.retain(|_, sides| !sides.is_empty());
        cx.notify();
    }

    /// A rewind closes the chat's artifact as it changes the conversation.
    pub fn rewound(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        self.sides(chat).drop_artifacts();
        self.chats.retain(|_, sides| !sides.is_empty());
        cx.notify();
    }
}
