use super::*;

mod connections;
mod folder;

impl Studio {
    pub(super) fn dismiss_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.leaving_templates() {
            return;
        }
        if self.ws().panel == Some(Panel::Effort) {
            self.close_reasoning(w, cx);
            return;
        }
        if matches!(
            self.ws_mut().panel.take(),
            Some(Panel::SignIn(_) | Panel::Relay)
        ) {
            self.discard_secret(w, cx);
        }
        if self.ws().page == Page::Chats {
            self.focus(w, cx);
        } else {
            self.overlay_focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn show_panel(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let initial = match &panel {
            Panel::Rename(id) => ws.store.get(id).map(|c| c.title.clone()),
            Panel::Add(_) => Some(String::new()),
            Panel::Account(id) => ws.store.meta.fleet.owner(id).map(|a| a.name.clone()),
            Panel::Configure => Some(ws.settings().instructions.clone()),
            Panel::Relay => Some(ws.relay_origin()),
            Panel::Folder => Some(String::new()),
            _ => None,
        };
        self.stop_scroll();
        self.overlay_focus.focus(w, cx);
        self.ws_mut().panel = Some(panel.clone());
        if let Some(initial) = initial {
            self.ws().field.update(cx, |f, cx| {
                f.set_value(initial, w, cx);
                f.focus(w, cx);
            });
        }
        match panel {
            Panel::Folder if self.ws().selected().is_none() => {
                let path = self
                    .ws()
                    .location()
                    .map(|l| l.path.clone())
                    .unwrap_or_default();
                self.browse(path, w, cx);
            }
            Panel::Accounts => self.refresh_accounts(w, cx),
            Panel::Usage => self.refresh_readings(false, w, cx),
            Panel::Effort => self.open_reasoning(w, cx),
            Panel::Templates => self.open_templates(w, cx),
            Panel::Models if self.ws().model_list().is_empty() => {
                self.account_info(self.ws().connection().to_owned(), w, cx)
            }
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
            }
            Some(Panel::Configure) => {
                let mut settings = self.ws().settings().clone();
                settings.instructions = value;
                self.update_settings(settings, false, w, cx);
            }
            Some(Panel::Account(id)) if !value.trim().is_empty() => {
                let Some(connection) = self.ws().store.meta.fleet.connection(&id) else {
                    return;
                };
                let id = connection.account_id.clone();
                if let Some(account) = self
                    .ws_mut()
                    .store
                    .meta_mut()
                    .fleet
                    .accounts
                    .iter_mut()
                    .find(|a| a.id == id)
                {
                    account.name = value.trim().into();
                }
            }
            Some(Panel::Add(provider)) if !value.trim().is_empty() => {
                return self.add_account(value, provider, false, w, cx);
            }
            Some(Panel::SignIn(id)) => return self.sign_in_code(id, w, cx),
            Some(Panel::Folder) => return self.open_folder_value(value, w, cx),
            Some(Panel::Discard(id, stamp)) => self.discard_draft(&id, stamp, w, cx),
            Some(Panel::Remove(id, runs)) => {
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
                ws.search_results.retain(|s| s != &id);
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
    fn model_options(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let settings = ws.settings();
        let mut options = col().w_full().gap(zoom_px(2.));
        for model in std::iter::once(&Value::Null).chain(ws.model_list()) {
            let id = model["id"].as_str().unwrap_or_default().to_owned();
            let name = model["name"].as_str().unwrap_or("CLI default").to_owned();
            let default = model["defaultReasoning"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let fast = model["fastMode"] == true;
            let persistent = model["persistent"] == true;
            options = options.child(self.line_button(
                format!("model-{id}"),
                name,
                "",
                settings.model == id,
                cx,
                move |s, w, cx| {
                    let mut settings = s.ws().settings().clone();
                    if settings.model != id {
                        settings.model = id.clone();
                        settings.reasoning = s.ws().store.meta.preferences["reasoningByProvider"]
                            [settings.provider.id()][&id]
                            .as_str()
                            .unwrap_or(&default)
                            .to_owned();
                        if !fast {
                            settings.extra.remove("fastMode");
                        }
                        if !persistent {
                            settings.extra.remove("persistent");
                        }
                        s.update_settings(settings, false, w, cx);
                    }
                    s.dismiss_panel(w, cx);
                },
            ));
        }
        options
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
        let (heading, content, wide) = match panel {
            Panel::Accounts => ("Agent", self.account_options(false, cx), 400.),
            Panel::Computers => ("Computer", self.account_options(true, cx), 400.),
            Panel::Account(id) => (
                "Manage account",
                self.account_details(id, cx).child(save()),
                448.,
            ),
            Panel::Add(provider) => (
                "Add account",
                col()
                    .gap(zoom_px(12.))
                    .child(title(provider.name(), 14., p.txt))
                    .child(self.input_box(&ws.field, "Account name"))
                    .child(row().justify_end().child(self.pill(
                        "add-account",
                        "Add account",
                        true,
                        cx,
                        Self::accept_panel,
                    ))),
                380.,
            ),
            Panel::SignIn(id) => ("Sign in", self.sign_in_view(id, cx), 440.),
            Panel::Configure => ("Chat settings", editor("Instructions"), 540.),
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
                            .child(self.pill("cancel", "Cancel", false, cx, Self::dismiss_panel))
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
                        c.child(
                            col().w_full().gap(zoom_px(5.)).children(
                                runs.iter().map(|(_, name)| label(name.clone(), 13., p.txt)),
                            ),
                        )
                    })
                    .child(label("This cannot be undone.", 13., p.sub))
                    .child(
                        row()
                            .justify_end()
                            .gap(zoom_px(6.))
                            .child(self.pill("cancel", "Cancel", false, cx, Self::dismiss_panel))
                            .child(
                                self.pill("confirm", "Delete", false, cx, Self::accept_panel)
                                    .bg(rgb(p.alert)),
                            ),
                    ),
                360.,
            ),
            Panel::Models => ("Model", self.model_options(cx), 360.),
            Panel::Effort => return self.reasoning_popover(cx),
            Panel::Templates => return self.template_dialog(width, height, cx),
            Panel::Usage => ("Usage", self.usage_panel(cx), 614.),
            Panel::Relay => ("Workspace", self.relay_panel(cx), 460.),
            Panel::Resources => {
                #[cfg(not(target_family = "wasm"))]
                let details = self.resource_details();
                #[cfg(target_family = "wasm")]
                let details = label("Desktop only.", 13., p.muted);
                ("Resources", details, 540.)
            }
            Panel::Folder => ("Choose a folder", self.folder_view(width, cx), 794.),
            Panel::Question(id) => ("Questions", self.expanded_form(id), 620.),
        };
        let manage = matches!(panel, Panel::Folder);
        let card = col()
            .relative()
            .occlude()
            .w(px((width - 22.).min(f32::from(ui_px(wide))).max(1.)))
            .max_h(px((height - 32.).max(1.)))
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_xl()
            .rounded(radius(14.))
            .p(zoom_px(14.))
            .gap(zoom_px(10.))
            .overflow_hidden()
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .pl(zoom_px(4.))
                    .child(title(heading, 15., p.txt))
                    .child(fill_space())
                    .child(self.symbol("close-panel", "Close", "x", cx, Self::dismiss_panel)),
            )
            .child(
                col()
                    .id("panel-scroll")
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .when(manage, |d| d.h(px((height - 134.).clamp(120., 540.))))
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
                    .bg(rgba(0x00000085))
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_panel(w, cx))),
            )
            .child(card)
    }
}
