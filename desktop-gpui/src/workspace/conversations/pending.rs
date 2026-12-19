//! A submit pressed while saved work is being read belongs to that read.
//! It is never persisted, replayed on reconnect, or transferred to another
//! chat. An edit leaves the new draft for a fresh Send.
use super::*;

pub(in crate::workspace) struct PendingSubmit {
    id: String,
    created: String,
    last: Option<String>,
    settings: Settings,
    location: Option<domain::Location>,
    input: Submission,
    steer: bool,
}

impl PendingSubmit {
    fn new(chat: &Conversation, input: Submission, steer: bool) -> Self {
        Self {
            id: chat.id.clone(),
            created: chat.created_at.clone(),
            last: chat.messages.last().map(|m| m.id.clone()),
            settings: chat.settings.clone(),
            location: chat.location.clone(),
            input,
            steer,
        }
    }
    fn matches(&self, chat: &Conversation, text: &str, images: &[Value]) -> bool {
        chat.id == self.id
            && chat.created_at == self.created
            && chat.active_run().is_none()
            && chat.messages.last().map(|m| m.id.as_str()) == self.last.as_deref()
            && chat.settings == self.settings
            && chat.location == self.location
            && text == self.input.text
            && images == self.input.images.as_slice()
    }
}

impl Studio {
    pub(super) fn wait_for_submission(
        &mut self,
        id: String,
        input: Submission,
        steer: bool,
        cx: &mut Context<Self>,
    ) {
        self.ws_mut().pending_submit = None;
        if !self.ws().queue_connected(&id) {
            self.warn("Computer offline.", cx);
            return;
        }
        self.hydrate(id.clone(), cx);
        let ws = self.ws_mut();
        if ws.loading.contains(&id)
            && let Some(chat) = ws.selected()
        {
            ws.pending_submit = Some(PendingSubmit::new(chat, input, steer));
        }
    }
    pub(in crate::workspace) fn finish_pending_submit(
        &mut self,
        id: &str,
        loaded: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.ws_mut().pending_submit.take_if(|p| p.id == id) else {
            return;
        };
        let ws = self.ws();
        if !loaded
            || ws.active != id
            || ws.store.is_light(id)
            || !ws.queue_connected(id)
            || ws.panel.is_some()
            || ws.page != Page::Chats
            || self.drawer
            || ws.sync.closing
            || !ws.ready
        {
            return;
        }
        let Some(chat) = ws.selected() else { return };
        let key = ws.key();
        let text = self.compose.read(cx).text().to_string();
        let images = ws
            .attachments
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if pending.matches(chat, &text, images) {
            // Run the usual validation and save barrier exactly once.
            self.send_message(pending.steer, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Conversation, PendingSubmit, Settings, Submission};
    use serde_json::json;

    #[test]
    fn a_delayed_submit_only_matches_the_exact_unchanged_draft_and_destination() {
        let mut chat = Conversation::new(Settings::default(), None, 20);
        let mut input = Submission::from("ship");
        input.images.push(json!({"id":"lake"}));
        let held = PendingSubmit::new(&chat, input.clone(), false);
        assert!(held.matches(&chat, "ship", &input.images));
        assert!(!held.matches(&chat, "ship ", &input.images));
        assert!(!held.matches(&chat, "ship", &[]));
        assert!(!held.matches(&chat, "ship", &[json!({"id":"hill"})]));
        let other = Conversation::new(Settings::default(), None, 20);
        assert!(!held.matches(&other, "ship", &input.images));
        chat.settings.connection_id = Some("different".into());
        assert!(!held.matches(&chat, "ship", &input.images));
        chat.settings = Settings::default();
        chat.created_at.push('1');
        assert!(!held.matches(&chat, "ship", &input.images));
    }
}
