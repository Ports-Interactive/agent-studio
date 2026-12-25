//! Chat instructions (ChatInstructions.svelte): what is added to a chat's prompt, the shape its
//! answers take, and for Claude the models to fall back on and how much it may think.
use crate::{
    history,
    look::HasLook,
    model::{ChatSettings, HasModel, Provider},
    ui::{
        Button, Field, Kind, Modal, TextStyles, dialog, dialog_actions, field, spoken, text_area,
    },
};
use agent_studio_core::structured_output;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
    base::input::{InputState, TextareaState},
    div, px,
};
use std::collections::HashSet;

const NAME: &str = "chat-instructions";
/// A schema, as the field for one shows while it is empty.
const EXAMPLE: &str = r#"{"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"],"additionalProperties":false}"#;

/// Opens the instructions of what the window shows, a chat or a new one.
pub fn open(_: &ClickEvent, window: &mut Window, cx: &mut App) {
    show(window, cx);
}

/// Those of an open chat stand in its side panel, and a new one's in a dialog until it begins.
pub fn show(window: &mut Window, cx: &mut App) {
    if let Some(chat) = cx.model().nav.read(cx).chat().cloned() {
        return crate::panel::show_details(&chat, cx);
    }
    let settings = cx.model().next.read(cx).settings(cx);
    let editor = cx.new(|cx| Instructions::new(settings, window, cx));
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, editor, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

struct Instructions {
    provider: Provider,
    text: Entity<TextareaState>,
    schema: Entity<TextareaState>,
    fallback: Entity<InputState>,
    budget: Entity<InputState>,
}

/// What is wrong with a field, or what it holds.
type Read<T> = Result<Option<T>, &'static str>;

/// The models to fall back on, as the CLI takes them (`normalizeFallbackModel`).
fn fallbacks(text: &str) -> Read<String> {
    let models: Vec<&str> = text.split(',').map(str::trim).collect();
    let joined = models.join(",");
    if joined.is_empty() {
        return Ok(None);
    }
    let is_model = |model: &str| {
        let model = model.strip_suffix("[1m]").unwrap_or(model);
        model.starts_with(|first: char| first.is_ascii_alphanumeric())
            && model
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric() || "._:/@-".contains(letter))
    };
    let distinct: HashSet<&&str> = models.iter().collect();
    if distinct.len() == models.len() && models.iter().all(|model| is_model(model)) {
        Ok(Some(joined))
    } else {
        Err("Enter distinct model aliases or IDs, separated by commas.")
    }
}

/// How many tokens Claude may think: nothing leaves it to the CLI.
fn budget(text: &str) -> Read<u64> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    // A number as one types it: 1e3 is a whole one too.
    let number = text.parse::<f64>().ok();
    let whole = number.filter(|number| *number >= 0. && number.fract() == 0.);
    whole
        .map(|number| Some(number as u64))
        .ok_or("Use a whole number.")
}

impl Instructions {
    fn new(settings: ChatSettings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Another chat, as an alert leads to, is none of what is written here.
        history::close_elsewhere(NAME, cx);
        let area = |text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.to_owned();
            cx.new(|cx| {
                let mut area = TextareaState::new(window, cx);
                area.set_value(text, window, cx);
                area
            })
        };
        let text = area(&settings.instructions, window, cx);
        let schema = settings.output_schema.clone().unwrap_or_default();
        let schema = area(&schema, window, cx);
        let line = |text: String,
                    placeholder: &'static str,
                    window: &mut Window,
                    cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut line = InputState::new(window, cx);
                line.set_value(text, window, cx);
                line.set_placeholder(placeholder, window, cx);
                line
            })
        };
        let fallback = settings.fallback_model.clone().unwrap_or_default();
        let fallback = line(fallback.to_string(), "CLI default", window, cx);
        let tokens = settings.max_thinking_tokens;
        let tokens = tokens.map(|tokens| tokens.to_string()).unwrap_or_default();
        let budget = line(tokens, "Automatic", window, cx);
        for field in [&fallback, &budget] {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        for area in [&text, &schema] {
            cx.observe(area, |_, _, cx| cx.notify()).detach();
        }
        Self {
            provider: settings.provider,
            text,
            schema,
            fallback,
            budget,
        }
    }

    fn schema(&self, cx: &App) -> Result<Option<String>, String> {
        let text = self.schema.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return Ok(None);
        }
        structured_output::schema(&text).map(|_| Some(text))
    }

    fn fallbacks(&self, cx: &App) -> Read<String> {
        fallbacks(&self.fallback.read(cx).value())
    }

    fn budget(&self, cx: &App) -> Read<u64> {
        budget(&self.budget.read(cx).value())
    }

    /// The settings as they are written here, or none while something is wrong with them.
    fn written(&self, cx: &App) -> Option<ChatSettings> {
        let settings = cx.model().next.read(cx).settings(cx);
        let claude = self.provider == Provider::Claude;
        let schema = match self.provider {
            Provider::Gemini => None,
            _ => self.schema(cx).ok()?,
        };
        let (fallbacks, budget) = match claude {
            true => (self.fallbacks(cx).ok()?, self.budget(cx).ok()?),
            false => (None, None),
        };
        Some(ChatSettings {
            instructions: self.text.read(cx).value().to_string().into(),
            output_schema: schema.map(Into::into),
            fallback_model: fallbacks.map(Into::into),
            max_thinking_tokens: budget,
            ..settings
        })
    }

    fn save(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.submit(cx);
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = self.written(cx) else {
            return;
        };
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.change(settings, None, cx));
        close(cx);
    }
}

impl Render for Instructions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let labelled = |name: &'static str, field: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .sized(look.text_sm, &look)
                .weight(500.)
                .text_color(look.text_secondary)
                .child(name)
                .child(field)
        };
        let problem = |text: SharedString| {
            div()
                .id(text.clone())
                .role(Role::Alert)
                .aria_label(text.clone())
                .text_size(look.text_md)
                .leading(look.leading_normal)
                .text_color(look.text_secondary)
                .child(text)
        };
        let hint = |text: &'static str| {
            spoken(text, text)
                .mt(px(-8.))
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child(text)
        };
        // Enter in a single line saves, as in any form.
        let submits = |line: Field| {
            let enter = cx.listener(|this: &mut Self, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" {
                    this.submit(cx);
                    cx.stop_propagation();
                }
            });
            div().capture_key_down(enter).child(line).into_any_element()
        };
        let has_schema = self.provider != Provider::Gemini;
        let is_claude = self.provider == Provider::Claude;
        let schema = self.schema(cx).err().map(SharedString::from);
        let (fallbacks, budget) = (self.fallbacks(cx).err(), self.budget(cx).err());
        let can_save = self.written(cx).is_some();
        let mut fields = vec![
            labelled(
                "Instructions",
                text_area("instructions/text", "Instructions", &self.text)
                    .rows(8)
                    .labelled()
                    .spelled()
                    .placeholder("Optional")
                    .into_any_element(),
            )
            .into_any_element(),
        ];
        if has_schema {
            let area = text_area(
                "instructions/schema",
                "Structured output · JSON Schema",
                &self.schema,
            )
            .rows(7)
            .labelled()
            .placeholder(EXAMPLE)
            .invalid(schema.is_some());
            fields.push(
                labelled(
                    "Structured output · JSON Schema",
                    area.code().into_any_element(),
                )
                .into_any_element(),
            );
            fields.extend(schema.map(|schema| problem(schema).into_any_element()));
        }
        if is_claude {
            let line = field("instructions/fallback", "Fallback models", &self.fallback)
                .labelled()
                .invalid(fallbacks.is_some());
            fields.push(labelled("Fallback models", submits(line)).into_any_element());
            fields.push(hint("Comma-separated: sonnet,haiku").into_any_element());
            fields.extend(fallbacks.map(|said| problem(said.into()).into_any_element()));
            let line = field("instructions/budget", "Thinking token budget", &self.budget)
                .labelled()
                .invalid(budget.is_some());
            fields.push(labelled("Thinking token budget", submits(line)).into_any_element());
            fields.push(hint("0 turns thinking off.").into_any_element());
            fields.extend(budget.map(|said| problem(said.into()).into_any_element()));
        }
        let actions = dialog_actions(cx)
            .mt(px(8.))
            .child(Button::new("instructions/cancel", "Cancel").on_click(|_, _, cx| close(cx)))
            .child(
                Button::new("instructions/save", "Save instructions")
                    .kind(Kind::Primary)
                    .disabled(!can_save)
                    .on_click(cx.listener(Self::save)),
            );
        dialog(NAME, "Chat instructions")
            .modal(Modal::default())
            .first(&self.text.focus_handle(cx))
            .on_close(|_, cx| close(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .py(px(4.))
                    .children(fields)
                    .child(actions),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_models_are_distinct_names() {
        assert_eq!(
            fallbacks(" sonnet , haiku"),
            Ok(Some("sonnet,haiku".into()))
        );
        assert_eq!(fallbacks("  "), Ok(None));
        let long = "us.anthropic.claude-opus-5-5[1m]";
        assert_eq!(fallbacks(long), Ok(Some(long.into())));
        for wrong in ["sonnet,sonnet", "sonnet,,haiku", "-x", "a b"] {
            assert!(fallbacks(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_budget_is_a_whole_number_or_none() {
        assert_eq!(budget(" "), Ok(None));
        assert_eq!(budget("0"), Ok(Some(0)));
        assert_eq!(budget("32000"), Ok(Some(32000)));
        for wrong in ["-1", "1.5", "many"] {
            assert!(budget(wrong).is_err(), "{wrong}");
        }
    }
}
