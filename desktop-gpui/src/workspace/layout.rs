use super::*;

impl Studio {
    pub(crate) fn workspace_settings_open(&self) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|ws| ws.page == Page::Settings && ws.panel.is_none())
    }
    pub(super) fn action(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = palette();
        self.action_base(id, name, cx, run)
            .hover(move |d| d.bg(rgba(p.hover)))
    }
    // GPUI accepts one hover style per element, including in debug profiles.
    pub(super) fn action_base(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = palette();
        let name = name.into();
        let id = id.into();
        row()
            .id(id.clone())
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(id))
            })
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .focus_visible(crate::controls::focus_ring)
            .cursor_pointer()
            .flex_none()
            .rounded(radius(7.))
            .active(move |d| d.bg(rgba(p.active)))
            .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                cx.stop_propagation();
                run(s, w, cx);
                cx.notify();
            }))
    }
    pub(super) fn symbol(
        &self,
        id: impl Into<SharedString>,
        name: &'static str,
        glyph: &'static str,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.action(id, name, cx, run)
            .size(control_px(32.))
            .justify_center()
            .child(crate::controls::press_icon(glyph, 16., palette().muted))
            .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
    }
    pub(super) fn pill(
        &self,
        id: impl Into<SharedString>,
        name: &'static str,
        strong: bool,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = palette();
        self.action_base(id, name, cx, run)
            .active_text_scale(0.97)
            .h(control_px(32.))
            .px(control_px(12.))
            .justify_center()
            .bg(rgb(if strong { p.accent } else { p.fill }))
            .hover(move |d| d.bg(rgb(if strong { p.accent_strong } else { p.strong })))
            .child(title(name, 12., if strong { p.accent_fg } else { p.txt }))
    }
    pub(super) fn visit(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        let previous = self.ws().page;
        if previous == Page::Chats && self.ws().screen_open() {
            self.escape_document(w, cx);
        }
        if page != previous || self.ws().time_overlay() {
            self.exit_reports(w, cx)
        }
        if page != previous && previous == Page::Chats {
            self.ws_mut().pending_submit = None;
            self.hide_interviews(cx);
        }
        if previous == Page::Settings && page != previous {
            self.leave_appearance(cx);
            self.ws_mut().reset_administration();
        }
        self.capture_draft(cx);
        if page != Page::Connections {
            self.ws_mut().connection_focus.clear();
        }
        self.ws_mut().page = page;
        self.read_alerts(false, w, cx);
        if page == Page::Settings {
            self.refresh_alert_settings(true, w, cx);
            self.sync_instruction_fields(w, cx);
            self.open_about(cx);
            #[cfg(not(target_family = "wasm"))]
            self.read_app_updates(w, cx);
            #[cfg(not(target_family = "wasm"))]
            self.read_cli_updates(w, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        self.window_heartbeat(w);
        self.ws_mut().instructions.close();
        self.ws_mut().panel = None;
        self.drawer = false;
        self.stop_scroll();
        self.flush(w, cx);
        match page {
            Page::Chats => self.focus(w, cx),
            Page::Connections => {
                self.overlay_focus.focus(w, cx);
                self.refresh_accounts(w, cx);
            }
            Page::Cost => self.show_costs(w, cx),
            Page::Settings => self.enter_appearance(w, cx),
        }
        cx.notify();
    }
    // This tier is only for the shortest zoomed desktop windows. Keep
    // the full 32px targets in both rows and the border below the second.
    pub(in crate::workspace) fn low_window(w: &Window) -> bool {
        Self::short_desktop(w) && w.fully_visible_bounds().size.height < zoom_px(230.)
    }
    pub(in crate::workspace) fn bar_height(w: &Window) -> Pixels {
        zoom_px(if Self::low_window(w) {
            32.
        } else if Self::drawer_layout(w) {
            48.
        } else {
            44.
        })
    }
    pub(in crate::workspace) fn chat_bar_height(w: &Window) -> Pixels {
        control_px(if Self::low_window(w) {
            33.
        } else if Self::composer_phone(w) {
            56.
        } else {
            48.
        })
    }
    /// Between the phone drawer and the 761px card layout the sidebar
    /// is pinned and an ordinary conversation fills the rest of the window.
    pub(in crate::workspace) fn unframed_chat(w: &Window) -> bool {
        let width = f32::from(w.fully_visible_bounds().size.width) / zoom();
        width > 650. && width < 761.
    }
    pub(super) fn toggle_nav(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if Self::drawer_layout(w) {
            self.set_drawer(!self.drawer, w, cx);
        } else {
            self.collapsed = !self.collapsed;
        }
        cx.notify();
    }
    pub(crate) fn workspace_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        if self.transcript_layer().is_some() {
            return;
        }
        if self.ws().revisions.view.read(cx).visible() {
            if k.key == "escape" {
                self.ws().revisions.view.update(cx, |v, cx| v.dismiss(cx));
                w.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if self.capacity_open(cx) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if k.modifiers.control
            && k.key == "r"
            && !k.modifiers.shift
            && !k.modifiers.alt
            && let Some(host) = self.ws().native.as_ref()
        {
            host.window.shell.reload();
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.ws().media.preview.is_some() {
            if k.key == "escape" {
                self.dismiss_image(w, cx);
                w.prevent_default();
                cx.stop_propagation();
            } else {
                self.ws().image_focus.start_tab(k, w, cx);
            }
            return;
        }
        #[cfg(target_family = "wasm")]
        if self.install_open() {
            if k.key == "escape" {
                self.close_install(w, cx);
                w.prevent_default();
                cx.stop_propagation();
            } else {
                self.ws().installer_focus.start_tab(k, w, cx);
            }
            return;
        }
        if !self.ws().ready || self.ws().library_overlay() {
            return;
        }
        if self.ws().inspecting_context(cx) {
            return;
        }
        if self.ws().repos.view.read(cx).overlay_visible() {
            if k.key == "escape" {
                self.ws().repos.view.update(cx, |r, cx| r.dismiss(cx));
                w.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if self.ws().panel.as_ref().is_some_and(Panel::is_dialog)
            && self.ws().dialog_focus.start_tab(k, w, cx)
        {
            return;
        }
        if matches!(
            self.ws().panel,
            Some(Panel::Configure | Panel::Administration)
        ) && k.key != "escape"
        {
            return;
        }
        if self.artifact_key(k, w, cx) {
            return;
        }
        if self.ws().agent_open(cx)
            && self.ws().panel.is_none()
            && !self.ws().time_overlay()
            && self.room_for_document(w.fully_visible_bounds().size.width.into()) == 0.
        {
            // Let the drawer consume its own Escape, scrolling and Tab.
            // Commands for the occluded conversation must not run here.
            return;
        }
        if self.compaction_key(k, w, cx) || self.nav_menu_key(k, w, cx) {
            return;
        }
        if self.composition_key(k, w, cx) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if (k.modifiers.control || (cfg!(target_os = "macos") && k.modifiers.platform))
            && !k.modifiers.alt
            && k.key == "v"
            && !self.ws().time_overlay()
            && self.paste_images(w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.ws().time_overlay()
            || (self.ws().page == Page::Cost
                && self.ws().panel.is_none()
                && !self.drawer
                && k.key == "escape")
        {
            return;
        }
        let ctrl = k.modifiers.control;
        if (ctrl || (cfg!(target_os = "macos") && k.modifiers.platform))
            && k.key == "c"
            && !k.modifiers.shift
            && !k.modifiers.alt
            && self.ws().page == Page::Chats
            && self.ws().panel.is_none()
            && !self.drawer
            && self.chat().reader.copy_detached(w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }

        match (ctrl, k.key.as_str()) {
            (false, "escape") if self.cancel_nav_press(cx) => {}
            (false, "escape") if self.drag == 3 => self.end_split(true, cx),
            (false, "escape") if self.ws().panel.is_some() => self.dismiss_panel(w, cx),
            (false, "escape") if self.drawer => self.set_drawer(false, w, cx),
            (false, "escape")
                if self.ws().page == Page::Chats
                    && self.chat().reader.selection.has_selection(w, cx) =>
            {
                gpui_kit::base::TextSelection::clear(w, cx)
            }
            (false, "escape") if self.ws().page == Page::Chats && self.escape_document(w, cx) => {}
            (false, "escape") if self.ws().agent_open(cx) => {
                self.close_agent(&self.ws().active, cx);
                self.focus(w, cx);
            }
            (false, "escape") if self.ws().page != Page::Chats => self.visit(Page::Chats, w, cx),
            (true, "o") if self.ws().panel.is_none() && !k.modifiers.shift && !k.modifiers.alt => {
                self.open_transcript(w, cx)
            }
            (true, "n") if !self.ws().panel.as_ref().is_some_and(Panel::is_dialog) => {
                self.new_chat(None, w, cx)
            }
            (true, "b") => self.toggle_nav(w, cx),
            (true, ",") => self.visit(
                if self.ws().page == Page::Settings {
                    Page::Chats
                } else {
                    Page::Settings
                },
                w,
                cx,
            ),
            (true, "k") => {
                if Self::drawer_layout(w) {
                    self.drawer = true
                } else {
                    self.collapsed = false
                }
                if let Some(view) = self
                    .ws()
                    .workflow_view()
                    .filter(|_| self.ws().workflow_mode())
                {
                    view.update(cx, |v, cx| v.focus_search(w, cx))
                } else if let Some(view) = self.ws().shelf_tab() {
                    view.update(cx, |v, cx| v.focus(w, cx))
                } else {
                    self.search.update(cx, |e, cx| e.focus(w, cx));
                }
            }
            (true, "end" | "home")
                if self.ws().page == Page::Chats && self.ws().panel.is_none() && !self.drawer =>
            {
                self.scroll_feed_key(k.key.as_str(), false);
            }
            (false, "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "space")
                if self.ws().page == Page::Chats
                    && self.ws().panel.is_none()
                    && !self.drawer
                    && !k.modifiers.alt
                    && !k.modifiers.platform
                    && self.ws().visible_conversation(cx)
                    && (self.overlay_focus.is_focused(w) || w.focused(cx).is_none()) =>
            {
                if !self.scroll_feed_key(k.key.as_str(), k.modifiers.shift) {
                    return;
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
    fn app_bar(&self, compact: bool, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let name = match ws.page {
            Page::Connections => "Connections",
            Page::Settings => "Settings",
            Page::Cost => "Cost report",
            Page::Chats if ws.screen_open() => "Screens",
            Page::Chats if ws.workflow_mode() => ws
                .workflow_view()
                .map_or("New workflow", |v| v.read(cx).page_title(ws.selected())),
            Page::Chats => ws
                .selected()
                .map(|c| c.title.as_str())
                .unwrap_or("New conversation"),
        };
        let mut bar = row()
            .h(Self::bar_height(w))
            // On desktop the sidebar divider already occupies four of
            // the twenty pixels between the sidebar and the title.
            .pl(if compact {
                zoom_px(2.)
            } else if self.collapsed {
                zoom_px(8.)
            } else {
                zoom_px(20.) - px(4.)
            })
            .when(
                compact || (ws.page == Page::Chats && Self::unframed_chat(w)),
                |d| d.bg(rgb(p.bg)),
            )
            .w_full()
            .flex_none()
            .gap(zoom_px(if compact { 6. } else { 4. }))
            .when(self.collapsed || compact, |d| {
                if compact {
                    d.child(
                        self.action("open-nav", "Open conversations", cx, Self::toggle_nav)
                            .size(zoom_px(if Self::low_window(w) { 32. } else { 44. }))
                            .justify_center()
                            .track_focus(self.nav_toggle_focus())
                            .aria_expanded(self.drawer)
                            .child(crate::controls::press_icon("menu", 22., p.muted)),
                    )
                } else {
                    d.child(self.symbol(
                        "open-nav",
                        "Open conversations",
                        "panel-left",
                        cx,
                        Self::toggle_nav,
                    ))
                }
            })
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .child(
                        label(name.to_owned(), 13., p.txt)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    ),
            );
        if ws.page == Page::Chats && Self::short_keyboard(w) {
            bar = bar.child(
                self.symbol(
                    "dismiss-keyboard",
                    "Dismiss keyboard",
                    "chevron-down",
                    cx,
                    |s, w, cx| {
                        s.overlay_focus.focus(w, cx);
                        w.dismiss_virtual_keyboard();
                    },
                )
                .size(zoom_px(44.)),
            );
        }
        if compact && cfg!(target_family = "wasm") && ws.page != Page::Settings {
            return bar
                .child(
                    self.symbol(
                        "mobile-new",
                        if ws.workflow_mode() {
                            "New workflow"
                        } else {
                            "New conversation"
                        },
                        "plus",
                        cx,
                        Self::add_current,
                    )
                    .when(!ws.workflow_mode(), |b| {
                        b.aria_keyshortcuts("Control+N Meta+N")
                    })
                    .size(zoom_px(44.)),
                )
                .pr(zoom_px(2.));
        }
        if cfg!(target_family = "wasm") {
            return bar;
        }
        for (id, area, glyph) in [
            ("Minimize", WindowControlArea::Min, "minus"),
            (
                "Maximize",
                WindowControlArea::Max,
                if w.is_maximized() { "copy" } else { "square" },
            ),
            ("Close", WindowControlArea::Close, "x"),
        ] {
            bar = bar.child(
                self.action_base(
                    id,
                    if glyph == "copy" {
                        "Restore window".to_string()
                    } else {
                        format!("{id} window")
                    },
                    cx,
                    move |_s, w, _cx| match id {
                        "Minimize" => w.minimize_window(),
                        "Maximize" => crate::toggle_zoom(w),
                        _ =>
                        {
                            #[cfg(not(target_family = "wasm"))]
                            if _s.close_workspace(w, _cx) {
                                w.remove_window();
                            }
                        }
                    },
                )
                .window_control_area(area)
                .tooltip(move |w, cx| {
                    Tooltip::new(if glyph == "copy" { "Restore" } else { id }).build(w, cx)
                })
                .h_full()
                .w(zoom_px(if Self::low_window(w) { 32. } else { 46. }))
                .rounded_none()
                .justify_center()
                .hover(move |d| {
                    d.bg(if id == "Close" {
                        rgba((p.alert << 8) | 255)
                    } else {
                        rgba(p.hover)
                    })
                })
                .child(icon(
                    glyph,
                    match id {
                        "Maximize" => 14.,
                        "Close" => 17.,
                        _ => 16.,
                    },
                    p.muted,
                )),
            );
        }
        bar
    }
    fn notice(&self, text: &str, retry: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        row()
            .w_full()
            .gap(zoom_px(8.))
            .px(zoom_px(14.))
            .py(zoom_px(7.))
            .bg(rgb(p.layer))
            .child(icon("triangle-alert", 14., p.orange))
            .child(label(text.to_owned(), 12., p.txt).flex_1().min_w_0())
            .when(retry, |d| {
                d.child(self.pill("save-again", "Retry", false, cx, Self::retry_save))
            })
            .when(!retry, |d| {
                d.child(self.symbol("close-warning", "Dismiss", "x", cx, |s, _, _| {
                    s.ws_mut().dismiss_warning()
                }))
            })
    }
    pub(crate) fn render_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        #[cfg(not(target_family = "wasm"))]
        if self.ws().will_install() {
            let p = palette();
            return center()
                .size_full()
                .bg(rgb(p.nav))
                .gap(zoom_px(10.))
                .child(spinning(self.motion, p.muted).size(control_px(15.)))
                .child(label(self.ws().update_progress(), 13., p.sub))
                .child(self.probe(w, cx));
        }
        #[cfg(not(target_family = "wasm"))]
        if self.ws().ready {
            self.capacity_appearance(w, cx);
        }
        self.balance_accounts(w, cx);
        self.sync_repository(cx);
        self.observe_administration(w, cx);
        self.sync_compaction(w, cx);
        self.sync_account_controls(w, cx);
        #[cfg(not(target_family = "wasm"))]
        self.show_transfer(w, cx);
        // Capture only on entry from a normal page. Authentication screens,
        // pairing fields, anchored menus and the install gate never opt in.
        let modal = self.ws().ready
            && matches!(
                self.ws().panel,
                Some(
                    Panel::Account(_)
                        | Panel::Detached(_)
                        | Panel::Computer
                        | Panel::Add(..)
                        | Panel::Rename(_)
                        | Panel::Remove(..)
                        | Panel::Discard(..)
                        | Panel::Configure
                        | Panel::Administration
                        | Panel::Usage
                        | Panel::ResetCredit { .. }
                        | Panel::Question(_)
                )
            );
        #[cfg(not(target_family = "wasm"))]
        let modal = modal || self.ws().panel == Some(Panel::Transfer);
        self.sync_backdrop(modal, w, cx);
        self.sync_revisions(w, cx);
        self.sync_context(w, cx);
        self.maintain_images(w, cx);
        self.setup_composer(w, cx);
        let visible = w.fully_visible_bounds();
        let (width, height) = (
            f32::from(visible.size.width),
            f32::from(visible.size.height),
        );
        let p = palette();
        let compact = Self::drawer_layout(w);
        let side = if self.collapsed || compact {
            0.
        } else {
            self.preferred_sidebar(width)
        };
        if !compact {
            self.drawer = false;
        }
        self.advance_scroll(w);
        let mut root = row()
            .size_full()
            .relative()
            .bg(rgb(p.nav))
            .text_color(rgb(p.txt))
            .font_family(interface_font())
            .text_size(ui_px(13.))
            .line_height(ui_px(19.))
            .overflow_hidden();
        #[cfg(windows)]
        {
            root = root.capture_any_mouse_down(cx.listener(|s, _, _, _| {
                s.ws().recovery.input();
                s.reclaim_keyboard();
            }));
        }
        #[cfg(not(target_family = "wasm"))]
        {
            root = root
                .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                    s.ws().recovery.input();
                    let key = &event.keystroke;
                    if key.key == "f11" && key.modifiers == Modifiers::default() {
                        if !event.is_held {
                            w.toggle_fullscreen();
                        }
                        cx.stop_propagation();
                        w.prevent_default();
                    }
                }))
                .on_scroll(cx.listener(|s, _: &ScrollEvent, _, _| s.ws().recovery.input()));
        }
        let agents = self.ws().agent_open(cx);
        let mut width_doc = self.layout_documents(width, agents);
        self.reconcile_artifact_focus(w, cx);
        let mut agent_panel = agents
            .then(|| self.agent_panel(width_doc == 0., w, cx))
            .flatten();
        if agents && agent_panel.is_none() {
            width_doc = 0.;
        }
        if self.ws().ready && self.ws().error.is_none() {
            self.advance_entrances(side > 0. || self.drawer, width_doc > 0., agents, w);
            root = root.children(self.drawer_input(side, w, cx));
            let screen_layer = self.shelf_layer(side > 0. || self.drawer, cx);
            if side > 0. {
                root = root
                    .child(self.navigation(side, w, cx))
                    .child(self.sidebar_divider(cx));
            }
            let mut middle = col().flex_1().h_full().min_w_0().child(
                self.app_bar(compact, w, cx)
                    .when_some(self.ws().inspect.as_ref(), |d, p| {
                        d.relative().child(p.bounds("window-title".into()))
                    }),
            );
            // The workflow canvas and the chat it owns each draw their
            // own frame. Keep the area between them available to the grip.
            let graph = self.ws().page == Page::Chats
                && self.ws().workflow_mode()
                && !self.ws().screen_open();
            let framed =
                !compact && !graph && (self.ws().page != Page::Chats || !Self::unframed_chat(w));
            let inset = if framed { f32::from(zoom_px(12.)) } else { 0. };
            let grip = if side > 0. { 4. } else { 0. };
            let leading = (inset - grip).max(0.);
            let available = width - side - grip - leading - inset;
            let high = height - inset - f32::from(Self::bar_height(w));
            // Chat and its docked viewer are siblings. The unpainted grip
            // belongs to the gap on the window surface, outside both cards.
            let card = |d: Div| {
                d.min_h_0()
                    .min_w_0()
                    .bg(rgb(p.bg))
                    .overflow_hidden()
                    .relative()
                    .when(framed, |d| {
                        d.border_1()
                            .border_color(rgb(p.line))
                            .rounded(radius(12.))
                            .shadow_md()
                    })
            };
            let mut frame = card(col().flex_1().h_full()).opacity(self.ws().entrances.page.alpha);
            #[cfg(target_family = "wasm")]
            {
                frame = frame.children(self.viewer_status(width, cx));
            }
            let mut companion = None;
            let ws = self.ws();
            #[cfg(not(target_family = "wasm"))]
            let recovery = self.recovery_notice(cx);
            #[cfg(target_family = "wasm")]
            let recovery = None::<Div>;
            if let Some(incident) = recovery {
                frame = frame.child(incident);
            } else if let Some(e) = ws.sync.fault.as_ref().or(ws.sync.draft_fault.as_ref()) {
                frame = frame.child(self.notice(e, true, cx));
            } else if let Some(e) = ws.workflow_view().and_then(|v| v.read(cx).save_error()) {
                frame = frame.child(self.notice(e, true, cx));
            } else if let Some(e) = ws.current_warning() {
                frame = frame.child(self.notice(e, false, cx));
            }
            frame = frame.children(self.flow_notice(cx));
            match ws.page {
                Page::Chats if ws.screen_open() => {
                    frame = frame.child(self.document_panel(true, w, cx))
                }

                Page::Chats if ws.workflow_mode() => {
                    frame = frame.child(self.flow_page(available, w, cx))
                }
                Page::Chats if ws.comparison_grid().is_some() => {
                    frame = frame.children(self.comparison_columns(w, cx));
                }
                Page::Chats => {
                    frame = self
                        .file_target(frame, cx)
                        .when_some(ws.inspect.as_ref(), |d, p| {
                            d.child(p.bounds("chat-card".into()))
                        });
                    let space = available - width_doc - if width_doc > 0. { inset } else { 0. };
                    let narrow = compact || space < f32::from(control_px(580.));
                    let chat = col()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .relative()
                        .child(self.chat_header(space, w, cx))
                        .child(
                            if Self::short_desktop(w)
                                && ws.selected().is_none()
                                && high < f32::from(zoom_px(270.))
                            {
                                // As on a very short reference window, leave the
                                // new conversation clear of an occluded greeting.
                                div().flex_1().min_h_0()
                            } else {
                                self.feed(
                                    space - if framed { 2. } else { 0. },
                                    width,
                                    width_doc > 0.,
                                    narrow,
                                    cx,
                                )
                            },
                        )
                        .child(self.editor(space, narrow, w, cx));
                    frame = frame.child(chat);
                    if width_doc > 0. {
                        let divider = self.document_divider(width_doc, agents, w, cx);
                        let panel = agent_panel
                            .take()
                            .unwrap_or_else(|| self.document_panel(false, w, cx));
                        let dock = card(col().w(px(width_doc)).h_full().flex_none())
                            .opacity(ws.entrances.dock.alpha)
                            .when_some(ws.inspect.as_ref(), |d, p| {
                                d.child(p.bounds("docked-panel".into()))
                            })
                            .child(panel);
                        companion = Some((divider, dock));
                    }
                }
                Page::Settings => {
                    let border = if framed { 2. } else { 0. };
                    frame =
                        frame.child(self.appearance_panel(available - border, high - border, cx));
                }
                Page::Cost => frame = frame.child(self.cost_view(cx)),
                Page::Connections => frame = frame.child(self.accounts(available, w, cx)),
            }
            middle = middle.child(
                row()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .mr(px(inset))
                    .mb(px(inset))
                    .ml(px(leading))
                    .child(frame)
                    .when_some(companion, |d, (divider, panel)| {
                        d.child(divider).child(panel)
                    }),
            );
            root = root.child(middle);
            if let Some(drawer) = agent_panel.take() {
                let body = div()
                    .w_full()
                    .max_w(zoom_px(620.))
                    .h_full()
                    .occlude()
                    .relative()
                    .when_some(self.ws().inspect.as_ref(), |d, p| {
                        d.child(p.bounds("agent-drawer".into()))
                    })
                    .child(drawer);
                root = root.child(
                    row()
                        .absolute()
                        .inset_0()
                        .justify_end()
                        .occlude()
                        .bg(rgba(token_rgba("backdrop")))
                        .child(body),
                );
            }
            let document = self.document_over_chat(w, cx);
            let drawer = self.drawer_layer(document.is_some(), w, cx);
            root = root.children(document).children(drawer);
            root = root
                .children(screen_layer)
                .child(self.ws().repos.view.clone())
                .child(self.ws().revisions.view.clone())
                .children(self.transcript_layer());
            if let Some(panel) = &self.ws().panel {
                if self.backdrop.pending {
                    root = root.child(div().absolute().inset_0().occlude());
                } else {
                    let alpha = if modal { self.modal_fade(w) } else { 1. };
                    if let Some(frame) = &self.backdrop.frame {
                        root = root.child(
                            img(frame.clone())
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Fill)
                                .opacity(alpha),
                        );
                    }
                    root = root.child(
                        self.workspace_panel(panel, width, height, cx)
                            .opacity(alpha),
                    );
                }
            }
            if let Some(src) = self
                .ws()
                .sources
                .as_ref()
                .filter(|s| s.view.read(cx).open())
            {
                root = root.child(div().absolute().inset_0().occlude().child(src.view.clone()));
            }
            if self.ws().time_overlay()
                && let Some(r) = &self.ws().reports
            {
                root = root.child(div().absolute().inset_0().occlude().child(r.view.clone()));
            }
            root = root
                .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                    #[cfg(not(target_family = "wasm"))]
                    s.ws().recovery.input();
                    if s.drag == 3 {
                        if e.pressed_button.is_none() {
                            s.end_split(false, cx)
                        } else {
                            s.drag_split(e.position.x.into(), cx)
                        }
                    }
                    if s.drag == 2 {
                        if e.pressed_button.is_none() {
                            s.end_document_resize(false, cx);
                        } else {
                            s.resize_document(e.position.x.into(), cx);
                        }
                    }
                    if s.drag == 1 {
                        if e.pressed_button.is_none() {
                            s.finish_sidebar(false, cx);
                            return;
                        }
                        s.resize_sidebar(f32::from(e.position.x), w);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        s.finish_sidebar(false, cx);
                        s.end_split(false, cx);
                        s.end_document_resize(false, cx);
                    }),
                );
        } else {
            #[cfg(not(target_family = "wasm"))]
            {
                let message = self
                    .ws()
                    .error
                    .clone()
                    .unwrap_or_else(|| "Opening workspace…".into());
                root = root.child(
                    col().size_full().child(self.app_bar(false, w, cx)).child(
                        center()
                            .flex_1()
                            .w_full()
                            .gap(zoom_px(12.))
                            .child(mark(24., p.accent))
                            .child(label(message, 14., p.sub))
                            .when(self.ws().error.is_some(), |d| {
                                d.child(self.pill(
                                    "startup-retry",
                                    "Retry",
                                    false,
                                    cx,
                                    Self::retry_start,
                                ))
                            }),
                    ),
                );
            }
            #[cfg(target_family = "wasm")]
            {
                root = root.child(self.login(width, height, w, cx));
            }
        }
        #[cfg(target_family = "wasm")]
        if self.install_open() {
            root = root.child(self.install_sheet(width, height, cx));
        }
        if let Some(preview) = &self.ws().media.preview {
            root = root.child(self.image_dialog(preview, width, height, cx));
        }
        root = root.children(self.capacity_overlay(cx));
        if self.ws().ready
            && let Some(note) = &self.toast
        {
            // Acknowledgements stay out of the chat layout and leave actions
            // available beneath them. This also reaches assistive technology.
            root = root.child(
                row()
                    .absolute()
                    .top(zoom_px(6.))
                    .left(zoom_px(8.))
                    .right(zoom_px(8.))
                    .justify_center()
                    .child(
                        center()
                            .min_w_0()
                            .max_w(ui_px(350.))
                            .px(zoom_px(13.))
                            .min_h(control_px(33.))
                            .rounded(radius(10.))
                            .border_1()
                            .border_color(rgb(p.strong))
                            .bg(rgb(p.fill))
                            .shadow_lg()
                            .child(
                                label(note.clone(), 12., p.txt)
                                    .id("workspace-feedback")
                                    .role(Role::Status)
                                    .aria_label(note.clone())
                                    .min_w_0()
                                    .truncate(),
                            ),
                    ),
            );
        }
        root = root.child(self.probe(w, cx));
        #[cfg(target_family = "wasm")]
        {
            div().size_full().bg(rgb(p.nav)).child(
                root.absolute()
                    .left(visible.origin.x)
                    .top(visible.origin.y)
                    .w(visible.size.width)
                    .h(visible.size.height),
            )
        }
        #[cfg(not(target_family = "wasm"))]
        root
    }
    fn probe(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let ws = self.ws();
        let probe = ws.inspect.clone();
        let finish = self.finish_viewers();
        let previews = self.preview_frame(cx);
        let feed = probe
            .as_ref()
            .map(|_| (self.chat().scroll.clone(), self.chat().reader.clone()));
        let report=probe.as_ref().map(|_|json!({
            "screens":ws.shelf_view().map(|v|v.read(cx).report()),
            "reports":ws.reports.as_ref().map(|r|r.view.read(cx).report()),
            "workflows":ws.workflow_view().map(|v|v.read(cx).report()),
            "ready":ws.ready,"relay":ws.link.status().map(|phase|format!("{phase:?}")),
            "error":ws.error.is_some(),"warning":ws.current_warning().is_some(),"failedSave":ws.sync.fault.is_some()||ws.sync.draft_fault.is_some(),
            "saving":ws.saving()||ws.store.unsaved(),"running":ws.running.len(),"chats":ws.store.order().len(),
            "panel":ws.panel.is_some(),"page":format!("{:?}",ws.page),"drawer":self.drawer,
            "messages":ws.selected().map_or(0,|c|c.messages.len()),"available":ws.statuses.values().filter(|v|v["auth"]=="ready").count(),
            "auth": if ws.ready {
                match ws.status(ws.connection())["auth"].as_str(){
                    Some("ready")=>"ready", Some("login")=>"login", Some(_)=>"unverified", None=>"pending"
                }
            } else { "pending" },
            "draft":self.compose.read(cx).value().len(),"queue":ws.store.queue(&ws.active).count(),
            "composition":self.composition_probe(cx),
            "attachments":ws.attachments.get(&ws.key()).map_or(0,Vec::len),"uploads":ws.uploads.get(&ws.key()).copied().unwrap_or_default(),
            "preview":ws.media.preview.is_some(),"pictures":ws.media.count(),"viewer":ws.content.report(&ws.active,w,cx),
            "usage":ws.usage_probe(),
            "alerts":{"pending":ws.alerts.pending,"unseen":ws.alerts.tracker.unread().keys().collect::<Vec<_>>()},
            "models":if ws.ready{ws.store.models.get(ws.connection()).map_or(0,Vec::len)}else{0},"session":self.session,
            "sidebarWidth":self.preferred_sidebar(f32::from(w.fully_visible_bounds().size.width)),
            "sidebarFocus":ws.sidebar_focus.is_focused(w),"drag":self.drag,"navigation":self.nav_report(w),
            "scale":w.scale_factor(),"width":f32::from(w.viewport_size().width),"height":f32::from(w.viewport_size().height)
            ,"provider":ws.ready.then(||ws.settings().provider.id()),
            "plan":ws.ready && ws.settings().flag("planMode"),"fast":ws.ready && ws.settings().flag("fastMode"),
            "outcome":ws.selected().and_then(|c|c.messages.last()).map(|m|m.status),
            "questions":ws.selected().and_then(Conversation::running).map_or(0,|m|m.list("questions").iter().filter(|v|v["status"]=="pending").count())
        }));
        let report = report.map(|mut report| {
            report["searchHint"] = self.search.read(cx).presentation().placeholder().to_string().into();
            report["entrances"] = ws.entrances.report();
            report["dialogFocus"] = json!(ws.dialog_focus.report(w, cx));
            report["appearance"] = self.look.report(cx);
            report["login"] = ws.sign_in_report();
            report["inventory"] = ws.cli_report();
            report["readiness"] = ws.readiness_report();
            report["about"] = ws.updates.about_report();
            #[cfg(not(target_family = "wasm"))]
            {
                report["appUpdate"] = ws.app_updates_report(cx);
                report["recovery"]=self.recovery_report();
                report["fullscreen"]=json!(w.is_fullscreen());
                report["maximized"]=json!(w.is_maximized());
            }
            report["accounts"]=json!({"saving":ws.accounts.saving,"color":ws.accounts.color,"linking":ws.accounts.link.is_some(),"error":ws.accounts.error.is_some(),"count":ws.store.meta.fleet.connections.len(),"colors":ws.store.meta.list("accountColors").len()});
            report["comparison"] = json!(ws.comparison_grid().map(|cmp| cmp.runs.len()));
            report["contexts"] = ws
                .sources
                .as_ref()
                .map(|v| v.report(cx))
                .unwrap_or_default();
            report["revision"]=ws.revisions.view.read(cx).report(cx);
            report["busyHistory"]=json!(ws.revisions.locked(&ws.active));
            let active=ws.selected();
            report["historyRevision"]=json!(active.and_then(|c|c.get("historyRevision").as_u64()));
            report["rewound"]=json!(active.is_some_and(|c|c.get("rewind").is_object()));
            report["filesUndone"]=json!(active.is_some_and(|c|c.messages.last().is_some_and(|m|m.flag("filesUndone"))));
            report["naming"] = json!(ws.pending_names());
            report["balance"] = self.balance_probe(cx);
            report["instructions"] = ws.instructions.report();
            report["administration"] = self.administration_probe(cx);
            report["compaction"] = self.compaction_probe(cx);
            report["sync"] = self.relay_probe();
            report["data"] = ws.portability.report(cx);
            report["lightChats"] = json!(ws.store.order().iter().filter(|id|ws.store.is_light(id)).count());
            report["loadingChat"] = json!(ws.store.is_light(&ws.active));
            report["pendingSubmit"] = json!(ws.pending_submit.is_some());
            report["pc"] = ws.capacity.view.read(cx).report();
            report["repository"] = json!(ws.repos.view.read(cx).overlay_visible());
            report["repos"] = ws.repos.view.read(cx).report(cx);
            report
        });
        #[cfg(not(target_family = "wasm"))]
        let report = report.map(|mut report| {
            report["window"] = ws
                .native
                .as_ref()
                .map(|h| h.window.report())
                .unwrap_or_default();
            report
        });
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let mut report = report;
                finish(report.as_mut());
                previews(window,cx,report.as_mut());
                if let (Some(probe), Some(mut report), Some((feed,reader))) = (probe, report, feed) {
                    report["reader"] = reader.report(window,cx);
                    let (position, max) = scroll::limits(&feed);
                    let at = feed.logical_scroll_top();
                    report["feed"] = json!({"position":position, "max":max, "tail":feed.is_following_tail(),
                        "first":at.item_ix, "offset":f32::from(at.offset_in_item)});
                    probe.paint(report, window);
                }
                #[cfg(target_family = "wasm")]
                {
                    browser::ready();
                }
            },
        )
        .absolute()
        .size(px(1.))
    }
}

impl Workspace {
    pub(super) fn account_color(&self) -> Option<&str> {
        let owner = self.store.meta.fleet.owner(self.connection())?;
        let connection = self.store.meta.fleet.connection(self.connection())?;
        self.store
            .meta
            .fleet
            .connections
            .iter()
            .filter(|c| {
                c.environment_id == connection.environment_id
                    && self.provider(&c.id) == Some(owner.provider)
            })
            .nth(1)?;
        Some(
            self.store
                .meta
                .list("accountColors")
                .iter()
                .find(|v| v["accountId"] == owner.id)
                .and_then(|v| v["color"].as_str())
                .unwrap_or("blue"),
        )
    }
}
