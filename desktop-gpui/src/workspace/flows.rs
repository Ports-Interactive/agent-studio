//! Connect the shared workflow editor and live driver to this one verified
//! workspace. Only the desktop driver can ask the workspace to run a chat.
use super::*;
use crate::workflows::{self, Event, Workflows};
use studio_workflow::{WorkflowAction as Action, WorkflowService, WorkflowUpdate as UpdateEvent};
mod binding;
mod host;
mod resize;
mod view;

pub(super) struct Flows {
    pub(super) view: Entity<Workflows>,
    pub(super) service: WorkflowService,
    pub(super) active: bool,
    previous: String,
    last: Option<String>,
    focus: Option<String>,
    pending: Option<binding::Send>,
    zone: String,
    split: resize::Split,
    held: HashMap<String, Vec<(String, String, Value)>>,
    releases: HashMap<String, bool>,
    calls: HashSet<String>,
    pub(super) starting: HashSet<String>,
}
impl Flows {
    pub(super) fn holds_chat(&self, id: &str) -> bool {
        self.held.contains_key(id) || self.releases.contains_key(id) || self.starting.contains(id)
    }
}
impl Workspace {
    pub(super) fn workflow_action(&self, action: Action) -> Result<(), String> {
        self.flows
            .as_ref()
            .ok_or("Workflow unavailable.")?
            .service
            .send(action)
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn local_workflow_usage(&self) {
        let Some(f) = &self.flows else { return };
        for c in &self.store.meta.fleet.connections {
            if self.store.meta.fleet.host_of(&c.environment_id) != self.environment {
                continue;
            }
            // The driver can start before the first chat is selected. Read
            // connection identity only, never the active composer's model.
            let Some(provider) = self.provider(&c.id) else {
                continue;
            };
            let settings = Settings {
                connection_id: Some(c.id.clone()),
                provider,
                ..Default::default()
            };
            if let Some(snapshot) = self.usage.readings.get(&settings) {
                let _ = f.service.send(Action::Usage {
                    connection_id: c.id.clone(),
                    snapshot: json!(snapshot),
                });
            }
        }
    }
    // Startup, re-pair and sign-out replace the driver's session. Supply
    // local checks immediately, even when the relay never answers. Let
    // only the newly bound session supply the first set of remote hosts.
    #[cfg(not(target_family = "wasm"))]
    fn seed_workflow_accounts(&self) {
        let _ = self.workflow_action(Action::Presence(vec![self.local_workflow_presence()]));
        self.local_workflow_usage();
    }
    pub(super) fn workflow_mode(&self) -> bool {
        self.flows.as_ref().is_some_and(|f| f.active)
    }
    pub(super) fn workflow_view(&self) -> Option<&Entity<Workflows>> {
        self.flows.as_ref().map(|f| &f.view)
    }
    pub(super) fn worker(&self, cx: &App) -> bool {
        self.workflow_view()
            .and_then(|v| v.read(cx).chat_role(&self.active))
            .is_some_and(|r| r.read_only)
    }
    pub(super) fn can_compose(&self, cx: &App) -> bool {
        !self.worker(cx)
            && self.flows.as_ref().is_none_or(|f| {
                !f.active
                    || (f.focus.is_none() && f.pending.is_none() && f.view.read(cx).chat_open())
            })
    }
    pub(super) fn workflow_catalog(&self, cx: &mut Context<Studio>) {
        let Some(f) = &self.flows else { return };
        let here = if cfg!(target_family = "wasm") {
            ""
        } else {
            &self.environment
        };
        let mut catalog = workflows::Catalog::from_meta(
            &self.store.meta,
            here,
            |env| self.link.computers.get(env).is_some_and(|p| p.online),
            |env| {
                #[cfg(not(target_family = "wasm"))]
                if env == self.environment {
                    return self.native.as_ref().is_some_and(|host| host.server);
                }
                self.link
                    .computers
                    .get(env)
                    .is_some_and(|p| p.features.iter().any(|f| f == "server"))
            },
        );
        if let Some(view) = self.shelf_view() {
            catalog.screens = view.read(cx).workflow_choices();
        }
        catalog.timezone.clone_from(&f.zone);
        catalog.webhook_base = self.link.binding.as_ref().map(|b| b.origin.clone());
        for (connection, models) in &self.store.models {
            let Some(provider) = self.provider(connection) else {
                continue;
            };
            catalog.set_models(provider, connection, models);
        }
        catalog.set_folders(self.workflow_locations());
        for c in self.store.chats() {
            catalog.put_chat(c, !self.repos.index.listed(&c.id));
        }
        f.view
            .update(cx, |v, cx| v.set_catalog(Arc::new(catalog), cx));
    }
    pub(super) fn workflow_chats(&self, items: &[Arc<Conversation>], cx: &mut Context<Studio>) {
        let Some(view) = self.workflow_view().filter(|v| v.read(cx).is_visible()) else {
            return;
        };
        view.update(cx, |v, cx| {
            for item in items {
                // The run document and its workers arrive on independent
                // feeds. A missing worker can show up later as a projection.
                // Use the version the store accepted, including newer edits
                // that may have overtaken this save or poll.
                if let Some(chat) = self.store.snapshot(&item.id) {
                    v.set_chat(chat, !self.repos.index.listed(&item.id), cx)
                }
            }
        });
    }
}
impl Studio {
    pub(super) fn start_flows(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready || ws.flows.is_some() {
            return;
        }
        let Some(bridge) = &ws.link.bridge else {
            return;
        };
        #[cfg(not(target_family = "wasm"))]
        let (service, events) = {
            let Some(host) = &ws.native else { return };
            WorkflowService::desktop(
                host.client.clone(),
                ws.environment.clone(),
                bridge.sessions(),
            )
        };
        #[cfg(target_family = "wasm")]
        let (service, events) = WorkflowService::viewer(bridge.sessions());
        let probe = ws.inspect.clone();
        let view = cx.new(|cx| {
            let mut value = Workflows::new(w, cx);
            if let Some(p) = probe {
                value = value.inspect(move |name| p.bounds(name.into()).into_any_element(), cx)
            }
            value
        });
        let key = view.entity_id();
        cx.subscribe_in(&view, w, move |s, _, e: &Event, w, cx| {
            if s.ws().workflow_view().is_some_and(|v| v.entity_id() == key) {
                s.flow_event(e.clone(), w, cx);
            }
        })
        .detach();
        cx.observe(&view, |s, view, cx| {
            let ws = s.ws();
            if ws.workflow_view().is_some_and(|current| current == &view)
                && ws
                    .workflow_notice
                    .as_ref()
                    .is_some_and(|(id, _, _)| s.showing_run(id, cx))
            {
                // The alert can arrive one index update before the new run.
                // Consume only the matching banner, leaving other runs alone.
                s.ws_mut().workflow_notice = None;
            }
            cx.notify();
        })
        .detach();
        #[cfg(not(target_family = "wasm"))]
        if let Err(e) = service.send(Action::Sync(ws.store.seed())) {
            self.warn(e, cx);
            return;
        }
        self.ws_mut().flows = Some(Flows {
            view,
            service,
            active: false,
            previous: String::new(),
            last: None,
            focus: None,
            pending: None,
            zone: "UTC".into(),
            split: resize::Split::new(cx),
            held: Default::default(),
            releases: Default::default(),
            calls: Default::default(),
            starting: Default::default(),
        });
        #[cfg(not(target_family = "wasm"))]
        self.ws().seed_workflow_accounts();
        self.ws().workflow_catalog(cx);
        self.load_split(cx);
        cx.spawn(async move |weak, app| {
            let zone = app
                .background_executor()
                .spawn(async {
                    #[cfg(not(target_family = "wasm"))]
                    let zone = jiff::tz::TimeZone::system().iana_name().map(str::to_owned);
                    #[cfg(target_family = "wasm")]
                    let zone = js_sys::Reflect::get(
                        &js_sys::Intl::DateTimeFormat::new(
                            &js_sys::Array::new(),
                            &js_sys::Object::new(),
                        )
                        .resolved_options(),
                        &"timeZone".into(),
                    )
                    .ok()
                    .and_then(|v| v.as_string());
                    zone
                })
                .await;
            if let Some(zone) = zone {
                let _ = weak.update(app, |s, cx| {
                    if let Some(f) = s
                        .ws_mut()
                        .flows
                        .as_mut()
                        .filter(|f| f.view.entity_id() == key)
                    {
                        f.zone = zone;
                        s.ws().workflow_catalog(cx);
                    }
                });
            }
        })
        .detach();
        cx.spawn_in(w, async move |weak, app| {
            while let Ok(event) = events.recv().await {
                let current = weak.update_in(app, |s, w, cx| {
                    let Some(view) = s
                        .ws()
                        .workflow_view()
                        .filter(|v| v.entity_id() == key)
                        .cloned()
                    else {
                        return false;
                    };
                    match event {
                        UpdateEvent::Host { id, method, args } => {
                            s.flow_host(id, method, args, w, cx)
                        }
                        UpdateEvent::Alert { run_id, alert } => {
                            s.workflow_alert(run_id, alert, w, cx)
                        }
                        update => {
                            s.ws().nav_index.clear();
                            if matches!(update, UpdateEvent::Clear) {
                                if let Some(f) = &mut s.ws_mut().flows {
                                    f.held.clear();
                                    f.releases.clear();
                                    f.calls.clear();
                                    f.starting.clear();
                                    f.pending = None;
                                    f.last = None;
                                }
                                #[cfg(not(target_family = "wasm"))]
                                {
                                    let _ =
                                        s.ws().workflow_action(Action::Sync(s.ws().store.seed()));
                                    s.ws().seed_workflow_accounts();
                                }
                            }
                            view.update(cx, |v, cx| v.receive(&update, w, cx));
                            if matches!(update, UpdateEvent::Clear) {
                                s.ws_mut().workflow_notice = None;
                                s.ws().workflow_catalog(cx);
                            }
                            if matches!(update, UpdateEvent::Index(_)) {
                                if let Some(f) = &mut s.ws_mut().flows {
                                    let registry = view.read(cx);
                                    f.starting.retain(|id| {
                                        !registry.chat_role(id).is_some_and(|r| r.owned)
                                    });
                                }
                                s.reconcile_flow(w, cx);
                                s.follow_alert(w, cx);
                                s.read_alerts(false, w, cx);
                                s.observe_alerts(w, cx);
                            }
                            if s.ws().sync.closing {
                                if let Some(error) = view.read(cx).save_error() {
                                    s.ws_mut().close_failed();
                                    s.warn(error.to_string(), cx);
                                } else {
                                    s.flush(w, cx)
                                }
                            }
                        }
                    }
                    cx.notify();
                    true
                });
                if !matches!(current, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
    fn showing_run(&self, run_id: &str, cx: &App) -> bool {
        let ws = self.ws();
        ws.page == Page::Chats
            && ws.workflow_mode()
            && !ws.screen_open()
            && ws
                .workflow_view()
                .is_some_and(|v| v.read(cx).run_id() == Some(run_id))
    }
    fn workflow_alert(
        &mut self,
        run_id: String,
        alert: studio_workflow::RunAlert,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = self.showing_run(&run_id, cx);
        if visible && self.alert_foreground(w) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        self.notify_workflow(&run_id, json!(&alert), w, cx);
        // An incoming index carries recent receipts from other devices,
        // even for runs that were already complete when this viewer joined.
        // Keep foreground notices for subsequent changes to known runs.
        if !visible
            && self
                .ws()
                .workflow_view()
                .is_some_and(|v| v.read(cx).summary(&run_id).is_some())
        {
            self.ws_mut().workflow_notice = Some((run_id, alert.title, alert.text));
            cx.notify();
        }
    }
    fn flow_event(&mut self, e: Event, w: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Action(action) => {
                if let Err(e) = self.ws().workflow_action(action) {
                    self.warn(e, cx)
                }
            }
            Event::Show {
                document_id,
                run_id,
                conversation_id,
                open_chat,
            } => {
                self.show_flow(
                    run_id.unwrap_or(document_id),
                    conversation_id,
                    open_chat,
                    w,
                    cx,
                );
            }
            Event::NewChat { settings, workflow } => self.new_flow_chat(settings, workflow, w, cx),
            Event::DraftChanged(value) => {
                if self.ws().workflow_mode() && self.ws().selected().is_none() {
                    self.ws_mut().fresh.extra.insert("workflow".into(), value);
                    self.capture_draft(cx);
                    self.schedule_save(w, cx)
                }
            }
            Event::Convert { kind, chat } => {
                let ws = self.ws();
                let (Some(view), Some(current)) = (ws.workflow_view(), ws.selected()) else {
                    return;
                };
                if ws.workflow_mode()
                    || ws.page != Page::Chats
                    || !workflows::Binding::can_convert(&chat, current)
                {
                    self.warn("The conversation changed. Open the menu again.", cx);
                    return;
                }
                if let Err(e) = view.update(cx, |v, cx| v.convert(kind, current, cx)) {
                    self.warn(e, cx);
                }
            }
            Event::Bound(binding) => {
                if let Err(e) = self.finish_binding(binding, w, cx) {
                    self.warn(e, cx)
                }
            }
            Event::BindFailed {
                document_id,
                message,
            } => {
                if let Some(f) = &mut self.ws_mut().flows
                    && f.pending
                        .as_ref()
                        .is_some_and(|p| p.document == document_id)
                {
                    f.pending = None;
                }
                self.warn(message, cx)
            }
            Event::OpenChat(id) => self.select_chat(&id, w, cx),
            Event::NeedChat(id) => self.supply_flow_chat(&id, cx),
            Event::NeedScreens(environment) => {
                if let Some(view) = self.ws().shelf_view() {
                    view.update(cx, |v, cx| v.request_choices(&environment, cx));
                }
            }
            Event::DeleteChats(ids) => {
                for id in ids {
                    if self.ws().store.get(&id).is_some() {
                        if let Err(e) = self.ws_mut().store.remove(&id) {
                            self.warn(e, cx);
                            continue;
                        }
                        self.ws_mut().clear_work(&id, cx);
                    }
                }
                self.flush(w, cx)
            }
            Event::Interview { form, response } => {
                if let Some(form) = form.upgrade() {
                    self.worker_interview(form, &response, w, cx)
                }
            }
            Event::Flash(message) => self.warn(message, cx),
            Event::Copied(ok) => self.flash(if ok { "Copied" } else { "Could not copy URL." }, cx),
            Event::Closed => {
                // Pairing swaps the workflow store even when the user is in
                // Connections. Never navigate away from an unrelated screen.
                if self.ws().workflow_mode() && self.ws().page == Page::Chats {
                    self.switch_workflows(false, w, cx)
                } else if let Some(f) = &mut self.ws_mut().flows {
                    f.active = false;
                    f.focus = None;
                }
            }
        }
        cx.notify();
    }
    pub(super) fn supply_flow_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(view) = ws.workflow_view().cloned() else {
            return;
        };
        // Playback reads the reply text, questions and form metadata, all
        // retained in a light chat. Opening the conversation itself still
        // loads its complete history through activate_selection.
        view.update(cx, |v, cx| match ws.store.snapshot(id) {
            Some(chat) => v.set_chat(chat, !ws.repos.index.listed(id), cx),
            None => v.chat_unavailable(id, cx),
        })
    }
}
