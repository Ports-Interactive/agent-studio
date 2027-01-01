//! The chats agents start (docs/promises/agents-and-chats.md), followed by the app of the
//! computer running their starters, which the window did before the app took it over
//! (docs/decisions/one-core.md) (`ChatCalls` in src/lib/chat-calls.ts, the tools of
//! src/lib/chat-tools.ts and the rules of src/lib/started-chats.ts): it answers the agents' calls,
//! holds each chat_wait until the chats it names have ended, keeps which chats their starters'
//! agents have yet to hear from, and wakes a starter whose own reply ended with what they brought.
//! Change both together.
//!
//! An agent may write to a chat of the user's that it did not start as well, which starts it where it
//! rests (rest.rs), and reads and lists any of them (listed.rs). An answer it needs comes back to it as
//! that of a chat it started does (follow.rs).
mod coming;
mod follow;
mod listed;
mod requests;
pub(crate) mod rest;
mod room;

#[cfg(test)]
mod any_chat_tests;
#[cfg(test)]
mod once_tests;
#[cfg(test)]
mod request_tests;

use crate::{
    cut_off,
    providers::workflow_calls::Call,
    relay_sync::json::{list, message_text, text, time},
    reservations::Answer,
    sends::{limits, places::Place},
    workflows::{
        chat,
        host::{Host, Listed},
        js,
        model::taken,
        studio::Studio,
        supervisor::{self, Workflows},
        usage,
    },
    App,
};
use coming::Coming;
pub use coming::{begins, by_itself};
pub use follow::{asked, look};
use follow::{lock, settle_waits, Heard, Look, Looked, Purpose, Unheard, Wait};
use requests::Request;
pub(crate) use requests::{through, without_words, works_for, Asker};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{atomic::AtomicU64, Arc, Mutex},
    time::Instant,
};

/// The tools an agent starts other chats with.
pub const TOOLS: [&str; 6] = [
    "chat_start",
    "chat_wait",
    "chat_read",
    "chat_stop",
    "chat_accounts",
    "chat_message",
];

/// What the app follows of the chats agents had do something, for its life.
#[derive(Default)]
pub struct StartedChats {
    /// What agents have yet to hear of what they asked of other chats, at work on that or done with it.
    unheard: Mutex<Unheard>,
    /// The runs of the replies that they heard of. Nobody tells these again, whatever their chat does after that.
    told: Mutex<HashSet<String>>,
    waits: Mutex<Vec<Wait>>,
    /// How often a reply said anew for whom it waits.
    awaits: AtomicU64,
    /// When a chat whose wake came to nothing may be woken again.
    again: Mutex<HashMap<String, Instant>>,
    /// Held to see what is to be heard and to note or take that: whoever tells a thing took it as it stood.
    one: Mutex<()>,
    /// Each chat as it was looked at last: a reply that is not among those it had then is news, wherever it stands.
    looked: Mutex<HashMap<String, Looked>>,
    /// The ids of the chats that were ever found here: one that is no more was deleted, and any other may have yet to
    /// come from another computer.
    were_here: Mutex<HashSet<String>>,
    /// The messages for which agents needed something, as looks found them in their chats: one that is there no
    /// more was taken back.
    there: Mutex<HashSet<Request>>,
    /// What replies answer whose chats have yet to get that, by their runs (coming.rs).
    coming: Mutex<HashMap<String, Coming>>,
    /// When accounts were asked last what they have left (room.rs).
    asked_for_use: room::Asked,
}

pub fn answers(tool: &str) -> bool {
    TOOLS.contains(&tool)
}

impl StartedChats {
    /// The chats their starters have yet to hear from, with the run of the reply, for the window.
    pub fn unheard(&self) -> BTreeMap<String, String> {
        let unheard = lock(&self.unheard);
        let its = unheard.iter().filter(|(_, owed)| owed.started);
        its.map(|(request, owed)| (request.chat.clone(), owed.run.clone()))
            .collect()
    }
}

// ---- The rules of whose news a started chat is ------------------------------------------------------

fn started_by(chat: &Value) -> Option<&Value> {
    chat.get("startedBy").filter(|by| by.is_object())
}
fn starter_of(chat: &Value) -> Option<&str> {
    started_by(chat).and_then(|by| text(by, "chatId"))
}
fn apart(chat: &Value) -> bool {
    started_by(chat).is_some_and(|by| by["apart"] == true)
}
/// Whether the agent of the chat `starter`, which started this one, wrote a message of it
/// (`fromStarter`). Versions 1.5.10 to 2.0.1 saved such a message with a result, as one that brings
/// what a started chat came to has. It has none: a chat never started the one that started it.
pub(crate) fn from_starter(message: &Value, starter: &str) -> bool {
    list(message, "senders")
        .iter()
        .any(|sender| text(sender, "chatId") == Some(starter))
}

/// On a message an agent of another chat wrote here while this chat was at rest, because it needs this
/// chat's answer: that chat (`answerTo` in src/lib/domain.ts). The answer goes back to it and is nobody
/// else's news.
pub const ANSWER_TO: &str = "answerTo";
/// On a message with which a chat goes on that had asked another one for something: that one's agent wrote it
/// back (`askedFor` in src/lib/domain.ts).
pub const ASKED_FOR: &str = "askedFor";
/// On a message an agent of another chat wrote: the message of its own chat that it was answering as it did
/// (`neededFor` in src/lib/domain.ts), by which stands for good for whom that agent needs this.
pub const NEEDED_FOR: &str = "neededFor";
/// On a message with which a chat goes on once what its agent had others do came back: the message of this chat
/// that it had others do that for, be it its user's or another chat's agent's (`goesOnWith` in
/// src/lib/domain.ts).
pub const GOES_ON_WITH: &str = "goesOnWith";
/// On a message that no user wrote by themselves: the chats through whose agents it came, and the workflow whose
/// step wrote it (`askedThrough` in src/lib/domain.ts, `requests::through`).
pub const ASKED_THROUGH: &str = "askedThrough";

/// Whether a message has its chat go on, or compacts it, by the app alone.
fn goes_on(message: &Value) -> bool {
    text(message, "sentBy") == Some("limit")
        || message[cut_off::MESSAGE].is_object()
        || message["idleCompact"] == true
}

/// Whether somebody asks a chat for something by this message.
pub(crate) fn asks(message: &Value) -> bool {
    text(message, "role") == Some("user") && !goes_on(message)
}

/// Whether a message is a reply of its chat's agent: a compaction that the app runs while the chat is idle answers
/// nobody.
pub(crate) fn is_reply(message: &Value) -> bool {
    chat::assistant(message) && message["idleCompact"] != true
}

/// The message a reply of a chat answers, or its next one where none is named (`askedBefore`).
fn asked_before<'a>(messages: &'a [Value], reply: Option<&str>) -> Option<&'a Value> {
    let at = match reply {
        Some(reply) => messages
            .iter()
            .rposition(|message| text(message, "id") == Some(reply))?,
        None => messages.len(),
    };
    messages[..at].iter().rev().find(|message| asks(message))
}

/// How a chat stands: at work, asking the user something, or its latest reply's end (`standing`).
fn standing(messages: &[Value]) -> &'static str {
    let running: Vec<&Value> = messages
        .iter()
        .filter(|message| chat::running(message))
        .collect();
    if !running.is_empty() {
        let asks = running.iter().any(|reply| {
            let pending = |field: &str| {
                list(reply, field)
                    .iter()
                    .any(|item| item["status"] == "pending")
            };
            pending("questions") || pending("elicitations")
        });
        return if asks { "asking" } else { "working" };
    }
    // One a stop cut off has not finished, whatever it had saved for that: it waits to go on.
    if cut_off::waits(messages) {
        return "cancelled";
    }
    let last = messages.iter().rev().find(|message| is_reply(message));
    let Some(last) = last else {
        return "idle";
    };
    let limited = messages
        .last()
        .is_some_and(|end| text(end, "id") == text(last, "id") && limits::limited(end));
    if limited {
        return "limited";
    }
    match chat::status(last) {
        "error" => "error",
        "cancelled" => "cancelled",
        _ => "complete",
    }
}

fn at_work(messages: &[Value]) -> bool {
    matches!(standing(messages), "working" | "asking")
}

/// How a chat stands, as the lists agents read say it.
pub(crate) fn stands(messages: &[Value]) -> &'static str {
    match standing(messages) {
        "working" => "working",
        "asking" => "waits for the user’s answer",
        "idle" => "not started",
        "complete" => "finished",
        "error" => "failed",
        "cancelled" if cut_off::waits(messages) => "cut off by a stop, waits to go on",
        "cancelled" => "stopped",
        _ => "stopped at a usage limit",
    }
}

/// The words of a message, as its reader sees them.
fn words(message: &Value) -> String {
    js::trim(&message_text(message)).to_owned()
}

/// What a chat is to the agent that reads of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// That agent started it.
    Started,
    /// It wrote there, and this is what came of that.
    Asked,
    /// Any other of the user's.
    Other,
}

/// What its agent reads of a request that the chat's user took back.
fn taken_back(chat: &Value) -> String {
    let title = text(chat, "title").unwrap_or_default();
    let id = text(chat, "id").unwrap_or_default();
    format!("The user took the chat \"{title}\" (id {id}) back to before your message, so nothing there answers it.")
}

/// What became of a chat, as an agent reads it (`resultText`): how it stands by these messages, all of it or
/// what it did with a request, and what it `said` there. `account` names the account a usage limit stopped it
/// on, and one that ended its reply but goes on `further` with that once others answered has not finished.
fn result_text(
    chat: &Value,
    account: Option<&str>,
    whose: Whose,
    messages: &[Value],
    said: &str,
    further: bool,
) -> String {
    let title = text(chat, "title").unwrap_or_default();
    let id = text(chat, "id").unwrap_or_default();
    let started = whose == Whose::Started;
    let of = match whose {
        Whose::Started => ", which you started,",
        Whose::Asked => ", which you wrote to,",
        Whose::Other => "",
    };
    let name = format!("The chat \"{title}\" (id {id}){of}");
    let reply = messages.iter().rev().find(|message| is_reply(message));
    let wrote = if said.is_empty() {
        " It wrote nothing before.".to_owned()
    } else {
        format!(" What it wrote before:\n\n{said}")
    };
    let so_far = if said.is_empty() {
        String::new()
    } else {
        format!(" What it wrote so far:\n\n{said}")
    };
    let cut_off = messages.last().and_then(cut_off::of);
    let saved = cut_off.is_some_and(|mark| mark["saved"] == true);
    // One it did not start goes on for its user alone, who may have an agent tell it so.
    let waits = match started {
        true => "waits to go on",
        false => "waits for the user to have it go on",
    };
    let then = |when: &str| match started {
        true => format!(" {when} it a message with chat_message to have it go on."),
        false => String::new(),
    };
    match standing(messages) {
        "working" => format!("{name} is still working.{so_far}"),
        "complete" | "error" | "limited" if further => {
            format!("{name} goes on once other chats answered what its agent asked them.{so_far}")
        }
        "asking" => {
            format!("{name} waits for the user to answer a question it asked them.{so_far}")
        }
        "idle" => format!("{name} has not replied yet."),
        "complete" if said.is_empty() => format!("{name} has finished without writing an answer."),
        "complete" => format!("{name} has finished. Its reply:\n\n{said}"),
        "cancelled" if saved => format!(
            "{name} saved where it stood for a restart of the computer, and {waits}.{}{wrote}",
            then("Once that has restarted, send")
        ),
        "cancelled" if cut_off::waits(messages) => format!(
            "{name} was cut off as the computer or Agent Studio stopped, and {waits}.{}{wrote}",
            then("Send")
        ),
        "cancelled" => format!("{name} was stopped.{wrote}"),
        "error" => {
            let error = reply
                .and_then(chat::error)
                .map(js::trim)
                .filter(|error| !error.is_empty());
            let error = error.unwrap_or("no reason was reported.");
            format!("{name} failed: {error}{wrote}")
        }
        _ => {
            let provider = text(&chat["settings"], "provider");
            let until = reply.and_then(|reply| limit_until(reply, provider));
            let plan = reply.and_then(|reply| reply.get("autoContinue"));
            let goes_on = plan.is_some_and(|plan| plan["off"] != true && plan["held"] != true);
            let mut stopped = format!("{name} stopped at a usage limit");
            if let Some(account) = account {
                stopped.push_str(&format!(" of its account {account}"));
            }
            if let Some(until) = until {
                stopped.push_str(&format!(", which resets at {}", js::iso(until)));
            }
            stopped.push('.');
            if goes_on {
                stopped.push_str(match whose {
                    Whose::Other => " It goes on by itself then.",
                    _ => " It goes on by itself then, and its reply comes back to you.",
                });
            }
            if started {
                stopped.push_str(" To go on now, send it a message with chat_message, naming another account with room.");
            }
            stopped + &wrote
        }
    }
}

/// When the limit that stopped a reply lets its chat go on (`limitWait`'s `until`).
fn limit_until(reply: &Value, provider: Option<&str>) -> Option<i64> {
    let plan = reply.get("autoContinue");
    // A plan reckons a minute past its reset.
    let planned = plan
        .and_then(|plan| text(plan, "at"))
        .and_then(js::parse_date)
        .map(|at| at - 60_000);
    let reset = planned.or_else(|| {
        let agent = text(&reply["settings"], "provider").or(provider)?;
        let line = limits::limit_line(reply)?;
        let started = text(reply, "createdAt").and_then(js::parse_date)?;
        let stopped = started + reply["durationMs"].as_i64().unwrap_or(0);
        limits::named_reset(line, agent, stopped)
    })?;
    let goes_on = plan.is_some_and(|plan| plan["off"] != true && plan["held"] != true);
    Some(if goes_on { reset + 60_000 } else { reset })
}

/// The instructions a started chat begins with (`starterInstructions`).
fn starter_instructions(title: &str, id: &str) -> String {
    format!("Another chat's agent started this chat (chat \"{title}\", id {id}) and wrote its first message. Your final answer goes back to that agent, which reads nothing else of this chat, so put the whole result in it. The user can read this chat too, and may write in it.")
}

// ---- What the app reads of chats ------------------------------------------------------------------

/// The chats an agent started, the oldest first.
fn started_by_chat(studio: &Studio, starter: &str) -> Vec<Arc<Value>> {
    let mut started: Vec<Arc<Value>> = studio
        .chats()
        .iter()
        .filter(|head| head.started_by.as_ref().and_then(|by| text(by, "chatId")) == Some(starter))
        .filter_map(|head| studio.light(&head.id))
        .collect();
    started.sort_by(|a, b| {
        let at = |chat: &Value| text(chat, "createdAt").unwrap_or_default().to_owned();
        js::compare(&at(a), &at(b))
    });
    started
}

/// The chats an agent started that a stop cut off while they worked for it, the oldest first: they go
/// on with it (sends/after_stop.rs). `since` is when its own reply began that was cut off: one that
/// another stop cut off before that, or that its user put away, waits for them alone (`waits` in
/// native/src/model/cut_off.rs, `waitsAfterStop` in src/lib/started-chats.ts).
pub(crate) fn cut_off_with(app: &App, starter: &str, since: f64) -> Vec<Arc<Value>> {
    let studio = supervisor::host(app);
    let chats = studio.chats();
    let started = chats
        .iter()
        .filter(|head| head.started_by.as_ref().and_then(|by| text(by, "chatId")) == Some(starter));
    let mut cut: Vec<Arc<Value>> = started
        .filter_map(|head| studio.light(&head.id))
        .filter(|chat| {
            let messages = list(chat, "messages");
            let cut = messages.last().and_then(cut_off::of);
            !apart(chat)
                && chat["archived"] != true
                && cut.is_some_and(|cut| time(text(cut, "at")) >= since)
                && asked_before(messages, None).and_then(|asked| works_for(chat, asked))
                    == Some(starter)
        })
        .collect();
    cut.sort_by(|a, b| {
        let at = |chat: &Value| text(chat, "createdAt").unwrap_or_default().to_owned();
        js::compare(&at(a), &at(b))
    });
    cut
}

fn same(a: &str, b: &str) -> bool {
    js::trim(a).to_lowercase() == js::trim(b).to_lowercase()
}
fn given(text: Option<&String>) -> Option<&str> {
    text.map(|text| js::trim(text))
        .filter(|text| !text.is_empty())
}

/// A title an agent names a chat by, alone or as Agent Studio names one: the chat "Title".
fn title_named(wanted: &str) -> &str {
    let title = wanted
        .strip_prefix("the chat ")
        .or_else(|| wanted.strip_prefix("The chat "))
        .unwrap_or(wanted);
    let title = title.trim_start_matches(['"', '\'', '“', '‘']);
    title.trim_end_matches(['"', '\'', '”', '’'])
}

/// The id an agent names a chat by, or the start of one, alone or as Agent Studio names a chat: the chat "Title"
/// (id 1a2b3c4d).
fn id_named(wanted: &str) -> String {
    static ID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = || regex::Regex::new(r"(?i)\(id ([0-9a-f-]+)\)").expect("the pattern is valid");
    let named = ID.get_or_init(pattern).captures(wanted);
    let id = named.map_or(wanted.to_owned(), |found| found[1].to_owned());
    js::trim(&id).to_lowercase()
}
/// Whether a chat's id is that one, or starts with as much of it as tells it from others.
fn has_id(chat: &str, id: &str) -> bool {
    chat == id || (js::length(id) >= 4 && chat.starts_with(id))
}

/// The places of the chats an agent names, among those of these ids and titles: the one with that id, or else each
/// whose id starts so or that is called so.
pub(crate) fn matching(chats: &[(String, String)], wanted: &str) -> Vec<usize> {
    let (id, title) = (id_named(wanted), title_named(wanted));
    let places = |fits: &dyn Fn(&str, &str) -> bool| -> Vec<usize> {
        let chats = chats.iter().enumerate();
        let found = chats.filter(|(_, (id, title))| fits(id, title));
        found.map(|(at, _)| at).collect()
    };
    let exact = places(&|known, _| known == id);
    if !exact.is_empty() {
        return exact;
    }
    places(&|known, called| has_id(known, &id) || same(called, title))
}

/// The chat an agent names that it is to stop: one that it started, and no other.
fn stoppable(
    app: &App,
    studio: &Studio,
    starter: &str,
    wanted: &str,
) -> Result<Arc<Listed>, String> {
    let found = listed::find(app, studio, starter, wanted, &|_| false)?;
    if found.is_started_by(starter) {
        return Ok(found);
    }
    let started = started_by_chat(studio, starter);
    let started = started.iter().map(|chat| {
        let field = |name| text(chat, name).unwrap_or_default();
        format!("\"{}\" ({})", field("title"), field("id"))
    });
    let started: Vec<String> = started.collect();
    let yours = match started.is_empty() {
        true => "This chat started no other chat.".into(),
        false => format!("You started {}.", started.join(", ")),
    };
    Err(format!(
        "You did not start \"{}\", so only the user stops it. {yours}",
        found.title
    ))
}

fn account_name(studio: &Studio, connection: Option<&str>) -> Option<String> {
    let connection = connection?;
    let accounts = studio.accounts();
    let found = accounts
        .into_iter()
        .find(|account| account.connection == connection)?;
    Some(found.name)
}

/// What became of a chat, as an agent reads it (`reportOf`), from what of it tells that (`result_text`).
fn report_of(
    studio: &Studio,
    chat: &Value,
    whose: Whose,
    messages: &[Value],
    said: &str,
    further: bool,
) -> String {
    let last = messages
        .iter()
        .rev()
        .find(|message| chat::assistant(message));
    let connection = last
        .and_then(|last| text(&last["settings"], "connectionId"))
        .or(text(&chat["settings"], "connectionId"));
    let account = account_name(studio, connection);
    result_text(chat, account.as_deref(), whose, messages, said, further)
}
/// How a chat stands, as the agent of the chat `hearer` reads it that has nothing to hear of there.
fn state_of(studio: &Studio, chat: &Value, hearer: &str, further: bool) -> String {
    let whose = match starter_of(chat) == Some(hearer) {
        true => Whose::Started,
        false => Whose::Other,
    };
    let said = requests::last_written(chat, hearer);
    report_of(studio, chat, whose, list(chat, "messages"), &said, further)
}

fn agent_name(provider: &str) -> &'static str {
    match provider {
        "codex" => "Codex",
        "gemini" => "Gemini",
        _ => "Claude",
    }
}
fn reasoning_name(level: &str) -> &str {
    match level {
        "" => "Default",
        "none" => "None",
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra high",
        "max" => "Max",
        "ultra" => "Ultra",
        other => other,
    }
}

/// A model as an agent chooses it: by its id or the name its picker shows.
struct Model {
    id: String,
    name: String,
    levels: Vec<String>,
}

/// An account's models, and whether its CLI listed them.
fn models(
    studio: &Studio,
    app: &App,
    provider: &str,
    connection: Option<&str>,
) -> (Vec<Model>, bool) {
    let listed = studio.models(app, provider, connection);
    let Some(catalog) = listed else {
        return (Vec::new(), false);
    };
    let models = catalog[provider]
        .as_array()
        .into_iter()
        .flatten()
        .map(|model| Model {
            id: text(model, "id").unwrap_or_default().into(),
            name: text(model, "name").unwrap_or_default().into(),
            levels: list(model, "reasoningLevels")
                .iter()
                .filter_map(|level| level.as_str().map(str::to_owned))
                .collect(),
        })
        .collect();
    (models, true)
}

/// What the reply that made a call runs on: its own settings, or its chat's.
fn settings_of(starter: &Value, run: &str) -> Value {
    let messages = list(starter, "messages");
    let reply = messages
        .iter()
        .rev()
        .find(|message| chat::assistant(message) && text(message, "runId") == Some(run));
    reply
        .and_then(|reply| {
            reply
                .get("settings")
                .filter(|settings| settings.is_object())
        })
        .unwrap_or(&starter["settings"])
        .clone()
}

/// The model and reasoning last chosen for a provider, or a model's reasoning last chosen.
fn remembered(studio: &Studio, provider: &str, model: Option<&str>) -> (String, String) {
    let rest = studio.rest_of();
    let preferences = rest.get("preferences").cloned().unwrap_or_default();
    let model = model.map(str::to_owned).unwrap_or_else(|| {
        text(&preferences["modelByProvider"], provider)
            .unwrap_or_default()
            .to_owned()
    });
    let reasoning = text(&preferences["reasoningByProvider"][provider], &model)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if provider == "gemini" && !model.is_empty() {
                "medium".into()
            } else {
                String::new()
            }
        });
    (model, reasoning)
}

// ---- The tools ------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct StartInput {
    title: String,
    message: String,
    provider: Option<String>,
    account: Option<String>,
    model: Option<String>,
    reasoning: Option<String>,
    computer: Option<String>,
    folder: Option<String>,
    separate: Option<bool>,
}
#[derive(Deserialize)]
struct WaitInput {
    chats: Option<Vec<String>>,
}
#[derive(Deserialize)]
struct ReadInput {
    chat: Option<String>,
    count: Option<u64>,
    list: Option<listed::List>,
    search: Option<String>,
}
#[derive(Deserialize)]
struct StopInput {
    chat: String,
}
#[derive(Deserialize)]
struct MessageInput {
    chat: String,
    message: Option<String>,
    text: Option<String>,
    account: Option<String>,
    model: Option<String>,
    reasoning: Option<String>,
    answer_goes: Option<Answer>,
    answers: Option<u64>,
}

/// What a call answered at once says, and what of ended chats it tells the agent, which nothing else tells it
/// any more (`StartedChats::takes`).
struct Answered {
    text: String,
    heard: Heard,
}
impl From<String> for Answered {
    fn from(text: String) -> Self {
        let heard = Heard::default();
        Self { text, heard }
    }
}

/// What an agent reads whose own chat gives way to a newer copy of it just now.
const UNREAD: &str = "This chat could not be read just now. Call this again.";

/// Answers a call of the agent of a chat this computer runs, on the thread the call came to.
pub fn answer(app: &App, call: Call) {
    let chats = app.state::<StartedChats>();
    let studio = supervisor::host(app);
    let answered = (|| -> Result<Option<Answered>, String> {
        let starter = studio.light(&call.conversation_id).ok_or_else(|| {
            match studio.saves(&call.conversation_id) {
                Some(true) => UNREAD,
                _ if chats.is_coming(&call.conversation_id) => {
                    "This chat has yet to come to this computer from the one it was written on. Call this again in a moment."
                }
                _ => "This chat is no longer saved here.",
            }
        })?;
        match call.tool.as_str() {
            "chat_wait" => {
                let input: WaitInput = taken("chat_wait", &call.input, &[])?;
                let named = input.chats.as_ref().is_some_and(|chats| !chats.is_empty());
                let by = chats.asker(&starter, &call.run_id);
                let _one = lock(&chats.one);
                let look = Look::followed(app, &studio, &chats);
                let waited = waited(&look, &by, input)?;
                chats.holds(app, |waits| {
                    // One a window takes up again after a reload is held already.
                    if !waits.iter().any(|wait| wait.call.id == call.id) {
                        waits.push(Wait {
                            call: call.clone(),
                            chats: waited,
                            left: Vec::new(),
                            named,
                        });
                    }
                });
                Ok(None)
            }
            "chat_start" => start(app, &studio, &call, &starter).map(Some),
            "chat_read" => read(app, &studio, &call, &starter).map(Some),
            "chat_stop" => {
                let input: StopInput = taken("chat_stop", &call.input, &[])?;
                let head = stoppable(app, &studio, &call.conversation_id, &input.chat)?;
                let found = listed::read(studio.light(&head.id), &head)?;
                let title = &head.title;
                if !at_work(list(&found, "messages")) {
                    return Ok(Some(format!("\"{title}\" is not replying now.").into()));
                }
                studio.stop_chat(&head.id)?;
                Ok(Some(Answered {
                    text: format!("Stopped \"{title}\"."),
                    heard: chats.stops(&head.id, &call.conversation_id),
                }))
            }
            "chat_accounts" => accounts(app, &studio, &call, &starter).map(Some),
            "chat_message" => message(app, &studio, &call, &starter).map(Some),
            tool => Err(format!("Unknown tool {tool}.")),
        }
    })();
    let (text, heard, error) = match answered {
        Ok(None) => return settle_waits(app),
        Ok(Some(answered)) => (answered.text, answered.heard, false),
        Err(error) => (error, Heard::default(), true),
    };
    if !tell(app, &call, text, error) {
        chats.gives_back(heard);
    }
}

/// Hands an answer to the reply that waits for it; false where that reply took none, as one that
/// ended meanwhile.
fn tell(app: &App, call: &Call, text: String, error: bool) -> bool {
    let questions = app.state::<crate::providers::questions::Questions>();
    let hub = questions.4.clone();
    let (run, connection, id) = (&call.run_id, call.connection_id.as_deref(), &call.id);
    crate::runtime::handle()
        .block_on(hub.answer(run, connection, id, text, error))
        .is_ok()
}

/// The chats a chat_wait of the agent `by` waits for, each with its title: those it names, else each that has
/// something to bring for what that agent does now (`waitedChats`).
fn waited(look: &Look, by: &Asker, input: WaitInput) -> Result<Vec<(String, String)>, String> {
    if let Some(named_chats) = input.chats.filter(|chats| !chats.is_empty()) {
        // Those it asked for something, which it need not have started.
        let asked = asked(look.app).remove(&by.chat).unwrap_or_default();
        let mut found: Vec<(String, String)> = Vec::new();
        for wanted in named_chats {
            let is_asked = |id: &str| asked.contains(id);
            let head = listed::find(look.app, look.studio, &by.chat, &wanted, &is_asked)?;
            let one = (head.id.clone(), head.title.clone());
            if !found.contains(&one) {
                found.push(one);
            }
        }
        return Ok(found);
    }
    if look.purpose(by) == Purpose::Unknown {
        return Err(UNREAD.into());
    }
    let waited = look.all_for(by);
    if !waited.is_empty() {
        return Ok(waited);
    }
    Err(if look.has_others_do_more(&by.chat) {
        "What other chats still do for you is for something else than you work on in this reply, and comes back to you as a message after it. To read how one stands, name it: chat_read, or chat_wait with chats."
    } else if started_by_chat(look.studio, &by.chat).is_empty() {
        "This chat started no other chat, and waits for no answer of one. chat_start starts one."
    } else {
        "No chat you started works now, and you have heard from each. chat_read reads one again."
    }
    .into())
}

/// The account an agent names, among those a chat at a place can use.
fn find_account(
    studio: &Studio,
    wanted: &str,
    provider: &str,
    place: &Place,
    computer: &str,
) -> Result<String, String> {
    let here = studio.connections_at(place, provider);
    let name = |id: &str| account_name(studio, Some(id)).unwrap_or_default();
    let found = here
        .iter()
        .find(|id| id.as_str() == js::trim(wanted))
        .or_else(|| here.iter().find(|id| same(&name(id), wanted)));
    if let Some(found) = found {
        return Ok(found.clone());
    }
    let agent = agent_name(provider);
    let accounts = studio.accounts();
    let elsewhere = accounts.iter().find(|account| {
        account.provider == provider
            && (account.connection == js::trim(wanted) || same(&account.name, wanted))
    });
    Err(match elsewhere {
        Some(account) => {
            let there = studio
                .computer_name(&account.environment)
                .unwrap_or_else(|| "another computer".into());
            format!("The {agent} account {} is on {there}, not on {computer}: name that computer, and a folder there.", account.name)
        }
        None => {
            let names: Vec<String> = here.iter().map(|id| name(id)).collect();
            let has = if names.is_empty() {
                String::new()
            } else {
                format!(" It has {}.", names.join(", "))
            };
            format!("No {agent} account on {computer} is called {wanted}.{has}")
        }
    })
}

/// Says why an account cannot take a reply now, if anything keeps it: what it has left is asked first (room.rs).
fn refuse(
    app: &App,
    studio: &Studio,
    settings: &Value,
    place: Option<&Place>,
    computer: &str,
) -> Result<(), String> {
    if let Some(reason) = studio.readiness(settings, place).reason() {
        return Err(format!("It cannot start on {computer} now: {reason}. chat_accounts lists the accounts that can answer."));
    }
    let provider = text(settings, "provider").unwrap_or("claude");
    let model = text(settings, "model").unwrap_or_default();
    let connection = text(settings, "connectionId").filter(|id| !id.is_empty());
    if let Some(connection) = connection {
        room::asks(app, studio, connection, provider);
    }
    if let Some(until) = full_until(studio, connection, provider, model) {
        let name = account_name(studio, connection).unwrap_or_else(|| "it would use".into());
        return Err(format!("The account {name} is at its usage limit until {}. Name another: chat_accounts lists them with their usage.", js::iso(until)));
    }
    Ok(())
}

/// Until when an account is at its limit for a model, as far as that was read.
fn full_until(
    studio: &Studio,
    connection: Option<&str>,
    provider: &str,
    model: &str,
) -> Option<i64> {
    let reading = studio.usage(connection, provider)?;
    reading.exhausted_until(provider, model, studio.now())
}

/// The account that a chat starts on for which its agent names none, as Settings has new chats choose it. What it has
/// left is asked, and where that is nothing another one is chosen, while there is any.
fn chosen_account(
    app: &App,
    studio: &Studio,
    (provider, model): (&str, &str),
    place: &Place,
    starter: Option<&str>,
) -> Option<String> {
    let mut asked = HashSet::new();
    loop {
        let chosen = studio.new_account(provider, place, model, starter)?;
        if !asked.insert(chosen.clone()) {
            return Some(chosen);
        }
        room::asks(app, studio, &chosen, provider);
        if full_until(studio, Some(&chosen), provider, model).is_none() {
            return Some(chosen);
        }
    }
}

/// The model and reasoning an agent asks for, over what the chat has or would start with.
fn choose(
    app: &App,
    studio: &Studio,
    provider: &str,
    connection: Option<&str>,
    base: (String, String),
    model: Option<&String>,
    reasoning: Option<&String>,
) -> Result<(String, String), String> {
    let (model, level) = (given(model), given(reasoning).map(str::to_lowercase));
    if model.is_none() && level.is_none() {
        return Ok(base);
    }
    let (offered, listed) = models(studio, app, provider, connection);
    let mut found = match model {
        Some(model) => offered
            .iter()
            .find(|known| !known.id.is_empty() && known.id == model)
            .or_else(|| {
                offered
                    .iter()
                    .find(|known| !known.id.is_empty() && same(&known.name, model))
            })
            .map(|known| (known.id.clone(), known.name.clone(), known.levels.clone())),
        None => offered
            .iter()
            .find(|known| known.id == base.0)
            .map(|known| (known.id.clone(), known.name.clone(), known.levels.clone())),
    };
    if let (Some(model), None) = (model, &found) {
        // A list no CLI confirmed may lack a model the account has: the CLI says so itself then.
        if listed {
            let names: Vec<String> = offered
                .iter()
                .filter(|known| !known.id.is_empty())
                .map(|known| format!("{} ({})", known.name, known.id))
                .collect();
            return Err(format!(
                "{} offers no model called {model} here. It offers {}.",
                agent_name(provider),
                names.join(", ")
            ));
        }
        found = Some((model.to_owned(), model.to_owned(), Vec::new()));
    }
    let chosen = found
        .as_ref()
        .map_or(base.0.clone(), |found| found.0.clone());
    let Some(level) = level else {
        let reasoning = if chosen == base.0 {
            base.1
        } else {
            remembered(studio, provider, Some(&chosen)).1
        };
        return Ok((chosen, reasoning));
    };
    let known = [
        "", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
    ];
    let levels = found
        .as_ref()
        .map(|found| found.2.clone())
        .unwrap_or_default();
    if !known.contains(&level.as_str()) || !levels.is_empty() && !levels.contains(&level) {
        let name = found.map_or("That model".into(), |found| found.1).clone();
        let name = if name.is_empty() {
            "That model".into()
        } else {
            name
        };
        let has = if levels.is_empty() {
            String::new()
        } else {
            format!(" It has {}.", levels.join(", "))
        };
        return Err(format!(
            "{name} has no reasoning level called {}.{has}",
            reasoning.map_or("", |level| level.as_str())
        ));
    }
    Ok((chosen, level))
}

fn model_name(models: &[Model], id: &str) -> String {
    let found = models
        .iter()
        .find(|model| model.id == id)
        .map(|model| model.name.clone());
    found
        .filter(|name| !name.is_empty())
        .or_else(|| (!id.is_empty()).then(|| id.to_owned()))
        .unwrap_or_else(|| "the CLI’s default model".into())
}

fn start(app: &App, studio: &Studio, call: &Call, starter: &Value) -> Result<Answered, String> {
    let input: StartInput = taken("chat_start", &call.input, &["title", "message"])?;
    let id = call.id.clone();
    // The call was answered to a window that went before it could say so.
    if let Some(already) = studio.light(&id) {
        let title = text(&already, "title").unwrap_or_default();
        return Ok(Answered::from(format!(
            "The chat \"{title}\" (id {id}) started."
        )));
    }
    let own = settings_of(starter, &call.run_id);
    let chats = app.state::<StartedChats>();
    if chats.plans(starter, &call.run_id) {
        return Err("This chat is in Plan mode, which changes nothing yet: start chats once its plan is approved.".into());
    }
    let here = studio.here();
    let computers = studio.computers();
    let wanted = given(input.computer.as_ref());
    let target = match wanted {
        Some(wanted) => Some(
            computers
                .iter()
                .find(|computer| computer.environment == wanted || computer.computer == wanted)
                .or_else(|| {
                    computers
                        .iter()
                        .find(|computer| same(&computer.name, wanted))
                })
                .cloned()
                .ok_or_else(|| {
                    let names: Vec<&str> = computers
                        .iter()
                        .map(|computer| computer.name.as_str())
                        .collect();
                    let verb = if computers.len() == 1 { "is" } else { "are" };
                    format!(
                        "No computer is called {wanted}. There {verb} {}.",
                        names.join(", ")
                    )
                })?,
        ),
        None => None,
    };
    let home: Place = starter
        .get("location")
        .and_then(|place| serde_json::from_value(place.clone()).ok())
        .unwrap_or_else(|| Place {
            computer_id: here.computer.clone(),
            environment_id: here.environment.clone(),
            ..Place::default()
        });
    // Where this chat runs, whose paths its agent names.
    let home_runs = home
        .execution_environment_id
        .clone()
        .unwrap_or_else(|| home.environment_id.clone());
    let at = target.clone().or_else(|| {
        computers
            .iter()
            .find(|computer| computer.environment == home_runs)
            .cloned()
    });
    let at_home = target
        .as_ref()
        .is_none_or(|target| target.environment == home_runs);
    let folder = input.folder.as_deref().map(js::trim);
    // This chat's folder, with the worktree it may be, else the one named, on the computer named.
    let shared = at_home && folder.is_none_or(|folder| folder == home.path);
    let location = if shared {
        home.clone()
    } else {
        Place {
            computer_id: at
                .as_ref()
                .map_or(home.computer_id.clone(), |at| at.computer.clone()),
            environment_id: at
                .as_ref()
                .map_or(home_runs.clone(), |at| at.environment.clone()),
            execution_environment_id: None,
            path: folder.unwrap_or_default().into(),
        }
    };
    let computer = at.as_ref().map_or(here.name.clone(), |at| at.name.clone());
    let own_provider = text(&own, "provider").unwrap_or("claude").to_owned();
    let provider = input
        .provider
        .clone()
        .unwrap_or_else(|| own_provider.clone());
    if studio.connections_at(&location, &provider).is_empty() {
        return Err(format!(
            "{computer} has no {} account. chat_accounts lists the accounts of each computer.",
            agent_name(&provider)
        ));
    }
    // This chat's own model goes with its own provider; another starts as a new chat of it would.
    let base = if provider == own_provider {
        (
            text(&own, "model").unwrap_or_default().to_owned(),
            text(&own, "reasoning").unwrap_or_default().to_owned(),
        )
    } else {
        remembered(studio, &provider, None)
    };
    let connection = match given(input.account.as_ref()) {
        Some(account) => Some(find_account(
            studio, account, &provider, &location, &computer,
        )?),
        None => {
            let model = given(input.model.as_ref()).unwrap_or(&base.0);
            let starter_account = text(&own, "connectionId").filter(|_| provider == own_provider);
            let of = (provider.as_str(), model);
            chosen_account(app, studio, of, &location, starter_account)
        }
    };
    let (model, reasoning) = choose(
        app,
        studio,
        &provider,
        connection.as_deref(),
        base,
        input.model.as_ref(),
        input.reasoning.as_ref(),
    )?;
    let separate = input.separate == Some(true);
    let starter_id = text(starter, "id").unwrap_or_default();
    let starter_title = text(starter, "title").unwrap_or_default();
    let mut settings = json!({
        "provider": provider,
        "model": model,
        "reasoning": reasoning,
        "instructions": if separate { String::new() } else { starter_instructions(starter_title, starter_id) },
    });
    if let Some(connection) = &connection {
        settings["connectionId"] = connection.as_str().into();
    }
    refuse(app, studio, &settings, Some(&location), &computer)?;
    let mut started_by = json!({"chatId": starter_id, "runId": call.run_id});
    if separate {
        started_by["apart"] = true.into();
    }
    let worktree = starter.get("worktree").filter(|_| shared).cloned();
    let one = lock(&chats.one);
    let by = chats.asker(starter, &call.run_id);
    let (message, run) = studio.start_for_agent(
        &id,
        &input.title,
        location.clone(),
        worktree,
        settings.clone(),
        &input.message,
        started_by,
        rest::marks_of(&chats, starter, &by),
    )?;
    if !separate {
        let request = Request {
            chat: id.clone(),
            message,
        };
        chats.owe(studio, request, by, true, run);
    }
    drop(one);
    let (offered, _) = models(studio, app, &provider, connection.as_deref());
    let account = account_name(studio, connection.as_deref());
    let mut said = format!(
        "Started the chat \"{}\" (id {id}) with {}, {}",
        input.title,
        agent_name(&provider),
        model_name(&offered, text(&settings, "model").unwrap_or_default())
    );
    if !reasoning.is_empty() {
        said.push_str(&format!(", {} reasoning", reasoning_name(&reasoning)));
    }
    if let Some(account) = account {
        said.push_str(&format!(", on the account {account}"));
    }
    if location.path.is_empty() {
        said.push_str(&format!(
            ", in a Standalone folder of its own on {computer}."
        ));
    } else {
        said.push_str(&format!(", in {} on {computer}.", location.path));
    }
    let after = if separate {
        "It is listed among the user’s chats. chat_wait or chat_read reads its reply."
    } else if never_woken(app, starter_id) {
        "Nothing tells you of its end once your reply has ended: call chat_wait for its reply first."
    } else {
        "It shows under this chat. Its reply comes back to you as a message once both it and your reply have ended; to go on with it in this reply, call chat_wait once nothing else is left to do."
    };
    Ok(Answered::from(format!("{said} {after}")))
}

/// A chat in one line, as the list of an agent's chats gives it.
fn line(studio: &Studio, chat: &Value) -> String {
    let messages = list(chat, "messages");
    let state = stands(messages);
    let reply = messages
        .iter()
        .rev()
        .find(|message| chat::assistant(message));
    let settings = reply
        .and_then(|reply| {
            reply
                .get("settings")
                .filter(|settings| settings.is_object())
        })
        .unwrap_or(&chat["settings"]);
    let model = reply
        .and_then(|reply| text(reply, "modelName"))
        .filter(|name| !name.is_empty())
        .or(text(settings, "model"));
    let parts: Vec<String> = [
        Some(agent_name(text(settings, "provider").unwrap_or("claude")).to_owned()),
        model.filter(|model| !model.is_empty()).map(str::to_owned),
        account_name(studio, text(settings, "connectionId")),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!(
        "- \"{}\" (id {}): {state}, {}",
        text(chat, "title").unwrap_or_default(),
        text(chat, "id").unwrap_or_default(),
        parts.join(", ")
    )
}

fn read(app: &App, studio: &Studio, call: &Call, starter: &Value) -> Result<Answered, String> {
    let input: ReadInput = taken("chat_read", &call.input, &[])?;
    let starter_id = text(starter, "id").unwrap_or_default();
    let Some(wanted) = given(input.chat.as_ref()) else {
        if input.list.is_some() || given(input.search.as_ref()).is_some() {
            return Ok(Answered::from(listed::text_of(
                app, studio, starter_id, &input,
            )));
        }
        let chats = started_by_chat(studio, starter_id);
        let text = if chats.is_empty() {
            "This chat started no other chat. chat_start starts one, and list or search finds any other of the user's.".into()
        } else {
            let lines: Vec<String> = chats.iter().map(|chat| line(studio, chat)).collect();
            format!("The chats you started:\n{}", lines.join("\n"))
        };
        return Ok(Answered::from(text));
    };
    let found = listed::find(app, studio, starter_id, wanted, &|_| false)?;
    // What it reads of what it had yet to hear needs no telling again.
    let chats = app.state::<StartedChats>();
    let by = chats.asker(starter, &call.run_id);
    let one = lock(&chats.one);
    let look = Look::followed(app, studio, &chats);
    let found = listed::read(look.light(&found.id), &found)?;
    let messages = list(&found, "messages");
    let Some(count) = input.count else {
        let (text, heard) = look.reads(&found, &by);
        return Ok(Answered { text, heard });
    };
    let shown = &messages[messages.len().saturating_sub(count as usize)..];
    let heard = look.answered_by(&found, shown, &by);
    drop(one);
    let shown: Vec<String> = shown
        .iter()
        .map(|message| {
            let said = words(message);
            let who = if chat::assistant(message) {
                "Its agent"
            } else if message.get("senders").is_some() {
                "A chat’s agent"
            } else {
                "The user"
            };
            let writing = if chat::status(message) == "running" {
                " (still writing)"
            } else {
                ""
            };
            let said = if said.is_empty() {
                "(nothing written)".into()
            } else {
                said
            };
            format!("{who}{writing}:\n{said}")
        })
        .collect();
    Ok(Answered {
        text: format!("{}\n\n{}", line(studio, &found), shown.join("\n\n---\n\n")),
        heard,
    })
}

fn accounts(app: &App, studio: &Studio, call: &Call, starter: &Value) -> Result<Answered, String> {
    let _: Value = taken("chat_accounts", &call.input, &[])?;
    let all = studio.accounts();
    let ready: Vec<String> = all
        .iter()
        .filter(|account| account.ready)
        .map(|account| account.connection.clone())
        .collect();
    studio.fresh_usage(&ready);
    let own = settings_of(starter, &call.run_id);
    let own = text(&own, "connectionId");
    let computers = studio.computers();
    let now = studio.now();
    // Each provider's models, as an account of it that can answer lists them.
    let mut offered = Vec::new();
    for provider in ["codex", "claude", "gemini"] {
        let account = all
            .iter()
            .find(|account| {
                Some(account.connection.as_str()) == own && account.provider == provider
            })
            .or_else(|| {
                all.iter()
                    .find(|account| account.provider == provider && account.ready)
            });
        let Some(account) = account else {
            continue;
        };
        let (models, _) = models(studio, app, provider, Some(&account.connection));
        let models = models
            .into_iter()
            .filter(|model| !model.id.is_empty())
            .map(|model| {
                js::Answer::fields([
                    ("id", Some(model.id.into())),
                    ("name", Some(model.name.into())),
                    (
                        "reasoning",
                        (!model.levels.is_empty()).then(|| json!(model.levels).into()),
                    ),
                ])
            });
        offered.push((provider, js::Answer::list(models)));
    }
    let listed = all.iter().map(|account| {
        let computer = computers
            .iter()
            .find(|computer| computer.environment == account.environment)
            .map(|computer| computer.name.clone());
        let reading = studio.usage(Some(&account.connection), &account.provider);
        let until = reading
            .as_ref()
            .and_then(|reading| reading.exhausted_until(&account.provider, "", now));
        // Claude's weekly limit of Fable alone too, which only a Fable chat runs into.
        let model = if account.provider == "claude" {
            "fable"
        } else {
            ""
        };
        let limits = match &reading {
            Some(reading) => usage::report(Some(reading), &account.provider, model, now),
            None => "not read yet".into(),
        };
        js::Answer::fields([
            ("name", Some(account.name.clone().into())),
            ("id", Some(account.connection.clone().into())),
            ("provider", Some(account.provider.clone().into())),
            ("computer", computer.map(js::Answer::from)),
            (
                "thisChat",
                (Some(account.connection.as_str()) == own).then(|| true.into()),
            ),
            ("ready", Some(account.ready.into())),
            (
                "atItsLimitUntil",
                until
                    .filter(|_| account.ready)
                    .map(|until| js::iso(until).into()),
            ),
            ("limits", account.ready.then_some(limits)),
            (
                "detail",
                (!account.ready).then(|| account.detail.clone().into()),
            ),
        ])
    });
    let computers = computers.iter().map(|computer| {
        let names =
            |names: &[String]| js::Answer::list(names.iter().map(|name| name.clone().into()));
        js::Answer::fields([
            ("name", Some(computer.name.clone().into())),
            ("id", Some(computer.environment.clone().into())),
            ("platform", Some(computer.platform.clone().into())),
            (
                "online",
                Some(computer.online.map_or("unknown".into(), js::Answer::from)),
            ),
            ("providers", Some(names(&computer.providers))),
            ("recentFolders", Some(names(&computer.folders))),
        ])
    });
    let answer = js::Answer::fields([
        ("accounts", Some(js::Answer::list(listed))),
        ("models", Some(js::Answer::Fields(offered))),
        ("computers", Some(js::Answer::list(computers))),
    ]);
    Ok(Answered::from(answer.pretty()))
}

fn message(app: &App, studio: &Studio, call: &Call, starter: &Value) -> Result<Answered, String> {
    let input: MessageInput = taken("chat_message", &call.input, &[])?;
    let said = given(input.message.as_ref())
        .or(given(input.text.as_ref()))
        .ok_or("Write the message.")?
        .to_owned();
    let starter_id = text(starter, "id").unwrap_or_default();
    // Whatever the chat does, its name stands for the same one. The agent of a workflow's reads what it is
    // written while it replies, and what it had asked for after that too.
    let broker = rest::broker(app);
    let reads = |id: &str| {
        broker.as_ref().is_some_and(|broker| {
            let asked = |number| broker.question(number, id, starter_id).is_some();
            broker.replies(id) || input.answers.is_some_and(asked)
        })
    };
    let head = listed::find(app, studio, starter_id, &input.chat, &reads)?;
    // Before the chat is read, which has it then where this app began it.
    let runs = broker.as_ref().and_then(|broker| broker.run_of(&head.id));
    let found = listed::read(studio.light(&head.id), &head)?;
    let title = head.title.clone();
    if runs.is_some() || input.answers.is_some() || starter_of(&found) != Some(starter_id) {
        let to = (&*found, runs);
        let sent = rest::send(app, studio, call, starter, to, &said, &input);
        return sent.map(Answered::from);
    }
    if at_work(list(&found, "messages")) {
        return Err(format!("\"{title}\" is replying on another computer, where it reads a message only once its reply has ended: wait for it with chat_wait, or stop it with chat_stop."));
    }
    // A note starts none of its own either.
    if input.answer_goes == Some(Answer::Nowhere) {
        return Err(rest::not_sent(&title, input.answer_goes));
    }
    let settings = found["settings"].clone();
    let provider = text(&settings, "provider").unwrap_or("claude").to_owned();
    let place: Option<Place> = found
        .get("location")
        .and_then(|place| serde_json::from_value(place.clone()).ok());
    let environment = place.as_ref().map(|place| {
        place
            .execution_environment_id
            .clone()
            .unwrap_or_else(|| place.environment_id.clone())
    });
    let computer = environment
        .as_deref()
        .and_then(|environment| studio.computer_name(environment))
        .unwrap_or_else(|| studio.here().name);
    let current = text(&settings, "connectionId").map(str::to_owned);
    let connection = match (given(input.account.as_ref()), &place) {
        (Some(account), Some(place)) => {
            Some(find_account(studio, account, &provider, place, &computer)?)
        }
        _ => current.clone(),
    };
    let base = (
        text(&settings, "model").unwrap_or_default().to_owned(),
        text(&settings, "reasoning").unwrap_or_default().to_owned(),
    );
    let (model, reasoning) = choose(
        app,
        studio,
        &provider,
        connection.as_deref(),
        base,
        input.model.as_ref(),
        input.reasoning.as_ref(),
    )?;
    let mut next = settings.clone();
    if let Some(connection) = &connection {
        next["connectionId"] = connection.as_str().into();
    }
    next["model"] = model.into();
    next["reasoning"] = reasoning.into();
    refuse(app, studio, &next, place.as_ref(), &computer)?;
    // One that stands apart is its user's, whose agent hears its answer only as it asks for that.
    let mine = !apart(&found) || input.answer_goes == Some(Answer::Here);
    rest::send_on(app, studio, call, (starter, &found), &said, (next, mine))?;
    let moved = (connection != current)
        .then(|| account_name(studio, connection.as_deref()))
        .flatten();
    let on = moved.map_or(String::new(), |name| format!(", on the account {name}"));
    let then = if !mine || never_woken(app, starter_id) {
        "Read its reply with chat_wait."
    } else {
        "Its reply comes back to you as its first does."
    };
    Ok(Answered::from(format!(
        "Sent: \"{title}\" works on it now{on}. {then}"
    )))
}

// ---- Following them ---------------------------------------------------------------------------------

/// Whether nothing wakes a chat's agent once its reply ended, as in the chats of a workflow's run
/// (`neverWoken`).
fn never_woken(app: &App, chat: &str) -> bool {
    let Some(flows) = app.try_state::<Workflows>() else {
        return false;
    };
    supervisor::run_chats(&flows).contains(chat) || supervisor::orchestrates(&flows, chat)
}

/// Whether `chat` is a workflow's: one a run works in, or one that such a chat's agent started, or that
/// one's, and so on.
pub fn of_a_workflow(app: &App, chat: &str) -> bool {
    let Some(flows) = app.try_state::<Workflows>() else {
        return false;
    };
    let own = supervisor::run_chats(&flows);
    let works = |chat: &str| own.contains(chat) || supervisor::orchestrates(&flows, chat);
    comes_from(chat, works, |chat| saved_starter(app, chat))
}

/// Whether `is` picks `chat`, its `starter`, or one further up.
fn comes_from(
    chat: &str,
    is: impl Fn(&str) -> bool,
    starter: impl Fn(&str) -> Option<String>,
) -> bool {
    // A file may say anything, also that two chats started each other.
    let mut seen = HashSet::new();
    let mut at = Some(chat.to_string());
    while let Some(chat) = at.filter(|chat| seen.insert(chat.clone())) {
        if is(&chat) {
            return true;
        }
        at = starter(&chat);
    }
    false
}

/// The chat whose agent started `chat`, as that was saved. It never changes, and reading a chat takes up to
/// a second: each is read once.
fn saved_starter(app: &App, chat: &str) -> Option<String> {
    static KNOWN: Mutex<BTreeMap<String, Option<String>>> = Mutex::new(BTreeMap::new());
    if let Some(known) = lock(&KNOWN).get(chat) {
        return known.clone();
    }
    let root = app.path().app_local_data_dir().ok()?;
    let starter = crate::saved::starter(&root, chat)?;
    lock(&KNOWN).insert(chat.into(), starter.clone());
    starter
}

/// A chat started for another, as a window adds one (`startForAgent`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn new_chat(
    id: &str,
    title: &str,
    place: Value,
    worktree: Option<Value>,
    settings: Value,
    started_by: Value,
    at: &str,
) -> Value {
    let mut chat = json!({
        "id": id,
        "settings": settings,
        "startedBy": started_by,
        "title": title,
        "titleStatus": "fallback",
        "createdAt": at,
        "updatedAt": at,
        "messages": [],
    });
    if !place.is_null() {
        chat["location"] = place;
    }
    if let Some(worktree) = worktree {
        chat["worktree"] = worktree;
    }
    chat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sends::{
        after_stop,
        tests::{answered, chat, cut, room, said, saved_now, Theater, ACCOUNT, CHAT, OTHER},
    };

    #[test]
    fn a_chat_is_a_workflow_s_however_many_started_one_another_below_it() {
        let above = |chat: &str| match chat {
            "0" => None,
            "a" => Some("b".into()),
            "b" => Some("a".into()),
            chat => Some((chat.parse::<u32>().unwrap() - 1).to_string()),
        };
        assert!(comes_from("40", |chat| chat == "0", above));
        assert!(!comes_from("40", |chat| chat == "41", above));
        assert!(!comes_from("a", |chat| chat == "0", above));
    }

    /// A tool call of a reply of the chat CHAT, as its CLI makes it.
    fn call(tool: &str, input: Value) -> Call {
        Call {
            id: uuid::Uuid::new_v4().to_string(),
            run_id: uuid::Uuid::new_v4().to_string(),
            conversation_id: CHAT.into(),
            connection_id: Some(ACCOUNT.into()),
            tool: tool.into(),
            input,
            mission: None,
        }
    }

    #[tokio::test]
    async fn a_starter_goes_on_with_what_the_chat_it_started_brought() {
        let mut theater = Theater::open();
        let mut starter = chat(
            CHAT,
            &[said("Have it reviewed"), answered("It is on its way.")],
        );
        let computer = theater.index()["fleet"]["computers"][0]["id"].clone();
        starter["location"] = json!({
            "computerId": computer, "environmentId": theater.computer, "path": "",
        });
        theater.save(&[starter], |_| {});
        let sends = theater.app.state::<crate::sends::Sends>();
        sends.accounts.seen(ACCOUNT, true, "ready");
        crate::workflows::window_started(&theater.app);
        crate::workflows::keep_running(&theater.app);
        let asked = json!({"title": "Review of the diff", "message": "Review it."});
        let (app, call) = (theater.app.clone(), call("chat_start", asked));
        let answered = crate::panics::spawn_blocking_tokio(move || {
            let studio = supervisor::host(&app);
            let starter = studio.light(CHAT).unwrap();
            start(&app, &studio, &call, &starter).map(|answered| answered.text)
        });
        let answered = answered.await.unwrap().unwrap();
        assert!(answered.starts_with("Started the chat \"Review of the diff\""));
        let review = theater.next().await;
        assert_eq!(review.texts().last(), Some(&"Review it."));
        let id = review.request.conversation_id.clone().unwrap();
        // Its first message is saved as the starter's own words, which bring no result.
        let senders = theater.messages(&id)[0]["senders"].clone();
        assert_eq!(senders, json!([{"chatId": CHAT, "name": "A chat"}]));
        // The app follows it for the starter, whose own reply ended.
        theater
            .until("followed", |theater| {
                let chats = theater.app.state::<StartedChats>();
                chats.unheard().contains_key(&id)
            })
            .await;
        review.says("Two bugs.");
        review.completes();
        let woken = theater.next().await;
        assert_eq!(woken.request.conversation_id.as_deref(), Some(CHAT));
        let text = woken.texts().last().unwrap().to_string();
        assert!(
            text.contains("has finished. Its reply:\n\nTwo bugs."),
            "{text}"
        );
        let brought = json!([{"chatId": id, "name": "Review of the diff", "result": "complete"}]);
        assert_eq!(theater.messages(CHAT)[2]["senders"], brought);
    }

    /// A stop cut off a starter that waits for the chat it started, or had it save where it stands: it goes
    /// on only as its user says, and hears then what the other came to. And one that saved itself has not
    /// finished.
    #[tokio::test]
    async fn a_starter_that_was_cut_off_is_not_woken_and_one_that_saved_has_not_finished() {
        let mut theater = Theater::open();
        let app = theater.app.clone();
        let place = json!({
            "computerId": theater.index()["fleet"]["computers"][0]["id"],
            "environmentId": theater.computer, "path": "",
        });
        let placed = |mut own: Value| {
            own["location"] = place.clone();
            own
        };
        let mut task = said("Review it.");
        task["senders"] = json!([{"chatId": CHAT, "name": "A chat"}]);
        let started = |mut own: Value, title: &str| {
            own["startedBy"] = json!({"chatId": CHAT});
            own["title"] = title.into();
            own
        };
        let third = "a0000000-0000-4000-8000-00000000000c";
        let ended = placed(started(
            chat(OTHER, &[task.clone(), answered("Two bugs.")]),
            "Review",
        ));
        let saved = placed(started(chat(third, &[task, saved_now()]), "Drawing"));
        let starter = placed(chat(CHAT, &[said("Have it reviewed"), saved_now()]));
        theater.save(&[starter, ended, saved], |_| {});
        let sends = app.state::<crate::sends::Sends>();
        sends.accounts.seen(ACCOUNT, true, "ready");
        let chats = app.state::<StartedChats>();
        for id in [OTHER, third] {
            let messages = theater.messages(id);
            let request = Request {
                chat: id.into(),
                message: text(&messages[0], "id").unwrap().into(),
            };
            let owed = follow::Owed {
                by: Asker::named(CHAT, ""),
                started: true,
                title: String::new(),
                run: text(&messages[1], "runId").unwrap().into(),
                here: true,
            };
            chats.note(request, owed);
        }
        crate::workflows::window_started(&app);
        let looks = || async {
            let app = app.clone();
            let looked = crate::panics::spawn_blocking_tokio(move || look(&app));
            looked.await.unwrap();
        };
        looks().await;
        assert!(theater.stage.try_recv().is_err(), "it went on by itself");
        // Its user has it go on, whose agent had been told that the computer restarts.
        let reply = theater.messages(CHAT).pop().unwrap()["id"].clone();
        let asked = json!([{"chat": CHAT, "reply": reply}]);
        let went = after_stop::go_on(&app, serde_json::from_value(asked).unwrap()).await;
        assert_eq!(went, []);
        // The one that had saved goes on with it, as part of its work.
        let mut goes = [theater.next().await, theater.next().await];
        goes.sort_by_key(|own| own.request.conversation_id.clone());
        let ids = goes
            .each_ref()
            .map(|own| own.request.conversation_id.clone().unwrap());
        assert_eq!(ids, [CHAT, third]);
        let [starter, drawing] = goes;
        starter.completes();
        theater.ends(CHAT, "complete").await;
        // What its account has left was read just now.
        let usage = app.state::<crate::usage::UsageState>();
        usage.read_as(ACCOUNT, "", room(3.0));
        looks().await;
        let woken = theater.next().await;
        assert_eq!(woken.request.conversation_id.as_deref(), Some(CHAT));
        let text = woken.texts().last().unwrap().to_string();
        assert!(
            text.contains("has finished. Its reply:\n\nTwo bugs."),
            "{text}"
        );
        assert!(!text.contains("Drawing"), "{text}");
        drawing.completes();
        woken.completes();
    }

    #[test]
    fn a_chat_a_stop_cut_off_waits_to_go_on() {
        let asked = message("user", json!({"senders": [{"chatId": "s", "name": "S"}]}));
        let told = |reply: Value| {
            let own = json!({"id": "c", "title": "Art", "startedBy": {"chatId": "s"},
                "messages": [asked, reply]});
            assert_eq!(standing(list(&own, "messages")), "cancelled");
            reads(&own, "s")
        };
        let cut = told(cut("2020-12-28T23:46:00.000Z"));
        assert!(
            cut.contains(
                "was cut off as the computer or Agent Studio stopped, and waits to go on."
            ),
            "{cut}"
        );
        let saved = told(saved_now());
        assert!(
            saved.contains(
                "saved where it stood for a restart of the computer, and waits to go on."
            ),
            "{saved}"
        );
        assert!(
            saved.ends_with("What it wrote before:\n\nTwo tests are left."),
            "{saved}"
        );
    }

    fn message(role: &str, extra: Value) -> Value {
        let mut message = json!({"id": uuid::Uuid::new_v4().to_string(), "role": role, "blocks": [{"type": "markdown", "text": "x"}]});
        if let (Some(message), Value::Object(extra)) = (message.as_object_mut(), extra) {
            message.extend(extra);
        }
        message
    }

    /// What the agent of the chat `hearer` reads of a chat where it has nothing to hear of.
    fn reads(chat: &Value, hearer: &str) -> String {
        let whose = match starter_of(chat) == Some(hearer) {
            true => Whose::Started,
            false => Whose::Other,
        };
        let said = requests::last_written(chat, hearer);
        result_text(chat, None, whose, list(chat, "messages"), &said, false)
    }
    /// What the agent that wrote this message to a chat hears of that.
    fn hears(chat: &Value, message: &str, further: bool) -> String {
        let Some(parts) = requests::exchanges(chat, message) else {
            return taken_back(chat);
        };
        let (last, said) = (parts.last().unwrap(), requests::written(&parts));
        result_text(chat, None, Whose::Asked, last, &said, further)
    }

    /// What a chat's reply at work does for an agent: the message that asked it, that agent's chat, and its run.
    fn for_whom(chat: &Value) -> Option<(String, String, &str)> {
        let (request, run) = requests::at_work(chat)?;
        assert_eq!(request.chat, "c");
        let asked = requests::message_in(chat, &request.message)?;
        let (by, _) = requests::asker_by(chat, asked)?;
        Some((request.message, by.chat, run))
    }
    /// The run of a chat's reply at work for its starter.
    fn run_for_starter(chat: &Value) -> Option<&str> {
        let (_, by, run) = for_whom(chat)?;
        assert_eq!(by, "s");
        Some(run)
    }

    #[test]
    fn a_reply_works_for_its_starter_while_it_answers_that_chat_s_agent() {
        let asked = message("user", json!({"senders": [{"chatId": "s", "name": "S"}]}));
        let reply = message("assistant", json!({"status": "running", "runId": "r"}));
        let chat = json!({"id": "c", "startedBy": {"chatId": "s"}, "messages": [asked, reply]});
        assert_eq!(run_for_starter(&chat), Some("r"));
        let user = message("user", json!({}));
        let theirs =
            json!({"id": "c", "startedBy": {"chatId": "s"}, "messages": [asked, user, reply]});
        assert_eq!(run_for_starter(&theirs), None);
        let mut apart = chat.clone();
        apart["startedBy"]["apart"] = true.into();
        assert_eq!(run_for_starter(&apart), None);
        assert_eq!(standing(list(&chat, "messages")), "working");
        // Versions 1.5.10 to 2.0.1 saved a result with the starter's own words.
        let mut saved = chat.clone();
        saved["messages"][0]["senders"][0]["result"] = "complete".into();
        assert_eq!(run_for_starter(&saved), Some("r"));
        // What a chat it started brought it is not the starter's.
        let mut brought = saved;
        brought["messages"][0]["senders"][0]["chatId"] = "other".into();
        assert_eq!(run_for_starter(&brought), None);
    }

    #[test]
    fn an_agent_names_a_chat_by_its_id_the_start_of_it_or_its_title() {
        let chats = [
            ("5eed985a-1", "Fix the login"),
            ("5eed985a-2", "Review"),
            ("8c4d2c9c-3", "review "),
            ("0a", "5eed985a-2"),
            ("0b", "8c4d"),
        ];
        let chats = chats.map(|(id, title)| (id.to_owned(), title.to_owned()));
        for (wanted, places) in [
            // An id is that of one chat, also where another is called so, and the start of one may be a title.
            ("5eed985a-2", vec![1]),
            ("the chat \"5eed985a-2\"", vec![3]),
            (" 8C4D ", vec![2, 4]),
            // Too short for the start of an id.
            ("8c4", vec![]),
            ("5eed985a", vec![0, 1]),
            ("fix the LOGIN", vec![0]),
            ("the chat \"Fix the login\"", vec![0]),
            ("The chat “Review” (id 8c4d2c9c-3)", vec![2]),
            ("Review", vec![1, 2]),
            ("Fix", vec![]),
        ] {
            assert_eq!(matching(&chats, wanted), places, "{wanted}");
        }
    }

    #[test]
    fn an_answer_an_agent_asked_for_is_that_agent_s_alone() {
        let user = message("user", json!({}));
        let asked = message(
            "user",
            json!({"senders": [{"chatId": "a", "name": "A"}], ANSWER_TO: "a"}),
        );
        let reply = message("assistant", json!({"status": "running", "runId": "r"}));
        let mut chat = json!({"id": "c", "messages": [user, asked, reply]});
        let id = asked["id"].as_str().unwrap().to_owned();
        assert_eq!(for_whom(&chat), Some((id.clone(), "a".into(), "r")));
        for other in ["x", ""] {
            assert_eq!(requests::request(&chat, other), None);
        }
        // One the user has started for another chat too.
        chat["startedBy"] = json!({"chatId": "s"});
        assert_eq!(for_whom(&chat), Some((id, "a".into(), "r")));
        // A compaction the app runs while it is idle answers nobody.
        chat["messages"][2]["idleCompact"] = true.into();
        assert_eq!(for_whom(&chat), None);
        assert_eq!(requests::request(&chat, "r"), None);
        chat["messages"][2]["idleCompact"] = false.into();
        // What the user told an agent to say is theirs.
        chat["messages"][1]
            .as_object_mut()
            .unwrap()
            .remove(ANSWER_TO);
        assert_eq!(for_whom(&chat), None);
    }

    #[test]
    fn an_agent_hears_of_a_chat_it_wrote_to_what_answered_it() {
        let said = |id: &str, words: &str| json!({"id": id, "role": "assistant", "status": "complete", "blocks": [{"type": "markdown", "text": words}]});
        let user = json!({"id": "u", "role": "user", "blocks": [{"type": "markdown", "text": "And now?"}]});
        let mut asked = message(
            "user",
            json!({"senders": [{"chatId": "a", "name": "A"}], ANSWER_TO: "a"}),
        );
        asked["id"] = "m".into();
        let limit = message("user", json!({"sentBy": "limit"}));
        let mut stopped = said("1", "Half of it.");
        stopped["status"] = "error".into();
        let running = message("assistant", json!({"status": "running", "runId": "r"}));
        let mut running = running;
        running["blocks"] = json!([]);
        let chat = json!({"id": "c", "title": "Art", "messages": [
            user, said("0", "Before."), asked, stopped, limit, said("2", "All of it."), user, running,
        ]});
        let whole = "The chat \"Art\" (id c), which you wrote to, has finished. Its reply:\n\nHalf of it.\n\nAll of it.";
        assert_eq!(hears(&chat, "m", false), whole);
        // Whoever only reads it is told how it stands now, and so is the one that has heard its answer.
        for reader in ["a", "b"] {
            assert_eq!(
                reads(&chat, reader),
                "The chat \"Art\" (id c) is still working."
            );
        }
        let mut idle = chat.clone();
        idle["messages"].as_array_mut().unwrap().truncate(2);
        assert_eq!(
            reads(&idle, "b"),
            "The chat \"Art\" (id c) has finished. Its reply:\n\nBefore."
        );
        // One that waits for others has not finished, and what it went on with for the same is part of it.
        let mut goes_on = chat.clone();
        let mut brought = message(
            "user",
            json!({"senders": [{"chatId": "d", "name": "D", "result": "complete"}], ANSWER_TO: "a", GOES_ON_WITH: "m"}),
        );
        brought["id"] = "n".into();
        let messages = goes_on["messages"].as_array_mut().unwrap();
        messages.truncate(6);
        let told = hears(&goes_on, "m", true);
        assert_eq!(told, "The chat \"Art\" (id c), which you wrote to, goes on once other chats answered what its agent asked them. What it wrote so far:\n\nHalf of it.\n\nAll of it.");
        let messages = goes_on["messages"].as_array_mut().unwrap();
        messages.extend([brought, said("3", "And the rest.")]);
        let told = hears(&goes_on, "m", false);
        assert_eq!(told, format!("{whole}\n\nAnd the rest."));
        // Its user went back to before the message.
        let told = hears(&idle, "m", false);
        assert!(told.contains("back to before your message"), "{told}");
        idle["messages"][1] = cut("2020-12-28T23:46:00.000Z");
        let told = reads(&idle, "b");
        assert!(
            told.contains("waits for the user to have it go on. It wrote nothing before."),
            "{told}"
        );
    }

    #[test]
    fn a_starter_reads_all_its_chat_wrote_for_it() {
        let asked = message("user", json!({"senders": [{"chatId": "s", "name": "S"}]}));
        let first = json!({"id": "1", "role": "assistant", "status": "complete", "blocks": [{"type": "markdown", "text": "Done."}]});
        let user = json!({"id": "2", "role": "user", "blocks": [{"type": "markdown", "text": "Also this"}]});
        let second = json!({"id": "3", "role": "assistant", "status": "complete", "blocks": [{"type": "markdown", "text": "Both done."}]});
        let mut chat = json!({"id": "c", "title": "Art", "startedBy": {"chatId": "s"}, "messages": [asked, first, user, second]});
        let whole = "The chat \"Art\" (id c), which you started, has finished. Its reply:\n\nDone.\n\nThe user then wrote there:\n\nAlso this\n\nIts reply:\n\nBoth done.";
        assert_eq!(reads(&chat, "s"), whole);
        chat["messages"][0]["senders"][0]["result"] = "complete".into();
        assert_eq!(reads(&chat, "s"), whole);
    }
}
