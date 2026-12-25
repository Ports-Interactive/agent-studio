//! What every account and model cost, and when, as the page Costs of Usage has it. The figures choose
//! what the rest shows, dollars or points of a limit, in all or as a rate; choosing an account or a model
//! makes everything else about it.
use super::{
    choices::Choices,
    period::Split,
    rows::Row,
    view::{Chart, Column, Given, Heat, Line, Says, Tile, View},
    words,
};
use crate::{
    format::{self, Look},
    kit::{Child, El, Tone, css, dot, el, meter, print, slides, tabs},
    look::{HasLook, Tokens},
    model::{HasModel, Provider, nav::Awaited},
    ui::{ModelMark, draws},
    usage::{
        page::{column_in, periods, shows, wide_in},
        state::{self, Usage},
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Pixels, Render, SharedString, Task, Window,
};
use std::rc::Rc;

/// How high the highest column is, and how much room one takes with what is beside it at least.
const HIGH: f64 = 150.;
const COLUMN: f32 = 18.;

pub struct CostPage {
    usage: Entity<Usage>,
    /// The report as it was last worked out, and what of.
    view: Option<(Given, Rc<View>)>,
    /// The one that is being worked out.
    making: Option<(Given, Task<()>)>,
    /// How many columns over time had room last.
    room: i64,
    /// The window waits for the first one, with what it shows until then.
    awaited: Option<Awaited>,
    /// The page shows in a window that can be seen: the report is worked out again and again, which
    /// it is not for a page that is kept for when one comes back to it.
    looks: bool,
}

/// How many columns over time have room in `width`.
fn room_in(width: Pixels) -> i64 {
    (width.as_f32() / COLUMN).floor() as i64
}

impl CostPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let usage = state::state(cx);
        // As good as the room it is about to have, for what it shows first.
        let room = room_in(column_in(wide_in("usage/costs", window, cx).0));
        cx.new(|cx: &mut Context<Self>| {
            cx.observe(&usage, |page, _, cx| {
                page.view(page.room, cx);
                cx.notify();
            })
            .detach();
            cx.on_release(|page: &mut Self, cx| page.look(false, cx))
                .detach();
            let model = cx.model().clone();
            cx.observe_in(&model.nav, window, |page, _, window, cx| {
                page.follow(window, cx)
            })
            .detach();
            cx.observe_in(&model.frame, window, |page, _, window, cx| {
                page.follow(window, cx)
            })
            .detach();
            cx.observe_window_visibility(window, |page, _, window, cx| page.follow(window, cx))
                .detach();
            let mut page = Self {
                usage,
                view: None,
                making: None,
                room,
                awaited: Some(model.nav.update(cx, |nav, _| nav.awaits_first())),
                looks: false,
            };
            page.follow(window, cx);
            page
        })
    }

    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.look(shows("costs", cx) && window.is_visible(), cx);
    }

    fn look(&mut self, looks: bool, cx: &mut App) {
        if std::mem::replace(&mut self.looks, looks) != looks {
            self.usage.update(cx, |usage, cx| match looks {
                true => usage.reports(cx),
                false => usage.closed(),
            });
        }
    }

    fn choose(&mut self, change: impl FnOnce(&mut Choices), cx: &mut App) {
        self.usage.update(cx, |usage, cx| {
            change(&mut usage.choices);
            cx.notify();
        });
    }

    /// The report for the choices made, with room for `room` columns over time. Once something of it
    /// is another it is worked out again off the window's thread, and shows as it was until then.
    fn view(&mut self, room: i64, cx: &mut Context<Self>) -> Option<Rc<View>> {
        self.room = room;
        let usage = self.usage.read(cx);
        let Some(costs) = usage.costs() else {
            // Not worked out again yet since one came back to it.
            return self.view.as_ref().map(|(_, view)| view.clone());
        };
        let workspace = cx.model().workspace.read(cx);
        let (choices, settings) = (&usage.choices, workspace.settings());
        let is = |given: &Given| given.is(costs, choices, room, settings);
        let known = self.view.as_ref().map(|(given, _)| given);
        let making = self.making.as_ref().map(|(given, _)| given);
        if !known.is_some_and(is) && !making.is_some_and(is) {
            let given = Given::new(costs, choices, room, settings);
            let of = given.clone();
            let view = cx.background_spawn(async move { View::new(of) });
            let shows = cx.spawn(async move |page, cx| {
                let view = view.await;
                let _ = page.update(cx, |page: &mut Self, cx| {
                    let given = page.making.take().map(|(given, _)| given);
                    page.view = given.map(|given| (given, Rc::new(view)));
                    if let Some(awaited) = page.awaited.take() {
                        let nav = cx.model().nav.clone();
                        nav.update(cx, |nav, cx| nav.arrived(awaited, cx));
                    }
                    cx.notify();
                });
            });
            self.making = Some((given, shows));
        }
        self.view.as_ref().map(|(_, view)| view.clone())
    }

    /// Does `change` to the choices as something is pressed.
    fn chooses(
        cx: &Context<Self>,
        change: impl Fn(&mut Choices) + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let page = cx.weak_entity();
        move |cx| {
            let _ = page.update(cx, |page, cx| page.choose(&change, cx));
        }
    }

    fn figure(tile: &Tile, cx: &Context<Self>) -> El {
        let limit = tile.limit.clone();
        let chosen = limit.clone();
        let choose = Self::chooses(cx, move |choices| choices.limit.clone_from(&chosen));
        let name: SharedString = match limit {
            None => "Cost".into(),
            Some(limit) if limit == "Weekly" => "Weekly limits".into(),
            Some(limit) => limit,
        };
        let below = [tile.unit, &tile.change]
            .into_iter()
            .filter(|text| !text.is_empty());
        let below = below.collect::<Vec<_>>().join(" ");
        let figure = el("button")
            .key(SharedString::from(format!("costs/{name}")))
            .class_if(tile.chosen, "on")
            .pressed(tile.chosen)
            .child(el("small").child(name))
            .child(el("b").child(tile.value.clone()))
            .child(el("small").child(below))
            .press(move |_, _, cx| choose(cx));
        match tile.title.clone() {
            Some(title) => figure.title(title),
            None => figure,
        }
    }

    /// What the columns are colored by, the account or model everything is about, and whether amounts
    /// are whole or rates.
    fn between(view: &View, cx: &Context<Self>) -> El {
        let choices = &view.choices;
        let any = choices.filter.account.is_none() && choices.filter.model.is_none();
        let page = cx.weak_entity();
        let splits = vec![
            (Split::Account, "Accounts".into(), None),
            (Split::Model, "Models".into(), None),
        ];
        let colors = (any && !choices.rate).then(|| {
            let page = page.clone();
            tabs("Colors", &choices.split, splits, move |split, _, cx| {
                let _ = page.update(cx, |page, cx| page.choose(|own| own.split = split, cx));
            })
            .class("small")
        });
        let chips = Split::BOTH.into_iter().filter_map(|split| {
            let key = choices.filter.get(split)?.clone();
            let name = view.names.of(view.facts(), split, &key);
            let says = format!("Show every {}, not only {name}", split.name());
            let lets_go = Self::chooses(cx, move |choices| choices.toggle(split, &key));
            Some(
                el("button.chip")
                    .key(SharedString::from(format!("only {}", split.name())))
                    .says(says)
                    .child(name)
                    .child(el("span").child("×"))
                    .press(move |_, _, cx| lets_go(cx)),
            )
        });
        let amounts = vec![
            (false, "Total".into(), None),
            (true, view.rate_name().into(), None),
        ];
        let amounts = tabs("Amounts", &choices.rate, amounts, move |rate, _, cx| {
            let _ = page.update(cx, |page, cx| page.choose(|own| own.rate = rate, cx));
        });
        el("div.between")
            .children(colors)
            .children(chips)
            .child(el("span.gap"))
            .child(amounts.class("small"))
    }

    /// The columns over time, each in parts by who or what it was.
    fn columns(chart: &Chart, look: &Tokens) -> El {
        let most = chart.columns.iter().filter_map(|column| column.total);
        let most = most.fold(0., f64::max).max(f64::MIN_POSITIVE);
        // Each is named while the names have room beside one another.
        let every = chart.columns.len().div_ceil(14).max(1);
        let from_end = if chart.from_start {
            0
        } else {
            (chart.columns.len() + every - 1) % every
        };
        let columns = chart.columns.iter().enumerate().map(|(at, column)| {
            let parts = column_parts(column);
            let bars = parts
                .iter()
                .filter(|(_, value)| *value > 0.)
                .map(|(series, value)| {
                    let color = css(chart.series[*series].color.color(look));
                    el("i").style(format!(
                        "height:{}px;background:{color}",
                        value / most * HIGH
                    ))
                });
            let named = at % every == from_end;
            el("div")
                .title(column_says(chart, column, &parts))
                .child(el("span").children(bars))
                .child(el("small").child(if named {
                    column.mark.clone()
                } else {
                    "".into()
                }))
        });
        el("div.columns")
            .role("group")
            .says(chart.label.clone())
            .children(columns)
    }

    fn list(view: &Rc<View>, split: Split, cx: &Context<Self>) -> Vec<El> {
        let rows = view.list(split);
        let chosen = view.choices.filter.get(split);
        let most = rows.iter().filter_map(|row| row.value).fold(0., f64::max);
        let look = cx.look();
        let row = |row: &Row| {
            let key = row.key.clone();
            let toggles = Self::chooses(cx, {
                let key = key.clone();
                move |choices| choices.toggle(split, &key)
            });
            let facts = view.facts();
            let mark = match split {
                Split::Account => dot(view.names.color(split, &key).color(&look), Some(11.)),
                Split::Model => {
                    let provider = facts
                        .model(&key)
                        .map_or(Provider::Claude, |own| own.provider);
                    let name = view.names.of(facts, split, &key);
                    print(&ModelMark::of(provider, &name), 17., None)
                }
            };
            let share = row
                .value
                .map_or(0., |value| value / most.max(f64::MIN_POSITIVE) * 100.);
            let aside = view.aside(row);
            let aside = (!aside.is_empty()).then(|| format!("{} {aside}", view.aside_name()));
            let change = Some(row.change.clone()).filter(|change| !change.is_empty());
            let change =
                change.map(|change| format!("{change} against {}", view.choices.range.before()));
            let says: Vec<String> = aside.into_iter().chain(change).collect();
            let name = view.names.of(facts, split, &key);
            let amount = words::amount(row.value, view.measure);
            let whole = [format!("{name}: {amount}")]
                .into_iter()
                .chain(says.iter().cloned());
            let line = el("button.line.bar-line")
                .key(SharedString::from(format!("costs/{}/{key}", split.name())))
                .class_if(chosen == Some(&key), "on")
                .pressed(chosen == Some(&key))
                .says(whole.collect::<Vec<_>>().join(", "))
                .child(mark)
                .child(el("span").child(name))
                .child(meter(share, None, Tone::Plain))
                .child(el("b").child(amount))
                .press(move |_, _, cx| toggles(cx));
            match says.is_empty() {
                true => line,
                false => line.title(says.join("\n")),
            }
        };
        rows.iter().map(row).collect()
    }

    /// The hours of the week, each as strong as what it took.
    fn hours(view: &Rc<View>, day_chart: &Chart, heat: &Heat) -> Vec<El> {
        let reach = |value: f64| match heat.both {
            true => value.abs(),
            false => value - heat.from,
        };
        let cells = heat.cells.iter().flatten().flatten();
        let most = cells
            .map(|value| reach(*value))
            .fold(0., f64::max)
            .max(f64::MIN_POSITIVE);
        let mut grid: Vec<El> = Vec::new();
        for (day, hours) in heat.cells.iter().enumerate() {
            let named = words::weekday(day, Look::ShortWeekday);
            let all = heat.says.whole(heat.days[day]);
            let whole = format!("{}: {all}", words::weekday(day, Look::Weekday));
            grid.push(el("small").title(whole).child(named));
            for (hour, value) in hours.iter().enumerate() {
                let at = format!(
                    "{}, {}",
                    words::weekday(day, Look::Weekday),
                    words::hour_span(hour)
                );
                let mut says = vec![format!("{at}: {}", heat.says.whole(*value))];
                says.extend(heat.notes[day][hour].clone());
                says.extend(view.lines_at(hour, Some(day)).iter().map(line_says));
                let strong = value.map_or(0., |value| reach(value) / most);
                // As the least of a rate still is one.
                let strong = match value {
                    Some(_) if view.choices.rate && !heat.both => 0.12 + strong * 0.88,
                    _ => strong,
                };
                let cell = el("i")
                    .own("--v", format!("{strong:.2}"))
                    .title(says.join("\n"));
                grid.push(
                    cell.class_if(heat.both && value.is_some_and(|value| value < 0.), "under"),
                );
            }
        }
        grid.push(el("small"));
        for (hour, column) in day_chart.columns.iter().enumerate() {
            let name = if hour % 6 == 0 {
                hour.to_string()
            } else {
                String::new()
            };
            let mut says = vec![format!(
                "{}: {}",
                column.title,
                day_chart.says.whole(column.total)
            )];
            says.extend(column.note.clone());
            says.extend(view.lines_at(hour, None).iter().map(line_says));
            grid.push(el("small.heat-h").title(says.join("\n")).child(name));
        }
        let compared = heat.both.then(|| {
            el("p.none").child("Compared with what each account and model normally takes")
        });
        let heat = el("div.heat")
            .role("group")
            .says(heat.label.clone())
            .children(grid);
        [el("h4").child("By hour of the day"), heat]
            .into_iter()
            .chain(compared)
            .collect()
    }

    fn drawn(&mut self, _: &mut Window, cx: &mut Context<Self>) -> El {
        let column = el("div.narrow.wide-ish").child(periods(cx));
        let Some((_, view)) = self.view.as_ref() else {
            return column;
        };
        if view.facts().facts.is_empty() {
            return column.child(el("p.none").child("No costs yet."));
        }
        let look = cx.look();
        let since = view.since.map(|since| match since {
            format::Millis::MAX => "Hours worked not known".to_owned(),
            since => format!(
                "Hours worked known since {}",
                format::time(since, Look::MonthDay)
            ),
        });
        let missing = Some(view.missing.clone()).filter(|says| !says.is_empty());
        let notes = missing
            .into_iter()
            .chain(since)
            .map(|says| el("p.none").child(says));
        let hours = view
            .hours
            .as_ref()
            .map(|(chart, heat)| Self::hours(view, chart, heat));
        let named = |name: &'static str, rows: Vec<El>| -> Vec<Child> {
            let head = (!rows.is_empty()).then(|| el("h4").child(name));
            head.into_iter().chain(rows).map(Into::into).collect()
        };
        column
            .child(
                el("div.figures")
                    .role("group")
                    .says("Measure")
                    .children(view.tiles.iter().map(|tile| Self::figure(tile, cx))),
            )
            .child(Self::between(view, cx))
            .child(Self::columns(&view.time, &look))
            .children(named("By account", Self::list(view, Split::Account, cx)))
            .children(named("By model", Self::list(view, Split::Model, cx)))
            .children(hours.into_iter().flatten())
            .children(notes)
    }
}

/// What each series had of a column, by its place among them, in the order they are drawn: one alone has
/// all of it.
fn column_parts(column: &Column) -> Vec<(usize, f64)> {
    match column.parts.is_empty() {
        true => column.total.into_iter().map(|total| (0, total)).collect(),
        false => column.parts.iter().copied().enumerate().collect(),
    }
}

fn line_says(line: &Line) -> String {
    format!("{} {}", line.name, line.value)
}

/// What a column says as the pointer rests on it: its time, all of it, and each part.
fn column_says(chart: &Chart, column: &Column, parts: &[(usize, f64)]) -> String {
    let Says::Amount(_) = chart.says else {
        return format!("{}: {}", column.title, chart.says.whole(column.total));
    };
    let mut lines = vec![format!(
        "{}: {}",
        column.title,
        chart.says.whole(column.total)
    )];
    lines.extend(column.note.clone());
    if chart.series.len() > 1 {
        let told = parts.iter().filter(|(_, value)| *value > 0.);
        lines.extend(told.map(|(at, value)| {
            format!(
                "{} {}",
                chart.series[*at].name,
                chart.says.whole(Some(*value))
            )
        }));
    }
    lines.join("\n")
}

impl Render for CostPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("costs");
        let (wide, measures) = wide_in("usage/costs", window, cx);
        let view = self.view(room_in(column_in(wide)), cx);
        let of = view.as_ref().map(|view| Rc::as_ptr(view).addr());
        el("div").key("costs").put(measures).child(slides(
            "costs/all",
            "costs/part",
            wide,
            of,
            Self::drawn,
            window,
            cx,
        ))
    }
}
