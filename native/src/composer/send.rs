//! Sending: a message in its chat, the first one of a new chat, and what a chat sends without its
//! composer: Retry, Continue after a usage limit, a plan's implementation, a goal's resume and a
//! compaction. The app adds each to its chat and runs its reply (model/replies.rs); one another
//! reply holds back waits in the queue (queue.rs). What a composer sent stays its saved draft until the
//! chat or the queue is saved with it, and comes back where neither can be (drafts/going.rs).
use super::{
    commands,
    drafts::{
        Drafts, Sending,
        saved::{Content, Key, first},
    },
    images::Attached,
    queue::{self, Choice, Returning, Waiting},
    standing::{self, can_send},
    talk,
};
use crate::{
    format, history,
    model::{
        About, Chat, ChatSettings, HasModel, Letter, Location, Mention, Message, Place, Provider,
        Reading, Row, Scratch, Sent, SkillReference, Status, names, naming, new_id, replies::Sends,
        settings::Worktree, settings::list_of, started, user_message,
    },
    sidebar,
    workflows::{self, Begun},
};
use agent_studio_core::sends::limits::CONTINUE;
use futures::{channel::oneshot, future::BoxFuture};
use gpui_kit::{App, AsyncApp, Entity, SharedString, Task};
use serde_json::{Map, Value, json};

/// What Codex's own app sends as its user has a plan implemented.
const IMPLEMENT_PLAN: &str = "Please implement the plan.";
const RESPONDING: &str =
    "This conversation is already responding. Stop it or wait for it to finish.";
/// Why nothing can wait in a queue, whose messages name the device they come back to.
const UNKNOWN: &str = "This computer is not known yet.";
const NOTHING_TO_ANSWER: &str = "The message to answer is no longer in this chat. Send it again.";
const WENT_ON: &str = "This chat went on meanwhile.";
const NO_COMPACTION: &str = "Compaction needs an idle chat without attachments, and a reply since \
    any account switch or rewind.";
/// How much of a first message names its chat until a model does.
const TITLE: usize = 80;

/// A change of a chat that is being saved.
type Saving = BoxFuture<'static, Result<(), String>>;

/// A message as it goes out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Post {
    pub text: String,
    pub images: Vec<Attached>,
    pub skills: Vec<SkillReference>,
    pub mentions: Vec<Mention>,
    pub compact: bool,
    /// A Codex goal set, resumed or cleared, or Codex's own review, in place of a turn.
    pub goal: Option<Value>,
    pub review: Option<Value>,
    /// The app goes on by itself, after a usage limit.
    pub after_limit: bool,
    /// The sub-agent it is about, and the box on that one's page that held it.
    pub about: Option<About>,
    pub held_by: Option<Key>,
    /// What its composer held, which it holds again where nothing can keep this.
    pub written: Content,
    /// What its writer saw its chat go on with, before its images were kept or a reply held it back;
    /// none for one the window writes.
    pub choice: Option<Choice>,
}

impl Post {
    fn of(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }

    /// Whose draft it was as it was sent in the chat `chat`.
    fn key(&self, chat: &str) -> Key {
        self.held_by.clone().unwrap_or_else(|| Key::chat(chat))
    }

    /// The message as its chat keeps it (`userMessage`).
    fn message(&self) -> Value {
        let mut message = user_message(&self.text);
        if let Some(about) = &self.about {
            message.insert("about".into(), json!(about));
        }
        if self.after_limit {
            message.insert("sentBy".into(), "limit".into());
        }
        for (name, list) in [
            ("skills", json!(self.skills)),
            ("mentions", json!(self.mentions)),
            ("images", json!(self.images)),
        ] {
            if list.as_array().is_some_and(|list| !list.is_empty()) {
                message.insert(name.into(), list);
            }
        }
        Value::Object(message)
    }

    pub(super) fn letter(&self) -> Letter {
        Letter {
            message: Some(self.message()),
            compact: self.compact,
            goal: self.goal.clone(),
            review: self.review.clone(),
            ..Letter::default()
        }
    }
}

/// Sends `letter` in the chat `chat`, which comes back from History and is dated now, and can no longer
/// take back a rewind once it went.
pub(super) fn deliver(
    chat: &SharedString,
    mut letter: Letter,
    cx: &mut App,
) -> Task<Result<Sent, String>> {
    let model = cx.model().clone();
    let row = model.workspace.read(cx).row(chat);
    let settings = row.map(|row| row.settings.clone()).unwrap_or_default();
    if row.is_some_and(|row| row.archived) {
        // Its card among the chats that are back leaves for that.
        sidebar::acts_on(std::slice::from_ref(chat), cx);
    }
    letter.model_name = names::sent_model_name(&settings, cx);
    model.workspace.update(cx, |workspace, cx| {
        let goes_on = |raw: &mut Map<String, Value>| {
            if raw.get("archived").is_some_and(|it| *it != false) {
                raw.insert("archived".into(), false.into());
            }
            raw.insert("updatedAt".into(), format::iso(format::now()).into());
        };
        workspace.change_chat(chat, goes_on, cx);
    });
    // Its workflow's tools go with every message of an assistant's or an orchestrator's chat.
    match workflows::role(chat, cx) {
        Some(workflows::Role::Orchestrator(run)) if letter.mission.is_none() => {
            letter.mission = Some(orchestrates(&run));
        }
        Some(workflows::Role::Assistant) => letter.assistant = true,
        _ => {}
    }
    let sending = model
        .replies
        .update(cx, |replies, cx| replies.send(chat, letter, cx));
    let chat = chat.clone();
    cx.spawn(async move |cx| {
        let sent = sending.await;
        if !matches!(sent, Ok(Sent::Busy | Sent::Unkept { .. })) {
            cx.update(|cx| super::returned::ends(&chat, cx));
        }
        sent
    })
}

/// What the window says of a message that went nowhere.
pub(super) fn unsent(why: &str) -> String {
    format!("The message was not sent: {why}")
}

fn orchestrates(run: &SharedString) -> Value {
    json!({ "runId": run, "role": "orchestrator" })
}

/// What the composer of `key` held leaves it with `post`. `from` is the new chat it was, or one to go
/// on in where its chat is deleted meanwhile.
fn goes(key: &Key, post: &Post, from: Option<Scratch>, cx: &mut App) -> Sending {
    let (drafts, written) = (Drafts::of(cx), post.written.clone());
    drafts.update(cx, |drafts, cx| drafts.goes(key, written, from, cx))
}

fn went(sending: Sending, cx: &mut App) {
    Drafts::of(cx).update(cx, |drafts, cx| drafts.went(sending, cx));
}

/// Puts what was sent from the composer of the chat `chat` back in it: in a new chat, where another
/// device deleted that one.
fn comes_back(chat: &SharedString, sending: Sending, why: String, cx: &mut App) {
    let workspace = cx.model().workspace.read(cx);
    let gone = workspace.row(chat).is_none();
    if gone && workspace.deleted_here(chat) {
        return went(sending, cx);
    }
    Drafts::of(cx).update(cx, |drafts, cx| drafts.comes_back(sending, gone, cx));
    tell(why, cx);
}

/// A new chat in the place of the chat `chat`, with its settings.
fn beside(chat: &str, cx: &App) -> Option<Scratch> {
    let workspace = cx.model().workspace.read(cx);
    let row = workspace.row(chat)?;
    let location = row.project();
    let settings = workspace.settings();
    let computer = location
        .as_ref()
        .map(|location| settings.fleet.computer_of(location));
    let last_branch = location.as_ref();
    let last_branch = last_branch.and_then(|at| settings.preferences.last_branch(at));
    Some(Scratch {
        id: new_id(),
        computer: computer.unwrap_or_default(),
        location,
        settings: row.settings.clone(),
        created_at: format::now(),
        last_branch,
        ..Scratch::default()
    })
}

/// Sends `post`, which the composer of the chat `chat` held. One another reply of the chat holds back,
/// such as one its CLI began by itself, waits in the queue.
pub fn post(chat: &SharedString, post: Post, cx: &mut App) {
    let sending = goes(&post.key(chat), &post, beside(chat, cx), cx);
    let sent = deliver(chat, post.letter(), cx);
    let chat = chat.clone();
    cx.spawn(async move |cx| {
        let sent = sent.await;
        cx.update(|cx| match sent {
            Ok(Sent::Busy) => held_back(&chat, post, sending, cx),
            Ok(Sent::Unkept { why }) => comes_back(&chat, sending, unsent(&why), cx),
            // Its chat holds it, whatever became of its reply.
            Ok(Sent::Sent { .. } | Sent::Stopped) | Err(_) => went(sending, cx),
        });
    })
    .detach();
}

/// Another reply of the chat `chat` runs, which the app began first: `post` waits behind it, but for a
/// compaction, which waits for nothing.
fn held_back(chat: &SharedString, post: Post, sending: Sending, cx: &mut App) {
    let from = this_computer(cx).filter(|_| !post.compact);
    match from {
        Some(from) => enqueue(chat, post, from, sending, cx),
        None if post.compact => comes_back(chat, sending, RESPONDING.into(), cx),
        None => comes_back(chat, sending, UNKNOWN.into(), cx),
    }
}

pub fn tell(notice: impl Into<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.tell(notice, cx));
}

/// The device a queued message comes back to.
fn this_computer(cx: &App) -> Option<SharedString> {
    let here = cx.model().workspace.read(cx).installation();
    here.map(|here| here.id.clone()).filter(|id| !id.is_empty())
}

/// Puts `post`, which the composer of the chat `chat` held, behind its running reply, or says why it
/// cannot wait there.
pub fn queue(chat: &SharedString, post: Post, cx: &mut App) -> Result<(), &'static str> {
    let from = this_computer(cx).ok_or(UNKNOWN)?;
    let sending = goes(&post.key(chat), &post, beside(chat, cx), cx);
    let goes_now = standing::gives_way(chat, cx);
    enqueue(chat, post, from, sending, cx);
    if goes_now {
        let (chat, replies) = (chat.clone(), cx.model().replies.clone());
        replies.update(cx, |_, cx| cx.emit(Sends { chat }));
    }
    Ok(())
}

/// Has `post` wait in the queue of the chat `chat`, for the computer that runs it to send. It stays a
/// draft until the queue is saved with it.
fn enqueue(chat: &SharedString, post: Post, from: SharedString, sending: Sending, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let own = || workspace.row(chat).map(Choice::of);
        let choice = post.choice.or_else(own).unwrap_or_default();
        let waiting = Waiting {
            chat: chat.clone(),
            text: post.text,
            images: post.images,
            skills: post.skills,
            mentions: post.mentions,
            connection: choice.connection(),
            choice,
            about: post.about,
            from,
        };
        let add = |raw: &mut Map<String, Value>| {
            queue::add(list_of(raw, "queuedMessages"), waiting, format::now());
        };
        workspace.change_settings(add, cx);
    });
    sync_now(cx);
    let saved = workspace.read(cx).saved();
    cx.spawn(async move |cx| {
        saved.await;
        cx.update(|cx| Drafts::of(cx).update(cx, |drafts, cx| drafts.waits(sending, cx)));
    })
    .detach();
}

/// Has the other computers hear now of what changed here, as the one that sends a queued message.
pub fn sync_now(cx: &mut App) {
    let model = cx.model().clone();
    let saved = model.workspace.read(cx).saved();
    cx.spawn(async move |cx| {
        saved.await;
        let polled = model
            .link
            .update(cx, |link, cx| link.is_paired().then(|| link.poll(true, cx)));
        if let Some(polled) = polled {
            polled.await;
        }
    })
    .detach();
}

/// Where a new chat starts, as it was prepared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Starts {
    pub id: Option<SharedString>,
    pub location: Option<Location>,
    pub worktree: Option<Worktree>,
}

/// The chat the new chat `scratch` becomes, as it is saved without its messages, and its first message,
/// `post`: the first one of a workflow's chat where it `begun` one.
fn opening(
    scratch: &Scratch,
    starts: Starts,
    begun: Option<&Begun>,
    post: &Post,
) -> (Map<String, Value>, Letter) {
    let now = format::iso(format::now());
    let mut settings = json!(scratch.settings);
    if let Some(begun) = begun {
        settings["instructions"] = json!(begun.instructions);
    }
    let title = match post.text.is_empty() {
        true => "Image conversation",
        false => first(&post.text, TITLE),
    };
    let id = begun.and_then(|begun| begun.chat.clone()).or(starts.id);
    let mut head = json!({
        "id": id.unwrap_or_else(new_id), "title": title,
        "titleStatus": "pending", "settings": settings, "createdAt": now, "updatedAt": now,
    });
    if let Some(location) = starts.location.or_else(|| scratch.location.clone()) {
        head["location"] = json!(location);
    }
    if let Some(worktree) = starts.worktree {
        head["worktree"] = json!(worktree);
    }
    let letter = Letter {
        mission: begun.and_then(|begun| begun.run.as_ref().map(orchestrates)),
        assistant: begun.is_some_and(|begun| begun.run.is_none()),
        ..post.letter()
    };
    (head.as_object().cloned().unwrap_or_default(), letter)
}

/// Makes the new chat `scratch` a chat of the workspace, whose first message is `post`: it takes the
/// place of the new chat, and is named beside its reply. Where neither can be saved it is the new chat
/// it was again.
pub fn begin(scratch: &Scratch, starts: Starts, post: Post, cx: &mut App) -> SharedString {
    let (head, letter) = opening(scratch, starts, None, &post);
    let workspace = cx.model().workspace.clone();
    let chat = workspace.update(cx, |workspace, cx| workspace.add_chat(head, cx));
    let sending = goes(&Key::scratch(&scratch.id), &post, Some(scratch.clone()), cx);
    let sent = deliver(&chat, letter, cx);
    let (begun, scratch) = (chat.clone(), scratch.id.clone());
    cx.spawn(async move |cx| {
        let sent = sent.await;
        cx.update(|cx| match sent {
            Ok(Sent::Sent { .. }) => {
                went(sending, cx);
                naming::begin(&begun, &post.text, cx);
            }
            Ok(Sent::Busy) => held_back(&begun, post, sending, cx),
            Ok(Sent::Unkept { why }) => starts_over(&begun, &scratch, sending, &why, cx),
            Ok(Sent::Stopped) | Err(_) => went(sending, cx),
        });
    })
    .detach();
    chat
}

/// A chat that begins beside what the window shows, called `title`, with its first message.
pub struct Begins {
    pub location: Location,
    pub settings: ChatSettings,
    pub title: SharedString,
    pub text: String,
}

/// Begins a chat of its own while the window stays where it is, and answers with it whether it was kept. One
/// nothing can keep is told of and is none.
pub fn begin_beside(begins: Begins, cx: &mut App) -> (SharedString, Task<bool>) {
    let scratch = Scratch {
        location: Some(begins.location),
        settings: begins.settings,
        ..Scratch::default()
    };
    let post = Post::of(&begins.text);
    let (mut head, letter) = opening(&scratch, Starts::default(), None, &post);
    head.insert("title".into(), json!(begins.title));
    // It has its name, which no model is asked for.
    head.insert("titleStatus".into(), "generated".into());
    let workspace = cx.model().workspace.clone();
    let chat = workspace.update(cx, |workspace, cx| workspace.add_chat(head, cx));
    let sent = deliver(&chat, letter, cx);
    let begun = chat.clone();
    let kept = cx.spawn(async move |cx| {
        let Ok(Sent::Unkept { why }) = sent.await else {
            return true;
        };
        cx.update(|cx| {
            workspace.update(cx, |workspace, cx| workspace.unmake(&begun, cx));
            tell(unsent(&why), cx);
        });
        false
    });
    (chat, kept)
}

/// The chat `chat` could not be saved with its first message. It is the new chat `scratch` again, with
/// what was queued and written on in it since.
fn starts_over(
    chat: &SharedString,
    scratch: &SharedString,
    sending: Sending,
    why: &str,
    cx: &mut App,
) {
    let model = cx.model().clone();
    let queued = queue::of(model.workspace.read(cx).settings(), chat);
    Drafts::of(cx).update(cx, |drafts, cx| {
        let (own, back) = (Key::chat(chat), Key::scratch(scratch));
        let queued = queued
            .iter()
            .map(|queued| Returning::queued(queued).written());
        let since: Vec<Content> = queued.chain([drafts.content(&own)]).collect();
        drafts.comes_back(sending, false, cx);
        for content in since {
            drafts.follows(&back, content, cx);
        }
        drafts.leaves(&own, cx);
    });
    let place = Place::Chat(chat.clone());
    if *model.nav.read(cx).place() == place {
        model.next.update(cx, |next, cx| next.go_on(scratch, cx));
    }
    model.nav.update(cx, |nav, cx| {
        nav.replace(&place, Place::NewChat, cx);
    });
    model.workspace.update(cx, |workspace, cx| {
        let chats = std::slice::from_ref(chat);
        let forget = |raw: &mut Map<String, Value>| {
            queue::remove_chats(list_of(raw, "queuedMessages"), chats);
        };
        workspace.change_settings(forget, cx);
        workspace.unmake(chat, cx);
    });
    tell(unsent(why), cx);
}

/// A workflow's chat, or its run elsewhere, as its first message made it.
pub struct Opened {
    pub place: Place,
    /// The message, for the chat that holds it by now, and the words it is named by.
    first: Option<(SharedString, Letter, String)>,
}

/// Makes the workflow the new chat `scratch` starts with `post`, once its chat is saved with that
/// message in it: what was written is there or still in its composer, whichever step fails.
pub fn open_flow(scratch: &Scratch, post: &Post, cx: &mut App) -> Task<Result<Opened, String>> {
    let binding = match workflows::bind(scratch, &post.text, cx) {
        Ok(binding) => binding,
        Err(error) => return Task::ready(Err(error)),
    };
    let workspace = cx.model().workspace.clone();
    let begun = binding.begun.clone();
    let first = begun.chat.clone().map(|chat| {
        let (mut whole, letter) = opening(scratch, Starts::default(), Some(&begun), post);
        whole.insert("messages".into(), json!([letter.message]));
        let saved = workspace.update(cx, |workspace, _| workspace.add_whole(Value::Object(whole)));
        (saved, (chat, letter, post.text.clone()))
    });
    cx.spawn(async move |cx| {
        let first = match first {
            Some((saved, first)) => {
                saved.await.map_err(|why| unsent(&why))?;
                Some(first)
            }
            // Another computer runs that workflow, and starts its chat there.
            None => None,
        };
        let made = cx.update(|cx| binding.make(cx));
        if let Err(error) = made.await {
            if let Some((chat, ..)) = &first {
                workspace.update(cx, |workspace, cx| workspace.unmake(chat, cx));
            }
            return Err(error);
        }
        let place = match &first {
            Some((chat, ..)) => Place::Chat(chat.clone()),
            None => Place::Workflow(begun.run.unwrap_or_default()),
        };
        Ok(Opened { place, first })
    })
}

/// Has the first message of a workflow's chat answered, and the chat named beside that.
pub fn go_on(opened: Opened, cx: &mut App) {
    let Some((chat, letter, words)) = opened.first else {
        return;
    };
    let sent = deliver(&chat, letter, cx);
    cx.spawn(async move |cx| {
        let sent = sent.await;
        cx.update(|cx| match sent {
            Ok(Sent::Sent { .. }) => naming::begin(&chat, &words, cx),
            // Its chat holds it, to be answered again.
            Ok(Sent::Unkept { why }) => tell(unsent(&why), cx),
            _ => {}
        });
    })
    .detach();
}

/// Whether the chat can take a message that is not its composer's now: nothing waits before it.
fn is_free(chat: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    can_send(chat, cx) && queue::of(workspace.settings(), chat).is_empty()
}

/// Sends `post` beside what the chat's composer holds. One another reply holds back says so, since
/// it would answer something else once that ended.
fn send_alone(chat: &SharedString, post: Post, cx: &mut App) {
    let sending = deliver(chat, post.letter(), cx);
    says(sending, cx);
}

/// Says why a message that is in no composer went nowhere.
pub fn says(sending: Task<Result<Sent, String>>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let why = match sending.await {
            Ok(Sent::Busy) => RESPONDING.to_owned(),
            Ok(Sent::Unkept { why }) => unsent(&why),
            _ => return,
        };
        cx.update(|cx| tell(why, cx));
    })
    .detach();
}

/// Waits until `chat` is read, which was asked for, and answers why where it cannot be.
async fn once_read(chat: &Entity<Chat>, cx: &mut AsyncApp) -> Result<(), SharedString> {
    let (tells, told) = oneshot::channel();
    let mut tells = Some(tells);
    let mut hears = move |chat: Entity<Chat>, cx: &mut App| {
        let read = match chat.read(cx).reading.clone() {
            Reading::Reading => return,
            Reading::Whole => Ok(()),
            Reading::Failed(why) => Err(why),
        };
        if let Some(tells) = tells.take() {
            let _ = tells.send(read);
        }
    };
    let follows = cx.update(|cx| {
        hears(chat.clone(), cx);
        cx.observe(chat, hears)
    });
    let read = told.await;
    drop(follows);
    read.unwrap_or(Ok(()))
}

/// Answers the chat's last message again: after a reply that failed or was stopped, which goes, or
/// which stays with what it was told while it ran, or already told (`send(true)`). Nothing else goes to
/// the chat until its next reply is there, not for a second press either.
pub fn retry(chat: &SharedString, cx: &mut App) {
    if !can_send(chat, cx) {
        return;
    }
    let workspace = cx.model().workspace.clone();
    let row = workspace.read(cx).row(chat).cloned();
    let Some(last) = row.map(|row| row.last().cloned()) else {
        return;
    };
    let compacts = last.as_ref();
    let compacts = compacts.is_some_and(|last| last.is_reply() && last.compact);
    if compacts && !can_compact(chat, cx) {
        return tell(NO_COMPACTION, cx);
    }
    let held = workspace.update(cx, |workspace, cx| {
        let held = workspace.hold(chat, cx)?;
        if matches!(held.read(cx).reading, Reading::Failed(_)) {
            // It may be there by now.
            held.update(cx, |chat, cx| {
                chat.reading = Reading::Reading;
                cx.notify();
            });
            workspace.read_again(chat);
        }
        Some(held)
    });
    let Some(held) = held else { return };
    history::answers(chat, cx);
    let chat = chat.clone();
    cx.spawn(async move |cx| {
        let letter = again(&chat, &held, last, cx).await;
        cx.update(|cx| {
            // Its reply is there in the same moment, or what failed is as it was.
            let sending = letter.map(|letter| letter.map(|letter| deliver(&chat, letter, cx)));
            history::answered(&chat, cx);
            match sending {
                Ok(Some(sending)) => says(sending, cx),
                Ok(None) => {}
                Err(why) => tell(why, cx),
            }
        });
    })
    .detach();
}

/// What has the last message of `chat` answered again, once the chat is read, since nobody may have opened it since
/// `last` failed, and once that is gone from it. Nothing where it went on meanwhile, as on another computer.
async fn again(
    chat: &SharedString,
    held: &Entity<Chat>,
    last: Option<Message>,
    cx: &mut AsyncApp,
) -> Result<Option<Letter>, SharedString> {
    once_read(held, cx).await?;
    let goes = cx.update(|cx| goes_again(chat, held, last, cx))?;
    let Some((letter, edited)) = goes else {
        return Ok(None);
    };
    if let Some(edited) = edited {
        edited.await?;
    }
    Ok(Some(letter))
}

/// The letter of `again`, and the change that takes `last` out of its chat where that goes. What the press asked for has
/// to be so still.
fn goes_again(
    chat: &SharedString,
    held: &Entity<Chat>,
    last: Option<Message>,
    cx: &mut App,
) -> Result<Option<(Letter, Option<Saving>)>, SharedString> {
    let workspace = cx.model().workspace.clone();
    let ends = workspace.read(cx).row(chat).and_then(Row::last);
    // A reply that failed here may have come to its end where it ran, by the same name.
    let stands = |last: &Message| (last.id.clone(), last.status);
    if ends.map(stands) != last.as_ref().map(stands) || !standing::takes(chat, cx) {
        return Ok(None);
    }
    let last = last.filter(Message::is_reply);
    let compact = last.as_ref().is_some_and(|last| last.compact);
    if compact && !compacts(chat, cx) {
        return Err(NO_COMPACTION.into());
    }
    let whole = held.read(cx);
    let attempt = last.as_ref().and_then(|last| whole.message(&last.id));
    let again = attempt.and_then(|attempt| {
        let steered = !attempt.steering.is_empty();
        let mut agents = attempt.tools().flat_map(|tool| &tool.agents);
        let told = agents.any(|agent| !agent.told.is_empty());
        // The attempt and its accepted inputs stay as history, what it already told the user, and what they
        // wrote to its sub-agents, which nothing else holds.
        (steered || told || !attempt.interim.is_empty()).then_some(match steered {
            true => {
                "Continue the previous request, including my steering. Check existing results \
                 before repeating any work."
            }
            false => {
                "Continue the previous request. Check existing results before repeating any work."
            }
        })
    });
    // A goal or review a Codex chat asked for goes again as the command its message is.
    let asked = whole.messages.iter().rev();
    let asked = asked.clone().find(|message| !message.is_reply());
    let answers = asked.map(|message| message.id.clone());
    // One about a sub-agent is for that one, whatever it begins with, and goes where that is understood.
    if asked.is_some_and(|message| message.about.is_some())
        && let Err(why) = talk::reaches(chat, cx)
    {
        return Err(why.says());
    }
    let asked = asked.filter(|message| message.about.is_none());
    let asked = match whole.settings.provider {
        Provider::Codex => asked.map(Message::text).unwrap_or_default(),
        _ => String::new(),
    };
    let goal = commands::goal(&asked).and_then(Result::ok);
    // It goes on for whoever had asked for what the attempt was at work on.
    let row = workspace.read(cx).row(chat);
    let on = last.as_ref().zip(row);
    let on = on.and_then(|(last, row)| started::goes_on_for(row, &last.id));
    let message = again.map(|text| {
        let mut message = Post::of(text).message();
        if let Some((with, by)) = &on {
            message["goesOnWith"] = json!(with);
            if let Some(by) = by {
                message["answerTo"] = json!(by);
            }
        }
        message
    });
    let letter = Letter {
        message,
        review: goal.is_none().then(|| commands::review(&asked)).flatten(),
        goal,
        compact,
        ..Letter::default()
    };
    let gone = last.filter(|_| again.is_none());
    let edited = again.is_none().then(|| {
        workspace.update(cx, |workspace, _| {
            workspace.edit_chat(chat, move |chat| {
                let messages = chat["messages"].as_array_mut();
                let messages = messages.ok_or("This chat could not be read.")?;
                if let Some(gone) = &gone {
                    let is_it = |message: &Value| message["id"] == *gone.id;
                    let mut found = messages.iter().filter(|message| is_it(message));
                    // An answer that came there meanwhile stays, though the window has yet to hear of it.
                    let came = found.any(|message| message["status"] == "complete");
                    if came && gone.status != Status::Complete {
                        return Err(WENT_ON.into());
                    }
                    messages.retain(|message| !is_it(message));
                }
                // The app answers what its chat ends in, which is to be what the window shows.
                let ends = messages.last().and_then(|last| last["id"].as_str());
                let there = ends.is_some() && ends == answers.as_deref();
                there.then_some(()).ok_or(NOTHING_TO_ANSWER.into())
            })
        })
    });
    Ok(Some((letter, edited)))
}

/// Sends a chat a usage limit stopped on, as its plan would once the limit resets. What its user queued
/// behind that reply stays held for them.
pub fn continue_after_limit(chat: &SharedString, cx: &mut App) {
    if can_send(chat, cx) {
        let post = Post {
            after_limit: true,
            ..Post::of(CONTINUE)
        };
        send_alone(chat, post, cx);
    }
}

/// Sends `text` for a button beside the chat, whose composer keeps what it holds: behind the reply that
/// runs, where one does.
pub fn say(chat: &SharedString, text: &str, cx: &mut App) {
    let row = cx.model().workspace.read(cx).row(chat);
    let runs = row.is_some_and(|row| row.running().is_some());
    let post = Post::of(text);
    match runs {
        false => send_alone(chat, post, cx),
        true => {
            if let Err(why) = queue(chat, post, cx) {
                tell(why, cx);
            }
        }
    }
}

/// Implements the plan the chat's latest reply proposed, in Build mode from this message on.
pub fn implement_plan(chat: &SharedString, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    let held = workspace.update(cx, |workspace, cx| workspace.hold(chat, cx));
    let planned = held.is_some_and(|held| {
        let last = held.read(cx).messages.last();
        last.is_some_and(standing::is_plan)
    });
    if !planned || !is_free(chat, cx) {
        return;
    }
    workspace.update(cx, |workspace, cx| {
        workspace.choose(chat, |settings| settings["planMode"] = false.into(), cx);
    });
    send_alone(chat, Post::of(IMPLEMENT_PLAN), cx);
}

/// Resumes or clears a Codex chat's goal, as `/goal resume` and `/goal clear` do.
pub fn act_on_goal(chat: &SharedString, action: &'static str, cx: &mut App) {
    let row = cx.model().workspace.read(cx).row(chat);
    let codex = row.is_some_and(|row| row.settings.provider == Provider::Codex);
    if codex && is_free(chat, cx) {
        let post = Post {
            goal: Some(json!({ "action": action })),
            ..Post::of(&format!("/goal {action}"))
        };
        send_alone(chat, post, cx);
    }
}

/// Whether the chat's context can be compacted now.
pub fn can_compact(chat: &str, cx: &App) -> bool {
    can_send(chat, cx) && compacts(chat, cx)
}

/// Whether its agent compacts what it holds of a chat, and holds this one: its account answered last, and nothing was
/// rewound since.
fn compacts(chat: &str, cx: &App) -> bool {
    let Some(row) = cx.model().workspace.read(cx).row(chat) else {
        return false;
    };
    let answered = row
        .latest_reply()
        .and_then(|reply| reply.settings.as_ref())
        .map(|settings| settings.connection_id.clone());
    row.rewind.is_none()
        && matches!(row.settings.provider, Provider::Claude | Provider::Codex)
        && answered == Some(row.settings.connection_id.clone())
}

/// Compacts the chat's context, leaving what its composer holds as it is.
pub fn compact(chat: &SharedString, cx: &mut App) {
    if !can_compact(chat, cx) {
        return tell(NO_COMPACTION, cx);
    }
    let post = Post {
        compact: true,
        ..Post::of("/compact")
    };
    send_alone(chat, post, cx);
}

/// Compacts as `/compact` with its instructions asks, which the composer of the chat `chat` holds, or
/// says why it cannot.
pub fn compact_as(chat: &SharedString, asked: Post, cx: &mut App) -> bool {
    if !asked.images.is_empty() || !can_compact(chat, cx) {
        tell(NO_COMPACTION, cx);
        return false;
    }
    post(chat, asked, cx);
    true
}
