//! A modal or drawer owns the window shortcuts. A dock shares them with
//! its chat and keeps the reader's current return target.
use super::*;

impl Studio {
    fn artifact_drawer(&self, cx: &App) -> Option<&Key> {
        let ws = self.workspace.as_ref()?;
        let views = &ws.content;
        if !views.cover
            || views.modal.is_some()
            || ws.page != Page::Chats
            || !self.artifact_unobstructed(cx)
        {
            return None;
        }
        let doc = &views.panes.get(&ws.active)?.doc;
        doc.is_page().then_some(&doc.key)
    }
    fn artifact_unobstructed(&self, cx: &App) -> bool {
        #[cfg(target_family = "wasm")]
        if self.install_open() {
            return false;
        }
        let ws = self.ws();
        !self.drawer
            && ws.ready
            && ws.error.is_none()
            && ws.panel.is_none()
            && ws.media.preview.is_none()
            && !ws.time_overlay()
            && !ws.inspecting_context(cx)
            && !ws.repos.view.read(cx).overlay_visible()
            && !ws.revisions.view.read(cx).visible()
            && self.transcript_layer().is_none()
            && !self.capacity_open(cx)
            && !ws.library_overlay()
    }
    /// An open dock leaves the chat accessible. When keyboard navigation
    /// enters it again, return to the latest control in its own visible chat.
    /// A dock that becomes a drawer on rotation takes focus after layout.
    pub(in crate::workspace) fn reconcile_artifact_focus(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let views = &ws.content;
        let Some(nav) = views.navigation.as_ref() else {
            return;
        };
        let drawer = self.artifact_drawer(cx);
        if views.docked_width > 0.
            && views.modal.is_none()
            && views.panes.get(&ws.active).is_some_and(|p| p.doc.is_page())
            && !nav.inside(w, cx)
            && let Some(focus) = w.focused(cx)
            && focus.is_rendered(w)
            && nav
                .opener
                .as_ref()
                .is_none_or(|(owner, opener)| owner != &ws.active || opener != &focus)
            && self.artifact_unobstructed(cx)
        {
            let next = (ws.active.clone(), focus.downgrade());
            if let Some(nav) = self.ws_mut().content.navigation.as_mut() {
                nav.opener = Some(next);
                nav.drawer = None;
            }
            return;
        }
        if drawer == nav.drawer.as_ref() {
            return;
        }
        let owner = drawer.cloned();
        if let Some(nav) = self.ws_mut().content.navigation.as_mut() {
            nav.drawer = owner.clone();
        }
        let Some(owner) = owner else { return };
        let studio = cx.weak_entity();
        w.on_next_frame(move |w, cx| {
            let _ = studio.update(cx, |s, cx| {
                if s.artifact_drawer(cx) == Some(&owner)
                    && s.ws()
                        .content
                        .navigation
                        .as_ref()
                        .is_some_and(|nav| nav.close.is_rendered(w) && !nav.inside(w, cx))
                {
                    s.focus_document(w, cx);
                }
            });
        });
    }

    /// A dialog owns its shortcuts. Leave text copy, Tab traversal and
    /// tab-list navigation to GPUI without invoking the hidden chat.
    pub(in crate::workspace) fn artifact_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws();
        if ws.page != Page::Chats
            || self.drawer
            || ws.panel.is_some()
            || ws.time_overlay()
            || ws.screen_open()
        {
            return false;
        }
        let views = &ws.content;
        let Some(nav) = views.navigation.as_ref() else {
            return false;
        };
        let Some(pane) = views.modal.as_ref().or_else(|| views.panes.get(&ws.active)) else {
            return false;
        };
        let inside = nav.inside(w, cx);
        if !pane.doc.is_page() || views.modal.is_none() && !views.cover && !inside {
            return false;
        }
        match key.key.as_str() {
            "escape" => {
                self.escape_document(w, cx);
            }
            "tab" if !inside => self.focus_document(w, cx),
            "n" | "b" | "o" | "k" | "," if key.modifiers.control || key.modifiers.platform => {}
            _ => return true,
        }
        w.prevent_default();
        cx.stop_propagation();
        true
    }
}
