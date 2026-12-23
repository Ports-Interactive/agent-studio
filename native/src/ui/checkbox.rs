//! `.checkbox` of styles.css: a rounded box whose check mark grows as it is set, and its label.
use super::{Held, TextStyles, Touchable, faded, measured, name_of, part, ringed};
use crate::{
    look::HasLook,
    motion::{fading, moving},
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Transformation, Window,
    base, div, prelude::*, px, size, svg,
};
use std::rc::Rc;

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    label: SharedString,
    checked: bool,
    mixed: bool,
    disabled: bool,
    text: Option<Pixels>,
    colored: Option<Hsla>,
    apart: Pixels,
    bare: bool,
    fills: bool,
    small: bool,
    drawn: Option<AnyElement>,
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
        mixed: false,
        disabled: false,
        text: None,
        colored: None,
        apart: px(10.),
        bare: false,
        fills: false,
        small: false,
        drawn: None,
        on_change: None,
    }
}

impl Checkbox {
    /// With a smaller label, nearer to its box, beside other controls.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Some of what it stands for is chosen, and some is not, as assistive technology says.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// Its label's size, `--text-base` unless told otherwise.
    pub fn text(mut self, size: Pixels) -> Self {
        self.text = Some(size);
        self
    }

    /// The color of its label, `--text` unless told otherwise.
    pub fn colored(mut self, color: Hsla) -> Self {
        self.colored = Some(color);
        self
    }

    /// The room between its box and its label.
    pub fn apart(mut self, room: Pixels) -> Self {
        self.apart = room;
        self
    }

    /// Shows its box alone, for a row whose words say what it chooses: its label stays what assistive
    /// technology says.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Draws the label as `drawn`, whose name stays what assistive technology says.
    pub fn drawn(mut self, drawn: impl IntoElement) -> Self {
        self.drawn = Some(drawn.into_any_element());
        self
    }

    /// Takes all the room of the row it stands in, so that a press anywhere there counts.
    pub fn fills(mut self) -> Self {
        self.fills = true;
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
            .indeterminate(self.mixed)
            .disabled(self.disabled)
            .track_focus(&held.focus)
            .accessibility_label(self.label.clone())
            .when_some(toggle, |this, toggle| {
                // A press on the box is one on its label too, which answers it.
                this.on_change(move |state, event, window, cx| {
                    if event.is_keyboard() {
                        toggle(state == base::CheckboxState::Checked, window, cx);
                    }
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
        let name = name_of(&label.id);
        let whole = div()
            .id(label.id)
            .touches(&label.touch)
            // Space alone sets a page's checkbox.
            .capture_key_down(|event, window, _| {
                if event.keystroke.key == "enter" {
                    window.prevent_default();
                }
            })
            .when(self.fills, |this| this.flex_1().self_stretch())
            .flex()
            .items_center()
            .gap(match self.small {
                true => px(8.),
                false => self.apart,
            })
            .sized(
                self.text.unwrap_or(match self.small {
                    true => look.text_sm,
                    false => look.text_base,
                }),
                &look,
            )
            .text_color(self.colored.unwrap_or(look.text))
            .map(|this| match self.disabled {
                true => this.cursor_not_allowed(),
                false => this.cursor_pointer(),
            })
            .when_some(from_label.filter(|_| !self.disabled), |this, toggle| {
                this.on_click(move |_: &ClickEvent, window, cx| toggle(!checked, window, cx))
            })
            .child(faded(ringed(drawn, &held, radius), opacity))
            .children(match self.drawn {
                Some(drawn) => Some(drawn),
                None => (!self.bare).then(|| self.label.into_any_element()),
            });
        measured(name, whole)
    }
}
