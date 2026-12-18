use super::*;
use gpui_kit::base::{SelectableText, TextView, TextViewMotion};
use studio_domain::{Block, Message, Role};

fn elapsed(ms: u64) -> String {
    if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.)
    } else if ms < 3_600_000 {
        format!("{}m {}s", ms / 60000, ms / 1000 % 60)
    } else {
        format!("{}h {}m {}s", ms / 3600000, ms / 60000 % 60, ms / 1000 % 60)
    }
}
fn markdown(id: String, text: String, compact: bool, size: f32, streaming: bool) -> Div {
    let p = palette();
    let motion = if streaming {
        TextViewMotion::default()
            .with_stream_fade(Duration::from_millis(195))
            .with_stream_fade_stagger(Duration::from_millis(12))
    } else {
        TextViewMotion::default()
    };
    let view = TextView::markdown(id, text)
        .style(rich(p.accent, compact))
        .motion(motion)
        .selectable(true)
        .scrollable(false)
        .on_link_click(|url, _, _, cx| {
            if (url.starts_with("https://") || url.starts_with("http://"))
                && !url.chars().any(char::is_control)
            {
                cx.open_url(url);
            }
        })
        .image_source(|_| ImageSource::from("icons/file.svg"))
        .code_block_actions(|block, _, _| {
            let code = block.code();
            center()
                .id("copy")
                .aria_label("Copy code")
                .size(control_px(26.))
                .rounded(radius(6.))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(palette().active)))
                .child(icon("copy", 13., palette().muted))
                .tooltip(|w, cx| Tooltip::new("Copy code").build(w, cx))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()))
                })
        });
    div()
        .w_full()
        .min_w_0()
        .text_size(px(size))
        .line_height(px(size * line_spacing()))
        .font_family(chat_font())
        .text_color(rgb(p.prose))
        .child(view)
}

impl Studio {
    pub(super) fn feed(&self, width: f32, compact: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let root = col()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        if ws.selected().is_none_or(|c| c.messages.is_empty()) {
            let account = ws.account_color();
            let accent = self.accent;
            return root.items_center().justify_center().child(appear(
                col()
                    .items_center()
                    .child(
                        center()
                            .size(control_px(64.))
                            .rounded(radius(18.))
                            .bg(rgb(p.layer))
                            .child(provider_mark(ws.settings().provider.id(), account, 52.)),
                    )
                    .child(
                        label(
                            format!("A conversation with {}", ws.agent_label()),
                            12.,
                            p.muted,
                        )
                        .mt(zoom_px(14.)),
                    )
                    .child(
                        title(
                            "What’s on your mind?",
                            if compact { 23. } else { 28. },
                            p.txt,
                        )
                        .line_height(ui_px(36.))
                        .mt(zoom_px(5.)),
                    ),
                ("welcome", self.session),
                self.motion && accent != p.bg,
            ));
        }
        let entity = cx.entity();
        let state = &self.chat().scroll;
        let feed_id = ws.active.clone();
        let items = list(state.clone(), move |ix, _, app| {
            entity.update(app, |s, cx| {
                if s.ws().active != feed_id {
                    return div().into_any_element();
                }
                s.chat_message(ix, width, compact, cx).into_any_element()
            })
        })
        .size_full();
        #[cfg(target_family = "wasm")]
        let bar = self
            .chat()
            .bar
            .element(self.chat_size, ws.active_run().is_some());
        #[cfg(not(target_family = "wasm"))]
        let bar = base::Scrollbar::vertical(state);
        root.child(items)
            .child(self.scroll_input(cx))
            .child(bar)
            .when(!state.is_following_tail(), |d| {
                d.child(
                    center()
                        .absolute()
                        .bottom(zoom_px(6.))
                        .left_0()
                        .right_0()
                        .child(
                            self.symbol("jump-tail", "Jump to end", "arrow-down", cx, |s, _, _| {
                                s.refresh_rows(true)
                            })
                            .bg(rgb(p.fill))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(p.strong))
                            .shadow_lg(),
                        ),
                )
            })
    }
    fn chat_message(&self, index: usize, width: f32, compact: bool, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let Some(chat) = ws.selected() else {
            return div();
        };
        let Some(message) = chat.messages.get(index) else {
            return div();
        };
        let id = &message.id;
        let wide = chat_width((width - if compact { 30. } else { 48. }).max(1.));
        let mut body = col()
            .w(px(wide))
            .min_w_0()
            .pt(zoom_px(if index == 0 { 22. } else { 12. }))
            .pb(zoom_px(if index + 1 == chat.messages.len() {
                20.
            } else {
                10.
            }));
        let text = message.text();
        if message.role == Role::User {
            if !message.list("images").is_empty() {
                for image in message.list("images") {
                    body = body.child(
                        row()
                            .justify_end()
                            .w_full()
                            .child(icon("image", 15., p.muted))
                            .child(label(
                                image["name"].as_str().unwrap_or("Image").to_owned(),
                                12.,
                                p.sub,
                            )),
                    );
                }
            }
            if !text.is_empty() {
                let bubble = div()
                    .bg(rgb(token("bubble-bg")))
                    .text_color(rgb(token("bubble-text")))
                    .font_family(chat_font())
                    .border_1()
                    .border_color(rgba(token_rgba("bubble-border")))
                    .rounded(radius(18.))
                    .rounded_br(radius(6.))
                    .px(zoom_px(15.))
                    .py(zoom_px(10.))
                    .text_size(px(self.chat_size))
                    .line_height(px(self.chat_size * (line_spacing() - 0.1)))
                    .max_w(relative(0.88))
                    .child(
                        SelectableText::new(format!("prompt-{id}"), text)
                            .document_order(index as u64)
                            .selection_color(rgba(token_rgba("selection")).into()),
                    );
                body = body.child(row().w_full().justify_end().child(bubble));
            }
        } else {
            let settings = message.settings.as_ref().unwrap_or(&chat.settings);
            let author = message
                .get("authorName")
                .as_str()
                .unwrap_or(settings.provider.name());
            let model = message.get("modelName").as_str().unwrap_or(&settings.model);
            let name = if model.is_empty() {
                author.to_owned()
            } else {
                format!("{author} · {model}")
            };
            let mut details = col().flex_1().min_w_0().gap(zoom_px(8.)).child(
                row()
                    .h(control_px(if compact { 26. } else { 28. }))
                    .gap(zoom_px(9.))
                    .child(title(name.clone(), 13., p.txt).min_w_0().truncate())
                    .child(label(
                        message
                            .created_at
                            .get(11..16)
                            .unwrap_or_default()
                            .to_owned(),
                        11.,
                        p.dim,
                    )),
            );
            if ws.loading.contains(&ws.active) && ws.store.is_light(&ws.active) {
                details = details.child(label("Loading work…", 12., p.muted));
            }
            let has_work = message
                .blocks
                .iter()
                .any(|b| !matches!(b.as_ref(), Block::Markdown { .. }));
            if has_work || message.running() {
                let key = format!("history-{id}");
                let expanded = message.running() || ws.expanded.contains(&key);
                if !message.running() {
                    details =
                        details.child(self.disclosure(key, "Work history".into(), expanded, cx));
                }
                if expanded {
                    details = details.child(self.activity_rows(message, compact, cx));
                }
            }
            for plan in message.list("proposedPlans") {
                if let Some(plan_text) = plan["text"].as_str() {
                    details = details.child(
                        markdown(
                            format!("plan-{id}-{}", plan["id"]),
                            plan_text.into(),
                            compact,
                            self.chat_size,
                            false,
                        )
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded(radius(10.))
                        .p(zoom_px(12.)),
                    );
                }
            }
            if !text.is_empty() {
                details = details.child(markdown(
                    format!("reply-{id}"),
                    text,
                    compact,
                    self.chat_size,
                    self.motion && message.running(),
                ));
            }
            for q in message
                .list("questions")
                .iter()
                .filter(|q| q["status"] == "pending" && message.running())
            {
                let key = q["id"].as_str().unwrap_or_default().to_owned();
                details = details.child(self.pill(
                    format!("answer-{key}"),
                    "Answer questions",
                    true,
                    cx,
                    move |s, w, cx| s.show_panel(Panel::Question(key.clone()), w, cx),
                ));
            }
            if !message.running() {
                if let Some(error) = message.get("usageLimit")["text"]
                    .as_str()
                    .or_else(|| message.get("error").as_str())
                {
                    details = details.child(label(error.to_owned(), 13., p.orange).w_full());
                } else if message.status == Status::Cancelled {
                    details = details.child(label("Stopped", 12., p.muted));
                }
            }
            details = details.child(self.reply_footer(chat, index, message, cx));
            body = body.child(
                row()
                    .items_start()
                    .gap(zoom_px(if compact { 10. } else { 14. }))
                    .w_full()
                    .child(model_mark(
                        &name,
                        settings.provider.id(),
                        None,
                        if compact {
                            MarkShape::PhoneTile
                        } else {
                            MarkShape::Tile
                        },
                    ))
                    .child(details),
            );
        }
        center().w_full().child(body)
    }
    fn disclosure(
        &self,
        key: String,
        name: String,
        expanded: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        self.action(key.clone(), name.clone(), cx, move |s, _, _| {
            if !s.ws_mut().expanded.remove(&key) {
                s.ws_mut().expanded.insert(key.clone());
            }
        })
        .h(control_px(25.))
        .gap(zoom_px(6.))
        .px(zoom_px(3.))
        .child(icon(
            if expanded {
                "chevron-down"
            } else {
                "chevron-right"
            },
            12.,
            p.dim,
        ))
        .child(label(name, 11.5, p.muted))
    }
    fn activity_rows(&self, message: &Message, compact: bool, cx: &Context<Self>) -> Div {
        let mut rows = col().w_full().gap(zoom_px(5.));
        let p = palette();
        let mut work = 0;
        for (i, block) in message.blocks.iter().enumerate() {
            if matches!(block.as_ref(), Block::Markdown { .. }) {
                continue;
            }
            let key = format!("work-{}-{i}", message.id);
            work += 1;
            match block.as_ref() {
                Block::Reasoning { text, .. } => {
                    rows = rows.child(
                        row()
                            .items_start()
                            .w_full()
                            .gap(zoom_px(7.))
                            .child(icon("brain", 14., p.muted))
                            .child(
                                div().flex_1().min_w_0().child(
                                    markdown(
                                        key,
                                        text.clone(),
                                        compact,
                                        self.chat_size * 0.93,
                                        false,
                                    )
                                    .text_color(rgb(p.sub)),
                                ),
                            ),
                    );
                }
                Block::Activity {
                    tool: Some(t),
                    text,
                    ..
                } => {
                    let expanded = self.ws().expanded.contains(&key);
                    let status = t["status"].as_str().unwrap_or("unknown");
                    let name = t["detail"]
                        .as_str()
                        .or_else(|| t["command"].as_str())
                        .filter(|d| !d.is_empty())
                        .map_or_else(|| text.clone(), |detail| format!("{text} · {detail}"));
                    let tint = if matches!(status, "error" | "blocked") {
                        p.alert
                    } else {
                        p.sub
                    };
                    rows = rows.child(
                        self.action(key.clone(), name.clone(), cx, move |s, _, _| {
                            if !s.ws_mut().expanded.remove(&key) {
                                s.ws_mut().expanded.insert(key.clone());
                            }
                        })
                        .w_full()
                        .gap(zoom_px(7.))
                        .child(icon("terminal", 14., tint))
                        .child(label(name, 12., tint).min_w_0().flex_1().truncate())
                        .when_some(t["elapsedMs"].as_u64(), |d, n| {
                            d.child(label(elapsed(n), 11., p.dim))
                        }),
                    );
                    if expanded {
                        for field in ["command", "input", "detail"] {
                            if let Some(value) = t[field].as_str() {
                                rows = rows.child(
                                    div()
                                        .p(zoom_px(7.))
                                        .bg(rgb(p.sunken))
                                        .rounded(radius(6.))
                                        .text_size(code_px(12.))
                                        .font_family(code_font())
                                        .child(SelectableText::new(
                                            format!("{}-{i}-{field}", message.id),
                                            value.to_owned(),
                                        )),
                                );
                            }
                        }
                    }
                }
                Block::Activity { text, .. } => {
                    rows = rows.child(
                        markdown(key, text.clone(), compact, self.chat_size * 0.94, false)
                            .text_color(rgb(p.sub)),
                    )
                }
                Block::Markdown { .. } => {}
            }
        }
        if message.running() && work == 0 && message.blocks.is_empty() {
            rows = rows.child(
                row()
                    .gap(zoom_px(7.))
                    .child(spinning(self.motion, p.accent))
                    .child(label("Working…", 12., p.muted)),
            );
        }
        rows
    }
    fn reply_footer(
        &self,
        chat: &Conversation,
        index: usize,
        message: &Message,
        cx: &Context<Self>,
    ) -> Div {
        let mut controls = row().flex_wrap().gap(zoom_px(8.));
        let mut body = col().w_full().mt(zoom_px(3.));
        let p = palette();
        let time_key = format!("time-{}", message.id);
        let expanded = self.ws().expanded.contains(&time_key);
        let time = if message.running() {
            if message.get("resting")["until"].is_number() {
                "Resting".into()
            } else {
                "Working".into()
            }
        } else if let Some(n) = message.get("durationMs").as_u64() {
            let total: u64 = chat.messages[..=index]
                .iter()
                .filter(|r| r.role == Role::Assistant && !r.running())
                .filter_map(|m| m.get("durationMs").as_u64())
                .sum();
            format!("{} · {} total", elapsed(n), elapsed(total))
        } else {
            "Time unavailable".into()
        };
        controls = controls.child(self.disclosure(time_key, time, expanded, cx));
        let usage = message.get("usage");
        if expanded {
            for (k, title_text) in [
                ("input", "Input"),
                ("output", "Output"),
                ("cachedInput", "Cached input"),
                ("reasoningOutput", "Reasoning"),
                ("costUsd", "Cost in USD"),
            ] {
                if usage[k].is_number() {
                    body = body.child(
                        row()
                            .gap(zoom_px(9.))
                            .child(label(title_text, 12., p.muted))
                            .child(label(usage[k].to_string(), 12., p.sub)),
                    );
                }
            }
            if !message.string("executionLabel").is_empty() {
                body = body.child(label(
                    message.string("executionLabel").to_owned(),
                    12.,
                    p.muted,
                ));
            }
        }
        if let Some(steps) = message.get("plan")["steps"]
            .as_array()
            .filter(|steps| !steps.is_empty())
        {
            let key = format!("plan-{}", message.id);
            let open = self.ws().expanded.contains(&key);
            let done = steps
                .iter()
                .filter(|s| s["status"] == "completed" || s["status"] == "complete")
                .count();
            controls = controls.child(self.disclosure(
                key,
                format!("Plan {done}/{}", steps.len()),
                open,
                cx,
            ));
            if open {
                for step in steps {
                    body = body.child(
                        row()
                            .gap(zoom_px(8.))
                            .child(icon(
                                if step["status"] == "completed" {
                                    "circle-check"
                                } else {
                                    "circle"
                                },
                                14.,
                                p.accent,
                            ))
                            .child(label(
                                step["title"].as_str().unwrap_or("").to_owned(),
                                12.,
                                p.sub,
                            )),
                    );
                }
            }
        }
        col().w_full().child(controls).child(body)
    }
}
