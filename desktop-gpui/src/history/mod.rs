//! Shared activity history, file changes and subagent views.
mod icons;
pub use icons::{tool_icon, tool_icon_name};
mod agents;
mod background;
mod changes;
mod grammar;
mod groups;
mod live;
mod timeline;
pub(crate) use background::elapsed;
pub(crate) use live::resting;
pub use timeline::{Sent, Steer};

use serde_json::Value;

/// The comparison grid shows all changed paths in one count, including
/// memories and newly-created files. Compute it alongside the run statistics
/// off the UI thread, since the saved edits may span the entire conversation.
pub fn file_totals(chat: &studio_domain::Chat) -> (usize, u64, u64) {
    let changes = changes::summarize(chat.messages.iter().map(AsRef::as_ref));
    let (mut count, mut added, mut removed) = (0, 0, 0);
    for path in changes.files.files.iter().chain(&changes.memory.files) {
        count += 1;
        added += path.added.unwrap_or(0);
        removed += path.removed.unwrap_or(0);
    }
    (count, added, removed)
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}
fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}
mod activity;
mod files;
mod footer;
mod motion;
mod panel;
#[cfg(all(test, not(target_family = "wasm")))]
mod reference;
mod results;
pub(crate) use results::{DecodedPicture, bytes as file_size, decode_picture};
mod selection;
pub(crate) use selection::file_placements;
mod state;
mod transcript;
mod ui;

pub(crate) use footer::reply_button_side;
pub use footer::{PlanProgress, plan_progress};
use gpui_kit::{AnyElement, Context, Div, EventEmitter, Image, Window};
pub use state::History;
use std::sync::Arc;
use studio_domain::{Chat, Message, Status};

#[derive(Clone, Copy)]
pub struct Style {
    pub compact: bool,
    /// A short zoomed desktop keeps reply actions on the status line.
    pub short_footer: bool,
    /// Already scaled in the surrounding chat.
    pub size: f32,
    pub motion: bool,
}
pub enum Event {
    /// A user disclosure or a requested record is changing the height of a
    /// row. Keep its reading position even when the reply was at the tail.
    Resize {
        chat_id: String,
    },
    Changed {
        chat_id: String,
        message_id: String,
    },
    Opened {
        chat_id: String,
    },
    Image {
        image: Arc<Image>,
        label: String,
    },
    Read {
        chat_id: String,
        message_id: String,
        connection_id: Option<String>,
        method: &'static str,
        args: Value,
        reply: async_channel::Sender<Result<Value, String>>,
    },
}
impl EventEmitter<Event> for History {}
pub enum Row {
    View(Div),
    Progress { index: usize, text: String },
    Reservation,
}
pub struct Part {
    pub key: String,
    pub steer: Option<Steer>,
    pub sent: Option<Sent>,
    pub since: Option<String>,
    pub heading: bool,
    pub rows: Vec<Row>,
}
#[derive(Default)]
pub struct Reply {
    pub parts: Vec<Part>,
    pub answer: String,
    pub toggles: Vec<AnyElement>,
    pub panel: Option<Div>,
    pub usage_open: bool,
    pub duration_ms: Option<u64>,
    pub missing_times: usize,
    pub wait_call: bool,
    pub has_reservation: bool,
}

/// The borrowed context for one render pass. No mutable workspace reference
/// or message contents ever escape the view in a click listener.
struct View<'a, 'app> {
    history: &'a mut History,
    chat: &'a Chat,
    message: &'a Arc<Message>,
    index: usize,
    scope: state::Scope,
    style: Style,
    status: Status,
    carried: bool,
    handovers: std::rc::Rc<agents::Handovers>,
    tools: &'a [&'a Value],
    calls: groups::Calls<'a>,
    w: &'a mut Window,
    cx: &'a mut Context<'app, History>,
}
impl View<'_, '_> {
    fn folder(&self) -> Option<&str> {
        self.chat
            .location
            .as_ref()
            .map(|location| location.path.as_str())
            .filter(|s| !s.is_empty())
    }
}

impl History {
    pub fn reply(
        &mut self,
        chat: &Chat,
        index: usize,
        style: Style,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Reply {
        let Some(message) = chat.messages.get(index) else {
            return Reply::default();
        };
        let handovers = self.observe(chat, index);
        let scope = state::Scope::reply(&chat.id, &message.id);
        let work = if timeline::Closed::eligible(message) && !self.expanded(&scope) {
            let cached = w.use_keyed_state(
                gpui_kit::SharedString::from(scope.id("folded")),
                cx,
                |_, _| timeline::Closed::read(message),
            );
            if !cached.read(cx).current(message) {
                cached.update(cx, |item, _| *item = timeline::Closed::read(message));
            }
            cached.read(cx).timeline(message)
        } else {
            timeline::Timeline::read(message)
        };
        let carried = handovers.carried(index);
        let mut view = View {
            history: self,
            chat,
            message,
            index,
            scope,
            style,
            status: message.status,
            carried,
            handovers,
            tools: &work.tools,
            calls: groups::Calls::new(&work.tools),
            w,
            cx,
        };
        let mut reply = Reply {
            answer: work.answer,
            wait_call: view.waiting().is_some(),
            duration_ms: view.handovers.durations[index].0,
            missing_times: view.handovers.durations[index].1,
            ..Default::default()
        };
        let len = work.sections.len();
        for (i, section) in work.sections.into_iter().enumerate() {
            let last = i + 1 == len;
            let settled = section.sent.is_some();
            let heading = last || !section.groups.is_empty() || settled;
            view.scope.part = section.key.clone();
            view.scope.live = message.running() && !settled;
            let mut rows = view.activity(&section.groups, last, work.limited, section.folded);
            if last && let Some(history) = activity::manual_history(message) {
                rows.push(Row::View(history));
            }
            reply.has_reservation |= rows.iter().any(|row| matches!(row, Row::Reservation));
            reply.parts.push(Part {
                key: section.key,
                steer: section.steer,
                sent: section.sent,
                since: section.since,
                heading,
                rows,
            });
        }
        view.scope.part.clear();
        view.scope.live = false;
        view.footer(&mut reply);
        reply
    }
}
