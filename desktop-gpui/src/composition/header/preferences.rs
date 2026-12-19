//! Only icon choices belong in shared metadata. Recently used folders stay
//! scoped to the local desktop profile or the authenticated Viewer workspace.
use super::*;
use crate::device_prefs::Store as DeviceStore;

const RECENT: &str = "recent-locations";
const HIDDEN: &str = "folder-browser-hidden";

#[derive(Default)]
pub(super) struct Preferences {
    pub recent: Vec<Location>,
    pub hidden: bool,
    dirty: bool,
    hidden_changed: bool,
    loading: bool,
    store: Option<DeviceStore>,
    epoch: u64,
    opening: Option<(usize, String, Scratch)>,
}
fn merge(recent: &mut Vec<Location>, prior: Vec<Location>) {
    let mut observed: HashSet<_> = recent.iter().map(location::key).collect();
    recent.extend(
        prior
            .into_iter()
            .filter(|loc| observed.insert(location::key(loc))),
    );
}
impl Workspace {
    pub(in crate::workspace) fn projects_ready(&self) -> bool {
        self.writing.header.prefs.store.is_some()
    }
    // A chat switch increments Studio::session but keeps this device's
    // private store. Sign-out replaces the workspace and invalidates it.
    fn project_scope(&self, scope: &str) -> bool {
        self.ready && self.instance == scope
    }
    pub(in crate::workspace) fn workflow_locations(&self) -> &[Location] {
        &self.writing.header.prefs.recent
    }
    fn update_workflow_locations(&self, cx: &mut Context<Studio>) {
        if let Some(view) = self.workflow_view() {
            view.update(cx, |v, cx| v.set_folders(self.workflow_locations(), cx));
        }
    }
}
impl Studio {
    pub(super) fn setup_project_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().writing.header.prefs.loading {
            return;
        }
        let scope = self.ws().instance.clone();
        let ws = self.ws_mut();
        let prefs = &mut ws.writing.header.prefs;
        prefs.loading = true;
        if let Ok(prior) =
            serde_json::from_value(ws.store.meta.preferences["recentLocations"].clone())
        {
            merge(&mut prefs.recent, prior);
        }
        let hidden = DeviceStore::device().read(HIDDEN);
        cx.spawn_in(w, async move |weak, app| {
            if let Ok(Some(Value::Bool(hidden))) = hidden.await {
                let _ = weak.update_in(app, |s, w, cx| {
                    if !s.ws().project_scope(&scope) {
                        return;
                    }
                    let header = &mut s.ws_mut().writing.header;
                    if !header.prefs.hidden_changed && header.prefs.hidden != hidden {
                        header.prefs.hidden = hidden;
                        s.filter_folders(w, cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        #[cfg(not(target_family = "wasm"))]
        self.read_projects(DeviceStore::local(), w, cx);
        #[cfg(target_family = "wasm")]
        if let Some(bridge) = &self.ws().link.bridge {
            let scope = self.ws().instance.clone();
            let rx = bridge.sessions();
            cx.spawn_in(w, async move |weak, app| {
                while let Ok(verified) = rx.recv().await {
                    let active = weak.update_in(app, |s, w, cx| {
                        if !s.ws().project_scope(&scope) {
                            return false;
                        }
                        let prefs = &mut s.ws_mut().writing.header.prefs;
                        prefs.store = None;
                        prefs.epoch += 1;
                        if let Some(relay) =
                            verified.filter(|r| r.environment() == s.ws().environment)
                        {
                            s.read_projects(DeviceStore::workspace(&relay), w, cx);
                        }
                        true
                    });
                    if !matches!(active, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
    }
    pub(in crate::workspace) fn await_initial_project(&mut self) {
        let session = self.session;
        let ws = self.ws_mut();
        let prefs = &mut ws.writing.header.prefs;
        if prefs.store.is_none() {
            prefs.opening = Some((session, ws.active.clone(), ws.fresh.clone()));
        }
    }
    // Local I/O never delays first paint. Only the untouched, originally
    // opened scratch may adopt a verified device-local location on arrival.
    fn restore_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((session, id, original)) = self.ws_mut().writing.header.prefs.opening.take()
        else {
            return;
        };
        let ws = self.ws();
        if self.session != session
            || ws.active != id
            || ws.fresh != original
            || ws.page != Page::Chats
            || ws.panel.is_some()
            || ws.writing.header.opened(cx)
            || !ws.location_enabled()
            || ws
                .writing
                .picker
                .as_ref()
                .is_some_and(|v| v.read(cx).is_open())
            || ws.drafts.get(&ws.key()).is_some()
            || self.compose.read(cx).text().len() != 0
            || ws.attachments.get(&ws.key()).is_some_and(|a| !a.is_empty())
            || ws.uploads.get(&ws.key()).is_some_and(|n| *n != 0)
        {
            return;
        }
        let Ok(mut next) = ws.chat_scratch(None, true) else {
            return;
        };
        if next.location.is_none() || next.location == original.location {
            return;
        }
        next.created_at = original.created_at;
        self.ws_mut().fresh = next;
        self.ws_mut().activate_balance();
        self.leave_unlisted_model(w, cx);
        self.update_hint(w, cx);
        self.check_limits(w, cx);
        let id = self.ws().connection().to_owned();
        if self.ws().authenticated(&id) {
            self.account_info(id, w, cx);
        }
    }
    fn read_projects(&mut self, store: DeviceStore, w: &mut Window, cx: &mut Context<Self>) {
        let scope = self.ws().instance.clone();
        let epoch = self.ws().writing.header.prefs.epoch;
        let read = store.read(RECENT);
        cx.spawn_in(w, async move |weak, app| {
            let result = read.await;
            let _ = weak.update_in(app, |s, w, cx| {
                if !s.ws().project_scope(&scope) || s.ws().writing.header.prefs.epoch != epoch {
                    return;
                }
                let prefs = &mut s.ws_mut().writing.header.prefs;
                match result {
                    Ok(value) => {
                        if let Some(value) = value
                            && let Ok(locations) = serde_json::from_value(value)
                        {
                            // Prefer the current device over imported legacy
                            // recents, preserving user edits made while loading.
                            if prefs.dirty {
                                merge(&mut prefs.recent, locations);
                            } else {
                                let old = std::mem::replace(&mut prefs.recent, locations);
                                merge(&mut prefs.recent, old);
                            }
                        }
                        prefs.store = Some(store);
                        if prefs.dirty {
                            prefs.opening = None;
                            s.write_projects(cx)
                        } else {
                            s.ws().update_workflow_locations(cx);
                            s.restore_project(w, cx);
                        }
                        cx.notify();
                    }
                    Err(e) => s.warn(e, cx),
                }
            });
        })
        .detach();
    }
    fn write_projects(&mut self, cx: &mut Context<Self>) {
        self.ws().update_workflow_locations(cx);
        let scope = self.ws().instance.clone();
        let prefs = &mut self.ws_mut().writing.header.prefs;
        let Some(store) = prefs.store.as_ref() else {
            prefs.dirty = true;
            return;
        };
        let epoch = prefs.epoch;
        prefs.dirty = false;
        let done = store.write(RECENT, json!(prefs.recent));
        cx.spawn(async move |weak, app| {
            if let Err(e) = done.await {
                let _ = weak.update(app, |s, cx| {
                    if s.ws().project_scope(&scope) && s.ws().writing.header.prefs.epoch == epoch {
                        s.warn(e, cx)
                    }
                });
            }
        })
        .detach();
    }
    pub(in crate::workspace) fn regroup_project_preferences(
        &mut self,
        change: &domain::accounts::ComputerChange,
        cx: &mut Context<Self>,
    ) {
        let mut edited = false;
        for loc in &mut self.ws_mut().writing.header.prefs.recent {
            edited |= change.location(loc);
        }
        if edited {
            self.write_projects(cx);
        }
    }
    pub(super) fn remember_project(&mut self, project: &Location, cx: &mut Context<Self>) {
        location::remember(&mut self.ws_mut().writing.header.prefs.recent, project);
        self.write_projects(cx);
    }
    pub(super) fn toggle_hidden_folders(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let prefs = &mut self.ws_mut().writing.header.prefs;
        prefs.hidden = !prefs.hidden;
        prefs.hidden_changed = true;
        let done = DeviceStore::device().write(HIDDEN, json!(prefs.hidden));
        cx.spawn(async move |_, _| {
            let _ = done.await;
        })
        .detach();
        self.filter_folders(w, cx);
        cx.notify();
    }
}
