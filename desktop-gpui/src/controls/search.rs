//! One search label across Conversations, Screens and Workflows.
//! Its visible icon and gutter focus the same editor as Ctrl+K. Keep the
//! editor and the optional Clear button as the only tab stops in the field.
use super::*;

fn search_height(w: &Window) -> Pixels {
    let small = Studio::short_desktop(w);
    let short = !Studio::drawer_layout(w) && Studio::composer_phone(w);
    control_px(if small {
        30.
    } else if short {
        34.
    } else if touch_controls() {
        44.
    } else {
        32.
    })
}

pub(crate) fn sidebar_search(
    editor: &Entity<InputState>,
    label: &'static str,
    prefix_probe: Option<AnyElement>,
    w: &Window,
    cx: &App,
) -> Div {
    let p = palette();
    let focused = editor.focus_handle(cx).is_focused(w);
    let focus = editor.clone();
    let small = Studio::short_desktop(w);
    let short = !Studio::drawer_layout(w) && Studio::composer_phone(w);
    row()
        .relative()
        .w_full()
        .flex_none()
        .h(search_height(w))
        .mt(zoom_px(if small {
            4.
        } else if short {
            6.
        } else {
            12.
        }))
        .mb(zoom_px(if small {
            4.
        } else if short {
            6.
        } else {
            10.
        }))
        .gap(zoom_px(8.))
        .pl(zoom_px(10.))
        .pr(zoom_px(4.))
        .rounded(radius(8.))
        // The glow is painted behind the field. Composite the translucent
        // hover token on the sidebar so focus never tints the input text.
        .bg(rgb(p.nav).blend(rgba(p.hover)))
        .border_1()
        .border_color(rgba(token_rgba(if focused {
            "accent-border"
        } else {
            "border"
        })))
        .when(focused, |d| {
            d.shadow(vec![BoxShadow {
                color: rgba(token_rgba("focus-glow")).into(),
                offset: Point::default(),
                blur_radius: px(0.),
                spread_radius: zoom_px(3.),
                inset: false,
            }])
        })
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            // A child input or Clear button may already own the press.
            // Otherwise this is a click on the search label. Keep the
            // enclosing drawer trap from taking focus back on bubble.
            if w.default_prevented() {
                return;
            }
            w.prevent_default();
            if base::GlobalState::is_touch_press(cx) {
                w.request_virtual_keyboard();
            }
            if !focus.focus_handle(cx).is_focused(w) {
                focus.update(cx, |state, cx| state.focus(w, cx));
            }
        })
        .child(
            center()
                .relative()
                .size(control_px(14.))
                .flex_none()
                .children(prefix_probe)
                .child(icon("search", 14., if focused { p.muted } else { p.dim })),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(editor)
                    .appearance(false)
                    .bordered(false)
                    .with_size(ControlSize::Size(ui_px(12.)))
                    .p_0()
                    .text_size(ui_px(12.))
                    .aria_label(label),
            ),
        )
}

pub(crate) fn clear_search_button(
    id: &'static str,
    w: &Window,
    clear: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    command(id, "Clear search", ButtonKind::Quiet)
        .relative()
        .size(if touch_controls() {
            search_height(w)
        } else {
            control_px(24.)
        })
        .on_click(move |event, w, cx| {
            cx.stop_propagation();
            clear(event, w, cx);
            // Touch focus alone can leave the mirror disarmed if a browser
            // reports the software keyboard as having been dismissed.
            if !event.is_keyboard() && base::GlobalState::is_touch_press(cx) {
                w.request_virtual_keyboard();
            }
        })
        .flex_none()
        .child(press_icon("x", 12., palette().sub))
}
