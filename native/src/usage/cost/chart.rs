//! CostColumns.svelte: columns from one baseline, stacked by series when there are several, or above
//! and below it where amounts go both ways. The pointer or the arrow keys pick a column, and a tip
//! beside it says what it holds.
use super::{
    colors::Tint,
    picked::{Picked, leaves, pick},
    tip::{Tip, tip},
    view::{Chart, Column, Line},
    words::{normal_ticks, ticks},
};
use crate::{
    look::{HasLook, Tokens},
    ui::{Held, Touchable, measured, ringed, snapped},
    usage::{
        figures::{Figures, line},
        growing::grown,
    },
};
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Corners, ElementId, Entity, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Pixels, Point, RenderOnce, Role, SharedString, Styled, Window,
    canvas, div, fill, point, prelude::*, px, relative, size,
};
use std::rc::Rc;

/// Room for the amount above the highest column, at the usual size of text.
const HEAD: f32 = 20.;
/// Room for the columns' names.
const FOOT: f32 = 22.;
/// A column has room for its amount from this width on, and a letter of a name takes this much.
const ROOMY: f32 = 52.;
const LETTER: f32 = 6.;
/// However little a column holds shows.
const LEAST: f64 = 1.5;
/// A line of the card between the parts of a column that are higher than the least that has one.
const BETWEEN: f64 = 2.;
const PARTED: f64 = 5.;

type Lines = Rc<dyn Fn(usize) -> Vec<Line>>;

/// The column a key goes to from `at` among `count`, or none for one that is no such key.
fn stepped(key: &str, at: Option<usize>, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let from = at.unwrap_or(count);
    Some(match key {
        "left" | "down" => from.saturating_sub(1),
        "right" | "up" => (from + 1).min(last),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

/// The column at `x` of a plot, the nearest one beside it.
fn column_at(x: Pixels, plot: Bounds<Pixels>, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let share = (x - plot.left()) / plot.size.width.max(px(1.));
    Some(((share * count as f32).floor().max(0.) as usize).min(last))
}

/// Every how many columns one is named, so that the longest name has room.
fn every(columns: &[Column], slot: f32, scale: f32) -> usize {
    let longest = columns.iter().map(|column| column.mark.chars().count());
    let longest = longest.max().unwrap_or(0) as f32;
    let slot = if slot > 0. { slot } else { 1. };
    ((longest * LETTER * scale + 12.) / slot).ceil().max(1.) as usize
}

impl Chart {
    fn ticks(&self) -> Vec<f64> {
        let totals = self.columns.iter().map(|column| column.total);
        match self.middle {
            Some(_) => normal_ticks(totals),
            None => ticks(totals.flatten().fold(0., f64::max), 4.),
        }
    }

    /// The series with the most of a column first, and the rest of them last.
    fn lines(&self, at: usize, lines: Option<&Lines>) -> Vec<Line> {
        let column = &self.columns[at];
        if self.series.len() < 2 {
            let holds = column.total.is_some_and(|total| total != 0.);
            return lines
                .filter(|_| holds)
                .map_or(Vec::new(), |lines| lines(at));
        }
        let amounts = self.series.iter().zip(&column.parts);
        let mut held: Vec<_> = amounts.filter(|(_, amount)| **amount > 0.).collect();
        held.sort_by(|(one, more), (other, less)| {
            let rest = one.key.is_none().cmp(&other.key.is_none());
            rest.then(less.total_cmp(more))
        });
        let line = |(series, amount): (&super::rows::Series, &f64)| Line {
            name: series.name.clone(),
            color: series.color,
            value: self.says.whole(Some(*amount)),
        };
        held.into_iter().map(line).collect()
    }

    /// A column in words, for assistive technology.
    fn told(&self, at: usize, lines: Option<&Lines>) -> String {
        let column = &self.columns[at];
        let total = match column.total {
            Some(total) => self.says.whole(Some(total)),
            None => "not known".into(),
        };
        let told = [format!("{}: {total}", column.title)];
        let lines = self.lines(at, lines).into_iter();
        let lines = lines.map(|line| format!("{} {}", line.name, line.value));
        let told = told.into_iter().chain(column.note.clone()).chain(lines);
        told.collect::<Vec<_>>().join(", ")
    }
}

#[derive(IntoElement)]
pub struct Columns {
    id: ElementId,
    chart: Rc<Chart>,
    /// The room beside the columns, for the axis and for what stands at their end.
    beside: [Pixels; 2],
    /// How wide the columns are together.
    width: Pixels,
    lines: Option<Lines>,
}

/// The columns of `chart`, `width` wide between the room `beside` them.
pub fn columns(
    id: impl Into<ElementId>,
    chart: Rc<Chart>,
    beside: [Pixels; 2],
    width: Pixels,
) -> Columns {
    Columns {
        id: id.into(),
        chart,
        beside,
        width,
        lines: None,
    }
}

impl Columns {
    /// What a column of one series was made of, read once it is picked.
    pub fn lines(mut self, lines: impl Fn(usize) -> Vec<Line> + 'static) -> Self {
        self.lines = Some(Rc::new(lines));
        self
    }
}

/// What is painted of a chart.
struct Drawn {
    chart: Rc<Chart>,
    ticks: Vec<f64>,
    picked: Option<usize>,
    /// How far the columns have risen.
    risen: f64,
    look: Rc<Tokens>,
}

impl Drawn {
    /// The amount the chart reaches, and where its baseline lies above its foot.
    fn scale(&self) -> (f64, f64) {
        let top = self.ticks.last().copied().filter(|top| *top != 0.);
        let base = match self.chart.middle {
            Some(_) => f64::from(self.chart.height) / 2.,
            None => 0.,
        };
        (top.unwrap_or(1.), base)
    }

    fn pixels(&self, value: f64) -> f64 {
        let (top, base) = self.scale();
        value / top * (f64::from(self.chart.height) - base)
    }

    fn paint(&self, plot: Bounds<Pixels>, window: &mut Window) {
        let look = &self.look;
        let (_, base) = self.scale();
        let hair = px(look.scale.floor().max(1.) / look.scale);
        let line = |tick: f64, color, window: &mut Window| {
            let y = plot.bottom() - px((base + self.pixels(tick)) as f32);
            let from = point(plot.left(), y - hair);
            let line = Bounds::new(from, size(plot.size.width, hair));
            window.paint_quad(fill(line, color));
        };
        for tick in self.ticks.iter().filter(|tick| **tick != 0.) {
            line(*tick, look.border, window);
        }
        let slot = plot.size.width / self.chart.columns.len().max(1) as f32;
        for (at, column) in self.chart.columns.iter().enumerate() {
            let left = plot.left() + slot * at as f32;
            if self.picked == Some(at) {
                let slot = Bounds::new(point(left, plot.top()), size(slot, plot.size.height));
                let corners = Corners {
                    top_left: look.radius_xs,
                    top_right: look.radius_xs,
                    ..Corners::default()
                };
                window.paint_quad(fill(slot, look.hover).corner_radii(corners));
            }
            let Some(total) = column.total.filter(|total| *total != 0.) else {
                continue;
            };
            let wide = (slot * 0.72).max(px(2.)).min(px(24.));
            let stack = Stack {
                left: left + (slot - wide) / 2.,
                foot: plot.bottom() - px(base as f32),
                wide,
                risen: self.risen,
            };
            let tall = self.pixels(total);
            if self.chart.middle.is_some() {
                let below = total < 0.;
                let color = if below {
                    look.chart_less
                } else {
                    look.chart_more
                };
                stack.one(tall.abs().max(LEAST), below, color, window);
                continue;
            }
            let whole = tall.max(LEAST);
            if self.chart.series.len() < 2 {
                stack.one(whole, false, self.chart.series[0].color.color(look), window);
                continue;
            }
            let parts = self.chart.series.iter().zip(&column.parts);
            let parts: Vec<(f64, Tint)> = parts
                .map(|(series, part)| (self.pixels(*part), series.color))
                .filter(|(part, _)| *part > 0.)
                .collect();
            stack.parts(&parts, tall, look, window);
        }
        line(0., look.border_hover, window);
    }
}

/// A column being painted.
struct Stack {
    left: Pixels,
    /// Where it stands.
    foot: Pixels,
    wide: Pixels,
    risen: f64,
}

impl Stack {
    /// How round its corners are, `high` as it is.
    fn radius(&self, high: f64) -> Pixels {
        px(4.).min(self.wide / 4.).min(px((high / 4.) as f32))
    }

    /// The part of it from `from` up to `to` above its foot.
    fn part(&self, from: f64, to: f64) -> Bounds<Pixels> {
        let at = |high: f64| self.foot - px((high * self.risen) as f32);
        Bounds::from_corners(
            point(self.left, at(to)),
            point(self.left + self.wide, at(from)),
        )
    }

    fn one(&self, high: f64, below: bool, color: gpui_kit::Hsla, window: &mut Window) {
        let radius = self.radius(high);
        let none = px(0.);
        let [top, bottom] = if below {
            [none, radius]
        } else {
            [radius, none]
        };
        let corners = Corners {
            top_left: top,
            top_right: top,
            bottom_right: bottom,
            bottom_left: bottom,
        };
        let part = match below {
            true => self.part(-high, 0.),
            false => self.part(0., high),
        };
        window.paint_quad(fill(part, color).corner_radii(corners));
    }

    /// Its parts from its foot up, each cut by the round top of all of them. As in a browser, one that
    /// is there shows, a pixel of the display's high at least, over what lies beneath it.
    fn parts(&self, parts: &[(f64, Tint)], tall: f64, look: &Tokens, window: &mut Window) {
        let whole: f64 = parts.iter().map(|(part, _)| part).sum();
        let stack = snapped(self.part(0., whole.max(LEAST)), window);
        let radius = self.radius(whole.max(LEAST));
        let corners = Corners {
            top_left: radius,
            top_right: radius,
            ..Corners::default()
        };
        let scale = window.scale_factor();
        let hair = px(1. / scale);
        let between = px((BETWEEN as f32 * scale).floor() / scale);
        // Each is as high as layout has it, in 64ths of a pixel of the display.
        let fine = f64::from(scale) * 64.;
        let mut from = 0.;
        for (at, (part, color)) in parts.iter().enumerate() {
            let foot = from;
            from += (part * fine + 1e-3).floor() / fine;
            let mut shown = snapped(self.part(foot, from), window);
            shown.size.height = shown.size.height.max(hair);
            if at + 1 < parts.len() && *part > PARTED && *part < tall - 0.5 {
                shown.origin.y += between;
                shown.size.height -= between;
            }
            window.with_content_mask(Some(ContentMask { bounds: shown }), |window| {
                window.paint_quad(fill(stack, color.color(look)).corner_radii(corners));
            });
        }
    }
}

impl RenderOnce for Columns {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            id,
            chart,
            beside: [gutter, end],
            width,
            lines,
        } = self;
        let held = Held::new(id.clone(), None, true, window, cx);
        let picked = Picked::of(&id, held.focus.is_focused(window), window, cx);
        let count = chart.columns.len();
        let active = picked.read(cx).at.filter(|at| *at < count);
        let drawn = Drawn {
            ticks: chart.ticks(),
            chart: chart.clone(),
            picked: active,
            risen: f64::from(grown(&id, window, cx)),
            look: look.clone(),
        };
        let (_, base) = drawn.scale();
        let head = look.text_px(HEAD);
        let high = head + px(chart.height);
        let from_foot = |amount: f64| high - px(amount as f32);

        // The axis' amounts, each in the middle of its line.
        let tick_line = line(look.text_xs, 1.5);
        let marks = drawn.ticks.iter().map(|tick| {
            let text = match chart.middle.filter(|_| *tick == 0.) {
                Some(middle) => middle.to_owned(),
                None => chart.says.short(Some(*tick)),
            };
            div()
                .absolute()
                .right(relative(1.))
                .top(from_foot(base + drawn.pixels(*tick)) - look.text_xs * 0.75)
                .pr(px(10.))
                .text_size(look.text_xs)
                .line_height(tick_line)
                .figures(&look)
                .text_color(look.text_muted)
                .whitespace_nowrap()
                .child(text)
        });
        let marks: Vec<_> = marks.collect();

        // Amounts above the columns: each one's where it fits, else the highest's alone.
        let slot = width / count.max(1) as f32;
        let roomy = slot >= look.text_px(ROOMY);
        let totals = || {
            chart
                .columns
                .iter()
                .map(|column| column.total.unwrap_or(0.))
        };
        let highest = totals().fold(0., f64::max);
        let peak = chart
            .columns
            .iter()
            .position(|column| column.total == Some(highest));
        let placed = |at: usize| {
            div()
                .absolute()
                .left(slot * at as f32)
                .w(slot)
                .flex()
                .justify_center()
                .text_size(look.text_xs)
                .figures(&look)
                .whitespace_nowrap()
        };
        let amount_line = line(look.text_xs, 1.3);
        let amounts = chart.columns.iter().enumerate().filter_map(|(at, column)| {
            let total = column.total.filter(|total| *total != 0.)?;
            let shows = chart.labelled && chart.middle.is_none() && (roomy || Some(at) == peak);
            shows.then(|| {
                placed(at)
                    .bottom(px(drawn.pixels(total) as f32 + 4.))
                    .line_height(amount_line)
                    .text_color(look.text_secondary)
                    .child(chart.says.short(Some(total)))
            })
        });
        let amounts: Vec<_> = amounts.collect();

        let every = every(&chart.columns, slot.as_f32(), look.text_scale);
        let is_named = |at: usize| {
            let from = if chart.from_start { at } else { count - 1 - at };
            from.is_multiple_of(every)
        };
        let names = chart
            .columns
            .iter()
            .enumerate()
            .filter(|(at, _)| is_named(*at));
        let names = names.map(|(at, column)| {
            let color = if active == Some(at) {
                look.text
            } else {
                look.text_muted
            };
            placed(at)
                .top(px(6.))
                .line_height(line(look.text_xs, 1.4))
                .text_color(color)
                .child(column.mark.clone())
        });
        let names: Vec<_> = names.collect();

        let told: SharedString = match count {
            0 => SharedString::default(),
            count => chart
                .told(active.unwrap_or(count - 1), lines.as_ref())
                .into(),
        };
        let about = active.map(|at| {
            let column = &chart.columns[at];
            tip(Tip {
                title: column.title.clone(),
                value: chart.says.whole(column.total),
                note: column.note.clone(),
                lines: chart.lines(at, lines.as_ref()),
                // The page counts in whole pixels of the chart's width there.
                at: point(width.round() / count as f32 * (at as f32 + 0.5), px(0.)),
                room: width.round(),
                depth: None,
            })
        });

        let kept = picked.clone();
        let plot = canvas(
            move |bounds, window, cx| {
                let mut plot = bounds;
                plot.origin.y += head;
                plot.size.height -= head;
                kept.update(cx, |picked, _| picked.lies(plot, window));
                plot
            },
            move |_, plot, window, _| drawn.paint(plot, window),
        );
        let frame = div()
            .relative()
            .h(high)
            .ml(gutter)
            .mr(end)
            .child(measured(format!("{id}/plot"), plot.absolute().inset_0()))
            .children(marks)
            .children(amounts)
            .children(about);
        let names = div()
            .relative()
            .h(look.text_px(FOOT))
            .ml(gutter)
            .mr(end)
            .children(names);

        let points = move |picked: &Entity<Picked<usize>>,
                           position: Point<Pixels>,
                           window: &Window,
                           cx: &mut App| {
            let at = column_at(position.x, picked.read(cx).place(window), count);
            pick(picked, at, cx);
        };
        let (moved, pressed, keyed) = (picked.clone(), picked.clone(), picked.clone());
        let chart = div()
            .id(id)
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Slider)
            .aria_label(chart.label.clone())
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(count as f64)
            .aria_numeric_value((active.unwrap_or(count.saturating_sub(1)) + 1) as f64)
            .aria_value(told)
            .relative()
            .rounded(look.radius_sm)
            .on_mouse_move(move |event, window, cx| points(&moved, event.position, window, cx))
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                points(&pressed, event.position, window, cx);
            })
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let at = keyed.read(cx).at.filter(|at| *at < count);
                let next = match stepped(key, at, count) {
                    Some(next) => Some(next),
                    None if key == "escape" && at.is_some() => None,
                    None => return,
                };
                pick(&keyed, next, cx);
                cx.stop_propagation();
            })
            .child(leaves(&picked))
            .child(frame)
            .child(names);
        let chart: AnyElement = chart.into_any_element();
        ringed(chart, &held, look.radius_sm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_step_along_the_columns_from_the_end() {
        assert_eq!(stepped("left", None, 7), Some(6));
        assert_eq!(stepped("right", None, 7), Some(6));
        assert_eq!(stepped("left", Some(0), 7), Some(0));
        assert_eq!(stepped("up", Some(2), 7), Some(3));
        assert_eq!(stepped("home", Some(5), 7), Some(0));
        assert_eq!(stepped("end", Some(5), 7), Some(6));
        assert_eq!(stepped("a", Some(5), 7), None);
        assert_eq!(stepped("left", None, 0), None);
    }

    #[test]
    fn the_pointer_picks_the_nearest_column() {
        let plot = Bounds::new(point(px(100.), px(0.)), size(px(70.), px(50.)));
        let at = |x: f32| column_at(px(x), plot, 7);
        assert_eq!((at(100.), at(109.9), at(110.)), (Some(0), Some(0), Some(1)));
        assert_eq!((at(20.), at(500.)), (Some(0), Some(6)));
        assert_eq!(column_at(px(5.), plot, 0), None);
    }

    #[test]
    fn as_many_columns_are_named_as_there_is_room_for() {
        let columns = |mark: &str| {
            let column = Column {
                mark: mark.to_owned().into(),
                ..Column::default()
            };
            vec![column; 28]
        };
        assert_eq!(every(&columns("Dec 5"), 42., 1.), 1);
        assert_eq!(every(&columns("Dec 5"), 41., 1.), 2);
        assert_eq!(every(&columns("Dec 25"), 10., 1.), 5);
        assert_eq!(every(&columns("Dec 25"), 0., 1.), 48);
    }
}
