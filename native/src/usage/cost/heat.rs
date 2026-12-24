//! CostHeatmap.svelte: the hours of the week, Monday first, each as deep as what it holds, with each
//! day's amount at its end, or in two hues where amounts go both ways. The pointer or the arrow keys
//! pick an hour, and a tip says what it holds. Its hours lie under those of the columns above it,
//! which name them.
use super::{
    colors::paled,
    picked::{Picked, leaves, pick},
    tip::{Tip, tip},
    view::{Heat, Line},
    words::{hour_span, normal_ticks, weekday},
};
use crate::{
    format::Look,
    look::{HasLook, Tokens, colors::Rgb},
    ui::{Held, Touchable, measured, outline_length, ringed},
    usage::{
        figures::{Figures, line},
        words::round,
    },
};
use gpui_kit::{
    App, Bounds, ElementId, Entity, Hsla, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Pixels, Point, RenderOnce, Role, SharedString, Styled, Window, canvas, div, fill, outline,
    point, prelude::*, px, size,
};
use std::rc::Rc;

/// The palest hour still shows beside one without any.
const PALE: f64 = 0.14;
/// How high an hour is, at the usual size of controls, and what lies between two days.
const HIGH: f32 = 22.;
const BETWEEN: Pixels = px(2.);

type Lines = Rc<dyn Fn(usize, usize) -> Vec<Line>>;

/// An hour of a day of the week.
type Hour = (usize, usize);

/// The hour a key goes to, or none for one that is no such key.
fn stepped(key: &str, at: Option<Hour>) -> Option<Hour> {
    let (day, hour) = at.unwrap_or_default();
    let next = match key {
        "left" => (day, hour.saturating_sub(1)),
        "right" => (day, (hour + 1).min(23)),
        "up" => (day.saturating_sub(1), hour),
        "down" => ((day + 1).min(6), hour),
        "home" => (day, 0),
        "end" => (day, 23),
        _ => return None,
    };
    // The first key only shows where it starts from.
    Some(at.map_or((day, hour), |_| next))
}

/// How the depths of a heat map lie between its amounts.
#[derive(Clone, Copy)]
struct Depths {
    least: f64,
    most: f64,
    both: bool,
}

impl Depths {
    fn of(heat: &Heat) -> Self {
        let amounts = || heat.cells.iter().flatten().copied();
        let most = match heat.both {
            true => normal_ticks(amounts()).last().copied().unwrap_or(0.),
            false => amounts().flatten().fold(0., f64::max),
        };
        Self {
            least: if heat.both { -most } else { heat.from },
            most,
            both: heat.both,
        }
    }

    /// Whether an hour of this amount wears a color of its own.
    fn holds(self, value: Option<f64>) -> Option<f64> {
        value.filter(|value| self.both || *value > 0.)
    }

    fn color(self, value: f64, look: &Tokens) -> Hsla {
        // Whole percents, as the page mixes them.
        let whole = |share: f64| round(share * 100.) / 100.;
        if self.both {
            let hue = if value < 0. {
                look.chart_less
            } else {
                look.chart_more
            };
            let share = whole(value.abs() / self.most);
            return Rgb::from(look.chart_even).blend(hue.into(), share).into();
        }
        let depth = match self.most > self.least {
            true => (value - self.least) / (self.most - self.least),
            false => 1.,
        };
        paled(look.chart_one, whole(PALE + (1. - PALE) * depth), look)
    }
}

/// Where the hours lie: `wide` across, `high` each.
#[derive(Clone, Copy)]
struct Grid {
    wide: Pixels,
    high: Pixels,
    /// How many of the display's pixels one of these takes.
    scale: f32,
}

impl Grid {
    /// Where the column of `hour` begins: a browser shares out columns by 64ths of a pixel of the
    /// display, and comes to a hair less than they are.
    fn column(self, hour: usize) -> Pixels {
        let finest = self.scale * 64.;
        let at = self.wide.as_f32() * hour as f32 / 24. * finest;
        px((at - 1. / 16.).floor().max(0.) / finest)
    }

    /// An hour within the grid, a line of the card free on both its sides.
    fn cell(self, (day, hour): Hour) -> Bounds<Pixels> {
        let [left, right] = [hour, hour + 1].map(|hour| self.column(hour));
        let from = point(left + px(1.), (self.high + BETWEEN) * day as f32);
        Bounds::new(from, size(right - left - px(2.), self.high))
    }

    /// The hour at `position` within the grid, or none between two.
    fn at(self, position: Point<Pixels>) -> Option<Hour> {
        let place = |along: Pixels, each: Pixels, count: usize| {
            let at = (along / each).floor();
            (at >= 0. && at < count as f32).then_some(at as usize)
        };
        let hour = place(position.x, self.wide / 24., 24)?;
        let day = place(position.y, self.high + BETWEEN, 7)?;
        let cell = self.cell((day, hour));
        cell.contains(&position).then_some((day, hour))
    }

    fn deep(self) -> Pixels {
        self.high * 7. + BETWEEN * 6.
    }
}

#[derive(IntoElement)]
pub struct HeatMap {
    id: ElementId,
    heat: Rc<Heat>,
    beside: [Pixels; 2],
    width: Pixels,
    lines: Lines,
}

/// The hours of `heat`, `width` wide between the room `beside` them. `lines` tells what a day's hour
/// was made of, read once it is picked.
pub fn heat_map(
    id: impl Into<ElementId>,
    heat: Rc<Heat>,
    beside: [Pixels; 2],
    width: Pixels,
    lines: impl Fn(usize, usize) -> Vec<Line> + 'static,
) -> HeatMap {
    HeatMap {
        id: id.into(),
        heat,
        beside,
        width,
        lines: Rc::new(lines),
    }
}

/// What the depths stand for, under the hours.
fn scale(heat: &Heat, depths: Depths, end: Pixels, look: &Tokens) -> impl IntoElement + use<> {
    let steps = (0..5).map(|step| {
        let value = depths.least + (depths.most - depths.least) * f64::from(step) / 4.;
        div()
            .flex_none()
            .w(px(18.))
            .h(px(10.))
            .rounded(px(2.))
            .bg(depths.color(value, look))
    });
    let steps: Vec<_> = steps.collect();
    let least = heat.says.whole(Some(depths.least));
    let most = heat.says.whole(Some(depths.most));
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(2.))
        .mt(px(10.))
        .mr(end)
        .text_size(look.text_xs)
        .line_height(look.line(look.text_xs))
        .figures(look)
        .text_color(look.text_muted)
        .child(div().mr(px(6.)).child(least))
        .children(steps)
        .child(div().ml(px(6.)).child(most))
}

impl RenderOnce for HeatMap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            id,
            heat,
            beside: [gutter, end],
            width,
            lines,
        } = self;
        let held = Held::new(id.clone(), None, true, window, cx);
        let picked = Picked::<Hour>::of(&id, held.focus.is_focused(window), window, cx);
        let at = picked.read(cx).at;
        let depths = Depths::of(&heat);
        let grid = Grid {
            wide: width,
            high: look.control_px(HIGH),
            scale: look.scale,
        };

        let day_line = line(look.text_xs, 1.3);
        let label = |day: usize| {
            let across = (grid.high + BETWEEN) * day as f32;
            div()
                .absolute()
                .top(across + (grid.high - day_line) / 2.)
                .text_size(look.text_xs)
                .line_height(day_line)
                .figures(&look)
                .whitespace_nowrap()
        };
        let names = (0..7).map(|day| {
            label(day)
                .left(px(0.))
                .text_color(look.text_muted)
                .child(weekday(day, Look::ShortWeekday))
        });
        let sums = heat.days.iter().enumerate().map(|(day, sum)| {
            label(day)
                .right(px(0.))
                .text_color(look.text_secondary)
                .child(heat.says.short(*sum))
        });
        let labels: Vec<_> = names.chain(sums).collect();

        let title =
            |(day, hour): Hour| format!("{}, {}", weekday(day, Look::Weekday), hour_span(hour));
        let about = at.map(|(day, hour)| {
            let value = heat.cells[day][hour];
            let cell = grid.cell((day, hour));
            // A page tells where a cell is in whole pixels.
            let left = (gutter + cell.left()).round();
            let middle = left + window.pixel_snap(cell.size.width).round() / 2.;
            let holds = value.is_some_and(|value| value != 0.);
            tip(Tip {
                title: title((day, hour)).into(),
                value: heat.says.whole(value),
                note: heat.notes[day][hour].clone(),
                lines: if holds { lines(day, hour) } else { Vec::new() },
                at: point(middle, cell.top().round()),
                room: gutter + width + end,
                depth: Some(grid.deep()),
            })
        });
        let told: SharedString = match at {
            None => SharedString::default(),
            Some((day, hour)) => {
                let value = heat.cells[day][hour];
                let value = match value {
                    Some(value) => heat.says.whole(Some(value)),
                    None => "not known".into(),
                };
                format!("{}: {value}", title((day, hour))).into()
            }
        };

        let (kept, drawn, colors) = (picked.clone(), heat.clone(), look.clone());
        let hours = canvas(
            move |bounds, window, cx| kept.update(cx, |picked, _| picked.lies(bounds, window)),
            move |bounds, _, window, _| {
                let mut chosen = None;
                for (day, hours) in drawn.cells.iter().enumerate() {
                    for (hour, value) in hours.iter().enumerate() {
                        let mut cell = grid.cell((day, hour));
                        cell.origin += bounds.origin;
                        let color = match depths.holds(*value) {
                            Some(value) => depths.color(value, &colors),
                            None => colors.surface_2,
                        };
                        window.paint_quad(fill(cell, color).corner_radii(px(3.)));
                        if at == Some((day, hour)) {
                            chosen = Some(cell);
                        }
                    }
                }
                if let Some(cell) = chosen {
                    // Two pixels around it, one of which lies over it.
                    let [over, wide] = [1., 2.].map(|length| outline_length(px(length), window));
                    let edge = outline(cell.dilate(wide - over), colors.text, Default::default());
                    window.paint_quad(edge.border_widths(wide).corner_radii(px(4.)));
                }
            },
        );
        let hours = hours.absolute().top_0().bottom_0().left(gutter).w(width);

        let points = move |picked: &Entity<Picked<Hour>>,
                           position: Point<Pixels>,
                           window: &Window,
                           cx: &mut App| {
            let from = picked.read(cx).place(window).origin;
            if let Some(at) = grid.at(position - from) {
                pick(picked, Some(at), cx);
            }
        };
        let (moved, pressed, keyed) = (picked.clone(), picked.clone(), picked.clone());
        let name = id.to_string();
        let map = div()
            .id(id)
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Grid)
            .aria_label(heat.label.clone())
            .aria_value(told)
            .aria_row_count(7)
            .aria_column_count(24)
            .relative()
            .mt(px(4.))
            .h(grid.deep())
            .rounded(look.radius_sm)
            .on_mouse_move(move |event, window, cx| points(&moved, event.position, window, cx))
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                points(&pressed, event.position, window, cx);
            })
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let at = keyed.read(cx).at;
                let next = match stepped(key, at) {
                    Some(next) => Some(next),
                    None if key == "escape" && at.is_some() => None,
                    None => return,
                };
                pick(&keyed, next, cx);
                cx.stop_propagation();
            })
            .child(leaves(&picked))
            .child(hours)
            .children(labels)
            .children(about);
        let any = heat
            .cells
            .iter()
            .flatten()
            .any(|cell| depths.holds(*cell).is_some());
        div()
            .child(measured(name, ringed(map, &held, look.radius_sm)))
            .children(any.then(|| scale(&heat, depths, end, &look)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::cost::{rows::Measure, view::Says};

    #[test]
    fn keys_step_along_the_week_from_its_first_hour() {
        assert_eq!(stepped("right", None), Some((0, 0)));
        assert_eq!(stepped("right", Some((0, 0))), Some((0, 1)));
        assert_eq!(stepped("down", Some((6, 3))), Some((6, 3)));
        assert_eq!(stepped("up", Some((2, 3))), Some((1, 3)));
        assert_eq!(stepped("end", Some((2, 3))), Some((2, 23)));
        assert_eq!(stepped("tab", Some((2, 3))), None);
    }

    #[test]
    fn the_pointer_picks_an_hour_and_nothing_between_two() {
        let grid = Grid {
            wide: px(480.),
            high: px(22.),
            scale: 1.5,
        };
        let at = |x: f32, y: f32| grid.at(point(px(x), px(y)));
        assert_eq!(at(10., 10.), Some((0, 0)));
        assert_eq!(at(20.5, 10.), None, "on the line beside it");
        assert_eq!(at(31., 25.), Some((1, 1)));
        assert_eq!(at(31., 23.), None);
        assert_eq!(at(479., 165.), None);
        assert_eq!(at(-3., 10.), None);
        assert_eq!(grid.deep(), px(166.));
    }

    #[test]
    fn a_rate_is_palest_at_its_lowest() {
        let heat = |from: f64, both: bool, cells: Vec<Option<f64>>| Heat {
            label: String::new(),
            cells: vec![cells],
            days: Vec::new(),
            notes: Vec::new(),
            says: Says::Amount(Measure::Cost),
            from,
            both,
        };
        let amounts = Depths::of(&heat(0., false, vec![Some(4.), None, Some(0.)]));
        assert_eq!((amounts.least, amounts.most), (0., 4.));
        assert_eq!(amounts.holds(Some(0.)), None);
        let rates = Depths::of(&heat(2., false, vec![Some(2.), Some(8.)]));
        assert_eq!((rates.least, rates.most), (2., 8.));
        let normal = Depths::of(&heat(0., true, vec![Some(-31.), Some(0.), None]));
        assert_eq!((normal.least, normal.most), (-40., 40.));
        assert_eq!(normal.holds(Some(0.)), Some(0.));
    }
}
