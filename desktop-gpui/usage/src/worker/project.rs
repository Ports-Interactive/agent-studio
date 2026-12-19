//! Explicit, local worker projections. In particular, additions to a future
//! workspace schema must not start sending large fields to the worker.
use super::{
    wire::{Field, Frame},
    *,
};
use serde_json::{Value, json};
use studio_domain::{Account, Block, Connection, Fields, Properties, Settings};

fn fields(obj: &Value, keys: &[&str]) -> Fields {
    keys.iter()
        .filter_map(|&key| obj.get(key).cloned().map(|v| (key.into(), v)))
        .collect()
}
pub(super) fn settings(s: &Settings) -> Settings {
    let mut next = Settings {
        provider: s.provider,
        model: s.model.clone(),
        connection_id: s.connection_id.clone(),
        ..Default::default()
    };
    if s.flag("fastMode") {
        next.extra.insert("fastMode".into(), Value::Bool(true));
    }
    next
}
pub(super) fn fleet(source: &Fleet) -> Fleet {
    Fleet {
        accounts: source
            .accounts
            .iter()
            .map(|a| Account {
                id: a.id.clone(),
                name: a.name.clone(),
                provider: a.provider,
                purpose: String::new(),
                extra: Default::default(),
            })
            .collect(),
        connections: source
            .connections
            .iter()
            .map(|c| Connection {
                id: c.id.clone(),
                environment_id: String::new(),
                account_id: c.account_id.clone(),
                profile: String::new(),
                extra: Default::default(),
            })
            .collect(),
        ..Default::default()
    }
}
pub(super) fn readings(items: Vec<UsageSnapshot>) -> Vec<UsageSnapshot> {
    items
        .into_iter()
        .map(|reading| UsageSnapshot {
            connection_id: reading.connection_id,
            provider: reading.provider,
            checked_at: reading.checked_at,
            windows: reading.windows,
            ..Default::default()
        })
        .collect()
}

fn observation(point: &Value) -> Value {
    let Some(windows) = point["windows"].as_array() else {
        return Value::Null;
    };
    let items = windows
        .iter()
        .map(|w| {
            Value::Object(fields(
                w,
                &[
                    "id",
                    "label",
                    "usedPercent",
                    "resetsAt",
                    "model",
                    "checkedAt",
                ],
            ))
        })
        .collect::<Vec<_>>();
    json!({"checkedAt":point["checkedAt"],"windows":items})
}
fn statistics(source: &Message) -> Fields {
    let mut next = Fields::new();
    for key in ["modelName", "executionLabel"] {
        if let Some(value) = source.extra.get(key) {
            next.insert(key.into(), value.clone());
        }
    }
    let usage = source.get("usage");
    if usage.is_object() {
        let mut usage_fields = fields(
            usage,
            &[
                "scope",
                "model",
                "input",
                "output",
                "cachedInput",
                "reasoningOutput",
                "costUsd",
                "costFrom",
                "replyCredits",
                "sessionCostUsd",
                "sessionCredits",
            ],
        );
        if usage["own"].is_object() {
            usage_fields.insert(
                "own".into(),
                Value::Object(fields(
                    &usage["own"],
                    &["input", "output", "cachedInput", "reasoningOutput"],
                )),
            );
        }
        next.insert("usage".into(), Value::Object(usage_fields));
    }
    let point = source.get("accountUsage");
    if !point.is_null() {
        next.insert(
            "accountUsage".into(),
            json!({"before":observation(&point["before"]),"after":observation(&point["after"])}),
        );
    }
    next
}

fn first(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .into()
}

fn tool(source: &Value) -> Value {
    let mut item = fields(
        source,
        &[
            "category",
            "name",
            "operation",
            "command",
            "commandRun",
            "detail",
            "path",
            "query",
            "status",
            "parentId",
            "background",
            "startMs",
            "elapsedMs",
            "writeMs",
        ],
    );
    if let Some(facts) = source["facts"].as_array() {
        item.insert(
            "facts".into(),
            Value::Array(
                facts
                    .iter()
                    .filter(|f| {
                        matches!(
                            f["label"].as_str(),
                            Some(
                                "Hook"
                                    | "Prompt"
                                    | "Files"
                                    | "Measurement"
                                    | "Ran beside"
                                    | "Connection"
                            )
                        )
                    })
                    .map(|f| Value::Object(fields(f, &["label", "value"])))
                    .collect(),
            ),
        );
    }
    if let Some(agents) = source["agents"].as_array() {
        item.insert(
            "agents".into(),
            Value::Array(
                agents
                    .iter()
                    .filter(|agent| agent["parentId"].as_str().unwrap_or_default().is_empty())
                    .map(|a| {
                        Value::Object(fields(
                            a,
                            &[
                                "id",
                                "name",
                                "status",
                                "task",
                                "background",
                                "startMs",
                                "elapsedMs",
                            ],
                        ))
                    })
                    .collect(),
            ),
        );
    }
    if let Some(url) = source["sources"][0]["url"].as_str() {
        item.insert("sources".into(), json!([{"url":url}]));
    }
    Value::Object(item)
}

fn block(item: &Block, user: bool) -> Option<Frame> {
    let part = match item {
        Block::Markdown { text, .. } if user => Block::markdown(first(text)),
        Block::Activity {
            text,
            tool: source,
            progress,
            ..
        } if !user && (source.is_some() || progress.is_some()) => Block::Activity {
            text: if progress.is_some() {
                first(text)
            } else {
                String::new()
            },
            tool: source.as_deref().map(tool).map(Arc::new),
            progress: progress.clone(),
            order: None,
            extra: Default::default(),
        },
        _ => return None,
    };
    Some(Frame::Block(Arc::new(part)))
}

pub(super) fn message(
    source: &Message,
    index: usize,
    timing: bool,
) -> impl Iterator<Item = Frame> + '_ {
    let mut extra = if timing {
        Fields::new()
    } else {
        statistics(source)
    };
    if let Some(duration) = source.extra.get("durationMs") {
        extra.insert("durationMs".into(), duration.clone());
    }
    let ledger = source.get("timeSpent");
    let timeline = &ledger["timeline"];
    if ledger.is_object() {
        let mut detail = fields(ledger, &["spent"]);
        if timing {
            detail.extend(fields(ledger, &["requests", "retries"]));
            detail.insert("steps".into(), json!([]));
            detail.insert("notes".into(), json!([]));
        }
        if timeline.is_object() {
            detail.insert(
                "timeline".into(),
                json!({"kinds":timeline["kinds"],"runs":[]}),
            );
        }
        extra.insert("timeSpent".into(), Value::Object(detail));
    }
    let item = Message {
        id: source.id.clone(),
        role: source.role,
        status: source.status,
        blocks: Vec::new(),
        created_at: source.created_at.clone(),
        settings: if timing {
            None
        } else {
            source.settings.as_ref().map(settings)
        },
        run_id: source.run_id.clone(),
        extra,
    };
    fn list(v: &Value) -> &[Value] {
        v.as_array().map_or(&[], Vec::as_slice)
    }
    let runs = list(&timeline["runs"]);
    let steps = list(&ledger["steps"]);
    let notes = list(&ledger["notes"]);
    let spans = [
        (Field::Runs, runs),
        (Field::Steps, if timing { steps } else { &[] }),
        (Field::Notes, if timing { notes } else { &[] }),
    ];
    let header = Frame::Message {
        index,
        item: Box::new(item),
    };
    std::iter::once(header)
        .chain(spans.into_iter().flat_map(|(field, items)| {
            items.chunks(256).map(move |chunk| Frame::Ledger {
                field,
                items: chunk.to_vec(),
            })
        }))
        .chain(
            source.blocks[..if timing { source.blocks.len() } else { 0 }]
                .iter()
                .filter_map(|b| block(b, source.role == Role::User)),
        )
}
