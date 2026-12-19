use super::*;

impl Studio {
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
