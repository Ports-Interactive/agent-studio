use super::*;

fn code(id: impl Into<ElementId>, value: String) -> Div {
    div()
        .min_w_0()
        .font_family(code_font())
        .font_features(code_features())
        .text_size(ui_px(11.))
        .line_height(ui_px(14.))
        .text_color(rgb(palette().sub))
        .child(base::SelectableText::new(id, value))
}
fn empty(message: String) -> Div {
    label(message, 13., palette().muted)
        .w_full()
        .min_w_0()
        .px(zoom_px(4.))
        .py(zoom_px(28.))
}
fn line() -> Div {
    col()
        .w_full()
        .min_w_0()
        .py(zoom_px(12.))
        .px(zoom_px(2.))
        .flex_none()
        .border_b_1()
        .border_color(rgba(token_rgba("border")))
}
impl Contexts {
    pub(super) fn location(&self) -> Div {
        let selected = &self.state.selection;
        let data = self.peek();
        let p = palette();
        let location = data
            .map(|s| s.folder.as_str())
            .or_else(|| {
                selected
                    .location
                    .as_ref()
                    .map(|l| l.path.as_str())
                    .filter(|p| !p.is_empty())
            })
            .unwrap_or("Isolated conversation folder");
        let execution = data
            .map(|s| s.execution.as_str())
            .unwrap_or(selected.settings.provider.name());
        card()
            .gap(zoom_px(4.))
            .py(zoom_px(10.))
            .px(zoom_px(12.))
            .child(
                strip()
                    .gap_x(zoom_px(12.))
                    .child(
                        title(
                            format!("{} · {}", selected.computer_name, selected.account_name),
                            12.,
                            p.txt,
                        )
                        .min_w_0(),
                    )
                    .child(label(execution.to_owned(), 12., p.muted).min_w_0()),
            )
            .child(code("context-folder", location.to_owned()))
            .children(data.map(|s| {
                row()
                    .w_full()
                    .items_start()
                    .gap(zoom_px(4.))
                    .child(label("Profile:", 12., p.muted).flex_none())
                    .child(code("context-profile", s.profile.clone()).flex_1())
            }))
    }
    pub(super) fn warning_card(&self, cx: &Context<Self>) -> Option<Div> {
        let cut = self.badge()? == Badge::Cut;
        let p = palette();
        let tone = token(if cut { "danger" } else { "warning" });
        let mut name = row()
            .w_full()
            .gap(zoom_px(8.))
            .child(icon("triangle-alert", 16., tone))
            .child(
                title(
                    if cut {
                        "Instruction files cut"
                    } else {
                        "Large instruction files"
                    },
                    12.,
                    p.txt,
                )
                .flex_1()
                .min_w_0(),
            );
        if self.warnings().iter().any(|w| w.cut.is_none()) {
            name = name.child(self.link("dismiss", "Dismiss", true, cx, |s, w, cx| {
                s.state.dismiss();
                s.flush(w, cx)
            }))
        }
        let mut files = col().w_full().min_w_0().pl(zoom_px(24.)).gap(zoom_px(2.));
        for (i, warning) in self.warnings().iter().enumerate() {
            let path = warning.path.clone();
            files = files.child(
                strip()
                    .gap_x(zoom_px(8.))
                    .gap_y(zoom_px(2.))
                    .child(
                        label(warning.name.clone(), 12., p.txt)
                            .font_family(code_font())
                            .id(("context-warning", i))
                            .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
                    )
                    .child(label(
                        format!(
                            "{} · ≈{} tokens",
                            format_bytes(warning.bytes),
                            compact_tokens(warning.tokens())
                        ),
                        12.,
                        p.sub,
                    ))
                    .children(warning.cut.map(|v| label(v.text(), 12., tone))),
            );
        }
        files = files.child(
            muted(if cut {
                "What is past a limit never reaches the model."
            } else {
                "Sent with every request, they fill the model's context."
            })
            .mt(zoom_px(4.)),
        );
        Some(
            card()
                .px(zoom_px(12.))
                .py(zoom_px(10.))
                .mt(zoom_px(12.))
                .gap(zoom_px(5.))
                .border_color(rgba(token_rgba(if cut {
                    "danger-border"
                } else {
                    "warning-border"
                })))
                .bg(rgba(token_rgba(if cut {
                    "danger-soft"
                } else {
                    "warning-soft"
                })))
                .child(name)
                .child(files),
        )
    }
    pub(super) fn conversation_instructions(&self, cx: &Context<Self>) -> Option<Div> {
        let value = &self.state.selection.settings.instructions;
        if value.trim().is_empty() {
            return None;
        }
        Some(
            col()
                .flex_none()
                .min_w_0()
                .w_full()
                .mt(zoom_px(14.))
                .items_start()
                .child(self.disclosure(
                    "custom",
                    "Conversation instructions",
                    self.custom,
                    cx,
                    |s, _, cx| {
                        s.custom = !s.custom;
                        cx.notify()
                    },
                ))
                .when(self.custom, |d| {
                    d.child(
                        div()
                            .id("context-custom")
                            .w_full()
                            .max_h(zoom_px(180.))
                            .overflow_y_scroll()
                            .child(ui::framed_text("custom-text", value.clone(), false)),
                    )
                }),
        )
    }
    pub(super) fn notes(&self) -> Option<Div> {
        let data = self.peek()?;
        if data.notes.is_empty() && !data.truncated {
            return None;
        }
        let body = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .when(data.truncated, |d| {
                d.child(muted("List truncated; more sources may exist."))
            })
            .children(data.notes.iter().map(|note| muted(note.clone())));
        Some(
            col().flex_none().w_full().min_w_0().mt(zoom_px(12.)).child(
                div()
                    .id("context-notes")
                    .w_full()
                    .max_h(ui_px(100.))
                    .overflow_y_scroll()
                    .child(body),
            ),
        )
    }
    fn skill(&self, i: usize, entry: &Entry, cx: &Context<Self>) -> Div {
        let provider = self.state.selection.settings.provider;
        let mut item = strip().mt(zoom_px(5.));
        let enabled = entry.status != Status::Disabled;
        if provider == Provider::Codex
            && matches!(entry.status, Status::Reported | Status::Disabled)
        {
            let save = !self.state.selection.running && !self.loading() && !self.state.plugins.busy;
            let action = if self.state.plugins.changing == entry.path {
                "Saving…"
            } else if enabled {
                "Disable"
            } else {
                "Enable"
            };
            let key = format!("toggle-skill-{i}");
            item = item.child(
                self.link(&key, action, save, cx, move |s, w, cx| {
                    let Some(path) = s
                        .peek()
                        .and_then(|v| v.entries.get(i))
                        .map(|e| e.path.clone())
                    else {
                        return;
                    };
                    s.state.plugin(Plugin::Skill {
                        path,
                        enabled: !enabled,
                    });
                    s.flush(w, cx)
                })
                .aria_label(format!("{action} skill {}", entry.name)),
            )
        }
        let add = command(
            ("use-skill", i),
            format!("Use skill {}", entry.name),
            ButtonKind::Quiet,
        )
        .min_h(control_px(if touch_controls() { 34. } else { 24. }))
        .gap(zoom_px(5.))
        .font_weight(FontWeight::MEDIUM)
        .child(icon("sparkles", 13., palette().sub))
        .child("Use in next message");
        item.child(self.bind(
            add,
            &format!("use-skill-{i}"),
            enabled,
            cx,
            move |s, w, cx| s.use_skill(i, w, cx),
        ))
    }
    fn entry(&self, i: usize, entry: &Entry, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut name = strip()
            .gap_x(zoom_px(8.))
            .child(title(entry.name.clone(), 13., p.txt).min_w_0())
            .child(
                label(entry.scope.clone(), 10., p.muted)
                    .px(zoom_px(7.))
                    .line_height(ui_px(17.))
                    .font_weight(FontWeight::MEDIUM)
                    .rounded_full()
                    .bg(rgba(p.hover)),
            );
        if entry.kind == Kind::Instructions
            && let Some(bytes) = entry.bytes
        {
            name = name.child(muted(format_bytes(bytes)))
        }
        name = name.child(fill_space()).child(
            label(
                entry.status.label(),
                11.,
                if entry.status == Status::Reported {
                    token("success")
                } else {
                    p.muted
                },
            )
            .font_weight(FontWeight::MEDIUM),
        );
        let mut item = line().child(name).child(
            row()
                .mt(zoom_px(4.))
                .w_full()
                .gap(zoom_px(8.))
                .child(code(("context-path", i), entry.path.clone()).flex_1())
                .child(self.copy_icon(
                    &format!("copy-path-{i}"),
                    format!("Copy path for {}", entry.name),
                    CopyTarget::Path(i),
                    cx,
                )),
        );
        if !entry.detail.is_empty() {
            item = item.child(muted(entry.detail.clone()).mt(zoom_px(2.)).mr(zoom_px(25.)))
        }
        if entry.kind == Kind::Skills && self.state.selection.settings.provider != Provider::Gemini
        {
            item = item.child(self.skill(i, entry, cx));
        }
        item
    }
    pub(super) fn entries(&self, cx: &Context<Self>) -> Div {
        let mut body = col().w_full().min_w_0();
        if self.state.tab == Tab::Skills {
            body = body.children(error(&self.state.plugins.error));
        }
        let Some(data) = self.peek() else {
            return body.when(self.loading(), |d| {
                d.child(empty("Inspecting the selected CLI profile…".into()))
            });
        };
        let kind = self.state.tab.kind();
        let mut matches = false;
        for (i, entry) in data.entries.iter().enumerate() {
            if Some(entry.kind) == kind && entry.matches(&self.query) {
                matches = true;
                body = body.child(self.entry(i, entry, cx))
            }
        }
        if !matches {
            let text = if !self.query.is_empty() {
                "No sources match this filter.".into()
            } else if self.state.tab == Tab::Hooks
                && self.state.selection.settings.provider == Provider::Gemini
            {
                "Unavailable for this agent.".into()
            } else {
                format!("No {} found.", self.state.tab.title().to_lowercase())
            };
            body = body.child(empty(text));
        }
        body
    }
    fn native_disclosure(&self, i: usize, title: String, cx: &Context<Self>) -> Stateful<Div> {
        self.disclosure(
            &format!("record-{i}"),
            title,
            self.state.native.expanded.contains(&i),
            cx,
            move |s, _, cx| {
                let open = &mut s.state.native.expanded;
                if !open.remove(&i) {
                    open.insert(i);
                }
                cx.notify();
            },
        )
    }
    pub(super) fn native_prompt(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let state = &self.state.native;
        let chat = self.state.selection.conversation_id.is_some();
        let refresh = command(
            "reload-record",
            "Refresh native instructions",
            ButtonKind::Quiet,
        )
        .size(control_px(if touch_controls() { 40. } else { 32. }))
        .flex_none()
        .tooltip(|w, cx| Tooltip::new("Refresh native instructions").build(w, cx))
        .child(if state.busy {
            spinning(!cx.reduce_motion(), p.muted)
        } else {
            icon("refresh-cw", 15., p.sub)
        });
        let mut body = col()
            .w_full()
            .min_w_0()
            .pt(zoom_px(14.))
            .gap(zoom_px(8.))
            .child(
                row()
                    .w_full()
                    .gap(zoom_px(10.))
                    .child(
                        title("Recorded native instructions", 12., p.txt)
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(self.bind(
                        refresh,
                        "native-refresh",
                        chat && !state.busy,
                        cx,
                        |s, w, cx| {
                            s.clear_copy();
                            s.state.read_prompt();
                            s.flush(w, cx)
                        },
                    )),
            );
        if !chat {
            return body.child(muted("Send a message first."));
        }
        body = body.children(error(&state.error));
        if state.busy {
            body = body.child(muted(if state.prompt.is_some() {
                "Updating recorded instructions…"
            } else {
                "Reading the conversation’s native record…"
            }))
        }
        let Some(prompt) = state.prompt.as_ref() else {
            return body;
        };
        if !prompt.notice.is_empty() {
            body = body.child(label(prompt.notice.clone(), 12., p.muted).py(zoom_px(10.)))
        }
        body = body.child(muted(format!(
            "Checked {} · {}",
            self.timestamp(prompt.checked_at as i64),
            if prompt.blocks.is_empty() {
                "Not available"
            } else {
                "Recorded text"
            }
        )));
        for (i, block) in prompt.blocks.iter().enumerate() {
            let mut section =
                line()
                    .items_start()
                    .child(self.native_disclosure(i, block.label.clone(), cx));
            if state.expanded.contains(&i) {
                let version = block.version.as_ref().map_or_else(
                    || "CLI version unknown".to_owned(),
                    |version| format!("CLI {version}"),
                );
                let date = block
                    .captured_at
                    .as_deref()
                    .and_then(|v| v.parse::<jiff::Timestamp>().ok())
                    .map(|v| self.timestamp(v.as_millisecond()))
                    .unwrap_or_else(|| "Capture time unknown".into());
                let model = block
                    .model
                    .as_ref()
                    .map_or_else(String::new, |name| format!(" · {name}"));
                section = section
                    .child(
                        row()
                            .w_full()
                            .gap(zoom_px(10.))
                            .child(muted(format!("{version} · {date}{model}")).flex_1())
                            .child(self.copy_icon(
                                &format!("copy-record-{i}"),
                                format!("Copy {} {}", block.label, i + 1),
                                CopyTarget::Block(i),
                                cx,
                            )),
                    )
                    .child(ui::framed_text(
                        ("recorded-text", i),
                        block.text.clone(),
                        true,
                    ))
            }
            body = body.child(section)
        }
        if !prompt.studio_guidance.is_empty() {
            let i = prompt.blocks.len();
            let mut section = line().items_start().child(self.native_disclosure(
                i,
                "Agent Studio additions · current app version".into(),
                cx,
            ));
            if state.expanded.contains(&i) {
                section = section.child(ui::framed_text(
                    "current-guidance",
                    prompt.studio_guidance.clone(),
                    true,
                ))
            }
            body = body.child(section);
        }
        body
    }
}
