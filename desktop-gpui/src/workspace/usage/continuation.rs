//! Reset times and user decisions live on the last assistant message. Only the
//! computer running the next turn advances a plan. A Viewer can stop or dismiss
//! it without starting a second scheduler.
use super::*;

#[cfg(not(target_family = "wasm"))]
mod reads;

#[derive(Default)]
pub(super) struct Plans {
    ids: HashSet<String>,
    wake: Option<u64>,
    #[cfg(not(target_family = "wasm"))]
    checks: reads::Checks,
}

fn planned(chat: &Conversation) -> bool {
    chat.messages.last().is_some_and(|m| {
        m.status == Status::Error
            && m.get("autoContinue").is_object()
            && m.get("autoContinue")["off"] != true
    })
}
pub(in crate::workspace) fn due(chat: &Conversation, now: u64) -> bool {
    quota::held_until(chat)
        .and_then(domain::timestamp)
        .is_some_and(|at| at <= now)
}

impl Workspace {
    pub(in crate::workspace) fn track_limit(&mut self, id: &str) {
        #[cfg(not(target_family = "wasm"))]
        self.usage.reconcile_limit(id, self.store.get(id));
        if self.store.get(id).is_some_and(planned) {
            self.usage.plans.ids.insert(id.to_string());
        } else {
            self.usage.plans.ids.remove(id);
        }
    }
    pub(in crate::workspace) fn planned_chats(&self) -> impl Iterator<Item = &Conversation> {
        self.usage
            .plans
            .ids
            .iter()
            .filter_map(|id| self.store.get(id))
    }
    pub(in crate::workspace) fn plan_limit(&mut self, id: &str, cx: &App) {
        let Some(chat) = self.store.get(id) else {
            return;
        };
        let Some(reply) = quota::limited_reply(chat) else {
            return;
        };
        if self.owned_by_flow(id, cx)
            || self
                .workflow_view()
                .is_some_and(|v| v.read(cx).chat_role(id).is_some())
            || reply.flag("compact")
            || reply.get("autoContinue").is_object()
        {
            return;
        }
        let reply = reply.id.clone();
        if let Some(chat) = self.store.edit(id) {
            quota::plan_continue(chat, &reply, millis(), false);
            if chat.archived() {
                quota::hold_continue(chat);
            }
        }
        self.track_limit(id)
    }
}
impl Studio {
    pub(in crate::workspace) fn restore_limits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        #[cfg(not(target_family = "wasm"))]
        ws.usage.reconcile_limits(&ws.store);
        ws.usage.plans.ids = ws
            .store
            .chats()
            .filter(|c| planned(c))
            .map(|c| c.id.clone())
            .collect();
        self.check_limits(w, cx);
    }
    pub(in crate::workspace) fn check_limits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().sync.closing || !self.ws().ready {
            return;
        }
        let now = millis();
        #[cfg(not(target_family = "wasm"))]
        for id in self
            .ws()
            .usage
            .plans
            .ids
            .iter()
            .cloned()
            .collect::<Vec<_>>()
        {
            self.limit_step(&id, false, w, cx);
        }
        let mut next = None;
        for chat in self.ws().planned_chats() {
            let at = quota::waiting_plan(chat)
                .or_else(|| quota::held_until(chat))
                .and_then(domain::timestamp);
            if due(chat, now) {
                continue;
            }
            // Inspect only limited chats and stop scheduling entirely once they
            // are resolved. Periodic refresh also covers device clock changes.
            let wake = at
                .filter(|at| *at > now)
                .unwrap_or(u64::MAX)
                .min(now.saturating_add(60_000));
            next = Some(wake.min(next.unwrap_or(u64::MAX)));
        }
        let ws = self.ws_mut();
        if ws.usage.plans.wake == next {
            return;
        }
        ws.usage.plans.wake = next;
        let Some(at) = next else { return };
        let instance = ws.instance.clone();
        cx.spawn_in(w, async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_millis(at.saturating_sub(millis())))
                .await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.ws().instance == instance && s.ws().usage.plans.wake == Some(at) {
                    s.ws_mut().usage.plans.wake = None;
                    s.check_limits(w, cx);
                    s.observe_alerts(w, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    fn limit_step(&mut self, id: &str, read: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.usage.reconcile_limit(id, ws.store.get(id));
        if !ws.ready
            || ws.sync.closing
            || ws.recovery.disconnected()
            || ws.usage.plans.checks.pending(id)
        {
            return;
        }
        let now = millis();
        let ws = self.ws();
        let Some(chat) = ws.store.get(id).filter(|c| planned(c)) else {
            self.ws_mut().track_limit(id);
            return;
        };
        if !quota::drives_continue(
            chat,
            &ws.store.meta.fleet,
            Some(&ws.environment),
            ws.owned_by_flow(id, cx)
                || ws
                    .workflow_view()
                    .is_some_and(|v| v.read(cx).chat_role(id).is_some()),
        ) {
            return;
        }
        let Some(reply) = quota::limited_reply(chat) else {
            return;
        };
        let reply_id = reply.id.clone();
        let Some(connection) = chat.settings.connection_id.clone() else {
            return;
        };
        let settings = Settings {
            model: String::new(),
            ..ws.usage_settings(&connection)
        };
        match quota::scheduled_step(chat, ws.reading(&settings).as_ref(), now, read) {
            quota::ContinueStep::Wait => {}
            quota::ContinueStep::Plan(plan) => {
                if let Some(chat) = self.ws_mut().store.edit(id)
                    && quota::apply_plan(chat, &reply_id, plan)
                {
                    self.ws_mut().track_limit(id);
                    self.flush(w, cx);
                    cx.notify();
                }
            }
            quota::ContinueStep::Read => {
                if !ws.authenticated(&connection) {
                    return;
                }
                let ws = self.ws_mut();
                let Some(chat) = ws.store.get(id) else { return };
                let Some(ticket) = ws.usage.plans.checks.begin(chat, usage_key(&settings), now)
                else {
                    return;
                };
                let key = id.to_owned();
                self.poll_usage(
                    settings,
                    true,
                    Some(Box::new(move |s, _, w, cx| {
                        let ws = s.ws_mut();
                        ws.usage.reconcile_limit(&key, ws.store.get(&key));
                        if let Some(chat) = ws.store.get(&key)
                            && ws.usage.plans.checks.finish(chat, &ticket)
                            && ws.authenticated(&connection)
                        {
                            s.limit_step(&key, true, w, cx);
                            s.check_limits(w, cx);
                        }
                    })),
                    w,
                    cx,
                );
            }
            quota::ContinueStep::Send => {
                if chat.archived() {
                    if let Some(c) = self.ws_mut().store.edit(id)
                        && quota::hold_continue(c)
                    {
                        self.flush(w, cx);
                    }
                    return;
                }
                if ws.store.is_light(id) {
                    self.hydrate(id.to_owned(), cx);
                    return;
                }
                self.continue_limited(id, &reply_id, false, w, cx);
            }
        }
    }

    pub(in crate::workspace) fn continue_limited(
        &mut self,
        id: &str,
        reply: &str,
        manual: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(chat) = ws.store.get(id) else { return };
        if ws.worker_for(id, cx)
            || chat.running().is_some()
            || !quota::limited_reply(chat).is_some_and(|m| m.id == reply)
            || if manual {
                !due(chat, millis())
            } else {
                !quota::goes_on_by_itself(chat)
            }
        {
            return;
        }
        if let Err(error) = self.check_send(id) {
            if manual {
                self.select_chat(id, w, cx);
                self.warn(error, cx);
            }
            return;
        }
        let options = RunOptions {
            sent_by: domain::TurnSource::Limit,
            ..Default::default()
        };
        match self.ws_mut().store.start(
            id,
            Some(Submission::from(quota::CONTINUE_TEXT)),
            options,
            millis(),
        ) {
            Ok(run) => {
                self.ws_mut().track_limit(id);
                self.ws_mut().store.set_snooze(id, None);
                self.start_send(run, false, w, cx);
                if manual {
                    self.select_chat(id, w, cx);
                }
            }
            Err(e) => self.warn(e, cx),
        }
    }
    pub(in crate::workspace) fn cancel_limited(
        &mut self,
        id: &str,
        reply: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ws().worker_for(id, cx)
            || !self
                .ws()
                .store
                .get(id)
                .is_some_and(|c| planned(c) && c.messages.last().is_some_and(|m| m.id == reply))
        {
            return;
        }
        if let Some(c) = self.ws_mut().store.edit(id)
            && quota::cancel_continue(c, reply, millis())
        {
            self.ws_mut().track_limit(id);
            self.observe_alerts(w, cx);
            self.flush(w, cx);
            cx.notify();
        }
    }
    pub(in crate::workspace) fn limit_controls(
        &self,
        chat: &Conversation,
        message: &domain::Message,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if quota::limited_reply(chat)?.id != message.id || !planned(chat) {
            return None;
        }
        let worker = self.ws().worker_for(&chat.id, cx);
        let p = palette();
        let id = chat.id.clone();
        let reply = message.id.clone();
        let now = millis();
        let held = quota::held_until(chat);
        let text = if let Some(at) = held {
            if due(chat, now) {
                "Ready to continue".into()
            } else {
                let when = domain::timestamp(at)?;
                format!(
                    "Held until {}",
                    self.ws().calendar.session_title(when, now, true)
                )
            }
        } else if let Some(at) = quota::waiting_plan(chat) {
            quota::continue_label(at, now)
        } else {
            "Checking reset time…".into()
        };
        let mut body = row()
            .w_full()
            .gap(zoom_px(8.))
            .flex_wrap()
            .child(super::super::sidebar::limit_mark(
                quota::limit_wait(message, Some(chat.settings.provider))
                    .as_ref()
                    .map_or(100, |wait| quota::limit_left(wait, now)),
                14.,
            ))
            .child(label(text, 12., p.sub));
        if !worker {
            if due(chat, now) {
                let (key, last) = (id.clone(), reply.clone());
                body = body.child(self.pill(
                    format!("continue-{reply}"),
                    "Continue",
                    true,
                    cx,
                    move |s, w, cx| s.continue_limited(&key, &last, true, w, cx),
                ));
            }
            body = body.child(self.pill(
                format!("cancel-auto-{reply}"),
                if held.is_some() { "Dismiss" } else { "Cancel" },
                false,
                cx,
                move |s, w, cx| s.cancel_limited(&id, &reply, w, cx),
            ));
        }
        Some(body)
    }
}
impl Workspace {
    pub(in crate::workspace) fn worker_for(&self, id: &str, cx: &App) -> bool {
        self.workflow_view()
            .and_then(|v| v.read(cx).chat_role(id))
            .is_some_and(|r| r.read_only)
    }
}
