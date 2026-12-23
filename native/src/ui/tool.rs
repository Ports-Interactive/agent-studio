//! The composer's tools (`.fast-toggle`, `.attach-button`): an icon in a square a control high,
//! which its hover names, quiet until it is pointed at and in the accent while it is on.
use super::{DISABLED, Held, Hinted, Icon, Touchable, faded, ringed, scaled};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled,
    Window, accesskit::Toggled, div, prelude::*,
};
use std::rc::Rc;

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Tool {
    id: ElementId,
    icon: Icon,
    name: SharedString,
    hint: Option<SharedString>,
    on: Option<bool>,
    warns: bool,
    gives: bool,
    disabled: bool,
    on_click: Option<OnClick>,
}

/// The tool `name`.
pub fn tool(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Tool {
    Tool {
        id: id.into(),
        icon,
        name: name.into(),
        hint: None,
        on: None,
        warns: false,
        gives: false,
        disabled: false,
        on_click: None,
    }
}

impl Tool {
    /// What it says once the pointer rests on it, its name unless told.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// It turns something on and off, which is so now.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// What it turns on does not work, as its hover says: it warns while it is on.
    pub fn warns(mut self, warns: bool) -> Self {
        self.warns = warns;
        self
    }

    /// It gives under a press, as a button that does something at once.
    pub fn gives(mut self) -> Self {
        self.gives = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, !self.disabled, window, cx);
        let on = self.on == Some(true);
        let (background, color) = match (on, held.hovered()) {
            (true, _) if self.warns => (look.warning_soft, look.warning),
            (true, true) => (look.accent_soft_hover, look.accent_hover),
            (true, false) => (look.accent_soft, look.accent_text),
            (false, true) => (look.hover, look.text),
            (false, false) => (look.hover.opacity(0.), look.text_muted),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let opacity = if self.disabled { DISABLED } else { 1. };
        let (id, pressed) = (held.id.clone(), held.pressed());
        let duration = look.duration_fast;
        let opacity = moving(&id, "opacity", opacity, duration, EASE, window, cx);
        let square = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(self.name.clone())
            .when_some(self.on, |this, on| {
                this.aria_toggled(if on { Toggled::True } else { Toggled::False })
            })
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(!self.disabled))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(look.control_md)
            .rounded(look.radius_md)
            .bg(background)
            .map(|this| match self.disabled {
                true => this.cursor_not_allowed(),
                false => this.cursor_pointer(),
            })
            .hint(self.hint.unwrap_or(self.name))
            .when_some(self.on_click.filter(|_| !self.disabled), |this, click| {
                this.on_click(move |event, window, cx| click(event, window, cx))
            })
            .child(self.icon.color(color));
        let square = faded(ringed(square, &held, look.radius_md), opacity);
        let gives = if self.gives && pressed { 0.93 } else { 1. };
        scaled(&id, gives, square, window, cx)
    }
}
