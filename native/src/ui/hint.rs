//! What a control says once the pointer rests on it, as a page's `title` does: half a second later,
//! just below the pointer.
use super::{TextStyles, faded, measured};
use crate::{kit::Title, look::HasLook, motion::entering};
use gpui_kit::{
    AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

/// How far below the pointer's tip it stands, past the arrow.
const BELOW: f32 = 18.;

pub trait Hinted: StatefulInteractiveElement + Sized {
    /// Says `text` while the pointer rests here.
    fn hint(self, text: impl Into<SharedString>) -> Self {
        let title = Title::new(text.into());
        self.tooltip(move |_, cx| hint_view(title.clone(), cx))
    }
}

impl<E: StatefulInteractiveElement> Hinted for E {}

/// What shows as the pointer rests on something, by itself.
pub fn hint_view(title: Title, cx: &mut App) -> AnyView {
    cx.new(|_| Hint(title)).into()
}

struct Hint(Title);

impl Render for Hint {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let shown = entering(&"hint".into(), look.duration_fast, window, cx);
        let says = self.0.words();
        let name = format!("hint/{says}");
        let words = div()
            .interface_text(&look)
            .sized(look.text_xs, &look)
            .max_w(look.text_px(360.))
            .px(px(8.))
            .py(px(4.))
            .rounded(look.radius_sm)
            .border_1()
            .border_color(look.border_strong)
            .bg(look.surface_overlay)
            .shadow(look.shadow_md.clone())
            .child(says);
        let words = faded(measured(name, words), shown).reaching(px(24.));
        div().pt(px(BELOW)).pr(px(8.)).child(words)
    }
}
