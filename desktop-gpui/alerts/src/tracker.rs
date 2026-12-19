//! The first observation is a silent baseline. Suppressed events are consumed too,
//! so changing the foreground chat or focus cannot replay an old alert.
use crate::{
    Notice,
    notice::{Subject, progress_key},
    timestamp,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use studio_domain::{ABANDONED, COPIED, Chat, INTERRUPTED, Message, Properties, Role, Status};
use studio_usage::limited_until;

pub mod monitor;

const QUESTION_GRACE: u64 = 5_000;
const NEWS: u64 = 10 * 60_000;
const SKEW: u64 = 60_000;
const MONITOR_SILENCE: u64 = 5 * 60_000;

#[derive(Default)]
pub struct Signals<'a> {
    /// The active conversation in the chat view, including on a background window.
    pub open: Option<&'a str>,
    /// Visible AND focused. Reading a sidebar dot and suppressing a toast are distinct.
    pub foreground: bool,
    /// Server hosts and browser windows leave native transport off.
    pub mute: bool,
    pub comparisons: &'a [Value],
    pub hidden: HashSet<&'a str>,
    /// Authoring assistants are unlisted but their direct questions can alert.
    pub assistants: HashSet<&'a str>,
    /// A comparison's lead can also be read by itself outside the grid.
    pub single: bool,
    pub monitored: HashSet<&'a str>,
    /// A just-completed reply can precede the computer's next Monitor report.
    pub checking: HashSet<&'a str>,
    pub run_status: HashMap<&'a str, &'a str>,
}

#[derive(Default, Debug)]
pub struct Batch {
    pub notices: Vec<Notice>,
    pub pending: usize,
    /// Absolute milliseconds since the Unix epoch. Observe again if the timer fires.
    pub next_wake: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    Running,
    Held,
    Known,
    Finished,
}

#[derive(Default)]
struct Run {
    standing: Option<Standing>,
    archived: bool,
    updated: String,
    sent: usize,
    attention: HashSet<String>,
    told: HashSet<String>,
    asked: Option<u64>,
    seen: u64,
}

impl Run {
    fn follow(&mut self, chat: &Chat, reply: &Message, monitored: bool, fresh: bool) -> bool {
        let ended = reply.status != Status::Running
            && !matches!(reply.string("error"), INTERRUPTED | COPIED | ABANDONED);
        let previously = self.standing;
        let baseline = previously == Some(Standing::Known);
        let put_away = chat.archived() && !self.archived && self.updated != chat.updated_at;
        let (standing, finishes) = if previously == Some(Standing::Finished) {
            (Standing::Finished, false)
        } else if !ended {
            (
                if baseline {
                    Standing::Known
                } else {
                    Standing::Running
                },
                false,
            )
        } else if reply.status == Status::Complete && previously == Some(Standing::Held) && put_away
        {
            (Standing::Finished, false)
        } else if reply.status == Status::Complete && monitored {
            (Standing::Held, false)
        } else if baseline || (previously.is_none() && !fresh) {
            (Standing::Known, false)
        } else {
            (Standing::Finished, true)
        };
        self.standing = Some(standing);
        self.archived = chat.archived();
        if self.updated != chat.updated_at {
            self.updated.clone_from(&chat.updated_at);
        }
        finishes
    }
}

fn latest(chat: &Chat) -> Option<&Message> {
    chat.messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant && !m.flag("idleCompact"))
        .map(|m| m.as_ref())
}

fn pending(v: &Value) -> bool {
    v["status"] == "pending"
}

pub fn awaiting_answer(reply: &Message) -> bool {
    reply.list("questions").iter().any(pending) || reply.list("elicitations").iter().any(pending)
}

fn asking_tool(reply: &Message) -> bool {
    reply.blocks.iter().filter_map(|b| b.tool()).any(|tool| {
        if tool["parentId"].as_str().is_some_and(|s| !s.is_empty()) {
            return false;
        }
        let Some(name) = tool["name"]
            .as_str()
            .and_then(|s| s.rsplit(['.', ':', '/']).next())
        else {
            return false;
        };
        [
            "AskUserQuestion",
            "request_user_input",
            "request_user_input_async",
        ]
        .iter()
        .any(|q| name.eq_ignore_ascii_case(q))
    })
}

pub fn requests_attention(reply: &Message) -> bool {
    awaiting_answer(reply) || (reply.list("questions").is_empty() && asking_tool(reply))
}

fn attention(reply: &Message) -> (Vec<(String, Subject<'static>)>, bool) {
    let questions = reply.list("questions");
    let forms = reply.list("elicitations");
    if questions.is_empty() && forms.is_empty() && asking_tool(reply) {
        return (vec![("attention".into(), Subject::Question(0))], true);
    }
    let mut keys = vec![];
    for form in forms.iter().filter(|f| pending(f)) {
        if let Some(id) = form["id"].as_str() {
            keys.push((format!("elicitation:{id}"), Subject::Form));
        }
    }
    for (index, q) in questions.iter().enumerate().filter(|(_, q)| pending(q)) {
        if index == 0 {
            keys.push(("attention".into(), Subject::Question(0)));
        } else if let Some(id) = q["id"].as_str() {
            keys.push((format!("attention:{id}"), Subject::Question(index)));
        }
    }
    (keys, false)
}

fn status<'a>(m: &Message, signals: &Signals<'a>) -> Option<&'a str> {
    signals
        .run_status
        .get(m.run_id.as_deref()?)
        .copied()
        .filter(|s| !s.is_empty())
}

fn failed(chat: &Chat, signals: &Signals<'_>) -> bool {
    latest(chat).is_some_and(|m| {
        m.status == Status::Error || (m.running() && status(m, signals) == Some("error"))
    })
}

fn needs_input(chat: &Chat, signals: &Signals<'_>, held: bool) -> bool {
    let mut waiting = false;
    for m in chat
        .messages
        .iter()
        .rev()
        .filter(|m| m.running() && !m.flag("idleCompact"))
    {
        match status(m, signals) {
            Some("complete" | "error" | "cancelled") => {}
            Some("waiting") => waiting = true,
            None if awaiting_answer(m) => waiting = true,
            _ => return false,
        }
    }
    !held || waiting
}

#[derive(Default)]
struct Rows<'a> {
    comparisons: HashMap<&'a str, &'a [Value]>,
    all: HashMap<&'a str, &'a Chat>,
    quiet: HashSet<&'a str>,
    observed: HashSet<&'a str>,
    held: HashSet<&'a str>,
}

fn members(runs: &[Value]) -> impl Iterator<Item = &str> {
    runs.iter().filter_map(|run| run["conversationId"].as_str())
}

impl<'a> Rows<'a> {
    fn new(chats: &[&'a Chat], signals: &Signals<'a>) -> Self {
        let mut rows = Self::default();
        rows.all
            .extend(chats.iter().map(|chat| (chat.id.as_str(), *chat)));
        rows.held.extend(
            signals
                .monitored
                .union(&signals.checking)
                .copied()
                .filter(|id| rows.all.get(id).is_some_and(|chat| !failed(chat, signals))),
        );
        if let Some(open) = signals.open.filter(|_| signals.foreground) {
            rows.observed.insert(open);
        }
        for group in signals.comparisons {
            let Some(runs) = group["runs"].as_array() else {
                continue;
            };
            let mut active = Vec::new();
            let shown = signals.foreground
                && !signals.single
                && signals.open.is_some()
                && members(runs).next() == signals.open;
            for id in members(runs) {
                rows.comparisons.insert(id, runs);
                if shown {
                    rows.observed.insert(id);
                }
                if let Some(chat) = rows.all.get(id)
                    && (chat.messages.iter().any(|m| m.status == Status::Running)
                        || !chat.messages.iter().any(|m| m.role == Role::Assistant)
                        || ((signals.monitored.contains(id) || signals.checking.contains(id))
                            && !latest(chat).is_some_and(|m| m.status == Status::Error)))
                {
                    active.push(id);
                }
            }
            if !active.is_empty() {
                rows.quiet
                    .extend(members(runs).filter(|id| active.len() > 1 || *id != active[0]));
            }
        }
        rows
    }

    fn pending(&self, chats: &[&Chat], signals: &Signals<'_>, now: u64) -> (usize, Option<u64>) {
        // Limit indicators can expire without a chat edit. The continuation
        // scheduler need not be active, e.g. after "Don't continue".
        let mut wake = None;
        let mut at_limit = |chat: &Chat| {
            let Some(at) = limited_until(chat).filter(|&at| at > now) else {
                return false;
            };
            if at != u64::MAX {
                wake = Some(wake.map_or(at, |previous: u64| previous.min(at)));
            }
            true
        };
        let held = |chat: &Chat| self.held.contains(chat.id.as_str());
        let pending = chats
            .iter()
            .filter(|chat| {
                let id = chat.id.as_str();
                if chat.archived() || signals.hidden.contains(id) {
                    return false;
                }
                let Some(runs) = self.comparisons.get(id) else {
                    return needs_input(chat, signals, held(chat) || at_limit(chat));
                };
                if members(runs).next() != Some(id) {
                    return false;
                }
                let mut waiting = None;
                let mut active = None;
                let mut limited = None;
                let mut monitored = false;
                for member in members(runs) {
                    let Some(&sibling) = self.all.get(member) else {
                        continue;
                    };
                    monitored |= held(sibling);
                    if signals.hidden.contains(member) {
                        continue;
                    }
                    if let Some(last) = sibling
                        .messages
                        .last()
                        .filter(|m| m.status == Status::Running)
                    {
                        active.get_or_insert(sibling);
                        if awaiting_answer(last) {
                            waiting.get_or_insert(sibling);
                        }
                    }
                    if at_limit(sibling) {
                        limited.get_or_insert(sibling);
                    }
                }
                let live = waiting.or(active);
                let face = live.or(limited).unwrap_or(chat);
                needs_input(
                    face,
                    signals,
                    monitored || (live.is_none() && limited.is_some()),
                )
            })
            .count();
        (pending, wake)
    }
}

pub fn listed_pending<'a>(
    chats: impl IntoIterator<Item = &'a Chat>,
    signals: &Signals<'_>,
    now: u64,
) -> usize {
    let chats = chats.into_iter().collect::<Vec<_>>();
    Rows::new(&chats, signals).pending(&chats, signals, now).0
}

pub struct Tracker {
    started: u64,
    snapshot: u64,
    runs: HashMap<String, Run>,
    unread: HashMap<String, String>,
    held: HashSet<String>,
}

impl Tracker {
    pub fn new(now: u64) -> Self {
        Self {
            started: now,
            snapshot: 0,
            runs: HashMap::new(),
            unread: HashMap::new(),
            held: HashSet::new(),
        }
    }
    pub fn unseen(&self, id: &str) -> bool {
        self.unread.contains_key(id)
    }
    /// Keep interim dots while a turn runs. When it ends, wait for
    /// the Monitor verdict from every member of the comparison.
    pub fn shows_dot(&self, ids: &[&str], live: bool, limited: bool) -> bool {
        !limited
            && ids.iter().any(|&id| self.unseen(id))
            && (live || !ids.iter().any(|id| self.held.contains(*id)))
    }
    pub fn mark_read(&mut self, id: &str) -> bool {
        self.unread.remove(id).is_some()
    }
    pub fn unread(&self) -> &HashMap<String, String> {
        &self.unread
    }
    pub fn reset(&mut self, now: u64) {
        *self = Self::new(now);
    }

    pub fn observe<'a>(
        &mut self,
        chats: impl IntoIterator<Item = &'a Chat>,
        signals: &Signals<'_>,
        now: u64,
    ) -> Batch {
        let chats = chats.into_iter().collect::<Vec<_>>();
        let rows = Rows::new(&chats, signals);
        self.held.clear();
        self.held
            .extend(rows.held.iter().copied().map(str::to_owned));
        let (pending, next_wake) = rows.pending(&chats, signals, now);
        let mut batch = Batch {
            pending,
            next_wake,
            ..Batch::default()
        };
        let ready = self.snapshot != 0;
        self.snapshot += 1;
        self.unread.retain(|id, _| {
            rows.all.contains_key(id.as_str()) && Some(id.as_str()) != signals.open
        });
        for chat in &chats {
            let id = chat.id.as_str();
            let Some((reply, run)) = latest(chat).and_then(|m| Some((m, m.run_id.as_deref()?)))
            else {
                self.mark_read(id);
                continue;
            };
            if signals.checking.contains(id) {
                if let Some(previous) = self.runs.get_mut(run) {
                    previous.seen = self.snapshot;
                }
                continue;
            }
            if self.unread.get(id).is_some_and(|shown| shown != run) {
                self.mark_read(id);
            }
            let tracked = if let Some(tracked) = self.runs.get_mut(run) {
                tracked
            } else {
                self.runs.entry(run.into()).or_default()
            };
            let old = tracked.standing.is_some();
            tracked.seen = self.snapshot;
            let fresh = ready
                && !old
                && timestamp(&reply.created_at).is_some_and(|start| {
                    start >= self.started.saturating_sub(SKEW) && start <= now
                });
            let finishes = tracked.follow(chat, reply, signals.monitored.contains(id), fresh);
            let running = tracked.standing == Some(Standing::Running);
            let interim = reply.list("interim");
            let sent = interim.len();
            if (finishes || (running && (old || fresh) && sent > tracked.sent))
                && signals.open != Some(id)
            {
                self.unread.insert(chat.id.clone(), run.to_owned());
            }
            tracked.sent = sent;

            let eligible = ready && (old || fresh);
            let audible = eligible
                && !signals.mute
                && (!signals.hidden.contains(id) || signals.assistants.contains(id))
                && !rows.observed.contains(id);
            let announce = audible && !signals.hidden.contains(id) && !rows.quiet.contains(id);
            if finishes && announce {
                batch
                    .notices
                    .push(Notice::chat(chat, reply, run, "terminal", Subject::End));
            }
            if !running {
                continue;
            }
            let (keys, provisional) = attention(reply);
            for (key, subject) in keys {
                if tracked.attention.contains(&key) {
                    continue;
                }
                if eligible && provisional {
                    let due = tracked
                        .asked
                        .get_or_insert(now)
                        .saturating_add(QUESTION_GRACE);
                    if now < due {
                        batch.next_wake = Some(batch.next_wake.map_or(due, |old| old.min(due)));
                        continue;
                    }
                }
                if audible {
                    batch
                        .notices
                        .push(Notice::chat(chat, reply, run, &key, subject));
                }
                tracked.attention.insert(key);
            }
            let mut news = None;
            for message in interim {
                let Some(at) = message["at"].as_str().and_then(timestamp) else {
                    continue;
                };
                if at.saturating_add(NEWS) <= now || at >= now.saturating_add(SKEW) {
                    continue;
                }
                let Some(item) = message["id"].as_str() else {
                    continue;
                };
                let key = progress_key(item);
                if tracked.told.insert(key.clone()) {
                    news = Some((key, item));
                }
            }
            if announce && let Some((key, item)) = news {
                batch.notices.push(Notice::chat(
                    chat,
                    reply,
                    run,
                    &key,
                    Subject::Progress(item),
                ));
            }
        }
        // Bound only the historical identity cache, as in the original window.
        // Every currently visible run and all user content remain intact.
        let capacity = 2048.max(chats.len().saturating_mul(2));
        if self.runs.len() > capacity {
            let mut ages = self.runs.values().map(|r| r.seen).collect::<Vec<_>>();
            let position = ages.len() - capacity;
            let cutoff = *ages.select_nth_unstable(position).1;
            self.runs.retain(|_, run| run.seen >= cutoff);
        }
        batch
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportState {
    Said,
    Silent,
    Awaited,
    Anew,
}

struct Report {
    at: u64,
    start: Option<String>,
    chats: HashSet<String>,
}

/// Relay-time Monitor reports. A new host session ends the preceding one's watches.
pub struct MonitorReports {
    since: u64,
    computers: HashMap<String, Report>,
}
impl MonitorReports {
    pub fn new(since: u64) -> Self {
        Self {
            since,
            computers: HashMap::new(),
        }
    }
    pub fn hear<'a>(
        &mut self,
        computer: &str,
        chats: impl IntoIterator<Item = &'a str>,
        at: u64,
        start: Option<&str>,
    ) {
        if self.computers.get(computer).is_some_and(|old| old.at > at) {
            return;
        }
        self.computers.insert(
            computer.to_owned(),
            Report {
                at,
                start: start.map(str::to_owned),
                chats: chats.into_iter().map(str::to_owned).collect(),
            },
        );
    }
    pub fn start(&self, computer: &str) -> Option<&str> {
        self.computers.get(computer)?.start.as_deref()
    }
    pub fn keeper(&self, chat: &str, now: u64) -> Option<&str> {
        self.computers
            .iter()
            .find(|(_, r)| now.saturating_sub(r.at) < MONITOR_SILENCE && r.chats.contains(chat))
            .map(|(id, _)| id.as_str())
    }
    pub fn monitored(&self, now: u64) -> HashSet<&str> {
        self.computers
            .values()
            .filter(|r| now.saturating_sub(r.at) < MONITOR_SILENCE)
            .flat_map(|r| r.chats.iter().map(String::as_str))
            .collect()
    }
    pub fn state(&self, computer: &str, now: u64, start: Option<&str>) -> ReportState {
        let Some(r) = self.computers.get(computer) else {
            return if now.saturating_sub(self.since) < MONITOR_SILENCE {
                ReportState::Awaited
            } else {
                ReportState::Silent
            };
        };
        if now.saturating_sub(r.at) >= MONITOR_SILENCE {
            return ReportState::Silent;
        }
        if start
            .zip(r.start.as_deref())
            .is_some_and(|(before, after)| before != after)
        {
            ReportState::Anew
        } else {
            ReportState::Said
        }
    }
}
