//! Decision logic only. Power and notification commands are dispatched only
//! by the native adapter. Tests drive effects without touching system services.
use crate::plural;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const COUNTDOWN_MS: u64 = 60_000;
const WATCH_MS: u64 = 2_000;
const COUNT_MS: u64 = 1_000;
const SHUTDOWN_WAIT_MS: u64 = 120_000;
pub const RESET_WAIT_MS: u64 = 5 * 3_600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Waiting {
    pub chats: usize,
    pub workflows: usize,
}
impl Waiting {
    pub fn busy(&self) -> bool {
        self.chats > 0 || self.workflows > 0
    }
    pub fn text(&self) -> String {
        let mut parts = vec![];
        if self.chats > 0 {
            parts.push(plural(self.chats, "chat", "chats"))
        }
        if self.workflows > 0 {
            parts.push(plural(self.workflows, "workflow", "workflows"))
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("Waiting for {}", parts.join(" and "))
        }
    }
}

/// A queued message takes precedence over a usage reset. Queues on idle
/// conversations do not keep the computer awake. The caller resolves which
/// computer owns each reply, queue and automatic continuation.
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    pub queued: bool,
    pub replying: bool,
    pub continues_here: bool,
    pub plan: Option<Continue>,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Continue {
    pub disabled: bool,
    pub held: bool,
    pub reset: Option<u64>,
}
impl Continue {
    pub fn soon(&self, now: u64) -> bool {
        !self.disabled
            && !self.held
            && self
                .reset
                .is_none_or(|at| at.saturating_sub(now) <= RESET_WAIT_MS)
    }
}
impl Work {
    pub fn unfinished(&self, now: u64) -> bool {
        if self.queued {
            self.replying
        } else {
            self.continues_here && self.plan.is_some_and(|plan| plan.soon(now))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum State {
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
impl State {
    pub fn next(self, armed: bool, busy: bool, now: u64) -> Self {
        if matches!(self, Self::Shutting { .. }) {
            return self;
        }
        if !armed {
            return Self::Off;
        }
        if busy {
            return Self::Watching;
        }
        if matches!(self, Self::Counting { .. }) {
            return self;
        }
        Self::Counting {
            until: now.saturating_add(COUNTDOWN_MS),
        }
    }
    pub fn title(self, now: u64) -> Option<String> {
        match self {
            Self::Counting { until } => {
                let seconds = until.saturating_sub(now).div_ceil(1_000);
                Some(format!(
                    "Shutting down in {}:{:02}",
                    seconds / 60,
                    seconds % 60
                ))
            }
            Self::Shutting { .. } => Some("Shutting down…".into()),
            _ => None,
        }
    }
    pub fn on(self) -> bool {
        !matches!(self, Self::Off)
    }
    pub fn countdown(self) -> bool {
        matches!(self, Self::Counting { .. } | Self::Shutting { .. })
    }
    pub fn can_cancel(self) -> bool {
        self.on() && !matches!(self, Self::Shutting { asked: true })
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Status {
    armed: bool,
    running: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Restore,
    Poll,
    Arm,
    Disarm,
    Work,
    Prepare,
    Confirm,
    Submit,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ticket {
    epoch: u64,
    pub op: Operation,
}
#[derive(Debug)]
pub(crate) enum Effect {
    Call(Ticket, &'static str, Value),
    CheckWork(Ticket, Vec<String>),
    Prepare(Ticket),
    Notify,
    Warning(String),
}

#[derive(Default)]
pub struct Watch {
    pub state: State,
    pub waiting: Waiting,
    pub now: u64,
    epoch: u64,
    pending: Option<Operation>,
    due: Option<u64>,
    alerted: Option<u64>,
    running: Vec<String>,
}
impl Watch {
    pub fn title(&self) -> String {
        let mut label = String::from("Shut down when chats finish");
        if self.state == State::Watching && self.waiting.busy() {
            label.push_str(" · ");
            label.push_str(&self.waiting.text())
        }
        label
    }
    pub fn toggling(&self) -> bool {
        matches!(self.pending, Some(Operation::Arm | Operation::Disarm))
    }
    pub fn due(&self) -> Option<u64> {
        self.due
    }
    fn ticket(&mut self, op: Operation) -> Ticket {
        self.pending = Some(op);
        self.due = None;
        Ticket {
            epoch: self.epoch,
            op,
        }
    }
    pub(crate) fn valid(&self, ticket: Ticket) -> bool {
        ticket.epoch == self.epoch && self.pending == Some(ticket.op)
    }
    fn reset(&mut self, state: State) {
        self.epoch += 1;
        self.pending = None;
        self.due = None;
        self.state = state;
        self.waiting = Waiting::default();
        self.running.clear();
    }
    fn status(&mut self, op: Operation) -> Effect {
        Effect::Call(self.ticket(op), "shutdown_watch", serde_json::json!({}))
    }
    fn set(&mut self, armed: bool) -> Effect {
        Effect::Call(
            self.ticket(if armed {
                Operation::Arm
            } else {
                Operation::Disarm
            }),
            "set_shutdown_watch",
            serde_json::json!({"armed":armed}),
        )
    }
    fn fail(&mut self, error: String) -> Vec<Effect> {
        self.reset(State::Off);
        vec![
            self.set(false),
            Effect::Warning(error.trim_start_matches("Error: ").to_string()),
        ]
    }
    pub(crate) fn start(&mut self) -> Effect {
        self.reset(State::Off);
        self.status(Operation::Restore)
    }
    pub(crate) fn toggle(&mut self) -> Vec<Effect> {
        if self.toggling() {
            return vec![];
        }
        if self.state.on() {
            return self.cancel();
        }
        self.reset(State::Off);
        vec![self.set(true)]
    }
    pub(crate) fn cancel(&mut self) -> Vec<Effect> {
        if !self.state.can_cancel() {
            return vec![];
        }
        self.reset(State::Off);
        vec![self.set(false)]
    }
    pub(crate) fn poll(&mut self, now: u64) -> Vec<Effect> {
        if self.due.is_none_or(|t| now < t) {
            return vec![];
        }
        match self.state {
            State::Shutting { asked: true } => {
                self.reset(State::Off);
                vec![Effect::Warning("This computer did not shut down.".into())]
            }
            State::Watching | State::Counting { .. } => vec![self.status(Operation::Poll)],
            _ => vec![],
        }
    }
    pub(crate) fn finish_now(&mut self) -> Vec<Effect> {
        if !matches!(self.state, State::Counting { .. }) {
            return vec![];
        }
        self.epoch += 1;
        self.state = State::Shutting { asked: false };
        vec![Effect::Prepare(self.ticket(Operation::Prepare))]
    }
    pub(crate) fn answer(
        &mut self,
        now: u64,
        t: Ticket,
        result: Result<Value, String>,
    ) -> Vec<Effect> {
        if !self.valid(t) {
            return vec![];
        }
        self.pending = None;
        match t.op {
            Operation::Restore | Operation::Arm | Operation::Poll | Operation::Disarm => {
                let status = result.and_then(|v| {
                    serde_json::from_value::<Status>(v).map_err(|_| {
                        "The computer returned an invalid shutdown status.".to_string()
                    })
                });
                let status = match status {
                    Ok(status) => status,
                    Err(_) if t.op == Operation::Restore => return vec![],
                    Err(_) if t.op == Operation::Poll => {
                        // Never act on an old empty running list during an outage.
                        self.state = State::Watching;
                        self.due = Some(now.saturating_add(WATCH_MS));
                        return vec![];
                    }
                    Err(e) => return vec![Effect::Warning(e)],
                };
                if !status.armed {
                    self.reset(State::Off);
                    return vec![];
                }
                if t.op == Operation::Disarm {
                    return vec![Effect::Warning(
                        "Could not turn off the shutdown watch.".into(),
                    )];
                }
                self.running = status.running;
                if !self.state.on() {
                    self.state = State::Watching
                }
                vec![Effect::CheckWork(
                    self.ticket(Operation::Work),
                    self.running.clone(),
                )]
            }
            Operation::Prepare => match result {
                Err(e) => self.fail(e),
                // Local work may have restarted while saving or waiting for sync.
                Ok(_) => vec![Effect::CheckWork(
                    self.ticket(Operation::Confirm),
                    self.running.clone(),
                )],
            },
            Operation::Submit => match result {
                Ok(outcome) if outcome == "running" => {
                    self.state = State::Watching;
                    vec![self.status(Operation::Poll)]
                }
                Ok(outcome) if outcome == "shuttingDown" => {
                    self.state = State::Shutting { asked: true };
                    self.due = Some(now.saturating_add(SHUTDOWN_WAIT_MS));
                    vec![]
                }
                Ok(_) => self.fail("The computer did not confirm shutdown.".into()),
                Err(e) => self.fail(e),
            },
            Operation::Work | Operation::Confirm => vec![],
        }
    }
    pub(crate) fn work(
        &mut self,
        now: u64,
        t: Ticket,
        waiting: Waiting,
        attending: bool,
    ) -> Vec<Effect> {
        if !self.valid(t) || !matches!(t.op, Operation::Work | Operation::Confirm) {
            return vec![];
        }
        self.pending = None;
        self.waiting = waiting;
        self.now = now;
        if t.op == Operation::Confirm {
            if !waiting.busy() {
                return vec![Effect::Call(
                    self.ticket(Operation::Submit),
                    "shut_down_computer",
                    serde_json::json!({}),
                )];
            }
            self.state = State::Watching;
        }
        let next = self.state.next(true, waiting.busy(), now);
        let mut effects = vec![];
        if next != self.state
            && matches!(next, State::Counting { .. })
            && !attending
            && self
                .alerted
                .is_none_or(|t| now.saturating_sub(t) >= COUNTDOWN_MS)
        {
            self.alerted = Some(now);
            effects.push(Effect::Notify);
        }
        self.state = next;
        if let State::Counting { until } = next
            && now >= until
        {
            return self.finish_now();
        }
        self.due = Some(
            now.saturating_add(if matches!(next, State::Counting { .. }) {
                COUNT_MS
            } else {
                WATCH_MS
            }),
        );
        effects
    }
}
