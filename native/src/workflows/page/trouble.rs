//! What went wrong with a workflow, over its graph or in one of its dialogs (`.error-banner`).
use crate::{
    look::HasLook,
    ui::{TextStyles, icon},
};
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

pub fn trouble(said: impl Into<SharedString>, cx: &App) -> AnyElement {
    let (look, said) = (cx.look(), said.into());
    div()
        .id("trouble")
        .role(Role::Alert)
        .aria_label(said.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(20.))
        .py(px(9.))
        .bg(look.danger_soft)
        .border_b_1()
        .border_color(look.danger_border)
        .text_color(look.danger)
        .lined(look.text_sm, look.leading_snug, &look)
        .child(icon("circle-alert", 15.).color(look.danger))
        .child(div().min_w(px(0.)).child(said))
        .into_any_element()
}
