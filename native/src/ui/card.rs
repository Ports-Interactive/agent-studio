//! A card of a page of settings: SettingsPage.svelte's `section`, its icon and title over what it
//! holds.
use super::{TextStyles, icon, scroll_box};
use crate::look::HasLook;
use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled,
    Window, div, px,
};

#[derive(IntoElement)]
pub struct Card {
    icon: &'static str,
    title: SharedString,
    children: Vec<AnyElement>,
}

pub fn card(icon: &'static str, title: impl Into<SharedString>) -> Card {
    Card {
        icon,
        title: title.into(),
        children: Vec::new(),
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Card {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        // A block, in which the space between two paragraphs is the larger of what each asks for.
        div()
            .min_w(px(0.))
            .px(px(20.))
            .pt(px(18.))
            .pb(px(20.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.surface_1)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .mb(px(6.))
                    .sized(look.text_md, &look)
                    .weight(600.)
                    .child(icon(self.icon, 18.).color(look.text_muted))
                    .child(self.title),
            )
            .children(self.children)
    }
}

/// A page's content, `width` wide at most, in the middle of what it scrolls in (`.page-scroll` and
/// `.settings-page`).
pub fn page(width: Pixels, content: impl IntoElement) -> impl IntoElement {
    scroll_box("page").flex_1().min_h(px(0.)).child(
        div()
            .w_full()
            .max_w(width)
            .mx_auto()
            .px(px(40.))
            .pt(px(36.))
            .pb(px(32.))
            .child(content),
    )
}

/// A paragraph of a card, quieter than what the card is for.
pub fn card_text(text: impl IntoElement, cx: &App) -> Div {
    let look = cx.look();
    div()
        .my(px(6.))
        .max_w(look.text_px(640.))
        .text_size(look.text_base)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(text)
}
