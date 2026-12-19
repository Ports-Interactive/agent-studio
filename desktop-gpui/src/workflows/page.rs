//! The graph belongs to the workspace. Its header, inspector and run panel
//! respond to the space left by the sidebar, chat card and any open viewer.
use super::*;
use fields::{Scope, Text};

#[derive(Clone, Copy)]
struct Sizes {
    phone: bool,
    beside: bool,
    side: f32,
    sheet: f32,
    space: f32,
    scale: f32,
}
impl Sizes {
    fn layout(
        wide: f32,
        remembered: Option<f32>,
        history: bool,
        scale: f32,
        phone: bool,
        chat_open: bool,
    ) -> Self {
        let width = wide / scale;
        let narrow = width < 820.;
        let beside = if history { width > 560. } else { !narrow };
        let padding = if phone { 10. } else { 20. };
        let space = (width - if chat_open { padding } else { 2. * padding }).max(0.);
        let default = match (history, narrow) {
            (true, true) => (space * 0.48).round().min(340.),
            (true, false) => 400.,
            _ => (space * 0.36).round().clamp(360., 480.),
        };
        let mut y = Self {
            phone,
            beside,
            side: space,
            // A phone with no earlier panel has no persisted side gap.
            // Keep the graph available at its left, as WorkflowView does.
            sheet: if phone {
                (space * 0.48).min(340.)
            } else {
                remembered.unwrap_or(400.)
            },
            space,
            scale,
        };
        if beside {
            y.side = y.clamp(remembered.unwrap_or(default));
        }
        y
    }
    fn clamp(&self, pixels: f32) -> f32 {
        // Reserve the 10px gutter and 320px of readable canvas. As
        // PanelResize does, favor a 300px usable panel at the breakpoint.
        let max = (self.space - 10. - 320.).floor().max(300.);
        pixels.clamp(300., max).round()
    }
    // The side gap is based on page width, while the 40em history
    // overlay and 37.2em icon rules measure its inner container.
    fn beside_canvas(&self, history: bool) -> bool {
        self.beside && (!history || self.space > 40. * 14.)
    }
    fn overlay_width(&self, history: bool, requests: bool) -> f32 {
        let width = (self.space - 16.).max(0.);
        if !history {
            width.min(400.)
        } else if requests && self.phone {
            // A complete action sheet keeps answers, confirmation controls
            // and private forms reachable above the software keyboard.
            width
        } else {
            width.min(self.sheet)
        }
    }
    fn icons_only(&self) -> bool {
        self.space <= 37.2 * 14.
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
        .min_h(control_px(32.))
        .gap(zoom_px(6.))
        .when(compact, |d| {
            d.w(control_px(32.))
                .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
        })
        .when(!compact, |d| d.px(zoom_px(10.)))
        .when(matches!(key, "show-history" | "toggle-flow-chat"), |d| {
            d.aria_toggled(if active {
                Toggled::True
            } else {
                Toggled::False
            })
        })
        .when(active, |d| {
            d.bg(rgba(token_rgba("accent-soft")))
                .border_color(rgba(token_rgba("accent-border")))
                .text_color(rgb(p.accent_text))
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
        if self.size.cancel() {
            cx.notify()
        } else if self.modal.is_some() {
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
                        .size(control_px(32.))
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
            let text = if go_back
                && !dynamic
                && let Some(d) = data
            {
                let time = labels::local_time(&d.run.created_at, millis(), self.catalog.timezone());
                labels::join(["Run", &time])
            } else if let Some(d) = data {
                d.run.title.clone()
            } else {
                self.page_title(None).to_owned()
            };
            title(text, 16., p.txt).truncate()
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
        let mut bar = row().gap(zoom_px(6.)).flex_none();
        let compact = sizes.icons_only();
        let runs = self
            .registry
            .runs
            .get(&self.page.root)
            .is_some_and(|rows| !rows.is_empty());
        let picker = || {
            div()
                .relative()
                .max_w(ui_px(200.))
                .min_w_0()
                .child(self.list.clone())
                .children(self.marks.at("runs"))
        };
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
                .when(runs, |d| d.child(picker()))
                .child(
                    glyph_button("workflow-settings", "Workflow settings", "settings-2")
                        .size(control_px(32.))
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
            if runs {
                bar = bar.child(picker());
            }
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
                    .size(control_px(32.))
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
                    d.when(compact, |d| d.w_auto().px(zoom_px(8.))).child(
                        center()
                            .rounded_full()
                            .min_w(ui_px(18.))
                            .h(ui_px(18.))
                            .px(zoom_px(5.))
                            .bg(rgba(token_rgba("warning-soft")))
                            .child(title(waiting.to_string(), 10., p.orange)),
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
        let p = palette();
        // Capture from the first movement, even when the pointer has
        // already left the gutter before the next frame. The temporary
        // drag surface only paints a cursor and blocks underlying controls.
        let owner = cx.weak_entity();
        let listener = canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hit, w, _| {
                let target = owner.clone();
                w.on_mouse_event(move |e: &TouchDragEvent, phase, w, app| {
                    if phase != DispatchPhase::Bubble
                        || e.phase == TouchPhase::Started
                            && (w.default_prevented() || !hit.is_hovered_at(e.start_position, w))
                    {
                        return;
                    }
                    let _ = target.update(app, |s, cx| {
                        if e.phase == TouchPhase::Started {
                            s.size.grip.focus(w, cx);
                            s.begin_drag(e.start_position, true, size);
                        }
                        if s.size
                            .drag
                            .is_none_or(|d| !d.touch || d.origin != e.start_position)
                        {
                            return;
                        }
                        w.prevent_default();
                        cx.stop_propagation();
                        match e.phase {
                            TouchPhase::Started | TouchPhase::Moved => {
                                s.preview_drag(e.position.x, size, cx)
                            }
                            TouchPhase::Ended => s.end_drag(e.position.x, size, cx),
                            TouchPhase::Cancelled => {
                                s.size.cancel();
                                cx.notify();
                            }
                        }
                    });
                });
                let target = owner.clone();
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, _, app| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = target.update(app, |s, cx| {
                        if s.size.drag.is_none_or(|d| d.touch) {
                            return;
                        }
                        if !e.dragging() {
                            s.size.cancel();
                            cx.notify();
                        } else {
                            s.preview_drag(e.position.x, size, cx);
                        }
                    });
                });
                w.on_mouse_event(move |e: &MouseUpEvent, phase, _, app| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        let _ = owner.update(app, |s, cx| {
                            if s.size.drag.is_some_and(|d| !d.touch) {
                                s.end_drag(e.position.x, size, cx);
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id("workflow-divider")
            .child(listener)
            .role(Role::Splitter)
            .aria_label("Resize side panel")
            .aria_value(format!("{} pixels", size.side.round()))
            .track_focus(&self.size.grip)
            .tab_stop(true)
            .relative()
            .children(self.marks.at("resize-side"))
            .w(zoom_px(10.))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .hover(move |d| d.bg(rgba(p.hover)))
            .focus_visible(move |d| {
                d.bg(rgba(token_rgba("accent-soft")))
                    .border_color(rgb(p.accent))
                    .border_1()
            })
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if s.size.drag.is_some() {
                    return;
                }
                let step = if e.keystroke.modifiers.shift {
                    50.
                } else {
                    10.
                };
                // This grip sits to the left of its panel. Moving it left
                // enlarges the panel, unlike the grip beside an open chat.
                let width = match e.keystroke.key.as_str() {
                    "left" => Some(size.side + step),
                    "right" => Some(size.side - step),
                    "home" => Some(0.),
                    "end" => Some(size.space),
                    "enter" => None,
                    _ => return,
                };
                s.size.side = width.map(|n| size.clamp(n));
                s.save_width(cx);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    s.size.grip.focus(w, cx);
                    if e.click_count >= 2 {
                        s.size.side = None;
                        s.save_width(cx);
                    } else {
                        s.begin_drag(e.position, false, size);
                    }
                    cx.notify();
                    cx.stop_propagation()
                }),
            )
    }
    fn save_width(&mut self, cx: &mut Context<Self>) {
        self.size.touched = true;
        if let Some(side) = self.size.side {
            self.preference("workflow-side-width", json!(side), cx);
        } else {
            let answer = Store::device().remove("workflow-side-width");
            cx.spawn(async move |weak, cx| {
                if let Err(error) = answer.await {
                    let _ = weak.update(cx, |_, cx| cx.emit(Event::Flash(error)));
                }
            })
            .detach();
        }
    }
    fn begin_drag(&mut self, origin: Point<Pixels>, touch: bool, size: Sizes) {
        self.size.drag = Some(PanelDrag {
            origin,
            touch,
            width: size.side,
            previous: self.size.side,
        });
    }
    fn preview_drag(&mut self, x: Pixels, size: Sizes, cx: &mut Context<Self>) {
        if let Some(drag) = self.size.drag {
            let offset = f32::from(drag.origin.x - x) / size.scale;
            let side = Some(size.clamp(drag.width + offset));
            if self.size.side != side {
                self.size.side = side;
                cx.notify();
            }
        }
    }
    fn end_drag(&mut self, x: Pixels, size: Sizes, cx: &mut Context<Self>) {
        if let Some(drag) = self.size.drag.take() {
            let offset = f32::from(drag.origin.x - x) / size.scale;
            self.size.side = if offset.abs() < 0.5 {
                drag.previous
            } else {
                Some(size.clamp(drag.width + offset))
            };
            if drag.previous != self.size.side {
                self.save_width(cx)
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
        let sizes = Sizes::layout(
            wide,
            self.size.side,
            history,
            f32::from(ui_px(1.)),
            w.viewport_size().width <= zoom_px(600.),
            self.page.chat_open,
        );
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
                &self.registry,
                &self.issues,
                &self.scroll,
            )
        });
        drop(form);
        let heading = self.heading(name, sizes, cx);
        let tools = self.tools(sizes, cx);
        // Leave at least 150 interface pixels for the heading. On a
        // narrow graph the tools move below it, aligned to the end.
        let stacked = sizes.space < (if sizes.icons_only() { 490. } else { 660. });
        let toolbar = if stacked && !self.is_draft() {
            let handle = w.use_keyed_state("workflow-actions-scroll", cx, |_, _| {
                ScrollHandle::default()
            });
            let scroll = handle.read(cx).clone();
            col()
                .gap(zoom_px(10.))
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
                                .child(row().w_full().child(fill_space()).child(tools)),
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
            self.history_panel(
                sizes.overlay_width(true, false) < 270. && !sizes.beside_canvas(true),
                w,
                cx,
            )
        } else {
            inspector
        };
        // Keep the canvas mounted below a narrow panel. Changing the
        // selection must not lose the user's pan or zoom.
        let beside = sizes.beside_canvas(history);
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
        if let Some(panel) = panel {
            if beside {
                area = area.child(self.grip(sizes, cx));
            }
            area = area.child(
                div()
                    .flex_none()
                    .min_w_0()
                    .when(beside, |d| d.w(ui_px(sizes.side)).h_full())
                    .when(!beside, |d| {
                        d.absolute()
                            .right(zoom_px(8.))
                            .top(zoom_px(8.))
                            .bottom(zoom_px(8.))
                            .w(ui_px(
                                sizes.overlay_width(history, self.playback.has_requests()),
                            ))
                            .occlude()
                            .rounded(radius(12.))
                            .shadow_lg()
                    })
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
            .pr(zoom_px(if sizes.phone { 10. } else { 20. }))
            .when(!self.page.chat_open, |d| {
                d.pl(zoom_px(if sizes.phone { 10. } else { 20. }))
            })
            .pt(zoom_px(if sizes.phone { 8. } else { 12. }))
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
            body = body.child(div().absolute().inset_0().occlude().cursor_col_resize());
        }
        body.children(self.draw_dialog(w, cx)).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::Sizes;
    #[test]
    fn history_and_step_settings_share_a_width_but_overlay_at_distinct_thresholds() {
        let size = |width, history| Sizes::layout(width, None, history, 1., false, false);
        assert_eq!(size(1550., false).side, 480.);
        assert_eq!(size(900., false).side, 360.);
        assert_eq!(size(950., true).side, 400.);
        assert!(!size(560., true).beside);
        assert!(size(565., true).beside);
        // A 565px page has only 525px inside, so the CSS overlay
        // covers part of the graph even though the page could split.
        assert!(!size(565., true).beside_canvas(true));
        assert!(size(612., true).beside_canvas(true));
        assert_eq!(size(612., true).side, 300.);
        assert_eq!(size(900., false).clamp(f32::MAX), 530.);
        assert!(!size(565., true).icons_only());
        assert_eq!(size(565., true).overlay_width(false, false), 400.);
        assert_eq!(size(565., true).overlay_width(true, false), 400.);
        let phone = Sizes::layout(390., None, true, 1., true, false);
        assert!(phone.icons_only());
        assert_eq!(phone.overlay_width(true, true), 354.);
        assert_eq!(phone.overlay_width(true, false).round(), 178.);
        assert_eq!(phone.overlay_width(false, false), 354.);
        let resized = Sizes::layout(565., Some(700.), true, 1., false, false);
        assert_eq!(resized.overlay_width(true, false), 509.);
        let small = Sizes::layout(320., None, true, 1., true, false);
        assert_eq!(small.overlay_width(true, true), 284.);
        assert_eq!(Sizes::layout(390., None, true, 1., true, true).space, 380.);
        assert!(!size(816., false).beside);
        assert!(!Sizes::layout(905., Some(800.), false, 1.2, false, false).beside);
        assert!(Sizes::layout(905., Some(800.), false, 1., false, false).side < 700.);
    }
}
