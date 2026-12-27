//! Where the time of all chats went over a period: the model, reading, commands, waiting and the rest, how
//! much of it waited for the user and for the computer, and the chats that took longest.
use super::{periods, shows, while_shown, wide_in};
use crate::{
    format::Millis,
    frame::{self, At},
    kit::{El, Tone, el, meter, print, slides, time},
    look::arranged::Tab,
    model::HasModel,
    sidebar,
    usage::{cost::period::Range, estimate::records::Times, state},
};
use gpui_kit::{App, Context, IntoElement, Render, SharedString, Task, Window};
use std::{collections::HashSet, time::Duration};

/// How often it is added up again while it shows.
const AGAIN: Duration = Duration::from_secs(5);
/// How many chats are named.
const LONGEST: usize = 8;

/// What the replies of a period took, and the chats with the most of it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sums {
    all: Times,
    longest: Vec<(SharedString, f64)>,
}

impl Sums {
    fn of(range: Range, now: Millis, cx: &App) -> Self {
        let from = range.since(now).map(|from| from as f64 / 1000.);
        let workspace = cx.model().workspace.read(cx);
        let mut sums = Self::default();
        // A fork holds the replies of the chat it was made of too.
        let mut counted: HashSet<SharedString> = HashSet::new();
        for row in workspace.rows() {
            let records = match workspace.held(&row.id).filter(|_| row.running().is_some()) {
                Some(chat) => chat.read(cx).spent(),
                None => row.spent.clone(),
            };
            let mut own = 0.;
            for record in records.iter() {
                let Some(times) = record.times else { continue };
                if from.is_some_and(|from| record.start < from)
                    || !counted.insert(record.run.clone())
                {
                    continue;
                }
                own += times.all();
                sums.all.add(&times);
            }
            if own > 0. {
                sums.longest.push((row.id.clone(), own));
            }
        }
        sums.longest
            .sort_by(|(_, one), (_, other)| other.total_cmp(one));
        sums.longest.truncate(LONGEST);
        sums
    }
}

pub struct TimeView {
    sums: Sums,
    range: Range,
    _rounds: Task<()>,
}

impl TimeView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let usage = state::state(cx);
        cx.observe(&usage, |view: &mut Self, usage, cx| {
            let range = usage.read(cx).choices.range;
            if std::mem::replace(&mut view.range, range) != range {
                view.add_up(cx);
                cx.notify();
            }
        })
        .detach();
        let shown = |cx: &App| shows("time", cx);
        let rounds = while_shown(shown, AGAIN, Self::add_up, window, cx);
        let range = usage.read(cx).choices.range;
        Self {
            sums: Sums::of(range, cx.clock(), cx),
            range,
            _rounds: rounds,
        }
    }

    fn add_up(&mut self, cx: &mut Context<Self>) {
        let sums = Sums::of(self.range, cx.clock(), cx);
        if sums != self.sums {
            self.sums = sums;
            cx.notify();
        }
    }

    fn drawn(&mut self, _: &mut Window, cx: &mut Context<Self>) -> El {
        let all = self.sums.all;
        let whole = all.all().max(f64::MIN_POSITIVE);
        let figure = |name: &'static str, seconds: f64| {
            el("div")
                .child(el("small").child(name))
                .child(el("b").child(time(seconds)))
        };
        let parts = [
            ("t1", "Model", all.model),
            ("t5", "Reading", all.reading),
            ("t2", "Commands", all.work),
            ("t3", "Waiting", all.hold),
            ("t4", "The rest", all.rest),
        ];
        let shown = parts.iter().filter(|(_, _, seconds)| *seconds > 0.);
        let bars = shown.map(|(class, name, seconds)| {
            el("i")
                .class(*class)
                .title(*name)
                .style(format!("flex:{seconds}"))
        });
        // None of the replies told theirs yet, or none of them read.
        let told = parts
            .iter()
            .filter(|(class, _, all)| *class != "t5" || *all > 0.);
        let keys = told.map(|(class, name, seconds)| {
            let share = (seconds / whole * 100.).round();
            let key = el("span")
                .child(el("i").class(*class))
                .child(format!("{name} {share}%"));
            match *class {
                "t5" => key.title("Older replies count theirs as Commands"),
                _ => key,
            }
        });
        let most = self.sums.longest.first().map_or(1., |(_, most)| *most);
        let chats: Vec<El> = self
            .sums
            .longest
            .iter()
            .filter_map(|(id, seconds)| {
                let row = cx.model().workspace.read(cx).row(id)?.clone();
                let used = sidebar::used(&row, &row, cx);
                let opened = id.clone();
                Some(
                    el("button.line.bar-line")
                        .key(SharedString::from(format!("time/{id}")))
                        .child(print(&used.mark, 17., used.account))
                        .child(el("span").child(row.title.clone()))
                        .child(meter(seconds / most * 100., None, Tone::Plain))
                        .child(el("b").child(time(*seconds)))
                        .press(move |_, _, cx| {
                            sidebar::open(&opened, cx);
                            frame::show_in_panel(Tab::Work, Some(At::new("time")), cx);
                        }),
                )
            })
            .collect();
        let longest = (!chats.is_empty()).then(|| el("h4").child("Longest chats"));
        el("div.narrow.wide-ish")
            .child(periods(cx))
            .child(
                el("div.figures")
                    .child(figure("All replies", all.all()))
                    .child(figure("Waiting for you", all.user))
                    .child(figure("Waiting for the computer", all.computer)),
            )
            .child(el("div.split.tall").children(bars))
            .child(el("div.keys").children(keys))
            .children(longest)
            .children(chats)
    }
}

impl Render for TimeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("usage/time");
        let (wide, measures) = wide_in("usage/time", window, cx);
        el("div").key("time").put(measures).child(slides(
            "usage/time",
            "time/part",
            wide,
            self.range,
            Self::drawn,
            window,
            cx,
        ))
    }
}
