//! AppearanceSample.svelte: what the choices beside it look like in a chat, drawn with a chat's own
//! styles. Every kind of text a chat shows, in few words: prose, inline code, a link and highlighted
//! code with an arrow, which a font with ligatures joins.
use crate::{look::HasLook, text::markdown, ui::TextStyles};
use gpui_kit::{
    App, FontWeight, HighlightStyle, InteractiveElement, IntoElement, ParentElement, Styled,
    StyledText, div, px,
};

const REPLY: &str = "\
**Every row** was drawn again when one changed. `shown` now keeps them, as [the notes](#sample) ask:
```ts
// Drafts stay out
const shown = (row: Row) =>
  pick(row, 'sent', 40);
```
- Scrolling stays smooth
- 1,200 rows take 8 ms";

const EDITED: &str = "Files edited 2 +18 −7";

/// The sample, as wide as what holds it. It answers nothing: it is only looked at.
pub fn appearance_sample(cx: &App) -> impl IntoElement + use<> {
    let look = cx.look();
    let question = div()
        .max_w_full()
        .px(px(15.))
        .py(px(10.))
        .border_1()
        .border_color(look.bubble_border)
        .rounded_tl(look.bubble_radius.top_left)
        .rounded_tr(look.bubble_radius.top_right)
        .rounded_br(look.bubble_radius.bottom_right)
        .rounded_bl(look.bubble_radius.bottom_left)
        .bg(look.bubble_bg)
        .font(look.chat.font(FontWeight(400.)))
        .text_size(look.chat_size)
        .leading(look.leading_prose - 0.1)
        .text_color(look.bubble_text)
        .child("Why is the list so slow?");
    let amounts = [("+18", look.success), ("−7", look.danger)];
    let amounts = amounts.map(|(amount, color)| {
        let from = EDITED.find(amount).unwrap_or_default();
        (from..from + amount.len(), HighlightStyle::color(color))
    });
    let footer = div()
        .flex()
        .flex_wrap()
        .gap_x(px(12.))
        .gap_y(px(2.))
        .mt(px(10.))
        .sized(look.text_xs, &look)
        .font_features(look.interface.with(&[("tnum", 1)]))
        .text_color(look.text_muted)
        .child("4.6s")
        .child(StyledText::new(EDITED).with_highlights(amounts));
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(14.))
        .min_w(px(0.))
        .p(px(16.))
        .overflow_hidden()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.bg)
        .child(div().flex().justify_end().child(question))
        .child(
            div()
                .min_w(px(0.))
                .child(markdown("appearance-sample", REPLY))
                .child(footer),
        )
        // Nothing in it answers the pointer.
        .child(div().absolute().inset_0().block_mouse_except_scroll())
}
