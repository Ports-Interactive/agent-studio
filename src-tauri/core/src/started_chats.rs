//! The chats agents start (docs/promises/agents-and-chats.md), followed by the app of the
//! computer running their starters, which the window did before the app took it over
//! (docs/decisions/one-core.md) (`ChatCalls` in src/lib/chat-calls.ts, the tools of
//! src/lib/chat-tools.ts and the rules of src/lib/started-chats.ts): it answers the agents' calls,
//! holds each chat_wait until the chats it names have ended, keeps which chats their starters'
//! agents have yet to hear from, and wakes a starter whose own reply ended with what they brought.
//! Change both together.
use crate::{
    cut_off,
    providers::workflow_calls::Call,
    relay_sync::json::{list, message_text, text, time},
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
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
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
/// How long a starter whose wake came to nothing waits before it is woken again.
const WAKE_AGAIN: Duration = Duration::from_secs(5);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A chat_wait call, held until the chats it waits for have ended.
struct Wait {
    call: Call,
    chats: Vec<String>,
}

/// What the app follows of the chats agents started, for its life.
#[derive(Default)]
pub struct StartedChats {
    /// The chats a starter has yet to hear from, at work or ended, with the run of the reply.
    unheard: Mutex<HashMap<String, String>>,
    waits: Mutex<Vec<Wait>>,
    /// When a starter whose wake came to nothing may be woken again.
    again: Mutex<HashMap<String, Instant>>,
}

pub fn answers(tool: &str) -> bool {
    TOOLS.contains(&tool)
}

impl StartedChats {
    /// The chats their starters have yet to hear from, with the run of the reply, for the window.
    pub fn unheard(&self) -> std::collections::BTreeMap<String, String> {
        lock(&self.unheard)
            .iter()
            .map(|(chat, run)| (chat.clone(), run.clone()))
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

/// Whether a reply of a started chat works for the chat that started it: it answers a message that
/// chat's agent wrote, going on after a usage limit or a stop included (`worksForStarter`).
fn works_for_starter(messages: &[Value], starter: &str, reply: Option<&str>) -> bool {
    let at = match reply {
        Some(reply) => messages
            .iter()
            .rposition(|message| text(message, "id") == Some(reply)),
        None => Some(messages.len()),
    };
    let Some(at) = at else {
        return false;
    };
    for message in messages[..at].iter().rev() {
        if text(message, "role") != Some("user")
            || text(message, "sentBy") == Some("limit")
            || message[cut_off::MESSAGE].is_object()
            || message["idleCompact"] == true
        {
            continue;
        }
        return from_starter(message, starter);
    }
    false
}

/// The run of a started chat's reply at work for its starter, if one is (`runForStarter`).
fn run_for_starter(chat: &Value) -> Option<String> {
    let starter = starter_of(chat).filter(|_| !apart(chat))?;
    let messages = list(chat, "messages");
    let reply = messages
        .iter()
        .rev()
        .find(|message| chat::running(message))?;
    let run = text(reply, "runId").filter(|run| !run.is_empty())?;
    works_for_starter(messages, starter, text(reply, "id")).then(|| run.to_owned())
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
    let last = messages
        .iter()
        .rev()
        .find(|message| chat::assistant(message) && message["idleCompact"] != true);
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

/// The words of a message, as its reader sees them.
fn words(message: &Value) -> String {
    js::trim(&message_text(message)).to_owned()
}

/// All a started chat wrote since its starter's agent last wrote to it (`written`).
fn written(chat: &Value) -> String {
    let messages = list(chat, "messages");
    let starter = starter_of(chat);
    let asked = messages.iter().rposition(|message| {
        text(message, "role") == Some("user")
            && starter.is_some_and(|starter| from_starter(message, starter))
    });
    let last = messages
        .iter()
        .rposition(|message| chat::assistant(message) && message["idleCompact"] != true);
    let from = match (asked, last) {
        (Some(asked), _) => asked + 1,
        (None, Some(last)) => last,
        (None, None) => messages.len(),
    };
    let mut parts = Vec::new();
    let mut theirs = String::new();
    for message in &messages[from.min(messages.len())..] {
        let said = words(message);
        if text(message, "role") == Some("user") {
            let user = message.get("sentBy").is_none()
                && message.get(cut_off::MESSAGE).is_none()
                && message.get("senders").is_none()
                && message.get("fromChat").is_none()
                && message.get("fromWork").is_none();
            theirs = if user { said } else { String::new() };
        } else if chat::assistant(message) && message["compact"] != true && !said.is_empty() {
            if theirs.is_empty() {
                parts.push(said);
            } else {
                parts.push(format!("The user then wrote there:\n\n{theirs}"));
                parts.push(format!("Its reply:\n\n{said}"));
            }
            theirs.clear();
        }
    }
    parts.join("\n\n")
}

/// What became of a started chat, as the agent that started it reads it (`resultText`). `account`
/// names the account a usage limit stopped it on.
fn result_text(chat: &Value, account: Option<&str>) -> String {
    let name = format!(
        "The chat \"{}\" (id {}), which you started,",
        text(chat, "title").unwrap_or_default(),
        text(chat, "id").unwrap_or_default()
    );
    let messages = list(chat, "messages");
    let reply = messages
        .iter()
        .rev()
        .find(|message| chat::assistant(message) && message["idleCompact"] != true);
    let said = written(chat);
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
    match standing(messages) {
        "working" => format!("{name} is still working.{so_far}"),
        "asking" => {
            format!("{name} waits for the user to answer a question it asked them.{so_far}")
        }
        "idle" => format!("{name} has not replied yet."),
        "complete" if said.is_empty() => format!("{name} has finished without writing an answer."),
        "complete" => format!("{name} has finished. Its reply:\n\n{said}"),
        "cancelled" if saved => format!(
            "{name} saved where it stood for a restart of the computer, and waits to go on. Once that has restarted, send it a message with chat_message to have it go on.{wrote}"
        ),
        "cancelled" if cut_off::waits(messages) => format!(
            "{name} was cut off as the computer or Agent Studio stopped, and waits to go on. Send it a message with chat_message to have it go on.{wrote}"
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
            let mut said = format!("{name} stopped at a usage limit");
            if let Some(account) = account {
                said.push_str(&format!(" of its account {account}"));
            }
            if let Some(until) = until {
                said.push_str(&format!(", which resets at {}", js::iso(until)));
            }
            said.push('.');
            if goes_on {
                said.push_str(" It goes on by itself then, and its reply comes back to you.");
            }
            said.push_str(" To go on now, send it a message with chat_message, naming another account with room.");
            said + &wrote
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

/// Who a message that wakes a starter is from: the chats that ended, and how each did
/// (`endedSenders`).
fn ended_senders(chats: &[Arc<Value>]) -> Value {
    chats
        .iter()
        .map(|chat| {
            let result = match standing(list(chat, "messages")) {
                kind @ ("error" | "limited" | "cancelled") => kind,
                _ => "complete",
            };
            json!({"chatId": chat["id"], "name": chat["title"], "result": result})
        })
        .collect()
}

// ---- What the app reads of chats ------------------------------------------------------------------

/// The chats an agent started, the oldest first, each read whole.
fn started_by_chat(studio: &Studio, starter: &str) -> Vec<Arc<Value>> {
    let mut started: Vec<Arc<Value>> = studio
        .chats()
        .iter()
        .filter(|head| head.started_by.as_ref().and_then(|by| text(by, "chatId")) == Some(starter))
        .filter_map(|head| studio.whole(&head.id))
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
                && works_for_starter(messages, starter, None)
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

/// The places of the chats an agent names, among those of these ids and titles: by its id, the start
/// of it, or its title.
pub(crate) fn matching(chats: &[(String, String)], wanted: &str) -> Vec<usize> {
    static ID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    // As Agent Studio names chats: the chat "Title" (id 1a2b3c4d).
    let id = ID
        .get_or_init(|| {
            regex::Regex::new(r"(?i)\(id ([0-9a-f-]+)\)").expect("the pattern is valid")
        })
        .captures(wanted)
        .map_or(wanted.to_owned(), |found| found[1].to_owned());
    let id = js::trim(&id).to_lowercase();
    let title = title_named(wanted);
    let places = |fits: &dyn Fn(&str, &str) -> bool| -> Vec<usize> {
        let chats = chats.iter().enumerate();
        let found = chats.filter(|(_, (id, title))| fits(id, title));
        found.map(|(at, _)| at).collect()
    };
    let by = [
        places(&|known, _| known == id),
        places(&|known, _| js::length(&id) >= 4 && known.starts_with(&id)),
        places(&|_, known| same(known, title)),
    ];
    let found = by.into_iter().find(|found| !found.is_empty());
    found.unwrap_or_default()
}

/// The chat an agent names among those it started.
fn named(studio: &Studio, starter: &str, wanted: &str) -> Result<Arc<Value>, String> {
    let chats = started_by_chat(studio, starter);
    let ids: Vec<(String, String)> = chats
        .iter()
        .map(|chat| {
            let field = |name| text(chat, name).unwrap_or_default().to_owned();
            (field("id"), field("title"))
        })
        .collect();
    match matching(&ids, wanted).as_slice() {
        [one] => Ok(chats[*one].clone()),
        [] if chats.is_empty() => {
            Err("This chat started no other chat. chat_start starts one.".into())
        }
        [] => {
            let listed: Vec<String> = ids
                .iter()
                .map(|(id, title)| format!("\"{title}\" ({id})"))
                .collect();
            Err(format!(
                "No chat you started is called \"{wanted}\". You started {}.",
                listed.join(", ")
            ))
        }
        several => {
            let several: Vec<&str> = several.iter().map(|at| ids[*at].0.as_str()).collect();
            Err(format!(
                "Several chats you started are called \"{}\": {}. Name one by its id.",
                title_named(wanted),
                several.join(", ")
            ))
        }
    }
}

fn account_name(studio: &Studio, connection: Option<&str>) -> Option<String> {
    let connection = connection?;
    let accounts = studio.accounts();
    let found = accounts
        .into_iter()
        .find(|account| account.connection == connection)?;
    Some(found.name)
}

/// What became of a started chat, as its starter's agent reads it (`reportOf`).
fn report_of(studio: &Studio, chat: &Value) -> String {
    let messages = list(chat, "messages");
    let last = messages
        .iter()
        .rev()
        .find(|message| chat::assistant(message));
    let connection = last
        .and_then(|last| text(&last["settings"], "connectionId"))
        .or(text(&chat["settings"], "connectionId"));
    result_text(chat, account_name(studio, connection).as_deref())
}
fn reports_of(studio: &Studio, chats: &[Arc<Value>]) -> String {
    let reports: Vec<String> = chats.iter().map(|chat| report_of(studio, chat)).collect();
    reports.join("\n\n---\n\n")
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
}

/// What a call answered at once says, and the ended chats it told the agent about.
struct Answered {
    text: String,
    heard: Vec<String>,
}

/// Answers a call of the agent of a chat this computer runs, on the thread the call came to.
pub fn answer(app: &App, call: Call) {
    let chats = app.state::<StartedChats>();
    let before = lock(&chats.unheard).clone();
    let studio = supervisor::host(app);
    let answered = (|| -> Result<Option<Answered>, String> {
        let starter = studio
            .whole(&call.conversation_id)
            .ok_or("This chat is no longer saved here.")?;
        match call.tool.as_str() {
            "chat_wait" => {
                let input: WaitInput = taken("chat_wait", &call.input, &[])?;
                let waited = waited(&studio, &chats, &starter, input)?;
                let mut waits = lock(&chats.waits);
                if !waits.iter().any(|wait| wait.call.id == call.id) {
                    waits.push(Wait {
                        call: call.clone(),
                        chats: waited,
                    });
                }
                Ok(None)
            }
            "chat_start" => start(app, &studio, &call, &starter).map(Some),
            "chat_read" => read(&studio, &call, &starter).map(Some),
            "chat_stop" => {
                let input: StopInput = taken("chat_stop", &call.input, &[])?;
                let found = named(
                    &studio,
                    text(&starter, "id").unwrap_or_default(),
                    &input.chat,
                )?;
                let title = text(&found, "title").unwrap_or_default().to_owned();
                if !at_work(list(&found, "messages")) {
                    return Ok(Some(Answered {
                        text: format!("\"{title}\" is not replying now."),
                        heard: Vec::new(),
                    }));
                }
                studio.stop_chat(text(&found, "id").unwrap_or_default())?;
                Ok(Some(Answered {
                    text: format!("Stopped \"{title}\"."),
                    heard: vec![text(&found, "id").unwrap_or_default().into()],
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
        Err(error) => (error, Vec::new(), true),
    };
    if tell(app, &call, text, error) {
        hear(&chats, &heard, &before);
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

/// The agent that started these chats has heard what their replies brought, but for those that
/// began after what it was told, when `before` held which it had yet to hear.
fn hear(chats: &StartedChats, heard: &[String], before: &HashMap<String, String>) {
    let mut unheard = lock(&chats.unheard);
    for id in heard {
        if unheard
            .get(id)
            .is_some_and(|run| before.get(id) == Some(run))
        {
            unheard.remove(id);
        }
    }
}

/// The chats a chat_wait waits for: those it names, else every one still at work and every one
/// whose reply the agent has not heard (`waitedChats`).
fn waited(
    studio: &Studio,
    chats: &StartedChats,
    starter: &Value,
    input: WaitInput,
) -> Result<Vec<String>, String> {
    let starter_id = text(starter, "id").unwrap_or_default();
    if let Some(named_chats) = input.chats.filter(|chats| !chats.is_empty()) {
        let mut ids = Vec::new();
        for wanted in named_chats {
            let found = named(studio, starter_id, &wanted)?;
            let id = text(&found, "id").unwrap_or_default().to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        return Ok(ids);
    }
    let started = started_by_chat(studio, starter_id);
    let unheard = lock(&chats.unheard);
    let waited: Vec<String> = started
        .iter()
        .filter(|chat| {
            let id = text(chat, "id").unwrap_or_default();
            at_work(list(chat, "messages")) || unheard.contains_key(id)
        })
        .map(|chat| text(chat, "id").unwrap_or_default().to_owned())
        .collect();
    if waited.is_empty() {
        return Err(if started.is_empty() {
            "This chat started no other chat. chat_start starts one.".into()
        } else {
            "No chat you started works now, and you have heard from each. chat_read reads one again."
                .into()
        });
    }
    Ok(waited)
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

/// Says why an account cannot take a reply now, if anything keeps it.
fn refuse(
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
    let reading = studio.usage(connection, provider);
    let until = reading.and_then(|reading| reading.exhausted_until(provider, model, studio.now()));
    if let Some(until) = until {
        let name = account_name(studio, connection).unwrap_or_else(|| "it would use".into());
        return Err(format!("The account {name} is at its usage limit until {}. Name another: chat_accounts lists them with their usage.", js::iso(until)));
    }
    Ok(())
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
    if let Some(already) = studio.whole(&id) {
        let title = text(&already, "title").unwrap_or_default();
        return Ok(Answered {
            text: format!("The chat \"{title}\" (id {id}) started."),
            heard: Vec::new(),
        });
    }
    let own = settings_of(starter, &call.run_id);
    if own["planMode"] == true {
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
            let model = given(input.model.as_ref()).map_or(base.0.clone(), str::to_owned);
            let starter_account = text(&own, "connectionId").filter(|_| provider == own_provider);
            studio.new_account(&provider, &location, &model, starter_account)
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
    refuse(studio, &settings, Some(&location), &computer)?;
    let mut started_by = json!({"chatId": starter_id, "runId": call.run_id});
    if separate {
        started_by["apart"] = true.into();
    }
    let worktree = starter.get("worktree").filter(|_| shared).cloned();
    studio.start_for_agent(
        &id,
        &input.title,
        location.clone(),
        worktree,
        settings.clone(),
        &input.message,
        started_by,
        (starter_id, starter_title),
    )?;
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
    Ok(Answered {
        text: format!("{said} {after}"),
        heard: Vec::new(),
    })
}

/// A chat in one line, as the list of an agent's chats gives it.
fn line(studio: &Studio, chat: &Value) -> String {
    let messages = list(chat, "messages");
    let state = match standing(messages) {
        "working" => "working",
        "asking" => "waits for the user’s answer",
        "idle" => "not started",
        "complete" => "finished",
        "error" => "failed",
        "cancelled" => "stopped",
        _ => "stopped at a usage limit",
    };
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

fn read(studio: &Studio, call: &Call, starter: &Value) -> Result<Answered, String> {
    let input: ReadInput = taken("chat_read", &call.input, &[])?;
    let starter_id = text(starter, "id").unwrap_or_default();
    let Some(wanted) = given(input.chat.as_ref()) else {
        let chats = started_by_chat(studio, starter_id);
        let text = if chats.is_empty() {
            "This chat started no other chat. chat_start starts one.".into()
        } else {
            let lines: Vec<String> = chats.iter().map(|chat| line(studio, chat)).collect();
            format!("The chats you started:\n{}", lines.join("\n"))
        };
        return Ok(Answered {
            text,
            heard: Vec::new(),
        });
    };
    let found = named(studio, starter_id, wanted)?;
    let messages = list(&found, "messages");
    // What it read of one that ended needs no telling again.
    let heard = if at_work(messages) {
        Vec::new()
    } else {
        vec![text(&found, "id").unwrap_or_default().to_owned()]
    };
    let Some(count) = input.count else {
        return Ok(Answered {
            text: report_of(studio, &found),
            heard,
        });
    };
    let shown = &messages[messages.len().saturating_sub(count as usize)..];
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
    Ok(Answered {
        text: answer.pretty(),
        heard: Vec::new(),
    })
}

fn message(app: &App, studio: &Studio, call: &Call, starter: &Value) -> Result<Answered, String> {
    let input: MessageInput = taken("chat_message", &call.input, &[])?;
    let said = given(input.message.as_ref())
        .or(given(input.text.as_ref()))
        .ok_or("Write the message.")?
        .to_owned();
    let starter_id = text(starter, "id").unwrap_or_default();
    if started_by_chat(studio, starter_id).is_empty() {
        return Err(format!("The chat \"{}\" is not replying now, so it cannot read messages. Only a chat you started with chat_start takes one while idle.", input.chat));
    }
    let found = named(studio, starter_id, &input.chat)?;
    let title = text(&found, "title").unwrap_or_default().to_owned();
    if at_work(list(&found, "messages")) {
        return Err(format!("\"{title}\" is replying on another computer, where it reads a message only once its reply has ended: wait for it with chat_wait, or stop it with chat_stop."));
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
    refuse(studio, &next, place.as_ref(), &computer)?;
    let id = text(&found, "id").unwrap_or_default().to_owned();
    let sender =
        json!([{"chatId": starter_id, "name": text(starter, "title").unwrap_or_default()}]);
    studio.send_as(&id, &said, sender, Some(next))?;
    let moved = (connection != current)
        .then(|| account_name(studio, connection.as_deref()))
        .flatten();
    let on = moved.map_or(String::new(), |name| format!(", on the account {name}"));
    let then = if apart(&found) || never_woken(app, starter_id) {
        "Read its reply with chat_wait."
    } else {
        "Its reply comes back to you as its first does."
    };
    Ok(Answered {
        text: format!("Sent: \"{title}\" works on it now{on}. {then}"),
        heard: Vec::new(),
    })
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

/// The started chats that work for their starters, which no Chat trigger takes for the user's: those
/// whose latest message is their starter's, at work or ended, as the window's `startedChats` tells
/// them (`worksForStarter`). A chat that ended its work for a workflow's agent would otherwise start
/// that workflow again with its end, run after run.
pub fn at_work_for_starters(app: &App) -> HashSet<String> {
    let studio = supervisor::host(app);
    studio
        .chats()
        .iter()
        .filter(|head| head.started_by.is_some())
        .filter(|head| {
            studio.light(&head.id).is_some_and(|chat| {
                starter_of(&chat)
                    .filter(|_| !apart(&chat))
                    .is_some_and(|starter| {
                        works_for_starter(list(&chat, "messages"), starter, None)
                    })
            })
        })
        .map(|head| head.id.clone())
        .collect()
}

/// Whether an idle starter is told of a chat by itself: one at work for it, or one that ended unheard
/// (`reports`). Nobody is woken over a chat the user stopped.
fn reports(chats: &StartedChats, chat: &Value) -> bool {
    let messages = list(chat, "messages");
    let now = standing(messages);
    if now == "working" || now == "asking" {
        let starter = starter_of(chat).unwrap_or_default();
        return works_for_starter(messages, starter, None);
    }
    let id = text(chat, "id").unwrap_or_default();
    lock(&chats.unheard).contains_key(id) && matches!(now, "complete" | "error" | "limited")
}

/// One look at the chats agents started: what each starter has yet to hear, the waits that may be
/// answered, and the starters to wake. Answers the chats that have not finished though their own
/// reply ended, which the heartbeat names.
pub fn look(app: &App) {
    let Some(chats) = app.try_state::<StartedChats>() else {
        return;
    };
    let studio = supervisor::host(app);
    let here = studio.here().environment;
    let heads = studio.chats();
    let started: Vec<Arc<Value>> = heads
        .iter()
        .filter(|head| head.started_by.is_some())
        .filter_map(|head| studio.light(&head.id))
        .collect();
    let by_id: HashMap<&str, &Arc<Listed>> =
        heads.iter().map(|head| (head.id.as_str(), head)).collect();
    // A chat deleted since is heard of no more.
    if let Some(saved) = studio.saved_ids() {
        lock(&chats.unheard).retain(|id, _| saved.contains(id));
    }
    // The replies at work for chats this computer runs, whichever computer runs the replies.
    for chat in &started {
        let Some(starter) = starter_of(chat).and_then(|id| by_id.get(id)) else {
            continue;
        };
        if studio.chat_host(starter).as_deref() != Some(&here) {
            continue;
        }
        if let Some(run) = run_for_starter(chat) {
            let id = text(chat, "id").unwrap_or_default().to_owned();
            lock(&chats.unheard).insert(id, run);
        }
    }
    settle_waits(app);
    let mut awaiting = std::collections::BTreeSet::new();
    let mut ended: BTreeMap<String, Vec<Arc<Value>>> = BTreeMap::new();
    for chat in &started {
        let Some(starter) = starter_of(chat).filter(|_| !apart(chat)) else {
            continue;
        };
        if !reports(&chats, chat) {
            continue;
        }
        let Some(head) = by_id.get(starter) else {
            continue;
        };
        if !may_wake(app, &studio, head) {
            continue;
        }
        awaiting.insert(starter.to_owned());
        let id = text(chat, "id").unwrap_or_default();
        if at_work(list(chat, "messages")) || !lock(&chats.unheard).contains_key(id) {
            continue;
        }
        // Its starter reads all it did, as it stands now.
        let whole = studio.whole(id);
        if let Some(whole) = whole.filter(|chat| !at_work(list(chat, "messages"))) {
            ended.entry(starter.to_owned()).or_default().push(whole);
        }
    }
    crate::devices::awaiting(app, awaiting.into_iter().collect());
    for (starter, chats_ended) in ended {
        wake(&chats, &studio, &starter, &chats_ended);
    }
}

/// Whether a chat whose reply ended goes on by itself once a chat its agent started has ended
/// (`mayWake`): one this computer runs, in use, whose last reply completed and whose account can
/// answer now. A chat of a workflow's run is the workflow's to send on, and one the user stopped,
/// put away or rewound waits for them.
fn may_wake(app: &App, studio: &Studio, head: &Listed) -> bool {
    if head.archived || head.status != "complete" || never_woken(app, &head.id) {
        return false;
    }
    if studio.chat_host(head).as_deref() != Some(&studio.here().environment) {
        return false;
    }
    let Some(chat) = studio.light(&head.id) else {
        return false;
    };
    // One a stop cut off waits for its user, who has it go on with what it had saved.
    if chat.get("rewind").is_some_and(|rewind| !rewind.is_null())
        || cut_off::waits(list(&chat, "messages"))
    {
        return false;
    }
    let settings = &chat["settings"];
    let place: Option<Place> = chat
        .get("location")
        .and_then(|place| serde_json::from_value(place.clone()).ok());
    if !studio.readiness(settings, place.as_ref()).ready() {
        return false;
    }
    let provider = text(settings, "provider").unwrap_or("claude");
    let connection = text(settings, "connectionId").filter(|id| !id.is_empty());
    let reading = studio.usage(connection, provider);
    let model = text(settings, "model").unwrap_or_default();
    reading
        .and_then(|reading| reading.exhausted_until(provider, model, studio.now()))
        .is_none()
}

/// Wakes a starter whose own reply ended and whose agent has not heard what chats it started
/// brought: it goes on with their replies as its next message. What the user queued goes first.
fn wake(chats: &StartedChats, studio: &Studio, starter: &str, ended: &[Arc<Value>]) {
    if lock(&chats.again)
        .get(starter)
        .is_some_and(|at| *at > Instant::now())
    {
        return;
    }
    if studio.queued(starter) {
        return;
    }
    let owed: HashMap<String, String> = {
        let unheard = lock(&chats.unheard);
        ended
            .iter()
            .filter_map(|chat| {
                let id = text(chat, "id")?;
                Some((id.to_owned(), unheard.get(id)?.clone()))
            })
            .collect()
    };
    let ids: Vec<String> = owed.keys().cloned().collect();
    let before = lock(&chats.unheard).clone();
    hear(chats, &ids, &before);
    let said = reports_of(studio, ended);
    let senders = ended_senders(ended);
    if studio.send_as(starter, &said, senders, None).is_err() {
        // Another reply of it began first: it is woken again later, its news kept.
        lock(&chats.again).insert(starter.to_owned(), Instant::now() + WAKE_AGAIN);
        let mut unheard = lock(&chats.unheard);
        for (id, run) in owed {
            unheard.entry(id).or_insert(run);
        }
    }
}

/// Answers the waits none of whose chats replies any more, with what each of them brought.
fn settle_waits(app: &App) {
    let Some(chats) = app.try_state::<StartedChats>() else {
        return;
    };
    let studio = supervisor::host(app);
    // Only the waits held before the replies' calls are read may be let go: one asked for since
    // may be missing from what was read, and is looked at by the next settle.
    let before: HashSet<String> = lock(&chats.waits)
        .iter()
        .map(|wait| wait.call.id.clone())
        .collect();
    if let Some(asked) = crate::workflows::calls::asked(app) {
        lock(&chats.waits)
            .retain(|wait| asked.contains(&wait.call.id) || !before.contains(&wait.call.id));
    }
    let waits: Vec<(String, Vec<String>)> = lock(&chats.waits)
        .iter()
        .map(|wait| (wait.call.id.clone(), wait.chats.clone()))
        .collect();
    for (id, waited) in waits {
        let works = |chat: Arc<Value>| at_work(list(&chat, "messages"));
        let mut followed = waited.iter().filter_map(|chat| studio.light(chat));
        if followed.any(works) {
            continue;
        }
        let read: Vec<Arc<Value>> = waited
            .iter()
            .filter_map(|chat| studio.whole(chat))
            .collect();
        if read.iter().cloned().any(works) {
            continue;
        }
        let wait = {
            let mut held = lock(&chats.waits);
            let at = held.iter().position(|wait| wait.call.id == id);
            at.map(|at| held.remove(at))
        };
        let Some(wait) = wait else {
            continue;
        };
        let before = lock(&chats.unheard).clone();
        let said = reports_of(&studio, &read);
        let said = if said.is_empty() {
            "Those chats were deleted.".into()
        } else {
            said
        };
        if tell(app, &wait.call, said, false) {
            let ids: Vec<String> = read
                .iter()
                .filter_map(|chat| text(chat, "id").map(str::to_owned))
                .collect();
            hear(&chats, &ids, &before);
        }
    }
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
        tests::{answered, chat, cut, said, saved_now, Theater, ACCOUNT, CHAT, OTHER},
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
            let starter = studio.whole(CHAT).unwrap();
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
            lock(&chats.unheard).insert(id.into(), uuid::Uuid::new_v4().to_string());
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
        let goes = [theater.next().await, theater.next().await];
        let ids = goes
            .each_ref()
            .map(|own| own.request.conversation_id.clone().unwrap());
        assert_eq!(ids, [third, CHAT]);
        let [drawing, starter] = goes;
        starter.completes();
        theater.ends(CHAT, "complete").await;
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
            result_text(&own, None)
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

    #[test]
    fn a_reply_works_for_its_starter_while_it_answers_that_chat_s_agent() {
        let asked = message("user", json!({"senders": [{"chatId": "s", "name": "S"}]}));
        let reply = message("assistant", json!({"status": "running", "runId": "r"}));
        let chat = json!({"id": "c", "startedBy": {"chatId": "s"}, "messages": [asked, reply]});
        assert_eq!(run_for_starter(&chat).as_deref(), Some("r"));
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
        assert_eq!(run_for_starter(&saved).as_deref(), Some("r"));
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
        ];
        let chats = chats.map(|(id, title)| (id.to_owned(), title.to_owned()));
        for (wanted, places) in [
            ("5eed985a-2", vec![1]),
            (" 8C4D ", vec![2]),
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
    fn a_starter_reads_all_its_chat_wrote_for_it() {
        let asked = message("user", json!({"senders": [{"chatId": "s", "name": "S"}]}));
        let first = json!({"id": "1", "role": "assistant", "status": "complete", "blocks": [{"type": "markdown", "text": "Done."}]});
        let user = json!({"id": "2", "role": "user", "blocks": [{"type": "markdown", "text": "Also this"}]});
        let second = json!({"id": "3", "role": "assistant", "status": "complete", "blocks": [{"type": "markdown", "text": "Both done."}]});
        let mut chat = json!({"id": "c", "title": "Art", "startedBy": {"chatId": "s"}, "messages": [asked, first, user, second]});
        let whole = "The chat \"Art\" (id c), which you started, has finished. Its reply:\n\nDone.\n\nThe user then wrote there:\n\nAlso this\n\nIts reply:\n\nBoth done.";
        assert_eq!(result_text(&chat, None), whole);
        chat["messages"][0]["senders"][0]["result"] = "complete".into();
        assert_eq!(result_text(&chat, None), whole);
    }
}
