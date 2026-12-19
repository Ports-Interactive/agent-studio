use super::*;
mod turn;

impl Workspace {
    pub(super) fn close_failed(&mut self) {
        self.sync.closing = false;
        #[cfg(not(target_family = "wasm"))]
        {
            self.updates.cancel_exit();
            if let Some(host) = &self.native {
                host.window.shell.cancel_quit();
            }
        }
    }
}

impl Studio {
    pub(super) fn flush_on_leave(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().ready || self.ws().sync.closing {
            return;
        }
        self.capture_draft(cx);
        #[cfg(not(target_family = "wasm"))]
        if let Err(error) = self.ws_mut().expedite_drafts() {
            self.warn(error, cx);
        }
        self.flush(w, cx);
    }
    pub(super) fn capture_draft(&mut self, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready || ws.sync.closing || ws.active.is_empty() {
            return;
        }
        let text = self.compose.read(cx).text().to_string();
        self.ws_mut().record_text(text);
    }
    pub(crate) fn draft_event(
        &mut self,
        event: &InputEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ws().ready {
            return;
        }
        match event {
            InputEvent::Change => {
                // Editing cancels a deferred send, even if Undo later
                // restores the exact text before the read finishes.
                self.ws_mut().pending_submit = None;
                self.capture_draft(cx);
                #[cfg(target_family = "wasm")]
                if let Err(error) = self.ws().stage_draft_change() {
                    self.warn(error, cx);
                }
                self.schedule_save(w, cx);
            }
            InputEvent::PressEnter { shift: false, .. }
                if self.ws().panel.is_none()
                    && self.ws().page == Page::Chats
                    && !Self::composer_phone(w) =>
            {
                self.send_message(false, w, cx)
            }
            InputEvent::Blur => self.flush(w, cx),
            _ => {}
        }
        self.writing_event(event, w, cx);
        cx.notify();
    }
    pub(super) fn schedule_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().sync.timer {
            return;
        }
        self.ws_mut().sync.timer = true;
        cx.spawn_in(w, async move |view, app| {
            app.background_executor()
                .timer(Duration::from_millis(420))
                .await;
            let _ = view.update_in(app, |s, w, cx| {
                s.ws_mut().sync.timer = false;
                s.flush(w, cx);
            });
        })
        .detach();
    }
    pub(super) fn after_save(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        callback: Callback,
    ) {
        let ws = self.ws_mut();
        #[cfg(not(target_family = "wasm"))]
        if ws.recovery.disconnected() {
            callback(self, Err(recovery::CLOSED.into()), w, cx);
            return;
        }
        if let Some(e) = ws.sync.fault.clone() {
            callback(self, Err(e), w, cx);
            return;
        }
        if !ws.store.unsaved() {
            callback(self, Ok(Value::Null), w, cx);
            return;
        }
        ws.sync.wait.push((ws.store.revision(), callback));
        self.flush(w, cx);
    }
    pub(super) fn saved(
        &mut self,
        rev: u64,
        result: Result<(), String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if ws.sync.saving != Some(rev) {
            return;
        }
        ws.sync.saving = None;
        #[cfg(not(target_family = "wasm"))]
        ws.recovery.save_done();
        #[cfg(not(target_family = "wasm"))]
        if result.is_ok()
            && let Err(e) = ws.saved_patch(rev)
        {
            ws.warning = Some(e);
        }
        match &result {
            Ok(()) => {
                ws.store.saved(rev);
                if let Some(patch) = ws.sync.committed.take() {
                    ws.workflow_chats(&patch.upsert, cx);
                    ws.report_changes(&patch.upsert, cx);
                    #[cfg(not(target_family = "wasm"))]
                    if ws.flows.is_some()
                        && let Err(e) =
                            ws.workflow_action(studio_workflow::WorkflowAction::Sync(patch))
                    {
                        ws.warning = Some(e);
                    }
                }
                ws.sync.fault = None;
            }
            Err(e) => {
                ws.sync.fault = Some(e.clone());
                ws.close_failed();
            }
        }
        let mut pending = std::mem::take(&mut ws.sync.wait);
        let waiting: Vec<_> = pending
            .extract_if(.., |(r, _)| *r <= rev || result.is_err())
            .collect();
        ws.sync.wait = pending;
        #[cfg(not(target_family = "wasm"))]
        let result = {
            let disconnected = ws.recovery.disconnected();
            if result.is_ok() {
                // Release exactly the saved profiles even if Close was requested.
                // Reopening the worker will perform a fresh scan of its own.
                let inspect = !disconnected && !ws.sync.closing;
                for id in ws.sync.profiles.saved(rev) {
                    if inspect && self.ws().local(&id) {
                        self.check_account(id, w, cx);
                    }
                }
            }
            if disconnected {
                Err(recovery::CLOSED.to_owned())
            } else {
                result
            }
        };
        for (_, callback) in waiting {
            callback(self, result.clone().map(|_| Value::Null), w, cx);
        }
        self.flush(w, cx);
        self.ws_mut().settle_work(cx);
    }
    pub(super) fn flush(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        if self.ws().sync.closed || self.ws().recovery.disconnected() {
            return;
        }
        if !self.ws().ready {
            return;
        }
        let ws = self.ws_mut();
        if ws.sync.fault.is_none()
            && ws.sync.saving.is_none()
            && let Some(patch) = ws.store.patch()
        {
            let rev = patch.revision;
            ws.hydrated.writing(&patch);
            ws.sync.saving = Some(rev);
            #[cfg(not(target_family = "wasm"))]
            ws.recovery.saving();
            if ws.flows.is_some() || ws.reports.is_some() {
                ws.sync.committed = Some(patch.clone());
            }
            #[cfg(not(target_family = "wasm"))]
            ws.prepare_save();
            #[cfg(not(target_family = "wasm"))]
            let result = ws
                .native
                .as_ref()
                .ok_or_else(|| "Host unavailable.".to_string())
                .and_then(|host| host.save(patch));
            #[cfg(target_family = "wasm")]
            let result = ws.publish(patch);
            if let Err(e) = result {
                self.saved(rev, Err(e), w, cx);
                return;
            }
        }
        if ws.sync.draft_fault.is_none()
            && ws.sync.drafting.is_none()
            && ws.sync.drafted != ws.drafts.revision()
        {
            let rev = ws.drafts.revision();
            #[cfg(not(target_family = "wasm"))]
            ws.prepare_drafts();
            #[cfg(not(target_family = "wasm"))]
            let result = ws
                .native
                .as_ref()
                .ok_or_else(|| "Host unavailable.".to_string())
                .and_then(|host| host.drafts(ws.drafts.clone()))
                .map(|()| true);
            #[cfg(target_family = "wasm")]
            let result = ws.publish_drafts();
            match result {
                Ok(true) => {
                    ws.sync.drafting = Some(rev);
                    #[cfg(not(target_family = "wasm"))]
                    ws.recovery.drafting();
                }
                Ok(false) => ws.sync.drafted = rev,
                Err(e) => {
                    ws.sync.draft_fault = Some(e);
                    ws.close_failed();
                }
            }
        }
        #[cfg(not(target_family = "wasm"))]
        if ws.sync.closing
            && !ws.sync.closed
            && !ws.saving()
            && ws.sync.fault.is_none()
            && ws.sync.draft_fault.is_none()
            && ws.workflow_view().is_none_or(|v| !v.read(cx).busy())
        {
            if self.await_install(w, cx) {
                cx.notify();
                return;
            }
            let ws = self.ws_mut();
            let Some(host) = &ws.native else {
                return;
            };
            let _ = ws.workflow_action(studio_workflow::WorkflowAction::Shutdown);
            if let Err(e) = host.close() {
                ws.close_failed();
                ws.sync.fault = Some(e);
            } else {
                ws.sync.closed = true;
            }
        }
        cx.notify();
    }
    pub(super) fn retry_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.ws().workflow_view() {
            view.update(cx, |v, cx| v.flush(cx));
        }
        let state = &mut self.ws_mut().sync;
        state.fault = None;
        state.draft_fault = None;
        self.flush(w, cx);
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn close_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ws().native.is_none() || self.ws().error.is_some() {
            return !self.ws().sync.closing && self.release_window(w, cx);
        }
        if self.ws().sync.closing {
            return false;
        }
        self.capture_draft(cx);
        if self.ws().recovery.disconnected() {
            return self.may_close_disconnected(cx) && self.release_window(w, cx);
        }
        if self
            .ws()
            .native
            .as_ref()
            .is_some_and(|host| !host.window.shell.request_close())
        {
            self.flush(w, cx);
            return false;
        }
        self.update_on_quit(cx);
        self.ws_mut().sync.closing = true;
        self.retry_save(w, cx);
        self.guard_draft_close(w, cx);
        false
    }
    pub(super) fn hydrate(&mut self, id: String, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.store.is_light(&id) || !ws.loading.insert(id.clone()) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        let result = ws
            .native
            .as_ref()
            .ok_or_else(|| "Host unavailable.".to_string())
            .and_then(|host| host.read(id.clone()));
        #[cfg(target_family = "wasm")]
        let result = ws.hydrate_remote(id.clone());
        if let Err(e) = result {
            ws.loading.remove(&id);
            self.warn(e, cx);
        }
    }
}
