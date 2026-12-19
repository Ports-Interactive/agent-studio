//! Bind the local reservation broker to a single workspace. A viewer never
//! queries a remote computer for its state or asks it to control power.
use super::*;
use crate::capacity::{self as pc, Capacity, Event, Names, Waiting};
use studio_capacity::{
    Job, RowState,
    shutdown::{Continue, Work},
};
use studio_usage as quota;

pub(super) struct Binding {
    pub(super) view: Entity<Capacity>,
    preparing: Option<u64>,
    allow_power: bool,
}
impl Binding {
    pub(super) fn new(
        inspect: Option<probe::Probe>,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) -> Self {
        let view = cx.new(|cx| {
            let mut view = Capacity::new(w, cx);
            if let Some(p) = inspect {
                view = view.inspect(move |key| p.bounds(key.into()).into_any_element());
            }
            view
        });
        let owner = view.entity_id();
        cx.subscribe_in(&view, w, move |s, _, event: &Event, w, cx| {
            if s.ws().capacity.view.entity_id() == owner && !s.ws().pc_closed() {
                s.capacity_event(event.clone(), w, cx);
            }
        })
        .detach();
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Self {
            view,
            preparing: None,
            allow_power: false,
        }
    }
}
impl Workspace {
    fn pc_closed(&self) -> bool {
        #[cfg(not(target_family = "wasm"))]
        {
            self.sync.closed
        }
        #[cfg(target_family = "wasm")]
        {
            true
        }
    }
    fn pc_names(&self, cx: &App) -> Names {
        let mut names = Names::default();
        for id in self.capacity.view.read(cx).participants() {
            match Job::parse(id) {
                Some(Job::Train(_)) => {}
                Some(Job::Workflow(key)) => {
                    if let Some(workflow) =
                        self.workflow_view().and_then(|v| v.read(cx).summary(key))
                    {
                        names.workflows.insert(key.into(), workflow.title.clone());
                    }
                }
                Some(Job::Screen(key)) => {
                    if let Some(title) = self.shelf_view().and_then(|v| v.read(cx).title_for(key)) {
                        names.screens.insert(key.into(), title.into());
                    }
                }
                None => {
                    if let Some(chat) = self.store.get(id) {
                        names.chats.insert(id.into(), chat.title.clone());
                    }
                }
            }
        }
        names
    }
    fn pc_save_status(&self, cx: &App) -> Result<bool, String> {
        if !self.ready || self.sync.closing || self.pc_closed() {
            return Err("Workspace unavailable.".into());
        }
        let workflow = self.workflow_view().map(|v| v.read(cx));
        if let Some(error) = self
            .sync
            .fault
            .as_deref()
            .or(self.sync.draft_fault.as_deref())
            .or_else(|| workflow.and_then(|v| v.save_error()))
        {
            return Err(error.to_owned());
        }
        Ok(!self.saving()
            && !self.store.unsaved()
            && self.sync.drafted == self.drafts.revision()
            && workflow.is_none_or(|v| !v.busy()))
    }
    fn queue_here(&self, chat: &Conversation, item: &domain::Queued) -> bool {
        if item.flag("held") {
            return false;
        }
        let fleet = &self.store.meta.fleet;
        let host = chat
            .settings
            .connection_id
            .as_deref()
            .and_then(|id| fleet.connection(id))
            .map(|c| fleet.host_of(&c.environment_id))
            .or_else(|| chat.location.as_ref().map(|l| fleet.host_of(l.target())));
        host == Some(&self.environment)
            || item.from == self.environment
                && host.is_none_or(|env| self.link.computers.get(env).is_some_and(|p| !p.queues))
    }
    // The host list includes replies served here for other computers. The
    // local map adds starts which are still waiting for their durable save.
    fn pc_waiting(&self, running: &[String], cx: &App) -> Waiting {
        let mut chats = running.iter().map(String::as_str).collect::<HashSet<_>>();
        let now = millis();
        for (run, task) in &self.running {
            if !task.remote || self.local(&task.connection) {
                chats.insert(self.store.owner(run).unwrap_or(run));
            }
        }
        // A parked provider can start a turn while the window is processing a
        // monitor callback. A detached process or an idle monitor alone never
        // extends the watch, and a monitor on a peer belongs to that peer.
        for (id, snapshot) in &self.work.background {
            if !self.work.monitored.contains(id) && !snapshot["own"].is_object() {
                continue;
            }
            if self
                .alerts
                .reports
                .keeper(id, now)
                .is_some_and(|owner| owner != self.environment)
                && !self.work.monitored.contains(id)
            {
                continue;
            }
            if let Some(chat) = self.store.get(id)
                && let Some(reply) = chat.running()
                && reply
                    .settings
                    .as_ref()
                    .unwrap_or(&chat.settings)
                    .connection_id
                    .as_deref()
                    .is_none_or(|c| self.local(c))
            {
                chats.insert(id);
            }
        }
        let queued = self
            .store
            .meta
            .queued_messages
            .iter()
            .flatten()
            .filter_map(|item| {
                self.store
                    .get(&item.conversation_id)
                    .filter(|c| self.queue_here(c, item))
                    .map(|c| c.id.as_str())
            })
            .collect::<HashSet<_>>();
        for id in &queued {
            if self
                .store
                .get(id)
                .is_some_and(|chat| chat.running().is_some())
            {
                chats.insert(id);
            }
        }
        for chat in self.planned_chats() {
            let id = chat.id.as_str();
            if chats.contains(id) || queued.contains(id) {
                continue;
            }
            let plan = quota::limited_reply(chat)
                .and_then(quota::auto_continue)
                .map(|p| Continue {
                    disabled: p.off,
                    held: p.held,
                    reset: quota::planned_reset(&p),
                });
            let workflow = self.owned_by_flow(id, cx)
                || self
                    .workflow_view()
                    .is_some_and(|v| v.read(cx).chat_role(id).is_some());
            let fleet = &self.store.meta.fleet;
            let continues_here =
                quota::drives_continue(chat, fleet, Some(&self.environment), workflow)
                    && fleet
                        .validate_selection(&chat.settings, chat.location.as_ref())
                        .is_ok_and(|connection| self.authenticated(&connection.id));
            if (Work {
                queued: false,
                replying: false,
                continues_here,
                plan,
            })
            .unfinished(now)
            {
                chats.insert(id);
            }
        }
        Waiting {
            chats: chats.len(),
            workflows: self.flows.as_ref().map_or(0, |f| f.service.driven_runs()),
        }
    }
}

impl Studio {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn start_capacity(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = &self.ws().native else {
            return;
        };
        let server = host.server;
        let permit = !server
            && self.ws().inspect.is_none()
            && native::installed_verification().is_none()
            && std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_none();
        self.ws_mut().capacity.allow_power = permit;
        self.capacity_visibility(w, cx);
        self.capacity_appearance(w, cx);
        self.ws()
            .capacity
            .view
            .update(cx, |view, cx| view.start(server, w, cx));
    }
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn capacity_visibility(&self, w: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_workspace(w);
        self.ws().capacity.view.update(cx, |v, cx| {
            v.visibility(visible, w.is_window_active(), w, cx)
        });
    }
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn capacity_appearance(&self, w: &mut Window, cx: &mut Context<Self>) {
        let style = match self.look.meters() {
            MeterStyle::Bars => pc::Style::Bars,
            MeterStyle::Compact => pc::Style::Compact,
            MeterStyle::Button => pc::Style::Button,
            MeterStyle::Off => pc::Style::Off,
        };
        let motion = self.look.sidebar_motion();
        self.ws()
            .capacity
            .view
            .update(cx, |view, cx| view.meters(style, motion, w, cx));
    }
    pub(super) fn pc_snapshot(&self, data: Value, w: &mut Window, cx: &mut Context<Self>) {
        if self.has_reservations(cx) {
            self.ws()
                .capacity
                .view
                .update(cx, |v, cx| v.snapshot(data, w, cx));
        }
    }
    pub(crate) fn has_reservations(&self, cx: &App) -> bool {
        self.ws().capacity.view.read(cx).available()
    }
    pub(crate) fn open_reservations(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.has_reservations(cx) {
            self.ws()
                .capacity
                .view
                .update(cx, |view, cx| view.show(pc::Page::Reservations, w, cx))
        }
    }
    pub(super) fn capacity_open(&self, cx: &App) -> bool {
        self.ws().capacity.view.read(cx).open()
    }
    pub(super) fn capacity_overlay(&self, cx: &App) -> Option<Div> {
        self.capacity_open(cx).then(|| {
            div()
                .absolute()
                .inset_0()
                .child(self.ws().capacity.view.clone())
        })
    }
    pub(super) fn capacity_status(
        &self,
        chat: &Conversation,
        ids: &[&str],
        ordinary: Option<(Div, String)>,
        cx: &App,
    ) -> Option<(Div, String)> {
        if !self.has_reservations(cx) {
            return ordinary;
        }
        let live = chat.running();
        let now = millis();
        let state = RowState {
            asking: live.is_some_and(studio_alerts::requests_attention),
            compacting: live.is_some_and(|m| {
                m.flag("compact")
                    || m.get("compaction")["status"] == "running"
                    || m.list("compactions")
                        .iter()
                        .any(|c| c["status"] == "running")
            }),
            snoozed: live.is_none() && self.ws().store.snooze(&chat.id, 0).is_some(),
            limited: live.is_none() && quota::at_limit(chat, now),
            monitored: self.ws().work.monitored.contains(&chat.id)
                || self.ws().alerts.reports.keeper(&chat.id, now).is_some(),
            resting: live.is_some_and(|m| m.get("resting")["until"].is_number()),
        };
        pc::sidebar(&self.ws().capacity.view, ids, state, ordinary, cx)
    }
    pub(crate) fn reservation_wait(&self, chat_id: &str, cx: &App) -> bool {
        self.ws().capacity.view.read(cx).waiting(chat_id)
    }
    pub(crate) fn reservation_card(&self, chat_id: &str, cx: &App) -> Option<AnyElement> {
        pc::reservation_card(&self.ws().capacity.view, chat_id, cx)
    }
    pub(crate) fn reservation_tail(
        &self,
        chat_id: &str,
        has_reservation: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        pc::reservation_tail(&self.ws().capacity.view, chat_id, has_reservation, cx)
    }
    fn capacity_event(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        let owner = self.ws().capacity.view.clone();
        match event {
            Event::Request { id, method, args } => {
                if !self.ws().capacity.allow_power
                    && matches!(
                        method,
                        "set_shutdown_watch" | "shut_down_computer" | "desktop_notification"
                    )
                {
                    owner.update(cx, |view, cx| {
                        view.accept(
                            id,
                            Err("Power controls are unavailable in a test profile.".into()),
                            w,
                            cx,
                        )
                    });
                    return;
                }
                self.request(method, args, w, cx, move |s, result, w, cx| {
                    if id != 0 && owner == s.ws().capacity.view {
                        owner.update(cx, |view, cx| view.accept(id, result, w, cx))
                    }
                });
            }
            Event::CheckWork { id, running } => {
                let waiting = self.ws().pc_waiting(&running, cx);
                owner.update(cx, |v, cx| v.work(id, waiting, w, cx));
            }
            Event::PrepareShutdown { id } => self.prepare_power(id, w, cx),
            Event::Warning(error) => self.warn(error, cx),
            Event::OpenChat(id) => self.select_chat(&id, w, cx),
            Event::Labels => {
                let names = self.ws().pc_names(cx);
                let keys = owner.read(cx).mail_keys(cx);
                let lane = if keys.is_empty() {
                    None
                } else {
                    self.pc_mail_rows(&keys, cx)
                };
                owner.update(cx, |v, cx| {
                    v.labels(names, cx);
                    v.deliver_mail(lane, w.scale_factor(), cx);
                });
            }
            Event::Closed => cx.notify(),
        }
    }

    fn prepare_power(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let owner = self.ws().capacity.view.clone();
        self.ws_mut().capacity.preparing = Some(id);
        self.capture_draft(cx);
        if let Some(workflow) = self.ws().workflow_view() {
            workflow.update(cx, |v, cx| v.flush(cx));
        }
        self.flush(w, cx);
        cx.spawn_in(w, async move |weak, app| {
            let mut synced = false;
            loop {
                let result = weak.update_in(app, |s, w, cx| {
                    let ws = s.ws();
                    if ws.capacity.view != owner
                        || ws.capacity.preparing != Some(id)
                        || !owner.read(cx).watching()
                    {
                        return None;
                    }
                    let result = ws.pc_save_status(cx);
                    if matches!(result, Ok(false)) {
                        if !ws.saving()
                            && (ws.store.unsaved() || ws.sync.drafted != ws.drafts.revision())
                        {
                            s.flush(w, cx)
                        }
                        return Some(None);
                    }
                    if result.is_ok()
                        && !synced
                        && ws.link.connected()
                        && let Some(bridge) = ws.link.bridge.clone()
                    {
                        return Some(Some(bridge));
                    }
                    s.ws_mut().capacity.preparing = None;
                    owner.update(cx, |v, cx| v.prepared(id, result.map(|_| ()), w, cx));
                    None
                });
                let Ok(Some(bridge)) = result else { return };
                if let Some(bridge) = bridge {
                    // Local saves above are mandatory. A temporarily unavailable
                    // relay gets the same best-effort window as the 1.x client.
                    let timeout = app.background_executor().timer(Duration::from_secs(15));
                    let mut timeout = std::pin::pin!(timeout);
                    let mut pending = std::pin::pin!(bridge.flush_confirmed());
                    std::future::poll_fn(|cx| {
                        if pending.as_mut().poll(cx).is_ready() {
                            return std::task::Poll::Ready(());
                        }
                        timeout.as_mut().poll(cx)
                    })
                    .await;
                    synced = true;
                } else {
                    app.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                }
            }
        })
        .detach();
    }
}
