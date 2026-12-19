//! A search holds cheap immutable snapshots. Superseded searches stop
//! walking conversations, including if a new workspace types the same text.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct Search {
    generation: Option<Arc<AtomicBool>>,
    select: bool,
}
impl Search {
    fn stop(&mut self) {
        if let Some(token) = self.generation.take() {
            token.store(true, Ordering::Release);
        }
        self.select = false;
    }
    fn start(&mut self) -> Arc<AtomicBool> {
        self.stop();
        let token = Arc::new(AtomicBool::new(false));
        self.generation = Some(token.clone());
        token
    }
    pub(super) fn pending(&self) -> bool {
        self.generation.is_some()
    }
}
impl Drop for Search {
    fn drop(&mut self) {
        self.stop()
    }
}

fn matches_text(chat: &Conversation, meta: &domain::Meta, query: &str, stop: &AtomicBool) -> bool {
    let location = chat.location.as_ref();
    let computer =
        location.and_then(|l| meta.fleet.computers.iter().find(|v| v.id == l.computer_id));
    let environment = location.and_then(|l| meta.fleet.environment(l.target()));
    let owner = chat
        .settings
        .connection_id
        .as_deref()
        .and_then(|id| meta.fleet.owner(id));
    let fields = [
        chat.title.as_str(),
        chat.settings.provider.name(),
        location.map_or("", |l| l.path.as_str()),
        chat.get("worktree")["folder"].as_str().unwrap_or_default(),
        computer.map_or("", |c| &c.name),
        environment.map_or("", |e| &e.name),
        owner.map_or("", |a| &a.name),
        &chat.settings.model,
    ];
    if fields.join(" ").to_lowercase().contains(query) {
        return true;
    }
    for m in &chat.messages {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        if m.blocks.iter().any(|b|matches!(b.as_ref(),Block::Markdown{text,..} if text.to_lowercase().contains(query))) {return true;}
    }
    false
}

impl Studio {
    fn choose_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let list = self.ws().navigation_rows(self.history, cx);
        if let Some(row) = list.rows.iter().find(|row| {
            matches!(
                row,
                Entry::Conversation { .. } | Entry::Scratch(_) | Entry::Reminder { .. }
            )
        }) {
            self.select_chat(row.id(), w, cx)
        }
    }
    pub(crate) fn search_workspace(
        &mut self,
        event: &InputEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ws().ready {
            return;
        }
        if matches!(event, InputEvent::PressEnter { .. }) {
            if self.search.read(cx).is_composing() {
                return;
            }
            if self.ws().nav.search.pending() {
                self.ws_mut().nav.search.select = true;
            } else {
                self.choose_search(w, cx)
            }
            return;
        }
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let q = self.search.read(cx).value().trim().to_lowercase();
        self.nav_cursor(0, false);
        let ws = self.ws_mut();
        ws.nav.search.stop();
        ws.nav_index.clear();
        ws.query = q.clone();
        ws.search_results.clear();
        if !q.is_empty() {
            let token = ws.nav.search.start();
            let items = ws
                .store
                .order()
                .iter()
                .filter_map(|id| ws.store.snapshot(id))
                .collect::<Vec<_>>();
            let meta = ws.store.meta.clone();
            cx.spawn_in(w, async move |weak, app| {
                let stop = token.clone();
                let matches = app
                    .background_executor()
                    .spawn(async move {
                        let mut matched = Vec::new();
                        for c in items {
                            if stop.load(Ordering::Acquire) {
                                return None;
                            }
                            if matches_text(&c, &meta, &q, &stop) {
                                matched.push(c.id.clone());
                            }
                        }
                        Some(matched)
                    })
                    .await;
                let Some(matches) = matches else { return };
                let _ = weak.update_in(app, |s, w, cx| {
                    let ws = s.ws_mut();
                    if !ws
                        .nav
                        .search
                        .generation
                        .as_ref()
                        .is_some_and(|v| Arc::ptr_eq(v, &token))
                    {
                        return;
                    }
                    ws.search_results = matches;
                    ws.nav_index.clear();
                    let select = ws.nav.search.select;
                    ws.nav.search.stop();
                    if select && s.search.read(cx).focus_handle(cx).is_focused(w) {
                        s.choose_search(w, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
    pub(super) fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.set_value("", w, cx);
            input.focus(w, cx)
        });
        self.search_workspace(&InputEvent::Change, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn newer_search_and_workspace_drop_retire_previous_snapshots() {
        let mut search = Search::default();
        let a = search.start();
        search.select = true;
        let b = search.start();
        assert!(a.load(Ordering::Acquire));
        assert!(!search.select);
        assert!(!b.load(Ordering::Acquire));
        drop(search);
        assert!(b.load(Ordering::Acquire));
    }
}
