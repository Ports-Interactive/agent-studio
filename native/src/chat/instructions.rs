//! What is added to the prompt of a new chat, the shape its answers take, and for Claude who answers
//! while its model is busy and how much it may think: a dialog until the chat begins, whose side panel
//! has them from then on (panel/details.rs).
use crate::{
    history,
    kit::{Child, Choice, area, cancel, dialog, el, error, field, go, opt, pick},
    model::{ChatSettings, HasModel, Provider, names},
};
use agent_studio_core::structured_output;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, Render, SharedString, Window,
    base::input::{InputState, TextareaState},
};

const NAME: &str = "chat-instructions";
/// A schema, as the field for one shows while it is empty.
const EXAMPLE: &str = r#"{ "type": "object" }"#;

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
    /// Its answers are asked for as JSON, and the schema of that.
    json: bool,
    schema: Entity<TextareaState>,
    /// Those who answer while its model is busy, by their ids as the CLI takes them.
    fallback: SharedString,
    budget: Entity<InputState>,
}

/// What is wrong with a field, or what it holds.
type Read<T> = Result<Option<T>, &'static str>;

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
        let area = |text: &str, says: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.to_owned();
            cx.new(|cx| {
                let mut area = TextareaState::new(window, cx).placeholder(says);
                area.set_value(text, window, cx);
                area
            })
        };
        let text = area(&settings.instructions, "None", window, cx);
        let schema = settings.output_schema.clone().unwrap_or_default();
        let schema = area(&schema, EXAMPLE, window, cx);
        let tokens = settings.max_thinking_tokens;
        let tokens = tokens.map(|tokens| tokens.to_string()).unwrap_or_default();
        let budget = cx.new(|cx| {
            let mut line = InputState::new(window, cx).placeholder("Automatic");
            line.set_value(tokens, window, cx);
            line
        });
        cx.observe(&budget, |_, _, cx| cx.notify()).detach();
        for area in [&text, &schema] {
            cx.observe(area, |_, _, cx| cx.notify()).detach();
        }
        Self {
            provider: settings.provider,
            text,
            json: settings.output_schema.is_some(),
            schema,
            fallback: settings.fallback_model.clone().unwrap_or_default(),
            budget,
        }
    }

    fn schema(&self, cx: &App) -> Result<Option<String>, String> {
        let text = self.schema.read(cx).value().trim().to_owned();
        if text.is_empty() || !self.json {
            return Ok(None);
        }
        structured_output::schema(&text).map(|_| Some(text))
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
        let budget = match claude {
            true => self.budget(cx).ok()?,
            false => None,
        };
        let fallback = Some(self.fallback.clone()).filter(|own| claude && !own.is_empty());
        Some(ChatSettings {
            instructions: self.text.read(cx).value().to_string().into(),
            output_schema: schema.map(Into::into),
            fallback_model: fallback,
            max_thinking_tokens: budget,
            ..settings
        })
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

impl Instructions {
    /// The shape its answers take, once they are asked for as JSON.
    fn shape(&self, cx: &mut Context<Self>) -> Vec<Child> {
        let (json, own) = (self.json, cx.entity());
        let tick = el("input")
            .key("instructions/json")
            .attr("type", "checkbox")
            .role("checkbox")
            .says("Answer as JSON")
            .checked(json)
            .aria(json)
            .press(move |_, _, cx| {
                own.update(cx, |this, cx| {
                    this.json = !json;
                    cx.notify();
                });
            });
        let mut all: Vec<Child> = vec![opt("Answer as JSON", None, vec![tick.into()]).into()];
        if json {
            let area = area(&self.schema, "JSON schema", 5).key("instructions/schema").class("code");
            all.push(area.into());
            all.extend(self.schema(cx).err().map(|why| error(why).into()));
        }
        all
    }

    /// Who answers while its model is busy, and how much it may think.
    fn claude(&self, cx: &mut Context<Self>) -> Vec<Child> {
        let settings = cx.model().next.read(cx).settings(cx);
        let accounts = cx.model().accounts.read(cx);
        let listed = accounts.listed(settings.provider, settings.connection_id.as_ref());
        let listed = listed.map_or(&[][..], Vec::as_slice);
        let mut list = vec![Choice::new(SharedString::default(), "Wait")];
        let others = listed.iter().filter(|model| model.id != settings.model);
        list.extend(others.map(|model| {
            let name = names::selected_model_name(&model.id, listed);
            Choice::new(model.id.clone(), name)
        }));
        let own = cx.entity();
        let busy = pick("If the model is busy", self.fallback.clone(), list, move |model, _, cx| {
            own.update(cx, |this, cx| {
                this.fallback = model;
                cx.notify();
            });
        });
        let busy = busy.unknown(self.fallback.clone()).draw().key("instructions/fallback");
        let line = field(&self.budget, "Tokens it may think").key("instructions/budget");
        let line = line.style("width:110px");
        let mut all: Vec<Child> = vec![
            opt("If the model is busy", None, vec![busy.into()]).into(),
            opt("Tokens it may think", None, vec![line.into()]).into(),
        ];
        all.extend(self.budget(cx).err().map(|why| error(why).into()));
        all
    }
}

impl Render for Instructions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_save = self.written(cx).is_some();
        let own = cx.entity();
        let mut fields: Vec<Child> =
            vec![area(&self.text, "Instructions", 7).key("instructions/text").into()];
        if self.provider != Provider::Gemini {
            fields.extend(self.shape(cx));
        }
        if self.provider == Provider::Claude {
            fields.extend(self.claude(cx));
        }
        let saves = own.clone();
        let first = self.text.focus_handle(cx);
        dialog(NAME, "Instructions for this chat")
            .first(&first)
            .on_close(|_, cx| close(cx))
            .children(fields)
            .foot(cancel("Cancel", |_, cx| close(cx)).key("instructions/cancel"))
            .foot(
                go("Save")
                    .key("instructions/save")
                    .disabled(!can_save)
                    .press(move |_, _, cx| saves.update(cx, |this, cx| this.submit(cx))),
            )
            .draw(window, cx)
            // Enter in a line of it saves, as in any form. In what takes several it begins another.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let line = own.read(cx).budget.focus_handle(cx);
                if event.keystroke.key == "enter" && line.is_focused(window) {
                    own.update(cx, |this, cx| this.submit(cx));
                    cx.stop_propagation();
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
