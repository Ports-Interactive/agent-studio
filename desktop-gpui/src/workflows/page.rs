//! The graph belongs to the workspace. Its header, inspector and run panel
//! respond to the space left by the sidebar, chat card and any open viewer.
use super::*;
use fields::{Scope, Text};

#[derive(Clone, Copy)]
struct Sizes {
    narrow: bool,
    phone: bool,
    beside: bool,
    side: f32,
    space: f32,
    scale: f32,
}
impl Sizes {
    fn layout(wide: f32, remembered: Option<f32>, history: bool, scale: f32) -> Self {
        let width = wide / scale;
        let narrow = width < 820.;
        let phone = width < 570.;
        let beside = if history { width > 560. } else { !narrow };
        let space = (width - if phone { 20. } else { 40. }).max(0.);
        let default = match (history, narrow) {
            (true, true) => (space * 0.48).round().min(340.),
            (true, false) => 400.,
            _ => (space * 0.36).round().clamp(360., 480.),
        };
        let mut y = Self {
            narrow,
            phone,
            beside,
            side: space,
            space,
            scale,
        };
        if beside {
            y.side = y.clamp(remembered.unwrap_or(default));
        }
        y
    }
    fn clamp(&self, pixels: f32) -> f32 {
        let max = (self.space - 225.).max(160.);
        pixels.clamp(275_f32.min(max), max)
    }
}
fn control(
    key: &'static str,
    name: &'static str,
    glyph: &'static str,
    primary: bool,
    compact: bool,
    active: bool,
) -> Stateful<Div> {
    let p = palette();
    let kind = if primary {
        ButtonKind::Primary
    } else {
        ButtonKind::Secondary
    };
    command(key, name, kind)
        .flex_none()
        .min_h(controls::button_height())
        .gap(zoom_px(6.))
        .when(compact, |d| {
            d.w(controls::button_height())
                .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
        })
        .when(!compact, |d| d.px(zoom_px(10.)))
        .when(active, |d| {
            d.bg(rgb(p.fill)).border_color(rgb(p.accent_strong))
        })
        .child(icon(
            glyph,
            15.,
            if primary {
                p.accent_fg
            } else if active {
                p.accent_text
            } else {
                p.sub
            },
        ))
        .when(!compact, |d| d.child(name))
}
impl Workflows {
    /// Handle after the focused field and any open popover get first refusal.
    pub fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.modal.is_some() {
            if self.modal_fields.open(cx) {
                self.modal_fields.dismiss(cx)
            } else {
                self.close_dialog(w, cx)
            }
        } else if self.fields.open(cx) {
            self.fields.dismiss(cx)
        } else if self.list.read(cx).is_open() {
            self.list.update(cx, |p, cx| p.close(w, cx))
        } else if self.page.pane != Pane::Closed {
            self.panel(Pane::Closed, cx)
        } else {
            return false;
        }
        true
    }
    fn heading(&self, name: Option<Div>, sizes: Sizes, cx: &Context<Self>) -> Div {
        let p = palette();
        let draft = self.drafts.get(&self.page.id);
        let data = self.data.as_deref();
        let current = self.current();
        let dynamic = self.page.scratch == Some(Kind::Dynamic) || current.is_some_and(dynamic);
        let go_back = self.page.root != self.page.id;
        let head = row()
            .flex_1()
            .min_w_0()
            .gap(zoom_px(10.))
            .when(go_back, |d| {
                d.child(
                    glyph_button("back-flow", "Back to the workflow", "arrow-left")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.navigate(&s.page.root.clone(), true, w, cx);
                            s.show(cx)
                        }))
                        .children(self.marks.at("back")),
                )
            })
            .when(!go_back, |d| {
                d.child(icon(
                    if dynamic { "target" } else { "workflow" },
                    17.,
                    p.accent_strong,
                ))
            });
        let title = name.unwrap_or_else(|| {
            let text = if self.is_draft() {
                "New workflow"
            } else if let Some(d) = data {
                d.run.title.as_str()
            } else {
                current.map_or("Workflow", |s| &s.title)
            };
            title(text.to_string(), 16., p.txt).truncate()
        });
        let mut sub = row().gap(zoom_px(5.)).min_w_0();
        if let Some(draft) = draft {
            let mut parts = vec![labels::count(draft.body.graph.nodes.len(), "step")];
            if draft.body.automatic == Some(false) {
                parts.push("Automatic runs off".into())
            }
            if draft.saving() || draft.dirty && draft.error.is_none() {
                parts.push("Saving…".into())
            }
            sub = sub.child(label(parts.join(" · "), 12., p.muted).min_w_0().truncate());
            let blocking = self
                .issues
                .iter()
                .filter(|i| i.blocking)
                .collect::<Vec<_>>();
            if !blocking.is_empty() {
                let caption = format!("{} to fix", blocking.len());
                let detail = blocking
                    .iter()
                    .map(|i| i.message.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                sub = sub.child(
                    command("show-flow-issues", caption.clone(), ButtonKind::Quiet)
                        .px(zoom_px(4.))
                        .gap(zoom_px(4.))
                        .flex_none()
                        .child(icon("circle-alert", 13., p.orange))
                        .child(label(caption, 12., p.orange))
                        .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                        .on_click(cx.listener(|s, _, _, cx| s.panel(Pane::Definition, cx))),
                );
            }
        } else if let Some(data) = data {
            let run = &data.run;
            let driver = self
                .registry
                .index
                .leases
                .get(&self.page.id)
                .filter(|l| run.active() && l.expires_at > millis())
                .map(|l| self.catalog.computer_name(&l.holder))
                .filter(|s| !s.is_empty())
                .map_or(String::new(), |s| format!("on {s}"));
            let tint = match run.status.as_str() {
                "running" => p.accent_text,
                "completed" => p.green,
                "failed" => p.alert,
                "paused" => p.orange,
                _ => p.muted,
            };
            let line = labels::join([run.detail.as_str(), driver.as_str()]);
            sub = sub
                .child(label(labels::run_status(&run.status), 12., tint).flex_none())
                .when(!line.is_empty(), |d| {
                    d.child(
                        label(format!("· {line}"), 12., p.muted)
                            .min_w_0()
                            .truncate(),
                    )
                });
        } else if let Some(kind) = self.page.scratch {
            sub = sub.child(label(kind.label(), 12., p.muted))
        }
        head.child(
            col()
                .min_w_0()
                .flex_1()
                .justify_center()
                .min_h(control_px(if sizes.phone { 40. } else { 38. }))
                .child(title)
                .child(sub),
        )
    }
    fn tools(&self, sizes: Sizes, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut bar = row()
            .gap(zoom_px(if sizes.phone { 4. } else { 7. }))
            .flex_none();
        let compact = sizes.narrow;
        if self.drafts.contains_key(&self.page.id) {
            let button =
                control("run", "Run", "play", true, compact, false).children(self.marks.at("run"));
            let blocked = self.issues.iter().any(|i| i.blocking);
            bar = bar
                .child(if blocked {
                    inert(button)
                        .tooltip(|w, cx| Tooltip::new("Fix what the steps show first").build(w, cx))
                } else if self.starting() || self.run_after_save.is_some() {
                    inert(button)
                } else {
                    button.on_click(cx.listener(|s, _, w, cx| s.start(w, cx)))
                })
                .child(
                    glyph_button("workflow-settings", "Workflow settings", "settings-2")
                        .children(self.marks.at("settings"))
                        .when(self.page.pane == Pane::Definition, |d| d.bg(rgb(p.fill)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.panel(
                                if s.page.pane == Pane::Definition {
                                    Pane::Closed
                                } else {
                                    Pane::Definition
                                },
                                cx,
                            )
                        })),
                );
        }
        if let Some(data) = &self.data {
            let active = data.run.active();
            let busy = self.pending.get(&self.page.id).is_some_and(|ops| {
                ops.iter()
                    .any(|p| matches!(p, Pending::Command | Pending::Remove(_)))
            });
            if active {
                let paused = data.run.status == "paused";
                let pause = if paused {
                    control("resume", "Resume", "circle-play", false, compact, false)
                        .children(self.marks.at("resume"))
                } else {
                    control("pause", "Pause", "circle-pause", false, compact, false)
                        .children(self.marks.at("pause"))
                };
                let stop = control("stop", "Stop", "circle-stop", false, compact, false)
                    .children(self.marks.at("stop"));
                bar = bar
                    .child(if busy {
                        inert(pause)
                    } else {
                        pause.on_click(cx.listener(move |s, _, _, cx| {
                            s.command(if paused { "resume" } else { "pause" }, None, None, cx)
                        }))
                    })
                    .child(if busy {
                        inert(stop)
                    } else {
                        stop.on_click(cx.listener(|s, _, w, cx| s.dialog(Dialog::Stop, w, cx)))
                    });
            } else {
                let delete = glyph_button("delete-run", "Delete this run", "trash")
                    .children(self.marks.at("delete-run"));
                bar = bar.child(if busy {
                    inert(delete)
                } else {
                    delete.on_click(cx.listener(|s, _, w, cx| s.remove_dialog(w, cx)))
                });
            }
            let waiting = self.current().map_or(0, |s| s.questions);
            let open = matches!(self.page.pane, Pane::History(_));
            bar = bar.child(
                control(
                    "show-history",
                    "History",
                    "rotate-ccw-clock",
                    false,
                    compact,
                    open,
                )
                .children(self.marks.at("history"))
                .when(waiting > 0, |d| {
                    d.relative().child(
                        center()
                            .absolute()
                            .top(zoom_px(-4.))
                            .right(zoom_px(-3.))
                            .rounded_full()
                            .min_w(zoom_px(15.))
                            .bg(rgb(p.orange))
                            .child(title(waiting.to_string(), 10., p.bg)),
                    )
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.panel(
                        if open {
                            Pane::Closed
                        } else {
                            Pane::History(None)
                        },
                        cx,
                    )
                })),
            );
        }
        let runs = self.registry.runs.get(&self.page.root);
        if runs.is_some_and(|runs| !runs.is_empty()) {
            bar = bar.child(self.list.clone());
        }
        if !self.is_draft()
            && self
                .summary(&self.page.root)
                .is_some_and(|s| s.kind == "definition" || s.chat.is_some())
        {
            bar = bar.child(
                control(
                    "toggle-flow-chat",
                    "Chat",
                    "message-square",
                    false,
                    compact,
                    self.page.chat_open,
                )
                .on_click(cx.listener(|s, _, w, cx| s.toggle_chat(w, cx))),
            );
        }
        bar
    }
    fn grip(&self, size: Sizes, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("workflow-divider")
            .w(zoom_px(9.))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .hover(|d| d.bg(rgba(palette().hover)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.size.drag = Some((f32::from(e.position.x), size.side));
                    cx.notify();
                    cx.stop_propagation()
                }),
            )
    }
    fn end_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.size.drag.take().is_some() {
            if let Some(side) = self.size.side {
                self.preference("workflow-side-width", json!(side), cx)
            }
            cx.notify()
        }
    }
    fn problem(&self, cx: &Context<Self>) -> Option<Div> {
        let save = self
            .drafts
            .get(&self.page.id)
            .and_then(|d| d.error.as_deref());
        let message = save.unwrap_or_else(|| labels::nonempty(&self.error, &self.service_error));
        if self.modal.is_some() || message.is_empty() {
            return None;
        }
        let p = palette();
        let notice = row()
            .flex_none()
            .gap(zoom_px(8.))
            .rounded(radius(8.))
            .p(zoom_px(8.))
            .bg(rgb(p.layer))
            .border_1()
            .border_color(rgba(token_rgba("danger-border")))
            .child(icon("circle-alert", 15., p.alert))
            .child(
                label(message.to_string(), 13., p.alert)
                    .id("workflow-error")
                    .role(Role::Alert)
                    .flex_1()
                    .min_w_0(),
            );
        Some(if save.is_some() {
            notice.child(
                text_button("retry-save", "Retry", ButtonKind::Secondary)
                    .children(self.marks.at("retry"))
                    .on_click(cx.listener(|s, _, _, cx| s.save(&s.page.id.clone(), cx))),
            )
        } else if self.error.is_empty() {
            notice.child(
                text_button("refresh-flow", "Retry", ButtonKind::Secondary).on_click(
                    cx.listener(|_, _, _, cx| cx.emit(Event::Action(WorkflowAction::Refresh))),
                ),
            )
        } else {
            notice.child(
                glyph_button("clear-flow-error", "Dismiss", "x").on_click(cx.listener(
                    |s, _, _, cx| {
                        s.error.clear();
                        cx.notify()
                    },
                )),
            )
        })
    }
}
impl Render for Workflows {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.page.visible {
            return div().size_full().into_any_element();
        }
        let p = palette();
        let wide = if self.size.width > 0. {
            self.size.width
        } else {
            f32::from(w.viewport_size().width)
        };
        let history = matches!(self.page.pane, Pane::History(_));
        let sizes = Sizes::layout(wide, self.size.side, history, f32::from(ui_px(1.)));
        let draft = self.drafts.get(&self.page.id);
        let mut form = self.fields.form(Scope::Page, &self.marks, w, cx);
        let name = draft.map(|d| {
            form.text(
                Edit::Name,
                Text::new("Workflow name", &d.body.name).inline(),
            )
            .font_weight(FontWeight::SEMIBOLD)
        });
        let inspector = draft.and_then(|d| {
            inspector::render(
                &mut form,
                d,
                &self.page.pane,
                &self.catalog,
                &self.registry.index,
                &self.issues,
                &self.scroll,
            )
        });
        drop(form);
        let heading = self.heading(name, sizes, cx);
        let tools = self.tools(sizes, cx);
        let toolbar = if sizes.phone && !self.is_draft() {
            let handle = w.use_keyed_state("workflow-actions-scroll", cx, |_, _| {
                ScrollHandle::default()
            });
            let scroll = handle.read(cx).clone();
            col()
                .gap(zoom_px(5.))
                .w_full()
                .flex_none()
                .child(heading)
                .child(
                    div()
                        .w_full()
                        .relative()
                        .child(
                            div()
                                .id("workflow-actions")
                                .w_full()
                                .overflow_x_scroll()
                                .track_scroll(&scroll)
                                .child(tools),
                        )
                        .children(crate::controls::pan::horizontal(&scroll)),
                )
        } else {
            row()
                .gap(zoom_px(8.))
                .w_full()
                .flex_none()
                .child(heading)
                .child(tools)
        };
        let mut area = div()
            .flex()
            .flex_row()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        let ready = draft.is_some() || self.data.is_some() || self.is_draft();
        let panel = if history {
            self.history_panel(w, cx)
        } else {
            inspector
        };
        if panel.is_none() || sizes.beside {
            area = area.child(if ready {
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.surface.clone())
            } else {
                center().flex_1().min_w_0().h_full().child(label(
                    if self.current().is_some()
                        || self.registry.index.mode == "loading"
                        || self.registry.index.mode.is_empty()
                    {
                        "Opening…"
                    } else {
                        "This workflow is no longer saved."
                    },
                    13.,
                    p.muted,
                ))
            });
        }
        if let Some(panel) = panel {
            if sizes.beside {
                area = area.child(self.grip(sizes, cx));
            }
            area = area.child(
                div()
                    .flex_none()
                    .h_full()
                    .min_w_0()
                    .when(sizes.beside, |d| d.w(ui_px(sizes.side)))
                    .when(!sizes.beside, |d| d.w_full())
                    .child(panel),
            );
        }
        let weak = cx.entity().downgrade();
        let last = self.size.width;
        let measure = canvas(
            move |b, win, _| {
                let width = f32::from(b.size.width);
                if width > 0. && (width - last).abs() > 0.2 {
                    win.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            s.size.width = width;
                            cx.notify()
                        });
                    });
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0();
        let mut body = col()
            .id("workflows")
            .role(Role::Group)
            .aria_label("Workflow")
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .px(zoom_px(if sizes.phone { 10. } else { 20. }))
            .pt(zoom_px(12.))
            .pb(zoom_px(if sizes.phone { 10. } else { 16. }))
            .gap(zoom_px(10.))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && s.escape(w, cx) {
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }))
            .child(measure)
            .child(toolbar)
            .children(self.problem(cx))
            .child(area);
        if self.size.drag.is_some() {
            body = body.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor_col_resize()
                    .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                        if let Some((x, start)) = s.size.drag {
                            s.size.side = Some(
                                sizes.clamp(start + (x - f32::from(e.position.x)) / sizes.scale),
                            );
                            cx.notify()
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag)),
            );
        }
        body.children(self.draw_dialog(w, cx)).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Sizes;
    #[test]
    fn history_and_step_settings_share_a_width_but_overlay_at_distinct_thresholds() {
        let size = |width, history| Sizes::layout(width, None, history, 1.);
        assert_eq!(size(1550., false).side, 480.);
        assert_eq!(size(900., false).side, 360.);
        assert_eq!(size(950., true).side, 400.);
        assert!(!size(560., true).beside);
        assert!(size(565., true).beside);
        assert!(!size(816., false).beside);
        assert!(!Sizes::layout(905., Some(800.), false, 1.2).beside);
        assert!(Sizes::layout(905., Some(800.), false, 1.).side < 700.);
    }
}
