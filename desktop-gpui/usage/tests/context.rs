#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{Block, Chat, Message, Provider, Settings, Status, estimated_tokens, history};
use studio_usage::*;

fn conversation(values: &[u64]) -> Chat {
    let s = Settings {
        provider: Provider::Claude,
        model: "haiku".into(),
        instructions: "Demo \"測試\" 🌏".into(),
        ..Default::default()
    };
    let mut c = Chat::new(s.clone(), None, 1000);
    for (i, n) in values.iter().enumerate() {
        c.messages
            .push(Message::user(format!("hello {i}\\\n\u{7f}"), 1000).into());
        let mut m = Message::reply(s.clone(), 1000);
        m.blocks
            .push(Arc::new(Block::markdown("A measured reply.".into())));
        m.extra.insert("usage".into(),json!({
            "revision":1,"contextInput":n,"input":n+200,"output":10,"cachedInput":2,"reasoningOutput":5,
            "contextWindow":100000,"model":"claude-haiku"
        }));
        m.extra
            .insert("promptTokensEstimate".into(), json!(n.saturating_sub(1200)));
        m.finish(Status::Complete, None, None);
        c.messages.push(m.into());
    }
    c
}

#[test]
fn compare_compaction_new_settings_and_forecasts_to_original() {
    let mut cases = Vec::new();
    let model = json!({"contextWindow":250000,"contextSource":"Test"});
    let snapshot: UsageSnapshot = serde_json::from_value(json!({
        "provider":"claude","checkedAt":1000,"detail":"","windows":[window(300,50.0,4320)],
        "context":{"model":"haiku","tokens":500000,"source":"Read"}
    }))
    .unwrap();
    for n in [3100, 65000, 85000, 91000, 100000] {
        for kind in 0..11 {
            let mut chat = conversation(&[10000, 20000, 55000, n]);
            let mut settings = chat.settings.clone();
            let last = Arc::make_mut(chat.messages.last_mut().unwrap());
            let u = last.extra.get_mut("usage").unwrap();
            match kind {
                0 => {}
                1 => {
                    u["model"] = SYNTHETIC_MODEL.into();
                }
                2 => {
                    u["compactAt"] = json!(92000);
                    u["compactWindow"] = json!(100000);
                }
                3 => {
                    u["input"] = Value::Null;
                    u["contextInput"] = Value::Null;
                }
                4 => {
                    last.extra.insert(
                        "compactions".into(),
                        json!([{"status":"complete","usageRevision":1}]),
                    );
                }
                5 => {
                    last.extra.insert("compact".into(), true.into());
                }
                6 => {
                    last.status = Status::Running;
                    u["contextInput"] = Value::Null;
                }
                7 => {
                    last.status = Status::Running;
                    last.extra.remove("usage");
                }
                8 => {
                    settings.model = "other".into();
                }
                9 => {
                    settings.connection_id = Some("another".into());
                }
                10 => {
                    chat.messages.clear();
                }
                _ => unreachable!(),
            }
            let draft = "  An unsent draft 🌱\nReady? ";
            let reading = context_for(Some(&chat), &settings, draft, &model, Some(&snapshot));
            assert_eq!(
                measured_context(Some(&chat), &settings, &model, Some(&snapshot)),
                reading.reading
            );
            let actual = json!({"reading":reading,"pace":context_pace(Some(&chat),&settings,&reading),"warning":forecast_warning(&reading),"total":recorded_usage(Some(&chat))});
            cases.push((json!({"kind":"context","chat":chat,"settings":settings,"draft":draft,"model":model,"snapshot":snapshot}),actual));
        }
    }
    compare(cases);
}

#[test]
fn long_prompts_keep_estimates_out_of_the_measured_value() {
    let mut chat = conversation(&[]);
    let body = "long message with \n 🌍".repeat(8192);
    chat.messages.push(Message::user(body.clone(), 1000).into());
    let mut expected = history(&chat.messages);
    expected.push(json!({"role":"user","text":body}));
    let model = json!({"contextWindow":200});
    let result = context_for(Some(&chat), &chat.settings, &body, &model, None);
    assert_eq!(
        result.estimated,
        estimated_tokens(&chat.settings.instructions, &expected)
    );
    assert!(forecast_warning(&result).is_some());
    assert_eq!(result.reported, None);
    assert_eq!(result.percent, None);
    assert_eq!(
        context_pace(Some(&chat), &chat.settings, &result).state,
        ContextState::Unknown
    );
}
