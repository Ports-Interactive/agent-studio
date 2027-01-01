//! Chats whose reply finished while their reader looked elsewhere, or whose agent told them
//! something meanwhile (src/lib/finished-chats.ts, chat-finishes.ts): their rows keep a blue disc
//! until they are opened. Reading belongs to the window that did it: marks are never saved,
//! exported or synced, and live as long as the app.
use crate::{
    format::{self, Millis},
    model::{Message, Row, Status},
};
use agent_studio_core::relay_sync::chats::{COPIED, INTERRUPTED};
use gpui_kit::SharedString;
use std::collections::HashMap;

/// The error of a reply its computer found it runs no longer.
const ABANDONED: &str = "This response is no longer running.";
/// How far another computer's clock may be behind this one's.
const SKEW: Millis = 60_000;

/// Where the latest reply of a chat stands for an app that tells its reader when chats finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Runs,
    /// It completed, but a Monitor keeps its chat at work.
    Held,
    /// It finished the chat in this session.
    Finished,
    /// It had ended before this app met it, which is no news.
    Known,
}

impl State {
    /// Whether more comes of the reply: its end, or that of what keeps its chat at work.
    fn goes_on(self) -> bool {
        matches!(self, Self::Runs | Self::Held)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub state: State,
    archived: bool,
    updated_at: SharedString,
}

impl Standing {
    fn of(state: State, chat: &Row) -> Self {
        Self {
            state,
            archived: chat.archived,
            updated_at: chat.updated_at.clone(),
        }
    }
}

/// Whether a reply first met now began in the session that started at `started`.
pub fn began_since(reply: &Message, started: Millis, now: Millis) -> bool {
    let created = format::parse(&reply.created_at);
    created.is_some_and(|created| created >= started - SKEW && created <= now)
}

/// Whether nothing more comes of a reply by what this app holds of it.
fn has_ended(reply: &Message) -> bool {
    // A reply restored as interrupted may still run on another computer, whose copy replaces it,
    // so it has not finished until a reply says so. One that ended without its run, in a conflict
    // copy or found abandoned, is no news either, nor one its agent ended since the computer restarts.
    let no_end = [INTERRUPTED, COPIED, ABANDONED];
    let error = reply.error.as_deref();
    let ended = !reply.is_running() && reply.cut_off().is_none();
    ended && error.is_none_or(|error| !no_end.contains(&error))
}

/// The reply's standing after another look at its chat, and whether it finishes the chat now
/// (`followReply`). `monitored` says whether Monitors keep the chat at work, and `fresh` whether a
/// reply not met before is news.
pub fn follow(
    last: Option<&Standing>,
    chat: &Row,
    reply: &Message,
    monitored: bool,
    fresh: bool,
) -> (Standing, bool) {
    let stands = |state: State| Standing::of(state, chat);
    let was = last.map(|last| last.state);
    if was == Some(State::Finished) {
        return (stands(State::Finished), false);
    }
    if !has_ended(reply) {
        let known = was == Some(State::Known);
        let state = if known { State::Known } else { State::Runs };
        return (stands(state), false);
    }
    // Only a completed reply hands its chat over to a Monitor.
    if reply.status == Status::Complete {
        // Its reader ended the Monitor with the chat: that is no end to tell. A start of the app
        // moves every chat to History too, and leaves the time of its last use as it was.
        let put_away = last.is_some_and(|last| {
            last.state == State::Held
                && chat.archived
                && !last.archived
                && chat.updated_at != last.updated_at
        });
        if put_away {
            return (stands(State::Finished), false);
        }
        if monitored {
            return (stands(State::Held), false);
        }
    }
    if was == Some(State::Known) || (was.is_none() && !fresh) {
        (stands(State::Known), false)
    } else {
        (stands(State::Finished), true)
    }
}

/// Where a run stood at the last look, and how many messages it had sent by then.
#[derive(Clone, Debug)]
struct Seen {
    run: SharedString,
    standing: Standing,
    sent: usize,
    /// Its end was on screen since, before a look told what came of it.
    read: bool,
}

/// The run each chat has not been read since it finished, or told its reader something.
#[derive(Clone, Debug, Default)]
pub struct Finished {
    /// The first look is a baseline: what ended before it is never marked.
    ready: bool,
    started: Millis,
    /// Where each run of a chat stood at the last look, those a later reply followed included, since
    /// a rewind brings them back.
    runs: HashMap<SharedString, Vec<Seen>>,
    marks: HashMap<SharedString, SharedString>,
}

impl Finished {
    pub fn new(started: Millis) -> Self {
        Self {
            started,
            ..Self::default()
        }
    }

    pub fn is_marked(&self, chat: &str) -> bool {
        self.marks.contains_key(chat)
    }

    /// Has `chat` finished while its reader looked elsewhere, for pictures and tests.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn mark(&mut self, chat: SharedString) {
        self.marks.insert(chat.clone(), chat);
    }

    /// The chat `chat` is on screen, or was until now: what it holds is read. Answers whether it was marked.
    pub fn read(&mut self, chat: &Row, now: Millis) -> bool {
        // Its end is no news once that is told, though it is not on screen any more by then. That of a Monitor
        // which keeps it at work comes later.
        if let Some((run, State::Runs)) = self.due(chat, now) {
            let seen = self.runs.entry(chat.id.clone()).or_default();
            match seen.iter_mut().find(|seen| seen.run == run) {
                Some(seen) => seen.read = true,
                // It began and ended since the last look.
                None => seen.push(Seen {
                    run,
                    standing: Standing::of(State::Runs, chat),
                    sent: 0,
                    read: true,
                }),
            }
        }
        self.marks.remove(&chat.id).is_some()
    }

    /// Whether the last reply of `chat` ended and no look has told yet what came of that, as while its computer
    /// has yet to say whether a Monitor goes on there: until then it is neither news nor read.
    pub fn is_due(&self, chat: &Row, now: Millis) -> bool {
        self.due(chat, now).is_some()
    }

    /// The run of that reply, and where it stood at the last look.
    fn due(&self, chat: &Row, now: Millis) -> Option<(SharedString, State)> {
        let reply = chat.told_reply().filter(|reply| has_ended(reply))?;
        let run = reply.run_id.clone()?;
        let mut seen = self.runs.get(&chat.id).into_iter().flatten();
        let stood = match seen.find(|seen| seen.run == run) {
            Some(seen) => seen.standing.state,
            None if self.ready && began_since(reply, self.started, now) => State::Runs,
            None => State::Known,
        };
        stood.goes_on().then_some((run, stood))
    }

    /// Looks at these chats: at first every one, and then those that changed. `is_open` says which are on
    /// screen, where they are read as they stand, and `monitored` whether Monitors keep a chat at
    /// work, or nothing while its computer has yet to say. Answers whether a mark came or went, or one was due
    /// and is no more, by which its light is another whether that is news or not.
    pub fn look<'a>(
        &mut self,
        chats: impl Iterator<Item = &'a Row>,
        is_open: impl Fn(&str) -> bool,
        monitored: impl Fn(&str) -> Option<bool>,
        now: Millis,
    ) -> bool {
        let mut changed = false;
        for chat in chats {
            // What it answered another chat's agent since leaves it with the mark it had, as a compaction
            // does that ran while the chat was idle.
            let reply = chat.told_reply();
            let run = reply.and_then(|reply| reply.run_id.as_ref());
            let Some(held) = monitored(&chat.id) else {
                continue;
            };
            // Only a mark for the reply a reader would meet now survives.
            let marked = self.marks.get(&chat.id);
            let mut unread = run.filter(|run| marked == Some(*run));
            if let (Some(reply), Some(run)) = (reply, run) {
                let seen = self.runs.entry(chat.id.clone()).or_default();
                let last = seen.iter().position(|seen| seen.run == *run);
                let fresh = self.ready && began_since(reply, self.started, now);
                let before = last.map(|at| &seen[at].standing);
                let (standing, finishes) = follow(before, chat, reply, held, fresh);
                let sent = reply.interim.len();
                let heard = match last {
                    Some(at) => seen[at].sent,
                    None if fresh => 0,
                    None => sent,
                };
                let told = standing.state == State::Runs && sent > heard;
                let stood = before.map(|before| before.state);
                let was_due = stood.map_or(fresh, State::goes_on) && has_ended(reply);
                changed |= was_due && !standing.state.goes_on();
                let was_read = last.is_some_and(|at| seen[at].read);
                if (finishes || told) && !was_read && !is_open(&chat.id) {
                    unread = Some(run);
                }
                let run = run.clone();
                let now = Seen {
                    run,
                    // Until that is told.
                    read: was_read && standing.state == State::Runs,
                    standing,
                    sent,
                };
                match last {
                    Some(at) => seen[at] = now,
                    None => seen.push(now),
                }
            }
            if unread != marked {
                changed = true;
                match unread.cloned() {
                    Some(run) => self.marks.insert(chat.id.clone(), run),
                    None => self.marks.remove(&chat.id),
                };
            }
        }
        self.ready = true;
        changed
    }

    /// Forgets the chats this device no longer holds, which take their marks along. Answers whether
    /// one had one.
    pub fn keep(&mut self, held: impl Fn(&str) -> bool) -> bool {
        let before = self.marks.len();
        self.marks.retain(|chat, _| held(chat));
        self.runs.retain(|chat, _| held(chat));
        self.marks.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const TIME: Millis = 1_790_000_000_000;

    /// A chat whose reply can change between two looks.
    #[derive(Clone)]
    struct Given {
        id: &'static str,
        archived: bool,
        updated_at: &'static str,
        replies: Vec<Value>,
    }

    fn chat(id: &'static str, status: &str, created: Millis) -> Given {
        Given {
            id,
            archived: false,
            updated_at: "first",
            replies: vec![reply(&format!("run-{id}"), status, created)],
        }
    }

    fn reply(run: &str, status: &str, created: Millis) -> Value {
        json!({ "id": run, "role": "assistant", "runId": run, "status": status,
            "createdAt": format::iso(created) })
    }

    impl Given {
        fn set(&mut self, field: &str, value: Value) {
            self.replies.last_mut().unwrap()[field] = value;
        }

        fn row(&self) -> Row {
            let chat = json!({ "id": self.id, "archived": self.archived,
                "updatedAt": self.updated_at, "messages": self.replies });
            Row::read(serde_json::from_value(chat).unwrap())
        }
    }

    struct Reader {
        finished: Finished,
        now: Millis,
        monitored: Option<bool>,
        /// Whether the last look answered that something is to be drawn anew.
        changed: bool,
    }

    impl Reader {
        fn new() -> Self {
            Self {
                finished: Finished::new(TIME),
                now: TIME,
                monitored: Some(false),
                changed: false,
            }
        }

        /// The chat is opened, and answers whether it was marked.
        fn read(&mut self, chat: &Given) -> bool {
            self.finished.read(&chat.row(), self.now)
        }

        fn look(&mut self, chats: &[&Given], open: Option<&str>) -> Vec<String> {
            let rows: Vec<Row> = chats.iter().map(|chat| chat.row()).collect();
            let monitored = self.monitored;
            self.changed =
                self.finished
                    .look(rows.iter(), |id| open == Some(id), |_| monitored, self.now);
            self.finished
                .keep(|chat| rows.iter().any(|row| row.id == chat));
            let mut marks: Vec<String> = self
                .finished
                .marks
                .keys()
                .map(|id| id.to_string())
                .collect();
            marks.sort();
            marks
        }
    }

    #[test]
    fn what_ended_before_this_session_is_never_marked() {
        let mut reader = Reader::new();
        let mut old = chat("old", "complete", TIME - 1000);
        assert!(reader.look(&[&old], None).is_empty());
        old.archived = true;
        let imported = chat("imported", "complete", TIME - 86_400_000);
        assert!(reader.look(&[&old, &imported], None).is_empty());
    }

    #[test]
    fn a_finished_chat_is_marked_until_it_is_opened() {
        let mut reader = Reader::new();
        let mut chats = ["a", "b", "c"].map(|id| chat(id, "running", TIME));
        let all = |chats: &[Given; 3]| chats.clone();
        let look = |reader: &mut Reader, chats: &[Given; 3], open| {
            let chats = all(chats);
            reader.look(&[&chats[0], &chats[1], &chats[2]], open)
        };
        assert!(look(&mut reader, &chats, None).is_empty());
        for (chat, status) in chats.iter_mut().zip(["complete", "error", "cancelled"]) {
            chat.set("status", status.into());
        }
        // The chat on screen is read where it stands.
        assert_eq!(look(&mut reader, &chats, Some("c")), ["a", "b"]);
        assert_eq!(look(&mut reader, &chats, None), ["a", "b"]);
        assert!(reader.read(&chats[0]) && !reader.read(&chats[0]));
        assert_eq!(look(&mut reader, &chats, None), ["b"]);
    }

    #[test]
    fn a_mark_goes_with_its_reply() {
        let mut reader = Reader::new();
        let mut talk = chat("a", "running", TIME);
        reader.look(&[&talk], None);
        talk.set("status", "complete".into());
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        // A reply running again in that chat shows its elapsed time instead of a stale dot.
        talk.replies.push(reply("later", "running", TIME));
        assert!(reader.look(&[&talk], None).is_empty());
        talk.set("status", "complete".into());
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        // A rewind that removes the reply, and a deleted chat, take the mark with them.
        talk.replies.pop();
        assert!(reader.look(&[&talk], None).is_empty());
        talk.replies.push(reply("last", "complete", TIME));
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        assert!(reader.look(&[], None).is_empty());
    }

    #[test]
    fn what_a_chat_answers_another_s_agent_leaves_it_as_it_was() {
        let mut reader = Reader::new();
        let mut chats = ["read", "unread"].map(|id| chat(id, "running", TIME));
        let look = |reader: &mut Reader, chats: &[Given; 2], open| {
            reader.look(&[&chats[0], &chats[1]], open)
        };
        look(&mut reader, &chats, None);
        for chat in &mut chats {
            chat.set("status", "complete".into());
        }
        assert_eq!(look(&mut reader, &chats, Some("read")), ["unread"]);
        let asked = json!({ "id": "asked", "role": "user", "answerTo": "asker",
            "senders": [{ "chatId": "asker", "name": "Asker" }] });
        for chat in &mut chats {
            let answer = reply(&format!("answer-{}", chat.id), "running", TIME);
            chat.replies.extend([asked.clone(), answer]);
        }
        assert_eq!(look(&mut reader, &chats, None), ["unread"]);
        for chat in &mut chats {
            chat.set("status", "complete".into());
        }
        assert_eq!(look(&mut reader, &chats, None), ["unread"]);
        assert!(!reader.changed);
        for chat in &chats {
            assert!(!reader.finished.is_due(&chat.row(), TIME));
        }
        // What its user is told next is news again, and opening the chat reads it.
        let user = json!({ "id": "mine", "role": "user" });
        chats[0]
            .replies
            .extend([user, reply("next", "running", TIME)]);
        assert_eq!(look(&mut reader, &chats, None), ["unread"]);
        chats[0].set("status", "complete".into());
        assert_eq!(look(&mut reader, &chats, None), ["read", "unread"]);
        assert!(reader.read(&chats[1]));
        assert_eq!(look(&mut reader, &chats, None), ["read"]);
    }

    #[test]
    fn the_end_its_user_waited_for_is_told_though_an_agent_asked_at_once() {
        let mut reader = Reader::new();
        let mut talk = chat("a", "running", TIME);
        assert!(reader.look(&[&talk], None).is_empty());
        talk.set("status", "complete".into());
        assert!(reader.finished.is_due(&talk.row(), TIME));
        let asked = json!({ "id": "asked", "role": "user", "answerTo": "asker",
            "senders": [{ "chatId": "asker", "name": "Asker" }] });
        talk.replies
            .extend([asked, reply("answer", "running", TIME)]);
        assert!(reader.finished.is_due(&talk.row(), TIME));
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        // However that comes out.
        talk.set("status", "error".into());
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        assert!(!reader.changed && reader.read(&talk));
    }

    #[test]
    fn a_reply_that_came_and_went_between_two_looks_is_news() {
        let mut reader = Reader::new();
        reader.look(&[], None);
        reader.now += 1000;
        let quick = chat("quick", "complete", TIME + 500);
        let stale = chat("stale", "complete", TIME - 600_000);
        assert_eq!(reader.look(&[&quick, &stale], None), ["quick"]);
    }

    #[test]
    fn what_an_agent_tells_meanwhile_marks_its_chat() {
        let told = |count: usize| -> Value {
            (0..count)
                .map(|at| json!({ "id": at.to_string() }))
                .collect()
        };
        let mut reader = Reader::new();
        let mut talk = chat("a", "running", TIME);
        let mut restored = chat("restored", "running", TIME - 3_600_000);
        restored.set("interim", told(1));
        // What was told before the app started is no news.
        assert!(reader.look(&[&talk, &restored], None).is_empty());
        talk.set("interim", told(1));
        assert_eq!(reader.look(&[&talk, &restored], None), ["a"]);
        reader.read(&talk);
        assert!(reader.look(&[&talk, &restored], None).is_empty());
        // Told something on screen, and elsewhere.
        talk.set("interim", told(2));
        assert!(reader.look(&[&talk, &restored], Some("a")).is_empty());
        assert!(reader.look(&[&talk, &restored], None).is_empty());
        restored.set("interim", told(2));
        assert_eq!(reader.look(&[&talk, &restored], None), ["restored"]);
        // Its end is news of its own.
        talk.set("status", "complete".into());
        assert_eq!(reader.look(&[&talk, &restored], None), ["a", "restored"]);
        // One another computer runs that this app first meets with its message.
        let mut synced = chat("synced", "running", TIME);
        synced.set("interim", told(1));
        assert_eq!(reader.look(&[&synced], None), ["synced"]);
    }

    #[test]
    fn an_interrupted_reply_is_marked_once_another_computer_finishes_it() {
        let mut reader = Reader::new();
        let mut talk = chat("a", "cancelled", TIME - 30_000);
        talk.set("error", INTERRUPTED.into());
        assert!(reader.look(&[&talk], None).is_empty());
        talk.set("status", "running".into());
        talk.set("error", Value::Null);
        assert!(reader.look(&[&talk], None).is_empty());
        talk.set("status", "complete".into());
        assert_eq!(reader.look(&[&talk], None), ["a"]);
    }

    #[test]
    fn a_chat_its_monitors_keep_at_work_is_marked_once_they_end() {
        let watched = || {
            let mut reader = Reader::new();
            reader.monitored = Some(true);
            let mut talk = chat("a", "running", TIME);
            reader.look(&[&talk], None);
            talk.set("status", "complete".into());
            assert!(reader.look(&[&talk], None).is_empty());
            (reader, talk)
        };
        let (mut reader, talk) = watched();
        // Reading the reply is not reading the chat's end, which comes later.
        assert!(reader.look(&[&talk], Some("a")).is_empty());
        reader.monitored = Some(false);
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        // Once marked, a Monitor its agent arms later takes nothing back.
        reader.monitored = Some(true);
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        // Moving it to History ends them, which is no news; a start of the app is.
        for (updated_at, marks) in [("later", 0), ("first", 1)] {
            let (mut reader, mut talk) = watched();
            talk.archived = true;
            talk.updated_at = updated_at;
            assert!(reader.look(&[&talk], None).is_empty());
            reader.monitored = Some(false);
            assert_eq!(reader.look(&[&talk], None).len(), marks);
        }
        // One that was stopped or failed is marked at once.
        for status in ["cancelled", "error"] {
            let mut reader = Reader::new();
            reader.monitored = Some(true);
            let mut talk = chat("a", "running", TIME);
            reader.look(&[&talk], None);
            talk.set("status", status.into());
            assert_eq!(reader.look(&[&talk], None), ["a"]);
        }
    }

    #[test]
    fn a_chat_is_judged_once_its_computer_has_said() {
        let mut reader = Reader::new();
        let mut talk = chat("a", "running", TIME);
        reader.look(&[&talk], None);
        talk.set("status", "complete".into());
        reader.monitored = None;
        assert!(reader.look(&[&talk], None).is_empty());
        reader.monitored = Some(false);
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        reader.monitored = None;
        assert_eq!(reader.look(&[&talk], None), ["a"]);
    }

    /// Whoever saw its end on screen before a look told what came of it hears of no news later, unless a Monitor
    /// went on: that it ended is news then.
    #[test]
    fn what_was_seen_before_it_was_told_is_no_news() {
        for goes_on in [false, true] {
            let mut reader = Reader::new();
            let mut talk = chat("a", "running", TIME);
            reader.look(&[&talk], None);
            reader.read(&talk);
            talk.set("status", "complete".into());
            reader.monitored = None;
            reader.look(&[&talk], None);
            assert!(!reader.read(&talk), "there is no mark yet");
            if goes_on {
                reader.monitored = Some(true);
                assert!(reader.look(&[&talk], None).is_empty());
                reader.read(&talk);
            }
            reader.monitored = Some(false);
            assert_eq!(reader.look(&[&talk], None).len(), usize::from(goes_on));
            // The next one is news whatever was seen of this.
            talk.replies.push(reply("next", "running", TIME));
            reader.look(&[&talk], None);
            talk.set("status", "complete".into());
            assert_eq!(reader.look(&[&talk], None), ["a"]);
        }
    }

    /// That one was read is remembered of that one alone: another that ran before it was judged is news as it ends,
    /// and a rewind which brings the first back brings no news.
    #[test]
    fn what_was_read_is_no_news_after_a_rewind() {
        let mut reader = Reader::new();
        let mut talk = chat("a", "running", TIME);
        reader.look(&[&talk], None);
        talk.set("status", "complete".into());
        reader.monitored = None;
        reader.look(&[&talk], None);
        reader.read(&talk);
        let first = talk.clone();
        talk.replies.push(reply("next", "running", TIME));
        reader.monitored = Some(false);
        assert!(reader.look(&[&talk], None).is_empty());
        talk.set("status", "complete".into());
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        assert!(reader.look(&[&first], None).is_empty());
        // One that began and ended between two looks, and was read.
        let quick = chat("quick", "complete", TIME);
        assert!(!reader.read(&quick));
        assert!(reader.look(&[&first, &quick], None).is_empty());
    }

    /// A chat that was due is drawn anew once it is not, though no mark came: on screen, and marked before.
    #[test]
    fn a_look_says_that_one_is_due_no_more() {
        for open in [Some("a"), None] {
            let mut reader = Reader::new();
            let mut talk = chat("a", "running", TIME);
            reader.look(&[&talk], open);
            assert!(!reader.changed);
            talk.set("interim", json!([{ "id": "0" }]));
            reader.look(&[&talk], open);
            assert_eq!(
                reader.changed,
                open.is_none(),
                "it told something meanwhile"
            );
            talk.set("status", "complete".into());
            reader.look(&[&talk], open);
            assert!(reader.changed, "its light is another");
            reader.look(&[&talk], open);
            assert!(!reader.changed);
        }
    }

    /// Between its end and the look that tells what came of it a chat is due, and at no other time: else it would
    /// be told of as read for a moment, or work for good.
    #[test]
    fn a_chat_is_due_until_what_came_of_it_is_told() {
        let mut reader = Reader::new();
        let old = chat("old", "complete", TIME - 1000);
        let is_due =
            |reader: &Reader, chat: &Given| reader.finished.is_due(&chat.row(), reader.now);
        assert!(!is_due(&reader, &old), "nothing was looked at yet");
        let mut talk = chat("a", "running", TIME);
        reader.look(&[&talk, &old], None);
        assert!(!is_due(&reader, &talk) && !is_due(&reader, &old));
        for status in ["complete", "error", "cancelled"] {
            talk.set("status", status.into());
            assert!(is_due(&reader, &talk), "{status}");
        }
        // Its computer has yet to say, and then that a Monitor goes on, and that it ended.
        reader.monitored = None;
        talk.set("status", "complete".into());
        reader.look(&[&talk], None);
        assert!(is_due(&reader, &talk));
        reader.monitored = Some(true);
        reader.look(&[&talk], None);
        assert!(is_due(&reader, &talk), "it goes on by its Monitor");
        reader.monitored = Some(false);
        assert_eq!(reader.look(&[&talk], None), ["a"]);
        assert!(!is_due(&reader, &talk), "it is news");
        reader.read(&talk);
        assert!(!is_due(&reader, &talk), "it was read");
        // Whether it was on screen or not.
        talk.replies.push(reply("next", "running", TIME));
        reader.look(&[&talk], Some("a"));
        talk.set("status", "complete".into());
        assert!(is_due(&reader, &talk));
        assert!(reader.look(&[&talk], Some("a")).is_empty());
        assert!(!is_due(&reader, &talk));
        // One that came whole from another computer, and one that ended there before this app began.
        let came = chat("came", "complete", TIME);
        let past = chat("past", "complete", TIME - 86_400_000);
        assert!(is_due(&reader, &came) && !is_due(&reader, &past));
        reader.look(&[&talk, &came, &past], None);
        assert!(!is_due(&reader, &came) && !is_due(&reader, &past));
        // One that was interrupted may go on elsewhere, for as long as that takes.
        let mut cut = chat("cut", "running", TIME);
        reader.look(&[&cut], None);
        cut.set("status", "cancelled".into());
        cut.set("error", INTERRUPTED.into());
        assert!(!is_due(&reader, &cut));
        reader.look(&[&cut], None);
        assert!(!is_due(&reader, &cut));
        // A chat nobody answered yet has nothing to tell.
        let none = Given {
            replies: Vec::new(),
            ..chat("none", "complete", TIME)
        };
        assert!(!is_due(&reader, &none));
    }

    #[test]
    fn thousands_of_read_chats_stay_read() {
        let mut reader = Reader::new();
        reader.look(&[], None);
        let ids: Vec<&'static str> = (0..3000)
            .map(|at| &*Box::leak(format!("chat-{at}").into_boxed_str()))
            .collect();
        let chats: Vec<Given> = ids.iter().map(|id| chat(id, "complete", TIME)).collect();
        let chats: Vec<&Given> = chats.iter().collect();
        assert_eq!(reader.look(&chats, None).len(), 3000);
        for chat in &chats {
            reader.read(chat);
        }
        for _ in 0..3 {
            assert!(reader.look(&chats, None).is_empty());
        }
    }
}
