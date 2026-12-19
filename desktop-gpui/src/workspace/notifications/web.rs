use super::*;
use studio_alerts::{
    Batch,
    browser::{Action, Browser, Event, Listener, REFRESH_MS, Settings},
};

#[derive(Default)]
pub(super) struct System {
    pub(super) browser: Browser,
    pub(super) settings: Option<Settings>,
    pub(super) changing: Option<Action>,
    listener: Option<Listener>,
    blurred: bool,
    refresh: u64,
}
impl System {
    pub(super) fn muted(&self) -> bool {
        true
    }
}
impl Workspace {
    pub(in crate::workspace) fn verified_relay(&self) -> Option<studio_relay::Relay> {
        if !self.ready || !self.link.connected() {
            return None;
        }
        self.link
            .bridge
            .as_ref()?
            .sessions()
            .try_recv()
            .ok()
            .flatten()
            .filter(|r| r.is_connected())
    }
    pub(in crate::workspace) fn clear_alerts(&mut self) {
        self.alerts.platform.listener = None;
        self.alerts.platform.browser.badge(0);
        self.alerts.platform.browser.clear_hash();
        self.alerts.router.clear();
    }
}

impl Studio {
    pub(super) fn start_delivery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let enabled = self.ws().inspect.is_none();
        let alerts = &mut self.ws_mut().alerts;
        alerts.platform.browser = Browser::new(enabled);
        let (tx, rx) = async_channel::unbounded();
        let stamp = alerts.stamp.clone();
        match alerts.platform.browser.listen(move |e| {
            let _ = tx.try_send(e);
        }) {
            Ok(listener) => alerts.platform.listener = Some(listener),
            Err(e) => {
                alerts.error = Some(e);
                return;
            }
        }
        cx.spawn_in(w, async move |weak, app| {
            while let Ok(ev) = rx.recv().await {
                let open = weak.update_in(app, |s, w, cx| {
                    if s.ws().alerts.stamp != stamp || !s.ws().ready {
                        return false;
                    }
                    match ev {
                        Event::Foreground(shown) => {
                            s.ws_mut().alerts.platform.blurred = !shown;
                            // Blur, visibilitychange and pagehide can precede a
                            // suspended timer without blurring the composer.
                            if !shown {
                                s.flush_on_leave(w, cx);
                            }
                            s.read_alerts(true, w, cx);
                            if shown && s.ws().page == Page::Settings {
                                s.refresh_alert_settings(true, w, cx);
                            }
                        }
                        Event::Open(target) => s.open_alert(target, w, cx),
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
    pub(in crate::workspace) fn alert_foreground(&self, _w: &Window) -> bool {
        let p = &self.ws().alerts.platform;
        !p.blurred && p.browser.foreground()
    }
    pub(super) fn deliver_alerts(
        &mut self,
        batch: Batch,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.ws().alerts.platform.browser.badge(batch.pending);
    }
    pub(in crate::workspace) fn refresh_alert_settings(
        &mut self,
        force: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &self.ws().alerts.platform;
        if !p.browser.supported() || p.browser.busy() || (!force && millis() < p.refresh) {
            return;
        }
        self.change_alert(Action::Refresh, w, cx)
    }
    pub(super) fn change_alert(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(relay) = self.ws().verified_relay() else {
            return;
        };
        let alerts = &mut self.ws_mut().alerts;
        if alerts.platform.browser.busy() {
            return;
        }
        // Call push in the click handler before the first await. In particular
        // WebKit ties the permission prompt to this exact user gesture.
        let result = alerts.platform.browser.push(&relay, action);
        alerts.platform.changing = Some(action);
        alerts.platform.refresh = millis().saturating_add(REFRESH_MS);
        alerts.error = None;
        let stamp = alerts.stamp.clone();
        cx.spawn_in(w, async move |weak, app| {
            let result = result.await;
            let _ = weak.update_in(app, |s, _, cx| {
                let a = &mut s.ws_mut().alerts;
                if a.stamp != stamp || !relay.is_connected() {
                    return;
                }
                a.platform.changing = None;
                match result {
                    Ok(settings) => {
                        a.platform.settings = Some(settings);
                        match action {
                            Action::Test => a.feedback = Some("Test notification queued."),
                            Action::Enable | Action::Disable => a.feedback = None,
                            _ => {}
                        }
                    }
                    Err(e) => a.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
