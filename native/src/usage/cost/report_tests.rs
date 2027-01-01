//! What the cost report adds up, on replies few enough to follow by hand
//! (src/lib/cost-report.test.ts). `differential_tests` has months of them beside 1.x's own code.
use super::{
    clock,
    facts::{Fact, Facts, Points, Tally, facts, named_model},
    period::{self, Filter, Range, Split, Unit},
    rows::{self, Measure, Series},
};
use crate::{
    format::{self, Millis},
    model::Provider,
    usage::estimate::{
        AccountKeys, Estimator,
        records::{Limit, Reading, Record, Share},
    },
};
use gpui_kit::SharedString;
use serde_json::json;
use std::sync::Arc;

const HOUR: i64 = 3_600_000;
const EVER: Millis = Millis::MAX;

/// A moment of November 2026, whose 30th is a Monday, or of the days after it, for a reader in UTC.
fn at(day: i64, hour: i64, minute: i64) -> Millis {
    clock::UTC.set(true);
    let first = format::parse("2026-11-01T00:00:00.000Z").unwrap();
    first + ((day - 1) * 24 + hour) * HOUR + minute * 60_000
}

/// Sunday the 6th of December, at noon.
fn now() -> Millis {
    at(36, 12, 0)
}

fn seconds(day: i64, hour: i64, minute: i64) -> f64 {
    at(day, hour, minute) as f64 / 1000.
}

/// An hour of Opus 5.5 on the account Main from `hour` on, for a dollar.
fn reply(day: i64, hour: i64) -> Record {
    let start = seconds(day, hour, 0);
    Record {
        run: crate::model::new_id(),
        chat: "a".into(),
        connection: Some("c1".into()),
        label: None,
        provider: Provider::Claude,
        model: "claude-opus-5-5".into(),
        start,
        end: Some(start + 3600.),
        began: start,
        over: Some(start + 3600.),
        waits: Vec::new(),
        timed: true,
        times: None,
        compacts: false,
        used: true,
        weight: Some(1.),
        before: None,
        after: None,
    }
}

/// What an account's limits read: their ids, names and used shares.
fn read(at: f64, limits: &[(&str, &str, f64)]) -> Option<Reading> {
    let shares = limits.iter().map(|(id, label, used)| Share {
        limit: Arc::new(Limit {
            id: (*id).to_owned().into(),
            label: (*label).to_owned().into(),
            model: None,
        }),
        used: Some(*used),
        reset: format::parse("2026-12-10T08:00:00.000Z").map(|reset| reset as f64),
        at: None,
    });
    Some(Reading {
        at,
        shares: shares.collect(),
    })
}

/// Its week went from one share to another while `record` ran.
fn climbing(record: Record, from: f64, to: f64) -> Record {
    let week = |used| [("seven_day", "Weekly", used)];
    Record {
        before: read(record.start, &week(from)),
        after: read(record.end.unwrap(), &week(to)),
        ..record
    }
}

fn on(connection: &str, record: Record) -> Record {
    Record {
        connection: Some(connection.to_owned().into()),
        ..record
    }
}

fn with(model: &str, record: Record) -> Record {
    Record {
        model: model.to_owned().into(),
        ..record
    }
}

fn costing(weight: f64, record: Record) -> Record {
    Record {
        weight: Some(weight),
        ..record
    }
}

fn all(records: Vec<Record>) -> Facts {
    let connections = ["1", "2", "3", "4"].map(|n| {
        json!({ "id": format!("c{n}"), "accountId": format!("a{n}"), "environmentId": "e",
            "profile": "existing" })
    });
    let fleet = json!({
        "accounts": [
            { "id": "a1", "provider": "claude", "name": "Main", "purpose": "work" },
            { "id": "a2", "provider": "claude", "name": "Other", "purpose": "work" },
            { "id": "a3", "provider": "claude", "name": "main", "purpose": "work" },
            { "id": "a4", "provider": "codex", "name": "Main", "purpose": "work" },
        ],
        "connections": connections,
    });
    let keys = AccountKeys::new(&serde_json::from_value(fleet).unwrap());
    facts(
        &mut Estimator::default(),
        &[Arc::new(records)],
        &keys,
        &[],
        now(),
    )
}

/// Each hour's day, hour and dollars.
fn by_hour(facts: &Facts) -> Vec<(i64, i64, f64)> {
    let hour = |fact: &Fact| {
        let hours = (fact.at - at(1, 0, 0)) / HOUR;
        (
            hours / 24 + 1,
            hours % 24,
            (fact.tally.usd * 1e6).round() / 1e6,
        )
    };
    facts.facts.iter().map(hour).collect()
}

fn tally(facts: &[&Fact]) -> Tally {
    let limits = facts.first().map_or(0, |fact| fact.tally.limits.len());
    period::tally(facts.iter().copied(), limits, EVER)
}

fn whole(facts: &Facts) -> Tally {
    tally(&facts.facts.iter().collect::<Vec<_>>())
}

fn near(found: Option<f64>, expected: f64) {
    let off = found.map(|found| (found - expected).abs());
    assert!(
        off.is_some_and(|off| off < 0.05),
        "{found:?} where {expected} is right"
    );
}

#[test]
fn a_reply_costs_the_hours_it_worked_and_none_it_waited() {
    let steady = Record {
        start: seconds(30, 9, 30),
        end: Some(seconds(30, 11, 30)),
        ..costing(8., reply(30, 9))
    };
    let facts = all(vec![steady.clone()]);
    assert_eq!(by_hour(&facts), [(30, 9, 2.), (30, 10, 4.), (30, 11, 2.)]);
    // Waiting through all of 10 o'clock, it worked half an hour before it and half an hour after.
    let waited = Record {
        waits: vec![(seconds(30, 10, 0), seconds(30, 11, 0))],
        ..steady
    };
    let facts = all(vec![waited]);
    assert_eq!(by_hour(&facts), [(30, 9, 4.), (30, 11, 4.)]);
    let whole = whole(&facts);
    assert_eq!((whole.usd, whole.timed, whole.hours), (8., 8., 1.));
}

#[test]
fn replies_add_up_by_hour_account_and_model_a_copied_one_once() {
    let first = costing(2., reply(30, 9));
    let fork = Record {
        chat: "fork".into(),
        ..first.clone()
    };
    let facts = all(vec![
        first,
        fork,
        costing(3., reply(30, 9)),
        // The same account by another computer's record of it, and another one.
        costing(4., on("c3", with("fable 5.2", reply(30, 9)))),
        costing(5., on("c2", reply(30, 9))),
    ]);
    let found: Vec<_> = facts
        .facts
        .iter()
        .map(|f| (&*f.account, &*f.model, f.tally.usd))
        .collect();
    let expected = [
        ("claude:main", "Opus 5.5", 5.),
        ("claude:main", "Fable 5.2", 4.),
        ("claude:other", "Opus 5.5", 5.),
    ];
    assert_eq!(found, expected);
    let holders = |holders: &[super::facts::Holder]| -> Vec<(String, f64)> {
        holders
            .iter()
            .map(|holder| (holder.name.to_string(), holder.usd))
            .collect()
    };
    assert_eq!(
        holders(&facts.accounts),
        [("Main".into(), 9.), ("Other".into(), 5.)]
    );
    assert_eq!(
        holders(&facts.models),
        [("Opus 5.5".into(), 10.), ("Fable 5.2".into(), 4.)]
    );
}

#[test]
fn credits_and_tokens_are_dollars_and_models_go_by_their_makers_names() {
    let codex = Record {
        provider: Provider::Codex,
        ..costing(250., on("c4", with("gpt-6.2-astra", reply(30, 9))))
    };
    let facts = all(vec![codex]);
    let fact = &facts.facts[0];
    assert_eq!(
        (&*fact.account, &*fact.model),
        ("codex:main", "GPT-6.2-Astra")
    );
    near(Some(fact.tally.usd), 10.);
    for (provider, model, name) in [
        (Provider::Claude, "claude-opus-5-5", "Opus 5.5"),
        (Provider::Claude, "opus (latest)", "Opus"),
        (Provider::Claude, "", "CLI default"),
        (Provider::Gemini, "gemini 3.8 flash", "Gemini 3.8 Flash"),
        // A reply that told its model's id and one that saved its catalog's name are one row.
        (Provider::Gemini, "gemini-4-neon", "Gemini 4 Neon"),
        (Provider::Gemini, "Gemini 4 Neon", "Gemini 4 Neon"),
    ] {
        assert_eq!(named_model(provider, model), name);
    }
}

#[test]
fn a_climb_is_of_the_hours_its_reply_worked_while_it_built_up() {
    let limits = |week, five| [("seven_day", "Weekly", week), ("five_hour", "5-hour", five)];
    let start = seconds(30, 9, 0);
    let record = Record {
        end: Some(start + 4. * 3600.),
        before: read(start, &limits(10., 0.)),
        after: read(start + 4. * 3600., &limits(14., 20.)),
        ..costing(8., reply(30, 9))
    };
    let facts = all(vec![record]);
    assert_eq!(facts.limits, ["5-hour", "Weekly"]);
    let points = |tally: &Tally| -> Vec<f64> {
        tally
            .limits
            .iter()
            .map(|points| points.all.round())
            .collect()
    };
    let hours: Vec<_> = facts.facts.iter().map(|fact| points(&fact.tally)).collect();
    assert_eq!(hours, vec![vec![5., 1.]; 4]);
    let whole = whole(&facts);
    assert_eq!(points(&whole), [20., 4.]);
    // 4 points for $8 are 50 for $100, and the whole limit takes $200.
    near(rows::value(&whole, Measure::Limit(1), true), 50.);
    near(rows::full_limit(&whole, Measure::Limit(1)), 200.);
    assert_eq!(rows::full_limit(&whole, Measure::Cost), None);
}

#[test]
fn a_limit_of_one_model_and_a_longer_one_come_after_the_usual_two() {
    let limits = |used: f64| {
        [
            ("month", "30-day", used),
            ("seven_day", "Weekly", used * 2.),
            ("fable", "Fable weekly", used * 5.),
            ("five_hour", "5-hour", used * 4.),
        ]
    };
    let record = with("claude-fable-5-2", reply(30, 9));
    let facts = all(vec![Record {
        before: read(record.start, &limits(1.)),
        after: read(record.end.unwrap(), &limits(3.)),
        ..record
    }]);
    assert_eq!(facts.limits, ["5-hour", "Weekly", "Fable weekly", "30-day"]);
}

#[test]
fn points_without_a_known_cost_are_no_part_of_a_rate() {
    let unpriced = Record {
        weight: None,
        ..climbing(reply(30, 9), 10., 14.)
    };
    // Still running, so its cost may yet come.
    let running = Record {
        weight: None,
        end: None,
        ..on("c2", reply(36, 11))
    };
    let facts = all(vec![unpriced, running]);
    let whole = whole(&facts);
    near(rows::value(&whole, Measure::Limit(0), false), 4.);
    assert_eq!(rows::value(&whole, Measure::Limit(0), true), None);
    let span = |range| period::period(range, &facts, now()).span;
    let everyone = Filter::default();
    assert_eq!(
        period::uncounted(&facts, span(Range::Week), &everyone),
        (1, 1)
    );
    let main = Filter {
        account: Some("claude:main".into()),
        ..Filter::default()
    };
    assert_eq!(period::uncounted(&facts, span(Range::Week), &main), (0, 1));
    assert_eq!(
        period::uncounted(&facts, span(Range::Today), &everyone),
        (1, 0)
    );
}

#[test]
fn a_rate_takes_recorded_time_with_enough_behind_it() {
    let long = |hours: i64, weight: f64, timed: bool| Record {
        end: Some(seconds(30, 9 + hours, 0)),
        timed,
        ..costing(weight, reply(30, 9))
    };
    let both = whole(&all(vec![long(2, 30., true), long(6, 100., false)]));
    near(rows::value(&both, Measure::Cost, false), 130.);
    near(rows::value(&both, Measure::Cost, true), 15.);
    let brief = Record {
        end: Some(seconds(30, 9, 5)),
        ..reply(30, 9)
    };
    assert_eq!(
        rows::value(&whole(&all(vec![brief])), Measure::Cost, true),
        None
    );
}

#[test]
fn dollars_too_few_for_the_points_beside_them_tell_no_rate() {
    let facts = all(vec![
        costing(99.5, climbing(reply(30, 9), 0., 40.)),
        // Most of these points came from elsewhere, such as a terminal.
        costing(0.5, climbing(reply(31, 9), 40., 47.)),
        // Another account's dollars go a tenth as far, and are judged by its own rate.
        costing(2., on("c2", climbing(reply(31, 9), 0., 8.))),
    ]);
    let rate = |facts: &[&Fact]| rows::value(&tally(facts), Measure::Limit(0), true);
    let [steady, stray, other] = &facts.facts[..] else {
        panic!("an hour of each");
    };
    near(rate(&[steady]), 40.2);
    assert_eq!(rate(&[stray]), None);
    near(rate(&[other]), 400.);
    // Its points count all the same.
    near(rows::value(&tally(&[stray]), Measure::Limit(0), false), 7.);
    near(rate(&[steady, stray]), 47.);
}

/// A reply for a dollar on each day from one to another.
fn daily(from: i64, to: i64) -> Facts {
    all((from..=to).map(|day| reply(day, 10)).collect())
}

#[test]
fn a_period_is_beside_the_one_before_it_where_replies_go_back_so_far() {
    let facts = daily(20, 36);
    let of = |range| period::period(range, &facts, now());
    let week = of(Range::Week);
    assert_eq!(
        (week.span.from, week.span.to, week.days),
        (at(30, 0, 0), now(), 7)
    );
    let before = week.before.unwrap();
    assert_eq!((before.from, before.to), (at(23, 0, 0), at(29, 12, 0)));
    let shown = period::within(&facts, week.span, &Filter::default());
    near(Some(tally(&shown).usd), 7.);
    let today = of(Range::Today);
    assert_eq!((today.span.from, today.days), (at(36, 0, 0), 1));
    assert_eq!(today.before.unwrap().to, at(35, 12, 0));
    // The replies do not go back through the four weeks before these.
    assert_eq!((of(Range::Month).days, of(Range::Month).before), (28, None));
    let ever = of(Range::All);
    assert_eq!(
        (ever.span.from, ever.days, ever.before),
        (at(20, 0, 0), 17, None)
    );
    let none = period::period(Range::All, &all(Vec::new()), now());
    assert_eq!((none.span.from, none.days), (at(36, 0, 0), 1));
}

#[test]
fn a_period_is_cut_into_hours_days_weeks_that_end_today_or_months() {
    let facts = daily(-60, 36);
    let cut = |range, room| {
        let period = period::period(range, &facts, now());
        let shown = period::within(&facts, period.span, &Filter::default());
        let (unit, buckets) = period::buckets(&shown, &period, room);
        let held: f64 = buckets.iter().map(|bucket| tally(&bucket.facts).usd).sum();
        near(Some(held), period.days as f64);
        let joined = buckets
            .windows(2)
            .all(|pair| pair[0].span.to == pair[1].span.from);
        assert!(joined, "nothing lies between two");
        let ends = (buckets[0].span.from, buckets.last().unwrap().span.to);
        (unit, buckets.len(), ends)
    };
    let (unit, _, (_, end)) = cut(Range::Today, 60);
    assert_eq!((unit, end), (Unit::Hour, at(37, 0, 0)));
    let (unit, count, (start, _)) = cut(Range::Week, 3);
    assert_eq!((unit, count, start), (Unit::Day, 7, at(30, 0, 0)));
    assert_eq!(cut(Range::Quarter, 84).1, 84);
    let (unit, count, (_, end)) = cut(Range::Quarter, 40);
    assert_eq!((unit, count, end), (Unit::Week, 12, at(37, 0, 0)));
    let (unit, count, (start, _)) = cut(Range::All, 5);
    let september = format::parse("2026-09-01T00:00:00.000Z").unwrap();
    assert_eq!((unit, count, start), (Unit::Month, 4, september));
}

#[test]
fn a_filter_is_of_an_account_a_model_or_both() {
    let facts = all(vec![
        reply(30, 9),
        costing(2., with("claude-fable-5-2", reply(30, 9))),
        costing(4., on("c2", reply(30, 9))),
    ]);
    let usd = |account: Option<&str>, model: Option<&str>| {
        let key = |key: Option<&str>| key.map(|key| SharedString::from(key.to_owned()));
        let filter = Filter {
            account: key(account),
            model: key(model),
        };
        let span = period::period(Range::Week, &facts, now()).span;
        tally(&period::within(&facts, span, &filter)).usd.round()
    };
    assert_eq!(usd(None, None), 7.);
    assert_eq!(usd(Some("claude:main"), None), 3.);
    assert_eq!(usd(None, Some("Opus 5.5")), 5.);
    assert_eq!(usd(Some("claude:main"), Some("Opus 5.5")), 1.);
}

/// What an hour of an account and a model used of the one limit there is.
fn used([day, hour]: [i64; 2], account: &str, usd: f64, points: f64, model: &str) -> Fact {
    Fact {
        at: at(day, hour, 0),
        account: account.to_owned().into(),
        model: model.to_owned().into(),
        tally: Tally {
            usd,
            timed: usd,
            hours: 1.,
            limits: vec![Points {
                all: points,
                paid: points,
                usd,
                expected: points,
            }],
        },
    }
}

#[test]
fn an_hour_is_beside_what_its_own_accounts_and_models_take() {
    // One account's limit goes a third as far, and one model takes twice as much of the other's.
    let facts = [
        used([30, 9], "small", 100., 300., "Opus 5.5"),
        used([30, 15], "large", 100., 100., "Opus 5.5"),
        used([30, 21], "large", 50., 100., "Fable 5.2"),
    ];
    let normal = period::against_normal(&facts.iter().collect::<Vec<_>>(), 0).unwrap();
    for hour in [9, 15, 21] {
        near(normal.hours[hour], 0.);
    }
    // Either account takes twice as much for its dollars at 10 as at 20.
    let facts = [
        used([30, 10], "small", 100., 600., "Opus 5.5"),
        used([30, 20], "small", 100., 300., "Opus 5.5"),
        used([31, 10], "large", 100., 200., "Opus 5.5"),
        used([31, 20], "large", 100., 100., "Opus 5.5"),
    ];
    let normal = period::against_normal(&facts.iter().collect::<Vec<_>>(), 0).unwrap();
    // 800 points and 400 where 600 are normal, with 100 normal ones beside each.
    near(normal.hours[10], 100. * (900. / 700. - 1.));
    near(normal.hours[20], 100. * (500. / 700. - 1.));
    assert_eq!(normal.hours[11], None);
    near(normal.cells[0][10], 100. * (700. / 550. - 1.));
    // One account with one model has its limit's points instead.
    let one: Vec<&Fact> = facts[..2].iter().collect();
    assert!(period::against_normal(&one, 0).is_none());
    assert!(period::against_normal(&[], 0).is_none());
}

#[test]
fn rows_tell_their_share_and_their_change_the_most_first() {
    let facts = all(vec![
        costing(60., climbing(reply(30, 9), 10., 16.)),
        // Less of it in dollars, and more of its limit for each.
        costing(20., on("c2", climbing(reply(30, 9), 50., 54.))),
    ]);
    let earlier = all(vec![
        costing(40., reply(30, 9)),
        costing(40., on("c2", reply(30, 9))),
    ]);
    let tallies = |facts: &Facts| {
        let facts: Vec<&Fact> = facts.facts.iter().collect();
        period::tally_by(&facts, 1, Split::Account, EVER)
    };
    let (now, before) = (tallies(&facts), tallies(&earlier));
    let idle = [SharedString::from("claude:idle")];
    let found = rows::rows(&now, Some(&before), 1, (Measure::Cost, false), &idle);
    let told = |row: &rows::Row| {
        let round = |value: Option<f64>| value.map(|value| (value * 100.).round() / 100.);
        (
            row.key.to_string(),
            round(row.value),
            round(row.share),
            row.change.clone(),
        )
    };
    let row = |key: &str, value, share, change: &str| {
        (key.to_owned(), Some(value), Some(share), change.to_owned())
    };
    let expected = [
        row("claude:main", 60., 0.75, "+50%"),
        row("claude:other", 20., 0.25, "−50%"),
        // Told to be there though it had none.
        row("claude:idle", 0., 0., ""),
    ];
    assert_eq!(found.iter().map(told).collect::<Vec<_>>(), expected);
    // A rate ranks by how much it takes, which has no share.
    let rates = rows::rows(&now, None, 1, (Measure::Limit(0), true), &[]);
    let keys: Vec<_> = rates.iter().map(|row| (&*row.key, row.share)).collect();
    assert_eq!(keys, [("claude:other", None), ("claude:main", None)]);
    let main = now
        .iter()
        .find(|(key, _)| **key == "claude:main")
        .unwrap()
        .1;
    assert_eq!(rows::rate_note(main, Measure::Limit(0)), "6% for $60.00");
    assert_eq!(rows::rate_note(main, Measure::Cost), "$60.00 in 1 h");
}

#[test]
fn those_with_the_most_have_a_series_and_the_others_share_one() {
    let models = [5., 9., 1., 7.].into_iter().enumerate();
    let records = models.map(|(n, weight)| {
        costing(
            weight,
            with(&format!("claude-opus-4-{}", n + 5), reply(30, 9)),
        )
    });
    let facts = all(records.collect());
    let shown: Vec<&Fact> = facts.facts.iter().collect();
    let tallies = period::tally_by(&shown, 0, Split::Model, EVER);
    let (top, rest) = rows::top(&tallies, Measure::Cost, 4);
    assert_eq!(
        (&top[..], rest),
        (
            &["Opus 4.6", "Opus 4.8", "Opus 4.5", "Opus 4.7"].map(Into::into)[..],
            false
        )
    );
    let (top, rest) = rows::top(&tallies, Measure::Cost, 3);
    assert_eq!(
        (&top[..], rest),
        (&["Opus 4.6", "Opus 4.8"].map(Into::into)[..], true)
    );
    let series = |key: Option<&str>| Series {
        key: key.map(|key| key.to_owned().into()),
        name: SharedString::default(),
        color: super::colors::Tint::REST,
    };
    let parts = |keys: &[Option<&str>]| {
        let series: Vec<Series> = keys.iter().map(|key| series(*key)).collect();
        rows::parts(&shown, 0, Measure::Cost, Split::Model, &series)
    };
    assert_eq!(
        parts(&[Some("Opus 4.6"), Some("Opus 4.8"), None]),
        [9., 7., 6.]
    );
    // A column can hold none of a series.
    assert_eq!(parts(&[Some("Haiku 5.5"), None]), [0., 22.]);
}
