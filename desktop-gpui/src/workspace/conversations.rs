use super::*;

impl Studio {
    pub(super) fn resume_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self.ws().drafts.latest() {
            let id = draft.id().to_string();
            self.select_chat(&id, w, cx);
        } else {
            self.new_chat(None, w, cx);
        }
    }
    pub(super) fn new_chat(
        &mut self,
        connection: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let mut settings = ws.store.meta.settings();
        if let Some(id) = connection
            && let Some(provider) = ws.provider(id)
        {
            settings = ws.store.meta.defaults_for(provider);
            settings.connection_id = Some(id.into());
        }
        let env = settings
            .connection_id
            .as_deref()
            .and_then(|id| ws.store.meta.fleet.connection(id))
            .map(|c| c.environment_id.as_str())
            .unwrap_or(&ws.environment);
        let computer = ws
            .store
            .meta
            .fleet
            .environment(env)
            .map(|v| v.computer_id.clone())
            .unwrap_or_default();
        let location = (!computer.is_empty()).then(|| domain::Location {
            computer_id: computer.clone(),
            environment_id: env.to_owned(),
            ..Default::default()
        });
        let fresh = Scratch {
            computer_id: computer,
            location,
            created_at: millis(),
            settings: Some(settings),
            ..Scratch::default()
        };
        self.leave_flows(cx);
        self.activate_selection(new_id(), Some(fresh), w, cx);
        self.history = false;
    }
    pub(super) fn select_chat(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let scratch = if self.ws().store.get(id).is_some() {
            None
        } else if let Some(d) = self.ws().drafts.get(&format!("scratch:{id}")) {
            d.scratch.clone()
        } else {
            return;
        };
        self.open_related_flow(id, scratch.as_ref(), w, cx);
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
        ws.active = id.clone();
        ws.media.preview = None;
        ws.select_default();
        ws.panel = None;
        ws.page = Page::Chats;
        ws.resting = Self::compact(w) && ws.selected().is_some();
        let draft = ws.drafts.text(&ws.key()).to_owned();
        let count = ws.selected().map_or(0, |c| c.messages.len());
        let viewport = ws.views.remove(&id);
        if previous != id {
            let next = viewport.unwrap_or_else(|| {
                let mut view = Chat::new("", 0, Vec::new());
                let list = ListState::new(count, ListAlignment::Top, px(380.));
                list.set_follow_mode(FollowMode::Tail);
                view.scroll = list;
                #[cfg(target_family = "wasm")]
                {
                    view.bar = browser::WebScroll::new(view.scroll.clone());
                }
                view
            });
            let old = std::mem::replace(&mut self.chats[0], next);
            if self.ws().store.get(&previous).is_some() {
                self.ws_mut().views.insert(previous, old);
            }
            self.watch(0, cx);
        }
        self.drawer = false;
        self.session = self.session.wrapping_add(1);
        self.refresh_rows(false);
        self.set_composer(draft, w, cx);
        self.read_alerts(false, w, cx);
        #[cfg(not(target_family = "wasm"))]
        self.window_heartbeat(w);
        self.hydrate(id, cx);
        let account = self.ws().connection().to_owned();
        if !self.ws().models.contains_key(&account) && self.ws().authenticated(&account) {
            self.account_info(account, w, cx);
        }
        self.flush(w, cx);
        cx.notify();
    }
    pub(super) fn set_composer(&mut self, value: String, w: &mut Window, cx: &mut Context<Self>) {
        self.compose.update(cx, |d, cx| d.set_value(value, w, cx));
        self.update_hint(w, cx);
        self.focus(w, cx);
    }
    pub(super) fn update_hint(&self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let name = ws.settings().provider.name();
        let value = if ws.active_run().is_some() {
            format!("Message {name} after this reply…")
        } else {
            format!("Message {name}…")
        };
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
            list.set_follow_mode(FollowMode::Tail);
            list.scroll_to_end();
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
        let changed = ws.settings().connection_id != settings.connection_id;
        let changed_model = ws.settings().model != settings.model;
        if ws.workflow_mode()
            && let Some(view) = ws.workflow_view()
        {
            view.update(cx, |v, cx| v.remember(&settings, cx))
        }
        settings.remember(&mut ws.store.meta_mut().preferences, account);
        if let Some(chat) = ws.store.edit(&id) {
            chat.settings = settings;
        } else {
            ws.fresh.settings = Some(settings);
        }
        ws.warning = None;
        self.capture_draft(cx);
        self.update_hint(w, cx);
        if changed || changed_model {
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
        let mut settings = if ws.settings().provider == provider {
            ws.settings().clone()
        } else {
            ws.store.meta.defaults_for(provider)
        };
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
        if let Some(e) = &ws.sync.fault {
            return Err(e.clone());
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
        let connection = ws.store.meta.fleet.validate_selection(settings, location)?;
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
        let text = self.compose.read(cx).value().to_string();
        let images = ws.attachments.get(&key).cloned().unwrap_or_default();
        let input = Submission {
            text: text.clone(),
            images,
            ..Submission::default()
        };
        if input.empty() {
            return;
        }
        if text.trim_start().starts_with('/') && self.shortcut(&text, w, cx) {
            return;
        }
        if let Err(e) = self.check_send(&id) {
            self.warn(e, cx);
            return;
        }
        if steer
            && !input.images.is_empty()
            && self
                .ws()
                .selected()
                .and_then(Conversation::running)
                .and_then(|reply| reply.settings.as_ref())
                .is_none_or(|s| s.provider != Provider::Codex)
        {
            self.warn("Queue images with the next message.", cx);
            return;
        }
        if self.store_attachments(&key, &input, steer, w, cx) {
            return;
        }
        let ws = self.ws();
        if let Some(run) = ws.active_run().map(str::to_owned) {
            let from = ws.environment.clone();
            let reply = ws.selected().and_then(Conversation::running);
            let resting = reply.is_some_and(|m| m.get("resting")["until"].is_number());
            if steer || resting {
                let connection = reply
                    .and_then(|m| m.settings.as_ref())
                    .and_then(|s| s.connection_id.clone());
                let mut payload = json!({"id":new_id(),"text":text});
                if !input.images.is_empty() {
                    payload["images"] = json!(input.images);
                }
                let images = input.images;
                self.request(
                    "steer_run",
                    json!({"connectionId":connection,"runId":run,"input":payload}),
                    w,
                    cx,
                    move |s, result, w, cx| match result {
                        Ok(_) => {
                            s.allow_pages(&id);
                            if s.ws().drafts.text(&key) == text
                                && s.ws()
                                    .attachments
                                    .get(&key)
                                    .map(Vec::as_slice)
                                    .unwrap_or_default()
                                    == images
                            {
                                s.consume(&key, w, cx);
                            }
                        }
                        Err(e) => s.warn(e, cx),
                    },
                );
                return;
            }
            match self.ws_mut().store.enqueue(&id, input, &from, millis()) {
                Ok(_) => {
                    self.consume(&key, w, cx);
                    self.flush(w, cx);
                }
                Err(e) => self.warn(e, cx),
            }
            return;
        }
        let new = ws.selected().is_none();
        if new && ws.workflow_mode() {
            if let Err(e) = self.bind_flow(input, cx) {
                self.warn(e, cx)
            }
            return;
        }
        let options = ws.flow_options(&id, cx);
        if new {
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
        ws.drafts.set(key, String::new(), None, millis());
        if key.ends_with(&ws.active) {
            ws.resting = Self::compact(w);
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
        self.ws_mut().track_limit(&id);
        if !self.ws().store.meta.list("snoozes").is_empty() {
            self.ws_mut().store.set_snooze(&id, None);
        }
        self.allow_pages(&id);
        self.ws_mut().warning = None;
        if self.ws().active == id {
            #[cfg(not(target_family = "wasm"))]
            self.window_heartbeat(w);
            self.history = false;
            self.refresh_rows(true);
            self.update_hint(w, cx);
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
        self.after_save(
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
    fn generate_title(&mut self, run: &Dispatch, w: &mut Window, cx: &mut Context<Self>) {
        let title = run.chat.title.clone();
        let id = run.chat.id.clone();
        let first = run
            .chat
            .messages
            .first()
            .map(|m| m.text())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| title.clone());
        self.request("generate_title",json!({"provider":run.chat.settings.provider,"conversationId":id,"connectionId":run.connection_id,"firstMessage":first}),w,cx,move|s,result,w,cx|{
            if let Ok(data)=result&&let Some(name)=data["title"].as_str().filter(|n|!n.trim().is_empty())
                &&s.ws().store.get(&id).is_some_and(|chat|chat.title==title&&chat.string("titleStatus")=="fallback")
                &&let Some(chat)=s.ws_mut().store.edit(&id){
                    chat.title=name.into();chat.extra.insert("titleStatus".into(),json!("generated"));
                    chat.extra.insert("titleSource".into(),json!({"model":data["model"],"provider":data["provider"]}));
                    s.flush(w,cx);
            }
        });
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
        self.request(
            "cancel_run",
            json!({"runId":id}),
            w,
            cx,
            move |s, result, _, cx| {
                if let Err(e) = result
                    && let Some(task) = s.ws_mut().running.get_mut(&id)
                {
                    task.stopping = false;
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
        let update = self.ws_mut().store.apply(id, event);
        if update == Update::Ignored {
            return;
        }
        if let Update::ShowArtifact {
            id: page,
            live,
            published,
        } = &update
        {
            self.reported_page(id, page, *live, *published, w, cx);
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
        if matches!(update, Update::SkillsChanged)
            && let Some(task) = self.ws().running.get(id)
        {
            self.account_info(task.connection.clone(), w, cx);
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
        let ws = self.ws_mut();
        let Some(task) = ws.running.remove(run_id) else {
            return;
        };
        ws.forms.finish(run_id);
        #[cfg(not(target_family = "wasm"))]
        ws.advertise();
        let (status, error) = match result {
            Ok(value) if value == "complete" => (Status::Complete, None),
            Ok(value) if value == "cancelled" => (Status::Cancelled, None),
            Ok(value) if value == "error" => (Status::Error, None),
            Ok(_) => (Status::Error, Some("Unknown reply outcome.".to_owned())),
            Err(e) => (Status::Error, Some(e)),
        };
        let Some(owner) = ws.store.finish(
            run_id,
            status,
            error.as_deref(),
            Some(task.started.elapsed().as_millis() as u64),
            millis(),
        ) else {
            return;
        };
        if status == Status::Complete {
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
            let mine = ws
                .store
                .queue(&owner)
                .filter(|q| q.from == ws.environment)
                .map(|q| q.id.clone())
                .collect::<Vec<_>>();
            for item in mine.iter().rev() {
                self.take_back(item, w, cx);
            }
        }
        if status == Status::Error {
            self.ws_mut().plan_limit(&owner, cx);
            self.check_limits(w, cx);
        }
        self.read_alerts(false, w, cx);
        self.observe_alerts(w, cx);
        self.finish_releases(&owner, w, cx);
        if status == Status::Complete {
            self.delivered_page(&owner, w, cx);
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
                    s.send_next(&owner, w, cx);
                }
            }),
        );
    }
    pub(super) fn send_next(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.check_send(id).is_err()
            || self
                .ws()
                .store
                .get(id)
                .is_none_or(|c| c.running().is_some())
        {
            return;
        }
        let Some(item) = self
            .ws()
            .store
            .queue(id)
            .find(|q| !q.flag("held"))
            .map(|q| q.id.clone())
        else {
            return;
        };
        let options = self.ws().flow_options(id, cx);
        match self
            .ws_mut()
            .store
            .start_queued_with(&item, options, millis())
        {
            Ok(run) => self.start_send(run, false, w, cx),
            Err(e) => self.warn(e, cx),
        }
    }
    pub(super) fn take_back(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let Some(item) = ws.store.unqueue(id) else {
            return;
        };
        let key = format!("chat:{}", item.conversation_id);
        let old = ws.drafts.text(&key);
        let value = if old.is_empty() {
            item.text.clone()
        } else if item.text.is_empty() {
            old.into()
        } else {
            format!("{}\n\n{old}", item.text)
        };
        if !item.list("images").is_empty() {
            ws.attachments
                .entry(key.clone())
                .or_default()
                .splice(0..0, item.list("images").iter().cloned());
        }
        ws.drafts.set(&key, value.clone(), None, millis());
        if ws.key() == key {
            self.set_composer(value, w, cx);
        }
        self.flush(w, cx);
    }
    pub(super) fn shortcut(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let (cmd, rest) = text
            .trim_start()
            .split_once(char::is_whitespace)
            .unwrap_or((text.trim(), ""));
        let mut next = None;
        let mut open = None;
        match cmd {
            "/new" => next = Some(Page::Chats),
            "/settings" => next = Some(Page::Settings),
            "/connections" => next = Some(Page::Connections),
            "/agent" => open = Some(Panel::Accounts),
            "/model" => open = Some(Panel::Models),
            "/reasoning" => open = Some(Panel::Effort),
            "/templates" => open = Some(Panel::Templates),
            "/fast" | "/plan" | "/build" => {
                let mut settings = self.ws().settings().clone();
                if cmd == "/fast" {
                    settings.toggle("fastMode");
                } else if cmd == "/plan" {
                    settings.extra.insert("planMode".into(), json!(true));
                } else {
                    settings.extra.remove("planMode");
                }
                self.update_settings(settings, false, w, cx);
            }
            "/compact" => {
                let id = self.ws().active.clone();
                if let Err(e) = self
                    .check_send(&id)
                    .and_then(|_| {
                        self.ws_mut().store.start(
                            &id,
                            None,
                            RunOptions {
                                compact: true,
                                ..RunOptions::default()
                            },
                            millis(),
                        )
                    })
                    .map(|run| self.start_send(run, false, w, cx))
                {
                    self.warn(e, cx);
                    return true;
                }
            }
            _ => {
                self.warn("Unknown command.", cx);
                return true;
            }
        }
        if cmd == "/new" {
            self.set_composer(String::new(), w, cx);
            self.capture_draft(cx);
            self.new_chat(None, w, cx);
        }
        self.set_composer(rest.trim_start().to_owned(), w, cx);
        self.capture_draft(cx);
        self.flush(w, cx);
        if let Some(p) = open {
            self.show_panel(p, w, cx);
        }
        if let Some(p) = next.filter(|p| *p != Page::Chats) {
            self.visit(p, w, cx);
        }
        true
    }
}
