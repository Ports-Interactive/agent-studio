use super::cards::page_key;
use super::*;

impl Viewers {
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
            slot.doc = None;
            slot.loaded = false;
            slot.bounds = None;
            slot.error = None;
        }
    }
    pub(in crate::workspace) fn report(&self, active: &str) -> Value {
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
        json!({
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
            views.leave(&old.doc.key);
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
        self.ws_mut().content.dismissed.remove(id);
    }
    fn suppress_reopening(&mut self, chat: &str) {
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
            self.ws_mut().content.dismissed.insert(chat.into(), id);
        }
    }
    pub(super) fn restart_document(&self, key: &Key) {
        let views = &self.ws().content;
        if let Some(engine) = &views.engine {
            if let Some(slot) = views.grid.borrow_mut().slots.get_mut(key) {
                slot.error = None;
                slot.loaded = false;
            }
            engine.reload(key);
        }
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
        let closed = if views.modal.as_ref().is_some_and(|m| m.doc.key == *key) {
            views.modal.take()
        } else if views
            .panes
            .get(&key.chat)
            .is_some_and(|p| p.doc.key == *key)
        {
            views.panes.remove(&key.chat)
        } else {
            None
        };
        if let Some(closed) = closed {
            views.leave(key);
            let screen = matches!(closed.doc.data, Content::Screen { .. });
            if screen && let Some(view) = self.ws().shelf_view() {
                view.update(cx, |v, cx| v.set_current(None, cx))
            }
            if dismiss
                && matches!(
                    closed.doc.data,
                    Content::Artifact { .. } | Content::Published { .. }
                )
            {
                self.suppress_reopening(&key.chat);
            }
            if (screen || self.ws().active == key.chat) && self.ws().page == Page::Chats {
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
                views
                    .panes
                    .get(&self.ws().active)
                    .filter(|p| !p.automatic || views.cover)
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
        let Some(mut pane) = (if modal {
            views.panes.remove(&key.chat)
        } else {
            views.modal.take()
        }) else {
            return;
        };
        pane.automatic = false;
        let prior = if modal {
            views.modal.replace(pane)
        } else {
            views.panes.insert(key.chat.clone(), pane)
        };
        if let Some(old) = prior {
            views.leave(&old.doc.key);
            self.suppress_reopening(&key.chat);
        }
        self.overlay_focus.focus(w, cx);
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
            if s.ws().content.pending.get(&chat) != Some(&stamp) {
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
                if s.ws().content.pending.get(&chat) != Some(&stamp) {
                    return;
                }
                s.ws_mut().content.pending.remove(&chat);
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
        if let Content::Published { url, .. } = &doc.data {
            if !studio_surfaces::published(url) {
                self.warn("Invalid artifact link.", cx);
                return;
            }
            if !cfg!(windows) {
                cx.open_url(url);
                return;
            }
        }
        let chat = doc.key.chat.clone();
        if !modal {
            self.close_agent(&chat, cx);
        }
        let views = &mut self.ws_mut().content;
        if modal && views.panes.get(&chat).is_some_and(|p| p.doc.key == doc.key) {
            self.set_presentation(&doc.key, true, w, cx);
            return;
        }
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
            self.suppress_reopening(&chat);
        }
        self.overlay_focus.focus(w, cx);
        cx.notify();
    }
    fn auto_page(
        &mut self,
        doc: Rc<Document>,
        message: &str,
        live: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if !cfg!(windows) && matches!(doc.data, Content::Published { .. }) {
            return;
        }
        let chat = doc.key.chat.clone();
        let ws = self.ws();
        if ws.work.history.read(cx).is_open(&chat)
            || ws
                .content
                .dismissed
                .get(&chat)
                .is_some_and(|id| id == message)
        {
            return;
        }
        let can_cover = cfg!(not(target_family = "wasm"))
            && chat == ws.active
            && ws.page == Page::Chats
            && !self.drawer
            && ws.panel.is_none()
            && ws.media.preview.is_none()
            && ws.content.modal.is_none()
            && self.chat().scroll.is_following_tail()
            && self.compose.read(cx).value().is_empty()
            && ws.attachments.get(&ws.key()).is_none_or(|v| v.is_empty())
            && self.room_for_document(f32::from(w.fully_visible_bounds().size.width)) == 0.;
        let views = &mut self.ws_mut().content;
        if let Some(display) = views
            .modal
            .as_mut()
            .filter(|p| p.doc.key == doc.key)
            .or_else(|| views.panes.get_mut(&chat).filter(|p| p.doc.key == doc.key))
        {
            let reload = !live && matches!(doc.data, Content::Published { .. });
            display.doc = doc.clone();
            if reload {
                self.restart_document(&doc.key);
            }
        } else {
            let mut pane = Pane::new(doc, true);
            pane.cover_now = can_cover;
            if let Some(old) = views.panes.insert(chat, pane) {
                views.leave(&old.doc.key);
            }
        }
        cx.notify();
    }
    pub(in crate::workspace) fn reported_page(
        &mut self,
        run: &str,
        id: &str,
        live: bool,
        published: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(chat) = ws.store.owner(run).and_then(|id| ws.store.get(id)) else {
            return;
        };
        let Some(message) = chat.running() else {
            return;
        };
        let field = if published {
            "publishedArtifacts"
        } else {
            "artifacts"
        };
        if let Some(record) = message.list(field).iter().find(|r| r["id"] == id)
            && let Some(doc) = ws.page_record(chat, message, record, published)
        {
            let message = message.id.clone();
            self.auto_page(doc, &message, live, w, cx);
        }
    }
    pub(in crate::workspace) fn delivered_page(
        &mut self,
        owner: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self
            .ws()
            .store
            .get(owner)
            .and_then(|chat| chat.messages.last())
        else {
            return;
        };
        if !message.list("artifacts").is_empty()
            || !message.list("publishedArtifacts").is_empty()
            || !message.get("structuredOutput").is_null()
        {
            return;
        }
        if let Some((tag, page)) = parts::delivered(message) {
            let doc = Document::page(owner, page_key(message, &tag), page);
            let message = message.id.clone();
            self.auto_page(doc, &message, false, w, cx);
        }
    }
}
