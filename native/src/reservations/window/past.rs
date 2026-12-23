//! What this computer kept: what its reservations took together, each of them, and the turns at a name
//! that ended.
use super::{
    super::{
        drawn::figures,
        history::{History, Record, TurnRecord, totals},
        title,
        words::{percent, plural, took},
    },
    List, ReservationsWindow,
    live::turn_heading,
    parts::{
        self, BESIDE, Ends, IN_BUTTON, Stretch, Tile, bar, card, cut_short, fact, heading, longest,
        row,
    },
};
use crate::{
    format::Millis,
    look::{HasLook, Tokens},
    ui::{
        Held, Hinted, Touchable, fit_grid, flow, icon, long_column, made_of, measured, part,
        quiet_button, report_slides, ringed,
    },
};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, IntoElement, ParentElement, Pixels, Role,
    Stateful, Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// How wide the numbers of the history's rows are, and of how many rows in which look that is.
pub(super) struct MeasuredEnds {
    history: Rc<History>,
    shown: usize,
    look: Rc<Tokens>,
    ends: Ends,
}

/// How a share of a whole reads (`timeShare` in src/lib/time-report.ts).
fn share_of(part: f32) -> String {
    let percent = part * 100.;
    match percent > 0. && percent < 1. {
        true => "<1%".into(),
        false => format!("{}%", percent.round()),
    }
}

/// The bar of a record: its wait, then its measurement.
fn stretches(record: &Record, look: &Tokens) -> Vec<Stretch> {
    let whole = record.spent().max(1) as f32;
    let parts = [
        ("Waited to start", look.time_hold, record.waited()),
        ("Measuring", look.time_work, record.window_ms.unwrap_or(0)),
    ];
    let parts = parts.into_iter().filter(|(.., ms)| *ms > 0);
    let parts = parts.map(|(name, color, ms)| Stretch {
        color,
        ms: ms as f32,
        says: format!("{name} · {} · {}", took(ms), share_of(ms as f32 / whole)),
    });
    parts.collect()
}

/// What stands at the end of a record's row: a sign where it ran beside other work, and how much of
/// the CPU other programs took.
fn share(record: &Record, look: &Rc<Tokens>) -> Div {
    let busy = record
        .machine()
        .map(|machine| percent(machine.others_average));
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(3.))
        .when(record.ran_beside_others(), |this| {
            this.child(icon("triangle-alert", 11.).color(look.warning))
        })
        .when_some(busy, |this, busy| {
            this.child(icon("cpu", 11.).color(look.text_muted))
                .child(figures(busy, look))
        })
}

/// How wide that is.
fn share_width(record: &Record, look: &Rc<Tokens>, window: &Window) -> Pixels {
    let sign = look.control_px(11.);
    let words = |text: &str| flow(look.text_sm, look.text, look).figures().words(text);
    let busy = record
        .machine()
        .map(|machine| sign + px(3.) + words(&percent(machine.others_average)).width(window));
    let beside = record.ran_beside_others().then_some(sign);
    match (beside, busy) {
        (Some(beside), Some(busy)) => beside + px(3.) + busy,
        (beside, busy) => beside.or(busy).unwrap_or(px(0.)),
    }
}

impl ReservationsWindow {
    /// The sections of the past, under those of now.
    pub(super) fn past(
        &self,
        inside: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut sections = Vec::new();
        let of = made_of((Rc::as_ptr(&self.history).addr(), self.read_at));
        type Draws = fn(
            &ReservationsWindow,
            Pixels,
            &Window,
            &mut Context<ReservationsWindow>,
        ) -> Stateful<Div>;
        let mut add = |id: &'static str, list: Option<List>, draws: Draws| {
            let long = list.is_some_and(|list| self.all.contains(&list));
            let draw = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                measured(id, draws(this, inside, window, cx)).into_any_element()
            };
            sections.push(report_slides(id, inside, (of, long), draw, window, cx));
        };
        if !self.history.records.is_empty() {
            add("together", None, |this, inside, _, cx| {
                this.together(inside, cx)
            });
            add("history", Some(List::Records), |this, _, window, cx| {
                this.records(window, cx).id("history")
            });
        }
        if !self.history.turns.is_empty() {
            add("turns", Some(List::Turns), |this, _, _, cx| {
                this.turn_records(cx).id("turns")
            });
        }
        sections
    }

    /// What they took together.
    fn together(&self, inside: Pixels, cx: &App) -> Stateful<Div> {
        let look = cx.look();
        let totals = totals(&self.history.records);
        let beside = match totals.contaminated {
            0 => look.time_work,
            _ => look.warning,
        };
        let tiles = [
            Tile::new(look.time_work, "Measurements", totals.count.to_string())
                .besides(format!("{} measuring", took(totals.measured))),
            Tile::new(
                beside,
                "Ran beside other work",
                totals.contaminated.to_string(),
            )
            .besides(format!("of {}", totals.count)),
            Tile::new(look.time_hold, "Waited to start", took(totals.waited)),
            Tile::new(look.time_hold, "Other chats waited", took(totals.held)).besides(plural(
                totals.refused,
                "command",
                "commands",
            )),
        ];
        let gaps = [px(8.), px(8.)];
        let grid = fit_grid("together-tiles", look.text_px(150.), gaps, inside);
        div()
            .id("together")
            .role(Role::Region)
            .aria_label("All reservations")
            .child(grid.children(tiles.map(|tile| tile.draw(&look))))
    }

    /// How many of `list` show: its first ones until all are asked for.
    fn shows(&self, list: List, count: usize) -> usize {
        match self.all.contains(&list) {
            true => count,
            false => count.min(list.first()),
        }
    }

    /// Shows all of a list, or its first ones again.
    fn more(&self, list: List, count: usize, cx: &mut Context<Self>) -> Option<Div> {
        let all = self.all.contains(&list);
        let label = match all {
            true => "Show fewer".into(),
            false => format!("Show all {count}"),
        };
        (count > list.first()).then(|| {
            let more = quiet_button(("more", list as usize), label)
                .small()
                .expanded(all)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.all.remove(&list) {
                        this.all.insert(list);
                    }
                    cx.notify();
                }));
            div().mt(px(10.)).flex().child(more)
        })
    }

    /// How wide the numbers of the first `shown` reservations are, measured again only once there are
    /// others or another look.
    fn ends(&self, shown: usize, look: &Rc<Tokens>, window: &Window) -> Ends {
        if let Some(known) = &*self.ends.borrow()
            && Rc::ptr_eq(&known.history, &self.history)
            && Rc::ptr_eq(&known.look, look)
            && known.shown == shown
        {
            return known.ends;
        }
        let ends = self.history.records[..shown].iter().map(|record| {
            let time = flow(look.text_sm, look.text, look).figures();
            let time = time.words(took(record.spent())).width(window);
            (time, Some(share_width(record, look, window)))
        });
        let ends = Ends::of(ends, look);
        *self.ends.borrow_mut() = Some(MeasuredEnds {
            history: self.history.clone(),
            shown,
            look: look.clone(),
            ends,
        });
        ends
    }

    /// Every reservation, newest first, each of which opens.
    fn records(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let count = self.history.records.len();
        let shown = self.shows(List::Records, count);
        let records = &self.history.records;
        let top = longest(records.iter().map(|record| record.spent() as f64));
        let ends = self.ends(shown, &look, window);
        let (this, history) = (cx.entity(), self.history.clone());
        let rows = long_column("records", shown, px(2.), move |at, window, cx| {
            let record = &history.records[at];
            record_row(&this, at, record, top, ends, window, cx)
        });
        card(&look)
            .child(heading("rotate-ccw-clock", "History", None, &look))
            .child(div().mx(px(-BESIDE)).child(rows))
            .children(self.more(List::Records, count, cx))
    }

    fn turn_records(&self, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let count = self.history.turns.len();
        let shown = self.shows(List::Turns, count);
        let (this, history) = (cx.entity(), self.history.clone());
        let turns = long_column("turn-records", shown, px(6.), move |at, _, cx| {
            let turn = &history.turns[at];
            let when = this.read(cx).when(turn.asked_at);
            turn_row(at, turn, when, cx)
        });
        card(&look)
            .child(heading("git-merge", "Turns", None, &look))
            .child(turns)
            .children(self.more(List::Turns, count, cx))
    }
}

fn turn_row(at: usize, turn: &TurnRecord, when: String, cx: &App) -> AnyElement {
    let look = cx.look();
    let name = flow(look.text_sm, look.text, &look).weight(500.);
    let name = name.words(turn_heading(&turn.name, turn.landing));
    let held = turn.held_ms.map(|ms| format!("held {}", took(ms)));
    let waited: Option<Millis> = Some(turn.waited_ms).filter(|ms| *ms >= 1000);
    let waited = waited.map(|ms| format!("waited {}", took(ms)));
    let said = [
        Some(turn.purpose.to_string()),
        Some(when),
        held,
        waited,
        turn.end().map(Into::into),
    ];
    let said: String = said
        .into_iter()
        .flatten()
        .map(|part| format!(" · {part}"))
        .collect();
    let says = parts::words(look.text_secondary, &look).words(title(&turn.conversation_id, cx));
    let says = says.said(said, 400., look.text_muted);
    fact(("turn", at), name, says).into_any_element()
}

/// A record's row, which opens it.
fn record_row(
    this: &Entity<ReservationsWindow>,
    at: usize,
    record: &Record,
    top: f32,
    ends: Ends,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let key = record.key();
    let held = Held::new(ElementId::from(("record", at)), None, true, window, cx);
    let whose = title(&record.conversation_id, cx);
    let about = format!(" · {whose} · {}", this.read(cx).when(record.asked_at));
    let says = format!("{}{about}", record.purpose);
    let name = parts::words(look.text, &look).words(&record.purpose);
    let name = name.said(about, 400., look.text_muted);
    let times = bar(
        part(&held.id, "bar"),
        stretches(record, &look),
        record.spent() as f32 / top,
        window,
        cx,
    );
    let on_share = match (record.ran_beside_others(), record.machine()) {
        (true, _) => Some("Ran beside other heavy work".to_owned()),
        (_, Some(machine)) => Some(format!(
            "Other programs used {} of the CPU on average while it was open",
            percent(machine.others_average)
        )),
        _ => None,
    };
    let share = share(record, &look)
        .id(part(&held.id, "share"))
        .when_some(on_share, |share, says| share.hint(says));
    let drawn = row(
        cut_short(part(&held.id, "name"), name, says.clone()),
        times,
        figures(took(record.spent()), &look),
        Some(share.into_any_element()),
        ends,
        IN_BUTTON,
        &look,
    );
    let this = this.clone();
    let busy = record
        .machine()
        .map(|machine| percent(machine.others_average));
    let says = [Some(took(record.spent())), busy]
        .into_iter()
        .flatten()
        .fold(says, |says, number| format!("{says} {number}"));
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .flex()
        .flex_col()
        .items_stretch()
        .w_full()
        .cursor_pointer()
        .accessibility_label(says)
        .on_click(move |_, _, cx| {
            this.update(cx, |this, cx| this.select(Some(key.clone()), cx));
        })
        .child(drawn.when(held.hovered(), |row| row.bg(look.hover)));
    div()
        .id(("record-row", at))
        .role(Role::ListItem)
        .child(ringed(button, &held, look.radius_sm))
        .into_any_element()
}
