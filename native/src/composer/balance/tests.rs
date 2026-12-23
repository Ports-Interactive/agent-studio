//! Which account a new chat starts on, by the cases of src/lib/account-balance.test.ts over the
//! readings the window holds, and when that moves, by tests/account-balance.spec.ts.
use super::*;
use crate::model::{Model, Start, accounts::LimitWindow as Window, staged::Staged};
use gpui_kit::TestAppContext;
use serde_json::{Value, json};

const HOUR: i64 = 3_600_000;
const NOW: i64 = 1_791_892_800_000;
/// A week with its seven days ahead, where a point left is a point.
const AHEAD: f64 = 7. * 24.;

/// A limit of these minutes, this much used, that resets in so many hours.
fn limit(minutes: u64, used: Option<f64>, resets: Option<f64>, model: Option<&str>) -> Window {
    let resets = resets.map(|hours| ((NOW as f64 + hours * HOUR as f64) / 1000.).floor());
    Window {
        id: format!("{}-{minutes}", model.unwrap_or("account")).into(),
        used_percent: used,
        resets_at: json!(resets),
        window_minutes: Some(minutes as f64),
        model: model.map(|model| model.to_owned().into()),
        ..Window::default()
    }
}

fn five_hour(used: impl Into<Option<f64>>) -> Window {
    limit(300, used.into(), Some(1.), None)
}

fn weekly(used: impl Into<Option<f64>>, days: f64) -> Window {
    limit(10_080, used.into(), Some(days * 24.), None)
}

fn read(windows: Vec<Window>, bucket: &str) -> Option<UsageSnapshot> {
    let own = |window| Window {
        bucket: bucket.to_owned().into(),
        ..window
    };
    Some(UsageSnapshot {
        checked_at: (NOW / 1000 - 30) as f64,
        windows: windows.into_iter().map(own).collect(),
        ..UsageSnapshot::default()
    })
}

type Shares = (Option<f64>, Option<f64>);

/// A Claude account: its 5-hour and weekly usage, its week just begun.
fn claude((day, week): Shares) -> Option<UsageSnapshot> {
    let week = limit(10_080, week, Some(AHEAD), None);
    read(vec![five_hour(day), week], "claude")
}

/// A Codex account, which has a weekly limit alone.
fn codex(used: impl Into<Option<f64>>, days: f64) -> Option<UsageSnapshot> {
    read(vec![weekly(used, days)], "codex")
}

#[derive(Clone)]
struct Account(&'static str, Option<UsageSnapshot>, u64, i64);

fn account(name: &'static str, snapshot: Option<UsageSnapshot>) -> Account {
    Account(name, snapshot, 0, 0)
}

fn busy(name: &'static str, snapshot: Option<UsageSnapshot>, running: u64) -> Account {
    Account(name, snapshot, running, 0)
}

fn pick(accounts: &[Account], model: &str, current: Option<&str>) -> String {
    let codex = accounts.iter().any(|Account(_, snapshot, ..)| {
        let mut windows = snapshot.iter().flat_map(|snapshot| &snapshot.windows);
        windows.any(|window| window.bucket == "codex")
    });
    let candidates: Vec<Candidate> = accounts
        .iter()
        .map(|Account(name, snapshot, running, last_used)| Candidate {
            connection: (*name).into(),
            reading: snapshot.as_ref().map(limits::reading),
            running: *running,
            last_used: *last_used,
        })
        .collect();
    let provider = if codex { "codex" } else { "claude" };
    let choice = balanced(&candidates, provider, model, NOW, current);
    choice.unwrap_or_default().to_owned()
}

fn best(accounts: &[Account]) -> String {
    pick(accounts, "sonnet", None)
}

fn kept(accounts: &[Account], current: &str) -> String {
    pick(accounts, "sonnet", Some(current))
}

fn of(day: impl Into<Option<f64>>, week: impl Into<Option<f64>>) -> Option<UsageSnapshot> {
    claude((day.into(), week.into()))
}

#[test]
fn the_account_with_the_most_of_its_week_left_takes_the_chat() {
    let three = |day: f64| {
        [
            account("a", of(day, 4.)),
            account("b", of(15., 79.)),
            account("c", of(20., 90.)),
        ]
    };
    assert_eq!(best(&three(32.)), "a");
    assert_eq!(best(&three(70.)), "a");
    // The 5-hour limit weighs the week: with little of it left, the chat goes where it has room.
    assert_eq!(best(&three(85.)), "b");
    assert_eq!(best(&[]), "");
    assert_eq!(best(&[account("only", None)]), "only");
    // By the weekly limit alone where no 5-hour one is reported, and the other way round.
    let three = [70., 26., 41.].map(|used| codex(used, 7.));
    let [a, b, c] = three;
    assert_eq!(
        best(&[account("a", a), account("b", b), account("c", c)]),
        "b"
    );
    let one = |day: Option<f64>, week: Option<f64>| claude((day, week));
    for (a, b, chosen) in [
        ((None, Some(50.)), (None, Some(20.)), "b"),
        ((Some(40.), Some(5.)), (None, Some(20.)), "b"),
        ((Some(10.), Some(5.)), (None, Some(20.)), "a"),
        ((Some(40.), None), (Some(10.), None), "b"),
        ((Some(0.), None), (Some(2.), Some(99.)), "a"),
    ] {
        let accounts = [account("a", one(a.0, a.1)), account("b", one(b.0, b.1))];
        assert_eq!(best(&accounts), chosen, "{a:?} {b:?}");
    }
    let shared = [account("a", of(40., None)), busy("b", of(10., None), 1)];
    assert_eq!(best(&shared), "a");
}

#[test]
fn a_week_counts_for_the_days_until_it_resets() {
    let two = |a: Option<UsageSnapshot>, b: Option<UsageSnapshot>| {
        best(&[account("a", a), account("b", b)])
    };
    assert_eq!(two(codex(75., 0.8), codex(40., 4.5)), "a");
    assert_eq!(two(codex(75., 3.), codex(40., 3.)), "b");
    assert_eq!(two(codex(98., 0.1), codex(30., 6.)), "b");
    let unreported = read(vec![limit(10_080, Some(0.), None, None)], "codex");
    assert_eq!(two(codex(20., 6.5), unreported), "b");
    assert_eq!(two(codex(20., 6.5), codex(10., -0.01)), "b");
    // On its last day it comes first while it has room, down to its last 5%.
    for (used, days, chosen) in [(94., 0.5, "b"), (95., 0.5, "a"), (90., 1.5, "a")] {
        assert_eq!(
            two(codex(0., 6.5), codex(used, days)),
            chosen,
            "{used} {days}"
        );
    }
    let both =
        |day: f64, week: f64, days: f64| read(vec![five_hour(day), weekly(week, days)], "claude");
    for (day, running, chosen) in [
        (0., 0, "last"),
        (0., 2, "last"),
        (0., 3, "fresh"),
        (70., 0, "last"),
        (71., 0, "fresh"),
        (40., 1, "last"),
        (41., 1, "fresh"),
        (100., 0, "fresh"),
    ] {
        let fresh = account("fresh", both(0., 0., 6.5));
        let last = busy("last", both(day, 90., 0.5), running);
        assert_eq!(best(&[fresh, last]), chosen, "{day} {running}");
    }
    // A Fable chat goes by the weekly limit it has less room on.
    let fable = read(
        vec![
            five_hour(0.),
            weekly(90., 0.5),
            limit(10_080, Some(99.), Some(5. * 24.), Some("fable")),
        ],
        "claude",
    );
    let two = [account("fresh", both(0., 0., 6.5)), account("last", fable)];
    assert_eq!(pick(&two, "sonnet", None), "last");
    assert_eq!(pick(&two, "fable", None), "fresh");
}

#[test]
fn level_accounts_take_turns() {
    let level = |running: [u64; 3], used: [i64; 3]| {
        let weeks = [54., 50., 55.];
        let of = |at: usize| {
            Account(
                ["a", "b", "c"][at],
                of(0., weeks[at]),
                running[at],
                used[at],
            )
        };
        best(&[of(0), of(1), of(2)])
    };
    assert_eq!(level([0; 3], [0; 3]), "a", "the picker's order");
    assert_eq!(level([1, 0, 0], [0; 3]), "b");
    assert_eq!(level([2, 1, 1], [0; 3]), "b");
    assert_eq!(level([0; 3], [NOW - 60_000, NOW - 120_000, 0]), "c");
    assert_eq!(
        level([0; 3], [NOW - 60_000, NOW - 120_000, NOW - 1000]),
        "b"
    );
    // Chats started one after another spread over the accounts before any reading shows them.
    let mut running = [0, 0];
    let chosen: String = (0..6)
        .map(|_| {
            let a = busy("a", of(0., 50.), running[0]);
            let b = busy("b", of(30., 50.), running[1]);
            let choice = best(&[a, b]);
            running[usize::from(choice == "b")] += 1;
            choice
        })
        .collect();
    assert_eq!(chosen, "ababab");
    // Without a 5-hour limit they hold no new chat back.
    let ahead = [busy("a", codex(20., 3.), 5), busy("b", codex(60., 3.), 0)];
    assert_eq!(best(&ahead), "a");
}

#[test]
fn an_account_without_room_comes_last() {
    for (a, b, chosen) in [
        (of(100., 10.), of(96., 10.), "b"),
        (of(0., 100.), of(80., 95.), "b"),
        (None, of(90., 90.), "b"),
        (of(100., 10.), None, "b"),
        (of(None, None), of(100., 1.), "a"),
    ] {
        assert_eq!(best(&[account("a", a), account("b", b)]), chosen);
    }
    // With every limit used up, the account that can answer again first.
    let spent = |hours: f64| {
        let day = limit(300, Some(100.), Some(hours), None);
        read(vec![day, weekly(40., 7.)], "claude")
    };
    let two = [account("a", spent(3.)), account("b", spent(1.))];
    assert_eq!(best(&two), "b");
    // A window that ended since its reading began again empty.
    let ended = [
        account("a", of(20., 30.)),
        account("b", {
            let day = limit(300, Some(100.), Some(-0.1), None);
            read(vec![day, weekly(30., 7.)], "claude")
        }),
    ];
    assert_eq!(best(&ended), "b");
    // Claude says so itself as it refuses a reply over an account-wide limit.
    let refused = |kind: &str, hours: Option<f64>| {
        let mut snapshot = of(97., 10.).unwrap();
        let resets = hours.map(|hours| (NOW as f64 + hours * HOUR as f64) / 1000.);
        let status = json!({ "status": "rejected", "limitType": kind, "resetsAt": resets });
        let live = json!({ "limitStatus": status });
        snapshot.live = serde_json::from_value(live).unwrap();
        best(&[account("a", Some(snapshot)), account("b", of(99., 10.))])
    };
    assert_eq!(refused("five_hour", Some(1.)), "b");
    assert_eq!(refused("five_hour", Some(-0.1)), "a");
    assert_eq!(refused("five_hour", None), "a");
    assert_eq!(refused("seven_day_opus", Some(1.)), "a");
}

#[test]
fn a_chat_keeps_its_account_while_none_is_better_by_more_than_the_tolerance() {
    let two = |week: f64| [account("a", of(0., 10.)), account("b", of(0., week))];
    assert_eq!(best(&two(14.)), "a");
    assert_eq!(kept(&two(14.), "b"), "b");
    assert_eq!(kept(&two(16.), "b"), "a");
    let busy = [account("a", of(0., 10.)), busy("b", of(0., 14.), 1)];
    assert_eq!(kept(&busy, "b"), "a");
    assert_eq!(kept(&two(14.), "removed"), "a");
    let unread = [account("a", None), account("b", of(50., 50.))];
    assert_eq!(kept(&unread, "a"), "b");
    assert_eq!(kept(&[account("a", None), account("b", None)], "b"), "b");
    // Two days before its reset each point left counts three and a half times, and so does the
    // tolerance.
    let late = |used: f64| {
        [
            account("fresh", codex(0., 7.)),
            account("late", codex(used, 1.5)),
        ]
    };
    assert_eq!(kept(&late(76.), "late"), "late");
    assert_eq!(kept(&late(77.), "late"), "fresh");
}

/// As `of`, read just now by the clock the window goes by.
fn just_read(day: f64, week: f64) -> UsageSnapshot {
    let since = ((format::now() - NOW) / 1000) as f64;
    let mut snapshot = of(day, week).unwrap();
    snapshot.checked_at += since;
    for window in &mut snapshot.windows {
        let resets = window.resets_at.as_f64().map(|at| at + since);
        window.resets_at = json!(resets);
    }
    snapshot
}

fn stage(preferences: Value, cx: &mut TestAppContext) -> (Staged, Model) {
    let status = json!({ "installed": true, "auth": "ready" });
    let used = |day: f64, week: f64| {
        let snapshot = json!(just_read(day, week));
        json!({ "checkedAt": snapshot["checkedAt"], "windows": snapshot["windows"] })
    };
    let place =
        json!({ "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" });
    let connection = |id: &str, account: &str| json!({ "id": id, "environmentId": "win", "accountId": account, "profile": "isolated" });
    let account =
        |id: &str| json!({ "id": id, "name": id, "provider": "claude", "purpose": "work" });
    let mut remembered = json!({ "lastProvider": "claude", "connectionByProvider": { "claude": "c1" },
        "balanceAccounts": true, "modelByProvider": {}, "reasoningByProvider": {} });
    let more = preferences.as_object().unwrap().clone();
    remembered.as_object_mut().unwrap().extend(more);
    let workspace = json!({
        "installation": place, "preferences": remembered,
        "fleet": { "computers": [{ "id": "pc", "name": "Desktop" }], "environments": [place],
            "accounts": [account("first"), account("second")],
            "connections": [connection("c1", "first"), connection("c2", "second")] },
        "accounts": { "statuses": { "c1": status, "c2": status },
            "usage": { "c1": used(80., 60.), "c2": used(5., 20.) } },
    });
    let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
    let model = cx.update(|cx| cx.model().clone());
    cx.run_until_parked();
    (staged, model)
}

fn weigh(balance: &mut Balance, draft: Draft, cx: &mut TestAppContext) -> String {
    cx.update(|cx| {
        balance.weigh(draft, cx);
        let next = cx.model().next.clone();
        let settings = next.read(cx).settings(cx);
        settings.connection_id.unwrap_or_default().to_string()
    })
}

fn start(model: &Model, start: Start, cx: &mut TestAppContext) {
    model.next.update(cx, |next, cx| next.start(start, cx));
}

#[gpui_kit::test]
fn a_new_chat_starts_on_the_least_used_account(cx: &mut TestAppContext) {
    let (staged, model) = stage(json!({}), cx);
    let mut balance = Balance::default();
    let empty = Draft::default();
    start(&model, Start::default(), cx);
    // Not under the pointer.
    let picking = Draft {
        picking: true,
        ..empty
    };
    assert_eq!(weigh(&mut balance, picking, cx), "c1");
    assert_eq!(weigh(&mut balance, empty, cx), "c2");
    cx.run_until_parked();
    let read = |id: &str| {
        let asked = staged.asked("read_usage").into_iter();
        asked.filter(|asked| asked["connectionId"] == id).count()
    };
    let before = [read("c1"), read("c2")];
    assert!(before.iter().all(|count| *count > 0));
    weigh(&mut balance, empty, cx);
    cx.run_until_parked();
    assert_eq!([read("c1"), read("c2")], before, "once for the chat");
    // It is no choice of the user's to remember.
    let remembered = staged.settings()["preferences"]["connectionByProvider"].clone();
    assert_eq!(remembered, json!({ "claude": "c1" }));
    // A draft written under it keeps it, and an empty one follows the accounts.
    let turn = |c1: f64, cx: &mut TestAppContext| {
        staged.answers("read_usage", move |asked| {
            let week = if asked["connectionId"] == "c1" {
                c1
            } else {
                90.
            };
            Ok(json!(just_read(5., week)))
        });
        model.accounts.update(cx, |accounts, cx| {
            for id in ["c1", "c2"] {
                let key = UsageKey {
                    provider: crate::model::Provider::Claude,
                    connection: Some(id.into()),
                    ..UsageKey::default()
                };
                accounts.read_usage(&key, true, cx);
            }
        });
        cx.run_until_parked();
    };
    turn(10., cx);
    let filled = Draft {
        filled: true,
        ..empty
    };
    assert_eq!(weigh(&mut balance, filled, cx), "c2");
    assert_eq!(weigh(&mut balance, empty, cx), "c1");
}

#[gpui_kit::test]
fn an_account_chosen_by_hand_stays(cx: &mut TestAppContext) {
    let (_, model) = stage(json!({}), cx);
    let mut balance = Balance::default();
    start(&model, Start::default(), cx);
    model.next.update(cx, |next, cx| {
        let claude = crate::model::Provider::Claude;
        next.choose_agent(claude, Some("c1".into()), cx);
    });
    assert_eq!(weigh(&mut balance, Draft::default(), cx), "c1");
    let named = Start {
        connection: Some("c1".into()),
        ..Start::default()
    };
    start(&model, named, cx);
    assert_eq!(weigh(&mut balance, Draft::default(), cx), "c1");
}

#[gpui_kit::test]
fn an_account_left_out_takes_a_new_chat_only_when_chosen(cx: &mut TestAppContext) {
    for left_out in [
        json!({ "balanceExcludedConnections": ["c2"] }),
        // As earlier releases saved it.
        json!({ "balanceExcluded": ["second"] }),
        json!({ "balanceAccounts": false }),
    ] {
        let (_, model) = stage(left_out, cx);
        start(&model, Start::default(), cx);
        let mut balance = Balance::default();
        assert_eq!(weigh(&mut balance, Draft::default(), cx), "c1");
    }
}

#[gpui_kit::test]
fn a_chat_that_moves_or_follows_again_compares_its_accounts_from_the_start(
    cx: &mut TestAppContext,
) {
    let (_, model) = stage(json!({}), cx);
    let mut balance = Balance::default();
    let filled = Draft {
        filled: true,
        ..Draft::default()
    };
    start(&model, Start::default(), cx);
    weigh(&mut balance, Draft::default(), cx);
    cx.run_until_parked();
    assert_eq!(weigh(&mut balance, Draft::default(), cx), "c2");
    let change = |change: fn(&mut Scratch), cx: &mut TestAppContext| {
        model.next.update(cx, |next, cx| {
            let open = next.scratch().unwrap().id.clone();
            next.change_scratch(&open, change, cx);
        });
    };
    let on_the_first = |scratch: &mut Scratch| {
        scratch.settings.connection_id = Some("c1".into());
    };
    // What is written under the account it settled on keeps it there.
    change(on_the_first, cx);
    assert_eq!(weigh(&mut balance, filled, cx), "c1");
    change(|scratch| scratch.balanced = false, cx);
    assert_eq!(weigh(&mut balance, filled, cx), "c1");
    change(|scratch| scratch.balanced = true, cx);
    assert_eq!(weigh(&mut balance, filled, cx), "c2");
    change(on_the_first, cx);
    change(|scratch| scratch.computer = "laptop".into(), cx);
    assert_eq!(weigh(&mut balance, filled, cx), "c2");
}
