//! A button with a name, and an icon in a square.
use super::{Held, Hinted, Icon, TextStyles, Touchable, faded, ringed, scaled};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// How much of a button shows while it cannot be used.
pub const DISABLED: f32 = 0.45;

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    name: SharedString,
    icon: Option<Icon>,
    disabled: bool,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon: None,
            disabled: false,
            on_click: None,
        }
    }

    /// An icon in a square, whose `name` its hover text and assistive technology say.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self {
            icon: Some(icon),
            ..Self::new(id, name)
        }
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

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, !self.disabled, window, cx);
        let (id, hovered, pressed) = (held.id.clone(), held.hovered(), held.pressed());
        let square = self.icon.is_some();
        let clear = gpui_kit::transparent_black();
        let (background, border, color) = match square {
            false if hovered => (look.surface_3, look.border_hover, look.text),
            false => (look.surface_2, look.border_strong, look.text),
            true if pressed => (look.active, clear, look.text),
            true if hovered => (look.hover, clear, look.text),
            true => (clear, clear, look.text_muted),
        };
        let background = fading(&id, "background", background, window, cx);
        let border = fading(&id, "border", border, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let button = base::Button::new(id.clone())
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .touches(&held.touch)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .rounded(look.radius_md)
            .bg(background)
            .text_color(color)
            .when(!self.disabled, |button| button.cursor_pointer())
            .when(self.disabled, |button| button.cursor_not_allowed())
            .map(|button| match self.icon {
                Some(icon) => button
                    .size(look.control_md)
                    .hint(self.name.clone())
                    .child(icon.color(color)),
                None => button
                    .min_h(look.control_md)
                    .px(px(13.))
                    .py(px(6.))
                    .border_1()
                    .border_color(border)
                    .text_size(look.text_base)
                    .weight(500.)
                    .leading(1.3)
                    .whitespace_nowrap()
                    .child(div().child(self.name.clone())),
            })
            .accessibility_label(self.name)
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            });
        let gives = if square { 0.93 } else { 0.97 };
        let shows = if self.disabled { DISABLED } else { 1.0 };
        let shows = moving(&id, "opacity", shows, look.duration_fast, EASE, window, cx);
        let button = faded(ringed(button, &held, look.radius_md), shows);
        scaled(&id, if pressed { gives } else { 1.0 }, button, window, cx)
    }
}
