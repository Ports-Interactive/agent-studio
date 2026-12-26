//! What a run came to so far, as its column says it: its state, the time its replies took, the tokens
//! and money they used, and the files they changed.
use crate::{
    format::{self, Millis},
    model::{Block, Message, Provider, Status},
    usage, work,
};
use std::hash::{DefaultHasher, Hash, Hasher};

/// How a run stands, by its latest reply (`runStatus`). One without a reply waits for its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    Waiting,
    Is(Status),
}

impl Standing {
    pub fn of(messages: &[Message]) -> Self {
        let reply = messages.iter().rev().find(|message| message.is_reply());
        reply.map_or(Self::Waiting, |reply| Self::Is(reply.status))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Is(Status::Running) => "Running",
            Self::Is(Status::Complete) => "Done",
            Self::Is(Status::Error) => "Failed",
            Self::Is(Status::Cancelled) => "Stopped",
        }
    }
}

/// The time its replies took, in milliseconds, the one that runs counted until `now` (`spent`).
pub(super) fn spent(messages: &[Message], now: Millis) -> f64 {
    let replies = messages.iter().filter(|message| message.is_reply());
    let each = replies.map(|reply| match reply.is_running() {
        true => {
            let began = format::parse(&reply.created_at);
            began.map_or(0., |began| (now - began).max(0) as f64)
        }
        false => reply.duration_ms.unwrap_or_default(),
    });
    // From zero: the sum of nothing is less than none, and would read so.
    each.fold(0., |sum, each| sum + each)
}

/// What a run used and changed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Numbers {
    tokens: Option<f64>,
    cost: Option<f64>,
    files: usize,
    added: u64,
    removed: u64,
}

impl Numbers {
    /// Works them out, which takes longer the more a run edited.
    pub fn count(provider: Provider, messages: &[Message]) -> Self {
        let total = usage::chat_total(provider, messages);
        let tokens = (total.input.is_some() || total.output.is_some())
            .then(|| total.input.unwrap_or_default() + total.output.unwrap_or_default());
        let edited = work::edited(messages);
        Self {
            tokens,
            cost: total.cost,
            files: edited.files,
            added: edited.added,
            removed: edited.removed,
        }
    }

    pub fn tokens(&self) -> String {
        self.tokens.map_or("—".into(), format::compact)
    }

    pub fn cost(&self) -> String {
        match self.cost {
            None => "—".into(),
            Some(cost) if cost > 0. && cost < 0.01 => "<$0.01".into(),
            Some(cost) => format!("${:.2}", (cost * 100.).round() / 100.),
        }
    }

    /// How many files it changed, and how many lines it put in and took out of them.
    pub fn files(&self) -> (usize, u64, u64) {
        (self.files, self.added, self.removed)
    }
}

/// What of the messages the numbers are made of, to work them out away from the window's thread.
pub(super) fn counted_of(messages: &[Message]) -> Vec<Message> {
    let replies = messages.iter().filter(|message| message.is_reply());
    let parts = replies.map(|reply| {
        // Older replies tell the files they edited by their calls alone.
        let calls = match reply.file_changes {
            Some(_) => Vec::new(),
            None => {
                let calls = reply.blocks.iter();
                let calls = calls.filter(|block| matches!(block, Block::Activity(_)));
                calls.cloned().collect()
            }
        };
        Message {
            id: reply.id.clone(),
            role: reply.role,
            status: reply.status,
            created_at: reply.created_at.clone(),
            blocks: calls,
            usage: reply.usage.clone(),
            settings: reply.settings.clone(),
            model_name: reply.model_name.clone(),
            duration_ms: reply.duration_ms,
            time_spent: reply.time_spent.clone(),
            time_told: reply.time_told.clone(),
            file_changes: reply.file_changes.clone(),
            ..Message::default()
        }
    });
    parts.collect()
}

/// Tells one state of what the numbers are made of from another.
pub(super) fn stamp(messages: &[Message]) -> u64 {
    let mut stamp = DefaultHasher::new();
    for reply in messages.iter().filter(|message| message.is_reply()) {
        let usage = reply.usage.as_ref();
        let amounts = usage.map(|usage| {
            let known = [
                usage.input,
                usage.output,
                usage.cost_usd,
                usage.session_cost_usd,
            ];
            (usage.revision, known.map(|amount| amount.map(f64::to_bits)))
        });
        let edits = reply.file_changes.as_ref();
        let edits = edits.map(|changes| (changes.revision, changes.edits.len()));
        let calls = match edits {
            Some(_) => 0,
            None => reply.blocks.len(),
        };
        let is_running = reply.is_running();
        (&*reply.id, is_running, amounts, edits, calls).hash(&mut stamp);
    }
    stamp.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn messages(given: Value) -> Vec<Message> {
        serde_json::from_value(given).unwrap()
    }

    #[test]
    fn a_run_stands_as_its_latest_reply_does() {
        let task = json!({ "id": "task", "role": "user" });
        let reply = |status: &str| json!({ "id": "r", "role": "assistant", "status": status });
        let name = |list: Value| Standing::of(&messages(list)).name();
        assert_eq!(name(json!([task])), "Waiting");
        for (status, says) in [
            ("running", "Running"),
            ("complete", "Done"),
            ("error", "Failed"),
            ("cancelled", "Stopped"),
        ] {
            assert_eq!(name(json!([task, reply("complete"), reply(status)])), says);
        }
    }

    #[test]
    fn the_time_of_a_running_reply_counts_until_now() {
        let list = messages(json!([
            { "id": "a", "role": "assistant", "durationMs": 61000 },
            { "id": "b", "role": "assistant", "status": "running",
                "createdAt": "2026-12-22T10:00:00.000Z" },
        ]));
        let now = format::parse("2026-12-22T10:00:09.500Z").unwrap();
        assert_eq!(spent(&list, now), 70_500.);
        // A clock that runs behind takes nothing away.
        assert_eq!(spent(&list, now - 60_000), 61_000.);
        // A run that waits for its turn took none.
        assert_eq!(format::reply_time(spent(&[], now)), "0.0s");
    }

    #[test]
    fn what_a_run_used_reads_short() {
        let numbers = |tokens, cost| Numbers {
            tokens,
            cost,
            ..Numbers::default()
        };
        let none = numbers(None, None);
        assert_eq!((none.tokens(), none.cost()), ("—".into(), "—".into()));
        assert_eq!(none.files(), (0, 0, 0));
        let some = Numbers {
            files: 2,
            added: 14,
            removed: 3,
            ..numbers(Some(1500.), Some(0.42))
        };
        assert_eq!(
            (some.tokens(), some.cost()),
            ("1.5K".into(), "$0.42".into())
        );
        assert_eq!(some.files(), (2, 14, 3));
        assert_eq!(numbers(None, Some(0.004)).cost(), "<$0.01");
        assert_eq!(numbers(None, Some(0.)).cost(), "$0.00");
        assert_eq!(numbers(None, Some(12.)).cost(), "$12.00");
    }
}
