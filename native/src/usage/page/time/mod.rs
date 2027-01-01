//! How long chats take, and whether that is more or less than before: the average chat of a period, a typical one and
//! what all of them took, along the weeks by what the time went to, what made the difference, and the chats that took
//! longest. The user mixed it from ways drawn over their own times on 2026-12-31: the lines of 1D on top of one
//! another as in the context chart (2B), 1A's columns behind an icon, and 1B's differences below. A press on a week
//! lights it, and what stands below is about that week then.
pub mod choices;
mod differences;
mod facts;
mod picture;
mod report;
#[cfg(test)]
mod tests;
mod words;

use super::{column_in, periods, shows, while_shown, wide_in};
use crate::{
    format::Millis,
    frame::{self, At},
    kit::{Child, El, Tone, el, ib_of, meter, print, slides_but_for, tabs, time},
    look::arranged::Tab,
    model::{HasModel, nav::Awaited},
    sidebar::{self, Used},
    ui::{counted_on, draws, made_of},
    usage::{
        cost::period::Range,
        state::{self, Usage},
    },
};
use choices::{Choices, Group, List, Per};
use facts::{Facts, Source};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Pixels, Render, SharedString, Task, Window,
};
use picture::{Picture, class};
use report::{Asked, Report, Tile};
use std::{collections::HashMap, hash::Hash, rc::Rc, sync::Arc, time::Duration};

/// How often what the chats tell is looked at again while it shows.
const AGAIN: Duration = Duration::from_secs(5);
const MINUTE: Millis = 60_000;
/// How many of the longest chats show at first, and how many more with each press.
const FIRST: usize = 8;
const MORE: usize = 50;

/// What shows, with what it was worked out from: the one names chats and models by their places in the other.
#[derive(Clone)]
struct Shown {
    facts: Arc<Facts>,
    report: Rc<Report>,
    /// Which of all reports was the first with this picture, and with what stands below it. What is kept as it was drawn
    /// goes by these, as news may change neither, and never by where the report stands in memory, where a later one may
    /// stand once it is gone.
    picture: usize,
    below: usize,
}

/// What its reader chose: the period, which is that of Costs, and all else of the page.
#[derive(Clone, Default, PartialEq)]
struct Chosen {
    range: Range,
    own: Choices,
}

impl Chosen {
    fn of(usage: &Usage) -> Self {
        Self {
            range: usage.choices.range,
            own: usage.time.clone(),
        }
    }
}

/// Does `change` to what its reader chose, as something is pressed.
fn chooses(change: impl FnOnce(&mut Choices), cx: &mut App) {
    state::state(cx).update(cx, |usage, cx| {
        change(&mut usage.time);
        cx.notify();
    });
}

/// One of the chats that took longest, as its row shows it.
struct Long {
    id: SharedString,
    title: SharedString,
    used: Used,
    seconds: f64,
}

/// Those that show, and how many more there are.
struct Longest {
    chats: Vec<Long>,
    left: usize,
    /// How long the longest of all took.
    most: f64,
    /// What then was, where that is not all of it.
    of: Option<SharedString>,
}

/// The order in which rows stand, for as long as they are looked at.
#[derive(Default)]
struct Order {
    /// A number for what they are of, none where they are to stand as they come.
    of: Option<u64>,
    /// What each that one looks at is known by.
    keys: Vec<SharedString>,
    /// The places of all of them in the report, which has those with the most first.
    places: Rc<[usize]>,
}

impl Order {
    /// Has those the report has by `keys` stand where they did, whatever they took since, and what came after them. Of
    /// something else they stand as they come. The first `seen` are what one looks at.
    fn keep<'a>(&mut self, of: u64, keys: impl Iterator<Item = &'a SharedString>, seen: usize) {
        let keys: Vec<&SharedString> = keys.collect();
        let mut places: Vec<usize> = (0..keys.len()).collect();
        if self.of == Some(of) {
            let stood = self.keys.iter().enumerate();
            let stood: HashMap<&SharedString, usize> = stood.map(|(at, key)| (key, at)).collect();
            places.sort_by_cached_key(|at| stood.get(keys[*at]).copied().unwrap_or(usize::MAX));
        }
        let stands = places.iter().take(seen);
        self.keys = stands.map(|at| keys[*at].clone()).collect();
        (self.of, self.places) = (Some(of), places.into());
    }
}

pub struct TimeView {
    usage: Entity<Usage>,
    chosen: Chosen,
    source: Arc<Source>,
    shown: Option<Shown>,
    /// How many reports there were.
    made: usize,
    /// The chats tell more by now than what shows.
    is_old: bool,
    /// The next one is being worked out.
    making: Option<Task<()>>,
    /// The window waits for the first one, with what it shows until then.
    awaited: Option<Awaited>,
    /// How the rows below the picture stand, and the longest chats.
    rows: Order,
    longest: Order,
    /// The window shows it, where somebody may look at it.
    seen: bool,
    /// How wide its column is, which its parts are drawn for: none of them can ask by itself, as only what stands around
    /// them measures it.
    wide: Pixels,
    _rounds: Task<()>,
}

impl TimeView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let usage = state::state(cx);
        let chosen = Chosen::of(usage.read(cx));
        // It tells of itself every few seconds while chats work.
        cx.observe(&usage, |view: &mut Self, usage, cx| {
            let chosen = Chosen::of(usage.read(cx));
            if view.chosen != chosen {
                view.chosen = chosen;
                view.arrange();
                view.make(false, cx);
                cx.notify();
            }
        })
        .detach();
        let model = cx.model().clone();
        cx.observe_in(&model.nav, window, |view: &mut Self, _, window, cx| {
            view.follow(window, cx);
        })
        .detach();
        cx.observe_window_visibility(window, |view, _, window, cx| view.follow(window, cx))
            .detach();
        let rounds = while_shown(
            |cx| shows("time", cx),
            AGAIN,
            |view: &mut Self, cx| view.make(true, cx),
            window,
            cx,
        );
        let mut view = Self {
            usage,
            chosen,
            source: Arc::default(),
            shown: None,
            made: 0,
            is_old: true,
            making: None,
            awaited: Some(model.nav.update(cx, |nav, _| nav.awaits_first())),
            rows: Order::default(),
            longest: Order::default(),
            seen: false,
            wide: Pixels::ZERO,
            _rounds: rounds,
        };
        view.follow(window, cx);
        view.make(true, cx);
        view
    }

    fn asked(&self) -> Asked {
        let Chosen { range, own } = &self.chosen;
        Asked {
            range: *range,
            figure: own.figure,
            per: own.per,
            only: own.only.clone(),
        }
    }

    /// Works it out again, where the chats tell more by now if it is to `look`, or something else is asked.
    fn make(&mut self, look: bool, cx: &mut Context<Self>) {
        if self.making.is_some() {
            return;
        }
        let asked = self.asked();
        let now = cx.now();
        if look {
            let source = Source::read(cx);
            // Its days and hours go on without anything new.
            let goes_on = |own: &Shown| now / MINUTE != own.facts.now / MINUTE;
            if !source.is(&self.source) || self.shown.as_ref().is_some_and(goes_on) {
                self.source = Arc::new(source);
                self.is_old = true;
            }
        }
        let is_it = self
            .shown
            .as_ref()
            .is_some_and(|own| own.report.asked == asked);
        if is_it && !self.is_old {
            return;
        }
        let facts = self.shown.as_ref().filter(|_| !self.is_old);
        let (source, facts) = (self.source.clone(), facts.map(|own| own.facts.clone()));
        self.is_old = false;
        let made = cx.background_spawn(async move {
            let facts = facts.unwrap_or_else(|| Arc::new(Facts::new(&source, now)));
            let report = Report::new(&facts, &asked);
            (facts, report)
        });
        self.making = Some(cx.spawn(async move |view, cx| {
            let (facts, report) = made.await;
            let _ = view.update(cx, |view, cx| view.finish(facts, report, cx));
        }));
    }

    fn finish(&mut self, facts: Arc<Facts>, report: Report, cx: &mut Context<Self>) {
        self.making = None;
        self.made += 1;
        let was = self.shown.as_ref();
        let picture = was.filter(|was| was.report.has_picture_of(&report));
        let below = was.filter(|was| {
            let names = |own: &Facts| own.models == facts.models && own.projects == facts.projects;
            names(&was.facts) && was.report.has_sides_of(&report)
        });
        self.shown = Some(Shown {
            picture: picture.map_or(self.made, |was| was.picture),
            below: below.map_or(self.made, |was| was.below),
            facts,
            report: Rc::new(report),
        });
        self.arrange();
        cx.notify();
        if let Some(awaited) = self.awaited.take() {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.arrived(awaited, cx));
        }
        // Something else may have been asked meanwhile.
        self.make(false, cx);
    }

    /// Has the rows stand as they come as the page is seen, by what it knew last and then by what there is now.
    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        let seen = shows("time", cx) && window.is_visible();
        if std::mem::replace(&mut self.seen, seen) || !seen {
            return;
        }
        (self.rows.of, self.longest.of) = (None, None);
        self.arrange();
        self.make(true, cx);
        if self.making.is_some() {
            (self.rows.of, self.longest.of) = (None, None);
        }
        cx.notify();
    }

    /// Puts the rows in order: what is looked at as it stood, and those with the most first as it is chosen anew.
    fn arrange(&mut self) {
        let Some(Shown { facts, report, .. }) = &self.shown else {
            return;
        };
        let own = &self.chosen.own;
        let (of, rows) = differences::keys(report, facts, own);
        self.rows.keep(of, rows.iter(), rows.len());
        let longest = report.longest(report.lit(own.lit)).iter();
        let longest = longest.map(|(chat, _)| &facts.ids[*chat]);
        let of = made_of((&report.asked, own.lit));
        self.longest.keep(of, longest, FIRST + own.more);
    }

    /// There is a reply that told its time, as far as is known.
    fn has_any(&self) -> bool {
        self.shown.as_ref().is_none_or(|own| own.report.has_any)
    }

    // ── What it is of ───────────────────────────────────────────────────

    fn figure(tile: &Tile, chosen: bool, per: Per) -> El {
        let figure = tile.figure;
        let own = el("button")
            .key(SharedString::from(format!("time/{figure:?}")))
            .class_if(chosen, "on")
            .pressed(chosen)
            .child(el("small").child(figure.name(per)))
            .child(el("b").child(tile.value.map_or("–".into(), time)))
            .child(el("small").child(tile.change.clone()))
            .press(move |_, _, cx| chooses(|own| own.figure = figure, cx));
        match tile.title.is_empty() {
            true => own,
            false => own.title(tile.title.clone()),
        }
    }

    /// The one model or project that everything is about, each of which lets go of it.
    fn only(&self) -> Vec<El> {
        let only = self.chosen.own.only.clone();
        let chip = |of: &str, name: SharedString, lets_go: fn(&mut Choices)| {
            el("button.chip")
                .key(SharedString::from(format!("only {of}")))
                .says(format!("Show every {of}, not only {name}"))
                .child(el("span").child(name))
                .child(el("span").child("×"))
                .press(move |_, _, cx| chooses(lets_go, cx))
        };
        let model = only
            .model
            .map(|own| chip("model", own.name, |own| own.only.model = None));
        let project = only
            .project
            .map(|own| chip("project", own.name, |own| own.only.project = None));
        model.into_iter().chain(project).collect()
    }

    fn top(&mut self, _: &mut Window, cx: &mut Context<Self>) -> El {
        let first = el("div.between.tm-top").child(periods(cx));
        if !self.has_any() {
            return el("div.sections").child(first);
        }
        let Choices { figure, per, .. } = self.chosen.own;
        let list = vec![
            (Per::Chat, "Per chat".into(), None),
            (Per::Reply, "Per reply".into(), None),
        ];
        let per_what = tabs("Averages", &per, list, |per, _, cx| {
            chooses(|own| own.per = per, cx);
        });
        let first = first
            .children(self.only())
            .child(el("span.gap"))
            .child(per_what.class("small"));
        let tiles = self.shown.iter().flat_map(|own| &own.report.tiles);
        let tiles = tiles.map(|tile| Self::figure(tile, tile.figure == figure, per));
        let tiles: Vec<El> = tiles.collect();
        el("div.sections")
            .child(first)
            .child(el("div.figures.tm-figures").children(tiles))
    }

    // ── The picture ─────────────────────────────────────────────────────

    fn picture(&mut self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let Some(shown) = self.shown.clone() else {
            return el("div");
        };
        let report = shown.report;
        let own = &self.chosen.own;
        let alone = own.alone().filter(|_| report.asked.figure.has_causes());
        let level = report.period.of(alone);
        let turn = report.turn.map_or(0., |turn| {
            let first = report.pieces.first().map_or(turn, |first| first.span.from);
            let last = report.pieces.last().map_or(turn, |last| last.span.to);
            (turn - first) as f64 / (last - first).max(1) as f64 * 100.
        });
        let caption = |name: String, level: Option<f64>| {
            el("small")
                .child(el("span").child(name))
                .child(el("b").child(words::known(level)))
        };
        let Asked { range, figure, .. } = report.asked;
        // Each has the room above its own part, which ends before the icon.
        let before = report.turn.map(|_| {
            let own = caption(words::before(range, figure), level.was);
            own.class("faint").style(format!("left:0;width:{turn}%"))
        });
        let now = caption(words::period(range), level.now);
        let now = now.style(format!("left:{turn}%;right:24px"));
        let (glyph, says) = match own.columns {
            true => ("chart-area", "Over time"),
            false => ("chart-column", "As columns"),
        };
        let turns = |own: &mut Choices| own.columns = !own.columns;
        let head = el("div.tm-head").children(before).child(now).child(
            ib_of(glyph, 15., says)
                .key("time/picture")
                .press(move |_, _, cx| chooses(turns, cx)),
        );
        let lights = |piece: Millis, cx: &mut App| chooses(|own| own.light(piece), cx);
        let picture = Picture {
            lit: report.lit(own.lit),
            alone,
            columns: own.columns,
            wide: self.wide.as_f32(),
            report,
            nth: shown.picture,
        };
        let drawn = picture.draw(lights, window, cx);
        el("div.sections").child(head).child(drawn)
    }

    /// What the colors are, and how much each had of what stands below. A press shows one of them alone, which is among
    /// them for as long as it does, whatever it had.
    fn keys(shares: &[(Group, f64)], alone: Option<Group>) -> El {
        let keys = Group::CAUSES.into_iter().filter_map(|group| {
            let share = shares.iter().find(|(own, _)| *own == group);
            let none = (alone == Some(group)).then_some(0.);
            Some((group, share.map(|(_, share)| *share).or(none)?))
        });
        let keys = keys.map(|(group, share)| {
            let name = group.name();
            el("button")
                .key(SharedString::from(format!("time/only/{name}")))
                .class_if(alone.is_some_and(|alone| alone != group), "faint")
                .pressed(alone == Some(group))
                .title(group.hint(alone == Some(group)))
                .child(el("i.tm-hue").class(class(group)))
                .child(format!("{name} {}", words::share(share)))
                .press(move |_, _, cx| chooses(|own| own.choose_group(group), cx))
        });
        el("div.keys.tm-keys").children(keys.collect::<Vec<_>>())
    }

    // ── What is told of it ──────────────────────────────────────────────

    /// `icons` are those of the projects, by their places in the facts.
    fn below(&self, icons: &[Option<SharedString>]) -> El {
        let Some(Shown { facts, report, .. }) = &self.shown else {
            return el("div");
        };
        let own = &self.chosen.own;
        let alone = own.alone().filter(|_| report.asked.figure.has_causes());
        let lit = report.lit(own.lit);
        let side = report.side(lit);
        let has_keys = !side.shares.is_empty() || alone.is_some();
        let keys = has_keys.then(|| Self::keys(&side.shares, alone));
        let order = &self.rows.places;
        let differences = differences::draw(report, (facts, icons), own, order);
        el("div.sections").children(keys).children(differences)
    }

    /// The chats that took longest of all replies then.
    fn longest(&self, cx: &Context<Self>) -> Option<Longest> {
        let Shown { facts, report, .. } = self.shown.as_ref()?;
        let own = &self.chosen.own;
        let lit = report.lit(own.lit);
        let all = report.longest(lit);
        let shown = FIRST + own.more;
        let workspace = cx.model().workspace.read(cx);
        let chats = self.longest.places.iter().take(shown).filter_map(|at| {
            let (chat, seconds) = *all.get(*at)?;
            let row = workspace.row(&facts.ids[chat])?;
            Some(Long {
                id: row.id.clone(),
                title: row.title.clone(),
                used: sidebar::used(row, row, cx),
                seconds,
            })
        });
        Some(Longest {
            chats: chats.collect(),
            left: all.len().saturating_sub(shown),
            most: all
                .first()
                .map_or(1., |(_, most)| most.max(f64::MIN_POSITIVE)),
            of: lit.map(|_| report.side(lit).name.clone()),
        })
    }

    /// The icons chosen for the projects, by their places, where those are listed.
    fn icons(&self, cx: &mut Context<Self>) -> Vec<Option<SharedString>> {
        let shown = self.shown.as_ref();
        let shown = shown.filter(|_| self.chosen.own.listed() == List::Projects);
        let Some(Shown { facts, .. }) = shown else {
            return Vec::new();
        };
        let icons = sidebar::folder_icons(cx);
        let projects = facts.projects.iter();
        projects
            .map(|project| icons.of(&project.location).cloned())
            .collect()
    }

    /// A part of the page, drawn again as what `of` tells does. All it shows is in that, so no news of a chat draws it.
    fn part(
        &self,
        name: &'static str,
        id: &'static str,
        of: impl Hash,
        draw: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> El + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Child {
        let mut but_for = counted_on(cx);
        but_for.extend([cx.entity_id(), self.usage.entity_id()]);
        let of = (made_of(of), &but_for[..]);
        slides_but_for(name, id, self.wide, of, draw, window, cx)
    }
}

fn drawn_longest(own: &Longest) -> El {
    let Longest { chats, most, .. } = own;
    let lines = chats.iter().map(|own| {
        let opened = own.id.clone();
        el("button.line.bar-line")
            .key(SharedString::from(format!("time/{}", own.id)))
            .child(print(&own.used.mark, 17., own.used.account))
            .child(el("span").child(own.title.clone()))
            .child(meter(own.seconds / most * 100., Tone::Plain))
            .child(el("b").child(time(own.seconds)))
            .press(move |_, _, cx| {
                sidebar::open(&opened, cx);
                frame::show_in_panel(Tab::Work, Some(At::new("time")), cx);
            })
    });
    let of = own.of.as_ref().map(|of| el("small").child(of.clone()));
    let head = el("h4.tm-of").child("Longest chats").children(of);
    let head = (!chats.is_empty()).then_some(head);
    let button = |key: &'static str, says: String, change: fn(&mut Choices)| {
        el("button.quiet.ct-more")
            .key(key)
            .child(says)
            .press(move |_, _, cx| chooses(change, cx))
    };
    let (next, all) = (own.left.min(MORE), chats.len() + own.left);
    let more = (next > 0).then(|| {
        let says = format!("Show {next} more");
        button("time/more-chats", says, |own| own.more += MORE)
    });
    let fewer = (chats.len() > FIRST).then(|| {
        let says = "Show fewer".to_owned();
        button("time/fewer-chats", says, |own| own.more = 0)
    });
    let more = (all > FIRST).then(|| el("div.tm-more").children(more).children(fewer));
    el("div.sections")
        .children(head)
        .children(lines.collect::<Vec<_>>())
        .children(more)
}

impl Render for TimeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("usage/time");
        let (wide, measures) = wide_in("usage/time", window, cx);
        self.wide = column_in(wide);
        let shown = self.shown.as_ref();
        let tiles = shown.iter().flat_map(|own| &own.report.tiles);
        let tiles = tiles.map(|own| (own.value.map(time), own.change.clone(), own.title.clone()));
        let tiles: Vec<_> = tiles.collect();
        let (nth_picture, nth_below) = shown.map(|own| (own.picture, own.below)).unzip();
        let Chosen { range, own } = self.chosen.clone();
        let (group, lit) = (own.group, own.lit);
        let only = (own.only.model, own.only.project);
        let top = (tiles, range, own.figure, own.per, only.clone());
        let top = self.part("usage/time/top", "time/top", top, Self::top, window, cx);
        let column = el("div.narrow.wide-ish").child(top);
        let column = if self.has_any() {
            let of = (nth_picture, own.columns, group, lit);
            let (name, id) = ("usage/time/picture", "time/picture/part");
            let picture = self.part(name, id, of, Self::picture, window, cx);
            let icons = self.icons(cx);
            let of = (
                nth_below,
                group,
                lit,
                own.list,
                own.all,
                only,
                icons.clone(),
                self.rows.places.clone(),
            );
            let draw =
                move |view: &mut Self, _: &mut Window, _: &mut Context<Self>| view.below(&icons);
            let below = self.part("usage/time/below", "time/below", of, draw, window, cx);
            let longest = self.longest(cx);
            let told = longest.iter().flat_map(|own| {
                let most = own.most;
                own.chats.iter().map(move |own| (own, most))
            });
            let told = told.map(|(own, most)| {
                let account = own.used.account;
                let color = account.map(|own| [own.h, own.s, own.l, own.a].map(f32::to_bits));
                // Its bar grows by a pixel long after its time does.
                let took = (time(own.seconds), (own.seconds / most * 1000.) as u32);
                let used = (own.used.label.clone(), color);
                (own.id.clone(), own.title.clone(), used, took)
            });
            let told = told.collect::<Vec<_>>();
            let told = (told, longest.as_ref().map(|own| (own.left, own.of.clone())));
            let draw = move |_: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                longest.as_ref().map_or_else(|| el("div"), drawn_longest)
            };
            let (name, id) = ("usage/time/longest", "time/longest");
            let longest = self.part(name, id, told, draw, window, cx);
            column.children([picture, below, longest])
        } else {
            column.child(el("p.none").child("No replies yet."))
        };
        el("div").key("time").put(measures).child(column)
    }
}
