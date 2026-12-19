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
        let session = self.session;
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
                    if session != s.session {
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
        self.read_projects(DeviceStore::local(), cx);
        #[cfg(target_family = "wasm")]
        if let Some(bridge) = &self.ws().link.bridge {
            let rx = bridge.sessions();
            cx.spawn(async move |weak, app| {
                while let Ok(verified) = rx.recv().await {
                    let active = weak.update(app, |s, cx| {
                        if s.session != session || !s.ws().ready {
                            return false;
                        }
                        let prefs = &mut s.ws_mut().writing.header.prefs;
                        prefs.store = None;
                        prefs.epoch += 1;
                        if let Some(relay) =
                            verified.filter(|r| r.environment() == s.ws().environment)
                        {
                            s.read_projects(DeviceStore::workspace(&relay), cx);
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
    fn read_projects(&mut self, store: DeviceStore, cx: &mut Context<Self>) {
        let session = self.session;
        let epoch = self.ws().writing.header.prefs.epoch;
        let read = store.read(RECENT);
        cx.spawn(async move |weak, app| {
            let result = read.await;
            let _ = weak.update(app, |s, cx| {
                if s.session != session || s.ws().writing.header.prefs.epoch != epoch {
                    return;
                }
                let prefs = &mut s.ws_mut().writing.header.prefs;
                match result {
                    Ok(value) => {
                        if let Some(value) = value
                            && let Ok(locations) = serde_json::from_value(value)
                        {
                            merge(&mut prefs.recent, locations)
                        }
                        prefs.store = Some(store);
                        if prefs.dirty {
                            s.write_projects(cx)
                        } else {
                            s.ws().update_workflow_locations(cx);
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
        let session = self.session;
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
                    if session == s.session && s.ws().writing.header.prefs.epoch == epoch {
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
