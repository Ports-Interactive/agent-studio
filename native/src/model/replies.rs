//! The replies this computer runs, as the window follows them (the core's reply_feed.rs): what each
//! reports goes into its chat as it arrives, whatever shows the chat, and the app saves it itself.
//! A message goes to the app, which adds it and its reply to the chat and starts the reply
//! (sends.rs); the chat shows both at once, by the ids the window gave them.
use super::{
    chat::Chat,
    events::{Applied, Delivery, Event},
    message::{Message, Status},
    read,
    workspace::{Told, Workspace, new_id},
};
use crate::{client::Client, format, workflows};
use futures::{FutureExt, StreamExt, channel::mpsc, channel::oneshot, future::BoxFuture};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task};
use serde::Deserialize;
use serde_json::{Map, Value, json, value::RawValue};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// What a reply came to, for what follows them.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplyTold {
    /// A reply runs, which the window follows from now on.
    Began { chat: SharedString },
    /// It reported these, which its chat holds already.
    Heard {
        chat: SharedString,
        run: SharedString,
        events: Arc<Vec<Event>>,
    },
    /// It ended, and its chat is being read as the app saved it.
    Ended {
        chat: SharedString,
        run: SharedString,
        status: Status,
    },
}

impl EventEmitter<ReplyTold> for Replies {}

/// The window sends a message in this chat, which shows it and its reply at once, or as soon as a reply that only
/// waits there gave way to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sends {
    pub chat: SharedString,
}

impl EventEmitter<Sends> for Replies {}

/// A reply the window follows.
struct Followed {
    /// Its chat, which stays whole while it runs.
    chat: Entity<Chat>,
    _hearing: Task<()>,
}

/// A message to send, and how it goes (the core's `sends::Ask`).
#[derive(Clone, Debug, Default)]
pub struct Letter {
    /// The user's message, as `user_message` makes one: none answers the chat's last message again.
    pub message: Option<Value>,
    /// The model's name as the picker shows it.
    pub model_name: SharedString,
    pub compact: bool,
    pub goal: Option<Value>,
    pub review: Option<Value>,
    pub mission: Option<Value>,
    pub assistant: bool,
}

/// What became of a message. An error says why it did not go, which its chat keeps with it in the
/// reply it was to get.
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    /// The chat holds it, and its reply runs.
    Sent { run: SharedString },
    /// Another reply of the chat runs, which the app may have begun itself: nothing was sent.
    Busy,
    /// Stop was pressed before its turn came: its chat holds it, with a reply that was stopped.
    Stopped,
    /// It did not go, and its chat could not keep it either and shows none of it: it is its sender's
    /// still.
    Unkept { why: String },
}

#[derive(Deserialize)]
struct SendAnswer {
    /// `sent` or `busy`.
    kind: SharedString,
    /// The reply as the app made it.
    #[serde(default, deserialize_with = "read::maybe")]
    reply: Option<Message>,
}

/// A reply the app runs (`LiveRun`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Live {
    run_id: SharedString,
    #[serde(default)]
    conversation_id: Option<SharedString>,
    #[serde(default)]
    ended: bool,
}

/// A reply the app began by itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Began {
    conversation_id: SharedString,
    run_id: SharedString,
}

pub struct Replies {
    client: Client,
    workspace: Entity<Workspace>,
    followed: HashMap<SharedString, Followed>,
    /// Replies that run whose chat the window holds without them yet, by run.
    awaited: HashMap<SharedString, SharedString>,
    /// The reply of each chat that was asked to stop, by its run.
    stopping: HashMap<SharedString, SharedString>,
    /// The replies whose message the app has yet to take, by run, and whether each was stopped
    /// meanwhile.
    asking: HashMap<SharedString, Arc<AtomicBool>>,
    /// The chats this window sent a message in, by the run of its reply.
    sent: HashMap<SharedString, SharedString>,
}

const CLOSED: &str = "The window has closed.";

/// A message the app was asked to send, as the window holds it until the app answers.
struct Asked {
    chat: Entity<Chat>,
    id: SharedString,
    run: SharedString,
    /// The message and its reply as the chat keeps them, and which of them it shows for now.
    mine: Vec<Value>,
    shown: Vec<SharedString>,
    here: bool,
    rewound: bool,
}

/// What came of asking.
enum Came {
    To(Sent),
    /// It did not go: its chat is to keep it, with why in its reply or that it was stopped.
    Kept(Option<String>, BoxFuture<'static, Result<(), String>>),
}

/// A message of the user's as a chat keeps one (`userMessage` in src/routes/+page.svelte).
pub fn user_message(text: &str) -> Map<String, Value> {
    let message = json!({
        "id": new_id(),
        "role": "user",
        "blocks": [{ "type": "markdown", "text": text }],
        "status": "complete",
        "createdAt": format::iso(format::now()),
    });
    message.as_object().cloned().unwrap_or_default()
}

impl Replies {
    pub fn new(client: &Client, workspace: &Entity<Workspace>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |replies, _, told, cx| {
                // One the app began, and one its chat's own CLI did: the app adds either to its
                // chat.
                if matches!(&*told.event, "studio-reply" | "studio-peer-reply")
                    && let Some(began) = told.read::<Began>()
                {
                    replies.await_reply(began.run_id, began.conversation_id, cx);
                }
            })
            .detach();
            cx.subscribe(workspace, |replies, _, told, cx| match told {
                Told::Opened => replies.take_up(cx),
                Told::Taken(_) | Told::Read(_) => replies.follow_awaited(cx),
                Told::Removed(ids) => {
                    replies.awaited.retain(|_, chat| !ids.contains(chat));
                    replies.stopping.retain(|chat, _| !ids.contains(chat));
                }
                Told::Settings => {}
            })
            .detach();
            Self {
                client: client.clone(),
                workspace: workspace.clone(),
                followed: HashMap::new(),
                awaited: HashMap::new(),
                stopping: HashMap::new(),
                asking: HashMap::new(),
                sent: HashMap::new(),
            }
        })
    }

    /// Follows the replies the app runs as the window opens.
    fn take_up(&mut self, cx: &mut Context<Self>) {
        let live = self.client.call::<Vec<Live>>("live_runs", json!({}));
        cx.spawn(async move |replies, cx| {
            let Ok(live) = live.await else { return };
            let _ = replies.update(cx, |replies, cx| {
                for run in live.into_iter().filter(|run| !run.ended) {
                    if let Some(chat) = run.conversation_id {
                        replies.await_reply(run.run_id, chat, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Follows the reply of `run` once the window's copy of its chat holds it.
    fn await_reply(&mut self, run: SharedString, chat: SharedString, cx: &mut Context<Self>) {
        if self.followed.contains_key(&run) {
            return;
        }
        self.awaited.insert(run, chat.clone());
        self.workspace.update(cx, |workspace, cx| {
            if workspace.hold(&chat, cx).is_some() {
                workspace.read_again(&chat);
            }
        });
        self.follow_awaited(cx);
    }

    fn follow_awaited(&mut self, cx: &mut Context<Self>) {
        let ready: Vec<_> = self
            .awaited
            .iter()
            .filter(|(run, chat)| {
                let row = self.workspace.read(cx).row(chat);
                row.is_some_and(|row| {
                    let mut replies = row.tail().filter(|message| message.is_reply());
                    replies.any(|reply| reply.run_id.as_ref() == Some(run))
                })
            })
            .map(|(run, chat)| (run.clone(), chat.clone()))
            .collect();
        for (run, chat) in ready {
            self.awaited.remove(&run);
            self.follow(run, chat, cx);
        }
    }

    /// Follows the reply of `run` from its start, which the chat `id` holds.
    fn follow(&mut self, run: SharedString, id: SharedString, cx: &mut Context<Self>) {
        if self.followed.contains_key(&run) {
            return;
        }
        let Some(chat) = self.workspace.update(cx, |workspace, cx| {
            workspace.follows(&run, true);
            workspace.hold(&id, cx)
        }) else {
            return;
        };
        let (told, mut heard) = mpsc::unbounded();
        // Read off the window's thread, which only applies what it says.
        let sink = Arc::new(move |raw: Box<RawValue>| {
            told.unbounded_send(Delivery::read(&raw))
                .map_err(|_| "The window follows it no longer.".into())
        });
        let arguments = json!({ "runId": run });
        let end = self
            .client
            .follow::<String>("follow_run", arguments, sink)
            .shared();
        let ran = run.clone();
        let hearing = cx.spawn(async move |replies, cx| {
            let mut ended = end.clone().fuse();
            loop {
                let next = futures::select_biased! {
                    delivery = heard.next() => delivery,
                    _ = ended => None,
                };
                let Some(first) = next else { break };
                let mut events = first.events;
                // What came meanwhile is drawn with it.
                while let Ok(more) = heard.try_recv() {
                    events.extend(more.events);
                }
                let taken = replies.update(cx, |replies, cx| replies.hear(&ran, events, cx));
                if taken.is_err() {
                    return;
                }
            }
            let mut last = Vec::new();
            while let Ok(more) = heard.try_recv() {
                last.extend(more.events);
            }
            let end = end.await;
            let _ = replies.update(cx, |replies, cx| {
                replies.hear(&ran, last, cx);
                replies.ended(&ran, end, cx);
            });
        });
        let followed = Followed {
            chat,
            _hearing: hearing,
        };
        self.followed.insert(run, followed);
        cx.emit(ReplyTold::Began { chat: id });
        cx.notify();
    }

    fn hear(&mut self, run: &SharedString, events: Vec<Event>, cx: &mut Context<Self>) {
        let Some(followed) = self.followed.get(run) else {
            return;
        };
        if events.is_empty() {
            return;
        }
        let events = Arc::new(events);
        let heard = events.clone();
        let (id, applied) = followed.chat.update(cx, |chat, cx| {
            let applied = chat.hear(run, (*heard).clone());
            if applied.is_some_and(|applied| applied != Applied::Nothing) {
                cx.notify();
            }
            (chat.id.clone(), applied)
        });
        // The lists tell little of what a reply reports, and none of its answer or its calls.
        let listed = events.iter().any(|event| {
            matches!(
                event,
                Event::Question { .. }
                    | Event::Elicitation(_)
                    | Event::Compaction(_)
                    | Event::Plan(_)
                    | Event::Workflow(_)
                    | Event::UsageLimit(_)
                    | Event::BackgroundWait(_)
                    | Event::Comment {
                        interim: Some(_),
                        ..
                    }
            ) || matches!(event, Event::Tool(tool) if tool.is_rest() || !tool.agents.is_empty())
        });
        if listed && applied == Some(Applied::Changed) {
            let workspace = self.workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.refresh(&id, cx));
        }
        cx.emit(ReplyTold::Heard {
            chat: id,
            run: run.clone(),
            events,
        });
    }

    fn ended(&mut self, run: &SharedString, end: Result<String, String>, cx: &mut Context<Self>) {
        let Some(followed) = self.followed.remove(run) else {
            return;
        };
        let (id, status) = followed.chat.update(cx, |chat, cx| {
            let began = chat.reply_mut(run);
            let began = began.and_then(|reply| format::parse(&reply.created_at));
            let elapsed = began.map_or(0, |began| (format::now() - began).max(0));
            chat.end(run, end, elapsed as f64);
            cx.notify();
            let status = chat.reply_mut(run).map(|reply| reply.status);
            (chat.id.clone(), status.unwrap_or_default())
        });
        self.stops_no_more(&id, run);
        self.workspace.update(cx, |workspace, cx| {
            workspace.follows(run, false);
            workspace.refresh(&id, cx);
            // The app saved the end before it told it.
            workspace.read_again(&id);
        });
        cx.emit(ReplyTold::Ended {
            chat: id,
            run: run.clone(),
            status,
        });
        cx.notify();
    }

    /// The run of the reply the window follows in the chat `id`: of the newest, where one that handed
    /// over to the next is still saved.
    pub fn running(&self, id: &str, cx: &App) -> Option<&SharedString> {
        let followed = self.followed.iter();
        let own = followed.filter(|(_, followed)| followed.chat.read(cx).id == id);
        let newest = own.max_by_key(|(run, followed)| {
            let messages = &followed.chat.read(cx).messages;
            messages
                .iter()
                .rposition(|message| message.run_id.as_ref() == Some(*run))
        });
        newest.map(|(run, _)| run)
    }

    /// How many replies this computer runs that the window follows.
    pub fn count(&self) -> usize {
        self.followed.len()
    }

    /// Whether this computer runs the reply that runs in the chat `id`: by the account it answers
    /// with, since the chat's may be another by now.
    fn runs_here(&self, id: &str, cx: &App) -> bool {
        let workspace = self.workspace.read(cx);
        let row = workspace.row(id);
        let own = row.and_then(|row| row.running()?.settings.as_deref());
        let settings = own.or_else(|| row.map(|row| &row.settings));
        settings.is_none_or(|settings| workspace.runs_here(settings.connection_id.as_deref()))
    }

    /// Whether the reply of `run` in `chat` answers a message this window sent there. A fork has the replies
    /// it copied under their own runs.
    pub fn was_sent_here(&self, run: &str, chat: &str) -> bool {
        self.sent.get(run).is_some_and(|own| own == chat)
    }

    /// Whether the reply that runs in the chat `chat` was asked to stop. The one after it was not.
    pub fn is_stopping(&self, chat: &str, cx: &App) -> bool {
        let row = self.workspace.read(cx).row(chat);
        let asked = self.stopping.get(chat).zip(row);
        asked.is_some_and(|(run, row)| {
            let mut replies = row.tail().filter(|message| message.is_reply());
            replies.any(|reply| reply.is_running() && reply.run_id.as_ref() == Some(run))
        })
    }

    /// The reply of `run` in the chat `chat` ended, or never came: Stop was for that one alone.
    fn stops_no_more(&mut self, chat: &str, run: &str) {
        if self.stopping.get(chat).is_some_and(|asked| asked == run) {
            self.stopping.remove(chat);
        }
    }

    /// Asks the computer that runs the reply of `run` to stop it. One another computer runs is a
    /// request the relay handed it, under its run's id.
    fn cancel(&self, run: &str, here: bool) -> BoxFuture<'static, Result<(), String>> {
        match here {
            true => self
                .client
                .call::<()>("cancel_run", json!({ "runId": run })),
            false => self.client.call::<()>("cancel_asked", json!({ "id": run })),
        }
    }

    /// Sends `letter` in the chat `id`, after every change the window made before it. The chat
    /// shows the message and its reply at once. One that could not go stays there with why in its
    /// reply, or shows no more where its chat could not be saved with it (`Sent::Unkept`).
    pub fn send(
        &mut self,
        id: &SharedString,
        letter: Letter,
        cx: &mut Context<Self>,
    ) -> Task<Result<Sent, String>> {
        let held = self
            .workspace
            .update(cx, |workspace, cx| workspace.hold(id, cx));
        let Some(chat) = held else {
            let why = "This chat is gone.".into();
            return Task::ready(Ok(Sent::Unkept { why }));
        };
        let row = self.workspace.read(cx).row(id);
        // The app ends the rewind as it adds the message, and one that does not go leaves it.
        let rewound = row.is_some_and(|row| row.rewind.is_some());
        if row.is_some_and(|row| row.archived) {
            // What is sent brings a chat of History back to Active at once, as the app has it too.
            self.workspace.update(cx, |workspace, cx| {
                let back = |raw: &mut serde_json::Map<String, Value>| {
                    raw.insert("archived".into(), false.into());
                    raw.insert("updatedAt".into(), format::iso(format::now()).into());
                };
                workspace.change_chat(id, back, cx);
            });
        }
        let mut letter = letter;
        workflows::address(&mut letter, id, cx);
        let workspace = self.workspace.read(cx);
        let settings = workspace.raw_settings(id);
        let connection = chat.read(cx).settings.connection_id.clone();
        let here = workspace.runs_here(connection.as_deref());
        let label = match &connection {
            Some(connection) => workspace.settings().fleet.connection_label(connection),
            None => "This computer · CLI login".into(),
        };
        let (reply_id, run, now) = (new_id(), new_id(), format::iso(format::now()));
        self.sent.insert(run.clone(), id.clone());
        let mut reply = json!({
            "id": reply_id, "role": "assistant", "status": "running", "runId": run,
            "createdAt": now, "blocks": [], "modelName": letter.model_name,
            "executionLabel": label, "settings": settings,
        });
        if letter.compact {
            reply["compact"] = true.into();
        }
        let mine: Vec<Value> = letter.message.iter().cloned().chain([reply]).collect();
        let shown = mine
            .iter()
            .filter_map(|message| read::json::<Message>(&message.to_string()));
        let shown: Vec<Message> = shown.collect();
        cx.emit(Sends { chat: id.clone() });
        let shown = chat.update(cx, |chat, cx| {
            cx.notify();
            chat.show(shown)
        });
        self.workspace
            .update(cx, |workspace, cx| workspace.refresh(id, cx));
        let mut ask = json!({
            "conversationId": id, "replyId": reply_id, "runId": run, "at": now,
            "modelName": letter.model_name, "settings": settings,
        });
        let fields = [
            ("message", letter.message),
            ("goal", letter.goal),
            ("review", letter.review),
            ("mission", letter.mission),
            ("compact", letter.compact.then(|| true.into())),
            ("workflowAssistant", letter.assistant.then(|| true.into())),
            ("rewound", rewound.then(|| true.into())),
        ];
        for (name, value) in fields {
            if let Some(value) = value {
                ask[name] = value;
            }
        }
        // In the line of saves: after what the chat was changed to, and before any later change.
        let off = Arc::new(AtomicBool::new(false));
        self.asking.insert(run.clone(), off.clone());
        let (answers, answer) = oneshot::channel();
        let client = self.client.clone();
        let send = move || {
            // Stop pressed while it waited for its turn keeps it from going.
            let asks = !off.load(Ordering::SeqCst);
            let sent =
                asks.then(|| client.call::<SendAnswer>("send_message", json!({ "ask": ask })));
            async move {
                let answer = match sent {
                    Some(sent) => Some(sent.await),
                    None => None,
                };
                let _ = answers.send(answer);
            }
            .boxed()
        };
        self.workspace.read(cx).sends_after_saves(send, cx);
        let asked = Asked {
            chat,
            id: id.clone(),
            run,
            mine,
            shown,
            here,
            rewound,
        };
        cx.spawn(async move |replies, cx| {
            let answer = answer.await.unwrap_or_else(|_| Some(Err(CLOSED.into())));
            let came = replies.update(cx, |replies, cx| replies.answered(&asked, answer, cx));
            let outcome = match came.map_err(|_| CLOSED)? {
                Came::To(sent) => Ok(sent),
                Came::Kept(why, keeps) => {
                    let kept = keeps.await;
                    let kept = replies.update(cx, |it, cx| it.kept(&asked, why, kept, cx));
                    kept.map_err(|_| CLOSED)?
                }
            };
            let _ = replies.update(cx, |replies, cx| {
                let workspace = replies.workspace.clone();
                workspace.update(cx, |workspace, cx| workspace.refresh(&asked.id, cx));
            });
            outcome
        })
    }

    /// The app answered what it was asked: none where Stop came before the turn of the message, which
    /// was then not asked at all.
    fn answered(
        &mut self,
        asked: &Asked,
        answer: Option<Result<SendAnswer, String>>,
        cx: &mut Context<Self>,
    ) -> Came {
        let Asked { chat, id, run, .. } = asked;
        let off = self.asking.remove(run);
        let stopped = off.is_some_and(|off| off.load(Ordering::SeqCst));
        let why = match answer {
            Some(Ok(answer)) if answer.kind == "sent" => {
                chat.update(cx, |chat, _| chat.sent(&asked.shown, answer.reply));
                if asked.rewound {
                    self.workspace.update(cx, |workspace, cx| {
                        workspace.change_chat(id, |raw| _ = raw.remove("rewind"), cx);
                    });
                }
                if asked.here {
                    self.follow(run.clone(), id.clone(), cx);
                }
                if stopped {
                    // The app knew of no such reply as it was asked to stop it.
                    self.stops(id, run, asked.here, false, cx).detach();
                }
                return Came::To(Sent::Sent { run: run.clone() });
            }
            Some(Ok(_)) => {
                self.stops_no_more(id, run);
                chat.update(cx, |chat, cx| {
                    chat.unsend(&asked.shown);
                    cx.notify();
                });
                return Came::To(Sent::Busy);
            }
            Some(Err(error)) => Some(error),
            None => None,
        };
        self.stops_no_more(id, run);
        chat.update(cx, |chat, cx| {
            let end = why.clone().map_or_else(|| Ok("cancelled".into()), Err);
            chat.end(run, end, 0.);
            cx.notify();
        });
        // It stays in the chat as it is shown, for the user to send it again.
        let mut kept = asked.mine.clone();
        if let Some(reply) = kept.last_mut() {
            match &why {
                Some(why) => {
                    reply["status"] = "error".into();
                    reply["error"] = why.clone().into();
                }
                None => reply["status"] = "cancelled".into(),
            }
        }
        let keeps = self.workspace.update(cx, |workspace, _| {
            workspace.edit_chat(id, move |chat| keep_unsent(chat, kept))
        });
        Came::Kept(why, keeps)
    }

    /// Whether the chat of a message that did not go could keep it: it shows it until then, and no
    /// longer where it could not.
    fn kept(
        &mut self,
        asked: &Asked,
        why: Option<String>,
        kept: Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Result<Sent, String> {
        let Err(unkept) = kept else {
            asked
                .chat
                .update(cx, |chat, _| chat.sent(&asked.shown, None));
            return why.map_or(Ok(Sent::Stopped), Err);
        };
        asked.chat.update(cx, |chat, cx| {
            chat.unsend(&asked.shown);
            cx.notify();
        });
        // As the app holds it, whatever became of the save.
        self.workspace
            .update(cx, |workspace, _| workspace.read_again(&asked.id));
        let why = why.unwrap_or(unkept);
        Ok(Sent::Unkept { why })
    }

    /// Stops the reply that runs in the chat `id`, wherever it runs.
    pub fn stop(&mut self, id: &SharedString, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let run = self.running(id, cx).cloned().or_else(|| {
            let row = self.workspace.read(cx).row(id)?;
            row.running()?.run_id.clone()
        });
        let Some(run) = run else {
            return Task::ready(Ok(()));
        };
        if self.stopping.get(id) == Some(&run) {
            return Task::ready(Ok(()));
        }
        self.stopping.insert(id.clone(), run.clone());
        cx.notify();
        let off = self.asking.get(&run);
        if let Some(off) = off {
            off.store(true, Ordering::SeqCst);
        }
        let followed = self.followed.contains_key(&run);
        let here = followed || self.runs_here(id, cx);
        // One this computer was to run may run nowhere, which nothing else would end for a while.
        let abandoned = here && !followed && off.is_none();
        self.stops(id, &run, here, abandoned, cx)
    }

    /// Asks for the end of the reply of `run` in the chat `id`, and for that of one that may be
    /// `abandoned` where nothing runs it. Stop can be pressed again where that fails.
    fn stops(
        &self,
        id: &SharedString,
        run: &SharedString,
        here: bool,
        abandoned: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let stopped = self.cancel(run, here);
        let (client, id, run) = (self.client.clone(), id.clone(), run.clone());
        cx.spawn(async move |replies, cx| {
            let mut stopped = stopped.await;
            if abandoned && stopped.is_ok() {
                let named = json!({ "conversationId": id, "runId": run });
                let ended = client.call::<bool>("end_abandoned_reply", named);
                stopped = ended.await.map(drop);
            }
            if stopped.is_err() {
                let _ = replies.update(cx, |replies, cx| {
                    replies.stops_no_more(&id, &run);
                    if let Some(off) = replies.asking.get(&run) {
                        off.store(false, Ordering::SeqCst);
                    }
                    cx.notify();
                });
            }
            stopped
        })
    }
}

/// Keeps a message the app did not take, and its reply that says why, at the end of a saved chat,
/// whose rewind it ends as any message does.
fn keep_unsent(chat: &mut Value, unsent: Vec<Value>) -> Result<(), String> {
    if let Some(fields) = chat.as_object_mut() {
        fields.remove("rewind");
    }
    let messages = chat["messages"]
        .as_array_mut()
        .ok_or("This chat could not be read.")?;
    for message in unsent {
        if !messages.iter().any(|held| held["id"] == message["id"]) {
            messages.push(message);
        }
    }
    Ok(())
}

impl Drop for Replies {
    fn drop(&mut self) {
        // Its followers go with it: the app keeps running the replies for whoever follows next.
        self.followed.clear();
    }
}
