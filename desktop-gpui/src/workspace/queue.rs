//! Shared queued messages run on the owning computer, even if the sender
//! has closed the viewer. No polling loop or mounted chat is required.
use super::*;
mod handoff;
use domain::{QueueOwner, Queued};
pub(super) use handoff::Handoffs;

impl Workspace {
    pub(super) fn queue_owner(&self, chat: &Conversation) -> QueueOwner<'_> {
        QueueOwner::for_chat(
            &self.store.meta.fleet,
            chat,
            &self.environment,
            !cfg!(target_family = "wasm"),
            |host| self.link.computers.get(host).map(|p| p.queues),
        )
    }

    pub(super) fn queue_connected(&self, id: &str) -> bool {
        self.store
            .get(id)
            .and_then(|chat| chat.settings.connection_id.as_deref())
            .is_some_and(|c| {
                self.local(c)
                    || self.link.connected()
                        && self.link.status() == Some(studio_bridge::Phase::Connected)
            })
    }
}

impl Studio {
    /// Re-evaluate when state arrives from storage, the host, or another
    /// device. These triggers deliberately include already-completed chats.
    pub(super) fn reconcile_queues(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready
            || ws.sync.closing
            || ws
                .store
                .meta
                .queued_messages
                .as_ref()
                .is_none_or(Vec::is_empty)
        {
            return;
        }
        let actions = ws.store.queue_actions(|chat| {
            if ws.handoffs.active(&chat.id) {
                QueueOwner::None
            } else {
                ws.queue_owner(chat)
            }
        });
        for id in actions.load {
            self.hydrate(id, cx);
        }
        self.ws_mut().store.hold_items(&actions.hold);
        let restored = self.restore_held(w, cx);
        if restored || !actions.hold.is_empty() {
            self.flush(w, cx);
        }
        for (id, item) in actions.takeover {
            self.try_handoff(id, item, w, cx);
        }
        for (id, item) in actions.send {
            if self.check_send(&id).is_err() || !self.ws().queue_connected(&id) {
                continue;
            }
            let options = self.ws().flow_options(&id, cx);
            match self
                .ws_mut()
                .store
                .start_queued_with(&item, options, millis())
            {
                Ok(run) => self.start_send(run, false, w, cx),
                Err(e) => self.warn(e, cx),
            }
        }
    }

    pub(super) fn restore_held(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let ws = self.ws_mut();
        if ws.handoffs.active(&ws.active) {
            return false;
        }
        let items = ws.store.take_held(&ws.active, &ws.environment);
        if items.is_empty() {
            return false;
        }
        self.return_to_composer(items, w, cx);
        true
    }

    fn return_to_composer(&mut self, items: Vec<Queued>, w: &mut Window, cx: &mut Context<Self>) {
        let id = &items[0].conversation_id;
        let ws = self.ws_mut();
        let value = ws.return_items(id, &items);
        if &ws.active == id {
            if ws.panel.is_none() && ws.page == Page::Chats {
                self.set_composer(value, w, cx);
            } else {
                // A remote cancellation must not move focus out of a dialog.
                self.compose
                    .update(cx, |field, cx| field.set_value(value, w, cx));
            }
        }
    }

    pub(super) fn take_back(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.handoffs.sending(id) || !ws.store.queue(&ws.active).any(|q| q.id == id) {
            return;
        }
        if let Some(item) = ws.store.unqueue(id) {
            self.return_to_composer(vec![item], w, cx);
            self.flush(w, cx);
        }
    }
}
