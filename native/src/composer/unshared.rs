//! Messages queued behind a reply of a computer that sends no queued message itself, as its app or the
//! relay is older than the queue every device shares (`sendsQueued` in src/routes/+page.svelte). This
//! computer sends those written on it once that reply completes, with a window or without. The app
//! sends all the others (the core's sends/watch.rs).
use super::{
    images::Attached,
    queue,
    send::{Post, deliver, sync_now, tell, unsent},
    standing::can_send,
};
use crate::{
    client::Host,
    model::{
        HasModel, Row, Sent, Status,
        settings::{QueuedMessage, list_of},
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, time::Duration};

/// How long a message waits that another reply of its chat was ahead of, of which this window has yet
/// to hear.
const AGAIN: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Unshared {
    /// The messages on their way to their chats. Each is held in the queue until its chat has it, so
    /// that an app that ends meanwhile neither loses it nor sends it twice.
    going: HashSet<SharedString>,
}

struct Following(Entity<Unshared>);

impl Global for Following {}

/// What a chat's queue does now (`queueStep`).
#[derive(Debug, PartialEq)]
enum Step {
    Wait,
    Send(Box<QueuedMessage>),
    /// The reply they waited for did not complete, or they name things of another account or are for a
    /// sub-agent, which such a computer knows nothing of: they come back to the composer once the chat is open.
    Hold(Vec<SharedString>),
}

/// Follows the queues from now on.
pub fn follow_queues(cx: &mut App) {
    let model = cx.model().clone();
    let following = cx.new(|cx: &mut Context<Unshared>| {
        cx.observe(&model.workspace, |this, _, cx| this.look(cx))
            .detach();
        cx.observe(&model.accounts, |this, _, cx| this.look(cx))
            .detach();
        cx.observe(&model.replies, |this, _, cx| this.look(cx))
            .detach();
        cx.observe(&model.link, |this, _, cx| this.look(cx))
            .detach();
        Unshared::default()
    });
    cx.set_global(Following(following));
}

/// Whether the queued message `id` is on its way to its chat, where nobody takes it back any more.
pub fn is_going(id: &str, cx: &App) -> bool {
    let following = cx.try_global::<Following>();
    following.is_some_and(|following| following.0.read(cx).going.contains(id))
}

/// Whether this computer sends messages of its own behind the reply that runs in the chat of `row`.
pub fn sends_behind(row: &Row, cx: &App) -> bool {
    row.running().is_some() && !waiting(row, cx).is_empty()
}

/// The messages of the chat of `row` that go from here and by themselves, the oldest first.
fn waiting(row: &Row, cx: &App) -> Vec<QueuedMessage> {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let Some(here) = workspace.installation() else {
        return Vec::new();
    };
    let Host::Other(host) = workspace.host_of(row.settings.connection_id.as_deref()) else {
        return Vec::new();
    };
    let mut peers = model.accounts.read(cx).presence().iter();
    let peer = peers.find(|peer| peer.environment_id == host);
    if peer.is_none_or(|peer| peer.queues) {
        return Vec::new();
    }
    let mut queued = queue::of(workspace.settings(), &row.id);
    queued.retain(|queued| queued.from == here.id && queued.held != Some(true));
    queued
}

fn step(row: &Row, waiting: Vec<QueuedMessage>) -> Step {
    let ids = |list: &[QueuedMessage]| list.iter().map(|queued| queued.id.clone()).collect();
    if waiting.is_empty() || row.running().is_some() {
        return Step::Wait;
    }
    let last = row.last();
    if !last.is_some_and(|last| last.is_reply() && last.status == Status::Complete) {
        return Step::Hold(ids(&waiting));
    }
    let connection = &row.settings.connection_id;
    let (fit, misfit): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|queued| {
        let known = queued.mentions.is_empty() || queued.mention_connection_id == *connection;
        known && queued.about.is_none()
    });
    if !misfit.is_empty() {
        return Step::Hold(ids(&misfit));
    }
    let oldest = fit.into_iter().next();
    oldest.map_or(Step::Wait, |oldest| Step::Send(Box::new(oldest)))
}

fn change_queue(change: impl FnOnce(&mut Vec<Value>), cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let change = |raw: &mut Map<String, Value>| change(list_of(raw, "queuedMessages"));
        workspace.change_settings(change, cx);
    });
}

impl Unshared {
    fn look(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let queued = &workspace.settings().queued_messages;
        if queued.is_empty() || !workspace.is_ready() {
            return;
        }
        let mut chats: Vec<&SharedString> = Vec::new();
        for queued in queued {
            if !chats.contains(&&queued.conversation_id) {
                chats.push(&queued.conversation_id);
            }
        }
        // One at a time goes to a chat.
        chats.retain(|chat| {
            let mut mine = queued.iter().filter(|it| it.conversation_id == **chat);
            !mine.any(|queued| self.going.contains(&queued.id))
        });
        let stopping = |chat: &str| model.replies.read(cx).is_stopping(chat, cx);
        let steps: Vec<Step> = chats
            .into_iter()
            .filter(|chat| !stopping(chat))
            .filter_map(|chat| workspace.row(chat))
            .map(|row| step(row, waiting(row, cx)))
            .collect();
        for step in steps {
            match step {
                Step::Wait => {}
                Step::Hold(ids) => {
                    change_queue(|list| queue::hold(list, &ids), cx);
                    sync_now(cx);
                }
                Step::Send(queued) => {
                    if can_send(&queued.conversation_id, cx) {
                        self.send(*queued, cx);
                    }
                }
            }
        }
    }

    fn send(&mut self, queued: QueuedMessage, cx: &mut Context<Self>) {
        let id = queued.id.clone();
        self.going.insert(id.clone());
        change_queue(|list| queue::hold(list, std::slice::from_ref(&id)), cx);
        let post = Post {
            text: queued.text.to_string(),
            images: queued.images.iter().filter_map(Attached::again).collect(),
            skills: queued.skills,
            mentions: queued.mentions,
            ..Post::default()
        };
        let mut letter = post.letter();
        if let Some(message) = &mut letter.message {
            // It keeps its own, by which every device tells that it went.
            message["id"] = json!(id);
        }
        let sending = deliver(&queued.conversation_id, letter, cx);
        cx.spawn(async move |this, cx| {
            let sent = sending.await;
            if sent == Ok(Sent::Busy) {
                cx.background_executor().timer(AGAIN).await;
            }
            let _ = this.update(cx, |this, cx| {
                let ids = std::slice::from_ref(&id);
                match sent {
                    // Another reply runs there, which it waits for again.
                    Ok(Sent::Busy) => change_queue(|list| queue::free(list, ids), cx),
                    // Nothing could keep it: it stays here, held for its user.
                    Ok(Sent::Unkept { why }) => tell(unsent(&why), cx),
                    // The chat keeps one that could not go as well, with why.
                    _ => change_queue(|list| queue::remove(list, ids), cx),
                }
                this.going.remove(&id);
                sync_now(cx);
                this.look(cx);
            });
        })
        .detach();
    }
}
