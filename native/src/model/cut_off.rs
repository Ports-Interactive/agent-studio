//! Replies a stop of the computer or of Agent Studio cut off (the core's cut_off.rs): what stopped and
//! when, how often in a row, and what their agents had asked. Such a chat waits for its user, who has it
//! go on from there.
use super::{Message, Question, Row, started};
use crate::format::{self, Millis};
use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};

/// What cut a reply off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CutOff {
    pub at: SharedString,
    /// `computer`, `quit` or `app`: a later version may name more.
    pub by: SharedString,
    /// Its user had Agent Studio restart the computer.
    #[serde(default, skip_serializing_if = "super::message::no")]
    pub asked: bool,
    /// Its agent had saved where it stood for that, and ended the reply itself.
    #[serde(default, skip_serializing_if = "super::message::no")]
    pub saved: bool,
    /// When the reply began that did: this one is of a turn its CLI began by itself after that, and leaves
    /// the chat waiting as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<SharedString>,
}

impl CutOff {
    /// What the reply says of it.
    pub fn title(&self) -> &'static str {
        match self.by.as_ref() {
            _ if self.saved => "Ended for the restart",
            _ if self.asked => "Cut off for the restart",
            "computer" => "Cut off as the computer restarted",
            "quit" => "Cut off as Agent Studio was closed",
            _ => "Cut off as Agent Studio stopped",
        }
    }
}

/// On the message a chat goes on with after a stop: what had stopped, or `none` where the restart it had
/// saved for was called off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AfterStop {
    pub by: SharedString,
}

impl AfterStop {
    /// What the chat shows of that message.
    pub fn says(&self) -> &'static str {
        match self.by.as_ref() {
            "computer" => "Went on after the restart",
            "none" => "Went on: no restart",
            _ => "Went on after Agent Studio started again",
        }
    }
}

/// How far apart two stops of a chat may be to count together (`AGAIN` in the core's
/// sends/after_stop.rs).
const AGAIN: Millis = 60 * 60_000;

/// How often in a row a stop cut off the chat these messages end, each soon after the one before it, and
/// within how many minutes: nothing where it was once.
pub fn in_a_row(messages: &[Message]) -> Option<(usize, i64)> {
    let stopped = |message: &Message| {
        let cut = message.cut_off().filter(|cut| !cut.saved)?;
        format::parse(&cut.at)
    };
    let (last, before) = messages.split_last()?;
    let last = stopped(last)?;
    let (mut first, mut count) = (last, 1);
    for pair in before.rchunks(2) {
        // The message it went on with, and before that the reply the stop before cut off.
        let [reply, went_on] = pair else { break };
        match stopped(reply).filter(|_| went_on.after_stop.is_some()) {
            Some(at) if first - at <= AGAIN => {
                first = at;
                count += 1;
            }
            _ => break,
        }
    }
    let minutes = ((last - first) as f64 / 60_000.).round().max(1.) as i64;
    (count > 1).then_some((count, minutes))
}

/// Whether the chat `row` waits for its user to go on from a stop. One that works for a chat goes on with
/// that one, where the stop that cut that one off, or one since its reply began, cut it off too, and its user
/// did not put it away (`cut_off_with` in the core's started_chats.rs). `find` finds a chat by its id.
pub fn waits<'a>(row: &Row, find: impl Fn(&str) -> Option<&'a Row>) -> bool {
    let Some(cut) = row.cut_off().and_then(Message::cut_off) else {
        return false;
    };
    let starter = started::starter(row).filter(|_| started::works_for_starter(row, None));
    let starter = starter.filter(|_| !row.archived);
    let reply = starter.and_then(|starter| find(starter)?.cut_off());
    let since = |reply: &Message| {
        let work = reply.cut_off().and_then(|cut| cut.since.as_ref());
        let began = work.unwrap_or(&reply.created_at);
        Some((format::parse(&cut.at)?, format::parse(began)?))
    };
    !reply
        .and_then(since)
        .is_some_and(|(cut, began)| cut >= began)
}

impl Message {
    /// What cut this reply off, now that it ended.
    pub fn cut_off(&self) -> Option<&CutOff> {
        let cut = self.cut_off.as_ref();
        cut.filter(|_| self.is_reply() && !self.is_running())
    }

    /// What it had asked as a stop cut it off, which its user can still answer. A plan to approve is
    /// shown again instead, by the agent that goes on (`cut_off::asks` in the core).
    pub fn still_asks(&self) -> Option<&Question> {
        self.asks_still(|_| true)
    }

    /// The same of what `counts` alone: its chat goes on once all of it is answered.
    pub fn asks_still(&self, counts: impl Fn(&Question) -> bool) -> Option<&Question> {
        self.cut_off()?;
        let mut asked = self.questions.iter();
        asked.find(|asked| {
            asked.status == "pending" && asked.plan_approval.is_none() && counts(asked)
        })
    }
}

impl Row {
    /// The reply a stop cut off that this chat ends in, from where it can go on.
    pub fn cut_off(&self) -> Option<&Message> {
        self.last().filter(|last| last.cut_off().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn reply(at: &str, more: Value) -> Message {
        let mut own = json!({ "id": at, "role": "assistant", "status": "cancelled",
            "cutOff": { "at": at, "by": "computer" } });
        for (name, value) in more.as_object().unwrap() {
            own[name] = value.clone();
        }
        serde_json::from_value(own).unwrap()
    }

    fn went_on() -> Message {
        let own = json!({ "id": "u", "role": "user", "afterStop": { "by": "computer" } });
        serde_json::from_value(own).unwrap()
    }

    #[test]
    fn stops_soon_after_one_another_count_together() {
        let user = || serde_json::from_value(json!({ "id": "u", "role": "user" })).unwrap();
        let at = |time: &str| reply(&format!("2026-12-28T{time}:00.000Z"), json!({}));
        let once = [user(), at("20:46")];
        assert_eq!(in_a_row(&once), None);
        let twice = [user(), at("20:46"), went_on(), at("20:55")];
        assert_eq!(in_a_row(&twice), Some((2, 9)));
        let thrice = [at("20:46"), went_on(), at("20:55"), went_on(), at("21:30")];
        assert_eq!(in_a_row(&thrice), Some((3, 44)));
        // Another day's, one its user went on from with words of their own, and a restart it had saved for.
        assert_eq!(in_a_row(&[at("10:00"), went_on(), at("20:55")]), None);
        assert_eq!(in_a_row(&[at("20:46"), user(), at("20:55")]), None);
        let saved = json!({ "cutOff": { "at": "2026-12-28T20:46:00.000Z", "by": "computer", "saved": true } });
        let saved = reply("2026-12-28T20:46:00.000Z", saved);
        assert_eq!(in_a_row(&[saved.clone(), went_on(), at("20:55")]), None);
        assert_eq!(in_a_row(&[at("20:46"), went_on(), saved]), None);
        assert_eq!(in_a_row(&[]), None);
    }

    #[test]
    fn a_chat_goes_on_with_the_one_that_started_it_where_the_same_stop_cut_both_off() {
        let row = |id: &str, messages: Value, more: Value| -> Row {
            let mut own = json!({ "id": id, "title": id, "createdAt": "2026-12-28T20:00:00.000Z",
                "updatedAt": "2026-12-28T20:00:00.000Z", "settings": { "provider": "claude" },
                "messages": messages });
            for (name, value) in more.as_object().unwrap() {
                own[name] = value.clone();
            }
            Row::read(serde_json::from_value(own).unwrap())
        };
        let ended = |time: &str| {
            json!({ "id": time, "role": "assistant", "status": "cancelled", "runId": time,
                "createdAt": "2026-12-28T20:30:00.000Z",
                "cutOff": { "at": format!("2026-12-28T{time}:00.000Z"), "by": "computer" } })
        };
        let task = json!({ "id": "task", "role": "user",
            "senders": [{ "chatId": "starter", "name": "It" }] });
        let under = |time: &str, away: bool| {
            let more = json!({ "startedBy": { "chatId": "starter" }, "archived": away });
            row("under", json!([task, ended(time)]), more)
        };
        let starter = row(
            "starter",
            json!([{ "id": "u", "role": "user" }, ended("20:46")]),
            json!({}),
        );
        let waits = |own: &Row| waits(own, |id| (id == "starter").then_some(&starter));
        assert!(waits(&starter));
        assert!(!waits(&under("20:46", false)));
        // Its starter's reply began after another stop had cut this one off, or its user put it away.
        assert!(waits(&under("20:10", false)));
        assert!(waits(&under("20:46", true)));
        // Its CLI began that reply by itself, after the work both had saved.
        let mut turn = ended("20:46");
        turn["cutOff"]["since"] = "2026-12-28T20:00:00.000Z".into();
        let starter = row(
            "starter",
            json!([{ "id": "u", "role": "user" }, turn]),
            json!({}),
        );
        let find = |id: &str| (id == "starter").then_some(&starter);
        assert!(!super::waits(&under("20:10", false), find));
    }

    #[test]
    fn what_it_had_asked_can_still_be_answered_but_for_a_plan() {
        let asks = |status: &str, more: Value| {
            let mut asked = json!({ "id": "q", "revision": 1, "status": status, "questions": [] });
            for (name, value) in more.as_object().unwrap() {
                asked[name] = value.clone();
            }
            reply("2026-12-28T20:46:00.000Z", json!({ "questions": [asked] }))
        };
        assert!(asks("pending", json!({})).still_asks().is_some());
        assert!(asks("answered", json!({})).still_asks().is_none());
        let plan = json!({ "planApproval": { "action": "exit", "text": "A plan" } });
        assert!(asks("pending", plan).still_asks().is_none());
        // Whether it asks for more than one that is answered now.
        let one = asks("pending", json!({}));
        assert!(one.asks_still(|asked| asked.id != "q").is_none());
        // One that its user stopped asks nothing any more.
        let mut stopped = asks("pending", json!({}));
        stopped.cut_off = None;
        assert!(stopped.still_asks().is_none());
    }
}
