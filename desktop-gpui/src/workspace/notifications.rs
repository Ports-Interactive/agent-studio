//! Notification state belongs to a window and to a single signed-in workspace.
//! Delivery never waits for a host, remote device or browser on the frame path.
use super::*;
use studio_alerts::{
    HEARTBEAT_MS, Heartbeat, MonitorWatch, Router, Signals, Target, Tracker, View,
};

#[cfg(not(target_family = "wasm"))]
mod desktop;
mod settings;
#[cfg(target_family = "wasm")]
mod web;

pub(super) struct Alerts {
    pub(super) tracker: Tracker,
    pub(super) pending: usize,
    pub(super) reports: MonitorWatch,
    router: Router,
    lease: View,
    next: Option<u64>,
    stamp: String,
    active: bool,
    error: Option<String>,
    feedback: Option<&'static str>,
    #[cfg(not(target_family = "wasm"))]
    platform: desktop::System,
    #[cfg(target_family = "wasm")]
    platform: web::System,
}

impl Default for Alerts {
    fn default() -> Self {
        let now = millis();
        Self {
            tracker: Tracker::new(now),
            pending: 0,
            reports: MonitorWatch::new(now),
            router: Router::default(),
            lease: View::default(),
            next: None,
            stamp: new_id(),
            active: false,
            error: None,
            feedback: None,
            platform: Default::default(),
        }
    }
}

impl Workspace {
    pub(super) fn visible_conversation(&self, cx: &App) -> bool {
        self.page == Page::Chats
            && !self.screen_open()
            && self.store.get(&self.active).is_some()
            && self
                .flows
                .as_ref()
                .is_none_or(|f| !f.active || f.view.read(cx).chat_open())
    }

    pub(super) fn monitor_completion(&mut self, id: &str, now: u64) {
        if !self.link.connected() {
            return;
        }
        let Some(chat) = self.store.get(id) else {
            return;
        };
        let connection = chat
            .messages
            .last()
            .and_then(|m| m.settings.as_ref())
            .and_then(|s| s.connection_id.as_deref())
            .or(chat.settings.connection_id.as_deref());
        // Desktop conversations predating per-account settings belong here.
        if !cfg!(target_family = "wasm") && connection.is_none_or(|id| self.local(id)) {
            return;
        }
        let fleet = &self.store.meta.fleet;
        let host = connection
            .and_then(|id| fleet.connection(id))
            .map(|c| fleet.host_of(&c.environment_id));
        self.alerts.reports.completes(chat, host, now);
    }

    pub(super) fn hear_monitors(&mut self, peers: &[studio_bridge::Presence]) -> bool {
        self.alerts.reports.hear(
            peers.iter().map(|p| Heartbeat {
                id: &p.environment_id,
                online: p.online,
                at: p.seen_at,
                start: p.start.as_deref(),
                monitoring: &p.monitoring,
            }),
            &self.environment,
            millis(),
        )
    }

    // A text delta can change a long message many times per frame. Only changes
    // that affect alert state require revisiting the workspace's pending count.
    pub(super) fn changes_alert(&self, chat: &Conversation) -> bool {
        let Some(old) = self.store.get(&chat.id) else {
            return true;
        };
        if old.archived() != chat.archived()
            || old.extra.get("workflow") != chat.extra.get("workflow")
            || old.extra.get("snoozedAt") != chat.extra.get("snoozedAt")
        {
            return true;
        }
        match (old.messages.last(), chat.messages.last()) {
            (Some(a), Some(b)) => {
                a.get("autoContinue") != b.get("autoContinue")
                    || (a.status == Status::Error
                        && (a.get("usageLimit") != b.get("usageLimit")
                            || a.get("durationMs") != b.get("durationMs")
                            || a.created_at != b.created_at))
                    || a.id != b.id
                    || a.run_id != b.run_id
                    || a.status != b.status
                    || a.list("interim").len() != b.list("interim").len()
                    || a.list("questions") != b.list("questions")
                    || a.list("elicitations") != b.list("elicitations")
                    || a.list("proposedPlans") != b.list("proposedPlans")
                    || (a.blocks.len() != b.blocks.len()
                        && studio_alerts::requests_attention(a)
                            != studio_alerts::requests_attention(b))
            }
            (None, None) => false,
            _ => true,
        }
    }
}

impl Studio {
    pub(super) fn start_alerts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().alerts.active {
            return;
        }
        self.ws_mut().alerts.active = true;
        self.start_delivery(w, cx);
        self.observe_alerts(w, cx);
        self.read_alerts(true, w, cx);
        let stamp = self.ws().alerts.stamp.clone();
        cx.spawn_in(w, async move |weak, app| {
            loop {
                app.background_executor()
                    .timer(Duration::from_millis(HEARTBEAT_MS))
                    .await;
                let open = weak.update_in(app, |s, w, cx| {
                    if s.ws().alerts.stamp != stamp || !s.ws().ready {
                        return false;
                    }
                    #[cfg(not(target_family = "wasm"))]
                    if s.ws().sync.closed {
                        return false;
                    }
                    if s.ws().alerts.router.pending().is_some() {
                        s.follow_alert(w, cx)
                    }
                    s.read_alerts(true, w, cx);
                    if s.ws().page == Page::Settings && s.alert_foreground(w) {
                        s.refresh_alert_settings(false, w, cx)
                    }
                    true
                });
                if !matches!(open, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn read_alerts(&mut self, force: bool, w: &Window, cx: &App) {
        if !self.ws().alerts.active {
            return;
        }
        let foreground = self.alert_foreground(w);
        let ws = self.ws_mut();
        let open = ws.visible_conversation(cx).then_some(ws.active.as_str());
        if let Some(id) = open {
            ws.alerts.tracker.mark_read(id);
            if let Some(cmp) = ws.comparison_grid() {
                let members = cmp.ids().map(str::to_owned).collect::<Vec<_>>();
                for member in members {
                    ws.alerts.tracker.mark_read(&member);
                }
            }
        }
        if ws.link.connected()
            && let Some(lease) = ws.alerts.lease.observe(open, foreground, millis(), force)
        {
            #[cfg(not(target_family = "wasm"))]
            let _ = ws
                .link
                .send(studio_bridge::Command::NotificationView(lease.body));
            #[cfg(target_family = "wasm")]
            if let Some(relay) = ws.verified_relay() {
                wasm_bindgen_futures::spawn_local(
                    ws.alerts.platform.browser.publish(lease, &relay),
                );
            }
        }
    }

    pub(super) fn observe_alerts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().alerts.active {
            return;
        }
        let foreground = self.alert_foreground(w);
        let now = millis();
        let ws = self.ws_mut();
        ws.alerts.reports.prune(now, |id| ws.store.get(id));
        let mut hidden = HashSet::new();
        let mut assistants = HashSet::new();
        if let Some(flow) = &ws.flows {
            let view = flow.view.read(cx);
            for id in view.hidden_chats() {
                hidden.insert(id);
                if view
                    .chat_role(id)
                    .is_some_and(|r| r.assistant && !r.isolated)
                {
                    assistants.insert(id);
                }
            }
            hidden.extend(flow.starting.iter().map(String::as_str));
        }
        let signals = Signals {
            checking: ws.alerts.reports.checking(),
            single: ws.comparison_grid().is_none(),
            assistants,
            hidden,
            open: ws.visible_conversation(cx).then_some(ws.active.as_str()),
            foreground,
            mute: ws.alerts.platform.muted(),
            comparisons: ws.store.meta.list("comparisons"),
            monitored: ws
                .alerts
                .reports
                .monitored(now)
                .into_iter()
                .chain(ws.work.monitored.iter().map(String::as_str))
                .collect(),
            ..Signals::default()
        };
        let mut batch = ws.alerts.tracker.observe(ws.store.chats(), &signals, now);
        ws.alerts.pending = batch.pending;
        batch.next_wake = batch
            .next_wake
            .into_iter()
            .chain(ws.alerts.reports.next(now))
            .min();
        // A renewed heartbeat can move the deadline out. Wake once at the
        // original time and recheck instead of spawning overlapping timers.
        if batch
            .next_wake
            .is_some_and(|next| ws.alerts.next.is_none_or(|old| next < old))
        {
            ws.alerts.next = batch.next_wake;
            if let Some(next) = batch.next_wake {
                let stamp = ws.alerts.stamp.clone();
                cx.spawn_in(w, async move |weak, app| {
                    app.background_executor()
                        // Web timers take signed 32-bit milliseconds. The
                        // actual deadline remains absolute across wakeups.
                        .timer(Duration::from_millis(
                            next.saturating_sub(millis()).min(i32::MAX as u64),
                        ))
                        .await;
                    let _ = weak.update_in(app, |s, w, cx| {
                        if s.ws().alerts.stamp == stamp && s.ws().alerts.next == Some(next) {
                            s.ws_mut().alerts.next = None;
                            s.observe_alerts(w, cx);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        self.deliver_alerts(batch, w, cx);
    }

    pub(super) fn open_alert(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().alerts.router.queue(target);
        self.follow_alert(w, cx);
    }
    pub(super) fn follow_alert(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.ready || ws.sync.closing {
            return;
        }
        let Some(target) = ws.alerts.router.pending() else {
            return;
        };
        let busy = ws.uploads.get(&ws.key()).copied().unwrap_or_default() > 0;
        if let Target::Workflow(id) = target
            && (busy
                || ws
                    .workflow_view()
                    .is_none_or(|v| v.read(cx).summary(id).is_none()))
        {
            return;
        }
        let Some(target) = ws
            .alerts
            .router
            .follow(Some(&ws.store), Some(&ws.active), busy)
        else {
            return;
        };
        #[cfg(target_family = "wasm")]
        ws.alerts.platform.browser.clear_hash();
        #[cfg(not(target_family = "wasm"))]
        if let Some(host) = &ws.native {
            host.window.shell.show();
        }
        match target {
            Target::Conversation(id) => {
                self.select_chat(&id, w, cx);
                if self.ws().active == id {
                    self.chat().reader.latest();
                }
            }
            Target::Workflow(id) => {
                if let Some(view) = self.ws().workflow_view().cloned() {
                    self.ws_mut().workflow_notice = None;
                    self.drawer = false;
                    view.update(cx, |v, cx| v.open(&id, w, cx));
                }
            }
        }
        w.activate_window();
        cx.notify();
    }
}
