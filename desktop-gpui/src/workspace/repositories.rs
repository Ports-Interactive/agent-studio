//! The repository controller owns branch and dialog state. The workspace
//! supplies account checks, persistence, real Git calls and the normal reply
//! machinery, including off-screen starts and parked process release.
use super::*;
use crate::repositories::{
    ComparisonView, Repositories, RepositoryEvent as Event, Scope, Start,
    model::{self, Comparison, ComparisonIndex, Folder, Plan, Runs, Ticket},
};
use std::sync::Weak;

const PREFERENCE: &str = "worktree-folders";
struct StartContext {
    draft_stamp: Option<u64>,
    input: Submission,
    options: RunOptions,
    scope: Scope,
}
struct Release {
    next: AfterRelease,
    chats: Vec<String>,
    pending: usize,
    identities: HashMap<String, (Option<String>, Option<domain::Location>)>,
    target: ReleaseTarget,
    error: Option<String>,
}
#[derive(Debug, Clone, PartialEq)]
enum ReleaseTarget {
    Worktree(String, String),
    Comparison(String),
}
enum AfterRelease {
    Confirm(Ticket),
    Delete(String),
}
pub(super) struct Bridge {
    pub(super) view: Entity<Repositories>,
    pub(super) index: ComparisonIndex,
    meta: Weak<domain::Meta>,
    prefs: Value,
    read: bool,
    edits: bool,
    pending: HashMap<String, StartContext>,
    choices: HashMap<String, Runs>,
    single: Option<String>,
    active: Option<(String, String)>,
    releases: HashMap<String, Release>,
    locked: HashSet<String>,
    dialog_locks: Vec<String>,
    deleting: HashSet<String>,
}

impl Bridge {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn changing(&self, cx: &App) -> bool {
        !self.pending.is_empty()
            || !self.releases.is_empty()
            || !self.deleting.is_empty()
            || !self.dialog_locks.is_empty()
            || self.view.read(cx).dialog_visible()
    }

    pub(super) fn new(
        w: &mut Window,
        cx: &mut Context<Studio>,
        probe: Option<probe::Probe>,
    ) -> Self {
        let view = cx.new(|cx| {
            let view = Repositories::new(w, cx);
            if let Some(probe) = probe {
                view.with_probe(move |id| probe.bounds(id.into()).into_any_element())
            } else {
                view
            }
        });
        let instance = view.entity_id();
        cx.subscribe_in(&view, w, move |s, _, e: &Event, w, cx| {
            if s.ws().repos.view.entity_id() == instance && s.ws().ready {
                s.repository_event(e, w, cx);
            }
        })
        .detach();
        cx.observe(&view, move |s, _, cx| {
            if s.ws().repos.view.entity_id() == instance {
                cx.notify()
            }
        })
        .detach();
        Self {
            view,
            index: Default::default(),
            meta: Weak::new(),
            prefs: json!({}),
            read: false,
            edits: false,
            pending: HashMap::new(),
            choices: HashMap::new(),
            single: None,
            active: None,
            releases: HashMap::new(),
            locked: HashSet::new(),
            dialog_locks: vec![],
            deleting: HashSet::new(),
        }
    }
    pub(super) fn locked(&self, id: &str) -> bool {
        self.locked.contains(id)
            || self.pending.contains_key(id)
            || self
                .index
                .of(id)
                .is_some_and(|c| self.deleting.contains(&c.id))
    }
}

impl Workspace {
    fn installation_id(&self) -> Option<&str> {
        (!cfg!(target_family = "wasm") && !self.environment.is_empty())
            .then_some(self.environment.as_str())
    }
    fn branch_scope(&self) -> Result<Scope, String> {
        let mut scope = Scope::new(&self.active, self.settings().clone()).with_scratch(&self.fresh);
        if let Some(location) = self.location() {
            let folder = Folder::from_fleet(
                &self.store.meta.fleet,
                location,
                self.installation_id(),
                |host| {
                    self.link
                        .computers
                        .get(host)
                        .is_some_and(|peer| peer.online && peer.repositories)
                },
            )?;
            scope = scope.with_folder(folder, &self.repos.prefs);
        }
        scope.runs = self.repos.choices.get(&self.active).cloned();
        Ok(scope)
    }

    /// Cursor movement and stream events can redraw the shell repeatedly.
    /// Compare borrowed settings first so large instructions, repeated runs
    /// and their provider-specific options are only cloned when they change.
    fn current_scope(&self, scope: &Scope) -> bool {
        if scope.draft != self.active
            || &scope.settings != self.settings()
            || scope.location() != self.location()
            || scope.runs.as_ref() != self.repos.choices.get(&self.active)
            || scope.choice.branch.as_deref()
                != self
                    .fresh
                    .extra
                    .get("branch")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            || scope.choice.worktree != self.fresh.extra.get("worktree").and_then(Value::as_bool)
        {
            return false;
        }
        let Some(folder) = &scope.folder else {
            return true;
        };
        let local = self.installation_id() == Some(&folder.host);
        let available = !folder.location.path.is_empty()
            && (local
                || self
                    .link
                    .computers
                    .get(&folder.host)
                    .is_some_and(|p| p.online && p.repositories));
        let default = self.repos.prefs["worktreeFolders"]
            .as_array()
            .is_some_and(|keys| keys.iter().any(|k| k == &folder.key));
        folder.local == local && folder.available == available && scope.default_worktree == default
    }
    fn validate_start(&self, scope: &Scope, input: &Submission) -> Result<(), String> {
        if !self.ready || self.sync.closing {
            return Err("Workspace unavailable.".into());
        }
        if let Some(reason) = &self.sync.fault {
            return Err(reason.clone());
        }
        scope.validate(&self.store.meta.fleet, |s| {
            let id = s.connection_id.as_deref().ok_or("Choose an account.")?;
            if let Some(reason) = self.reason(id) {
                return Err(reason);
            }
            input.validate(s)
        })
    }
    fn compare_model(&self, s: &Settings, reply: Option<&domain::Message>) -> String {
        if let Some(name) = reply
            .map(|m| m.string("modelName"))
            .filter(|s| !s.is_empty())
        {
            return name.to_string();
        }
        s.connection_id
            .as_ref()
            .and_then(|id| self.store.models.get(id))
            .and_then(|list| list.iter().find(|item| item["id"] == s.model))
            .and_then(|model| model["name"].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if s.model.is_empty() {
                "CLI default"
            } else {
                &s.model
            })
            .to_string()
    }
    pub(super) fn comparison_grid(&self) -> Option<&Comparison> {
        if self.page != Page::Chats
            || self.workflow_mode()
            || self.repos.single.as_deref() == Some(&self.active)
        {
            return None;
        }
        self.repos
            .index
            .of(&self.active)
            .filter(|c| c.lead() == self.active)
    }
    pub(super) fn removal_runs(&self, id: &str) -> Vec<(String, String)> {
        self.repos
            .index
            .of(id)
            .map(|cmp| {
                cmp.ids()
                    .enumerate()
                    .map(|(i, member)| {
                        let label = self
                            .store
                            .get(member)
                            .map(|chat| {
                                let model = self.compare_model(
                                    &chat.settings,
                                    chat.messages.get(1).map(AsRef::as_ref),
                                );
                                let place = chat.get("worktree")["branch"]
                                    .as_str()
                                    .unwrap_or(&chat.title);
                                format!("{}. {model} · {place}", i + 1)
                            })
                            .unwrap_or_else(|| format!("{}. Missing chat", i + 1));
                        (member.to_owned(), label)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    pub(super) fn update_comparisons(&mut self) {
        if Weak::ptr_eq(&self.repos.meta, &Arc::downgrade(&self.store.meta)) {
            return;
        }
        self.repos.meta = Arc::downgrade(&self.store.meta);
        match ComparisonIndex::read(&self.store.meta) {
            Ok(index) => self.repos.index = index,
            Err(error) => {
                self.repos.index = Default::default();
                self.warning = Some(error);
            }
        }
    }
}

impl Studio {
    pub(super) fn regroup_worktree_preferences(
        &mut self,
        change: &domain::accounts::ComputerChange,
        cx: &mut Context<Self>,
    ) {
        let repositories = &mut self.ws_mut().repos;
        if change.worktrees(&mut repositories.prefs) {
            repositories.edits = true;
            self.persist_worktree_preferences(cx);
        }
    }
    fn persist_worktree_preferences(&mut self, cx: &mut Context<Self>) {
        let ws = self.ws();
        let write = device_prefs::Store::device().write(PREFERENCE, ws.repos.prefs.clone());
        let instance = ws.repos.view.entity_id();
        cx.spawn(async move |weak, app| {
            if let Err(error) = write.await {
                let _ = weak.update(app, |s, cx| {
                    if s.ws().repos.view.entity_id() == instance {
                        s.warn(error, cx)
                    }
                });
            }
        })
        .detach();
    }
    pub(super) fn sync_repository(&mut self, cx: &mut Context<Self>) {
        if !self.ws().ready {
            return;
        }
        let ws = self.ws_mut();
        let meta_changed = !Weak::ptr_eq(&ws.repos.meta, &Arc::downgrade(&ws.store.meta));
        ws.update_comparisons();
        if !ws.repos.read {
            ws.repos.read = true;
            let instance = ws.repos.view.entity_id();
            let read = device_prefs::Store::device().read(PREFERENCE);
            cx.spawn(async move |weak, app| {
                let result = read.await;
                let _ = weak.update(app, |s, cx| {
                    let bridge = &mut s.ws_mut().repos;
                    if bridge.view.entity_id() != instance || bridge.edits {
                        return;
                    }
                    match result {
                        Ok(Some(value)) if value["worktreeFolders"].is_array() => {
                            bridge.prefs = value;
                            cx.notify()
                        }
                        Ok(_) => {}
                        Err(error) => s.warn(error, cx),
                    }
                });
            })
            .detach();
        }
        let available = ws.page == Page::Chats
            && ws.selected().is_none()
            && !ws.active.is_empty()
            && ws.fresh.settings.is_some()
            && !ws.workflow_mode();
        if available || ws.repos.view.read(cx).scope().is_some() {
            ws.repos.view.update(cx, |r, cx| {
                if !available {
                    r.configure(None, cx)
                } else if meta_changed || r.scope().is_none_or(|scope| !ws.current_scope(scope)) {
                    r.configure(ws.branch_scope().ok(), cx)
                }
                if r.scope().is_some_and(|s| s.runs.is_some()) {
                    r.set_names(&ws.store.meta, |s| ws.compare_model(s, None), cx);
                }
            });
        }
        let active = ws
            .comparison_grid()
            .map(|cmp| (cmp.id.clone(), cmp.at.clone()));
        if active != ws.repos.active {
            ws.repos.active = active;
            let members = ws
                .comparison_grid()
                .map(|cmp| cmp.ids().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default();
            for chat in members {
                self.hydrate(chat, cx);
            }
        }
    }

    pub(super) fn comparison_visible(&self, id: &str) -> bool {
        self.ws()
            .comparison_grid()
            .is_some_and(|c| c.ids().any(|member| member == id))
    }
    pub(super) fn select_comparison(&mut self, id: &str, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.repos.single.take().is_some() {
            cx.notify()
        }
        if let Some(cmp) = ws.repos.index.of(id)
            && cmp.lead() != id
        {
            ws.repos.single = Some(id.to_owned());
        }
    }
    pub(super) fn comparison_view(
        &self,
        bodies: Vec<(String, AnyElement)>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ws = self.ws();
        let comparison = ws.comparison_grid()?;
        let view = ComparisonView::new(
            comparison,
            &ws.store.meta.fleet,
            ws.installation_id(),
            |id| ws.store.get(id),
        )
        .names(ws.store.meta.list("accountColors"), |s, m| {
            ws.compare_model(s, m)
        });
        Some(
            ws.repos
                .view
                .update(cx, |r, cx| r.comparison(view, bodies, w, cx)),
        )
    }

    /// Return true for handled repository sends and blocked duplicate submissions.
    /// Other new chats continue through the ordinary single-turn path.
    pub(super) fn prepare_repository(
        &mut self,
        input: &Submission,
        options: &RunOptions,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws();
        if ws.selected().is_some() || ws.workflow_mode() {
            return false;
        }
        if ws.repos.pending.contains_key(&ws.active) {
            return true;
        }
        let mut scope = match ws.branch_scope() {
            Ok(s) => s,
            Err(e) => {
                self.warn(e, cx);
                return true;
            }
        };
        if scope.runs.is_none()
            && scope.choice.branch.is_none()
            && !scope.choice.worktree.unwrap_or(scope.default_worktree)
        {
            return false;
        }
        if let Some(folder) = scope.folder.as_ref() {
            if !folder.location.path.is_empty() && !folder.available {
                self.warn("The folder's computer is unavailable.", cx);
                return true;
            }
            scope.working = folder.working(ws.store.chats());
        }
        if let Err(reason) = ws.validate_start(&scope, input) {
            self.warn(reason, cx);
            return true;
        }
        let start = Start::new(&scope, &input.text);
        let id = scope.draft.clone();
        let pending = StartContext {
            draft_stamp: ws.drafts.get(&ws.key()).map(|draft| draft.updated_at),
            scope,
            input: input.clone(),
            options: options.clone(),
        };
        self.ws_mut().repos.pending.insert(id.clone(), pending);
        if let Err(e) = self
            .ws()
            .repos
            .view
            .update(cx, |r, cx| r.prepare(start, cx))
        {
            self.ws_mut().repos.pending.remove(&id);
            self.warn(e, cx);
        }
        self.flush(w, cx);
        true
    }

    fn repository_event(&mut self, event: &Event, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Request {
                ticket,
                command,
                args,
                ..
            } => {
                let ticket = *ticket;
                let remove = !self.ws().repos.dialog_locks.is_empty()
                    && match self.ws().repos.view.read(cx).current_dialog() {
                        Some(model::DialogKind::Worktree(tree)) => {
                            *command == "manage_repository"
                                && args["request"]["op"] == "remove"
                                && args["request"]["id"] == tree.id
                        }
                        Some(model::DialogKind::Comparison(trees)) => {
                            *command == "remove_comparison_worktrees"
                                && args["comparisonId"] == trees.id
                        }
                        _ => false,
                    };
                self.request(command, args.clone(), w, cx, move |s, reply, _, cx| {
                    if remove {
                        let bridge = &mut s.ws_mut().repos;
                        for id in bridge.dialog_locks.drain(..) {
                            bridge.locked.remove(&id);
                        }
                    }
                    s.answer_repo(ticket, reply, cx)
                });
            }
            Event::ChooseFolder { ticket } => self.pick_worktree_folder(*ticket, cx),
            Event::Release { ticket, chats } => {
                self.release_trees(AfterRelease::Confirm(*ticket), chats.clone(), w, cx)
            }
            Event::Cancelled { draft, reason } => {
                self.ws_mut().repos.pending.remove(draft);
                if let Some(error) = reason {
                    self.warn(error.clone(), cx)
                }
            }
            Event::Changed {
                draft,
                choice,
                runs,
                remember,
            } => {
                if self.ws().active != *draft || self.ws().selected().is_some() {
                    return;
                }
                let ws = self.ws_mut();
                choice.write(&mut ws.fresh);
                if let Some(runs) = runs {
                    ws.repos.choices.insert(draft.clone(), runs.clone());
                } else {
                    ws.repos.choices.remove(draft);
                }
                if *remember && let Some(loc) = &ws.fresh.location {
                    ws.repos.edits = true;
                    choice.remember(loc, &mut ws.repos.prefs);
                    self.persist_worktree_preferences(cx);
                }
                self.capture_draft(cx);
                self.schedule_save(w, cx);
                if !self.ws().repos.view.read(cx).overlay_visible() {
                    self.focus(w, cx)
                }
            }
            Event::Prepared { draft, plan } => {
                let pending = self.ws_mut().repos.pending.remove(draft);
                let result = pending
                    .ok_or("The draft changed.".into())
                    .and_then(|p| self.bind_repository(p, plan, w, cx));
                if let Err(reason) = result {
                    self.ws().repos.view.update(cx, |r, cx| r.unbound(plan, cx));
                    self.warn(reason, cx);
                }
            }
            Event::OpenChat(id) => {
                if self.ws().store.get(id).is_some() {
                    self.select_chat(id, w, cx);
                    self.ws_mut().repos.single = Some(id.clone());
                }
            }
            Event::StartNow(id) => self.start_waiting(id, w, cx),
            Event::Pick { comparison, chat } => {
                self.edit_comparison(comparison, w, cx, |c| c.picked(chat.as_deref(), millis()))
            }
            Event::Applied { comparison, .. } => self.edit_comparison(comparison, w, cx, |c| {
                c.applied(millis());
                Ok(())
            }),
            Event::Removed { comparison } => self.edit_comparison(comparison, w, cx, |c| {
                c.removed(millis());
                Ok(())
            }),
            Event::WorktreeRemoved { .. } => self.flush(w, cx),
            Event::Delete { chat } => self.finish_deletion(std::slice::from_ref(chat), None, w, cx),
            Event::Flash(reason) => self.warn(reason.clone(), cx),
            Event::Overlay(_) => {}
        }
        cx.notify();
    }

    fn answer_repo(&mut self, ticket: Ticket, result: Reply, cx: &mut Context<Self>) {
        if self
            .ws()
            .repos
            .view
            .update(cx, |r, cx| r.complete(ticket, result, cx))
        {
            cx.notify()
        }
    }

    #[cfg(target_family = "wasm")]
    fn pick_worktree_folder(&mut self, ticket: Ticket, cx: &mut Context<Self>) {
        self.answer_repo(
            ticket,
            Err("Choose a worktree folder on the desktop.".into()),
            cx,
        )
    }
    #[cfg(not(target_family = "wasm"))]
    fn pick_worktree_folder(&mut self, ticket: Ticket, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(_host) = ws.native.as_ref() else {
            return self.answer_repo(ticket, Err("Host unavailable.".into()), cx);
        };
        let instance = ws.repos.view.entity_id();
        #[cfg(windows)]
        let receiver = _host.window.shell.pick_folder();
        #[cfg(not(windows))]
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose worktree folder".into()),
        });
        cx.spawn(async move |weak, app| {
            #[cfg(windows)]
            let selected = app
                .background_executor()
                .spawn(async move {
                    receiver
                        .recv()
                        .map_err(|_| "Folder picker closed.".to_string())?
                })
                .await;
            #[cfg(not(windows))]
            let selected = match picker.await {
                Ok(Ok(paths)) => Ok(paths.unwrap_or_default()),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err("Folder picker closed.".to_string()),
            };
            let result = selected.and_then(worktree_selection);
            let _ = weak.update(app, |s, cx| {
                if s.ws().repos.view.entity_id() == instance {
                    s.answer_repo(ticket, result, cx)
                }
            });
        })
        .detach();
    }

    fn bind_repository(
        &mut self,
        pending: StartContext,
        plan: &Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ws = self.ws();
        let StartContext {
            draft_stamp,
            input,
            scope,
            options,
        } = pending;
        ws.validate_start(&scope, &input)?;
        let key = format!("scratch:{}", scope.draft);
        // The submitted text can be trimmed or expanded by a slash command.
        // Compare the source draft, including same-text mention changes.
        let unchanged = ws.drafts.get(&key).map(|draft| draft.updated_at) == draft_stamp
            && ws
                .attachments
                .get(&key)
                .map(Vec::as_slice)
                .unwrap_or_default()
                == input.images;
        let select = unchanged && ws.active == scope.draft && ws.page == Page::Chats;
        let lead = plan.chats.first().ok_or("No new chat.")?.id.clone();
        let runs = bind(&mut self.ws_mut().store, plan, &input, options, millis())?;
        self.ws_mut().update_comparisons();
        if unchanged {
            self.ws_mut().repos.choices.remove(&scope.draft);
            self.consume(&key, w, cx);
        }
        if select {
            self.select_chat(&lead, w, cx);
        }
        for run in runs {
            let new = run.chat.id == lead;
            self.start_send(run, new, w, cx);
        }
        Ok(())
    }

    fn edit_comparison(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Comparison) -> Result<(), String>,
    ) {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let result = ws
            .repos
            .index
            .get(id)
            .cloned()
            .ok_or("Comparison unavailable.".to_owned())
            .and_then(|mut cmp| {
                change(&mut cmp)?;
                cmp.save(ws.store.meta_mut())
            });
        match result {
            Err(error) => self.warn(error, cx),
            Ok(()) => {
                ws.update_comparisons();
                self.flush(w, cx)
            }
        }
    }
    fn start_waiting(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.store.get(id).is_some_and(model::waiting)
            || ws.repos.locked(id)
            || ws.repos.index.of(id).is_none_or(|c| c.removed.is_some())
        {
            return;
        }
        if ws.store.is_light(id) {
            self.hydrate(id.to_owned(), cx);
            self.warn("Loading saved work.", cx);
            return;
        }
        if let Err(e) = self.check_send(id) {
            self.warn(e, cx);
            return;
        }
        let options = ws.flow_options(id, cx);
        match self.ws_mut().store.start(id, None, options, millis()) {
            Ok(run) => self.start_send(run, false, w, cx),
            Err(error) => self.warn(error, cx),
        }
    }

    /// Call after the owner's terminal state was saved. On incoming sync,
    /// call only on running -> idle transitions, never while loading history.
    pub(super) fn advance_comparison(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let Some(cmp) = ws.repos.index.of(id) else {
            return;
        };
        if ws.repos.deleting.contains(&cmp.id) {
            if !cmp.running(|id| ws.store.get(id)) {
                let members = cmp.ids().map(str::to_string).collect();
                let cmp = cmp.id.clone();
                ws.repos.deleting.remove(&cmp);
                self.release_trees(AfterRelease::Delete(cmp), members, w, cx);
            }
        } else if let Some(next) = cmp.next(
            |id| ws.store.get(id),
            |chat| {
                chat.settings
                    .connection_id
                    .as_deref()
                    .is_some_and(|id| ws.local(id))
            },
        ) {
            let next = next.id.clone();
            self.start_waiting(&next, w, cx);
        }
    }

    pub(super) fn copy_comparison_title(&mut self, id: &str) {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let Some(cmp) = ws.repos.index.of(id).filter(|cmp| cmp.lead() == id) else {
            return;
        };
        let Some(lead) = ws.store.snapshot(id) else {
            return;
        };
        for member in cmp.ids().skip(1) {
            if ws
                .store
                .get(member)
                .is_some_and(|c| c.string("titleStatus") == "pending")
                && let Some(chat) = ws.store.edit(member)
            {
                cmp.copy_title(&lead, chat);
            }
        }
    }

    pub(super) fn archive_comparison(
        &mut self,
        id: &str,
        snooze: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let Some(cmp) = ws.repos.index.of(id) else {
            return false;
        };
        if cmp.ids().any(|member| {
            ws.store.get(member).is_some_and(|c| c.running().is_some())
                || ws.repos.locked(member)
                || ws.owned_by_flow(member, cx)
        }) {
            self.warn("A comparison run is busy.", cx);
            return true;
        }
        let moved = ws
            .store
            .get(cmp.lead())
            .is_some_and(|chat| !chat.archived());
        let selected = moved && cmp.ids().any(|chat| chat == ws.active);
        let location = cmp.location.clone();
        let next = selected
            .then(|| ws.next_in_folder(cmp.lead(), location.as_ref(), cx))
            .flatten()
            .filter(|id| !cmp.ids().any(|member| member == id));
        let members = cmp.ids().map(str::to_owned).collect::<Vec<_>>();
        let now = millis();
        if snooze {
            ws.store.set_snooze(cmp.lead(), Some(now));
        }
        for id in &members {
            if let Some(chat) = ws.store.edit(id) {
                if moved {
                    chat.extra.insert("archived".into(), json!(true));
                    chat.updated_at = domain::iso(now);
                }
                studio_usage::hold_continue(chat);
            }
        }
        if moved {
            for id in members {
                self.release_parked(&id, true, w, cx);
            }
        }
        self.dismiss_panel(w, cx);
        if selected {
            let drawer = self.drawer;
            let page = self.ws().page;
            if let Some(next) = next {
                self.select_chat(&next, w, cx)
            } else if let Some(location) = location {
                self.new_at(location, w, cx)
            } else {
                self.new_chat(None, w, cx)
            }
            self.drawer = drawer;
            self.ws_mut().page = page;
        }
        self.observe_alerts(w, cx);
        self.check_limits(w, cx);
        self.flush(w, cx);
        cx.notify();
        true
    }

    /// After a successful receive, pass the previous snapshot for each removed
    /// chat. Only the owning desktop cleans up. Dirty trees are kept.
    pub(super) fn drop_repository_chat(&mut self, chat: &Conversation, cx: &mut Context<Self>) {
        let ws = self.ws();
        ws.repos.view.update(cx, |r, cx| {
            r.drop_deleted(
                chat,
                ws.store.chats(),
                &ws.store.meta.fleet,
                ws.installation_id(),
                cx,
            )
        });
    }

    /// Return true when the repository workflow handles this removal.
    /// Ordinary chats and shared forks fall through to the usual delete path.
    pub(super) fn remove_worktree(
        &mut self,
        id: &str,
        delete: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws_mut();
        ws.update_comparisons();
        if ws.repos.locked(id) && !ws.repos.pending.contains_key(id) {
            return true;
        }
        if delete && let Some(cmp) = ws.repos.index.of(id).cloned() {
            self.dismiss_panel(w, cx);
            self.delete_comparison(cmp, w, cx);
            return true;
        }
        let Some(chat) = ws.store.get(id) else {
            if delete && ws.repos.pending.remove(id).is_some() {
                ws.repos.view.update(cx, |r, cx| r.cancel(id, cx));
            }
            ws.repos.choices.remove(id);
            return false;
        };
        let result = ws
            .repos
            .view
            .update(cx, |r, cx| r.inspect(chat, ws.store.chats(), delete, cx));
        match result {
            Ok(false) => false,
            Ok(true) => {
                self.dismiss_panel(w, cx);
                true
            }
            Err(reason) => {
                self.warn(reason, cx);
                true
            }
        }
    }

    fn delete_comparison(&mut self, cmp: Comparison, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if cmp
            .ids()
            .any(|id| ws.repos.locked(id) || ws.revisions.locked(id))
        {
            self.warn("A comparison run is busy.", cx);
            return;
        }
        let active = cmp
            .ids()
            .filter_map(|id| ws.store.get(id)?.active_run().map(str::to_owned))
            .collect::<Vec<_>>();
        if active.is_empty() {
            self.release_trees(
                AfterRelease::Delete(cmp.id.clone()),
                cmp.ids().map(str::to_owned).collect(),
                w,
                cx,
            );
            return;
        }
        if active.iter().any(|run| !ws.running.contains_key(run)) {
            self.warn("Stop the comparison on the computer running it.", cx);
            return;
        }
        ws.repos.deleting.insert(cmp.id.clone());
        for run in active {
            let Some(task) = self.ws_mut().running.get_mut(&run) else {
                continue;
            };
            if task.stopping {
                continue;
            }
            task.stopping = true;
            let group = cmp.id.clone();
            if task.remote {
                if let Err(error) = self
                    .ws()
                    .link
                    .send(studio_bridge::Command::Cancel(run.clone()))
                {
                    self.cancel_delete_failed(&group, &run, error, cx);
                    return;
                }
            } else {
                self.request(
                    "cancel_run",
                    json!({"runId":run}),
                    w,
                    cx,
                    move |s, answer, _, cx| {
                        if let Err(error) = answer {
                            s.cancel_delete_failed(&group, &run, error, cx);
                        }
                    },
                );
            }
        }
    }
    pub(super) fn remote_cancel_failed(
        &mut self,
        run: &str,
        error: String,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if let Some(task) = ws.running.get_mut(run) {
            let Some(chat) = ws.store.owner(run) else {
                return;
            };
            if !task.remote
                || !task.stopping
                || ws.store.get(chat).and_then(|row| row.active_run()) != Some(run)
            {
                return;
            }
            task.stopping = false;
            if let Some(group) = ws.repos.index.of(chat) {
                ws.repos.deleting.remove(&group.id);
            }
        }
        self.warn(error, cx);
    }
    fn cancel_delete_failed(
        &mut self,
        group: &str,
        run: &str,
        error: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(task) = self.ws_mut().running.get_mut(run) {
            task.stopping = false;
            self.ws_mut().repos.deleting.remove(group);
            self.warn(error, cx);
        }
    }

    fn release_trees(
        &mut self,
        next: AfterRelease,
        chats: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let target = match &next {
            AfterRelease::Delete(id) => Some(ReleaseTarget::Comparison(id.clone())),
            AfterRelease::Confirm(_) => match ws.repos.view.read(cx).current_dialog() {
                Some(model::DialogKind::Worktree(tree)) => Some(ReleaseTarget::Worktree(
                    tree.id.clone(),
                    tree.environment.clone(),
                )),
                Some(model::DialogKind::Comparison(trees)) => {
                    Some(ReleaseTarget::Comparison(trees.id.clone()))
                }
                _ => None,
            },
        };
        let Some(target) = target else {
            return self.release_failed(next, "Worktree unavailable.".into(), cx);
        };
        let closed = matches!(next, AfterRelease::Delete(_));
        let identities = chats
            .iter()
            .filter_map(|id| {
                let chat = ws.store.get(id)?;
                Some((
                    id.clone(),
                    (chat.settings.connection_id.clone(), chat.location.clone()),
                ))
            })
            .collect::<HashMap<_, _>>();
        let mut release = Release {
            next,
            chats,
            pending: 0,
            identities,
            target,
            error: None,
        };
        let result = release.check(&ws.store, &ws.repos.index).and_then(|_| {
            if release
                .chats
                .iter()
                .any(|id| ws.repos.locked(id) || ws.revisions.locked(id))
            {
                Err("A worktree is in use.".into())
            } else {
                Ok(())
            }
        });
        if let Err(error) = result {
            return self.release_failed(release.next, error, cx);
        }
        ws.repos.locked.extend(release.chats.iter().cloned());
        let calls = release
            .identities
            .iter()
            .filter_map(|(id, (conn, _))| {
                Some(json!({"conversationId":id,"connectionId":conn.as_ref()?,"closed":closed}))
            })
            .collect::<Vec<_>>();
        let key = new_id();
        release.pending = calls.len();
        ws.repos.releases.insert(key.clone(), release);
        if calls.is_empty() {
            self.released(&key, Ok(Value::Null), w, cx);
            return;
        }
        for args in calls {
            let key = key.clone();
            self.request(
                "release_conversation",
                args,
                w,
                cx,
                move |s, reply, w, cx| s.released(&key, reply, w, cx),
            );
        }
    }

    fn released(&mut self, key: &str, reply: Reply, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let Some(release) = ws.repos.releases.get_mut(key) else {
            return;
        };
        if let Err(error) = reply {
            release.error.get_or_insert(error);
        }
        release.pending = release.pending.saturating_sub(1);
        if release.pending > 0 {
            return;
        }
        if let Some(error) = release.error.take() {
            self.finish_release(key, Err(error), w, cx);
            return;
        }
        if let Err(error) = release.check(&ws.store, &ws.repos.index) {
            self.finish_release(key, Err(error), w, cx);
            return;
        }
        if matches!(release.next, AfterRelease::Confirm(_)) {
            for chat in &release.chats {
                if let Some(chat) = ws.store.edit(chat) {
                    model::clear_prompt_cache(chat);
                }
            }
        }
        let key = key.to_owned();
        self.after_save(
            w,
            cx,
            Box::new(move |s, reply, w, cx| s.finish_release(&key, reply, w, cx)),
        );
    }
    fn finish_release(&mut self, key: &str, reply: Reply, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.update_comparisons();
        let Some(release) = ws.repos.releases.remove(key) else {
            return;
        };
        let result = reply.and_then(|_| release.check(&ws.store, &ws.repos.index));
        if let Err(error) = result {
            for id in release.chats {
                ws.repos.locked.remove(&id);
            }
            return self.release_failed(release.next, error, cx);
        }
        match release.next {
            AfterRelease::Confirm(ticket) => {
                ws.repos.dialog_locks = release.chats;
                self.answer_repo(ticket, Ok(Value::Null), cx)
            }
            AfterRelease::Delete(group) => {
                for id in &release.chats {
                    ws.repos.locked.remove(id);
                }
                if let Some(cmp) = ws.repos.index.get(&group).cloned() {
                    self.finish_deletion(&release.chats, Some(cmp), w, cx)
                }
            }
        }
    }
    fn release_failed(&mut self, next: AfterRelease, error: String, cx: &mut Context<Self>) {
        match next {
            AfterRelease::Confirm(ticket) => self.answer_repo(ticket, Err(error), cx),
            AfterRelease::Delete(_) => self.warn(error, cx),
        }
    }
    fn finish_deletion(
        &mut self,
        chats: &[String],
        cmp: Option<Comparison>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if chats
            .iter()
            .filter_map(|id| ws.store.get(id))
            .any(|chat| chat.running().is_some())
        {
            self.warn("Stop the replies before deleting.", cx);
            return;
        }
        let selected = chats.contains(&ws.active);
        for id in chats {
            if ws.store.get(id).is_some()
                && let Err(error) = ws.store.remove(id)
            {
                self.warn(error, cx);
                return;
            }
            ws.cancel_name(id);
            let key = format!("chat:{id}");
            ws.drafts.set(&key, String::new(), None, millis());
            ws.attachments.remove(&key);
            ws.views.remove(id);
            ws.forget_search_result(id);
            ws.track_limit(id);
        }
        if let Some(cmp) = &cmp {
            Comparison::delete(ws.store.meta_mut(), &cmp.id);
            ws.update_comparisons();
        }
        if selected {
            ws.active.clear();
            self.new_chat(None, w, cx);
        }
        self.observe_alerts(w, cx);
        self.reconcile_interviews(w, cx);
        self.flush(w, cx);
        if let Some(cmp) = cmp {
            self.after_save(
                w,
                cx,
                Box::new(move |s, reply, _, cx| {
                    if let Err(error) = reply {
                        return s.warn(error, cx);
                    }
                    let ws = s.ws();
                    if cmp.ids().any(|id| ws.store.get(id).is_some())
                        || ws.repos.index.get(&cmp.id).is_some()
                    {
                        return;
                    }
                    ws.repos.view.update(cx, |r, cx| {
                        r.forget_comparison(&cmp, &ws.store.meta.fleet, ws.installation_id(), cx)
                    });
                }),
            );
        }
    }
}

impl Release {
    /// Do not act on stale dialog data. The set of owners, their accounts
    /// and their execution paths must still match when every CLI is idle.
    fn check(&self, store: &Store, index: &ComparisonIndex) -> Result<(), String> {
        let stale = "The worktree changed. Check again.";
        if self.chats.is_empty() {
            return Err(stale.into());
        }
        for id in &self.chats {
            let Some(chat) = store.get(id) else {
                if self.identities.contains_key(id) {
                    return Err(stale.into());
                }
                continue;
            };
            let (account, location) = self.identities.get(id).ok_or(stale)?;
            if chat.settings.connection_id != *account || chat.location != *location {
                return Err(stale.into());
            }
            if chat.running().is_some() {
                return Err("A reply is running in it.".into());
            }
            if matches!(self.next, AfterRelease::Confirm(_))
                && store.queue(id).any(|q| !q.flag("held"))
            {
                return Err("A reply is queued in it.".into());
            }
        }
        match &self.target {
            ReleaseTarget::Worktree(tree, environment) => {
                let owners = store
                    .chats()
                    .filter(|c| c.get("worktree")["id"] == *tree)
                    .collect::<Vec<_>>();
                if self.identities.len() != self.chats.len()
                    || owners.len() != self.identities.len()
                    || owners.into_iter().any(|c| {
                        !self.identities.contains_key(&c.id)
                            || c.location
                                .as_ref()
                                .is_none_or(|l| l.environment_id != *environment)
                    })
                {
                    return Err(stale.into());
                }
            }
            ReleaseTarget::Comparison(group) => {
                let cmp = index.get(group).ok_or(stale)?;
                if !cmp.ids().eq(self.chats.iter().map(String::as_str)) {
                    return Err(stale.into());
                }
            }
        }
        Ok(())
    }
}

/// Validate all choices before inserting any chat. Starting a reply here only
/// changes the domain store. The window dispatches it after persistence.
fn bind(
    store: &mut Store,
    plan: &Plan,
    input: &Submission,
    options: RunOptions,
    now: u64,
) -> Result<Vec<Dispatch>, String> {
    if plan.chats.is_empty() || !plan.chats[0].start {
        return Err("No starting run.".into());
    }
    let mut ids = HashSet::new();
    for chat in &plan.chats {
        if store.get(&chat.id).is_some() || !ids.insert(&chat.id) {
            return Err("Duplicate chat.".into());
        }
        store
            .meta
            .fleet
            .validate_selection(&chat.settings, chat.location.as_ref())?;
        input.validate(&chat.settings)?;
        chat.chat(now).validate()?;
    }
    if let Some(comparison) = &plan.comparison {
        if !comparison
            .ids()
            .eq(plan.chats.iter().map(|c| c.id.as_str()))
            || store
                .meta
                .list("comparisons")
                .iter()
                .any(|c| c["id"] == comparison.id)
        {
            return Err("Invalid comparison.".into());
        }
        comparison.save(store.meta_mut())?;
    }
    let mut runs = Vec::<Dispatch>::new();
    let mut inserted = vec![];
    let mut lead = None::<String>;
    let mut create = || -> Result<(), String> {
        for (index, planned) in plan.chats.iter().enumerate() {
            let mut chat = planned.chat(now);
            let mut input = input.clone();
            planned.move_mentions(plan.source.as_ref(), &mut input.mentions);
            let id = &planned.id;
            if index > 0 {
                chat.title = lead.clone().unwrap_or_default();
                chat.extra.insert("titleStatus".into(), json!("pending"));
            }
            let message = if planned.start {
                Some(input)
            } else {
                let mut message = input.message(now);
                if let Some(source) = options.sent_by.label() {
                    message.extra.insert("sentBy".into(), json!(source));
                }
                chat.messages.push(Arc::new(message));
                None
            };
            store.insert(chat)?;
            inserted.push(id);
            if planned.start {
                let run = store.start(id, message, options.clone(), now)?;
                if index == 0 {
                    lead = Some(run.chat.title.clone());
                }
                runs.push(run);
            }
        }
        Ok(())
    };
    if let Err(error) = create() {
        for run in runs {
            store.finish(&run.run_id, Status::Cancelled, None, None, now);
        }
        for id in inserted {
            let _ = store.remove(id);
        }
        if let Some(cmp) = &plan.comparison {
            Comparison::delete(store.meta_mut(), &cmp.id);
        }
        return Err(error);
    }
    Ok(runs)
}

#[cfg(not(target_family = "wasm"))]
fn worktree_selection(paths: Vec<std::path::PathBuf>) -> Reply {
    match paths.as_slice() {
        [] => Ok(Value::Null),
        [path] if path.is_absolute() => path
            .to_str()
            .map(|s| json!(s))
            .ok_or("Invalid folder.".into()),
        _ => Err("Invalid folder.".into()),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn worktree_folder_keeps_spaces_and_distinguishes_cancellation_from_invalid_paths() {
        let root = std::env::temp_dir().join("One folder");
        assert_eq!(super::worktree_selection(vec![]), Ok(Value::Null));
        assert_eq!(
            super::worktree_selection(vec![root.clone()]),
            Ok(json!(root))
        );
        assert!(super::worktree_selection(vec![root.clone(), root]).is_err());
        assert!(super::worktree_selection(vec!["relative".into()]).is_err());
    }
    use super::{AfterRelease, Release, ReleaseTarget, bind};
    use serde_json::{Value, json};
    use std::sync::Arc;
    use studio_domain::{Input, Properties, RunOptions, Settings, Status, Store, new_id};
    use studio_repositories::{ComparisonIndex, Controller, Event, Plan, Runs, Scope, Start};

    fn fixture(serial: bool) -> (Store, Plan, Input) {
        let mut store = Store::default();
        let connection = new_id();
        let environment = new_id();
        let account = new_id();
        let computer = new_id();
        store.meta_mut().fleet=serde_json::from_value(json!({
            "computers":[{"id":computer,"name":"Lab"}],
            "environments":[{"id":environment,"computerId":computer,"name":"PC","platform":"windows"}],
            "accounts":[{"id":account,"name":"A","provider":"codex","purpose":"personal"}],
            "connections":[{"id":connection,"accountId":account,"environmentId":environment,"profile":"isolated"}]
        })).unwrap();
        let settings = Settings {
            connection_id: Some(connection),
            ..Settings::default()
        };
        let mut scope = Scope::new("draft", settings.clone());
        let mut runs = Runs::new(&settings);
        runs.add(&settings);
        runs.one_at_a_time = serial;
        scope.runs = Some(runs);
        let message = Input {
            text: "Find the fruit".to_owned(),
            images: vec![json!({"imageId":new_id(),"type":"image/png"})],
            ..Input::default()
        };
        let mut controller = Controller::default();
        controller
            .prepare_at(Start::new(&scope, &message.text), 10)
            .unwrap();
        let Event::Prepared { plan, .. } = controller.event().unwrap() else {
            panic!("Prepared")
        };
        (store, Arc::unwrap_or_clone(plan), message)
    }

    #[test]
    fn all_members_and_their_input_are_saved_before_a_serial_start() {
        let (mut store, plan, input) = fixture(true);
        let turns = bind(&mut store, &plan, &input, RunOptions::default(), 11).unwrap();
        let cmp = plan.comparison.as_ref().unwrap();
        assert_eq!(turns.len(), 1);
        let patch = store.patch().unwrap();
        assert_eq!(patch.upsert.len(), 2);
        assert_eq!(patch.index.list("comparisons"), &[cmp.json()]);
        let lead = store.get(cmp.lead()).unwrap();
        let follower = store.get(&plan.chats[1].id).unwrap();
        assert_eq!(lead.title, input.text);
        assert_eq!(follower.title, lead.title);
        assert_eq!(follower.string("titleStatus"), "pending");
        assert_eq!(follower.messages.len(), 1);
        assert_eq!(follower.messages[0].list("images"), input.images);
        assert_ne!(lead.messages[0].id, follower.messages[0].id);
        assert!(cmp.next(|id| store.get(id), |_| true).is_none());
        store.finish(&turns[0].run_id, Status::Complete, None, None, 20);
        let next = cmp.next(|id| store.get(id), |_| true).unwrap().id.clone();
        let reply = store.start(&next, None, RunOptions::default(), 23).unwrap();
        assert_eq!(reply.chat.messages.len(), 2);
        assert_eq!(reply.chat.messages[0].text(), input.text);
        assert!(cmp.next(|id| store.get(id), |_| true).is_none());
    }

    #[test]
    fn duplicate_submissions_and_stale_last_accounts_never_create_a_partial_comparison() {
        let (mut store, mut plan, input) = fixture(false);
        let connection = plan.chats[1].settings.connection_id.replace(new_id());
        assert!(bind(&mut store, &plan, &input, RunOptions::default(), 11).is_err());
        assert!(store.order().is_empty() && store.meta.list("comparisons").is_empty());
        plan.chats[1].settings.connection_id = connection;
        let turns = bind(&mut store, &plan, &input, RunOptions::default(), 11).unwrap();
        assert_eq!(turns.len(), 2);
        assert_ne!(turns[0].run_id, turns[1].run_id);
        assert!(bind(&mut store, &plan, &input, RunOptions::default(), 12).is_err());
        assert_eq!(store.order().len(), 2);
        assert_eq!(store.meta.list("comparisons").len(), 1);
    }

    #[test]
    fn a_late_fork_or_identity_change_blocks_removal_after_the_cli_stops() {
        let (mut store, plan, input) = fixture(true);
        let run = bind(&mut store, &plan, &input, RunOptions::default(), 11)
            .unwrap()
            .remove(0);
        let id = run.chat.id.clone();
        let tree = new_id();
        let env = store.meta.fleet.environments[0].id.clone();
        let chat = store.edit(&id).unwrap();
        chat.location = Some(studio_domain::Location {
            environment_id: env.clone(),
            ..Default::default()
        });
        chat.extra.insert("worktree".into(), json!({"id":tree}));
        let release = Release {
            next: AfterRelease::Confirm(1),
            chats: vec![id.clone()],
            pending: 0,
            identities: [(
                id.clone(),
                (chat.settings.connection_id.clone(), chat.location.clone()),
            )]
            .into(),
            target: ReleaseTarget::Worktree(tree, env),
            error: None,
        };
        let index = ComparisonIndex::default();
        assert!(release.check(&store, &index).is_err());
        store.finish(&run.run_id, Status::Cancelled, None, None, 12);
        release.check(&store, &index).unwrap();
        let mut fork = store.get(&id).unwrap().clone();
        fork.id = new_id();
        let other = fork.id.clone();
        store.insert(fork).unwrap();
        assert!(release.check(&store, &index).is_err());
        store
            .edit(&other)
            .unwrap()
            .extra
            .insert("worktree".into(), Value::Null);
        release.check(&store, &index).unwrap();
        store.edit(&id).unwrap().settings.connection_id = Some(new_id());
        assert!(release.check(&store, &index).is_err());
    }
}
