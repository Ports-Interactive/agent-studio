//! What of the report's amounts is shown and how it is cut: the period the reader chose, the
//! account and model, columns by hour, day, week or month, and the hours of the week
//! (src/lib/cost-report.ts).
use super::{
    clock::{self, HOUR},
    facts::{Fact, Facts, Tally},
};
use crate::format::Millis;
use gpui_kit::SharedString;
use std::collections::{BTreeMap, HashMap};

/// How far back the report goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Range {
    Today,
    #[default]
    Week,
    Month,
    Quarter,
    All,
}

impl Range {
    pub const ALL: [Self; 5] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::All,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "7 days",
            Self::Month => "4 weeks",
            Self::Quarter => "12 weeks",
            Self::All => "All",
        }
    }

    /// What it is compared with.
    pub fn before(self) -> &'static str {
        match self {
            Self::Today => "yesterday by this time",
            Self::Week => "the 7 days before",
            Self::Month => "the 4 weeks before",
            Self::Quarter => "the 12 weeks before",
            Self::All => "",
        }
    }

    fn days(self) -> Option<i64> {
        match self {
            Self::Today => Some(1),
            Self::Week => Some(7),
            Self::Month => Some(28),
            Self::Quarter => Some(84),
            Self::All => None,
        }
    }
}

/// From one moment up to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: Millis,
    pub to: Millis,
}

impl Span {
    pub const EVER: Self = Self {
        from: 0,
        to: Millis::MAX,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    pub span: Span,
    /// Whole days of the reader's clock, today's included.
    pub days: i64,
    /// As many days before it, up to the same time of day, where the replies go back that far.
    pub before: Option<Span>,
}

/// The days a range covers: today and those before it, whole weeks so weekdays compare
/// (`costPeriod`).
pub fn period(range: Range, facts: &Facts, now: Millis) -> Period {
    period_since(range, facts.facts.first().map(|fact| fact.at), now)
}

/// The same for replies of which the first was at `first`.
pub fn period_since(range: Range, first: Option<Millis>, now: Millis) -> Period {
    let first = first.unwrap_or(now);
    let ever = || {
        let past = clock::day_start(now, 0) - clock::day_start(first, 0);
        ((past as f64 / 86_400_000.).round() as i64 + 1).max(1)
    };
    let days = range.days().unwrap_or_else(ever);
    let from = clock::day_start(now, 1 - days);
    let earlier = clock::day_start(from, -days);
    let reaches = range.days().is_some() && clock::day_start(first, 0) <= earlier;
    Period {
        span: Span { from, to: now },
        days,
        before: reaches.then(|| Span {
            from: earlier,
            // The same moment that many days ago, whatever the clock did between.
            to: clock::same_time(now, -days),
        }),
    }
}

/// The accounts or the models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Split {
    #[default]
    Account,
    Model,
}

impl Split {
    pub const BOTH: [Self; 2] = [Self::Account, Self::Model];

    pub fn of(self, fact: &Fact) -> &SharedString {
        match self {
            Self::Account => &fact.account,
            Self::Model => &fact.model,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Model => "model",
        }
    }
}

/// The one account or model everything else is about; none for all of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub account: Option<SharedString>,
    pub model: Option<SharedString>,
}

impl Filter {
    pub fn get(&self, split: Split) -> Option<&SharedString> {
        match split {
            Split::Account => self.account.as_ref(),
            Split::Model => self.model.as_ref(),
        }
    }

    /// The same without what it asks of `split`.
    pub fn without(&self, split: Split) -> Self {
        let mut other = self.clone();
        match split {
            Split::Account => other.account = None,
            Split::Model => other.model = None,
        }
        other
    }

    fn passes(&self, account: &SharedString, model: &SharedString) -> bool {
        self.account.as_ref().is_none_or(|own| own == account)
            && self.model.as_ref().is_none_or(|own| own == model)
    }
}

/// The amounts of a span an account and a model leave (`inPeriod`). They are in the order of time.
pub fn within<'a>(facts: &'a Facts, span: Span, filter: &Filter) -> Vec<&'a Fact> {
    let from = facts.facts.partition_point(|fact| fact.at < span.from);
    let shown = facts.facts[from..]
        .iter()
        .take_while(|fact| fact.at < span.to);
    shown
        .filter(|fact| filter.passes(&fact.account, &fact.model))
        .collect()
}

/// How many replies of a period are missing from its costs: still running, or never told one
/// (`uncountedReplies`).
pub fn uncounted(facts: &Facts, span: Span, filter: &Filter) -> (usize, usize) {
    let missing = facts.uncounted.iter().filter(|reply| {
        reply.to >= span.from && reply.from < span.to && filter.passes(&reply.account, &reply.model)
    });
    let (running, unpriced): (Vec<_>, Vec<_>) = missing.partition(|reply| reply.running);
    (running.len(), unpriced.len())
}

/// Since when replies record the time they worked, when some of these amounts are older, which an
/// hour's price leaves out (`timedSince`); `Millis::MAX` where none ever did.
pub fn timed_since(facts: &Facts, shown: &[&Fact]) -> Option<Millis> {
    let mut timed = facts.facts.iter().filter(|fact| fact.tally.hours > 0.);
    let since = timed.next().map_or(Millis::MAX, |fact| fact.at);
    let older = |fact: &&&Fact| fact.tally.usd > 0. && fact.at < since;
    shown.iter().find(older).map(|_| since)
}

/// How much of its hour an amount counts for in a period that ends at `until`.
fn part_until(fact: &Fact, until: Millis) -> f64 {
    (until.saturating_sub(fact.at) as f64 / HOUR as f64).clamp(0., 1.)
}

pub fn tally<'a>(facts: impl IntoIterator<Item = &'a Fact>, limits: usize, until: Millis) -> Tally {
    let mut tally = Tally::empty(limits);
    for fact in facts {
        tally.add(&fact.tally, part_until(fact, until));
    }
    tally
}

/// Amounts by account or by model.
pub type Tallies = BTreeMap<SharedString, Tally>;

pub fn tally_by(facts: &[&Fact], limits: usize, split: Split, until: Millis) -> Tallies {
    let mut tallies = Tallies::new();
    for fact in facts {
        let tally = tallies.entry(split.of(fact).clone());
        let tally = tally.or_insert_with(|| Tally::empty(limits));
        tally.add(&fact.tally, part_until(fact, until));
    }
    tallies
}

/// What a column of a chart over time stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Hour,
    Day,
    Week,
    Month,
}

impl Unit {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Bucket<'a> {
    pub span: Span,
    pub facts: Vec<&'a Fact>,
}

/// How many weeks hold so many days.
pub fn weeks_of(days: i64) -> i64 {
    days.unsigned_abs().div_ceil(7) as i64
}

/// A period cut into pieces of a unit, one after another: weeks end as it does.
pub fn spans(period: &Period, unit: Unit) -> Vec<Span> {
    let Span { from, to } = period.span;
    let days = period.days;
    let mut starts: Vec<Millis> = Vec::new();
    match unit {
        Unit::Hour => {
            let end = clock::day_start(from, 1);
            starts.extend((from..end).step_by(HOUR as usize));
            starts.push(end);
        }
        Unit::Day => starts.extend((0..=days).map(|day| clock::day_start(from, day))),
        Unit::Week => {
            let weeks = (0..=weeks_of(days)).rev();
            starts.extend(weeks.map(|week| clock::day_start(to, 1 - 7 * week)));
        }
        Unit::Month => {
            let mut month = 0;
            while starts.last().is_none_or(|start| *start <= to) {
                starts.push(clock::month_start(from, month));
                month += 1;
            }
        }
    }
    let spans = starts.windows(2).map(|pair| Span {
        from: pair[0],
        to: pair[1],
    });
    spans.collect()
}

/// A period cut into columns: a day's hours, days while they fit in `room` columns, else weeks that
/// end today, else months (`costBuckets`).
pub fn buckets<'a>(facts: &[&'a Fact], period: &Period, room: i64) -> (Unit, Vec<Bucket<'a>>) {
    let unit = match period.days {
        1 => Unit::Hour,
        days if days <= room.max(7) => Unit::Day,
        days if weeks_of(days) <= room.max(1) => Unit::Week,
        _ => Unit::Month,
    };
    let bucket = |span: Span| {
        let from = facts.partition_point(|fact| fact.at < span.from);
        let to = facts.partition_point(|fact| fact.at < span.to);
        Bucket {
            facts: facts[from..to].to_vec(),
            span,
        }
    };
    (unit, spans(period, unit).into_iter().map(bucket).collect())
}

/// Something of each hour of the week by day, Monday first, of each hour of the day, and of each
/// day.
#[derive(Clone, Debug, PartialEq)]
pub struct Hours<T> {
    pub cells: Vec<Vec<T>>,
    pub hours: Vec<T>,
    pub weekdays: Vec<T>,
}

impl<T> Hours<T> {
    fn of(facts: &[&Fact], empty: impl Fn() -> T, add: impl Fn(&mut T, &Fact)) -> Self {
        let row = |count: usize| (0..count).map(|_| empty()).collect::<Vec<T>>();
        let mut found = Self {
            cells: (0..7).map(|_| row(24)).collect(),
            hours: row(24),
            weekdays: row(7),
        };
        for fact in facts {
            let (hour, weekday) = clock::place_in_week(fact.at);
            add(&mut found.cells[weekday][hour], fact);
            add(&mut found.hours[hour], fact);
            add(&mut found.weekdays[weekday], fact);
        }
        found
    }

    pub fn map<U>(&self, to: impl Fn(&T) -> U) -> Hours<U> {
        Hours {
            cells: self
                .cells
                .iter()
                .map(|day| day.iter().map(&to).collect())
                .collect(),
            hours: self.hours.iter().map(&to).collect(),
            weekdays: self.weekdays.iter().map(&to).collect(),
        }
    }
}

/// Amounts by day of the week and hour of the day (`costHours`).
pub fn hours(facts: &[&Fact], limits: usize) -> Hours<Tally> {
    Hours::of(
        facts,
        || Tally::empty(limits),
        |tally, fact| tally.add(&fact.tally, 1.),
    )
}

/// Points of normal use that every hour is read with beside its own, so that one with little behind
/// it stays near normal: hours read from half of the user's days told the other half best with
/// about as many.
const NORMAL_POINTS: f64 = 100.;

/// How much more or less of a limit each hour took than normal, in percent (`hoursAgainstNormal`).
/// Normal is what the same account and model took for their dollars over all of these amounts. An
/// hour's plain points for $100 mostly tell who worked then and with what; beside normal, only the
/// hour is left. None when one account and one model did it all, whose points for $100 already
/// compare.
pub fn against_normal(facts: &[&Fact], limit: usize) -> Option<Hours<Option<f64>>> {
    let pair = |fact: &Fact| (fact.account.clone(), fact.model.clone());
    let mut used: HashMap<(SharedString, SharedString), (f64, f64)> = HashMap::new();
    for fact in facts {
        let points = fact.tally.limits[limit];
        if points.usd > 0. {
            let (paid, usd) = used.entry(pair(fact)).or_default();
            *paid += points.paid;
            *usd += points.usd;
        }
    }
    if used.len() < 2 {
        return None;
    }
    let taken = Hours::of(
        facts,
        || (0., 0.),
        |(took, normal), fact| {
            let points = fact.tally.limits[limit];
            if points.usd > 0. {
                let (paid, usd) = used[&pair(fact)];
                *took += points.paid;
                *normal += points.usd * paid / usd;
            }
        },
    );
    Some(taken.map(|(took, normal)| {
        let against = 100. * ((took + NORMAL_POINTS) / (normal + NORMAL_POINTS) - 1.);
        (*normal >= super::rows::RATE_POINTS).then_some(against)
    }))
}
