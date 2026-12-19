//! One editing session. Invalid input stays local until every field validates.
use super::*;

const EXAMPLE: &str = r#"{"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"],"additionalProperties":false}"#;
const SCHEMA: &str = "Structured output · JSON Schema";
const FALLBACK: &str = "Fallback models";
const BUDGET: &str = "Thinking token budget";

pub(super) struct Form {
    owner: String,
    provider: Provider,
    original: ChatInstructions,
    text: Entity<TextareaState>,
    schema: Entity<TextareaState>,
    fallback: Entity<InputState>,
    budget: Entity<InputState>,
    pub(super) scroll: ScrollHandle,
    errors: [Option<&'static str>; 3],
    warning: Option<&'static str>,
}
impl Form {
    pub(super) fn report(&self) -> Value {
        json!({"provider": self.provider.id(), "valid": self.valid(),
            "errors":self.errors.map(|v|v.is_some()), "warning":self.warning.is_some()})
    }
    fn valid(&self) -> bool {
        self.errors.iter().all(Option::is_none)
    }
    fn draft(&self, cx: &App) -> ChatInstructions {
        ChatInstructions {
            instructions: self.text.read(cx).value().to_string(),
            schema: self.schema.read(cx).value().to_string(),
            fallback: self.fallback.read(cx).value().to_string(),
            budget: self.budget.read(cx).value().to_string(),
        }
    }
}
impl Studio {
    pub(in crate::workspace) fn open_chat_instructions(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if ws.active_run().is_some() || ws.worker(cx) || ws.revisions.locked(&ws.active) {
            return self.dismiss_panel(w, cx);
        }
        let owner = ws.key();
        let provider = ws.settings().provider;
        let original = ChatInstructions::read(ws.settings());
        let text = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Optional")
                .auto_grow(8, 8)
        });
        let schema = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder(EXAMPLE)
                .auto_grow(7, 7)
        });
        let fallback = cx.new(|cx| InputState::new(w, cx).placeholder("CLI default"));
        let budget = cx.new(|cx| InputState::new(w, cx).placeholder("Automatic"));
        text.update(cx, |field, cx| {
            field.set_value(original.instructions.clone(), w, cx)
        });
        schema.update(cx, |field, cx| {
            field.set_value(original.schema.clone(), w, cx)
        });
        fallback.update(cx, |field, cx| {
            field.set_value(original.fallback.clone(), w, cx)
        });
        budget.update(cx, |field, cx| {
            field.set_value(original.budget.clone(), w, cx)
        });
        let mut errors = [None; 3];
        if provider != Provider::Gemini {
            errors[0] = instructions::check_schema(&original.schema).err();
            cx.subscribe_in(&schema, w, |s, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(form) = &mut s.ws_mut().instructions.dialog
                    && form.schema == *input
                {
                    form.errors[0] = instructions::check_schema(&input.read(cx).value()).err();
                    cx.notify();
                }
            })
            .detach();
        }
        if provider == Provider::Claude {
            errors[1] = instructions::fallback_models(&original.fallback).err();
            errors[2] = instructions::thinking_budget(&original.budget).err();
            for field in [&fallback, &budget] {
                cx.subscribe_in(field, w, |s, input, event: &InputEvent, w, cx| {
                    let Some(form) = &mut s.ws_mut().instructions.dialog else {
                        return;
                    };
                    if *input != form.fallback && *input != form.budget {
                        return;
                    }
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        s.apply_chat_instructions(w, cx);
                    } else if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value();
                        if form.fallback == *input {
                            form.errors[1] = instructions::fallback_models(&value).err();
                        } else {
                            form.errors[2] = instructions::thinking_budget(&value).err();
                        }
                        cx.notify();
                    }
                })
                .detach();
            }
        }
        text.update(cx, |field, cx| field.focus(w, cx));
        self.ws_mut().instructions.dialog = Some(Form {
            owner,
            provider,
            original,
            text,
            schema,
            fallback,
            budget,
            errors,
            scroll: ScrollHandle::new(),
            warning: None,
        });
    }
    pub(in crate::workspace) fn apply_chat_instructions(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(form) = &ws.instructions.dialog else {
            return;
        };
        if !form.valid() || ws.panel != Some(Panel::Configure) {
            return;
        }
        let warning =
            if form.owner != ws.key() || ws.settings().provider != form.provider || ws.worker(cx) {
                Some("The conversation changed. Reopen chat instructions.")
            } else if ws.active_run().is_some()
                || ws.revisions.locked(&ws.active)
                || ws.repos.locked(&ws.active)
            {
                Some("Wait for the current work to finish.")
            } else {
                None
            };
        let latest = ChatInstructions::read(ws.settings());
        if warning.is_some() || form.original != latest {
            let Some(form) = &mut self.ws_mut().instructions.dialog else {
                return;
            };
            form.warning = warning.or(Some(STALE));
            form.original = latest;
            cx.notify();
            return;
        }
        match form.draft(cx).apply(ws.settings()) {
            Ok(next) => {
                self.update_settings(next, false, w, cx);
                self.dismiss_panel(w, cx);
            }
            Err(message) => {
                if let Some(form) = &mut self.ws_mut().instructions.dialog {
                    form.warning = Some(message);
                    cx.notify();
                }
            }
        }
    }
    pub(in crate::workspace) fn chat_instructions(&self, cx: &Context<Self>) -> Div {
        let Some(form) = &self.ws().instructions.dialog else {
            return div();
        };
        let p = palette();
        let field = |name: &'static str,
                     control: Div,
                     hint: Option<&'static str>,
                     error: Option<&'static str>| {
            col()
                .w_full()
                .gap(zoom_px(6.))
                .flex_none()
                .child(label(name, 13., p.sub))
                .child(control)
                .when_some(hint, |d, h| d.child(label(h, 12., p.muted)))
                .when_some(error, |d, e| {
                    d.child(label(e, 13., p.alert).id((name, 0usize)).role(Role::Alert))
                })
        };
        col()
            .w_full()
            .flex_none()
            .gap(zoom_px(16.))
            .p(zoom_px(4.))
            .child(field(
                "Instructions",
                self.option_input(
                    "instruction-text",
                    Textarea::new(&form.text).aria_label("Instructions"),
                ),
                None,
                None,
            ))
            .when(form.provider != Provider::Gemini, |d| {
                d.child(field(
                    SCHEMA,
                    self.option_input(
                        "output-schema",
                        Textarea::new(&form.schema).aria_label(SCHEMA),
                    )
                    .font_family(code_font()),
                    None,
                    form.errors[0],
                ))
            })
            .when(form.provider == Provider::Claude, |d| {
                d.child(field(
                    FALLBACK,
                    self.option_input("fallback-model", self.input_box(&form.fallback, FALLBACK)),
                    Some("Comma-separated · sonnet,haiku"),
                    form.errors[1],
                ))
                .child(field(
                    BUDGET,
                    self.option_input("thinking-tokens", self.input_box(&form.budget, BUDGET)),
                    Some("0 turns thinking off."),
                    form.errors[2],
                ))
            })
            .when_some(form.warning, |d, e| {
                d.child(
                    label(e, 13., p.alert)
                        .id("instructions-warning")
                        .role(Role::Alert),
                )
            })
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(zoom_px(8.))
                    .justify_end()
                    .child(self.option_button(
                        "cancel",
                        "Cancel",
                        ButtonKind::Secondary,
                        true,
                        cx,
                        Self::dismiss_panel,
                    ))
                    .child(self.option_button(
                        "save-panel",
                        "Save instructions",
                        ButtonKind::Primary,
                        form.valid(),
                        cx,
                        Self::apply_chat_instructions,
                    )),
            )
    }
}
