//! The chats as the lists show them (`listedChats` in src/lib/comparisons.ts): a comparison is one
//! row, its first run's, told by the run that needs its reader most: one that asks something, else one a stop
//! cut off, else one that runs, else one a usage limit holds back.
use crate::{
    format::Millis,
    model::{Message, Row, Status, limits, settings::Comparison},
};
use gpui_kit::SharedString;
use std::collections::HashMap;

/// Which comparison each chat is a run of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compared {
    runs: HashMap<SharedString, usize>,
    list: Vec<Comparison>,
}

impl Compared {
    pub fn new(list: &[Comparison]) -> Self {
        let runs = list.iter().enumerate().flat_map(|(at, comparison)| {
            let runs = comparison.runs.iter();
            runs.map(move |run| (run.conversation_id.clone(), at))
        });
        Self {
            runs: runs.collect(),
            list: list.to_vec(),
        }
    }

    pub fn of(&self, chat: &str) -> Option<&Comparison> {
        self.runs.get(chat).map(|at| &self.list[*at])
    }

    /// The chat whose row stands for `chat`.
    pub fn row(&self, chat: &SharedString) -> SharedString {
        let lead = self.of(chat).and_then(|comparison| comparison.runs.first());
        lead.map_or(chat, |lead| &lead.conversation_id).clone()
    }

    /// Whether a comparison's row stands for `chat`, which has none of its own.
    pub fn is_later_run(&self, chat: &str) -> bool {
        let Some(comparison) = self.of(chat) else {
            return false;
        };
        let lead = comparison.runs.first();
        lead.is_some_and(|lead| lead.conversation_id != chat)
    }

    /// The chat whose messages tell of the row `chat`: itself, or a run of its comparison.
    pub fn voice<'a>(
        &self,
        chat: &'a Row,
        find: impl Fn(&str) -> Option<&'a Row>,
        now: Millis,
    ) -> &'a Row {
        let Some(comparison) = self.of(&chat.id) else {
            return chat;
        };
        let runs: Vec<&Row> = comparison
            .runs
            .iter()
            .filter_map(|run| find(&run.conversation_id))
            .collect();
        let last = |run: &&&Row, wanted: fn(&Message) -> bool| run.last().is_some_and(wanted);
        let asks = runs.iter().find(|run| last(run, Message::awaits_answer));
        let cut = || runs.iter().find(|run| run.cut_off().is_some());
        let runs_now = || runs.iter().find(|run| last(run, Message::is_running));
        let limited = || runs.iter().find(|run| limits::at_limit(run, now));
        asks.or_else(cut)
            .or_else(runs_now)
            .or_else(limited)
            .copied()
            .unwrap_or(chat)
    }

    /// The chats the light of `chat` tells of: itself, or every run of the comparison whose row it is. A later run
    /// has no row and shows by itself alone.
    pub fn runs(&self, chat: &SharedString) -> Vec<SharedString> {
        match self.of(chat).filter(|_| !self.is_later_run(chat)) {
            Some(comparison) => {
                let runs = comparison.runs.iter();
                runs.map(|run| run.conversation_id.clone()).collect()
            }
            None => vec![chat.clone()],
        }
    }

    /// Whether the end of a run is told by its comparison's last one to end (`quietRun`): another
    /// still runs, has not started, or goes on by its Monitor.
    pub fn quiet<'a>(
        &self,
        chat: &str,
        monitored: impl Fn(&str) -> bool,
        find: impl Fn(&str) -> Option<&'a Row>,
    ) -> bool {
        let Some(comparison) = self.of(chat) else {
            return false;
        };
        let mut others = comparison
            .runs
            .iter()
            .filter(|run| run.conversation_id != chat)
            .filter_map(|run| find(&run.conversation_id));
        others.any(|run| {
            run.running().is_some()
                || !run.tail().any(Message::is_reply)
                || (monitored(&run.id) && !failed_last(run))
        })
    }
}

/// Whether a chat's latest reply failed, apart from compactions run while it was idle.
pub fn failed_last(chat: &Row) -> bool {
    chat.latest_reply()
        .is_some_and(|reply| reply.status == Status::Error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn chat(id: &str, messages: Value) -> Row {
        with(id, messages, json!({}))
    }

    fn with(id: &str, messages: Value, more: Value) -> Row {
        let mut chat = json!({ "id": id, "title": id, "messages": messages });
        let more = more.as_object().cloned().unwrap();
        chat.as_object_mut().unwrap().extend(more);
        Row::read(serde_json::from_value(chat).unwrap())
    }

    fn reply(status: &str) -> Value {
        json!({ "id": "r", "role": "assistant", "status": status, "runId": "run" })
    }

    fn asking() -> Value {
        let mut asking = reply("running");
        asking["questions"] =
            json!([{ "id": "q", "revision": 1, "status": "pending", "questions": [] }]);
        asking
    }

    fn user() -> Value {
        json!({ "id": "u", "role": "user", "status": "complete" })
    }

    fn limited() -> Value {
        let mut limited = reply("error");
        limited["usageLimit"] = json!({ "revision": 1, "text": "You've hit your session limit" });
        limited["autoContinue"] = json!({ "changedAt": "2026-12-16T15:00:00.000Z" });
        limited
    }

    fn cut() -> Value {
        let mut cut = reply("cancelled");
        cut["cutOff"] = json!({ "at": "2026-12-28T20:46:00.000Z", "by": "app" });
        cut
    }

    fn comparison(runs: &[&str]) -> Compared {
        let runs = runs.iter().map(|run| json!({ "conversationId": run }));
        let comparison = json!({
            "id": "c", "createdAt": "x", "isolation": "worktree", "at": "x",
            "runs": runs.collect::<Vec<_>>(),
        });
        Compared::new(&[serde_json::from_value(comparison).unwrap()])
    }

    #[test]
    fn a_comparison_is_told_by_the_run_that_needs_its_reader_most() {
        let compared = comparison(&["a", "b", "c"]);
        let voice = |chats: &[Row]| {
            let find = |id: &str| chats.iter().find(|chat| chat.id == id);
            compared.voice(&chats[0], find, 0).id.to_string()
        };
        let done = chat("a", json!([user(), reply("complete")]));
        let running = chat("b", json!([user(), reply("running")]));
        let asks = chat("c", json!([user(), asking()]));
        let limit = chat("c", json!([user(), limited()]));
        let failed = chat("b", json!([user(), reply("error")]));
        assert_eq!(voice(&[done.clone(), running.clone(), asks]), "c");
        assert_eq!(voice(&[done.clone(), running, limit.clone()]), "b");
        assert_eq!(voice(&[done.clone(), failed.clone(), limit]), "c");
        assert_eq!(voice(&[done.clone(), failed]), "a");
        // A stop cut one off, which its user has go on, whatever another run does meanwhile.
        let stopped = chat("c", json!([user(), cut()]));
        let runs = chat("b", json!([user(), reply("running")]));
        assert_eq!(voice(&[done.clone(), runs, stopped.clone()]), "c");
        let asks = chat("b", json!([user(), asking()]));
        assert_eq!(voice(&[done, asks, stopped]), "b");
        assert_eq!(compared.row(&"c".into()), "a");
        assert_eq!(compared.row(&"alone".into()), "alone");
        assert!(compared.is_later_run("b") && !compared.is_later_run("a"));
    }

    #[test]
    fn a_comparison_is_told_once_as_its_last_run_ends() {
        let compared = comparison(&["a", "b", "c"]);
        let done = |id: &str| chat(id, json!([user(), reply("complete")]));
        let quiet = |chats: &[Row], id: &str, monitored: &str| {
            let find = |id: &str| chats.iter().find(|chat| chat.id == id);
            compared.quiet(id, |chat| chat == monitored, find)
        };
        let running = chat("b", json!([user(), reply("running")]));
        let waiting = chat("c", json!([user()]));
        assert!(quiet(&[done("a"), running, done("c")], "a", ""));
        assert!(quiet(&[done("a"), done("b"), waiting], "a", ""));
        let ended = [
            done("a"),
            done("b"),
            chat("c", json!([user(), reply("cancelled")])),
        ];
        assert!(!quiet(&ended, "c", ""));
        assert!(!quiet(&ended, "alone", ""));
        // One that ended while its Monitor goes on is still at work, unless it failed.
        assert!(quiet(&ended, "c", "a"));
        assert!(!quiet(&ended, "a", "a"));
        let failed = [
            chat("a", json!([user(), reply("error")])),
            done("b"),
            done("c"),
        ];
        assert!(!quiet(&failed, "c", "a"));
    }
}
