use super::*;
use workflows::Binding;

/// The first user turn must remain intact until the service acknowledges
/// the definition (or the remote driver's handoff).
pub(super) struct Send {
    pub(super) document: String,
    key: String,
    settings: Settings,
    location: Option<domain::Location>,
    input: Submission,
}
impl Workspace {
    pub(in crate::workspace) fn flow_options(&self, id: &str, cx: &App) -> RunOptions {
        let mut options = RunOptions::default();
        let Some(view) = self.workflow_view().map(|v| v.read(cx)) else {
            return options;
        };
        if let Some(role) = view.chat_role(id) {
            options.workflow_assistant = role.assistant;
            if role.orchestrator
                && let Some(run) = &role.run_id
                && view.summary(run).is_some_and(|s| s.active())
            {
                options.mission = Some(json!({"runId":run,"role":"orchestrator"}));
            }
        }
        options
    }
}
impl Studio {
    pub(in crate::workspace) fn bind_flow(
        &mut self,
        input: Submission,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ws = self.ws();
        let view = ws.workflow_view().ok_or("Workflow unavailable.")?.clone();
        if ws.flows.as_ref().is_some_and(|f| f.pending.is_some()) {
            return Err("Creating workflow…".into());
        }
        let key = ws.key();
        let settings = ws.settings().clone();
        let location = ws.location().cloned();
        input.validate(&settings)?;
        let document = view.update(cx, |v, cx| {
            v.bind(&input.text, &settings, location.as_ref(), None, cx)
        })?;
        self.ws_mut().flows.as_mut().unwrap().pending = Some(Send {
            document,
            key,
            settings,
            location,
            input,
        });
        cx.notify();
        Ok(())
    }
    pub(super) fn finish_binding(
        &mut self,
        mut binding: Binding,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ws = self.ws_mut();
        let file = ws.flows.as_mut().ok_or("Workflow unavailable.")?;
        let sent_by = if binding.prompt.is_some() {
            domain::TurnSource::Workflow
        } else {
            domain::TurnSource::User
        };
        let (message, mut settings, location, draft) = if let Some(prompt) = binding.prompt.take() {
            let chat = binding
                .conversation_id
                .as_deref()
                .and_then(|id| ws.store.get(id))
                .ok_or("Chat unavailable.")?;
            if !binding.accepts_source(chat) {
                return Err("The conversation changed. The workflow prompt was not sent.".into());
            }
            (
                Submission::from(prompt.as_str()),
                chat.settings.clone(),
                chat.location.clone(),
                None,
            )
        } else {
            let pending = file
                .pending
                .take_if(|d| d.document == binding.document_id)
                .ok_or("Workflow draft changed.")?;
            (
                pending.input,
                pending.settings,
                pending.location,
                Some(pending.key),
            )
        };
        let consume = draft.filter(|key| {
            ws.drafts.text(key) == message.text
                && ws
                    .attachments
                    .get(key)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    == message.images
        });
        let Some(id) = binding.conversation_id else {
            // The selected remote driver's durable run owns the first send.
            if let Some(key) = consume {
                self.consume(&key, w, cx)
            }
            return Ok(());
        };
        let conn = ws
            .store
            .meta
            .fleet
            .validate_selection(&settings, location.as_ref())?;
        if let Some(e) = ws.reason(&conn.id) {
            return Err(e);
        }
        settings.instructions = binding.instructions;
        let old = ws.store.get(&id).map(|c| c.settings.clone());
        if let Some(chat) = ws.store.edit(&id) {
            chat.settings = settings;
        } else {
            let mut chat = Conversation::new(settings, location, millis());
            chat.id = id.clone();
            ws.store.insert(chat)?;
        }
        let options = RunOptions {
            sent_by,
            workflow_assistant: binding.request["workflowAssistant"] == true,
            mission: binding.request.get("mission").cloned(),
            ..Default::default()
        };
        let run = match ws.store.start(&id, Some(message), options, millis()) {
            Ok(run) => run,
            Err(e) => {
                if let Some(old) = old {
                    if let Some(chat) = ws.store.edit(&id) {
                        chat.settings = old;
                    }
                } else {
                    ws.store.remove(&id)?;
                    ws.clear_work(&id, cx);
                }
                return Err(e);
            }
        };
        if let Some(key) = consume {
            self.consume(&key, w, cx)
        }
        self.start_send(run, false, w, cx);
        Ok(())
    }
    pub(super) fn new_flow_chat(
        &mut self,
        mut settings: Settings,
        workflow: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enter_flows();
        let ws = self.ws();
        let fleet = &ws.store.meta.fleet;
        if settings.connection_id.is_none() {
            settings.connection_id = fleet
                .connections
                .iter()
                .filter(|c| {
                    ws.provider(&c.id) == Some(settings.provider)
                        && (cfg!(target_family = "wasm") || c.environment_id == ws.environment)
                })
                .min_by_key(|c| (!ws.authenticated(&c.id), c.id != ws.connection()))
                .map(|c| c.id.clone());
        }
        let env = settings
            .connection_id
            .as_ref()
            .and_then(|id| fleet.connection(id))
            .and_then(|c| fleet.environment(&c.environment_id))
            .or_else(|| fleet.environment(&ws.environment));
        let mut fresh = Scratch {
            computer_id: env.map(|e| e.computer_id.clone()).unwrap_or_default(),
            location: env.map(|e| domain::Location {
                computer_id: e.computer_id.clone(),
                environment_id: e.id.clone(),
                ..Default::default()
            }),
            settings: Some(settings),
            created_at: millis(),
            ..Default::default()
        };
        fresh.extra.insert("workflow".into(), workflow);
        self.activate_selection(new_id(), Some(fresh), w, cx);
        if !self.drawer {
            self.focus(w, cx)
        }
    }
    pub(super) fn enter_flows(&mut self) {
        let ws = self.ws_mut();
        if let Some(f) = &mut ws.flows
            && !f.active
        {
            f.previous.clone_from(&ws.active);
            f.active = true;
        }
    }
    pub(in crate::workspace) fn open_related_flow(
        &mut self,
        id: &str,
        scratch: Option<&Scratch>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.ws().workflow_view().cloned() else {
            return;
        };
        if let Some(d) = scratch.and_then(|s| s.extra.get("workflow")) {
            self.enter_flows();
            view.update(cx, |v, cx| v.restore_draft(d, w, cx));
        } else if view.read(cx).chat_role(id).is_some_and(|r| r.owned) {
            self.enter_flows();
            view.update(cx, |v, cx| v.show_chat(id, w, cx));
            if let Some(f) = &mut self.ws_mut().flows {
                f.last = view
                    .read(cx)
                    .run_id()
                    .or_else(|| view.read(cx).document_id())
                    .map(str::to_owned);
            }
        } else {
            self.leave_flows(cx)
        }
    }
    pub(in crate::workspace) fn leave_flows(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.ws_mut().flows
            && f.active
        {
            f.active = false;
            f.focus = None;
            f.view.update(cx, |v, cx| v.hide(cx));
        }
    }
    pub(super) fn show_flow(
        &mut self,
        doc: String,
        id: Option<String>,
        show: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enter_flows();
        self.stop_scroll();
        self.select_document_chat("");
        self.hide_interviews(cx);
        if let Some(f) = &mut self.ws_mut().flows {
            f.last = (!doc.is_empty()).then_some(doc);
            f.focus = id.clone().filter(|_| show);
        }
        if show
            && let Some(id) = id
            && self.ws().store.get(&id).is_some()
        {
            self.activate_selection(id.clone(), None, w, cx);
            if let Some(f) = &mut self.ws_mut().flows {
                f.focus = None
            }
            self.supply_flow_chat(&id, cx);
        } else {
            self.visit(Page::Chats, w, cx);
            self.overlay_focus.focus(w, cx);
        }
        cx.notify()
    }
    pub(in crate::workspace) fn reconcile_flow(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &self.ws().flows {
            if let Some(id) = f
                .focus
                .clone()
                .filter(|id| self.ws().store.get(id).is_some())
            {
                self.ws_mut().flows.as_mut().unwrap().focus = None;
                self.activate_selection(id.clone(), None, w, cx);
                self.supply_flow_chat(&id, cx);
            } else if !f.active
                && f.view
                    .read(cx)
                    .chat_role(&self.ws().active)
                    .is_some_and(|r| r.owned)
            {
                self.open_related_flow(&self.ws().active.clone(), None, w, cx);
            }
        }
    }
    pub(in crate::workspace) fn switch_workflows(
        &mut self,
        active: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if active && self.ws().shelf_tab().is_some() {
            self.leave_shelf(cx);
        }
        let Some(f) = &self.ws().flows else { return };
        if active == f.active {
            self.visit(Page::Chats, w, cx);
            return;
        }
        // A tab changes the list in the mobile drawer. Opening its initial
        // selection emits an event that would otherwise close the drawer.
        let drawer = self.drawer;
        if active {
            let view = f.view.clone();
            let last = f
                .last
                .clone()
                .filter(|id| view.read(cx).summary(id).is_some());
            let draft = self
                .ws()
                .drafts
                .scratches()
                .filter(|d| {
                    d.scratch
                        .as_ref()
                        .is_some_and(|s| s.extra.contains_key("workflow"))
                })
                .max_by_key(|d| d.updated_at)
                .map(|d| d.id().to_owned());
            self.ws().workflow_catalog(cx);
            if let Some(id) = last {
                view.update(cx, |v, cx| v.open(&id, w, cx))
            } else if let Some(id) = draft {
                self.select_chat(&id, w, cx);
            } else {
                view.update(cx, |v, cx| v.new_chat(w, cx));
            }
        } else {
            let previous = f.previous.clone();
            let converted = f
                .view
                .read(cx)
                .chat_role(&previous)
                .is_some_and(|role| role.owned);
            self.leave_flows(cx);
            if !previous.is_empty()
                && !converted
                && (self.ws().store.get(&previous).is_some()
                    || self
                        .ws()
                        .drafts
                        .get(&format!("scratch:{previous}"))
                        .is_some())
            {
                self.select_chat(&previous, w, cx);
            } else {
                self.new_chat(None, w, cx);
            }
        }
        if drawer {
            let weak = cx.weak_entity();
            cx.defer(move |app| {
                let _ = weak.update(app, |s, cx| {
                    if s.ws().workflow_mode() == active && s.ws().page == Page::Chats {
                        s.drawer = true;
                        cx.notify();
                    }
                });
            });
        }
    }
}
