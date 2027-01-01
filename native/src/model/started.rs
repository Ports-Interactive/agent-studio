//! Chats agents start (src/lib/started-chats.ts): ordinary chats that name the chat whose agent
//! started them. The lists show them under that chat's row while they work, its Sub-chats list them
//! for good, and the two go to History and are deleted together. What one does for its starter is
//! that chat's news: its end alerts nobody, and it counts as a chat that waits for the user only
//! while it asks them something. An agent may also write to a chat it did not start, which stays the
//! user's, in its place: what it answers that agent is that agent's news as well.
use super::{Message, Row, Sender, Status, limits, settings::Head};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// The chat each of them was started by, those that stand apart or whose starter is gone left out,
/// in the order of the chats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Starters {
    by: HashMap<SharedString, SharedString>,
    order: Vec<SharedString>,
    /// The chats that started one, which few did.
    began: HashSet<SharedString>,
}

impl Starters {
    pub fn new<'a>(chats: impl Iterator<Item = &'a Head> + Clone) -> Self {
        let started: Vec<(&Head, &SharedString)> = chats
            .clone()
            .filter_map(|chat| Some((chat, starter(chat)?)))
            .filter(|(chat, by)| **by != chat.id)
            .collect();
        if started.is_empty() {
            return Self::default();
        }
        let known: HashSet<&str> = chats.map(|chat| chat.id.as_ref()).collect();
        let mut starters = Self::default();
        for (chat, by) in started {
            if known.contains(by.as_ref()) {
                starters.by.insert(chat.id.clone(), by.clone());
                starters.order.push(chat.id.clone());
                starters.began.insert(by.clone());
            }
        }
        starters
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// The chats above `id`, the one that started it first.
    pub fn above(&self, id: &str) -> Vec<&SharedString> {
        let mut above: Vec<&SharedString> = Vec::new();
        let mut at = self.by.get(id);
        while let Some(chat) = at.filter(|chat| *chat != id && !above.contains(chat)) {
            above.push(chat);
            at = self.by.get(chat);
        }
        above
    }

    /// How many chats `id` started itself.
    pub fn count(&self, id: &str) -> usize {
        self.by.values().filter(|by| **by == id).count()
    }

    /// The chats `id` started, and those they started.
    pub fn from(&self, id: &str) -> Vec<SharedString> {
        if !self.began.contains(id) {
            return Vec::new();
        }
        let below = |chat: &&SharedString| self.above(chat).iter().any(|above| *above == id);
        self.order.iter().filter(below).cloned().collect()
    }

    /// These chats and those their agents started, such as the chats of workflows and theirs.
    pub fn with_theirs(&self, mut ids: HashSet<SharedString>) -> HashSet<SharedString> {
        if ids.is_empty() {
            return ids;
        }
        let more: Vec<SharedString> = self
            .order
            .iter()
            .filter(|chat| {
                self.above(chat)
                    .into_iter()
                    .any(|above| ids.contains(above))
            })
            .cloned()
            .collect();
        ids.extend(more);
        ids
    }
}

/// The chat that started this one and goes on with it: none where it stands apart.
pub fn starter(chat: &Head) -> Option<&SharedString> {
    let by = chat.started_by.as_ref()?;
    (by.apart != Some(true)).then_some(&by.chat_id)
}

/// Where the lists show started chats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Under {
    /// The chats under each row, the oldest first.
    pub rows: HashMap<SharedString, Vec<SharedString>>,
    /// The row each of them lies under.
    pub hosts: HashMap<SharedString, SharedString>,
}

/// Puts each under the row of the chat it was started for, the topmost one `listed` (`startedRows`).
/// A chat in use while those above it are in History stands on its own, as does one that is `alone`,
/// such as a pinned one, and one none of whose starters is listed.
/// `row` names the chat whose row stands for another, such as a comparison's first run.
pub fn under<'a>(
    chats: impl Iterator<Item = &'a Head> + Clone,
    starters: &Starters,
    listed: impl Fn(&str) -> bool,
    alone: impl Fn(&str) -> bool,
    row: impl Fn(&SharedString) -> SharedString,
) -> Under {
    let mut under = Under::default();
    if starters.is_empty() {
        return under;
    }
    let archived: HashMap<&str, bool> = chats
        .clone()
        .map(|chat| (chat.id.as_ref(), chat.archived))
        .collect();
    let away = |id: &str| archived.get(id).copied().unwrap_or_default();
    let mut nested: Vec<&Head> = chats
        .filter(|chat| starters.by.contains_key(&chat.id) && !alone(&chat.id))
        .collect();
    nested.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    for chat in nested {
        let above = starters.above(&chat.id).into_iter().rev().map(&row);
        let host = above
            .into_iter()
            .find(|id| *id != chat.id && listed(id) && (!away(id) || chat.archived));
        if let Some(host) = host {
            under.hosts.insert(chat.id.clone(), host.clone());
            under.rows.entry(host).or_default().push(chat.id.clone());
        }
    }
    under
}

/// Who wrote a message to a chat, as far as tells whether that is asked for something by it.
#[derive(Clone, Copy)]
pub struct Writers<'a> {
    pub senders: &'a [Sender],
    /// It brings the chat what came of something its own agent had asked others for, with which that goes on: no
    /// such message asks it for anything, whoever wrote it (`brings` in src/lib/started-chats.ts).
    pub brings: bool,
}

impl Writers<'_> {
    /// Whether the agent of the chat `starter`, which started this one, asks it for something so (`fromStarter`).
    /// Versions 1.5.10 to 2.0.1 saved such a message with a result, as one that brings what a started chat came to
    /// has. It has none: a chat never started the one that started it.
    fn is_starter(self, starter: &str) -> bool {
        let mut senders = self.senders.iter();
        !self.brings && senders.any(|sender| sender.chat_id == starter)
    }
}

/// The same of the chat whose head this is, unless it stands apart from that one.
pub fn by_starter(chat: &Head, writers: Writers) -> bool {
    starter(chat).is_some_and(|starter| writers.is_starter(starter))
}

/// The chat whose agent hears what comes of a message of a chat (`worksForBy`): none where that is for its user.
fn hearer<'a>(chat: &'a Head, asked: &'a Message) -> Option<&'a SharedString> {
    let starter = || starter(chat).filter(|starter| asked.writers().is_starter(starter));
    asked.answer_to.as_ref().or_else(starter)
}

/// The chats whose ends `message` tells its chat's agent, none for what the chat `starter` asks, which
/// started its chat (`endedChats`).
pub fn ended(message: &Message, starter: Option<&str>) -> Vec<Sender> {
    if !wakes(message.writers(), starter) {
        return Vec::new();
    }
    let ended = message.senders.iter().filter(|it| it.result.is_some());
    ended.cloned().collect()
}

/// Whether a message of these wakes its chat's agent over what chats it had do something came to. One of the
/// chat `starter`, which started its own, may ask it for something.
pub fn wakes(writers: Writers, starter: Option<&str>) -> bool {
    let asks = starter.is_some_and(|starter| writers.is_starter(starter));
    !asks && writers.senders.iter().any(|sender| sender.result.is_some())
}

/// Whether a reply of a started chat works for the chat that started it: it answers a message that
/// chat's agent wrote, going on after a usage limit included (`worksForStarter`). Its end is that
/// chat's news, which nobody else is told. The latest one is meant where `reply` names none.
pub fn works_for_starter(chat: &Row, reply: Option<&str>) -> bool {
    let asked = starter(chat).zip(chat.asked_before(reply));
    asked.is_some_and(|(starter, asked)| hearer(chat, asked) == Some(starter))
}

/// Whether a reply answers an agent of another chat that wrote there because it needs that answer
/// (`answersAgent`): it leaves the chat as its user had it, with the mark of the reply before it. The next
/// one is meant where `reply` names none.
pub fn answers_agent(chat: &Row, reply: Option<&str>) -> bool {
    let asked = chat.asked_before(reply);
    asked.is_some_and(|asked| asked.answer_to.is_some())
}

/// What a message says by which a chat goes on with what its reply `reply` was at work on, as Retry has it do
/// (`goesOnFor`): the message that had asked for that, by which is known through whom it came, and the chat whose
/// agent hears of it, none where its user does.
pub fn goes_on_for(chat: &Row, reply: &str) -> Option<(SharedString, Option<SharedString>)> {
    let asked = chat.asked_before(Some(reply))?;
    let with = asked.goes_on_with.as_ref().unwrap_or(&asked.id);
    Some((with.clone(), hearer(chat, asked).cloned()))
}

/// Whether what the reply `run` of a chat, its latest or the last its user hears of, came to is another chat's
/// news, whose agent hears it (`worksForAgent`): that of the one that needs its answer, or that started this
/// chat and has it work.
pub fn works_for_agent(chat: &Row, run: &str) -> bool {
    let told = chat.told_reply().and_then(|reply| reply.run_id.as_deref());
    match told == Some(run) {
        true => chat.is_told_by_starter(),
        false => answers_agent(chat, None) || works_for_starter(chat, None),
    }
}

/// Whether a reply of a chat runs now, but for a compaction the app runs while it is idle (`atWork`).
pub fn at_work(chat: &Row) -> bool {
    let works = |reply: &Message| reply.is_reply() && reply.is_running() && !reply.idle_compact;
    chat.tail().any(works)
}

/// How a chat stands: at work, asking its user something, or its latest reply's end (`standing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Working,
    Asking,
    Idle,
    Complete,
    Error,
    Cancelled,
    Limited,
}

pub fn standing(chat: &Row) -> Standing {
    let mut running = chat
        .tail()
        .filter(|message| message.is_reply() && message.is_running())
        .peekable();
    if running.peek().is_some() {
        return if running.any(|reply| reply.awaits_answer()) {
            Standing::Asking
        } else {
            Standing::Working
        };
    }
    let Some(last) = chat.latest_reply() else {
        return Standing::Idle;
    };
    if limits::limited_reply(chat).is_some_and(|reply| reply.id == last.id) {
        return Standing::Limited;
    }
    match last.status {
        Status::Error => Standing::Error,
        Status::Cancelled => Standing::Cancelled,
        _ => Standing::Complete,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn chat(id: u8, more: Value) -> Row {
        let mut chat = json!({
            "id": id.to_string(), "title": format!("Chat {id}"),
            "createdAt": format!("2026-12-20T12:00:{id:02}.000Z"), "messages": [],
        });
        let more = more.as_object().cloned().unwrap();
        chat.as_object_mut().unwrap().extend(more);
        Row::read(serde_json::from_value(chat).unwrap())
    }

    fn started(id: u8, by: u8, more: Value) -> Row {
        let mut fields = json!({ "startedBy": { "chatId": by.to_string() } });
        let more = more.as_object().cloned().unwrap();
        fields.as_object_mut().unwrap().extend(more);
        chat(id, fields)
    }

    fn asked(by: u8) -> Value {
        json!({ "id": format!("asked-{by}"), "role": "user",
            "senders": [{ "chatId": by.to_string(), "name": "x" }] })
    }

    fn reply(id: &str, status: &str) -> Value {
        json!({ "id": id, "role": "assistant", "status": status, "runId": id })
    }

    fn places(chats: &[Row], listed: impl Fn(&str) -> bool, alone: &[&str]) -> Vec<String> {
        let heads = chats.iter().map(|chat| &**chat.head());
        let starters = Starters::new(heads.clone());
        let under = under(
            heads,
            &starters,
            listed,
            |id| alone.contains(&id),
            Clone::clone,
        );
        let mut rows: Vec<String> = under
            .rows
            .iter()
            .map(|(host, chats)| format!("{host}: {}", chats.join(" ")))
            .collect();
        rows.sort();
        rows
    }

    #[test]
    fn started_chats_lie_under_the_chat_they_were_started_for() {
        let no = json!({});
        let chats = [
            started(4, 1, no.clone()),
            started(3, 2, no.clone()),
            started(2, 1, no.clone()),
            chat(1, no.clone()),
            chat(5, no.clone()),
        ];
        // Oldest first, a chat a started one started included.
        assert_eq!(places(&chats, |_| true, &[]), ["1: 2 3 4"]);
        let starters = Starters::new(chats.iter().map(|chat| &**chat.head()));
        assert_eq!(starters.from("1"), ["4", "3", "2"]);
        assert_eq!(starters.from("2"), ["3"]);
        let workflow = HashSet::from(["1".into()]);
        assert_eq!(starters.with_theirs(workflow).len(), 4);
        assert!(starters.with_theirs(HashSet::new()).is_empty());
        // One whose chat is not listed stands by itself, with what it started.
        assert_eq!(places(&chats, |id| id == "2", &[]), ["2: 3"]);
        // What a pinned one started stays with the chat above them all.
        assert_eq!(places(&chats, |_| true, &["2"]), ["1: 3 4"]);
    }

    #[test]
    fn one_that_stands_apart_or_whose_starter_is_gone_has_a_row_of_its_own() {
        let apart = json!({ "startedBy": { "chatId": "1", "apart": true } });
        let chats = [chat(1, json!({})), chat(2, apart), started(3, 9, json!({}))];
        assert!(places(&chats, |_| true, &[]).is_empty());
        // Copies that name each other never loop.
        let looped = [started(1, 2, json!({})), started(2, 1, json!({}))];
        places(&looped, |_| true, &[]);
    }

    #[test]
    fn one_put_away_stays_with_its_chat_and_one_in_use_leaves_history() {
        let away = json!({ "archived": true });
        let none = json!({});
        let first = [chat(1, none.clone()), started(2, 1, away.clone())];
        assert_eq!(places(&first, |_| true, &[]), ["1: 2"]);
        let both = [chat(1, away.clone()), started(2, 1, away.clone())];
        assert_eq!(places(&both, |_| true, &[]), ["1: 2"]);
        let used = [chat(1, away.clone()), started(2, 1, none.clone())];
        assert!(places(&used, |_| true, &[]).is_empty());
        // One in use whose nearest chat is in History lies under the next one in use.
        let nested = [
            chat(1, none.clone()),
            started(2, 1, away),
            started(3, 2, none),
        ];
        assert_eq!(places(&nested, |_| true, &[]), ["1: 2 3"]);
    }

    #[test]
    fn a_comparison_s_row_holds_what_its_runs_started() {
        let no = json!({});
        let chats = [chat(1, no.clone()), chat(2, no.clone()), started(3, 2, no)];
        let heads = chats.iter().map(|chat| &**chat.head());
        let starters = Starters::new(heads.clone());
        let lead = |id: &SharedString| if id == "2" { "1".into() } else { id.clone() };
        let under = under(heads, &starters, |id| id != "2", |_| false, lead);
        assert_eq!(under.hosts["3"], "1");
    }

    #[test]
    fn a_reply_works_for_the_starter_whose_message_it_answers() {
        let work = |messages: Value| started(2, 1, json!({ "messages": messages }));
        assert!(works_for_starter(
            &work(json!([asked(1), reply("a", "complete")])),
            None
        ));
        // It went on by itself once its usage limit reset.
        let limit = json!({ "id": "l", "role": "user", "sentBy": "limit" });
        let went = json!([asked(1), reply("a", "error"), limit, reply("b", "running")]);
        assert!(works_for_starter(&work(went), Some("b")));
        // The user wrote in it: that reply is theirs, the one before was not.
        let mine = json!({ "id": "u", "role": "user" });
        let theirs = work(json!([asked(1), reply("a", "complete"), mine]));
        assert!(!works_for_starter(&theirs, None));
        assert!(works_for_starter(&theirs, Some("a")));
        // Results a chat it started brought it are no words of its own starter.
        let back = json!({ "id": "r", "role": "user",
            "senders": [{ "chatId": "3", "name": "x", "result": "complete" }] });
        assert!(!works_for_starter(
            &work(json!([asked(1), reply("a", "complete"), back])),
            None
        ));
        // Versions 1.5.10 to 2.0.1 saved a result with the starter's own words.
        let mut saved = asked(1);
        saved["senders"][0]["result"] = "complete".into();
        assert!(works_for_starter(
            &work(json!([saved, reply("a", "complete")])),
            None
        ));
        let read =
            |message: &Value| -> Message { serde_json::from_value(message.clone()).unwrap() };
        assert!(ended(&read(&saved), Some("1")).is_empty());
        assert_eq!(ended(&read(&back), Some("1")).len(), 1);
        assert_eq!(ended(&read(&back), None).len(), 1);
        let mut apart = json!({ "startedBy": { "chatId": "1", "apart": true } });
        apart["messages"] = json!([asked(1), reply("a", "complete")]);
        assert!(!works_for_starter(&chat(2, apart), None));
    }

    /// What the chat that started it came to, or wrote back, is for whom this one had asked it.
    #[test]
    fn what_its_starter_brought_a_chat_is_for_whom_that_one_asked_it() {
        let work = |messages: Value| started(2, 1, json!({ "messages": messages }));
        let read =
            |message: &Value| -> Message { serde_json::from_value(message.clone()).unwrap() };
        let mine = json!({ "id": "u", "role": "user" });
        let mut came = asked(1);
        came["senders"][0]["result"] = "complete".into();
        came["goesOnWith"] = "u".into();
        let mut back = asked(1);
        back["askedFor"] = true.into();
        for brought in [&came, &back] {
            let row = work(json!([
                asked(1),
                reply("a", "complete"),
                mine,
                reply("b", "complete"),
                brought,
                reply("c", "running")
            ]));
            assert!(!works_for_starter(&row, None));
            assert!(!works_for_agent(&row, "c"));
            let (_, by) = goes_on_for(&row, "c").unwrap();
            assert_eq!(by, None);
        }
        assert_eq!(ended(&read(&came), Some("1")).len(), 1);
        assert!(ended(&read(&back), Some("1")).is_empty());
        // Where that had asked it for this in the first place, it goes on for that one.
        came["answerTo"] = "1".into();
        came["goesOnWith"] = "asked-1".into();
        let row = work(json!([
            asked(1),
            reply("a", "complete"),
            came,
            reply("b", "running")
        ]));
        assert!(works_for_starter(&row, None));
        let on = goes_on_for(&row, "b");
        assert_eq!(on, Some(("asked-1".into(), Some("1".into()))));
    }

    #[test]
    fn a_chat_works_while_a_reply_of_it_runs() {
        let of = |messages: Value| at_work(&chat(1, json!({ "messages": messages })));
        assert!(of(json!([reply("a", "running")])));
        assert!(!of(json!([reply("a", "complete")])));
        assert!(!of(json!([])));
        // The app compacts it while it is idle.
        let mut compacts = reply("b", "running");
        compacts["idleCompact"] = true.into();
        assert!(!of(json!([reply("a", "complete"), compacts])));
    }

    #[test]
    fn a_chat_stands_as_its_latest_reply_left_it() {
        let of = |messages: Value| standing(&chat(1, json!({ "messages": messages })));
        assert_eq!(of(json!([])), Standing::Idle);
        assert_eq!(of(json!([reply("a", "running")])), Standing::Working);
        let mut asking = reply("a", "running");
        asking["questions"] = json!([{ "id": "q", "revision": 1, "status": "pending",
            "questions": [] }]);
        assert_eq!(of(json!([asking])), Standing::Asking);
        assert_eq!(of(json!([reply("a", "error")])), Standing::Error);
        let mut limited = reply("a", "error");
        limited["usageLimit"] = json!({ "revision": 1, "text": "Limit." });
        assert_eq!(of(json!([limited])), Standing::Limited);
        // One the user wrote after since only failed.
        let mine = json!({ "id": "u", "role": "user" });
        assert_eq!(of(json!([limited, mine])), Standing::Error);
        assert_eq!(of(json!([reply("a", "cancelled")])), Standing::Cancelled);
        assert_eq!(of(json!([reply("a", "complete")])), Standing::Complete);
    }
}
