use super::*;

pub(super) fn compact_number(value: f64) -> String {
    let (scale, unit) = if value >= 1_000_000. {
        (1_000_000., "M")
    } else if value >= 1000. {
        (1000., "K")
    } else {
        return format!("{value:.0}");
    };
    format!(
        "{}{unit}",
        format!("{:.1}", value / scale).trim_end_matches(".0")
    )
}
pub(super) fn meter(title_text: String, value: String, percent: Option<f32>, compact: bool) -> Div {
    let p = palette();
    let color = if percent.is_some_and(|n| n >= 100.) {
        p.alert
    } else {
        p.accent
    };
    col()
        .flex_1()
        .min_w_0()
        .gap(zoom_px(4.))
        .when(!compact, |d| {
            d.child(
                row()
                    .w_full()
                    .gap(zoom_px(6.))
                    .child(label(title_text, 11., p.muted).min_w_0().truncate())
                    .child(fill_space())
                    .child(label(value, 11., p.sub).min_w_0().truncate()),
            )
        })
        .child(
            div()
                .h(zoom_px(if compact { 3. } else { 4. }))
                .w_full()
                .bg(rgb(p.line))
                .rounded_full()
                .overflow_hidden()
                .when_some(percent, |d, n| {
                    d.child(
                        div()
                            .h_full()
                            .w(relative((n / 100.).clamp(0., 1.)))
                            .bg(rgb(color))
                            .rounded_full(),
                    )
                }),
        )
}
impl Workspace {
    pub(super) fn limits<'a>(&'a self, id: &str) -> impl Iterator<Item = (&'a Value, f32)> {
        self.usage
            .get(id)
            .and_then(|v| v["windows"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|item| Some((item, item["usedPercent"].as_f64()? as f32)))
    }
}
impl Studio {
    fn usage_strip(&self, compact: bool, cx: &Context<Self>) -> Stateful<Div> {
        let ws = self.ws();
        let last = ws
            .selected()
            .and_then(|chat| {
                chat.messages.iter().rev().find(|m| {
                    m.role == domain::Role::Assistant
                        && m.settings.as_ref().is_some_and(|s| {
                            s.model == ws.settings().model && s.provider == ws.settings().provider
                        })
                        && m.get("usage").is_object()
                })
            })
            .map(|m| m.get("usage"));
        let current = last.and_then(|v| v["contextInput"].as_f64());
        let scale = last
            .and_then(|v| v["contextWindow"].as_f64())
            .or_else(|| ws.model().and_then(|m| m["contextWindow"].as_f64()))
            .filter(|v| *v > 0.);
        let text = match (current, scale) {
            (Some(a), Some(b)) => format!("{} / {}", compact_number(a), compact_number(b)),
            (Some(a), None) => compact_number(a),
            _ => "Not measured yet".to_owned(),
        };
        let ratio = current.zip(scale).map(|(a, b)| (a / b * 100.) as f32);
        let mut strip = self
            .action("usage-strip", "Usage", cx, |s, w, cx| {
                s.show_panel(Panel::Usage, w, cx)
            })
            .w_full()
            .gap(zoom_px(if compact { 10. } else { 22. }))
            .px(zoom_px(8.))
            .py(zoom_px(if compact { 6. } else { 8. }))
            .child(meter("Context".into(), text, ratio, compact));
        for (window, used) in ws.limits(ws.connection()) {
            strip = strip.child(meter(
                window["label"].as_str().unwrap_or("Usage").to_owned(),
                format!("{used:.0}% used"),
                Some(used),
                compact,
            ));
        }
        strip
    }
    fn submit_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let ws = self.ws();
        let running = ws.active_run().is_some();
        let ready = !self.compose.read(cx).value().trim().is_empty()
            || ws.attachments.get(&ws.key()).is_some_and(|v| !v.is_empty());
        let stop = running && !ready;
        let glyph = if stop {
            "square"
        } else if running {
            "list-plus"
        } else {
            "arrow-up"
        };
        let name = if stop {
            "Stop"
        } else if running {
            "Queue"
        } else {
            "Send"
        };
        let enabled = stop || ready;
        self.action("submit", name, cx, move |s, w, cx| {
            if stop {
                s.stop_message(w, cx)
            } else {
                s.send_message(false, w, cx)
            }
        })
        .size(control_px(32.))
        .justify_center()
        .rounded(radius(11.))
        .bg(rgb(if enabled { p.accent } else { p.fill }))
        .hover(move |d| d.bg(rgb(if enabled { p.accent_strong } else { p.fill })))
        .child(icon(
            glyph,
            if stop { 13. } else { 17. },
            if enabled { p.accent_fg } else { p.dim },
        ))
        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
    }
    fn compose_tools(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let settings = ws.settings();
        let plan = settings.flag("planMode");
        let fast = settings.flag("fastMode");
        let effort = if settings.flag("persistent") {
            "Persistent".into()
        } else if settings.reasoning.is_empty() {
            "Default".into()
        } else {
            capital(&settings.reasoning)
        };
        let steer = ws.active_run().is_some() && !self.compose.read(cx).value().trim().is_empty();
        let mut tools = row()
            .h(control_px(32.))
            .flex_none()
            .w_full()
            .gap(zoom_px(if narrow { 1. } else { 3. }))
            .child(
                self.action(
                    "plan-mode",
                    if plan { "Plan" } else { "Build" },
                    cx,
                    |s, w, cx| {
                        let mut next = s.ws().settings().clone();
                        next.toggle("planMode");
                        s.update_settings(next, false, w, cx);
                    },
                )
                .gap(zoom_px(6.))
                .px(control_px(8.))
                .h_full()
                .child(icon(
                    if plan { "list-checks" } else { "book-open" },
                    16.,
                    if plan { p.accent } else { p.muted },
                ))
                .when(!narrow, |d| {
                    d.child(label(
                        if plan { "Plan" } else { "Build" },
                        13.,
                        if plan { p.accent } else { p.txt },
                    ))
                    .child(icon("chevron-down", 12., p.dim))
                }),
            );
        if ws.model().is_some_and(|m| m["fastMode"] == true) || fast {
            tools = tools.child(
                self.symbol("fast-mode", "Fast mode", "zap", cx, |s, w, cx| {
                    let mut next = s.ws().settings().clone();
                    next.toggle("fastMode");
                    s.update_settings(next, false, w, cx);
                })
                .when(fast, |d| {
                    d.bg(rgba(p.active)).border_1().border_color(rgb(p.accent))
                }),
            );
        }
        tools = tools
            .child(self.symbol(
                "attach-image",
                "Attach images",
                "paperclip",
                cx,
                Self::pick_images,
            ))
            .child(
                self.symbol("templates", "Templates", "file-text", cx, |s, w, cx| {
                    s.show_panel(Panel::Templates, w, cx)
                }),
            )
            .child(fill_space());
        if steer {
            tools = tools.child(
                self.action("steer", "Steer", cx, |s, w, cx| s.send_message(true, w, cx))
                    .h_full()
                    .px(zoom_px(7.))
                    .child(label("Steer", 12., p.accent)),
            );
        }
        tools = tools.child(
            self.action("model", "Model", cx, |s, w, cx| {
                s.show_panel(Panel::Models, w, cx)
            })
            .gap(zoom_px(6.))
            .min_w_0()
            .flex_shrink(1.)
            .h_full()
            .px(zoom_px(6.))
            .child(model_mark(
                &ws.model_label(),
                settings.provider.id(),
                ws.account_color(),
                if narrow {
                    MarkShape::Badge
                } else {
                    MarkShape::Chip
                },
            ))
            .when(!narrow, |d| {
                d.child(
                    label(ws.model_label(), 13., p.txt)
                        .truncate()
                        .max_w(ui_px(180.)),
                )
                .child(icon("chevron-down", 12., p.dim))
            }),
        );
        if !ws.effort_list().is_empty() || settings.flag("persistent") {
            tools = tools.child(
                self.action("effort", "Reasoning", cx, |s, w, cx| {
                    s.show_panel(Panel::Effort, w, cx)
                })
                .h_full()
                .gap(zoom_px(6.))
                .px(zoom_px(6.))
                .child(icon(
                    if settings.flag("persistent") {
                        "infinity"
                    } else {
                        "brain"
                    },
                    16.,
                    p.muted,
                ))
                .when(!narrow, |d| {
                    d.child(label(effort, 13., p.txt))
                        .child(icon("chevron-down", 12., p.dim))
                }),
            );
        }
        tools.child(self.submit_button(cx))
    }
    pub(super) fn editor(&self, width: f32, compact: bool, w: &Window, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let width = chat_width((width - if compact { 24. } else { 48. }).max(1.));
        let small = compact || width < f32::from(ui_px(600.));
        let focus = self.compose.focus_handle(cx).is_focused(w);
        let mut body = col().w(px(width)).flex_none().gap(zoom_px(6.));
        let key = ws.key();
        if let Some(e) = ws.reason(ws.connection()) {
            body = body.child(
                row()
                    .gap(zoom_px(8.))
                    .px(zoom_px(5.))
                    .child(icon("triangle-alert", 14., p.orange))
                    .child(label(e, 12., p.sub).flex_1().min_w_0())
                    .child(
                        self.action("fix", "Open Connections", cx, |s, w, cx| {
                            s.visit(Page::Connections, w, cx)
                        })
                        .child(label("Open Connections", 12., p.accent)),
                    ),
            );
        }
        for pending in ws.store.queue(&ws.active) {
            let id = pending.id.clone();
            body = body.child(
                row()
                    .w_full()
                    .px(zoom_px(8.))
                    .gap(zoom_px(8.))
                    .rounded(radius(10.))
                    .bg(rgb(p.layer))
                    .child(icon(
                        if pending.flag("held") {
                            "pause"
                        } else {
                            "clock"
                        },
                        14.,
                        p.muted,
                    ))
                    .child(
                        label(
                            if pending.text.is_empty() {
                                "Image".to_owned()
                            } else {
                                pending.text.clone()
                            },
                            12.,
                            p.sub,
                        )
                        .min_w_0()
                        .truncate()
                        .flex_1(),
                    )
                    .child(self.symbol(
                        format!("unqueue-{id}"),
                        "Return to composer",
                        "x",
                        cx,
                        move |s, w, cx| s.take_back(&id, w, cx),
                    )),
            );
        }
        if let Some(images) = ws.attachments.get(&key) {
            for (index, image) in images.iter().enumerate() {
                let owner = key.clone();
                body = body.child(
                    row()
                        .child(icon("image", 16., p.accent))
                        .child(
                            label(
                                image["name"].as_str().unwrap_or("Image").to_string(),
                                12.,
                                p.sub,
                            )
                            .min_w_0()
                            .truncate(),
                        )
                        .child(self.symbol(
                            format!("remove-{index}"),
                            "Remove attachment",
                            "x",
                            cx,
                            move |s, _, _| {
                                if let Some(images) = s.ws_mut().attachments.get_mut(&owner)
                                    && index < images.len()
                                {
                                    images.remove(index);
                                }
                            },
                        )),
                );
            }
        }
        let frame = col()
            .w_full()
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgb(if focus { p.strong } else { p.line }))
            .rounded(radius(16.))
            .p(zoom_px(10.))
            .shadow_md();
        let resting = compact && ws.resting && !focus;
        let box_content = if resting {
            let value = self.compose.read(cx).value();
            let text = if value.is_empty() {
                format!("Message {}…", ws.settings().provider.name())
            } else {
                value.to_string()
            };
            frame.child(
                row()
                    .child(
                        self.action("expand", "Write a message", cx, |s, w, cx| {
                            s.ws_mut().resting = false;
                            s.compose.update(cx, |e, cx| e.focus(w, cx));
                        })
                        .flex_1()
                        .min_w_0()
                        .h(control_px(32.))
                        .child(
                            label(text, 14., if value.is_empty() { p.dim } else { p.txt })
                                .truncate(),
                        ),
                    )
                    .child(self.submit_button(cx)),
            )
        } else {
            let edit = Textarea::new(&self.compose)
                .appearance(false)
                .bordered(false)
                .aria_label("Message")
                .with_size(ControlSize::Size(ui_px(16.)));
            frame
                .child(
                    div()
                        .w_full()
                        .min_h(ui_px(
                            if compact || f32::from(w.viewport_size().height) < 720. {
                                48.
                            } else {
                                77.
                            },
                        ))
                        .px(zoom_px(4.))
                        .child(edit),
                )
                .child(self.compose_tools(small, cx))
        };
        body = body.child(box_content).child(self.usage_strip(resting, cx));
        center()
            .flex_none()
            .w_full()
            .pb(zoom_px(if compact { 3. } else { 10. }))
            .child(body)
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn pick_images(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let owner = self.ws().key();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach images".into()),
        });
        cx.spawn(async move |weak, app| {
            let paths = match picker.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = weak.update(app, |s, cx| s.warn("Could not choose images.", cx));
                    return;
                }
            };
            for path in paths {
                let _ = weak.update(app, |s, cx| s.attach_path(owner.clone(), path, cx));
            }
        })
        .detach();
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn attach_path(
        &mut self,
        owner: String,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let Some(native) = &self.ws().native else {
            return;
        };
        let client = native.client.clone();
        *self.ws_mut().uploads.entry(owner.clone()).or_default() += 1;
        cx.spawn(async move |weak, app| {
            let result = app
                .background_executor()
                .spawn(async move {
                    let name = path
                        .file_name()
                        .ok_or("Missing image name.")?
                        .to_string_lossy()
                        .to_string();
                    let bytes = std::fs::read(path).map_err(|_| "Could not open image.")?;
                    let mut image = super::native::call(
                        &client,
                        "store_chat_image",
                        Value::String(STANDARD.encode(bytes)),
                    )?;
                    image["name"] = json!(name);
                    image["id"] = json!(new_id());
                    Ok::<_, String>(image)
                })
                .await;
            let _ = weak.update(app, |s, cx| s.attached(owner, result, cx));
        })
        .detach();
    }
    pub(super) fn attached(&mut self, owner: String, result: Reply, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if let Some(n) = ws.uploads.get_mut(&owner) {
            *n = n.saturating_sub(1);
        }
        match result {
            Ok(image) => ws.attachments.entry(owner).or_default().push(image),
            Err(e) => self.warn(e, cx),
        }
        cx.notify();
    }
}
pub(super) fn capital(raw: &str) -> String {
    let mut iter = raw.chars();
    match iter.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), iter.as_str()),
        None => String::new(),
    }
}
