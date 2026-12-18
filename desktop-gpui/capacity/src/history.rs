use crate::{Names, recover};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Timed {
    pub conversation_id: String,
    pub label: String,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum Owner {
    Chat { chat: String },
    Session { session: String },
    System(String),
}
impl Owner {
    pub fn title(&self, names: &Names) -> String {
        match self {
            Self::Chat { chat } => names.title(chat),
            Self::Session { session } => session_name(session).to_owned(),
            Self::System(s) => match s.as_str() {
                "app" => "Agent Studio",
                "system" => "System",
                "wsl" => "WSL",
                _ => "Yours",
            }
            .into(),
        }
    }
}
pub fn session_name(name: &str) -> &'static str {
    match name {
        "claude-app" => "Claude app",
        "claude-cli" => "Claude Code outside Agent Studio",
        "codex" => "Codex outside Agent Studio",
        _ => "Another session",
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Beside {
    Work(Timed),
    Program {
        owner: Owner,
        name: String,
        ms: u64,
        #[serde(rename = "cpuAverage")]
        cpu_average: f64,
        #[serde(rename = "cpuPeak")]
        cpu_peak: f64,
    },
}
impl Beside {
    pub fn title(&self, names: &Names) -> String {
        match self {
            Self::Work(t) => format!("{} · {}", names.title(&t.conversation_id), t.label),
            Self::Program { owner, name, .. } => format!("{} · {name}", owner.title(names)),
        }
    }
    pub fn ms(&self) -> u64 {
        match self {
            Self::Work(t) => t.ms,
            Self::Program { ms, .. } => *ms,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    pub chats: u64,
    pub ms: u64,
    pub refused: u64,
    #[serde(default, deserialize_with = "recover")]
    pub causes: Vec<Timed>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoppedProgram {
    pub name: String,
    pub outcome: String,
}

impl StoppedProgram {
    pub fn outcome(&self) -> &str {
        match self.outcome.as_str() {
            "asking" => "still open",
            "closing" => "still closing",
            "failed" => "not ended",
            "gone" => "already gone",
            other => other,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub conversation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    #[serde(default, deserialize_with = "recover")]
    pub programs: Vec<StoppedProgram>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stopped {
    pub by: String,
    pub conversation_id: String,
    #[serde(default, deserialize_with = "recover")]
    pub background: bool,
    #[serde(default, deserialize_with = "recover")]
    pub programs: Vec<StoppedProgram>,
}

fn one() -> u64 {
    1
}
fn processes<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(Value::deserialize(d)?.as_u64().unwrap_or(1))
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Frozen {
    pub conversation_id: String,
    pub name: String,
    #[serde(default = "one", deserialize_with = "processes")]
    pub processes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub name: String,
    pub owner: Owner,
    pub processes: u64,
    pub cpu_average: f64,
    pub cpu_peak: f64,
    pub memory_peak: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub samples: u64,
    pub cpu_average: f64,
    pub cpu_peak: f64,
    pub holder_average: f64,
    #[serde(default, deserialize_with = "recover")]
    pub inside_wsl: bool,
    pub others_average: f64,
    pub others_peak: f64,
    pub memory_total: u64,
    pub memory_used_peak: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_available_least: Option<u64>,
    #[serde(default, deserialize_with = "recover")]
    pub programs: Vec<Program>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub conversation_id: String,
    pub purpose: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    pub asked_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<u64>,
    pub ended_at: u64,
    pub ended_by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waited_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lull_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contaminated: Option<bool>,
    #[serde(default, deserialize_with = "recover")]
    pub ran_beside: Vec<Beside>,
    #[serde(default, deserialize_with = "recover")]
    pub blockers: Vec<Timed>,
    #[serde(default, deserialize_with = "recover")]
    pub others: Vec<Timed>,
    #[serde(default, deserialize_with = "recover")]
    pub idle: Vec<Timed>,
    #[serde(default, deserialize_with = "recover")]
    pub held: Held,
    #[serde(default, deserialize_with = "recover")]
    pub asks: Vec<Ask>,
    #[serde(default, deserialize_with = "recover")]
    pub stopped: Vec<Stopped>,
    #[serde(default, deserialize_with = "recover")]
    pub frozen: Vec<Frozen>,
    #[serde(
        default,
        deserialize_with = "recover",
        skip_serializing_if = "Option::is_none"
    )]
    pub machine: Option<Machine>,
}

impl Record {
    pub fn waited(&self) -> u64 {
        self.waited_ms.unwrap_or_else(|| {
            if self.opened_at.is_none() {
                self.ended_at.saturating_sub(self.asked_at)
            } else {
                0
            }
        })
    }
    pub fn ended(&self) -> &'static str {
        if self.ended_by == "reply" {
            "Its reply ended"
        } else {
            "Released"
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TurnRecord {
    pub id: String,
    pub conversation_id: String,
    pub name: String,
    #[serde(default, deserialize_with = "recover")]
    pub landing: bool,
    pub purpose: String,
    pub asked_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<u64>,
    pub ended_at: u64,
    pub ended_by: String,
    #[serde(default, deserialize_with = "recover")]
    pub waited_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held_ms: Option<u64>,
    #[serde(default, deserialize_with = "recover")]
    pub waiting: u64,
}

impl TurnRecord {
    pub fn ended(&self) -> Option<&'static str> {
        match self.ended_by.as_str() {
            "reply" => Some("its reply ended"),
            "stalled" => Some("its work used no CPU"),
            "closed" => Some("its chat was closed"),
            "train" => Some("a merge train took it over"),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub count: u64,
    pub waited_ms: u64,
    pub window_ms: u64,
    pub held_ms: u64,
    pub refused: u64,
    pub contaminated: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub reservations: Vec<Record>,
    pub turns: Vec<TurnRecord>,
    pub totals: Totals,
}
impl History {
    /// pc_history stores independent log rows from different app versions.
    /// Unknown kinds, damaged lines and incomplete tails do not hide older rows.
    pub fn parse(values: Value) -> Self {
        let mut history = Self::default();
        let Value::Array(values) = values else {
            return history;
        };
        for row in values {
            match row.get("kind") {
                Some(k) if k == "turn" => {
                    if let Ok(turn) = serde_json::from_value(row) {
                        history.turns.push(turn)
                    }
                }
                None | Some(Value::Null) => {
                    if let Ok(record) = serde_json::from_value::<Record>(row) {
                        let totals = &mut history.totals;
                        totals.count += 1;
                        totals.waited_ms = totals.waited_ms.saturating_add(record.waited());
                        totals.window_ms = totals
                            .window_ms
                            .saturating_add(record.window_ms.unwrap_or_default());
                        totals.held_ms = totals.held_ms.saturating_add(record.held.ms);
                        totals.refused = totals.refused.saturating_add(record.held.refused);
                        totals.contaminated += u64::from(record.contaminated.unwrap_or(false));
                        history.reservations.push(record);
                    }
                }
                _ => {}
            }
        }
        history
            .reservations
            .sort_by_key(|r| std::cmp::Reverse(r.ended_at));
        history.turns.sort_by_key(|r| std::cmp::Reverse(r.ended_at));
        history
    }
}
