//! Embedding in the chat navigation, which owns the space above the tabs.
use super::*;

impl Library {
    pub(crate) fn in_sidebar(mut self) -> Self {
        self.compact = true;
        self.embedded = true;
        self
    }
    pub(crate) fn dialog_only(&mut self, value: bool, cx: &mut Context<Self>) {
        self.layer = value;
        cx.notify();
    }
    pub(crate) fn needs_layer(&self) -> bool {
        self.dialog_visible() || self.after_list.is_some()
    }
    /// Native Reload replaces the workspace's editors without dropping
    /// window-local screen state, outstanding operations or their tickets.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn replace_search(
        &mut self,
        query: Entity<InputState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        debug_assert!(self.embedded);
        self.query = query;
        Self::observe_query(&self.query, w, cx);
        if self.visible {
            self.filtered(self.query.read(cx).value(), cx);
        }
    }
    pub(crate) fn count(&self) -> Option<usize> {
        let all = self.model.shelves();
        all.iter()
            .any(|s| s.listed)
            .then(|| all.iter().map(|s| s.screens.len()).sum())
    }
    pub(crate) fn source(&self, computer: &str, id: &str) -> Option<&str> {
        Some(&self.model.shelf(computer)?.screen(id)?.conversation_id)
    }
    pub(crate) fn when_listed(
        &mut self,
        computer: &str,
        id: &str,
        remove: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.after_list = Some((computer.into(), id.into(), remove));
        if self.source(computer, id).is_none()
            && self.model.shelf(computer).is_some_and(|s| !s.loading)
        {
            self.refresh_one(computer, cx)
        }
        self.resume_dialog(w, cx)
    }
    pub(crate) fn resume_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((computer, id, remove)) = self.after_list.take() {
            if self.current.as_ref() != Some(&(computer.clone(), id.clone())) {
                return;
            }
            if self
                .model
                .shelf(&computer)
                .is_some_and(|s| s.loading && s.screen(&id).is_none())
            {
                self.after_list = Some((computer, id, remove));
            } else if remove {
                self.delete(&computer, &id, w, cx)
            } else {
                self.show_jobs(&computer, &id, w, cx)
            }
        }
    }
}
