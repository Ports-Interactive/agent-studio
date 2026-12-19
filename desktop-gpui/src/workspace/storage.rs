//! Match the desktop's five recent conversations and the Viewer's open
//! conversation. Closed rows retain their GPUI ListState, expansion choices,
//! drafts, image references and usage. Only reconstructible work is released.
use super::*;
use domain::StoredProjection;
use std::collections::VecDeque;

#[cfg(not(target_family = "wasm"))]
const GRACE: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Hydrated {
    recent: VecDeque<String>,
    #[cfg(target_family = "wasm")]
    pub(super) deferred: Option<(studio_relay::DisplaySource, Arc<Conversation>)>,
    ready: HashMap<String, StoredProjection>,
    #[cfg(not(target_family = "wasm"))]
    writes: Writes,
}

#[cfg(not(target_family = "wasm"))]
#[derive(Default)]
struct Writes {
    // Ordered publication consumes the exact disk snapshot even during a
    // concurrent poll. Wait for its receipt before dropping expanded work.
    publishing: Option<u64>,
    changed: HashMap<String, Instant>,
    wake: Option<Instant>,
    idle: HashSet<String>,
    preparing: Option<String>,
}

#[cfg(not(target_family = "wasm"))]
impl Writes {
    fn mature(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        self.changed.retain(|id, until| {
            if *until <= now {
                self.idle.insert(id.clone());
                return false;
            }
            next = Some(next.map_or(*until, |n| n.min(*until)));
            true
        });
        next
    }
}

impl Hydrated {
    pub(super) fn selected(&mut self, id: &str) {
        #[cfg(target_family = "wasm")]
        if self
            .deferred
            .as_ref()
            .is_some_and(|(_, body)| body.id != id)
        {
            self.deferred = None;
        }
        self.recent.retain(|s| s != id);
        self.recent.push_front(id.to_owned());
        self.recent
            .truncate(if cfg!(target_family = "wasm") { 1 } else { 5 });
    }
    pub(super) fn forget(&mut self, id: &str) {
        #[cfg(target_family = "wasm")]
        if self
            .deferred
            .as_ref()
            .is_some_and(|(_, body)| body.id == id)
        {
            self.deferred = None;
        }
        self.recent.retain(|s| s != id);
        self.ready.remove(id);
        #[cfg(not(target_family = "wasm"))]
        {
            self.writes.changed.remove(id);
            self.writes.idle.remove(id);
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn publishing(&mut self, revision: u64) {
        self.writes.publishing = Some(revision);
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn published(&mut self, revision: u64) {
        if self.writes.publishing.is_some_and(|r| r <= revision) {
            self.writes.publishing = None;
        }
    }
    /// A patch already carries just the changed rows and the exact set that
    /// are light. Avoid walking the workspace or scanning old replies.
    pub(super) fn writing(&mut self, patch: &domain::Patch) {
        #[cfg(not(target_family = "wasm"))]
        let until = Instant::now() + GRACE;
        for chat in &patch.upsert {
            if patch.restore.contains_key(&chat.id) {
                continue;
            }
            self.ready.remove(&chat.id);
            #[cfg(not(target_family = "wasm"))]
            {
                self.writes.changed.insert(chat.id.clone(), until);
                self.writes.idle.remove(&chat.id);
            }
        }
        for id in &patch.removed {
            self.forget(id);
        }
    }
}

impl Workspace {
    pub(super) fn restore_recorded(&mut self, id: &str, chat: Conversation) -> Result<(), String> {
        if chat.id != id {
            return Err("Saved conversation changed.".into());
        }
        if let Some(p) = self.store.hydrate_tracked(chat)? {
            self.hydrated.ready.insert(id.to_owned(), p);
        }
        self.refresh_pages(id);
        Ok(())
    }
    fn releasing(&self) -> bool {
        if !self.ready
            || self.sync.closing
            || self.error.is_some()
            || self.sync.fault.is_some()
            || self.sync.draft_fault.is_some()
            || self.sync.saving.is_some()
            || self.sync.drafting.is_some()
            || !self.sync.wait.is_empty()
        {
            return false;
        }
        #[cfg(not(target_family = "wasm"))]
        return self.native.is_some() && self.hydrated.writes.publishing.is_none();
        #[cfg(target_family = "wasm")]
        return self.link.connected()
            && self.link.status() == Some(studio_bridge::Phase::Connected);
    }
    fn idle_for_projection(&self, id: &str, cx: &App) -> bool {
        id != self.active
            && !self.hydrated.recent.iter().any(|recent| recent == id)
            && !self.loading.contains(id)
            && !self.uploads.contains_key(&format!("chat:{id}"))
            && !self
                .comparison_grid()
                .is_some_and(|c| c.ids().any(|m| m == id))
            && !self.repos.locked(id)
            && !self.revisions.locked(id)
            && !self.content.holds_chat(id)
            && !self.work.holds_chat(id, cx)
            && !self.reports.as_ref().is_some_and(|r| r.holds_chat(id))
            && !self.flows.as_ref().is_some_and(|f| f.holds_chat(id))
            && !self
                .running
                .keys()
                .any(|run| self.store.owner(run) == Some(id))
            && self.store.can_release(id)
            && self
                .store
                .get(id)
                .and_then(studio_usage::limited_reply)
                .is_none()
    }
    /// Work and usage readers can finish between the request and this check.
    /// Never clear the UI state for a row just because it became light.
    pub(super) fn settle_work(&mut self, cx: &mut Context<Studio>) {
        if !self.releasing() {
            return;
        }
        if !self.hydrated.ready.is_empty() {
            let mut leases = std::mem::take(&mut self.hydrated.ready);
            let mut retired = Vec::new();
            for (id, stored) in leases.drain() {
                if self.store.is_light(&id)
                    || self
                        .store
                        .get(&id)
                        .is_none_or(|current| !stored.describes(current))
                {
                    continue;
                }
                if !self.idle_for_projection(&id, cx) {
                    self.hydrated.ready.insert(id, stored);
                    continue;
                }
                if let Some(previous) = self.store.return_to_projection(stored) {
                    self.content.release_chat(&id, false);
                    self.work.history.update(cx, |h, _| h.invalidate(&id));
                    retired.push(previous);
                }
            }
            if !retired.is_empty() {
                // Destruction of a large tool result can also be expensive.
                cx.background_executor()
                    .spawn(async move { drop(retired) })
                    .detach();
                cx.notify();
            }
        }
        #[cfg(not(target_family = "wasm"))]
        self.settle_edits(cx);
    }

    #[cfg(not(target_family = "wasm"))]
    fn settle_edits(&mut self, cx: &mut Context<Studio>) {
        let now = Instant::now();
        let writes = &mut self.hydrated.writes;
        if writes.wake.is_none()
            && !writes.changed.is_empty()
            && let Some(when) = writes.mature(now)
        {
            writes.wake = Some(when);
            let instance = self.instance.clone();
            cx.spawn(async move |weak, app| {
                app.background_executor()
                    .timer(when.saturating_duration_since(Instant::now()))
                    .await;
                let _ = weak.update(app, |studio, cx| {
                    if let Some(ws) = studio.workspace.as_deref_mut()
                        && ws.instance == instance
                        && ws.hydrated.writes.wake == Some(when)
                    {
                        ws.hydrated.writes.wake = None;
                        ws.settle_work(cx);
                    }
                });
            })
            .detach();
        }
        if writes.preparing.is_some() || writes.idle.is_empty() {
            return;
        }
        writes
            .idle
            .retain(|id| self.store.get(id).is_some() && !self.store.is_light(id));
        let Some(id) = self
            .hydrated
            .writes
            .idle
            .iter()
            .find(|id| self.idle_for_projection(id, cx))
            .cloned()
        else {
            return;
        };
        let writes = &mut self.hydrated.writes;
        writes.idle.remove(&id);
        let Some(current) = self.store.snapshot(&id) else {
            return;
        };
        let instance = self.instance.clone();
        writes.preparing = Some(id.clone());
        // Serialize projection of new full chats so simultaneous completions
        // cannot fan out into a second copy of the entire workspace.
        cx.spawn(async move |weak, app| {
            let projection = app
                .background_executor()
                .spawn(async move { StoredProjection::from_desktop(&current) })
                .await;
            let _ = weak.update(app, |studio, cx| {
                if let Some(ws) = studio.workspace.as_deref_mut()
                    && ws.instance == instance
                    && ws.hydrated.writes.preparing.as_ref() == Some(&id)
                {
                    ws.hydrated.writes.preparing = None;
                    if let Some(stored) = projection
                        && ws.store.get(&id).is_some_and(|c| stored.describes(c))
                        && !ws.hydrated.writes.changed.contains_key(&id)
                    {
                        ws.hydrated.ready.insert(id, stored);
                    }
                    ws.settle_work(cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::Hydrated;
    use std::{sync::Arc, time::Duration};
    use studio_domain::{Chat, Settings, Store};

    #[test]
    fn recent_conversations_are_unique_and_reopen_in_selection_order() {
        let mut cache = Hydrated::default();
        for id in ["a", "b", "c", "d", "a", "e", "f"] {
            cache.selected(id);
        }
        assert_eq!(cache.recent, ["f", "e", "a", "d", "c"]);
        cache.forget("a");
        assert_eq!(cache.recent, ["f", "e", "d", "c"]);
    }

    #[test]
    fn delay_only_the_edited_full_chat_and_rearm_on_another_save() {
        let mut cache = Hydrated::default();
        let mut store = Store::default();
        let full = Chat::new(Settings::default(), None, 0);
        let light = Chat::new(Settings::default(), None, 0);
        let id = full.id.clone();
        store.load(full, Vec::new()).unwrap();
        store.edit(&id).unwrap().title = "editing".into();
        let mut patch = store.patch().unwrap();
        patch
            .restore
            .insert(light.id.clone(), Arc::new(vec!["m".into()]));
        patch.upsert.push(Arc::new(light));
        cache.writing(&patch);
        assert_eq!(cache.writes.changed.len(), 1);
        let when = cache.writes.changed[&id];
        assert_eq!(
            cache.writes.mature(when - Duration::from_millis(1)),
            Some(when)
        );
        assert!(cache.writes.idle.is_empty());
        assert_eq!(cache.writes.mature(when), None);
        assert!(cache.writes.idle.contains(&id));
        cache.writing(&patch);
        assert!(cache.writes.idle.is_empty());
        assert!(cache.writes.changed.contains_key(&id));
        patch.upsert.clear();
        patch.removed.push(id);
        cache.writing(&patch);
        assert!(cache.writes.changed.is_empty());
        assert!(cache.writes.idle.is_empty());
    }

    #[test]
    fn an_earlier_publication_cannot_release_a_later_save() {
        let mut cache = Hydrated::default();
        cache.publishing(7);
        cache.publishing(11);
        cache.published(7);
        assert_eq!(cache.writes.publishing, Some(11));
        cache.published(11);
        assert!(cache.writes.publishing.is_none());
    }
}
