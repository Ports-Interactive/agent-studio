//! The chats as the lists show them (`listedChats` in src/lib/comparisons.ts): a comparison is one
//! row, its first run's, told by the run that needs its reader most: one that asks something, else
//! one that runs, else one a usage limit holds back.
use crate::{
    format::Millis,
    model::{
        Message, Row, Status, limits,
        settings::Comparison,
        started::{self, Starters},
    },
};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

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
        let runs_now = || runs.iter().find(|run| last(run, Message::is_running));
        let limited = || runs.iter().find(|run| limits::at_limit(run, now));
        asks.or_else(runs_now)
            .or_else(limited)
            .copied()
            .unwrap_or(chat)
    }

    /// The rows of the chats `monitored` names. One whose reply failed needs its reader whatever
    /// still runs (`monitoredRows`).
    pub fn monitored_rows<'a>(
        &self,
        monitored: &HashSet<SharedString>,
        find: impl Fn(&str) -> Option<&'a Row>,
    ) -> HashSet<SharedString> {
        let kept = monitored
            .iter()
            .filter(|chat| find(chat).is_some_and(|chat| !failed_last(chat)));
        kept.map(|chat| self.row(chat)).collect()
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

/// The replies that count a chat as at work: not a compaction run while it was idle, which leaves
/// it waiting for its user.
fn at_work(chat: &Row) -> impl Iterator<Item = &Message> {
    chat.tail()
        .filter(|message| message.is_reply() && message.is_running() && !message.idle_compact)
}

/// Whether a chat waits for its user to answer something of its running reply.
pub fn asks_reader(chat: &Row) -> bool {
    at_work(chat).any(Message::awaits_answer)
}

/// How many chats wait for their user (`listedPendingCount`): each row once, with what its agent
/// started. `hidden` names the chats workflows started, and `monitored` those a Monitor, or a chat
/// they started, keeps at work.
pub fn pending<'a>(
    chats: impl Iterator<Item = &'a Row> + Clone,
    find: impl Fn(&str) -> Option<&'a Row> + Copy,
    compared: &Compared,
    hidden: &HashSet<SharedString>,
    monitored: &HashSet<SharedString>,
    now: Millis,
) -> usize {
    let monitored = compared.monitored_rows(monitored, find);
    let heads = chats.clone().map(|chat| &**chat.head());
    let starters = Starters::new(heads.clone());
    let left = starters.with_theirs(hidden.clone());
    let listed = |id: &str| !left.contains(id) && !compared.is_later_run(id) && find(id).is_some();
    let under = started::under(
        heads.filter(|head| listed(&head.id)),
        &starters,
        listed,
        |_| false,
        |id| compared.row(id),
    );
    let waits = |chat: &'a Row| {
        if chat.archived {
            return false;
        }
        let voice = compared.voice(chat, find, now);
        let mut replies = at_work(voice);
        if replies.any(|reply| !reply.awaits_answer()) {
            return false;
        }
        let held = monitored.contains(&chat.id) || limits::at_limit(voice, now);
        !held || asks_reader(voice)
    };
    // What a started chat did for its starter is that chat's news, but what it asks the user is not.
    let waits_below = |id: &SharedString| {
        find(id).is_some_and(|started| {
            waits(started) && (asks_reader(started) || !started::works_for_starter(started, None))
        })
    };
    chats
        .filter(|chat| listed(&chat.id) && !under.hosts.contains_key(&chat.id))
        .filter(|chat| {
            let below = under.rows.get(&chat.id);
            waits(chat) || below.is_some_and(|below| below.iter().any(waits_below))
        })
        .count()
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
        assert_eq!(voice(&[done, failed]), "a");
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

    fn count(chats: &[Row], hidden: &[&str], monitored: &[&str]) -> usize {
        let set = |ids: &[&str]| -> HashSet<SharedString> {
            ids.iter().map(|id| (*id).to_owned().into()).collect()
        };
        let find = |id: &str| chats.iter().find(|chat| chat.id == id);
        let compared = Compared::default();
        pending(
            chats.iter(),
            find,
            &compared,
            &set(hidden),
            &set(monitored),
            0,
        )
    }

    #[test]
    fn a_chat_that_waits_for_its_user_counts() {
        let done = |id: &str| chat(id, json!([user(), reply("complete")]));
        assert_eq!(count(&[done("a"), done("b")], &[], &[]), 2);
        assert_eq!(count(&[done("a"), done("b")], &["b"], &[]), 1);
        assert_eq!(count(&[done("a"), done("b")], &[], &["b"]), 1);
        let away = with("c", json!([reply("complete")]), json!({ "archived": true }));
        assert_eq!(count(&[away], &[], &[]), 0);
        assert_eq!(count(&[chat("a", json!([reply("running")]))], &[], &[]), 0);
        assert_eq!(count(&[chat("a", json!([asking()]))], &[], &["a"]), 1);
        assert_eq!(count(&[chat("a", json!([limited()]))], &[], &[]), 0);
        // A compaction run while it was idle leaves it waiting.
        let mut idle = reply("running");
        idle["idleCompact"] = true.into();
        let idle = chat("a", json!([reply("complete"), idle]));
        assert_eq!(count(&[idle], &[], &[]), 1);
        // One that failed needs its reader whatever its Monitors do.
        let failed = chat("a", json!([reply("error")]));
        assert_eq!(count(&[failed], &[], &["a"]), 1);
    }

    #[test]
    fn a_chat_counts_once_with_those_its_agent_started() {
        let asked = json!({ "id": "asked", "role": "user",
            "senders": [{ "chatId": "a", "name": "A" }] });
        let by = json!({ "startedBy": { "chatId": "a" } });
        let started = |id: &str, end: Value| with(id, json!([asked, end]), by.clone());
        let done = chat("a", json!([user(), reply("complete")]));
        let busy = chat("a", json!([user(), reply("running")]));
        let work = started("b", reply("complete"));
        assert_eq!(count(&[done.clone(), work.clone()], &[], &[]), 1);
        // At work, the chat waits for nobody, and neither does one that did its work.
        assert_eq!(count(&[busy.clone(), work.clone()], &[], &[]), 0);
        assert_eq!(
            count(&[busy.clone(), work, started("c", asking())], &[], &[]),
            1
        );
        // One that answered its user waits for them, unless it was put away.
        let answered = |more: Value| {
            let messages = json!([asked, reply("complete"), user(), reply("complete")]);
            let mut fields = by.clone();
            fields
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().cloned().unwrap());
            with("d", messages, fields)
        };
        assert_eq!(count(&[busy.clone(), answered(json!({}))], &[], &[]), 1);
        let away = answered(json!({ "archived": true }));
        assert_eq!(count(&[busy, away], &[], &[]), 0);
        // What a workflow's agents started is the workflow's.
        let work = started("b", reply("complete"));
        assert_eq!(count(&[done, work], &["a"], &[]), 0);
    }
}
