//! What agents ask of other chats, as those chats keep it. A message says whose agent wrote it (`senders`) and
//! for which message of its own chat (`NEEDED_FOR`), whether its answer goes back there (`ANSWER_TO`), and, where
//! the app has a chat go on with something once what it had others do for that came back, which message had
//! asked for it (`GOES_ON_WITH`). From these follows for whom any reply works: on every computer and after a
//! start of the app alike, since nothing of it is kept apart from the chats. So two things asked for different
//! ends are never taken for one another, and what one waits for never waits for it: each was asked after what
//! it is for. Messages say it and not replies, since trying a reply again takes it out of its chat.
//!
//! Through whom something came to be done is told apart from whom it is for: a chat may do for its own user what
//! another one's agent wrote there. Each message names all of those (`ASKED_THROUGH`), any of which may be
//! deleted by the time that is asked.
use super::{
    apart, asked_before, asks, from_starter, is_reply, starter_of, words, ANSWER_TO, ASKED_FOR,
    ASKED_THROUGH, GOES_ON_WITH, NEEDED_FOR,
};
use crate::{
    cut_off,
    relay_sync::json::{list, text},
    workflows::chat,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Something an agent asked of a chat: the message there that first asked it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Request {
    pub chat: String,
    pub message: String,
}

/// An agent that asks another chat for something.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Asker {
    pub chat: String,
    /// The message of its own chat that it does so for, which its reply answered as it asked. None where the
    /// version that wrote the request did not say.
    pub message: Option<String>,
}

impl Asker {
    /// The agent of a chat, as that is saved, in the reply of this run.
    pub fn of(chat: &Value, run: &str) -> Self {
        let reply = reply_in(chat, run).and_then(|reply| text(reply, "id"));
        Self::replying(chat, reply)
    }
    /// The same in the reply with this id.
    pub fn replying(chat: &Value, reply: Option<&str>) -> Self {
        let asked = reply.and_then(|reply| asked_before(list(chat, "messages"), Some(reply)));
        Self {
            chat: text(chat, "id").unwrap_or_default().into(),
            message: asked.and_then(|asked| text(asked, "id")).map(str::to_owned),
        }
    }
    /// The same of a chat by its id, with that message, or an empty name for none.
    pub fn named(chat: &str, message: &str) -> Self {
        Self {
            chat: chat.into(),
            message: (!message.is_empty()).then(|| message.to_owned()),
        }
    }
    /// That message, or an empty name for none.
    pub fn needed_for(&self) -> &str {
        self.message.as_deref().unwrap_or_default()
    }
}

/// The reply of a chat that runs or ran so.
pub(crate) fn reply_in<'a>(chat: &'a Value, run: &str) -> Option<&'a Value> {
    let mut messages = list(chat, "messages").iter().rev();
    messages.find(|own| !run.is_empty() && chat::assistant(own) && text(own, "runId") == Some(run))
}

/// The message of a chat with this id.
pub(crate) fn message_in<'a>(chat: &'a Value, id: &str) -> Option<&'a Value> {
    let mut messages = list(chat, "messages").iter().rev();
    messages.find(|own| !id.is_empty() && text(own, "id") == Some(id))
}

/// Whether a message brings its chat what came of something its own agent had asked others for, with which it
/// goes on: none of these asks it for anything, whoever wrote it.
pub(crate) fn brings(message: &Value) -> bool {
    message.get(GOES_ON_WITH).is_some() || message[ASKED_FOR] == true
}

/// The chat whose agent hears what comes of a reply that answers the message `asked`: none where that is for the
/// user. `chat` need hold no more than what started it.
pub(crate) fn works_for<'a>(chat: &'a Value, asked: &'a Value) -> Option<&'a str> {
    text(asked, ANSWER_TO).or_else(|| {
        let starter = starter_of(chat).filter(|_| !apart(chat) && !brings(asked))?;
        from_starter(asked, starter).then_some(starter)
    })
}

/// The message that a chat goes on with by this one of it, or this one itself.
pub(crate) fn first(message: &Value) -> Option<&str> {
    text(message, GOES_ON_WITH).or(text(message, "id"))
}

/// What an agent had asked for by a message of a chat, or by the one that chat goes on with there: none of a
/// message that is for the chat's user.
pub(crate) fn asked_by(chat: &Value, message: &Value) -> Option<Request> {
    works_for(chat, message)?;
    Some(Request {
        chat: text(chat, "id")?.into(),
        message: first(message)?.into(),
    })
}

/// The chats through whose agents a message of a chat came, or its last one where none is named: the one that wrote
/// it first, and each other after the one it had asked (`askedThrough` in src/lib/started-chats.ts). None of its
/// user's own. What a chat left running reports is part of what that was asked before.
pub(crate) fn through(chat: &Value, message: Option<&str>) -> Vec<String> {
    let messages = list(chat, "messages");
    let end = match message {
        Some(message) => {
            let at = messages
                .iter()
                .position(|own| text(own, "id") == Some(message));
            at.map_or(0, |at| at + 1)
        }
        None => messages.len(),
    };
    let before = messages[..end].iter().rev();
    let mut asked = before.filter(|own| asks(own) && own.get("fromWork").is_none());
    let Some(asked) = asked.next() else {
        return Vec::new();
    };
    // One that has a reply tried again says with what that goes on.
    let first = text(asked, GOES_ON_WITH).filter(|_| asked.get(ASKED_THROUGH).is_none());
    let first = first.and_then(|first| message_in(chat, first));
    came_through(first.unwrap_or(asked))
}
/// The same of a message by itself. One of a version that did not say so names who wrote it.
pub(crate) fn came_through(message: &Value) -> Vec<String> {
    if let Some(chats) = message.get(ASKED_THROUGH).and_then(Value::as_array) {
        return chats
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    let writers = list(message, "senders").iter().filter(|_| !brings(message));
    let writers = writers.filter(|sender| sender.get("result").is_none());
    let by_itself = message.get("fromChat").into_iter();
    let chats = writers
        .chain(by_itself)
        .filter_map(|own| text(own, "chatId"));
    chats.map(str::to_owned).collect()
}

/// What a message tells of itself without its words, for whoever has to know what a reply answers before its chat
/// has that.
pub(crate) fn without_words(chat: &Value, message: &Value) -> Value {
    let mut own = serde_json::Map::new();
    for name in [
        "id",
        "role",
        "senders",
        NEEDED_FOR,
        GOES_ON_WITH,
        ASKED_FOR,
        ASKED_THROUGH,
        "fromChat",
    ] {
        if let Some(value) = message.get(name) {
            own.insert(name.into(), value.clone());
        }
    }
    // Whoever reads it may not know what started its chat.
    if let Some(by) = works_for(chat, message) {
        own.insert(ANSWER_TO.into(), by.into());
    }
    Value::Object(own)
}

/// What an agent had asked for that the reply of this run works on: none where that is for the chat's user, nor of
/// a compaction the app runs while the chat is idle, which answers nobody.
pub(crate) fn request(chat: &Value, run: &str) -> Option<Request> {
    let reply = reply_in(chat, run).filter(|reply| reply["idleCompact"] != true)?;
    asked_by(
        chat,
        asked_before(list(chat, "messages"), text(reply, "id"))?,
    )
}

/// The replies of a chat, but for the compactions that the app runs while it is idle, which answer nobody.
pub(crate) fn replies(chat: &Value) -> impl DoubleEndedIterator<Item = &Value> {
    let messages = list(chat, "messages").iter();
    messages.filter(|own| is_reply(own))
}

/// The run of the reply a chat has at work, as it is saved: not of a compaction the app runs while the chat is
/// idle, which answers nobody.
pub(crate) fn running(chat: &Value) -> Option<&str> {
    let mut messages = list(chat, "messages").iter().rev();
    let reply = messages.find(|own| chat::running(own) && own["idleCompact"] != true)?;
    text(reply, "runId").filter(|run| !run.is_empty())
}

/// What the reply that a chat has at work does for an agent, if it does, with its run.
pub(crate) fn at_work(chat: &Value) -> Option<(Request, &str)> {
    let run = running(chat)?;
    Some((request(chat, run)?, run))
}

/// The agent that asked a chat for something by this message of it, and hears what comes of that, and whether it had
/// started that chat.
pub(crate) fn asker_by(chat: &Value, asked: &Value) -> Option<(Asker, bool)> {
    let needed_for = text(asked, NEEDED_FOR).unwrap_or_default();
    let by = Asker::named(works_for(chat, asked)?, needed_for);
    Some((by, asked.get(ANSWER_TO).is_none()))
}

/// What a reply of a chat does for another one's agent.
pub(crate) struct Work {
    pub run: String,
    pub request: Request,
    pub by: Asker,
    /// That agent had started the chat.
    pub started: bool,
}

/// What the reply of this run does for an agent.
pub(crate) fn work(chat: &Value, run: &str) -> Option<Work> {
    let request = request(chat, run)?;
    let (by, started) = asker_by(chat, message_in(chat, &request.message)?)?;
    Some(Work {
        run: run.into(),
        request,
        by,
        started,
    })
}

/// The same of each reply of a chat whose run is `wanted`, in their order. Its messages are gone through once, however
/// many of them came at a time.
pub(crate) fn works(chat: &Value, wanted: impl Fn(&str) -> bool) -> Vec<Work> {
    // The messages by which agents asked, by their ids: what a chat goes on with names one of them.
    let mut by_agents: HashMap<&str, &Value> = HashMap::new();
    let mut asked = None;
    let mut works = Vec::new();
    for own in list(chat, "messages") {
        if asks(own) {
            asked = Some(own).filter(|own| works_for(chat, own).is_some());
            if let Some((id, asked)) = text(own, "id").zip(asked) {
                by_agents.insert(id, asked);
            }
        } else if is_reply(own) {
            let run = text(own, "runId").filter(|run| wanted(run));
            let work = run.zip(asked).and_then(|(run, asked)| {
                let request = asked_by(chat, asked)?;
                let first = by_agents.get(request.message.as_str())?;
                let (by, started) = asker_by(chat, first)?;
                Some(Work {
                    run: run.into(),
                    request,
                    by,
                    started,
                })
            });
            works.extend(work);
        }
    }
    works
}

/// What a chat did with a request: its messages from the one that asked it, and from each with which it went on
/// with that, up to where anybody asks something else. What its user has a chat do that an agent started is for
/// that agent to hear as well, so there it is up to where an agent asks. None where its user took the request
/// back.
pub(crate) fn exchanges<'a>(chat: &'a Value, request: &str) -> Option<Vec<&'a [Value]>> {
    let messages = list(chat, "messages");
    let started = message_in(chat, request)?.get(ANSWER_TO).is_none();
    let ends = |own: &Value| asks(own) && (!started || works_for(chat, own).is_some());
    let is_its =
        |own: &Value| text(own, "id") == Some(request) || text(own, GOES_ON_WITH) == Some(request);
    let its = messages.iter().enumerate().filter(|(_, own)| is_its(own));
    let parts = its.map(|(at, _)| {
        let next = messages[at + 1..].iter().position(ends);
        &messages[at..next.map_or(messages.len(), |next| at + 1 + next)]
    });
    Some(parts.collect())
}

/// What of these parts of a chat their asker has yet to hear: each reply it was not `told` of, by its run, with what
/// that answers.
pub(crate) fn unheard<'a>(parts: &[&'a [Value]], told: &HashSet<String>) -> Vec<&'a [Value]> {
    let mut left = Vec::new();
    for &part in parts {
        // Where what is left begins, and what the next reply answers.
        let (mut from, mut asked) = (0, 0);
        let replies = part
            .iter()
            .enumerate()
            .filter(|(_, own)| chat::assistant(own));
        for (at, reply) in replies {
            if text(reply, "runId").is_some_and(|run| told.contains(run)) {
                left.push(&part[from..asked]);
                from = at + 1;
            }
            asked = at + 1;
        }
        left.push(&part[from..]);
    }
    left.retain(|part| !part.is_empty());
    left
}

/// What a chat wrote in these parts of it, and what its user wrote there in between.
pub(crate) fn written(parts: &[&[Value]]) -> String {
    let mut said = Vec::new();
    for messages in parts {
        let mut theirs = String::new();
        for message in *messages {
            let words = words(message);
            if text(message, "role") == Some("user") {
                let user = message.get("sentBy").is_none()
                    && message.get(GOES_ON_WITH).is_none()
                    && message.get(cut_off::MESSAGE).is_none()
                    && message.get("senders").is_none()
                    && message.get("fromChat").is_none()
                    && message.get("fromWork").is_none();
                theirs = if user { words } else { String::new() };
            } else if chat::assistant(message) && message["compact"] != true && !words.is_empty() {
                if theirs.is_empty() {
                    said.push(words);
                } else {
                    said.push(format!("The user then wrote there:\n\n{theirs}"));
                    said.push(format!("Its reply:\n\n{words}"));
                }
                theirs.clear();
            }
        }
    }
    said.join("\n\n")
}

/// What an agent that reads a chat is told that it wrote: for that agent since it last asked there, where it
/// started that chat, and else its latest reply.
pub(crate) fn last_written(chat: &Value, hearer: &str) -> String {
    let messages = list(chat, "messages");
    let by_it = |own: &&Value| asks(own) && !brings(own) && from_starter(own, hearer);
    let started = starter_of(chat) == Some(hearer);
    let asked = started
        .then(|| messages.iter().rev().find(by_it))
        .flatten()
        .and_then(first);
    if let Some(parts) = asked.and_then(|asked| exchanges(chat, asked)) {
        return written(&parts);
    }
    let last = messages.iter().rposition(is_reply);
    written(&[&messages[last.unwrap_or(messages.len())..]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(id: &str, more: Value) -> Value {
        let blocks = json!([{"type": "markdown", "text": id}]);
        let mut own = json!({"id": id, "role": "user", "blocks": blocks});
        own.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        own
    }
    /// What the agent of the chat `by` asks, whose answer goes back to it.
    fn asked(id: &str, by: &str) -> Value {
        message(
            id,
            json!({"senders": [{"chatId": by}], "answerTo": by, "neededFor": "u"}),
        )
    }
    fn reply(run: &str, words: &str) -> Value {
        json!({"id": format!("reply-{run}"), "role": "assistant", "status": "complete", "runId": run,
            "blocks": [{"type": "markdown", "text": words}]})
    }
    fn ids(parts: &[&[Value]]) -> Vec<Vec<String>> {
        let ids = |part: &&[Value]| {
            let ids = part.iter().filter_map(|own| text(own, "id"));
            ids.map(str::to_owned).collect()
        };
        parts.iter().map(ids).collect()
    }

    #[test]
    fn a_reply_works_on_what_the_message_before_it_asked() {
        let chat = json!({"id": "b", "messages": [
            message("mine", json!({})), reply("1", "One."),
            asked("theirs", "a"), reply("2", "Two."),
            message("on", json!({"answerTo": "a", "goesOnWith": "theirs"})),
            message("reset", json!({"sentBy": "limit"})), reply("3", "Three."),
        ]});
        let its = |run| request(&chat, run).map(|request| request.message);
        assert_eq!(its("1"), None);
        assert_eq!(its("2").as_deref(), Some("theirs"));
        assert_eq!(its("3").as_deref(), Some("theirs"));
        let by = |message| asker_by(&chat, message_in(&chat, message).unwrap());
        assert_eq!(by("theirs"), Some((Asker::named("a", "u"), false)));
        assert_eq!(by("mine"), None);
        assert_eq!(Asker::of(&chat, "3"), Asker::named("b", "on"));
        // One that its chat does not have yet works for the user there.
        assert_eq!((its("4"), Asker::of(&chat, "4").message), (None, None));
    }

    #[test]
    fn what_a_chat_did_with_a_request_ends_where_another_begins() {
        let chat = json!({"id": "b", "messages": [
            asked("one", "a"), reply("1", "First."),
            asked("two", "a"), reply("2", "Second."),
            message("on", json!({"answerTo": "a", "goesOnWith": "one"})), reply("3", "And this."),
            message("mine", json!({})), reply("4", "Mine."),
        ]});
        let one = exchanges(&chat, "one").unwrap();
        assert_eq!(ids(&one), [["one", "reply-1"], ["on", "reply-3"]]);
        assert_eq!(written(&one), "First.\n\nAnd this.");
        let left = |told: &[&str]| {
            let told = told.iter().map(|run| (*run).to_owned()).collect();
            written(&unheard(&one, &told))
        };
        assert_eq!(left(&["1"]), "And this.");
        // One that was told of may be gone since, as one that was tried again.
        assert_eq!(left(&["1", "gone"]), "And this.");
        assert_eq!(left(&["gone"]), written(&one));
        // Another computer's may come before one that was told of.
        assert_eq!(left(&["3"]), "First.");
        assert_eq!(left(&["1", "3"]), "");
        let two = exchanges(&chat, "two").unwrap();
        assert_eq!(ids(&two), [["two", "reply-2"]]);
        assert_eq!(exchanges(&chat, "gone"), None);
    }

    #[test]
    fn an_agent_hears_of_a_chat_it_started_what_the_user_had_that_do_as_well() {
        let chat = json!({"id": "b", "startedBy": {"chatId": "a"}, "messages": [
            message("one", json!({"senders": [{"chatId": "a"}]})), reply("1", "First."),
            message("mine", json!({})), reply("2", "Mine."),
            asked("theirs", "c"), reply("3", "For C."),
        ]});
        let one = exchanges(&chat, "one").unwrap();
        assert_eq!(ids(&one), [["one", "reply-1", "mine", "reply-2"]]);
        assert_eq!(
            written(&one),
            "First.\n\nThe user then wrote there:\n\nmine\n\nIts reply:\n\nMine."
        );
        assert_eq!(last_written(&chat, "a"), written(&one));
        assert_eq!(last_written(&chat, "d"), "For C.");
        let theirs = exchanges(&chat, "theirs").unwrap();
        assert_eq!(ids(&theirs), [["theirs", "reply-3"]]);
    }
}
