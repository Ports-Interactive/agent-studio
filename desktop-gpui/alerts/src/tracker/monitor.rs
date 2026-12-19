//! A completed turn can cross the network before the next report of
//! background monitors. Hold just that reply until its owner speaks.
//! The sender's and the receiver's system clocks need not agree.
use super::{MONITOR_SILENCE, MonitorReports};
use std::collections::{HashMap, HashSet};
use studio_domain::{Chat, Message, Role, Status};

const WAIT_FOR_REPORT: u64 = 15_000;

pub struct Heartbeat<'a> {
    pub id: &'a str,
    pub online: bool,
    pub at: u64,
    pub start: Option<&'a str>,
    pub monitoring: &'a [String],
}

// A handoff can reuse a message slot for a different run. A pending
// report must never suppress that replacement, even if it finishes too.
struct Turn {
    message: String,
    run: Option<String>,
}
impl Turn {
    fn new(after: &Message) -> Self {
        Self {
            message: after.id.clone(),
            run: after.run_id.clone(),
        }
    }
    fn matches(&self, chat: &Chat) -> bool {
        chat.messages.last().is_some_and(|m| {
            m.id == self.message
                && m.run_id == self.run
                && m.role == Role::Assistant
                && m.status == Status::Complete
        })
    }
}

/// An incoming terminal edge. Capture before store merge and re-check the
/// selected message after the editor has resolved any concurrent changes.
pub struct Completion {
    pub chat: String,
    turn: Turn,
}

impl Completion {
    pub fn incoming(held: Option<&Chat>, incoming: &Chat, now: u64) -> Option<Self> {
        let after = incoming.messages.last()?;
        if after.role != Role::Assistant
            || after.status != Status::Complete
            || held.and_then(|c| c.messages.last()).is_some_and(|m| {
                m.id == after.id && m.run_id == after.run_id && m.status == after.status
            })
            || (held.is_none()
                && crate::timestamp(&after.created_at)
                    .is_none_or(|at| now.saturating_sub(at) >= 86_400_000))
        {
            return None;
        }
        Some(Self {
            chat: incoming.id.clone(),
            turn: Turn::new(after),
        })
    }
    pub fn matches(&self, applied: &Chat) -> bool {
        applied.id == self.chat && self.turn.matches(applied)
    }
}

struct Pending {
    turn: Turn,
    owner: Option<String>,
    after: Option<u64>,
    expires: u64,
}

pub struct MonitorWatch {
    reports: MonitorReports,
    checking: HashMap<String, Pending>,
    offset: i128,
    last: u64,
}

impl MonitorWatch {
    pub fn new(now: u64) -> Self {
        Self {
            reports: MonitorReports::new(now),
            checking: HashMap::new(),
            offset: 0,
            last: now,
        }
    }
    fn relay_time(&self, now: u64) -> u64 {
        (i128::from(now) + self.offset).clamp(0, i128::from(u64::MAX)) as u64
    }
    pub fn keeper(&self, chat: &str, now: u64) -> Option<&str> {
        self.reports.keeper(chat, self.relay_time(now))
    }
    pub fn monitored(&self, now: u64) -> HashSet<&str> {
        self.reports.monitored(self.relay_time(now))
    }
    pub fn checking(&self) -> HashSet<&str> {
        self.checking.keys().map(String::as_str).collect()
    }
    pub fn completes(&mut self, chat: &Chat, owner: Option<&str>, now: u64) {
        let Some(reply) = chat
            .messages
            .last()
            .filter(|m| m.role == Role::Assistant && m.status == Status::Complete)
        else {
            return;
        };
        let after = owner
            .and_then(|id| self.reports.computers.get(id))
            .map(|r| r.at);
        self.checking.insert(
            chat.id.clone(),
            Pending {
                turn: Turn::new(reply),
                owner: owner.map(str::to_owned),
                after,
                expires: now.saturating_add(WAIT_FOR_REPORT),
            },
        );
    }
    /// Ignore an obsolete hold after deletion, replacement, a new turn,
    /// cancellation or the deadline, even when heartbeats have stalled.
    pub fn prune<'a>(&mut self, now: u64, lookup: impl Fn(&str) -> Option<&'a Chat>) {
        self.checking
            .retain(|id, p| now < p.expires && lookup(id).is_some_and(|chat| p.turn.matches(chat)));
    }
    pub fn next(&self, now: u64) -> Option<u64> {
        let relay_now = self.relay_time(now);
        self.reports
            .computers
            .values()
            .filter(|r| !r.chats.is_empty())
            .filter_map(|r| r.at.saturating_add(MONITOR_SILENCE).checked_sub(relay_now))
            .filter(|dt| *dt > 0)
            .map(|dt| now.saturating_add(dt))
            .chain(self.checking.values().map(|p| p.expires))
            .min()
    }
    /// This is a full presence response. A peer whose heartbeat has not
    /// advanced yet cannot clear the provisional hold for its fresh reply.
    /// If offline, the peer's last report still stands for five minutes.
    pub fn hear<'a>(
        &mut self,
        peers: impl IntoIterator<Item = Heartbeat<'a>>,
        here: &str,
        now: u64,
    ) -> bool {
        let before = self
            .monitored(self.last)
            .into_iter()
            .map(str::to_owned)
            .collect::<HashSet<_>>();
        let old_next = self.next(self.last);
        self.last = now;
        let mut waiting = HashMap::new();
        for p in peers {
            if p.id == here {
                self.offset = i128::from(p.at) - i128::from(now);
                continue;
            }
            if p.online && !self.checking.is_empty() {
                waiting.insert(p.id, p.at);
            }
            self.reports
                .hear(p.id, p.monitoring.iter().map(String::as_str), p.at, p.start);
        }
        let size = self.checking.len();
        self.checking.retain(|_, p| {
            now < p.expires
                && p.owner
                    .as_deref()
                    .and_then(|id| waiting.get(id))
                    .zip(p.after)
                    .is_some_and(|(&at, after)| at <= after)
        });
        let current = self.monitored(now);
        // Ordinary network jitter should not rescan the entire workspace.
        // A clock change that outruns the next heartbeat does need a wake.
        let earlier = self
            .next(now)
            .is_some_and(|due| old_next.is_none_or(|old| due.saturating_add(2500) < old));
        self.checking.len() != size
            || current.len() != before.len()
            || !current.iter().all(|id| before.contains(*id))
            || earlier
    }
    pub fn unheard(&mut self) -> bool {
        let changed = !self.checking.is_empty();
        self.checking.clear();
        changed
    }
    pub fn forget(&mut self, now: u64) -> bool {
        let changed = !self.checking.is_empty()
            || self.reports.computers.values().any(|r| !r.chats.is_empty());
        *self = Self::new(now);
        changed
    }
}
