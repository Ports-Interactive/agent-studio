use super::*;
use binding::Start;
use studio_workflow::{PRESETS, preset_definition};

/// Mounted inside the ordinary chat's toolbar. Its popover remains reachable
/// even when the workflow canvas itself is unmounted.
pub(super) struct Convert {
    pub(super) marks: super::probe::Marks,
    menu: Option<Menu<Kind>>,
    chat: Option<Arc<Chat>>,
}
pub(super) struct ConvertTo {
    pub chat: Arc<Chat>,
    pub kind: Kind,
}
impl EventEmitter<ConvertTo> for Convert {}
impl Convert {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self {
            marks: super::probe::Marks::default(),
            menu: None,
            chat: None,
        }
    }
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.chat = None;
        cx.notify()
    }
    fn show(
        &mut self,
        chat: Arc<Chat>,
        dynamic: bool,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat = Some(chat);
        let mut items = vec![Item::new("Static", "workflow", Kind::Static)];
        if dynamic {
            items.push(Item::new("Dynamic", "target", Kind::Dynamic))
        }
        self.menu = Some(Menu::new(at, items, w, cx));
        cx.notify()
    }
}
impl Render for Convert {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(menu) = &self.menu else {
            return div().absolute().into_any_element();
        };
        menu.draw(
            "Make a workflow",
            &self.marks,
            |s, choice, _, cx| {
                let chat = s.chat.take();
                s.dismiss(cx);
                if let Some(kind) = choice
                    && let Some(chat) = chat
                {
                    cx.emit(ConvertTo { kind, chat })
                }
            },
            w,
            cx,
        )
    }
}
pub fn conversion(view: &Entity<Workflows>, chat: &Arc<Chat>, cx: &App) -> Option<Stateful<Div>> {
    let state = view.read(cx);
    if !state.available()
        || state.chat_role(&chat.id).is_some_and(|r| r.owned)
        || state.catalog.chats.get(&chat.id).is_some_and(|c| c.hidden)
        || !matches!(
            chat.settings.provider,
            studio_domain::Provider::Claude | studio_domain::Provider::Codex
        )
    {
        return None;
    }
    let menu = state.conversion.clone();
    let button = glyph_button("convert-flow", "Make a workflow", "workflow")
        .children(state.marks.at("convert"))
        .child(menu.clone());
    if chat.running().is_some() || state.binding() {
        return Some(inert(button));
    }
    let local = state.catalog.local_connection(&chat.settings);
    let chat = chat.clone();
    Some(button.on_click(move |e, w, cx| {
        menu.update(cx, |m, cx| m.show(chat.clone(), local, e.position(), w, cx));
        cx.stop_propagation()
    }))
}
pub fn driver_button(view: &Entity<Workflows>, cx: &App) -> Option<Stateful<Div>> {
    let s = view.read(cx);
    if s.page.scratch != Some(Kind::Dynamic) {
        return None;
    }
    let weak = view.downgrade();
    let current = s
        .page
        .driver
        .clone()
        .unwrap_or_else(|| s.catalog.driver_for(None));
    let machine = s.catalog.computer_name(&current.preferred);
    let name = if machine.is_empty() {
        "Runs on".into()
    } else {
        format!("Runs on {machine}")
    };
    Some(
        command("mission-driver", name.clone(), ButtonKind::Quiet)
            .h(controls::button_height())
            .gap(zoom_px(6.))
            .px(zoom_px(6.))
            .child(icon("laptop", 15., palette().sub))
            .when(!touch_controls(), |d| {
                d.child(
                    label(name, 13., palette().sub)
                        .max_w(ui_px(175.))
                        .truncate(),
                )
            })
            .on_click(move |_, w, cx| {
                let _ = weak.update(cx, |s, cx| {
                    s.dialog(Dialog::DraftDriver(current.clone()), w, cx)
                });
                cx.stop_propagation()
            }),
    )
}
pub fn welcome(view: &Entity<Workflows>, cx: &App) -> Div {
    let s = view.read(cx);
    let mode = s.page.scratch.unwrap_or(Kind::Static);
    let p = palette();
    let title_text = if !s.page.root.is_empty() {
        "What should change?"
    } else if mode == Kind::Dynamic {
        "What’s the goal?"
    } else {
        "What should it do?"
    };
    let welcome = col()
        .w_full()
        .items_center()
        .gap(zoom_px(16.))
        .child(title(title_text, 25., p.txt));
    if !s.page.root.is_empty() {
        return welcome;
    }
    let mut kinds = row()
        .id("new-workflow-kind")
        .role(Role::RadioGroup)
        .aria_label("Create")
        .rounded(radius(10.))
        .p(zoom_px(3.))
        .bg(rgb(p.layer))
        .border_1()
        .border_color(rgb(p.line));
    for (i, kind) in [Kind::Static, Kind::Dynamic].into_iter().enumerate() {
        let weak = view.downgrade();
        let arrow = weak.clone();
        let active = kind == mode;
        let tint = if active { p.txt } else { p.muted };
        kinds = kinds.child(
            command(("kind", i), kind.label(), ButtonKind::Quiet)
                .children(s.marks.item("kind", i))
                .track_focus(&s.welcome_focus[i])
                .role(Role::RadioButton)
                .tab_stop(active)
                .aria_toggled(if active {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .px(zoom_px(14.))
                .gap(zoom_px(7.))
                .min_h(controls::button_height())
                .when(active, |d| d.bg(rgb(p.fill)).shadow_sm())
                .child(icon(kind.icon(), 15., tint))
                .child(label(kind.label(), 13., tint).font_weight(FontWeight::MEDIUM))
                .on_click(move |_, w, cx| {
                    let _ = weak.update(cx, |s, cx| s.change_kind(kind, w, cx));
                })
                .on_key_down(move |event, w, cx| {
                    if matches!(
                        event.keystroke.key.as_str(),
                        "left" | "right" | "up" | "down"
                    ) {
                        let next = if kind == Kind::Static {
                            Kind::Dynamic
                        } else {
                            Kind::Static
                        };
                        let _ = arrow.update(cx, |s, cx| s.change_kind(next, w, cx));
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                }),
        );
    }
    welcome.child(kinds).when(mode == Kind::Static, |d| {
        let mut presets = center()
            .flex_wrap()
            .gap(zoom_px(8.))
            .id("workflow-presets")
            .role(Role::Group)
            .aria_label("Start from");
        for (i, &(id, name)) in PRESETS.iter().enumerate() {
            let weak = view.downgrade();
            presets = presets.child(
                command(
                    SharedString::from(format!("preset-{id}")),
                    name,
                    ButtonKind::Secondary,
                )
                .px(zoom_px(10.))
                .min_h(controls::button_height())
                .gap(zoom_px(7.))
                .children(s.marks.item("preset", i))
                .child(icon("git-pull-request", 14., p.sub))
                .child(name)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |s, cx| s.preset(id, cx));
                }),
            );
        }
        d.child(presets)
    })
}
impl Workflows {
    pub fn new_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.draft(self.preferred_kind(), w, cx)
    }
    pub fn draft(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        self.restore_draft(&kind.scratch(None), w, cx);
        self.create_scratch(kind, None, cx);
    }
    fn create_scratch(&self, kind: Kind, owner: Option<&str>, cx: &mut Context<Self>) {
        cx.emit(Event::NewChat {
            settings: self.preferred_settings(),
            workflow: kind.scratch(owner),
        });
    }
    pub fn restore_draft(&mut self, value: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let owner = value["id"].as_str().unwrap_or_default();
        let kind = if owner.is_empty() {
            Kind::of(labels::string(&value["mode"]))
        } else {
            Kind::Static
        };
        if !owner.is_empty() {
            self.navigate(owner, true, w, cx);
        } else {
            self.leave(cx);
            self.page = Page {
                visible: true,
                chat_open: true,
                account: self.preferred_settings().connection_id,
                ..Default::default()
            };
        }
        self.page.scratch = Some(kind);
        self.page.chat_open = true;
        self.page.driver = value
            .get("driver")
            .and_then(|d| serde_json::from_value(d.clone()).ok());
        self.refresh_sidebar(cx);
        self.redraw(true, cx);
        cx.notify();
    }
    fn change_kind(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        if !self.is_draft() || self.binding() {
            return;
        }
        self.page.scratch = Some(kind);
        self.prefs.set_mode(kind.mode());
        self.save_preferences(cx);
        self.welcome_focus[usize::from(kind == Kind::Dynamic)].focus(w, cx);
        self.redraw(true, cx);
        cx.emit(Event::DraftChanged(kind.scratch(None)));
        cx.notify();
    }
    fn preset(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.binding()
            || self
                .pending
                .values()
                .flatten()
                .any(|op| matches!(op, Pending::Preset))
        {
            return;
        }
        match preset_definition(
            name,
            binding::actor(&self.catalog.here),
            millis(),
            self.catalog.timezone(),
        ) {
            Ok(body) => {
                let id = new_id();
                self.issue(
                    id.clone(),
                    WorkflowAction::Save {
                        id,
                        expected: None,
                        base: None,
                        body: Box::new(body),
                    },
                    Pending::Preset,
                    cx,
                );
            }
            Err(error) => cx.emit(Event::Flash(error)),
        }
    }
    pub fn open(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id.is_empty() {
            return;
        }
        self.navigate(id, false, w, cx);
        self.show(cx)
    }
    pub(super) fn navigate(
        &mut self,
        id: &str,
        keep_chat: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = self
            .summary(id)
            .map(|s| registry::root(&self.registry.index, s));
        let root = owner.map_or(id, |s| s.id.as_str()).to_owned();
        let own = owner
            .filter(|s| s.parent.is_none())
            .and_then(|s| s.chat.clone());
        let expanded = owner.is_some_and(|s| dynamic(s) && s.parent.is_none());
        let preserve = keep_chat && self.page.root == root;
        let chat_open = if preserve {
            self.page.chat_open
        } else {
            expanded && own.is_some()
        };
        let chat = if preserve {
            self.page.chat.clone().or(own)
        } else {
            own
        };
        self.leave(cx);
        self.page = Page {
            visible: true,
            root,
            id: id.into(),
            chat,
            chat_open,
            ..Default::default()
        };
        self.refresh_sidebar(cx);
        self.watch(cx);
        self.restore_opened(w, cx);
        self.update_runs(cx);
        if self.drafts.contains_key(id) {
            self.redraw(true, cx)
        }
        cx.notify()
    }
    /// When the current reply's toolbar opens a worker, keep the graph and
    /// return target adjacent to the chat. Do not emit OpenChat recursively.
    pub fn show_chat(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(role) = self.chat_role(id).filter(|r| r.owned).cloned() else {
            return false;
        };
        let target = role.run_id.as_deref().unwrap_or(&role.document_id);
        if self.page.root != role.document_id
            || !self.page.visible
            || role.read_only && self.page.id != target
        {
            self.navigate(target, true, w, cx);
        }
        self.page.chat = Some(id.into());
        self.page.chat_open = true;
        self.page.scratch = None;
        cx.notify();
        true
    }
    pub fn toggle_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_draft() {
            return;
        }
        if !self.page.chat_open {
            let root = self.page.root.clone();
            if let Some(chat) = self.summary(&root).and_then(|s| s.chat.clone()) {
                self.page.chat = Some(chat.clone());
                cx.emit(Event::OpenChat(chat))
            } else if self.summary(&root).is_some_and(|s| s.kind == "definition") {
                self.page.scratch = Some(Kind::Static);
                self.create_scratch(Kind::Static, Some(&root), cx);
            } else {
                return;
            }
        }
        self.page.chat_open = !self.page.chat_open;
        self.show(cx);
        let _ = w;
        cx.notify()
    }
    pub(super) fn show(&self, cx: &mut Context<Self>) {
        cx.emit(Event::Show {
            document_id: self.page.root.clone(),
            run_id: self.run_id().map(str::to_owned),
            conversation_id: self.page.chat.clone(),
            open_chat: self.page.chat_open,
        });
    }
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        self.page.visible = false;
        self.data = None;
        self.playback.hide(cx);
        self.playback = Playback::default();
        self.needed.clear();
        self.chats.clear();
        self.issues.clear();
        self.decoding.clear();
        self.revisions.clear();
        self.error.clear();
        self.run_after_save = None;
        self.fields.dismiss(cx);
        self.modal_fields.dismiss(cx);
        self.fields = Fields::default();
        self.modal_fields = Fields::default();
        self.modal = None;
        self.modal_busy = None;
        self.return_focus = None;
        self.scroll = ScrollHandle::new();
        self.size.drag = None;
        self.list.update(cx, |p, cx| p.dismiss(cx));
        self.surface.update(cx, |s, cx| s.clear(cx));
        self.conversion.update(cx, |s, cx| s.dismiss(cx));
        self.drafts.retain(|_, d| d.dirty || d.saving());
    }
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.leave(cx);
        self.watch(cx);
        cx.notify()
    }
    pub fn binding(&self) -> bool {
        !self.waiting_assistant.is_empty()
            || self
                .pending
                .values()
                .flatten()
                .any(|p| matches!(p, Pending::Bind(_)))
    }
    pub fn convert(
        &mut self,
        kind: Kind,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if self.chat_role(&chat.id).is_some_and(|r| r.owned) {
            return Err("This chat belongs to a workflow.".into());
        }
        self.begin_binding(
            Start {
                kind,
                text: "",
                settings: &chat.settings,
                location: chat.location.as_ref(),
                driver: self.catalog.driver_for(None),
                converting: Some(chat),
                existing: None,
            },
            cx,
        )
    }
    pub fn bind(
        &mut self,
        text: &str,
        settings: &Settings,
        location: Option<&Location>,
        existing: Option<&Chat>,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let kind = self
            .page
            .scratch
            .ok_or("This workflow already has a chat.")?;
        if let Some(chat) = existing {
            return self.convert(kind, chat, cx);
        }
        if !self.page.root.is_empty() {
            let id = self.page.root.clone();
            let def = self.drafts.get(&id).ok_or("Loading workflow…")?;
            let (_, binding) = Start {
                kind,
                text,
                settings,
                location,
                driver: self.catalog.driver_for(None),
                converting: None,
                existing: Some((&id, def.revision, &def.body)),
            }
            .prepare(&self.catalog, millis())?;
            if self.binding() {
                return Err("Creating workflow…".into());
            }
            self.waiting_assistant.insert(id.clone(), binding);
            self.save(&id, cx);
            return Ok(id);
        }
        self.begin_binding(
            Start {
                kind,
                text,
                settings,
                location,
                driver: self
                    .page
                    .driver
                    .clone()
                    .unwrap_or_else(|| self.catalog.driver_for(None)),
                converting: None,
                existing: None,
            },
            cx,
        )
    }
    fn begin_binding(
        &mut self,
        start: Start<'_>,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if self.binding() {
            return Err("Creating workflow…".into());
        }
        if !self.available() {
            return Err("Workflows are unavailable.".into());
        }
        let kind = start.kind;
        let (action, binding) = start.prepare(&self.catalog, millis())?;
        self.prefs.set_mode(kind.mode());
        self.save_preferences(cx);
        let id = binding.document_id.clone();
        self.issue(id.clone(), action, Pending::Bind(binding), cx);
        Ok(id)
    }
}
