//! Keep the window and its unsaved edits alive through a native transport
//! failure. A manual retry replaces only the child and the event subscriber.
use super::*;
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};
use studio_platform::PageHealth;

mod health;
pub(super) use health::Probe;

pub(super) const CLOSED: &str = "The Agent Studio host closed.";
const STALLED: &str = "Agent Studio stopped answering this window.";
const SAVING: &str = "Changes are not being saved.";

#[derive(Default)]
pub(super) struct Recovery {
    pub(super) startup: Option<async_channel::Sender<Signal>>,
    lost: bool,
    connecting: bool,
    error: Option<String>,
    watch: health::Watch,
    frame: Option<Arc<AtomicBool>>,
    inputs: Cell<u64>,
}

impl Recovery {
    pub(super) fn disconnected(&self) -> bool {
        self.lost
    }
    pub(super) fn saving(&mut self) {
        self.watch.save = Some(Instant::now());
    }
    pub(super) fn drafting(&mut self) {
        self.watch.drafts = Some(Instant::now());
    }
    pub(super) fn save_done(&mut self) {
        self.watch.save = None;
        self.watch.current();
    }
    pub(super) fn draft_done(&mut self) {
        self.watch.drafts = None;
        self.watch.current();
    }
    pub(super) fn answered(&mut self) {
        self.watch.answered();
    }
    pub(super) fn input(&self) {
        self.inputs.set(self.inputs.get().saturating_add(1));
    }
    fn page(&mut self, visible: bool, w: &mut Window) -> PageHealth {
        let painted = self
            .frame
            .take()
            .filter(|_| visible)
            .map(|frame| frame.load(Ordering::Acquire));
        if visible {
            let frame = Arc::new(AtomicBool::new(false));
            self.frame = Some(frame.clone());
            w.on_next_frame(move |_, _| frame.store(true, Ordering::Release));
            // on_next_frame schedules its own wake from this timer.
        }
        PageHealth {
            painted,
            busy_ms: None,
            inputs: self.inputs.take(),
            focused: w.is_window_active(),
        }
    }
}

impl Studio {
    pub(super) fn retry_start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.ready || ws.error.is_none() {
            return;
        }
        if let Some(sender) = ws.recovery.startup.clone() {
            ws.error = native::Native::start(sender).err();
            cx.notify();
        }
    }

    pub(super) fn host_lost(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.recovery.lost = true;
        ws.recovery.connecting = false;
        ws.recovery.error = None;
        ws.recovery.answered();
        ws.close_failed();
        ws.updates.retire();
        ws.usage.host_lost();
        // Resolve every pre-disconnect continuation at most once. A save that
        // subsequently confirms can still advance the durable revision.
        let wait = std::mem::take(&mut ws.sync.wait);
        for (_, callback) in wait {
            callback(self, Err(CLOSED.to_owned()), w, cx);
        }
        self.capture_draft(cx);
        cx.notify();
    }

    /// A stalled draft must not freeze a close attempt indefinitely. Give
    /// the user back the editor. Never discard the draft or force a shutdown.
    pub(super) fn guard_draft_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(revision) = ws
            .sync
            .drafting
            .filter(|_| ws.sync.closing && !ws.sync.closed)
        else {
            return;
        };
        cx.spawn_in(w, async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_secs(2))
                .await;
            let _ = weak.update_in(app, |s, _, cx| {
                let ws = s.ws_mut();
                if ws.sync.closing && !ws.sync.closed && ws.sync.drafting == Some(revision) {
                    ws.close_failed();
                    ws.warning = Some("Still saving the draft. Try closing again.".into());
                    s.capture_draft(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn may_close_disconnected(&mut self, cx: &mut Context<Self>) -> bool {
        let ws = self.ws_mut();
        if ws.recovery.connecting
            || ws.saving()
            || ws.store.unsaved()
            || ws.sync.drafted != ws.drafts.revision()
            || ws
                .workflow_view()
                .is_some_and(|v| v.read(cx).busy() || v.read(cx).save_error().is_some())
        {
            ws.close_failed();
            ws.recovery.error = Some("Reconnect to save changes before closing.".into());
            cx.notify();
            return false;
        }
        true
    }

    fn reconnect_host(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.recovery.lost || ws.recovery.connecting || ws.saving() || ws.sync.closed {
            return;
        }
        let Some(native) = &ws.native else {
            return;
        };
        ws.recovery.error = native.reconnect(ws.environment.clone()).err();
        ws.recovery.connecting = ws.recovery.error.is_none();
        cx.notify();
    }

    pub(super) fn host_restored(
        &mut self,
        result: Result<(), String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.recovery.connecting {
            return;
        }
        ws.recovery.connecting = false;
        ws.recovery.error = result.err();
        if ws.recovery.error.is_some() {
            cx.notify();
            return;
        }
        ws.recovery.lost = false;
        // Do not rerun open_workspace on the controller. That would replace
        // in-memory edits and duplicate subscriptions and provider actions.
        self.capture_draft(cx);
        self.retry_save(w, cx);
        self.window_heartbeat(w);
        self.read_app_updates(w, cx);
        self.after_save(
            w,
            cx,
            Box::new(|s, result, w, cx| {
                if result.is_ok() {
                    s.refresh_accounts(w, cx);
                }
            }),
        );
        cx.notify();
    }

    pub(super) fn health_tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.sync.closed {
            return;
        }
        let Some(host) = &ws.native else {
            return;
        };
        let visible = !host.window.hidden && w.is_visible();
        let health = ws.recovery.page(visible, w);
        let selected = (ws.page == Page::Chats)
            .then(|| ws.selected().map(|c| c.id.as_str()))
            .flatten();
        host.window.heartbeat(visible, selected, health);
        if ws.recovery.disconnected() {
            return;
        }
        let call = host.window.probe.sample();
        let watch = &mut ws.recovery.watch;
        let before = (watch.host_stalled, watch.save_stalled);
        if let Some(after) = watch.check(Instant::now(), visible, call)
            && let Err(error) = health::report(host, after)
        {
            ws.warning = Some(error);
        }
        if before != (watch.host_stalled, watch.save_stalled) {
            cx.notify();
        }
    }

    pub(super) fn recovery_report(&self) -> Value {
        let ws = self.ws();
        let r = &ws.recovery;
        json!({"lost":r.lost,"connecting":r.connecting,"error":r.error.is_some(),
               "stalled":r.watch.host_stalled,"late":r.watch.save_stalled,
               "pid":ws.native.as_ref().map(|h|h.client.process_id())})
    }

    pub(super) fn recovery_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let r = &ws.recovery;
        let text = if r.lost {
            if r.connecting {
                "Reconnecting…"
            } else {
                r.error.as_deref().unwrap_or(CLOSED)
            }
        } else if r.watch.host_stalled {
            STALLED
        } else if r.watch.save_stalled {
            SAVING
        } else {
            return None;
        };
        let p = palette();
        Some(
            row()
                .w_full()
                .gap(zoom_px(8.))
                .px(zoom_px(14.))
                .py(zoom_px(7.))
                .bg(rgb(p.layer))
                .child(icon("triangle-alert", 14., p.orange))
                .child(label(text.to_owned(), 12., p.txt).flex_1().min_w_0())
                .when(r.lost && !r.connecting && !ws.saving(), |d| {
                    d.child(self.pill(
                        "reconnect-host",
                        "Reconnect",
                        false,
                        cx,
                        Self::reconnect_host,
                    ))
                })
                .when(!r.lost && r.watch.host_stalled, |d| {
                    d.child(
                        self.pill("reload-stalled", "Reload window", false, cx, |s, _, _| {
                            if let Some(host) = &s.ws().native {
                                host.window.shell.reload();
                            }
                        }),
                    )
                }),
        )
    }
}
