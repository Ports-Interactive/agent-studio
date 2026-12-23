//! The reservations and turns this computer kept (app data `reservations/history.jsonl`, `pcRecords`
//! in src/lib/pc-reservations.ts). A record written before a field existed reads without it, and what
//! is no record of either is left out.
use super::words::took;
use crate::{
    format::Millis,
    model::{
        read::{each, json, maybe},
        resources::Owner,
    },
};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::value::RawValue;

/// How long something of a chat's took.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timed {
    pub conversation_id: SharedString,
    pub label: SharedString,
    pub ms: Millis,
}

impl Timed {
    /// Its chat was asked to hand over what it holds, rather than ran a command.
    pub fn hands_over(&self) -> bool {
        self.label == "handing over"
    }
}

/// Heavy work that ran beside a measurement: another chat's command or call, or a program the
/// computer's readings show busy.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Beside {
    Work(Timed),
    #[serde(rename_all = "camelCase")]
    Program {
        owner: Owner,
        name: SharedString,
        ms: Millis,
        cpu_average: f64,
    },
}

impl Beside {
    pub fn ms(&self) -> Millis {
        match self {
            Self::Work(work) => work.ms,
            Self::Program { ms, .. } => *ms,
        }
    }

    pub fn cpu(&self) -> Option<f64> {
        match self {
            Self::Work(_) => None,
            Self::Program { cpu_average, .. } => Some(*cpu_average),
        }
    }

    /// Whose it was and what, in one line.
    pub fn says(&self, title: &dyn Fn(&str) -> SharedString) -> String {
        match self {
            Self::Work(work) => format!("{} · {}", title(&work.conversation_id), work.label),
            Self::Program { owner, name, .. } => format!("{} · {name}", owner_name(owner, title)),
        }
    }
}

/// How long other chats waited because of a measurement, and on what.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct HeldUp {
    pub chats: usize,
    pub ms: Millis,
    /// How many commands and calls waited.
    pub refused: usize,
    #[serde(default, deserialize_with = "each")]
    pub causes: Vec<Timed>,
}

/// A chat asked to hand over what it held.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub conversation_id: SharedString,
    #[serde(default)]
    pub read_ms: Option<Millis>,
    #[serde(default)]
    pub ended_ms: Option<Millis>,
    #[serde(default)]
    pub ended: Option<SharedString>,
    #[serde(default, deserialize_with = "each")]
    pub programs: Vec<Stopped>,
}

/// A program stopped for a measurement, and what became of it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Stopped {
    pub name: SharedString,
    pub outcome: SharedString,
}

impl Stopped {
    pub fn says(&self) -> String {
        let outcome = match self.outcome.as_ref() {
            "asking" => "still open",
            "closing" => "still closing",
            "failed" => "not ended",
            "gone" => "already gone",
            outcome => outcome,
        };
        format!("{} {outcome}", self.name)
    }
}

/// What a chat had left running that was stopped, and by which chat.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stop {
    pub by: SharedString,
    pub conversation_id: SharedString,
    #[serde(default)]
    pub background: bool,
    #[serde(default, deserialize_with = "each")]
    pub programs: Vec<Stopped>,
}

/// Processes other chats' programs started while the window was open, which waited for its end.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frozen {
    pub conversation_id: SharedString,
    pub name: SharedString,
    #[serde(default = "one")]
    pub processes: usize,
}

fn one() -> usize {
    1
}

/// The computer while the window was open: shares in percent, memory in bytes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub samples: usize,
    pub cpu_average: f64,
    pub cpu_peak: f64,
    pub holder_average: f64,
    /// The measuring chat ran in WSL, whose virtual machine counted as its own.
    #[serde(default)]
    pub inside_wsl: bool,
    pub others_average: f64,
    pub others_peak: f64,
    pub memory_total: f64,
    pub memory_used_peak: f64,
    #[serde(default, deserialize_with = "each")]
    pub programs: Vec<Program>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub name: SharedString,
    pub owner: Owner,
    pub processes: usize,
    pub cpu_average: f64,
    pub cpu_peak: f64,
    pub memory_peak: f64,
}

/// A reservation of the computer that ended.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    id: SharedString,
    pub conversation_id: SharedString,
    pub purpose: SharedString,
    pub asked_at: Millis,
    #[serde(default)]
    pub opened_at: Option<Millis>,
    pub ended_at: Millis,
    ended_by: SharedString,
    #[serde(default)]
    waited_ms: Option<Millis>,
    /// How long it measured; none where its window never opened.
    #[serde(default)]
    pub window_ms: Option<Millis>,
    /// Whether it ran beside other heavy work; unknown when its window never opened.
    #[serde(default)]
    pub contaminated: Option<bool>,
    #[serde(default, deserialize_with = "each")]
    pub ran_beside: Vec<Beside>,
    /// What kept its window closed.
    #[serde(default, deserialize_with = "each")]
    pub blockers: Vec<Timed>,
    /// Other chats' work that ran while it was open.
    #[serde(default, deserialize_with = "each")]
    pub others: Vec<Timed>,
    /// Work in progress its window opened beside, which stayed idle.
    #[serde(default, deserialize_with = "each")]
    pub idle: Vec<Timed>,
    #[serde(default, deserialize_with = "or_none")]
    pub held: HeldUp,
    #[serde(default, deserialize_with = "each")]
    pub asks: Vec<Ask>,
    #[serde(default, deserialize_with = "each")]
    pub stopped: Vec<Stop>,
    #[serde(default, deserialize_with = "each")]
    pub frozen: Vec<Frozen>,
    #[serde(default, deserialize_with = "maybe")]
    machine: Option<Machine>,
}

fn or_none<'de, D: serde::Deserializer<'de>>(from: D) -> Result<HeldUp, D::Error> {
    Ok(maybe(from)?.unwrap_or_default())
}

impl Record {
    /// Ids start again with the app, so a record is known by when it was asked for too.
    pub fn key(&self) -> SharedString {
        format!("{}:{}", self.asked_at, self.id).into()
    }

    /// How long it waited for its window: until it opened, or until it ended unopened.
    pub fn waited(&self) -> Millis {
        self.waited_ms.unwrap_or_else(|| match self.opened_at {
            None => (self.ended_at - self.asked_at).max(0),
            Some(_) => 0,
        })
    }

    /// Its wait and its measurement together.
    pub fn spent(&self) -> Millis {
        self.waited() + self.window_ms.unwrap_or(0)
    }

    pub fn ended_by(&self) -> &'static str {
        match self.ended_by.as_ref() {
            "reply" => "Its reply ended",
            _ => "Released",
        }
    }

    /// The computer while it was open, where it was read then.
    pub fn machine(&self) -> Option<&Machine> {
        self.machine.as_ref().filter(|machine| machine.samples > 0)
    }

    pub fn ran_beside_others(&self) -> bool {
        self.contaminated == Some(true)
    }
}

/// A turn at a named reservation that ended.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnRecord {
    pub id: SharedString,
    pub conversation_id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub landing: bool,
    pub purpose: SharedString,
    pub asked_at: Millis,
    pub ended_at: Millis,
    ended_by: SharedString,
    #[serde(default)]
    pub waited_ms: Millis,
    #[serde(default)]
    pub held_ms: Option<Millis>,
}

impl TurnRecord {
    /// How it ended, where not by its release.
    pub fn end(&self) -> Option<&'static str> {
        Some(match self.ended_by.as_ref() {
            "reply" => "its reply ended",
            "stalled" => "its work used no CPU",
            "closed" => "its chat was closed",
            "train" => "a merge train took it over",
            _ => return None,
        })
    }
}

/// All the history keeps, newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub records: Vec<Record>,
    pub turns: Vec<TurnRecord>,
}

/// Only which kind of record it is: a turn, a wait for a slot or a train; none for a reservation.
#[derive(Deserialize)]
struct Kind {
    #[serde(default)]
    kind: Option<SharedString>,
}

impl History {
    /// Reads the lines the app answers with, off the window's thread: there can be thousands.
    pub fn read(lines: &[Box<RawValue>]) -> Self {
        let mut history = Self::default();
        for line in lines {
            let line = line.get();
            match json::<Kind>(line).map(|line| line.kind) {
                Some(None) => history.records.extend(json::<Record>(line)),
                Some(Some(kind)) if kind == "turn" => {
                    history.turns.extend(json::<TurnRecord>(line))
                }
                _ => {}
            }
        }
        history
            .records
            .sort_by_key(|record| std::cmp::Reverse(record.ended_at));
        history
            .turns
            .sort_by_key(|turn| std::cmp::Reverse(turn.ended_at));
        history
    }
}

/// What a history's reservations took, together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub count: usize,
    pub waited: Millis,
    pub measured: Millis,
    /// How long other chats waited.
    pub held: Millis,
    pub refused: usize,
    /// How many ran beside other heavy work.
    pub contaminated: usize,
}

pub fn totals(records: &[Record]) -> Totals {
    records
        .iter()
        .fold(Totals::default(), |totals, record| Totals {
            count: totals.count + 1,
            waited: totals.waited + record.waited(),
            measured: totals.measured + record.window_ms.unwrap_or(0),
            held: totals.held + record.held.ms,
            refused: totals.refused + record.held.refused,
            contaminated: totals.contaminated + usize::from(record.ran_beside_others()),
        })
}

/// A session outside Agent Studio, by the key it is told by.
pub fn session_name(key: &str) -> &'static str {
    match key {
        "claude-app" => "Claude app",
        "claude-cli" => "Claude Code outside Agent Studio",
        "codex" => "Codex outside Agent Studio",
        _ => "Another session",
    }
}

/// Whose a program was, a chat's by its title.
pub fn owner_name(owner: &Owner, title: &dyn Fn(&str) -> SharedString) -> SharedString {
    match owner {
        Owner::App => "Agent Studio".into(),
        Owner::Chat(id) => title(id),
        Owner::Session(key) => session_name(key).into(),
        Owner::System => "System".into(),
        Owner::Wsl => "WSL".into(),
        Owner::User => "Yours".into(),
    }
}

/// How a chat asked to hand over answered.
pub fn ask_says(ask: &Ask) -> String {
    let after = took(ask.ended_ms.unwrap_or(0));
    match ask.ended.as_deref() {
        Some("handed over") => format!("Handed over after {after}"),
        Some("reply ended") => format!("Its reply ended after {after}"),
        _ => "Not handed over".into(),
    }
}

/// What was stopped of a chat's, in one line.
pub fn stop_says(stop: &Stop) -> String {
    let programs = stop.programs.iter().map(Stopped::says);
    let background = stop
        .background
        .then(|| "background work stopped".to_owned());
    let said: Vec<String> = programs.chain(background).collect();
    match said.is_empty() {
        true => "Nothing".into(),
        false => said.join(", "),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub(in crate::reservations) fn read(lines: Value) -> History {
        let lines: Vec<Box<RawValue>> = serde_json::from_value(lines).unwrap();
        History::read(&lines)
    }

    fn record(more: Value) -> Value {
        let mut record = json!({
            "id": "pc-1", "conversationId": "bench", "purpose": "Benchmark", "askedAt": 1000,
            "openedAt": 4000, "endedAt": 9000, "endedBy": "release", "waitedMs": 3000,
            "windowMs": 5000, "blockers": [], "others": [],
            "held": { "chats": 1, "ms": 2500, "refused": 2, "causes": [] },
        });
        let more = more.as_object().cloned().unwrap();
        record.as_object_mut().unwrap().extend(more);
        record
    }

    #[test]
    fn records_read_newest_first_without_what_is_none() {
        let history = read(json!([
            record(json!({})),
            "a line that is not a record",
            { "id": "pc-9" },
            // Kept before hand-overs and stops were recorded, and before held time was split.
            record(json!({ "id": "pc-2", "askedAt": 20_000, "endedAt": 30_000, "held": "broken",
                "machine": "gone" })),
            // A wait for a slot and a train are records of their own kinds.
            { "kind": "wait", "conversationId": "ui", "askedAt": 1, "endedAt": 2,
                "endedBy": "started" },
            { "kind": "train", "id": "train-3", "repository": "r", "startedAt": 1, "endedAt": 2 },
        ]));
        let ids: Vec<_> = history.records.iter().map(|r| r.id.as_ref()).collect();
        assert_eq!(ids, ["pc-2", "pc-1"]);
        let old = &history.records[0];
        assert_eq!(
            (old.asks.len(), old.stopped.len(), old.idle.len()),
            (0, 0, 0)
        );
        assert_eq!((&old.held, old.machine()), (&HeldUp::default(), None));
        assert!(history.turns.is_empty());
        assert_eq!(old.key(), "20000:pc-2");
    }

    #[test]
    fn a_window_that_never_opened_waited_to_the_end() {
        let unopened = json!({ "id": "pc-2", "openedAt": null, "waitedMs": null, "windowMs": null,
            "endedAt": 13_000 });
        let history = read(json!([record(json!({})), record(unopened)]));
        assert_eq!(history.records[0].waited(), 12_000);
        assert_eq!(
            totals(&history.records),
            Totals {
                count: 2,
                waited: 15_000,
                measured: 5000,
                held: 5000,
                refused: 4,
                contaminated: 0
            }
        );
    }

    fn title(id: &str) -> SharedString {
        match id {
            "art" => "Level art".into(),
            _ => "Another chat".into(),
        }
    }

    #[test]
    fn what_ran_beside_a_measurement_says_whose_it_was() {
        let landing = json!({
            "kind": "turn", "id": "turn-1", "conversationId": "bench", "purpose": "Push",
            "name": "the landing of github.com/simpx-tech/bluevox", "landing": true,
            "askedAt": 1, "grantedAt": 1, "endedAt": 20, "endedBy": "stalled", "waitedMs": 0,
            "heldMs": 19, "waiting": 0,
        });
        let beside = json!([
            { "conversationId": "ui", "label": "Build `cargo build`", "ms": 4000 },
            { "owner": { "session": "claude-cli" }, "name": "cl.exe", "ms": 6000,
                "cpuAverage": 40, "cpuPeak": 70 },
        ]);
        let history = read(json!([
            record(json!({ "contaminated": true, "ranBeside": beside })),
            landing,
        ]));
        let record = &history.records[0];
        let said: Vec<_> = record.ran_beside.iter().map(|b| b.says(&title)).collect();
        assert_eq!(
            said,
            [
                "Another chat · Build `cargo build`",
                "Claude Code outside Agent Studio · cl.exe"
            ]
        );
        assert_eq!(record.ran_beside[1].cpu(), Some(40.));
        assert_eq!(totals(&history.records).contaminated, 1);
        assert_eq!(history.turns[0].held_ms, Some(19));
        assert_eq!(history.turns[0].end(), Some("its work used no CPU"));
    }

    #[test]
    fn owners_and_outcomes_are_named() {
        let owners = [
            (Owner::Chat("art".into()), "Level art"),
            (Owner::App, "Agent Studio"),
            (Owner::System, "System"),
            (Owner::Wsl, "WSL"),
            (Owner::User, "Yours"),
            (Owner::Session("claude-app".into()), "Claude app"),
        ];
        for (owner, name) in owners {
            assert_eq!(owner_name(&owner, &title), name);
        }
        let stopped = |outcome: &str| {
            Stopped {
                name: "node.exe".into(),
                outcome: outcome.to_owned().into(),
            }
            .says()
        };
        assert_eq!(stopped("asking"), "node.exe still open");
        assert_eq!(stopped("something new"), "node.exe something new");
    }
}
