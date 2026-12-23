//! The window's own title bar (WindowTitlebar.svelte): the title of what it shows, the area that
//! drags the window, and its buttons. Windows takes a press on them as its own caption's, which
//! brings the snap layouts under the pointer; macOS keeps its own buttons at the other end.
use super::{Held, Hinted, TextStyles, Touchable, icon, measured, ringed, spoken};
use crate::{look::HasLook, motion::fading};
use gpui_kit::{
    AccessibleAction, App, ClickEvent, IntoElement, MouseButton, ParentElement, RenderOnce, Role,
    SharedString, Styled, Window, WindowControlArea, div, prelude::*, px,
};

/// How high the title bar is, whatever the interface text's size.
pub const TITLE_BAR: f32 = 44.;
/// The room macOS's own buttons take at the window's top left.
pub const MACOS_BUTTONS: f32 = if cfg!(target_os = "macos") { 72. } else { 0. };

#[derive(IntoElement)]
pub struct TitleBar {
    title: SharedString,
}

pub fn title_bar(title: impl Into<SharedString>) -> TitleBar {
    TitleBar {
        title: title.into(),
    }
}

/// An area that moves the window, and makes it fill the screen or go back on a double click. A
/// control inside it must `occlude()` it, or a press on the control drags the window.
pub trait Drags: InteractiveElement + StatefulInteractiveElement + Sized {
    fn drags_window(self) -> Self {
        let area = self.window_control_area(WindowControlArea::Drag);
        // Windows does both by itself.
        if cfg!(windows) {
            return area;
        }
        area.on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 1 {
                window.start_window_move();
            }
        })
        .on_click(|event: &ClickEvent, window, _| {
            if event.click_count() == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    window.zoom_window();
                }
            }
        })
    }
}

impl<E: InteractiveElement + StatefulInteractiveElement> Drags for E {}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let maximized = window.is_maximized();
        div()
            .id("title-bar")
            .drags_window()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(TITLE_BAR))
            .pl(px(20.))
            .gap(px(16.))
            // The line under it shows only where nothing lies on the window's own surface.
            .border_b_1()
            .border_color(gpui_kit::transparent_black())
            .child(measured(
                "title",
                spoken("window-title", self.title.clone())
                    .sized(look.text_base, &look)
                    .weight(500.)
                    .one_line()
                    .child(self.title),
            ))
            .when(!cfg!(target_os = "macos"), |bar| {
                bar.child(
                    div()
                        .id("window-controls")
                        .role(Role::Group)
                        .aria_label("Window controls")
                        .flex()
                        .flex_none()
                        .self_stretch()
                        .child(WindowButton::Minimize)
                        .child(WindowButton::Maximize { maximized })
                        .child(WindowButton::Close),
                )
            })
    }
}

#[derive(Clone, Copy, IntoElement)]
enum WindowButton {
    Minimize,
    Maximize { maximized: bool },
    Close,
}

impl RenderOnce for WindowButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (name, area, drawing, size) = match self {
            Self::Minimize => ("Minimize window", WindowControlArea::Min, "minus", 16.),
            Self::Maximize { maximized: false } => {
                ("Maximize window", WindowControlArea::Max, "square", 14.)
            }
            Self::Maximize { maximized: true } => {
                ("Restore window", WindowControlArea::Max, "copy", 14.)
            }
            Self::Close => ("Close window", WindowControlArea::Close, "x", 17.),
        };
        let part = match self {
            Self::Minimize => "minimize",
            Self::Maximize { .. } => "maximize",
            Self::Close => "close",
        };
        let held = Held::new(part, None, true, window, cx);
        let close = matches!(self, Self::Close);
        let clear = gpui_kit::transparent_black();
        let (background, color) = match (held.hovered(), held.pressed()) {
            (true, _) if close => (look.danger_solid, look.on_solid),
            (true, true) => (look.active, look.text),
            (true, false) => (look.hover, look.text),
            _ => (clear, look.text_muted),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let button = div()
            .id(held.id.clone())
            .role(Role::Button)
            .aria_label(name)
            // What drags the window lies behind it.
            .occlude()
            .window_control_area(area)
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            // The pointer leaves the keyboard where it is.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.))
            .h_full()
            .bg(background)
            .child(icon(drawing, size).color(color));
        let hint = match self {
            Self::Minimize => Some("Minimize"),
            // Windows shows its snap layouts there.
            Self::Maximize { .. } if cfg!(windows) => None,
            Self::Maximize { maximized: false } => Some("Maximize"),
            Self::Maximize { maximized: true } => Some("Restore"),
            Self::Close => Some("Close"),
        };
        let button = button.when_some(hint, |button, hint| button.hint(hint));
        let act = move |window: &mut Window, cx: &mut App| match self {
            Self::Minimize => window.minimize_window(),
            Self::Maximize { .. } => window.zoom_window(),
            Self::Close => crate::window::close(window, cx),
        };
        let button = button
            .on_click(move |event, window, cx| {
                // On Windows a press of the pointer here is the caption's, and never a click of ours.
                if !cfg!(windows) || event.is_keyboard() {
                    act(window, cx);
                }
            })
            // Assistive technology presses as the pointer does.
            .when(cfg!(windows), |button| {
                button.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    act(window, cx);
                })
            });
        measured(part, ringed(button, &held, px(0.)).offset(px(-2.)))
    }
}
