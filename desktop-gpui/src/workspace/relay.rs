//! Transport boundary for both the local client and Viewer. A desktop persists
//! imported changes before acknowledging them to the checkpoint worker. On the
//! web the bridge owns the IndexedDB transaction and the verified binding.
use super::*;
use studio_bridge::{Binding, Bridge, BridgeEvent as Event, Command, Phase, Presence};
use studio_domain::Patch;
mod pairing;
#[cfg(not(target_family = "wasm"))]
mod profiles;
#[cfg(not(target_family = "wasm"))]
mod publication;
#[cfg(not(target_family = "wasm"))]
mod replies;
mod roster;
#[cfg(not(target_family = "wasm"))]
pub(super) use profiles::PendingProfiles;
#[cfg(target_family = "wasm")]
mod signed_out;
#[cfg(target_family = "wasm")]
mod viewer;

#[derive(Default)]
pub(super) struct Link {
    #[cfg(target_family = "wasm")]
    install: signed_out::Install,
    pub(super) bridge: Option<Bridge>,
    sync: pairing::SyncPanel,
    #[cfg(not(target_family = "wasm"))]
    unclaimed: domain::UnclaimedReplies,
    pub(super) stopping: HashMap<String, String>,
    phase: Option<Phase>,
    detail: String,
    pub(super) binding: Option<Binding>,
    pub(super) computers: HashMap<String, Presence>,
    #[cfg(not(target_family = "wasm"))]
    outgoing: Option<Patch>,
    #[cfg(not(target_family = "wasm"))]
    pending: publication::Pending,
    #[cfg(not(target_family = "wasm"))]
    ack: Option<(u64, u64)>,
    #[cfg(not(target_family = "wasm"))]
    pending_drafts: Option<Drafts>,
    #[cfg(not(target_family = "wasm"))]
    urgent_drafts: Option<u64>,
    #[cfg(target_family = "wasm")]
    draft_guard: Option<studio_relay::DraftGuard>,
    #[cfg(target_family = "wasm")]
    draft_receipts: studio_relay::DraftReceipts,
    sent_drafts: u64,
}
impl Link {
    pub(super) fn status(&self) -> Option<Phase> {
        self.phase
    }
    pub(super) fn send(&self, action: Command) -> Result<(), String> {
        self.bridge
            .as_ref()
            .ok_or("Workspace service unavailable.")?
            .send(action)
    }
    pub(super) fn connected(&self) -> bool {
        self.binding.is_some() && self.phase != Some(Phase::SigningOut)
    }
    fn send_drafts(&mut self, drafts: &Drafts) -> Result<bool, String> {
        let changes = drafts.edits_after(self.sent_drafts);
        let changed = !changes.is_empty();
        let revision = drafts.revision();
        for draft in changes {
            let details = draft.details();
            #[cfg(target_family = "wasm")]
            let (key, version) = (
                draft.key.clone(),
                studio_relay::DraftReceipts::version(draft.updated_at, &draft.text),
            );
            self.send(Command::Draft {
                key: draft.key,
                text: draft.text,
                details,
                updated_at: draft.updated_at,
                revision,
            })?;
            #[cfg(target_family = "wasm")]
            self.draft_receipts.submitted(revision, key, version);
        }
        self.sent_drafts = revision;
        Ok(changed)
    }
}
impl Workspace {
    pub(super) fn remote_request(
        &self,
        id: String,
        method: &str,
        mut args: Value,
    ) -> Result<(), String> {
        // The command accepts Option<u64>. The relay distinguishes a
        // missing head (whole document) from an invalid null or zero.
        if method == "read_tool_output_document"
            && let Some(map) = args.as_object_mut()
            && map.get("head").is_some_and(Value::is_null)
        {
            map.remove("head");
        }
        let method = match method {
            "list_models" => "models",
            "read_usage" => "usage",
            "manage_account" => "account",
            "generate_title" => "title",
            "generate_folder_icon" => "folderIcon",
            "list_folders" => "folders",
            "read_context" => "context",
            "check_context_change" => {
                let selected = args["connectionId"]
                    .as_str()
                    .and_then(|id| self.store.meta.fleet.connection(id))
                    .ok_or("Account unavailable.")?;
                let owner = self.store.meta.fleet.host_of(&selected.environment_id);
                if !self.link.connected()
                    || !self
                        .link
                        .computers
                        .get(owner)
                        .is_some_and(|host| host.online)
                {
                    return Err(
                        "Computer offline. Reconnect before changing shared context.".into(),
                    );
                }
                // Older 1.x hosts require a model for this method. Leave it
                // absent so they cannot mistake the check for an inventory.
                args["op"] = json!("checkContextChange");
                "context"
            }
            "search_mentions" => "mentions",
            "manage_mcp" => "mcp",
            "manage_plugins" => "plugins",
            "read_native_instructions" => "nativeInstructions",
            "read_tool_output" => "toolOutput",
            "read_tool_output_image" => "toolOutputImage",
            "read_tool_output_model" => "toolOutputModel",
            "read_tool_output_model_views" => "toolOutputModelViews",
            "read_tool_output_table" => "toolOutputTable",
            "read_tool_output_document" => "toolOutputDocument",
            "read_tool_output_file" => "toolOutputFile",
            "answer_question" => "answer",
            "manage_elicitation" => "elicitation",
            "steer_run" => "steer",
            "manage_screen" => "screens",
            "manage_repository" => "repository",
            "undo_files" => "undoFiles",
            "release_conversation" => "release",
            "sign_in" => "signIn",
            "sign_in_code" => "signInCode",
            _ => return Err("This action requires the desktop app.".into()),
        };
        if !self.link.connected() {
            return Err("Computer offline.".into());
        }
        self.link.send(Command::Request {
            id,
            method: method.into(),
            args,
        })
    }
    pub(super) fn remote_run(&self, run: Option<Dispatch>) -> Result<(), String> {
        let run = run.ok_or("The reply can only be resumed on its own computer.")?;
        self.link.send(Command::Run(run))
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn local_workflow_presence(&self) -> Presence {
        let connections = self
            .statuses
            .iter()
            .filter(|(id, _)| self.local(id))
            .map(|(id, state)| studio_bridge::ConnectionStatus {
                connection_id: id.clone(),
                installed: state["installed"] == true,
                auth: state["auth"].as_str().unwrap_or("unknown").to_owned(),
                version: state["version"].as_str().map(str::to_owned),
                detail: state["detail"].as_str().unwrap_or_default().to_owned(),
            })
            .collect();
        let running = self
            .running
            .iter()
            .filter(|(_, task)| !task.remote)
            .map(|(id, _)| id.clone())
            .collect();
        let mut features = vec!["signIn".to_owned()];
        let mut start = None;
        if let Some(host) = &self.native {
            if host.server {
                features.push("server".to_owned());
            } else {
                start.clone_from(&host.start_id);
            }
        }
        Presence {
            environment_id: self.environment.clone(),
            online: true,
            seen_at: millis(),
            connections,
            running,
            features,
            queues: true,
            repositories: true,
            start,
            // Workflows consume Usage events separately. Keep these two
            // heartbeat-only payloads out of the local driver.
            monitoring: Vec::new(),
            account_updates: Vec::new(),
        }
    }
    #[cfg(not(target_family = "wasm"))]
    fn workflow_presence(&self, local: Presence) -> Result<(), String> {
        let mut available = vec![local];
        if self.link.connected() {
            available.extend(
                self.link
                    .computers
                    .values()
                    .filter(|p| p.environment_id != self.environment)
                    .cloned(),
            );
        }
        self.workflow_action(studio_workflow::WorkflowAction::Presence(available))
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn advertise(&self) {
        let local = self.local_workflow_presence();
        if self.link.connected() {
            let mut details = json!({
                "connections":local.connections,"running":local.running,"monitoring":self.work.monitored,
                "accountUpdates":self.live_readings(),"features":local.features,
                "queues":local.queues,"repositories":local.repositories
            });
            if let Some(start) = local.start.as_deref() {
                details["start"] = start.into();
            }
            let _ = self.link.send(Command::Presence(details));
        }
        if self.flows.is_some() {
            let _ = self.workflow_presence(local);
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn prepare_save(&mut self) {
        if self.link.bridge.is_some() {
            self.link.outgoing = self.store.outgoing();
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn saved_patch(&mut self, rev: u64) -> Result<(), String> {
        if let Some(patch) = self.link.outgoing.take() {
            self.link.publish(patch)?;
            self.hydrated.publishing(rev);
        }
        if let Some((r, id)) = self.link.ack
            && r <= rev
        {
            self.link.send(Command::SavedLocal(id))?;
            self.link.ack = None;
        }
        Ok(())
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn prepare_drafts(&mut self) {
        self.link.pending_drafts = Some(self.drafts.clone());
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn expedite_drafts(&mut self) -> Result<(), String> {
        if self.link.connected() {
            let revision = self.drafts.revision();
            if self.sync.drafted != revision {
                // Windows must first save this revision to the local profile.
                self.link.urgent_drafts = Some(revision);
            } else if self.link.sent_drafts != 0 {
                // The disk acknowledgement may already have reached us while
                // the exchange is still waiting on its usual typing timer.
                self.link.send(Command::Flush)?;
            }
        }
        Ok(())
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn saved_drafts(&mut self, hidden: bool) -> Result<(), String> {
        if let Some(snapshot) = self.link.pending_drafts.take()
            && self.link.connected()
        {
            let urgent = self
                .link
                .urgent_drafts
                .is_some_and(|v| snapshot.revision() >= v);
            if urgent {
                self.link.urgent_drafts = None;
            }
            if self.link.send_drafts(&snapshot)? && (urgent || hidden) {
                self.link.send(Command::Flush)?;
            }
        }
        Ok(())
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn publish(&self, patch: Patch) -> Result<(), String> {
        self.link.send(Command::Publish(patch))
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn publish_drafts(&mut self) -> Result<bool, String> {
        let sent = self.link.send_drafts(&self.drafts)?;
        if sent {
            self.link.send(Command::Flush)?;
        }
        Ok(sent)
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn viewing(&self, id: &str) {
        let _ = self.link.send(Command::Viewing(id.to_owned()));
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn hydrate_remote(&self, id: String) -> Result<(), String> {
        self.link.send(Command::Hydrate(id))
    }
    // Presence may finish populating the menu. Only user intent or a
    // remembered place can choose an execution environment and account.
    pub(super) fn select_default(&mut self) {
        if self.selected().is_none()
            && self.location().is_none()
            && self.fresh.computer_id.is_empty()
        {
            self.fresh.computer_id = self.initial_computer();
        }
    }
}

impl Studio {
    pub(super) fn setup_bridge(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        let (bridge, stream) = Bridge::viewer();
        #[cfg(not(target_family = "wasm"))]
        let (bridge, stream) = {
            let Some(host) = &self.ws().native else {
                return;
            };
            let Some(profile) = crate::profile_dir() else {
                return;
            };
            if native::installed_verification().is_some() {
                return;
            }
            let here = self.ws().environment.clone();
            if std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_some() {
                Bridge::isolated(host.client.clone(), here, profile.to_owned())
            } else {
                Bridge::desktop(host.client.clone(), here, profile.to_owned())
            }
        };
        let ws = self.ws_mut();
        ws.link.bridge = Some(bridge);
        ws.link.phase = Some(Phase::Restoring);
        #[cfg(not(target_family = "wasm"))]
        if let Err(e) = ws.link.send(Command::Seed(ws.store.seed())) {
            ws.warning = Some(e);
        } else {
            ws.store.mark_published(ws.store.revision());
        }
        if let Err(e) = ws.link.send(Command::Restore) {
            ws.error = Some(e);
        }
        #[cfg(not(target_family = "wasm"))]
        self.start_flows(w, cx);
        cx.spawn_in(w, async move |weak, app| {
            while let Ok(event) = stream.recv().await {
                if weak
                    .update_in(app, |s, w, cx| {
                        if let Err(e) = s.relay_event(event, w, cx) {
                            s.warn(e, cx);
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }
    fn relay_event(
        &mut self,
        event: Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match event {
            Event::Connection { phase, detail } => {
                let ws = self.ws_mut();
                if phase != Phase::Connected {
                    ws.pending_submit = None;
                }
                let reports_changed = match phase {
                    Phase::SigningOut | Phase::Disconnected => ws.alerts.reports.forget(millis()),
                    Phase::Reconnecting => ws.alerts.reports.unheard(),
                    _ => false,
                };
                if matches!(phase, Phase::SigningOut | Phase::Disconnected) {
                    ws.cancel_login_sessions();
                    ws.reset_administration();
                    ws.link.sync = Default::default();
                    ws.link.binding = None;
                    ws.link.computers.clear();
                    ws.link.stopping.clear();
                    ws.balance.changed();
                    #[cfg(target_family = "wasm")]
                    if ws.ready || phase == Phase::SigningOut {
                        self.clear_viewer(w, cx);
                    }
                    #[cfg(not(target_family = "wasm"))]
                    {
                        ws.link.unclaimed = Default::default();
                        ws.link.urgent_drafts = None;
                        let here = ws.environment.clone();
                        let fleet = &ws.store.meta.fleet;
                        ws.statuses.retain(|id, _| {
                            fleet
                                .connection(id)
                                .is_some_and(|c| fleet.host_of(&c.environment_id) == here)
                        });
                        ws.advertise();
                    }
                }
                #[cfg(not(target_family = "wasm"))]
                if matches!(phase, Phase::SigningOut | Phase::Disconnected) {
                    self.rebind_screens(w, cx);
                }
                if reports_changed {
                    self.observe_alerts(w, cx);
                    cx.notify();
                }
                let ws = self.ws_mut();
                if ws.link.phase == Some(phase) && ws.link.detail == detail {
                    return Ok(());
                }
                let returning = ws.link.phase == Some(Phase::Reconnecting);
                ws.link.phase = Some(phase);
                ws.link.detail = detail;
                if phase == Phase::Connected {
                    ws.settle_work(cx);
                    // A heartbeat attempted while offline does not establish
                    // ownership or withdraw notices read on another device.
                    if returning {
                        self.read_alerts(true, w, cx);
                    }
                    self.reconcile_queues(w, cx);
                }
            }
            Event::SyncStatus(status) => {
                if status.problem.is_some() && self.ws_mut().alerts.reports.unheard() {
                    self.observe_alerts(w, cx);
                    cx.notify();
                }
                self.relay_sync_status(status, cx);
                return Ok(());
            }
            Event::Ready {
                binding,
                environment_id,
            } => {
                let ws = self.ws_mut();
                if !cfg!(target_family = "wasm") && ws.environment != environment_id {
                    return Err("The paired computer changed.".into());
                }
                ws.environment = environment_id;
                ws.reset_administration();
                ws.link.sync = Default::default();
                ws.link.binding = Some(binding);
                ws.link.stopping.clear();
                #[cfg(not(target_family = "wasm"))]
                {
                    ws.link.unclaimed = Default::default();
                    for chat in ws.store.chats() {
                        ws.link.unclaimed.observe(chat);
                    }
                }
                ws.link.detail.clear();
                #[cfg(not(target_family = "wasm"))]
                self.rebind_screens(w, cx);
                self.read_alerts(true, w, cx);
                #[cfg(not(target_family = "wasm"))]
                {
                    self.ws().advertise();
                    if self.ws().panel == Some(Panel::Relay) {
                        self.dismiss_panel(w, cx);
                    }
                }
            }
            #[cfg(target_family = "wasm")]
            Event::ViewerPreferences(preferences) => {
                // The bridge has verified this binding but has not yet supplied
                // the initial fleet. Restore only this device's defaults.
                let ws = self.ws_mut();
                if ws.link.connected() && !ws.ready {
                    Arc::make_mut(&mut ws.store.meta).preferences = preferences;
                }
            }
            Event::Changes {
                changes_id,
                receipt,
                meta,
                upsert,
                remove,
                drafts,
                kept,
                #[cfg(target_family = "wasm")]
                display,
                #[cfg(target_family = "wasm")]
                display_source,
            } => {
                let ws = self.ws_mut();
                if !ws.link.connected() {
                    return Ok(());
                }
                #[cfg(not(target_family = "wasm"))]
                let (upsert, remove) = ws.link.pending.current(upsert, remove);
                let first = !ws.ready;
                let meta = meta.filter(|_| first || ws.store.accepts_shared_meta());
                let selected = ws.active.clone();
                let changed = upsert.iter().any(|c| c.id == selected);
                for chat in &upsert {
                    #[cfg(not(target_family = "wasm"))]
                    ws.link.unclaimed.observe(chat);
                    ws.work.history.update(cx, |h, _| h.invalidate(&chat.id));
                }
                let now = millis();
                let checks = if first {
                    vec![]
                } else {
                    upsert
                        .iter()
                        .filter_map(|c| {
                            studio_alerts::Completion::incoming(ws.store.get(&c.id), c, now)
                        })
                        .collect::<Vec<_>>()
                };
                let alerts = meta.is_some()
                    || !remove.is_empty()
                    || upsert.iter().any(|c| ws.changes_alert(c));
                let key = ws.key();
                let before = ws.drafts.text(&key).to_owned();
                let mut next_drafts = ws.drafts.clone();
                #[cfg(target_family = "wasm")]
                let mut settled = Vec::new();
                for draft in drafts {
                    #[cfg(target_family = "wasm")]
                    let key = draft["key"].as_str().map(str::to_owned);
                    next_drafts.received(draft)?;
                    #[cfg(target_family = "wasm")]
                    if let Some(key) = key
                        && next_drafts.edit_base(&key).is_none()
                    {
                        settled.push(key);
                    }
                }
                let removed = remove
                    .iter()
                    .filter_map(|id| ws.store.snapshot(id))
                    .collect::<Vec<_>>();
                let completed = if first {
                    vec![]
                } else {
                    upsert
                        .iter()
                        .filter(|chat| {
                            chat.running().is_none()
                                && ws
                                    .store
                                    .get(&chat.id)
                                    .is_some_and(|c| c.running().is_some())
                        })
                        .map(|c| c.id.clone())
                        .collect::<Vec<_>>()
                };
                #[cfg(target_family = "wasm")]
                let charts = upsert.clone();
                let previous = meta.as_ref().map(|_| ws.store.meta.clone());
                let pages = ws
                    .content
                    .page_chats()
                    .filter(|id| meta.is_some() || upsert.iter().any(|c| &c.id == *id))
                    .cloned()
                    .collect::<Vec<_>>();
                ws.store.receive(
                    meta.as_ref(),
                    upsert,
                    &remove,
                    kept,
                    !cfg!(target_family = "wasm"),
                )?;
                receipt.applied(&ws.store);
                for id in pages {
                    ws.refresh_pages(&id);
                }
                for check in checks {
                    if ws
                        .store
                        .get(&check.chat)
                        .is_some_and(|chat| check.matches(chat))
                    {
                        ws.monitor_completion(&check.chat, now);
                    }
                }
                // A live reducer can skip a poll just before its final save.
                // Keep the downloaded body outside Store until that exact
                // editor correction arrives. A new base, navigation or delete
                // invalidates the handoff even if the Markdown is identical.
                #[cfg(target_family = "wasm")]
                if let Some(incoming) = charts.iter().find(|row| row.id == selected) {
                    let previous = ws.hydrated.deferred.take();
                    let body = display.or_else(|| {
                        let (old, body) = previous?;
                        old.matches(&selected, display_source.as_ref()?)
                            .then_some(body)
                    });
                    if let Some(body) = body.filter(|c| c.id == selected)
                        && !ws.loading.contains(&selected)
                    {
                        if ws
                            .store
                            .get(&selected)
                            .is_some_and(|current| std::ptr::eq(current, incoming.as_ref()))
                        {
                            if ws.store.is_light(&selected) {
                                // Store independently checks the message and run
                                // ids, authors, text and rewind before mutation.
                                let _ = ws.restore_recorded(&selected, Arc::unwrap_or_clone(body));
                            }
                        } else if let Some(source) = display_source {
                            ws.hydrated.deferred = Some((source, body));
                        }
                    }
                } else if remove.contains(&selected) {
                    ws.hydrated.deferred = None;
                }
                let mut close_login = false;
                if let Some(old) = previous {
                    let retired = roster::invalidated(&old.fleet, &ws.store.meta.fleet);
                    for id in &retired {
                        close_login |= matches!(&ws.panel, Some(Panel::SignIn(open)) if open == id);
                        ws.forget_connection(id);
                    }
                    #[cfg(not(target_family = "wasm"))]
                    {
                        let profiles = ws.sync.profiles.stage(
                            &old.fleet,
                            &ws.store.meta.fleet,
                            &retired,
                            &ws.environment,
                            ws.store.revision(),
                        );
                        for id in &profiles {
                            ws.statuses.remove(id);
                            ws.store.models.remove(id);
                        }
                        if !retired.is_empty() || !profiles.is_empty() {
                            ws.balance.changed();
                            ws.advertise();
                        }
                    }
                }
                ws.link.stopping.retain(|run, id| {
                    ws.store.get(id).and_then(Conversation::active_run) == Some(run.as_str())
                });
                for id in &remove {
                    if ws.store.get(id).is_none() {
                        ws.clear_work(id, cx);
                    }
                }
                if first || meta.is_some() {
                    ws.assign_colors();
                }
                ws.update_comparisons();
                ws.drafts = next_drafts;
                #[cfg(target_family = "wasm")]
                for key in settled {
                    ws.link.draft_receipts.received(&key);
                }
                #[cfg(not(target_family = "wasm"))]
                if let Some(ack) = ws.link.received(&ws.store, changes_id) {
                    ws.link.send(ack)?;
                }
                #[cfg(target_family = "wasm")]
                let _ = changes_id;
                if first {
                    ws.error = None;
                    ws.ready = true;
                    self.install_prose(w, cx);
                    self.start_viewers(w, cx);
                    self.start_flows(w, cx);
                    self.start_usage(w, cx);
                    self.start_reports(w, cx);
                    self.start_screens(w, cx);
                    self.resume_selection(w, cx);
                    self.start_alerts(w, cx);
                    #[cfg(target_family = "wasm")]
                    self.guard_draft_reload(cx);
                    self.restore_limits(w, cx);
                } else {
                    let replacement = ws.drafts.text(&key).to_owned();
                    if before != replacement {
                        ws.pending_submit = None;
                        if let Some(scratch) = ws.drafts.get(&key).and_then(|d| d.scratch.clone()) {
                            ws.fresh = scratch;
                        }
                        self.compose
                            .update(cx, |e, cx| e.set_value(replacement, w, cx));
                    }
                    if remove.contains(&selected) && self.ws().store.get(&selected).is_none() {
                        self.ws_mut().active.clear();
                        self.new_chat(None, w, cx);
                    } else if changed {
                        self.refresh_rows(false);
                        self.hydrate(selected, cx);
                    }
                }
                self.reconcile_steering(w, cx);
                if close_login {
                    self.dismiss_panel(w, cx);
                }
                for old in removed {
                    if self.ws().store.get(&old.id).is_none() {
                        self.ws_mut().cancel_name(&old.id);
                        self.drop_repository_chat(&old, cx);
                    }
                }
                if !completed.is_empty() {
                    self.after_save(
                        w,
                        cx,
                        Box::new(move |s, result, w, cx| {
                            if result.is_ok() && !s.ws().sync.closing {
                                for id in completed {
                                    s.advance_comparison(&id, w, cx);
                                }
                            }
                        }),
                    );
                }
                self.ws_mut().select_default();
                if !first && meta.is_some() {
                    self.ws().screen_hosts(cx);
                }
                if first || meta.is_some() || !remove.is_empty() {
                    self.ws().workflow_catalog(cx);
                }
                #[cfg(target_family = "wasm")]
                {
                    self.ws().workflow_chats(&charts, cx);
                    if !first && (!charts.is_empty() || meta.is_some() || !remove.is_empty()) {
                        self.ws_mut().report_changes(&charts, cx)
                    }
                }
                self.reconcile_flow(w, cx);
                self.reconcile_interviews(w, cx);
                self.reconcile_queues(w, cx);
                if alerts && !first {
                    self.restore_limits(w, cx);
                    self.read_alerts(false, w, cx);
                    self.observe_alerts(w, cx);
                }
                self.follow_alert(w, cx);
                self.update_hint(w, cx);
                self.flush(w, cx);
                if first || meta.is_some() {
                    self.prune_usage(cx);
                    self.sync_instruction_fields(w, cx);
                    self.refresh_accounts(w, cx);
                }
            }
            #[cfg(target_family = "wasm")]
            Event::SaveFailed { revision, error } => {
                if self.ws().sync.saving == Some(revision) {
                    self.signal(Signal::Saved(revision, Err(error)), w, cx);
                }
            }
            #[cfg(target_family = "wasm")]
            Event::DraftSaveFailed { revision, error } => {
                let ws = self.ws_mut();
                if ws.sync.drafting == Some(revision) {
                    // Retry all edits since the last actual IndexedDB commit.
                    ws.link.sent_drafts = ws.sync.drafted;
                    ws.link.draft_receipts.completed(revision, false);
                    self.signal(Signal::DraftsSaved(revision, Err(error)), w, cx);
                }
            }
            Event::Saved(rev) => {
                self.ws_mut().store.mark_published(rev);
                self.signal(Signal::Saved(rev, Ok(())), w, cx);
            }
            Event::DraftsSaved(rev) => {
                #[cfg(target_family = "wasm")]
                {
                    let ws = self.ws_mut();
                    if ws.sync.drafting != Some(rev) {
                        return Ok(());
                    }
                    ws.link.draft_receipts.completed(rev, true);
                    if rev == ws.drafts.revision()
                        && let Some(guard) = &ws.link.draft_guard
                    {
                        guard.saved();
                    }
                }
                self.signal(Signal::DraftsSaved(rev, Ok(())), w, cx)
            }
            #[cfg(not(target_family = "wasm"))]
            Event::Published(rev) => {
                let ws = self.ws_mut();
                ws.store.mark_published(rev);
                ws.link.pending.published(rev, &ws.store);
                ws.hydrated.published(rev);
                ws.settle_work(cx);
                return Ok(());
            }
            #[cfg(not(target_family = "wasm"))]
            Event::ReplyChecked { check, absent } => {
                self.checked_reply(check, absent, w, cx);
                return Ok(());
            }
            Event::Presence(items) => {
                #[cfg(not(target_family = "wasm"))]
                self.ws_mut().check_unclaimed(None);
                for peer in &items {
                    if peer.online && peer.environment_id != self.ws().environment {
                        for event in &peer.account_updates {
                            self.live_usage(&peer.environment_id, event.clone(), w, cx);
                        }
                    }
                }
                let ws = self.ws_mut();
                let mut map = HashMap::new();
                let reports_changed = ws.hear_monitors(&items);
                for env in items {
                    map.insert(env.environment_id.clone(), env);
                }
                let mut updates = Vec::new();
                let mut refresh = Vec::new();
                for c in &ws.store.meta.fleet.connections {
                    if ws.local(&c.id) {
                        continue;
                    }
                    let host = ws.store.meta.fleet.host_of(&c.environment_id);
                    let state = map
                        .get(host)
                        .filter(|e| e.online)
                        .and_then(|e| e.connections.iter().find(|v| v.connection_id == c.id))
                        .map(|account| json!(account))
                        .unwrap_or_else(
                            || json!({"installed":false,"auth":"unknown","offline":true}),
                        );
                    if &state != ws.status(&c.id) {
                        if state["auth"] == "ready" && state["installed"] == true {
                            refresh.push(c.id.clone());
                        }
                        updates.push((c.id.clone(), state));
                    }
                }
                let dirty = map.len() != ws.link.computers.len()
                    || map.iter().any(|(id, p)| {
                        ws.link.computers.get(id).is_none_or(|old| {
                            old.online != p.online
                                || old.features != p.features
                                || old.queues != p.queues
                        })
                    });
                ws.link.computers = map;
                if dirty || !updates.is_empty() {
                    ws.balance.changed();
                }
                if dirty {
                    ws.screen_hosts(cx)
                }
                if ws.flows.is_some() {
                    // Local account checks outrank a stale relay echo. An
                    // unpaired computer also runs workflows on its own.
                    #[cfg(not(target_family = "wasm"))]
                    ws.workflow_presence(ws.local_workflow_presence())?;
                    #[cfg(target_family = "wasm")]
                    ws.workflow_action(studio_workflow::WorkflowAction::Presence(
                        ws.link.computers.values().cloned().collect(),
                    ))?;
                    if dirty {
                        ws.workflow_catalog(cx)
                    }
                }
                if reports_changed {
                    self.observe_alerts(w, cx);
                    cx.notify();
                }
                let ws = self.ws_mut();
                if updates.is_empty() {
                    if dirty {
                        self.reconcile_queues(w, cx);
                    }
                    return Ok(());
                }
                ws.statuses.extend(updates);
                if ws.ready {
                    ws.select_default();
                    for id in refresh {
                        self.account_info(id, w, cx);
                    }
                    self.reconcile_queues(w, cx);
                }
            }
            Event::Full(chat) => {
                let id = chat.id.clone();
                self.signal(
                    Signal::Full(id, Ok(Box::new(Arc::unwrap_or_clone(chat)))),
                    w,
                    cx,
                );
            }
            Event::HydrationFailed { id, error } => {
                self.signal(Signal::Full(id, Err(error)), w, cx)
            }
            #[cfg(not(target_family = "wasm"))]
            Event::Offer {
                chat_id,
                run_id,
                turn,
            } => self.ws_mut().offer_handoff(chat_id, run_id, turn, None)?,
            Event::Follow { chat_id, run_id } => {
                let ws = self.ws_mut();
                ws.store.follow(&chat_id, &run_id)?;
                ws.link.stopping.remove(&run_id);
                let message = ws
                    .store
                    .get(&chat_id)
                    .and_then(Conversation::running)
                    .ok_or("Missing reply.")?;
                let connection = message
                    .settings
                    .as_ref()
                    .and_then(|a| a.connection_id.clone())
                    .ok_or("Missing connection.")?;
                ws.running.insert(
                    run_id,
                    Task {
                        started: Instant::now(),
                        stopping: false,
                        remote: true,
                        connection,
                    },
                );
                if ws.active == chat_id {
                    self.refresh_rows(false);
                    self.update_hint(w, cx);
                }
            }
            Event::RunEvent { run_id, event } => {
                self.signal(Signal::Run(run_id, RunEvent::from_wire(event)), w, cx)
            }
            Event::Finished { run_id, result } => {
                self.signal(Signal::Finished(run_id, result), w, cx)
            }
            Event::CancelFailed { id, error } => {
                self.ws_mut().link.stopping.remove(&id);
                if self.ws_mut().logins.cancel_failed(&id, &error) {
                    cx.notify();
                } else {
                    self.remote_cancel_failed(&id, error, cx);
                }
            }
            Event::RequestEvent { id, event } => {
                if event["phase"].is_string() {
                    self.remote_login_event(&id, event, w, cx);
                } else {
                    self.signal(Signal::App(id, event), w, cx);
                }
            }
            #[cfg(not(target_family = "wasm"))]
            Event::ModelViews { args, respond } => self.render_views(args, respond),
            Event::Response { id, result } => {
                self.signal(Signal::Result(id, result), w, cx);
            }
            Event::Image { id, result } => {
                self.loaded_image(id, result, cx);
            }
            Event::Error(e) => {
                if !self.ws_mut().link.sync.reported(&e) {
                    return Err(e);
                }
            }
        }
        cx.notify();
        Ok(())
    }
}
