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

/// Stateful square controls share the same accessible value, foreground
/// and tint in the header, overflow menu and composer. The caller supplies
/// the named button and its click action, without a hover rule.
pub(crate) fn toggle_icon(
    button: Stateful<Div>,
    glyph: &str,
    on: bool,
    blocked: bool,
    enabled: bool,
) -> Stateful<Div> {
    use gpui::accesskit::Toggled;
    let p = palette();
    let warning = on && blocked;
    let (fg, hover_fg, hover_bg) = if warning {
        (p.orange, p.orange, token_rgba("warning-soft"))
    } else if on {
        (
            p.accent_text,
            token("accent-hover"),
            token_rgba("accent-soft-hover"),
        )
    } else {
        (p.muted, p.txt, p.hover)
    };
    let button = button
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .justify_center()
        .when(on, |d| {
            d.bg(rgba(token_rgba(if warning {
                "warning-soft"
            } else {
                "accent-soft"
            })))
        });
    let icon = icon(glyph, 16., fg);
    if !enabled {
        return button.opacity(0.48).aria_disabled(true).child(icon);
    }
    button
        .group("icon-toggle")
        .hover(move |style| style.bg(rgba(hover_bg)))
        .child(Face(icon.group_hover("icon-toggle", move |style| {
            style.text_color(rgb(hover_fg))
        })))
}

/// Use as the only in-flow child of a square icon button. Never on a row.
pub(crate) fn press_icon(name: &str, size: f32, tint: u32) -> impl IntoElement + use<> {
    Face(icon(name, size, tint))
}
