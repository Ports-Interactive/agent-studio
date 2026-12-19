use super::*;
use serde::Deserialize;

mod replay;
mod status;
mod view;

use status::{Channel, Phase, Reading};

const BUSY: &str = "Restart after replies running on this computer finish.";
const INSTALLING: &str = "Installing the update…";
const NOT_READY: &str = "No update is ready to install.";

#[derive(Default)]
pub(super) struct Desktop {
    current: Option<Reading>,
    error: Option<String>,
    revision: u64,
    generation: u64,
    package: u64,
    busy: bool,
    reading: bool,
    expanded: bool,
    exit: Option<Exit>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Exit {
    // Each intent captures the ready package identity before the durable save.
    Pending { relaunch: bool, package: u64 },
    Installing,
}

#[derive(Clone, Copy)]
enum Action {
    Status,
    Check,
    Change(Channel),
    Install { relaunch: bool },
}

impl Action {
    fn wire(self) -> (&'static str, Value) {
        match self {
            Self::Status => ("app_update_status", json!({})),
            Self::Check => ("check_app_update", json!({})),
            Self::Change(channel) => ("set_app_update_channel", json!({"channel":channel})),
            Self::Install { relaunch } => ("install_app_update", json!({"relaunch":relaunch})),
        }
    }
}

impl Desktop {
    pub(super) fn version(&self) -> Option<&str> {
        self.current.as_ref().map(|r| r.current_version.as_str())
    }
    pub(super) fn cancel_exit(&mut self) {
        self.exit = None;
    }
    pub(super) fn retire(&mut self) {
        // Never install a package or accept a late callback from the host
        // generation that owned an old update intent.
        *self = Self {
            revision: self.revision.wrapping_add(1),
            generation: self.generation.wrapping_add(1),
            package: self.package.wrapping_add(1),
            ..Self::default()
        };
    }
    fn ready(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|s| s.phase == Phase::Ready)
    }
    fn pending(&self, relaunch: bool) -> Exit {
        Exit::Pending {
            relaunch,
            package: self.package,
        }
    }
    fn replace(&mut self, next: Reading) {
        if self
            .current
            .as_ref()
            .is_none_or(|old| old.channel != next.channel || old.version != next.version)
        {
            self.expanded = false;
            self.package = self.package.wrapping_add(1);
        } else if next.phase != Phase::Ready {
            self.package = self.package.wrapping_add(1);
        }
        self.current = Some(next);
        self.revision = self.revision.wrapping_add(1);
    }
    fn allow(&self, action: Action) -> bool {
        if self.busy {
            return false;
        }
        match action {
            Action::Status => !self.reading,
            Action::Check => self
                .current
                .as_ref()
                .is_some_and(|s| matches!(s.phase, Phase::Idle | Phase::Current | Phase::Failed)),
            Action::Change(channel) => self.current.as_ref().is_some_and(|s| {
                s.channel != channel && !matches!(s.phase, Phase::Unavailable | Phase::Installing)
            }),
            Action::Install { .. } => self.ready(),
        }
    }
}

impl Workspace {
    fn restart_blocked(&self, cx: &App) -> Option<&'static str> {
        let app = &self.updates.app;
        if self.sync.closed
            || app.exit == Some(Exit::Installing)
            || app
                .current
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Installing)
        {
            return Some(INSTALLING);
        }
        if !app.ready() || app.busy {
            return Some(NOT_READY);
        }
        if app.current.as_ref().is_none_or(|s| s.replies_running) || self.pc_waiting(&[], cx).busy()
        {
            return Some(BUSY);
        }
        if !self.uploads.is_empty() || self.attachments.values().any(|images| !images.is_empty()) {
            return Some("Finish or remove unsent attachments before restarting.");
        }
        if self.instructions.unsaved() {
            return Some("Save or reset your chat instructions before restarting.");
        }
        if self
            .signing
            .values()
            .any(|v| matches!(v["phase"].as_str(), Some("waiting" | "starting")))
        {
            return Some("Finish signing in before restarting.");
        }
        if self.accounts.saving
            || self.clis.updating()
            || self.portability.busy()
            || self.repos.changing(cx)
            || self.revisions.changing(cx)
        {
            return Some("Wait for the current operation to finish.");
        }
        None
    }

    pub(in crate::workspace) fn app_updates_report(&self, cx: &App) -> Value {
        let app = &self.updates.app;
        json!({"revision":app.revision,"busy":app.busy,"reading":app.reading,"error":app.error.is_some(),
            "phase":app.current.as_ref().map(|r|r.phase),
            "channel":app.current.as_ref().map(|r|r.channel),"expanded":app.expanded,
            "blocked":self.restart_blocked(cx).is_some(),"closing":self.sync.closing})
    }

    pub(in crate::workspace) fn will_install(&self) -> bool {
        self.sync.closing && self.updates.app.exit.is_some()
    }

    pub(in crate::workspace) fn update_progress(&self) -> &'static str {
        if self.updates.app.exit == Some(Exit::Installing) {
            INSTALLING
        } else {
            "Saving…"
        }
    }
}

impl Studio {
    pub(in crate::workspace) fn read_app_updates(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ws().sync.closing && native::installed_verification().is_none() {
            self.app_action(Action::Status, w, cx);
        }
    }

    pub(in crate::workspace) fn refresh_ready(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Recheck only while waiting for a host-side job that began before
        // the download finished. The host checks again at install admission.
        if self
            .ws()
            .updates
            .app
            .current
            .as_ref()
            .is_some_and(|s| s.phase == Phase::Ready && s.replies_running)
            && w.is_visible()
        {
            self.read_app_updates(w, cx);
        }
    }

    fn app_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.ready
            || native::installed_verification().is_some()
            || ws.native.as_ref().is_none_or(|host| host.server)
            || !ws.updates.app.allow(action)
        {
            return;
        }
        let app = &mut ws.updates.app;
        let revision = app.revision;
        let generation = app.generation;
        let reading = matches!(action, Action::Status);
        if reading {
            app.reading = true;
        } else {
            app.error = None;
            app.busy = true;
        }
        let (method, args) = action.wire();
        let done: Callback = Box::new(move |s, result, w, cx| {
            let app = &mut s.ws_mut().updates.app;
            if app.generation != generation {
                return;
            }
            if reading {
                app.reading = false;
            } else {
                app.busy = false;
            }
            if let Action::Install { relaunch } = action {
                s.end_install(relaunch, result, w, cx);
                return;
            }
            match result {
                Ok(value) if revision == app.revision => s.app_updates_event(value, cx),
                Err(error) if !reading || revision == app.revision => app.error = Some(error),
                _ => {}
            }
            cx.notify();
        });
        if replay::enabled(self.ws()) {
            replay::send(self, method, args, done, w, cx);
        } else {
            self.request(method, args, w, cx, done);
        }
    }

    pub(in crate::workspace) fn app_updates_event(&mut self, value: Value, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.ready
            || native::installed_verification().is_some()
            || ws.native.as_ref().is_none_or(|host| host.server)
        {
            return;
        }
        match Reading::decode(value) {
            Ok(item) => ws.updates.app.replace(item),
            Err(_) => ws.updates.app.error = Some("Invalid update status.".into()),
        }
        cx.notify();
    }

    fn restart_to_update(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().sync.closing || self.ws().restart_blocked(cx).is_some() {
            return;
        }
        self.capture_draft(cx);
        self.overlay_focus.focus(w, cx);
        let ws = self.ws_mut();
        ws.updates.app.error = None;
        ws.updates.app.exit = Some(ws.updates.app.pending(true));
        ws.sync.closing = true;
        self.retry_save(w, cx);
    }

    pub(in crate::workspace) fn update_on_quit(&mut self, cx: &App) {
        let intent = self
            .ws()
            .restart_blocked(cx)
            .is_none()
            .then(|| self.ws().updates.app.pending(false));
        self.ws_mut().updates.app.exit = intent;
    }

    /// Continue only after the same storage, drafts and workflow acknowledgments
    /// required by Quit. A failed durable write cancels the restart. A fresh
    /// local turn or active screen job can still block it in the host worker.
    pub(in crate::workspace) fn await_install(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws();
        let (relaunch, package) = match ws.updates.app.exit {
            None => return false,
            Some(Exit::Installing) => return true,
            Some(Exit::Pending { relaunch, package }) => (relaunch, package),
        };
        if ws.saving() || ws.store.unsaved() || ws.sync.drafted != ws.drafts.revision() {
            return true;
        }
        if let Some(message) = ws
            .workflow_view()
            .and_then(|v| v.read(cx).save_error())
            .map(str::to_owned)
        {
            self.cancel_update(message, cx);
            return true;
        }
        if let Some(reason) = ws
            .restart_blocked(cx)
            .or_else(|| (package != ws.updates.app.package).then_some(NOT_READY))
        {
            if relaunch {
                self.cancel_update(reason.to_owned(), cx);
                return true;
            }
            self.ws_mut().updates.app.exit = None;
            return false;
        }
        self.ws_mut().updates.app.exit = Some(Exit::Installing);
        self.app_action(Action::Install { relaunch }, w, cx);
        true
    }

    fn cancel_update(&mut self, error: String, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.close_failed();
        ws.updates.app.error = Some(error.clone());
        self.warn(error, cx);
    }

    fn end_install(
        &mut self,
        relaunch: bool,
        result: Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if ws.updates.app.exit != Some(Exit::Installing) {
            return;
        }
        ws.updates.app.exit = None;
        if relaunch {
            let error = match result {
                Ok(Value::Null) => None,
                Ok(_) => Some("The update could not start.".to_owned()),
                Err(error) => Some(error),
            };
            if let Some(error) = error {
                self.cancel_update(error, cx);
                self.read_app_updates(w, cx);
                return;
            }
        }
        // An explicit restart succeeded, or a normal Quit should proceed even
        // after installer failure. No further automatic attempt in this quit.
        self.flush(w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Channel, Desktop, Reading};
    use serde_json::json;

    #[test]
    fn pending_restart_survives_an_activity_refresh_but_never_a_new_package() {
        let mut app = Desktop::default();
        let reading = |channel: &str, phase: &str, running: bool| {
            Reading::decode(json!({
            "currentVersion":"2.0.1","version":"2.0.2","phase":phase,"channel":channel,
            "repliesRunning":running}))
            .unwrap()
        };
        app.replace(reading("stable", "ready", false));
        app.expanded = true;
        let first = app.pending(true);
        assert!(!app.allow(Action::Check));
        assert!(app.allow(Action::Change(Channel::Beta)));
        app.replace(reading("stable", "ready", true));
        assert!(app.pending(true) == first);
        assert!(app.expanded);
        app.replace(reading("beta", "ready", false));
        assert!(!app.expanded);
        assert!(app.pending(true) != first);
        let second = app.pending(true);
        app.replace(reading("beta", "checking", false));
        app.replace(reading("beta", "ready", false));
        assert!(app.pending(true) != second);
    }
}
