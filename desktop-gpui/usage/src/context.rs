//! Reported context is cheap to project while a reply streams. The optional
//! complete forecast walks history only when a caller explicitly requests it.
use crate::{PaceTone, SYNTHETIC_MODEL, UsageSnapshot};
use serde::Serialize;
use serde_json::Value;
use std::{io::Write, ops::Deref};
use studio_domain::{Chat, Message, Properties, Role, Settings, Status, history};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextReading {
    pub reported: Option<u64>,
    pub reported_model: Option<String>,
    pub unavailable_reason: &'static str,
    pub next_capacity: Option<u64>,
    pub capacity: Option<u64>,
    pub compact_at: Option<u64>,
    pub source: String,
    pub percent: Option<f64>,
    pub calibrated: bool,
    pub last_input: Option<u64>,
    pub streaming: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    #[serde(flatten)]
    pub reading: ContextReading,
    pub estimated: u64,
    pub estimated_percent: Option<f64>,
    pub draft_tokens: u64,
    pub draft_included: bool,
}

impl Deref for Context {
    type Target = ContextReading;
    fn deref(&self) -> &ContextReading {
        &self.reading
    }
}

fn same_settings(message: &Message, settings: &Settings) -> bool {
    message.settings.as_ref().is_some_and(|s| {
        s.provider == settings.provider
            && s.model == settings.model
            && s.reasoning == settings.reasoning
            && s.instructions == settings.instructions
    })
}

fn compacted(message: &Message, only_after_usage: bool) -> bool {
    let revision = message.get("usage")["revision"].as_u64().unwrap_or(0);
    message.list("compactions").iter().any(|item| {
        item["status"] == "complete"
            && (!only_after_usage || item["usageRevision"].as_u64().unwrap_or(0) >= revision)
    })
}

fn read(
    chat: Option<&Chat>,
    settings: &Settings,
    model: &Value,
    snapshot: Option<&UsageSnapshot>,
) -> (ContextReading, u64) {
    let replies = chat
        .into_iter()
        .flat_map(|c| c.messages.iter().rev())
        .map(|m| m.as_ref())
        .filter(|m| m.role == Role::Assistant);
    let latest = replies.clone().find(|m| {
        m.status != Status::Running
            || m.get("usage")["contextInput"].is_number()
            || m.flag("compact")
            || compacted(m, false)
    });
    let compatible = latest.filter(|m| same_settings(m, settings));
    let usage = compatible.map_or(&Value::Null, |m| m.get("usage"));
    let reported = compatible
        .filter(|m| !m.flag("compact") && !compacted(m, true) && usage["model"] != SYNTHETIC_MODEL)
        .and_then(|_| usage["contextInput"].as_u64());
    let measured_compact = reported.and_then(|_| usage["compactWindow"].as_u64());
    let measured =
        measured_compact.or_else(|| reported.and_then(|_| usage["contextWindow"].as_u64()));
    let previous = replies.clone().find(|m| {
        same_settings(m, settings)
            && m.get("promptTokensEstimate").is_number()
            && (m.get("usage")["contextInput"].is_number() || m.get("usage")["input"].is_number())
    });
    let prior = previous.map_or(&Value::Null, |m| m.get("usage"));
    let last_input = prior["contextInput"]
        .as_u64()
        .or_else(|| prior["input"].as_u64());
    let overhead = last_input.unwrap_or(0).saturating_sub(
        previous
            .and_then(|m| m.get("promptTokensEstimate").as_u64())
            .unwrap_or(0),
    );
    let last_compact = usage["compactWindow"]
        .as_u64()
        .or_else(|| prior["compactWindow"].as_u64());
    let offered = snapshot
        .and_then(|s| s.context.as_ref())
        .unwrap_or(&Value::Null);
    let next_capacity = last_compact
        .or_else(|| offered["tokens"].as_u64())
        .or_else(|| model["contextWindow"].as_u64())
        .or_else(|| prior["contextWindow"].as_u64());
    let capacity = measured.or(next_capacity);
    let source = if measured.is_some_and(|n| n > 0) {
        if measured_compact.is_some_and(|n| n > 0) {
            "Compaction window reported with this response"
        } else {
            "Window reported with this response"
        }
    } else if last_compact.is_some_and(|n| n > 0) {
        "Last provider response"
    } else {
        offered["source"]
            .as_str()
            .or_else(|| model["contextSource"].as_str())
            .unwrap_or(if prior["contextWindow"].as_u64().is_some_and(|n| n > 0) {
                "Last provider response"
            } else {
                "Capacity not reported"
            })
    };
    let reason = if latest.is_none() {
        "Send a message to get the first provider reading."
    } else if compatible.is_none() {
        "Send a message with these settings to measure its context."
    } else {
        "This reply did not include a request-level context reading."
    };
    let percent = reported
        .zip(capacity.filter(|n| *n > 0))
        .map(|(r, c)| r as f64 / c as f64 * 100.0);
    let reading = ContextReading {
        reported,
        reported_model: reported.map(|_| usage["model"].as_str().unwrap_or(&settings.model).into()),
        unavailable_reason: reason,
        next_capacity,
        capacity,
        compact_at: measured_compact.and_then(|_| usage["compactAt"].as_u64()),
        source: source.to_owned(),
        percent,
        calibrated: last_input.is_some(),
        last_input,
        streaming: replies.into_iter().any(Message::running),
    };
    (reading, overhead)
}

pub fn measured_context(
    chat: Option<&Chat>,
    settings: &Settings,
    model: &Value,
    snapshot: Option<&UsageSnapshot>,
) -> ContextReading {
    read(chat, settings, model, snapshot).0
}

// Count escaped UTF-8 JSON exactly without materializing another copy of the
// prompt. Message images, activity and other ignored content are never counted.
#[derive(Default)]
struct Count(u64);
impl Write for Count {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0 += data.len() as u64;
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[derive(Serialize)]
struct PromptEntry<'a> {
    role: &'a str,
    text: &'a str,
}

pub fn context_for(
    chat: Option<&Chat>,
    settings: &Settings,
    draft: &str,
    model: &Value,
    snapshot: Option<&UsageSnapshot>,
) -> Context {
    let (reading, overhead) = read(chat, settings, model, snapshot);
    let mut count = Count(br#"{"agent_instructions":,"conversation":[]}"#.len() as u64);
    serde_json::to_writer(&mut count, &settings.instructions).expect("serializable instructions");
    let mut comma = false;
    let mut add = |count: &mut Count, role: &str, text: &str| {
        count.0 += u64::from(comma);
        comma = true;
        serde_json::to_writer(count, &PromptEntry { role, text }).expect("serializable prompt");
    };
    if let Some(chat) = chat {
        for message in &chat.messages {
            for entry in history(std::slice::from_ref(message)) {
                if let (Some(role), Some(text)) = (entry["role"].as_str(), entry["text"].as_str()) {
                    add(&mut count, role, text);
                }
            }
        }
        if let Some(reply) = chat.running() {
            let text = reply.text();
            if !text.is_empty() {
                add(&mut count, "assistant", &text);
            }
        }
    }
    let tokens = |bytes: u64| 85 + bytes.div_ceil(4);
    let without = tokens(count.0);
    let draft = draft.trim();
    if !draft.is_empty() {
        add(&mut count, "user", draft);
    }
    let with = tokens(count.0);
    let estimated = with.saturating_add(overhead);
    let estimated_percent = reading
        .next_capacity
        .filter(|n| *n > 0)
        .map(|cap| estimated as f64 / cap as f64 * 100.0);
    Context {
        reading,
        estimated,
        estimated_percent,
        draft_tokens: with - without,
        draft_included: !draft.is_empty(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContextState {
    Room,
    Growing,
    Watch,
    Near,
    Full,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPace {
    pub state: ContextState,
    pub label: &'static str,
    pub tone: PaceTone,
    pub advice: String,
    pub remaining_tokens: Option<u64>,
    pub growth_per_reply: Option<f64>,
    pub growth_samples: usize,
    pub replies_to_warning: Option<u64>,
}

pub fn context_pace(
    chat: Option<&Chat>,
    settings: &Settings,
    context: &ContextReading,
) -> ContextPace {
    let (Some(reported), Some(capacity), Some(_)) = (
        context.reported,
        context.capacity.filter(|n| *n > 0),
        context.percent,
    ) else {
        return ContextPace {
            state: ContextState::Unknown,
            label: "Status unavailable",
            tone: PaceTone::Muted,
            advice: "Measured context and a known window are needed to assess room.".into(),
            remaining_tokens: None,
            growth_per_reply: None,
            growth_samples: 0,
            replies_to_warning: None,
        };
    };
    let mut points = vec![];
    let mut model = None;
    for m in chat
        .into_iter()
        .flat_map(|c| c.messages.iter().rev())
        .filter(|m| m.role == Role::Assistant)
    {
        if points.len() == 6 || m.flag("compact") || compacted(m, false) {
            break;
        }
        let usage = m.get("usage");
        let count = usage["contextInput"].as_u64();
        if points.is_empty() && m.running() && count.is_none() {
            continue;
        }
        let Some(count) = count else {
            break;
        };
        let window = usage["compactWindow"]
            .as_u64()
            .or_else(|| usage["contextWindow"].as_u64());
        if !same_settings(m, settings)
            || window.is_some_and(|n| n != capacity)
            || points
                .last()
                .is_some_and(|n| count > *n || model != usage["model"].as_str())
        {
            break;
        }
        model = usage["model"].as_str();
        points.push(count);
    }
    let samples = points.len().saturating_sub(1);
    let growth = (samples >= 2).then(|| (points[0] - points[samples]) as f64 / samples as f64);
    let room = context.compact_at.unwrap_or(capacity);
    let mark = context
        .compact_at
        .map_or(capacity as f64 * 0.8, |n| n as f64);
    let to_warning = growth
        .filter(|g| *g > 0.0)
        .map(|g| ((mark - reported as f64) / g).ceil().max(0.0) as u64);
    let used = reported as f64 / room as f64 * 100.0;
    let compacts = context.compact_at.is_some();
    let (state, label, tone) = if used >= 100.0 {
        (
            ContextState::Full,
            if compacts {
                "Compacts next"
            } else {
                "At capacity"
            },
            PaceTone::Danger,
        )
    } else if used >= 90.0 {
        (ContextState::Near, "Nearly full", PaceTone::Danger)
    } else if used >= 80.0 {
        (ContextState::Watch, "Watch context", PaceTone::Watch)
    } else if to_warning.is_some_and(|n| n <= 3) {
        (ContextState::Growing, "Growing quickly", PaceTone::Watch)
    } else {
        (ContextState::Room, "Room available", PaceTone::Good)
    };
    let agent = settings.provider.name();
    let advice = match state {
        ContextState::Full if compacts => {
            format!("{agent} compacts this chat at its next request.")
        }
        ContextState::Full => "Start a new chat with a summary before continuing.".into(),
        ContextState::Room => "There is room to continue this chat.".into(),
        _ if compacts => format!("{agent} compacts this chat soon."),
        ContextState::Near => "Start a new chat soon; carry over a short summary.".into(),
        _ => "Summarize and start a new chat soon.".into(),
    };
    ContextPace {
        state,
        label,
        tone,
        advice,
        remaining_tokens: Some(room.saturating_sub(reported)),
        growth_per_reply: growth,
        growth_samples: samples,
        replies_to_warning: to_warning,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastWarning {
    pub label: &'static str,
    pub tone: PaceTone,
    pub advice: &'static str,
}
pub fn forecast_warning(context: &Context) -> Option<ForecastWarning> {
    let percent = context.estimated_percent.filter(|n| *n >= 80.0)?;
    Some(ForecastWarning {
        label: if percent >= 100.0 {
            "Estimate exceeds window"
        } else if percent >= 90.0 {
            "Estimate nearly full"
        } else {
            "Estimate above 80%"
        },
        tone: if percent >= 90.0 {
            PaceTone::Danger
        } else {
            PaceTone::Watch
        },
        advice: if percent >= 90.0 {
            "Shorten the draft or start a new chat before sending."
        } else {
            "Keep the next message focused; consider a new chat soon."
        },
    })
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordedUsage {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub reasoning: u64,
    pub measured: u64,
    pub input_measured: u64,
    pub output_measured: u64,
    pub missing: u64,
}
pub fn recorded_usage(chat: Option<&Chat>) -> RecordedUsage {
    let mut total = RecordedUsage::default();
    for m in chat
        .into_iter()
        .flat_map(|c| &c.messages)
        .filter(|m| m.role == Role::Assistant)
    {
        let usage = m.get("usage");
        let input = usage["input"].as_u64();
        let output = usage["output"].as_u64();
        if input.is_none() || output.is_none() {
            total.missing += 1;
        }
        if input.is_none() && output.is_none() {
            continue;
        }
        total.measured += 1;
        total.input_measured += u64::from(input.is_some());
        total.output_measured += u64::from(output.is_some());
        total.input = total.input.saturating_add(input.unwrap_or(0));
        total.output = total.output.saturating_add(output.unwrap_or(0));
        total.cached = total
            .cached
            .saturating_add(usage["cachedInput"].as_u64().unwrap_or(0));
        total.reasoning = total
            .reasoning
            .saturating_add(usage["reasoningOutput"].as_u64().unwrap_or(0));
    }
    total
}
