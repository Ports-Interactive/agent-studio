//! An image opened large (ViewedImage.svelte): the whole window is its stage, under the controls that
//! float at the window's foot.
use super::zoomable::{Zoomable, zoom_bar};
use crate::{
    look::HasLook,
    motion::fading,
    ui::{Held, TextStyles, Touchable, icon, ringed, spoken_state},
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, IntoElement, ParentElement, SharedString, Styled, Window,
    base, div, px,
};

/// The image, or why it is not there.
pub fn viewed(image: &Entity<Zoomable>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let kept = image.read(cx).kept().clone();
    let state = kept.read(cx);
    let (there, error) = (state.picture().is_some(), state.error().cloned());
    let words = match (there, error) {
        (true, _) => None,
        (false, None) => Some(
            spoken_state("reads", "Loading image…", false)
                .text_color(look.viewer_text_muted)
                .child("Loading image…")
                .into_any_element(),
        ),
        (false, Some(error)) => Some(failed(image, error, window, cx)),
    };
    let bar = there.then(|| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.))
            .flex()
            .justify_center()
            .child(zoom_bar(image, window, cx))
    });
    div()
        .size_full()
        .relative()
        .child(image.clone())
        .children(words.map(|words| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.))
                .sized(look.text_sm, &look)
                .child(words)
        }))
        .children(bar)
        .into_any_element()
}

fn failed(
    image: &Entity<Zoomable>,
    error: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id: ElementId = ("retry-viewed", image.entity_id()).into();
    let held = Held::new(id, None, true, window, cx);
    let background = match held.hovered() {
        true => look.viewer_control_hover,
        false => look.viewer_control,
    };
    let background = fading(&held.id, "background", background, window, cx);
    let height = look.control_px(26.);
    let kept = image.read(cx).kept().clone();
    let retry = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label("Retry")
        .flex()
        .items_center()
        .gap(px(4.))
        .h(height)
        .px(px(10.))
        .border_1()
        .border_color(look.viewer_border)
        .rounded_full()
        .bg(background)
        .text_color(look.viewer_text)
        .sized(look.text_xs, &look)
        .cursor_pointer()
        .on_click(move |_, _, cx| kept.update(cx, |kept, cx| kept.retry(cx)))
        .child(icon("rotate-ccw", 12.).color(look.viewer_text))
        .child("Retry");
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .text_color(look.danger)
        .child(icon("image-off", 16.).color(look.danger))
        .child(
            spoken_state("failed", error.clone(), true)
                .min_w(px(0.))
                .text_center()
                .child(error),
        )
        .child(ringed(retry, &held, height / 2.))
        .into_any_element()
}
