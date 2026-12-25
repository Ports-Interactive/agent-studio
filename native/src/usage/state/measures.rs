//! How long the estimates take, on the window's thread and off it, over as many chats as a user of a
//! year has. Not a test of what they say:
//!   cargo test --lib --features pictures,checks usage::state::measures -- --ignored --nocapture
use super::{Choices, Source, Work, state};
use crate::{
    format::{self, Millis},
    model::{HasModel, Model, Place, Row, chat::Saved, read},
    testing::stage,
    usage::{
        self,
        cost::{
            period::Range,
            view::{Given, View},
        },
        estimate::Estimator,
    },
};
use gpui_kit::{IntoElement, TestAppContext};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const CHATS: usize = 1500;
const REPLIES: usize = 9;
const HOUR: f64 = 3600.;

fn now() -> Millis {
    format::parse("2026-12-22T15:00:00.000Z").unwrap()
}

/// Whole numbers that look made at random, the same each time.
struct Random(u64);

impl Random {
    fn below(&mut self, most: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % most
    }
}

/// A chat of `REPLIES` replies within the last year, whose account's limits climb as they run.
fn chat(n: usize, random: &mut Random) -> Value {
    let connection = format!("c{}", n % 4);
    let settings = json!({ "provider": "claude", "model": "opus", "reasoning": "high",
        "instructions": "", "connectionId": connection });
    let mut at = now() as f64 / 1000. - (random.below(365 * 24) as f64 + 30.) * HOUR;
    let messages = (0..REPLIES).flat_map(|reply| {
        let ran = 60. + random.below(5000) as f64;
        let start = at;
        at += ran + random.below(9000) as f64;
        let read = |at: f64| {
            let limit = |id: &str, label: &str, long: f64, times: f64| {
                let began = (at / long).floor() * long;
                json!({ "id": id, "label": label, "usedPercent": ((at - began) / long * times).floor(),
                    "resetsAt": format::iso(((began + long) * 1000.) as Millis) })
            };
            json!({ "checkedAt": at as i64, "balance": null, "extraUsed": null, "currency": null,
                "windows": [limit("five_hour", "5-hour", 5. * HOUR, 80.),
                    limit("seven_day", "Weekly", 168. * HOUR, 70.),
                    limit("fable-weekly", "fable · Fable weekly", 168. * HOUR, 50.)] })
        };
        let run = format!("run-{n}-{reply}");
        let created = |at: f64| format::iso((at * 1000.) as Millis);
        let ms = (ran * 1000.) as u64;
        let asked = json!({ "id": format!("u-{n}-{reply}"), "role": "user", "status": "complete",
            "createdAt": created(start - 5.), "blocks": [{ "type": "markdown", "text": "Go on." }] });
        let answer = json!({
            "id": format!("a-{n}-{reply}"), "role": "assistant", "status": "complete", "runId": run,
            "createdAt": created(start), "durationMs": ms, "settings": settings,
            "blocks": [{ "type": "markdown", "text": "It is done, and here is what changed. ".repeat(40) }],
            "usage": { "revision": 4, "scope": "reply", "model": "claude-opus-5-5",
                "input": 900_000, "cachedInput": 700_000, "output": 9000,
                "costUsd": (random.below(900) + 5) as f64 / 100., "costFrom": 0 },
            "accountUsage": { "version": 1, "revision": 2, "runId": run, "before": read(start),
                "after": read(start + ran) },
            "timeSpent": { "version": 1, "revision": 3, "runId": run,
                "spent": { "thinking": ms / 2, "commands": ms - ms / 2 },
                "timeline": { "kinds": ["thinking", "commands"],
                    "runs": [0, ms / 4, 1, ms / 4, 0, ms / 4, 1, ms / 4] } },
        });
        [asked, answer]
    });
    let messages: Vec<Value> = messages.collect();
    json!({ "id": format!("chat-{n}"), "title": format!("Chat {n}"), "archived": n > 8,
        "createdAt": messages[0]["createdAt"], "updatedAt": messages[0]["createdAt"],
        "settings": settings, "messages": messages })
}

fn workspace(chats: Vec<Value>) -> Value {
    let numbers = [0, 1, 2, 3];
    json!({
        "version": 3,
        "installation": { "id": "e", "computerId": "pc", "name": "Desktop", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "e", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": numbers.map(|n| json!({ "id": format!("a{n}"), "name": format!("Account {n}"),
                "provider": "claude", "purpose": "work" })),
            "connections": numbers.map(|n| json!({ "id": format!("c{n}"), "environmentId": "e",
                "accountId": format!("a{n}"), "profile": "existing" })),
        },
        "conversations": chats,
    })
}

fn told<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let done = work();
    println!("{what}: {:?}", began.elapsed());
    done
}

/// The longest of a hundred goes at something the window's thread does again and again.
fn longest(what: &str, mut work: impl FnMut()) {
    let mut all: Vec<Duration> = Vec::new();
    for _ in 0..100 {
        let began = Instant::now();
        work();
        all.push(began.elapsed());
    }
    all.sort();
    println!("{what}: {:?} usually, {:?} at most", all[50], all[99]);
}

#[gpui_kit::test]
#[ignore = "how long the estimates take over 1,500 chats"]
fn over_many_chats(cx: &mut TestAppContext) {
    let mut random = Random(20_261_222);
    let chats: Vec<Value> = (0..CHATS).map(|n| chat(n, &mut random)).collect();
    let saved: Vec<String> = chats.iter().map(Value::to_string).collect();
    let bytes: usize = saved.iter().map(String::len).sum();
    println!(
        "{CHATS} chats, {} replies, {} MB",
        CHATS * REPLIES,
        bytes / 1_000_000
    );

    println!("Off the window's thread");
    let rows: Vec<Row> = told("  each chat read once, for its row and its records", || {
        saved
            .iter()
            .map(|text| Row::read(read::json::<Saved>(text).unwrap()))
            .collect()
    });
    told("  a chat read again", || {
        Row::read(read::json::<Saved>(&saved[0]).unwrap())
    });

    let staged = cx.update(|cx| Model::stage(workspace(chats), now(), cx));
    let model = cx.update(|cx| cx.model().clone());
    let source = cx.update(|cx| Arc::new(Source::read(&model, cx)));
    let work = |estimator, source: &Arc<Source>, estimates, costs| Work {
        source: source.clone(),
        estimator,
        estimates,
        costs,
        now: now(),
    };
    let done = told("  the first estimate", || {
        work(Estimator::default(), &source, true, false).run()
    });
    let mut records = (*source.chats[0]).clone();
    records.last_mut().unwrap().weight = Some(3.);
    let mut chats = source.chats.clone();
    chats[0] = Arc::new(records);
    let changed = Arc::new(Source {
        chats,
        keys: source.keys.clone(),
        live: Vec::new(),
    });
    let climbs = done
        .estimate
        .as_ref()
        .map_or(0, |estimate| estimate.by_run.len());
    println!("  of which {climbs} replies used some of a limit");
    let done = told("  another after a reply", || {
        work(done.estimator, &changed, true, false).run()
    });
    let done = told("  another with the cost report", || {
        work(done.estimator, &changed, true, true).run()
    });
    let costs = Arc::new(done.costs.unwrap());
    let given = cx.update(|cx| {
        let choices = Choices {
            range: Range::All,
            ..Choices::default()
        };
        Given::new(&costs, &choices, 60, model.workspace.read(cx).settings())
    });
    told("  the cost report of all of them after a choice", || {
        View::new(given.clone())
    });

    println!("On the window's thread");
    cx.update(|cx| {
        longest("  what a round takes along", || {
            let read = Source::read(&model, cx);
            assert!(read.is(&source));
        });
        let settings = model.workspace.read(cx).settings();
        longest("  whether the cost report is still what it was", || {
            assert!(!given.is(&costs, &Choices::default(), 60, settings));
        });
        usage::start(cx);
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let usage = cx.update(state);
    usage.read_with(cx, |usage, _| assert_eq!(usage.version, 1));
    drop((staged, rows));
}

#[gpui_kit::test]
#[ignore = "how long the panel takes beneath a chat of thousands of replies"]
fn beneath_a_long_chat(cx: &mut TestAppContext) {
    let mut random = Random(20_261_222);
    let mut long = chat(0, &mut random);
    let others = (1..400).map(|n| chat(n, &mut random)["messages"].take());
    let messages: Vec<Value> = others
        .flat_map(|messages| messages.as_array().unwrap().clone())
        .collect();
    let count = messages.len();
    long["messages"] = messages.into();
    let model = cx.update(|cx| {
        Model::stage(workspace(vec![long]), now(), cx);
        cx.model().clone()
    });
    let held = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold("chat-0", cx));
    model
        .nav
        .update(cx, |nav, cx| nav.go(Place::Chat("chat-0".into()), cx));
    cx.run_until_parked();
    stage(cx, move |window, cx| {
        let _held = &held;
        longest(
            &format!("  the line under the composer of {count} messages"),
            || {
                std::hint::black_box(usage::panel(window, cx));
            },
        );
        longest(
            &format!("  what the side panel tells of {count} messages"),
            || {
                let shown = usage::panel::Shown::now(cx).expect("the chats are read");
                std::hint::black_box(usage::panel::context(&shown, window, cx));
                std::hint::black_box(usage::panel::limits(&shown, window, cx));
            },
        );
        gpui_kit::div().into_any_element()
    });
}
