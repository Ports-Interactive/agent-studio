//! Catalog requests are scoped to the exact editor session. Querying the
//! selected computer uses the same transport on desktop and on Viewer.
use super::commands::{Catalog, Command};
use super::mentions::{Kind, Query, ResultSet};
use super::*;

#[derive(Clone, PartialEq)]
struct Scope {
    identity: String,
    model: String,
    forked: bool,
    available: bool,
}
impl Scope {
    fn new(ws: &Workspace) -> Self {
        Self {
            identity: ws.mention_scope(),
            model: ws.settings().model.clone(),
            forked: ws.selected().is_some_and(|c| c.flag("forked")),
            available: ws.available(),
        }
    }
}
struct Search {
    id: String,
    kind: Kind,
    term: String,
    result: Option<Result<ResultSet, String>>,
    at: Instant,
}
impl Search {
    fn same(&self, q: &Query) -> bool {
        self.kind == q.kind
            && self.term == q.search()
            && (self.result.is_none() || self.at.elapsed() < Duration::from_secs(60))
    }
}
#[derive(Default)]
pub(super) struct Suggestions {
    scope: Option<Scope>,
    pub catalog: Catalog,
    pub selected: Option<Command>,
    pub resume: Option<delivery::Retry>,
    catalog_ticket: Option<String>,
    apps: Option<Search>,
    files: Option<Search>,
    mention: Option<Query>,
}
impl Suggestions {
    pub(super) fn valid(&self, ws: &Workspace) -> bool {
        self.scope.as_ref().is_none_or(|s| *s == Scope::new(ws))
    }
    fn search(&self, kind: Kind) -> Option<&Search> {
        match kind {
            Kind::File => self.files.as_ref(),
            Kind::App => self.apps.as_ref(),
        }
    }
    fn search_mut(&mut self, kind: Kind) -> &mut Option<Search> {
        match kind {
            Kind::File => &mut self.files,
            Kind::App => &mut self.apps,
        }
    }
    fn options(&self, q: &Query) -> Option<&ResultSet> {
        self.search(q.kind)?.result.as_ref()?.as_ref().ok()
    }
    pub(super) fn match_count(&self) -> Option<usize> {
        let query = self.mention.as_ref()?;
        Some(
            self.options(query)?
                .entries
                .iter()
                .filter(|entry| entry.matches(query))
                .count(),
        )
    }
    pub(super) fn notice(&self) -> Option<String> {
        let q = self.mention.as_ref()?;
        let results = self.options(q)?;
        let mut info = results.notice.clone();
        if results.truncated {
            if !info.is_empty() {
                info.push(' ');
            }
            info.push_str(match q.kind {
                Kind::App => "Catalog is limited. Some apps may not appear.",
                Kind::File => "Showing limited results. Narrow your search.",
            });
        }
        (!info.is_empty()).then_some(info)
    }
    pub(super) fn cancel_mentions(&mut self) {
        self.mention = None;
        self.files = None;
        if self
            .apps
            .as_ref()
            .is_some_and(|a| !matches!(a.result, Some(Ok(_))))
        {
            self.apps = None;
        }
    }
    fn leave_command(&mut self) {
        self.catalog_ticket = None;
        self.catalog = Catalog::default();
        self.selected = None;
        self.resume = None;
    }
}
impl Workspace {
    pub(in crate::workspace) fn mention_scope(&self) -> String {
        mentions::scope(self.settings(), self.location(), &self.key())
    }
    fn lookup(&self) -> Value {
        let mut request =
            json!({"provider":self.settings().provider.id(),"connectionId":self.connection()});
        if let Some(chat) = self.selected() {
            request["conversationId"] = json!(chat.id);
        }
        if let Some(dir) = self.location().filter(|dir| !dir.path.is_empty()) {
            let mut location = json!({"path":dir.path,"computerId":dir.computer_id,"environmentId":dir.environment_id});
            if let Some(env) = dir
                .execution_environment_id
                .as_ref()
                .filter(|e| **e != dir.environment_id)
            {
                location["executionEnvironmentId"] = json!(env);
            }
            request["location"] = location;
        }
        request
    }
    pub(super) fn command_context(&self, cx: &App) -> commands::Context {
        let key = self.key();
        let chat = self.selected();
        commands::Context {
            provider: self.settings().provider,
            busy: self.active_run().is_some(),
            available: self.available(),
            persistent: self.offers_persistence(cx),
            existing: chat.is_some(),
            compact: chat.is_some_and(|c| {
                !c.get("rewind").is_object()
                    && c.messages
                        .iter()
                        .rev()
                        .find(|m| m.role == domain::Role::Assistant)
                        .and_then(|m| m.settings.as_ref())
                        .is_some_and(|s| s.connection_id == self.settings().connection_id)
            }),
            attached: self
                .attachments
                .get(&key)
                .is_some_and(|images| !images.is_empty()),
        }
    }
}
impl Studio {
    fn valid_editor(&self, w: &Window, cx: &App) -> bool {
        let ws = self.ws();
        ws.ready
            && !ws.sync.closing
            && ws.page == Page::Chats
            && ws.panel.is_none()
            && !ws.active.is_empty()
            && ws.can_compose(cx)
            && self.compose.focus_handle(cx).is_focused(w)
            && !self.compose.read(cx).is_composing()
    }
    fn show_choices(
        &self,
        heading: &str,
        empty: &str,
        items: Vec<Choice>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(picker) = &self.ws().writing.picker {
            picker.update(cx, |p, cx| {
                p.suggestions(heading.to_owned(), empty.to_owned(), items, w, cx)
            });
        }
    }
    fn suggesting(&self, cx: &App) -> bool {
        self.ws()
            .writing
            .picker
            .as_ref()
            .is_some_and(|p| p.read(cx).is_open())
    }
    pub(super) fn ensure_catalog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().writing.suggestions.valid(self.ws()) {
            self.ws_mut().writing.reset(cx);
        }
        let ws = self.ws();
        if ws.writing.suggestions.catalog_ticket.is_some()
            || !ws.available()
            || ws.settings().provider == Provider::Gemini
        {
            return;
        }
        let id = new_id();
        let scope = Scope::new(ws);
        let mut request = ws.lookup();
        request["model"] = json!(scope.model);
        request["forked"] = json!(scope.forked);
        let provider = ws.settings().provider;
        let menu = &mut self.ws_mut().writing.suggestions;
        menu.scope = Some(scope);
        menu.catalog_ticket = Some(id.clone());
        menu.catalog.pending = true;
        hooks::catalog(self, request, w, cx, move |s, reply, w, cx| {
            let ws = s.ws();
            if !ws.ready
                || ws.sync.closing
                || ws.active.is_empty()
                || ws.writing.suggestions.catalog_ticket.as_ref() != Some(&id)
                || !ws.writing.suggestions.valid(ws)
            {
                return;
            }
            let menu = &mut s.ws_mut().writing.suggestions;
            menu.catalog = reply
                .map_err(|_| "Could not refresh commands. Reopen / to retry.".to_owned())
                .and_then(|data| Catalog::read(provider, &data))
                .unwrap_or_else(|e| Catalog {
                    fault: Some(e),
                    ..Catalog::default()
                });
            let retry = menu.resume.take();
            if s.suggesting(cx) {
                s.check_completion(w, cx);
            }
            if let Some(send) = retry.filter(|r| r.unchanged(s, cx)) {
                s.send_message(send.steer, w, cx);
            }
            cx.notify();
        });
    }
    pub(super) fn check_completion(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.valid_editor(w, cx) {
            let state = &mut self.ws_mut().writing;
            state.caret = None;
            state.dismiss(cx);
            return;
        }
        let caret = self.compose.read(cx).selected_range().start;
        let ws = self.ws();
        if !ws.writing.suggestions.valid(ws) {
            self.ws_mut().writing.reset(cx);
        }
        self.ws_mut().writing.caret = Some(caret);
        let ws = self.ws();
        let text = ws.drafts.text(&ws.key());
        // A notify may reach the observer just before InputEvent::Change.
        if !text.is_char_boundary(caret) {
            return;
        }
        let slash = text.starts_with('/');
        let command = commands::query(text, caret).map(str::to_owned);
        let query = mentions::query(text, caret).filter(|q| q.supported(ws.settings().provider));
        if slash {
            self.ensure_catalog(w, cx);
        } else {
            self.ws_mut().writing.suggestions.leave_command();
        }
        if let Some(q) = query {
            self.lookup_mentions(q, w, cx);
            return;
        }
        self.ws_mut().writing.suggestions.cancel_mentions();
        if let Some(query) = command {
            let ws = self.ws();
            let catalog = &ws.writing.suggestions.catalog;
            let items = catalog
                .filtered(ws.command_context(cx), &query)
                .into_iter()
                .map(|cmd| {
                    let name = cmd.title();
                    let choice = Choice::new(cmd.id, name);
                    if cmd.detail.is_empty() {
                        choice
                    } else {
                        choice.detail(cmd.detail)
                    }
                })
                .collect();
            let (heading, empty) = if catalog.pending {
                (
                    "Commands and skills · Loading…",
                    "Loading commands and skills…",
                )
            } else {
                (
                    "Commands and skills",
                    catalog
                        .fault
                        .as_deref()
                        .unwrap_or("No matching commands or skills"),
                )
            };
            self.show_choices(heading, empty, items, w, cx);
        } else {
            self.ws_mut().writing.dismiss(cx);
        }
    }
    fn lookup_mentions(&mut self, query: Query, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let same = ws
            .writing
            .suggestions
            .search(query.kind)
            .is_some_and(|a| a.same(&query));
        let kind = query.kind;
        let scope = Scope::new(ws);
        let available = scope.available;
        let menu = &mut self.ws_mut().writing.suggestions;
        menu.scope = Some(scope);
        menu.mention = Some(query.clone());
        if !same && available {
            let ticket = new_id();
            *menu.search_mut(kind) = Some(Search {
                id: ticket.clone(),
                kind,
                term: query.search().into(),
                result: None,
                at: Instant::now(),
            });
            cx.spawn_in(w, async move |weak, app| {
                app.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let _ = weak.update_in(app, |s, w, cx| {
                    if !s.still_searching(kind, &ticket, w, cx) {
                        return;
                    }
                    let request = query.request(s.ws().lookup());
                    s.request("search_mentions", request, w, cx, move |s, data, w, cx| {
                        if !s.still_searching(kind, &ticket, w, cx) {
                            return;
                        }
                        if let Some(row) = s.ws_mut().writing.suggestions.search_mut(kind) {
                            row.result = Some(data.and_then(|v| ResultSet::parse(v, kind)));
                            row.at = Instant::now();
                        }
                        s.mention_choices(w, cx);
                        cx.notify();
                    });
                });
            })
            .detach();
        }
        self.mention_choices(w, cx);
    }
    fn still_searching(&self, kind: Kind, ticket: &str, w: &Window, cx: &App) -> bool {
        let ws = self.ws();
        let menu = &ws.writing.suggestions;
        self.valid_editor(w, cx)
            && self.suggesting(cx)
            && menu.valid(ws)
            && menu.mention.as_ref().is_some_and(|q| q.kind == kind)
            && menu.search(kind).is_some_and(|r| r.id == ticket)
    }
    fn mention_choices(&self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let menu = &ws.writing.suggestions;
        let Some(query) = &menu.mention else {
            return;
        };
        let app = query.kind == Kind::App;
        let heading = if app { "Apps" } else { "Files" };
        let available = ws.available();
        let state = menu.search(query.kind).and_then(|s| s.result.as_ref());
        let empty = if !available {
            "Connect the selected agent to search mentions."
        } else {
            match state {
                None => "Searching…",
                Some(Err(e)) => e,
                Some(Ok(_)) if app => "No matching enabled apps",
                Some(Ok(_)) => "No matching files",
            }
        };
        let items = menu
            .options(query)
            .into_iter()
            .flat_map(|results| &results.entries)
            .filter(|entry| entry.matches(query))
            .map(|entry| {
                let label = if app { &entry.token } else { &entry.name };
                let item = Choice::new(entry.path.clone(), label.clone()).title(entry.path.clone());
                if app {
                    item.detail(entry.name.clone())
                } else {
                    item
                }
            })
            .collect();
        let title = if available && state.is_none() {
            format!("{heading} · Loading…")
        } else {
            heading.into()
        };
        self.show_choices(&title, empty, items, w, cx);
    }
    pub(super) fn choose_completion(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !self.valid_editor(w, cx) || !ws.writing.suggestions.valid(ws) {
            return;
        }
        let caret = self.compose.read(cx).selected_range().start;
        let text = ws.drafts.text(&ws.key());
        let menu = &ws.writing.suggestions;
        if let Some(query) = menu.mention.as_ref() {
            if !ws.available() || mentions::query(text, caret).as_ref() != Some(query) {
                return;
            }
            let Some(selected) = menu
                .options(query)
                .and_then(|r| r.entries.iter().find(|m| m.path == id && m.matches(query)))
            else {
                return;
            };
            let mut refs = ws.refs(text);
            refs.choose(selected.clone(), ws.settings().provider);
            let (word, pos) = query.write(text, selected);
            self.splice_text(query.range.clone(), &word, pos, Some(refs), w, cx);
            return;
        }
        let Some(partial) = commands::query(text, caret) else {
            return;
        };
        let Some(item) = menu
            .catalog
            .filtered(ws.command_context(cx), partial)
            .into_iter()
            .find(|item| item.id == id)
        else {
            return;
        };
        let end = commands::token(text).map_or(caret, |name| 1 + name.len());
        let rest = text[end..].trim_start();
        let finish = text.len() - rest.len();
        if item.kind == commands::Type::App {
            let rest = rest.to_owned();
            self.app_command(&item.name, "", &rest, w, cx);
        } else {
            let word = format!("{} ", item.title());
            self.ws_mut().writing.suggestions.selected = Some(item);
            self.splice_text(0..finish, &word, word.len(), None, w, cx);
        }
    }
}
