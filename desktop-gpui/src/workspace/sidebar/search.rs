//! A search holds cheap immutable snapshots. Superseded searches stop
//! walking conversations, including if a new workspace types the same text.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct Search {
    generation: Option<Arc<AtomicBool>>,
    select: bool,
    stamp: Option<u64>,
    body: HashMap<String, BodyHit>,
    results: Results,
}
impl Search {
    fn stop(&mut self) {
        if let Some(token) = self.generation.take() {
            token.store(true, Ordering::Release);
        }
        self.select = false;
    }
    fn start(&mut self) -> Arc<AtomicBool> {
        self.stop();
        let token = Arc::new(AtomicBool::new(false));
        self.generation = Some(token.clone());
        token
    }
    pub(super) fn pending(&self) -> bool {
        self.generation.is_some()
    }
    // A refresh keeps the previous results and status until the replacement
    // is ready. Re-announcing a pending search on every relay tick makes a
    // persistent empty result disappear underneath keyboard navigation.
    pub(super) fn first_scan(&self) -> bool {
        self.stamp.is_none() && self.pending()
    }
}
impl Drop for Search {
    fn drop(&mut self) {
        self.stop()
    }
}

// A user can delete, edit or even recreate a chat while a scan is in
// flight. Weak identity is valid only for the exact authorized snapshot.
struct Hit {
    id: String,
    snapshot: std::sync::Weak<Conversation>,
}
impl Hit {
    fn new(chat: &Arc<Conversation>) -> Self {
        Self {
            id: chat.id.clone(),
            snapshot: Arc::downgrade(chat),
        }
    }
    fn valid(&self, current: Option<&Conversation>) -> bool {
        current.is_some_and(|chat| std::ptr::eq(self.snapshot.as_ptr(), chat))
    }
}

// Keep the last published rows while a newer revision is being scanned,
// but never authorize navigation by an ID alone. An import can remove and
// recreate it before that second scan runs. Bindings here are opaque IDs
// only. No account data or conversation body is pinned by the search.
#[derive(Default)]
struct Results {
    hits: Vec<Hit>,
    scope: std::sync::Weak<domain::Meta>,
    accounts: HashMap<String, String>,
}
impl Results {
    fn new(meta: &Arc<domain::Meta>) -> Self {
        Self {
            hits: Vec::new(),
            scope: Arc::downgrade(meta),
            accounts: meta
                .fleet
                .connections
                .iter()
                .map(|c| (c.id.clone(), c.account_id.clone()))
                .collect(),
        }
    }
    fn owns(&self, meta: &domain::Meta, chat: &Conversation) -> bool {
        std::ptr::eq(self.scope.as_ptr(), meta)
            || chat.settings.connection_id.as_deref().is_none_or(|id| {
                self.accounts.get(id)
                    == meta
                        .fleet
                        .connection(id)
                        .map(|connection| &connection.account_id)
            })
    }
}

impl Workspace {
    pub(in crate::workspace) fn forget_search_result(&mut self, id: &str) {
        self.nav.search.results.hits.retain(|hit| hit.id != id);
    }

    pub(super) fn matching_conversations(&self) -> HashSet<&str> {
        let results = &self.nav.search.results;
        results
            .hits
            .iter()
            .filter_map(|hit| {
                let chat = self.store.get(&hit.id)?;
                (hit.valid(Some(chat)) && results.owns(&self.store.meta, chat))
                    .then(|| self.repos.index.lead(&hit.id))
            })
            .collect()
    }
}

// A metadata edit or relay import can change an active filter. Match the
// headings again, but look through a transcript only if its snapshot changed.
// Weak handles do not keep an old conversation body alive between searches.
struct BodyHit {
    source: std::sync::Weak<Conversation>,
    matched: bool,
}
impl BodyHit {
    fn in_chat(
        chat: &Arc<Conversation>,
        previous: Option<&Self>,
        query: &str,
        stop: &AtomicBool,
    ) -> Self {
        let source = Arc::downgrade(chat);
        let matched = if let Some(hit) = previous.filter(|hit| hit.source.ptr_eq(&source)) {
            hit.matched
        } else {
            matches_body(chat, query, stop)
        };
        Self { source, matched }
    }
}

fn matches_heading(chat: &Conversation, meta: &domain::Meta, query: &str) -> bool {
    let location = chat.location.as_ref();
    let environment = location
        .map(|l| l.target())
        .or_else(|| {
            let connection = meta
                .fleet
                .connection(chat.settings.connection_id.as_deref()?)?;
            Some(connection.environment_id.as_str())
        })
        .and_then(|id| meta.fleet.environment(id));
    let computer = location
        .map(|l| l.computer_id.as_str())
        .or_else(|| environment.map(|e| e.computer_id.as_str()))
        .and_then(|id| meta.fleet.computers.iter().find(|c| c.id == id));
    let owner = chat
        .settings
        .connection_id
        .as_deref()
        .and_then(|id| meta.fleet.owner(id));
    let fields = [
        chat.title.as_str(),
        chat.settings.provider.name(),
        location.map_or("", |l| l.path.as_str()),
        chat.get("worktree")["folder"].as_str().unwrap_or_default(),
        computer.map_or("", |c| &c.name),
        environment.map_or("", |e| &e.name),
        owner.map_or("", |a| &a.name),
        &chat.settings.model,
    ];
    fields.join(" ").to_lowercase().contains(query)
}

fn matches_body(chat: &Conversation, query: &str, stop: &AtomicBool) -> bool {
    for m in &chat.messages {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        for block in &m.blocks {
            if let Block::Markdown { text, .. } = block.as_ref()
                && (text.contains(query) || text.to_lowercase().contains(query))
            {
                return true;
            }
        }
    }
    false
}

impl Studio {
    fn choose_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let list = self.ws().navigation_rows(self.history, cx);
        if let Some(row) = list.rows.iter().find(|row| {
            matches!(
                row,
                Entry::Conversation { .. } | Entry::Scratch(_) | Entry::Reminder { .. }
            )
        }) {
            self.open_navigation_entry(row, w, cx)
        }
    }
    pub(crate) fn search_workspace(
        &mut self,
        event: &InputEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ws().ready {
            return;
        }
        if matches!(event, InputEvent::PressEnter { .. }) {
            if self.ws().shelf_tab().is_some() || self.search.read(cx).is_composing() {
                return;
            }
            self.refresh_search(w, cx);
            if self.ws().nav.search.pending() {
                self.ws_mut().nav.search.select = true;
            } else {
                self.choose_search(w, cx)
            }
            return;
        }
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let q = self.search.read(cx).value().trim().to_lowercase();
        if !q.is_empty() && self.ws().query == q {
            self.refresh_search(w, cx);
            return;
        }
        self.nav_cursor(0, false);
        let ws = self.ws_mut();
        ws.nav.search = Search::default();
        ws.nav_index.clear();
        ws.query = q;
        self.refresh_search(w, cx);
        cx.notify();
    }

    pub(super) fn refresh_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        // The same input filters Screens. Keep the text across tab
        // changes, but run body scans and honor Enter only on chat tabs.
        if ws.shelf_tab().is_some() || ws.workflow_mode() {
            ws.nav.search.stop();
            return;
        }
        let revision = ws.store.navigation_revision();
        if ws.query.is_empty() || ws.nav.search.pending() || ws.nav.search.stamp == Some(revision) {
            return;
        }
        let token = ws.nav.search.start();
        let previous = std::mem::take(&mut ws.nav.search.body);
        let q = ws.query.clone();
        let items = ws
            .store
            .order()
            .iter()
            .filter_map(|id| ws.store.snapshot(id))
            .collect::<Vec<_>>();
        let meta = ws.store.meta.clone();
        cx.spawn_in(w, async move |weak, app| {
            let stop = token.clone();
            #[cfg(target_family = "wasm")]
            let scheduler = app.background_executor().clone();
            let matches = app
                .background_executor()
                .spawn(async move {
                    let mut results = Results::new(&meta);
                    let mut body = HashMap::new();
                    #[cfg(target_family = "wasm")]
                    let mut slice = Instant::now();
                    for c in items {
                        #[cfg(target_family = "wasm")]
                        if slice.elapsed() >= Duration::from_millis(4) {
                            // The web executor shares the browser event loop.
                            // Give pointer and input events a turn between rows.
                            scheduler.timer(Duration::from_millis(1)).await;
                            slice = Instant::now();
                        }
                        if stop.load(Ordering::Acquire) {
                            return None;
                        }
                        if matches_heading(&c, &meta, &q) {
                            results.hits.push(Hit::new(&c));
                        } else {
                            let hit = BodyHit::in_chat(&c, previous.get(&c.id), &q, &stop);
                            if hit.matched {
                                results.hits.push(Hit::new(&c));
                            }
                            body.insert(c.id.clone(), hit);
                        }
                    }
                    Some((results, body))
                })
                .await;
            let Some((mut results, body)) = matches else {
                return;
            };
            let _ = weak.update_in(app, |s, w, cx| {
                let ws = s.ws_mut();
                if !ws
                    .nav
                    .search
                    .generation
                    .as_ref()
                    .is_some_and(|v| Arc::ptr_eq(v, &token))
                {
                    return;
                }
                let changed = revision != ws.store.navigation_revision();
                // Headings include computer and account names. Do not publish
                // a scan from a different metadata snapshot. A busy chat may
                // stream through every scan, so preserve independently valid
                // hits instead of waiting for the entire workspace to idle.
                let same_scope = std::ptr::eq(results.scope.as_ptr(), ws.store.meta.as_ref());
                if same_scope {
                    ws.nav.search.stamp = Some(revision);
                    if changed {
                        results.hits.retain(|hit| hit.valid(ws.store.get(&hit.id)));
                    }
                    ws.nav.search.results = results;
                    ws.nav_index.clear();
                }
                ws.nav.search.body = body;
                let select = ws.nav.search.select;
                ws.nav.search.stop();
                if select
                    && s.ws().shelf_tab().is_none()
                    && !s.ws().workflow_mode()
                    && s.search.read(cx).focus_handle(cx).is_focused(w)
                {
                    if !same_scope || (changed && s.ws().nav.search.results.hits.is_empty()) {
                        s.refresh_search(w, cx);
                        s.ws_mut().nav.search.select = true;
                    } else {
                        s.choose_search(w, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.ws().shelf_tab() {
            view.update(cx, |v, cx| {
                v.set_query("", w, cx);
                v.focus(w, cx);
            });
            return;
        }
        self.search.update(cx, |input, cx| {
            input.set_value("", w, cx);
            input.focus(w, cx)
        });
        self.search_workspace(&InputEvent::Change, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn body_cache_expires_with_the_snapshot_and_never_holds_messages() {
        let interrupted = AtomicBool::new(false);
        let mut chat = Arc::new(Conversation::new(Settings::default(), None, 1));
        let message = Arc::new(domain::Message::user("März by the sea".into(), 2));
        Arc::make_mut(&mut chat).messages.push(message.clone());
        let hit = BodyHit::in_chat(&chat, None, "märz", &interrupted);
        assert!(hit.matched);
        assert_eq!(Arc::strong_count(&chat), 1);
        interrupted.store(true, Ordering::Release);
        assert!(BodyHit::in_chat(&chat, Some(&hit), "märz", &interrupted).matched);
        interrupted.store(false, Ordering::Release);
        Arc::make_mut(&mut chat).messages.clear();
        assert_eq!(Arc::strong_count(&message), 1);
        assert!(!BodyHit::in_chat(&chat, Some(&hit), "märz", &interrupted).matched);
    }
    #[test]
    fn late_hits_cannot_reintroduce_deleted_or_recreated_ids() {
        let chat = Arc::new(Conversation::new(Settings::default(), None, 1));
        let hit = Hit::new(&chat);
        assert!(hit.valid(Some(chat.as_ref())));
        assert!(!hit.valid(None));
        let mut replacement = chat.as_ref().clone();
        drop(chat);
        replacement.title = "New contents under the same id".into();
        assert_eq!(hit.id, replacement.id);
        assert!(!hit.valid(Some(&Arc::new(replacement))));
    }

    #[test]
    fn published_hits_follow_the_same_login_across_metadata_changes() {
        let mut chat = Conversation::new(Settings::default(), None, 1);
        chat.settings.connection_id = Some("link".into());
        let mut meta = Arc::new(domain::Meta::default());
        Arc::make_mut(&mut meta)
            .fleet
            .connections
            .push(domain::Connection {
                id: "link".into(),
                account_id: "alice".into(),
                environment_id: "local".into(),
                profile: String::new(),
                extra: Default::default(),
            });
        let results = Results::new(&meta);
        assert_eq!(Arc::strong_count(&meta), 1);
        assert!(results.owns(&meta, &chat));
        let mut replacement = meta.as_ref().clone();
        assert!(results.owns(&replacement, &chat));
        replacement.fleet.connections[0].account_id = "bob".into();
        assert!(!results.owns(&replacement, &chat));
        replacement.fleet.connections.clear();
        assert!(!results.owns(&replacement, &chat));
    }

    #[test]
    fn only_a_new_query_announces_searching() {
        let mut search = Search::default();
        let _ = search.start();
        assert!(search.first_scan());
        search.stop();
        search.stamp = Some(7);
        let _ = search.start();
        assert!(search.pending());
        assert!(!search.first_scan());
        search.stop();
        assert!(!search.pending());
        assert!(!search.first_scan());
    }

    #[test]
    fn newer_search_and_workspace_drop_retire_previous_snapshots() {
        let mut search = Search::default();
        let a = search.start();
        search.select = true;
        let b = search.start();
        assert!(a.load(Ordering::Acquire));
        assert!(!search.select);
        assert!(!b.load(Ordering::Acquire));
        drop(search);
        assert!(b.load(Ordering::Acquire));
    }
}
