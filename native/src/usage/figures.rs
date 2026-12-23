//! Figures as 1.x sets them where they stand under one another or change in place, each as wide as
//! the others (`font-variant-numeric: tabular-nums`), and what stands in a line of text of another size.
use crate::{
    look::{HasLook, Tokens},
    ui::TextStyles,
};
use gpui_kit::{App, Div, Font, FontFeatures, Pixels, SharedString, Styled, TextRun, Window, px};

fn tabular(look: &Tokens) -> FontFeatures {
    look.interface.with(&[("tnum", 1)])
}

pub trait Figures: Styled + Sized {
    fn figures(self, look: &Tokens) -> Self {
        self.font_features(tabular(look))
    }

    /// Letters `em` further apart too, or closer together below zero.
    fn figures_spaced(self, em: f32, look: &Tokens) -> Self {
        let apart = [("tnum", 1), ("liga", 0), ("clig", 0)];
        self.font_features(look.interface.with(&apart).with_letter_spacing(em))
    }
}

impl<E: Styled + Sized> Figures for E {}

/// Text of `size` on the line of the text before it, which is of the size `beside`: a row lays out
/// both from its top.
pub fn beside(text: Div, size: Pixels, beside: Pixels, look: &Tokens) -> Div {
    text.sized(size, look)
        .mt(look.baseline(beside) - look.baseline(size))
}

/// How high each of several lines of text of `size` is, `times` as high as the text: a browser cuts it
/// to a 64th of a pixel, which many lines add up.
pub fn line(size: Pixels, times: f32) -> Pixels {
    px((size.as_f32() * times * 64.).floor() / 64.)
}

/// Where a box `high` stands in a line of text of `size`, as `vertical-align: middle` places it: its
/// middle half an x above the line letters stand on. Answers how far beneath the line's top it
/// begins, and how high it makes the line.
pub fn middled(high: Pixels, size: Pixels, cx: &App) -> [Pixels; 2] {
    let look = cx.look();
    let text = cx.text_system();
    let font = text.resolve_font(&look.font(400.));
    let (above, x) = (look.baseline(size), text.x_height(font, size));
    let below = look.line(size) - above;
    let (over, under) = ((high + x) / 2., (high - x) / 2.);
    let top = above.max(over);
    [top - over, top + below.max(under)]
}

/// How far beneath the top of a line `times` as high as its text of `size` the letters stand.
pub fn middling(size: Pixels, times: f32, look: &Tokens) -> Pixels {
    look.half_leading(line(size, times), size) + look.baseline(size)
}

/// How wide the widest of some figures is, which a column of them takes.
pub fn widest<'a>(
    texts: impl Iterator<Item = &'a str>,
    size: Pixels,
    weight: f32,
    window: &Window,
    cx: &App,
) -> Pixels {
    let look = cx.look();
    let font = Font {
        features: tabular(&look),
        ..look.font(weight)
    };
    let width = |text: &str| {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: look.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = SharedString::from(text.to_owned());
        window
            .text_system()
            .shape_line(text, size, &[run], None)
            .width
    };
    look.holding(texts.map(width).fold(px(0.), Pixels::max))
}
