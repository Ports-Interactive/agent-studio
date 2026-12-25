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
    model::{Came, Chat, HasModel, PublishedArtifact, Told, Workspace},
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

/// Its latest reply.
fn last_reply(chat: &SharedString, cx: &App) -> Option<SharedString> {
    let held = cx.model().workspace.read(cx).held(chat)?;
    let mut messages = held.read(cx).messages.iter().rev();
    let reply = messages.find(|message| message.is_reply())?;
    Some(reply.id.clone())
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
                shows_sites: cfg!(windows),
                in_browser: HashSet::new(),
            }
        });
        cx.set_global(Kept(own.clone()));
        own
    }

    /// What draws `at` of the chat `chat`: the same one for as long as the chat is there. None for what
    /// the chat does not hold.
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
                Viewer::Artifact(ArtifactViewer::new(chat, Found::of(&message, &id)?, cx))
            }
            Beside::Visual { id, .. } => {
                Viewer::Artifact(ArtifactViewer::new(chat, Found::visual(&message, &id)?, cx))
            }
            Beside::Page { message: of, id } => {
                let account = self.account(chat, &of, cx)?;
                // Its link shows the latest version, whichever reply's card opened it.
                let newest = newest_page(&held.read(cx).messages, &id);
                let (page, version) = newest.map(|(page, version)| (page.clone(), version))?;
                Viewer::Page(PageViewer::new(page, Some(version), account, cx))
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

    /// The web page that shows in the side panel.
    #[cfg(any(feature = "pictures", feature = "checks"))]
    pub fn page(&self, cx: &App) -> Option<Entity<crate::web::WebPage>> {
        let chat = self.on_screen.as_ref()?;
        let at = cx.model().frame.read(cx).panel(chat, cx).at?;
        match self.known(chat, &at)? {
            Viewer::Artifact(viewer) => Some(viewer.read(cx).page.clone()),
            Viewer::Page(viewer) => Some(viewer.read(cx).web.clone()),
            Viewer::File(_) | Viewer::Agent(_) => None,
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
                    self.viewers.remove(id);
                    self.opens.forget(id);
                }
                cx.notify();
            }
            Told::Opened | Told::Settings => {}
        }
    }

    /// Has the pages of a chat that were opened go on to their latest, by whichever reply and device
    /// that came.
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

    /// Its reader left what the panel of `chat` shows, or `opens` something else in its place: the
    /// chat's reply leaves a page away until they write again.
    pub fn leaves(&mut self, chat: &SharedString, opens: Option<&At>, cx: &App) {
        let shown = cx.model().frame.read(cx).panel(chat, cx).at;
        let page = |at: &At| Beside::of(at).and_then(|what| what.page());
        if let Some(opened) = opens.and_then(page) {
            self.opens.reopened(chat, &opened);
        }
        let left = shown.filter(|shown| Some(shown.id.as_ref()) != opens.map(|at| at.id.as_ref()));
        if let (Some(page), Some(reply)) = (left.as_ref().and_then(page), last_reply(chat, cx)) {
            self.opens.put_away(chat, &reply, &page);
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

    /// A rewind takes the pages the chat showed with what it takes back.
    pub fn rewound(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        if let Some(own) = self.viewers.get_mut(chat) {
            own.retain(|_, own| matches!(own, Viewer::Agent(_)));
        }
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, cx| {
            let at = frame.panel(chat, cx).at;
            if at.is_some_and(|at| matches!(at.kind, "result" | "visual")) {
                frame.change_panel(chat, |panel| panel.at = None, cx);
            }
        });
        cx.notify();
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
