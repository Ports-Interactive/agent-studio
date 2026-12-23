//! The lists of a time report: what took time, a bar of what that was made of, how long it was and its
//! share, each in line with those above and below it.
use super::{kinds::Makeup, makeup::makeup_bar};
use crate::{
    look::HasLook,
    motion::fading,
    ui::{Held, Hinted, LongColumn, TextStyles, long_column, part, ringed, spoken_item},
    usage::{
        figures::{Figures, widest},
        growing::first_shown,
        pressed::pressed,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, IntoElement, ParentElement, Pixels, SharedString,
    Styled, Window, div, prelude::*, px,
};
use std::time::Instant;

/// What lies between two columns, and between those of a line that is a button, whose names and bars
/// take the difference: half of it on each side where another column follows.
const GAP: f32 = 14.;
const BETWEEN: f32 = 8.;
/// The least a bar's track takes.
const TRACK: f32 = 60.;

type Press = Box<dyn Fn(&mut Window, &mut App)>;

/// One line of a list.
pub struct Line {
    /// All its name says, as it is read aloud.
    pub says: String,
    pub name: Vec<AnyElement>,
    pub hint: Option<SharedString>,
    /// Its name is quieter than the others'.
    pub quiet: bool,
    pub makeup: Makeup,
    /// How long it was beside the longest of its list.
    pub scale: f64,
    pub time: String,
    pub share: String,
    pub press: Option<Press>,
}

/// The widths the numbers of a list take, under one another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widths {
    time: Pixels,
    share: Pixels,
}

impl Widths {
    /// Those of the times and the shares a list shows.
    pub fn of<'a>(
        times: impl Iterator<Item = &'a str>,
        shares: impl Iterator<Item = &'a str>,
        window: &Window,
        cx: &App,
    ) -> Self {
        let size = cx.look().text_sm;
        Self {
            time: widest(times, size, 400., window, cx),
            share: widest(shares, size, 400., window, cx).max(size * 2.6),
        }
    }
}

/// Quiet words beside a name.
pub fn aside(words: impl Into<SharedString>, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .text_color(cx.look().text_muted)
        .child(words.into())
        .into_any_element()
}

/// The words of a name.
pub fn named(words: impl Into<SharedString>) -> AnyElement {
    div().flex_none().child(words.into()).into_any_element()
}

/// The list `id` of `count` lines, called `name`, each made by its number. Those past the first
/// `few` came in later, once all were asked for.
pub fn rows(
    id: ElementId,
    [count, few]: [usize; 2],
    widths: Widths,
    line: impl Fn(usize, &mut Window, &mut App) -> Line + 'static,
    window: &mut Window,
    cx: &mut App,
) -> LongColumn {
    // The bars of all of them grow as the list shows, and not again as one scrolls into view.
    let began = first_shown(&id, window, cx);
    let later = first_shown(&part(&id, format!("past {few} of {count}")), window, cx);
    let own = id.clone();
    long_column(id, count, px(2.), move |at, window, cx| {
        let line = line(at, window, cx);
        let began = if at < few { began } else { later };
        drawn(part(&own, at.to_string()), line, widths, began, window, cx)
    })
}

fn number(width: Pixels, text: String, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_end()
        .w(width)
        .whitespace_nowrap()
        .text_color(color)
        .child(text)
}

fn drawn(
    id: ElementId,
    line: Line,
    widths: Widths,
    began: Instant,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let (gap, more) = match line.press {
        Some(_) => (BETWEEN, GAP - BETWEEN),
        None => (GAP, 0.),
    };
    let more = px(more);
    let mut says = line.says;
    let made = super::words::makeup(&line.makeup);
    for said in [&made, &line.time, &line.share] {
        if !said.is_empty() {
            says += &format!(", {said}");
        }
    }
    let color = if line.quiet {
        look.text_muted
    } else {
        look.text
    };
    let name = div()
        .flex()
        .flex_grow(5.)
        .flex_shrink(1.)
        .flex_basis(more / 2.)
        .min_w(px(0.))
        .items_center()
        .gap(px(6.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(color)
        .children(line.name);
    let bar = div()
        .flex_grow(3.)
        .flex_shrink(1.)
        .flex_basis(more)
        .min_w(px(TRACK) + more)
        .child(makeup_bar(part(&id, "bar"), line.makeup, line.scale).since(began));
    let inner = div()
        .flex()
        .items_center()
        .w_full()
        .gap(px(gap))
        .child(name)
        .child(bar)
        .child(number(widths.time, line.time, look.text).figures(&look))
        .child(number(widths.share, line.share, look.text_muted).figures(&look));
    let boxed = |hint: Option<SharedString>| {
        div()
            .id(part(&id, "line"))
            .when_some(hint, |this, hint| this.hint(hint))
            .flex()
            .items_center()
            .min_h(px(28.))
            .px(px(8.))
            .py(px(2.))
    };
    // It reaches a little beyond the names and the numbers on both sides.
    let around = div().mx(px(-8.));
    let Some(press) = line.press else {
        let row = boxed(line.hint).child(inner);
        return around
            .child(spoken_item(id, says).child(row))
            .into_any_element();
    };
    let held = Held::new(part(&id, "opens"), None, true, window, cx);
    let ground = if held.hovered() {
        look.hover
    } else {
        look.hover.opacity(0.)
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let button = pressed(&held, says, press)
        .items_stretch()
        .w_full()
        .rounded(look.radius_sm)
        .bg(ground)
        .sized(look.text_sm, &look)
        .child(boxed(line.hint).w_full().child(inner));
    around
        .child(ringed(button, &held, look.radius_sm))
        .into_any_element()
}
