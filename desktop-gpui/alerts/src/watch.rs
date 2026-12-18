//! Shut down when local work finishes. The window submits effects asynchronously,
//! keeping this controller across an ordinary view reconstruction. A fresh
//! controller takes up a watch already armed in the host with start().
use crate::{Desktop, HostRequest, Notice};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{Chat, new_id};
use studio_usage::{AutoContinue, auto_continue, limited_reply, planned_reset};

pub const COUNTDOWN_MS: u64 = 60_000;
pub const WATCH_EVERY_MS: u64 = 2_000;
pub const COUNT_EVERY_MS: u64 = 1_000;
pub const SHUTDOWN_WAIT_MS: u64 = 120_000;
pub const RESET_WAIT_MS: u64 = 5 * 3_600_000;

/// Keep the computer on for an automatic continuation whose reset is close
/// or still being worked out. A snoozed chat waits for the reader.
pub fn continues_soon(plan: &AutoContinue, now: u64) -> bool {
    !plan.off
        && !plan.held
        && planned_reset(plan).is_none_or(|at| at.saturating_sub(now) <= RESET_WAIT_MS)
}

/// Include the local runs/undos known to the host, replies still starting
/// here, local queues behind a reply running anywhere, and local continuations.
/// Pass only queues and continuations this computer is responsible for.
pub fn unfinished_chats<'a>(
    chats: impl IntoIterator<Item = &'a Chat>,
    running_or_starting: impl IntoIterator<Item = &'a str>,
    queued: impl Fn(&Chat) -> bool,
    replying: impl Fn(&Chat) -> bool,
    continues_here: impl Fn(&Chat) -> bool,
    now: u64,
) -> HashSet<&'a str> {
    let mut unfinished: HashSet<_> = running_or_starting.into_iter().collect();
    for chat in chats {
        if unfinished.contains(chat.id.as_str()) {
            continue;
        }
        let busy = if queued(chat) {
            // A queue held after a stopped or failed reply waits for a reader.
            replying(chat)
        } else {
            limited_reply(chat)
                .and_then(auto_continue)
                .is_some_and(|plan| continues_soon(&plan, now))
                && continues_here(chat)
        };
        if busy {
            unfinished.insert(chat.id.as_str());
        }
    }
    unfinished
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub chats: usize,
    pub workflows: usize,
}
impl Waiting {
    pub fn busy(self) -> bool {
        self.chats != 0 || self.workflows != 0
    }
    pub fn text(self) -> String {
        let mut parts = Vec::new();
        for (n, name) in [(self.chats, "chat"), (self.workflows, "workflow")] {
            if n > 0 {
                let s = if n == 1 { "" } else { "s" };
                parts.push(format!("{n} {name}{s}"));
            }
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("Waiting for {}", parts.join(" and "))
        }
    }
}

pub fn time_left(until: u64, now: u64) -> String {
    let seconds = until.saturating_sub(now).div_ceil(1000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Off,
    Watching,
    Counting {
        until: u64,
    },
    Shutting {
        asked: bool,
    },
}

#[derive(Deserialize)]
struct Status {
    armed: bool,
    running: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operation {
    Status,
    Set(bool),
    Prepare,
    Recheck,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    // Unique even across controller replacement and reload.
    id: String,
    op: Operation,
}

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Effect {
    /// Build an OS command with Watch::request immediately before dispatch.
    Host(Ticket),
    /// Persist drafts and conversations and publish them, then finish with
    /// Ok(Value::Null) or the error. A failed save aborts the shutdown.
    Prepare(Ticket),
    Notify(Notice),
    Failed(String),
}

#[derive(Default)]
pub struct Watch {
    phase: Phase,
    waiting: Waiting,
    next: Option<u64>,
    alerted: Option<u64>,
    pending: Option<Ticket>,
    sent: bool,
    undo_arm: bool,
    cancelling: Option<Ticket>,
    stopped: bool,
}

impl Watch {
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn waiting(&self) -> Waiting {
        self.waiting
    }
    pub fn next_wake(&self) -> Option<u64> {
        self.next
    }
    pub fn on(&self) -> bool {
        self.phase != Phase::Off
    }
    pub fn changing(&self) -> bool {
        self.cancelling.is_some()
            || self
                .pending
                .as_ref()
                .is_some_and(|t| matches!(t.op, Operation::Set(_)))
    }

    fn issue(&mut self, op: Operation) -> Effect {
        self.next = None;
        self.sent = false;
        let ticket = Ticket { id: new_id(), op };
        self.pending = Some(ticket.clone());
        if op == Operation::Prepare {
            Effect::Prepare(ticket)
        } else {
            Effect::Host(ticket)
        }
    }

    /// At most one dispatch per matching ticket, and none for an isolated
    /// profile, an obsolete request or a queued save.
    pub fn request(&mut self, ticket: &Ticket, desktop: &Desktop) -> Option<HostRequest> {
        if self.stopped || !desktop.active() || self.sent || self.pending.as_ref() != Some(ticket) {
            return None;
        }
        let (command, args) = match ticket.op {
            Operation::Status | Operation::Recheck => ("shutdown_watch", json!({})),
            Operation::Set(armed) => ("set_shutdown_watch", json!({"armed":armed})),
            Operation::Shutdown => ("shut_down_computer", json!({})),
            Operation::Prepare => return None,
        };
        self.sent = true;
        Some(HostRequest { command, args })
    }

    /// Call only once the store and local run registry are ready.
    pub fn start(&mut self) -> Vec<Effect> {
        if self.stopped || self.on() || self.pending.is_some() || self.cancelling.is_some() {
            return vec![];
        }
        vec![self.issue(Operation::Status)]
    }

    /// Detach without clearing the host watch on a full controller reload.
    pub fn stop(&mut self) {
        self.stopped = true;
        self.off();
    }

    pub fn toggle(&mut self) -> Vec<Effect> {
        if self.stopped || self.changing() {
            return vec![];
        }
        if self.on() {
            self.cancel()
        } else {
            vec![self.issue(Operation::Set(true))]
        }
    }

    fn off(&mut self) {
        self.phase = Phase::Off;
        self.pending = None;
        self.next = None;
        self.waiting = Waiting::default();
        self.sent = false;
    }

    pub fn cancel(&mut self) -> Vec<Effect> {
        if self.stopped || self.phase == (Phase::Shutting { asked: true }) {
            return vec![];
        }
        if let Some(ticket) = &self.pending {
            match ticket.op {
                Operation::Set(true) => {
                    // set_shutdown_watch runs on a worker. Dispatch the inverse
                    // after the acknowledgment, so a late arm cannot win.
                    if self.sent {
                        self.undo_arm = true;
                    } else {
                        self.off();
                    }
                    return vec![];
                }
                Operation::Set(false) => return vec![],
                Operation::Shutdown if self.sent => {
                    // Invalidate the request in the host immediately. Do not
                    // re-arm until the old request, too, has finished.
                    self.cancelling = Some(ticket.clone());
                }
                _ => {}
            }
        }
        if !self.on() {
            return vec![];
        }
        self.off();
        vec![self.issue(Operation::Set(false))]
    }

    pub fn shut_down_now(&mut self) -> Vec<Effect> {
        if self.stopped || !matches!(self.phase, Phase::Counting { .. }) {
            return vec![];
        }
        self.phase = Phase::Shutting { asked: false };
        vec![self.issue(Operation::Prepare)]
    }

    pub fn tick(&mut self, now: u64) -> Vec<Effect> {
        if self.stopped || self.next.is_none_or(|at| now < at) {
            return vec![];
        }
        match self.phase {
            Phase::Watching | Phase::Counting { .. } => vec![self.issue(Operation::Status)],
            Phase::Shutting { asked: true } => {
                self.off();
                vec![Effect::Failed("This computer did not shut down.".into())]
            }
            _ => vec![],
        }
    }

    fn keep_waiting(&mut self, now: u64) {
        self.phase = Phase::Watching;
        if !self.waiting.busy() {
            self.waiting.chats = 1;
        }
        self.next = Some(now.saturating_add(WATCH_EVERY_MS));
    }
    fn asked(&mut self, now: u64) {
        self.phase = Phase::Shutting { asked: true };
        self.next = Some(now.saturating_add(SHUTDOWN_WAIT_MS));
    }
    fn failure(&mut self, error: String) -> Vec<Effect> {
        self.off();
        vec![
            self.issue(Operation::Set(false)),
            Effect::Failed(error.trim_start_matches("Error: ").into()),
        ]
    }

    /// Interleave each answer with the current window's knowledge. Include
    /// **running** in the local work calculation. Return None if the workspace
    /// or a job registry cannot be read. Missing evidence never powers off.
    pub fn finish(
        &mut self,
        ticket: Ticket,
        result: Result<Value, String>,
        now: u64,
        foreground: bool,
        work: impl FnOnce(&[String]) -> Option<Waiting>,
    ) -> Vec<Effect> {
        if self.stopped {
            return vec![];
        }
        if self.cancelling.as_ref() == Some(&ticket) {
            self.cancelling = None;
            if result.is_ok_and(|outcome| outcome == "shuttingDown") {
                self.asked(now);
            }
            return vec![];
        }
        if self.pending.as_ref() != Some(&ticket) {
            return vec![];
        }
        self.pending = None;
        self.sent = false;
        match ticket.op {
            Operation::Set(false) => {
                return match result {
                    Ok(value) if value["armed"] == false => vec![],
                    Err(e) => vec![Effect::Failed(e)],
                    _ => vec![Effect::Failed(
                        "Cannot turn off Shut down when chats finish.".into(),
                    )],
                };
            }
            Operation::Set(true) if std::mem::take(&mut self.undo_arm) => {
                self.off();
                return vec![self.issue(Operation::Set(false))];
            }
            Operation::Prepare => {
                return match result {
                    Ok(_) => vec![self.issue(Operation::Recheck)],
                    Err(error) => self.failure(error),
                };
            }
            Operation::Shutdown => {
                return match result {
                    Ok(value) if value == "running" => {
                        self.keep_waiting(now);
                        vec![]
                    }
                    Ok(value) if value == "shuttingDown" => {
                        self.asked(now);
                        vec![]
                    }
                    Err(error) => self.failure(error),
                    _ => self.failure("This computer did not shut down.".into()),
                };
            }
            _ => {}
        }
        let status = result.and_then(|value| {
            serde_json::from_value::<Status>(value)
                .map_err(|_| "Cannot read Shut down when chats finish.".to_owned())
        });
        let status = match status {
            Ok(status) => status,
            Err(error) if ticket.op == Operation::Set(true) => return self.failure(error),
            Err(_) => {
                // Failed polling must not count down on stale evidence.
                if self.on() {
                    self.keep_waiting(now);
                }
                return vec![];
            }
        };
        if !status.armed {
            self.off();
            return if ticket.op == Operation::Set(true) {
                vec![Effect::Failed(
                    "Cannot turn on Shut down when chats finish.".into(),
                )]
            } else {
                vec![]
            };
        }
        let Some(waiting) = work(&status.running) else {
            self.keep_waiting(now);
            return vec![];
        };
        self.waiting = waiting;
        // Guard against a stale or incomplete window registry independently.
        self.waiting.chats = self
            .waiting
            .chats
            .max(status.running.iter().collect::<HashSet<_>>().len());
        if self.waiting.busy() {
            self.keep_waiting(now);
            return vec![];
        }
        if ticket.op == Operation::Recheck {
            return vec![self.issue(Operation::Shutdown)];
        }
        if let Phase::Counting { until } = self.phase {
            if now >= until {
                return self.shut_down_now();
            }
            self.next = Some(until.min(now.saturating_add(COUNT_EVERY_MS)));
            return vec![];
        }
        self.phase = Phase::Counting {
            until: now.saturating_add(COUNTDOWN_MS),
        };
        self.next = Some(now.saturating_add(COUNT_EVERY_MS));
        if !foreground
            && self
                .alerted
                .is_none_or(|at| now.saturating_sub(at) >= COUNTDOWN_MS)
        {
            self.alerted = Some(now);
            vec![Effect::Notify(Notice::shutdown())]
        } else {
            vec![]
        }
    }
}
