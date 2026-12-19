use super::*;

impl Workspace {
    fn pending_draft_changes(&self) -> Vec<Value> {
        let ws = self;
        ws.drafts
            .edits_after(ws.sync.drafted)
            .into_iter()
            .map(|draft| {
                let before = ws.drafts.edit_base(&draft.key);
                let sent = ws.link.draft_submitted.get(&draft.key);
                let mut row = json!(draft);
                row["before"] = json!(before);
                row["submitted"] = json!(sent);
                row
            })
            .collect()
    }

    pub(in crate::workspace) fn stage_draft_change(&self) -> Result<(), String> {
        let Some(guard) = &self.link.draft_guard else {
            return Ok(());
        };
        guard
            .stage(self.drafts.text(&self.key()).is_empty(), || {
                self.pending_draft_changes()
            })
            .map_err(|error| error.to_string())
    }
}

impl Studio {
    /// The ordinary save path defers edits for typing and retries on blur.
    /// At a real navigation the runtime itself may be torn down before a
    /// queued message is delivered. Read only still-uncommitted edits here.
    pub(super) fn guard_draft_reload(&mut self, cx: &mut Context<Self>) {
        let Some(relay) = self.ws().verified_relay() else {
            return;
        };
        let owner = cx.weak_entity();
        let mut app = cx.to_async();
        cx.spawn(async move |weak, cx| {
            let guard = relay
                .protect_drafts(move || {
                    owner
                        .update(&mut app, |s, _| {
                            let ws = s.ws();
                            if !ws.ready || !ws.link.connected() {
                                return Vec::new();
                            }
                            ws.pending_draft_changes()
                        })
                        .unwrap_or_default()
                })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if s.ws().link.binding.as_ref() == Some(relay.binding()) && relay.is_connected() {
                    match guard {
                        Ok(listener) => s.ws_mut().link.draft_guard = Some(listener),
                        Err(error) => s.warn(error.to_string(), cx),
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn clear_viewer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_scroll();
        if let Some(src) = &self.ws().sources {
            src.view.update(cx, |v, cx| v.close(w, cx));
        }
        self.ws().repos.view.update(cx, |r, cx| r.clear(cx));
        self.ws_mut().clear_alerts();
        crate::prose::clear(cx);
        self.leave_appearance(cx);
        self.ws_mut().media.clear(cx);
        self.ws_mut().content.clear_previews(cx);
        let mut next = Workspace::new(w, cx);
        next.prefs = std::mem::take(&mut self.ws_mut().prefs);
        next.link.bridge = self.ws_mut().link.bridge.take();
        next.link.phase = self.ws().link.phase;
        *self.ws_mut() = next;
        (self.compose, self.search) = Self::editors(w, cx);
        self.chats = vec![Chat::new("", 0, Vec::new())];
        self.watch(0, cx);
        self.menu = None;
        self.toast = None;
        self.history = false;
        self.drawer = false;
        self.collapsed = false;
        self.session = self.session.wrapping_add(1);
        self.overlay_focus.focus(w, cx);
        cx.notify();
    }
}
