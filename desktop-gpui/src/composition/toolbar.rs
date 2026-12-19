//! Conversation editor and action row. Model, Reasoning and Send form one
//! group, while a narrow tool row uses the same stamp and level marks as 1.x.
use super::delivery::SendState;
use super::*;
use crate::controls::{self, ButtonKind};
use domain::replies::reasoning_name;

pub(super) use crate::controls::text_width as measure;

fn queued_preview(item: &domain::Queued) -> String {
    // Display shorthand only. Bound preview work on long prompts without
    // touching the actual text or attachments in the shared queue.
    let mut out = String::new();
    let mut space = false;
    let mut count = 0;
    for ch in item.text.chars() {
        if ch.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            count += 1;
            space = false;
        }
        if count >= 120 {
            if count > 120 {
                out.pop();
            }
            out.pop();
            out.push('…');
            break;
        }
        out.push(ch);
        count += 1;
    }
    if out.is_empty() {
        out.push_str("Image message");
    }
    let n = item.list("images").len();
    if n > 0 {
        out.push_str(&format!(" ({n} image{})", if n == 1 { "" } else { "s" }));
    }
    out
}

fn dim(button: Stateful<Div>, enabled: bool) -> Stateful<Div> {
    button.when(!enabled, |d| {
        d.opacity(0.48)
            .cursor_default()
            .tab_stop(false)
            .aria_disabled(true)
    })
}
fn fast_tip(ws: &Workspace) -> String {
    let Some(model) = ws.model() else {
        return "Fast mode".into();
    };
    match model["fastModeBlocked"].as_str() {
        Some("free") => "Fast mode requires a paid subscription".into(),
        Some("extra_usage_disabled") => "Fast mode requires usage credits".into(),
        Some("preference") => "Fast mode has been disabled by your organization".into(),
        _ => model["fastModeDetail"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|v| format!("Fast mode · {v}"))
            .unwrap_or_else(|| "Fast mode · Costs more usage".into()),
    }
}
fn action_size(phone: bool) -> Pixels {
    if phone { zoom_px(44.) } else { control_px(32.) }
}
// Match the 1.x phone composer-area and composer-bottom, including the
// negative tool-row margins. The row has a 1px border and 6px left /
// 5px right padding, so its send button lines up in both states.
const PHONE_INSET: f32 = 12.;
const PHONE_TOOLS_INSET: f32 = 2. + 6. + 5.;

fn tool_width(inside: f32, count: usize, steer: f32, model: f32, reasoning: f32) -> f32 {
    // Model, Reasoning and Send always stay together. Below the 1.x
    // 27px basis, let that whole group wrap, then give the tools back
    // the space it released. Steer keeps its own slot on the first row.
    let send = 44. + 4. + model + 2. + reasoning + 2.;
    let each = |free: f32| (free / count.max(1) as f32 - 2.).floor();
    let all = each(inside - send - steer);
    if all < 27. { each(inside - steer) } else { all }.clamp(27., 44.)
}
fn tool_size(b: Stateful<Div>, width: Pixels, phone: bool) -> Stateful<Div> {
    b.w(width).h(action_size(phone)).flex_none()
}
impl Studio {
    pub(super) fn composer_button(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let id = id.into();
        let session = self.session;
        controls::command(id.clone(), name, ButtonKind::Quiet)
            .relative()
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(id))
            })
            .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                if s.session == session {
                    run(s, w, cx);
                }
                cx.stop_propagation();
                cx.notify();
            }))
    }
    fn submit_button(&self, state: SendState, phone: bool, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let stop = state.stop;
        let waiting = state.busy && self.ws().can_take_over(&self.ws().active);
        let name = if state.stopping {
            "Stopping…"
        } else if stop {
            "Stop response"
        } else if state.busy && !waiting && !state.direct {
            "Queue message"
        } else {
            "Send message"
        };
        let tip = if !stop && state.direct {
            "Send to the running reply"
        } else if !stop && state.busy && !waiting {
            "Send after this reply"
        } else {
            name
        };
        let enabled = if stop { !state.stopping } else { state.send };
        let session = self.session;
        let kind = if stop {
            ButtonKind::Secondary
        } else if enabled {
            ButtonKind::Primary
        } else {
            ButtonKind::Quiet
        };
        // The tooltip belongs to this action. Discard it when a click
        // turns Send into Stop while the pointer remains over the button.
        let mut button = controls::command(
            if state.stopping {
                "submit-stopping"
            } else if stop {
                "submit-stop"
            } else if state.direct {
                "submit-steer"
            } else if state.busy && !waiting {
                "submit-queue"
            } else {
                "submit"
            },
            name,
            kind,
        )
        .relative()
        .size(action_size(phone))
        .flex_none()
        .rounded(radius(11.))
        .when_some(self.ws().inspect.as_ref(), |d, probe| {
            d.child(probe.bounds("submit".into()))
        })
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx));
        if !enabled {
            button = button
                .aria_disabled(true)
                .tab_stop(false)
                .cursor_default()
                .when(!stop, |d| d.bg(rgba(p.active)));
        }
        if state.stopping {
            button = button.child(spinning(self.motion, p.muted));
        } else {
            button = button.child(appear(
                center().w_full().child(icon(
                    if stop { "circle-stop" } else { "arrow-up" },
                    19.,
                    if stop {
                        p.txt
                    } else if enabled {
                        p.accent_fg
                    } else {
                        p.dim
                    },
                )),
                if stop {
                    "submit-stopping"
                } else {
                    "submit-arrow"
                },
                self.motion,
            ));
        }
        button.on_click(cx.listener(move |s, event: &ClickEvent, w, cx| {
            cx.stop_propagation();
            if session != s.session
                || !enabled
                || event.click_count() > 1
                || s.ws().send_state().stop != stop
            {
                return;
            }
            if stop {
                if s.ws().may_stop() {
                    s.stop_message(w, cx);
                }
            } else {
                s.send_message(false, w, cx);
            }
            cx.notify();
        }))
    }
    // A run's worker has no composer. Reuse the same disabled triggers in
    // the chat toolbar, including the provider's model mark and level name.
    pub(super) fn worker_levels(&self, phone: bool, cx: &mut Context<Self>) -> [Div; 2] {
        let levels = self.ws().reasoning_stops(cx);
        let fixed = |inside: AnyElement| {
            row()
                .max_w_full()
                .min_w_0()
                .flex_none()
                .gap(zoom_px(3.))
                .pl(zoom_px(3.))
                .child(
                    div()
                        .w(px(1.))
                        .h(control_px(16.))
                        .bg(rgb(palette().strong))
                        .flex_none(),
                )
                .child(inside)
        };
        [
            fixed(
                self.choice_button(true, None, cx)
                    .max_w(ui_px(if phone { 150. } else { 220. }))
                    .into_any_element(),
            ),
            fixed(dim(self.level_button(None, phone, &levels, cx), false).into_any_element()),
        ]
    }
    fn level_button(
        &self,
        compact_width: Option<Pixels>,
        phone: bool,
        levels: &[&str],
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ws = self.ws();
        let choice = ws.reasoning_choice(cx);
        let persistent = choice == "persistent";
        let caption = reasoning_name(choice);
        let tip = format!("Reasoning · {caption}");
        let level = levels
            .iter()
            .position(|&name| name == choice)
            .unwrap_or_default();
        let p = palette();
        let anchor = ws.writing.slider.anchor.clone();
        let mut button = self
            .composer_button("effort", "Reasoning", cx, |s, w, cx| {
                if !options::offer_model(s.ws(), cx) || s.ws().reasoning_stops(cx).len() < 2 {
                    return;
                }
                if s.ws().panel == Some(Panel::Effort) {
                    s.dismiss_panel(w, cx);
                } else {
                    s.show_panel(Panel::Effort, w, cx);
                }
            })
            .aria_value(caption.clone())
            .aria_expanded(ws.panel == Some(Panel::Effort))
            .when_some(ws.writing.slider.trigger.as_ref(), |d, f| d.track_focus(f))
            .h(action_size(phone))
            .gap(zoom_px(6.))
            .relative()
            .child(
                canvas(|_, _, _| (), move |bounds, _, _, _| anchor.set(bounds))
                    .absolute()
                    .inset_0(),
            )
            .child(icon(
                if persistent { "infinity" } else { "brain" },
                16.,
                p.muted,
            ));
        let Some(width) = compact_width else {
            return button
                .px(zoom_px(7.))
                .child(label(caption, 13., p.txt))
                .child(icon("chevron-down", 12., p.dim));
        };
        if level > 0 && !persistent {
            let marks = levels
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(_, id)| **id != "persistent")
                .map(|(i, _)| {
                    div()
                        .size(zoom_px(3.))
                        .rounded_full()
                        .bg(rgb(p.muted))
                        .opacity(if i <= level { 1. } else { 0.3 })
                });
            button = button.child(
                row()
                    .w_full()
                    .justify_center()
                    .absolute()
                    .bottom((action_size(phone) - zoom_px(30.)) * 0.5)
                    .gap(zoom_px(2.))
                    .children(marks),
            );
        }
        button
            .w(width)
            .flex_none()
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
    }
    fn compose_tools(&self, width: f32, phone: bool, w: &Window, cx: &mut Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let single = Self::small_composer(w);
        let small = single || width < f32::from(ui_px(320.));
        let state = ws.send_state();
        let levels = ws.reasoning_stops(cx);
        let reserve_fast =
            !ws.store.models.contains_key(ws.connection()) && ws.authenticated(ws.connection());
        let compact = zoom_px(
            (0.084 * f32::from(w.fully_visible_bounds().size.width) / zoom()).clamp(32., 36.),
        );
        let model_width = small.then(|| self.compact_model_width(w, cx).max(compact));
        let tool_width = if single {
            let controls = 3
                + usize::from(ws.offers_fast() || reserve_fast)
                + ws.repos.view.read(cx).tool_count();
            zoom_px(tool_width(
                width / f32::from(zoom_px(1.)) - PHONE_TOOLS_INSET,
                controls,
                if state.show_steer {
                    f32::from(control_px(32.)) / zoom() + 2.
                } else {
                    0.
                },
                f32::from(model_width.unwrap_or(compact)) / zoom(),
                f32::from(compact) / zoom(),
            ))
        } else {
            action_size(false)
        };
        let target = small.then(|| size(tool_width, action_size(phone)));
        let repository = hooks::repository_controls(
            ws,
            single,
            single.then(|| size(tool_width, action_size(phone))),
            cx,
        );
        let fast = ws.settings().flag("fastMode");
        let mut line = row()
            .w_full()
            .flex_none()
            .gap_x(zoom_px(2.))
            .gap_y(zoom_px(4.))
            .flex_wrap()
            // The composer column already contributes four pixels.
            .mt(zoom_px(
                if Self::short_keyboard(w) || Self::short_desktop(w) {
                    0.
                } else {
                    4.
                },
            ));
        let fresh_flow = ws.selected().is_none()
            && ws
                .fresh
                .extra
                .get("workflow")
                .is_some_and(|v| !v["id"].is_string());
        if fresh_flow {
            if let Some(driver) = ws
                .workflow_view()
                .and_then(|view| crate::workflows::driver_button(view, cx))
            {
                line = line.child(driver);
            }
        } else {
            line = line.child(self.choice_button(false, target, cx));
        }
        if ws.offers_fast() {
            let tip = fast_tip(ws);
            let blocked = ws.model().is_some_and(|m| m["fastModeBlocked"].is_string());
            let session = self.session;
            let fast_button = self.action_base("fast-mode", "Fast mode", cx, move |s, w, cx| {
                if s.session != session || !s.ws().offers_fast() {
                    return;
                }
                let mut next = s.ws().settings().clone();
                next.extra
                    .insert("fastMode".into(), json!(!next.flag("fastMode")));
                s.update_settings(next, false, w, cx);
            });
            let b = controls::toggle_icon(fast_button, "zap", fast, blocked, true)
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx));
            line = line.child(tool_size(b, tool_width, phone));
        } else if reserve_fast {
            line = line.child(div().w(tool_width).h(action_size(phone)));
        }
        line = line.children(repository.compare);
        let paper = self
            .composer_button("attach-image", "Attach images", cx, |s, w, cx| {
                if !s.ws().starting() {
                    s.pick_images(w, cx)
                }
            })
            .tooltip(|w, cx| Tooltip::new("Attach images").build(w, cx))
            .child(icon("paperclip", 17., p.muted));
        let templates = self
            .composer_button("templates", "Templates", cx, |s, w, cx| {
                if !s.ws().starting() {
                    s.show_panel(Panel::Templates, w, cx)
                }
            })
            .tooltip(|w, cx| Tooltip::new("Templates").build(w, cx))
            .child(icon("file-text", 16., p.muted));
        line = line
            .child(tool_size(dim(paper, !ws.starting()), tool_width, phone))
            .child(tool_size(dim(templates, !ws.starting()), tool_width, phone))
            .children(repository.branch);
        if state.show_steer {
            let word = width
                >= f32::from(ui_px(if small { 450. } else { 618. })) + measure("Steer", 13., w);
            let tip = if state.steering {
                "Sending…"
            } else if !ws.drafts.text(&ws.key()).trim().is_empty() && !state.steer {
                "Images, mentions and commands wait for the next reply"
            } else {
                "Send to the running reply"
            };
            let mut b = self
                .composer_button(
                    "steer",
                    if state.steering {
                        "Sending…"
                    } else {
                        "Steer"
                    },
                    cx,
                    |s, w, cx| s.send_message(true, w, cx),
                )
                .border_1()
                .border_color(rgba(token_rgba("border-strong")))
                .bg(rgb(p.layer))
                .rounded(radius(8.))
                .h(control_px(32.))
                .gap(zoom_px(7.))
                .px(zoom_px(7.))
                .min_w(control_px(32.))
                .flex_none()
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx));
            if state.steering {
                b = b.child(spinning(self.motion, p.muted));
            } else {
                b = b.child(icon("ship-wheel", 16., p.txt));
            }
            if word {
                b = b.child(label("Steer", 13., p.txt)).px(zoom_px(11.));
            }
            let steering = row()
                .flex_grow(1.)
                .justify_end()
                .min_h(action_size(phone))
                .child(dim(b, state.steer || state.steering));
            line = line.child(if self.motion {
                steering
                    .with_animation(
                        ("show-steer", self.session),
                        Animation::new(Duration::from_millis(180)),
                        |v, t| v.opacity(css_ease(t)),
                    )
                    .into_any_element()
            } else {
                steering.into_any_element()
            });
        }
        let group = row()
            .ml_auto()
            .gap(zoom_px(if single { 2. } else { 5. }))
            .min_w_0()
            .max_w_full()
            .child(self.choice_button(
                true,
                model_width.map(|width| size(width, action_size(phone))),
                cx,
            ))
            .child(dim(
                self.level_button(small.then_some(compact), phone, &levels, cx),
                levels.len() > 1 && options::offer_model(ws, cx),
            ))
            .child(
                self.submit_button(state, phone, cx)
                    .ml(zoom_px(if single { 4. } else { 6. })),
            );
        line.child(group)
    }

    // Match the message typography and the phone's minimum input size.
    // Measurement and drawing must agree across changes in zoom or font.
    pub(super) fn composer_metrics(phone: bool) -> (Pixels, Pixels) {
        let mut size = chat_px(14.);
        if phone {
            size = size.max(zoom_px(16.));
        }
        (size, size * (line_spacing() - 0.15).max(1.))
    }

    pub(in crate::workspace) fn editor(
        &self,
        space: f32,
        narrow: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ws = self.ws();
        let phone = Self::composer_phone(w);
        let single = Self::small_composer(w);
        let short = Self::short_desktop(w);
        let keyboard = Self::short_keyboard(w) || short;
        let p = palette();
        let width = chat_width(
            (space
                - f32::from(zoom_px(if single {
                    2. * PHONE_INSET
                } else if narrow {
                    24.
                } else {
                    80.
                })))
            .max(1.),
        );
        let key = ws.key();
        let mut area = col().w(px(width)).gap(zoom_px(6.)).min_h_0();
        let setup = || {
            row()
                .relative()
                .flex_none()
                .gap(zoom_px(9.))
                .px(zoom_px(12.))
                .min_h(control_px(36.))
                .mb(zoom_px(4.))
                .rounded(radius(10.))
                .border_1()
                .border_color(rgba(token_rgba("warning-border")))
                .bg(rgba(token_rgba("warning-soft")))
        };
        let unavailable = if let Some(name) = ws.offline_computer() {
            Some(("offline-computer", format!("{name} is offline.")))
        } else if ws.selected().is_none() && ws.location().is_none() {
            let message = if ws.computer_id().is_empty() {
                "Choose a computer."
            } else {
                "This computer has no available execution environment."
            };
            Some(("missing-location", message.into()))
        } else {
            None
        };
        if let Some((id, message)) = unavailable {
            area = area.child(
                setup()
                    .py(zoom_px(8.))
                    .when_some(ws.inspect.as_ref(), |d, probe| {
                        d.child(probe.bounds(id.into()))
                    })
                    .child(icon("laptop", 15., p.orange))
                    .child(
                        label(message, 12., p.sub)
                            .id("computer-unavailable")
                            .role(Role::Status)
                            .flex_1()
                            .min_w_0(),
                    ),
            );
        } else if (!cfg!(target_family = "wasm") || !ws.connection().is_empty())
            && let Some(e) = ws.reason(ws.connection())
        {
            area = area.child(
                setup()
                    .child(icon("triangle-alert", 14., p.orange))
                    .child(label(e, 12., p.sub).py(zoom_px(8.)).flex_1().min_w_0())
                    .child(
                        self.composer_button("fix", "Open Connections", cx, |s, w, cx| {
                            s.visit(Page::Connections, w, cx)
                        })
                        .child(label("Open Connections", 12., p.accent)),
                    ),
            );
        }
        area = area
            .children(self.undone_notice(cx))
            .children(self.goal_strip(narrow, cx))
            .children(hooks::repository_rows(ws, cx));
        let mut queued = ws.store.queue(&ws.active).peekable();
        if queued.peek().is_some() {
            let mut list = col()
                .w_full()
                .flex_none()
                .gap(zoom_px(4.))
                .id("pending-queue")
                .max_h(w.fully_visible_bounds().size.height * 0.19)
                .overflow_y_scroll();
            for pending in queued {
                let id = pending.id.clone();
                let held = pending.flag("held");
                let sending = ws.handoffs.sending(&id);
                let badge = if sending {
                    "Sending now"
                } else if held {
                    "Not sent"
                } else if ws.active_run().is_some() {
                    "After this reply"
                } else {
                    "Queued"
                };
                let item = row()
                    .w_full()
                    .flex_none()
                    .gap(zoom_px(8.))
                    .p(zoom_px(4.))
                    .pl(zoom_px(10.))
                    .rounded(radius(8.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgba(token_rgba("hover")))
                    .child(
                        row()
                            .flex_none()
                            .h(ui_px(18.))
                            .px(zoom_px(7.))
                            .rounded_full()
                            .bg(rgba(token_rgba(if held {
                                "warning-soft"
                            } else {
                                "accent-soft"
                            })))
                            .child(
                                label(
                                    badge,
                                    11.,
                                    if held { p.orange } else { token("accent-text") },
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(
                        label(queued_preview(pending), 13., p.sub)
                            .min_w_0()
                            .truncate()
                            .flex_1(),
                    )
                    .child(dim(
                        self.composer_button(
                            format!("unqueue-{id}"),
                            "Return queued message to the composer",
                            cx,
                            move |s, w, cx| s.take_back(&id, w, cx),
                        )
                        .size(control_px(if phone { 32. } else { 24. }))
                        .child(icon("x", 13., p.muted))
                        .tooltip(|w, cx| Tooltip::new("Return to the composer").build(w, cx)),
                        !sending,
                    ));
                list = list.child(item);
            }
            area = area.child(list);
        }
        let focus = self.compose.focus_handle(cx).is_focused(w);
        let resting = phone && ws.selected().is_some() && ws.resting && !focus;
        let mut frame = col()
            .w_full()
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgba(token_rgba(if focus {
                "accent-border"
            } else {
                "border-strong"
            })))
            .rounded(radius(if single { 14. } else { 18. }))
            .shadow_md()
            .gap(zoom_px(4.))
            .when(focus, |d| {
                d.shadow(vec![BoxShadow {
                    color: rgba(token_rgba("focus-glow")).into(),
                    blur_radius: px(0.),
                    spread_radius: zoom_px(3.),
                    offset: Point::default(),
                    inset: false,
                }])
            })
            .when(!resting, |d| {
                d.pt(zoom_px(if keyboard {
                    5.
                } else if single {
                    10.
                } else {
                    12.
                }))
                .pb(zoom_px(if keyboard {
                    3.
                } else if single {
                    5.
                } else {
                    10.
                }))
                .pl(zoom_px(if single { 6. } else { 10. }))
                .pr(zoom_px(if single { 5. } else { 10. }))
            });
        if let Some(images) = ws.attachments.get(&key).filter(|i| !i.is_empty()) {
            frame = frame.child(
                self.image_strip(images, Some(&key), cx)
                    .when(resting, |d| d.p(zoom_px(7.)))
                    .max_h(zoom_px(136.))
                    .id("pending-images")
                    .overflow_y_scroll(),
            );
        }
        if ws.uploads.get(&key).is_some_and(|n| *n > 0) {
            frame = frame.child(
                row()
                    .px(zoom_px(6.))
                    .gap(zoom_px(6.))
                    .child(spinning(self.motion, p.accent))
                    .child(label("Preparing images…", 12., p.sub)),
            );
        }
        let note = ws
            .writing
            .error
            .clone()
            .or_else(|| ws.writing.suggestions.notice());
        if let Some(message) = note {
            frame = frame.child(
                label(
                    message,
                    12.,
                    if ws.writing.error.is_some() {
                        p.orange
                    } else {
                        p.muted
                    },
                )
                .px(zoom_px(6.))
                .w_full(),
            );
        }
        let (size, line) = Self::composer_metrics(phone);
        if resting {
            let prompt = ws.drafts.text(&key);
            let first = if prompt.is_empty() {
                ws.composer_hint()
            } else {
                prompt
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(240)
                    .collect()
            };
            let expand = self
                .composer_button("expand", "Write a message", cx, |s, w, cx| {
                    let pos = s.ws().drafts.text(&s.ws().key()).len();
                    s.ws_mut().resting = false;
                    s.compose.update(cx, |edit, cx| {
                        edit.focus(w, cx);
                        edit.set_selected_range(pos..pos, cx);
                    });
                })
                .flex_1()
                .min_w_0()
                .justify_start()
                .h(zoom_px(54.).max(line + zoom_px(20.)))
                .pl(zoom_px(12.))
                .pr(zoom_px(4.))
                .child(
                    div()
                        .font_family(chat_font())
                        .text_size(size)
                        .text_color(rgb(if prompt.is_empty() { p.dim } else { p.txt }))
                        .truncate()
                        .min_w_0()
                        .child(first),
                );
            frame = frame.child(
                row()
                    .w_full()
                    .pr(zoom_px(5.))
                    .child(expand)
                    .child(self.submit_button(ws.send_state(), phone, cx)),
            );
        } else {
            // The multiline editor has its own internal padding, even
            // with appearance disabled. Choose a zero-height inset and
            // subtract its horizontal padding from the shared layout.
            let control = ControlSize::XSmall;
            let inset = control.input_px();
            let edit = Textarea::new(&self.compose)
                .appearance(false)
                .bordered(false)
                .aria_label("Message")
                .with_size(control)
                .p_0()
                .font_family(chat_font())
                .line_height(line)
                .text_size(size);
            let input = div()
                .w_full()
                .pt(zoom_px(2.))
                .pl((zoom_px(6.) - inset).max(px(0.)))
                .pr((zoom_px(if phone { 9. } else { 6. }) - inset).max(px(0.)))
                .relative()
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds("composer-text".into()))
                })
                .child(edit)
                .children(ws.writing.picker.clone());
            frame = frame
                .child(input)
                .child(self.compose_tools(width, phone, w, cx));
        }
        let content = frame
            .id("write-message")
            .role(Role::Group)
            .aria_label("Message composer")
            .when(phone && !resting && ws.selected().is_some(), |d| {
                d.on_mouse_down_out(cx.listener(|s, _: &MouseDownEvent, w, cx| {
                    let ws = s.ws();
                    if ws.panel.is_some()
                        || ws.writing.menus.as_ref().is_some_and(|m| m.open(cx))
                        || ws.media.preview.is_some()
                        || ws.time_overlay()
                        || ws
                            .writing
                            .picker
                            .as_ref()
                            .is_some_and(|p| p.read(cx).is_open())
                    {
                        return;
                    }
                    s.ws_mut().resting = true;
                    if s.compose.focus_handle(cx).is_focused(w) {
                        s.overlay_focus.focus(w, cx);
                    }
                    cx.notify();
                }))
            });
        // On a new chat the transcript is still empty. Use that room for
        // stacked meter values when all rows will fit, keeping a compact
        // strip while reading or using a narrow, scrollable editor.
        let detailed = short
            && ws.selected().is_none()
            && px(width) >= ui_px(340.)
            && w.fully_visible_bounds().size.height
                >= Self::bar_height(w) + Self::chat_bar_height(w) + control_px(152.);
        let meter = self.usage_strip(width, w, resting, keyboard && !detailed, cx);
        area = if resting && !keyboard {
            // There is no gap between the resting editor and its meter.
            // Keep the six-pixel separation above this pair for notices.
            area.child(col().w_full().flex_none().child(content).child(meter))
        } else {
            area.child(content).child(meter)
        };
        let editor = center()
            .w_full()
            .flex_none()
            .when(!keyboard, |d| d.pt(zoom_px(if phone { 8. } else { 10. })))
            // A scroll viewport clips the three-pixel focus glow even
            // before any content overflows. Keep it inside the scroll area.
            .when(short, |d| d.pt(zoom_px(5.)))
            .when(!phone && (!short || detailed), |d| d.pb(zoom_px(14.)))
            .when_some(ws.inspect.as_ref(), |d, probe| {
                d.relative().child(probe.bounds("composer-area".into()))
            })
            .child(area);
        if let Some((_, scroll)) = &ws.writing.keyboard_scroll {
            // A queue, attachments or a warning can exceed the entire
            // visible area over a landscape keyboard. Keep the actions
            // anchored while the content changes. A deliberate scroll
            // can still reach every chip without retracting the keyboard.
            if (scroll.max_offset().y + scroll.offset().y).abs() < px(1.) {
                scroll.scroll_to_bottom();
            }
            return div()
                .when_some(ws.inspect.clone(), |d, probe| {
                    // An absolute child scrolls with the content. The
                    // handle records the stationary clipping viewport.
                    let viewport = scroll.clone();
                    d.on_children_prepainted(move |_, _, _| {
                        probe.record("editor-scroll".into(), viewport.bounds());
                    })
                })
                .id("keyboard-composer")
                .w_full()
                .min_h_0()
                .max_h_full()
                .when(short, |d| {
                    let visible = w.fully_visible_bounds().size.height;
                    let header = Self::bar_height(w) + Self::chat_bar_height(w);
                    let reading = zoom_px(if ws.selected().is_none() {
                        0.
                    } else if Self::low_window(w) {
                        54.
                    } else {
                        48.
                    });
                    // Leave the send row entirely above the compact usage
                    // meter when scrolled to the end, including the frame
                    // inset, border and gap between these two controls.
                    let actions = action_size(phone) + zoom_px(12.) + Self::compact_usage_height(w);
                    d.max_h((visible - header - reading).max(actions))
                })
                .flex_none()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(editor)
                .into_any_element();
        }
        editor.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{PHONE_INSET, PHONE_TOOLS_INSET, tool_width};

    #[test]
    fn version_and_text_scale_share_the_touch_row_with_steer() {
        for width in [320., 360., 375., 390., 430., 480.] {
            for count in 3..=6 {
                for model in [32., 62., 82.] {
                    for steer in [0., 34.] {
                        let space = width - 2. * PHONE_INSET - PHONE_TOOLS_INSET;
                        let level = (0.084_f32 * width).clamp(32., 36.);
                        let tool = tool_width(space, count, steer, model, level);
                        let tools = (tool + 2.) * count as f32 + steer;
                        let send = 44. + 4. + model + 2. + level + 2.;
                        assert!((27.0..=44.).contains(&tool));
                        assert!(tools <= space);
                        assert!(
                            tools + send <= space
                                || (27. + 2.) * count as f32 + steer + send > space
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn phone_keeps_send_group_together_and_uses_available_space() {
        for width in [320., 360., 375., 390., 430., 480.] {
            for (count, steer) in [(3, false), (4, true), (5, false), (6, false)] {
                let space = width - 2. * PHONE_INSET - PHONE_TOOLS_INSET;
                let tool = tool_width(space, count, if steer { 34. } else { 0. }, 34., 34.);
                let used = (tool + 2.) * count as f32 + 120. + if steer { 34. } else { 0. };
                assert!((28.0..=44.).contains(&tool));
                if width == 320. && count == 6 {
                    assert!(
                        used > space,
                        "Wrap the send group below the tools on a small screen"
                    );
                } else {
                    assert!(used <= space, "{width}/{count}/{steer} uses {used}");
                }
            }
        }
    }
}
