//! What the page Time counts, and what its reader sees and does there.
use super::{
    choices::{Choices, Figure, Group, Named, Only, Per},
    facts::{Facts, Model, Source},
    picture::HIGH,
    report::{Asked, Report},
};
use crate::{
    format::{self, Millis},
    frame, look,
    model::{HasModel, Model as App, Place, Provider, staged::Staged},
    testing::{
        click, dead, focused, keys, place, places, pressed, reads, settle, silent, stage_page,
    },
    ui::{Measures, drawn},
    usage::{self, cost::period::Range, estimate::records::Cause},
};
use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const HOUR: f64 = 3600.;
const DAY: Millis = 86_400_000;

/// Noon of a Tuesday.
fn now() -> Millis {
    format::start_of_day(format::parse("2026-12-22T15:00:00.000Z").unwrap()) + DAY / 2
}

/// A reply that began `days` ago at ten and took so many hours, each of a kind.
fn reply(id: &str, days: i64, spent: &[(&str, f64)]) -> Value {
    let at = format::iso(format::start_of_day(now() - days * DAY) + 10 * 3_600_000);
    let ms = |hours: f64| (hours * HOUR * 1000.) as u64;
    let all: f64 = spent.iter().map(|(_, hours)| hours).sum();
    let told = spent.iter().filter(|(kind, _)| *kind != "nobody knows");
    let told: serde_json::Map<String, Value> = told
        .map(|(kind, hours)| ((*kind).to_owned(), json!(ms(*hours))))
        .collect();
    let mut own = json!({ "id": id, "role": "assistant", "status": "complete", "runId": id,
        "createdAt": at, "durationMs": ms(all), "blocks": [],
        "settings": { "provider": "claude", "model": "claude-opus-5-6" } });
    if !told.is_empty() {
        own["timeSpent"] = json!({ "version": 2, "revision": 1, "runId": id, "spent": told });
    }
    own
}

/// A chat of some replies in a folder.
fn chat(id: &str, folder: &str, replies: Vec<Value>) -> Value {
    let at = replies[0]["createdAt"].clone();
    let asked = json!({ "id": format!("{id}-asked"), "role": "user", "status": "complete",
        "createdAt": at, "blocks": [{ "type": "markdown", "text": "Go on" }] });
    let messages: Vec<Value> = [asked].into_iter().chain(replies).collect();
    json!({ "id": id, "title": format!("Chat {id}"), "createdAt": at, "updatedAt": at,
        "messages": messages,
        "location": { "computerId": "pc", "environmentId": "win", "path": folder },
        "settings": { "provider": "claude", "model": "claude-opus-5-6" } })
}

fn with(mut chat: Value, more: Value) -> Value {
    let more = more.as_object().cloned().unwrap();
    chat.as_object_mut().unwrap().extend(more);
    chat
}

/// These chats in a workspace whose app runs the replies that run.
fn workspace(chats: Vec<Value>) -> Value {
    let live = chats.iter().filter_map(|chat| {
        let last = chat["messages"].as_array()?.last()?;
        (last["status"] == "running").then(|| {
            json!({ "runId": last["runId"], "conversationId": chat["id"], "job": false,
                "ended": false, "seq": 0 })
        })
    });
    let live: Vec<Value> = live.collect();
    json!({
        "answers": { "live_runs": live },
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "far", "name": "Server" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "lin", "computerId": "far", "name": "Linux", "platform": "linux" },
            ],
            "accounts": [], "connections": [],
        },
        "conversations": chats,
    })
}

/// What the chats come to, as the page has it.
fn facts(chats: Vec<Value>, cx: &mut TestAppContext) -> Facts {
    cx.update(|cx| {
        format::set_locale("en-US");
        look::init(&BTreeMap::new(), None, cx);
        App::stage(workspace(chats), now(), cx);
        Facts::new(&Source::read(cx), now())
    })
}

fn asked(range: Range, figure: Figure) -> Asked {
    Asked {
        range,
        figure,
        ..Asked::default()
    }
}

/// So many hours as a figure says them, near enough.
fn hours(seconds: Option<f64>) -> Option<f64> {
    seconds.map(|seconds| (seconds / HOUR * 1000.).round() / 1000.)
}

fn worth(report: &Report, figure: Figure) -> Option<f64> {
    let tile = report.tiles.iter().find(|tile| tile.figure == figure);
    hours(tile.unwrap().value)
}

// ── What counts ─────────────────────────────────────────────────────────

#[gpui_kit::test]
fn an_average_is_of_the_chats_its_user_began_and_that_rest(cx: &mut TestAppContext) {
    let work = |id: &str, days, hours| reply(id, days, &[("commands", hours)]);
    let running = {
        let mut own = work("runs-1", 0, 9.);
        own["status"] = json!("running");
        own
    };
    let compaction = {
        let mut own = work("idle-2", 1, 0.5);
        own["idleCompact"] = json!(true);
        own
    };
    let by_workflow = {
        let mut own = chat("flow", "C:\\atlas", vec![work("flow-1", 1, 0.1)]);
        own["messages"][0]["sentBy"] = json!("workflow");
        own
    };
    let started = json!({ "startedBy": { "chatId": "two", "title": "Chat two" } });
    let apart = json!({ "startedBy": { "chatId": "two", "title": "Chat two", "apart": true } });
    let facts = facts(
        vec![
            chat(
                "one",
                "C:\\atlas",
                vec![work("one-1", 9, 1.), work("one-2", 2, 3.)],
            ),
            chat("two", "C:\\atlas", vec![work("two-1", 3, 8.)]),
            // A copy of a chat holds its replies too, and only what came after is its own.
            chat(
                "copy",
                "C:\\atlas",
                vec![work("two-1", 3, 8.), work("copy-1", 2, 6.)],
            ),
            chat(
                "idle",
                "C:\\atlas",
                vec![work("idle-1", 20, 2.), compaction],
            ),
            by_workflow,
            with(
                chat("under", "C:\\atlas", vec![work("under-1", 1, 0.1)]),
                started,
            ),
            with(
                chat("apart", "C:\\atlas", vec![work("apart-1", 1, 0.1)]),
                apart,
            ),
            chat("runs", "C:\\atlas", vec![running]),
        ],
        cx,
    );
    let named = |place: usize| facts.ids[place].as_ref();
    let chats: Vec<(&str, Option<f64>)> = facts
        .chats
        .iter()
        .map(|own| (named(own.chat), hours(Some(own.times.all()))))
        .collect();
    // By when each had its last reply, all of it counted there. What the app compacts by itself is no reply to
    // anybody, though its time was spent.
    let expected = [("idle", 2.5), ("two", 8.), ("one", 4.), ("copy", 6.)];
    assert_eq!(chats, expected.map(|(id, took)| (id, Some(took))));
    let report = Report::new(&facts, &asked(Range::Week, Figure::Average));
    assert_eq!(worth(&report, Figure::Average), Some(6.));
    assert_eq!(worth(&report, Figure::Typical), Some(6.));
    // All replies are those of every chat, by when each began.
    assert_eq!(worth(&report, Figure::All), Some(26.8));
    let of_replies = Asked {
        per: Per::Reply,
        ..asked(Range::Week, Figure::Average)
    };
    let replies = Report::new(&facts, &of_replies);
    assert_eq!(
        worth(&replies, Figure::Average),
        hours(Some(17. / 3. * HOUR))
    );
}

#[gpui_kit::test]
fn a_typical_chat_is_the_one_in_the_middle(cx: &mut TestAppContext) {
    let chats = [1., 2., 3., 90.].into_iter().enumerate();
    let chats = chats.map(|(at, took)| {
        let own = reply(&format!("{at}-1"), 20, &[("thinking", took)]);
        chat(&at.to_string(), "C:\\atlas", vec![own])
    });
    let facts = facts(chats.collect(), cx);
    let report = Report::new(&facts, &asked(Range::Month, Figure::Typical));
    assert_eq!(worth(&report, Figure::Typical), Some(2.5));
    assert_eq!(worth(&report, Figure::Average), Some(24.));
    let sum = report.picture(None).pieces.iter().flatten().next().unwrap();
    assert_eq!((hours(Some(sum.of(Group::One))), sum.count), (Some(2.5), 4));
    assert!(report.side(None).causes.is_empty() && !report.side(None).models.is_empty());
}

/// The same reply at another hour of its day.
fn at_hour(mut reply: Value, days: i64, hour: f64) -> Value {
    let at = format::start_of_day(now() - days * DAY) + (hour * 3_600_000.) as Millis;
    reply["createdAt"] = json!(format::iso(at));
    reply
}

/// A chat of one reply, `days` ago, all of it of one kind.
fn one(id: &str, days: i64, kind: &str, hours: f64) -> Value {
    chat(
        id,
        "C:\\atlas",
        vec![reply(&format!("{id}-1"), days, &[(kind, hours)])],
    )
}

/// A fork holds the replies of the chat it was made of too, which stay that one's wherever the two stand.
#[gpui_kit::test]
fn a_fork_takes_nothing_from_its_original(_: &mut TestAppContext) {
    let spent = |id: &str, days, hours| reply(id, days, &[("thinking", hours)]);
    let original = chat("original", "C:\\atlas", vec![spent("o-1", 3, 4.)]);
    let fork = with(
        chat(
            "fork",
            "C:\\atlas",
            vec![spent("o-1", 3, 4.), spent("f-1", 1, 1.)],
        ),
        json!({ "forked": true, "createdAt": format::iso(now() - 2 * DAY) }),
    );
    let took = |chats: Vec<Value>| {
        let facts = facts(chats, &mut TestAppContext::single());
        let own = facts.chats.iter();
        let own = own.map(|own| {
            (
                facts.ids[own.chat].to_string(),
                hours(Some(own.times.all())),
            )
        });
        own.collect::<Vec<_>>()
    };
    let each = [
        ("original".to_owned(), Some(4.)),
        ("fork".to_owned(), Some(1.)),
    ];
    assert_eq!(took(vec![original.clone(), fork.clone()]), each);
    assert_eq!(took(vec![fork.clone(), original]), each);
    // Nor do they become its own once that is gone, though they were spent all the same.
    assert_eq!(took(vec![fork.clone()]), each[1..]);
    let facts = facts(vec![fork], &mut TestAppContext::single());
    let report = Report::new(&facts, &asked(Range::Week, Figure::All));
    assert_eq!(worth(&report, Figure::All), Some(5.));
    let of_replies = Asked {
        per: Per::Reply,
        ..asked(Range::Week, Figure::Average)
    };
    let replies = Report::new(&facts, &of_replies);
    assert_eq!(worth(&replies, Figure::Average), Some(1.));
}

/// A fork of a fork has only what came after it too, though the clock of its computer was behind as it was made.
#[gpui_kit::test]
fn a_fork_of_a_fork_takes_nothing_either(cx: &mut TestAppContext) {
    let spent = |id: &str, days, hours| reply(id, days, &[("thinking", hours)]);
    let made = |chat: Value, from: &[&str], ago: Millis| {
        let at = format::iso(now() - ago);
        with(
            chat,
            json!({ "forked": true, "forkedFrom": from, "createdAt": at }),
        )
    };
    let first = vec![spent("o-1", 3, 4.), spent("f-1", 1, 1.)];
    let second = [first.clone(), vec![spent("s-1", 0, 2.)]].concat();
    let chats = vec![
        made(
            chat("second", "C:\\atlas", second),
            &["first", "original"],
            2 * DAY,
        ),
        made(
            chat("first", "C:\\atlas", first),
            &["original"],
            2 * DAY - 60_000,
        ),
        chat("original", "C:\\atlas", vec![spent("o-1", 3, 4.)]),
    ];
    let facts = facts(chats, cx);
    let own = facts.chats.iter();
    let own = own.map(|own| (facts.ids[own.chat].as_ref(), hours(Some(own.times.all()))));
    let each = [
        ("original", Some(4.)),
        ("first", Some(1.)),
        ("second", Some(2.)),
    ];
    assert_eq!(own.collect::<Vec<_>>(), each);
}

#[gpui_kit::test]
fn the_replies_of_a_chat_at_work_are_in_no_average(cx: &mut TestAppContext) {
    let mut runs = reply("busy-2", 0, &[("thinking", 1.)]);
    runs["status"] = json!("running");
    let busy = vec![reply("busy-1", 1, &[("thinking", 3.)]), runs];
    let facts = facts(
        vec![
            one("rests", 1, "thinking", 1.),
            chat("busy", "C:\\atlas", busy),
        ],
        cx,
    );
    for per in [Per::Chat, Per::Reply] {
        let report = Report::new(
            &facts,
            &Asked {
                per,
                ..asked(Range::Week, Figure::Average)
            },
        );
        assert_eq!(worth(&report, Figure::Average), Some(1.), "{per:?}");
        assert_eq!(worth(&report, Figure::All), Some(5.));
    }
}

/// One that a stop of the app cut off has no end on record, but worked for as long as it recorded.
#[gpui_kit::test]
fn a_chat_that_was_cut_off_counts_when_it_stopped(cx: &mut TestAppContext) {
    let mut cut = at_hour(reply("cut-1", 1, &[("thinking", 1.)]), 1, 23.5);
    cut["status"] = json!("cancelled");
    cut["durationMs"] = Value::Null;
    // What it did in its last seconds is on no record, but a stop is noted.
    let today = format::start_of_day(now());
    let mut late = at_hour(reply("late-1", 1, &[("thinking", 0.1)]), 1, 23.9);
    late["status"] = json!("cancelled");
    late["durationMs"] = Value::Null;
    late["timeSpent"]["spent"]["thinking"] = json!(350_000);
    late["cutOff"] = json!({ "at": format::iso(today + 10_000), "by": "computer" });
    let chats = [("cut", cut), ("late", late)];
    let chats = chats.map(|(id, own)| chat(id, "C:\\atlas", vec![own]));
    let facts = facts(chats.into(), cx);
    let ended = facts.chats.iter().map(|own| own.at - today);
    assert_eq!(ended.collect::<Vec<_>>(), [10_000, 1_800_000]);
}

/// The clock of another computer can be ahead: what it has just done is of now.
#[gpui_kit::test]
fn what_a_clock_has_ahead_counts_as_now(cx: &mut TestAppContext) {
    let ahead = at_hour(reply("far-1", 0, &[("thinking", 0.1)]), 0, 23.99);
    let facts = facts(vec![chat("far", "C:\\atlas", vec![ahead])], cx);
    assert_eq!((facts.replies[0].at, facts.chats[0].at), (now(), now()));
}

/// A wait that nobody recorded is no wait of nothing: it is unknown, and nothing is compared with it.
#[gpui_kit::test]
fn a_wait_that_nobody_recorded_is_unknown(_: &mut TestAppContext) {
    let waits = |was: (&str, f64), is: (&str, f64)| {
        let chats = vec![
            one("older", 30, "held", 1.),
            one("was", 9, was.0, was.1),
            one("is", 1, is.0, is.1),
        ];
        let facts = facts(chats, &mut TestAppContext::single());
        let report = Report::new(&facts, &asked(Range::Week, Figure::Computer));
        let tile = report
            .tiles
            .iter()
            .find(|own| own.figure == Figure::Computer);
        let change = report.side(None).took.of(None).change();
        (
            hours(tile.unwrap().value),
            tile.unwrap().change.clone(),
            hours(change),
        )
    };
    let none = String::new;
    assert_eq!(
        waits(("held", 1.), ("nobody knows", 3.)),
        (None, none(), None)
    );
    assert_eq!(
        waits(("nobody knows", 3.), ("held", 1.)),
        (Some(1.), none(), None)
    );
    let less = (Some(0.), "−100%".to_owned(), Some(-1.));
    assert_eq!(
        waits(("held", 1.), ("thinking", 3.)),
        less,
        "nothing waited"
    );
}

/// The same of each project: what one recorded less of now waited no less for that, though another makes up for it.
#[gpui_kit::test]
fn a_wait_is_compared_only_where_it_was_recorded_alike(cx: &mut TestAppContext) {
    let of = |id: &str, days, held: f64| {
        let spent = [("held", held), ("nobody knows", 1. - held)];
        let own = reply(&format!("{id}-{days}"), days, &spent);
        chat(&format!("{id} {days}"), &format!("C:\\{id}"), vec![own])
    };
    let chats = vec![
        one("older", 30, "held", 1.),
        of("a", 9, 0.75),
        of("b", 9, 0.25),
        of("c", 9, 0.5),
        of("a", 1, 0.25),
        of("b", 1, 0.7),
        of("c", 1, 0.5),
    ];
    let (_, cx) = open(chats, cx);
    click("time/Computer", cx);
    click("tab/Projects", cx);
    for row in [
        "a, 15m now, not known before, –",
        "b, 42m now, not known before, –",
        "c, 30m now, 30m before, 0",
    ] {
        is_read(row, cx);
    }
    // Of one of them alone nothing stands beside its wait either.
    click("time/row/win:c:\\a", cx);
    is_read("Waiting for the computer 15m", cx);
    is_read("Label –", cx);
}

/// One that failed within a second is a chat as any other, whether it recorded that or is older than such records.
#[gpui_kit::test]
fn a_chat_that_failed_at_once_counts(cx: &mut TestAppContext) {
    let took = |id: &str, kind: &str, hours| {
        chat(
            id,
            "C:\\atlas",
            vec![reply(&format!("{id}-1"), 1, &[(kind, hours)])],
        )
    };
    let second = 0.4 / HOUR;
    let chats = vec![
        took("long", "thinking", 3.),
        took("old", "nobody knows", second),
        took("new", "startup", second),
    ];
    let facts = facts(chats, cx);
    let report = Report::new(&facts, &asked(Range::Week, Figure::Average));
    assert_eq!(facts.chats.len(), 3);
    assert_eq!(worth(&report, Figure::Average), Some(1.));
}

/// A chat a day for `days`, each an hour longer than the one before from the `from`th on.
fn growing(days: i64) -> Vec<Value> {
    let own = (0..days).map(|ago| {
        let long = (days - ago) as f64 / 10.;
        let id = format!("day-{ago}");
        let spent = [
            ("thinking", 1.),
            ("commands", long),
            ("user", 0.25),
            ("held", 0.5),
        ];
        chat(
            &id,
            "C:\\atlas",
            vec![reply(&format!("{id}-1"), ago, &spent)],
        )
    });
    own.collect()
}

// ── Along the time ──────────────────────────────────────────────────────

#[gpui_kit::test]
fn a_line_ends_each_week_where_its_column_is(cx: &mut TestAppContext) {
    let facts = facts(growing(70), cx);
    for figure in Figure::ALL {
        let report = Report::new(&facts, &asked(Range::Month, figure));
        assert_eq!(report.pieces.len(), 8);
        assert_eq!(report.pieces.iter().filter(|piece| piece.before).count(), 4);
        for alone in [None, Some(Group::Work)] {
            let picture = report.picture(alone);
            let [run] = &picture.runs[..] else {
                panic!("{figure:?}: {} runs", picture.runs.len());
            };
            for (piece, sum) in report.pieces.iter().zip(&picture.pieces) {
                let end = piece.span.to.min(now());
                let moment = run.iter().find(|moment| moment.at == end).unwrap();
                assert_eq!(
                    Some(moment.sum),
                    *sum,
                    "{figure:?} {alone:?} {}",
                    piece.title
                );
            }
        }
    }
}

/// What adds up is of a whole week at every moment of a line, also as a day has only begun: it would fall each morning.
#[gpui_kit::test]
fn a_line_of_what_adds_up_does_not_fall_as_a_day_begins(cx: &mut TestAppContext) {
    let evenings = (1..40).map(|ago| {
        let own = reply(&format!("{ago}-1"), ago, &[("thinking", 1.)]);
        chat(&ago.to_string(), "C:\\atlas", vec![at_hour(own, ago, 20.)])
    });
    let facts = facts(evenings.collect(), cx);
    let report = Report::new(&facts, &asked(Range::Week, Figure::All));
    let moments = report.picture(None).runs.iter().flatten();
    let sums: Vec<_> = moments.map(|own| hours(Some(own.sum.all()))).collect();
    assert_eq!(sums, [Some(7.); 15]);
}

/// An average stands beside the one of all that the picture shows before it, what ended late on its last day as well. What
/// adds up stands beside as much as there was by this time.
#[gpui_kit::test]
fn the_level_before_is_of_what_its_picture_shows(cx: &mut TestAppContext) {
    let late = at_hour(reply("late-1", 7, &[("thinking", 8.)]), 7, 14.);
    let chats = vec![
        one("older", 40, "thinking", 1.),
        one("early", 10, "thinking", 1.),
        chat("late", "C:\\atlas", vec![late]),
        one("now", 1, "thinking", 2.),
    ];
    let facts = facts(chats, cx);
    let report = Report::new(&facts, &asked(Range::Week, Figure::Average));
    assert_eq!(hours(report.period.of(None).was), Some(4.5));
    assert_eq!(report.tiles[0].change, "−56%");
    assert_eq!(hours(report.side(None).took.of(None).change()), Some(-2.5));
    let all = Report::new(&facts, &asked(Range::Week, Figure::All));
    assert_eq!(hours(all.period.of(None).was), Some(1.));
}

/// The first piece that shows is beside what was before it as the others are, where the replies go back so far.
#[gpui_kit::test]
fn the_first_week_that_shows_has_one_before_it_too(cx: &mut TestAppContext) {
    let facts = facts(growing(70), cx);
    for range in [Range::Today, Range::Week, Range::Month] {
        let report = Report::new(&facts, &asked(range, Figure::All));
        let first = report.side(Some(0)).took.of(None);
        assert!(first.was.is_some(), "{range:?}");
    }
}

/// So is one before which the replies began only in the middle of a week.
#[gpui_kit::test]
fn the_first_week_is_beside_a_week_that_has_any(cx: &mut TestAppContext) {
    let chats = vec![one("a", 60, "thinking", 1.), one("b", 52, "thinking", 2.)];
    let facts = facts(chats, cx);
    let report = Report::new(&facts, &asked(Range::Month, Figure::Average));
    let first = report.side(Some(0)).took.of(None);
    assert_eq!(hours(first.change()), Some(1.));
}

/// What is still to come is beside nothing: it took no less than what was before it.
#[gpui_kit::test]
fn what_is_still_to_come_is_no_less(cx: &mut TestAppContext) {
    let facts = facts(vec![one("a", 0, "thinking", 1.)], cx);
    let report = Report::new(&facts, &asked(Range::Today, Figure::All));
    let to_come = report
        .pieces
        .iter()
        .position(|piece| piece.span.from > now());
    let side = report.side(to_come);
    assert_eq!((side.took.of(None).change(), &*side.against), (None, ""));
    assert!(side.causes.is_empty() && side.models.is_empty());
}

#[gpui_kit::test]
fn a_time_without_any_chat_has_no_line(cx: &mut TestAppContext) {
    let own = |id: &str, days| chat(id, "C:\\atlas", vec![reply(id, days, &[("writing", 1.)])]);
    let chats = [("old", 70), ("a", 40), ("b", 24), ("c", 2)];
    let facts = facts(chats.map(|(id, days)| own(id, days)).into(), cx);
    let report = Report::new(&facts, &asked(Range::Month, Figure::Average));
    let picture = report.picture(None);
    let runs: Vec<usize> = picture.runs.iter().map(Vec::len).collect();
    // Each shows for the seven days that count it, and the last up to now.
    assert_eq!(runs, [7, 7, 3]);
    let pieces: Vec<bool> = picture.pieces.iter().map(Option::is_some).collect();
    assert_eq!(
        pieces,
        [false, false, true, false, true, false, false, true]
    );
}

#[gpui_kit::test]
fn a_period_is_cut_into_what_has_enough_chats_to_tell(cx: &mut TestAppContext) {
    let facts = facts(growing(120), cx);
    let cut = |range| {
        let report = Report::new(&facts, &asked(range, Figure::Average));
        let before = report.pieces.iter().filter(|piece| piece.before).count();
        let joined = report
            .pieces
            .windows(2)
            .all(|two| two[0].span.to == two[1].span.from);
        assert!(joined, "nothing lies between two");
        assert!(report.pieces.last().unwrap().span.to > now());
        (before, report.pieces.len() - before)
    };
    assert_eq!(cut(Range::Today), (8, 8), "three hours each");
    assert_eq!(cut(Range::Week), (7, 7));
    assert_eq!(cut(Range::Month), (4, 4));
    assert_eq!(
        cut(Range::Quarter),
        (0, 12),
        "the chats do not go back so far"
    );
    assert_eq!(cut(Range::All), (0, 18));
    let day = Report::new(&facts, &asked(Range::Today, Figure::Average));
    let plain = |text: &str| text.replace('\u{202f}', " ");
    let named = |at: usize| (plain(&day.pieces[at].mark), plain(&day.pieces[at].title));
    assert_eq!(named(0), ("12 AM".into(), "Yesterday, 12 AM – 3 AM".into()));
    assert_eq!(named(11), ("9 AM".into(), "Today, 9 AM – 12 PM".into()));
    let week = Report::new(&facts, &asked(Range::Week, Figure::Average));
    let of = week.pieces[6..].iter();
    let marks: Vec<&str> = of.clone().map(|own| own.mark.as_ref()).collect();
    let days = ["Tue", "Wed", "Thu", "Fri", "Sat", "Sun", "Mon", "Today"];
    assert_eq!(marks, days);
    let titles: Vec<&str> = of.map(|own| own.title.as_ref()).collect();
    assert_eq!((titles[0], titles[7]), ("Tue, Dec 15", "Today, Dec 22"));
}

// ── What made the difference ────────────────────────────────────────────

#[gpui_kit::test]
fn the_causes_add_up_to_the_difference(cx: &mut TestAppContext) {
    let mut chats = growing(56);
    let old = [("nobody knows", 3.)];
    chats.push(chat("old", "C:\\atlas", vec![reply("old-1", 40, &old)]));
    let facts = facts(chats, cx);
    let report = Report::new(&facts, &asked(Range::Month, Figure::Average));
    let side = report.side(None);
    assert_eq!(
        (&*side.name, &*side.against),
        ("These 4 weeks", "against the 4 weeks before")
    );
    let all: f64 = side.causes.iter().filter_map(|row| row.took.change()).sum();
    let whole = side.took.of(None).change().unwrap();
    assert!((all - whole).abs() < 0.01, "{all} and {whole}");
    let named: Vec<Cause> = side.causes.iter().map(|row| row.of).collect();
    // The one that changed most first, and what nobody recorded last, whatever it came to.
    assert_eq!(
        (named[0], *named.last().unwrap()),
        (Cause::Work, Cause::Unknown)
    );
    let shares: f64 = side.shares.iter().map(|(_, share)| share).sum();
    assert!((shares - 1.).abs() < 1e-9);
    // A chat that told nothing of its causes takes no part in what one of them is alone.
    let waits = side.took.of(Some(Group::Hold));
    assert_eq!(
        (hours(waits.now), hours(waits.was)),
        (Some(0.75), Some(0.75))
    );
}

/// What took part before and does no more made a difference as well.
#[gpui_kit::test]
fn what_is_gone_is_among_the_differences(cx: &mut TestAppContext) {
    let of = |id: &str, folder: &str, days, took| {
        chat(
            id,
            folder,
            vec![reply(&format!("{id}-1"), days, &[("thinking", took)])],
        )
    };
    let chats = vec![
        of("older", "C:\\older", 30, 1.),
        of("a", "C:\\gone", 9, 3.),
        of("b", "C:\\atlas", 1, 2.),
    ];
    let facts = facts(chats, cx);
    let report = Report::new(&facts, &asked(Range::Week, Figure::All));
    let side = report.side(None);
    let rows = side.projects.iter();
    let rows = rows.map(|row| {
        (
            facts.projects[row.of].name.as_ref(),
            hours(row.took.change()),
        )
    });
    let rows: Vec<_> = rows.collect();
    assert_eq!(rows, [("atlas", Some(2.)), ("gone", Some(-3.))]);
    assert_eq!(hours(side.took.of(None).change()), Some(-1.));
    // Of none there is no average, and so nothing that made a difference to it.
    let report = Report::new(&facts, &asked(Range::Week, Figure::Average));
    let empty = report.side(Some(5));
    assert!(empty.took.of(None).was.is_some() && empty.took.of(None).now.is_none());
    let rows = [empty.causes.len(), empty.models.len(), empty.projects.len()];
    assert_eq!(rows, [0; 3]);
}

/// What a chat recorded of its time shows, also where most of it was before anything was recorded.
#[gpui_kit::test]
fn what_was_recorded_of_a_chat_shows_alone(cx: &mut TestAppContext) {
    let replies = vec![
        reply("both-1", 2, &[("nobody knows", 3.)]),
        reply("both-2", 1, &[("thinking", 2.)]),
    ];
    let facts = facts(vec![chat("both", "C:\\atlas", replies)], cx);
    let report = Report::new(&facts, &asked(Range::Week, Figure::Average));
    let shown = report.picture(Some(Group::Model)).pieces.iter().flatten();
    let shown: Vec<_> = shown.map(|sum| hours(Some(sum.of(Group::Model)))).collect();
    assert_eq!(shown, [Some(2.)]);
}

#[gpui_kit::test]
fn a_piece_is_beside_the_one_before_it_and_the_last_where_nothing_is_older(
    cx: &mut TestAppContext,
) {
    let facts = facts(growing(40), cx);
    let report = Report::new(&facts, &asked(Range::Quarter, Figure::Average));
    assert_eq!(report.turn, None);
    let last = report.pieces.len() - 1;
    let (rest, week) = (report.side(None), report.side(Some(last)));
    assert_eq!((&rest.name, &rest.causes), (&week.name, &week.causes));
    assert_eq!(&*rest.against, "against the week before");
    // What is not beside anything is of all the time that shows.
    assert_eq!(report.longest(None).len(), 40);
    assert_ne!(rest.shares, week.shares);
    // Each day is a tenth of an hour longer than the one before.
    assert_eq!(hours(rest.took.of(None).change()), Some(0.7));
    let first = report.side(Some(0));
    assert_eq!((&*first.against, first.took.of(None).was), ("", None));
    let begins = report.pieces[3].span.from;
    assert_eq!(report.lit(Some(begins)), Some(3));
    assert_eq!(report.lit(Some(begins + 1)), None);
    // Its longest chats are those of it alone.
    let longest = report.longest(Some(last));
    assert_eq!(longest.len(), 7);
    assert_eq!(facts.ids[longest[0].0], "day-0");
}

#[gpui_kit::test]
fn a_day_that_goes_on_is_beside_as_much_of_the_one_before(cx: &mut TestAppContext) {
    let early = |id: &str, days| chat(id, "C:\\atlas", vec![reply(id, days, &[("writing", 1.)])]);
    // In the evening, later than it is today.
    let late = |id: &str, days| {
        let mut own = early(id, days);
        let at = format::start_of_day(now() - days * DAY) + 20 * 3_600_000;
        own["messages"][1]["createdAt"] = json!(format::iso(at));
        own
    };
    let chats = vec![early("a", 0), early("b", 1), late("c", 1), early("d", 2)];
    let facts = facts(chats, cx);
    let side = |figure| {
        let report = Report::new(&facts, &asked(Range::Week, figure));
        let side = report.side(None);
        let took = side.took.of(None);
        (side.against.to_string(), hours(took.now), hours(took.was))
    };
    let all = (
        "against the day before, by this time".into(),
        Some(1.),
        Some(1.),
    );
    assert_eq!(side(Figure::All), all);
    // What one of them takes is no less for that.
    let average = ("against the day before".into(), Some(1.), Some(1.));
    assert_eq!(side(Figure::Average), average);
    let report = Report::new(&facts, &asked(Range::Week, Figure::All));
    let whole = report.side(Some(5)).took.of(None);
    assert_eq!((hours(whole.now), hours(whole.was)), (Some(2.), Some(1.)));
}

#[gpui_kit::test]
fn what_stands_below_is_of_the_last_that_has_any(cx: &mut TestAppContext) {
    let own = |id: &str, days| chat(id, "C:\\atlas", vec![reply(id, days, &[("writing", 1.)])]);
    let facts = facts(vec![own("a", 4), own("b", 3)], cx);
    let report = Report::new(&facts, &asked(Range::Week, Figure::Average));
    assert_eq!(&*report.side(None).name, "Sat, Dec 19");
    assert_eq!(hours(report.side(None).took.of(None).change()), Some(0.));
}

#[gpui_kit::test]
fn models_and_projects_are_listed_each_within_the_others_choice(cx: &mut TestAppContext) {
    let of = |id: &str, folder: &str, model: &str, days, took| {
        let mut own = reply(&format!("{id}-1"), days, &[("thinking", took)]);
        own["settings"]["model"] = json!(model);
        chat(id, folder, vec![own])
    };
    let far = json!({ "location": { "computerId": "far", "environmentId": "lin",
        "path": "/home/me/atlas" } });
    let nowhere = json!({ "location": { "computerId": "pc", "environmentId": "win", "path": "" } });
    let (opus, fable) = ("claude-opus-5-6", "claude-fable-5-2");
    let facts = facts(
        vec![
            of("a", "C:\\atlas", opus, 1, 4.),
            of("b", "c:/Atlas/", fable, 2, 1.),
            of("c", "C:\\lantern", fable, 2, 2.),
            of("d", "C:\\atlas", fable, 9, 3.),
            with(of("e", "", opus, 1, 0.5), far),
            with(of("f", "", opus, 1, 0.25), nowhere),
            // One that is known by the name its catalog has for it is the same model.
            of("g", "C:\\atlas", "Opus 5.6", 1, 4.),
            of("old", "C:\\gone", opus, 20, 4.),
        ],
        cx,
    );
    let names = |only: Only| {
        let asked = Asked {
            only,
            ..asked(Range::Week, Figure::Average)
        };
        let report = Report::new(&facts, &asked);
        let side = report.side(None);
        let models = side
            .models
            .iter()
            .map(|row| (facts.models[row.of].name.to_string(), row));
        let models = models.map(|(name, row)| (name, hours(row.took.now), hours(row.took.was)));
        let projects = side.projects.iter().map(|row| {
            let project = &facts.projects[row.of];
            let on = project.more.as_ref().map(|on| format!(" on {on}"));
            (
                format!("{}{}", project.name, on.unwrap_or_default()),
                row.count[0],
            )
        });
        (models.collect::<Vec<_>>(), projects.collect::<Vec<_>>())
    };
    let own = |names: &[(&str, usize)]| -> Vec<(String, usize)> {
        names
            .iter()
            .map(|(name, count)| ((*name).to_owned(), *count))
            .collect()
    };
    let (models, projects) = names(Only::default());
    let all = [
        ("Opus 5.6".to_owned(), hours(Some(8.75 / 4. * HOUR)), None),
        ("Fable 5.2".to_owned(), Some(1.5), Some(3.)),
    ];
    assert_eq!(models, all);
    // A folder is one however it is written, and says where it is if that is not here.
    let folders = [
        ("atlas", 3),
        ("lantern", 1),
        ("atlas on Server", 1),
        ("Standalone", 1),
    ];
    assert_eq!(projects, own(&folders));
    let fable = Model {
        provider: Provider::Claude,
        name: "Fable 5.2".into(),
    };
    let (models, projects) = names(Only {
        model: Some(fable),
        project: None,
    });
    assert_eq!(models.len(), 2, "the others can still be chosen");
    assert_eq!(projects, own(&[("lantern", 1), ("atlas", 1)]));
    // One that is gone by now has nothing, and the page says so rather than show all of them.
    let (models, _) = names(Only {
        model: None,
        project: Some(Named {
            key: "win:c:\\gone".into(),
            name: "gone".into(),
        }),
    });
    assert!(models.is_empty());
}

/// Folders that are called alike say what they are in, as far up as tells them apart, and chats without a folder are one
/// kind wherever they are, which the root of a computer is not.
#[gpui_kit::test]
fn projects_of_one_name_are_told_apart(cx: &mut TestAppContext) {
    let at = |id: &str, environment: &str, path: &str| {
        let computer = if environment == "lin" { "far" } else { "pc" };
        let location =
            json!({ "computerId": computer, "environmentId": environment, "path": path });
        with(one(id, 1, "thinking", 1.), json!({ "location": location }))
    };
    let facts = facts(
        vec![
            at("a", "win", "C:\\one\\packages\\web"),
            at("b", "win", "C:\\two\\packages\\Web"),
            at("c", "win", "C:\\two\\apps\\web\\"),
            at("d", "lin", "/srv/web"),
            at("e", "lin", "/"),
            at("f", "lin", ""),
            at("g", "win", ""),
        ],
        cx,
    );
    let named: Vec<_> = facts.projects.iter().map(|own| own.named()).collect();
    let names = [
        "web · one/packages",
        "Web · two/packages",
        "web · apps",
        "web · Server",
        "/ · Server",
        "Standalone",
    ];
    assert_eq!(named, names);
}

// ── What a reader sees and does ─────────────────────────────────────────

fn open(chats: Vec<Value>, cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let staged = cx.update(|cx| {
        format::set_locale("en-US");
        let staged = App::stage(workspace(chats), now(), cx);
        frame::go_usage("time", cx);
        staged
    });
    let cx = stage_page(cx, usage::page);
    settle(cx);
    (staged, cx)
}

#[track_caller]
fn is_read(text: &str, cx: &mut VisualTestContext) {
    let read = reads(cx);
    let is = read.iter().any(|line| line.contains(text));
    assert!(is, "nothing reads {text}: {read:#?}");
}

#[track_caller]
fn is_not_read(text: &str, cx: &mut VisualTestContext) {
    let read = reads(cx);
    let is = read.iter().any(|line| line.contains(text));
    assert!(!is, "{text} is read: {read:#?}");
}

/// The rows of the list that shows, by their keys.
fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    let mut rows = places("time/row/", cx);
    rows.sort_by(|(_, one), (_, other)| one.top().partial_cmp(&other.top()).unwrap());
    let rows = rows.into_iter();
    rows.map(|(name, _)| name.trim_start_matches("time/row/").to_owned())
        .collect()
}

#[gpui_kit::test]
fn a_week_that_is_pressed_is_what_stands_below(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(56), cx);
    click("tab/4 weeks", cx);
    for text in [
        "Average chat",
        "Typical chat",
        "The 4 weeks before",
        "These 4 weeks",
        "What made the difference",
        "against the 4 weeks before",
        "Waiting for the computer",
        "Longest chats",
    ] {
        is_read(text, cx);
    }
    assert_eq!(rows(cx)[0], "Work");
    assert_eq!(silent(cx), Vec::<String>::new());
    assert_eq!(dead(cx), Vec::<String>::new());
    // By its name, and by the picture itself.
    click("time/piece/6", cx);
    is_read("against the week before", cx);
    let is_lit = |week: &str, cx: &mut VisualTestContext| {
        let all = pressed(cx);
        assert!(all.iter().any(|own| own.starts_with(week)), "{all:?}");
    };
    is_lit("Dec 9 – Dec 15", cx);
    let plot = places("time/plot/", cx).remove(0).1;
    cx.simulate_click(
        point(plot.right() - px(20.), plot.center().y),
        Modifiers::default(),
    );
    settle(cx);
    is_lit("Dec 16 – Dec 22", cx);
    assert_eq!(silent(cx), Vec::<String>::new());
    click("time/lit", cx);
    is_read("against the 4 weeks before", cx);
    assert!(place("time/lit", cx).is_none());
}

#[gpui_kit::test]
fn columns_stand_where_the_lines_did(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(56), cx);
    click("tab/4 weeks", cx);
    let lies = |cx: &mut VisualTestContext| {
        let plot = places("time/plot/", cx).remove(0).1;
        (plot, place("time/piece/3", cx), place("time/row/Work", cx))
    };
    // What stands within the picture.
    let within = |cx: &mut VisualTestContext| -> Vec<String> {
        let plot = places("time/plot/", cx).remove(0).1;
        let texts = cx.update(|window, _| window.drawn_texts());
        let own = texts
            .into_iter()
            .filter(|(_, at)| plot.contains(&at.center()));
        own.map(|(text, _)| text).collect()
    };
    let before = lies(cx);
    assert_eq!(before.0.size.height, px(HIGH));
    assert_eq!(within(cx), Vec::<String>::new());
    click("time/picture", cx);
    assert_eq!(lies(cx), before, "nothing moves with it");
    // What each came to stands above it, and is read as its week is.
    let sums = [
        "2h 9m", "2h 51m", "3h 33m", "4h 15m", "4h 57m", "5h 38m", "6h 21m", "7h 3m",
    ];
    assert_eq!(within(cx), sums);
    assert_eq!(silent(cx), Vec::<String>::new());
    is_read("Button Over time", cx);
    click("time/picture", cx);
    assert!(!within(cx).iter().any(|own| sums.contains(&&**own)));
}

#[gpui_kit::test]
fn the_pointer_is_told_what_stands_there(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(56), cx);
    click("tab/4 weeks", cx);
    let plot = places("time/plot/", cx).remove(0).1;
    assert!(place("time/told", cx).is_none());
    cx.simulate_mouse_move(
        plot.center() + point(px(90.), px(20.)),
        None,
        Modifiers::default(),
    );
    settle(cx);
    let tip = place("time/told", cx).unwrap();
    let texts = cx.update(|window, _| window.drawn_texts());
    let told: Vec<_> = texts
        .iter()
        .filter(|(_, at)| tip.contains(&at.center()))
        .collect();
    let tells = |own: &str| told.iter().any(|(text, _)| text.contains(own));
    assert!(
        tells("the week up to Nov 30") && tells("7 chats") && tells("Commands"),
        "{told:?}"
    );
    assert!(
        tip.left() >= plot.left() && tip.right() <= plot.right() && tip.bottom() <= plot.bottom()
    );
    cx.simulate_mouse_move(
        plot.center() + point(px(0.), px(400.)),
        None,
        Modifiers::default(),
    );
    settle(cx);
    assert!(place("time/told", cx).is_none(), "it goes with the pointer");
}

#[gpui_kit::test]
fn one_color_and_one_model_can_stand_alone(cx: &mut TestAppContext) {
    let mut chats = growing(56);
    for own in chats.iter_mut().step_by(2) {
        own["messages"][1]["settings"]["model"] = json!("claude-fable-5-2");
    }
    let (_, cx) = open(chats, cx);
    click("tab/4 weeks", cx);
    let figure = |cx: &mut VisualTestContext| {
        let all = reads(cx);
        let own = all.iter().find(|line| line.contains("Average chat"));
        own.unwrap().clone()
    };
    let whole = figure(cx);
    click("time/row/User", cx);
    // Both waits have one color.
    let on = |cx: &mut VisualTestContext| {
        let all = pressed(cx).into_iter();
        all.filter(|own| own.contains("Waiting for") && own.contains("before"))
            .count()
    };
    assert_eq!(on(cx), 2);
    assert_eq!(figure(cx), whole, "the figures are of all of it");
    click("time/only/Waiting", cx);
    assert_eq!(on(cx), 0);
    click("tab/Models", cx);
    assert_eq!(rows(cx), ["Fable 5.2", "Opus 5.6"]);
    click("time/row/Opus 5.6", cx);
    assert_eq!(rows(cx).len(), 2, "the other can still be chosen");
    assert_ne!(figure(cx), whole);
    click("only model", cx);
    assert_eq!(figure(cx), whole);
    // A typical chat is told apart by no cause.
    click("tab/Causes", cx);
    click("time/Typical", cx);
    assert!(place("tab/Causes", cx).is_none() && place("time/only/Waiting", cx).is_none());
    click("tab/Projects", cx);
    assert_eq!(rows(cx), ["win:c:\\atlas"]);
    click("time/Average", cx);
    click("tab/Per reply", cx);
    is_read("Average reply", cx);
    assert_eq!(silent(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn many_projects_show_a_few_until_all_are_asked_for(cx: &mut TestAppContext) {
    let chats = (0..14).map(|at| {
        let own = reply(
            &format!("{at}-1"),
            1,
            &[("thinking", 7. - f64::from(at) / 2.)],
        );
        chat(&at.to_string(), &format!("C:\\project-{at}"), vec![own])
    });
    let (_, cx) = open(chats.collect(), cx);
    click("tab/Projects", cx);
    assert_eq!(rows(cx).len(), 8);
    is_read("Show 6 more", cx);
    click("time/more", cx);
    assert_eq!(rows(cx).len(), 14);
    click("time/more", cx);
    assert_eq!(rows(cx).len(), 8);
}

#[gpui_kit::test]
fn nothing_yet_is_said_and_one_chat_shows(cx: &mut TestAppContext) {
    let (staged, cx) = open(Vec::new(), cx);
    is_read("No replies yet.", cx);
    for text in ["Average chat", "Per reply", "What made the difference"] {
        is_not_read(text, cx);
    }
    assert!(places("time/plot/", cx).is_empty());
    assert_eq!(silent(cx), Vec::<String>::new());
    drop(staged);
}

#[gpui_kit::test]
fn a_page_of_one_chat_says_what_it_can(cx: &mut TestAppContext) {
    let one = chat(
        "one",
        "C:\\atlas",
        vec![reply("one-1", 1, &[("thinking", 2.)])],
    );
    let (_, cx) = open(vec![one], cx);
    is_read("2h 0m", cx);
    // Nothing was before it that it could differ from.
    is_read("Where the time went", cx);
    is_read("Model, 2h 0m", cx);
    is_not_read("against", cx);
    for page in ["Today", "4 weeks", "12 weeks", "All", "7 days"] {
        click(&format!("tab/{page}"), cx);
        assert_eq!(silent(cx), Vec::<String>::new(), "{page}");
        assert_eq!(dead(cx), Vec::<String>::new(), "{page}");
    }
}

#[gpui_kit::test]
fn the_keyboard_lights_a_week_and_a_chat_opens_with_its_time(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(56), cx);
    click("tab/4 weeks", cx);
    for _ in 0..80 {
        keys("tab", cx);
        if focused(cx).is_some_and(|own| own == "time/piece/7") {
            break;
        }
    }
    assert_eq!(focused(cx).as_deref(), Some("time/piece/7"));
    keys("enter", cx);
    is_read("against the week before", cx);
    click("time/day-0", cx);
    let shown = cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(shown, Place::Chat("day-0".into()));
    // What was chosen is as it was left.
    cx.update(|_, cx| frame::go_usage("time", cx));
    settle(cx);
    assert!(place("time/lit", cx).is_some());
}

/// Folders and chats are called by whole sentences and by single words of any length. The name gives way then, and no
/// number beside it does, nor what is chosen above.
#[gpui_kit::test]
fn numbers_stand_whole_beside_names_of_any_length(_: &mut TestAppContext) {
    let stands = |name: &str| -> Vec<(String, Bounds<Pixels>)> {
        let mut cx = TestAppContext::single();
        let mut chats = growing(56);
        for own in chats.iter_mut().step_by(2) {
            own["location"]["path"] = json!(format!("C:\\{name}"));
            own["title"] = json!(name);
        }
        let (_, cx) = open(chats, &mut cx);
        click("tab/4 weeks", cx);
        click("tab/Projects", cx);
        let key = format!("time/row/win:c:\\{}", name.to_lowercase());
        click(&key, cx);
        assert!(place("only project", cx).is_some());
        cx.update(|window, _| window.drawn_texts())
            .into_iter()
            .filter(|(text, _)| !text.contains("Wind") && !["…", "×"].contains(&&**text))
            .collect()
    };
    let short = stands("Wind");
    let sentence = "Wind of every station by the hour, with its gaps, its gusts and its nights, wherever a reading is \
                    missing, whoever asks for it and whatever shows it";
    for name in [sentence, &sentence.replace([' ', ','], "")] {
        for (is, was) in stands(name).iter().zip(&short) {
            assert_eq!(is, was);
        }
    }
}

/// What is chosen shows for as long as it holds, and can be let go of there.
#[gpui_kit::test]
fn a_color_that_is_chosen_can_be_let_go_of_wherever_it_is_none(cx: &mut TestAppContext) {
    let chats = vec![
        one("model", 10, "thinking", 1.),
        one("work", 0, "commands", 1.),
    ];
    let (_, cx) = open(chats, cx);
    click("tab/4 weeks", cx);
    click("time/only/Model", cx);
    click("tab/Today", cx);
    assert!(
        pressed(cx).iter().any(|own| own.starts_with("Model")),
        "{:?}",
        pressed(cx)
    );
    click("time/only/Model", cx);
    is_read("Commands 100%", cx);
}

/// A project holds as what was chosen though its last chat is gone, and can be let go of.
#[gpui_kit::test]
fn a_project_whose_chats_are_gone_can_be_let_go_of(cx: &mut TestAppContext) {
    let (_, cx) = open(vec![one("here", 1, "thinking", 1.)], cx);
    let gone = Named {
        key: "win:c:\\gone".into(),
        name: "gone".into(),
    };
    cx.update(|_, cx| super::chooses(|own| own.only.project = Some(gone), cx));
    settle(cx);
    is_read("No chat ended then.", cx);
    is_read("Show every project, not only gone", cx);
    click("only project", cx);
    is_read("Model, 1h 0m", cx);
}

/// A few of the chats that took longest show, and more of them as they are asked for.
#[gpui_kit::test]
fn every_chat_can_be_asked_for(cx: &mut TestAppContext) {
    let chats = (0..70).map(|at| {
        one(
            &format!("chat-{at}"),
            1,
            "thinking",
            7. - f64::from(at) / 10.,
        )
    });
    let (_, cx) = open(chats.collect(), cx);
    cx.simulate_resize(size(px(1200.), px(4000.)));
    settle(cx);
    let shown = |cx: &mut VisualTestContext| places("time/chat-", cx).len();
    assert_eq!(shown(cx), 8);
    assert!(place("time/fewer-chats", cx).is_none());
    is_read("Show 50 more", cx);
    click("time/more-chats", cx);
    assert_eq!(shown(cx), 58);
    is_read("Show 12 more", cx);
    click("time/more-chats", cx);
    assert_eq!(shown(cx), 70);
    assert!(place("time/more-chats", cx).is_none());
    click("time/fewer-chats", cx);
    assert_eq!(shown(cx), 8);
}

/// The list of the projects stands beside what each had before, also where the one that is chosen had nothing.
#[gpui_kit::test]
fn a_project_without_a_before_leaves_the_others_theirs(cx: &mut TestAppContext) {
    let of = |id: &str, folder: &str, days, took| {
        let own = reply(&format!("{id}-1"), days, &[("thinking", took)]);
        chat(id, folder, vec![own])
    };
    let chats = vec![
        of("older", "C:\\a", 30, 1.),
        of("a", "C:\\a", 9, 3.),
        of("b", "C:\\b", 9, 2.),
        of("b2", "C:\\b", 1, 1.),
        of("c", "C:\\c", 1, 2.),
    ];
    let (_, cx) = open(chats, cx);
    click("tab/Projects", cx);
    let rows = [
        "c, 2h 0m now, none before, new",
        "b, 1h 0m now, 2h 0m before, −1h 0m",
        "a, none now, 3h 0m before, gone",
    ];
    rows.iter().for_each(|row| is_read(row, cx));
    click("time/row/win:c:\\c", cx);
    rows.iter().for_each(|row| is_read(row, cx));
    // What its own time went to has nothing beside it.
    click("tab/Causes", cx);
    is_read("Where the time went", cx);
    is_read("Model, 2h 0m", cx);
}

/// Waits of less than a second each are told where there is nothing longer.
#[gpui_kit::test]
fn short_waits_are_told_where_there_are_no_longer_ones(cx: &mut TestAppContext) {
    let chats = (0..5).map(|at| {
        let own = reply(
            &format!("{at}-1"),
            1,
            &[("held", 0.8 / HOUR), ("thinking", 1.)],
        );
        chat(&at.to_string(), &format!("C:\\{at}"), vec![own])
    });
    let (_, cx) = open(chats.collect(), cx);
    click("time/Computer", cx);
    is_read("Waiting for the computer 4s", cx);
    click("tab/Projects", cx);
    assert_eq!(rows(cx).len(), 5);
}

/// Where nothing waited, that is what it says: there were replies.
#[gpui_kit::test]
fn nothing_that_waited_is_told_as_that(cx: &mut TestAppContext) {
    let (_, cx) = open(
        vec![one("a", 9, "held", 1.), one("b", 1, "thinking", 1.)],
        cx,
    );
    click("time/Computer", cx);
    click("tab/Projects", cx);
    is_not_read("No reply then.", cx);
}

/// Where nothing was for long there is nothing to tell at the pointer, rather than what was years away.
#[gpui_kit::test]
fn an_empty_time_tells_nothing_at_the_pointer(cx: &mut TestAppContext) {
    let (_, cx) = open(
        vec![
            one("long ago", 900, "thinking", 1.),
            one("now", 1, "thinking", 1.),
        ],
        cx,
    );
    click("tab/All", cx);
    let plot = places("time/plot/", cx).remove(0).1;
    cx.simulate_mouse_move(plot.center(), None, Modifiers::default());
    settle(cx);
    assert!(place("time/told", cx).is_none());
    cx.simulate_mouse_move(
        plot.bottom_left() + point(px(2.), px(-4.)),
        None,
        Modifiers::default(),
    );
    settle(cx);
    let texts = cx.update(|window, _| window.drawn_texts());
    assert!(
        texts.iter().any(|(text, _)| text.contains("2024")),
        "of which year it is"
    );
}

/// Every piece can be reached by the keyboard, however few of their names have room.
#[gpui_kit::test]
fn a_narrow_ruler_has_all_its_pieces(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(120), cx);
    click("tab/12 weeks", cx);
    cx.simulate_resize(size(px(380.), px(2000.)));
    settle(cx);
    assert_eq!(places("time/piece/", cx).len(), 12);
    assert_eq!(silent(cx), Vec::<String>::new());
    let mut went = Vec::new();
    for _ in 0..60 {
        keys("tab", cx);
        let own = focused(cx).filter(|own| own.starts_with("time/piece/"));
        went.extend(own.map(|own| own.to_string()));
    }
    let all: Vec<String> = (0..12).map(|at| format!("time/piece/{at}")).collect();
    assert_eq!(went[..12], all);
}

/// A page whose chat at work took more than the one above it while it was looked at.
fn overtaken(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let mut works = reply("works-1", 0, &[("thinking", 1.)]);
    works["status"] = json!("running");
    let works = chat("works", "C:\\works", vec![works]);
    let (staged, cx) = open(vec![one("long", 0, "thinking", 2.), works], cx);
    click("time/All", cx);
    click("tab/Projects", cx);
    let spent = json!({ "thinking": 18_000_000 });
    let ledger = json!({ "version": 2, "revision": 2, "runId": "works-1", "spent": spent });
    let news = json!({ "kind": "timespent", "timeSpent": ledger });
    staged.says("works-1", vec![news]);
    cx.executor().advance_clock(Duration::from_secs(6));
    settle(cx);
    is_read("Chat works 5h 0m", cx);
    (staged, cx)
}

/// Whether the one at work is the first of the projects, and of the chats.
fn is_first(cx: &mut VisualTestContext) -> [bool; 2] {
    let project = rows(cx)[0] == "win:c:\\works";
    let [works, long] = ["time/works", "time/long"].map(|own| place(own, cx).unwrap().top());
    [project, works < long]
}

/// A row stays where it is while it is looked at, though another has more by now. Chosen anew, or seen again after
/// another page, those with the most come first.
#[gpui_kit::test]
fn rows_stay_where_they_are_while_one_looks(_: &mut TestAppContext) {
    let chosen: fn(&mut VisualTestContext) = |cx| {
        click("time/Average", cx);
        click("time/All", cx);
    };
    let seen: fn(&mut VisualTestContext) = |cx| {
        for page in ["costs", "time"] {
            cx.update(|_, cx| frame::go_usage(page, cx));
            settle(cx);
        }
    };
    for anew in [chosen, seen] {
        let mut cx = TestAppContext::single();
        let (_staged, cx) = overtaken(&mut cx);
        assert_eq!(is_first(cx), [false; 2]);
        anew(cx);
        assert_eq!(is_first(cx), [true; 2]);
    }
}

/// A press on a row is about its chats, and leaves the list under the pointer as it stands.
#[gpui_kit::test]
fn a_press_on_a_row_leaves_its_list(cx: &mut TestAppContext) {
    let (_staged, cx) = overtaken(cx);
    for only in [true, false] {
        click("time/row/win:c:\\works", cx);
        assert_eq!(place("only project", cx).is_some(), only);
        assert_eq!(rows(cx), ["win:c:\\atlas", "win:c:\\works"]);
    }
}

/// The narrowest window holds all of the page, as a wide one does.
#[gpui_kit::test]
fn a_page_of_any_width_holds_all_of_it(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(56), cx);
    click("tab/4 weeks", cx);
    for wide in [360., 380., 430., 500., 640., 800., 1300.] {
        cx.simulate_resize(size(px(wide), px(2000.)));
        settle(cx);
        for name in [
            "tab/All",
            "tab/Per reply",
            "time/Typical",
            "time/Computer",
            "time/picture",
            "time/piece/7",
            "tab/Projects",
            "time/row/Work",
        ] {
            let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
            let is_within = at.left() >= px(0.) && at.right() <= px(wide);
            assert!(is_within, "{name} lies at {at:?} in a page {wide} wide");
        }
        let plot = places("time/plot/", cx).remove(0).1;
        // What is drawn in it is as wide as it is.
        let last = place("time/piece/7", cx).unwrap();
        let is_whole = (last.right() - plot.right()).abs() < px(1.);
        assert!(is_whole, "{last:?} of {plot:?} in a page {wide} wide");
        for along in [0.02, 0.3, 0.49, 0.51, 0.7, 0.98] {
            let to = point(plot.left() + plot.size.width * along, plot.center().y);
            cx.simulate_mouse_move(to, None, Modifiers::default());
            settle(cx);
            let tip = place("time/told", cx);
            let is_within = tip.is_some_and(|tip| tip.left() >= px(0.) && tip.right() <= px(wide));
            assert!(
                is_within,
                "{tip:?} at {to:?} of {plot:?} in a page {wide} wide"
            );
        }
        cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::default());
        settle(cx);
        let head = place("time/picture/part", cx);
        let texts = cx.update(|window, _| window.drawn_texts());
        for (nth, (text, at)) in texts.iter().enumerate() {
            let over = texts[nth + 1..].iter().find(|(_, other)| {
                let both = at.intersect(other).size;
                both.width > px(1.) && both.height > px(4.)
            });
            assert!(
                over.is_none(),
                "{text} at {at:?} lies on {over:?} in a page {wide} wide, {head:?}"
            );
        }
    }
}

/// Chats at work tell something all the time. What shows goes by what that comes to, which is looked at every few
/// seconds.
#[gpui_kit::test]
fn what_chats_tell_draws_nothing_that_stays_the_same(cx: &mut TestAppContext) {
    let (_, cx) = open(growing(20), cx);
    let tells = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |_, cx| cx.notify());
        });
        cx.executor().advance_clock(Duration::from_secs(6));
        cx.run_until_parked();
    };
    // Once for what showing it asked for.
    tells(cx);
    drawn();
    tells(cx);
    // The page looks what its chats are called by now, and draws none of its parts for that.
    let parts = drawn();
    let parts: Vec<_> = parts
        .keys()
        .filter(|name| name.starts_with("usage/time/"))
        .collect();
    assert_eq!(parts, Vec::<&String>::new());
}

/// Averages are of chats that ended, so what one at work takes draws the figures anew, and those that took longest.
#[gpui_kit::test]
fn a_chat_at_work_leaves_the_rest_as_it_was_drawn(cx: &mut TestAppContext) {
    let mut works = reply("works-1", 0, &[("thinking", 1.)]);
    works["status"] = json!("running");
    let mut chats = growing(20);
    chats.push(chat("works", "C:\\atlas", vec![works]));
    let (staged, cx) = open(chats, cx);
    is_read("Chat works 1h 0m", cx);
    drawn();
    let spent = json!({ "thinking": 7_200_000, "commands": 600_000 });
    let ledger = json!({ "version": 2, "revision": 2, "runId": "works-1", "spent": spent });
    let news = json!({ "kind": "timespent", "timeSpent": ledger });
    staged.says("works-1", vec![news]);
    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    let parts = drawn();
    let parts = parts.keys().filter(|name| name.starts_with("usage/time/"));
    let parts: Vec<&str> = parts.map(String::as_str).collect();
    assert_eq!(parts, ["usage/time/longest", "usage/time/top"]);
    is_read("Chat works 2h 10m", cx);
}

/// Prints what the page takes of the window's thread, and beside it, over as many chats as a year of much work has.
#[gpui_kit::test]
#[ignore = "times the page over thousands of chats"]
fn thousands_of_chats_are_told(cx: &mut TestAppContext) {
    let chats = (0..3_000_i64).map(|at| {
        let some = |of: i64| (at % of) as f64 / of as f64;
        let spent = [
            ("thinking", 0.4 + some(7)),
            ("commands", 0.2 + some(11) * 2.),
            ("user", 0.05),
            ("held", some(5) / 4.),
            ("background", some(3)),
        ];
        let days = at % 120;
        let replies = [days + 1, days].map(|days| reply(&format!("{at}-{days}"), days, &spent));
        chat(
            &at.to_string(),
            &format!("C:\\project-{}", at % 30),
            replies.into(),
        )
    });
    // One at work with as many replies as a chat of months has.
    let works = (0..2_000).map(|at| reply(&format!("works-{at}"), 1, &[("thinking", 0.01)]));
    let mut works: Vec<Value> = works.collect();
    works.last_mut().unwrap()["status"] = json!("running");
    let works = chat("works", "C:\\atlas", works);
    let (staged, cx) = open(chats.chain([works]).collect(), cx);
    click("tab/4 weeks", cx);
    let plot = places("time/plot/", cx).remove(0).1;
    let mut took = Duration::ZERO;
    for revision in 2..22 {
        let spent = json!({ "thinking": revision * 60_000 });
        let ledger = json!({ "version": 2, "revision": revision, "runId": "works-1999",
            "spent": spent });
        staged.says(
            "works-1999",
            vec![json!({ "kind": "timespent", "timeSpent": ledger })],
        );
        cx.run_until_parked();
        cx.update(|_, cx| {
            let began = Instant::now();
            drop(Source::read(cx));
            took += began.elapsed();
        });
    }
    println!(
        "reads them as the one at work told more, in the window's thread: {:?}",
        took / 20
    );
    let times = |what: &str, run: &mut dyn FnMut()| {
        const ROUNDS: u32 = 40;
        let began = Instant::now();
        (0..ROUNDS).for_each(|_| run());
        println!("{what}: {:?}", began.elapsed() / ROUNDS);
    };
    cx.update(|_, cx| {
        times("reads the chats, in the window's thread", &mut || {
            drop(Source::read(cx));
        });
        let source = Source::read(cx);
        times("puts them in order", &mut || {
            drop(Facts::new(&source, now()));
        });
        let facts = Facts::new(&source, now());
        for range in Range::ALL {
            times(&format!("works out {}", range.name()), &mut || {
                drop(Report::new(&facts, &asked(range, Figure::Average)));
            });
        }
        // What tells the tests where everything lies is no part of what a frame takes.
        cx.remove_global::<Measures>();
    });
    let frames =
        |what: &str, cx: &mut VisualTestContext, does: &dyn Fn(f32, &mut VisualTestContext)| {
            const FRAMES: u16 = 120;
            drawn();
            let began = Instant::now();
            for at in 0..FRAMES {
                does(f32::from(at) / f32::from(FRAMES), cx);
                cx.executor().advance_clock(Duration::from_micros(4_167));
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
            }
            println!(
                "{what}: {:?} a frame, {:?}",
                began.elapsed() / u32::from(FRAMES),
                drawn()
            );
        };
    frames("the pointer goes over the picture", cx, &|at, cx| {
        let to = plot.origin + point(plot.size.width * at, px(90.));
        cx.simulate_mouse_move(to, None, Modifiers::default());
    });
    let chooses = |cx: &mut VisualTestContext, change: &dyn Fn(&mut Choices)| {
        cx.update(|_, cx| super::chooses(change, cx));
    };
    frames("lines and columns by turns", cx, &|_, cx| {
        chooses(cx, &|own| own.columns = !own.columns);
    });
    frames("one week after another is lit", cx, &|at, cx| {
        let week = format::start_of_day(now() - (6 + 7 * (at * 4.) as i64) * DAY);
        chooses(cx, &|own| own.lit = Some(week));
    });
}
