//! What the cost report shows of its amounts for the choices made (CostReport.svelte): its tiles,
//! columns, lists and hours, worked out once for each of them, so that what the pointer does over
//! them costs little.
use super::{
    choices::Choices,
    clock,
    colors::{Tint, Tints, of_accounts, of_models},
    facts::{Fact, Facts, Tally},
    period::{
        Bucket, Filter, Hours, Period, Range, Span, Split, Tallies, Unit, against_normal, buckets,
        hours, period, tally, tally_by, timed_since, uncounted, within,
    },
    rows::{Measure, Row, Series, full_limit, parts, rate_note, rows, top, value},
    words,
};
use crate::{
    format::Millis,
    model::{
        Provider,
        settings::{AccountColor, Fleet, Settings},
    },
    usage::{estimate::AccountKeys, state::Costs, words::counted},
};
use gpui_kit::SharedString;
use std::{collections::HashSet, sync::Arc};

const EVER: Millis = Millis::MAX;

/// How amounts are written: of what, or how far an hour is from normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Says {
    Amount(Measure),
    Normal,
}

impl Says {
    pub fn whole(self, value: Option<f64>) -> String {
        match self {
            Self::Amount(measure) => words::amount(value, measure),
            Self::Normal => words::normal(value),
        }
    }

    /// Where there is little room, as on an axis.
    pub fn short(self, value: Option<f64>) -> String {
        match self {
            Self::Amount(measure) => words::mark(value, measure),
            Self::Normal => words::normal_mark(value),
        }
    }
}

/// One series' part of what a tip tells of.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub name: SharedString,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    /// Its name under it, where there is room, and whole.
    pub mark: SharedString,
    pub title: SharedString,
    /// None when too little is behind it to tell.
    pub total: Option<f64>,
    /// What each series had of it, in their order; empty where one has it all.
    pub parts: Vec<f64>,
    /// Other words for it: what a rate was read from.
    pub note: Option<String>,
}

/// Columns side by side from one baseline (CostColumns.svelte).
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub label: String,
    pub columns: Vec<Column>,
    pub series: Vec<Series>,
    pub says: Says,
    pub height: f32,
    /// Whether the columns carry their amounts where they fit.
    pub labelled: bool,
    /// The first column keeps its name when there is no room for all, in place of the last.
    pub from_start: bool,
    /// What the baseline is called where amounts go both ways from it.
    pub middle: Option<&'static str>,
}

/// The hours of the week (CostHeatmap.svelte).
#[derive(Clone, Debug, PartialEq)]
pub struct Heat {
    pub label: String,
    /// Seven days of 24 hours; none where too little is behind an hour to tell.
    pub cells: Vec<Vec<Option<f64>>>,
    pub days: Vec<Option<f64>>,
    pub notes: Vec<Vec<Option<String>>>,
    pub says: Says,
    /// The amount of the palest hour: nothing, or the lowest of a rate.
    pub from: f64,
    /// Whether amounts go both ways, so that nothing is an amount too and the middle of them.
    pub both: bool,
}

/// What the amounts of the report can be of.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// The limit it is of; none for dollars.
    pub limit: Option<SharedString>,
    pub name: String,
    pub value: String,
    pub unit: &'static str,
    pub change: String,
    pub title: Option<String>,
    pub chosen: bool,
}

/// The accounts and models by name and color.
#[derive(Clone, Debug, Default)]
pub struct Names {
    /// The connected accounts, by key, as the workspace has them.
    connected: Vec<(SharedString, SharedString, Provider)>,
    /// Names that accounts of two agents share, where no mark shows the agent.
    shared: HashSet<String>,
    accounts: Tints,
    models: Tints,
}

impl Names {
    fn new(facts: &Facts, fleet: &Fleet, colors: &[AccountColor]) -> Self {
        let keys = AccountKeys::new(fleet);
        let mut connected: Vec<(SharedString, SharedString, Provider)> = Vec::new();
        for connection in &fleet.connections {
            let Some(owner) = fleet.account(&connection.account_id) else {
                continue;
            };
            let account = keys.of(Some(&connection.id), owner.provider, None);
            match connected.iter_mut().find(|(key, ..)| *key == account.key) {
                Some(known) => known.1 = account.name,
                None => connected.push((account.key, account.name, owner.provider)),
            }
        }
        let mut names = Self {
            connected,
            shared: HashSet::new(),
            accounts: of_accounts(facts, fleet, colors),
            models: of_models(facts),
        };
        let used = facts.accounts.iter().map(|account| &account.key);
        let known = names.connected.iter().map(|(key, ..)| key);
        let mut keys: Vec<&SharedString> = Vec::new();
        for key in used.chain(known) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut shared: HashSet<String> = HashSet::new();
        for key in keys {
            let name = names.account(facts, key).trim().to_lowercase();
            if !seen.insert(name.clone()) {
                shared.insert(name);
            }
        }
        names.shared = shared;
        names
    }

    fn connection(&self, key: &str) -> Option<&(SharedString, SharedString, Provider)> {
        self.connected.iter().find(|(known, ..)| known == key)
    }

    pub fn agent(&self, facts: &Facts, key: &str) -> Option<Provider> {
        let used = facts.account(key).map(|account| account.provider);
        used.or_else(|| self.connection(key).map(|(.., provider)| *provider))
    }

    /// An account by its name alone.
    pub fn account(&self, facts: &Facts, key: &str) -> SharedString {
        let used = facts.account(key).map(|account| &account.name);
        let known = self.connection(key).map(|(_, name, _)| name);
        let mut named = used.into_iter().chain(known);
        if let Some(name) = named.find(|name| !name.is_empty()) {
            return name.clone();
        }
        let agent = self.agent(facts, key).map_or("Unknown", Provider::name);
        format!("{agent} CLI login").into()
    }

    /// An account or a model, with whose the account is where another agent has one of its name.
    pub fn of(&self, facts: &Facts, split: Split, key: &SharedString) -> SharedString {
        if split == Split::Model {
            return key.clone();
        }
        let name = self.account(facts, key);
        let shared = self.shared.contains(&name.trim().to_lowercase());
        match self.agent(facts, key).filter(|_| shared) {
            Some(agent) => format!("{name} ({})", agent.name()).into(),
            None => name,
        }
    }

    pub fn color(&self, split: Split, key: &str) -> Tint {
        let tints = match split {
            Split::Account => &self.accounts,
            Split::Model => &self.models,
        };
        tints.get(key).copied().unwrap_or(Tint::REST)
    }
}

/// The report as it shows.
pub struct View {
    costs: Arc<Costs>,
    pub choices: Choices,
    pub measure: Measure,
    pub names: Names,
    pub tiles: Vec<Tile>,
    pub unit: Unit,
    pub time: Chart,
    pub accounts: Vec<Row>,
    pub models: Vec<Row>,
    /// By the hours of the day and of the week, for more than a day.
    pub hours: Option<(Chart, Heat)>,
    /// What each of those hours was made of (`Making::lines`).
    lines: Vec<Vec<Vec<Line>>>,
    /// What the costs leave out.
    pub missing: String,
    /// Since when the hours worked are known, where some shown are older.
    pub since: Option<Millis>,
}

fn rate_name(measure: Measure) -> &'static str {
    match measure {
        Measure::Cost => "Per hour worked",
        Measure::Limit(_) => "Per $100",
    }
}

fn rate_unit(measure: Measure) -> &'static str {
    match measure {
        Measure::Cost => "per hour",
        Measure::Limit(_) => "per $100",
    }
}

fn measure_name(facts: &Facts, measure: Measure) -> String {
    match measure {
        Measure::Cost => "Estimated cost".into(),
        Measure::Limit(at) => format!("{} limit", facts.limits[at]),
    }
}

/// Works out one part of the report after another.
struct Making<'a> {
    facts: &'a Facts,
    choices: &'a Choices,
    names: &'a Names,
    measure: Measure,
    period: Period,
    limits: usize,
    shown: &'a [&'a Fact],
}

impl Making<'_> {
    fn amount(&self, tally: &Tally) -> Option<f64> {
        value(tally, self.measure, self.choices.rate)
    }

    fn sum(&self, facts: &[&Fact], until: Millis) -> Tally {
        tally(facts.iter().copied(), self.limits, until)
    }

    fn note(&self, value: Option<f64>, tally: &Tally) -> Option<String> {
        let tells = self.choices.rate && value.is_some();
        tells.then(|| rate_note(tally, self.measure))
    }

    /// The accounts or models with the most of some amounts, and the rest of them together.
    fn series(&self, split: Split, some: &[&Fact], most: usize) -> Vec<Series> {
        let tallies = tally_by(some, self.limits, split, EVER);
        let (keys, rest) = top(&tallies, self.measure, most);
        let named = keys.into_iter().map(|key| Series {
            name: self.names.of(self.facts, split, &key),
            color: self.names.color(split, &key),
            key: Some(key),
        });
        let rest = rest.then(|| Series {
            key: None,
            name: "Other".into(),
            color: Tint::REST,
        });
        named.chain(rest).collect()
    }

    fn tiles(&self) -> Vec<Tile> {
        let Self {
            facts,
            choices,
            period,
            limits,
            ..
        } = self;
        let none = Filter::default();
        let whole = self.sum(&within(facts, period.span, &none), EVER);
        let total = self.sum(self.shown, EVER);
        let earlier = period.before.map(|before| {
            let facts = within(facts, before, &choices.filter);
            self.sum(&facts, before.to)
        });
        let ever = self.sum(&within(facts, Span::EVER, &choices.filter), EVER);
        let measures = (0..*limits).map(Measure::Limit);
        let measures = std::iter::once(Measure::Cost).chain(measures);
        let used = |tally: &Tally, measure| value(tally, measure, false).unwrap_or(0.) != 0.;
        let shown = measures.filter(|of| *of == self.measure || used(&whole, *of));
        let tile = |of: Measure| {
            let now = value(&total, of, choices.rate);
            let was = earlier
                .as_ref()
                .and_then(|earlier| value(earlier, of, choices.rate));
            let unit = if choices.rate { rate_unit(of) } else { "" };
            let title = was.filter(|was| *was != 0.).map(|was| {
                let said = [&*words::amount(Some(was), of), unit, choices.range.before()];
                let said = said.into_iter().filter(|part| !part.is_empty());
                said.collect::<Vec<_>>().join(" ")
            });
            Tile {
                limit: match of {
                    Measure::Cost => None,
                    Measure::Limit(at) => Some(facts.limits[at].clone()),
                },
                name: measure_name(facts, of),
                // A limit the chosen account or model never used is none of theirs.
                value: words::amount(now.filter(|_| used(&ever, of)), of),
                unit: if now.is_some() { unit } else { "" },
                change: words::change(now, was),
                title,
                chosen: of == self.measure,
            }
        };
        shown.map(tile).collect()
    }

    fn time(&self, shown_name: &str, room: i64, now: Millis) -> (Unit, Chart) {
        let split = self.choices.parts().filter(|_| !self.choices.rate);
        let parted = split.map(|split| (split, self.series(split, self.shown, usize::MAX)));
        let parted = parted.filter(|(_, series)| series.len() > 1);
        let (unit, cut) = buckets(self.shown, &self.period, room);
        let count = cut.len();
        let column = |bucket: &Bucket| {
            let (mark, title) = words::named(bucket, unit, count);
            let today = unit == Unit::Day && bucket.span.from <= now && now < bucket.span.to;
            let tally = self.sum(&bucket.facts, EVER);
            let total = self.amount(&tally);
            let of_each = parted.as_ref().map(|(split, series)| {
                parts(&bucket.facts, self.limits, self.measure, *split, series)
            });
            Column {
                mark: if today { "Today".into() } else { mark },
                title,
                total,
                parts: of_each.unwrap_or_default(),
                note: self.note(total, &tally),
            }
        };
        let columns = cut.iter().map(column).collect();
        let one = || {
            vec![Series {
                key: Some("one".into()),
                name: shown_name.to_owned().into(),
                color: Tint::ONE,
            }]
        };
        let chart = Chart {
            label: format!("{shown_name} by {}", unit.name()),
            columns,
            series: parted.map_or_else(one, |(_, series)| series),
            says: Says::Amount(self.measure),
            height: 190.,
            labelled: true,
            from_start: unit == Unit::Hour,
            middle: None,
        };
        (unit, chart)
    }

    /// The accounts or the models, each within the other's choice, `always` ones listed whatever
    /// they used.
    fn list(&self, split: Split, always: &[SharedString]) -> Vec<Row> {
        let filter = self.choices.filter.without(split);
        let by = |span: Span, until: Millis| -> Tallies {
            tally_by(
                &within(self.facts, span, &filter),
                self.limits,
                split,
                until,
            )
        };
        let before = self.period.before.map(|before| by(before, before.to));
        rows(
            &by(self.period.span, EVER),
            before.as_ref(),
            self.limits,
            (self.measure, self.choices.rate),
            always,
        )
    }

    fn accounts(&self) -> Vec<Row> {
        // A connected account that spent nothing is listed too, where it has the limit shown.
        let all: Vec<&Fact> = self.facts.facts.iter().collect();
        let ever = tally_by(&all, self.limits, Split::Account, EVER);
        let has = |key: &SharedString| match self.measure {
            Measure::Cost => true,
            Measure::Limit(at) => ever.get(key).is_some_and(|tally| tally.limits[at].all > 0.),
        };
        let connected = self.names.connected.iter().map(|(key, ..)| key);
        let listed = connected.filter(|key| has(key));
        let always: Vec<SharedString> = listed
            .chain(&self.choices.filter.account)
            .cloned()
            .collect();
        self.list(Split::Account, &always)
    }

    fn hours(&self, shown_name: &str) -> (Chart, Heat) {
        // Points for $100 are told against normal there: plain, they would mostly say which account
        // and model worked at that hour.
        let normal = match self.measure {
            Measure::Limit(at) if self.choices.rate => against_normal(self.shown, at),
            _ => None,
        };
        let is_normal = normal.is_some();
        let tallies = hours(self.shown, self.limits);
        let amounts: Hours<Option<f64>> =
            normal.unwrap_or_else(|| tallies.map(|tally| self.amount(tally)));
        let named = match is_normal {
            true => format!("{shown_name}, compared with normal,"),
            false => shown_name.to_owned(),
        };
        let says = match is_normal {
            true => Says::Normal,
            false => Says::Amount(self.measure),
        };
        let columns = amounts.hours.iter().zip(&tallies.hours).enumerate();
        let columns = columns.map(|(hour, (total, tally))| Column {
            mark: words::hour_label(hour).into(),
            title: words::hour_span(hour).into(),
            total: *total,
            parts: Vec::new(),
            note: self.note(*total, tally),
        });
        let chart = Chart {
            label: format!("{named} by hour of the day"),
            columns: columns.collect(),
            series: vec![Series {
                key: Some("one".into()),
                name: shown_name.to_owned().into(),
                color: Tint::ONE,
            }],
            says,
            height: 110.,
            labelled: false,
            from_start: true,
            middle: is_normal.then_some("Normal"),
        };
        let notes = amounts
            .cells
            .iter()
            .zip(&tallies.cells)
            .map(|(values, tallies)| {
                let pairs = values.iter().zip(tallies);
                pairs
                    .map(|(value, tally)| self.note(*value, tally))
                    .collect()
            });
        let lowest = amounts.cells.iter().flatten().flatten().copied();
        let lowest = lowest.fold(f64::INFINITY, f64::min);
        let heat = Heat {
            label: format!("{named} by day of the week and hour"),
            notes: notes.collect(),
            days: amounts.weekdays.clone(),
            says,
            from: if self.choices.rate && lowest.is_finite() {
                lowest
            } else {
                0.
            },
            both: is_normal,
            cells: amounts.cells,
        };
        (chart, heat)
    }

    /// What each hour of the seven days was made of, then each hour of all of them; nothing of a rate,
    /// nor once both an account and a model are chosen.
    fn lines(&self) -> Vec<Vec<Vec<Line>>> {
        let Some(split) = self.choices.parts().filter(|_| !self.choices.rate) else {
            return Vec::new();
        };
        let mut hours: Vec<Vec<Vec<&Fact>>> = vec![vec![Vec::new(); 24]; 8];
        for fact in self.shown {
            let (hour, weekday) = clock::place_in_week(fact.at);
            hours[weekday][hour].push(fact);
            hours[7][hour].push(fact);
        }
        let made = |some: &Vec<&Fact>| -> Vec<Line> {
            let series = self.series(split, some, 6);
            let amounts = parts(some, self.limits, self.measure, split, &series);
            let lines = series.into_iter().zip(amounts).map(|(series, amount)| Line {
                name: series.name,
                value: words::amount(Some(amount), self.measure),
            });
            lines.collect()
        };
        let days = hours.iter().map(|day| day.iter().map(made).collect());
        days.collect()
    }

    fn missing(&self) -> String {
        if self.measure != Measure::Cost {
            return String::new();
        }
        let filter = &self.choices.filter;
        let (running, unpriced) = uncounted(self.facts, self.period.span, filter);
        let replies = |count: usize, what: &str| {
            (count > 0).then(|| format!("{} {what}", counted(count, "reply", "replies")))
        };
        let missing = [
            replies(running, "still running"),
            replies(unpriced, "without a cost"),
        ];
        let missing: Vec<String> = missing.into_iter().flatten().collect();
        missing.join(" · ")
    }
}

/// What the report is worked out from: what replies cost, what the reader chose, the room for its
/// columns over time, and the accounts with their colors.
#[derive(Clone)]
pub struct Given {
    costs: Arc<Costs>,
    choices: Choices,
    room: i64,
    fleet: Fleet,
    colors: Vec<AccountColor>,
}

impl Given {
    pub fn new(costs: &Arc<Costs>, choices: &Choices, room: i64, settings: &Settings) -> Self {
        Self {
            costs: costs.clone(),
            choices: choices.clone(),
            room,
            fleet: settings.fleet.clone(),
            colors: settings.account_colors.clone(),
        }
    }

    /// Whether it is the same as `new` would make it.
    pub fn is(
        &self,
        costs: &Arc<Costs>,
        choices: &Choices,
        room: i64,
        settings: &Settings,
    ) -> bool {
        Arc::ptr_eq(&self.costs, costs)
            && self.choices == *choices
            && self.room == room
            && self.fleet == settings.fleet
            && self.colors == settings.account_colors
    }
}

impl View {
    /// The report of what is given. It takes a while over months of replies.
    pub fn new(given: Given) -> Self {
        let Given {
            costs,
            choices,
            room,
            fleet,
            colors,
        } = given;
        let facts = &costs.facts;
        let measure = choices.measure(facts);
        let names = Names::new(facts, &fleet, &colors);
        let period = period(choices.range, facts, costs.now);
        let shown = within(facts, period.span, &choices.filter);
        let making = Making {
            facts,
            choices: &choices,
            names: &names,
            measure,
            period,
            limits: facts.limits.len(),
            shown: &shown,
        };
        let name = measure_name(facts, measure);
        let shown_name = match choices.rate {
            true => format!("{name} {}", rate_name(measure).to_lowercase()),
            false => name,
        };
        let (unit, time) = making.time(&shown_name, room, costs.now);
        let by_hour = choices.rate && measure == Measure::Cost;
        let model = choices.filter.model.iter().cloned().collect::<Vec<_>>();
        Self {
            measure,
            tiles: making.tiles(),
            unit,
            time,
            accounts: making.accounts(),
            models: making.list(Split::Model, &model),
            hours: (choices.range != Range::Today).then(|| making.hours(&shown_name)),
            lines: match choices.range {
                Range::Today => Vec::new(),
                _ => making.lines(),
            },
            missing: making.missing(),
            since: by_hour.then(|| timed_since(facts, &shown)).flatten(),
            names,
            choices,
            costs,
        }
    }

    pub fn facts(&self) -> &Facts {
        &self.costs.facts
    }

    pub fn list(&self, split: Split) -> &[Row] {
        match split {
            Split::Account => &self.accounts,
            Split::Model => &self.models,
        }
    }

    pub fn rate_name(&self) -> &'static str {
        rate_name(self.measure)
    }

    pub fn measure_name(&self) -> String {
        measure_name(self.facts(), self.measure)
    }

    /// Beside a list's amounts, each one's share of them all; beside a rate, what it was read from.
    pub fn aside(&self, row: &Row) -> String {
        match (self.choices.rate, self.measure) {
            (false, _) => match row.share {
                None => String::new(),
                Some(share) if share > 0. && share < 0.005 => "<1%".into(),
                Some(share) => format!("{}%", crate::usage::words::round(share * 100.)),
            },
            (true, Measure::Cost) if row.tally.hours == 0. => String::new(),
            (true, Measure::Cost) => words::hours(row.tally.hours),
            (true, _) if row.value.is_none() => String::new(),
            (true, measure) => words::amount(full_limit(&row.tally, measure), Measure::Cost),
        }
    }

    pub fn aside_name(&self) -> &'static str {
        match (self.choices.rate, self.measure) {
            (false, _) => "Share",
            (true, Measure::Cost) => "Hours",
            (true, _) => "Full limit",
        }
    }

    /// What an hour of the day was made of, on one day of the week or on all of them.
    pub fn lines_at(&self, hour: usize, day: Option<usize>) -> &[Line] {
        let lines = self.lines.get(day.map_or(7, |day| day));
        lines.and_then(|hours| hours.get(hour)).map_or(&[], Vec::as_slice)
    }
}
