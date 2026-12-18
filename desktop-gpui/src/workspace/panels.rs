use super::composer::capital;
use super::*;

mod connections;
mod folder;

impl Studio {
    pub(super) fn dismiss_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
            Some(Panel::Remove(id)) => {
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
                ws.attachments.remove(&key);
                ws.search_results.retain(|s| s != &id);
                self.reconcile_interviews(w, cx);
            }
            _ => return,
        }
        self.dismiss_panel(w, cx);
        self.flush(w, cx);
    }
    fn toggle_mark(&mut self, key: &str, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if let Some(chat) = ws.store.get(id) {
            let mut items = ws.store.meta.list(key).to_vec();
            if items.iter().any(|v| v["conversationId"] == id) {
                items.retain(|v| v["conversationId"] != id);
            } else {
                let mut item = json!({"conversationId":id,"at":domain::iso(millis())});
                if key == "snoozes"
                    && let Some(m) = chat.messages.last()
                {
                    item["lastMessageId"] = json!(m.id);
                }
                items.push(item);
            }
            ws.store
                .meta_mut()
                .extra
                .insert(key.into(), Value::Array(items));
        }
        self.dismiss_panel(w, cx);
        self.flush(w, cx);
    }
    fn move_chat(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.ws_mut().store.edit(id) {
            let archived = !c.archived();
            c.extra.insert("archived".into(), json!(archived));
            self.history = archived;
            self.observe_alerts(w, cx);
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
    fn actions_for_chat(&self, id: &str, cx: &Context<Self>) -> Div {
        let mut list = col().w_full().gap(zoom_px(2.));
        let ws = self.ws();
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
                ("snoozes", "Snooze", "Unsnooze", "moon"),
            ] {
                let active = ws
                    .store
                    .meta
                    .list(key)
                    .iter()
                    .any(|v| v["conversationId"] == id);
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
            let chat = id.to_owned();
            list = list.child(self.line_button(
                "move".into(),
                if c.archived() {
                    "Move to Active"
                } else {
                    "Move to History"
                },
                "archive",
                false,
                cx,
                move |s, w, cx| s.move_chat(&chat, w, cx),
            ));
        }
        let remove = id.to_owned();
        list.child(self.line_button(
            "delete".into(),
            "Delete",
            "trash-2",
            false,
            cx,
            move |s, w, cx| s.show_panel(Panel::Remove(remove.clone()), w, cx),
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
    fn effort_options(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let settings = ws.settings();
        let mut choices = ws.effort_list();
        if ws.model().is_some_and(|v| v["persistent"] == true) || settings.flag("persistent") {
            choices.push("persistent".into());
        }
        let mut options = col().w_full().gap(zoom_px(2.));
        for name in choices {
            let persistent = name == "persistent";
            let selected = if settings.flag("persistent") {
                persistent
            } else {
                settings.reasoning == name
            };
            options = options.child(self.line_button(
                format!("level-{name}"),
                capital(&name),
                if persistent { "infinity" } else { "brain" },
                selected,
                cx,
                move |s, w, cx| {
                    let mut settings = s.ws().settings().clone();
                    if persistent {
                        settings.extra.insert("persistent".into(), json!(true));
                    } else {
                        settings.extra.remove("persistent");
                        settings.reasoning = name.clone();
                    }
                    s.update_settings(settings, false, w, cx);
                    s.dismiss_panel(w, cx);
                },
            ));
        }
        options
    }
    fn template_options(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let mut list = col().w_full().gap(zoom_px(6.));
        for template in ws.store.meta.list("inputTemplates") {
            let Some(body) = template["body"].as_str().map(str::to_owned) else {
                continue;
            };
            let name = template["name"].as_str().unwrap_or_default().to_owned();
            list = list.child(self.line_button(
                format!("template-{}", template["id"]),
                name,
                "file-text",
                false,
                cx,
                move |s, w, cx| {
                    let mut value = s.compose.read(cx).value().to_string();
                    if !value.is_empty() {
                        value.push('\n');
                    }
                    value += &body;
                    s.dismiss_panel(w, cx);
                    s.set_composer(value, w, cx);
                    s.capture_draft(cx);
                    s.flush(w, cx);
                },
            ));
        }
        if ws.store.meta.list("inputTemplates").is_empty() {
            list = list.child(label("No templates.", 13., palette().muted));
        }
        list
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
            Panel::Chat(id) => ("Conversation", self.actions_for_chat(id, cx), 276.),
            Panel::Rename(_) => ("Rename conversation", editor("Title"), 424.),
            Panel::Remove(_) => (
                "Delete conversation?",
                col()
                    .gap(zoom_px(18.))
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
            Panel::Effort => ("Reasoning", self.effort_options(cx), 288.),
            Panel::Templates => ("Templates", self.template_options(cx), 424.),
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
