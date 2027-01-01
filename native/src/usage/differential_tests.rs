//! This port beside 1.x's own code on readings, replies and chats made at random:
//! src/lib/native-usage.test.ts records what 1.x answers for each in cases.jsonl.
use super::{
    claude_costs::by_reply,
    cost::{
        clock,
        colors::Tint,
        facts::{Facts, Tally, facts},
        period::{self, Filter, Range, Split},
        rows::{self, Measure, Series},
    },
    credits,
    estimate::{AccountKeys, Estimator, Live, Use, records, totals},
    limits::{self, Shows, Slot, visible_limits},
    meter, pace, pool,
    shown::Limit,
    spend,
    time::{apart, kinds, reading::report, words as time_words},
};
use crate::{
    format::{self, Millis},
    model::{
        Chat, ChatSettings, Message, Provider,
        accounts::{UsageContext, UsageSnapshot},
        chat::Saved,
        read,
        settings::Fleet,
    },
};
use agent_studio_core::background_work::OwnTurns;
use gpui_kit::SharedString;
use serde::de::DeserializeOwned;
use serde_json::{Value, json, value::RawValue};
use std::path::Path;

fn read<T: DeserializeOwned>(value: &Value) -> T {
    T::deserialize(value).unwrap()
}

/// Whether both say the same, numbers to the digits 1.x's were recorded with.
fn differs(found: &Value, expected: &Value, at: &str) -> Option<String> {
    match (found, expected) {
        (Value::Array(found), Value::Array(expected)) if found.len() == expected.len() => {
            let mut pairs = found.iter().zip(expected).enumerate();
            pairs.find_map(|(n, (one, other))| differs(one, other, &format!("{at}[{n}]")))
        }
        (Value::Object(found), Value::Object(expected)) => {
            expected.iter().find_map(|(key, other)| {
                let one = found.get(key).unwrap_or(&Value::Null);
                differs(one, other, &format!("{at}.{key}"))
            })
        }
        (Value::Number(one), Value::Number(other)) => {
            let (one, other) = (one.as_f64()?, other.as_f64()?);
            let off = (one - other).abs();
            let near = off <= 1e-8 * one.abs().max(other.abs()).max(1e-3);
            (!near).then(|| format!("{at}: {one} where 1.x has {other}"))
        }
        (one, other) if one == other => None,
        (one, other) => Some(format!("{at}: {one} where 1.x has {other}")),
    }
}

fn slots(expected: &Value) -> Option<Vec<Slot>> {
    let ids: Vec<&str> = expected
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    Some(
        Slot::ALL
            .into_iter()
            .filter(|slot| ids.contains(&slot.id()))
            .collect(),
    )
}

fn provider(case: &Value) -> Provider {
    read(&case["provider"])
}

fn state(state: pace::State) -> &'static str {
    match state {
        pace::State::Under => "under",
        pace::State::OnPace => "on-pace",
        pace::State::Over => "over",
        pace::State::UsedUp => "used-up",
        pace::State::Unknown => "unknown",
    }
}

fn credits_of(provider: Provider, snapshot: Option<&UsageSnapshot>) -> Value {
    let rows = |rows: Vec<(&str, String)>| -> Vec<Value> {
        rows.into_iter()
            .map(|(label, value)| json!({ "label": label, "value": value }))
            .collect()
    };
    match credits::reading(provider, snapshot) {
        Some(credits) => json!({ "value": credits.value, "rows": rows(credits.rows) }),
        None => Value::Null,
    }
}

fn limit_case(case: &Value) -> (Value, Value) {
    let (provider, now) = (provider(case), case["now"].as_i64().unwrap());
    let snapshot: Option<UsageSnapshot> = read(&case["snapshot"]);
    let snapshot = snapshot.as_ref();
    let is = |name: &str| case[name] == true;
    let expected = slots(&case["expected"]);
    let shows = Shows {
        provider,
        model: case["model"].as_str().unwrap(),
        checking: is("checking"),
        expected: expected.as_deref(),
    };
    let standing = pace::Standing {
        failed: is("failed"),
        renewing: is("renewing"),
    };
    let visible = visible_limits(snapshot, shows);
    let visible = visible.iter().map(|window| {
        json!([
            window.id,
            window.label,
            window.used_percent,
            Slot::of(window).id()
        ])
    });
    let account = limits::account_limits(snapshot, provider, is("checking"));
    let account = account
        .iter()
        .map(|window| json!([window.id, window.label, window.used_percent]));
    let windows = || snapshot.into_iter().flat_map(|snapshot| &snapshot.windows);
    let paces = windows().map(|window| {
        let limit = Limit::new(window.clone(), snapshot, now, standing);
        let pace = limit.pace;
        let guide = pace.guide.map(|guide| {
            json!({ "daily": guide.daily, "from": guide.from, "to": guide.to, "until": guide.until })
        });
        json!({
            "state": state(pace.state), "guide": guide, "says": timeless(&limit.says(now)),
            "words": limit.used().and_then(|used| pace.words(used)).unwrap_or_default(),
            "allowance": pace.budget.map(|budget| budget.share),
            "unit": pace.budget.map(|budget| budget.unit),
        })
    });
    let stale = windows().map(|window| limits::is_stale(window, snapshot, now, standing.renewing));
    let found = json!({
        "visible": visible.collect::<Vec<_>>(),
        "account": account.collect::<Vec<_>>(),
        "paces": paces.collect::<Vec<_>>(),
        "stale": stale.collect::<Vec<_>>(),
        "credits": credits_of(provider, snapshot),
    });
    let expected = json!({
        "visible": case["visible"], "account": case["account"], "paces": case["paces"],
        "stale": case["stale"], "credits": case["credits"],
    });
    (found, expected)
}

fn pool_case(case: &Value) -> (Value, Value) {
    let (provider, now) = (provider(case), case["now"].as_i64().unwrap());
    let shows = Shows {
        provider,
        ..Shows::default()
    };
    // What each account that can be read used of a kind of limit, with its guide. Those of another length than the
    // usual one stand by themselves.
    let mut own: Vec<(Slot, bool, SharedString, Vec<_>)> = Vec::new();
    for reading in case["readings"].as_array().unwrap() {
        let snapshot: Option<UsageSnapshot> = read(&reading["snapshot"]);
        let failed = reading["failed"] == true;
        let standing = pace::Standing {
            failed,
            renewing: !failed,
        };
        for window in visible_limits(snapshot.as_ref(), shows) {
            let slot = Slot::of(&window);
            let usual = slot.is_usual(&window);
            let id = if usual {
                slot.id().into()
            } else {
                window.label.clone()
            };
            let at = own.iter().position(|(.., known, _)| *known == id);
            let at = at.unwrap_or_else(|| {
                own.push((slot, !usual, id, Vec::new()));
                own.len() - 1
            });
            let guide = pace::pace(&window, snapshot.as_ref(), now, standing).guide;
            own[at].3.extend(window.used_percent.zip(guide));
        }
    }
    own.sort_by_key(|(slot, unusual, ..)| (*slot, *unusual));
    let limits = own.into_iter().filter_map(|(.., id, used)| {
        let limit = pool::together(used.into_iter())?;
        Some(json!({
            "id": id, "counted": limit.counted,
            "usedPercent": limit.used, "expectedPercent": limit.pace.expected(),
            "state": state(limit.pace.state),
        }))
    });
    // 1.x also has the limits that wait for their first reading, and counts those it cannot read.
    let mut expected = case["limits"].as_array().unwrap().clone();
    expected.retain(|limit| limit["counted"] != 0);
    for limit in &mut expected {
        limit.as_object_mut().unwrap().remove("unread");
    }
    (limits.collect(), expected.into())
}

/// A chat held whole, as the window reads it.
fn chat(saved: &Value) -> Chat {
    let mut chat = Chat::default();
    let saved: Saved = read::json(&saved.to_string()).unwrap();
    chat.take(saved.into(), |_| false);
    chat
}

fn context_case(case: &Value) -> (Value, Value) {
    let chat = chat(&case["chat"]);
    let settings: ChatSettings = read(&case["settings"]);
    let own = case["own"].as_object().map(|own| OwnTurns {
        running: own["running"] == true,
        requested: own["requested"].as_str().map(str::to_owned),
        ttl: own.get("ttl").and_then(Value::as_u64),
        compacted: own["compacted"] == true,
    });
    let context: Option<UsageContext> = read(&case["read"]);
    let listed = case["listed"].as_f64();
    let window = meter::Window {
        read: context.as_ref(),
        listed,
        listed_by: listed.map(|_| "Catalog"),
    };
    let measured = meter::meter(&chat.messages, &settings, window);
    let room = meter::room(&chat.messages, &settings, &measured);
    let cache = meter::cache(&chat, own.as_ref());
    let plan = meter::idle_plan(&chat, case["threshold"].as_u64().unwrap(), own.as_ref());
    let fill = match room.fill {
        meter::Fill::Room => "room",
        meter::Fill::Growing => "growing",
        meter::Fill::Watch => "watch",
        meter::Fill::Near => "near",
        meter::Fill::Full => "full",
        meter::Fill::Unknown => "unknown",
    };
    let found = json!({
        "reported": measured.tokens,
        "reportedModel": measured.tokens.map(|_| &measured.model),
        "missing": measured.tokens.is_none().then_some(measured.missing),
        "capacity": measured.capacity,
        "source": measured.source,
        "compactAt": measured.compacts_at,
        "percent": measured.percent(),
        "streaming": measured.updating,
        "state": fill,
        "label": room.label,
        "advice": room.advice,
        "left": room.left,
        "exchanges": room.exchanges,
        "cache": cache.map(|cache| (cache.ttl, cache.expires)),
        "plan": plan.map(|plan| (plan.due, plan.until)),
    });
    let mut expected = case["out"].clone();
    if expected["reported"].is_null() {
        expected["reportedModel"] = Value::Null;
    }
    (found, expected)
}

fn spend_case(case: &Value) -> (Value, Value) {
    let chats = case["chats"].as_array().unwrap().iter();
    let found = chats.clone().map(|chat| {
        let provider = provider(chat);
        let messages: Vec<Message> = read(&chat["messages"]);
        let costs = by_reply(&messages);
        let tokens = messages.iter().enumerate().map(|(at, message)| {
            let earlier = spend::earlier_usage(&messages, at);
            let tokens = spend::reply_tokens(provider, message.usage.as_ref(), earlier);
            [
                tokens.input,
                tokens.output,
                tokens.cached_input,
                tokens.reasoning,
            ]
        });
        let all = spend::chat_spend(provider, &messages, costs.iter().flatten().copied());
        let changes = messages.iter().map(|message| {
            let changes = spend::account_changes(message.account_usage.as_deref());
            let row = |(label, value)| json!({ "label": label, "value": value });
            changes.into_iter().map(row).collect::<Vec<_>>()
        });
        json!({
            "tokens": tokens.collect::<Vec<_>>(),
            "spend": {
                "input": all.input, "output": all.output, "cost": all.cost,
                "credits": all.credits, "partial": all.partial,
            },
            "costs": costs,
            "changes": changes.collect::<Vec<_>>(),
        })
    });
    let found: Value = found.collect();
    (found, chats.map(|chat| chat["out"].clone()).collect())
}

fn time_case(case: &Value) -> (Value, Value) {
    let mut messages: Vec<Message> = read(&case["messages"]);
    messages.iter_mut().for_each(apart::tell_reading);
    let report = report(&messages, case["folder"].as_str());
    let named = |kind: &Value| format!("{:?}", kinds::Kind::of(kind.as_str().unwrap()));
    let timeline = report.timeline.as_ref();
    let slices = timeline.map(|timeline| {
        let slices = timeline.slices.iter();
        let slices =
            slices.map(|slice| json!([format!("{:?}", slice.kind), slice.start, slice.ms]));
        slices.collect::<Vec<_>>()
    });
    let spans = timeline.map(|timeline| timeline.steps.iter().chain(&timeline.agents));
    let spans = spans.into_iter().flatten();
    let steps = report.steps.iter().chain(&report.notes);
    let found = json!({
        "ms": report.ms, "replies": report.replies, "missing": report.missing,
        "timeline": slices,
        "spans": spans.map(|span| json!([span.title, span.start, span.ms])).collect::<Vec<_>>(),
        "steps": steps
            .map(|s| json!([s.title, s.ms, s.start, s.stretches, s.reply, s.rest]))
            .collect::<Vec<_>>(),
        "markdown": time_words::markdown(&report, "A | chat", "Whole chat", 4),
    });
    let mut expected = case["out"].clone();
    for slice in expected["timeline"].as_array_mut().into_iter().flatten() {
        slice[0] = named(&slice[0]).into();
    }
    (found, expected)
}

fn numbers(tally: &Tally) -> Value {
    let each = |of: fn(&super::cost::facts::Points) -> f64| -> Vec<f64> {
        tally.limits.iter().map(of).collect()
    };
    json!({
        "usd": tally.usd, "timed": tally.timed, "hours": tally.hours,
        "points": each(|points| points.all),
        "paidPoints": each(|points| points.paid),
        "paid": each(|points| points.usd),
        "expected": each(|points| points.expected),
    })
}

fn view(facts: &Facts, view: &Value, now: Millis) -> Value {
    let limits = facts.limits.len();
    let range = match view["range"].as_str().unwrap() {
        "today" => Range::Today,
        "week" => Range::Week,
        "month" => Range::Month,
        "quarter" => Range::Quarter,
        "all" => Range::All,
        other => panic!("an unknown range, {other}"),
    };
    let measure = view["measure"].as_u64();
    let measure = measure.map_or(Measure::Cost, |at| Measure::Limit(at as usize));
    let rate = view["rate"] == true;
    let split = match view["split"].as_str().unwrap() {
        "account" => Split::Account,
        _ => Split::Model,
    };
    let chosen = |name: &str| {
        let key: SharedString = read(&view[name]);
        Some(key).filter(|key| !key.is_empty())
    };
    let filter = Filter {
        account: chosen("account"),
        model: chosen("model"),
    };
    let period = period::period(range, facts, now);
    let shown = period::within(facts, period.span, &filter);
    let before = period
        .before
        .map(|span| period::within(facts, span, &filter));
    let until = period.before.map_or(Millis::MAX, |span| span.to);
    let (unit, buckets) = period::buckets(&shown, &period, view["room"].as_i64().unwrap());
    let ever = Millis::MAX;
    let tallies = period::tally_by(&shown, limits, split, ever);
    let (top, rest) = rows::top(&tallies, measure, 3);
    let series = |key: Option<SharedString>| Series {
        key,
        name: SharedString::default(),
        color: Tint::REST,
    };
    let mut holders: Vec<Series> = top.iter().map(|key| series(Some(key.clone()))).collect();
    if rest {
        holders.push(series(None));
    }
    let hours = period::hours(&shown, limits);
    let normal = match measure {
        Measure::Cost => None,
        Measure::Limit(at) => period::against_normal(&shown, at),
    };
    let amount = |tally: &Tally| rows::value(tally, measure, rate);
    let tally = |facts: &[&super::cost::facts::Fact], until| {
        period::tally(facts.iter().copied(), limits, until)
    };
    let total = tally(&shown, ever);
    let earlier = before
        .as_ref()
        .map(|before| period::tally_by(before, limits, split, until));
    let always = [SharedString::from("claude:other")];
    let rows = rows::rows(&tallies, earlier.as_ref(), limits, (measure, rate), &always);
    let columns = buckets
        .iter()
        .map(|bucket| amount(&tally(&bucket.facts, ever)));
    let weekdays = normal.map(|normal| [normal.weekdays, normal.hours].concat());
    json!({
        "period": [
            Some(period.span.from), Some(period.days),
            period.before.map(|span| span.from), period.before.map(|span| span.to),
        ],
        "total": amount(&total),
        "full": rows::full_limit(&total, measure),
        "note": rows::rate_note(&total, measure),
        "before": before.map(|before| amount(&tally(&before, until))),
        "rows": rows
            .iter()
            .map(|row| json!([row.key, row.value, row.share, row.change]))
            .collect::<Vec<_>>(),
        "unit": unit.name(),
        "columns": columns.collect::<Vec<_>>(),
        "top": (top, rest),
        "parts": rows::parts(&shown, limits, measure, split, &holders),
        "hours": hours.hours.iter().map(amount).collect::<Vec<_>>(),
        "day": hours.cells[1].iter().map(amount).collect::<Vec<_>>(),
        "weekdays": weekdays.unwrap_or_default(),
        "since": period::timed_since(facts, &shown).filter(|since| *since != Millis::MAX),
        "missing": period::uncounted(facts, period.span, &filter),
    })
}

fn estimate_case(case: &Value) -> (Value, Value) {
    let now = case["now"].as_i64().unwrap();
    let keys = AccountKeys::new(&read::<Fleet>(&case["fleet"]));
    let live: Vec<UsageSnapshot> = read(&case["live"]);
    let live: Vec<Live> = live.iter().filter_map(Live::of).collect();
    let conversations = case["conversations"].as_array().unwrap().iter();
    let chats = conversations.map(|saved| {
        let id: SharedString = read(&saved["id"]);
        let settings: ChatSettings = read(&saved["settings"]);
        let texts: Vec<Box<RawValue>> =
            serde_json::from_str(&saved["messages"].to_string()).unwrap();
        let records = records::of_chat(&id, &settings, &chat(saved).messages);
        // Both copies of a chat tell the same.
        assert_eq!(records, records::of_saved(&id, &settings, &texts));
        records
    });
    let chats: Vec<records::Records> = chats.collect();
    let mut estimator = Estimator::default();
    let estimate = estimator.estimate(&chats, &keys, &live, now as f64 / 1000.);
    // What is kept from one estimate to the next changes none.
    let again = estimator.estimate(&chats, &keys, &live, now as f64 / 1000.);
    assert_eq!(estimate, again);
    let facts = facts(&mut estimator, &chats, &keys, &live, now);
    let records = super::estimate::used(&chats).map(|record| {
        let waits: Vec<f64> = record
            .waits
            .iter()
            .flat_map(|(from, to)| [*from, *to])
            .collect();
        json!([
            record.run,
            record.model,
            record.start,
            record.end,
            waits,
            record.timed,
            record.weight,
        ])
    });
    let used = |used: &Use| {
        json!([
            used.account.key,
            used.limit,
            used.label,
            used.reset,
            used.percent,
            used.left
        ])
    };
    let sorted = |mut rows: Vec<Value>| {
        rows.sort_by_key(|row| row[0].as_str().unwrap().to_owned());
        rows
    };
    let runs = estimate
        .by_run
        .iter()
        .map(|(run, uses)| json!([run, uses.iter().map(used).collect::<Vec<_>>()]));
    let chat_totals = estimate.by_chat.iter().map(|(chat, uses)| {
        let totals = totals(uses);
        let totals = totals
            .iter()
            .map(|total| json!([total.account.key, total.label, total.percent, total.windows]));
        json!([chat, totals.collect::<Vec<_>>()])
    });
    let views = case["views"].as_array().unwrap().iter();
    let accounts = facts.accounts.iter();
    let models = facts.models.iter();
    let found = json!({
        "records": records.collect::<Vec<_>>(),
        "runs": sorted(runs.collect()),
        "chats": sorted(chat_totals.collect()),
        "facts": {
            "limits": facts.limits,
            "hours": facts.facts.len(),
            "accounts": accounts.map(|a| json!([a.key, a.name, a.usd])).collect::<Vec<_>>(),
            "models": models.map(|m| json!([m.key, m.usd])).collect::<Vec<_>>(),
            "uncounted": facts.uncounted.len(),
            "whole": numbers(&period::tally(&facts.facts, facts.limits.len(), Millis::MAX)),
        },
        "views": views.clone().map(|item| view(&facts, item, now)).collect::<Vec<_>>(),
    });
    let rows = |name: &str| sorted(case[name].as_array().unwrap().clone());
    let expected = json!({
        "records": case["records"], "runs": rows("runs"), "chats": rows("chats"),
        "facts": case["facts"],
        "views": views.map(|view| {
            let mut out = view["out"].clone();
            // The values up the axes of 1.x's chart, which this report's columns do without.
            for axis in ["ticks", "sides"] {
                out.as_object_mut().unwrap().remove(axis);
            }
            out
        }).collect::<Vec<_>>(),
    });
    (found, expected)
}

/// What a limit says without its moments, in the reader's own hours and words: each side's tests hold those.
fn timeless(says: &str) -> String {
    let (own, reset) = match says.split_once(". Resets ") {
        Some((own, _)) => (own, ". Resets then."),
        None => (says, ""),
    };
    let then = own.split_once(" by ").and_then(|(before, after)| {
        let (by, after) = after.split_once(',')?;
        (by != "now").then(|| format!("{before} by then,{after}"))
    });
    then.unwrap_or_else(|| own.to_owned()) + reset
}

/// Compares the case of each line, telling every one that differs.
fn compare(cases: &str) {
    format::set_locale("en-US");
    clock::UTC.set(true);
    let mut wrong = Vec::new();
    for (line, case) in cases.lines().enumerate() {
        let case: Value = serde_json::from_str(case).unwrap();
        let rule = case["rule"].as_str().unwrap();
        let (found, expected) = match rule {
            "limits" => limit_case(&case),
            "pool" => pool_case(&case),
            "context" => context_case(&case),
            "spend" => spend_case(&case),
            "time" => time_case(&case),
            "estimate" => estimate_case(&case),
            other => panic!("an unknown rule, {other}"),
        };
        if let Some(what) = differs(&found, &expected, "") {
            wrong.push(format!("{} {rule}{what}", line + 1));
        }
    }
    clock::UTC.set(false);
    let count = wrong.len();
    wrong.truncate(40);
    assert!(count == 0, "{count} differ:\n{}", wrong.join("\n"));
}

#[test]
fn what_accounts_used_is_worked_out_as_1_x_does() {
    compare(include_str!("cases.jsonl"));
}

#[test]
#[ignore = "reads the many more cases NATIVE_USAGE_CASES names"]
fn many_more_are_worked_out_as_1_x_does() {
    let file = std::env::var("NATIVE_USAGE_CASES").expect("the file 1.x's answers are in");
    compare(&std::fs::read_to_string(Path::new(&file)).unwrap());
}
