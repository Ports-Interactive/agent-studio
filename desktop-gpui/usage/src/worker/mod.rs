//! One reporter per open workspace. The native worker sees immutable chat
//! snapshots. The browser sends usage-only deltas to a separate WASM instance.
use crate::{
    CostChoices, CostFacts, CostReport, LimitChanges, LimitEstimator, TimeReport, UsageSnapshot,
    time_report,
};
use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use studio_domain::{Chat, Fleet, Message, Role};

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(any(target_family = "wasm", test))]
mod project;
#[cfg(test)]
mod tests;
#[cfg(any(target_family = "wasm", test))]
mod wire;
#[cfg(target_family = "wasm")]
#[doc(hidden)]
pub use wire::ReportEndpoint;

/// Sync supplies the current set of IDs in workspace order plus only the chats
/// that changed. Use a full initial set after Clear or on a new worker.
pub enum ReportAction {
    Sync {
        id: u64,
        changed: Vec<Arc<Chat>>,
        order: Vec<String>,
        fleet: Arc<Fleet>,
        live: Vec<UsageSnapshot>,
        now_ms: u64,
    },
    Cost {
        id: u64,
        choices: CostChoices,
        colors: HashMap<String, String>,
        plot_width: usize,
    },
    /// Summarize only the conversation visible in the Usage panel.
    Spend {
        id: u64,
        chat: Arc<Chat>,
    },
    /// Read one clicked reply against the preceding message counters and
    /// adjacent Claude cost readings in this immutable conversation.
    Inspect {
        id: u64,
        chat: Arc<Chat>,
        reply_id: String,
    },
    Time {
        id: u64,
        chat: Arc<Chat>,
        reply_id: Option<String>,
    },
    Clear,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ReportEvent {
    Limits { id: u64, changes: LimitChanges },
    Cost { id: u64, report: Box<CostReport> },
    Time { id: u64, report: Box<TimeReport> },
    Spend { id: u64, spend: crate::ChatSpend },
    Receipt { id: u64, receipt: Receipt },
    Error { id: u64, message: String },
}

/// Only the summary needed in an expanded footer crosses back to the UI.
/// Leave the full time ledger and call details on the worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyBreakdown {
    pub elapsed: u64,
    pub requests: Option<String>,
    pub detailed: bool,
    pub parts: Vec<crate::TimePart>,
}

impl ReplyBreakdown {
    fn read(message: &Arc<Message>) -> Self {
        let report = time_report(std::slice::from_ref(message), None);
        Self {
            elapsed: report.ms,
            requests: (report.requests > 0).then(|| crate::requests_text(&report)),
            detailed: report.has_details(),
            parts: report.parts,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub tokens: crate::ReplyTokens,
    pub cost_usd: Option<f64>,
    pub time: Box<ReplyBreakdown>,
}

fn receipt(id: u64, chat: &Chat, reply_id: &str, timed: Option<&Arc<Message>>) -> ReportEvent {
    use studio_domain::{Properties, Provider};
    let Some(index) = chat
        .messages
        .iter()
        .position(|m| m.role == Role::Assistant && m.id == reply_id)
    else {
        return ReportEvent::Error {
            id,
            message: "Reply not found.".into(),
        };
    };
    let message = &chat.messages[index];
    let provider = message.settings.as_ref().unwrap_or(&chat.settings).provider;
    let previous = chat.messages[..index]
        .iter()
        .rev()
        .filter(|m| m.role == Role::Assistant)
        .map(|m| m.get("usage"))
        .find(|usage| !usage["input"].is_null());
    let usage = message.get("usage");
    let tokens = crate::reply_tokens(provider, usage, previous);
    let own = if provider == Provider::Claude {
        crate::claude_costs(&chat.messages).get(reply_id).copied()
    } else {
        None
    };
    let cost_usd = own.or_else(|| usage["costUsd"].as_f64());
    ReportEvent::Receipt {
        id,
        receipt: Receipt {
            tokens,
            cost_usd,
            time: Box::new(ReplyBreakdown::read(timed.unwrap_or(message))),
        },
    }
}

struct Request {
    generation: usize,
    action: ReportAction,
}
struct Control {
    inbox: Sender<Request>,
    generation: Arc<AtomicUsize>,
}
impl Drop for Control {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.inbox.close();
    }
}

#[derive(Clone)]
pub struct ReportWorker(Arc<Control>);
impl ReportWorker {
    pub fn new() -> Result<(Self, Receiver<ReportEvent>), String> {
        let (inbox, actions) = async_channel::unbounded();
        let (outbox, events) = async_channel::unbounded();
        let generation = Arc::new(AtomicUsize::new(0));
        #[cfg(not(target_family = "wasm"))]
        native::start(actions, outbox, generation.clone())?;
        #[cfg(target_family = "wasm")]
        browser::start(actions, outbox, generation.clone())?;
        Ok((Self(Arc::new(Control { inbox, generation })), events))
    }

    /// Nonblocking. Clear makes pending work stale synchronously. Callers
    /// should also discard events already received from the old workspace.
    pub fn send(&self, action: ReportAction) -> Result<(), String> {
        let generation = if matches!(action, ReportAction::Clear) {
            self.0
                .generation
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1)
        } else {
            self.0.generation.load(Ordering::Acquire)
        };
        self.0
            .inbox
            .try_send(Request { generation, action })
            .map_err(|_| "The report worker is unavailable.".to_owned())
    }
}

#[derive(Default)]
struct Reports {
    estimator: LimitEstimator,
    order: Vec<String>,
    fleet: Arc<Fleet>,
    live: Vec<UsageSnapshot>,
    now_ms: u64,
    loaded: bool,
    dirty: bool,
    open: bool,
    facts: Option<CostFacts>,
}
impl Reports {
    fn put(&mut self, chat: &Chat) {
        self.dirty |= self.estimator.put(chat);
    }
    fn sync(
        &mut self,
        id: u64,
        order: Vec<String>,
        fleet: Arc<Fleet>,
        live: Vec<UsageSnapshot>,
        now_ms: u64,
    ) -> ReportEvent {
        let ordered = order == self.order;
        if !ordered || self.dirty {
            let present = order.iter().map(String::as_str).collect::<HashSet<_>>();
            self.estimator.retain(|id| present.contains(id));
            self.open = self.estimator.has_open();
        }
        let changed = !self.loaded
            || !ordered
            || self.dirty
            || (self.open && now_ms != self.now_ms)
            || !(Arc::ptr_eq(&self.fleet, &fleet) || self.fleet == fleet)
            || self.live != live;
        self.order = order;
        self.fleet = fleet;
        self.live = live;
        self.now_ms = now_ms;
        self.loaded = true;
        self.dirty = false;
        let changes = if changed {
            self.facts = None;
            self.estimator
                .estimate(&self.order, &self.fleet, &self.live, self.now_ms)
        } else {
            LimitChanges {
                weights: self.estimator.current().weights.clone(),
                ..Default::default()
            }
        };
        ReportEvent::Limits { id, changes }
    }
    fn cost(
        &mut self,
        id: u64,
        choices: CostChoices,
        colors: HashMap<String, String>,
        plot_width: usize,
    ) -> ReportEvent {
        if !self.loaded {
            return ReportEvent::Error {
                id,
                message: "Waiting for usage records.".into(),
            };
        }
        let facts = self.facts.get_or_insert_with(|| {
            self.estimator
                .cost_facts(&self.order, &self.fleet, &self.live, self.now_ms)
        });
        let report = facts.report(&choices, &self.fleet, &colors, self.now_ms, plot_width);
        ReportEvent::Cost {
            id,
            report: Box::new(report),
        }
    }
}
fn scope(messages: &[Arc<Message>], reply_id: Option<&str>) -> Option<(Option<usize>, usize)> {
    let id = reply_id?;
    let index = messages.iter().position(|m| m.id == id)?;
    Some((
        messages[..index].iter().rposition(|m| m.role == Role::User),
        index,
    ))
}
fn respond_time(id: u64, messages: &[Arc<Message>], folder: Option<&str>) -> ReportEvent {
    ReportEvent::Time {
        id,
        report: Box::new(time_report(messages, folder)),
    }
}
