//! A button of the sidebar's foot (`.sidebar-tools .icon-button`): an icon or a mark in a square, as
//! large as the row has room for beside the others.
use super::{Held, Hinted, Touchable, ringed, scaled};
use crate::{
    look::{HasLook, Tokens},
    motion::fading,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Hsla, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, base, prelude::*, px, transparent_black,
};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What a button lies on and what its icon is drawn in: at rest, under the pointer, and pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    pub rest: [Hsla; 2],
    pub hovered: [Hsla; 2],
    pub pressed: [Hsla; 2],
}

impl Tones {
    /// Those of a button with nothing to tell.
    pub fn quiet(look: &Tokens) -> Self {
        Self {
            rest: [transparent_black(), look.text_muted],
            hovered: [look.hover, look.text],
            pressed: [look.active, look.text],
        }
    }
}

#[derive(IntoElement)]
pub struct FootButton {
    id: ElementId,
    name: SharedString,
    hint: Option<SharedString>,
    tones: Option<Tones>,
    toggled: Option<bool>,
    draws: Box<dyn FnOnce(Hsla) -> AnyElement>,
    on_click: Option<OnClick>,
}

/// A button called `name`, whose icon `draws` draws in the color it is told.
pub fn foot_button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    draws: impl FnOnce(Hsla) -> AnyElement + 'static,
) -> FootButton {
    FootButton {
        id: id.into(),
        name: name.into(),
        hint: None,
        tones: None,
        toggled: None,
        draws: Box::new(draws),
        on_click: None,
    }
}

impl FootButton {
    /// Says this on hover rather than its name.
    pub fn says(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn tones(mut self, tones: Tones) -> Self {
        self.tones = Some(tones);
        self
    }

    /// Tells assistive technology whether what it turns on or opens is so.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

impl RenderOnce for FootButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let id = held.id.clone();
        let tones = self.tones.unwrap_or_else(|| Tones::quiet(&look));
        let [ground, ink] = match (held.pressed(), held.hovered()) {
            (true, _) => tones.pressed,
            (_, true) => tones.hovered,
            _ => tones.rest,
        };
        let ground = fading(&id, "background", ground, window, cx);
        let ink = fading(&id, "color", ink, window, cx);
        let side = look.control_px(34.);
        let button = base::Button::new(id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .flex()
            .items_center()
            .justify_center()
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(look.control_px(28.))
            .min_w(px(0.))
            .max_w(side)
            .h(side)
            .rounded(look.radius_md)
            .bg(ground)
            .cursor_pointer()
            .hint(self.hint.unwrap_or_else(|| self.name.clone()))
            .accessibility_label(self.name)
            .when_some(self.toggled, |button, toggled| {
                button.aria_toggled(toggled.into())
            })
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .child((self.draws)(ink));
        let gives = if held.pressed() { 0.93 } else { 1. };
        scaled(
            &id,
            gives,
            ringed(button, &held, look.radius_md),
            window,
            cx,
        )
    }
}
