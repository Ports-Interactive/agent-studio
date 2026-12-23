use super::at;
use agent_studio_native::workflows::pictured::step_text;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

const PROMPT: &str = "Write about {{input.topic}} from {{research.output}}, in the words of \
                      {{previous.output}}. Leave {{ghost.text}} out, and number it {{index}} of \
                      {{run.title}}.";
const CODE: &str = "{\"topic\": \"{{trigger.topic}}\"}";

pub fn draw(_: &mut Window, _: &mut App) -> AnyElement {
    let wide = |top: f32| at(24., top).w(px(360.));
    let code = step_text("code", "Value", CODE).rows(2).code();
    let empty = step_text("empty", "Folder", "").placeholder("Value");
    div()
        .child(wide(24.).child(step_text("prompt", "Prompt", PROMPT).rows(3)))
        .child(wide(140.).child(code))
        .child(wide(220.).child(step_text("line", "Item", "{{research.output}}")))
        .child(wide(276.).child(empty))
        .into_any_element()
}
