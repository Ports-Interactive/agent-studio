//! What the estimates and the reports keep of each reply of a chat: when it ran and worked, what it
//! cost and what its account's limits read before and after it (src/lib/limit-replies.ts). A few
//! hundred bytes a reply, whichever copy of the chat they come from: one read without its work as
//! the window opens, or one held whole.
use super::rates;
use crate::{
    format,
    model::{
        AccountUsage, ChatSettings, Message, Provider, Role, Status, TimeSpent, Usage, UsagePoint,
        cut_off::CutOff,
        read::{self, maybe},
    },
    usage::{
        claude_costs::{Costed, Ran, SYNTHETIC, own_costs},
        spend::reply_tokens,
        time::kinds::{Family, Kind},
    },
};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

/// The replies of a chat, in order.
pub type Records = Arc<Vec<Record>>;

/// One reply. Times are in seconds since 1970.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Its run, which forks and conflict copies keep, so a copied reply counts once.
    pub run: SharedString,
    pub chat: SharedString,
    pub connection: Option<SharedString>,
    /// Its account's name as the reply saved it, which tells the account once its connection is
    /// gone.
    pub label: Option<SharedString>,
    pub provider: Provider,
    /// The model that answered, in lower case.
    pub model: SharedString,
    pub start: f64,
    /// None while it runs, when it ends now.
    pub end: Option<f64>,
    /// When it was asked for and when it was over, none while it runs: the two above go by readings of its limits, which
    /// lie around that.
    pub began: f64,
    pub over: Option<f64>,
    /// The stretches in which it only waited, in order.
    pub waits: Vec<(f64, f64)>,
    /// Its time was recorded, so those are all of them.
    pub timed: bool,
    /// Where its time went, once it recorded any.
    pub times: Option<Times>,
    /// It only compacted the chat: nobody asked anything with it.
    pub compacts: bool,
    /// Something of what it used is known, which costs and limits go by: of the rest only its time is.
    pub used: bool,
    /// What it cost by itself: a Claude or Gemini reply in USD, a Codex reply in credits.
    pub weight: Option<f64>,
    pub before: Option<Reading>,
    pub after: Option<Reading>,
}

/// What the time of a reply went to, each moment of it to one thing: its report's families, with each wait apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    Model,
    /// As its computer told it: of a reply from before 2026-12-26 it is within `Work`.
    Reading,
    Work,
    User,
    Computer,
    /// What it left running, and its rests between two looks at that.
    Background,
    Rest,
    /// What nobody recorded.
    Unknown,
}

impl Cause {
    pub const ALL: [Self; 8] = [
        Self::Model,
        Self::Reading,
        Self::Work,
        Self::User,
        Self::Computer,
        Self::Background,
        Self::Rest,
        Self::Unknown,
    ];

    fn of(kind: Kind) -> Self {
        match (kind, kind.family()) {
            (Kind::User, _) => Self::User,
            (Kind::Held | Kind::Slot | Kind::Turn, _) => Self::Computer,
            (_, Family::Model) => Self::Model,
            (_, Family::Reading) => Self::Reading,
            (_, Family::Work) => Self::Work,
            (_, Family::Hold) => Self::Background,
            (_, Family::Overhead) => Self::Rest,
            (_, Family::Unknown) => Self::Unknown,
        }
    }
}

/// Where the time of a reply went, in seconds by cause, or that of several.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Times([f64; Cause::ALL.len()]);

impl Times {
    fn of(time: Option<&TimeSpent>, duration_ms: Option<f64>) -> Option<Self> {
        let mut times = Self::default();
        for (name, ms) in time.into_iter().flat_map(|time| &time.spent) {
            times.0[Cause::of(Kind::of(name)) as usize] += *ms as f64 / 1000.;
        }
        // What nothing explains, as of a reply from before its time was recorded. Beside what was, less than a second is
        // what rounding left.
        let duration = duration_ms.filter(|ms| ms.is_finite()).unwrap_or(0.) / 1000.;
        let (recorded, left) = (times.all(), duration - times.all());
        if left >= 1. || (recorded <= 0. && left > 0.) {
            times.0[Cause::Unknown as usize] += left;
        }
        (times.all() > 0.).then_some(times)
    }

    pub fn all(&self) -> f64 {
        self.0.iter().sum()
    }

    pub fn of_cause(&self, cause: Cause) -> f64 {
        self.0[cause as usize]
    }

    /// How much of it somebody recorded.
    pub fn recorded(&self) -> f64 {
        self.all() - self.of_cause(Cause::Unknown)
    }

    /// Most of it was recorded, so it tells what it went to.
    pub fn tells(&self) -> bool {
        self.recorded() > self.all() / 2.
    }

    pub fn add(&mut self, other: &Self) {
        for (own, other) in self.0.iter_mut().zip(other.0) {
            *own += other;
        }
    }
}

/// What an account's limits read at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub at: f64,
    pub shares: Vec<Share>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub limit: Arc<Limit>,
    pub used: Option<f64>,
    /// When its window resets, in milliseconds.
    pub reset: Option<f64>,
    /// When it was read, where that differs from the reading.
    pub at: Option<f64>,
}

/// A limit as readings name it, and as it shows.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Limit {
    pub id: SharedString,
    pub label: SharedString,
    /// The model it applies to alone, in lower case.
    pub model: Option<SharedString>,
}

/// How readings name limits: by id, label and model.
type Named = (SharedString, SharedString, Option<SharedString>);

/// The limits of every reading, each held once: a workspace names a few thousands of times.
static LIMITS: LazyLock<Mutex<HashMap<Named, Arc<Limit>>>> = LazyLock::new(Mutex::default);

impl Limit {
    pub fn named(
        id: &SharedString,
        label: &SharedString,
        model: Option<&SharedString>,
    ) -> Arc<Self> {
        let mut limits = LIMITS.lock().unwrap_or_else(PoisonError::into_inner);
        let name = (id.clone(), label.clone(), model.cloned());
        let limit = limits.entry(name).or_insert_with(|| {
            Arc::new(Self {
                id: id.clone(),
                label: shown_label(label),
                model: model_of(label, model),
            })
        });
        limit.clone()
    }
}

/// The model a limit applies to: its own field, or the prefix a saved reading's label carries.
fn model_of(label: &str, model: Option<&SharedString>) -> Option<SharedString> {
    let model = model
        .map(AsRef::as_ref)
        .filter(|model: &&str| !model.is_empty());
    let prefix = label.split_once(" · ").map(|(model, _)| model);
    let model = model.or(prefix.filter(|model| !model.is_empty()))?;
    Some(model.to_lowercase().into())
}

/// A saved reading names a model's limit `fable · Fable weekly`, which shows as `Fable weekly`. One
/// saved before 2026-12-06 gave a longer window in minutes: `43200-minute` is `30-day`.
fn shown_label(label: &SharedString) -> SharedString {
    let Some((model, rest)) = label.split_once(" · ") else {
        let minutes = label.strip_suffix("-minute");
        let minutes = minutes.and_then(|minutes| minutes.parse::<u64>().ok());
        return match minutes {
            Some(minutes) if minutes >= 1440 && minutes % 1440 == 0 => {
                format!("{}-day", minutes / 1440).into()
            }
            _ => label.clone(),
        };
    };
    match rest.to_lowercase().contains(&model.to_lowercase()) {
        true => rest.to_owned().into(),
        false => label.clone(),
    }
}

/// A reset as milliseconds: Codex reports seconds, Claude a date (`resetMs`).
pub fn reset_ms(value: &Value) -> Option<f64> {
    let at = match value {
        Value::Number(at) => at
            .as_f64()
            .map(|at| if at < 1e12 { at * 1000. } else { at }),
        Value::String(date) => format::parse(date).map(|at| at as f64),
        _ => None,
    };
    at.filter(|at| at.is_finite() && *at > 0.)
}

impl Reading {
    fn of(point: &UsagePoint) -> Self {
        let shares = point.windows.iter().map(|window| Share {
            limit: Limit::named(&window.id, &window.label, None),
            used: window.used_percent,
            reset: reset_ms(&window.resets_at),
            at: None,
        });
        Self {
            at: point.checked_at as f64,
            shares: shares.collect(),
        }
    }
}

/// What a reply records as waiting for someone or something else, using no model. Sub-agents it left
/// in the background use theirs while it waits for them, but few replies do.
const WAITING: [&str; 8] = [
    "user",
    "held",
    "slot",
    "turn",
    "reading",
    "commands",
    "background",
    "resting",
];
/// Waits shorter than this in all change no hour and no climb worth telling, in milliseconds.
const WAITS_FROM: u64 = 60_000;

/// The stretches of a reply that began at `start` in which it only waited (`replyWaits`). One saved
/// before its time was recorded has none.
pub fn waits(time: Option<&TimeSpent>, start: f64) -> Vec<(f64, f64)> {
    let mut waits: Vec<(f64, f64)> = Vec::new();
    let Some(time) = time else {
        return waits;
    };
    let waited: u64 = WAITING
        .iter()
        .filter_map(|kind| time.spent.get(*kind))
        .sum();
    let Some(timeline) = time.timeline.as_ref().filter(|_| waited >= WAITS_FROM) else {
        return waits;
    };
    let mut at = start;
    for stretch in timeline.runs.as_chunks::<2>().0 {
        let to = at + stretch[1] as f64 / 1000.;
        let kind = timeline.kinds.get(stretch[0] as usize);
        if kind.is_some_and(|kind| WAITING.contains(&kind.as_ref())) {
            match waits.last_mut() {
                Some(last) if last.1 == at => last.1 = to,
                _ => waits.push((at, to)),
            }
        }
        at = to;
    }
    waits
}

/// What of a chat's or a reply's settings tells whose it is and what it costs.
#[derive(Clone, Copy)]
struct Sent<'a> {
    provider: Provider,
    connection: Option<&'a SharedString>,
    model: &'a str,
    fast: bool,
}

impl<'a> From<&'a ChatSettings> for Sent<'a> {
    fn from(settings: &'a ChatSettings) -> Self {
        Self {
            provider: settings.provider,
            connection: settings.connection_id.as_ref(),
            model: &settings.model,
            fast: settings.fast(),
        }
    }
}

/// A reply, as either copy of its chat has it.
struct Reply<'a> {
    id: &'a SharedString,
    run: Option<&'a SharedString>,
    status: Status,
    created_at: &'a str,
    duration_ms: Option<f64>,
    usage: Option<&'a Usage>,
    settings: Option<Sent<'a>>,
    model_name: Option<&'a str>,
    label: Option<&'a str>,
    observed: Option<&'a AccountUsage>,
    time: Option<&'a TimeSpent>,
    compacts: bool,
    /// When a stop cut it off.
    cut: Option<&'a str>,
}

impl<'a> From<&'a Message> for Reply<'a> {
    fn from(message: &'a Message) -> Self {
        Self {
            id: &message.id,
            run: message.run_id.as_ref(),
            status: message.status,
            created_at: &message.created_at,
            duration_ms: message.duration_ms,
            usage: message.usage.as_ref(),
            settings: message.settings.as_deref().map(Sent::from),
            model_name: message.model_name.as_deref(),
            label: message.execution_label.as_deref(),
            observed: message.account_usage.as_deref(),
            time: message.time_spent.as_deref(),
            compacts: message.compact || message.idle_compact,
            cut: message.cut_off.as_ref().map(|cut| cut.at.as_ref()),
        }
    }
}

/// A saved message, of which only what a record tells is read.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    #[serde(default)]
    id: SharedString,
    #[serde(default)]
    role: Role,
    #[serde(default)]
    status: Status,
    #[serde(default)]
    created_at: SharedString,
    #[serde(default)]
    duration_ms: Option<f64>,
    #[serde(default)]
    run_id: Option<SharedString>,
    #[serde(default)]
    model_name: Option<SharedString>,
    #[serde(default)]
    execution_label: Option<SharedString>,
    #[serde(default, deserialize_with = "maybe")]
    usage: Option<Usage>,
    #[serde(default, deserialize_with = "maybe")]
    settings: Option<SavedSettings>,
    #[serde(default, deserialize_with = "maybe")]
    account_usage: Option<AccountUsage>,
    #[serde(default, deserialize_with = "maybe")]
    time_spent: Option<TimeSpent>,
    #[serde(default)]
    compact: bool,
    #[serde(default)]
    idle_compact: bool,
    #[serde(default, deserialize_with = "maybe")]
    cut_off: Option<CutOff>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedSettings {
    provider: Provider,
    #[serde(default)]
    connection_id: Option<SharedString>,
    #[serde(default)]
    model: SharedString,
    #[serde(default)]
    fast_mode: Option<bool>,
}

impl<'a> From<&'a Saved> for Reply<'a> {
    fn from(message: &'a Saved) -> Self {
        Self {
            id: &message.id,
            run: message.run_id.as_ref(),
            status: message.status,
            created_at: &message.created_at,
            duration_ms: message.duration_ms,
            usage: message.usage.as_ref(),
            settings: message.settings.as_ref().map(|settings| Sent {
                provider: settings.provider,
                connection: settings.connection_id.as_ref(),
                model: &settings.model,
                fast: settings.fast_mode == Some(true),
            }),
            model_name: message.model_name.as_deref(),
            label: message.execution_label.as_deref(),
            observed: message.account_usage.as_ref(),
            time: message.time_spent.as_ref(),
            compacts: message.compact || message.idle_compact,
            cut: message.cut_off.as_ref().map(|cut| cut.at.as_ref()),
        }
    }
}

/// What a reply cost (`replyWeight`), but for what a Claude reply's cost holds of the chat's.
fn weight(sent: Sent, usage: Option<&Usage>, previous: Option<&Usage>, model: &str) -> Option<f64> {
    let usage = usage?;
    if sent.provider == Provider::Gemini {
        // Antigravity counts input without its cached part, and output with its thinking.
        let model = usage.model.as_deref().unwrap_or(model);
        let [fresh, cached, output] = rates::gemini(Some(model))?;
        let reused = usage.cached_input.unwrap_or(0.);
        let cost = usage.input? * fresh + reused * cached + usage.output? * output;
        return Some(cost / 1e6);
    }
    if usage.scope.as_deref() != Some("reply") {
        return None;
    }
    if sent.provider == Provider::Claude {
        return usage.cost_usd;
    }
    if let Some(credits) = usage.reply_credits.filter(|credits| *credits > 0.) {
        return Some(credits);
    }
    let tokens = reply_tokens(sent.provider, Some(usage), previous);
    let (input, output) = (tokens.input?, tokens.output?);
    let [fresh, cached, answer] = rates::codex(usage.model.as_deref());
    let reused = tokens.cached_input.unwrap_or(0.).min(input);
    let credits = ((input - reused) * fresh + reused * cached + output * answer) / 1e6;
    let times = if sent.fast { rates::CODEX_FAST } else { 1. };
    Some(credits * times)
}

/// The record of a reply, or none for one that tells nothing, as an imported chat's.
fn record(
    reply: &Reply,
    chat: &SharedString,
    own: Sent,
    previous: Option<&Usage>,
) -> Option<Record> {
    let sent = reply.settings.unwrap_or(own);
    let running = reply.status == Status::Running;
    // Claude Code's own messages name no model that ran.
    let reported = reply.usage.and_then(|usage| usage.model.as_deref());
    let reported = reported.filter(|model| *model != SYNTHETIC);
    let model = reported.or(reply.model_name).unwrap_or(sent.model);
    let weight = weight(sent, reply.usage, previous, model);
    // A reply whose account could not be read still cost what it says.
    let used = reply.observed.is_some() || weight.is_some() || running;
    let times = Times::of(reply.time, reply.duration_ms);
    if !used && times.is_none() {
        return None;
    }
    let reading = |of: fn(&AccountUsage) -> &Option<UsagePoint>| {
        let point = reply.observed.and_then(|observed| of(observed).as_ref());
        point.map(Reading::of)
    };
    let before = reading(|observed| &observed.before);
    let after = reading(|observed| &observed.after);
    let created = format::parse(reply.created_at).map(|at| at as f64 / 1000.);
    let start = before.as_ref().map(|before| before.at).or(created)?;
    let ended = || {
        let took = reply.duration_ms.map_or(0., |duration| duration / 1000.);
        after.as_ref().map_or(start + took, |after| after.at)
    };
    let began = created.unwrap_or(start);
    let over = || {
        let took = times.map_or(0., |times| times.all());
        // One that was cut off tells no duration, and its last seconds are on no record. The stop is noted.
        let cut = reply.cut.filter(|_| reply.duration_ms.is_none());
        let cut = cut.and_then(format::parse).map(|at| at as f64 / 1000.);
        cut.unwrap_or(began).max(began + took)
    };
    // Saved as the account and its computer: `Work · Desktop / Windows`.
    let label = reply.label.and_then(|label| label.split(" · ").next());
    Some(Record {
        run: reply.run.unwrap_or(reply.id).clone(),
        chat: chat.clone(),
        connection: sent.connection.or(own.connection).cloned(),
        label: label
            .filter(|label| !label.is_empty())
            .map(|label| label.to_owned().into()),
        provider: sent.provider,
        model: model.to_lowercase().into(),
        start,
        end: (!running).then(ended),
        began,
        over: (!running).then(over),
        waits: waits(reply.time, start),
        timed: reply.time.is_some_and(|time| time.timeline.is_some()),
        times,
        compacts: reply.compacts,
        used,
        weight,
        before,
        after,
    })
}

/// What tells the part of a Claude reply's saved cost that is its own.
fn costed(reply: &Reply, own: Sent) -> Option<Costed> {
    let sent = reply.settings.unwrap_or(own);
    if sent.provider != Provider::Claude {
        return None;
    }
    let startup = |time: &TimeSpent| time.spent.get("startup").copied().unwrap_or(0) as f64;
    let ran = Ran {
        model_name: reply.model_name,
        fast: sent.fast,
        start: format::parse(reply.created_at).map_or(0., |at| at as f64),
        duration_ms: reply.duration_ms,
        startup: reply.time.map(startup),
    };
    Costed::of(reply.usage, ran)
}

/// The records of a chat's replies, in order.
fn records<'a>(
    chat: &SharedString,
    own: Sent,
    replies: impl Iterator<Item = Reply<'a>>,
) -> Records {
    let mut found: Vec<(Option<Record>, Option<Costed>)> = Vec::new();
    // The usage of the latest reply that reported tokens, which a Codex reply's own count from.
    let mut previous: Option<&Usage> = None;
    for reply in replies {
        let read = record(&reply, chat, own, previous);
        found.push((read, costed(&reply, own)));
        if let Some(usage) = reply.usage.filter(|usage| usage.input.is_some()) {
            previous = Some(usage);
        }
    }
    // Claude replies count what each cost by itself, which the whole chat tells.
    let costs: Vec<Costed> = found.iter().filter_map(|(_, costed)| *costed).collect();
    let mut own = own_costs(&costs).into_iter();
    let records = found.into_iter().filter_map(|(record, costed)| {
        let cost = costed.and_then(|_| own.next()).flatten();
        let mut record = record?;
        if costed.is_some() {
            record.weight = cost;
        }
        Some(record)
    });
    Arc::new(records.collect())
}

/// What tells whether the records of a chat held whole are still what `of_chat` made of them:
/// everything a reply tells of its usage counts up as it tells more.
pub fn mark(settings: &ChatSettings, messages: &[Message]) -> u64 {
    let mut mark = DefaultHasher::new();
    (settings.provider, &settings.connection_id, &settings.model).hash(&mut mark);
    for reply in messages.iter().filter(|message| message.is_reply()) {
        let usage = reply.usage.as_ref();
        let observed = reply.account_usage.as_ref();
        let time = reply.time_spent.as_ref();
        (
            &reply.id,
            reply.is_running(),
            reply.duration_ms.map(f64::to_bits),
        )
            .hash(&mut mark);
        usage.map(|usage| usage.revision).hash(&mut mark);
        observed.map(|observed| observed.revision).hash(&mut mark);
        time.map(|time| time.revision).hash(&mut mark);
        reply.model_name.hash(&mut mark);
        reply.cut_off.as_ref().map(|cut| &cut.at).hash(&mut mark);
    }
    mark.finish()
}

/// The records of a chat held whole, whose id and settings are given.
pub fn of_chat(chat: &SharedString, settings: &ChatSettings, messages: &[Message]) -> Records {
    let replies = messages.iter().filter(|message| message.is_reply());
    records(chat, settings.into(), replies.map(Reply::from))
}

/// The records of a chat as it was saved, each message its text.
pub fn of_saved(
    chat: &SharedString,
    settings: &ChatSettings,
    messages: &[Box<RawValue>],
) -> Records {
    let saved: Vec<Saved> = messages
        .iter()
        .filter_map(|message| read::json(message.get()))
        .filter(|message: &Saved| message.role == Role::Assistant)
        .collect();
    records(chat, settings.into(), saved.iter().map(Reply::from))
}
