//! Press feedback for one compact icon. The shell, focus ring, badge and hit
//! area stay still. GPUI applies the transform to the SVG sprite at draw time.
use super::*;

const PRESSED: f32 = 0.93;

#[derive(IntoElement)]
struct Face(Svg);
impl RenderOnce for Face {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if cx.reduce_motion() {
            return self.0.into_any_element();
        }
        let held = window.use_keyed_state("glyph-held", cx, |_, _| false);
        let scale = base::transition(
            "glyph-scale",
            if *held.read(cx) { PRESSED } else { 1. },
            base::Transition::new(Duration::from_millis(95)),
            window,
            cx,
        );
        let down = held.clone();
        let up = held.clone();
        let outside = held.clone();
        center()
            .size_full()
            .flex_none()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| press(&down, true, cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| press(&up, false, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                press(&outside, false, cx)
            })
            .on_mouse_exit(move |_, _, cx| press(&held, false, cx))
            .child(
                self.0
                    .with_transformation(Transformation::scale(size(scale, scale))),
            )
            .into_any_element()
    }
}

fn press(state: &Entity<bool>, held: bool, cx: &mut App) {
    if *state.read(cx) != held {
        state.update(cx, |value, cx| {
            *value = held;
            cx.notify();
        });
    }
}

/// Use as the only in-flow child of a square icon button. Never on a row.
pub(crate) fn press_icon(name: &str, size: f32, tint: u32) -> impl IntoElement + use<> {
    Face(icon(name, size, tint))
}
