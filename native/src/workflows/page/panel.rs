//! The panel at the right of a workflow's graph, whatever it shows: a step's settings, the workflow's
//! or a run's history.
use crate::{
    look::Tokens,
    ui::{TextStyles, spoken_heading},
};
use gpui_kit::{
    Div, InteractiveElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, px,
};

/// The panel at a graph's right, whatever it shows: its box, its name and what closes it over what
/// scrolls in it.
pub fn panel(name: &'static str) -> Stateful<Div> {
    div()
        .id("workflow-side")
        .role(Role::Complementary)
        .aria_label(name)
        .flex()
        .flex_col()
        .size_full()
        .min_h(px(0.))
}

/// The box of such a panel.
pub fn boxed(look: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .size_full()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_xl)
        .bg(look.surface_1)
        .overflow_hidden()
}

/// The name of a panel at the graph's right (`h2`).
pub fn heading(name: impl Into<SharedString>, look: &Tokens) -> Stateful<Div> {
    let name = name.into();
    spoken_heading(name.clone())
        .flex_1()
        .min_w(px(0.))
        .lined(look.text_md, look.leading_tight, look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, look)
        .text_color(look.text)
        .child(name)
}
