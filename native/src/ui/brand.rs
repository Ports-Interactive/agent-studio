//! The Agent A mark (BrandMark.svelte) and the wordmark beside it.
use super::{TextStyles, measured};
use crate::look::HasLook;
use gpui_kit::{
    App, FontWeight, IntoElement, ParentElement, Styled, Window, div, prelude::*, px, svg,
};

/// The mark, `size` pixels a side whatever the interface text's: its frame follows the text's
/// color and the agent uses the accent.
#[derive(IntoElement)]
pub struct BrandMark {
    size: f32,
}

pub fn brand_mark(size: f32) -> BrandMark {
    BrandMark { size }
}

impl RenderOnce for BrandMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let part = |name: &str, color| {
            svg()
                .path(format!("marks/{name}.svg"))
                .absolute()
                .inset_0()
                .size_full()
                .text_color(color)
        };
        div()
            .relative()
            .flex_none()
            .size(px(self.size))
            .child(part("brand-frame", look.text))
            .child(part("brand-agent", look.accent_strong))
    }
}

/// The app's name as its logo writes it, after the mark.
#[derive(IntoElement)]
pub struct Wordmark;

impl RenderOnce for Wordmark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let size = look.text_px(15.);
        let light = div()
            .font_weight(FontWeight(400.))
            .text_color(look.text_muted)
            .child("studio");
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .font(look.brand.font(FontWeight(650.)))
            .font_features(look.brand.spaced(look.tracking_tighter))
            .text_size(size)
            .line_height(look.brand.line(size, look.scale))
            .text_color(look.text)
            .child(measured("brand", brand_mark(18.)))
            .child(div().flex().child("agent").child(light))
            .one_line()
    }
}
