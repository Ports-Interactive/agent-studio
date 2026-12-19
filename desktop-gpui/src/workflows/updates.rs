//! Ordered command receipts and document subscriptions. Open documents are
//! shared with the service. Process document decoding and history off
//! the window thread and drop stale completion tasks when another update wins.
use super::*;
use studio_workflow::Assistant;

enum Projection {
    Definition(Box<WorkflowDefinition>),
    Run(Arc<playback::Data>),
}

impl Workflows {
    pub fn receive(&mut self, update: &WorkflowUpdate, w: &mut Window, cx: &mut Context<Self>) {
        match update {
            WorkflowUpdate::Clear => {
                // Don't flush an old workspace to the new verified session.
                self.pending.clear();
                self.waiting_assistant.clear();
                self.saves.clear();
                self.drafts.clear();
                self.leave(cx);
                self.page = Page::default();
                self.registry = Arc::default();
                self.catalog = Arc::default();
                self.legacy.clear();
                self.watches.clear();
                self.opened.clear();
                self.service_error.clear();
                self.sidebar.update(cx, |s, cx| s.set_query("", w, cx));
                self.refresh_sidebar(cx);
                self.update_runs(cx);
                cx.emit(Event::Closed);
            }
            WorkflowUpdate::Index(index) => {
                self.service_error.clear();
                let known = self.current().is_some();
                self.legacy.retain(|id, _| index.summaries.contains_key(id));
                self.registry = Arc::new(Registry::project(index.clone(), &self.legacy));
                if self.page.visible
                    && known
                    && self.current().is_none()
                    // A removed definition may still have its last opened
                    // draft. Only keep it if this device has unsaved edits.
                    && !self.drafts.get(&self.page.id).is_some_and(|d| d.dirty || d.saving())
                {
                    if self.summary(&self.page.root).is_some() {
                        self.navigate(&self.page.root.clone(), true, w, cx);
                        self.show(cx);
                    } else {
                        self.leave(cx);
                        self.page = Page::default();
                        cx.emit(Event::Closed);
                    }
                }
                if self.page.visible && !self.page.id.is_empty() {
                    if let Some(summary) = self.current() {
                        let owner = registry::root(index, summary).id.clone();
                        if owner != self.page.root {
                            self.page.root = owner;
                            self.show(cx);
                        }
                    }
                    self.redraw(false, cx);
                }
                self.refresh_sidebar(cx);
                self.update_runs(cx);
                self.watch(cx);
            }
            WorkflowUpdate::Opened(open) => {
                if !self.watches.contains(&open.doc.id) {
                    return;
                }
                self.opened.insert(open.doc.id.clone(), open.clone());
                self.decode(open.clone(), w, cx);
            }
            WorkflowUpdate::Error(error) => self.service_error = error.clone(),
            WorkflowUpdate::Response { id, result } => self.receipt(id, result, w, cx),
            WorkflowUpdate::Alert { .. } | WorkflowUpdate::Host { .. } => return,
        }
        cx.notify();
    }
    pub(super) fn refresh_sidebar(&self, cx: &mut Context<Self>) {
        let root = if self.page.visible {
            self.page.root.clone()
        } else {
            String::new()
        };
        self.sidebar
            .update(cx, |s, cx| s.update(self.registry.clone(), root, cx));
    }
    pub(super) fn update_runs(&self, cx: &mut Context<Self>) {
        let now = millis();
        let zone = self.catalog.timezone();
        let mut live = false;
        let options: Vec<_> = self
            .registry
            .runs
            .get(&self.page.root)
            .into_iter()
            .flatten()
            .filter_map(|id| self.summary(id))
            .map(|s| {
                let status = s.status.as_deref().unwrap_or_default();
                let (state, mark) = if s.questions > 0 {
                    ("Waiting for you", "message-circle-question-mark")
                } else {
                    let icon = match status {
                        "running" => "circle-play",
                        "paused" => "circle-pause",
                        "completed" => "circle-check",
                        "failed" => "circle-x",
                        _ => "circle-stop",
                    };
                    (labels::run_status(status), icon)
                };
                live |= s.active();
                let trigger = s
                    .trigger
                    .as_deref()
                    .filter(|&t| t != "manual")
                    .and_then(|kind| {
                        studio_workflow::TRIGGERS
                            .iter()
                            .find_map(|&(id, text)| (kind == id).then_some(text))
                    });
                let duration = s
                    .created_at
                    .as_deref()
                    .filter(|_| s.active() || s.ended_at.is_some())
                    .map(|start| labels::duration(start, s.ended_at.as_deref(), now));
                Choice::new(
                    s.id.clone(),
                    labels::local_time(registry::started(s), now, zone),
                )
                .icon(mark)
                .detail(labels::join([
                    state,
                    duration.as_deref().unwrap_or_default(),
                    trigger.unwrap_or_default(),
                ]))
                .attention(s.questions > 0)
            })
            .collect();
        self.run_picker.set(RunPicker {
            count: options.len(),
            active: live,
            motion: !cx.reduce_motion(),
        });
        self.list
            .update(cx, |p, cx| p.set_options(options, &self.page.id, cx));
    }
    pub(super) fn watch(&mut self, cx: &mut Context<Self>) {
        let mut ids = self
            .registry
            .index
            .summaries
            .values()
            .filter(|s| {
                s.kind == "run"
                    && s.active()
                    && s.background.is_none()
                    && !self.legacy.contains_key(&s.id)
            })
            .map(|s| s.id.clone())
            .collect::<Vec<_>>();
        if self.page.visible && !self.page.root.is_empty() {
            ids.extend([self.page.root.clone(), self.page.id.clone()]);
        }
        ids.sort_unstable();
        ids.dedup();
        if self.watches == ids {
            return;
        }
        self.watches = ids.clone();
        let keep = |id: &String| ids.binary_search(id).is_ok();
        self.opened.retain(|id, _| keep(id));
        self.decoding.retain(|id, _| keep(id));
        self.revisions.retain(|id, _| keep(id));
        cx.emit(Event::Action(WorkflowAction::Watch(ids)))
    }
    pub(super) fn restore_opened(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The service sends changed revisions only. When switching between a
        // run and its definition, both may already be watched.
        let docs = self.opened.values().cloned().collect::<Vec<_>>();
        for open in docs {
            self.decode(open, w, cx)
        }
    }
    fn decode(&mut self, open: Arc<OpenDoc>, w: &mut Window, cx: &mut Context<Self>) {
        let id = open.doc.id.clone();
        let rev = (open.doc.revision, open.seq);
        if self.revisions.get(&id).is_some_and(|v| *v >= rev) {
            return;
        }
        self.revisions.insert(id.clone(), rev);
        let work = cx.background_executor().spawn(async move {
            if open.doc.kind == "definition" {
                open.doc
                    .definition()
                    .map(|body| Projection::Definition(Box::new(body)))
            } else {
                open.doc
                    .run()
                    .map(|run| Projection::Run(Arc::new(playback::Data::new(run, open))))
            }
        });
        let key = id.clone();
        let ui = cx.spawn_in(w, async move |weak, cx| {
            let result = work.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if s.revisions.get(&id) != Some(&rev) {
                    return;
                }
                match result {
                    Ok(Projection::Definition(body)) => {
                        let changed = if let Some(draft) = s.drafts.get_mut(&id) {
                            draft.observe(rev.0, *body)
                        } else {
                            s.drafts.insert(id.clone(), Draft::new(&id, rev.0, *body));
                            true
                        };
                        if changed && id == s.page.id {
                            s.error.clear();
                            s.redraw(false, cx);
                        }
                    }
                    Ok(Projection::Run(data)) => {
                        if s.summary(&id).is_some_and(|r| r.background.is_none()) {
                            s.legacy.insert(id.clone(), data.run.background());
                            s.registry =
                                Arc::new(Registry::project(s.registry.index.clone(), &s.legacy));
                            s.refresh_sidebar(cx);
                            s.watch(cx);
                        }
                        if s.page.visible && id == s.page.id {
                            let first = s.data.is_none();
                            s.error.clear();
                            s.data = Some(data.clone());
                            s.update_playback(data, first, w, cx);
                            s.redraw(first, cx)
                        }
                    }
                    Err(message) => {
                        if id == s.page.id {
                            s.error = message
                        }
                    }
                }
                cx.notify();
            });
        });
        self.decoding.insert(key, ui);
    }
    pub(super) fn redraw(&mut self, refit: bool, cx: &mut Context<Self>) {
        if !self.page.visible {
            return;
        }
        let id = &self.page.id;
        let (graph, editable) = if let Some(draft) = self.drafts.get(id) {
            self.issues = draft.issues();
            if let Pane::Step(node) = &self.page.pane
                && draft.node(node).is_none()
            {
                self.page.pane = Pane::Closed;
                self.fields.dismiss(cx);
                self.fields = Fields::default();
            }
            (
                Graph::definition(
                    &draft.body.graph,
                    &self.issues,
                    &self.catalog,
                    &self.registry.index,
                ),
                true,
            )
        } else if let Some(data) = &self.data {
            (
                Graph::run(&data.run, &self.catalog, &self.registry.index),
                false,
            )
        } else if self.is_draft() {
            let dynamic = self.page.scratch == Some(Kind::Dynamic);
            let card = cards::Card {
                id: "start".into(),
                icon: if dynamic { "orchestrator" } else { "start" }.into(),
                kind: if dynamic { "orchestrator" } else { "start" }.into(),
                title: if dynamic { "Orchestrator" } else { "Manual" }.into(),
                subtitle: if dynamic {
                    let driver = self
                        .page
                        .driver
                        .as_ref()
                        .map_or(self.catalog.default_driver.as_str(), |d| {
                            d.preferred.as_str()
                        });
                    labels::join([
                        self.catalog.computer_name(driver),
                        self.catalog.account_name(self.page.account.as_deref()),
                    ])
                } else {
                    String::new()
                },
                ports: &["out"],
                ..Default::default()
            };
            (
                Graph {
                    lookup: HashMap::from([(card.id.clone(), 0)]),
                    cards: vec![card],
                    ..Default::default()
                },
                false,
            )
        } else {
            return;
        };
        self.surface.update(cx, |s, cx| {
            s.replace(id, graph, editable, self.page.pane.selected(), refit, cx)
        });
    }
    pub(super) fn issue(
        &mut self,
        id: String,
        action: WorkflowAction,
        op: Pending,
        cx: &mut Context<Self>,
    ) {
        self.error.clear();
        self.pending.entry(id).or_default().push_back(op);
        cx.emit(Event::Action(action));
        cx.notify();
    }
    fn receipt(
        &mut self,
        id: &str,
        result: &Result<Value, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(queue) = self.pending.get_mut(id) else {
            return;
        };
        let Some(op) = queue.pop_front() else {
            return;
        };
        if queue.is_empty() {
            self.pending.remove(id);
        }
        if self.modal_busy.as_deref() == Some(id)
            && matches!(
                op,
                Pending::Start | Pending::Command | Pending::Remove(_) | Pending::Note
            )
        {
            self.modal_busy = None;
            if result.is_ok() {
                self.close_dialog(w, cx)
            }
        }
        let saved = matches!(&op, Pending::Save | Pending::Bind(_))
            && self.drafts.get(id).is_some_and(|d| d.saving());
        if saved {
            let draft = self.drafts.get_mut(id).unwrap();
            let receipt = draft.receipt(result);
            let dirty = draft.dirty;
            if self.page.id == id {
                self.redraw(false, cx);
            }
            if let Err(message) = receipt {
                self.run_after_save = None;
                if self.waiting_assistant.remove(id).is_some() || matches!(&op, Pending::Bind(_)) {
                    cx.emit(Event::BindFailed {
                        document_id: id.into(),
                        message,
                    });
                } else if self.page.id != id || !self.page.visible {
                    cx.emit(Event::Flash(message))
                }
                return;
            }
            if self.waiting_assistant.contains_key(id)
                || self.run_after_save.as_deref() == Some(id) && dirty
            {
                self.save(id, cx);
            } else if dirty {
                self.schedule_save(id, 300, cx)
            } else if self.run_after_save.as_deref() == Some(id) {
                self.run_after_save = None;
                self.start(w, cx);
            }
        }
        match op {
            Pending::Bind(binding) => match result {
                Ok(value) if binding.matches(value) => {
                    self.navigate(id, false, w, cx);
                    self.page.chat = binding.conversation_id.clone();
                    self.page.chat_open = self.page.chat.is_some();
                    cx.emit(Event::Bound(binding));
                    self.show(cx);
                }
                _ => {
                    let message = result
                        .as_ref()
                        .err()
                        .cloned()
                        .unwrap_or("Workflow chat changed on another device.".into());
                    cx.emit(Event::BindFailed {
                        document_id: id.into(),
                        message,
                    });
                }
            },
            Pending::Answer(form, ticket) => {
                let _ = form.update(cx, |v, cx| v.settle(&ticket, result.clone(), w, cx));
            }
            Pending::Decision(question) => {
                if self.page.id == id
                    && let Err(message) = result
                {
                    self.playback.deciding.remove(&question);
                    self.error = message.clone();
                }
            }
            Pending::Save => {}
            _ if result.is_err() => {
                if let Err(message) = result {
                    if self.page.visible {
                        self.error = message.clone()
                    } else {
                        cx.emit(Event::Flash(message.clone()))
                    }
                }
            }
            Pending::Remove(chats) => {
                if !chats.is_empty() {
                    cx.emit(Event::DeleteChats(chats))
                }
                self.drafts.remove(id);
                if self.page.root == id {
                    self.hide(cx);
                    self.page = Page::default();
                    cx.emit(Event::Closed)
                } else if self.page.id == id {
                    self.navigate(&self.page.root.clone(), true, w, cx);
                    self.show(cx)
                }
            }
            Pending::Preset => self.open(id, w, cx),
            Pending::Start => {
                self.navigate(id, true, w, cx);
                self.show(cx);
            }
            Pending::Command | Pending::Note => {}
        }
    }
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        let id = self.page.id.clone();
        if let Some(d) = self.drafts.get_mut(&id) {
            d.changed();
            self.redraw(false, cx);
            self.schedule_save(&id, 600, cx);
            cx.notify();
        }
    }
    fn schedule_save(&mut self, id: &str, delay: u64, cx: &mut Context<Self>) {
        let key = id.to_string();
        let timer = cx.background_executor().timer(Duration::from_millis(delay));
        self.saves.insert(
            id.into(),
            cx.spawn(async move |weak, cx| {
                timer.await;
                let _ = weak.update(cx, |s, cx| s.save(&key, cx));
            }),
        );
    }
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        // A rejected save keeps its editable draft but leaves the debounce
        // queue. An explicit retry or orderly close must visit those drafts too.
        let pending = self
            .drafts
            .iter()
            .filter(|(_, d)| d.dirty && !d.saving())
            .map(|(id, _)| id.clone())
            .chain(self.saves.keys().cloned())
            .collect::<HashSet<_>>();
        for id in pending {
            self.save(&id, cx)
        }
    }
    pub(super) fn save(&mut self, id: &str, cx: &mut Context<Self>) {
        self.saves.remove(id);
        let Some(draft) = self.drafts.get_mut(id) else {
            return;
        };
        if draft.saving() {
            return;
        }
        let binding = self.waiting_assistant.remove(id);
        if binding.is_some() {
            if draft
                .body
                .assistant
                .as_ref()
                .is_some_and(|a| self.catalog.chats.contains_key(&a.conversation_id))
            {
                cx.emit(Event::BindFailed {
                    document_id: id.into(),
                    message: "This workflow has a chat already.".into(),
                });
                return;
            }
            draft.changed();
        }
        let Some(mut action) = draft.save(&self.catalog.default_driver, millis()) else {
            return;
        };
        if let WorkflowAction::Save { body, .. } = &mut action {
            body.updated_by = binding::actor(&self.catalog.here);
            if let Some(chat) = binding.as_ref().and_then(|b| b.conversation_id.clone()) {
                body.assistant = Some(Assistant {
                    conversation_id: chat,
                });
            }
        }
        self.issue(
            id.into(),
            action,
            binding.map_or(Pending::Save, Pending::Bind),
            cx,
        );
    }
    pub(super) fn canvas_action(
        &mut self,
        action: surface::Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use surface::Action;
        let id = self.page.id.clone();
        match action {
            Action::Select(selected) => {
                let pane = match selected {
                    None => Pane::Closed,
                    Some(step) if self.drafts.contains_key(&id) => Pane::Step(step),
                    Some(step) if self.data.is_some() => Pane::History(Some(step)),
                    _ => return,
                };
                self.panel(pane, cx);
                return;
            }
            Action::Open(Destination::Chat(chat)) => {
                cx.emit(Event::OpenChat(chat));
                return;
            }
            Action::Open(Destination::Run(id)) => {
                self.open(&id, w, cx);
                return;
            }
            _ => {}
        }
        let Some(draft) = self.drafts.get_mut(&id) else {
            return;
        };
        let mut refit = false;
        let mut focus = None;
        let changed = match action {
            Action::Duplicate(step) => match draft.duplicate(&step) {
                Ok(key) => {
                    focus = Some(key);
                    true
                }
                Err(e) => {
                    cx.emit(Event::Flash(e));
                    return;
                }
            },
            Action::Move(points) => {
                for node in &mut draft.body.graph.nodes {
                    if let Some(at) = points.get(&node.id) {
                        node.position = (*at).into();
                    }
                }
                true
            }
            Action::Connect(from, to) => draft.connect(&from, &to),
            Action::Add { kind, at, from } => {
                let mut agent = self.prefs.agent(None);
                if agent.connection_id != "workflow"
                    && (self.catalog.balancing
                        || self
                            .catalog
                            .account(&agent.connection_id)
                            .is_none_or(|a| a.provider != agent.provider))
                {
                    agent.connection_id.clear();
                }
                let selected = if at.is_some() {
                    None
                } else {
                    self.page.pane.selected()
                };
                match draft.add(kind, at, selected, from.as_ref(), &agent) {
                    Ok(key) => {
                        focus = Some(key);
                        true
                    }
                    Err(e) => {
                        cx.emit(Event::Flash(e));
                        return;
                    }
                }
            }
            Action::Delete { nodes, edges } => draft.remove(
                nodes.iter().map(String::as_str),
                edges.iter().map(String::as_str),
            ),
            Action::Arrange => {
                layout::arrange(&mut draft.body.graph);
                refit = true;
                true
            }
            Action::Fit => {
                self.redraw(true, cx);
                return;
            }
            _ => false,
        };
        if changed {
            self.changed(cx);
            if let Some(key) = focus {
                self.panel(Pane::Step(key.clone()), cx);
                self.surface
                    .update(cx, |s, cx| s.highlight(Some(&key), true, cx));
            } else if refit {
                self.redraw(true, cx);
            }
        }
    }
}
