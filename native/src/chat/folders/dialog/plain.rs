//! A button of the dialog that is no more than its words.
use crate::{
    chat::Act,
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
    ui::{DISABLED, Held, Hinted, Touchable, faded, ringed},
};
use gpui_kit::{
    App, ElementId, Hsla, IntoElement, Pixels, RenderOnce, SharedString, Styled, Window, base,
    prelude::*, px,
};
/// What a button is styled with, and what it holds.
type Lies = Box<dyn FnOnce(base::Button, &Tokens) -> base::Button>;

/// A button that looks as its place in the dialog has it: a place, a folder on the way, a path to
/// open.
#[derive(IntoElement)]
pub struct Plain {
    pub id: ElementId,
    pub name: SharedString,
    pub hint: Option<SharedString>,
    pub usable: bool,
    /// Its background and its text, each at rest and under the pointer.
    pub colors: [[Hsla; 2]; 2],
    pub radius: Pixels,
    pub lies: Lies,
    pub on_click: Act,
}

impl RenderOnce for Plain {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, self.usable, window, cx);
        let at = usize::from(held.hovered());
        let [background, color] = self.colors.map(|colors| colors[at]);
        let background = fading(&held.id, "background", background, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let on_click = self.on_click;
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .disabled(!self.usable)
            .touches(&held.touch)
            .accessibility_label(self.name)
            .flex()
            .items_center()
            .justify_start()
            .min_w(px(0.))
            .rounded(self.radius)
            .bg(background)
            .text_color(color)
            .map(|this| match self.usable {
                true => this.cursor_pointer(),
                false => this.cursor_not_allowed(),
            })
            .when_some(self.hint, |this, hint| this.hint(hint))
            .on_click(move |_, window, cx| on_click(window, cx));
        let button = (self.lies)(button, &look);
        let shown = if self.usable { 1. } else { DISABLED };
        let over = look.duration_fast;
        let shown = moving(&held.id, "opacity", shown, over, EASE, window, cx);
        faded(ringed(button, &held, self.radius), shown)
    }
}
