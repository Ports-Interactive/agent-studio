//! The controller outlives its GPUI editors. Refreshing a view must not stop
//! the host, reconnect an account, or register a second subscriber for a run.
use super::*;
use async_channel::Sender;
use std::{path::Path, sync::mpsc};
use studio_host::Client;
use studio_platform::{Event, Options, Shell};

pub(super) struct WindowLink {
    pub(super) shell: Shell,
    pub(super) hwnd: Option<isize>,
    updates: mpsc::Sender<(bool, Option<String>)>,
    pub(super) hidden: bool,
    pub(super) probe: recovery::Probe,
    shows: u64,
    reloads: u64,
    reloading: bool,
}

impl WindowLink {
    pub(super) fn start(
        path: &Path,
        client: &Client,
        events: &Sender<Signal>,
    ) -> Result<Self, String> {
        let options = if std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_some()
            || native::installed_verification().is_some()
        {
            Options::isolated()
        } else {
            Options::default()
        };
        let shell = Shell::start(path, options)?;
        client.monitor_window();
        let rx = shell.events();
        let tx = events.clone();
        native::worker("window-events", move || {
            for event in rx {
                if tx.try_send(Signal::Platform(event)).is_err() {
                    break;
                }
            }
        })?;
        let client = client.clone();
        let tx = events.clone();
        let (updates, changes) = mpsc::channel::<(bool, Option<String>)>();
        let probe = recovery::Probe::default();
        let worker_probe = probe.clone();
        native::worker("window-status", move || {
            let mut failing = false;
            while let Ok(next) = changes.recv() {
                let (visible, chat) = changes.try_iter().last().unwrap_or(next);
                client.report_memory(visible);
                worker_probe.begin();
                let reply = native::call(
                    &client,
                    "native_window",
                    json!({"visible":visible,"chat":chat}),
                );
                if worker_probe.answered() {
                    let _ = tx.try_send(Signal::Answered);
                }
                if let Err(error) = reply {
                    if !failing && client.connected() {
                        let _ = tx.try_send(Signal::Platform(Event::Failure(error)));
                    }
                    failing = true;
                } else {
                    failing = false;
                }
            }
        })?;
        Ok(Self {
            shell,
            hwnd: None,
            updates,
            hidden: false,
            probe,
            shows: 0,
            reloads: 0,
            reloading: false,
        })
    }
    pub(super) fn heartbeat(
        &self,
        visible: bool,
        id: Option<&str>,
        detail: studio_platform::PageHealth,
    ) {
        self.shell.heartbeat_with(visible, id, detail);
        let _ = self.updates.send((visible, id.map(str::to_owned)));
    }
    pub(super) fn report(&self) -> Value {
        json!({"attached":self.hwnd.is_some(),"restored":self.shows,"reloads":self.reloads,"activeChat":self.shell.open_chat().is_some(),"tray":self.shell.window_behavior().close_to_tray})
    }
    fn connect(&mut self, window: &Window) -> Result<(), String> {
        #[cfg(windows)]
        {
            use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle =
                HasWindowHandle::window_handle(window).map_err(|_| "Window handle unavailable.")?;
            let RawWindowHandle::Win32(window) = handle.as_raw() else {
                return Err("Unexpected desktop window.".into());
            };
            let hwnd = window.hwnd.get();
            self.shell.attach(hwnd)?;
            self.hwnd = Some(hwnd);
        }
        #[cfg(not(windows))]
        let _ = window;
        Ok(())
    }
}
impl Drop for WindowLink {
    fn drop(&mut self) {
        if let Some(hwnd) = self.hwnd.take() {
            self.shell.detach(hwnd);
        }
    }
}

impl Studio {
    /// A WebView owns a separate native focus target. GPUI's focused entity
    /// alone cannot take WM_CHAR back after a click in that child.
    #[cfg(windows)]
    pub(super) fn reclaim_keyboard(&self) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetActiveWindow, GetFocus, SetFocus,
        };
        let Some(window) = self.ws().native.as_ref().and_then(|host| host.window.hwnd) else {
            return;
        };
        let hwnd = window as windows_sys::Win32::Foundation::HWND;
        // SAFETY: called on the window's own GPUI thread, only on pointer
        // events delivered to this active window. Never activate another app.
        unsafe {
            if GetActiveWindow() == hwnd && GetFocus() != hwnd {
                SetFocus(hwnd);
            }
        }
    }
    pub(super) fn attach_window(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.read_app_updates(w, cx);
        if let Some(host) = &mut self.ws_mut().native
            && let Err(error) = host.window.connect(w)
        {
            self.warn(error, cx);
        }
        cx.observe_window_visibility(w, |s, _, w, cx| {
            s.capacity_visibility(w, cx);
            if !w.is_visible() {
                s.capture_draft(cx);
                s.flush(w, cx);
            }
            s.window_heartbeat(w);
        })
        .detach();
        cx.spawn_in(w, async move |weak, app| {
            loop {
                app.background_executor()
                    .timer(Duration::from_secs(5))
                    .await;
                if !matches!(
                    weak.update_in(app, |s, w, cx| {
                        s.health_tick(w, cx);
                        s.refresh_ready(w, cx);
                        !s.ws().sync.closed
                    }),
                    Ok(true)
                ) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn window_heartbeat(&self, w: &Window) {
        let ws = self.ws();
        if ws.sync.closed {
            return;
        }
        if let Some(host) = &ws.native {
            let link = &host.window;
            let visible = !link.hidden && w.is_visible();
            let id = (ws.page == Page::Chats)
                .then(|| ws.selected().map(|c| c.id.as_str()))
                .flatten();
            link.heartbeat(
                visible,
                id,
                studio_platform::PageHealth {
                    focused: w.is_window_active(),
                    ..Default::default()
                },
            );
        }
    }

    pub(super) fn window_event(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().sync.closed {
            return;
        }
        let Some(host) = self.ws_mut().native.as_mut() else {
            return;
        };
        match event {
            Event::Show => {
                host.window.hidden = false;
                host.window.shows += 1;
                w.activate_window();
                self.capacity_visibility(w, cx);
                self.read_app_updates(w, cx);
                self.read_alerts(true, w, cx);
                self.window_heartbeat(w);
            }
            Event::Hidden => {
                host.window.hidden = true;
                self.capacity_visibility(w, cx);
                self.read_alerts(true, w, cx);
                self.capture_draft(cx);
                self.flush(w, cx);
                self.window_heartbeat(w);
            }
            Event::Reload => self.reload_view(w, cx),
            Event::Quit => {
                if self.close_workspace(w, cx) {
                    w.remove_window();
                }
            }
            Event::Failure(message) => self.warn(message, cx),
        }
    }

    fn reload_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.sync.closing
            || ws.recovery.disconnected()
            || ws.native.as_ref().is_none_or(|host| host.window.reloading)
        {
            return;
        }
        ws.native.as_mut().expect("open").window.reloading = true;
        self.capture_draft(cx);
        self.retry_save(w, cx);
        let host = self.ws().native.as_ref().expect("open").client.clone();
        cx.spawn_in(w, async move |weak, app| {
            let recovery = app
                .background_executor()
                .spawn(async move {
                    native::call(&host, "native_reload", json!({"preserveFeeds":true}))?;
                    let session = native::call(&host, "app_session", json!({}))?;
                    let live = native::call(&host, "live_runs", json!({}))?;
                    Ok::<_, String>((session, live))
                })
                .await;
            let _ = weak.update_in(app, |s, w, cx| {
                let Some(host) = s.ws_mut().native.as_mut() else {
                    return;
                };
                host.window.reloading = false;
                if s.ws().sync.closing {
                    return;
                }
                let (session, live) = match recovery {
                    Ok(pair) => pair,
                    Err(e) => {
                        s.warn(e, cx);
                        return;
                    }
                };
                let ws = s.ws_mut();
                if let Err(e) = ws.store.desktop_session(&ws.environment, &session) {
                    s.warn(e, cx);
                    return;
                }
                for task in live.as_array().into_iter().flatten() {
                    let (Some(chat), Some(run)) =
                        (task["conversationId"].as_str(), task["runId"].as_str())
                    else {
                        continue;
                    };
                    if !s.ws().running.contains_key(run)
                        && s.ws()
                            .store
                            .get(chat)
                            .is_some_and(|c| c.active_run() == Some(run))
                    {
                        match s.ws_mut().store.follow(chat, run) {
                            Ok(()) => s.dispatch(run.to_owned(), None, w, cx),
                            Err(e) => s.warn(e, cx),
                        }
                    }
                }
                s.rebuild_editors(w, cx);
                s.ws_mut().native.as_mut().expect("open").window.reloads += 1;
                s.window_heartbeat(w);
                s.flush(w, cx);
                w.refresh();
                cx.notify();
            });
        })
        .detach();
    }
    fn rebuild_editors(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.capture_draft(cx);
        let text = self.compose.read(cx).value().to_string();
        let query = self.search.read(cx).value().to_string();
        self.stop_scroll();
        self.menu = None;
        self.ws_mut().media.preview = None;
        if self.ws().panel.is_some() {
            self.dismiss_panel(w, cx);
        }
        self.visit(Page::Chats, w, cx);
        (self.compose, self.search) = Self::editors(w, cx);
        self.set_composer(text, w, cx);
        self.search
            .update(cx, |input, cx| input.set_value(query, w, cx));
        if let Some(view) = self.ws().shelf_view() {
            view.update(cx, |v, cx| v.replace_search(self.search.clone(), w, cx));
        }
        self.refresh_rows(false);
        self.focus(w, cx);
    }
}
