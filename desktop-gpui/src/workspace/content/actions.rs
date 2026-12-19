use super::*;

impl Viewers {
    // The first reply carries markup and metadata, the second carries values.
    // Neither may reach a new shelf, even if the same chat still exists.
    fn accept_screen_reply(&mut self, chat: &str, stamp: &str, current: bool, done: bool) -> bool {
        if self.pending.get(chat).is_none_or(|active| active != stamp) {
            return false;
        }
        if !current || done {
            self.pending.remove(chat);
        }
        current
    }
    pub(super) fn document(&self, key: &Key) -> Option<Rc<Document>> {
        self.grid.borrow().slots.get(key)?.doc.clone()
    }
    pub(super) fn leave(&mut self, key: &Key) {
        if self.modal.as_ref().is_some_and(|pane| pane.doc.key == *key)
            || self
                .panes
                .get(&key.chat)
                .is_some_and(|pane| pane.doc.key == *key)
        {
            return;
        }
        let mut grid = self.grid.borrow_mut();
        if let Some(slot) = grid.slots.get_mut(key) {
            // A visualization also owns the frame in its message. A screen
            // stays alive while its jobs and page state belong to this window.
            if slot.doc.as_ref().is_some_and(|d| {
                d.data.can_embed()
                    || matches!(d.data, Content::Visual { .. } | Content::Screen { .. })
            }) {
                return;
            }
            if let Some(engine) = &self.engine {
                engine.close(key);
            }
            if slot.doc.as_ref().is_some_and(|d| d.is_page()) {
                slot.places.clear();
            }
            slot.doc = None;
            slot.loaded = false;
            slot.bounds = None;
            slot.error = None;
        }
    }
    pub(in crate::workspace) fn report(&self, active: &str, w: &Window, cx: &App) -> Value {
        let position = self.modal.as_ref().and_then(|pane| {
            let Content::Files {
                group,
                selected,
                sequence: Some([first, total]),
                ..
            } = &pane.doc.data
            else {
                return None;
            };
            let current = self
                .grid
                .borrow()
                .slots
                .get(&pane.doc.key)
                .filter(|s| s.doc.as_ref().is_some_and(|doc| Rc::ptr_eq(doc, &pane.doc)))
                .and_then(|s| s.selected)
                .unwrap_or(*selected);
            Some(json!({"index":first+current,"total":total,"comparison":group.compare}))
        });
        let shown = self.modal.as_ref().or_else(|| self.panes.get(active));
        json!({
            "document":shown.map(|p|p.doc.title.as_str()),
            "revision":shown.and_then(|p|p.doc.edition.as_ref()).map(artifacts::Edition::revision),
            "behind":shown.and_then(|p|p.behind.as_ref()).map(|p|p.doc.title.as_str()),
            "automatic":shown.is_some_and(|p|p.automatic),
            "bytes":shown.and_then(|p|p.doc.page.as_ref()).map(|page|page.source.len()),
            "sourceView":shown.filter(|pane|pane.source).and_then(|pane|pane.code.report(w,cx)),
            "downloaded":shown.and_then(|pane|self.download_status(&pane.doc)).map(|(_,ok)|ok),
            "externalIntents":self.external_intents,
            "position":position,
            "docked":self.panes.contains_key(active),"modal":self.modal.is_some(),"cover":self.cover,
            "source":self.modal.as_ref().or_else(||self.panes.get(active)).is_some_and(|p|p.source),
            "width":self.width,
            "files":self.modal.as_ref().is_some_and(|p|matches!(p.doc.data,Content::Files{..})),

        })
    }
}

impl Studio {
    pub(in crate::workspace) fn select_document_chat(&mut self, id: &str) {
        let views = &mut self.ws_mut().content;
        views.pending.clear();
        if let Some(old) = views.modal.take() {
            views.reveal(old);
        }
        for (chat, pane) in &mut views.panes {
            if chat != id {
                pane.cover_now = false;
            }
        }
        if let Some(engine) = &views.engine {
            engine.retain_chat(id);
        }
        // A released child is recreated by the engine on its next placement.
        let mut grid = views.grid.borrow_mut();
        grid.focus = None;
        if grid.playing.as_ref().is_some_and(|key| key.chat != id) {
            grid.playing = None;
        }
        for (key, slot) in &mut grid.slots {
            if key.chat != id {
                slot.bounds = None;
                if !slot
                    .doc
                    .as_ref()
                    .is_some_and(|d| matches!(d.data, Content::Screen { .. }))
                {
                    slot.loaded = false;
                }
            }
        }
    }
    pub(in crate::workspace) fn allow_pages(&mut self, id: &str) {
        self.ws_mut().content.opens.wrote(id);
    }
    fn suppress_reopening(&mut self, key: &Key) {
        let chat = &key.chat;
        if let Some(id) = self
            .ws()
            .store
            .get(chat)
            .and_then(|c| {
                c.messages
                    .iter()
                    .rev()
                    .find(|m| m.role == domain::Role::Assistant)
            })
            .map(|m| m.id.clone())
        {
            self.ws_mut().content.opens.put_away(key, &id);
        }
    }
    pub(super) fn restart_document(&self, key: &Key) {
        self.ws().content.restart(key);
    }
    pub(in crate::workspace) fn close_artifact_panel(
        &mut self,
        chat: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = self.ws().content.panes.get(chat).map(|p| p.doc.key.clone()) {
            self.close_document(&key, true, w, cx);
        }
    }
    pub(super) fn close_document(
        &mut self,
        key: &Key,
        dismiss: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let views = &mut self.ws_mut().content;
        if let Some(closed) = views.take_open(key) {
            let screen = matches!(closed.doc.data, Content::Screen { .. });
            let page = closed.doc.is_page();
            views.reveal(closed);
            if screen && let Some(view) = self.ws().shelf_view() {
                view.update(cx, |v, cx| v.set_current(None, cx))
            }
            if dismiss && page {
                self.suppress_reopening(key);
            }
            if (screen || self.ws().active == key.chat)
                && self.ws().page == Page::Chats
                && (!page
                    || !self
                        .ws_mut()
                        .content
                        .navigation
                        .as_mut()
                        .is_some_and(|nav| nav.restore(&key.chat, w, cx)))
            {
                self.focus(w, cx);
            }
            cx.notify();
        }
    }
    pub(in crate::workspace) fn escape_document(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.drag == 2 {
            self.end_document_resize(true, cx);
            return true;
        }
        let views = &self.ws().content;
        let Some(key) = views
            .modal
            .as_ref()
            .or_else(|| {
                views.panes.get(&self.ws().active).filter(|p| {
                    (!p.doc.is_page() && !p.automatic)
                        || views.cover
                        || views
                            .navigation
                            .as_ref()
                            .is_some_and(|nav| nav.inside(w, cx))
                })
            })
            .map(|p| p.doc.key.clone())
        else {
            return false;
        };
        self.close_document(&key, true, w, cx);
        true
    }
    pub(super) fn set_presentation(
        &mut self,
        key: &Key,
        modal: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let views = &mut self.ws_mut().content;
        let shown = if modal {
            views.panes.get(&key.chat)
        } else {
            views.modal.as_ref()
        };
        // A later revision may have changed the active card between
        // pointer down and activation. Never move a different document.
        if shown.is_none_or(|pane| pane.doc.key != *key) {
            return;
        }
        let Some(mut pane) = (if modal {
            views.panes.remove(&key.chat)
        } else {
            views.modal.take()
        }) else {
            return;
        };
        pane.automatic = false;
        views.opens.reopen(key);
        let prior = if modal {
            views.modal.replace(pane)
        } else {
            views.panes.insert(key.chat.clone(), pane)
        };
        if let Some(old) = prior {
            views.leave(&old.doc.key);
            self.suppress_reopening(&old.doc.key);
        }
        self.focus_document(w, cx);
        cx.notify();
    }
    pub(super) fn read_screen(
        &mut self,
        connection: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(env) = ws
            .store
            .meta
            .fleet
            .connection(connection)
            .and_then(|c| ws.store.meta.fleet.environment(&c.environment_id))
            .cloned()
        else {
            self.warn("This screen’s computer is no longer in Connections.", cx);
            return;
        };
        let Some(owner) = ws.shelf_view().map(|v| v.entity_id()) else {
            self.warn("Screen unavailable.", cx);
            return;
        };
        let current = move |ws: &Workspace, connection: &str, env: &domain::Environment| {
            let fleet = &ws.store.meta.fleet;
            ws.shelf_view().is_some_and(|v| v.entity_id() == owner)
                && fleet
                    .connection(connection)
                    .is_some_and(|c| c.environment_id == env.id)
                && fleet
                    .environment(&env.id)
                    .is_some_and(|e| e.computer_id == env.computer_id)
        };
        let chat = ws.active.clone();
        let connection = connection.to_owned();
        let id = id.to_owned();
        let stamp = new_id();
        self.ws_mut()
            .content
            .pending
            .insert(chat.clone(), stamp.clone());
        let args = json!({"environmentId":env.id,"request":{"op":"read","id":id}});
        self.request("manage_screen", args, w, cx, move |s, result, w, cx| {
            let valid = current(s.ws(), &connection, &env);
            let done = !result.as_ref().is_ok_and(|v| v["id"] == id);
            if !s
                .ws_mut()
                .content
                .accept_screen_reply(&chat, &stamp, valid, done)
            {
                return;
            }
            let detail = match result {
                Ok(v) if v["id"] == id => v,
                Ok(_) => {
                    s.warn("Screen unavailable.", cx);
                    return;
                }
                Err(e) => {
                    s.warn(e, cx);
                    return;
                }
            };
            let args = json!({"environmentId":env.id,"request":{"op":"load","id":id}});
            s.request("manage_screen", args, w, cx, move |s, result, w, cx| {
                let valid = current(s.ws(), &connection, &env);
                if !s
                    .ws_mut()
                    .content
                    .accept_screen_reply(&chat, &stamp, valid, true)
                {
                    return;
                }
                if s.ws().active != chat || s.ws().page != Page::Chats {
                    return;
                }
                match result {
                    Ok(mut payload) => s.present_screen(
                        &env.id,
                        detail,
                        payload["values"].take(),
                        Some(&connection),
                        w,
                        cx,
                    ),
                    Err(e) => s.warn(e, cx),
                }
            });
        });
    }
    pub(super) fn show_document(
        &mut self,
        doc: Rc<Document>,
        modal: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if doc.key.chat != self.ws().active && !matches!(doc.data, Content::Screen { .. }) {
            if self.comparison_visible(&doc.key.chat) {
                self.select_chat(&doc.key.chat, w, cx);
            }
            if doc.key.chat != self.ws().active {
                return;
            }
        }
        self.ws_mut().content.pending.remove(&doc.key.chat);
        if let Content::Published { account, url } = &doc.data {
            if !cfg!(windows) || account.is_empty() {
                self.open_artifact_link(url, cx);
                return;
            }
            if !studio_surfaces::published(url) {
                self.warn("Invalid artifact link.", cx);
                return;
            }
        }
        let chat = doc.key.chat.clone();
        if !modal {
            self.close_agent(&chat, cx);
        }
        let views = &mut self.ws_mut().content;
        if doc.is_page() {
            views.opens.reopen(&doc.key);
            if !modal
                && let Some(open) = views.panes.get_mut(&chat).filter(|p| p.doc.key == doc.key)
            {
                open.automatic = false;
                self.focus_document(w, cx);
                cx.notify();
                return;
            }
        }
        if modal && views.panes.get(&chat).is_some_and(|p| p.doc.key == doc.key) {
            self.set_presentation(&doc.key, true, w, cx);
            return;
        }
        if modal
            && doc.is_page()
            && let Some(old) = views.panes.remove(&chat)
        {
            views.leave(&old.doc.key);
            self.suppress_reopening(&old.doc.key);
        }
        let views = &mut self.ws_mut().content;
        let pane = Pane::new(doc.clone(), false);
        let prior = if modal {
            views.modal.replace(pane)
        } else {
            views.panes.insert(chat.clone(), pane)
        };
        if let Some(old) = prior
            && old.doc.key != doc.key
        {
            views.leave(&old.doc.key);
            self.suppress_reopening(&old.doc.key);
        }
        self.focus_document(w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::Viewers;

    #[test]
    fn card_read_and_values_stay_with_the_original_shelf_and_request() {
        let mut views = Viewers::default();
        let issue = |views: &mut Viewers, stamp: &str| {
            views.pending.insert("same-chat".into(), stamp.into());
        };
        issue(&mut views, "read");
        // A replacement shelf cannot launch Load with the retired Read reply.
        assert!(!views.accept_screen_reply("same-chat", "read", false, false));
        assert!(views.pending.is_empty());

        issue(&mut views, "load");
        assert!(views.accept_screen_reply("same-chat", "load", true, false));
        // Nor may the old values populate a screen when the shelf changed.
        assert!(!views.accept_screen_reply("same-chat", "load", false, true));
        assert!(views.pending.is_empty());

        issue(&mut views, "current");
        assert!(!views.accept_screen_reply("same-chat", "load", false, true));
        assert!(views.accept_screen_reply("same-chat", "current", true, false));
        assert!(views.accept_screen_reply("same-chat", "current", true, true));
        assert!(!views.accept_screen_reply("same-chat", "current", true, true));
        assert!(views.pending.is_empty());
    }
}
