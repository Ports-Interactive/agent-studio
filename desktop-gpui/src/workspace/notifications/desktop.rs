use super::*;
use studio_alerts::{Batch, Desktop, DesktopSettings, HostRequest};

#[derive(Default)]
pub(super) struct System {
    pub(super) desktop: Desktop,
    pub(super) settings: Option<DesktopSettings>,
    pub(super) busy: bool,
    refresh: u64,
}

impl System {
    pub(super) fn muted(&self) -> bool {
        !self.desktop.active()
    }
}

impl Studio {
    pub(super) fn start_delivery(&mut self, _w: &mut Window, _cx: &mut Context<Self>) {
        let enabled = self.ws().native.as_ref().is_some_and(|host| !host.server)
            && self.ws().inspect.is_none()
            && native::installed_verification().is_none()
            && std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_none();
        self.ws_mut().alerts.platform.desktop = Desktop::new(enabled);
    }
    pub(in crate::workspace) fn alert_foreground(&self, w: &Window) -> bool {
        self.ws().native.as_ref().is_some_and(|host| !host.server)
            && self.visible_workspace(w)
            && w.is_window_active()
    }
    pub(super) fn deliver_alerts(&mut self, batch: Batch, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if let Some(count) = ws.alerts.platform.desktop.badge(batch.pending)
            && let Some(host) = &ws.native
            && let Err(e) = host
                .window
                .shell
                .set_badge(count.try_into().unwrap_or(u32::MAX))
        {
            ws.alerts.error = Some(e);
        }
        for notice in batch.notices {
            let request = self.ws().alerts.platform.desktop.send(&notice);
            self.send_alert(request, w, cx);
        }
    }
    pub(in crate::workspace) fn notify_workflow(
        &mut self,
        id: &str,
        alert: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = self
            .ws()
            .alerts
            .platform
            .desktop
            .workflow(id, &alert, false);
        self.send_alert(request, w, cx);
    }
    fn send_alert(&mut self, request: Option<HostRequest>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = request else {
            return;
        };
        self.request(job.command, job.args, w, cx, |s, result, w, cx| {
            if let Err(e) = result {
                s.ws_mut().alerts.error = Some(e);
                cx.notify();
            } else if s.ws().page == Page::Settings {
                s.refresh_alert_settings(true, w, cx);
            }
        });
    }
    pub(in crate::workspace) fn refresh_alert_settings(
        &mut self,
        force: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &self.ws().alerts.platform;
        if p.busy || (!force && millis() < p.refresh) {
            return;
        }
        self.change_alert(p.desktop.settings(), false, w, cx)
    }
    pub(super) fn change_alert(
        &mut self,
        job: Option<HostRequest>,
        test: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(job) = job else {
            return;
        };
        let alerts = &mut self.ws_mut().alerts;
        if alerts.platform.busy {
            return;
        }
        alerts.platform.busy = true;
        alerts.platform.refresh = millis().saturating_add(60_000);
        alerts.error = None;
        self.request(job.command, job.args, w, cx, move |s, result, w, cx| {
            let alerts = &mut s.ws_mut().alerts;
            alerts.platform.busy = false;
            match result {
                Err(e) => alerts.error = Some(e),
                Ok(_) if test => {
                    alerts.feedback = Some("Test sent. Check your desktop notifications.");
                    s.refresh_alert_settings(true, w, cx);
                }
                Ok(data) => match serde_json::from_value(data) {
                    Ok(value) => alerts.platform.settings = Some(value),
                    Err(_) => alerts.error = Some("Notification settings unavailable.".into()),
                },
            }
            cx.notify();
        });
        cx.notify();
    }
}
