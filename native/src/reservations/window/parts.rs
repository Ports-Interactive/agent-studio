//! What the sections of the Reservations window are made of: cards with a heading, tiles, rows whose
//! names, bars and numbers line up, and facts.
use super::super::drawn::edge;
use crate::{
    look::{HasLook, Tokens},
    motion::entering_by,
    ui::{Flow, Hinted, TextStyles, icon, on_line, spoken_heading, spoken_item},
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, IntoElement, ParentElement, Pixels, Role, SharedString,
    Stateful, Styled, Window, div, prelude::*, px, relative,
};
use std::rc::Rc;

/// `.card`: a section of the window.
pub fn card(look: &Tokens) -> Div {
    div()
        .min_w(px(0.))
        .px(px(16.))
        .py(px(14.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
}

/// A card's heading, with what it says besides in quieter words.
pub fn heading(
    mark: &'static str,
    title: impl Into<SharedString>,
    besides: Option<String>,
    look: &Tokens,
) -> Stateful<Div> {
    let title = title.into();
    let says = match &besides {
        Some(besides) => format!("{title} · {besides}").into(),
        None => title.clone(),
    };
    let besides = besides.map(|besides| {
        div()
            .weight(400.)
            .sized(look.text_sm, look)
            .text_color(look.text_muted)
            .child(format!("· {besides}"))
    });
    spoken_heading(says)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(7.))
        .mb(px(10.))
        .sized(look.text_base, look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, look)
        .text_color(look.text)
        .child(icon(mark, 14.).color(look.text_muted))
        .child(title)
        .children(besides)
}

/// What a part of a card is called.
pub fn subheading(
    text: impl Into<SharedString>,
    above: f32,
    below: f32,
    look: &Tokens,
) -> Stateful<Div> {
    let text = text.into();
    spoken_heading(text.clone())
        .mt(px(above))
        .mb(px(below))
        .sized(look.text_xs, look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, look)
        .text_color(look.text_muted)
        .child(text)
}

/// One number of the window's tiles, by whose time it is.
pub struct Tile {
    pub color: Hsla,
    pub name: &'static str,
    /// What it tells, and how that is drawn where words on one line do not do.
    pub value: SharedString,
    pub drawn: Option<AnyElement>,
    pub besides: Option<String>,
}

impl Tile {
    pub fn new(color: Hsla, name: &'static str, value: impl Into<SharedString>) -> Self {
        Self {
            color,
            name,
            value: value.into(),
            drawn: None,
            besides: None,
        }
    }

    pub fn besides(mut self, besides: String) -> Self {
        self.besides = Some(besides);
        self
    }

    pub fn draw(self, look: &Tokens) -> Stateful<Div> {
        let besides = self.besides.iter().map(|besides| format!(" {besides}"));
        let says = format!(
            "{} {}{}",
            self.name,
            self.value,
            besides.collect::<String>()
        );
        let value = div()
            .weight(600.)
            .text_color(look.text)
            .font_features(look.interface.with(&[("tnum", 1)]));
        let value = match self.drawn {
            Some(drawn) => value.max_w_full().sized(look.text_lg, look).child(drawn),
            None => on_line(value.child(self.value), look.text_lg, look),
        };
        let besides = self.besides.map(|besides| {
            let words = div().text_color(look.text_muted).child(besides);
            on_line(words, look.text_sm, look)
        });
        spoken_item(self.name, says)
            .relative()
            .flex()
            .flex_wrap()
            .items_baseline()
            .flex_1()
            .gap_x(px(8.))
            .gap_y(px(2.))
            .px(px(12.))
            .py(px(9.))
            .border_1()
            .border_l(px(3.))
            .border_color(look.border)
            .rounded(look.radius_md)
            .bg(look.surface_1)
            .child(edge(3., self.color, look.radius_md, look))
            .child(
                div()
                    .w_full()
                    .sized(look.text_xs, look)
                    .text_color(look.text_muted)
                    .child(self.name),
            )
            .child(value)
            .children(besides)
    }
}

/// What stands beside a row's words, which stand under the heading of their card.
pub const BESIDE: f32 = 8.;

/// How wide the numbers at the ends of a card's rows are, which line up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ends {
    pub time: Pixels,
    pub share: Pixels,
}

impl Ends {
    /// As wide as the widest of these, given as they are drawn.
    pub fn of(rows: impl IntoIterator<Item = (Pixels, Option<Pixels>)>, look: &Tokens) -> Self {
        // A share is at least as wide as one of three figures.
        let least = look.text_sm * 3.4;
        rows.into_iter()
            .fold(Self::default(), |ends, (time, share)| Self {
                time: ends.time.max(time),
                share: share.map_or(ends.share, |share| ends.share.max(share).max(least)),
            })
    }
}

/// The room between the columns of a list, and between the parts of a row that is a button.
pub const COLUMNS: f32 = 14.;
pub const IN_BUTTON: f32 = 8.;

/// A row: what it is of, its bar, then its numbers, `gap` apart. It reaches `BESIDE` further to both
/// sides than what stands above it.
pub fn row(
    name: impl IntoElement,
    bar: impl IntoElement,
    time: impl IntoElement,
    share: Option<AnyElement>,
    ends: Ends,
    gap: f32,
    look: &Tokens,
) -> Div {
    let end = |width: Pixels| div().flex_none().w(width).flex().justify_end();
    // Where its parts stand closer than the columns they lie in (`subgrid`), each reaches over half
    // of the difference on each side.
    let closer = COLUMNS - gap;
    div()
        .flex()
        .items_center()
        .gap(px(gap))
        .min_h(px(28.))
        .px(px(BESIDE))
        .py(px(2.))
        .rounded(look.radius_sm)
        .child(
            div()
                .flex_grow(5.)
                .flex_basis(px(closer / 2.))
                .min_w(px(0.))
                .child(name),
        )
        .child(
            div()
                .flex_grow(3.)
                .flex_basis(px(closer))
                .min_w(px(60. + closer))
                .child(bar),
        )
        .child(end(ends.time).text_color(look.text).child(time))
        .child(end(ends.share).text_color(look.text_muted).children(share))
}

/// Rows under one another.
pub fn rows() -> Div {
    div().flex().flex_col().gap(px(2.)).mx(px(-BESIDE))
}

/// A stretch of time in a bar: whose it was, how long, and what it says on hover.
pub struct Stretch {
    pub color: Hsla,
    pub ms: f32,
    pub says: String,
}

/// A bar in as many parts as the time had (TimeMakeup.svelte), `scale` of its track long.
pub fn bar(
    id: impl Into<ElementId>,
    stretches: Vec<Stretch>,
    scale: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = id.into();
    // It grows from its start as it first shows.
    let grown = entering_by(&id, look.duration_slow, look.ease_out, window, cx);
    let name = stretches.iter().map(|stretch| stretch.says.as_str());
    let name = name.collect::<Vec<_>>().join(", ");
    let last = stretches.len().saturating_sub(1);
    let parts = stretches.into_iter().enumerate().map(|(at, stretch)| {
        let small = px(2.);
        div()
            .id(("stretch", at))
            .h_full()
            .flex_grow(stretch.ms)
            .flex_basis(px(0.))
            .min_w(px(2.))
            .rounded(small)
            .when(at == 0, |part| part.rounded_l(look.radius_full))
            .when(at == last, |part| part.rounded_r(look.radius_full))
            .bg(stretch.color)
            .hint(stretch.says)
    });
    div()
        .id(id)
        .role(Role::Image)
        .aria_label(name)
        .h(px(6.))
        .rounded(look.radius_full)
        .bg(look.meter_track)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .gap(px(2.))
                .h_full()
                .w(relative(scale * grown))
                .min_w(px(3.))
                .children(parts),
        )
        .into_any_element()
}

/// The busiest of what is measured, a bar without parts.
pub fn meter(share: f32, look: &Tokens) -> Div {
    div()
        .h(px(6.))
        .rounded(look.radius_full)
        .bg(look.meter_track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(share))
                .min_w(px(2.))
                .rounded(look.radius_full)
                .bg(look.time_overhead),
        )
}

/// A fact: what it is about, then what it says, on the next line where the first has no room.
pub fn fact(id: impl Into<ElementId>, name: Flow, says: Flow) -> Stateful<Div> {
    spoken_item(id, format!("{} {}", name.says(), says.says()))
        .flex()
        .flex_wrap()
        .gap_x(px(10.))
        .gap_y(px(2.))
        .child(div().max_w_full().child(name))
        .child(div().max_w_full().child(says))
}

/// Facts under one another.
pub fn facts() -> Div {
    div().flex().flex_col().gap(px(6.))
}

/// Words in one line in `color`, their hover text all of them.
pub fn cut_short(id: impl Into<ElementId>, words: Flow, says: String) -> impl IntoElement {
    div().id(id.into()).child(words.one_line()).hint(says)
}

/// The words of the window: `flow` in its own size.
pub fn words(color: Hsla, look: &Rc<Tokens>) -> Flow {
    crate::ui::flow(look.text_sm, color, look)
}

/// The largest of these, and never nothing.
pub fn longest(values: impl IntoIterator<Item = f64>) -> f32 {
    values.into_iter().fold(1., f64::max) as f32
}
