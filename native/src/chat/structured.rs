//! What a reply answers whose chat asks for structured output (Chat instructions): JSON of its own
//! shape, shown whole as code and never read as Markdown.
use super::{Of, Piece};
use crate::{
    look::HasLook,
    model::Message,
    text::highlight,
    ui::{Code, Set, code_leading, code_lines, measured, scroll_box, spoken},
};
use gpui_kit::{
    FontWeight, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use std::{cell::OnceCell, rc::Rc};

/// Whether the text of a reply is such an answer.
pub fn is_structured(message: &Message) -> bool {
    let settings = message.settings.as_ref();
    settings.is_some_and(|settings| settings.output_schema.is_some()) && !message.compact
}

/// The answer in the colors of JSON, a line of it never broken.
pub fn answer(of: &Of, text: SharedString) -> Piece {
    let (version, said) = (text.len() as u64, text.clone());
    let kept = OnceCell::new();
    let answer = Piece::new(of.key("answer/json"), version, move |_, cx| {
        let look = cx.look();
        let code = kept.get_or_init(|| {
            let paints = highlight::language("json").map(|json| highlight::runs(json, &text));
            Rc::new(Code::new(text.clone()).painted(paints.unwrap_or_default()))
        });
        let size = look.code_size;
        let set = Set {
            font: look.code.font(FontWeight(400.)),
            size,
            leading: code_leading(size, 1.65, look.scale),
            color: look.code_text,
            faint: look.text_faint,
            selection: look.selection,
            along: px(14.),
            left: px(16.),
            // What ends a line has no room after it, as a browser scrolls it.
            right: px(0.),
            numbers: Vec::new(),
            stays: None,
            head: [px(0.); 2],
            tabs: 8,
        };
        let lines = code_lines("lines", code.clone(), set);
        let block = div()
            .id("structured")
            .role(Role::Group)
            .aria_label("Structured output")
            .w_full()
            .overflow_hidden()
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.code_bg)
            .child(spoken("json", text.clone()).child(scroll_box("code").sideways().child(lines)));
        measured("structured", block).into_any_element()
    });
    answer.says(move |_| vec![Code::new(said.clone()).said()])
}
