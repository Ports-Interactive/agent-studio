//! Local, same-origin worker messages only. No profile, settings instructions,
//! user text or tool output is part of a usage update.
use super::*;
use serde_json::Value;
use studio_domain::{Block, Settings};

#[derive(Serialize, Deserialize)]
pub(super) enum Frame {
    Clear,
    Chat {
        id: String,
        settings: Settings,
    },
    Message {
        index: usize,
        item: Box<Message>,
    },
    Ledger {
        field: Field,
        items: Vec<Value>,
    },
    Block(Arc<Block>),
    EndChat(usize),
    Order(Vec<String>),
    Sync {
        id: u64,
        fleet: Arc<Fleet>,
        live: Vec<UsageSnapshot>,
        now_ms: u64,
    },
    Time(Option<String>),
    ReadTime(u64),
    Spend {
        id: u64,
        chat_id: String,
    },
    Inspect {
        id: u64,
        chat_id: String,
        reply_id: String,
    },
    Cost {
        id: u64,
        choices: CostChoices,
        colors: HashMap<String, String>,
        plot_width: usize,
    },
    Next,
}
#[derive(Serialize, Deserialize, Copy, Clone)]
pub(super) enum Field {
    Runs,
    Steps,
    Notes,
}
#[derive(Default)]
struct TimeInput {
    folder: Option<String>,
    messages: Vec<Arc<Message>>,
}
struct Edit {
    chat: Chat,
    current: Option<usize>,
}
impl Edit {
    fn new(id: String, settings: Settings) -> Self {
        let chat = Chat {
            id,
            settings,
            title: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            location: None,
            messages: Vec::new(),
            extra: Default::default(),
        };
        Self {
            chat,
            current: None,
        }
    }
}

#[derive(Default)]
pub struct ReportEndpoint {
    reports: Reports,
    compact: HashMap<String, Chat>,
    edit: Option<Edit>,
    order: Vec<String>,
    time: Option<TimeInput>,
    remaining: Vec<ReportEvent>,
}
const BAD: &str = "Out-of-order report data.";
const INVALID: &str = "Invalid report data.";

// Split recipient work across message turns as well. These batch sizes are a
// transfer granularity, never a limit on reports, messages, rows or tool text.
const PAGE: usize = 128;
fn take_tail<T>(items: &mut Vec<T>) -> Vec<T> {
    if items.len() <= PAGE {
        Vec::new()
    } else {
        items.split_off(items.len() - PAGE)
    }
}
fn take_spans<T>(items: &mut Option<Vec<T>>) -> Option<Vec<T>> {
    items.as_mut().map(take_tail).filter(|v| !v.is_empty())
}
fn append_spans<T>(a: &mut Option<Vec<T>>, b: Option<Vec<T>>) {
    if let Some(items) = b {
        a.get_or_insert_with(Vec::new).extend(items);
    }
}

impl ReportEvent {
    pub(super) fn split(&mut self) -> Option<Self> {
        match self {
            ReportEvent::Limits { id, changes } => {
                let runs = take_tail(&mut changes.runs);
                let chats = take_tail(&mut changes.chats);
                if runs.is_empty() && chats.is_empty() {
                    return None;
                }
                Some(Self::Limits {
                    id: *id,
                    changes: LimitChanges {
                        runs,
                        chats,
                        ..Default::default()
                    },
                })
            }
            ReportEvent::Time { id, report: r } => {
                let tail = TimeReport {
                    steps: take_tail(&mut r.steps),
                    notes: take_tail(&mut r.notes),
                    agents: take_tail(&mut r.agents),
                    ran: take_tail(&mut r.ran),
                    written: take_tail(&mut r.written),
                    list: take_tail(&mut r.list),
                    measurements: take_tail(&mut r.measurements),
                    timeline: take_spans(&mut r.timeline),
                    step_spans: take_spans(&mut r.step_spans),
                    agent_spans: take_spans(&mut r.agent_spans),
                    ..Default::default()
                };
                if tail.steps.is_empty()
                    && tail.notes.is_empty()
                    && tail.agents.is_empty()
                    && tail.ran.is_empty()
                    && tail.written.is_empty()
                    && tail.list.is_empty()
                    && tail.measurements.is_empty()
                    && tail.timeline.is_none()
                    && tail.step_spans.is_none()
                    && tail.agent_spans.is_none()
                {
                    return None;
                }
                Some(Self::Time {
                    id: *id,
                    report: Box::new(tail),
                })
            }
            Self::Cost { .. } | Self::Receipt { .. } | Self::Spend { .. } | Self::Error { .. } => {
                None
            }
        }
    }
    pub(super) fn join(&mut self, next: ReportEvent) -> Result<(), String> {
        match (self, next) {
            (
                Self::Limits { id, changes: a },
                Self::Limits {
                    id: next,
                    changes: b,
                },
            ) if *id == next => {
                a.runs.extend(b.runs);
                a.chats.extend(b.chats);
            }
            (
                Self::Time { id, report: a },
                Self::Time {
                    id: next,
                    report: b,
                },
            ) if *id == next => {
                a.steps.extend(b.steps);
                a.notes.extend(b.notes);
                a.agents.extend(b.agents);
                a.ran.extend(b.ran);
                a.written.extend(b.written);
                a.list.extend(b.list);
                a.measurements.extend(b.measurements);
                append_spans(&mut a.timeline, b.timeline);
                append_spans(&mut a.step_spans, b.step_spans);
                append_spans(&mut a.agent_spans, b.agent_spans);
            }
            _ => return Err(BAD.into()),
        }
        Ok(())
    }
}

impl ReportEndpoint {
    /// Called by the dedicated worker, one bounded batch of local data at a time.
    /// Errors deliberately omit any serialized content.
    pub fn exchange(&mut self, text: &str) -> Result<String, String> {
        let frames: Vec<Frame> = serde_json::from_str(text).map_err(|_| INVALID)?;
        let mut event = None;
        for frame in frames {
            if event.is_some() {
                return Err(BAD.into());
            }
            event = self.apply(frame)?;
        }
        serde_json::to_string(&(event, !self.remaining.is_empty())).map_err(|_| INVALID.into())
    }
    fn message(&mut self) -> Result<&mut Message, String> {
        if let Some(time) = &mut self.time {
            return time
                .messages
                .last_mut()
                .map(Arc::make_mut)
                .ok_or_else(|| BAD.into());
        }
        let edit = self.edit.as_mut().ok_or(BAD)?;
        edit.chat
            .messages
            .get_mut(edit.current.ok_or(BAD)?)
            .map(Arc::make_mut)
            .ok_or_else(|| BAD.into())
    }

    fn apply(&mut self, frame: Frame) -> Result<Option<ReportEvent>, String> {
        if !self.remaining.is_empty() && !matches!(frame, Frame::Clear | Frame::Next) {
            return Err(BAD.into());
        }
        let mut event = match frame {
            Frame::Clear => {
                *self = Self::default();
                return Ok(None);
            }
            Frame::Next => return self.remaining.pop().map(Some).ok_or_else(|| BAD.into()),
            Frame::Chat { id, settings } => {
                if self.edit.is_some() || self.time.is_some() {
                    return Err(BAD.into());
                }
                self.edit = Some(if let Some(mut chat) = self.compact.remove(&id) {
                    chat.settings = settings;
                    Edit {
                        chat,
                        current: None,
                    }
                } else {
                    Edit::new(id, settings)
                });
                return Ok(None);
            }
            Frame::Message { index, item } => {
                if let Some(time) = &mut self.time {
                    time.messages.push(Arc::from(item));
                } else {
                    let edit = self.edit.as_mut().ok_or(BAD)?;
                    if let Some(entry) = edit.chat.messages.get_mut(index) {
                        *entry = Arc::from(item);
                    } else if index == edit.chat.messages.len() {
                        edit.chat.messages.push(Arc::from(item));
                    } else {
                        return Err(BAD.into());
                    }
                    edit.current = Some(index);
                }
                return Ok(None);
            }
            Frame::Ledger { field, items } => {
                let time = self.message()?.extra.get_mut("timeSpent").ok_or(BAD)?;
                let dest = match field {
                    Field::Runs => &mut time["timeline"]["runs"],
                    Field::Steps => &mut time["steps"],
                    Field::Notes => &mut time["notes"],
                };
                dest.as_array_mut().ok_or(BAD)?.extend(items);
                return Ok(None);
            }
            Frame::Block(block) => {
                if self.time.is_none() {
                    return Err(BAD.into());
                }
                self.message()?.blocks.push(block);
                return Ok(None);
            }
            Frame::EndChat(len) => {
                let mut chat = self.edit.take().ok_or(BAD)?.chat;
                if chat.messages.len() < len {
                    return Err(BAD.into());
                }
                chat.messages.truncate(len);
                self.reports.put(&chat);
                self.compact.insert(chat.id.clone(), chat);
                return Ok(None);
            }
            Frame::Order(items) => {
                self.order.extend(items);
                return Ok(None);
            }
            Frame::Sync {
                id,
                fleet,
                live,
                now_ms,
            } => {
                if self.edit.is_some() || self.time.is_some() {
                    return Err(BAD.into());
                }
                let order = std::mem::take(&mut self.order);
                let present = order.iter().map(String::as_str).collect::<HashSet<_>>();
                self.compact.retain(|id, _| present.contains(id.as_str()));
                self.reports.sync(id, order, fleet, live, now_ms)
            }
            Frame::Time(folder) => {
                if self.edit.is_some() || self.time.is_some() {
                    return Err(BAD.into());
                }
                self.time = Some(TimeInput {
                    folder,
                    ..Default::default()
                });
                return Ok(None);
            }
            Frame::Spend { id, chat_id } => {
                if self.edit.is_some() || self.time.is_some() {
                    return Err(BAD.into());
                }
                ReportEvent::Spend {
                    id,
                    spend: crate::chat_spend(self.compact.get(&chat_id).ok_or(BAD)?),
                }
            }
            Frame::Inspect {
                id,
                chat_id,
                reply_id,
            } => {
                if self.edit.is_some() {
                    return Err(BAD.into());
                }
                let timing = self.time.take();
                let timed = match timing.as_ref().map(|t| t.messages.as_slice()) {
                    None => None,
                    Some([item]) if item.id == reply_id && item.role == Role::Assistant => {
                        Some(item)
                    }
                    _ => return Err(BAD.into()),
                };
                receipt(id, self.compact.get(&chat_id).ok_or(BAD)?, &reply_id, timed)
            }
            Frame::ReadTime(id) => {
                let input = self.time.take().ok_or(BAD)?;
                respond_time(id, &input.messages, input.folder.as_deref())
            }
            Frame::Cost {
                id,
                choices,
                colors,
                plot_width,
            } => self.reports.cost(id, choices, colors, plot_width),
        };
        while let Some(tail) = event.split() {
            self.remaining.push(tail);
        }
        Ok(Some(event))
    }
}
