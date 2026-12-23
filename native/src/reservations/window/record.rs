//! One reservation that ended: why it waited, who handed over, what was stopped for it, how busy the
//! computer was while it was open, and why other chats waited.
use super::{
    super::{
        drawn::{figures, label},
        history::{Machine, Record, Timed, ask_says, owner_name, stop_says},
        title,
        words::{percent, plain, plural, took},
    },
    ReservationsWindow,
    parts::{
        self, COLUMNS, Ends, Stretch, Tile, bar, card, cut_short, fact, facts, heading, longest,
        meter, row, rows, subheading,
    },
};
use crate::{
    format::{self, Millis},
    look::{HasLook, Tokens},
    ui::{
        Flow, TextStyles, fit_grid, flow, icon, measured, part, report_part, spoken, spoken_item,
    },
};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Hsla, IntoElement, ParentElement, Pixels, Role,
    SharedString, Styled, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// What stood in a measurement's way or ran beside it, a row each with how long it took.
struct Took {
    name: Flow,
    says: String,
    ms: Millis,
    share: Option<String>,
}

/// `words` in the window's size, some of them quieter.
fn quiet(words: Flow, text: impl AsRef<str>, look: &Tokens) -> Flow {
    words.said(text, 400., look.text_muted)
}

/// A chat's work: its name, then what it ran.
fn work(work: &Timed, look: &Rc<Tokens>, cx: &App) -> Took {
    let name = title(&work.conversation_id, cx);
    let words = parts::words(look.text, look).words(&name);
    let words = quiet(words, " · ", look);
    let (words, says) = match work.hands_over() {
        true => (quiet(words, "handing over", look), "handing over".into()),
        false => (
            super::super::words::parts(&work.label).fold(words, |words, (part, code)| match code {
                true => words.code(part, look.text_muted),
                false => quiet(words, part, look),
            }),
            plain(&work.label),
        ),
    };
    Took {
        name: words,
        says: format!("{name} · {says}"),
        ms: work.ms,
        share: None,
    }
}

/// How wide `text` is in the window's figures.
fn wide(text: &str, look: &Rc<Tokens>, window: &Window) -> Pixels {
    let words = flow(look.text_sm, look.text, look).figures().words(text);
    words.width(window)
}

/// A card of rows, each with how long it took beside the longest.
#[allow(
    clippy::too_many_arguments,
    reason = "a section says all of what it is"
)]
fn times(
    id: &ElementId,
    mark: &'static str,
    named: &'static str,
    color: Hsla,
    stretch: &'static str,
    list: Vec<Took>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    if list.is_empty() {
        return None;
    }
    let look = cx.look();
    let top = longest(list.iter().map(|one| one.ms as f64));
    let ends = list.iter().map(|one| {
        let share = one.share.as_ref().map(|share| wide(share, &look, window));
        (wide(&took(one.ms), &look, window), share)
    });
    let ends = Ends::of(ends.collect::<Vec<_>>(), &look);
    let drawn: Vec<AnyElement> = list
        .into_iter()
        .enumerate()
        .map(|(at, one)| {
            let id = part(id, format!("{named}/{at}"));
            let stretches = vec![Stretch {
                color,
                ms: one.ms as f32,
                says: format!("{stretch} · {} · 100%", took(one.ms)),
            }];
            let scale = one.ms as f32 / top;
            let bar = bar(part(&id, "bar"), stretches, scale, window, cx);
            let share = one.share.as_deref().unwrap_or_default();
            let says = format!("{} {} {share}", one.says, took(one.ms));
            let says = says.trim_end().to_owned();
            let name = cut_short(part(&id, "name"), one.name, one.says);
            let time = figures(took(one.ms), &look);
            let share = one
                .share
                .map(|share| figures(share, &look).into_any_element());
            let row = row(name, bar, time, share, ends, COLUMNS, &look);
            row.id(id)
                .role(Role::ListItem)
                .aria_label(says)
                .into_any_element()
        })
        .collect();
    Some(
        card(&look)
            .child(heading(mark, named, None, &look))
            .child(rows().children(drawn)),
    )
}

/// What a card's list says of each chat.
fn told(
    mark: &'static str,
    named: &'static str,
    list: Vec<impl IntoElement>,
    look: &Tokens,
) -> Option<Div> {
    (!list.is_empty()).then(|| {
        card(look)
            .child(heading(mark, named, None, look))
            .child(facts().children(list))
    })
}

impl ReservationsWindow {
    /// The sections of `record`.
    pub(super) fn record(
        &self,
        record: &Record,
        inside: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        // Another record's sections come anew.
        let id = ElementId::from(record.key());
        let hero = self.identity(&id, record, inside, cx);
        let beside = record.ran_beside.iter().map(|beside| {
            let says = beside.says(&|id| title(id, cx));
            Took {
                name: label(parts::words(look.text, &look), &says, look.text),
                says: plain(&says),
                ms: beside.ms(),
                share: Some(beside.cpu().map(percent).unwrap_or_default()),
            }
        });
        let beside: Vec<Took> = beside.collect();
        let blockers = record.blockers.iter().map(|one| work(one, &look, cx));
        let blockers: Vec<Took> = blockers.collect();
        let causes = record.held.causes.iter().map(|one| work(one, &look, cx));
        let causes: Vec<Took> = causes.collect();
        let (overhead, hold) = (look.time_overhead, look.time_hold);
        let sections = [
            Some(hero),
            times(
                &id,
                "triangle-alert",
                "Ran beside it",
                overhead,
                "Ran beside it",
                beside,
                window,
                cx,
            ),
            times(
                &id,
                "hourglass",
                "Before it opened",
                hold,
                "Kept it closed",
                blockers,
                window,
                cx,
            ),
            told(
                "handshake",
                "Hand-overs",
                hand_overs(record, &look, cx),
                &look,
            ),
            told("circle-stop", "Stopped", stopped(record, &look, cx), &look),
            told(
                "snowflake",
                "Held until it ended",
                frozen(record, &look, cx),
                &look,
            ),
            record
                .machine()
                .map(|machine| while_open(&id, record, machine, inside, window, cx)),
            times(
                &id,
                "users",
                "Why other chats waited",
                hold,
                "Waited for it",
                causes,
                window,
                cx,
            ),
        ];
        let sections = sections.into_iter().enumerate();
        sections
            .filter_map(|(at, section)| {
                let id = part(&id, format!("section/{at}"));
                // What it holds is told apart from what stands at the same place in another.
                let section = section?.id(part(&id, "holds"));
                let section = measured(format!("section/{at}"), section);
                Some(report_part(id, section, window, cx))
            })
            .collect()
    }

    /// What it was for, whose, and how long it all took.
    fn identity(
        &self,
        id: &ElementId,
        record: &Record,
        inside: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = cx.look();
        let when = self.when(record.asked_at);
        let whose = title(&record.conversation_id, cx);
        let about = format!("{whose} · {when} · {}", record.ended_by());
        let text = div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(look.text_px(260.))
            .gap(px(3.))
            .min_w(px(0.))
            .child(
                spoken("purpose", record.purpose.clone()).child(
                    flow(look.text_lg, look.text, &look)
                        .weight(600.)
                        .words(&record.purpose),
                ),
            )
            .child(
                spoken("about", about.clone())
                    .child(parts::words(look.text_muted, &look).words(about)),
            );
        let chat = self.chat_button(id.clone(), &record.conversation_id, cx);
        let open = match record.window_ms {
            None => "Never opened".into(),
            Some(ms) => took(ms),
        };
        let held = &record.held;
        let waited = Tile::new(look.time_hold, "Other chats waited", took(held.ms));
        let waited = waited.besides(format!(
            "{} · {}",
            plural(held.chats, "chat", "chats"),
            plural(held.refused, "command", "commands")
        ));
        let mut tiles = vec![
            Tile::new(look.time_hold, "Waited to start", took(record.waited())),
            Tile::new(look.time_work, "Measuring", open),
            waited,
        ];
        if let Some(machine) = record.machine() {
            let average = percent(machine.others_average);
            let most = format!("{} at most", percent(machine.others_peak));
            tiles.push(Tile::new(look.time_overhead, "Other programs' CPU", average).besides(most));
        }
        if let Some(beside) = record.contaminated {
            let (mark, color, edge, says) = match beside {
                true => (
                    "triangle-alert",
                    look.warning,
                    look.warning,
                    "Ran beside other work",
                ),
                false => ("circle-check", look.success, look.time_work, "Clean"),
            };
            let verdict = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon(mark, 15.).color(color))
                .child(div().min_w(px(0.)).child(says));
            tiles.push(Tile {
                drawn: Some(verdict.into_any_element()),
                ..Tile::new(edge, "Measurement", says)
            });
        }
        let grid = fit_grid(
            part(id, "tiles"),
            look.text_px(150.),
            [px(8.), px(8.)],
            inside,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap_x(px(14.))
                    .gap_y(px(8.))
                    .child(text)
                    .child(chat),
            )
            .child(grid.children(tiles.into_iter().map(|tile| tile.draw(&look))))
    }
}

/// The name a fact begins with.
fn named(chat: &str, look: &Rc<Tokens>, cx: &App) -> Flow {
    let words = flow(look.text_sm, look.text, look).weight(500.);
    words.words(title(chat, cx))
}

/// The chats asked to hand over, and how each answered.
fn hand_overs(record: &Record, look: &Rc<Tokens>, cx: &App) -> Vec<impl IntoElement + use<>> {
    let asks = record.asks.iter().enumerate().map(|(at, ask)| {
        let says = parts::words(look.text_secondary, look).words(ask_says(ask));
        let says = match ask.read_ms {
            Some(ms) => quiet(says, format!(" · read after {}", took(ms)), look),
            None => says,
        };
        let programs = ask.programs.iter().map(|program| program.says());
        let programs = programs.collect::<Vec<_>>().join(", ");
        let says = match programs.is_empty() {
            true => says,
            false => quiet(says, format!(" · {programs}"), look),
        };
        fact(at, named(&ask.conversation_id, look, cx), says)
    });
    asks.collect()
}

fn stopped(record: &Record, look: &Rc<Tokens>, cx: &App) -> Vec<impl IntoElement + use<>> {
    let stops = record.stopped.iter().enumerate().map(|(at, stop)| {
        let whose = named(&stop.conversation_id, look, cx);
        let whose = match stop.by == record.conversation_id {
            true => whose,
            false => quiet(whose, format!(" · by {}", title(&stop.by, cx)), look),
        };
        let says = parts::words(look.text_secondary, look).words(stop_says(stop));
        fact(at, whose, says)
    });
    stops.collect()
}

/// What began meanwhile and waited for its end.
fn frozen(record: &Record, look: &Rc<Tokens>, cx: &App) -> Vec<impl IntoElement + use<>> {
    let held = record.frozen.iter().enumerate().map(|(at, held)| {
        let says = parts::words(look.text_secondary, look).words(&held.name);
        let says = match held.processes {
            0 | 1 => says,
            several => quiet(says, format!(" ×{several}"), look),
        };
        fact(at, named(&held.conversation_id, look, cx), says)
    });
    held.collect()
}

/// A list of what chats ran, with how long each did.
fn ran(works: &[Timed], look: &Rc<Tokens>, cx: &App) -> Vec<impl IntoElement + use<>> {
    let ran = works.iter().enumerate().map(|(at, work)| {
        let says = parts::words(look.text_secondary, look);
        let says = label(says, &work.label, look.text_secondary);
        let says = quiet(says, format!(" · {}", took(work.ms)), look);
        fact(at, named(&work.conversation_id, look, cx), says)
    });
    ran.collect()
}

/// The computer while its window was open.
fn while_open(
    id: &ElementId,
    record: &Record,
    machine: &Machine,
    inside: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let look = cx.look();
    let at_most = |peak: f64| format!(" · {} at most", percent(peak));
    let wsl = machine.inside_wsl.then(|| " · with WSL".to_owned());
    let stats = [
        (
            "CPU",
            percent(machine.cpu_average),
            Some(at_most(machine.cpu_peak)),
        ),
        ("This chat", percent(machine.holder_average), wsl),
        (
            "Everything else",
            percent(machine.others_average),
            Some(at_most(machine.others_peak)),
        ),
        (
            "Memory",
            format::bytes(machine.memory_used_peak as u64),
            Some(format!(
                " of {}",
                format::bytes(machine.memory_total as u64)
            )),
        ),
    ];
    let stats = stats.map(|(name, value, besides)| {
        let says = parts::words(look.text, &look).figures().words(value);
        let says = match besides {
            Some(besides) => quiet(says, besides, &look),
            None => says,
        };
        spoken_item(name, format!("{name} {}", says.says()))
            .child(
                div()
                    .sized(look.text_xs, &look)
                    .text_color(look.text_muted)
                    .child(name),
            )
            .child(div().mt(px(2.)).child(says))
    });
    let grid = fit_grid(
        part(id, "stats"),
        look.text_px(140.),
        [px(8.), px(14.)],
        inside - px(34.),
    );
    let lists = [
        ("Other chats' work", ran(&record.others, &look, cx)),
        ("Other chats' idle work", ran(&record.idle, &look, cx)),
    ];
    let lists = lists.into_iter().filter(|(_, list)| !list.is_empty());
    card(&look)
        .child(heading("cpu", "While it was open", None, &look))
        .child(grid.children(stats))
        .children(programs(machine, &look, window, cx))
        .children(lists.map(|(name, list)| {
            div()
                .id(name)
                .child(subheading(name, 14., 6., &look))
                .child(facts().children(list))
        }))
}

/// The busiest other programs, with whose they were.
fn programs(
    machine: &Machine,
    look: &Rc<Tokens>,
    window: &Window,
    cx: &App,
) -> Option<impl IntoElement> {
    if machine.programs.is_empty() {
        return None;
    }
    let busiest = longest(machine.programs.iter().map(|one| one.cpu_average * 10.));
    let time = |average: f64, peak: f64| {
        let words = parts::words(look.text, look)
            .figures()
            .words(percent(average));
        quiet(words, format!(" · {}", percent(peak)), look)
    };
    let ends = machine.programs.iter().map(|one| {
        let memory = wide(&format::bytes(one.memory_peak as u64), look, window);
        (
            time(one.cpu_average, one.cpu_peak).width(window),
            Some(memory),
        )
    });
    let ends = Ends::of(ends, look);
    let drawn = machine.programs.iter().enumerate().map(|(at, one)| {
        let whose = owner_name(&one.owner, &|id| title(id, cx));
        let several = match one.processes {
            0 | 1 => String::new(),
            several => format!(" ×{several}"),
        };
        let name = parts::words(look.text, look).words(&one.name);
        let name = quiet(name, format!("{several} · {whose}"), look);
        let says = format!("{}{several} · {whose}", one.name);
        let share = (one.cpu_average * 10.) as f32 / busiest;
        let memory = format::bytes(one.memory_peak as u64);
        let time = time(one.cpu_average, one.cpu_peak);
        let all = format!("{says} {} {memory}", time.says());
        let row = row(
            cut_short("name", name, says),
            meter(share, look),
            time,
            Some(figures(memory, look).into_any_element()),
            ends,
            COLUMNS,
            look,
        );
        row.id(("program", at)).role(Role::ListItem).aria_label(all)
    });
    let drawn: Vec<_> = drawn.collect();
    Some(
        rows()
            .id("programs")
            .role(Role::List)
            .aria_label(SharedString::from("Other programs"))
            .mt(px(12.))
            .children(drawn),
    )
}

/// The place a record has in the window, for whoever names one.
pub(super) fn place(at: usize, count: usize) -> String {
    format!("{} of {count}", count - at)
}
