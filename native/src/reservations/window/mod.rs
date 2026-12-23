//! The Reservations window (ReservationsDialog.svelte): what is waited for now, a card each, then every
//! reservation this computer's history kept with what kept it waiting, whether it ran beside other
//! work and why other chats waited, and the turns that ended.
mod live;
mod parts;
mod past;
mod record;

use super::history::{History, Record};
use crate::{
    format::{self, Look, Millis},
    look::HasLook,
    model::{HasModel, reservations::Reservations},
    ui::{
        Button, TextStyles, icon, made_of, quiet_button, report, report_part, report_slides,
        report_width, spoken,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, FocusHandle, IntoElement,
    ParentElement, Render, ScrollHandle, SharedString, Styled, Window, div, px,
};
use serde_json::{json, value::RawValue};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

/// What the window goes by among what lies over the app's.
const NAME: &str = "reservations";

/// A list that shows its first ones until all of it is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum List {
    Records,
    Turns,
}

impl List {
    fn first(self) -> usize {
        match self {
            Self::Records => 20,
            Self::Turns => 10,
        }
    }
}

pub struct ReservationsWindow {
    history: Rc<History>,
    loaded: bool,
    failed: bool,
    /// When the history was read, which days are named from.
    read_at: Millis,
    /// The record shown in place of the lists, by its key.
    selected: Option<SharedString>,
    /// The lists that show all they have.
    all: HashSet<List>,
    /// What is reserved or held now: once one of these ends, it joins the history.
    held: Vec<SharedString>,
    close: FocusHandle,
    /// How far the lists are scrolled, and the record.
    scrolls: [ScrollHandle; 2],
    /// Measuring a long history takes a while: this is what was found the last time.
    ends: RefCell<Option<past::MeasuredEnds>>,
}

/// Opens the window.
pub fn open(cx: &mut App) {
    let nav = cx.model().nav.clone();
    if nav.read(cx).is_open(NAME) {
        return;
    }
    let view = cx.new(ReservationsWindow::new);
    nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

/// What of now goes into the history as it ends.
fn held(standing: &Entity<Reservations>, cx: &App) -> Vec<SharedString> {
    let now = standing.read(cx).now();
    let reservations = now.reservations.iter();
    let reservations = reservations.map(|one| format!("{}:{}", one.asked_at, one.id).into());
    let turns = now.turns.iter().map(|turn| turn.id.clone());
    reservations.chain(turns).collect()
}

impl ReservationsWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let standing = cx.model().reservations.clone();
        cx.observe(&standing, |this, standing, cx| {
            let held = held(&standing, cx);
            if held != this.held && !std::mem::replace(&mut this.held, held).is_empty() {
                this.load(cx);
            }
            cx.notify();
        })
        .detach();
        let mut this = Self {
            history: Rc::default(),
            loaded: false,
            failed: false,
            read_at: 0,
            selected: None,
            all: HashSet::new(),
            held: held(&standing, cx),
            close: cx.focus_handle(),
            scrolls: [ScrollHandle::new(), ScrollHandle::new()],
            ends: RefCell::default(),
        };
        this.load(cx);
        this
    }

    /// Reads the history this computer kept.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.read_at = cx.model().clock.read(cx).now();
        let client = cx.model().client.clone();
        let lines = client.call::<Vec<Box<RawValue>>>("pc_history", json!({}));
        cx.spawn(async move |this, cx| {
            let read = match lines.await {
                Ok(lines) => {
                    let read = cx.background_spawn(async move { History::read(&lines) });
                    Some(read.await)
                }
                Err(_) => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.loaded = true;
                this.failed = read.is_none();
                if let Some(history) = read {
                    this.history = Rc::new(history);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows a record in place of the lists, or the lists again where they were.
    fn select(&mut self, record: Option<SharedString>, cx: &mut Context<Self>) {
        self.selected = record;
        self.scrolls[1] = ScrollHandle::new();
        cx.notify();
    }

    /// The record shown, and its place among all.
    fn shown(&self) -> Option<(usize, &Record)> {
        let key = self.selected.as_ref()?;
        let mut records = self.history.records.iter().enumerate();
        records.find(|(_, record)| record.key() == *key)
    }

    /// The day and time of `at`.
    fn when(&self, at: Millis) -> String {
        format!(
            "{} {}",
            format::day(at, self.read_at),
            format::time(at, Look::Time2)
        )
    }

    /// The row under the title while a record shows: back to all, and to the ones beside it.
    fn steps(&self, at: usize, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let count = self.history.records.len();
        let step = |id: &'static str, mark: &'static str, name: &'static str, to: Option<usize>| {
            let to = to
                .and_then(|to| self.history.records.get(to))
                .map(Record::key);
            Button::icon(id, icon(mark, 16.), name)
                .disabled(to.is_none())
                .on_click(cx.listener(move |this, _, _, cx| this.select(to.clone(), cx)))
        };
        let earlier = step(
            "earlier",
            "chevron-left",
            "Earlier reservation",
            Some(at + 1),
        );
        let later = step(
            "later",
            "chevron-right",
            "Later reservation",
            at.checked_sub(1),
        );
        let place = record::place(at, count);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .px(px(24.))
            .py(px(10.))
            .border_b_1()
            .border_color(look.border)
            .child(
                quiet_button("all", "All")
                    .leading(icon("chevron-left", 14.))
                    .on_click(cx.listener(|this, _, _, cx| this.select(None, cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(earlier)
                    .child(
                        spoken("place", place.clone()).child(
                            super::drawn::figures(place, &look)
                                .sized(look.text_sm, &look)
                                .text_color(look.text_muted),
                        ),
                    )
                    .child(later),
            )
    }

    /// What stands where there is nothing to show, or what went wrong.
    fn says(&self, cx: &App) -> Option<&'static str> {
        let history = &self.history;
        let nothing = self.loaded
            && history.records.is_empty()
            && history.turns.is_empty()
            && self.is_free(cx);
        match self.failed {
            true if nothing || !history.records.is_empty() => {
                Some("The history could not be read.")
            }
            false if nothing => Some("No reservations yet."),
            _ => None,
        }
    }
}

/// Sections of the window one under another, as far apart as in it.
fn in_a_column(sections: Vec<AnyElement>) -> AnyElement {
    let sections = sections.into_iter();
    let sections = sections.map(|section| div().flex_none().child(section));
    let column = div().flex().flex_col().gap(px(14.));
    column.children(sections).into_any_element()
}

impl Render for ReservationsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let shown = self.shown().map(|(at, record)| (at, record.clone()));
        let scroll = self.scrolls[usize::from(shown.is_some())].clone();
        let inside = report_width(&scroll, window, cx);
        let sections = match &shown {
            Some((_, record)) => {
                let (key, record) = (record.key(), record.clone());
                let of = made_of((Rc::as_ptr(&self.history).addr(), &key));
                let draw = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    in_a_column(this.record(&record, inside, window, cx))
                };
                let id = ElementId::from((ElementId::from("record"), key));
                vec![report_slides(id, inside, (of, false), draw, window, cx)]
            }
            None => {
                let now = cx.model().reservations.read(cx).now().clone();
                let any = !now.reservations.is_empty()
                    || !now.turns.is_empty()
                    || !now.trains.is_empty()
                    || self.builds(&now, cx).is_some();
                let live = any.then(|| {
                    let draw = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        in_a_column(this.live(window, cx))
                    };
                    report_slides("live", inside, (0, false), draw, window, cx)
                });
                let mut sections: Vec<AnyElement> = live.into_iter().collect();
                sections.extend(self.past(inside, window, cx));
                sections.extend(self.says(cx).map(|says| {
                    let says = spoken("nothing", says)
                        .leading(look.leading_normal)
                        .text_color(look.text_muted)
                        .child(says);
                    report_part("says", says, window, cx)
                }));
                sections
            }
        };
        report(NAME, "Reservations", &self.close, &scroll)
            .under_title(shown.map(|(at, _)| self.steps(at, cx)))
            .on_close(|_, cx| close(cx))
            .children(sections)
    }
}
