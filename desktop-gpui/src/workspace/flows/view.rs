use super::*;
impl Workspace {
    pub(in crate::workspace) fn owned_by_flow(&self, id: &str, cx: &App) -> bool {
        self.flows.as_ref().is_some_and(|f| {
            f.starting.contains(id) || f.view.read(cx).chat_role(id).is_some_and(|r| r.owned)
        })
    }
}
// Match the visible badge with one stable live region outside the tab list.
// Keep the tab's accessible name stable and never announce elapsed time.
fn pending_status(count: usize) -> Stateful<Div> {
    use gpui_kit::accesskit::{Live, Node};
    div()
        .id("pending-chats-status")
        .absolute()
        .left_0()
        .top_0()
        .size(px(1.))
        .role(Role::Status)
        .a11y_synthetic_children(move |tree| {
            let status = tree.parent_node();
            status.set_live(Live::Polite);
            status.set_live_atomic();
            status.set_label(format!("{count} pending chats"));
            if let Some(bounds) = status.bounds() {
                let mut label = Node::new(Role::Label);
                label.set_bounds(bounds);
                label.set_value(count.to_string());
                tree.push_child(tree.synthetic_node_id("count"), label);
            }
        })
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
    pub(in crate::workspace) fn flow_tabs(&self, available: Pixels, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let active = ws.workflow_mode();
        let small = available <= ui_px(250.6);
        let tiny = available <= ui_px(200.2);
        let mut tabs = row()
            .flex_1()
            .min_w_0()
            .h_full()
            .id("nav-modes")
            .role(Role::TabList)
            .aria_label("Mode")
            .gap(zoom_px(if tiny { 2. } else { 4. }))
            .mt(px(1.))
            .mb(px(-1.));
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
                .role(Role::Tab)
                .aria_selected(selected)
                .when(selected, |b| b.track_focus(&ws.nav.mode))
                .tab_stop(selected)
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    if s.ws().flows.is_none() || e.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = match e.keystroke.key.as_str() {
                        "left" | "right" => !flow,
                        "home" => false,
                        "end" => true,
                        _ => return,
                    };
                    cx.stop_propagation();
                    w.prevent_default();
                    s.switch_workflows(next, w, cx);
                    s.ws().nav.mode.focus(w, cx);
                    cx.notify();
                }))
                .flex_1()
                .min_w_0()
                .h_full()
                .justify_center()
                // Align the contents with the bottom of the phone mode strip
                // like 1.x, without reducing the full 44 px hit area.
                .when(touch_controls(), |d| d.pt(control_px(3.)))
                .gap(zoom_px(if tiny {
                    4.
                } else if small {
                    6.
                } else {
                    7.
                }))
                .when(!small, |d| {
                    d.child(icon(
                        if flow { "workflow" } else { "bot" },
                        15.,
                        if selected { p.txt } else { p.muted },
                    ))
                })
                .rounded_none()
                .border_b_2()
                .border_color(if selected {
                    rgb(p.accent_strong)
                } else {
                    rgba(0)
                })
                .child(
                    label(name, 12., if selected { p.txt } else { p.muted })
                        .font_weight(FontWeight::MEDIUM)
                        .min_w_0()
                        .truncate(),
                );
            if !flow && ws.alerts.pending > 0 {
                tab = tab.child(
                    title(ws.alerts.pending.to_string(), 10., token("on-solid"))
                        .min_w(ui_px(17.))
                        .font_features(crate::appearance::tabular_digits())
                        .h(ui_px(17.))
                        .flex_none()
                        .line_height(ui_px(17.))
                        .text_center()
                        .px(zoom_px(5.))
                        .rounded_full()
                        .bg(rgb(p.alert))
                        .relative()
                        .when_some(ws.inspect.as_ref(), |d, probe| {
                            d.child(probe.bounds("pending-count".into()))
                        }),
                );
            }
            if flow && let Some(view) = ws.workflow_view() {
                let (count, waiting) = view.read(cx).badge();
                if count > 0 {
                    let state = if waiting {
                        "Waiting for you"
                    } else {
                        "In progress"
                    };
                    tab = tab
                        .aria_label(format!("Workflow, {count} in progress"))
                        .tooltip(move |w, cx| Tooltip::new(state).build(w, cx))
                        .child(
                            title(
                                count.to_string(),
                                11.,
                                if waiting { p.orange } else { p.accent },
                            )
                            .min_w(ui_px(18.))
                            .line_height(ui_px(18.))
                            .text_center()
                            .flex_none()
                            .px(zoom_px(6.))
                            .rounded_full()
                            .bg(rgba(token_rgba(if waiting {
                                "warning-soft"
                            } else {
                                "accent-soft"
                            }))),
                        );
                }
            }
            tabs = tabs.child(tab);
        }
        let (name, hint) = if active {
            ("New workflow", "New workflow")
        } else {
            ("New conversation", "New conversation (Ctrl+N)")
        };
        row()
            .w_full()
            .flex_none()
            .gap(zoom_px(4.))
            .border_b_1()
            .border_color(rgba(token_rgba("border")))
            .h(control_px(if touch_controls() { 45. } else { 38. }))
            .relative()
            .child(tabs)
            .child(pending_status(ws.alerts.pending))
            .child(
                self.action("nav-add", name, cx, Self::add_current)
                    .when(!active, |b| b.aria_keyshortcuts("Control+N Meta+N"))
                    .size(control_px(if touch_controls() { 44. } else { 28. }))
                    .justify_center()
                    .child(icon("plus", 15., p.muted))
                    .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx)),
            )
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
    fn worker_footer(&self, cx: &Context<Self>) -> Stateful<Div> {
        let ws = self.ws();
        let view = ws.workflow_view().map(|v| v.read(cx));
        let role = view.and_then(|v| v.chat_role(&ws.active));
        let summary = role.and_then(|r| view?.summary(&r.document_id));
        let active = role
            .and_then(|r| view?.summary(r.run_id.as_deref()?))
            .or(summary);
        let home = role
            .and_then(|r| r.home.as_ref())
            .filter(|id| ws.store.get(id).is_some())
            .cloned();
        let p = palette();
        let mut bar = row()
            .id("owned-by-workflow")
            .role(Role::Note)
            .relative()
            .min_w_0()
            .flex_none()
            .min_h(control_px(44.))
            .mx(zoom_px(12.))
            .mb(zoom_px(12.))
            .px(zoom_px(12.))
            .py(zoom_px(8.))
            .gap(zoom_px(8.))
            .rounded(radius(12.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.sheet))
            .when_some(ws.inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("workflow-owned".into()))
            });
        if let Some(id) = home {
            let label = if summary.is_some_and(|s| s.kind == "definition") {
                "Assistant"
            } else {
                "Orchestrator"
            };
            bar = bar.child(
                self.action("workflow-home", label, cx, move |s, w, cx| {
                    if s.ws()
                        .workflow_view()
                        .and_then(|v| v.read(cx).chat_role(&s.ws().active))
                        .is_some_and(|r| r.read_only && r.home.as_ref() == Some(&id))
                        && s.ws().store.get(&id).is_some()
                    {
                        s.select_chat(&id, w, cx);
                    }
                })
                .flex_none()
                .h(control_px(30.))
                .gap(zoom_px(4.))
                .px(zoom_px(7.))
                .child(icon("arrow-left", 14., p.sub))
                .child(title(label, 13., p.sub)),
            );
        } else {
            let glyph = if active.is_some_and(|s| s.mode.as_deref() == Some("dynamic")) {
                "target"
            } else {
                "workflow"
            };
            bar = bar.child(icon(glyph, 15., p.accent_strong));
        }
        bar.child(
            row()
                .flex_1()
                .min_w_0()
                .gap(zoom_px(3.))
                .child(label("Part of", 12., p.sub).flex_none())
                .child(
                    title(
                        active.map_or_else(|| "a workflow".into(), |s| s.title.clone()),
                        13.,
                        p.sub,
                    )
                    .min_w_0()
                    .truncate(),
                ),
        )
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
        let left = if self.collapsed {
            zoom_px(12.)
        } else {
            (zoom_px(12.) - px(4.)).max(px(0.))
        };
        let split_room = (available - f32::from(left + zoom_px(16.))).max(1.);
        let room = if wide {
            flow.split.width(split_room)
        } else {
            (available - f32::from(zoom_px(16.))).max(1.)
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
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(12.));
        if loading {
            chat = chat
                .items_center()
                .justify_center()
                .child(label("Loading chat…", 13., p.sub))
                .children(self.flow_close(cx));
        } else {
            let narrow = room < f32::from(control_px(580.));
            let worker = self.ws().worker(cx);
            chat = chat.child(self.chat_header(room, w, cx)).child(self.feed(
                room,
                f32::from(w.viewport_size().width),
                wide,
                narrow,
                cx,
            ));
            if worker {
                chat = chat.child(self.worker_footer(cx));
            } else {
                chat = self
                    .file_target(chat, cx)
                    .child(self.editor(room, narrow, w, cx));
            }
        }
        if wide {
            page = page
                .child(
                    div()
                        .h_full()
                        .w(px(room))
                        .flex_none()
                        .ml(left)
                        .pt(zoom_px(4.))
                        .pb(zoom_px(12.))
                        .child(chat.shadow_md()),
                )
                .child(self.split_control(split_room, cx))
                .child(col().h_full().min_w_0().flex_1().child(view));
        } else {
            // Keep the graph mounted on phones while its chat is showing.
            page = page
                .child(
                    col()
                        .id("covered-workflow")
                        .aria_hidden()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .child(view),
                )
                .child(
                    div()
                        .absolute()
                        .top(zoom_px(4.))
                        .bottom(zoom_px(8.))
                        .left(zoom_px(8.))
                        .right(zoom_px(8.))
                        .occlude()
                        .child(chat.shadow_lg()),
                );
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
