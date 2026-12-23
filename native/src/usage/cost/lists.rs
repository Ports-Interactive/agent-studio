//! The accounts and the models of the report, each with a bar beside its name: the one with the most
//! first. Choosing one makes everything else about it.
use super::{
    page::CostPage,
    period::Split,
    rows::{Measure, Row},
    view::View,
    words,
};
use crate::{
    look::HasLook,
    model::Provider,
    motion::{EASE, fading, moving},
    ui::{
        Held, Hinted, MarkShape, MarkSize, ModelMark, TextStyles, account_mark_of, faded, icon,
        measured, model_mark, part, provider_glyph, ringed, spoken,
    },
    usage::{
        figures::{Figures, line, widest},
        pressed::pressed,
        stripes::snapped,
    },
};
use gpui_kit::{
    AnyElement, App, Context, Corners, Div, ElementId, Hsla, IntoElement, ParentElement, Pixels,
    SharedString, Styled, Window, canvas, div, fill, prelude::*, px,
};
use std::rc::Rc;

/// How many show until all are asked for.
const FIRST: usize = 8;
/// What lies between two columns, and between those of a line that is a button, whose columns take
/// the difference: half of it on each side where another follows.
const GAP: Pixels = px(12.);
const BETWEEN: Pixels = px(8.);

/// The mark of an account or a model before its name.
pub fn mark(view: &View, split: Split, key: &SharedString, cx: &App) -> AnyElement {
    let look = cx.look();
    let facts = view.facts();
    match split {
        Split::Account => {
            let glyph = view.names.agent(facts, key).map_or("", provider_glyph);
            let color = view.names.color(split, key).color(&look);
            account_mark_of(MarkSize::Chip, glyph, color, cx).into_any_element()
        }
        Split::Model => {
            let provider = facts
                .model(key)
                .map_or(Provider::Claude, |model| model.provider);
            model_mark(ModelMark::of(provider, key), MarkShape::Chip).into_any_element()
        }
    }
}

/// How far a bar reaches of its track.
fn track(share: f32, color: Hsla, cx: &App) -> impl IntoElement + use<> {
    let ground = cx.look().meter_track;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ended = |radius: Pixels| Corners {
                top_right: radius,
                bottom_right: radius,
                ..Corners::default()
            };
            window.paint_quad(fill(bounds, ground).corner_radii(ended(px(4.))));
            if share > 0. {
                let mut bar = bounds;
                bar.size.width = (bounds.size.width * share).max(px(2.));
                let bar = snapped(bar, window);
                let radius = px(4.).min(bar.size.width);
                window.paint_quad(fill(bar, color).corner_radii(ended(radius)));
            }
        },
    )
    .h(px(8.))
}

/// The widths the numbers of a list take, under one another.
struct Widths {
    value: Pixels,
    aside: Pixels,
    change: Option<Pixels>,
}

/// A list's head: its name over the names and the bars, then the numbers' names.
fn headed(name: impl IntoElement, numbers: Vec<Div>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(GAP)
        .child(div().flex_1().min_w(px(0.)).child(name))
        .children(numbers)
}

/// One of its lines: a name, its bar and the numbers.
fn lined(name: impl IntoElement, track: impl IntoElement, numbers: Vec<Div>) -> Div {
    let more = GAP - BETWEEN;
    div()
        .flex()
        .items_center()
        .gap(BETWEEN)
        .child(
            div()
                .flex_1()
                .flex_basis(more / 2.)
                .min_w(px(0.))
                .child(name),
        )
        .child(div().flex_1().flex_basis(more).min_w(px(40.)).child(track))
        .children(numbers)
}

impl Widths {
    /// As wide as they are in a line that is a button.
    fn in_line(&self) -> [Option<Pixels>; 3] {
        let more = GAP - BETWEEN;
        match self.change {
            Some(change) => [
                Some(self.value + more),
                Some(self.aside + more),
                Some(change + more / 2.),
            ],
            None => [Some(self.value + more), Some(self.aside + more / 2.), None],
        }
    }
}

fn number(width: Pixels, text: impl IntoElement, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_end()
        .w(width)
        .whitespace_nowrap()
        .text_color(color)
        .child(text)
}

impl CostPage {
    /// The accounts or the models.
    pub fn list(
        &self,
        view: &Rc<View>,
        split: Split,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let rows = view.list(split);
        let whole = self.shows_all(split);
        let count = if whole {
            rows.len()
        } else {
            rows.len().min(FIRST)
        };
        let shown = &rows[..count];
        let most = rows.iter().filter_map(|row| row.value).fold(0., f64::max);
        let (rate, cost) = (view.choices.rate, view.measure == Measure::Cost);
        let value_name = match (rate, cost) {
            (true, true) => "Per hour",
            (true, false) => "Per $100",
            (false, true) => "Cost",
            (false, false) => "Used",
        };
        let compared = rows.iter().any(|row| !row.change.is_empty());
        let says = |row: &Row| words::amount(row.value, view.measure);
        let values: Vec<String> = shown.iter().map(says).collect();
        let asides: Vec<String> = shown.iter().map(|row| view.aside(row)).collect();
        let changes: Vec<String> = shown.iter().map(|row| row.change.clone()).collect();
        // The numbers of a line reach into the room beside their column, which is so much less wide
        // for them than for its name.
        let more = GAP - BETWEEN;
        let wide = |name: &str, least: Pixels, texts: &[String], reach: Pixels| {
            let name = widest([name].into_iter(), look.text_xs, 400., window, cx);
            let texts = texts.iter().map(String::as_str);
            let texts = widest(texts, look.text_sm, 400., window, cx);
            name.max(least).max(texts.max(least) - reach)
        };
        let last = if compared { more } else { more / 2. };
        let widths = Widths {
            value: wide(value_name, px(0.), &values, more),
            aside: wide(view.aside_name(), px(0.), &asides, last),
            change: compared.then(|| wide("Change", look.text_px(44.), &changes, more / 2.)),
        };

        let (icon_name, title) = match split {
            Split::Account => ("circle-user-round", "By account"),
            Split::Model => ("cpu", "By model"),
        };
        let id = ElementId::from(SharedString::from(title));
        let small = |text: Div| text.sized(look.text_xs, &look);
        let full = format!("Cost of 100% of the {}", view.measure_name());
        let aside_head = div()
            .id(part(&id, "aside"))
            .when(rate && !cost, |this| this.hint(full))
            .child(view.aside_name());
        let before = format!("Compared with {}", view.choices.range.before());
        let mut heads = vec![
            small(number(widths.value, value_name, look.text_muted)).figures(&look),
            small(number(widths.aside, aside_head, look.text_muted)).figures(&look),
        ];
        heads.extend(widths.change.map(|width| {
            let change = div().id(part(&id, "change")).hint(before).child("Change");
            small(number(width, change, look.text_muted)).figures(&look)
        }));
        let head = headed(super::page::heading(icon_name, title, cx), heads)
            .min_h(look.control_px(26.))
            .mb(px(4.))
            .py(px(3.));

        let chosen = view.choices.filter.get(split).cloned();
        let lines = shown
            .iter()
            .zip(values.iter().zip(&asides))
            .map(|(row, (value, aside))| {
                let numbers = Numbers {
                    value,
                    aside,
                    widths: &widths,
                };
                let share = row.value.map_or(0., |value| (value / most) as f32);
                self.line(
                    view,
                    split,
                    row,
                    share,
                    numbers,
                    chosen.as_ref(),
                    window,
                    cx,
                )
            });
        let lines: Vec<AnyElement> = lines.collect();
        let none = rows.is_empty().then(|| {
            spoken(part(&id, "none"), "None.")
                .line_height(line(look.text_sm, look.leading_normal))
                .text_color(look.text_muted)
                .child("None.")
        });
        let more = (rows.len() > FIRST).then(|| {
            let label = match whole {
                true => "Show fewer".to_owned(),
                false => format!("Show all {}", rows.len()),
            };
            self.more(split, label, whole, window, cx)
        });
        let card = super::page::card(cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(head)
                    .children(lines)
                    .children(none),
            )
            .children(more);
        measured(title.to_lowercase(), card)
    }

    #[allow(clippy::too_many_arguments, reason = "all of them are of the one line")]
    fn line(
        &self,
        view: &Rc<View>,
        split: Split,
        row: &Row,
        share: f32,
        numbers: Numbers,
        chosen: Option<&SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let facts = view.facts();
        let name = view.names.of(facts, split, &row.key);
        let short = match split {
            Split::Account => view.names.account(facts, &row.key),
            Split::Model => row.key.clone(),
        };
        let id = part(&ElementId::from(split.name()), row.key.clone());
        let held = Held::new(id.clone(), None, true, window, cx);
        let is_chosen = chosen == Some(&row.key);
        let other = chosen.is_some() && !is_chosen;
        let clear = look.hover.opacity(0.);
        let background = match () {
            () if is_chosen => look.selected,
            () if held.hovered() => look.hover,
            () => clear,
        };
        let background = fading(&id, "background", background, window, cx);
        let seen = match (other, held.hovered()) {
            (true, true) => 0.85,
            (true, false) => 0.5,
            _ => 1.,
        };
        let seen = moving(&id, "opacity", seen, look.duration_fast, EASE, window, cx);
        // One that used nothing is quieter.
        let none = !row.value.is_some_and(|value| value != 0.);
        let color = if none { look.text_muted } else { look.text };
        let mut said = format!("{name}: ");
        said += match row.value {
            Some(_) => numbers.value,
            None => "not known",
        };
        if !numbers.aside.is_empty() {
            let aside = view.aside_name().to_lowercase();
            said += &format!(", {aside} {}", numbers.aside);
        }
        if !row.change.is_empty() {
            said += &format!(", change {}", row.change);
        }
        let label = div()
            .id(part(&id, "name"))
            .hint(name)
            .one_line()
            .text_color(color)
            .child(short);
        let named = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .min_w(px(0.))
            .child(mark(view, split, &row.key, cx))
            .child(label);
        let bar = track(share, view.names.color(split, &row.key).color(&look), cx);
        let texts = [
            (numbers.value, color),
            (numbers.aside, look.text_muted),
            (&row.change, look.text_muted),
        ];
        let texts = texts.into_iter().zip(numbers.widths.in_line());
        let texts = texts.filter_map(|((text, color), width)| {
            Some(number(width?, text.to_owned(), color).figures(&look))
        });
        let inner = lined(named, bar, texts.collect()).w_full();
        let key = row.key.clone();
        let choose = cx.listener(move |page, _: &(), _, cx| page.toggle(split, &key, cx));
        let button = pressed(&held, said, move |window, cx| choose(&(), window, cx))
            .aria_toggled(is_chosen.into())
            .flex()
            .items_center()
            .w_full()
            .min_h(look.control_px(34.))
            .px(px(8.))
            .py(px(3.))
            .rounded(look.radius_sm)
            .bg(background)
            .sized(look.text_sm, &look)
            .child(inner);
        let button = faded(ringed(button, &held, look.radius_sm), seen);
        // It reaches a little beyond the names and the numbers on both sides.
        div().mx(px(-8.)).child(button).into_any_element()
    }

    fn more(
        &self,
        split: Split,
        label: String,
        whole: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = part(&ElementId::from(split.name()), "all");
        let held = Held::new(id.clone(), None, true, window, cx);
        let (border, color) = match held.hovered() {
            true => (look.border_hover, look.text),
            false => (look.border_strong, look.text_secondary),
        };
        let border = fading(&id, "border", border, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let show = cx.listener(move |page, _: &(), _, cx| page.show_all(split, !whole, cx));
        let button = pressed(&held, label.clone(), move |window, cx| {
            show(&(), window, cx)
        })
        .aria_expanded(whole)
        .px(px(10.))
        .py(px(5.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_sm)
        .bg(look.surface_2)
        .text_color(color)
        .sized(look.text_xs, &look)
        .weight(500.)
        .child(label);
        div()
            .flex()
            .mt(px(10.))
            .child(ringed(button, &held, look.radius_sm))
            .into_any_element()
    }
}

struct Numbers<'a> {
    value: &'a str,
    aside: &'a str,
    widths: &'a Widths,
}

/// An icon before a heading's words, quieter than they are.
pub fn heading_icon(name: &'static str, cx: &App) -> impl IntoElement + use<> {
    icon(name, 14.).color(cx.look().text_muted)
}
