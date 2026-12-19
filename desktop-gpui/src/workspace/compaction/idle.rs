//! The Viewer can request a manual compaction. Only the native execution host
//! may start one on a timer and only once its local preference has committed.
use super::*;

impl Workspace {
    pub(super) fn own_turns(&self, id: &str) -> sizes::OwnTurns {
        self.work
            .background
            .get(id)
            .map(|data| sizes::OwnTurns::read(&data["own"]))
            .unwrap_or_default()
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn idle_plan<'a>(
        &self,
        chat: &'a Conversation,
        cx: &App,
    ) -> Option<sizes::Plan<'a>> {
        let threshold = sizes::idle_size(&self.store.meta)?;
        if chat.settings.provider != Provider::Claude || chat.archived() {
            return None;
        }
        let id = chat.id.as_str();
        let plan = sizes::idle(chat, threshold, self.own_turns(id))?;
        let workflow = self.owned_by_flow(id, cx)
            || self
                .workflow_view()
                .is_some_and(|v| v.read(cx).chat_role(id).is_some());
        (self.repos.index.of(id).is_none()
            && studio_usage::drives_continue(
                chat,
                &self.store.meta.fleet,
                Some(&self.environment),
                workflow,
            ))
        .then_some(plan)
    }
}

impl Studio {
    pub(super) fn can_compact(&self, cx: &App) -> bool {
        let ws = self.ws();
        ws.ready
            && ws.panel == Some(Panel::Usage)
            && ws.can_compose(cx)
            && ws.selected().is_some_and(sizes::manual)
            && self.check_send(&ws.active).is_ok()
    }
    pub(super) fn manual_compaction(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_compact(cx) {
            return;
        }
        let id = self.ws().active.clone();
        self.dismiss_panel(w, cx);
        self.begin_compaction(&id, false, w, cx);
    }
    fn begin_compaction(&mut self, id: &str, idle: bool, w: &mut Window, cx: &mut Context<Self>) {
        let mut options = self.ws().flow_options(id, cx);
        options.compact = true;
        options.idle = idle;
        // This is a distinct request. Leave the reader's unsent text and images attached.
        match self
            .ws_mut()
            .store
            .start(id, Some(Submission::from("/compact")), options, millis())
        {
            Ok(run) => self.start_send(run, false, w, cx),
            Err(error) => self.warn(error, cx),
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn watch_idle_compaction(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.ready
            || ws.sync.closing
            || ws.compaction.saving == Some(Field::Idle)
            || sizes::idle_size(&ws.store.meta).is_none()
        {
            ws.compaction.watcher = None;
            return;
        }
        if ws.compaction.watcher.is_some() {
            return;
        }
        let instance = ws.instance.clone();
        ws.compaction.watcher = Some(cx.spawn_in(w, async move |weak, app| {
            loop {
                app.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                if !weak
                    .update_in(app, |s, w, cx| {
                        if s.ws().instance != instance || s.ws().sync.closing {
                            return false;
                        }
                        s.compact_idle_chats(w, cx);
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
    }
    #[cfg(not(target_family = "wasm"))]
    fn compact_idle_chats(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready || ws.sync.fault.is_some() || ws.compaction.saving == Some(Field::Idle) {
            return;
        }
        let now = millis();
        // Keep only IDs. Never hold chat snapshots across the start of a run.
        let due = ws
            .store
            .chats()
            .filter(|chat| ws.idle_plan(chat, cx).is_some_and(|p| p.ready(now)))
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        for id in due {
            let ws = self.ws();
            let Some(chat) = ws.store.get(&id) else {
                continue;
            };
            let Some(conn) = chat.settings.connection_id.as_deref() else {
                continue;
            };
            if !ws.local(conn)
                || ws.store.queue(&id).next().is_some()
                || chat.running().is_some()
                || !ws.idle_plan(chat, cx).is_some_and(|p| p.ready(millis()))
            {
                continue;
            }
            let scope = Settings {
                model: String::new(),
                ..ws.usage_settings(conn)
            };
            if studio_usage::exhausted_until(
                ws.usage.readings.get(&scope).as_ref(),
                &chat.settings,
                now,
            )
            .is_some()
            {
                continue;
            }
            if ws.store.is_light(&id) {
                // Re-evaluate from the full reply and its latest cache clock on the next tick.
                self.hydrate(id, cx);
                continue;
            }
            if self.check_send(&id).is_ok() {
                self.begin_compaction(&id, true, w, cx);
                cx.notify();
            }
        }
    }
}
