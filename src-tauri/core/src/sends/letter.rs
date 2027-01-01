//! What a send adds to its chat and asks of the chat's agent: the user's message, the reply that
//! answers it, running, and the run request the reply is started with, each made from the chat as it
//! is saved. The window made them before the app took it over (docs/decisions/one-core.md) (`send`,
//! `addUserMessage` and `startReply` in src/routes/+page.svelte), and still makes those of a chat
//! another computer runs.
use super::{
    places::{self, Place},
    queue,
    request::{self, UNREADABLE},
};
use crate::{
    cut_off, light,
    providers::{
        about::About,
        questions::{self, Answer},
        take_over::Target,
        RunRequest,
    },
    relay_sync::{
        json::{text, truthy},
        schema,
    },
    started_chats,
};
use serde_json::{json, value::RawValue, Map, Value};
use std::borrow::Cow;

/// What a send is, beside the chat it goes to.
#[derive(Clone, Default)]
pub struct Letter {
    /// The user's message, as the chat keeps it: none answers the chat's last message, as a retry
    /// and a comparison's waiting run do.
    pub message: Option<Value>,
    pub reply_id: String,
    pub run_id: String,
    /// When the reply begins, as the chat and the reply are dated.
    pub at: String,
    /// The model's name as its sender showed it, or none to name it from what is known here.
    pub model_name: Option<String>,
    pub compact: bool,
    /// A compaction the app runs while the chat is idle, which leaves the chat where its list had
    /// it (idle.rs).
    pub idle: bool,
    pub goal: Option<Value>,
    pub review: Option<Value>,
    /// The mission the chat orchestrates, which gives its agent the mission tools.
    pub mission: Option<Value>,
    /// The chat is a static workflow's assistant.
    pub assistant: bool,
    /// A rewind came before this message, whose end the chat no longer shows.
    pub rewound: bool,
    /// The reply waiting for background work that hands this one its process: its message's id and
    /// the idle stretch it is in.
    pub takes_over: Option<(String, Target)>,
    /// The settings its sender chose for this reply (agent, account, model, Plan or Build), as its
    /// window held them when the message was sent; none takes the chat's as they are saved. A choice
    /// made after the message, or not yet saved as it goes, changes only the next reply.
    pub settings: Option<Value>,
    /// The settings its chat itself has from this message on, as the agent that started that chat chose them.
    pub becomes: Option<Value>,
    /// What the user answers to what the chat's last reply had asked before a stop cut it off, which
    /// that reply keeps from then on (after_stop.rs).
    pub answer: Option<Answer>,
    /// When those were chosen, for a message that waited in the queue: they give way to what was
    /// chosen for the chat since. None for one just sent, whose settings stand.
    pub chosen_at: Option<String>,
}

/// Why a letter with no message goes nowhere: its chat does not end in one it could answer.
pub const NO_MESSAGE: &str = "This chat has no message to answer.";

/// A model's name as the CLI of an account (its provider and connection) listed it.
pub type Names<'a> = &'a dyn Fn(&str, Option<&str>, &str) -> Option<String>;

/// What a letter makes of a chat.
pub struct Composed {
    /// The user's message as the chat keeps it, where the letter brings one the chat lacks.
    pub message: Option<Value>,
    /// The reply, running.
    pub reply: Value,
    pub request: RunRequest,
    /// The request as a window writes it, for another computer that runs the chat's account.
    pub written: Value,
    /// The account it goes to.
    pub connection: Option<String>,
}

/// A user's message as the window writes one (`userMessage`).
pub fn user_message(written: &str, at: &str) -> Map<String, Value> {
    message_of(&uuid::Uuid::new_v4().to_string(), written, at)
}
fn message_of(id: &str, written: &str, at: &str) -> Map<String, Value> {
    let mut message = Map::new();
    message.insert("id".into(), id.into());
    message.insert("role".into(), "user".into());
    message.insert(
        "blocks".into(),
        json!([{"type": "markdown", "text": written}]),
    );
    message.insert("status".into(), "complete".into());
    message.insert("createdAt".into(), at.into());
    message
}

/// The message a queued one becomes as it is sent (`sendQueued`). It keeps its id, by which every
/// device can tell that it went, whatever it heard of that (`holds`).
pub fn queued_message(queued: &Value, at: &str) -> Value {
    let named = |name: &str| text(queued, name).unwrap_or_default();
    let mut message = message_of(named("id"), named("text"), at);
    for field in ["skills", "mentions", "images"] {
        if let Some(Value::Array(items)) = queued.get(field) {
            if !items.is_empty() {
                message.insert(field.into(), Value::Array(items.clone()));
            }
        }
    }
    if let Some(about) = queued.get("about").filter(|about| about.is_object()) {
        message.insert("about".into(), about.clone());
    }
    Value::Object(message)
}

/// Whether a saved chat holds this message, also among what a rewind took out of it that can still be
/// undone (`holdsMessage` in src/lib/queue.ts): a queued one that it holds was sent.
pub fn holds(chat: &str, id: &str) -> bool {
    // Most don't, which their text says without being taken apart.
    if !chat.contains(id) {
        return false;
    }
    let named = |messages: Option<&RawValue>| {
        let messages = messages.and_then(|messages| light::list(messages.get()));
        let mut messages = messages.into_iter().flatten();
        messages.any(|message| id_of(message).as_deref() == Some(id))
    };
    let Some(fields) = light::fields(chat) else {
        return false;
    };
    let rewind = light::field(&fields, "rewind").and_then(|rewind| light::fields(rewind.get()));
    named(light::field(&fields, "messages"))
        || rewind.is_some_and(|rewind| named(light::field(&rewind, "removed")))
}

fn parsed(field: Option<&RawValue>) -> Option<Value> {
    field
        .and_then(|value| serde_json::from_str(value.get()).ok())
        .filter(|value: &Value| !value.is_null())
}

/// The id a message's text names.
fn id_of(message: &RawValue) -> Option<String> {
    light::fields(message.get()).and_then(|fields| light::id(&fields))
}

/// Whether a message is its user's, which a reply answers.
fn is_asked(message: &RawValue) -> bool {
    let fields = light::fields(message.get());
    let role = fields.and_then(|fields| parsed(light::field(&fields, "role")));
    role.is_some_and(|role| role == "user")
}

/// The sub-agent a message is about, which its user wrote on that one's page. One that is about somebody nobody can
/// tell never goes as if it were for the chat's own agent.
fn about(message: &RawValue) -> Result<Option<About>, String> {
    #[derive(serde::Deserialize)]
    struct Asked<'a> {
        #[serde(borrow, default)]
        about: Option<&'a RawValue>,
    }
    let asked = serde_json::from_str::<Asked>(message.get());
    let Some(about) = asked.ok().and_then(|asked| asked.about) else {
        return Ok(None);
    };
    let about = serde_json::from_str::<About>(about.get()).ok();
    let about = about.filter(About::valid);
    about.map(Some).ok_or_else(|| {
        "This message is about a sub-agent that cannot be told any more. Write it again.".into()
    })
}

/// A message by which its user has a chat go on with what its last reply was at work on, with every chat through whose
/// agents that had come to it, and the workflow (`requests::through`): the message that this one goes on with may say less,
/// and whoever runs the reply may not have the chat.
fn with_origins<'a>(message: &'a Value, before: &[&RawValue]) -> Cow<'a, Value> {
    let says = |mark: &str| message.get(mark).is_some();
    if !says(started_chats::GOES_ON_WITH) || says(started_chats::ASKED_THROUGH) {
        return Cow::Borrowed(message);
    }
    let messages: Vec<Value> = before.iter().filter_map(|own| head(own)).collect();
    let through = started_chats::through(&json!({ "messages": messages }), None);
    let mut message = Cow::Borrowed(message);
    if !through.is_empty() {
        message.to_mut()[started_chats::ASKED_THROUGH] = through.into();
    }
    message
}

/// How many messages at a chat's end a send looks at for its own two, which a window that sent them
/// with a change of its own put there.
const END: usize = 4;

/// Makes of a saved chat what `letter` sends it: `chat` is the chat's text, `index` everything the
/// workspace holds beside its chats, and `name` names a model of an account where a catalog told it.
pub fn compose(
    chat: &str,
    index: &Map<String, Value>,
    letter: &Letter,
    name: Names,
) -> Result<Composed, String> {
    let fields = light::fields(chat).ok_or(UNREADABLE)?;
    let field = |name: &str| light::field(&fields, name);
    let mut messages = request::messages(&fields)?;
    let end = messages.len().saturating_sub(END);
    let held = |messages: &[&RawValue], id: &str| {
        messages[end.min(messages.len())..]
            .iter()
            .position(|message| id_of(message).as_deref() == Some(id))
            .map(|at| at + end.min(messages.len()))
    };
    // The reply itself is no part of what it answers.
    if let Some(at) = held(&messages, &letter.reply_id) {
        messages.truncate(at);
    }
    let message = match &letter.message {
        Some(message) => {
            let message = with_origins(message, &messages);
            let message = schema::message(&message).ok_or("This message could not be read.")?;
            if text(&message, "role") != Some("user") {
                return Err("This message could not be read.".into());
            }
            let there = text(&message, "id").is_some_and(|id| held(&messages, id).is_some());
            (!there).then_some(message)
        }
        None => None,
    };
    let added = message
        .as_ref()
        .map(serde_json::value::to_raw_value)
        .transpose()
        .map_err(|_| UNREADABLE)?;
    messages.extend(added.as_deref());
    // A chat that lacks the message, as where it could not be saved, ends in the reply before it,
    // which its agent would be given to answer.
    if letter.message.is_none() && !messages.last().is_some_and(|last| is_asked(last)) {
        return Err(NO_MESSAGE.into());
    }

    let chosen = parsed(field("chosenAt"));
    let chosen = chosen.as_ref().and_then(Value::as_str).unwrap_or("");
    let stands = |_: &&Value| letter.chosen_at.as_deref().is_none_or(|at| at >= chosen);
    let mut settings = letter
        .settings
        .as_ref()
        .filter(stands)
        .cloned()
        .or_else(|| parsed(field("settings")))
        .filter(Value::is_object)
        .ok_or(UNREADABLE)?;
    // What another chat's agent asks for ends with its answer, also where the app has the chat go on with it
    // after a limit or a stop, as an orchestrator's turns end for its workflow to wake it with what happened.
    let since = since_asked(&messages);
    let asked = since.first();
    let answers = asked.is_some_and(|asked| asked.get(started_chats::ANSWER_TO).is_some());
    if let (true, Value::Object(settings)) = (letter.mission.is_some() || answers, &mut settings) {
        settings.remove("persistent");
    }
    let provider = text(&settings, "provider").unwrap_or_default().to_owned();
    let model = text(&settings, "model").unwrap_or_default().to_owned();
    let connection = text(&settings, "connectionId").map(str::to_owned);
    let ended = letter.takes_over.as_ref().map(|(reply, _)| reply.as_str());
    let stopped = stopped_before(&messages);
    let author = author(&fields, &since);
    let starter = starter(&fields);
    let works_for = asked.and_then(|asked| started_chats::works_for(&starter, asked));
    let works_for = works_for.map(str::to_owned);
    let earlier = request::earlier(&messages, connection.as_deref(), ended)?;
    let last = messages.last().filter(|_| !letter.compact);
    let about = last.map(|last| about(last)).transpose()?.flatten();
    let instructions = text(&settings, "instructions").unwrap_or_default();

    let mut reply = Map::new();
    reply.insert("id".into(), letter.reply_id.clone().into());
    reply.insert("role".into(), "assistant".into());
    reply.insert("settings".into(), settings.clone());
    let named = letter
        .model_name
        .clone()
        .filter(|name| !name.is_empty())
        .or_else(|| name(&provider, connection.as_deref(), &model))
        .or_else(|| last_name(&messages, &provider, &model))
        .unwrap_or_else(|| places::model_name(&model));
    reply.insert("modelName".into(), named.into());
    let fleet = index.get("fleet").cloned().unwrap_or_default();
    reply.insert(
        "executionLabel".into(),
        places::label(&fleet, connection.as_deref()).into(),
    );
    reply.insert("runId".into(), letter.run_id.clone().into());
    if letter.compact {
        reply.insert("compact".into(), true.into());
    }
    if letter.idle {
        reply.insert("idleCompact".into(), true.into());
    }
    if let Some(ended) = ended {
        reply.insert("tookOver".into(), ended.into());
    }
    reply.insert(
        "promptTokensEstimate".into(),
        request::estimated_tokens(instructions, &earlier.messages).into(),
    );
    reply.insert("blocks".into(), json!([]));
    reply.insert("status".into(), "running".into());
    reply.insert("createdAt".into(), letter.at.clone().into());
    let reply = Value::Object(reply);
    if let Some(problem) = schema::message_problem(&reply) {
        return Err(format!("This reply could not be written ({problem})."));
    }

    let written = |key: &str, default: &str| {
        let text = index.get(key).and_then(Value::as_str).unwrap_or(default);
        (!request::blank(text)).then(|| text.to_owned())
    };
    let location = parsed(field("location"))
        .filter(|location| text(location, "path").is_some_and(|path| !path.is_empty()));
    let id: String = field("id")
        .and_then(|id| serde_json::from_str(id.get()).ok())
        .ok_or(UNREADABLE)?;
    let mut written = json!({
        "runId": letter.run_id,
        "conversationId": id,
        "historyRevision": parsed(field("historyRevision")).unwrap_or(0.into()),
        // The reply the request answers in its chat, by which a computer whose window answers its
        // devices (1.5.9 and earlier) finds it to save what the reply reports: without it that
        // computer runs the reply and saves none of it.
        "assistantId": letter.reply_id,
        "compact": letter.compact,
        "agent": settings,
        "claudeInstructions": (provider == "claude")
            .then(|| written("claudeInstructions", super::CLAUDE_INSTRUCTIONS))
            .flatten(),
        "codexInstructions": (provider == "codex")
            .then(|| written("codexInstructions", ""))
            .flatten(),
        "goal": letter.goal,
        "review": letter.review,
        "location": location,
        "worktree": parsed(field("worktree")),
        "accountSwitch": earlier.account_switch,
        "forked": truthy(parsed(field("forked")).as_ref()),
        "forkedFrom": parsed(field("forkedFrom")).unwrap_or_else(|| json!([])),
        "rewound": letter.rewound || field("rewind").is_some(),
        "mission": letter.mission,
        "workflowAssistant": letter.assistant,
        "messages": [],
    });
    if let Some(about) = &about {
        written["about"] = json!(about);
    }
    if let Some(asked) = asked {
        written["answers"] = started_chats::without_words(&starter, asked);
    }
    let mut asked: RunRequest = serde_json::from_value(written.clone())
        .map_err(|error| format!("This chat's settings could not be read: {error}"))?;
    written["messages"] = json!(earlier.messages);
    if let Some(last) = &earlier.last_reply {
        let mut reply = json!({"runId": last.run_id});
        if !last.steering.is_empty() {
            reply["steering"] = json!(last.steering);
        }
        written["lastReply"] = reply;
    }
    if let Some(author) = &author {
        written["author"] = author.as_str().into();
    }
    // The relay alerts nobody over what another chat's agent hears, though this chat has yet to come there.
    if let Some(hearer) = works_for {
        written["worksFor"] = hearer.into();
    }
    asked.stopped = stopped;
    asked.author = author;
    asked.messages = earlier.messages;
    asked.last_reply = earlier.last_reply;
    asked.take_over = letter.takes_over.as_ref().map(|(_, target)| target.clone());
    Ok(Composed {
        message,
        reply,
        request: asked,
        written,
        connection,
    })
}

/// A saved chat with the settings a letter gives it (`Letter::becomes`), which are chosen now: `index` is what the
/// workspace holds beside its chats (`queue::choose`).
pub fn becoming<'a>(
    chat: &'a str,
    letter: &Letter,
    index: &Map<String, Value>,
) -> Result<Cow<'a, str>, String> {
    let Some(settings) = &letter.becomes else {
        return Ok(chat.into());
    };
    let fields = light::fields(chat).ok_or(UNREADABLE)?;
    let has = |name: &str| parsed(light::field(&fields, name)).unwrap_or_default();
    let mut own = json!({"id": has("id"), "chosenAt": has("chosenAt")});
    queue::choose(&mut own, settings.clone(), index);
    let chosen = ["settings", "chosenAt"].map(|name| (name, own[name].to_string()));
    let others = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.get()));
    let others = others.filter(|(name, _)| chosen.iter().all(|(own, _)| own != name));
    let chosen = chosen.iter().map(|(name, value)| (*name, value.as_str()));
    let mut out = String::with_capacity(chat.len() + 256);
    light::object(&mut out, others.chain(chosen));
    Ok(out.into())
}

/// What the agent that answers the last of these messages hears of a stop that cut off the reply before
/// it, where its user goes on with words of their own: the app's own message says so itself.
fn stopped_before(messages: &[&RawValue]) -> Option<String> {
    let (asked, before) = messages.split_last()?;
    match truthy(head(asked)?.get(cut_off::MESSAGE)) {
        true => None,
        false => stopped_at(before),
    }
}

/// The end of these messages from the last one on by which somebody asks for something, which the app may have
/// the chat go on with after that.
fn since_asked(messages: &[&RawValue]) -> Vec<Value> {
    let mut end = Vec::new();
    for message in messages.iter().rev().filter_map(|message| head(message)) {
        let asks = started_chats::asks(&message);
        end.push(message);
        if asks {
            break;
        }
    }
    end.reverse();
    end
}

/// What the agent that answers these messages, the end of its chat, hears of who wrote what they ask for, where
/// another chat's agent did (started_chats/rest.rs). `fields` are those of its chat.
fn author(fields: &light::Fields, since: &[Value]) -> Option<String> {
    started_chats::rest::note(&starter(fields), since)
}

/// A chat of these fields, as far as tells what started it.
fn starter(fields: &light::Fields) -> Value {
    json!({"startedBy": parsed(light::field(fields, "startedBy"))})
}

/// The same of the reply these messages end in.
fn stopped_at(messages: &[&RawValue]) -> Option<String> {
    cut_off::of(&head(messages.last()?)?)?;
    let messages: Vec<Value> = messages.iter().filter_map(|own| head(own)).collect();
    super::after_stop::note(&messages)
}

/// What the agent of a reply hears beside the words it answers: of the stop that cut off the reply before it,
/// and who wrote them.
#[derive(Default)]
pub struct Beside {
    pub stopped: Option<String>,
    pub author: Option<String>,
}

/// The same for the reply of `run`, which another device added to the chat with the message it answers and
/// asks this computer for: only this one knows whether it had stopped. Where these have yet to come here,
/// as they may while the relay is slow, they follow what the chat ends in.
pub fn beside_for(chat: &str, run: &str) -> Option<Beside> {
    let fields = light::fields(chat)?;
    let messages = request::messages(&fields).ok()?;
    let is_its = |message: &&RawValue| {
        head(message).is_some_and(|message| text(&message, "runId") == Some(run))
    };
    Some(match messages.iter().rposition(is_its) {
        Some(at) => Beside {
            stopped: stopped_before(&messages[..at]),
            author: author(&fields, &since_asked(&messages[..at])),
        },
        None => Beside {
            stopped: stopped_at(&messages),
            author: None,
        },
    })
}

/// The name this model had in the chat's latest reply that ran it, which a catalog gave.
fn last_name(messages: &[&RawValue], provider: &str, model: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Ran {
        #[serde(default)]
        model_name: Option<String>,
        #[serde(default)]
        settings: Option<Settings>,
    }
    #[derive(serde::Deserialize)]
    struct Settings {
        provider: String,
        model: String,
    }
    messages
        .iter()
        .rev()
        .filter_map(|message| serde_json::from_str::<Ran>(message.get()).ok())
        .find(|ran| {
            ran.settings
                .as_ref()
                .is_some_and(|ran| ran.provider == provider && ran.model == model)
        })
        .and_then(|ran| ran.model_name)
        .filter(|name| !name.is_empty())
}

/// The chat's text with a message and the reply that answers it at its end, unless it holds them
/// already, as the window adds them: they bring a chat in History back, end a rewind that could be
/// undone and the plan to go on after a usage limit that its last reply waited by, and date the
/// chat, which an idle compaction leaves where its list had it.
pub fn joined(
    chat: &str,
    message: Option<&Value>,
    reply: &Value,
    at: &str,
    idle: bool,
) -> Result<String, String> {
    let fields = light::fields(chat).ok_or(UNREADABLE)?;
    let messages = request::messages(&fields)?;
    let mut list: Vec<String> = messages
        .iter()
        .map(|message| message.get().to_owned())
        .collect();
    let ids: Vec<Option<String>> = messages[messages.len().saturating_sub(END)..]
        .iter()
        .map(|message| id_of(message))
        .collect();
    let lacks = |message: &Value| !ids.contains(&text(message, "id").map(str::to_owned));
    let written = |value: &Value| serde_json::to_string(value).map_err(|_| UNREADABLE.to_owned());
    if let Some(message) = message.filter(|message| lacks(message)) {
        if let Some(last) = list.last_mut() {
            if let Some(ended) = plan_ended(last, at) {
                *last = ended;
            }
        }
        list.push(written(message)?);
    }
    if lacks(reply) {
        list.push(written(reply)?);
    }
    let mut body = String::with_capacity(chat.len() + 4096);
    light::array(&mut body, list.iter().map(String::as_str));
    let archived = truthy(parsed(light::field(&fields, "archived")).as_ref());
    let at = serde_json::to_string(at).map_err(|_| UNREADABLE)?;
    let dated = fields.iter().any(|(name, _)| name == "updatedAt");
    let mut out = String::with_capacity(body.len() + chat.len() / 8);
    light::object(
        &mut out,
        fields
            .iter()
            .filter(|(name, _)| name != "rewind")
            .map(|(name, value)| match name.as_str() {
                "messages" => (name.as_str(), body.as_str()),
                "updatedAt" if !idle => (name.as_str(), at.as_str()),
                "archived" if archived => (name.as_str(), "false"),
                _ => (name.as_str(), value.get()),
            })
            .chain((!dated && !idle).then_some(("updatedAt", at.as_str()))),
    );
    Ok(out)
}

/// A chat's last message with the plan to go on after the limit that stopped it turned off, since
/// the chat goes on now, or none where it holds no such plan (`endLimitPlan`).
fn plan_ended(message: &str, at: &str) -> Option<String> {
    let mut message: Value = serde_json::from_str(message).ok()?;
    super::limits::plan(&message)?;
    let plan = message.get_mut("autoContinue")?.as_object_mut()?;
    plan.insert("off".into(), true.into());
    plan.insert("changedAt".into(), at.into());
    serde_json::to_string(&message).ok()
}

/// The chat's text with this plan to go on after a usage limit in its last message.
pub fn planned(chat: &str, plan: &Value) -> Option<String> {
    ending(chat, |last| {
        last.as_object_mut()
            .ok_or(UNREADABLE)?
            .insert("autoContinue".into(), plan.clone());
        Ok(())
    })?
    .ok()
}

/// The chat's text with the user's answer to one of the questions its last reply had asked before a stop
/// cut it off, or why it takes none.
pub fn answered(chat: &str, answer: &Answer) -> Result<String, String> {
    ending(chat, |last| answer_late(last, answer)).ok_or(UNREADABLE)?
}

/// Takes that answer into the reply `last`, which is saved with it.
pub fn answer_late(last: &mut Value, answer: &Answer) -> Result<(), String> {
    let waits = cut_off::asks(last)
        .iter()
        .any(|asked| text(asked, "id") == Some(&answer.request_id));
    if !waits {
        return Err("This question was already answered or is no longer waiting.".into());
    }
    let mut asked = last["questions"].as_array_mut().into_iter().flatten();
    let asked = asked.find(|asked| text(asked, "id") == Some(&answer.request_id));
    asked.map_or(Ok(()), |asked| questions::answered_late(asked, answer))
}

/// The chat's text with its last message as `change` leaves it, or none when it cannot be taken apart.
fn ending(
    chat: &str,
    change: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Option<Result<String, String>> {
    let fields = light::fields(chat)?;
    let messages = request::messages(&fields).ok()?;
    let mut last: Value = serde_json::from_str(messages.last()?.get()).ok()?;
    if let Err(error) = change(&mut last) {
        return Some(Err(error));
    }
    let last = serde_json::to_string(&last).ok()?;
    let mut body = String::with_capacity(chat.len() + last.len());
    light::array(
        &mut body,
        messages[..messages.len() - 1]
            .iter()
            .map(|message| message.get())
            .chain([last.as_str()]),
    );
    let mut out = String::with_capacity(body.len() + chat.len() / 8);
    light::object(
        &mut out,
        fields.iter().map(|(name, value)| match name.as_str() {
            "messages" => (name.as_str(), body.as_str()),
            _ => (name.as_str(), value.get()),
        }),
    );
    Some(Ok(out))
}

/// A message without the work it recorded, which a long reply holds thousands of.
pub(crate) fn head(message: &RawValue) -> Option<Value> {
    let fields = light::fields(message.get())?;
    Some(Value::Object(
        fields
            .iter()
            .filter(|(name, _)| !matches!(name.as_str(), "blocks" | "fileChanges" | "memory"))
            .filter_map(|(name, value)| {
                Some((name.clone(), serde_json::from_str(value.get()).ok()?))
            })
            .collect(),
    ))
}

/// A chat's messages without their work, or none when the chat cannot be taken apart.
pub fn heads(chat: &str) -> Option<Vec<Value>> {
    let fields = light::fields(chat)?;
    let messages = request::messages(&fields).ok()?;
    Some(
        messages
            .iter()
            .filter_map(|message| head(message))
            .collect(),
    )
}

/// How a saved chat ends, as far as tells whether the app goes on with it.
#[derive(Clone, Debug, Default)]
pub struct Standing {
    pub archived: bool,
    /// A rewind of it can still be undone.
    pub rewound: bool,
    pub settings: Value,
    /// When those were chosen (`queue::choice`).
    pub chosen_at: String,
    pub place: Option<Place>,
    /// Its last message, without the work it recorded, which a long reply holds thousands of.
    pub last: Value,
    /// A reply among its last messages runs, or was left running by whoever ran it.
    pub running: bool,
    /// Any reply is in it.
    pub answered: bool,
    /// It works for the chat whose agent started it, which hears what comes of the last message written there, going
    /// on after a usage limit or a stop included (`worksForStarter` in src/lib/started-chats.ts; change both
    /// together).
    pub for_starter: bool,
}

impl Standing {
    /// How the chat whose text this is ends, or none when it cannot be taken apart.
    pub fn of(chat: &str) -> Option<Self> {
        let fields = light::fields(chat)?;
        let field = |name: &str| parsed(light::field(&fields, name));
        let messages = request::messages(&fields).ok()?;
        let end: Vec<Value> = messages
            .iter()
            .rev()
            .take(END)
            .filter_map(|message| head(message))
            .collect();
        let replies = |message: &Value| text(message, "role") == Some("assistant");
        let own = starter(&fields);
        let by = &own["startedBy"];
        let for_starter = by.is_object() && !truthy(by.get("apart")) && {
            let mut written = messages.iter().rev().filter_map(|message| head(message));
            let asked = written.find(started_chats::asks);
            asked.is_some_and(|asked| started_chats::works_for(&own, &asked) == text(by, "chatId"))
        };
        Some(Self {
            archived: truthy(field("archived").as_ref()),
            rewound: field("rewind").is_some(),
            settings: field("settings")?,
            chosen_at: field("chosenAt")
                .and_then(|at| at.as_str().map(str::to_owned))
                .unwrap_or_default(),
            place: field("location").and_then(|place| serde_json::from_value(place).ok()),
            running: end
                .iter()
                .any(|message| replies(message) && text(message, "status") == Some("running")),
            answered: end.iter().any(replies) || messages.len() > END,
            last: end.into_iter().next().unwrap_or_default(),
            for_starter,
        })
    }

    /// The chat as this queued message goes with it (`queue::goes_with`).
    pub fn with(&self, message: &Value) -> Self {
        let settings = queue::goes_with(message, &self.settings, &self.chosen_at).clone();
        Self {
            settings,
            ..self.clone()
        }
    }
    pub fn provider(&self) -> &str {
        text(&self.settings, "provider").unwrap_or_default()
    }
    pub fn model(&self) -> &str {
        text(&self.settings, "model").unwrap_or_default()
    }
    pub fn connection(&self) -> Option<&str> {
        text(&self.settings, "connectionId")
    }
    /// The folder the chat works in, none for a Standalone chat.
    pub fn folder(&self) -> Option<&Place> {
        self.place.as_ref().filter(|place| !place.path.is_empty())
    }
}

/// A chat's message counted from its last, whole, for what only its blocks tell.
pub fn message_from_end(chat: &str, back: usize) -> Option<Value> {
    let fields = light::fields(chat)?;
    let messages = request::messages(&fields).ok()?;
    let index = messages.len().checked_sub(back + 1)?;
    serde_json::from_str(messages[index].get()).ok()
}

/// The messages of a request, for a test to read.
#[cfg(test)]
pub fn texts(messages: &[crate::providers::ChatMessage]) -> Vec<&str> {
    messages
        .iter()
        .map(|message| message.text.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sends::limits::CONTINUE;

    const CHAT: &str = "a0000000-0000-4000-8000-000000000000";
    const ACCOUNT: &str = "b0000000-0000-4000-8000-000000000000";
    const OTHER: &str = "b0000000-0000-4000-8000-000000000001";
    const AT: &str = "2026-12-20T15:00:00.000Z";

    fn id(number: u32) -> String {
        format!("c0000000-0000-4000-8000-{number:012}")
    }
    fn said(number: u32, written: &str) -> Value {
        json!({
            "id": id(number), "role": "user", "status": "complete",
            "createdAt": "2026-12-20T14:00:00.000Z",
            "blocks": [{"type": "markdown", "text": written}],
        })
    }
    fn answered(number: u32, written: &str) -> Value {
        json!({
            "id": id(number), "role": "assistant", "status": "complete", "runId": id(number + 100),
            "createdAt": "2026-12-20T14:00:00.000Z", "modelName": "Opus 5.5",
            "settings": settings(), "blocks": [{"type": "markdown", "text": written}],
        })
    }
    fn settings() -> Value {
        json!({"provider": "claude", "model": "opus", "reasoning": "high", "instructions": "Be brief.", "connectionId": ACCOUNT})
    }
    fn chat(messages: &[Value]) -> Value {
        json!({
            "id": CHAT, "title": "A chat", "settings": settings(),
            "createdAt": "2026-12-20T13:00:00.000Z", "updatedAt": "2026-12-20T14:00:00.000Z",
            "messages": messages,
        })
    }
    fn index() -> Map<String, Value> {
        let Value::Object(index) = json!({
            "version": 3,
            "fleet": {
                "computers": [{"id": "pc", "name": "Desktop"}],
                "environments": [{"id": "win", "computerId": "pc", "name": "Windows", "platform": "windows"}],
                "accounts": [{"id": "a", "name": "Work", "provider": "claude"}],
                "connections": [{"id": ACCOUNT, "environmentId": "win", "accountId": "a", "profile": "existing"}],
            },
        }) else {
            unreachable!()
        };
        index
    }
    fn letter(message: Option<Value>) -> Letter {
        Letter {
            message,
            reply_id: id(90),
            run_id: id(91),
            at: AT.into(),
            ..Letter::default()
        }
    }
    fn unnamed(_: &str, _: Option<&str>, _: &str) -> Option<String> {
        None
    }
    fn composed(chat: &Value, letter: &Letter) -> Composed {
        compose(&chat.to_string(), &index(), letter, &unnamed).unwrap()
    }

    #[test]
    fn a_message_goes_with_the_chat_s_history_settings_and_account() {
        let mut chat = chat(&[said(1, "Fix it"), answered(2, "Fixed.")]);
        chat["historyRevision"] = 4.into();
        chat["location"] = json!({"computerId": "pc", "environmentId": "win", "path": "C:/work"});
        let made = composed(&chat, &letter(Some(said(3, "And test it"))));
        let request = &made.request;
        request.validate().unwrap();
        assert_eq!(
            texts(&request.messages),
            ["Fix it", "Fixed.", "And test it"]
        );
        assert_eq!(request.run_id, id(91));
        assert_eq!(request.conversation_id.as_deref(), Some(CHAT));
        assert_eq!(request.history_revision, 4);
        assert_eq!(request.location.as_ref().unwrap().path, "C:/work");
        assert_eq!(request.agent.reasoning, "high");
        assert_eq!(request.agent.instructions, "Be brief.");
        assert_eq!(
            request.claude_instructions.as_deref(),
            Some(crate::sends::CLAUDE_INSTRUCTIONS)
        );
        assert!(request.codex_instructions.is_none());
        assert_eq!(request.last_reply.as_ref().unwrap().run_id, id(102));
        assert!(!request.account_switch && !request.rewound && !request.forked);
        assert_eq!(made.connection.as_deref(), Some(ACCOUNT));
        let reply = &made.reply;
        assert_eq!(reply["status"], "running");
        assert_eq!(reply["settings"], settings());
        assert_eq!(reply["modelName"], "Opus 5.5", "as its last reply named it");
        assert_eq!(reply["executionLabel"], "Work · Desktop / Windows");
        assert_eq!(
            reply["promptTokensEstimate"],
            request::estimated_tokens("Be brief.", &request.messages)
        );
        assert!(reply.get("compact").is_none() && reply.get("tookOver").is_none());
        // Another computer, of this release or an earlier one, finds the reply it runs by its id.
        assert_eq!(made.written["assistantId"], reply["id"]);
        assert_eq!(made.written["runId"], id(91));
        // The settings sent with a message are its reply's, whatever the chat has saved meanwhile.
        let mut chosen = settings();
        chosen["reasoning"] = "low".into();
        chosen["planMode"] = true.into();
        let sent = Letter {
            settings: Some(chosen.clone()),
            ..letter(Some(said(3, "And plan it")))
        };
        let planned = composed(&chat, &sent);
        assert_eq!(planned.reply["settings"], chosen);
        assert_eq!(planned.request.agent.reasoning, "low");
        assert_eq!(planned.written["agent"], chosen);
        assert!(request.own_worktree.is_none());
        // The worktree it asked for goes with it, for its computer to make as the reply begins.
        chat["worktree"] = json!({"id": id(8), "folder": "C:/project", "branch": "agent-studio/x",
            "base": "main"});
        let made = composed(&chat, &letter(Some(said(3, "Go on"))));
        let own = made.request.own_worktree.unwrap();
        assert_eq!((own.id, own.base), (Some(id(8)), Some("main".into())));
        assert_eq!(
            (&*own.folder, &*own.branch),
            ("C:/project", "agent-studio/x")
        );
        assert_eq!(made.written["worktree"], chat["worktree"]);
        // Those of one that waited in the queue give way to what was chosen for the chat since.
        chat["chosenAt"] = "2".into();
        for (chosen_at, goes) in [("1", &settings()), ("2", &chosen), ("3", &chosen)] {
            let chosen_at = Some(chosen_at.to_owned());
            let waited = Letter {
                chosen_at,
                ..sent.clone()
            };
            assert_eq!(&composed(&chat, &waited).reply["settings"], goes);
        }
        // A Standalone chat names no folder.
        chat["location"]["path"] = "".into();
        assert!(composed(&chat, &letter(Some(said(3, "x"))))
            .request
            .location
            .is_none());
    }

    #[test]
    fn the_workspace_s_instructions_go_with_the_agents_they_are_for() {
        let mut index = index();
        let chat = chat(&[said(1, "Hi")]);
        let with = |index: &Map<String, Value>, chat: &Value| {
            compose(&chat.to_string(), index, &letter(None), &unnamed)
                .unwrap()
                .request
        };
        index.insert("claudeInstructions".into(), "Use tabs.".into());
        index.insert("codexInstructions".into(), "Use spaces.".into());
        let request = with(&index, &chat);
        assert_eq!(request.claude_instructions.as_deref(), Some("Use tabs."));
        assert!(request.codex_instructions.is_none());
        let mut codex = chat.clone();
        codex["settings"]["provider"] = "codex".into();
        let request = with(&index, &codex);
        assert!(request.claude_instructions.is_none());
        assert_eq!(request.codex_instructions.as_deref(), Some("Use spaces."));
        // Emptied, they add nothing.
        index.insert("claudeInstructions".into(), " \n".into());
        assert!(with(&index, &chat).claude_instructions.is_none());
    }

    #[test]
    fn a_reply_tells_its_host_what_came_before_it() {
        let mut other = answered(2, "Done.");
        other["settings"]["connectionId"] = OTHER.into();
        let mut chat = chat(&[said(1, "Go"), other]);
        chat["forked"] = true.into();
        chat["forkedFrom"] = json!([CHAT]);
        chat["rewind"] = json!({"removed": [said(5, "x")], "createdAt": AT});
        let mut sent = letter(Some(said(3, "Again")));
        sent.mission = Some(json!({"runId": id(7), "role": "orchestrator"}));
        sent.assistant = true;
        chat["settings"]["persistent"] = true.into();
        let made = composed(&chat, &sent);
        assert!(made.request.account_switch && made.request.rewound && made.request.forked);
        assert_eq!(made.request.forked_from, [CHAT]);
        assert_eq!(made.request.mission.as_ref().unwrap().run_id, id(7));
        assert!(made.request.workflow_assistant);
        // An orchestrator's turns end.
        assert!(made.request.agent.persistent.is_none());
        assert!(made.reply["settings"].get("persistent").is_none());
    }

    #[test]
    fn what_another_chat_s_agent_asks_for_ends_with_its_answer_and_says_whose_words_it_is() {
        let mut chat = chat(&[said(1, "Go"), answered(2, "Done.")]);
        chat["settings"]["persistent"] = true.into();
        let mut asked = said(3, "Did it fail there too?");
        asked["senders"] = json!([{"chatId": OTHER, "name": "Fix the scrollbar"}]);
        let wished = composed(&chat, &letter(Some(asked.clone())));
        assert_eq!(wished.request.agent.persistent, Some(true));
        assert!(wished
            .request
            .author
            .unwrap()
            .contains("the user told it to"));
        assert!(wished.written["author"].is_string());
        asked[started_chats::ANSWER_TO] = OTHER.into();
        let needed = composed(&chat, &letter(Some(asked.clone())));
        assert_eq!(needed.request.agent.persistent, None);
        let told = needed.request.author.unwrap();
        assert!(told.contains("goes back to that agent"), "{told}");
        // Another computer that runs the reply reads it in the request, whatever it has of the chat.
        let there: RunRequest = serde_json::from_value(needed.written).unwrap();
        assert_eq!(there.author.as_deref(), Some(&*told));
        // Also where the app has it go on with that after a limit.
        let mut limited = answered(4, "Half of it.");
        limited["status"] = "error".into();
        let mut goes_on = said(5, "Continue where you left off.");
        goes_on["sentBy"] = "limit".into();
        let mut waits = chat.clone();
        waits["messages"]
            .as_array_mut()
            .unwrap()
            .extend([asked, limited]);
        let later = composed(&waits, &letter(Some(goes_on)));
        assert_eq!(later.request.agent.persistent, None);
        assert_eq!(later.request.author, Some(told));
        // The chat goes on in that mode with its user.
        assert_eq!(chat["settings"]["persistent"], true);
        let own = composed(&chat, &letter(Some(said(3, "And now?"))));
        assert_eq!(
            (own.request.author, own.request.agent.persistent),
            (None, Some(true))
        );
    }

    #[test]
    fn a_message_the_chat_holds_already_goes_once() {
        let message = said(3, "And test it");
        let mut reply = answered(90, "");
        reply["status"] = "running".into();
        // As a window that saved both with a change of its own left them.
        let chat = chat(&[
            said(1, "Fix it"),
            answered(2, "Fixed."),
            message.clone(),
            reply,
        ]);
        let made = composed(&chat, &letter(Some(message)));
        assert_eq!(
            texts(&made.request.messages),
            ["Fix it", "Fixed.", "And test it"]
        );
        assert!(made.message.is_none());
        assert_eq!(made.request.last_reply.as_ref().unwrap().run_id, id(102));
        let text = joined(&chat.to_string(), None, &made.reply, AT, false).unwrap();
        let after: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(after["messages"].as_array().unwrap().len(), 4);
        // Without a message it answers the chat's last one, as a retry does.
        let waiting = super::tests::chat(&[said(1, "Fix it")]);
        let made = composed(&waiting, &letter(None));
        assert_eq!(texts(&made.request.messages), ["Fix it"]);
    }

    #[test]
    fn a_letter_with_no_message_answers_a_message_and_nothing_else() {
        let refused = |chat: Value| {
            let made = compose(&chat.to_string(), &index(), &letter(None), &unnamed);
            made.err()
        };
        // Its agent would otherwise be given its own answer, or nothing, to answer.
        let answers = [chat(&[said(1, "Fix it"), answered(2, "Fixed.")]), chat(&[])];
        for chat in answers {
            assert_eq!(refused(chat).as_deref(), Some(NO_MESSAGE));
        }
        assert_eq!(refused(chat(&[said(1, "Fix it")])), None);
        // The reply that is to answer it is there already, as a window that sent both left them.
        let mut reply = answered(90, "");
        reply["status"] = "running".into();
        assert_eq!(refused(chat(&[said(1, "Fix it"), reply])), None);
    }

    #[test]
    fn a_message_that_takes_a_reply_over_finds_it_done() {
        let mut waiting = answered(2, "Waiting for the build.");
        waiting["status"] = "running".into();
        waiting["backgroundWait"] = 2.into();
        let chat = chat(&[said(1, "Build it"), waiting]);
        let mut sent = letter(Some(said(3, "And ship it")));
        sent.takes_over = Some((
            id(2),
            Target {
                run_id: id(102),
                wait: 2,
            },
        ));
        let made = composed(&chat, &sent);
        assert_eq!(
            texts(&made.request.messages),
            ["Build it", "Waiting for the build.", "And ship it"]
        );
        assert_eq!(made.reply["tookOver"], id(2));
        assert_eq!(made.request.take_over.as_ref().unwrap().wait, 2);
        made.request.validate().unwrap();
    }

    #[test]
    fn a_message_brings_its_chat_back_and_ends_what_waited() {
        let mut stopped = answered(2, "Half");
        stopped["status"] = "error".into();
        stopped["usageLimit"] = json!({"revision": 1, "text": "You've hit your session limit"});
        stopped["autoContinue"] = json!({"at": AT, "changedAt": "x", "held": true});
        let mut before = chat(&[said(1, "Go"), stopped.clone()]);
        before["archived"] = true.into();
        before["rewind"] = json!({"removed": [said(5, "x")], "createdAt": AT});
        let text = before.to_string();
        let message = said(3, CONTINUE);
        let made = composed(&before, &letter(Some(message.clone())));
        let after: Value = serde_json::from_str(
            &joined(&text, made.message.as_ref(), &made.reply, AT, false).unwrap(),
        )
        .unwrap();
        assert_eq!(after["archived"], false);
        assert!(after.get("rewind").is_none());
        assert_eq!(after["updatedAt"], AT);
        assert_eq!(
            after["messages"][1]["autoContinue"],
            json!({"at": AT, "changedAt": AT, "held": true, "off": true})
        );
        assert_eq!(after["messages"][2]["blocks"], message["blocks"]);
        assert_eq!(after["messages"][3]["id"], id(90));
        assert!(crate::relay_sync::schema::conversation_problem(&after).is_none());
        // The same plan, as the app saves it with the reply that stopped.
        let plan = json!({"at": AT, "changedAt": AT});
        let waits: Value = serde_json::from_str(&planned(&text, &plan).unwrap()).unwrap();
        assert_eq!(waits["messages"][1]["autoContinue"], plan);
        assert_eq!(waits["messages"][0], before["messages"][0]);
        assert_eq!(waits["updatedAt"], before["updatedAt"]);
        // A reply that answers the chat's last message leaves such a plan as it is.
        let again: Value =
            serde_json::from_str(&joined(&text, None, &made.reply, AT, false).unwrap()).unwrap();
        assert_eq!(again["messages"][1], stopped);
        // An idle compaction leaves the chat where its list had it.
        let idle: Value = serde_json::from_str(
            &joined(&text, made.message.as_ref(), &made.reply, AT, true).unwrap(),
        )
        .unwrap();
        assert_eq!(idle["updatedAt"], before["updatedAt"]);
    }

    #[test]
    fn a_queued_message_keeps_what_was_written_with_it() {
        let queued = json!({
            "id": id(8), "conversationId": CHAT, "from": id(9), "at": AT, "text": "Look",
            "images": [{"id": id(1), "name": "a.png", "mediaType": "image/png", "hash": "a".repeat(64), "bytes": 3}],
            "mentions": [], "held": true,
        });
        let message = queued_message(&queued, AT);
        assert_eq!(message["id"], queued["id"]);
        assert_eq!(message["images"], queued["images"]);
        assert!(message.get("mentions").is_none() && message.get("held").is_none());
        let made = composed(&chat(&[]), &letter(Some(message)));
        assert_eq!(made.request.messages[0].images[0].name, "a.png");
        assert!(made.request.about.is_none() && made.written.get("about").is_none());
    }

    #[test]
    fn a_message_about_a_sub_agent_names_it_to_the_agent_and_in_the_chat_alone() {
        let about = json!({"id": "claude:launch", "name": "Read the tides", "agentId": "a1"});
        let queued = json!({"id": id(8), "conversationId": CHAT, "from": id(9), "at": AT,
            "text": "Look at the ebb", "about": about});
        let message = queued_message(&queued, AT);
        assert_eq!(message["about"], about);
        let before = [said(1, "Read them"), answered(2, "It read them.")];
        let made = composed(&chat(&before), &letter(Some(message.clone())));
        assert_eq!(made.message.as_ref().unwrap()["about"], about);
        // The history has the words as they were written, by which a session is known.
        assert_eq!(made.request.messages[2].text, "Look at the ebb");
        assert_eq!(json!(made.request.about), about);
        assert_eq!(made.written["about"], about);
        assert!(made.written["messages"][2].get("about").is_none());
        // Tried again it is told once more, and no later message is about it.
        let held = [before.to_vec(), vec![message.clone()]].concat();
        let again = composed(&chat(&held), &letter(None));
        assert_eq!(json!(again.request.about), about);
        let later = composed(&chat(&held), &letter(Some(said(5, "Thanks"))));
        assert!(later.request.about.is_none());
        // Nor is a compaction, which would be no command behind that.
        let compacts = Letter {
            compact: true,
            ..letter(None)
        };
        let made = composed(&chat(&held), &compacts);
        assert!(made.request.compact && made.request.about.is_none());
        // One about somebody nobody can tell goes to nobody, and never to the chat's agent as its own.
        for about in [
            json!({"id": "claude:launch", "name": " "}),
            json!({"name": 1}),
        ] {
            let mut lost = message.clone();
            lost["about"] = about;
            let made = compose(
                &chat(&before).to_string(),
                &index(),
                &letter(Some(lost)),
                &unnamed,
            );
            assert!(made.is_err());
        }
    }

    #[test]
    fn a_catalog_s_name_comes_before_the_last_reply_s() {
        let chat = chat(&[said(1, "Go"), answered(2, "Done.")]);
        let name = |provider: &str, account: Option<&str>, model: &str| {
            (provider == "claude" && account == Some(ACCOUNT) && model == "opus")
                .then(|| "Opus 6".to_string())
        };
        let text = chat.to_string();
        let named = |letter: &Letter| {
            compose(&text, &index(), letter, &name).unwrap().reply["modelName"].clone()
        };
        let mut sent = letter(Some(said(3, "x")));
        assert_eq!(named(&sent), "Opus 6");
        sent.model_name = Some("Opus 5.5".into());
        assert_eq!(named(&sent), "Opus 5.5");
        let fresh = super::tests::chat(&[said(1, "Go")]);
        assert_eq!(composed(&fresh, &letter(None)).reply["modelName"], "Opus");
    }

    #[test]
    fn a_started_chat_works_for_its_starter_where_that_hears_what_comes_of_it() {
        let by = id(9);
        let works = |apart: bool, messages: &[Value]| {
            let mut own = chat(messages);
            own["startedBy"] = json!({"chatId": by, "apart": apart});
            Standing::of(&own.to_string()).unwrap().for_starter
        };
        let mut asked = said(1, "Review it");
        asked["senders"] = json!([{"chatId": by, "name": "Its chat"}]);
        let (reply, mine) = (answered(2, "Done."), said(3, "And now?"));
        assert!(works(false, &[asked.clone(), reply.clone()]));
        assert!(!works(true, &[asked.clone(), reply.clone()]));
        let theirs = [asked.clone(), reply.clone(), mine.clone()];
        assert!(!works(false, &theirs));
        // It goes on for that one with what others did, and for its own user with what that one did.
        let mut goes_on = said(4, "It has finished.");
        goes_on["senders"] = json!([{"chatId": id(8), "name": "Another", "result": "complete"}]);
        goes_on["goesOnWith"] = asked["id"].clone();
        goes_on["answerTo"] = by.clone().into();
        assert!(works(false, &[asked.clone(), reply, goes_on]));
        let mut back = said(5, "Blue.");
        back["senders"] = asked["senders"].clone();
        back["goesOnWith"] = mine["id"].clone();
        assert!(!works(
            false,
            &[&theirs[..], &[answered(4, "I ask."), back]].concat()
        ));
    }

    #[test]
    fn a_chat_s_end_is_read_without_its_work() {
        let mut reply = answered(2, "Done.");
        reply["blocks"] = json!([{"type": "activity", "text": "x"}]);
        let mut held = chat(&[said(1, "Go"), reply]);
        held["location"] = json!({"computerId": "pc", "environmentId": "win", "path": ""});
        let standing = Standing::of(&held.to_string()).unwrap();
        assert!(standing.last.get("blocks").is_none());
        assert_eq!(standing.last["id"], id(2));
        assert_eq!(standing.provider(), "claude");
        assert_eq!(standing.connection(), Some(ACCOUNT));
        assert!(standing.place.is_some() && standing.folder().is_none());
        assert!(standing.answered && !standing.running && !standing.archived);
        let mut running = answered(4, "");
        running["status"] = "running".into();
        let standing =
            Standing::of(&chat(&[said(1, "Go"), running, said(3, "x")]).to_string()).unwrap();
        assert!(standing.running);
        assert!(
            !Standing::of(&chat(&[said(1, "Go")]).to_string())
                .unwrap()
                .answered
        );
        assert!(Standing::of(&chat(&[]).to_string()).unwrap().last.is_null());
        assert_eq!(
            message_from_end(&held.to_string(), 0).unwrap()["blocks"][0]["text"],
            "x"
        );
        assert!(message_from_end(&held.to_string(), 2).is_none());
    }
}
