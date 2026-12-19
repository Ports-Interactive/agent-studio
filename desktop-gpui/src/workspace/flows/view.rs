use super::*;
impl Workspace {
    pub(in crate::workspace) fn owned_by_flow(&self, id: &str, cx: &App) -> bool {
        self.flows.as_ref().is_some_and(|f| {
            f.starting.contains(id) || f.view.read(cx).chat_role(id).is_some_and(|r| r.owned)
        })
    }
}
impl Studio {
    pub(in crate::workspace) fn add_current(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().workflow_mode()
            && let Some(view) = self.ws().workflow_view().cloned()
        {
            self.drawer = false;
            view.update(cx, |v, cx| v.new_chat(w, cx));
        } else {
            self.new_chat(None, w, cx);
        }
    }
    pub(in crate::workspace) fn flow_tabs(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let active = ws.workflow_mode();
        let mut tabs = row()
            .w_full()
            .h(control_px(37.))
            .border_b_1()
            .border_color(rgb(p.line))
            .flex_none();
        for (flow, id, name) in [
            (false, "nav-agent", "Agent"),
            (true, "nav-workflow", "Workflow"),
        ] {
            if flow && ws.flows.is_none() {
                continue;
            }
            let selected = active == flow;
            let mut tab = self
                .action(id, name, cx, move |s, w, cx| {
                    if s.ws().flows.is_some() {
                        s.switch_workflows(flow, w, cx)
                    } else {
                        s.visit(Page::Chats, w, cx)
                    }
                })
                .flex_1()
                .h_full()
                .justify_center()
                .gap(zoom_px(5.))
                .when(touch_controls(), |d| {
                    d.child(icon(
                        if flow { "workflow" } else { "bot" },
                        14.,
                        if selected { p.txt } else { p.muted },
                    ))
                })
                .rounded_none()
                .when(selected, |d| d.border_b_2().border_color(rgb(p.accent)))
                .child(title(name, 12., if selected { p.txt } else { p.sub }));
            if !flow && ws.alerts.pending > 0 {
                tab = tab.child(
                    title(ws.alerts.pending.to_string(), 10., p.bg)
                        .min_w(control_px(17.))
                        .h(control_px(17.))
                        .line_height(control_px(17.))
                        .text_center()
                        .px(zoom_px(4.))
                        .rounded_full()
                        .bg(rgb(p.alert)),
                );
            }
            if flow && let Some(view) = ws.workflow_view() {
                let (count, waiting) = view.read(cx).badge();
                if count > 0 {
                    tab = tab.child(title(
                        count.to_string(),
                        11.,
                        if waiting { p.orange } else { p.accent },
                    ))
                }
            }
            tabs = tabs.child(tab);
        }
        tabs.child(self.symbol(
            "nav-add",
            if active {
                "New workflow"
            } else {
                "New conversation"
            },
            "plus",
            cx,
            Self::add_current,
        ))
    }
    pub(in crate::workspace) fn flow_close(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let ws = self.ws();
        let view = ws.workflow_view()?;
        if !ws.workflow_mode() || view.read(cx).is_draft() {
            return None;
        }
        Some(
            self.symbol("close-workflow-chat", "Close chat", "x", cx, |s, w, cx| {
                if let Some(view) = s.ws().workflow_view() {
                    view.update(cx, |v, cx| v.toggle_chat(w, cx));
                }
            }),
        )
    }
    pub(in crate::workspace) fn worker_header(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let home = ws
            .workflow_view()
            .and_then(|v| v.read(cx).chat_role(&ws.active)?.home.clone());
        let p = palette();
        row()
            .h(control_px(46.))
            .flex_none()
            .w_full()
            .px(zoom_px(12.))
            .gap(zoom_px(9.))
            .border_b_1()
            .border_color(rgb(p.line))
            .when_some(home, |d, id| {
                d.child(self.symbol(
                    "workflow-home",
                    "Back to chat",
                    "arrow-left",
                    cx,
                    move |s, w, cx| s.select_chat(&id, w, cx),
                ))
            })
            .child(
                title(
                    ws.selected().map(|c| c.title.clone()).unwrap_or_default(),
                    13.,
                    p.txt,
                )
                .flex_1()
                .truncate(),
            )
            .children(self.flow_close(cx))
    }
    pub(in crate::workspace) fn flow_page(
        &mut self,
        available: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let flow = self.ws().flows.as_ref().unwrap();
        let view = flow.view.clone();
        let state = view.read(cx);
        let show = state.chat_open();
        let loading = flow.focus.is_some();
        let wide = f32::from(w.viewport_size().width) > f32::from(zoom_px(760.))
            && available > f32::from(zoom_px(620.));
        let split_room = (available - f32::from(zoom_px(16.))).max(1.);
        let room = if wide {
            flow.split.width(split_room)
        } else {
            available
        };
        let mut page = row()
            .relative()
            .size_full()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden();
        if !show {
            return page.child(view);
        }
        let p = palette();
        let mut chat = col()
            .when_some(self.ws().inspect.as_ref(), |d, p| {
                d.child(p.bounds("workflow-chat".into()))
            })
            .h_full()
            .min_w_0()
            .w(px(room))
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(p.bg));
        if loading {
            chat = chat
                .items_center()
                .justify_center()
                .child(label("Loading chat…", 13., p.sub))
                .children(self.flow_close(cx));
        } else {
            let narrow = room < f32::from(control_px(580.));
            let worker = self.ws().worker(cx);
            chat = chat
                .child(if worker {
                    self.worker_header(cx)
                } else {
                    self.chat_header(room, w, cx)
                })
                .child(self.feed(room, narrow, cx));
            if !worker {
                chat = self
                    .file_target(chat, cx)
                    .child(self.editor(room, narrow, w, cx));
            }
        }
        if wide {
            page = page
                .child(
                    chat.rounded(radius(12.))
                        .border_r_1()
                        .border_color(rgb(p.line)),
                )
                .child(self.split_control(split_room, cx))
                .child(col().h_full().min_w_0().flex_1().child(view));
        } else {
            // Keep the graph mounted on phones while its chat is showing.
            page = page.child(view).child(chat.absolute().inset_0().occlude());
        }
        page
    }
    pub(in crate::workspace) fn flow_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let (id, name, text) = self.ws().workflow_notice.clone()?;
        let p = palette();
        Some(
            row()
                .w_full()
                .px(zoom_px(12.))
                .gap(zoom_px(6.))
                .bg(rgb(p.layer))
                .flex_none()
                .child(
                    self.action("open-workflow-notice", name.clone(), cx, move |s, w, cx| {
                        s.ws_mut().workflow_notice = None;
                        if let Some(view) = s.ws().workflow_view() {
                            view.update(cx, |v, cx| v.open(&id, w, cx));
                        }
                    })
                    .flex_1()
                    .min_w_0()
                    .h(control_px(36.))
                    .gap(zoom_px(8.))
                    .child(icon("workflow", 15., p.accent))
                    .child(title(name, 12., p.txt).truncate())
                    .child(label(text, 12., p.sub).truncate().flex_1()),
                )
                .child(
                    self.symbol("close-workflow-notice", "Dismiss", "x", cx, |s, _, _| {
                        s.ws_mut().workflow_notice = None
                    }),
                ),
        )
    }
}
