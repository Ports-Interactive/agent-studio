//! The window's rules for sending a message and this module's, on the same cases
//! (docs/decisions/one-core.md): each line of a file names a rule, what it was given and what the
//! window's answered. `node scripts/send-cases.mjs <file.jsonl>` records those the window's unit tests
//! ask, and src/lib/send-cases.test.ts what the window makes of a copy of real chats, whose folder
//! `SEND_CASES_CHATS` names; then `SEND_CASES=<file.jsonl> cargo test -p agent-studio-core
//! sends::differential -- --ignored`. `SEND_DIFFERENCES` names a file for the cases that differ.
use super::{
    idle,
    limits::{self, Reading, Step},
    queue, request,
};
use crate::{
    background_work::OwnTurns,
    light,
    providers::ChatMessage,
    relay_sync::json::{get, list, same, text, truthy},
    usage::LimitWindow,
};
use serde_json::{json, value::RawValue, Value};
use std::{
    collections::BTreeMap,
    io::{BufRead, Write},
    path::PathBuf,
};

/// A history as the window writes it into a request.
fn written(messages: &[ChatMessage]) -> Value {
    messages
        .iter()
        .map(|message| {
            let mut value = serde_json::to_value(message).unwrap();
            if !message.interim.is_empty() {
                value["interim"] = json!(message.interim);
            }
            value
        })
        .collect()
}

/// An account's reading as the window holds one.
fn reading(snapshot: &Value) -> Option<Reading> {
    let snapshot = Some(snapshot).filter(|snapshot| snapshot.is_object())?;
    let windows = list(snapshot, "windows")
        .iter()
        .map(|window| LimitWindow {
            checked_at: window["checkedAt"].as_u64(),
            id: text(window, "id").unwrap_or_default().into(),
            label: text(window, "label").unwrap_or_default().into(),
            used_percent: window["usedPercent"].as_f64(),
            resets_at: window["resetsAt"].clone(),
            window_minutes: window["windowMinutes"].as_u64(),
            model: text(window, "model").map(Into::into),
            bucket: text(window, "bucket").unwrap_or_default().into(),
        })
        .collect();
    let refused = &snapshot["live"]["limitStatus"];
    let binds = refused["status"] == "rejected"
        && matches!(
            refused["limitType"].as_str(),
            Some("five_hour" | "seven_day")
        );
    Some(Reading {
        checked_at: snapshot["checkedAt"].as_u64().unwrap_or(0),
        windows,
        default_model: snapshot["context"]["model"].as_str().map(Into::into),
        refused: refused["resetsAt"].as_u64().filter(|_| binds),
    })
}

fn last(conversation: &Value) -> Option<&Value> {
    list(conversation, "messages").last()
}
fn fruitless(messages: &[Value]) -> u32 {
    limits::fruitless(|back| {
        messages
            .len()
            .checked_sub(back + 1)
            .map(|index| messages[index].clone())
    })
}

/// What this module answers where the window answered, or none for a case the window alone has.
fn answer(rule: &str, args: &[Value]) -> Option<Value> {
    let arg = |index: usize| args.get(index).unwrap_or(&Value::Null);
    Some(match rule {
        "historyFor" => {
            let messages = list(arg(0), "messages");
            let texts: Vec<Box<RawValue>> = messages
                .iter()
                .map(|message| serde_json::value::to_raw_value(message).unwrap())
                .collect();
            let texts: Vec<&RawValue> = texts.iter().map(|text| &**text).collect();
            written(&request::earlier(&texts, None, None).ok()?.messages)
        }
        "lastReplyOf" => {
            let texts: Vec<Box<RawValue>> = list(arg(0), "messages")
                .iter()
                .map(|message| serde_json::value::to_raw_value(message).unwrap())
                .collect();
            let texts: Vec<&RawValue> = texts.iter().map(|text| &**text).collect();
            let reply = request::earlier(&texts, None, None).ok()?.last_reply;
            reply.map_or(Value::Null, |reply| {
                let mut value = json!({"runId": reply.run_id});
                if !reply.steering.is_empty() {
                    value["steering"] = json!(reply.steering);
                }
                value
            })
        }
        "estimatePromptTokens" => {
            let messages: Vec<ChatMessage> = serde_json::from_value(arg(1).clone()).ok()?;
            json!(request::estimated_tokens(
                text(arg(0), "instructions").unwrap_or_default(),
                &messages
            ))
        }
        "queueStep" => {
            let conversation = arg(0);
            let connection = text(&conversation["settings"], "connectionId");
            let waiting = arg(1).as_array()?;
            match queue::step(
                last(conversation),
                connection,
                waiting,
                truthy(Some(arg(2))),
            ) {
                queue::Step::Wait => json!({"kind": "wait"}),
                queue::Step::Send(message) => json!({"kind": "send", "message": message}),
                queue::Step::Hold(ids) => {
                    let ids: Vec<&Value> = waiting
                        .iter()
                        .map(|message| &message["id"])
                        .filter(|id| ids.contains(id.as_str().unwrap_or_default()))
                        .collect();
                    json!({"kind": "hold", "ids": ids})
                }
            }
        }
        "takeOverTarget" => {
            // The stretch and what refused it are the app's own to know; the rest is the rule.
            let conversation = arg(0);
            let reply = last(conversation)?;
            let run = text(reply, "runId").unwrap_or_default();
            let wait = match arg(2).get(run) {
                Some(heard) => heard.clone(),
                None => reply["backgroundWait"].clone(),
            };
            let waits = truthy(Some(&wait)) && arg(1).get(run) != Some(&wait);
            if waits && queue::hands_over(reply, &conversation["settings"]) {
                json!({"reply": reply, "wait": wait})
            } else {
                Value::Null
            }
        }
        "continueStep" => {
            let conversation = arg(0);
            let settings = &conversation["settings"];
            let reading = reading(arg(1));
            match limits::step(
                last(conversation)?,
                fruitless(list(conversation, "messages")),
                text(settings, "provider").unwrap_or_default(),
                text(settings, "model").unwrap_or_default(),
                reading.as_ref(),
                arg(2).as_f64()? as i64,
                truthy(Some(arg(3))),
            ) {
                Step::Wait => json!({"kind": "wait"}),
                Step::Read => json!({"kind": "read"}),
                Step::Send => json!({"kind": "send"}),
                Step::Plan(plan) => json!({"kind": "plan", "plan": plan}),
            }
        }
        "fruitlessContinues" => json!(fruitless(arg(0).as_array()?)),
        "namedReset" => json!(limits::named_reset(
            arg(0).as_str()?,
            arg(1).as_str()?,
            arg(2).as_f64()? as i64
        )),
        "exhaustedUntil" => {
            let chat = arg(1);
            let until = reading(arg(0)).and_then(|reading| {
                reading.exhausted_until(
                    text(chat, "provider").unwrap_or_default(),
                    text(chat, "model").unwrap_or_default(),
                    arg(2).as_f64().unwrap_or_default() as i64,
                )
            });
            json!(until)
        }
        "idleCompactPlan" => {
            let conversation = arg(0);
            let own = Some(arg(2))
                .filter(|own| own.is_object())
                .map(|own| OwnTurns {
                    running: truthy(own.get("running")),
                    requested: own["requestedAt"].as_f64().map(|at| limits::iso(at as i64)),
                    ttl: own["ttl"].as_u64(),
                    compacted: truthy(own.get("compacted")),
                });
            let reply = last(conversation)?;
            let plan = idle::plan(
                &idle::Chat {
                    archived: truthy(conversation.get("archived")),
                    rewound: get(conversation, "rewind").is_some(),
                    settings: &conversation["settings"],
                    last: reply,
                },
                arg(1).as_f64()?,
                own.as_ref(),
            );
            plan.map_or(
                Value::Null,
                |plan| json!({"replyId": reply["id"], "due": plan.due, "until": plan.until}),
            )
        }
        _ => return None,
    })
}

/// What this module makes of a real chat for a request, where the window's rules answered.
fn request_of(chats: &std::path::Path, case: &Value) -> Value {
    let chat = std::fs::read_to_string(chats.join(case["file"].as_str().unwrap())).unwrap();
    let fields = light::fields(&chat).unwrap();
    let messages = request::messages(&fields).unwrap();
    let settings = &case["settings"];
    let earlier = request::earlier(
        &messages,
        text(settings, "connectionId"),
        case["ended"].as_str(),
    )
    .unwrap();
    let instructions = text(settings, "instructions").unwrap_or_default();
    json!({
        "history": written(&earlier.messages),
        "lastReply": earlier.last_reply.map(|reply| {
            let mut value = json!({"runId": reply.run_id});
            if !reply.steering.is_empty() {
                value["steering"] = json!(reply.steering);
            }
            value
        }),
        "accountSwitch": earlier.account_switch,
        "estimate": request::estimated_tokens(instructions, &earlier.messages),
    })
}

#[test]
#[ignore = "Opt-in: compares the window's recorded cases (SEND_CASES) with this module"]
fn the_window_and_the_app_send_alike() {
    let Ok(path) = std::env::var("SEND_CASES") else {
        eprintln!("SEND_CASES names no file of cases");
        return;
    };
    let chats = std::env::var("SEND_CASES_CHATS").ok().map(PathBuf::from);
    let cases = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut differences = std::env::var("SEND_DIFFERENCES")
        .ok()
        .map(|path| std::fs::File::create(path).unwrap());
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (number, line) in cases.lines().enumerate() {
        let line = line.unwrap();
        if line.is_empty() || line == r#"{"skipped":true}"# {
            continue;
        }
        let case: Value = serde_json::from_str(&line).unwrap();
        let rule = case["rule"].as_str().unwrap().to_owned();
        let given = if rule == "request" {
            chats.as_ref().map(|chats| request_of(chats, &case))
        } else {
            answer(&rule, case["args"].as_array().unwrap())
        };
        let Some(given) = given else {
            continue;
        };
        let count = counts.entry(rule).or_default();
        if same(&given, &case["answer"]) {
            count.0 += 1;
            continue;
        }
        count.1 += 1;
        if let Some(file) = &mut differences {
            let difference = json!({"line": number + 1, "case": case, "app": given});
            writeln!(file, "{difference}").unwrap();
        }
    }
    for (rule, (alike, differ)) in &counts {
        eprintln!("{rule}: {alike} alike, {differ} otherwise");
    }
    assert!(!counts.is_empty(), "the file holds cases");
    assert!(
        counts.values().all(|(_, differ)| *differ == 0),
        "the app sends otherwise than the window"
    );
}
