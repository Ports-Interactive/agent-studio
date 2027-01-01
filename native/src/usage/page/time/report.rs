//! What the page Time shows for what its reader chose: its figures, what the time went to along the weeks, and what
//! made the difference from before, all of it worked out at once and off the window's thread. So what is pressed on
//! the picture shows with the next frame.
use super::{
    choices::{Figure, Group, Only, Per},
    facts::{Facts, Item},
    words,
};
use crate::{
    format::{self, Look, Millis},
    usage::{
        cost::{
            clock::{self, HOUR},
            period::{self, Period, Range, Span, Unit},
            words as cost_words,
        },
        estimate::records::{Cause, Times},
    },
};
use gpui_kit::SharedString;
use std::{collections::HashMap, hash::Hash};

/// How many weeks a period is cut into at most, before it is cut into months.
const WEEKS: i64 = 53;
/// How many hours of a day stand together.
const TOGETHER: usize = 3;
/// Less than a second of something is none of it.
const LEAST: f64 = 1.;
/// How much more of one time than of another may have been recorded for a wait in the two to be compared.
const AS_MUCH: f64 = 0.1;

/// What it is worked out for.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct Asked {
    pub range: Range,
    pub figure: Figure,
    pub per: Per,
    pub only: Only,
}

/// A piece of the time the picture goes over, from the period before on.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub span: Span,
    /// It lies in the period before.
    pub before: bool,
    /// It is not over.
    pub open: bool,
    /// Its name under the picture, and whole.
    pub mark: SharedString,
    pub title: SharedString,
}

/// What some of them came to, in seconds by color, and how many they are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    by: [f64; 7],
    pub count: usize,
}

impl Sum {
    pub fn of(&self, group: Group) -> f64 {
        self.by[group as usize]
    }

    pub fn all(&self) -> f64 {
        self.by.iter().sum()
    }
}

/// What the week up to a moment came to, or the day up to it where the picture is of a day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub at: Millis,
    pub sum: Sum,
}

/// The figure over the time, with all its colors or with one of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// From a time that has any to the next that has none.
    pub runs: Vec<Vec<Moment>>,
    /// What each piece came to.
    pub pieces: Vec<Option<Sum>>,
}

/// From how much on any of `all` is told of: a second, or anything where none of them took that long.
pub fn least(all: impl Iterator<Item = f64>) -> f64 {
    match all.fold(0., f64::max) >= LEAST {
        true => LEAST,
        false => f64::MIN_POSITIVE,
    }
}

/// Something now, and before, as far as both are known and the two can be held against one another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Compared {
    pub now: Option<f64>,
    pub was: Option<f64>,
}

impl Compared {
    pub fn change(&self) -> Option<f64> {
        Some(self.now? - self.was?)
    }
}

/// What a figure came to in two times, whole and of each color, in the order of `Group::CAUSES`: of a color those
/// alone tell that recorded what their time went to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Took {
    whole: Compared,
    alone: [Compared; 6],
}

impl Took {
    pub fn of(&self, group: Option<Group>) -> Compared {
        let own = group.and_then(|group| self.alone.get(group as usize));
        *own.unwrap_or(&self.whole)
    }
}

/// One of a list, which took part in a difference.
#[derive(Clone, Debug, PartialEq)]
pub struct Row<T> {
    pub of: T,
    pub took: Compared,
    /// How many chats or replies it is told by, now and before.
    pub count: [usize; 2],
}

/// What stands below the picture, of the period or of a piece of it, beside what was before that.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub name: SharedString,
    /// What it is beside, where anything was before it.
    pub against: SharedString,
    pub took: Took,
    /// How much of it all each color had, those that had any.
    pub shares: Vec<(Group, f64)>,
    pub causes: Vec<Row<Cause>>,
    /// By their places in the facts, those with the most time first.
    pub models: Vec<Row<usize>>,
    pub projects: Vec<Row<usize>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub figure: Figure,
    pub value: Option<f64>,
    pub change: String,
    pub title: String,
}

pub struct Report {
    pub asked: Asked,
    pub unit: Unit,
    pub pieces: Vec<Piece>,
    /// When the period began, where one before it is there too.
    pub turn: Option<Millis>,
    pub tiles: Vec<Tile>,
    /// What it came to, and the period before.
    pub period: Took,
    whole: Picture,
    alone: Vec<Picture>,
    /// What stands below each piece as it is lit, and below all of them.
    lit: Vec<Side>,
    rest: Side,
    /// The chats with the most time of all replies, by their places too: of each piece, then of all of them.
    longest: Vec<Vec<(usize, f64)>>,
    /// Any reply ever told its time.
    pub has_any: bool,
}

/// Those of `items`, which are in the order of time, within `span`.
fn within<'a, 'b>(items: &'b [&'a Item], span: Span) -> &'b [&'a Item] {
    let from = items.partition_point(|item| item.at < span.from);
    let to = items.partition_point(|item| item.at < span.to);
    &items[from..to.max(from)]
}

/// The middle of some amounts.
fn middle(mut all: Vec<f64>) -> Option<f64> {
    let last = all.len().checked_sub(1)?;
    all.sort_by(f64::total_cmp);
    Some((all[last / 2] + all[last.div_ceil(2)]) / 2.)
}

/// What one of them has of a figure.
fn takes(item: &Item, figure: Figure) -> f64 {
    match figure {
        Figure::User => item.times.of_cause(Cause::User),
        Figure::Computer => item.times.of_cause(Cause::Computer),
        _ => item.times.all(),
    }
}

/// What a figure makes of some. An average of none is not known, and a wait is not where none of them recorded any of
/// its time.
fn made(figure: Figure, items: &[&Item]) -> Option<f64> {
    let all = items.iter().map(|item| takes(item, figure));
    match figure {
        Figure::Typical => middle(all.collect()),
        Figure::Average => (!items.is_empty()).then(|| all.sum::<f64>() / items.len() as f64),
        Figure::All => Some(all.sum()),
        Figure::User | Figure::Computer => {
            let is_known = items.is_empty() || items.iter().any(|item| item.times.recorded() > 0.);
            is_known.then(|| all.sum())
        }
    }
}

/// How much of the time of some was recorded.
fn recorded(items: &[&Item]) -> f64 {
    let all: f64 = items.iter().map(|item| item.times.all()).sum();
    let recorded: f64 = items.iter().map(|item| item.times.recorded()).sum();
    if all > 0. { recorded / all } else { 1. }
}

/// What a figure came to for some now, and for some before: a wait only where about as much of both was recorded.
fn compared(figure: Figure, now: &[&Item], was: Option<&[&Item]>) -> Compared {
    let waits = matches!(figure, Figure::User | Figure::Computer);
    let was = was.filter(|was| !waits || (recorded(now) - recorded(was)).abs() <= AS_MUCH);
    Compared {
        now: made(figure, now),
        was: was.and_then(|was| made(figure, was)),
    }
}

/// Those that recorded what their time went to: most of it, or any of it where none did that much. So nothing seems to
/// climb from nothing where the first records begin.
fn telling<'a>(items: &[&'a Item]) -> Vec<&'a Item> {
    let which = |tells: fn(&Times) -> bool| -> Vec<&Item> {
        let own = items.iter().filter(|item| tells(&item.times));
        own.copied().collect()
    };
    let most = which(Times::tells);
    match most.is_empty() {
        true => which(|times| times.recorded() > 0.),
        false => most,
    }
}

/// What a figure came to for some of them, by color, or none where there are none of them.
fn summed(figure: Figure, alone: Option<Group>, items: &[&Item]) -> Option<Sum> {
    let own = match alone {
        None | Some(Group::Unknown) => items.to_vec(),
        Some(_) => telling(items),
    };
    if own.is_empty() {
        return None;
    }
    let mut sum = Sum {
        count: own.len(),
        ..Sum::default()
    };
    if figure.has_causes() {
        let share = match figure {
            Figure::Average => own.len() as f64,
            _ => 1.,
        };
        for cause in Cause::ALL {
            let group = Group::of(cause);
            if alone.is_none_or(|alone| alone == group) {
                let all: f64 = own.iter().map(|item| item.times.of_cause(cause)).sum();
                sum.by[group as usize] += all / share;
            }
        }
        return Some(sum);
    }
    let group = match figure {
        Figure::Typical => Group::One,
        _ => Group::Hold,
    };
    sum.by[group as usize] = made(figure, &own)?;
    Some(sum)
}

/// The period cut into pieces, the one before it too where there is one.
fn pieces(period: &Period, now: Millis) -> (Unit, Vec<Piece>) {
    let unit = match period.days {
        1 => Unit::Hour,
        days if days <= 7 => Unit::Day,
        days if period::weeks_of(days) <= WEEKS => Unit::Week,
        _ => Unit::Month,
    };
    let cut = |of: &Period, before: bool| {
        let spans = period::spans(of, unit);
        let spans: Vec<Span> = match unit {
            Unit::Hour => spans
                .chunks(TOGETHER)
                .map(|some| Span {
                    from: some[0].from,
                    to: some[some.len() - 1].to,
                })
                .collect(),
            _ => spans,
        };
        let piece = move |span: Span| {
            let open = (span.from..span.to).contains(&now);
            // The whole name holds the one under the picture, which nobody would hear otherwise.
            let (mark, title) = match unit {
                Unit::Hour => {
                    let day = if before { "Yesterday" } else { "Today" };
                    let title = format!("{day}, {}", words::hours(span.from, span.to));
                    (format::time(span.from, Look::Hour).into(), title.into())
                }
                Unit::Day if open => {
                    let title = format!("Today, {}", format::time(span.from, Look::MonthDay));
                    ("Today".into(), title.into())
                }
                Unit::Day => {
                    let on = |look: Look| SharedString::from(format::time(span.from, look));
                    (on(Look::ShortWeekday), on(Look::WeekdayMonthDay))
                }
                _ => cost_words::called(span, unit, 7),
            };
            Piece {
                span,
                before,
                open,
                mark,
                title,
            }
        };
        spans.into_iter().map(piece).collect::<Vec<_>>()
    };
    let mut all = Vec::new();
    if let Some(before) = period.before {
        let before = Period {
            span: before,
            days: period.days,
            before: None,
        };
        all.extend(cut(&before, true));
    }
    all.extend(cut(period, false));
    (unit, all)
}

/// The moments a line goes through, each with the time that counts for it: the seven days up to the end of each
/// day, or the day up to each hour. So at the end of a week a line comes to what the week's column does. The last moment
/// is now, with today among its days. Of what `adds_up` it has all seven days up to it: a line would fall each morning.
fn moments(from: Millis, unit: Unit, now: Millis, adds_up: bool) -> Vec<(Millis, Span)> {
    let mut all = Vec::new();
    for at in 0.. {
        let end = match unit {
            Unit::Hour => from + at * HOUR,
            _ => clock::day_start(from, at),
        };
        let over = end < now;
        // What is going on counts up to now, and so does what another computer's clock has ahead.
        let (at, to) = match over {
            true => (end, end),
            false => (now, Millis::MAX),
        };
        let from = match (unit, over) {
            (Unit::Hour, _) => at - 24 * HOUR,
            (_, true) => clock::day_start(end, -7),
            (_, false) if adds_up => clock::same_time(now, -7),
            (_, false) => clock::day_start(now, -6),
        };
        all.push((at, Span { from, to }));
        if !over {
            break;
        }
    }
    all
}

/// Works out one part of the report after another.
struct Making<'a> {
    facts: &'a Facts,
    asked: &'a Asked,
    period: Period,
    pieces: &'a [Piece],
    /// Those that count for the figure, within what was chosen, then within the other of the two choices alone.
    items: Vec<&'a Item>,
    of_models: Vec<&'a Item>,
    of_projects: Vec<&'a Item>,
    /// Every reply within both.
    replies: Vec<&'a Item>,
}

/// The one model and project that were chosen, by their places. One that is gone has nothing.
fn chosen(facts: &Facts, only: &Only) -> [Option<usize>; 2] {
    let model = only.model.as_ref().map(|own| {
        let known = facts.models.iter().position(|model| model == own);
        known.unwrap_or(usize::MAX)
    });
    let project = only.project.as_ref().map(|own| {
        let known = facts
            .projects
            .iter()
            .position(|project| project.key == own.key);
        known.unwrap_or(usize::MAX)
    });
    [model, project]
}

/// What a figure is of, within a model and a project: an average of what each chat or reply of the user took, all
/// else of every reply.
fn counted(
    facts: &Facts,
    (figure, per): (Figure, Per),
    [model, project]: [Option<usize>; 2],
) -> Vec<&Item> {
    let all = match (figure.is_of_one(), per) {
        (true, Per::Chat) => facts.chats.iter(),
        _ => facts.replies.iter(),
    };
    let own = all.filter(|item| {
        (item.counts || !figure.is_of_one())
            && model.is_none_or(|own| item.model == own)
            && project.is_none_or(|own| item.project == Some(own))
    });
    own.collect()
}

impl<'a> Making<'a> {
    fn new(facts: &'a Facts, asked: &'a Asked, period: Period, pieces: &'a [Piece]) -> Self {
        let [model, project] = chosen(facts, &asked.only);
        let of = (asked.figure, asked.per);
        Self {
            items: counted(facts, of, [model, project]),
            of_models: counted(facts, of, [None, project]),
            of_projects: counted(facts, of, [model, None]),
            replies: counted(facts, (Figure::All, asked.per), [model, project]),
            facts,
            asked,
            period,
            pieces,
        }
    }

    /// All of this period, with what is still to come of it.
    fn now(&self) -> Span {
        Span {
            to: Millis::MAX,
            ..self.period.span
        }
    }

    /// The period before, beside which a figure stands. What adds up is beside as much of it as there is of this one by
    /// now, and so is all of Today. An average is beside that of all that the picture shows of it.
    fn before(&self, figure: Figure) -> Option<Span> {
        let before = self.period.before?;
        let whole = figure.is_of_one() && self.asked.range != Range::Today;
        let to = if whole {
            self.period.span.from
        } else {
            before.to
        };
        Some(Span { to, ..before })
    }

    fn picture(&self, unit: Unit, alone: Option<Group>) -> Picture {
        let figure = self.asked.figure;
        let sum = |span: Span| summed(figure, alone, within(&self.items, span));
        let from = self
            .pieces
            .first()
            .map_or(self.facts.now, |first| first.span.from);
        let mut runs: Vec<Vec<Moment>> = vec![Vec::new()];
        for (at, span) in moments(from, unit, self.facts.now, !figure.is_of_one()) {
            match (sum(span), runs.last_mut()) {
                (Some(sum), Some(run)) => run.push(Moment { at, sum }),
                (None, Some(run)) if !run.is_empty() => runs.push(Vec::new()),
                _ => {}
            }
        }
        runs.retain(|run| !run.is_empty());
        Picture {
            runs,
            pieces: self.pieces.iter().map(|piece| sum(piece.span)).collect(),
        }
    }

    fn tiles(&self) -> Vec<Tile> {
        let Asked { range, per, .. } = *self.asked;
        let only = chosen(self.facts, &self.asked.only);
        let tile = |figure: Figure| {
            let items = counted(self.facts, (figure, per), only);
            let before = self.before(figure).map(|span| within(&items, span));
            let Compared { now, was } = compared(figure, within(&items, self.now()), before);
            let less = (figure == Figure::Typical).then(|| match per {
                Per::Chat => "Half of the chats took less".to_owned(),
                Per::Reply => "Half of the replies took less".to_owned(),
            });
            let before = was
                .filter(|was| *was >= LEAST)
                .map(|was| format!("{} {}", words::brief(was), words::beside(range, figure)));
            Tile {
                figure,
                value: now,
                change: cost_words::change(now, was),
                title: less
                    .into_iter()
                    .chain(before)
                    .collect::<Vec<_>>()
                    .join("\n"),
            }
        };
        Figure::ALL.map(tile).into()
    }

    /// What each of some has, by `key`, and had: one that is gone made a difference too.
    fn listed<K: Copy + Eq + Hash + Ord>(
        &self,
        items: &[&Item],
        now: Span,
        was: Option<Span>,
        key: impl Fn(&Item) -> Option<K>,
    ) -> Vec<Row<K>> {
        let figure = self.asked.figure;
        let by = |span: Span| {
            let mut by: HashMap<K, Vec<&Item>> = HashMap::new();
            for item in within(items, span) {
                if let Some(key) = key(item) {
                    by.entry(key).or_default().push(item);
                }
            }
            by
        };
        let (own, before) = (by(now), was.map(by));
        // An average of none is beside nothing.
        if figure.is_of_one() && own.is_empty() {
            return Vec::new();
        }
        let whole = |own: &[&Item]| -> f64 { own.iter().map(|item| takes(item, figure)).sum() };
        let gone = before.iter().flat_map(HashMap::keys);
        let gone = gone.filter(|key| !own.contains_key(key));
        let mut rows: Vec<([f64; 2], Row<K>)> = Vec::new();
        for key in own.keys().chain(gone) {
            let is = own.get(key).map_or(&[][..], Vec::as_slice);
            let was = before.as_ref();
            let was = was.map(|was| was.get(key).map_or(&[][..], Vec::as_slice));
            let row = Row {
                of: *key,
                took: compared(figure, is, was),
                count: [is.len(), was.map_or(0, <[_]>::len)],
            };
            rows.push(([whole(is), was.map_or(0., whole)], row));
        }
        // Where nothing waited there is nothing to tell of.
        if matches!(figure, Figure::User | Figure::Computer) {
            let least = least(rows.iter().flat_map(|(took, _)| *took));
            rows.retain(|(took, _)| took.iter().any(|own| *own >= least));
        }
        // Those with the most time first, whatever one of them took.
        rows.sort_by(|(one, a), (other, b)| {
            let more = other[0].total_cmp(&one[0]);
            let more = more.then(other[1].total_cmp(&one[1]));
            more.then(a.of.cmp(&b.of))
        });
        rows.into_iter().map(|(_, row)| row).collect()
    }

    fn causes(&self, now: &[&Item], was: Option<&[&Item]>) -> Vec<Row<Cause>> {
        let figure = self.asked.figure;
        if !figure.has_causes() || figure.is_of_one() && now.is_empty() {
            return Vec::new();
        }
        let of = |items: &[&Item], cause: Cause| {
            let own = items.iter().map(|item| item.times.of_cause(cause));
            let sum: f64 = own.sum();
            match figure.is_of_one() {
                true => (!items.is_empty()).then(|| sum / items.len() as f64),
                false => Some(sum),
            }
        };
        let row = |cause: Cause| Row {
            of: cause,
            took: Compared {
                now: of(now, cause),
                was: was.and_then(|was| of(was, cause)),
            },
            count: [now.len(), was.map_or(0, <[_]>::len)],
        };
        let has = |row: &Row<Cause>| [row.took.now, row.took.was].into_iter().flatten();
        let mut rows: Vec<Row<Cause>> = Cause::ALL.map(row).into();
        let least = least(rows.iter().flat_map(has));
        rows.retain(|row| has(row).any(|own| own >= least));
        // What nobody recorded says nothing of why, and stands last.
        rows.sort_by(|one, other| {
            let unknown = |row: &Row<Cause>| row.of == Cause::Unknown;
            let far =
                |row: &Row<Cause>| row.took.change().or(row.took.now).unwrap_or_default().abs();
            unknown(one)
                .cmp(&unknown(other))
                .then(far(other).total_cmp(&far(one)))
        });
        rows
    }

    fn longest(&self, span: Span) -> Vec<(usize, f64)> {
        let mut by: HashMap<usize, f64> = HashMap::new();
        for reply in within(&self.replies, span) {
            *by.entry(reply.chat).or_default() += reply.times.all();
        }
        let mut all: Vec<(usize, f64)> = by.into_iter().collect();
        all.sort_by(|one, other| other.1.total_cmp(&one.1).then(one.0.cmp(&other.0)));
        all
    }

    fn took(&self, now: Span, was: Option<Span>) -> Took {
        let figure = self.asked.figure;
        let before = was.map(|was| within(&self.items, was));
        let alone = |group: Group| {
            let sum = |span: Span| {
                let own = summed(figure, Some(group), within(&self.items, span))?;
                Some(own.of(group))
            };
            Compared {
                now: sum(now),
                was: was.and_then(sum),
            }
        };
        Took {
            whole: compared(figure, within(&self.items, now), before),
            alone: match figure.has_causes() {
                true => Group::CAUSES.map(alone),
                false => Default::default(),
            },
        }
    }

    /// How much of it all each color had.
    fn shares(&self, items: &[&Item]) -> Vec<(Group, f64)> {
        if !self.asked.figure.has_causes() {
            return Vec::new();
        }
        let sum = summed(Figure::All, None, items).unwrap_or_default();
        let whole = sum.all().max(f64::MIN_POSITIVE);
        let shares = Group::CAUSES.map(|group| (group, sum.of(group) / whole));
        shares
            .into_iter()
            .filter(|(_, share)| *share > 0.)
            .collect()
    }

    /// What `now` was made of, beside `was`.
    fn side(&self, name: SharedString, against: String, now: Span, was: Option<Span>) -> Side {
        let own = within(&self.items, now);
        let before = was.map(|was| within(&self.items, was));
        Side {
            name,
            against: against.into(),
            took: self.took(now, was),
            shares: self.shares(own),
            causes: self.causes(own, before),
            models: self.listed(&self.of_models, now, was, |item| Some(item.model)),
            projects: self.listed(&self.of_projects, now, was, |item| item.project),
        }
    }

    /// As long a time right before the piece at `at`, which is the piece before it, if the replies go back before that.
    fn last(&self, at: usize, unit: Unit) -> Option<Span> {
        if let Some(before) = at.checked_sub(1) {
            return Some(self.pieces[before].span);
        }
        let Span { from: to, to: end } = self.pieces[at].span;
        let from = match unit {
            Unit::Hour => to - (end - to),
            Unit::Day => clock::day_start(to, -1),
            Unit::Week => clock::day_start(to, -7),
            Unit::Month => clock::month_start(clock::day_start(to, -1), 0),
        };
        (self.facts.first()? < to).then_some(Span { from, to })
    }

    /// What stands below the piece at `at`: it beside the one before it. What adds up is less for as long as its time
    /// goes on, so that is beside what there was by the same hour then.
    fn piece(&self, at: usize, unit: Unit) -> Side {
        let own = &self.pieces[at];
        let goes_on = own.open && !self.asked.figure.is_of_one();
        // What is still to come took no less than what was before it.
        let before = self.last(at, unit);
        let before = before.filter(|_| own.span.from <= self.facts.now);
        let before = before.map(|Span { from, to }| {
            let far = own.span.from - from;
            let days = (far as f64 / (24 * HOUR) as f64).round() as i64;
            let by_now = match unit {
                Unit::Hour => self.facts.now - far,
                _ => clock::same_time(self.facts.now, -days),
            };
            let to = if goes_on { to.min(by_now) } else { to };
            Span { from, to }
        });
        let by_now = if goes_on { ", by this time" } else { "" };
        let against = match before {
            Some(_) => format!("against {} before{by_now}", words::one(unit)),
            None => String::new(),
        };
        self.side(own.title.clone(), against, own.span, before)
    }

    /// What stands below all of them: the period beside the one before it. Where the replies do not go back so far the
    /// difference is that of the last piece that has any.
    fn rest(&self, unit: Unit) -> Side {
        let Asked { range, figure, .. } = *self.asked;
        let against = format!("against {}", words::beside(range, figure));
        let before = self.before(figure);
        let all = self.side(words::period(range).into(), against, self.now(), before);
        if before.is_some() {
            return all;
        }
        let has_any = |piece: &Piece| !within(&self.items, piece.span).is_empty();
        let last = self.pieces.len().saturating_sub(1);
        let last = self.pieces.iter().rposition(has_any).unwrap_or(last);
        Side {
            shares: all.shares,
            ..self.piece(last, unit)
        }
    }
}

impl Report {
    pub fn new(facts: &Facts, asked: &Asked) -> Self {
        let period = period::period_since(asked.range, facts.first(), facts.now);
        let (unit, pieces) = pieces(&period, facts.now);
        let making = Making::new(facts, asked, period, &pieces);
        let whole = making.picture(unit, None);
        let alone = match asked.figure.has_causes() {
            true => Group::CAUSES
                .map(|group| making.picture(unit, Some(group)))
                .into(),
            false => Vec::new(),
        };
        let lit = (0..pieces.len()).map(|at| making.piece(at, unit)).collect();
        let (rest, tiles) = (making.rest(unit), making.tiles());
        let spans = pieces.iter().map(|piece| piece.span);
        let longest = spans.chain([making.now()]).map(|span| making.longest(span));
        let longest = longest.collect();
        Self {
            asked: asked.clone(),
            unit,
            turn: period.before.map(|_| period.span.from),
            whole,
            alone,
            period: making.took(making.now(), making.before(asked.figure)),
            lit,
            rest,
            longest,
            tiles,
            has_any: !facts.replies.is_empty(),
            pieces,
        }
    }

    /// The figure over the time, or one color of it.
    pub fn picture(&self, alone: Option<Group>) -> &Picture {
        let own = alone.and_then(|group| self.alone.get(group as usize));
        own.unwrap_or(&self.whole)
    }

    /// Where the piece that begins at `lit` stands, if it still does.
    pub fn lit(&self, lit: Option<Millis>) -> Option<usize> {
        let mut pieces = self.pieces.iter();
        pieces.position(|piece| Some(piece.span.from) == lit)
    }

    /// What stands below the picture while that piece is lit, or none.
    pub fn side(&self, lit: Option<usize>) -> &Side {
        lit.and_then(|at| self.lit.get(at)).unwrap_or(&self.rest)
    }

    /// The chats that took longest in that piece, or in all of them.
    pub fn longest(&self, lit: Option<usize>) -> &[(usize, f64)] {
        let own = self.longest.get(lit.unwrap_or(self.pieces.len()));
        own.map_or(&[], Vec::as_slice)
    }

    /// Whether it has the picture of `other`, whatever else either tells.
    pub fn has_picture_of(&self, other: &Self) -> bool {
        self.asked == other.asked
            && (self.turn, self.period) == (other.turn, other.period)
            && self.pieces == other.pieces
            && (&self.whole, &self.alone) == (&other.whole, &other.alone)
    }

    /// Whether the same as in `other` stands below the picture.
    pub fn has_sides_of(&self, other: &Self) -> bool {
        self.asked == other.asked && (&self.lit, &self.rest) == (&other.lit, &other.rest)
    }
}
