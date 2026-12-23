//! The icon buttons at the sidebar's top (`.icon-button` there).
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
    ui::{DISABLED, Held, Hinted, Icon, Tones, Touchable, faded, ringed, scaled},
};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString, Size,
    Styled, Window, div, prelude::*,
};
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Tool {
    id: ElementId,
    icon: Icon,
    size: Size<Pixels>,
    name: SharedString,
    hint: SharedString,
    disabled: bool,
    act: Option<Act>,
}

/// `icon` in a box of `size`, which assistive technology calls `name`.
pub fn tool(
    id: impl Into<ElementId>,
    icon: Icon,
    size: Size<Pixels>,
    name: impl Into<SharedString>,
) -> Tool {
    let name = name.into();
    Tool {
        id: id.into(),
        icon,
        size,
        hint: name.clone(),
        name,
        disabled: false,
        act: None,
    }
}

impl Tool {
    /// What it says on hover, where that is more than its name.
    pub fn hint_of(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn act(mut self, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.act = Some(Rc::new(act));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let usable = !self.disabled;
        let held = Held::new(self.id, None, usable, window, cx);
        let id = held.id.clone();
        let tones = Tones::quiet(&look);
        let [ground, ink] = match (held.pressed(), held.hovered()) {
            (true, _) => tones.pressed,
            (_, true) => tones.hovered,
            _ => tones.rest,
        };
        let ground = fading(&id, "background", ground, window, cx);
        let ink = fading(&id, "color", ink, window, cx);
        let button = div()
            .id(id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(usable))
            .role(Role::Button)
            .aria_label(self.name)
            .hint(self.hint)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.size.width)
            .h(self.size.height)
            .rounded(look.radius_md)
            .bg(ground)
            .map(|button| match usable {
                true => button.cursor_pointer(),
                false => button.cursor_not_allowed(),
            })
            .when_some(self.act.filter(|_| usable), |button, act| {
                button.on_click(move |_, window, cx| act(window, cx))
            })
            .child(self.icon.color(ink));
        let opacity = if usable { 1. } else { DISABLED };
        let opacity = moving(
            &id,
            "opacity",
            opacity,
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let scale = if held.pressed() { 0.93 } else { 1. };
        let button = faded(ringed(button, &held, look.radius_md), opacity);
        scaled(&id, scale, button, window, cx)
    }
}
