//! The GPUI pane is owned by its reply. Only the newest verified revision
//! may replace its document, even when a relay poll overtakes live events.
use super::cards::{owner, page_key};
use super::*;

#[cfg(test)]
#[path = "artifact_cases.rs"]
mod cases;

const PUBLISHED: &str = "publishedArtifacts";
const LOCAL: &str = "artifacts";
const VISUAL: &str = "visualizations";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edition {
    field: &'static str,
    id: String,
    reply: String,
    revision: u64,
}

impl Edition {
    pub(super) fn read(field: &'static str, m: &Message, item: &Value) -> Option<Self> {
        if m.role != domain::Role::Assistant {
            return None;
        }
        let revision = domain::Event::display_revision(field, item)?;
        Some(Self {
            field,
            id: item["id"].as_str()?.into(),
            reply: m.id.clone(),
            revision,
        })
    }
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }
    /// Local IDs belong to one reply. A hosted page can be republished
    /// by a later reply whose own revision starts at one again.
    fn latest<'a>(&self, chat: &'a Conversation) -> Option<(&'a Message, &'a Value)> {
        chat.messages
            .iter()
            .rev()
            .filter(|m| {
                m.role == domain::Role::Assistant && (self.field == PUBLISHED || m.id == self.reply)
            })
            .find_map(|m| {
                m.list(self.field)
                    .iter()
                    .find(|item| item["id"] == self.id)
                    .map(|item| (m.as_ref(), item))
            })
    }
    fn key(&self, chat: &str, account: &str) -> Key {
        let id = match self.field {
            PUBLISHED => format!("published:{account}:{}", self.id),
            VISUAL => format!("{}:visual:{}", self.reply, self.id),
            _ => format!("{}:artifact:{}", self.reply, self.id),
        };
        Key::new(chat, id)
    }
}

fn account<'a>(fleet: &'a domain::Fleet, connection: &str) -> &'a str {
    fleet
        .owner(connection)
        .filter(|a| a.provider == domain::Provider::Claude)
        .map_or("", |a| &a.id)
}

fn current(fleet: &domain::Fleet, chat: &Conversation, edition: &Edition) -> Option<Rc<Document>> {
    let (m, item) = edition.latest(chat)?;
    let edition = Edition::read(edition.field, m, item)?;
    let connection = owner(chat, m);
    let account = account(fleet, connection);
    let key = edition.key(&chat.id, account);
    let title = item["title"].as_str()?.into();
    let (data, page) = match edition.field {
        PUBLISHED => (Content::published(account, item["url"].as_str()?), None),
        VISUAL => {
            let page = Artifact {
                title: item["title"].as_str()?.into(),
                language: "html".into(),
                source: item["source"].as_str()?.into(),
                complete: true,
            };
            (Content::visual(page.source.clone()), Some(page))
        }
        _ => {
            let page = parts::from_record(item)?;
            (Content::artifact(page.source.clone()), Some(page))
        }
    };
    Some(Rc::new(Document {
        key,
        data,
        title,
        page,
        edition: Some(edition),
        connection: connection.into(),
        location: None,
        media: None,
    }))
}

/// A card binds its launch to an immutable identity. A multi-megabyte HTML
/// source is not copied into every paint or captured by a button callback.
#[derive(Clone)]
pub(super) enum Card {
    Inline(Rc<Document>),
    Saved { key: Key, edition: Edition },
}
impl Card {
    pub(super) fn saved(
        ws: &Workspace,
        chat: &Conversation,
        m: &Message,
        field: &'static str,
        item: &Value,
    ) -> Option<Self> {
        let edition = Edition::read(field, m, item)?;
        let key = edition.key(&chat.id, account(&ws.store.meta.fleet, owner(chat, m)));
        Some(Self::Saved { key, edition })
    }
    pub(super) fn key(&self) -> &Key {
        match self {
            Self::Inline(doc) => &doc.key,
            Self::Saved { key, .. } => key,
        }
    }
    pub(super) fn control_id(&self) -> String {
        match self {
            Self::Saved { key, edition } if edition.field == PUBLISHED => {
                format!("{}:{}", edition.reply, key.id)
            }
            _ => self.key().id.clone(),
        }
    }
    pub(super) fn open(
        &self,
        s: &mut Studio,
        modal: bool,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        let doc = match self {
            Self::Inline(doc) => doc.clone(),
            Self::Saved { key, edition } => {
                let ws = s.ws();
                let Some(doc) = ws
                    .store
                    .get(&key.chat)
                    .and_then(|chat| current(&ws.store.meta.fleet, chat, edition))
                else {
                    s.warn("Page unavailable.", cx);
                    return;
                };
                if doc.key != *key {
                    // Do not use another profile if an account changed after
                    // this frame was drawn. Require a new explicit activation.
                    s.warn("Page account changed.", cx);
                    return;
                }
                doc
            }
        };
        s.show_document(doc, modal, w, cx);
    }
}

impl Workspace {
    pub(super) fn visual(
        &self,
        chat: &Conversation,
        m: &Message,
        item: &Value,
    ) -> Option<Rc<Document>> {
        let edition = Edition::read(VISUAL, m, item)?;
        let key = edition.key(&chat.id, "");
        if let Some(doc) = self.content.document(&key)
            && doc.edition.as_ref() == Some(&edition)
            && doc.connection == owner(chat, m)
            && let Content::Visual { source } = &doc.data
            && item["source"].as_str() == Some(source.as_ref())
            && item["title"] == doc.title
        {
            return Some(doc);
        }
        current(&self.store.meta.fleet, chat, &edition)
    }
}

#[derive(Default)]
struct Reported {
    reply: String,
    seen: HashMap<String, u64>,
    away: HashSet<String>,
}
#[derive(Default)]
pub(super) struct Opens(HashMap<String, Reported>);
impl Opens {
    fn for_reply(&mut self, chat: &str, reply: &str) -> &mut Reported {
        let state = self.0.entry(chat.to_owned()).or_default();
        if state.reply != reply {
            *state = Reported {
                reply: reply.into(),
                ..Default::default()
            }
        }
        state
    }
    fn admit(&mut self, key: &Key, reply: &str, revision: u64, held: u64) -> bool {
        let state = self.for_reply(&key.chat, reply);
        let seen = state.seen.entry(key.id.clone()).or_default();
        if revision <= held.max(*seen) {
            return false;
        }
        *seen = revision;
        !state.away.contains(&key.id)
    }
    pub(super) fn put_away(&mut self, key: &Key, reply: &str) {
        self.for_reply(&key.chat, reply).away.insert(key.id.clone());
    }
    pub(super) fn reopen(&mut self, key: &Key) {
        if let Some(state) = self.0.get_mut(&key.chat) {
            state.away.remove(&key.id);
        }
    }
    pub(super) fn wrote(&mut self, chat: &str) {
        if let Some(state) = self.0.get_mut(chat) {
            state.away.clear();
        }
    }
    pub(super) fn forget(&mut self, chat: &str) {
        self.0.remove(chat);
    }
}

pub(in crate::workspace) struct Report {
    chat: String,
    edition: Edition,
    held: u64,
    open: bool,
    remote: bool,
    previous: Option<Edition>,
}
impl Workspace {
    pub(in crate::workspace) fn page_report(&self, run: &str, event: &RunEvent) -> Option<Report> {
        let (field, item, open, live) = match event {
            RunEvent::Artifact { artifact, open, .. } => (LOCAL, artifact, *open, false),
            RunEvent::PublishedArtifact {
                published_artifact,
                open,
                live,
            } => (PUBLISHED, published_artifact, *open, *live),
            RunEvent::Visualization { visualization } => (VISUAL, visualization, false, false),
            _ => return None,
        };
        let chat = self.store.owner(run).and_then(|id| self.store.get(id))?;
        let message = chat
            .messages
            .iter()
            .rev()
            .find(|m| m.run_id.as_deref() == Some(run) && m.running())?;
        let edition = Edition::read(field, message, item)?;
        let held = message
            .list(field)
            .iter()
            .find(|v| v["id"] == edition.id)
            .and_then(|v| domain::Event::display_revision(field, v))
            .unwrap_or_default();
        let previous = if live && held + 1 == edition.revision {
            edition
                .latest(chat)
                .and_then(|(m, v)| Edition::read(field, m, v))
        } else {
            None
        };
        Some(Report {
            chat: chat.id.clone(),
            edition,
            held,
            open,
            previous,
            remote: self.running.get(run).is_some_and(|task| task.remote),
        })
    }
    pub(in crate::workspace) fn refresh_pages(&mut self, id: &str) {
        if let Some(chat) = self.store.get(id) {
            self.content
                .refresh_pages(&self.store.meta.fleet, chat, None, self.store.is_light(id));
        }
    }
}

enum Revision {
    Keep,
    Retire,
    Replace { doc: Rc<Document>, reload: bool },
}

fn change(
    pane: &Pane,
    fleet: &domain::Fleet,
    chat: &Conversation,
    previous: Option<&Edition>,
    light: bool,
) -> Revision {
    let Some(shown) = pane.doc.edition.as_ref() else {
        return Revision::Keep;
    };
    if let Content::Published { account: bound, .. } = &pane.doc.data
        && bound != account(fleet, &pane.doc.connection)
    {
        return Revision::Retire;
    }
    let Some((m, item)) = shown.latest(chat) else {
        // A lightweight row omits work until hydration. Its missing source
        // cannot revoke a still-open page, but removal of the reply can.
        return if light && chat.messages.iter().any(|m| m.id == shown.reply) {
            Revision::Keep
        } else {
            Revision::Retire
        };
    };
    if m.id == shown.reply
        && item["revision"]
            .as_u64()
            .is_some_and(|r| r <= shown.revision)
    {
        return Revision::Keep;
    }
    let Some(doc) = current(fleet, chat, shown) else {
        return Revision::Retire;
    };
    if doc.key != pane.doc.key {
        return Revision::Retire;
    }
    if doc.edition.as_ref() == Some(shown) {
        return Revision::Keep;
    }
    // A live write can stay mounted only if we displayed its exact predecessor.
    // Re-publishing identical bytes still restarts the artifact's own script.
    let reload = previous != Some(shown) && doc.data.same_page(&pane.doc.data);
    Revision::Replace { doc, reload }
}

impl Viewers {
    pub(in crate::workspace) fn page_chats(&self) -> impl Iterator<Item = &String> {
        self.panes
            .keys()
            .chain(self.modal.iter().map(|pane| &pane.doc.key.chat))
    }
    fn refresh_pages(
        &mut self,
        fleet: &domain::Fleet,
        chat: &Conversation,
        previous: Option<&Edition>,
        light: bool,
    ) {
        let mut retire = Vec::new();
        let mut reload = Vec::new();
        for pane in self
            .modal
            .iter_mut()
            .filter(|p| p.doc.key.chat == chat.id)
            .chain(self.panes.get_mut(&chat.id))
        {
            if let Some(behind) = &mut pane.behind {
                match change(behind, fleet, chat, previous, light) {
                    Revision::Keep => {}
                    Revision::Retire => pane.behind = None,
                    Revision::Replace { doc, .. } => behind.doc = doc,
                }
            }
            match change(pane, fleet, chat, previous, light) {
                Revision::Keep => {}
                Revision::Retire => retire.push(pane.doc.key.clone()),
                Revision::Replace {
                    doc,
                    reload: restart,
                } => {
                    if restart {
                        reload.push(doc.key.clone());
                    }
                    pane.code.retire();
                    pane.doc = doc;
                }
            }
        }
        for key in retire {
            if let Some(closed) = self.take_open(&key) {
                self.reveal(closed);
            }
        }
        for key in reload {
            self.restart(&key);
        }
    }

    pub(super) fn restart(&self, key: &Key) {
        if let Some(engine) = &self.engine
            && let Some(slot) = self.grid.borrow_mut().slots.get_mut(key)
        {
            slot.error = None;
            slot.loaded = false;
            engine.reload(key);
        }
    }

    pub(super) fn take_open(&mut self, key: &Key) -> Option<Pane> {
        if self.modal.as_ref().is_some_and(|p| p.doc.key == *key) {
            self.modal.take()
        } else if self.panes.get(&key.chat).is_some_and(|p| p.doc.key == *key) {
            self.panes.remove(&key.chat)
        } else {
            None
        }
    }
    pub(super) fn reveal(&mut self, pane: Pane) {
        let key = &pane.doc.key;
        if let Some(behind) = pane.behind {
            self.panes.entry(key.chat.clone()).or_insert(*behind);
        }
        self.leave(key);
    }

    /// Automatic reports never take keyboard focus. Keep the reader's modal
    /// and narrow overlay in place. Only the most recent new page waits.
    fn open_reported(&mut self, doc: Rc<Document>, stays: bool, cover: bool) {
        let chat = doc.key.chat.clone();
        let mut next = Pane::new(doc, true);
        next.cover_now = cover;
        if let Some(shown) = self
            .modal
            .as_mut()
            .filter(|p| p.doc.key.chat == chat && p.doc.is_page())
        {
            if shown.doc.key != next.doc.key {
                shown.behind = Some(Box::new(next));
            }
            return;
        }
        if let Some(shown) = self.panes.get_mut(&chat) {
            if shown.doc.key == next.doc.key {
                if cover {
                    shown.cover_now = true;
                }
                return;
            }
            if stays && (!shown.automatic || shown.cover_now) {
                shown.behind = Some(Box::new(next));
                return;
            }
        }
        if let Some(prior) = self.panes.insert(chat, next) {
            self.leave(&prior.doc.key);
        }
    }
}

impl Document {
    pub(super) fn same_reader(&self, other: &Self) -> bool {
        self.key == other.key
            && self
                .edition
                .as_ref()
                .zip(other.edition.as_ref())
                .is_some_and(|(a, b)| a.field == b.field && a.id == b.id && a.reply == b.reply)
    }
    pub(super) fn is_page(&self) -> bool {
        matches!(
            self.data,
            Content::Artifact { .. } | Content::Published { .. } | Content::Visual { .. }
        )
    }
}

impl Studio {
    fn can_report_page(&self, chat: &str, cx: &App) -> bool {
        let ws = self.ws();
        #[cfg(not(target_family = "wasm"))]
        if ws.native.as_ref().is_some_and(|n| n.server) {
            return false;
        }
        !ws.workflow_view()
            .and_then(|v| v.read(cx).chat_role(chat))
            .is_some_and(|r| r.read_only)
    }

    fn automatic_page(&mut self, doc: Rc<Document>, w: &Window, cx: &mut Context<Self>) {
        let chat = doc.key.chat.clone();
        if !self.can_report_page(&chat, cx) {
            return;
        }
        let ws = self.ws();
        let separate = !ws.workflow_mode() && ws.comparison_grid().is_none() && !ws.screen_open();
        let displayed = chat == ws.active && ws.page == Page::Chats;
        let stays = displayed
            && (!separate
                || self.room_for_document(f32::from(w.fully_visible_bounds().size.width)) == 0.);
        let agent = ws.work.history.read(cx).is_open(&chat);
        if stays && agent {
            return;
        }
        let cover = stays
            && separate
            && cfg!(not(target_family = "wasm"))
            && !self.drawer
            && ws.panel.is_none()
            && ws.media.preview.is_none()
            && !ws.time_overlay()
            && !ws.inspecting_context(cx)
            && !ws.repos.view.read(cx).overlay_visible()
            && !ws.revisions.view.read(cx).visible()
            && self.transcript_layer().is_none()
            && !self.capacity_open(cx)
            && !ws.library_overlay()
            && self.chat().scroll.is_following_tail()
            && self.compose.read(cx).value().is_empty()
            && ws.attachments.get(&ws.key()).is_none_or(|v| v.is_empty());
        if agent {
            self.close_agent(&chat, cx);
        }
        self.ws_mut().content.open_reported(doc, stays, cover);
        cx.notify();
    }

    pub(in crate::workspace) fn reported_page(
        &mut self,
        report: Report,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        let Some(chat) = ws.store.get(&report.chat) else {
            return;
        };
        ws.content.refresh_pages(
            &ws.store.meta.fleet,
            chat,
            report.previous.as_ref(),
            ws.store.is_light(&report.chat),
        );
        if !report.open {
            return;
        }
        let Some((m, item)) = report.edition.latest(chat) else {
            return;
        };
        if !item["revision"]
            .as_u64()
            .is_some_and(|r| r >= report.edition.revision || m.id != report.edition.reply)
        {
            return;
        }
        let account = account(&ws.store.meta.fleet, owner(chat, m));
        let key = report.edition.key(&chat.id, account);
        let held = if report.remote { 0 } else { report.held };
        if !ws
            .content
            .opens
            .admit(&key, &report.edition.reply, report.edition.revision, held)
        {
            return;
        }
        if report.edition.field == PUBLISHED && (!cfg!(windows) || account.is_empty()) {
            // Browsers only launch on explicit activation. A desktop without
            // an in-app Claude session may send its own foreground reply's
            // published page to the browser once in this window.
            if !cfg!(target_family = "wasm")
                && !report.remote
                && ws.active == chat.id
                && ws.page == Page::Chats
                && ws.panel.is_none()
                && w.is_window_active()
                && ws.content.launched.insert(report.edition.id)
                && let Some(url) = item["url"].as_str().map(str::to_owned)
                && self.can_report_page(&report.chat, cx)
            {
                self.open_artifact_link(&url, cx);
            }
            return;
        }
        if let Some(doc) = current(&ws.store.meta.fleet, chat, &report.edition) {
            self.automatic_page(doc, w, cx);
        }
    }

    pub(in crate::workspace) fn delivered_page(
        &mut self,
        owner: &str,
        run: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        let Some(message) = ws.store.get(owner).and_then(|chat| {
            chat.messages
                .iter()
                .rev()
                .find(|m| m.run_id.as_deref() == Some(run))
        }) else {
            return;
        };
        if !message.list(LOCAL).is_empty()
            || !message.list(PUBLISHED).is_empty()
            || !message.get("structuredOutput").is_null()
        {
            return;
        }
        if let Some((tag, page)) = parts::delivered(message) {
            let doc = Document::page(owner, page_key(message, &tag), page);
            if ws.content.opens.admit(&doc.key, &message.id, 1, 0) {
                self.automatic_page(doc, w, cx);
            }
        }
    }

    pub(super) fn open_artifact_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if !studio_surfaces::published(url) {
            self.warn("Invalid artifact link.", cx);
            return;
        }
        self.launch_page_link(url, cx);
    }
    fn launch_page_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.ws().inspect.is_some() {
            self.ws_mut().content.external_intents += 1;
            cx.notify();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if native::installed_verification().is_some()
            || std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_some()
            || self.ws().native.as_ref().is_none_or(|host| host.server)
        {
            return;
        }
        #[cfg(target_family = "wasm")]
        if !self.ws().link.connected() {
            return;
        }
        cx.open_url(url);
    }
    pub(super) fn activated_page_link(&mut self, key: &Key, url: &str, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.active == key.chat
            && ws.page == Page::Chats
            && ws.panel.is_none()
            && !self.drawer
            && ws.media.preview.is_none()
            && ws.content.grid.borrow().visible.contains(key)
            && ws
                .content
                .document(key)
                .is_some_and(|doc| matches!(doc.data, Content::Published { .. }))
        {
            // The renderer has already restricted the protocol and checked
            // user activation. Following an outside link keeps this pane open.
            self.launch_page_link(url, cx);
        }
    }
}
