use super::*;

fn readings_key() -> String {
    quota::usage_cache_key(if cfg!(target_family = "wasm") {
        "workspace"
    } else {
        "desktop"
    })
}

impl Studio {
    pub(in crate::workspace) fn start_usage(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let stamp = new_id();
        self.ws_mut().usage.stamp = stamp.clone();
        #[cfg(not(target_family = "wasm"))]
        {
            self.restore_usage(device_prefs::Store::local(), cx);
            self.request(
                "live_account_updates",
                json!({}),
                w,
                cx,
                |s, result, w, cx| {
                    if let Ok(Value::Array(items)) = result {
                        let host = s.ws().environment.clone();
                        for update in items {
                            s.live_usage(&host, update, w, cx);
                        }
                    }
                },
            );
        }
        #[cfg(target_family = "wasm")]
        if let Some(bridge) = &self.ws().link.bridge {
            let rx = bridge.sessions();
            let current = stamp.clone();
            cx.spawn(async move |weak, app| {
                while let Ok(session) = rx.recv().await {
                    let open = weak.update(app, |s, cx| {
                        if current != s.ws().usage.stamp || !s.ws().ready {
                            return false;
                        }
                        s.ws_mut().usage.cache = None;
                        if let Some(session) =
                            session.filter(|r| r.environment() == s.ws().environment)
                        {
                            s.restore_usage(device_prefs::Store::workspace(&session), cx);
                        }
                        true
                    });
                    if !matches!(open, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.spawn_in(w, async move |weak, app| {
            loop {
                app.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                let keep = weak.update_in(app, |s, w, cx| {
                    if stamp != s.ws().usage.stamp || !s.ws().ready {
                        return false;
                    }
                    #[cfg(not(target_family = "wasm"))]
                    if s.ws().sync.closed {
                        return false;
                    }
                    if s.visible_workspace(w) {
                        s.refresh_readings(false, w, cx);
                    }
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
    pub(in crate::workspace) fn visible_workspace(&self, w: &Window) -> bool {
        #[cfg(not(target_family = "wasm"))]
        if self
            .ws()
            .native
            .as_ref()
            .is_none_or(|native| native.window.hidden)
        {
            return false;
        }
        w.is_visible()
    }
    fn restore_usage(&self, store: device_prefs::Store, cx: &mut Context<Self>) {
        let read = store.read(&readings_key());
        let shown = store.read(quota::SHOWN_LIMITS_KEY);
        let stamp = self.ws().usage.stamp.clone();
        let known = self.ws().known().into_keys().collect();
        cx.spawn(async move |weak, app| {
            let stored = read.await;
            let expected = shown.await;
            let Ok(stored) = stored else { return };
            let Ok(expected) = expected else { return };
            let (mut cached, mut previous) = app
                .background_executor()
                .spawn(async move {
                    let cached = stored
                        .and_then(|v| v.as_str().map(|s| UsageReadings::from_cache(s, &known)))
                        .unwrap_or_default();
                    let shown = expected
                        .and_then(|v| v.as_str().map(ShownLimits::from_cache))
                        .unwrap_or_default();
                    (cached, shown)
                })
                .await;
            let _ = weak.update(app, |s, cx| {
                if stamp != s.ws().usage.stamp {
                    return;
                }
                let ws = s.ws_mut();
                let known = ws.known();
                let owners = ws.usage.cache_owners(known.clone());
                let stale = cached.retain_connections(&owners);
                let stale_slots = previous.retain_connections(&owners);
                ws.usage.readings.restore_missing(cached);
                let dropped = ws.usage.readings.retain_connections(&known);
                #[cfg(not(target_family = "wasm"))]
                ws.local_workflow_usage();
                if !ws.usage.dirty {
                    ws.usage.shown = previous;
                }
                let dropped_slots = ws.usage.shown.retain_connections(&known);
                ws.usage.dirty |= stale || stale_slots || dropped || dropped_slots;
                ws.usage.cache = Some(store);
                ws.balance.changed();
                ws.report_changes(&[], cx);
                if ws.usage.dirty {
                    s.persist_usage(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(in crate::workspace) fn prune_usage(&mut self, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        for id in ws.usage.retired_logins() {
            ws.balance.retire_login(id);
            let _ = ws.workflow_action(studio_workflow::WorkflowAction::ForgetUsage(id.clone()));
        }
        let (readings, slots) = ws.usage.prune(ws.known(), millis());
        ws.balance.changed();
        if readings {
            ws.report_changes(&[], cx);
        }
        if readings || slots {
            self.persist_usage(cx);
        }
    }
    pub(super) fn persist_usage(&mut self, cx: &mut Context<Self>) {
        let usage = &mut self.ws_mut().usage;
        usage.dirty = true;
        if usage.saving || usage.cache.is_none() {
            return;
        }
        usage.saving = true;
        let stamp = usage.stamp.clone();
        cx.spawn(async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let pending = weak.update(app, |s, _| {
                let ws = s.ws_mut();
                if stamp != ws.usage.stamp {
                    return None;
                }
                ws.usage.saving = false;
                let store = ws.usage.cache.clone()?;
                ws.usage.saving = true;
                ws.usage.dirty = false;
                Some((
                    store,
                    ws.usage.readings.clone(),
                    ws.usage.shown.clone(),
                    ws.known().into_keys().collect(),
                ))
            });
            let Ok(Some((store, readings, shown, known))) = pending else {
                return;
            };
            let (cache, slots) = app
                .background_executor()
                .spawn(async move { (readings.cache(&known), shown.cache()) })
                .await;
            let key = readings_key();
            let commit = if let Some(data) = cache {
                store.write(&key, Value::String(data)).await
            } else {
                store.remove(&key).await
            };
            if commit.is_ok() {
                let _ = store
                    .write(quota::SHOWN_LIMITS_KEY, Value::String(slots))
                    .await;
            }
            let _ = weak.update(app, |s, cx| {
                if stamp == s.ws().usage.stamp {
                    s.ws_mut().usage.saving = false;
                    if s.ws().inspect.is_some() {
                        cx.notify();
                    }
                    if s.ws().usage.dirty {
                        s.persist_usage(cx);
                    }
                }
            });
        })
        .detach();
    }
}
