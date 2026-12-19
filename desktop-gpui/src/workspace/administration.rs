//! Runtime boundary for Settings → Workspace administration. All RPCs go
//! directly through the active relay session, never the selected computer.
use super::*;
use crate::{
    administration::{Administration, Dialog, Failure, Role as WorkspaceRole, Submission},
    controls::{ButtonKind, Choice, Picked, Picker, button_height, command},
};

#[derive(Default)]
pub(super) struct AdministrationUi {
    state: Administration,
    name: Option<Entity<InputState>>,
    role: Option<Entity<Picker>>,
    key: Option<Entity<TextareaState>>,
    watcher: Option<TaskHandle>,
    showing: bool,
}

// Keep the poll timer only for the lifetime of Settings in this workspace.
type TaskHandle = gpui_kit::Task<()>;

impl AdministrationUi {
    fn release(&mut self) {
        self.name = None;
        self.role = None;
        self.key = None;
    }
}
impl Workspace {
    pub(super) fn reset_administration(&mut self) {
        let ui = &mut self.administration;
        ui.state.reset();
        ui.watcher = None;
        ui.showing = false;
        ui.release();
        if self.panel == Some(Panel::Administration) {
            self.panel = None;
        }
    }
}
#[derive(Clone)]
enum Action {
    Read,
    Open(Option<String>),
    Confirm(Dialog),
    Submit,
    Dismiss,
    Copy,
}
impl Studio {
    pub(super) fn observe_administration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !(ws.ready && ws.page == Page::Settings && ws.link.connected()) {
            if ws.administration.watcher.is_some() {
                self.ws_mut().reset_administration();
            }
            return;
        }
        let scope = ws.link.binding.as_ref().map(|v| v.workspace_id.as_str());
        let changed = !scope.is_some_and(|id| ws.administration.state.me(id));
        let showing = self.visible_workspace(w) && w.is_window_active();
        let refresh = showing && !ws.administration.showing;
        if changed {
            let scope = scope.map(str::to_owned);
            let ws = self.ws_mut();
            ws.reset_administration();
            ws.administration.state.bind(scope.as_deref());
            ws.administration.watcher = Some(cx.spawn_in(w, async move |weak, app| {
                loop {
                    app.background_executor()
                        .timer(Duration::from_secs(15))
                        .await;
                    if weak
                        .update_in(app, |s, w, cx| s.refresh_administration(w, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        self.ws_mut().administration.showing = showing;
        if changed || refresh {
            self.refresh_administration(w, cx);
        }
    }
    fn refresh_administration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().page == Page::Settings
            && self.visible_workspace(w)
            && let Some(request) = self.ws_mut().administration.state.read()
        {
            self.administration_request(request, w, cx);
        }
    }
    fn administration_request(
        &mut self,
        (ticket, request): Submission,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(bridge) = ws.link.bridge.as_ref() else {
            self.ws_mut()
                .administration
                .state
                .complete(ticket, Err(Failure::AccessLost));
            self.administration_fields(w, cx);
            return;
        };
        let session = ws.instance.clone();
        let waiting = bridge.administer(request);
        cx.spawn_in(w, async move |weak, app| {
            let result = waiting.await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.ws().instance != session
                    || s.ws().page != Page::Settings
                    || !s.ws().link.connected()
                {
                    return;
                }
                let refresh = s.ws_mut().administration.state.complete(ticket, result);
                s.administration_fields(w, cx);
                if refresh {
                    s.refresh_administration(w, cx)
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn open_administration(&mut self, id: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().panel.is_some() {
            return;
        }
        self.ws_mut().administration.state.open(id);
        if !self.ws().administration.state.dialog.editing() {
            return;
        }
        self.show_panel(Panel::Administration, w, cx);
        let ui = &mut self.ws_mut().administration;
        let name = cx.new(|cx| InputState::new(w, cx).default_value(ui.state.name.clone()));
        cx.subscribe_in(&name, w, |s, edit, event: &InputEvent, w, cx| {
            let ui = &mut s.ws_mut().administration;
            if ui.name.as_ref() != Some(edit) || !ui.state.dialog.editing() || ui.state.busy {
                return;
            }
            match event {
                InputEvent::Change => {
                    ui.state.name = edit.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } if !edit.read(cx).is_composing() => {
                    s.admin_action(Action::Submit, w, cx)
                }
                _ => {}
            }
        })
        .detach();
        name.update(cx, |input, cx| input.focus(w, cx));
        ui.name = Some(name);
        if let Some(role) = ui.state.role {
            let inspect = self.ws().inspect.clone();
            let picker = cx.new(|cx| {
                let mut picker = Picker::new("Workspace role", w, cx).field(true);
                if let Some(probe) = inspect {
                    picker = picker.inspect_options(move |_, choice| {
                        probe
                            .bounds(format!("workspace-role-{}", choice.id).into())
                            .into_any_element()
                    });
                }
                picker.set_options(
                    vec![
                        Choice::new("member", WorkspaceRole::Member.label()),
                        Choice::new("admin", WorkspaceRole::Admin.label()),
                    ],
                    if role == WorkspaceRole::Admin {
                        "admin"
                    } else {
                        "member"
                    },
                    cx,
                );
                picker
            });
            cx.subscribe_in(&picker, w, |s, picker, event: &Picked, _, cx| {
                let ui = &mut s.ws_mut().administration;
                if ui.role.as_ref() != Some(picker) {
                    return;
                }
                ui.state.choose(if event.id.as_ref() == "admin" {
                    WorkspaceRole::Admin
                } else {
                    WorkspaceRole::Member
                });
                cx.notify();
            })
            .detach();
            self.ws_mut().administration.role = Some(picker);
        }
        self.administration_fields(w, cx);
    }
    pub(super) fn dismiss_administration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().administration.state.close();
        self.administration_fields(w, cx);
    }
    fn admin_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().page != Page::Settings || !self.ws().link.connected() {
            return;
        }
        match action {
            Action::Read => self.refresh_administration(w, cx),
            Action::Open(id) => self.open_administration(id.as_deref(), w, cx),
            Action::Dismiss => self.dismiss_administration(w, cx),
            Action::Copy => self.copy_workspace_key(cx),
            Action::Confirm(dialog) => {
                self.ws_mut().administration.state.confirm(dialog);
                self.ws().dialog_focus.close.focus(w, cx);
                self.administration_fields(w, cx);
            }
            Action::Submit => {
                if let Some(request) = self.ws_mut().administration.state.save() {
                    self.administration_request(request, w, cx);
                }
                self.ws().dialog_focus.close.focus(w, cx);
                self.administration_fields(w, cx);
            }
        }
    }
    fn administration_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let ui = &mut ws.administration;
        match ui.state.dialog {
            Dialog::Closed => {
                ui.release();
                if ws.panel == Some(Panel::Administration) {
                    ws.panel = None;
                    if !ws.dialog_focus.restore(w, cx) {
                        self.overlay_focus.focus(w, cx);
                    }
                }
            }
            Dialog::Key if ui.key.is_none() => {
                ui.release();
                if let Some(key) = ui.state.key() {
                    ui.key = Some(cx.new(|cx| {
                        TextareaState::new(w, cx)
                            .private_value()
                            .rows(3)
                            .submit_on_enter(false)
                            .default_value(key.to_owned())
                    }));
                }
                ws.dialog_focus.close.focus(w, cx);
            }
            _ => {
                if let Some(picker) = &ui.role {
                    let disabled = !ui.state.can_transfer() || ui.state.dialog != Dialog::Manage;
                    picker.update(cx, |p, cx| p.set_disabled(disabled, cx));
                }
            }
        }
        cx.notify();
    }
    fn copy_workspace_key(&mut self, cx: &mut Context<Self>) {
        let state = &self.ws().administration.state;
        let Some(key) = state.key() else { return };
        let serial = state.dialog_serial();
        #[cfg(not(target_family = "wasm"))]
        {
            #[cfg(windows)]
            let before = clipboard_sequence();
            cx.write_to_clipboard(ClipboardItem::new_string(key.to_string()));
            #[cfg(windows)]
            let copied = clipboard_sequence() != before;
            #[cfg(not(windows))]
            let copied = true;
            self.ws_mut().administration.state.copied(serial, copied);
            cx.notify();
        }
        #[cfg(target_family = "wasm")]
        {
            use wasm_bindgen::prelude::*;
            #[wasm_bindgen]
            extern "C" {
                #[wasm_bindgen(catch,js_namespace=studioHost,js_name=copy_theme)]
                fn write_text(text: &str) -> Result<js_sys::Promise, JsValue>;
            }
            let session = self.ws().instance.clone();
            // Install a rejection handler before yielding the gesture. WebKit
            // can report a denied clipboard write before GPUI polls its task.
            let result = write_text(key).map(wasm_bindgen_futures::JsFuture::from);
            cx.spawn(async move |weak, app| {
                let copied = match result {
                    Ok(pending) => pending.await.is_ok(),
                    Err(_) => false,
                };
                let _ = weak.update(app, |s, cx| {
                    if s.ws().instance == session {
                        s.ws_mut().administration.state.copied(serial, copied);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn administration_button(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        kind: ButtonKind,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let state = &self.ws().administration.state;
        let enabled = match &action {
            Action::Read => !state.busy && !state.refreshing,
            Action::Open(_) => state.can_edit(),
            Action::Submit => state.enabled(),
            Action::Dismiss => !state.busy,
            Action::Copy => state.key().is_some(),
            Action::Confirm(dialog) => {
                state.can_edit()
                    && !state.protected()
                    && (*dialog != Dialog::Disable || state.selected().is_some_and(|v| v.enabled))
            }
        };
        let id = id.into();
        command(id.clone(), name, kind)
            .flex_none()
            .min_h(button_height())
            .px(zoom_px(if kind == ButtonKind::Quiet { 2. } else { 12. }))
            .when(kind == ButtonKind::Quiet, |d| {
                d.text_color(rgb(palette().accent_text))
                    .font_weight(FontWeight::MEDIUM)
            })
            .gap(zoom_px(6.))
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(id))
            })
            .when(!enabled, |d| {
                d.cursor_default()
                    .tab_stop(false)
                    .aria_disabled(true)
                    .opacity(0.5)
            })
            .when(enabled, |d| {
                d.on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    s.admin_action(action.clone(), w, cx);
                }))
            })
    }
    fn administration_warning(&self, cx: &Context<Self>) -> Option<Div> {
        let ui = &self.ws().administration;
        let name = "Check administrator access";
        ui.state.unavailable.then(|| {
            col()
                .w_full()
                .gap(zoom_px(4.))
                .items_start()
                .child(label(
                    "Could not verify administrator access. Refresh before making changes.",
                    13.,
                    palette().alert,
                ))
                .child(
                    self.administration_button(
                        "workspace-check",
                        name,
                        ButtonKind::Quiet,
                        Action::Read,
                        cx,
                    )
                    .child(name),
                )
        })
    }
    pub(super) fn administration_card(&self, width: f32, cx: &Context<Self>) -> Option<Div> {
        let state = &self.ws().administration.state;
        let p = palette();
        if !state.has_access() {
            return (!state.feedback.is_empty())
                .then(|| label(state.feedback, 13., p.sub).w(px(width)));
        }
        let compact = width <= f32::from(ui_px(420.));
        let heading = row()
            .w_full()
            .justify_between()
            .gap(zoom_px(12.))
            .child(self.settings_heading("shield-check", "Workspace administration"))
            .child(
                self.administration_button(
                    "workspace-refresh",
                    "Refresh workspaces",
                    ButtonKind::Quiet,
                    Action::Read,
                    cx,
                )
                .px_0()
                .w(button_height())
                .tooltip(|w, cx| Tooltip::new("Refresh workspaces").build(w, cx))
                .child(icon("refresh-cw", 16., p.sub)),
            );
        let rows = col()
            .w_full()
            .min_w_0()
            .rounded(radius(10.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(p.line))
            .children(state.rows.iter().enumerate().map(|(i, workspace)| {
                let role = format!(
                    "{} · {}{}",
                    workspace.role.label(),
                    if workspace.enabled {
                        "Enabled"
                    } else {
                        "Disabled"
                    },
                    if state.me(&workspace.id) {
                        " · This workspace"
                    } else {
                        ""
                    }
                );
                let manage = format!("Manage workspace {}", workspace.name);
                row()
                    .w_full()
                    .min_w_0()
                    .bg(rgba(p.hover))
                    .px(zoom_px(14.))
                    .py(zoom_px(10.))
                    .gap(zoom_px(if compact { 8. } else { 16. }))
                    .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .gap(zoom_px(2.))
                            .child(title(workspace.name.clone(), 14., p.txt).w_full())
                            .child(label(role, 12., p.muted).w_full()),
                    )
                    .child(
                        self.administration_button(
                            format!("workspace-{}", workspace.id),
                            manage.clone(),
                            ButtonKind::Quiet,
                            Action::Open(Some(workspace.id.clone())),
                            cx,
                        )
                        .child(icon("settings-2", 15., p.sub))
                        .when(compact, |d| {
                            d.px_0()
                                .w(button_height())
                                .tooltip(move |w, cx| Tooltip::new(manage.clone()).build(w, cx))
                        })
                        .when(!compact, |d| d.child("Manage")),
                    )
            }));
        let card = col()
            .gap(zoom_px(14.))
            .items_start()
            .p(zoom_px(if compact { 14. } else { 20. }))
            .child(heading)
            .child(rows)
            .child(
                self.administration_button(
                    "workspace-create",
                    "Create workspace",
                    ButtonKind::Secondary,
                    Action::Open(None),
                    cx,
                )
                .child(icon("plus", 15., p.txt))
                .child("Create workspace"),
            )
            .when(!state.feedback.is_empty(), |d| {
                d.child(label(state.feedback, 13., p.sub))
            })
            .when(state.dialog == Dialog::Closed, |d| {
                d.children(self.administration_warning(cx))
            });
        Some(self.settings_card(card, width))
    }

    fn administration_editor(&self, cx: &Context<Self>) -> Div {
        let ui = &self.ws().administration;
        let state = &ui.state;
        let p = palette();
        let mut editor = col().w_full().min_w_0().gap(zoom_px(18.));
        if let Some(name) = &ui.name {
            editor = editor.child(
                col()
                    .w_full()
                    .gap(zoom_px(7.))
                    .child(label("Workspace name", 12., p.sub).font_weight(FontWeight::MEDIUM))
                    .child(
                        self.administration_input("workspace-name").child(
                            Input::new(name)
                                .appearance(false)
                                .bordered(false)
                                .aria_label("Workspace name")
                                .disabled(state.busy)
                                .with_size(ControlSize::Size(ui_px(if touch_controls() {
                                    16.
                                } else {
                                    13.
                                }))),
                        ),
                    ),
            );
        }
        if let Some(role) = &ui.role
            && let Some(item) = state.selected()
        {
            editor = editor
                .child(
                    col()
                        .w_full()
                        .gap(zoom_px(7.))
                        .child(label("Role", 12., p.sub).font_weight(FontWeight::MEDIUM))
                        .child(
                            div()
                                .w_full()
                                .relative()
                                .when_some(self.ws().inspect.as_ref(), |d, probe| {
                                    d.child(probe.bounds("workspace-role".into()))
                                })
                                .child(role.clone()),
                        ),
                )
                .when(state.me(&item.id), |d| {
                    d.child(label(
                        "To transfer administration, manage another workspace.",
                        13.,
                        p.muted,
                    ))
                });
            let actions = col()
                .w_full()
                .gap(zoom_px(12.))
                .pt(zoom_px(16.))
                .border_t_1()
                .border_color(rgb(p.line))
                .when(state.protected(), |d| {
                    d.child(label(
                        if item.id == "owner" {
                            "Its key is managed in the server configuration."
                        } else {
                            "Transfer administration first."
                        },
                        13.,
                        p.muted,
                    ))
                })
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(zoom_px(12.))
                        .child(
                            self.administration_button(
                                "workspace-rotate",
                                "Rotate key",
                                ButtonKind::Secondary,
                                Action::Confirm(Dialog::Rotate),
                                cx,
                            )
                            .child("Rotate key"),
                        )
                        .child(
                            self.administration_button(
                                "workspace-disable",
                                "Disable workspace",
                                ButtonKind::Quiet,
                                Action::Confirm(Dialog::Disable),
                                cx,
                            )
                            .child("Disable workspace"),
                        ),
                )
                .when(!item.enabled, |d| {
                    d.child(label("Rotate its key to enable it again.", 13., p.sub))
                });
            editor = editor.child(actions);
        }
        editor
    }
    fn administration_input(&self, id: &'static str) -> Div {
        let p = palette();
        col()
            .w_full()
            .relative()
            .min_w_0()
            .justify_center()
            .min_h(control_px(if touch_controls() { 41. } else { 37. }))
            .px(zoom_px(4.))
            .py(zoom_px(5.))
            .rounded(radius(7.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgba(token_rgba("input-bg")))
            .in_focus(move |d| d.border_color(rgb(p.accent)))
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(id.into()))
            })
    }
    pub(super) fn administration_panel(&self, cx: &Context<Self>) -> (&'static str, Div, f32) {
        let ui = &self.ws().administration;
        let state = &ui.state;
        let p = palette();
        let dialog = state.dialog;
        let mut panel = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(18.))
            .p(zoom_px(4.))
            .when(!state.error.is_empty(), |d| {
                d.child(label(state.error.clone(), 13., p.alert))
            })
            .children(self.administration_warning(cx));
        let mut actions = modal_actions();
        if let Some(key) = ui.key.as_ref().filter(|_| dialog == Dialog::Key) {
            panel = panel
                .child(label(
                    format!(
                        "{} is ready. Copy its key now. It won’t be shown again.",
                        state.name
                    ),
                    13.,
                    p.sub,
                ))
                .child(
                    col()
                        .w_full()
                        .gap(zoom_px(6.))
                        .child(title("New workspace key", 13., p.sub))
                        .child(
                            self.administration_input("workspace-key")
                                .font_family(code_font())
                                .child(
                                    Textarea::new(key)
                                        .readonly(true)
                                        .appearance(false)
                                        .bordered(false)
                                        .aria_label("New workspace key")
                                        .with_size(ControlSize::Size(code_px(12.))),
                                ),
                        ),
                )
                .when(state.copied, |d| d.child(label("Key copied.", 13., p.sub)));
            actions = actions
                .child(
                    self.administration_button(
                        "workspace-copy",
                        "Copy key",
                        ButtonKind::Secondary,
                        Action::Copy,
                        cx,
                    )
                    .child(icon("copy", 15., p.txt))
                    .child("Copy key"),
                )
                .child(
                    self.administration_button(
                        "workspace-done",
                        "Done",
                        ButtonKind::Primary,
                        Action::Dismiss,
                        cx,
                    )
                    .child("Done"),
                );
        } else {
            if dialog.editing() {
                panel = panel.child(self.administration_editor(cx));
            } else if let Some(row) = state.selected() {
                let confirmation = match dialog {
                    Dialog::Transfer => format!(
                        "Transfer administration to {}? Your current workspace will become a member.",
                        state.name.trim()
                    ),
                    Dialog::Rotate => format!(
                        "Replace the key for {}? Its devices must pair again.",
                        row.name
                    ),
                    Dialog::Disable => format!(
                        "Disable access to {}? Its devices disconnect. Saved chats and settings are kept.",
                        row.name
                    ),
                    _ => String::new(),
                };
                panel = panel.child(label(confirmation, 13., p.sub));
            }
            let cancel = if dialog.confirming() {
                "Back"
            } else {
                "Cancel"
            };
            let submit = if state.busy {
                "Saving…"
            } else {
                dialog.submit()
            };
            actions = actions
                .child(
                    self.administration_button(
                        "workspace-cancel",
                        cancel,
                        ButtonKind::Secondary,
                        Action::Dismiss,
                        cx,
                    )
                    .child(cancel),
                )
                .child(
                    self.administration_button(
                        "workspace-save",
                        submit,
                        ButtonKind::Primary,
                        Action::Submit,
                        cx,
                    )
                    .child(submit),
                );
        }
        (dialog.heading(), panel.child(actions), 560.)
    }
    /// Only structural state for disposable QA. No names or key material.
    pub(super) fn administration_probe(&self, _cx: &App) -> Value {
        let state = &self.ws().administration.state;
        json!({
            "verified":state.verified,"unavailable":state.unavailable,"dialog":format!("{:?}",state.dialog),
            "busy":state.busy,"refreshing":state.refreshing,"count":state.rows.len(),
            "disabled":state.rows.iter().filter(|v|!v.enabled).count(),"editable":state.enabled(),
            "protected":state.protected(),"error":!state.error.is_empty(),"copied":state.copied,
            "notice":!state.feedback.is_empty(),"admin":state.role==Some(WorkspaceRole::Admin),
            "roleEnabled":state.can_transfer(),
        })
    }
}

#[cfg(windows)]
fn clipboard_sequence() -> u32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: the Win32 sequence counter is a no-argument query. It never
    // reads the clipboard's contents.
    unsafe { GetClipboardSequenceNumber() }
}
