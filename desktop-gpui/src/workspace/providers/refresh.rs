use super::*;
use domain::providers::{Additions, offers};

/// Inventory can be requested again while a slow distribution starts. Coalesce
/// refreshes, but never wait for WSL before accepting local account checks.
pub(super) struct Cycle {
    key: String,
    host: Environment,
    scans: Vec<Scan>,
    discovery: bool,
    saving: bool,
    repeat: bool,
}
struct Scan {
    place: Environment,
    // None until the inspection completes, then one entry per pending login.
    waiting: Option<HashSet<Provider>>,
    identities: HashMap<Provider, Value>,
}
impl Scan {
    fn new(place: &Environment) -> Self {
        Self {
            place: place.clone(),
            waiting: None,
            identities: HashMap::new(),
        }
    }
}
impl Workspace {
    fn same_inventory(&self, place: &Environment) -> bool {
        self.ready
            && !self.sync.closing
            && self.local_inventory(place)
            && self.store.meta.fleet.environment(&place.id) == Some(place)
    }
    fn inventory_checking(&self, env: &str) -> bool {
        self.clis.checking.iter().any(|id| {
            self.store
                .meta
                .fleet
                .connection(id)
                .is_some_and(|c| c.environment_id == env)
        })
    }
    pub(super) fn can_install(&self, env: &Environment, p: Provider) -> bool {
        self.same_inventory(env)
            && p != Provider::Gemini
            && managed_by(&self.store.meta.fleet, &self.environment, &env.id).is_some()
            && self.catalog(env).is_some_and(|c| {
                !c.checking && c.error.is_none() && c.entry(p).is_some_and(|cli| cli.path.is_none())
            })
            && !self
                .clis
                .installs
                .get(&(env.id.clone(), p))
                .is_some_and(|r| r.place == *env && r.error.is_none())
    }
}

impl Studio {
    pub(in crate::workspace) fn checking_account(&mut self, id: &str) {
        self.ws_mut().clis.checking.insert(id.into());
    }

    pub(in crate::workspace) fn checked_account(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ws_mut().clis.checking.remove(id);
        self.apply_inventory(w, cx);
    }

    pub(in crate::workspace) fn inspect_providers(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(current) = &mut self.ws_mut().clis.refresh {
            current.repeat = true;
            return;
        }
        let ws = self.ws_mut();
        let Some(place) = ws.store.meta.fleet.environment(&ws.environment).cloned() else {
            return;
        };
        if !ws.same_inventory(&place) || native::installed_verification().is_some() {
            return;
        }
        let discover = place.platform == "windows"
            && (std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_none()
                || std::env::var_os("STUDIO_GPUI_TEST_INVENTORY").is_some_and(|v| v == "1"));
        let key = new_id();
        let fleet = &ws.store.meta.fleet;
        ws.clis
            .catalogs
            .retain(|id, c| fleet.environment(id) == Some(&c.place));
        ws.clis
            .installs
            .retain(|(id, _), v| fleet.environment(id) == Some(&v.place));
        ws.clis.refresh = Some(Cycle {
            key: key.clone(),
            host: place.clone(),
            discovery: discover,
            scans: vec![Scan::new(&place)],
            saving: false,
            repeat: false,
        });
        self.inspect_place(place.clone(), w, cx);
        if discover {
            self.request("discover_wsl", json!({}), w, cx, move |s, result, w, cx| {
                if !s.ws().clis.refresh.as_ref().is_some_and(|c| c.key == key) {
                    return;
                }
                if !s.ws().same_inventory(&place) {
                    s.finish_discovery(&place, false, w, cx);
                    return;
                }
                let found = result.and_then(decode::<Discovery>).and_then(|d| {
                    let places = d.register(&s.ws().store.meta.fleet, &place.id)?;
                    Ok((d, places))
                });
                match found {
                    Ok((discovery, places)) => {
                        let ws = s.ws_mut();
                        ws.clis.warning = discovery.warning.clone().filter(|s| !s.is_empty());
                        ws.clis.discovery = Some(discovery);
                        if let Some(places) = places {
                            ws.store.meta_mut().fleet.environments = places;
                            s.after_save(
                                w,
                                cx,
                                Box::new(move |s, result, w, cx| {
                                    if !s.ws().clis.refresh.as_ref().is_some_and(|c| c.key == key) {
                                        return;
                                    }
                                    let committed = result.is_ok();
                                    if let Err(e) = result {
                                        s.warn(e, cx);
                                    }
                                    s.finish_discovery(&place, committed, w, cx);
                                }),
                            );
                            return;
                        }
                    }
                    Err(e) => s.ws_mut().clis.warning = Some(e),
                }
                s.finish_discovery(&place, true, w, cx);
            });
        }
    }

    fn finish_discovery(
        &mut self,
        host: &Environment,
        committed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        let mut places = Vec::new();
        if committed && ws.same_inventory(host) {
            let fleet = &ws.store.meta.fleet;
            places.extend(
                fleet
                    .environments
                    .iter()
                    .filter(|env| managed_by(fleet, &host.id, &env.id).is_some())
                    .cloned(),
            );
        }
        let Some(cycle) = ws.clis.refresh.as_mut() else {
            return;
        };
        if cycle.host != *host {
            return;
        }
        cycle.discovery = false;
        cycle.scans.extend(places.iter().map(Scan::new));
        for env in places {
            self.inspect_place(env, w, cx);
        }
        self.apply_inventory(w, cx);
    }

    fn inspect_place(&mut self, place: Environment, w: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.ws().clis.refresh.as_ref().map(|c| c.key.clone()) else {
            return;
        };
        let catalog = self
            .ws_mut()
            .clis
            .catalogs
            .entry(place.id.clone())
            .or_insert_with(|| Catalog {
                place: place.clone(),
                checking: true,
                error: None,
                entries: Vec::new(),
            });
        if catalog.place != place {
            catalog.entries.clear();
            catalog.place.clone_from(&place);
        }
        catalog.checking = true;
        self.request(
            "inspect_environment_clis",
            json!({"environmentId":place.id}),
            w,
            cx,
            move |s, result, w, cx| {
                let ws = s.ws_mut();
                let valid = ws.same_inventory(&place);
                let is_distribution = place.id != ws.environment;
                let Some(scan) = ws
                    .clis
                    .refresh
                    .as_mut()
                    .filter(|c| c.key == key)
                    .and_then(|c| c.scans.iter_mut().find(|x| x.place == place))
                else {
                    return;
                };
                let mut missing = HashSet::new();
                if valid && let Some(catalog) = ws.clis.catalogs.get_mut(&place.id) {
                    catalog.checking = false;
                    match result.and_then(decode::<Vec<Cli>>) {
                        Ok(list) => {
                            for item in &list {
                                if item.path.is_some()
                                    && !(is_distribution && item.id == Provider::Gemini)
                                    && !offers(&ws.store.meta.fleet, &place.id, item.id)
                                {
                                    missing.insert(item.id);
                                }
                            }
                            ws.clis.installs.retain(|(id, provider), record| {
                                id != &place.id
                                    || record.error.is_none()
                                    || !list.iter().any(|v| v.id == *provider && v.path.is_some())
                            });
                            catalog.error = None;
                            catalog.entries = list;
                        }
                        Err(e) => catalog.error = Some(e),
                    }
                }
                scan.waiting = Some(missing.clone());
                for provider in missing {
                    let target = place.clone();
                    let key = key.clone();
                    s.request(
                        "detect_environment_login",
                        json!({"environmentId":place.id,"provider":provider}),
                        w,
                        cx,
                        move |s, result, w, cx| {
                            if let Some(scan) = s
                                .ws_mut()
                                .clis
                                .refresh
                                .as_mut()
                                .filter(|c| c.key == key)
                                .and_then(|c| c.scans.iter_mut().find(|x| x.place == target))
                                && let Some(pending) = scan.waiting.as_mut()
                                && pending.remove(&provider)
                                && let Ok(state) = result
                                && state["id"] == provider.id()
                                && state["installed"] == true
                            {
                                scan.identities.insert(provider, state);
                            }
                            s.apply_inventory(w, cx);
                        },
                    );
                }
                s.apply_inventory(w, cx);
            },
        );
    }

    fn apply_inventory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        loop {
            let ws = self.ws_mut();
            let Some(cycle) = &ws.clis.refresh else {
                return;
            };
            if cycle.saving || ws.inventory_checking(&cycle.host.id) {
                return;
            }
            if cycle.scans.is_empty() {
                if cycle.discovery {
                    return;
                }
                let repeat = cycle.repeat;
                ws.clis.refresh = None;
                ws.clis.completed = ws.clis.completed.wrapping_add(1);
                cx.notify();
                if repeat && ws.ready && !ws.sync.closing {
                    self.inspect_providers(w, cx);
                }
                return;
            }
            // The host always precedes the distributions that share its
            // accounts. Among WSL environments a slow one never holds up another.
            let first = &cycle.scans[0];
            let runnable = |scan: &Scan| {
                scan.waiting.as_ref().is_some_and(HashSet::is_empty)
                    && !ws.inventory_checking(&scan.place.id)
            };
            let index = if first.place.id == ws.environment {
                if !runnable(first) {
                    return;
                }
                0
            } else if let Some(index) = cycle.scans.iter().position(runnable) {
                index
            } else {
                return;
            };
            let scan = ws.clis.refresh.as_mut().unwrap().scans.remove(index);
            let place = &scan.place;
            if !ws.same_inventory(place) {
                continue;
            }
            let Some(catalog) = ws.catalog(place).filter(|c| c.error.is_none()) else {
                continue;
            };
            let installed = catalog
                .entries
                .iter()
                .filter(|c| c.path.is_some())
                .map(|c| c.id)
                .collect::<Vec<_>>();
            let Some(add) = Additions::plan(
                &ws.store.meta,
                &ws.environment,
                &place.id,
                &installed,
                &scan.identities,
                &ws.statuses,
            ) else {
                continue;
            };
            ws.clis.refresh.as_mut().unwrap().saving = true;
            add.apply(ws.store.meta_mut());
            ws.assign_colors();
            self.after_save(
                w,
                cx,
                Box::new(move |s, result, w, cx| {
                    if let Err(e) = result {
                        add.rollback(s.ws_mut().store.meta_mut());
                        s.ws_mut().assign_colors();
                        s.ws_mut().clis.refresh = None;
                        s.warn(e, cx);
                        return;
                    }
                    for connection in add.connections() {
                        let ws = s.ws();
                        let id = &connection.id;
                        if ws.store.meta.fleet.connection(id) != Some(connection)
                            || !ws.same_inventory(&scan.place)
                        {
                            continue;
                        }
                        if connection.environment_id == ws.environment
                            && ws.connection().is_empty()
                            && ws.selected().is_none()
                            && ws.provider(id) == Some(ws.settings().provider)
                            && ws
                                .location()
                                .is_none_or(|l| l.target() == connection.environment_id)
                        {
                            s.choose_account(id, w, cx);
                        }
                        s.check_account(id.clone(), w, cx);
                    }
                    if let Some(cycle) = s.ws_mut().clis.refresh.as_mut() {
                        cycle.saving = false;
                    }
                    s.apply_inventory(w, cx);
                }),
            );
            return;
        }
    }

    pub(super) fn install_provider(
        &mut self,
        place: Environment,
        provider: Provider,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.can_install(&place, provider) {
            return;
        }
        let key = (place.id.clone(), provider);
        ws.clis.installs.insert(
            key.clone(),
            Install {
                place: place.clone(),
                error: None,
            },
        );
        self.request(
            "install_cli",
            json!({"environmentId":place.id,"provider":provider}),
            w,
            cx,
            move |s, result, w, cx| {
                let ws = s.ws_mut();
                if !ws.clis.installs.get(&key).is_some_and(|v| v.place == place) {
                    return;
                }
                ws.clis.installs.remove(&key);
                if !ws.same_inventory(&place) {
                    return;
                }
                if let Err(e) = result {
                    ws.clis.installs.insert(
                        key,
                        Install {
                            place,
                            error: Some(e),
                        },
                    );
                } else {
                    s.refresh_accounts(w, cx);
                }
                cx.notify();
            },
        );
    }
}
