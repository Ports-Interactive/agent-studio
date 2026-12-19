//! Opening a conversation from search, a link or the notification area
//! reveals its actual computer/session and folder. Reminder cards stay in
//! Active even when the associated chat lives in History.
use super::*;
use domain::{Location, Timeline};

impl Studio {
    pub(super) fn open_reminder(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.open_selection(id, false, w, cx)
    }

    pub(super) fn open_navigation_entry(
        &mut self,
        row: &Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(row, Entry::Reminder { .. }) {
            self.open_reminder(row.id(), w, cx);
        } else {
            self.select_chat(row.id(), w, cx);
        }
    }

    pub(super) fn start_in_group(
        &mut self,
        location: Location,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Archive fallback also makes a new chat, but must leave the user's
        // current filter alone. Only the explicit plus has reveal behavior.
        if self.search.read(cx).text().len() != 0 {
            self.search
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.search_workspace(&InputEvent::Change, w, cx);
        }
        self.new_at(location, w, cx);
        if !self.ws().closed_groups.is_empty() {
            let fresh = &self.ws().fresh;
            let section = format!("section-{}", fresh.computer_id);
            let folder = movement::folder_id(fresh.location.as_ref());
            self.expand_navigation(section, folder);
        }
        // This is an explicit request to write, including on phones.
        self.compose.update(cx, |input, cx| input.focus(w, cx));
    }

    pub(in crate::workspace) fn reveal_selection(
        &mut self,
        id: &str,
        fresh: Option<&Scratch>,
        cx: &App,
    ) {
        if fresh.is_some_and(|s| s.extra.contains_key("workflow"))
            || self.ws().owned_by_flow(id, cx)
        {
            return;
        }
        let ws = self.ws();
        let lead = ws.repos.index.lead(id);
        let history = ws.store.get(lead).is_some_and(|chat| chat.archived());
        self.history = history;
        if self.ws().closed_groups.is_empty() {
            return;
        }
        let ws = self.ws();
        let lead = ws.repos.index.lead(id);
        if ws
            .store
            .meta
            .list("pins")
            .iter()
            .any(|p| p["conversationId"] == lead)
        {
            if self
                .ws_mut()
                .closed_groups
                .remove(&format!("pinned-{history}"))
            {
                self.ws().nav_index.clear();
            }
            return;
        }
        let places = ws.sidebar_places();
        let chat = ws.store.get(lead);
        let place = if let Some(s) = fresh {
            places.saved(s)
        } else {
            chat.and_then(|c| ws.chat_place(c))
        };
        let section = if let Some(c) = chat.filter(|_| history) {
            let used = c.last_used();
            let timeline = Timeline::new(&ws.store.meta);
            ws.history_key(Some(used), timeline.at(used).map(|s| s.id))
        } else {
            places.computer(place.as_ref()).to_string()
        };
        self.expand_navigation(
            format!("section-{section}"),
            movement::folder_id(place.as_ref()),
        );
    }

    fn expand_navigation(&mut self, section: String, folder: String) {
        let ws = self.ws_mut();
        // Both ancestors may have been folded independently.
        let parent = ws.closed_groups.remove(&section);
        let child = ws.closed_groups.remove(&format!("{section}-{folder}"));
        if parent || child {
            ws.nav_index.clear()
        }
    }
}
