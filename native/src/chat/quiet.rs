//! An action in the text of a chat, in its muted color: `.message-actions .text-button`.
use super::Act;
use crate::{
    look::HasLook,
    motion::fading,
    ui::{DISABLED, Held, TextStyles, Touchable, faded, icon, ringed},
};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, base,
    div, prelude::*, px,
};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Quiet {
    id: ElementId,
    label: SharedString,
    heard: SharedString,
    icon: Option<&'static str>,
    disabled: bool,
    accent: bool,
    bare: bool,
    on_click: Act,
}

pub fn quiet(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Quiet {
    let label = label.into();
    Quiet {
        id: id.into(),
        heard: label.clone(),
        label,
        icon: None,
        disabled: false,
        accent: false,
        bare: false,
        on_click: Rc::new(on_click),
    }
}

impl Quiet {
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Its name for assistive technology, where its word alone does not say what it does.
    pub fn heard(mut self, heard: impl Into<SharedString>) -> Self {
        self.heard = heard.into();
        self
    }

    /// In the accent, as `.text-button` is anywhere else, at the size of the text around it.
    pub fn accent(mut self) -> Self {
        self.accent = true;
        self
    }

    /// Within a sentence, whose words it stands among without any room of its own.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
}

impl RenderOnce for Quiet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, !self.disabled, window, cx);
        let color = match (self.accent, held.hovered()) {
            (true, true) => look.accent_hover,
            (true, false) => look.accent_text,
            (false, true) => look.text,
            (false, false) => look.text_muted,
        };
        let color = fading(&held.id, "color", color, window, cx);
        let on_click = self.on_click;
        // Kit's own lines are lower than those of the text around it.
        let line = window.text_style().line_height;
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .touches(&held.touch)
            .accessibility_label(self.heard)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .when(!self.bare, |this| this.px(px(2.)).py(px(3.)))
            .line_height(line)
            .rounded(look.radius_xs)
            .text_color(color)
            .weight(500.)
            .map(|this| match self.disabled {
                true => this.cursor_not_allowed(),
                false => this.cursor_pointer(),
            })
            .children(self.icon.map(|name| icon(name, 13.).color(color)))
            .child(div().child(self.label))
            .on_click(move |_, window, cx| on_click(window, cx));
        let opacity = if self.disabled { DISABLED } else { 1. };
        faded(ringed(button, &held, look.radius_xs), opacity)
    }
}
