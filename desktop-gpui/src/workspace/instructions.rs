//! Editors stay local to the verified workspace. Only Save changes a future
//! provider request. Leave in-flight replies and their frozen settings alone.
use super::*;
use crate::controls::{self, ButtonKind};
use domain::instructions::{self, ChatInstructions, Scope};
mod chat;

const STALE: &str =
    "These instructions changed on another device. Save again to replace them with your text.";
const SAVE_FAILED: &str =
    "The instructions could not be saved. Your text is still here. Try again.";

#[derive(Default)]
pub(super) struct Editors {
    shared: Vec<Shared>,
    dialog: Option<chat::Form>,
}
struct Shared {
    scope: Scope,
    input: Entity<TextareaState>,
    base: Option<String>,
    busy: bool,
    dirty: bool,
    summary: String,
    error: Option<&'static str>,
    feedback: Option<&'static str>,
}
impl Shared {
    fn update(&mut self, value: &str) {
        let default = self.scope.default_text();
        self.dirty = value != self.base.as_deref().unwrap_or(default);
        let name = if self.scope == Scope::Claude && value == default {
            "Default instructions"
        } else if !value.trim().is_empty() {
            "Custom instructions"
        } else if self.scope == Scope::Claude {
            "Off · No added Claude instructions"
        } else {
            "Off · No added Codex instructions"
        };
        let count = value.encode_utf16().count();
        let state = if self.dirty {
            " · Unsaved changes"
        } else {
            ""
        };
        self.summary = format!("{name} · {count} characters{state}");
    }
    fn hydrate(&mut self, incoming: Option<&str>, w: &mut Window, cx: &mut Context<Studio>) {
        let value = incoming.unwrap_or(self.scope.default_text());
        self.base = incoming.map(str::to_owned);
        self.input
            .update(cx, |e, cx| e.set_value(value.to_owned(), w, cx));
        self.feedback = None;
        self.error = None;
        self.update(value);
    }
}
impl Editors {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn unsaved(&self) -> bool {
        self.shared.iter().any(|row| row.dirty || row.busy)
    }

    fn shared_mut(&mut self, scope: Scope) -> Option<&mut Shared> {
        self.shared.iter_mut().find(|e| e.scope == scope)
    }
    pub(super) fn scroll(&self) -> Option<&ScrollHandle> {
        self.dialog.as_ref().map(|form| &form.scroll)
    }
    pub(super) fn close(&mut self) {
        self.dialog = None;
    }
    pub(super) fn report(&self) -> Value {
        let mut result = json!({});
        for row in &self.shared {
            result[row.scope.provider().id()] = json!({"dirty":row.dirty,"busy":row.busy,
                "error":row.error.is_some(),"saved":row.feedback.is_some()});
        }
        result["dialog"] = self.dialog.as_ref().map_or(Value::Null, chat::Form::report);
        result
    }
}

impl Studio {
    pub(super) fn sync_instruction_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.page != Page::Settings || !ws.ready {
            return;
        }
        for scope in Scope::ALL {
            let current = scope.read(&ws.store.meta);
            if let Some(row) = ws.instructions.shared_mut(scope) {
                if !row.dirty && !row.busy && current != row.base.as_deref() {
                    row.hydrate(current, w, cx);
                }
                continue;
            }
            let input = cx.new(|cx| {
                TextareaState::new(w, cx)
                    .placeholder(format!(
                        "No instructions are added to {} chats.",
                        scope.provider().name()
                    ))
                    .auto_grow(6, 6)
            });
            cx.subscribe_in(&input, w, move |s, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(row) = s.ws_mut().instructions.shared_mut(scope)
                    && row.input == *input
                    && !row.busy
                {
                    row.feedback = None;
                    row.update(&input.read(cx).value());
                    cx.notify();
                }
            })
            .detach();
            let mut row = Shared {
                scope,
                input,
                base: None,
                busy: false,
                dirty: false,
                summary: String::new(),
                error: None,
                feedback: None,
            };
            row.hydrate(current, w, cx);
            ws.instructions.shared.push(row);
        }
    }
    fn save_shared_instructions(
        &mut self,
        scope: Scope,
        reset: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if ws.page != Page::Settings || !ws.ready || ws.sync.closing {
            return;
        }
        let Some(row) = ws.instructions.shared_mut(scope) else {
            return;
        };
        if row.busy {
            return;
        }
        let value = row.input.read(cx).value();
        let next = if reset {
            None
        } else {
            match scope.stored(&value) {
                Ok(v) => v,
                Err(message) => {
                    row.error = Some(message);
                    row.feedback = None;
                    cx.notify();
                    return;
                }
            }
        };
        let before = scope.read(&ws.store.meta).map(str::to_owned);
        row.feedback = None;
        if before != row.base {
            row.base = before;
            row.update(&value);
            row.error = Some(STALE);
            cx.notify();
            return;
        }
        row.busy = true;
        row.error = None;
        let instance = ws.instance.clone();
        scope.replace(ws.store.meta_mut(), before.as_deref(), next.clone());
        if ws.sync.fault.is_some() {
            self.retry_save(w, cx);
        }
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let ws = s.ws_mut();
                if ws.instance != instance {
                    return;
                }
                let replaced = scope.read(&ws.store.meta) != next.as_deref();
                if result.is_err() && !replaced {
                    scope.replace(ws.store.meta_mut(), next.as_deref(), before);
                }
                let current = scope.read(&ws.store.meta);
                let Some(row) = ws.instructions.shared_mut(scope) else {
                    return;
                };
                row.busy = false;
                if result.is_err() || replaced {
                    row.base = current.map(str::to_owned);
                    let value = row.input.read(cx).value();
                    row.update(&value);
                    row.error = Some(if replaced { STALE } else { SAVE_FAILED });
                } else {
                    row.hydrate(current, w, cx);
                    row.feedback = Some(match (scope, reset || next.is_none()) {
                        (Scope::Claude, true) => "Restored the default instructions.",
                        (Scope::Claude, false) => "Saved for the next Claude reply.",
                        (Scope::Codex, true) => "Codex chats get no added instructions.",
                        (Scope::Codex, false) => "Saved for the next Codex reply.",
                    });
                }
                cx.notify();
            }),
        );
    }
    pub(super) fn option_button(
        &self,
        id: &'static str,
        name: &'static str,
        kind: ButtonKind,
        enabled: bool,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        controls::text_button(id, name, kind)
            .relative()
            .when_some(self.ws().inspect.as_ref(), |d, p| {
                d.child(p.bounds(id.into()))
            })
            .when(!enabled, |d| {
                d.cursor_default()
                    .tab_stop(false)
                    .aria_disabled(true)
                    .opacity(0.48)
            })
            .when(enabled, |d| {
                d.on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    run(s, w, cx);
                }))
            })
    }
    pub(super) fn option_input(&self, id: &'static str, field: impl IntoElement) -> Div {
        div()
            .relative()
            .w_full()
            .flex_none()
            .when_some(self.ws().inspect.as_ref(), |d, p| {
                d.child(p.bounds(id.into()))
            })
            .child(field)
    }
    pub(super) fn instruction_sections(&self, width: f32, cx: &Context<Self>) -> Vec<Div> {
        let p = palette();
        self.ws()
            .instructions
            .shared
            .iter()
            .map(|row_data| {
                let scope = row_data.scope;
                let (name, field, save, save_name, reset, reset_name) = match scope {
                    Scope::Claude => (
                        "Claude chat instructions",
                        "claude-text",
                        "claude-save",
                        "Save Claude instructions",
                        "claude-reset",
                        "Reset to default",
                    ),
                    Scope::Codex => (
                        "Codex chat instructions",
                        "codex-text",
                        "codex-save",
                        "Save Codex instructions",
                        "codex-reset",
                        "Clear",
                    ),
                };
                self.setting("file-text", name, width)
                    .child(
                        self.option_input(
                            field,
                            Textarea::new(&row_data.input)
                                .aria_label(name)
                                .disabled(row_data.busy),
                        ),
                    )
                    .child(label(row_data.summary.clone(), 12., p.sub))
                    .child(
                        row()
                            .flex_wrap()
                            .gap(zoom_px(10.))
                            .w_full()
                            .child(self.option_button(
                                save,
                                if row_data.busy {
                                    "Saving…"
                                } else {
                                    save_name
                                },
                                ButtonKind::Secondary,
                                !row_data.busy && row_data.dirty,
                                cx,
                                move |s, w, cx| s.save_shared_instructions(scope, false, w, cx),
                            ))
                            .child(self.option_button(
                                reset,
                                reset_name,
                                ButtonKind::Quiet,
                                !row_data.busy && (row_data.base.is_some() || row_data.dirty),
                                cx,
                                move |s, w, cx| s.save_shared_instructions(scope, true, w, cx),
                            )),
                    )
                    .when_some(row_data.error, |d, e| {
                        d.child(label(e, 13., p.alert).id((field, 0usize)).role(Role::Alert))
                    })
                    .when_some(row_data.feedback, |d, e| {
                        d.child(label(e, 13., p.sub).id((field, 1usize)).role(Role::Status))
                    })
            })
            .collect()
    }
}
