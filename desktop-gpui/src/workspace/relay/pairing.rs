use super::*;
use crate::controls::{ButtonKind, button_height, command};
use studio_bridge::{Recovery, SyncStatus};
use studio_usage::{DateLabels, DateStyle};
#[cfg(target_family = "wasm")]
mod handoff;

#[derive(Default)]
pub(super) struct SyncPanel {
    #[cfg(target_family = "wasm")]
    previous: handoff::Previous,
    status: SyncStatus,
    warning: Option<String>,
    review: Option<String>,
    problem: Option<String>,
    feedback: Option<String>,
}
impl SyncPanel {
    // A poll problem is also emitted as a one-shot bridge error. Keep that
    // banner with the poll it belongs to so recovery cannot dismiss another
    // subsystem's warning or leave a stale relay error in the chat.
    pub(super) fn reported(&mut self, message: &str) -> bool {
        if self.status.problem.is_some_and(|error| {
            !self.status.fleet_conflict && !error.transient() && error.to_string() == message
        }) {
            self.warning = Some(message.to_owned());
            true
        } else {
            false
        }
    }
    fn observe(&mut self, status: SyncStatus) -> bool {
        if !status.fleet_conflict && self.status.fleet_conflict {
            self.problem = None;
        }
        let cleared = (status.problem != self.status.problem || status.fleet_conflict)
            && self.warning.take().is_some();
        self.status = status;
        cleared
    }
    fn active(&self, id: &str) -> bool {
        self.review.as_deref() == Some(id)
    }
    fn label(&self) -> String {
        match self.status.remaining {
            0 => self
                .status
                .synced_at
                .and_then(|stamp| {
                    DateLabels::default().local(stamp as i64, DateStyle::TimeWithSeconds)
                })
                .map(|at| format!("Synced {at}"))
                .unwrap_or_else(|| "Syncing…".into()),
            1 => "Syncing, 1 chat left".into(),
            n => format!("Syncing, {n} chats left"),
        }
    }
    fn notice(&self) -> Option<String> {
        let held = &self.status.held;
        if !held.waiting() {
            return None;
        }
        let mut names = held
            .titles
            .iter()
            .map(|t| format!("“{t}”"))
            .collect::<Vec<_>>();
        if held.queue {
            names.push("Queued messages".into())
        }
        let names = names.join(", ");
        if held.old_relay {
            Some(format!("{names}. Update the relay to sync images."))
        } else if held.titles.len() == 1 && !held.queue {
            Some(format!(
                "{names} needs images from the computer that attached them."
            ))
        } else {
            Some(format!(
                "{names} need images from the computer that attached them."
            ))
        }
    }
    fn message(&self, detail: &str) -> Option<String> {
        if let Some(problem) = &self.problem {
            return Some(problem.clone());
        }
        if self.status.fleet_conflict {
            return Some("Computer and account settings changed on both devices.".into());
        }
        if let Some(error) = self.status.problem {
            return Some(error.to_string());
        }
        if !detail.is_empty() {
            return Some(detail.to_string());
        }
        None
    }
}

impl Workspace {
    pub(in crate::workspace) fn current_warning(&self) -> Option<&str> {
        self.warning
            .as_deref()
            .or(self.link.sync.warning.as_deref())
    }
    pub(in crate::workspace) fn dismiss_warning(&mut self) {
        if self.warning.take().is_none() {
            self.link.sync.warning = None;
        }
    }
}

impl Studio {
    pub(in crate::workspace) fn relay_sync_status(
        &mut self,
        status: SyncStatus,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.link.connected() {
            return;
        }
        if ws.link.sync.observe(status)
            || ws.page == Page::Connections
            || ws.panel == Some(Panel::Relay)
        {
            cx.notify()
        }
    }
    pub(in crate::workspace) fn relay_probe(&self) -> Value {
        let panel = &self.ws().link.sync;
        #[cfg(target_family = "wasm")]
        let handoff = panel.previous.probe();
        #[cfg(not(target_family = "wasm"))]
        let handoff = Value::Null;
        #[cfg(target_family = "wasm")]
        let install = self.install_probe();
        #[cfg(not(target_family = "wasm"))]
        let install = Value::Null;
        // Only the editor identity is exposed. A rejected attempt can return
        // to Disconnected before a probe ever observes the pairing frame.
        json!({"pairField":format!("{:?}",self.ws().key_field.entity_id()),"handoff":handoff,
        "install": install, "synced":panel.status.synced_at.is_some(),"left":panel.status.remaining,
        "error":panel.status.problem.is_some()||panel.problem.is_some(),
        "fleet":panel.status.fleet_conflict,"held":panel.status.held.waiting(),
        "review":panel.review.is_some(),"backup":panel.feedback.is_some()})
    }
    fn review_error(&mut self, id: &str, error: String, cx: &mut Context<Self>) {
        let panel = &mut self.ws_mut().link.sync;
        if !panel.active(id) {
            return;
        }
        panel.review = None;
        panel.problem = Some(error);
        cx.notify();
    }
    fn recover_relay_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.link.connected()
            || !ws.link.sync.status.fleet_conflict
            || ws.link.sync.review.is_some()
            || ws.sync.closing
            || ws.accounts.saving
        {
            return;
        }
        let id = new_id();
        ws.link.sync.review = Some(id.clone());
        ws.link.sync.problem = None;
        ws.link.sync.feedback = None;
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if let Err(error) = result {
                    return s.review_error(&id, error, cx);
                }
                let ws = s.ws();
                if !ws.link.connected() || !ws.link.sync.active(&id) {
                    return;
                }
                let Some(bridge) = ws.link.bridge.as_ref() else {
                    return s.review_error(&id, "Connect to the relay first.".into(), cx);
                };
                if ws.store.unsaved() {
                    return s.review_error(
                        &id,
                        "Save the latest changes before retrying.".into(),
                        cx,
                    );
                }
                let before = ws.store.meta.clone();
                let answer = bridge.resolve_settings(before.clone(), ws.store.order().to_vec());
                cx.spawn_in(w, async move |weak, app| {
                    let reply = answer.await;
                    let _ = weak.update_in(app, |s, w, cx| match reply {
                        Ok(review) => s.use_relay_settings(id, before, review, w, cx),
                        Err(error) => s.review_error(&id, error.to_string(), cx),
                    });
                })
                .detach();
            }),
        );
        cx.notify();
    }
    fn use_relay_settings(
        &mut self,
        id: String,
        before: Arc<domain::Meta>,
        review: Recovery,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.link.connected() || !ws.link.sync.active(&id) {
            return;
        }
        if ws.store.meta.fleet != before.fleet || ws.accounts.saving || ws.sync.closing {
            return self.review_error(
                &id,
                "Local settings changed. Review them before retrying.".into(),
                cx,
            );
        }
        ws.store.meta_mut().fleet = review.fleet;
        let accepted = ws.store.meta.clone();
        let finish: Callback = Box::new(move |s, result, w, cx| {
            let ws = s.ws_mut();
            if !ws.link.sync.active(&id) {
                return;
            }
            if let Err(error) = result {
                // Roll back only the field still owned by this operation.
                if ws.store.meta.fleet == accepted.fleet {
                    ws.store.meta_mut().fleet = before.fleet.clone();
                }
                return s.review_error(&id, error, cx);
            }
            let location = review.path;
            let mut feedback = format!("Local workspace backed up to {location}.");
            feedback.push_str(" Using the relay’s computer and account settings.");
            let missing = review.missing_images;
            if missing != 0 {
                let unit = if missing == 1 {
                    "image is"
                } else {
                    "images are"
                };
                feedback.push_str(&format!(" {missing} {unit} unavailable in the backup."));
            }
            ws.link.sync.feedback = Some(feedback);
            ws.link.sync.review = None;
            ws.assign_colors();
            ws.select_default();
            ws.balance.changed();
            ws.screen_hosts(cx);
            ws.workflow_catalog(cx);
            s.prune_usage(cx);
            s.refresh_accounts(w, cx);
            s.flush(w, cx);
            cx.notify();
        });
        self.after_save(w, cx, finish);
        cx.notify();
    }
}

impl Workspace {
    pub(in crate::workspace) fn relay_origin(&self) -> String {
        self.link
            .binding
            .as_ref()
            .map(|b| b.origin.clone())
            .unwrap_or_else(|| "http://127.0.0.1:4317".to_owned())
    }
    fn connection_status(&self) -> &'static str {
        match self.link.phase {
            Some(Phase::Restoring) => "Connecting…",
            Some(Phase::Connected) => "Connected",
            Some(Phase::Pairing) => "Signing in…",
            Some(Phase::Reconnecting) => "Reconnecting…",
            Some(Phase::SigningOut) => "Signing out…",
            _ => "Disconnected",
        }
    }
}
impl Studio {
    pub(in crate::workspace) fn discard_secret(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        {
            self.ws_mut().link.sync.previous = Default::default();
        }
        let signing = matches!(self.ws().panel, Some(Panel::SignIn(_)));
        let field = cx.new(|cx| {
            InputState::new(w, cx).masked(true).placeholder(if signing {
                "Sign-in code"
            } else {
                "Enter your private workspace key"
            })
        });
        cx.subscribe_in(&field, w, |s, editor, event: &InputEvent, w, cx| {
            if editor != &s.ws().key_field || editor.read(cx).is_composing() {
                return;
            }
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.accept_panel(w, cx);
            }
            cx.notify();
        })
        .detach();
        self.ws_mut().key_field = field;
        self.overlay_focus.focus(w, cx);
    }
    pub(in crate::workspace) fn pair(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        #[cfg(target_family = "wasm")]
        if !browser::online()
            || self.install_open()
            || matches!(
                ws.link.phase,
                None | Some(Phase::Restoring | Phase::Reconnecting)
            )
        {
            return;
        }
        if ws.link.connected() || matches!(ws.link.phase, Some(Phase::SigningOut | Phase::Pairing))
        {
            return;
        }
        let mut origin = String::new();
        if !cfg!(target_family = "wasm") {
            origin = ws
                .field
                .read(cx)
                .value()
                .trim()
                .trim_end_matches('/')
                .to_owned();
            if origin.is_empty() {
                self.ws_mut().link.detail = "Enter the workspace address.".into();
                return;
            }
        }
        let key = ws.key_field.read(cx).value().trim().to_string();
        if key.is_empty() {
            self.ws_mut().link.detail = "Enter the workspace key.".into();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if key.len() < 32 {
            self.ws_mut().link.detail =
                "The private workspace key must be at least 32 characters.".into();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if ws.store.unsaved() {
            let editor = ws.key_field.clone();
            self.after_save(
                w,
                cx,
                Box::new(move |s, result, w, cx| {
                    if s.ws().panel != Some(Panel::Relay) || s.ws().key_field != editor {
                        return;
                    }
                    if let Err(error) = result {
                        s.ws_mut().link.detail = error;
                        cx.notify()
                    } else {
                        s.pair(w, cx)
                    }
                }),
            );
            return;
        }
        self.discard_secret(w, cx);
        let ws = self.ws_mut();
        ws.link.phase = Some(Phase::Pairing);
        ws.link.detail.clear();
        if let Err(e) = ws.link.send(Command::Pair { origin, key }) {
            ws.link.phase = Some(Phase::Disconnected);
            ws.link.detail = e;
        }
        cx.notify();
    }
    fn unpair(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().cancel_login_sessions();
        let result = self.ws().link.send(Command::Disconnect);
        if let Err(e) = result {
            self.warn(e, cx);
            return;
        }
        self.ws_mut().link.phase = Some(Phase::SigningOut);
        #[cfg(target_family = "wasm")]
        self.clear_viewer(w, cx);
        #[cfg(not(target_family = "wasm"))]
        self.dismiss_panel(w, cx);
    }
    pub(in crate::workspace) fn relay_summary(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let panel = &ws.link.sync;
        let paired = ws.link.connected();
        let pending = matches!(
            ws.link.phase,
            Some(Phase::Restoring | Phase::Pairing | Phase::SigningOut)
        );
        let issue = panel.message(&ws.link.detail);
        let (badge, tint) = if pending {
            (ws.connection_status(), p.muted)
        } else if (paired && issue.is_some()) || ws.link.phase == Some(Phase::Reconnecting) {
            ("Reconnecting", p.orange)
        } else if paired {
            ("Paired", p.green)
        } else {
            ("Local only", p.muted)
        };
        let set_up = if paired {
            "Sync settings"
        } else {
            "Set up sync"
        };
        let locked = panel.review.is_some() || pending;
        let mut card = col()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(zoom_px(10.))
            .px(zoom_px(14.))
            .py(zoom_px(12.))
            .bg(rgb(p.sheet))
            .rounded(radius(12.))
            .border_1()
            .border_color(rgb(p.line))
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .gap(zoom_px(10.))
                    .child(self.settings_heading("server", "Workspace sync"))
                    .child(
                        row()
                            .flex_none()
                            .gap(zoom_px(6.))
                            .rounded_full()
                            .bg(rgb(p.fill))
                            .px(zoom_px(9.))
                            .py(zoom_px(3.))
                            .child(div().size(zoom_px(6.)).bg(rgb(tint)).rounded_full())
                            .child(label(badge, 12., tint)),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .gap(zoom_px(8.))
                    .when(paired, |d| d.child(label(panel.label(), 13., p.sub)))
                    .child(fill_space())
                    .child(
                        self.relay_action(
                            "relay-configure",
                            set_up,
                            if paired {
                                ButtonKind::Quiet
                            } else {
                                ButtonKind::Secondary
                            },
                            cx,
                            |s, w, cx| {
                                if s.ws().link.sync.review.is_none() {
                                    s.show_panel(Panel::Relay, w, cx);
                                    if !s.ws().link.connected() && !cfg!(target_family = "wasm") {
                                        s.ws().field.update(cx, |f, cx| f.select_all(w, cx));
                                    }
                                }
                            },
                        )
                        .when(locked, locked_button)
                        .when(!paired, |d| d.child(icon("link", 14., p.txt)))
                        .child(set_up)
                        .when(paired, |d| d.child(icon("chevron-right", 14., p.sub))),
                    ),
            );
        if let Some(message) = issue {
            card = card.child(label(message, 13., p.alert));
        }
        if let Some(held) = panel.notice() {
            card = card.child(label(held, 13., p.orange));
        }
        if let Some(notice) = &panel.feedback {
            card = card.child(label(notice.clone(), 13., p.sub));
        }
        if paired && panel.status.fleet_conflict {
            let label = if panel.review.is_some() {
                "Backing up…"
            } else {
                "Back up local data & use relay settings"
            };
            card = card.child(
                self.relay_action(
                    "relay-recover",
                    label,
                    ButtonKind::Secondary,
                    cx,
                    Self::recover_relay_settings,
                )
                .when(locked || ws.accounts.saving, locked_button)
                .max_w_full()
                .child(label),
            );
        }
        card
    }
    fn relay_action(
        &self,
        id: &'static str,
        name: &'static str,
        kind: ButtonKind,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        command(id, name, kind)
            .gap(zoom_px(6.))
            .px(zoom_px(12.))
            .min_h(button_height())
            .flex_none()
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(id.into()))
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                if s.ws().link.sync.review.is_some()
                    || matches!(
                        s.ws().link.phase,
                        Some(Phase::Pairing | Phase::SigningOut | Phase::Restoring)
                    )
                {
                    return;
                }
                run(s, w, cx);
                cx.notify();
            }))
    }
    pub(in crate::workspace) fn relay_panel(&self, cx: &Context<Self>) -> (&'static str, Div, f32) {
        let ws = self.ws();
        let p = palette();
        let mut content = col().w_full().gap(zoom_px(13.)).p(zoom_px(4.));
        let connected = ws.link.connected();
        let reconnect = ws.link.phase == Some(Phase::Reconnecting);
        let heading = if connected || reconnect {
            "Sync settings"
        } else {
            "Set up workspace sync"
        };
        if let Some(message) = ws.link.sync.message(&ws.link.detail) {
            content = content.child(label(message, 13., p.alert));
        }
        if connected || reconnect {
            if let Some(binding) = &ws.link.binding {
                content = content
                    .child(
                        col()
                            .w_full()
                            .gap(zoom_px(5.))
                            .child(title("Relay URL", 13., p.sub))
                            .child(label(binding.origin.clone(), 13., p.txt)),
                    )
                    .child(label(ws.link.sync.label(), 13., p.muted));
            }
            #[cfg(target_family = "wasm")]
            if ws.link.phase == Some(Phase::Connected) {
                content = content.child(self.previous_viewer(cx));
            }
            let name = if cfg!(target_family = "wasm") {
                "Sign out"
            } else {
                "Disconnect relay"
            };
            content = content.child(
                row().w_full().justify_end().child(
                    self.relay_action("sign-out", name, ButtonKind::Quiet, cx, Self::unpair)
                        .child(name),
                ),
            );
        } else if matches!(
            ws.link.phase,
            Some(Phase::Pairing | Phase::Restoring | Phase::SigningOut)
        ) {
            content = content.child(
                row()
                    .gap(zoom_px(7.))
                    .child(spinning(self.motion, p.accent))
                    .child(label(ws.connection_status(), 13., p.sub)),
            );
        } else {
            content = content
                .child(
                    col()
                        .w_full()
                        .gap(zoom_px(6.))
                        .child(title("Relay URL", 13., p.sub))
                        .child(
                            self.input_box(&ws.field, "Relay URL")
                                .relative()
                                .when_some(ws.inspect.as_ref(), |d, probe| {
                                    d.child(probe.bounds("relay-url".into()))
                                }),
                        ),
                )
                .child(
                    col()
                        .w_full()
                        .gap(zoom_px(6.))
                        .child(title("Private workspace key", 13., p.sub))
                        .child(
                            self.input_box(&ws.key_field, "Relay pairing key")
                                .relative()
                                .when_some(ws.inspect.as_ref(), |d, probe| {
                                    d.child(probe.bounds("relay-key".into()))
                                }),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .justify_end()
                        .gap(zoom_px(8.))
                        .child(
                            self.relay_action(
                                "relay-cancel",
                                "Cancel",
                                ButtonKind::Secondary,
                                cx,
                                Self::dismiss_panel,
                            )
                            .child("Cancel"),
                        )
                        .child(
                            self.relay_action(
                                "pair",
                                "Pair & sync",
                                ButtonKind::Primary,
                                cx,
                                Self::pair,
                            )
                            .child("Pair & sync")
                            .child(icon("link", 15., p.accent_fg)),
                        ),
                );
        }
        (heading, content, 460.)
    }
}
fn locked_button(button: Stateful<Div>) -> Stateful<Div> {
    button
        .cursor_default()
        .tab_stop(false)
        .aria_disabled(true)
        .opacity(0.55)
}

#[cfg(test)]
mod tests {
    use super::{SyncPanel, SyncStatus};
    use studio_relay::Error;

    #[test]
    fn only_poll_warnings_expire_with_recovery() {
        let mut panel = SyncPanel::default();
        let message = Error::InvalidResponse.to_string();
        let mut status = SyncStatus {
            problem: Some(Error::InvalidResponse),
            ..Default::default()
        };
        assert!(!panel.reported(&message));
        assert!(!panel.observe(status.clone()));
        assert!(!panel.reported("An unrelated warning"));
        assert!(panel.reported(&message));
        status.remaining = 1;
        assert!(!panel.observe(status.clone()));
        assert_eq!(panel.warning.as_ref(), Some(&message));
        assert!(panel.observe(SyncStatus::default()));
        assert!(panel.warning.is_none());
        assert!(!panel.reported(&message));
        status.fleet_conflict = true;
        panel.observe(status.clone());
        assert!(!panel.reported(&message));
        status.fleet_conflict = false;
        status.problem = Some(Error::Network);
        panel.observe(status);
        assert!(!panel.reported(&Error::Network.to_string()));
    }
}
