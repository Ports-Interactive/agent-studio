use super::*;

mod pending;
pub(super) use pending::PendingSubmit;

impl Workspace {
    pub(super) fn settings_at_location(&self, location: &domain::Location) -> Settings {
        self.store
            .meta
            .at_location(self.settings(), location, |id| {
                self.status(id)["installed"] == true
            })
    }
}

impl Studio {
    pub(super) fn open_connections(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().connection_focus = id.to_owned();
        self.visit(Page::Connections, w, cx)
    }

    pub(super) fn leave_unlisted_model(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.selected().is_none() && domain::catalog::unlisted(ws.settings(), ws.model_list()) {
            let mut settings = ws.settings().clone();
            settings.model.clear();
            settings.reasoning.clear();
            self.update_settings(settings, false, w, cx)
        }
    }

    pub(super) fn resume_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Workflow drafts reopen from Workflows, not on the Agent tab.
        let latest = self
            .ws()
            .drafts
            .scratches()
            .filter(|d| {
                d.scratch
                    .as_ref()
                    .is_some_and(|s| !s.extra.contains_key("workflow"))
            })
            .max_by_key(|d| d.updated_at);
        if let Some(draft) = latest {
            let id = draft.id().to_string();
            self.select_chat(&id, w, cx);
        } else {
            self.begin_chat(None, true, w, cx);
        }
    }
    pub(super) fn new_chat(
        &mut self,
        connection: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_chat(connection, false, w, cx);
    }
    fn begin_chat(
        &mut self,
        connection: Option<&str>,
        opening: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fresh = match self.ws().chat_scratch(connection, opening) {
            Ok(fresh) => fresh,
            Err(error) => return self.warn(error, cx),
        };
        self.leave_flows(cx);
        self.activate_selection(new_id(), Some(fresh), w, cx);
        if opening {
            self.await_initial_project();
        } else if connection.is_some() {
            self.ws_mut().pin_balance();
        }
        self.history = false;
    }
    pub(super) fn select_chat(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.open_selection(id, true, w, cx)
    }
    pub(super) fn open_selection(
        &mut self,
        id: &str,
        reveal: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scratch = if self.ws().store.get(id).is_some() {
            None
        } else if let Some(d) = self.ws().scratch_draft(&format!("scratch:{id}")) {
            d.scratch.as_ref().map(|s| self.ws().restore_scratch(s))
        } else {
            return;
        };
        self.open_related_flow(id, scratch.as_ref(), w, cx);
        if reveal {
            self.reveal_selection(id, scratch.as_ref(), cx);
        }
        self.activate_selection(id.to_owned(), scratch, w, cx);
    }
    pub(super) fn activate_selection(
        &mut self,
        id: String,
        fresh: Option<Scratch>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_scroll();
        if !self.ws().active.is_empty() {
            self.capture_draft(cx);
        }
        if self.ws().page == Page::Settings {
            self.leave_appearance(cx);
        }
        self.exit_reports(w, cx);
        self.select_comparison(&id, cx);
        if self.ws().screen_open() {
            self.escape_document(w, cx);
        }
        self.leave_shelf(cx);
        let previous = self.ws().active.clone();
        if previous != id {
            self.select_document_chat(&id);
            self.hide_interviews(cx);
        }
        let settings = self.ws().store.meta.settings();
        let ws = self.ws_mut();
        ws.fresh = fresh.unwrap_or_default();
        ws.fresh.settings.get_or_insert(settings);
        ws.pending_submit = None;
        ws.active = id.clone();
        ws.hydrated.selected(&id);
        #[cfg(target_family = "wasm")]
        ws.viewing(&id);
        ws.media.preview = None;
        ws.select_default();
        ws.activate_balance();
        ws.instructions.close();
        ws.panel = None;
        ws.page = Page::Chats;
        ws.resting = Self::composer_phone(w) && ws.selected().is_some();
        let draft = ws.drafts.text(&ws.key()).to_owned();
        let count = ws.selected().map_or(0, |c| c.messages.len());
        let viewport = ws.views.remove(&id);
        if previous != id {
            let generation = self.look.layout_generation;
            let next = match viewport {
                Some((parked, chat)) => {
                    // GPUI caches heights even after a view has left the tree.
                    // Preserve the fractional anchor in the old first row when
                    // opening it in a different font, zoom or reading width.
                    if parked != generation {
                        chat.scroll.remeasure();
                    }
                    chat
                }
                None => Chat::transcript(count),
            };
            next.reader.reopen();
            let old = std::mem::replace(&mut self.chats[0], next);
            if self.ws().store.get(&previous).is_some() {
                self.ws_mut().views.insert(previous, (generation, old));
            }
            self.watch(0, cx);
            let scope = id.clone();
            let reader = self.chat().reader.clone();
            self.ws().work.history.update(cx, |history, _| {
                history.watch_reading(scope, reader);
            });
        }
        self.drawer = false;
        self.session = self.session.wrapping_add(1);
        self.refresh_rows(false);
        if !self.restore_held(w, cx) {
            self.set_composer(draft, w, cx);
        }
        self.read_alerts(false, w, cx);
        #[cfg(not(target_family = "wasm"))]
        self.window_heartbeat(w);
        self.hydrate(id, cx);
        self.leave_unlisted_model(w, cx);
        let account = self.ws().connection().to_owned();
        if !self.ws().store.models.contains_key(&account) && self.ws().authenticated(&account) {
            self.account_info(account, w, cx);
        }
        self.flush(w, cx);
        self.ws_mut().settle_work(cx);
        cx.notify();
    }
    pub(super) fn set_composer(&mut self, value: String, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().writing.reset(cx);
        let n = value.len();
        self.compose.update(cx, |d, cx| {
            d.set_value(value, w, cx);
            d.set_selected_range(n..n, cx);
        });
        self.setup_composer(w, cx);
        self.update_hint(w, cx);
        self.focus(w, cx);
    }
    pub(super) fn update_hint(&self, w: &mut Window, cx: &mut Context<Self>) {
        let value = self.ws().composer_hint();
        self.compose
            .update(cx, |d, cx| d.set_placeholder(value, w, cx));
    }
    pub(super) fn refresh_rows(&self, send: bool) {
        let count = self.ws().selected().map_or(0, |c| c.messages.len());
        let list = &self.chat().scroll;
        let before = list.item_count();
        if count > before {
            list.splice(before..before, count - before);
        } else if count < before {
            list.splice(count..before, 0);
        }
        if send {
            self.chat().reader.latest();
        }
    }
    pub(super) fn update_settings(
        &mut self,
        settings: Settings,
        account: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        let id = ws.active.clone();
        if ws.revisions.locked(&id) {
            return self.warn("Wait for the history change to finish.", cx);
        }
        if account {
            ws.pin_balance();
        }
        let changed = ws.settings().connection_id != settings.connection_id;
        let changed_model = ws.settings().model != settings.model;
        if ws.workflow_mode()
            && let Some(view) = ws.workflow_view()
        {
            view.update(cx, |v, cx| v.remember(&settings, cx))
        } else {
            settings.remember(&mut ws.store.meta_mut().preferences, account);
        }
        if let Some(chat) = ws.store.edit(&id) {
            chat.settings = settings;
        } else {
            ws.fresh.settings = Some(settings);
        }
        ws.warning = None;
        self.capture_draft(cx);
        self.update_hint(w, cx);
        if changed || changed_model {
            self.reconcile_queues(w, cx);
            self.check_limits(w, cx);
        }
        self.flush(w, cx);
        let id = self.ws().connection().to_owned();
        if self.ws().authenticated(&id) {
            if changed {
                self.account_info(id, w, cx);
            } else if changed_model {
                self.poll_usage(self.ws().usage_settings(&id), false, None, w, cx);
            }
        }
    }
    pub(super) fn choose_account(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(provider) = ws.provider(id) else {
            return;
        };
        if ws.selected().is_some() && ws.settings().provider != provider {
            self.warn("Choose another account of the same agent.", cx);
            return;
        }
        let mut settings = ws.store.meta.for_agent(ws.settings(), provider);
        settings.connection_id = Some(id.into());
        if let Err(e) = ws
            .store
            .meta
            .fleet
            .validate_selection(&settings, ws.location())
        {
            self.warn(e, cx);
            return;
        }
        if self.ws().selected().is_none()
            && let Some(c) = ws.store.meta.fleet.connection(id)
            && let Some(env) = ws.store.meta.fleet.environment(&c.environment_id)
        {
            self.ws_mut().fresh.computer_id = env.computer_id.clone();
        }
        self.update_settings(settings, true, w, cx);
    }
    pub(super) fn check_send(&self, id: &str) -> Result<(), String> {
        let ws = self.ws();
        if !ws.ready || ws.sync.closing {
            return Err("Workspace unavailable.".into());
        }
        if ws.handoffs.active(id) {
            return Err("Sending queued message.".into());
        }
        if let Some(e) = &ws.sync.fault {
            return Err(e.clone());
        }
        if ws.revisions.locked(id) {
            return Err("Wait for the history change to finish.".into());
        }
        if ws.repos.locked(id) {
            return Err("Waiting for the repository.".into());
        }
        if ws.store.is_light(id) {
            return Err("Loading saved work.".into());
        }
        let (settings, location) = if let Some(chat) = ws.store.get(id) {
            (&chat.settings, chat.location.as_ref())
        } else if ws.active == id {
            (ws.settings(), ws.location())
        } else {
            return Err("Chat unavailable.".into());
        };
        if location.is_none() && ws.store.get(id).is_none() {
            return Err("Choose a folder or Standalone.".into());
        }
        let connection = ws.store.meta.fleet.validate_selection(settings, location)?;
        if !ws.send_route_ready(&connection.id) {
            return Err("Computer offline.".into());
        }
        if let Some(e) = ws.reason(&connection.id) {
            return Err(e);
        }
        Ok(())
    }
    pub(super) fn send_message(&mut self, steer: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready
            || ws.sync.closing
            || ws.page != Page::Chats
            || ws.panel.is_some()
            || !ws.can_compose(cx)
        {
            return;
        }
        let id = ws.active.clone();
        let key = ws.key();
        if ws.uploads.get(&key).copied().unwrap_or_default() > 0 {
            self.warn("Waiting for attachments.", cx);
            return;
        }
        let text = self.compose.read(cx).text().to_string();
        let images = ws.attachments.get(&key).cloned().unwrap_or_default();
        let input = Submission {
            text,
            images,
            ..Default::default()
        };
        // The relay can briefly replace the selected conversation by a
        // projection as its last reply arrives. Do not run commands, upload
        // or consume the draft before its saved messages are restored.
        if ws.store.is_light(&id) && ws.active_run().is_none() {
            self.wait_for_submission(id, input, steer, cx);
            return;
        }
        self.ws_mut().pending_submit = None;
        let Some((mut input, options)) = self.prepare_submission(input, steer, w, cx) else {
            return;
        };
        if self.ws().active_run().is_none()
            && let Err(e) = self.check_send(&id)
        {
            self.warn(e, cx);
            return;
        }
        if self.store_attachments(&key, &input, steer, w, cx) {
            return;
        }
        let ws = self.ws();
        if ws.active_run().is_some() {
            self.send_running(input, steer, w, cx);
            return;
        }
        input.text = input.text.trim().to_string();
        let new = ws.selected().is_none();
        if new && ws.workflow_mode() {
            if let Err(e) = self.bind_flow(input, cx) {
                self.warn(e, cx)
            }
            return;
        }
        if new && self.prepare_repository(&input, &options, w, cx) {
            return;
        }
        if new {
            let ws = self.ws();
            let mut chat =
                Conversation::new(ws.settings().clone(), ws.location().cloned(), millis());
            chat.id = id.clone();
            if let Err(e) = self.ws_mut().store.insert(chat) {
                self.warn(e, cx);
                return;
            }
        }
        let result = self
            .ws_mut()
            .store
            .start(&id, Some(input), options, millis());
        match result {
            Ok(run) => {
                self.consume(&key, w, cx);
                self.start_send(run, new, w, cx);
            }
            Err(e) => {
                if new {
                    let _ = self.ws_mut().store.remove(&id);
                }
                self.warn(e, cx);
            }
        }
    }
    pub(super) fn consume(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.attachments.remove(key);
        ws.sync_image_scratch(key);
        ws.drafts.set(key, String::new(), None, millis());
        if key.ends_with(&ws.active) {
            ws.resting = Self::composer_phone(w);
            self.set_composer(String::new(), w, cx);
        }
        self.flush(w, cx);
    }
    pub(super) fn start_send(
        &mut self,
        run: Dispatch,
        new: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = run.chat.id.clone();
        let run_id = run.run_id.clone();
        if self.ws().running.contains_key(&run_id) {
            return;
        }
        self.ws_mut().track_limit(&id);
        if !run.options.idle {
            if !self.ws().store.meta.list("snoozes").is_empty() {
                self.ws_mut().store.set_snooze(&id, None);
            }
            self.allow_pages(&id);
            self.ws_mut().warning = None;
            if self.ws().active == id {
                #[cfg(not(target_family = "wasm"))]
                self.window_heartbeat(w);
                self.history = false;
                if self.motion && !run.options.compact {
                    self.chat().reader.sending();
                }
                self.refresh_rows(false);
                self.update_hint(w, cx);
            }
        } else if self.ws().active == id {
            self.refresh_rows(false);
        }
        let remote = !self.ws().local(&run.connection_id);
        self.ws_mut().running.insert(
            run_id.clone(),
            Task {
                started: Instant::now(),
                stopping: false,
                connection: run.connection_id.clone(),
                remote,
            },
        );
        #[cfg(not(target_family = "wasm"))]
        self.ws().advertise();
        self.read_alerts(false, w, cx);
        self.observe_alerts(w, cx);
        self.before_turn(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let Some(task) = s.ws().running.get(&run_id) else {
                    return;
                };
                if let Err(e) = result {
                    s.finished(&run_id, Err(format!("Could not save message. {e}")), w, cx);
                } else if task.stopping || s.ws().sync.closing {
                    s.finished(&run_id, Ok(json!("cancelled")), w, cx);
                } else {
                    if new {
                        s.generate_title(&run, w, cx);
                    }
                    s.dispatch(run_id, Some(run), w, cx);
                }
            }),
        );
    }
    pub(super) fn dispatch(
        &mut self,
        id: String,
        run: Option<Dispatch>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.running.contains_key(&id) {
            let Some(chat) = ws.store.owner(&id).and_then(|owner| ws.store.get(owner)) else {
                return;
            };
            let Some(message) = chat
                .messages
                .iter()
                .rev()
                .find(|m| m.running() && m.run_id.as_deref() == Some(&id))
            else {
                return;
            };
            let connection = message
                .settings
                .as_ref()
                .and_then(|v| v.connection_id.clone())
                .unwrap_or_default();
            let remote = !ws.local(&connection);
            ws.running.insert(
                id.clone(),
                Task {
                    started: Instant::now(),
                    stopping: false,
                    connection,
                    remote,
                },
            );
        }
        #[cfg(not(target_family = "wasm"))]
        let result = if ws.running[&id].remote {
            ws.remote_run(run)
        } else if ws.recovery.disconnected() {
            Err(recovery::CLOSED.into())
        } else {
            ws.native
                .as_ref()
                .ok_or_else(|| "Host unavailable.".to_string())
                .and_then(|host| host.run(id.clone(), run))
        };
        #[cfg(target_family = "wasm")]
        let result = ws.remote_run(run);
        if let Err(e) = result {
            self.finished(&id, Err(e), w, cx);
        }
    }
    pub(super) fn stop_message(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.ws().active_run().map(str::to_owned) else {
            return;
        };
        let observed = !self.ws().running.contains_key(&id);
        if observed {
            let ws = self.ws_mut();
            if ws.link.stopping.contains_key(&id) {
                return;
            }
            let connection = ws
                .selected()
                .and_then(Conversation::running)
                .and_then(|m| m.settings.as_ref())
                .and_then(|s| s.connection_id.as_deref());
            let here = connection.map_or_else(
                || {
                    !cfg!(target_family = "wasm")
                        && ws.location().is_some_and(|location| {
                            ws.store.meta.fleet.host_of(location.target()) == ws.environment
                        })
                },
                |connection| ws.local(connection),
            );
            if !here {
                if let Err(error) = ws.link.send(studio_bridge::Command::Cancel(id.clone())) {
                    self.warn(error, cx);
                } else {
                    ws.link.stopping.insert(id, ws.active.clone());
                    cx.notify();
                }
                return;
            }
        }
        if let Some(task) = self.ws_mut().running.get_mut(&id) {
            if task.stopping {
                return;
            }
            task.stopping = true;
            if task.remote {
                if let Err(e) = self
                    .ws()
                    .link
                    .send(studio_bridge::Command::Cancel(id.clone()))
                {
                    if let Some(task) = self.ws_mut().running.get_mut(&id) {
                        task.stopping = false;
                    }
                    self.warn(e, cx);
                }
                return;
            }
        }
        #[cfg(not(target_family = "wasm"))]
        let chat = self.ws().active.clone();
        self.request(
            "cancel_run",
            json!({"runId":id}),
            w,
            cx,
            move |s, result, _, cx| {
                #[cfg(not(target_family = "wasm"))]
                if observed && result.is_ok() {
                    let ws = s.ws_mut();
                    if ws.store.get(&chat).and_then(Conversation::active_run) == Some(&id) {
                        ws.check_unclaimed(Some(&chat));
                    }
                }
                if let Err(e) = result {
                    if let Some(task) = s.ws_mut().running.get_mut(&id) {
                        task.stopping = false;
                    }
                    s.warn(e, cx);
                }
            },
        );
    }
    pub(super) fn apply_event(
        &mut self,
        id: &str,
        event: RunEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(event) = self.handoff_event(id, event, w, cx) else {
            return;
        };
        let waiting = matches!(&event, RunEvent::BackgroundWait { .. });
        let steering = matches!(&event, RunEvent::Steering { .. });
        let rest = matches!(&event, RunEvent::Tool{ tool }
            if tool["operation"] == "rest" && tool["parentId"].is_null());
        let request = matches!(
            &event,
            RunEvent::Question { .. }
                | RunEvent::Elicitation { .. }
                | RunEvent::ProposedPlan { .. }
        );
        let interim = matches!(
            &event,
            RunEvent::Progress {
                interim: Some(_),
                ..
            }
        ) || matches!(&event,RunEvent::Tool{tool} if tool["name"].as_str().is_some_and(|n| {
            let name=n.to_ascii_lowercase();
            name.ends_with("askuserquestion") || name.ends_with("request_user_input") || name.ends_with("request_user_input_async")
        }));
        let replaced = match &event {
            RunEvent::Question { draft, .. } => draft.clone(),
            _ => None,
        };
        let page = self.ws().page_report(id, &event);
        if (steering
            || matches!(&event, RunEvent::Question{question,..} if question["status"]=="answered"))
            && let Some(chat) = self.ws().store.owner(id).map(str::to_owned)
        {
            self.allow_pages(&chat);
        }
        let update = self.ws_mut().store.apply(id, event);
        if let Some(report) = page {
            self.reported_page(report, w, cx);
        }
        if update == Update::Ignored {
            return;
        }
        if steering && update.persisted() {
            self.reconcile_steering(w, cx);
        }
        if let Some(draft) = replaced {
            self.ws_mut().forms.replace_draft(id, &draft);
        }
        if let Update::QuestionDraft {
            details: Some(draft),
            ..
        } = &update
        {
            self.ws_mut().forms.accept_draft(id, draft.clone());
        }
        if (interim || request) && update.persisted() {
            self.observe_alerts(w, cx);
        }
        if request && update.persisted() {
            self.reconcile_interviews(w, cx);
            self.flush(w, cx);
        } else if update.persisted() && update != Update::Clock {
            self.schedule_save(w, cx);
        }
        if (waiting || rest) && self.ws().active_run() == Some(id) {
            self.update_hint(w, cx);
        }
        if waiting {
            self.reconcile_queues(w, cx);
        }
        if matches!(update, Update::SkillsChanged)
            && let Some(task) = self.ws().running.get(id)
        {
            let account = task.connection.clone();
            self.sources_changed(w, cx);
            self.account_info(account, w, cx);
        }
        cx.notify();
    }
    pub(super) fn finished(
        &mut self,
        run_id: &str,
        result: Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.handoff_ended(run_id, &result, w, cx) {
            return;
        }
        let ws = self.ws_mut();
        let Some(task) = ws.running.remove(run_id) else {
            return;
        };
        ws.forms.finish(run_id);
        ws.writing.finished(run_id);
        #[cfg(not(target_family = "wasm"))]
        ws.advertise();
        let (status, error) = match result {
            Ok(value) if value == "complete" => (Status::Complete, None),
            Ok(value) if value == "cancelled" => (Status::Cancelled, None),
            Ok(value) if value == "error" => (Status::Error, None),
            Ok(_) => (Status::Error, Some("Unknown reply outcome.".to_owned())),
            Err(e) => (Status::Error, Some(e)),
        };
        let Some(owner) = ws.store.finish_message(
            run_id,
            status,
            error.as_deref(),
            Some(task.started.elapsed().as_millis() as u64),
            millis(),
        ) else {
            return;
        };
        if status == Status::Complete {
            if task.remote {
                ws.monitor_completion(&owner, millis());
            }
            if let Some(state) = ws.statuses.get_mut(&task.connection)
                && state.is_object()
            {
                state["auth"] = json!("ready");
            }
        } else if error
            .as_deref()
            .is_some_and(|e| e.contains("login needs attention"))
            && let Some(state) = ws.statuses.get_mut(&task.connection)
            && state.is_object()
        {
            state["auth"] = json!("login");
        }
        if status != Status::Complete {
            self.reconcile_queues(w, cx);
        }
        if status == Status::Error {
            self.ws_mut().plan_limit(&owner, cx);
            self.check_limits(w, cx);
        }
        self.read_alerts(false, w, cx);
        self.observe_alerts(w, cx);
        self.finish_releases(&owner, w, cx);
        if status == Status::Complete {
            self.delivered_page(&owner, run_id, w, cx);
        }
        self.reconcile_interviews(w, cx);
        if self.ws().active == owner {
            self.update_hint(w, cx);
            self.refresh_rows(false);
        }
        self.flush(w, cx);
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if result.is_err() || s.ws().sync.closing {
                    return;
                }
                if s.ws().authenticated(&task.connection) {
                    let mut settings = s.ws().usage_settings(&task.connection);
                    if let Some(model) = s.ws().store.get(&owner).and_then(|chat| {
                        chat.messages
                            .iter()
                            .rev()
                            .find(|m| m.role == domain::Role::Assistant)
                            .and_then(|m| m.settings.as_ref())
                            .map(|s| s.model.clone())
                    }) {
                        settings.model = model;
                    }
                    s.poll_usage(settings, true, None, w, cx);
                }
                if status == Status::Complete {
                    s.reconcile_queues(w, cx);
                }
                s.advance_comparison(&owner, w, cx);
            }),
        );
    }
}
