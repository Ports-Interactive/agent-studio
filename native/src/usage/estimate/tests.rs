//! How a climb of a limit is shared out among the replies that built it up, on replies few enough to
//! follow by hand (src/lib/limit-use.test.ts). `differential_tests` has months of them beside 1.x's
//! own code.
use super::{
    AccountKey, AccountKeys, Estimate, Estimator, Use,
    records::{Limit, Reading, Record, Share},
    rows, share_label, totals, window_share,
};
use crate::{
    format,
    model::{Provider, accounts::LimitWindow},
};
use gpui_kit::SharedString;
use serde_json::json;
use std::sync::Arc;

const WEEK: &str = "2026-12-10T08:00:00.000Z";

fn reset(at: &str) -> Option<f64> {
    format::parse(at).map(|at| at as f64)
}

type Known<'a> = (&'a str, &'a str, Option<f64>, Option<f64>);

fn week(used: f64) -> Known<'static> {
    ("seven_day", "Weekly", Some(used), reset(WEEK))
}

fn read(at: f64, limits: &[Known]) -> Option<Reading> {
    let shares = limits.iter().map(|(id, label, used, reset)| Share {
        limit: Limit::named(&(*id).to_owned().into(), &(*label).to_owned().into(), None),
        used: *used,
        reset: *reset,
        at: None,
    });
    Some(Reading {
        at,
        shares: shares.collect(),
    })
}

/// A reply of `chat` on the account Main, for a dollar.
fn reply(chat: &str, from: f64, to: f64) -> Record {
    Record {
        run: crate::model::new_id(),
        chat: chat.to_owned().into(),
        connection: Some("c1".into()),
        label: None,
        provider: Provider::Claude,
        model: "claude-opus-5-5".into(),
        start: from,
        end: Some(to),
        began: from,
        over: Some(to),
        waits: Vec::new(),
        timed: false,
        times: None,
        compacts: false,
        used: true,
        weight: Some(1.),
        before: None,
        after: None,
    }
}

/// What its account's limits read as it began and as it ended.
fn between(record: Record, before: &[Known], after: &[Known]) -> Record {
    Record {
        before: read(record.start, before),
        after: read(record.end.unwrap(), after),
        ..record
    }
}

fn costing(weight: f64, record: Record) -> Record {
    Record {
        weight: Some(weight),
        ..record
    }
}

fn keys() -> AccountKeys {
    let fleet = json!({
        "accounts": [
            { "id": "a1", "provider": "claude", "name": "Main ", "purpose": "work" },
            { "id": "a2", "provider": "claude", "name": "Other", "purpose": "work" },
        ],
        "connections": [
            { "id": "c1", "accountId": "a1", "environmentId": "e", "profile": "existing" },
            { "id": "c2", "accountId": "a1", "environmentId": "e", "profile": "existing" },
            { "id": "c3", "accountId": "a2", "environmentId": "e", "profile": "existing" },
        ],
    });
    AccountKeys::new(&serde_json::from_value(fleet).unwrap())
}

fn estimate(records: &[&Record]) -> Estimate {
    let records = records.iter().map(|record| (*record).clone()).collect();
    Estimator::default().estimate(&[Arc::new(records)], &keys(), &[], 3000.)
}

fn points(uses: Option<&Vec<Use>>, limit: &str) -> f64 {
    let uses = uses.into_iter().flatten();
    let points: f64 = uses
        .filter(|used| used.limit == limit)
        .map(|used| used.percent)
        .sum();
    (points * 1e9).round() / 1e9
}

fn of(estimate: &Estimate, record: &Record) -> f64 {
    points(estimate.by_run.get(&record.run), "seven_day")
}

#[test]
fn a_reply_running_alone_has_the_climb_its_readings_show() {
    // The moment a window resets reads a little otherwise each time.
    let one = between(
        reply("a", 1000., 1100.),
        &[
            (
                "five_hour",
                "5-hour",
                Some(10.),
                reset("2026-12-06T15:00:00.000Z"),
            ),
            week(40.),
        ],
        &[
            (
                "five_hour",
                "5-hour",
                Some(12.),
                reset("2026-12-06T14:59:59.530Z"),
            ),
            (
                "seven_day",
                "Weekly",
                Some(41.),
                reset("2026-12-10T07:59:59.612Z"),
            ),
        ],
    );
    let estimate = estimate(&[&one]);
    let uses = &estimate.by_run[&one.run];
    let told: Vec<_> = uses
        .iter()
        .map(|used| (&*used.label, used.percent))
        .collect();
    assert_eq!(told, [("5-hour", 2.), ("Weekly", 1.)]);
    assert_eq!(
        (&*uses[0].account.key, &*uses[0].account.name),
        ("claude:main", "Main ")
    );
    assert_eq!(uses[1].reset, reset(WEEK));
    assert_eq!(estimate.by_chat["a"], *uses);
}

#[test]
fn a_climb_is_split_by_what_each_reply_side_by_side_cost() {
    let side = |chat, weight| {
        costing(
            weight,
            between(reply(chat, 1000., 1200.), &[week(10.)], &[week(14.)]),
        )
    };
    let (one, other) = (side("a", 3.), side("b", 1.));
    let both = estimate(&[&one, &other]);
    assert_eq!((of(&both, &one), of(&both, &other)), (3., 1.));
    assert_eq!(points(both.by_chat.get("b"), "seven_day"), 1.);
    // One without a cost weighs as long as it ran.
    let unpriced = Record {
        weight: None,
        ..between(reply("a", 0., 300.), &[week(10.)], &[week(14.)])
    };
    let priced = costing(
        5.,
        between(reply("b", 200., 300.), &[week(10.)], &[week(14.)]),
    );
    let both = estimate(&[&unpriced, &priced]);
    assert_eq!((of(&both, &unpriced), of(&both, &priced)), (3., 1.));
}

#[test]
fn a_climb_is_spread_over_the_readings_where_the_share_stood() {
    let first = between(reply("a", 0., 100.), &[week(10.)], &[week(10.)]);
    let second = between(reply("b", 100., 200.), &[week(10.)], &[week(11.)]);
    let both = estimate(&[&first, &second]);
    assert_eq!((of(&both, &first), of(&both, &second)), (0.5, 0.5));
}

#[test]
fn a_window_begins_once_the_one_before_it_resets() {
    let five = |used: f64, reset: f64| [("five_hour", "5-hour", Some(used), Some(reset))];
    let (old_reset, new_reset) = (2_000_000., 20_000_000.);
    let old = between(
        reply("a", 1000., 1100.),
        &five(80., old_reset),
        &five(82., old_reset),
    );
    let across = between(
        reply("b", 1900., 2100.),
        &five(82., old_reset),
        &five(4., new_reset),
    );
    let later = between(
        reply("c", 2200., 2300.),
        &five(9., new_reset),
        &five(11., new_reset),
    );
    let all = estimate(&[&old, &across, &later]);
    let told = |record: &Record| {
        let uses = &all.by_run[&record.run];
        assert_eq!(uses.len(), 1);
        (uses[0].percent, uses[0].reset)
    };
    assert_eq!(told(&old), (2., Some(old_reset)));
    assert_eq!(told(&across), (4., Some(new_reset)));
    // The 5 points between these two came while none of the account's replies ran.
    assert_eq!(told(&later), (2., Some(new_reset)));
    // One that began while the reply ran.
    let none = [("five_hour", "5-hour", Some(0.), None)];
    let first = between(reply("a", 0., 300.), &none, &five(3., new_reset));
    let uses = &estimate(&[&first]).by_run[&first.run];
    assert_eq!((uses[0].percent, uses[0].reset), (3., Some(new_reset)));
}

#[test]
fn what_a_provider_gives_back_is_taken_from_what_the_bar_holds() {
    let first = costing(
        60.,
        between(reply("a", 0., 100.), &[week(20.)], &[week(80.)]),
    );
    // Half of it came back meanwhile.
    let second = costing(
        10.,
        between(reply("b", 1000., 1100.), &[week(40.)], &[week(50.)]),
    );
    let bar = LimitWindow {
        id: "seven_day".into(),
        resets_at: json!(WEEK),
        ..LimitWindow::default()
    };
    let left = |estimate: &Estimate, chat: &str| {
        window_share(estimate.by_chat.get(chat), "claude:main", &bar)
    };
    let both = estimate(&[&first, &second]);
    assert_eq!((of(&both, &first), of(&both, &second)), (60., 10.));
    // The bar, at 50%, still holds half of the first chat's.
    assert_eq!((left(&both, "a"), left(&both, "b")), (30., 10.));
    // Then all of it came back, and a reply used less than a point since.
    let third = costing(
        0.5,
        between(reply("c", 2000., 2100.), &[week(0.)], &[week(0.)]),
    );
    let all = estimate(&[&first, &second, &third]);
    assert_eq!((of(&all, &first), of(&all, &third)), (60., 0.5));
    let shares = ["a", "b", "c"].map(|chat| left(&all, chat));
    assert_eq!(shares, [0., 0., 0.5]);
}

#[test]
fn a_models_own_limit_is_of_its_replies() {
    let fable_week = |used| {
        (
            "fable-weekly",
            "fable · Fable weekly",
            Some(used),
            reset(WEEK),
        )
    };
    let with = |record| {
        let (before, after) = ([week(10.), fable_week(20.)], [week(14.), fable_week(22.)]);
        between(record, &before, &after)
    };
    let fable = Record {
        model: "claude-fable-5-2".into(),
        ..with(reply("a", 0., 100.))
    };
    let opus = with(costing(3., reply("b", 0., 100.)));
    let both = estimate(&[&fable, &opus]);
    assert_eq!((of(&both, &fable), of(&both, &opus)), (1., 3.));
    let own = |record: &Record| points(both.by_run.get(&record.run), "fable-weekly");
    assert_eq!((own(&fable), own(&opus)), (2., 0.));
    let named = both.by_run[&fable.run]
        .iter()
        .find(|used| used.limit == "fable-weekly");
    assert_eq!(named.unwrap().label, "Fable weekly");
}

#[test]
fn a_copied_reply_counts_once_and_in_every_chat_that_holds_it() {
    let original = between(reply("a", 0., 100.), &[week(10.)], &[week(12.)]);
    let fork = Record {
        chat: "fork".into(),
        ..original.clone()
    };
    let both = estimate(&[&original, &fork]);
    assert_eq!(of(&both, &original), 2.);
    for chat in ["a", "fork"] {
        assert_eq!(points(both.by_chat.get(chat), "seven_day"), 2., "{chat}");
    }
}

#[test]
fn a_reply_that_only_waited_took_nothing_of_a_climb() {
    let building = Record {
        waits: vec![(1000., 1100.)],
        ..costing(
            2.,
            between(reply("a", 1000., 1200.), &[week(10.)], &[week(19.)]),
        )
    };
    let working = costing(2., reply("a", 1000., 1100.));
    let later = Record {
        before: read(1100., &[week(16.)]),
        ..reply("a", 1100., 1200.)
    };
    let all = estimate(&[&building, &working, &later]);
    // Six points climbed while one built, three while its whole cost ran beside half of it.
    let shares = [&working, &building, &later].map(|record| of(&all, record));
    assert_eq!(shares, [6., 2., 1.]);
}

#[test]
fn an_account_is_one_whichever_computer_connects_it() {
    let climb = |record| between(record, &[week(10.)], &[week(12.)]);
    let windows = climb(reply("a", 0., 100.));
    let wsl = Record {
        connection: Some("c2".into()),
        ..climb(reply("b", 0., 100.))
    };
    let other = Record {
        connection: Some("c3".into()),
        ..between(reply("c", 0., 100.), &[week(70.)], &[week(75.)])
    };
    let all = estimate(&[&windows, &wsl, &other]);
    assert_eq!(
        [&windows, &wsl, &other].map(|record| of(&all, record)),
        [1., 1., 5.]
    );
    let keys = keys();
    let key = |connection: &str, provider, label: Option<&str>| {
        let label = label.map(|label| SharedString::from(label.to_owned()));
        let key = keys.of(
            Some(&connection.to_owned().into()),
            provider,
            label.as_ref(),
        );
        (key.key.to_string(), key.name.to_string())
    };
    let named = |key: &str, name: &str| (key.to_owned(), name.to_owned());
    assert_eq!(key("gone", Provider::Codex, None), named("codex:gone", ""));
    // A removed connection's replies stay their account's, by the name each saved.
    assert_eq!(
        key("gone", Provider::Claude, Some("Main")),
        named("claude:main", "Main")
    );
    assert_eq!(
        key("c3", Provider::Claude, Some("Main")),
        named("claude:other", "Other")
    );
}

#[test]
fn shares_add_up_by_account_and_limit() {
    let used = |account: &str, limit: &str, label: &str, reset: f64, percent: f64| Use {
        account: AccountKey {
            key: format!("claude:{}", account.to_lowercase()).into(),
            name: account.to_owned().into(),
        },
        limit: limit.to_owned().into(),
        label: label.to_owned().into(),
        reset: Some(reset),
        percent,
        left: percent,
    };
    let uses = [
        used("Main", "seven_day", "Weekly", 2e12, 1.5),
        used("Main", "seven_day", "Weekly", 1e12, 4.),
        used("Main", "five_hour", "5-hour", 2e12, 0.25),
        used("Other", "seven_day", "Weekly", 2e12, 2.),
    ];
    let told = rows(&totals(&uses));
    let told: Vec<_> = told
        .iter()
        .map(|row| (&*row.label, &*row.value, row.hint.as_deref()))
        .collect();
    let expected = [
        ("5-hour limit used · Main", "≈ 0.3%", None),
        (
            "Weekly limit used · Main",
            "≈ 5.5%",
            Some("Across 2 windows"),
        ),
        ("Weekly limit used · Other", "≈ 2%", None),
    ];
    assert_eq!(told, expected);
    assert_eq!(rows(&totals(&uses[..1]))[0].label, "Weekly limit used");
    let labels = [0.04, 0.06, 2.44, 23.4].map(share_label);
    assert_eq!(labels, ["<0.1%", "≈ 0.1%", "≈ 2.4%", "≈ 23%"]);
}
