//! The charts of the page Costs: columns over time and by the hour of the day, and the hours of the week,
//! each as strong as what it took. The pointer reads one as it rests on it, and the arrow keys go along
//! them, with what one says beside it.
use super::{
    view::{Chart, Column, Heat, Line, Says, View},
    words,
};
use crate::{
    format::Look,
    kit::{El, css, el},
    look::Tokens,
};
use gpui_kit::{
    App, FocusHandle, InteractiveElement as _, KeyDownEvent, StatefulInteractiveElement as _,
};
use std::rc::Rc;

/// A chart, as the arrow keys go along it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    Time,
    Day,
    Week,
}

impl Which {
    pub const ALL: [Self; 3] = [Self::Time, Self::Day, Self::Week];

    fn key(self) -> &'static str {
        match self {
            Self::Time => "costs/over-time",
            Self::Day => "costs/by-hour",
            Self::Week => "costs/by-week",
        }
    }

    /// Where a key goes from `at` among `count`, or none for one that is no such key.
    fn after(self, key: &str, at: Option<usize>, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        if self == Self::Week {
            // The first key only shows where it starts from.
            let Some(at) = at else {
                return (key != "tab" && moves(key)).then_some(0);
            };
            let hour = at % 24;
            return Some(match key {
                "left" => at - hour.min(1),
                "right" => at + usize::from(hour < 23),
                "up" => at.checked_sub(24).unwrap_or(at),
                "down" => Some(at + 24).filter(|to| *to <= last).unwrap_or(at),
                "home" => at - hour,
                "end" => at - hour + 23,
                _ => return None,
            });
        }
        let from = at.unwrap_or(count);
        Some(match key {
            "left" | "down" => from.saturating_sub(1),
            "right" | "up" => (from + 1).min(last),
            "home" => 0,
            "end" => last,
            _ => return None,
        })
    }
}

fn moves(key: &str) -> bool {
    ["left", "right", "up", "down", "home", "end"].contains(&key)
}

/// Takes the keyboard to a column or an hour of a chart, or to none.
type Goes = Rc<dyn Fn(Option<usize>, &mut App)>;

/// What reads a chart by the keyboard: the one it has come to, and where to go on to.
#[derive(Clone)]
pub struct Along {
    pub at: Option<usize>,
    pub focus: FocusHandle,
    pub go: Goes,
}

impl Along {
    /// Has the arrow keys go along `chart`, called `label`, each of whose columns or hours is `said`.
    fn over(self, which: Which, chart: El, label: &str, said: &[String]) -> El {
        let Self { at, focus, go } = self;
        let count = said.len();
        // Unread, it tells of the last of them, where the keys begin.
        let told = at.or(count.checked_sub(1)).and_then(|at| said.get(at));
        let told = told
            .map(|said| said.replace('\n', ", "))
            .unwrap_or_default();
        let role = if which == Which::Week {
            "grid"
        } else {
            "slider"
        };
        chart
            .key(which.key())
            .role(role)
            .says(label.to_owned())
            .tab(true)
            .focused_by(&focus)
            .aria_value(told)
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                let next = match which.after(&event.keystroke.key, at, count) {
                    None if event.keystroke.key == "escape" && at.is_some() => None,
                    None => return,
                    next => next,
                };
                go(next, cx);
                cx.stop_propagation();
            })
    }
}

/// One of a chart with what it says beside it, on the side that has room.
fn marked(own: El, said: &str, far: bool) -> El {
    let mut lines = said.lines().map(ToOwned::to_owned);
    let first = lines.next().map(|line| el("b").child(line));
    let says = el("div.k-tip")
        .key("costs/said")
        .class_if(far, "left")
        .children(first)
        .children(lines.map(|line| el("p").child(line)));
    own.class("at").child(says)
}

fn line_says(line: &Line) -> String {
    format!("{} {}", line.name, line.value)
}

/// What each series had of a column, by its place among them, in the order they are drawn: one alone has
/// all of it.
fn parts_of(column: &Column) -> Vec<(usize, f64)> {
    match column.parts.is_empty() {
        true => column.total.into_iter().map(|total| (0, total)).collect(),
        false => column.parts.iter().copied().enumerate().collect(),
    }
}

/// What a column says: its time, all of it, and what it was made of.
fn column_says(chart: &Chart, column: &Column, made_of: &[Line]) -> String {
    let whole = chart.says.whole(column.total);
    let mut lines = vec![format!("{}: {whole}", column.title)];
    lines.extend(column.note.clone());
    if chart.series.len() > 1 && matches!(chart.says, Says::Amount(_)) {
        let parts = parts_of(column).into_iter();
        let parts = parts.filter(|(_, value)| *value > 0.).map(|(at, value)| {
            let whole = chart.says.whole(Some(value));
            format!("{} {whole}", chart.series[at].name)
        });
        lines.extend(parts);
    }
    lines.extend(made_of.iter().map(line_says));
    lines.join("\n")
}

/// The bars of a column whose highest is `most`: its parts on one another or, where amounts go both ways, one
/// from the middle.
fn bars(chart: &Chart, column: &Column, most: f64, look: &Tokens) -> El {
    let high = f64::from(chart.height);
    let whole = el("span");
    if chart.middle.is_some() {
        let tall = column.total.unwrap_or(0.) / most * high / 2.;
        let (from, color) = match tall < 0. {
            true => (high / 2., "var(--pace-steady)"),
            false => (high / 2. - tall, "var(--accent-strong)"),
        };
        let bar = format!(
            "margin-top:{from}px;height:{}px;background:{color}",
            tall.abs()
        );
        return whole
            .style(format!("height:{high}px"))
            .child(el("i").style(bar));
    }
    let parts = parts_of(column)
        .into_iter()
        .filter(|(_, value)| *value > 0.);
    whole.children(parts.map(|(series, value)| {
        let color = css(chart.series[series].color.color(look));
        el("i").style(format!(
            "height:{}px;background:{color}",
            value / most * high
        ))
    }))
}

/// The columns of `chart`, each in parts by who or what it was. `made_of` tells what more one was made of.
pub fn columns<'a>(
    which: Which,
    chart: &Chart,
    made_of: impl Fn(usize) -> &'a [Line],
    along: Along,
    look: &Tokens,
) -> El {
    let most = chart.columns.iter().filter_map(|column| column.total);
    let most = most.map(f64::abs).fold(0., f64::max).max(f64::MIN_POSITIVE);
    let count = chart.columns.len();
    // Each is named while the names have room beside one another.
    let every = count.div_ceil(14).max(1);
    let from_end = match chart.from_start {
        true => 0,
        false => (count + every - 1) % every,
    };
    let said = chart.columns.iter().enumerate();
    let said = said.map(|(at, column)| column_says(chart, column, made_of(at)));
    let said: Vec<String> = said.collect();
    let columns = chart.columns.iter().enumerate().map(|(at, column)| {
        let named = at % every == from_end;
        let own = el("div")
            .title(said[at].clone())
            .child(bars(chart, column, most, look))
            // One without room for its name keeps that of its line, so that all stand on one.
            .child(
                el("small")
                    .class_if(!named, "nameless")
                    .child(column.mark.clone()),
            );
        match along.at == Some(at) {
            true => marked(own, &said[at], at * 2 > count),
            false => own,
        }
    });
    let middle = chart.middle.map(|name| {
        let line = el("div.middle").style(format!("top:{}px", 14. + chart.height / 2.));
        line.child(el("small").child(name))
    });
    let whole = el("div.columns").class_if(which == Which::Day, "by-hour");
    let whole = whole.children(columns).children(middle);
    along.over(which, whole, &chart.label, &said)
}

/// The hours of the week, each as strong as what it took.
pub fn week(view: &View, heat: &Heat, along: Along) -> El {
    let reach = |value: f64| match heat.both {
        true => value.abs(),
        false => value - heat.from,
    };
    let cells = heat.cells.iter().flatten().flatten();
    let most = cells
        .map(|value| reach(*value))
        .fold(0., f64::max)
        .max(f64::MIN_POSITIVE);
    let mut said: Vec<String> = Vec::new();
    let mut grid: Vec<El> = Vec::new();
    for (day, hours) in heat.cells.iter().enumerate() {
        let name = words::weekday(day, Look::Weekday);
        let whole = format!("{name}: {}", heat.says.whole(heat.days[day]));
        let short = words::weekday(day, Look::ShortWeekday);
        grid.push(el("small").title(whole).child(short));
        for (hour, value) in hours.iter().enumerate() {
            let at = format!("{name}, {}", words::hour_span(hour));
            let mut says = vec![format!("{at}: {}", heat.says.whole(*value))];
            says.extend(heat.notes[day][hour].clone());
            says.extend(view.lines_at(hour, Some(day)).iter().map(line_says));
            let says = says.join("\n");
            let strong = value.map_or(0., |value| reach(value) / most);
            // As the least of a rate still is one.
            let strong = match value {
                Some(_) if view.choices.rate && !heat.both => 0.12 + strong * 0.88,
                _ => strong,
            };
            let cell = el("i")
                .own("--v", format!("{strong:.2}"))
                .title(says.clone())
                .class_if(heat.both && value.is_some_and(|value| value < 0.), "under");
            grid.push(match along.at == Some(said.len()) {
                true => marked(cell, &says, hour >= 12),
                false => cell,
            });
            said.push(says);
        }
    }
    grid.push(el("small"));
    for hour in 0..24 {
        let name = if hour % 6 == 0 {
            words::hour_label(hour)
        } else {
            String::new()
        };
        grid.push(el("small.heat-h").child(name));
    }
    along.over(
        Which::Week,
        el("div.heat").children(grid),
        &heat.label,
        &said,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_along_the_columns_from_the_last() {
        let after = |key, at| Which::Time.after(key, at, 7);
        assert_eq!(after("left", None), Some(6));
        assert_eq!(after("left", Some(0)), Some(0));
        assert_eq!(after("up", Some(5)), Some(6));
        assert_eq!(after("right", Some(6)), Some(6));
        assert_eq!(after("home", Some(3)), Some(0));
        assert_eq!(after("tab", Some(3)), None);
        assert_eq!(Which::Time.after("left", None, 0), None, "there are none");
    }

    #[test]
    fn keys_go_along_the_week_from_its_first_hour() {
        let after = |key, at: Option<(usize, usize)>| {
            let at = at.map(|(day, hour)| day * 24 + hour);
            let to = Which::Week.after(key, at, 7 * 24);
            to.map(|to| (to / 24, to % 24))
        };
        assert_eq!(after("right", None), Some((0, 0)));
        assert_eq!(after("right", Some((0, 0))), Some((0, 1)));
        assert_eq!(after("right", Some((0, 23))), Some((0, 23)));
        assert_eq!(after("left", Some((2, 0))), Some((2, 0)));
        assert_eq!(after("down", Some((6, 3))), Some((6, 3)));
        assert_eq!(after("up", Some((2, 3))), Some((1, 3)));
        assert_eq!(after("end", Some((2, 3))), Some((2, 23)));
        assert_eq!(after("tab", None), None);
    }
}
