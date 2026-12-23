use super::at;
use agent_studio_native::{
    look::HasLook,
    ui::{measured, scroll_box, text_area},
};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window,
    base::input::TextareaState, div, px,
};

pub struct State {
    text: Entity<TextareaState>,
    empty: Entity<TextareaState>,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text =
            "The first line of an instruction.\nA second one, a little longer than its field is.";
        Self {
            text: cx.new(|cx| TextareaState::new(window, cx).default_value(text)),
            empty: cx.new(|cx| TextareaState::new(window, cx).placeholder("Instructions")),
        }
    }
}

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let now = state.read(cx);
    let line = |text: String| {
        div()
            .text_color(look.text_secondary)
            .text_size(look.text_base)
            .line_height(px(28.))
            .child(text)
    };
    let rows = (1..=24).map(|at| line(format!("Conversation {at}")));
    let long =
        "A line of code that goes on for much longer than what holds it has room for, to its end";
    div()
        .child(at(24., 24.).child(measured(
            "down",
            scroll_box("down").w(px(200.)).h(px(180.)).children(rows),
        )))
        .child(
            at(248., 24.).child(measured(
                "across",
                scroll_box("across")
                    .sideways()
                    .w(px(260.))
                    .h(px(60.))
                    .child(line(long.into()).flex_none().whitespace_nowrap()),
            )),
        )
        .child(
            at(248., 100.)
                .w(px(260.))
                .child(text_area("text", "Text", &now.text).rows(3)),
        )
        .child(
            at(532., 24.)
                .w(px(260.))
                .child(text_area("empty", "Instructions", &now.empty).rows(3)),
        )
        // So much that its thumb is as short as one gets.
        .child(
            at(532., 120.).child(measured(
                "long",
                scroll_box("long")
                    .w(px(120.))
                    .h(px(100.))
                    .child(div().h(px(40000.))),
            )),
        )
        // Where the first box's thumb is.
        .child(at(216., 40.).child(measured("thumb", div().w(px(6.)).h(px(12.)))))
        .into_any_element()
}
