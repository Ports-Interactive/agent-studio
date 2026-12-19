//! A transcript is inert selectable content. It contains no shell execution
//! capability. Thumbnails begin loading only when their boxes enter the view.
use super::{
    Event, View, field,
    results::{Data, Info, Key, Load, Request, Transcript, bytes},
    state::Flag,
    ui::*,
};
use crate::{appearance::*, prose};
use gpui_kit::{base::SelectableText, prelude::FluentBuilder as _, *};
use serde_json::Value;
use std::sync::Arc;
use studio_domain::Status;
use studio_usage::{file_language, primary_command};

struct Shell {
    name: &'static str,
    prompt: &'static str,
    language: &'static str,
}
fn shell(call: &Value) -> Shell {
    let (name, prompt, language) = match field(call, "shell") {
        "bash" => ("Bash", "$", "bash"),
        "sh" => ("Shell", "$", "bash"),
        "zsh" => ("Zsh", "%", "bash"),
        "powershell" => ("PowerShell", "PS>", "powershell"),
        "cmd" => ("Command Prompt", ">", ""),
        _ => ("Command", "$", "bash"),
    };
    Shell {
        name,
        prompt,
        language,
    }
}
fn command_parts(command: &str) -> (&str, &str) {
    let primary = primary_command(command).line;
    let mut offset = 0;
    for row in command.split_inclusive('\n') {
        if row.trim() == primary {
            return (command[..offset].trim(), &command[offset..]);
        }
        offset += row.len();
    }
    ("", command)
}
fn empty(summary: &Value) -> bool {
    summary.is_object()
        && summary["bytes"].as_u64() == Some(0)
        && summary["images"].as_u64().unwrap_or_default() == 0
}
fn meta(summary: &Value) -> String {
    if empty(summary) {
        return "No output".into();
    }
    let lines = summary["lines"].as_u64().unwrap_or_default();
    let images = summary["images"].as_u64().unwrap_or_default();
    let mut parts = Vec::new();
    if lines > 0 || images == 0 {
        parts.push(format!(
            "{} {}",
            grouped(lines),
            if lines == 1 { "line" } else { "lines" }
        ));
    }
    if images > 0 {
        parts.push(format!(
            "{images} {}",
            if images == 1 { "image" } else { "images" }
        ));
    }
    parts.join(" · ")
}
fn bar(name: &'static str) -> Div {
    row()
        .min_w_0()
        .w_full()
        .flex_wrap()
        .gap_x(zoom_px(10.))
        .gap_y(zoom_px(4.))
        .min_h(zoom_px(28.))
        .pl(zoom_px(12.))
        .pr(zoom_px(6.))
        .py(zoom_px(3.))
        .border_b_1()
        .border_color(rgb(palette().line))
        .bg(rgb(palette().sheet))
        .text_color(rgb(palette().sub))
        .text_size(ui_px(11.))
        .line_height(ui_px(16.))
        .child(line(name).font_weight(FontWeight::SEMIBOLD))
}
fn hint(text: impl Into<SharedString>) -> Div {
    note(text)
        .px(zoom_px(12.))
        .py(zoom_px(8.))
        .text_size(ui_px(11.))
}
fn source() -> Div {
    col()
        .flex_none()
        .min_w_full()
        .w_auto()
        .font_family(code_font())
        .font_features(code_features())
        .text_size(code_px(12.))
        .line_height(code_px(19.2))
        .text_color(rgb(token("code-text")))
        .whitespace_nowrap()
        .px(zoom_px(12.))
        .py(zoom_px(8.))
}
fn code(id: SharedString, text: SharedString, language: Option<&str>) -> Div {
    let mut content = SelectableText::new(id, text.clone());
    if let Some(language) = language.filter(|s| !s.is_empty()) {
        content = content.highlights(prose::highlight(&text, language));
    }
    div().flex_none().child(content)
}
fn transcript(load: Option<&Load>) -> Option<&Transcript> {
    if let Some(Load::Ready(value)) = load
        && let Data::Text(text) = value.as_ref()
    {
        Some(text.as_ref())
    } else {
        None
    }
}
fn scope_key(call: &Value, live: bool) -> String {
    format!("transcript:{live}:{:?}", field(call, "id"))
}

impl View<'_, '_> {
    fn fetch(&mut self, key: Key, id: SharedString) -> Load {
        if let Some(item) = self.history.cached(&key, id.clone(), self.w, self.cx) {
            return item;
        }
        let hold = self.history.reader(id, self.w, self.cx);
        self.history
            .read(key, self.message, &self.scope, hold, self.cx);
        Load::Loading
    }
    fn retry(&self, id: SharedString, key: Key, reason: String) -> Div {
        let scope = self.scope.clone();
        row()
            .w_full()
            .flex_wrap()
            .gap(zoom_px(4.))
            .px(zoom_px(10.))
            .py(zoom_px(4.))
            .child(note(reason).text_color(rgb(token("danger"))).flex_1())
            .child(
                button(id, "Retry")
                    .children(self.history.mark(&scope, "Retry"))
                    .child(icon("rotate-ccw", 12., palette().sub))
                    .child("Retry")
                    .on_click(self.cx.listener(move |state, _, _, cx| {
                        cx.stop_propagation();
                        state.resize(&scope, cx);
                        state.cache.retry(&key);
                        state.changed(&scope, cx);
                    })),
            )
    }
    fn picture(&mut self, call: &Value, info: &Info, keybase: &str) -> Div {
        let p = palette();
        let label = info.label();
        let id = |kind: &str| {
            SharedString::from(self.scope.id(&format!("{keybase}:{kind}:{}", info.index)))
        };
        let Some(key) = Key::for_call(
            self.chat,
            self.message,
            call,
            Request::Picture {
                index: info.index,
                kind: info.media_type.clone(),
            },
        ) else {
            return hint("Image unavailable for this reply.");
        };
        let width = info.width.unwrap_or(180) as f32;
        let height = info.height.unwrap_or(110) as f32;
        let scale = if width < 64. && height < 64. {
            64. / width.max(height)
        } else {
            1.
        };
        let scale = scale
            .min(f32::from(zoom_px(if self.style.compact { 300. } else { 680. })) / width)
            .min(f32::from(zoom_px(320.)) / height);
        let size = size(px((width * scale).max(1.)), px((height * scale).max(1.)));
        let item = self.history.cached(&key, id("loading"), self.w, self.cx);
        let mut card = col()
            .items_start()
            .min_w_0()
            .max_w_full()
            .p(zoom_px(4.))
            .gap(zoom_px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(6.))
            .bg(rgb(p.sheet));
        match item {
            Some(Load::Ready(data)) => {
                if let Data::Picture { image, .. } = data.as_ref() {
                    let image = image.clone();
                    let scope = self.scope.clone();
                    let title = label.clone();
                    card = card.child(
                        button(
                            id("open"),
                            format!("Open image {}, {label}", info.index.saturating_add(1)),
                        )
                        .children(self.history.mark(&scope, "Image"))
                        .p_0()
                        .min_h(px(0.))
                        .w(size.width)
                        .h(size.height)
                        .max_w_full()
                        .overflow_hidden()
                        .child(
                            img(image.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                        .on_click(self.cx.listener(
                            move |state, _, _, cx| {
                                cx.stop_propagation();
                                if state.cache.owns(&key, &scope) {
                                    cx.emit(Event::Image {
                                        image: image.clone(),
                                        label: title.clone(),
                                    });
                                }
                            },
                        )),
                    );
                }
            }
            Some(Load::Failed(error)) => card = card.child(self.retry(id("retry"), key, error)),
            state => {
                let mut placeholder = center()
                    .w(size.width.max(zoom_px(90.)))
                    .h(size.height.max(zoom_px(35.)))
                    .max_w_full()
                    .child(small("Loading image…"));
                if state.is_none() {
                    let hold = self.history.reader(id("loading"), self.w, self.cx);
                    let weak = self.cx.weak_entity();
                    let owner = Arc::downgrade(self.message);
                    let scope = self.scope.clone();
                    placeholder = placeholder.on_children_prepainted(move |bounds, w, cx| {
                        if !bounds
                            .iter()
                            .any(|bounds| w.content_mask().bounds.intersects(bounds))
                        {
                            return;
                        }
                        let weak = weak.clone();
                        let key = key.clone();
                        let owner = owner.clone();
                        let scope = scope.clone();
                        let hold = hold.clone();
                        cx.defer(move |cx| {
                            if hold.strong_count() > 0
                                && let Some(m) = owner.upgrade()
                            {
                                let _ = weak
                                    .update(cx, |state, cx| state.read(key, &m, &scope, hold, cx));
                            }
                        });
                    });
                }
                card = card.child(placeholder.id(id("thumbnail")));
            }
        }
        card.child(small(label).text_size(ui_px(10.)))
    }
    pub(super) fn transcript(&mut self, call: &Value, live: bool) -> Div {
        let p = palette();
        let base = scope_key(call, live);
        let scope = self.scope.clone();
        let id = |kind: &str| SharedString::from(scope.id(&format!("{base}:{kind}")));
        let tool = field(call, "id");
        let summary = &call["output"];
        let read = call["operation"] == "read";
        let full = self.opened(&Flag::Full(tool.into()));
        let request = if !empty(summary)
            || call["commandTruncated"] == true
            || call["inputTruncated"] == true
        {
            Key::for_call(self.chat, self.message, call, Request::Text { full })
        } else {
            None
        };
        let fetched = request
            .as_ref()
            .map(|key| self.fetch(key.clone(), id("request")));
        let preview = if full && transcript(fetched.as_ref()).is_none() {
            Key::for_call(self.chat, self.message, call, Request::Text { full: false })
                .and_then(|key| self.history.cached(&key, id("preview"), self.w, self.cx))
        } else {
            None
        };
        let output = transcript(fetched.as_ref()).or_else(|| transcript(preview.as_ref()));
        let mut card = body()
            .when(output.is_some(), |d| {
                d.children(self.history.mark(&self.scope, "Recorded"))
            })
            .bg(rgb(token("code-bg")))
            .rounded(radius(8.))
            .border_1()
            .border_color(rgb(p.line))
            .overflow_hidden();
        let command = output.and_then(|out| out.command.clone()).or_else(|| {
            call["command"]
                .as_str()
                .map(|s| SharedString::from(s.to_owned()))
        });
        let clip = Some(code_px(19. * 18.));
        if let Some(command) = command.filter(|text| !text.is_empty()) {
            let shell = shell(call);
            let short = call["commandTruncated"] == true
                && output.and_then(|o| o.command.as_ref()).is_none();
            let title = bar(shell.name)
                .when(short, |d| d.child(small("Shortened")))
                .child(fill_space())
                .child(prose::copy_button(
                    id("copy-command"),
                    "Copy command",
                    command.clone(),
                    self.w,
                    self.cx,
                ));
            let (hooks, text) = command_parts(&command);
            let content = source()
                .when(!hooks.is_empty(), |d| {
                    d.child(plain(id("hooks"), hooks.to_owned()).text_color(rgb(p.dim)))
                })
                .child(
                    row()
                        .items_start()
                        .gap(zoom_px(8.))
                        .child(div().text_color(rgb(p.accent_text)).child(shell.prompt))
                        .child(code(
                            id("command"),
                            text.to_owned().into(),
                            Some(shell.language),
                        )),
                );
            card = card.child(title).child(scroll(
                id("command-view"),
                "Command text",
                content,
                Some(code_px(200.)),
                self.history.reading(&self.scope),
                self.w,
                self.cx,
            ));
        }
        let input = output.and_then(|out| out.input.clone()).or_else(|| {
            call["input"]
                .as_str()
                .map(|s| SharedString::from(s.to_owned()))
        });
        if let Some(input) = input.filter(|text| !text.is_empty()) {
            let short =
                call["inputTruncated"] == true && output.and_then(|o| o.input.as_ref()).is_none();
            let title = bar("Input")
                .when(short, |d| d.child(small("Shortened")))
                .child(fill_space())
                .child(prose::copy_button(
                    id("copy-input"),
                    "Copy input",
                    input.clone(),
                    self.w,
                    self.cx,
                ));
            let language = serde_json::from_str::<serde::de::IgnoredAny>(&input)
                .is_ok()
                .then_some("json");
            let content = source().child(code(id("input"), input, language));
            card = card.child(title).child(scroll(
                id("input-view"),
                "Input text",
                content,
                clip,
                self.history.reading(&self.scope),
                self.w,
                self.cx,
            ));
        }
        if summary.is_object() {
            let mut title = bar(if read { "File content" } else { "Output" })
                .when(
                    !field(call, "command").is_empty() || !field(call, "input").is_empty(),
                    |d| d.border_t_1(),
                )
                .child(small(meta(summary)));
            let mut failed = call["status"] == "error";
            if let Some(exit) = summary["exitCode"].as_i64() {
                failed |= exit != 0;
                title = title.child(
                    small(format!("Exit code {exit}"))
                        .rounded_full()
                        .px(zoom_px(6.))
                        .text_size(ui_px(10.))
                        .line_height(ui_px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(rgba(token_rgba(if exit == 0 {
                            "success-soft"
                        } else {
                            "danger-soft"
                        })))
                        .text_color(rgb(token(if exit == 0 { "success" } else { "danger" }))),
                );
            }
            title = title.child(fill_space());
            let expanded = self.opened(&Flag::Tall(tool.into()));
            if let Some(out) = output
                && !out.copy.is_empty()
            {
                if out.tall {
                    let name = if expanded { "Show less" } else { "Show all" };
                    title = title.child(
                        self.action(Flag::Tall(tool.into()), name, expanded)
                            .text_size(ui_px(11.))
                            .child(name),
                    );
                }
                title = title.child(prose::copy_button(
                    id("copy-output"),
                    "Copy output",
                    out.copy.clone(),
                    self.w,
                    self.cx,
                ));
            }
            card = card.child(title);
            if self.message.run_id.is_none() && !empty(summary) {
                card = card.child(hint("Output unavailable for this reply."));
            } else if output.is_none() && matches!(fetched, Some(Load::Loading)) {
                card = card.child(hint("Loading output…"));
            }
            if let Some(out) = output {
                let height = if expanded { None } else { clip };
                if !out.stdout.is_empty() {
                    let language = if read && out.stdout_complete {
                        file_language(field(call, "path"))
                    } else {
                        None
                    };
                    let mut block = row()
                        .items_start()
                        .flex_none()
                        .min_w_full()
                        .w_auto()
                        .whitespace_nowrap();
                    if read && let Some(gutter) = &out.gutter {
                        block = block.child(
                            div()
                                .flex_none()
                                .pr(zoom_px(10.))
                                .mr(zoom_px(10.))
                                .border_r_1()
                                .border_color(rgb(p.line))
                                .text_color(rgb(p.dim))
                                .text_right()
                                .child(gutter.clone()),
                        );
                    }
                    block = block.child(code(id("stdout"), out.stdout.clone(), language));
                    card = card.child(scroll(
                        id("stdout-view"),
                        if read {
                            "File content text"
                        } else {
                            "Output text"
                        },
                        source().child(block),
                        height,
                        self.history.reading(&self.scope),
                        self.w,
                        self.cx,
                    ));
                }
                if !out.stderr.is_empty() {
                    let color = if failed {
                        token("diff-remove-text")
                    } else {
                        p.sub
                    };
                    card = card
                        .child(
                            hint("Standard error")
                                .w_full()
                                .py(zoom_px(4.))
                                .border_t_1()
                                .border_b_1()
                                .border_color(rgb(p.line))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(ui_px(10.))
                                .line_height(ui_px(14.))
                                .text_color(rgb(if failed { token("danger") } else { p.muted }))
                                .bg(if failed {
                                    rgba(token_rgba("danger-soft"))
                                } else {
                                    rgb(p.sheet)
                                }),
                        )
                        .child(scroll(
                            id("stderr-view"),
                            "Error output text",
                            source().text_color(rgb(color)).child(code(
                                id("stderr"),
                                out.stderr.clone(),
                                None,
                            )),
                            height,
                            self.history.reading(&self.scope),
                            self.w,
                            self.cx,
                        ));
                }
                if out.partial {
                    if full && transcript(fetched.as_ref()).is_some() {
                        card = card.child(hint("Showing the first and last 8 MB of each stream."));
                    } else {
                        let label = "Show full output";
                        card = card.child(
                            row()
                                .flex_wrap()
                                .min_w_0()
                                .child(hint(format!(
                                    "Showing the first and last part of {}.",
                                    bytes(out.kept)
                                )))
                                .when(!full, |d| {
                                    d.child(
                                        self.action(Flag::Full(tool.into()), label, false)
                                            .child(label),
                                    )
                                })
                                .when(matches!(fetched, Some(Load::Loading)), |d| {
                                    d.child(spinning(self.style.motion, p.accent_strong))
                                }),
                        );
                    }
                }
                if !out.images.is_empty() {
                    let mut images = row()
                        .items_start()
                        .w_full()
                        .min_w_0()
                        .flex_wrap()
                        .gap(zoom_px(8.))
                        .p(zoom_px(8.));
                    for info in &out.images {
                        images = images.child(self.picture(call, info, &base));
                    }
                    card = card.child(images);
                }
                if out.omitted > 0 {
                    card = card.child(hint(format!(
                        "{} {} not kept. Unsupported or unreadable image.",
                        out.omitted,
                        if out.omitted == 1 {
                            "image was"
                        } else {
                            "images were"
                        }
                    )));
                }
                if out.truncated {
                    card = card.child(hint(
                        "The provider shortened this result before returning it.",
                    ));
                }
                if out.stdout.is_empty()
                    && out.stderr.is_empty()
                    && out.images.is_empty()
                    && !empty(summary)
                {
                    card = card.child(hint("No output."));
                }
            }
            if let Some(Load::Failed(reason)) = fetched
                && let Some(key) = request
            {
                card = card.child(self.retry(id("retry"), key, reason));
            }
        } else if !field(call, "command").is_empty() && call["background"] != true {
            if call["status"] != "running" {
                card = card.child(hint("Output was not recorded for this call."));
            } else if self.status == Status::Running {
                card = card.child(hint("The output appears when the command finishes."));
            }
        }
        card
    }
}
