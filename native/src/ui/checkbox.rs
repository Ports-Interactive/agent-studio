//! `.checkbox` of styles.css: a rounded box whose check mark grows as it is set, and its label.
use super::{Held, TextStyles, Touchable, faded, part, ringed};
use crate::{
    look::HasLook,
    motion::{fading, moving},
};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Transformation, Window, base, div,
    prelude::*, px, size, svg,
};
use std::rc::Rc;

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    label: SharedString,
    checked: bool,
    disabled: bool,
    on_change: Option<OnChange>,
}

pub fn checkbox(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
) -> Checkbox {
    Checkbox {
        id: id.into(),
        label: label.into(),
        checked,
        disabled: false,
        on_change: None,
    }
}

impl Checkbox {
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let label = Held::new(self.id, None, !self.disabled, window, cx);
        let held = Held::new(part(&label.id, "box"), None, !self.disabled, window, cx);
        let (checked, hovered) = (self.checked, label.hovered());
        let accent = if hovered {
            look.accent_hover
        } else {
            look.accent
        };
        let (background, border) = match checked {
            true => (accent, accent),
            false if hovered => (look.input_bg, look.text_muted),
            false => (look.input_bg, look.border_hover),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let border = fading(&held.id, "border", border, window, cx);
        let grown = if checked { 1.0 } else { 0.0 };
        let grown = moving(
            &held.id,
            "check",
            grown,
            look.duration_fast,
            look.ease_out,
            window,
            cx,
        );

        let radius = look.radius_px(5.);
        let mark = svg()
            .path("marks/check-bold.svg")
            .size(look.control_px(12.))
            .text_color(look.accent_fg)
            .with_transformation(Transformation::scale(size(grown, grown)));
        let toggle = self.on_change.map(|on_change| -> OnChange {
            Rc::new(move |checked, window: &mut Window, cx: &mut App| {
                on_change(checked, window, cx)
            })
        });
        let from_label = toggle.clone();
        let drawn = base::Checkbox::new(held.id.clone())
            .checked(checked)
            .disabled(self.disabled)
            .track_focus(&held.focus)
            .accessibility_label(self.label.clone())
            .when_some(toggle, |this, toggle| {
                this.on_change(move |state, _, window, cx| {
                    toggle(state == base::CheckboxState::Checked, window, cx)
                })
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(look.control_px(18.))
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(background)
            .when(grown > 0.0, |this| this.child(mark));
        let opacity = if self.disabled { 0.5 } else { 1.0 };
        div()
            .id(label.id)
            .touches(&label.touch)
            .flex()
            .items_center()
            .gap(px(10.))
            .sized(look.text_base, &look)
            .text_color(look.text)
            .map(|this| match self.disabled {
                true => this.cursor_not_allowed(),
                false => this.cursor_pointer(),
            })
            .when_some(from_label.filter(|_| !self.disabled), |this, toggle| {
                this.on_click(move |_: &ClickEvent, window, cx| toggle(!checked, window, cx))
            })
            .child(faded(ringed(drawn, &held, radius), opacity))
            .child(self.label)
    }
}
