#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use studio_domain::{Fleet, Provider};
use studio_usage::*;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
const NOW: u64 = 1_796_557_368_000;

fn accounts() -> (Fleet, HashMap<String, String>) {
    let mut fleet = Fleet::default();
    let mut colors = HashMap::new();
    for (i, (provider, name, color)) in [
        ("claude", "Work", "red"),
        ("claude", "Personal", "red"),
        ("codex", "Work", "red"),
        ("claude", "work", "blue"),
        ("codex", "Lab", "violet"),
        ("gemini", "Test", "pink"),
        ("codex", "Another", "unknown"),
        ("claude", "Alt", "green"),
        ("gemini", "None", "teal"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("a{i}");
        fleet.accounts.push(
            serde_json::from_value(
                json!({"id":id,"provider":provider,"name":name,"purpose":"test"}),
            )
            .unwrap(),
        );
        fleet.connections.push(
            serde_json::from_value(
                json!({"id":format!("c{i}"),"accountId":id,"environmentId":"local","profile":"x"}),
            )
            .unwrap(),
        );
        colors.insert(id, color.into());
    }
    (fleet, colors)
}

fn observed(time: u64, pct: f64) -> Observation {
    let mut short = window(300, pct, NOW / 1000 + 18000);
    let mut weekly = window(10080, pct / 2., NOW / 1000 + 604800);
    short["id"] = json!("five_hour");
    weekly["id"] = json!("seven_day");
    serde_json::from_value(json!({"checkedAt":time as f64/1000.,"windows":[weekly,short]})).unwrap()
}
fn history(now: u64) -> Vec<Arc<ReplyRecord>> {
    let (fleet, _) = accounts();
    let mut records = Vec::new();
    for (i, c) in fleet.connections.iter().take(8).enumerate() {
        let provider = fleet.owner(&c.id).unwrap().provider;
        let model = [
            "claude-opus-5-5",
            "claude-fable-5-2-20261010",
            "gpt-6.2-astra",
            "claude-opus-4-8@v1",
            "gpt-6.1 terra",
            "gemini-4-neon",
            "cli default",
            "claude-sonnet-5",
        ][i];
        for k in 0..5 {
            let start = now - [192 * DAY, 10 * DAY, 3 * DAY, 7 * HOUR, 2 * HOUR][k];
            let end = start + 4 * HOUR;
            let t = start as f64 / 1000.;
            let mut r = ReplyRecord {
                run: format!("r{i}-{k}"),
                conversation_id: format!("chat-{i}"),
                connection_id: Some(c.id.clone()),
                provider,
                model: model.into(),
                account_label: None,
                start: t,
                end: Some(end as f64 / 1000.),
                weight: Some((i + 1) as f64 * 1.5 + (k as f64)),
                timed: k > 0,
                waits: vec![(t + 1500., t + 5300.), (t + 6500., t + 7200.)],
                before: Some(observed(start, k as f64 * 12.)),
                after: Some(observed(end, (k + 1) as f64 * 12.)),
            };
            if k == 4 {
                r.end = None;
                r.after = None;
            }
            if i == 2 && k >= 3 {
                r.weight = None;
            }
            if i == 5 && k == 3 {
                r.waits = vec![(t, t + 14400.)];
            }
            if i == 4 && k == 2 {
                r.before = None;
                r.after = None;
            }
            records.push(Arc::new(r));
        }
    }
    let mut fork = records[0].as_ref().clone();
    fork.conversation_id = "fork".into();
    records.push(fork.into());
    records
}
fn color(entry: &CostLegend) -> String {
    let token = format!("var(--{})", entry.token);
    if entry.tint == 100 {
        token
    } else {
        format!(
            "color-mix(in oklab, {token} {}%, var(--surface-1))",
            entry.tint
        )
    }
}

#[test]
fn spread_costs_and_measurements_by_local_hour_against_v1() {
    let mut cases = Vec::new();
    let (fleet, colors) = accounts();
    for (zone, now) in [
        ("UTC", NOW),
        ("America/Sao_Paulo", NOW),
        ("Asia/Kathmandu", NOW),
        ("America/New_York", 1_793_515_200_000),
        ("America/New_York", 1_772_963_000_000),
    ] {
        let calendar = CostCalendar::new(jiff::tz::TimeZone::get(zone).unwrap());
        let records = history(now);
        let live = vec![UsageSnapshot {
            provider: Provider::Claude,
            connection_id: Some("c0".into()),
            checked_at: now / 1000,
            windows: vec![LimitWindow {
                id: "seven_day".into(),
                label: "Weekly".into(),
                used_percent: Some(33.),
                resets_at: json!(NOW / 1000 + 604800),
                ..Default::default()
            }],
            ..Default::default()
        }];
        let facts = CostFacts::read_in(&records, &fleet, &live, now, &calendar);
        let legends = facts.legends(&fleet, &colors);
        let mut expected = json!(facts);
        expected["accountColors"] = json!(
            legends
                .accounts
                .iter()
                .map(|(k, v)| (k, color(v)))
                .collect::<HashMap<_, _>>()
        );
        expected["modelColors"] = json!(
            legends
                .models
                .iter()
                .map(|(k, v)| (k, color(v)))
                .collect::<HashMap<_, _>>()
        );
        cases.push((json!({"kind":"costFacts","records":records,"fleet":fleet,"live":live,"now":now,"zone":zone,"colors":colors}),expected));
    }
    compare(cases);
}

fn test_view(
    calendar: &CostCalendar,
    facts: &CostFacts,
    now: u64,
    zone: &str,
    range: CostRange,
    i: usize,
) -> (Value, Value) {
    let filter = match i % 4 {
        1 => CostFilter {
            account: "claude:work".into(),
            ..Default::default()
        },
        2 => CostFilter {
            model: "Opus 5.5".into(),
            ..Default::default()
        },
        _ => CostFilter::default(),
    };
    let split = if i.is_multiple_of(2) {
        CostSplit::Account
    } else {
        CostSplit::Model
    };
    let rate = i % 3 != 1;
    let measure = if i.is_multiple_of(3) {
        CostMeasure::Cost
    } else {
        CostMeasure::Limit(i % 2)
    };
    let room = [5, 10, 15, 30, 90][i % 5];
    let period = calendar.period(range, facts, now);
    let shown = facts.in_period(period.span, &filter);
    let n = facts.limits.len();
    let tally = tally_of(&shown, n, None);
    let before = period.before.map(|p| facts.in_period(p, &filter));
    let before_tally = before
        .as_ref()
        .map(|f| tally_of(f, n, period.before.map(|p| p.to)));
    let groups = tally_by(&shown, n, split, None);
    let before_rows = before
        .as_ref()
        .map(|f| tally_by(f, n, split, period.before.map(|p| p.to)));
    let rows = cost_rows(
        &groups,
        before_rows.as_ref(),
        n,
        measure,
        rate,
        &["empty".into()],
    );
    let series = top_series(&groups, measure, 4);
    let (unit, cut) = calendar.buckets(&shown, period, room);
    let buckets=cut.iter().map(|b|{
        let (mark,title)=calendar.bucket_names(b.start,b.end,unit,cut.len());
        json!([b.start,b.end,series_parts(&b.facts,n,measure,split,&series),{"mark":mark,"title":title}])
    }).collect::<Vec<_>>();
    let hours = calendar.hours(&shown, n).map(|t| t.value(measure, rate));
    let normal = calendar.against_normal(&shown, 0);
    let raw = match measure {
        CostMeasure::Cost => json!("cost"),
        CostMeasure::Limit(n) => json!(n),
    };
    (
        json!({"kind":"report","facts":facts,"filter":filter,"range":range,"zone":zone,"now":now,"room":room,"split":split,"measure":raw,"rate":rate}),
        json!({
            "period":period,"tally":tally,"beforeTally":before_tally,"rows":rows,"unit":unit,"series":series,"buckets":buckets,
            "missing":facts.uncounted_replies(period.span,&filter),"timed":facts.timed_since(&shown),
            "hours":hours.hours,"cells":hours.cells,"weekdays":hours.weekdays,"norm":normal,
            "value":tally.value(measure,rate),"full":tally.full_limit(measure),"note":tally.rate_note(measure)
        }),
    )
}

#[test]
fn compare_periods_rates_rankings_heatmaps_and_series_to_v1() {
    let mut cases = Vec::new();
    let (fleet, _) = accounts();
    for (index, (zone, now)) in [
        ("UTC", NOW),
        ("America/New_York", 1_793_540_000_000),
        ("America/New_York", 1_772_994_000_000),
        ("Asia/Kathmandu", NOW),
    ]
    .into_iter()
    .enumerate()
    {
        let calendar = CostCalendar::new(jiff::tz::TimeZone::get(zone).unwrap());
        let facts = CostFacts::read_in(&history(now), &fleet, &[], now, &calendar);
        for (i, range) in CostRange::ALL.into_iter().enumerate() {
            cases.push(test_view(
                &calendar,
                &facts,
                now,
                zone,
                range,
                (index * 3 + i) % 12,
            ));
        }
    }
    compare(cases);
}

#[test]
fn chart_and_rate_labels_use_v1_thresholds() {
    let mut cases = vec![];
    for n in [
        0., 0.00001, 0.005, 0.05, 0.15, 0.49, 0.50, 1., 1.005, 1.055, 2.75, 9.94, 9.95, 99.95,
        99.995, 100., 356.22, 999.99, 1000., 12000., 1350500., 5e9, 1e12,
    ] {
        let value = Some(n);
        let cost = CostMeasure::Cost;
        let limit = CostMeasure::Limit(0);
        cases.push((
            json!({"kind":"costLabels","n":n}),
            json!([
                cost_text(value, cost),
                cost_text(value, limit),
                cost_mark(value, cost),
                cost_mark(value, limit),
                cost_change(value, Some(123.05)),
                normal_text(value),
                normal_mark(value),
                hours_text(n),
                axis_ticks(n, 4),
                normal_ticks(&[value])
            ]),
        ));
    }
    compare(cases);
}

#[test]
fn report_controls_recompute_other_dimensions_without_hiding_connected_rows() {
    let (fleet, colors) = accounts();
    let calendar = CostCalendar::utc();
    let facts = CostFacts::read_in(&history(NOW), &fleet, &[], NOW, &calendar);
    let default = CostChoices::default();
    let initial = facts.report_in(&default, &fleet, &colors, NOW, 900, &calendar);
    assert_eq!(initial.period.days, 7);
    assert_eq!(initial.columns.len(), 7);
    assert_eq!(initial.columns.last().unwrap().mark, "Today");
    assert!(
        initial
            .accounts
            .iter()
            .any(|r| r.key == "gemini:none" && r.value == Some(0.))
    );
    assert!(
        initial.legends.accounts["codex:work"]
            .name
            .contains("(Codex)")
    );
    assert_eq!(
        initial.missing,
        Uncounted {
            running: 1,
            unpriced: 1
        }
    );
    let normal = facts.report_in(
        &CostChoices {
            measure: "Weekly".into(),
            rate: true,
            ..Default::default()
        },
        &fleet,
        &colors,
        NOW,
        400,
        &calendar,
    );
    assert!(normal.normal);
    assert_eq!(normal.series.len(), 0);
    let selected = facts.report_in(
        &CostChoices {
            account: "claude:work".into(),
            ..Default::default()
        },
        &fleet,
        &colors,
        NOW,
        900,
        &calendar,
    );
    assert_eq!(selected.split, Some(CostSplit::Model));
    assert_eq!(selected.accounts.len(), initial.accounts.len());
    assert!(selected.total.usd < initial.total.usd);
    assert!(selected.models.iter().all(|r| r.key.starts_with("Opus")));
    let one = facts.report_in(
        &CostChoices {
            account: "claude:work".into(),
            model: "Opus 5.5".into(),
            range: CostRange::Today,
            ..Default::default()
        },
        &fleet,
        &colors,
        NOW,
        400,
        &calendar,
    );
    assert!(one.split.is_none());
    assert_eq!(one.columns.len(), 24);
    assert_eq!(one.unit, CostUnit::Hour);
    assert!(!one.normal);
}

#[test]
fn distinguish_a_quiet_period_from_missing_hour_history_and_an_empty_workspace() {
    let (fleet, colors) = accounts();
    let calendar = CostCalendar::utc();
    let mut facts = CostFacts::read_in(&history(NOW), &fleet, &[], NOW, &calendar);
    let choices = CostChoices {
        rate: true,
        ..Default::default()
    };
    let draw =
        |facts: &CostFacts, now| facts.report_in(&choices, &fleet, &colors, now, 900, &calendar);
    let quiet = draw(&facts, NOW + 35 * 86400000);
    assert!(quiet.has_facts);
    assert!(!quiet.hours_unknown);
    assert_eq!(quiet.total.usd, 0.);
    assert!(!draw(&facts, NOW).hours_unknown);
    for f in &mut facts.facts {
        f.tally.hours = 0.;
    }
    let legacy = draw(&facts, NOW);
    assert!(legacy.has_facts && legacy.hours_unknown);
    assert_eq!(legacy.timed_since, None);
    facts.facts.clear();
    let empty = draw(&facts, NOW);
    assert!(!empty.has_facts && !empty.hours_unknown);
}
