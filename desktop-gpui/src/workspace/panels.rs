use super::*;
use gpui_kit::base::FocusTrapElement as _;

mod connections;

/// Focus belongs to the modal that owns it. A lightbox can cover a form,
/// and a previous opener can disappear during a workspace update.
pub(super) struct DialogFocus {
    root: FocusHandle,
    pub(super) close: FocusHandle,
    pub(super) cancel: FocusHandle,
    opener: Option<gpui::WeakFocusHandle>,
}

impl DialogFocus {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            root: cx.focus_handle(),
            close: cx.focus_handle().tab_index(0).tab_stop(true),
            cancel: cx.focus_handle().tab_index(0).tab_stop(true),
            opener: None,
        }
    }

    pub(super) fn report(&self, w: &Window, cx: &App) -> &'static str {
        if self.close.is_focused(w) {
            "close"
        } else if self.cancel.is_focused(w) {
            "cancel"
        } else if self.root.contains_focused(w, cx) {
            "inside"
        } else {
            "outside"
        }
    }

    pub(super) fn enter(&mut self, w: &mut Window, cx: &mut App) {
        if !self.root.contains_focused(w, cx) {
            self.opener = w.focused(cx).map(|handle| handle.downgrade());
        }
        self.close.focus(w, cx);
    }

    pub(super) fn restore(&mut self, w: &mut Window, cx: &mut App) -> bool {
        if let Some(handle) = self.opener.take().and_then(|opener| opener.upgrade())
            && handle.is_rendered(w)
            && !self.root.contains(&handle, w)
        {
            handle.focus(w, cx);
            true
        } else {
            false
        }
    }

    pub(super) fn enclose(
        &self,
        id: &'static str,
        panel: Stateful<Div>,
    ) -> impl IntoElement + Styled + use<> {
        panel.tab_group().focus_trap(id, &self.root)
    }

    // A modal opened by a remote update can have no rendered focus owner
    // yet. Begin Tab at a safe, visible action, never the page underneath.
    pub(super) fn start_tab(&self, key: &Keystroke, w: &mut Window, cx: &mut App) -> bool {
        if key.key != "tab" || self.root.contains_focused(w, cx) {
            return false;
        }
        self.close.focus(w, cx);
        w.prevent_default();
        cx.stop_propagation();
        true
    }
}

impl Panel {
    pub(super) fn is_dialog(&self) -> bool {
        !matches!(
            self,
            Self::Chat(_) | Self::Order(_) | Self::Effort | Self::Templates
        )
    }
}

impl Studio {
    pub(super) fn dismiss_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().resetting() {
            return;
        }
        if matches!(
            self.ws().panel,
            Some(Panel::ResetCredit { usage: true, .. })
        ) && self.ws().ready
            && self.ws().page == Page::Chats
        {
            self.ws_mut().panel = Some(Panel::Usage);
            self.ws().dialog_focus.close.focus(w, cx);
            cx.notify();
            return;
        }
        if !self.leaving_templates() {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if self.ws().panel == Some(Panel::Transfer) {
            return self.decline_transfer(w, cx);
        }
        if self.ws().panel == Some(Panel::Administration) {
            return self.dismiss_administration(w, cx);
        }
        self.ws_mut().instructions.close();
        if self.ws().panel == Some(Panel::Effort) {
            self.close_reasoning(w, cx);
            return;
        }
        let dismissed = self.ws_mut().panel.take();
        let restore = dismissed.as_ref().is_some_and(Panel::is_dialog);
        if matches!(dismissed, Some(Panel::SignIn(_) | Panel::Relay)) {
            self.discard_secret(w, cx);
        }
        if !restore || !self.ws_mut().dialog_focus.restore(w, cx) {
            if self.ws().page == Page::Chats {
                self.focus(w, cx);
            } else {
                self.overlay_focus.focus(w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn show_panel(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let initial = match &panel {
            Panel::Rename(id) => ws.store.get(id).map(|c| c.title.clone()),
            Panel::Add(..) => Some(String::new()),
            Panel::Account(id) => ws.store.meta.fleet.owner(id).map(|a| a.name.clone()),
            Panel::Detached(id) => ws.store.meta.fleet.account(id).map(|a| a.name.clone()),
            Panel::Computer => ws.computer_details().ok().map(|edit| edit.computer.name),
            Panel::Relay if !ws.link.connected() => Some(ws.relay_origin()),
            _ => None,
        };
        self.stop_scroll();
        if panel.is_dialog() {
            if matches!(self.ws().panel, Some(Panel::Chat(_) | Panel::Order(_))) {
                // The menu disappears as the confirmation card opens.
                // Its originating conversation list is the lasting opener.
                self.ws().nav.focus.focus(w, cx);
            }
            self.ws_mut().dialog_focus.enter(w, cx);
        } else {
            self.overlay_focus.focus(w, cx);
        }
        self.ws_mut().setup_account(&panel);
        self.ws_mut().panel = Some(panel.clone());
        if matches!(panel, Panel::SignIn(_) | Panel::Relay) {
            self.discard_secret(w, cx);
            self.ws().dialog_focus.close.focus(w, cx);
        }
        if let Some(initial) = initial {
            self.ws().field.update(cx, |f, cx| {
                f.set_value(initial, w, cx);
                f.focus(w, cx);
            });
        }
        match panel {
            #[cfg(not(target_family = "wasm"))]
            Panel::Account(id) => self.read_terminal_permissions(&id, w, cx),
            Panel::Computer => self.setup_computer(w, cx),
            Panel::Configure => self.open_chat_instructions(w, cx),
            Panel::Folder => self.open_browser(w, cx),
            Panel::Usage => self.refresh_readings(false, w, cx),
            Panel::Effort => self.open_reasoning(w, cx),
            Panel::Templates => self.open_templates(w, cx),
            _ => {}
        }
        cx.notify();
    }
    pub(super) fn accept_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().ready || matches!(self.ws().panel, Some(Panel::Relay)) {
            self.pair(w, cx);
            return;
        }
        let value = self.ws().field.read(cx).value().to_string();
        match self.ws().panel.clone() {
            Some(Panel::Rename(id)) if !value.trim().is_empty() => {
                if let Some(chat) = self.ws_mut().store.edit(&id) {
                    chat.title = value.trim().into();
                    chat.extra.remove("titleSource");
                    chat.extra.insert("titleStatus".into(), json!("generated"));
                }
                self.copy_comparison_title(&id);
            }
            Some(Panel::Administration) => return,
            Some(Panel::Configure) => return self.apply_chat_instructions(w, cx),
            Some(Panel::Account(id)) => return self.edit_account(&id, &value, w, cx),
            Some(Panel::Detached(_)) => return self.edit_account("", &value, w, cx),
            Some(Panel::Computer) => return self.save_computer(&value, w, cx),
            Some(Panel::Add(provider, env)) => {
                return self.connect_account(env, provider, &value, w, cx);
            }
            Some(Panel::SignIn(id)) => return self.sign_in_code(id, w, cx),
            Some(Panel::Discard(id, stamp)) => self.discard_draft(&id, stamp, w, cx),
            Some(Panel::Remove(id, runs)) => {
                if self.ws().revisions.locked(&id) {
                    self.dismiss_panel(w, cx);
                    return self.warn("Wait for the history change to finish.", cx);
                }
                self.ws_mut().update_comparisons();
                if self.ws().removal_runs(&id) != runs || self.ws().store.get(&id).is_none() {
                    self.dismiss_panel(w, cx);
                    self.warn("The conversation changed. Check it before deleting.", cx);
                    return;
                }
                if self.remove_worktree(&id, true, w, cx) {
                    return;
                }
                let selected = self.ws().active == id;
                let exists = self.ws().store.get(&id).is_some();
                if exists && let Err(e) = self.ws_mut().store.remove(&id) {
                    self.dismiss_panel(w, cx);
                    self.warn(e, cx);
                    return;
                }
                self.ws_mut().cancel_name(&id);
                let key = format!("{}:{id}", if exists { "chat" } else { "scratch" });
                if selected {
                    self.ws_mut().active.clear();
                    self.new_chat(None, w, cx);
                }
                let ws = self.ws_mut();
                ws.drafts.set(&key, String::new(), None, millis());
                ws.views.remove(&id);
                ws.clear_work(&id, cx);
                ws.attachments.remove(&key);
                ws.uploads.remove(&key);
                ws.forget_search_result(&id);
                ws.track_limit(&id);
                self.observe_alerts(w, cx);
                self.reconcile_interviews(w, cx);
            }
            _ => return,
        }
        self.dismiss_panel(w, cx);
        self.flush(w, cx);
    }
    pub(super) fn input_box(&self, field: &Entity<InputState>, name: &'static str) -> Div {
        let p = palette();
        row()
            .w_full()
            .min_w_0()
            .min_h(control_px(37.))
            .border_1()
            .bg(rgb(p.sunken))
            .border_color(rgb(p.strong))
            .rounded(radius(8.))
            .px(zoom_px(8.))
            .child(
                Input::new(field)
                    .appearance(false)
                    .with_size(ControlSize::Size(ui_px(14.)))
                    .aria_label(name),
            )
    }
    fn line_button(
        &self,
        id: String,
        text: impl Into<SharedString>,
        glyph: &'static str,
        selected: bool,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = palette();
        let text = text.into();
        if matches!(&self.ws().panel, Some(Panel::Chat(_) | Panel::Order(_))) {
            return self.nav_menu_item(id, text, glyph, cx, run);
        }
        self.action(id, text.clone(), cx, run)
            .w_full()
            .min_h(control_px(35.))
            .py(zoom_px(5.))
            .gap(zoom_px(9.))
            .px(zoom_px(9.))
            .when(!glyph.is_empty(), |d| d.child(icon(glyph, 15., p.muted)))
            .child(label(text, 13., p.txt).flex_1().min_w_0())
            .when(selected, |d| {
                d.bg(rgba(p.active)).child(icon("check", 14., p.accent))
            })
    }
    fn position_actions(&self, mut list: Div, id: &str, cx: &Context<Self>) -> Div {
        let Some((idx, len)) = self.nav_moves(id, cx) else {
            return list;
        };
        for (enabled, step, key, text, glyph) in [
            (idx > 0, -1, "move-up", "Move up", "arrow-up"),
            (idx + 1 < len, 1, "move-down", "Move down", "arrow-down"),
        ] {
            if enabled {
                let chat = id.to_string();
                list = list.child(self.line_button(
                    key.into(),
                    text,
                    glyph,
                    false,
                    cx,
                    move |s, w, cx| s.nav_shift(&chat, step, w, cx),
                ))
            }
        }
        list
    }
    fn actions_for_chat(&self, id: &str, cx: &Context<Self>) -> Div {
        let mut list = col().w_full().gap(zoom_px(2.));
        let ws = self.ws();
        if ws.store.get(id).is_none() {
            let Some(draft) = ws.scratch_draft(&format!("scratch:{id}")) else {
                return list.child(label("Draft unavailable", 13., palette().muted));
            };
            let stamp = draft.updated_at;
            let remove = id.to_owned();
            return list.child(self.line_button(
                "discard".into(),
                "Discard draft",
                "trash",
                false,
                cx,
                move |s, w, cx| s.show_panel(Panel::Discard(remove.clone(), stamp), w, cx),
            ));
        }
        if let Some(c) = ws.store.get(id) {
            if !ws.revisions.locked(id)
                && !ws.owned_by_flow(id, cx)
                && (ws.store.is_light(id)
                    || c.messages
                        .iter()
                        .rev()
                        .any(|m| m.role == domain::Role::Assistant && !m.running()))
            {
                let target = id.to_owned();
                list = list.child(self.line_button(
                    "fork-conversation".into(),
                    "Fork conversation",
                    "git-fork",
                    false,
                    cx,
                    move |s, w, cx| {
                        s.dismiss_panel(w, cx);
                        s.fork_conversation(&target, None, w, cx)
                    },
                ));
            }
            let rename = id.to_owned();
            list = list.child(self.line_button(
                "rename".into(),
                "Rename",
                "pencil",
                false,
                cx,
                move |s, w, cx| s.show_panel(Panel::Rename(rename.clone()), w, cx),
            ));
            for (key, on, off, glyph) in [
                ("pins", "Pin", "Unpin", "pin"),
                ("snoozes", "Snooze", "Cancel snooze", "moon"),
            ] {
                if key == "snoozes" && c.running().is_some() {
                    continue;
                }
                let active = if key == "snoozes" {
                    ws.store.snooze(id, 0).is_some()
                } else {
                    ws.store
                        .meta
                        .list(key)
                        .iter()
                        .any(|v| v["conversationId"] == id)
                };
                let id = id.to_owned();
                list = list.child(self.line_button(
                    key.into(),
                    if active { off } else { on },
                    glyph,
                    false,
                    cx,
                    move |s, w, cx| s.toggle_mark(key, &id, w, cx),
                ));
            }
            let comparison = ws.repos.index.of(id);
            if comparison.is_none()
                && c.running().is_none()
                && crate::repositories::model::ChatWorktree::read(c).is_some()
            {
                let tree = id.to_owned();
                list = list.child(self.line_button(
                    "remove-tree".into(),
                    "Remove worktree",
                    "git-branch",
                    false,
                    cx,
                    move |s, w, cx| {
                        if !s.remove_worktree(&tree, false, w, cx) {
                            s.dismiss_panel(w, cx);
                            s.warn("Worktree unavailable.", cx);
                        }
                    },
                ));
            }
            if !c.archived()
                && c.running().is_none()
                && !comparison.is_some_and(|cmp| cmp.running(|member| ws.store.get(member)))
            {
                let chat = id.to_owned();
                list = list.child(self.line_button(
                    "move".into(),
                    "Move to History",
                    "archive",
                    false,
                    cx,
                    move |s, w, cx| s.archive_chat(&chat, false, w, cx),
                ));
            }
        }
        list = self.position_actions(list, id, cx);
        let remove = id.to_owned();
        list.child(self.line_button(
            "delete".into(),
            "Delete",
            "trash",
            false,
            cx,
            move |s, w, cx| {
                s.show_panel(
                    Panel::Remove(remove.clone(), s.ws().removal_runs(&remove)),
                    w,
                    cx,
                )
            },
        ))
    }
    pub(super) fn choose_model(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.settings().model == id || ws.repos.locked(&ws.active) {
            return;
        }
        if let Some(settings) = domain::catalog::select(
            ws.settings(),
            ws.model_list(),
            id,
            &ws.store.meta.preferences,
            ws.workflow_mode(),
        ) {
            self.update_settings(settings, false, w, cx);
        }
    }
    pub(super) fn workspace_panel(
        &self,
        panel: &Panel,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let p = palette();
        let save = || {
            row()
                .w_full()
                .justify_end()
                .gap(zoom_px(6.))
                .child(self.pill("save-panel", "Save", true, cx, Self::accept_panel))
        };
        let editor = |name| {
            col()
                .w_full()
                .gap(zoom_px(12.))
                .child(label(name, 12., p.muted))
                .child(self.input_box(&ws.field, name))
                .child(save())
        };
        if matches!(panel, Panel::Chat(_) | Panel::Order(_)) {
            self.nav_menu_actions();
        }
        let (heading, content, wide) =
            match panel {
                Panel::Account(id) => ("Manage account", self.account_details(id, cx), 448.),
                Panel::Detached(_) => ("Manage account", self.account_details("", cx), 448.),
                Panel::Computer => ("Manage computer", self.manage_computer(cx), 432.),
                Panel::Add(provider, env) => (
                    "Add account",
                    self.add_account_panel(*provider, env, cx),
                    396.,
                ),
                Panel::SignIn(id) => ("Sign in", self.sign_in_view(id, cx), 440.),
                Panel::Administration => self.administration_panel(cx),
                Panel::Configure => ("Chat instructions", self.chat_instructions(cx), 540.),
                Panel::Order(key) => ("Move", self.position_actions(col().w_full(), key, cx), 238.),
                Panel::Chat(id) => (
                    if ws.store.get(id).is_some() {
                        "Conversation"
                    } else {
                        "Unsent draft"
                    },
                    self.actions_for_chat(id, cx),
                    276.,
                ),
                Panel::Discard(id, _) => (
                    "Discard draft?",
                    col()
                        .gap(zoom_px(18.))
                        .child(label(
                            ws.scratch_draft(&format!("scratch:{id}")).map_or_else(
                                || "Draft unavailable".to_owned(),
                                |d| ws.scratch_title(d),
                            ),
                            13.,
                            p.sub,
                        ))
                        .child(
                            row()
                                .justify_end()
                                .gap(zoom_px(6.))
                                .child(
                                    self.pill("cancel", "Cancel", false, cx, Self::dismiss_panel)
                                        .track_focus(&ws.dialog_focus.cancel),
                                )
                                .child(
                                    self.pill("confirm", "Discard", false, cx, Self::accept_panel)
                                        .bg(rgb(p.alert)),
                                ),
                        ),
                    360.,
                ),
                Panel::Rename(_) => ("Rename conversation", editor("Title"), 424.),
                Panel::Remove(_, runs) => (
                    if runs.is_empty() {
                        "Delete conversation?"
                    } else {
                        "Delete comparison and all runs?"
                    },
                    col()
                        .gap(zoom_px(18.))
                        .when(!runs.is_empty(), |c| {
                            c.child(col().w_full().gap(zoom_px(5.)).children(
                                runs.iter().map(|(_, name)| label(name.clone(), 13., p.txt)),
                            ))
                        })
                        .child(label("This cannot be undone.", 13., p.sub))
                        .child(
                            row()
                                .justify_end()
                                .gap(zoom_px(6.))
                                .child(
                                    self.pill("cancel", "Cancel", false, cx, Self::dismiss_panel)
                                        .track_focus(&ws.dialog_focus.cancel),
                                )
                                .child(
                                    self.pill("confirm", "Delete", false, cx, Self::accept_panel)
                                        .bg(rgb(p.alert)),
                                ),
                        ),
                    360.,
                ),
                Panel::Effort => return self.reasoning_popover(cx),
                Panel::Templates => return self.template_dialog(width, height, cx),
                Panel::Usage => ("Usage", self.usage_panel(cx), 614.),
                Panel::ResetCredit { id, token, .. } => (
                    "Use one reset credit?",
                    self.credit_panel(id, token, cx),
                    406.,
                ),
                Panel::Relay => self.relay_panel(cx),
                Panel::Folder => return self.folder_dialog(width, height, cx),
                Panel::Question(id) => ("Questions", self.expanded_form(id), 620.),
                #[cfg(not(target_family = "wasm"))]
                Panel::Transfer => (self.transfer_title(), self.transfer_view(cx), 456.),
            };
        if matches!(panel, Panel::Chat(_) | Panel::Order(_)) {
            return self.nav_menu(heading, content, width, height, cx);
        }
        let card = col()
            .when_some(ws.inspect.clone(), |d, probe| {
                // A probe inside the scrolling column moves with the form.
                // Sample its viewport from the stationary dialog instead.
                d.on_children_prepainted(move |bounds, _, _| {
                    if let Some(viewport) = bounds.last() {
                        probe.record("panel-scroll".into(), *viewport);
                    }
                })
            })
            .id("workspace-dialog")
            .role(
                if matches!(
                    panel,
                    Panel::Discard(..) | Panel::Remove(..) | Panel::ResetCredit { .. }
                ) {
                    Role::AlertDialog
                } else {
                    Role::Dialog
                },
            )
            .aria_label(heading)
            .when(matches!(panel, Panel::Remove(..)), |card| {
                card.aria_description("This cannot be undone.")
            })
            .relative()
            .occlude()
            .w(px((width - 24.).min(f32::from(ui_px(wide))).max(1.)))
            .max_h(px((height - 24.).min(height * 0.9).max(1.)))
            .bg(rgb(p.overlay))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow(modal_shadows())
            .rounded(radius(16.))
            .p(zoom_px(if touch_controls() { 16. } else { 20. }))
            .gap(zoom_px(14.))
            .overflow_hidden()
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .pl(zoom_px(4.))
                    .child(title(heading, 18., p.txt).min_w_0())
                    .child(fill_space())
                    .child(
                        self.symbol("close-panel", "Close", "x", cx, Self::dismiss_panel)
                            .track_focus(&ws.dialog_focus.close),
                    ),
            )
            .child(
                col()
                    .id("panel-scroll")
                    .relative()
                    .when_some(ws.instructions.scroll(), |d, h| d.track_scroll(h))
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(content),
            );
        center()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("dismiss-panel")
                    .absolute()
                    .inset_0()
                    .bg(rgba(token_rgba("backdrop")))
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_panel(w, cx))),
            )
            .child(ws.dialog_focus.enclose("workspace-dialog", card))
    }
}
