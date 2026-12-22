use agent_studio_native::{
    look::HasLook,
    ui::{TextStyles, measured},
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

pub fn draw(_: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let sizes = [
        ("2xs", look.text_2xs),
        ("xs", look.text_xs),
        ("sm", look.text_sm),
        ("base", look.text_base),
        ("md", look.text_md),
        ("lg", look.text_lg),
        ("xl", look.text_xl),
        ("2xl", look.text_2xl),
        ("3xl", look.text_3xl),
    ];
    let mut texts = div();
    for (row, (name, size)) in sizes.into_iter().enumerate() {
        for (column, weight) in [400., 500., 600.].into_iter().enumerate() {
            texts = texts.child(
                div()
                    .absolute()
                    .left(px(16. + column as f32 * 230.))
                    .top(px(16. + row as f32 * 34.))
                    .sized(size, &look)
                    .whitespace_nowrap()
                    .weight(weight)
                    .child(measured(
                        format!("{name}-{weight}"),
                        "Agent Studio, 1 of 12",
                    )),
            );
        }
    }
    texts.into_any_element()
}
