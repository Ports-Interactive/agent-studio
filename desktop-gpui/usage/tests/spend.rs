#![cfg(not(target_family = "wasm"))]
mod common;
use common::compare;
use serde_json::{Value, json};
use studio_domain::{Chat, Message, Provider, Settings, Status};
use studio_usage::*;

#[test]
fn provider_tokens_rates_and_own_charges_match_v1() {
    let mut cases = Vec::new();
    let previous =
        json!({"scope":"reply","input":3000,"cachedInput":750,"output":1500,"reasoningOutput":590});
    for model in [
        "gpt-6.2-astra-law",
        "gpt-6-sol",
        "GPT-6.1 Terra",
        "6.1-sol",
        "gpt-5.2",
        "GPT 6.1 Astra",
        "6.3-astra-fast",
        "5.3-codex",
        "6.6-missing",
        "gemini-4-neon-high",
        "Gemini 4 Neon",
        "gemini_5.2_Flash-lite-Max",
        "Gemini 4 Hydrogen",
        "gemini-4-argon",
        "gemini-4-carbon",
        "gemini-3.6-flash",
        "claude-sonnet-5-5",
        "",
        "unregistered",
    ] {
        for provider in Provider::ALL {
            for mode in 0..10 {
                let mut usage = json!({"scope":"reply","input":12000,"cachedInput":3100,"output":2300,"reasoningOutput":750,"model":model,"costUsd":4.5});
                match mode {
                    0 | 1 => {}
                    2 => usage["own"] = json!({"input":71,"output":50,"cachedInput":93}),
                    3 => usage["scope"] = Value::Null,
                    4 => usage["input"] = Value::Null,
                    5 => usage["reasoningOutput"] = json!(0),
                    6 => usage["replyCredits"] = json!(1.23),
                    7 => usage["model"] = Value::Null,
                    8 => usage = Value::Null,
                    _ => usage["input"] = json!(0),
                }
                let fast = mode % 2 == 1;
                let tokens = reply_tokens(provider, &usage, Some(&previous));
                let weight = reply_weight(provider, &usage, Some(&previous), fast, model);
                cases.push((json!({"kind":"tokens","provider":provider,"model":model,"usage":usage,"previous":previous,"fast":fast}),json!({"tokens":tokens,"weight":weight,"codex":codex_rates(model),"gemini":gemini_rates(model)})));
            }
        }
    }
    compare(cases);
}

#[test]
fn estimate_resumed_claude_replies_against_v1() {
    let mut cases = Vec::new();
    for i in 0..24usize {
        let mut total = 0.;
        let mut saved = 0.;
        let mut start = if i % 2 == 0 {
            1_792_245_000_000.
        } else {
            1_780_045_000_000.
        };
        let mut inputs = Vec::new();
        for j in 0..39usize {
            let n = (j * 23 + i * 3) % (i + 5);
            let own = n as f64 * 0.125;
            let launch = n.is_multiple_of(3);
            let from = if !launch {
                total
            } else {
                match n % 5 {
                    0 => 0.,
                    1 => saved,
                    _ => total,
                }
            };
            if launch {
                saved = from;
            }
            let mut cost = if launch { own + from } else { own };
            total = own + from;
            let marked = (i + j).is_multiple_of(7);
            if marked {
                cost = own;
            }
            start += if launch { 36_000_000. } else { 120_000. };
            let reply = CostedReply {
                cost: (!(j + i).is_multiple_of(17)).then_some(cost),
                from: marked.then_some(from),
                tokens: (!n.is_multiple_of(7)).then_some(if n % 4 == 1 { own * 0.2 } else { own }),
                start,
                end: start + 60_000.,
                startup: (!i.is_multiple_of(3)).then_some(if launch { 2000. } else { 5. }),
            };
            inputs.push(reply);
        }
        cases.push((
            json!({"kind":"own","replies":inputs}),
            json!(own_costs(&inputs)),
        ));
    }
    compare(cases);
}

#[test]
fn live_and_historical_chat_charges_and_waits_match_v1() {
    let mut cases = Vec::new();
    const ORIGIN: u64 = 1_795_000_000_000;
    for (provider, model) in [
        (Provider::Claude, "claude-opus-5-5"),
        (Provider::Codex, "gpt-6.2-sol"),
        (Provider::Gemini, "gemini-4-neon"),
    ] {
        let settings = Settings {
            provider,
            model: model.into(),
            connection_id: Some("c1".into()),
            ..Default::default()
        };
        let mut chat = Chat::new(settings.clone(), None, ORIGIN);
        for i in 0..15 {
            let start = ORIGIN + i * 6_000_000;
            chat.messages
                .push(Message::user("Request".into(), start).into());
            let mut m = Message::reply(settings.clone(), start);
            let mut usage = json!({"scope":"reply","model":model,"input":1100000,"output":50000,"cachedInput":1000000,"costUsd":2*(i+1),"sessionCostUsd":0.83,"sessionCredits":4.4});
            match i {
                0 => {
                    m.settings = None;
                }
                1 => {
                    usage["model"] = json!(SYNTHETIC_MODEL);
                    m.extra.insert("modelName".into(), json!("Opus 5.5"));
                }
                2 => {
                    usage["scope"] = Value::Null;
                }
                3 => {
                    usage["input"] = Value::Null;
                }
                4 => {
                    m.settings.as_mut().unwrap().toggle("fastMode");
                }
                5 => {
                    usage["costUsd"] = Value::Null;
                    m.settings.as_mut().unwrap().connection_id = None;
                }
                6 => {
                    usage = Value::Null;
                }
                7 => {
                    m.run_id = None;
                }
                8 => {
                    usage["input"] = json!(4);
                    usage["cachedInput"] = json!(2);
                }
                9 => {
                    usage["own"] = json!({"input":1200,"output":230,"cachedInput":734});
                }
                10 => {
                    usage["model"] = Value::Null;
                }
                11 => {
                    usage["costFrom"] = json!(17);
                }
                _ => {}
            }
            if !usage.is_null() {
                m.extra.insert("usage".into(), usage);
            }
            if i % 2 == 0 {
                m.extra.insert("accountUsage".into(),json!({
                    "before":{"checkedAt":start/1000-1,"windows":[{"id":"five_hour","label":"5-hour","usedPercent":5,"resetsAt":36000}]},
                    "after":{"checkedAt":start/1000+840,"windows":[{"id":"five_hour","label":"5-hour","usedPercent":7,"resetsAt":36000}]},
                }));
            }
            if i % 3 == 0 {
                m.extra
                    .insert("executionLabel".into(), json!("Test · Local / Windows"));
                m.extra.insert("timeSpent".into(),json!({
                    "spent":{"startup":1400,"user":420000,"commands":50000,"held":70000},
                    "timeline":{"kinds":["user","commands","writing","held"],"runs":[2,200000,0,420000,1,50000,2,120000,3,70000]}
                }));
            }
            if i < 14 {
                m.finish(Status::Complete, None, Some(860000));
            }
            chat.messages.push(m.into());
            if [1, 5, 9, 13, 14].contains(&i) {
                cases.push((json!({"kind":"spend","chat":chat}),json!({"spend":chat_spend(&chat),"records":chat_replies(&chat),"costs":claude_costs(&chat.messages)})));
            }
        }
    }
    compare(cases);
}

#[test]
fn observed_credit_changes_and_billing_resets_match_the_reply_footer() {
    let mut cases = Vec::new();
    for code in [
        "USD", "EUR", "BRL", "JPY", "AUD", "INR", "GBP", "CNY", "KRW", "KWD", "CLF", "XAF", "XOF",
        "XCD", "XPF", "CHF", "MXN", "XXX", "HUF", "IQD", "ZZZ",
    ] {
        for (a, b) in [
            (0., 0.),
            (10., 12.5),
            (11., 2.),
            (4.85000001, 5.),
            (24.000001, 24.),
            (0., 0.0000001),
            (0.0000005, 0.),
            (0.0078125, 0.),
            (1.2345675, 0.),
            (19., 24125.3456789),
        ] {
            let mut message = Message::reply(Settings::default(), 0);
            let point =
                |value| json!({"balance":value,"extraUsed":value,"currency":code,"checkedAt":120});
            message.extra.insert(
                "accountUsage".into(),
                json!({"before":point(a),"after":point(b)}),
            );
            let rows = account_changes(&message).unwrap().rows();
            cases.push((
                json!({"kind":"accountChanges","message":message}),
                json!(rows),
            ));
        }
    }
    compare(cases);
}

#[test]
fn account_observations_are_shared_and_ordered() {
    let mut message = Message::reply(Settings::default(), 0);
    let mut before = json!({"balance":5,"extraUsed":11,"currency":"USD","checkedAt":21});
    let after = json!({"balance":4.85000001,"extraUsed":2,"currency":"USD","checkedAt":22});
    message.extra.insert(
        "accountUsage".into(),
        json!({"before":before,"after":after}),
    );
    let delta = account_changes(&message).unwrap();
    assert_eq!(delta.credits, Some(-0.15));
    assert_eq!(delta.extra, Some(("USD".into(), -9.)));
    before["currency"] = json!("EUR");
    message.extra.insert(
        "accountUsage".into(),
        json!({"before":before,"after":after}),
    );
    assert!(account_changes(&message).unwrap().extra.is_none());
    message.extra.insert(
        "accountUsage".into(),
        json!({"before":after,"after":before}),
    );
    assert!(account_changes(&message).is_none());
}

#[test]
fn estimate_uses_snapshot_clocks_even_when_created_at_is_unknown() {
    let mut chat = Chat::new(Settings::default(), None, 1000);
    let mut m = Message::reply(Settings::default(), 1000);
    m.created_at = "unknown".into();
    m.extra.insert(
        "accountUsage".into(),
        json!({
            "before":{"checkedAt":901,"windows":[common::window(300,35.,12000)]},
            "after":{"checkedAt":960,"windows":[common::window(300,37.,12000)]},
        }),
    );
    m.finish(Status::Complete, None, Some(200000));
    chat.messages.push(m.into());
    let records = chat_replies(&chat);
    assert_eq!(records[0].start, 901.);
    assert_eq!(records[0].end, Some(960.));
    assert_eq!(
        records[0].after.as_ref().unwrap().windows[0].used_percent,
        Some(37.)
    );
}
