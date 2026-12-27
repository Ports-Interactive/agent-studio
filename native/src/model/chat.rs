//! A chat as the window holds it. Lists hold a `Row` of each, its fields and its newest messages
//! without their work; one that is shown, or whose reply runs, is held whole in a `Chat`, which
//! takes in what its running reply reports (docs/PERFORMANCE.md: one conversation moves, never all).
use super::{
    events::{self, Applied, Event, Places},
    message::*,
    names, read,
    settings::Head,
};
use crate::{
    format::{self, Millis},
    usage::{
        records::{self, Records},
        time::apart,
    },
};
use gpui_kit::SharedString;
use rayon::prelude::*;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::{Map, Value, value::RawValue};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// A saved chat taken apart: its fields, and each of its messages as the text it was saved as.
#[derive(Clone, Debug, Default)]
pub struct Saved {
    pub head: Map<String, Value>,
    pub messages: Vec<Box<RawValue>>,
}

impl<'de> Deserialize<'de> for Saved {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> Visitor<'de> for Read {
            type Value = Saved;

            fn expecting(&self, text: &mut std::fmt::Formatter) -> std::fmt::Result {
                text.write_str("a conversation")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Saved, A::Error> {
                let mut saved = Saved::default();
                while let Some(name) = map.next_key::<String>()? {
                    if name == "messages" {
                        saved.messages = map.next_value()?;
                    } else {
                        saved.head.insert(name, map.next_value()?);
                    }
                }
                Ok(saved)
            }
        }
        from.deserialize_map(Read)
    }
}

/// A saved chat with its messages read, which for a large one takes a good part of a second, all of the
/// computer's cores together: read where nothing waits for it, off the window's thread.
#[derive(Clone, Debug, Default)]
pub struct Whole {
    pub head: Map<String, Value>,
    pub messages: Vec<Message>,
}

impl Whole {
    /// What the lists hold of it.
    pub fn row(self) -> (Self, Row) {
        let mut chat = Chat::default();
        chat.take(self, |_| false);
        let row = chat.row();
        let whole = Self {
            head: chat.raw,
            messages: chat.messages,
        };
        (whole, row)
    }
}

impl From<Saved> for Whole {
    fn from(saved: Saved) -> Self {
        let read = |message: &RawValue| {
            let text = message.get();
            let mut hash = DefaultHasher::new();
            text.hash(&mut hash);
            let mut message = Message {
                read_as: Some(hash.finish()),
                ..read::json::<Message>(text)?
            };
            // What its commands looked at is told here too, where nothing waits for it.
            message.tools().for_each(|tool| {
                tool.looks();
            });
            apart::tell_reading(&mut message);
            Some(message)
        };
        Self {
            messages: saved
                .messages
                .par_iter()
                .filter_map(|message| read(message))
                .collect(),
            head: saved.head,
        }
    }
}

/// What of its fields the screens show.
pub fn head_of(raw: &Map<String, Value>) -> Head {
    super::read::value(Value::Object(raw.clone())).unwrap_or_else(|| Head {
        id: raw["id"].as_str().unwrap_or_default().to_owned().into(),
        title: raw
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
            .into(),
        ..Head::default()
    })
}

/// A chat as the lists hold it.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// Its fields as they are saved, which a change of them starts from.
    pub(super) raw: Arc<Map<String, Value>>,
    head: Arc<Head>,
    /// How many messages it has.
    pub messages: usize,
    /// Its first message is one a workflow sent (`workflowStarted`).
    pub workflow_began: bool,
    /// Its newest messages without their work: from its latest reply, or the one that runs, on.
    tail: Vec<Arc<Message>>,
    /// The last message before those that asks for something, without its work.
    asked: Option<Arc<Message>>,
    /// The sub-agents at work for its running reply.
    agents: Arc<[WorkingAgent]>,
    said: Arc<Said>,
    /// What each of its replies used and when, which usage is worked out from.
    pub spent: Records,
}

/// What a chat's latest reply said beside its answer, for an alert about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    /// The newest plan it proposed.
    pub plan: Option<SharedString>,
    /// The last thing it told its user while it went on.
    pub told: Option<SharedString>,
    /// Its last comment, but for the app's own.
    pub comment: Option<SharedString>,
    /// It called a tool that asks its user something, whose question is not recorded yet.
    pub asks: bool,
}

/// A sub-agent at work for a chat's running reply (`WorkingSubagent` in src/lib/subagents.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkingAgent {
    pub id: SharedString,
    pub name: SharedString,
    /// The reply whose call started it.
    pub message: SharedString,
    pub provider: Provider,
    /// When it began, where its reply recorded that.
    pub began: Option<Millis>,
    /// Its model, as a reply names one.
    pub model: Option<SharedString>,
}

/// One reading of a row, by which it is known to have changed since: a chat that changes gets a row
/// made anew.
#[derive(Clone, Debug)]
pub struct Stamp(Arc<Head>, Arc<Said>);

impl std::ops::Deref for Row {
    type Target = Head;

    fn deref(&self) -> &Head {
        &self.head
    }
}

/// Only what tells a message of a list apart from the others.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Glance {
    #[serde(default)]
    id: SharedString,
    #[serde(default)]
    role: Role,
    #[serde(default)]
    status: Status,
    #[serde(default)]
    idle_compact: bool,
    #[serde(default)]
    sent_by: Option<SharedString>,
}

/// Whether a message asks its chat for something, rather than being a reply or the app going on by
/// itself after a usage limit or compacting.
fn asks(role: Role, sent_by: Option<&str>, idle_compact: bool) -> bool {
    role == Role::User && sent_by != Some("limit") && !idle_compact
}

/// Who sent a message, when that was not the user.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sender {
    #[serde(default)]
    sent_by: Option<SharedString>,
}

impl Row {
    pub fn read(saved: Saved) -> Self {
        let first = saved.messages.first();
        let sender = first.and_then(|first| read::json::<Sender>(first.get()));
        let sender = sender.and_then(|sender| sender.sent_by);
        let glances: Vec<Option<Glance>> = saved
            .messages
            .iter()
            .map(|message| read::json(message.get()))
            .collect();
        let known = |at: usize| glances[at].as_ref();
        let count = glances.len();
        let reply = (0..count).rev().find(|at| {
            known(*at).is_some_and(|glance| glance.role == Role::Assistant && !glance.idle_compact)
        });
        let running = (0..count).find(|at| {
            known(*at).is_some_and(|glance| {
                glance.role == Role::Assistant && glance.status == Status::Running
            })
        });
        // A chat without either still shows what was said last.
        let from = [reply, running, count.checked_sub(1)];
        let from = from.into_iter().flatten().min().unwrap_or(0);
        let whole = |at: usize| read::json::<Message>(saved.messages[at].get());
        let asked = (0..from).rev().find(|at| {
            known(*at).is_some_and(|glance| {
                asks(glance.role, glance.sent_by.as_deref(), glance.idle_compact)
            })
        });
        let tail: Vec<Message> = (from..count).filter_map(whole).collect();
        let agents = working_agents(&tail, |id| {
            let at = (0..from).find(|at| known(*at).is_some_and(|glance| glance.id == id))?;
            whole(at).map(Cow::Owned)
        });
        let row = Self::of_head(saved.head);
        Self {
            messages: count,
            workflow_began: sender.as_deref() == Some("workflow"),
            spent: records::of_saved(&row.id, &row.settings, &saved.messages),
            asked: asked
                .and_then(whole)
                .map(|message| Arc::new(light(message))),
            agents: agents.into(),
            said: Arc::new(said(&tail)),
            tail: tail
                .into_iter()
                .map(|message| Arc::new(light(message)))
                .collect(),
            ..row
        }
    }

    /// A row of a chat with no messages yet.
    pub fn of_head(raw: Map<String, Value>) -> Self {
        Self {
            head: Arc::new(head_of(&raw)),
            raw: Arc::new(raw),
            ..Self::default()
        }
    }

    pub(super) fn with_head(&self, raw: Map<String, Value>) -> Self {
        Self {
            messages: self.messages,
            workflow_began: self.workflow_began,
            tail: self.tail.clone(),
            asked: self.asked.clone(),
            agents: self.agents.clone(),
            said: self.said.clone(),
            spent: self.spent.clone(),
            ..Self::of_head(raw)
        }
    }

    pub fn head(&self) -> &Arc<Head> {
        &self.head
    }

    pub fn stamp(&self) -> Stamp {
        Stamp(self.head.clone(), self.said.clone())
    }

    /// Whether this is the very row `other` is a copy of.
    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.raw, &other.raw)
    }

    /// Goes on with the records of `before` where those are the same: what is worked out from them is
    /// told by which they are.
    pub fn keep_records(&mut self, before: &Self) {
        if self.spent == before.spent {
            self.spent = before.spent.clone();
        }
    }

    /// Which parts of two rows tell otherwise.
    #[cfg(test)]
    pub fn unlike(&self, other: &Self) -> Vec<&'static str> {
        let alike = |a: &Arc<Message>, b: &Arc<Message>| same(&without_work(a), &without_work(b));
        let tail = self.tail.len() == other.tail.len()
            && self.tail.iter().zip(&other.tail).all(|(a, b)| alike(a, b));
        let asked = match (&self.asked, &other.asked) {
            (Some(a), Some(b)) => alike(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let parts = [
            ("raw", self.raw == other.raw),
            ("messages", self.messages == other.messages),
            ("workflow", self.workflow_began == other.workflow_began),
            ("tail", tail),
            ("asked", asked),
            ("agents", self.agents == other.agents),
            ("spent", self.spent == other.spent),
        ];
        let unlike = parts.into_iter().filter(|(_, alike)| !alike);
        unlike.map(|(name, _)| name).collect()
    }

    /// Whether two rows tell a list the same, whichever copies of the chat they were read from.
    pub fn is_like(&self, other: &Self) -> bool {
        let alike = |a: &Arc<Message>, b: &Arc<Message>| same(&without_work(a), &without_work(b));
        self.raw == other.raw
            && (self.messages, self.workflow_began) == (other.messages, other.workflow_began)
            && self.tail.len() == other.tail.len()
            && self.tail.iter().zip(&other.tail).all(|(a, b)| alike(a, b))
            && match (&self.asked, &other.asked) {
                (Some(a), Some(b)) => alike(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
            && self.agents == other.agents
            && self.spent == other.spent
    }

    /// Takes what its latest reply said beside its answer from `whole`, the same row of the chat read
    /// whole: what is kept of a chat for the lists leaves that out, and only alerts tell it.
    pub fn complete(&mut self, whole: Self) {
        if self.said != whole.said {
            self.said = whole.said;
        }
    }

    /// Whether nothing of it changed since `stamp` was taken.
    pub fn is_as(&self, stamp: &Stamp) -> bool {
        Arc::ptr_eq(&self.head, &stamp.0) && Arc::ptr_eq(&self.said, &stamp.1)
    }

    /// One of its fields as it is saved, for one that nothing else here reads.
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.raw.get(name)
    }

    /// Its newest message.
    pub fn last(&self) -> Option<&Message> {
        self.tail.last().map(|message| &**message)
    }

    /// Its newest message as it is held: another one is held once it changed.
    pub fn newest(&self) -> Option<&Arc<Message>> {
        self.tail.last()
    }

    /// The message its reply `reply`, or its next one, answers: the last one before it that asks
    /// for something.
    pub fn asked_before(&self, reply: Option<&str>) -> Option<&Message> {
        let before = reply.and_then(|id| self.tail.iter().rposition(|message| message.id == id));
        let tail = &self.tail[..before.unwrap_or(self.tail.len())];
        let asks = |message: &&Arc<Message>| {
            asks(
                message.role,
                message.sent_by.as_deref(),
                message.idle_compact,
            )
        };
        let asked = tail.iter().rev().find(asks).or(self.asked.as_ref());
        asked.map(|message| &**message)
    }

    /// The sub-agents at work for its running reply.
    pub fn agents(&self) -> &[WorkingAgent] {
        &self.agents
    }

    /// What its latest reply said beside its answer.
    pub fn said(&self) -> &Said {
        &self.said
    }

    /// Its reply that runs, the app's own idle compaction among them.
    pub fn running(&self) -> Option<&Message> {
        let mut messages = self.tail.iter().map(|message| &**message);
        messages.find(|message| message.is_reply() && message.is_running())
    }

    /// Its latest reply, but for the app's own idle compactions.
    pub fn latest_reply(&self) -> Option<&Message> {
        let mut messages = self.tail.iter().rev().map(|message| &**message);
        messages.find(|message| message.is_reply() && !message.idle_compact)
    }

    /// What its latest answer says first: the app's own compactions answer nobody.
    pub fn first_words(&self) -> Option<String> {
        self.latest_reply().or_else(|| self.last())?.first_words()
    }

    /// Its newest messages, from its latest reply on.
    pub fn tail(&self) -> impl DoubleEndedIterator<Item = &Message> {
        self.tail.iter().map(|message| &**message)
    }
}

/// A message without the work its reply recorded, as the lists hold it.
fn light(mut message: Message) -> Message {
    message
        .blocks
        .retain(|block| matches!(block, Block::Markdown { .. }));
    message.file_changes = None;
    message.artifacts = without_pages(message.artifacts);
    message
}

/// Artifacts without their pages, megabytes of them in some chats, which no list shows.
fn without_pages(mut artifacts: Vec<ArtifactRecord>) -> Vec<ArtifactRecord> {
    for artifact in &mut artifacts {
        artifact.source = SharedString::default();
    }
    artifacts
}

/// Where the reading of a chat stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Reading {
    #[default]
    Reading,
    Whole,
    Failed(SharedString),
}

/// A chat held whole.
#[derive(Debug, Default)]
pub struct Chat {
    raw: Map<String, Value>,
    head: Arc<Head>,
    pub messages: Vec<Message>,
    pub reading: Reading,
    /// Where the blocks of each running reply sit, by its message.
    places: HashMap<SharedString, Places>,
    /// The questions each running reply's agent is still writing, by its run.
    pub question_drafts: HashMap<SharedString, Vec<QuestionDraft>>,
    /// Messages it shows that the app has yet to add to it.
    unsent: Vec<SharedString>,
    /// How many of its messages' changes were words a reply wrote or calls it made, and how often one
    /// reported anything else.
    words: u64,
    told: u64,
    /// What its replies used, by the mark of what that was read from.
    spent: RefCell<Option<(u64, Records)>>,
}

impl std::ops::Deref for Chat {
    type Target = Head;

    fn deref(&self) -> &Head {
        &self.head
    }
}

impl Chat {
    /// One that is being read, of which the lists hold `row`.
    pub fn of_row(row: &Row) -> Self {
        Self {
            raw: (*row.raw).clone(),
            head: row.head.clone(),
            ..Self::default()
        }
    }

    /// Takes the copy `saved`. Of a reply `live` says this window follows, it keeps its own: every
    /// event that reached it is in that, which the saved copy may be some way behind.
    pub fn take(&mut self, saved: Whole, mut live: impl FnMut(&Message) -> bool) {
        let mut held: HashMap<SharedString, Message> = self
            .messages
            .drain(..)
            .map(|message| (message.id.clone(), message))
            .collect();
        let read = saved.messages.into_iter();
        self.messages = read
            .map(|message| match held.remove(&message.id) {
                Some(held) if live(&held) => held,
                Some(held) => Message {
                    // What is drawn of it stays where it did not change.
                    changes: held.changes + u64::from(!same(&held, &message)),
                    ..message
                },
                None => message,
            })
            .collect();
        // What was just sent stays, whichever copy was read before the app had it.
        for id in &self.unsent {
            self.messages.extend(held.remove(id));
        }
        self.places
            .retain(|id, _| self.messages.iter().any(|message| message.id == *id));
        self.set_raw(saved.head);
        self.reading = Reading::Whole;
    }

    /// It shows messages the app has yet to add to it.
    pub(super) fn has_unsent(&self) -> bool {
        !self.unsent.is_empty()
    }

    pub(super) fn set_raw(&mut self, raw: Map<String, Value>) {
        self.head = Arc::new(head_of(&raw));
        self.raw = raw;
    }

    pub fn message(&self, id: &str) -> Option<&Message> {
        // The newest are asked for most.
        self.messages.iter().rev().find(|message| message.id == id)
    }

    pub fn message_mut(&mut self, id: &str) -> Option<&mut Message> {
        self.messages
            .iter_mut()
            .rev()
            .find(|message| message.id == id)
    }

    /// The reply of `run`.
    pub fn reply_mut(&mut self, run: &str) -> Option<&mut Message> {
        self.messages
            .iter_mut()
            .rev()
            .find(|message| message.is_reply() && message.run_id.as_deref() == Some(run))
    }

    pub fn running(&self) -> Option<&Message> {
        self.messages
            .iter()
            .find(|message| message.is_reply() && message.is_running())
    }

    pub fn latest_reply(&self) -> Option<&Message> {
        self.messages
            .iter()
            .rev()
            .find(|message| message.is_reply())
    }

    /// Shows messages before the app has them: a message as it is sent, and its reply. Answers which
    /// those are: one the chat holds already shows as it is.
    pub(super) fn show(&mut self, messages: Vec<Message>) -> Vec<SharedString> {
        let mut shown = Vec::new();
        for message in messages {
            if self.message(&message.id).is_none() {
                shown.push(message.id.clone());
                self.messages.push(message);
            }
        }
        self.unsent.extend(shown.iter().cloned());
        shown
    }

    /// The app has the messages `shown`, and made `reply` of the last.
    pub(super) fn sent(&mut self, shown: &[SharedString], reply: Option<Message>) {
        self.unsent.retain(|unsent| !shown.contains(unsent));
        if let Some(reply) = reply
            && let Some(held) = self.message_mut(&reply.id)
        {
            held.prompt_tokens_estimate = reply.prompt_tokens_estimate;
            held.execution_label = reply.execution_label;
            held.model_name = reply.model_name;
            held.settings = reply.settings;
            held.changed();
        }
    }

    /// The app did not take the messages `shown`, which show no more.
    pub(super) fn unsend(&mut self, shown: &[SharedString]) {
        self.unsent.retain(|unsent| !shown.contains(unsent));
        self.messages.retain(|message| !shown.contains(&message.id));
    }

    /// Applies what the reply of `run` reported. Answers the most any of it did, or none where the
    /// chat has no such reply.
    pub fn hear(&mut self, run: &str, events: Vec<Event>) -> Option<Applied> {
        let at = self
            .messages
            .iter()
            .rposition(|message| message.is_reply() && message.run_id.as_deref() == Some(run))?;
        let message = &mut self.messages[at];
        let places = self.places.entry(message.id.clone()).or_default();
        let drafts = self
            .question_drafts
            .entry(run.to_owned().into())
            .or_default();
        let mut most = Applied::Nothing;
        for event in events {
            if events::draft(drafts, &event) {
                message.changed();
                most = Applied::Changed;
                self.told += 1;
            }
            // The entries of its work go by the calls that each tells of (`Item::stamp`).
            let own = matches!(event, Event::Text(_) | Event::Reasoning(_) | Event::Tool(_));
            let before = message.changes;
            let applied = events::apply(message, places, event);
            if own {
                self.words += message.changes - before;
            } else if applied != Applied::Nothing {
                self.told += 1;
            }
            most = match (most, applied) {
                (Applied::Changed, _) | (_, Applied::Changed) => Applied::Changed,
                (Applied::Clock, _) | (_, Applied::Clock) => Applied::Clock,
                _ => Applied::Nothing,
            };
        }
        Some(most)
    }

    /// A number that changes with anything of it but the words its reply writes and the calls it makes, many
    /// times a second.
    pub fn but_words(&self) -> u64 {
        let changes = self.messages.iter().map(|message| message.changes);
        let changes = changes.fold(0, u64::wrapping_add).wrapping_sub(self.words);
        let mut hash = DefaultHasher::new();
        let head = Arc::as_ptr(&self.head);
        let last = self.messages.last().map(|message| &message.id);
        (head, self.messages.len(), last, changes, self.told).hash(&mut hash);
        (std::mem::discriminant(&self.reading), self.unsent.len()).hash(&mut hash);
        hash.finish()
    }

    /// Ends the reply of `run`, until the chat is read again as the app saved it.
    pub fn end(&mut self, run: &str, end: Result<String, String>, elapsed_ms: f64) {
        self.question_drafts.remove(run);
        if let Some(message) = self.reply_mut(run)
            && message.is_running()
        {
            events::end(message, end, elapsed_ms);
            let id = message.id.clone();
            self.places.remove(&id);
        }
    }

    /// What each of its replies used and when, read again only once one told something of it.
    pub fn spent(&self) -> Records {
        let mark = records::mark(&self.head.settings, &self.messages);
        let mut spent = self.spent.borrow_mut();
        match &*spent {
            Some((of, records)) if *of == mark => records.clone(),
            _ => {
                let records = records::of_chat(&self.id, &self.head.settings, &self.messages);
                *spent = Some((mark, records.clone()));
                records
            }
        }
    }

    /// What the lists hold of it now.
    pub fn row(&self) -> Row {
        let count = self.messages.len();
        let reply = self
            .messages
            .iter()
            .rposition(|message| message.is_reply() && !message.idle_compact);
        let running = self
            .messages
            .iter()
            .position(|message| message.is_reply() && message.is_running());
        let from = [reply, running, count.checked_sub(1)];
        let from = from.into_iter().flatten().min().unwrap_or(0);
        let sender = self
            .messages
            .first()
            .and_then(|first| first.sent_by.as_deref());
        let (before, tail) = self.messages.split_at(from);
        let asked = before.iter().rev().find(|message| {
            asks(
                message.role,
                message.sent_by.as_deref(),
                message.idle_compact,
            )
        });
        let agents = working_agents(tail, |id| {
            let mut before = before.iter().rev();
            before.find(|message| message.id == id).map(Cow::Borrowed)
        });
        let held = |message: &Message| Arc::new(without_work(message));
        Row {
            raw: Arc::new(self.raw.clone()),
            head: self.head.clone(),
            messages: count,
            workflow_began: sender == Some("workflow"),
            tail: tail.iter().map(held).collect(),
            asked: asked.map(held),
            agents: agents.into(),
            said: Arc::new(said(tail)),
            spent: self.spent(),
        }
    }
}

/// Whether a tool of this name asks the user something, under any agent's prefix
/// (`asksTheUser`).
pub fn asks_the_user(tool: &str) -> bool {
    let name = tool.rsplit(['.', ':', '/']).next().unwrap_or_default();
    let asking = [
        "askuserquestion",
        "request_user_input",
        "request_user_input_async",
    ];
    asking.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// What the latest reply among `tail` said beside its answer.
fn said(tail: &[Message]) -> Said {
    let mut replies = tail.iter().rev();
    let Some(reply) = replies.find(|message| message.is_reply() && !message.idle_compact) else {
        return Said::default();
    };
    let mut comments = reply.blocks.iter().rev().filter_map(|block| match block {
        Block::Activity(activity) => {
            let progress = activity.progress.as_ref()?;
            Some((&progress.id, &activity.text))
        }
        _ => None,
    });
    let told = reply.interim.last().and_then(|told| {
        let found = comments.clone().find(|(id, _)| **id == told.id);
        found.map(|(_, text)| text.clone())
    });
    let own = |(id, text): &(&SharedString, &SharedString)| {
        !id.starts_with("studio-") && !text.trim().is_empty()
    };
    let recorded = !reply.questions.is_empty() || !reply.elicitations.is_empty();
    let mut plans = reply.proposed_plans.iter().rev();
    Said {
        plan: plans
            .find(|plan| !plan.text.is_empty())
            .map(|plan| plan.text.clone()),
        told,
        comment: comments.find(own).map(|(_, text)| text.clone()),
        asks: !recorded
            && reply
                .tools()
                .any(|tool| tool.parent_id.is_none() && asks_the_user(&tool.name)),
    }
}

/// The sub-agents at work for the running reply among `tail`, with those a reply it took over from
/// left in the background, which end with it (`workingSubagents`). `earlier` finds a reply before
/// those.
fn working_agents<'a>(
    tail: &'a [Message],
    earlier: impl Fn(&str) -> Option<Cow<'a, Message>>,
) -> Vec<WorkingAgent> {
    let mut working = Vec::new();
    let mut replies = tail.iter().rev();
    let Some(running) = replies.find(|message| message.is_reply() && message.is_running()) else {
        return working;
    };
    let mut seen = vec![running.id.clone()];
    let mut reply = Cow::Borrowed(running);
    loop {
        collect_agents(&reply, &mut working);
        let Some(before) = reply.took_over.clone().filter(|id| !seen.contains(id)) else {
            return working;
        };
        let known = tail.iter().find(|message| message.id == before);
        let Some(next) = known.map(Cow::Borrowed).or_else(|| earlier(&before)) else {
            return working;
        };
        if !next.is_reply() || next.is_running() {
            return working;
        }
        seen.push(before);
        reply = next;
    }
}

fn collect_agents(reply: &Message, working: &mut Vec<WorkingAgent>) {
    let began = format::parse(&reply.created_at);
    for provider in Provider::ALL {
        let holder = format!("{}:agents", provider.id());
        let Some(holder) = reply.tools().find(|tool| tool.id == holder) else {
            continue;
        };
        for agent in &holder.agents {
            let known = |one: &WorkingAgent| one.message == reply.id && one.id == agent.id;
            if agent.status != ActivityStatus::Running || working.iter().any(known) {
                continue;
            }
            let model = agent.model.as_deref().map(str::trim);
            working.push(WorkingAgent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                message: reply.id.clone(),
                provider,
                began: began
                    .zip(agent.start_ms)
                    .map(|(began, start)| began + start as Millis),
                model: model
                    .filter(|model| !model.is_empty())
                    .map(names::model_name),
            });
        }
    }
}

/// A copy of a message without its work, whose blocks are not copied first.
fn without_work(message: &Message) -> Message {
    let answer = message.blocks.iter().filter(|block| {
        // What a list tells of a running reply's work is in its other fields.
        matches!(block, Block::Markdown { .. })
    });
    Message {
        blocks: answer.cloned().collect(),
        id: message.id.clone(),
        role: message.role,
        images: Vec::new(),
        skills: Vec::new(),
        mentions: Vec::new(),
        status: message.status,
        created_at: message.created_at.clone(),
        error: message.error.clone(),
        usage: message.usage.clone(),
        rerouted: message.rerouted.clone(),
        goal: message.goal.clone(),
        account_usage: message.account_usage.clone(),
        prompt_tokens_estimate: message.prompt_tokens_estimate,
        duration_ms: message.duration_ms,
        time_spent: None,
        settings: message.settings.clone(),
        model_name: message.model_name.clone(),
        author_name: message.author_name.clone(),
        execution_label: message.execution_label.clone(),
        run_id: message.run_id.clone(),
        plan: message.plan.clone(),
        proposed_plans: Vec::new(),
        visualizations: Vec::new(),
        artifacts: Vec::new(),
        published_artifacts: Vec::new(),
        sent_files: Vec::new(),
        extra_sent_files: Vec::new(),
        later_sent_files: Vec::new(),
        screens: Vec::new(),
        questions: message.questions.clone(),
        elicitations: message.elicitations.clone(),
        steering: Vec::new(),
        steering_places: Vec::new(),
        compact: message.compact,
        compactions: message.compactions.clone(),
        file_changes: None,
        files_undone: message.files_undone,
        undone_edits: message.undone_edits.clone(),
        workflow: message.workflow.clone(),
        native_workflows: None,
        background_wait: message.background_wait,
        interim: message.interim.clone(),
        resting: message.resting.clone(),
        took_over: message.took_over.clone(),
        usage_limit: message.usage_limit.clone(),
        auto_continue: message.auto_continue.clone(),
        sent_by: message.sent_by.clone(),
        idle_compact: message.idle_compact,
        from_chat: message.from_chat.clone(),
        from_work: message.from_work.clone(),
        senders: message.senders.clone(),
        changes: message.changes,
        read_as: None,
        time_told: None,
    }
}

/// Whether two copies of a message read the same, however often each changed.
fn same(held: &Message, read: &Message) -> bool {
    if held.read_as.is_some() && held.read_as == read.read_as {
        return true;
    }
    // Compared without what only this window keeps.
    let read = Message {
        changes: held.changes,
        read_as: held.read_as,
        time_told: held.time_told.clone(),
        ..read.clone()
    };
    *held == read
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub fn saved(value: Value) -> Saved {
        read::json(&value.to_string()).unwrap()
    }

    fn message(id: &str, role: &str, more: Value) -> Value {
        let mut message = json!({
            "id": id, "role": role, "status": "complete", "createdAt": "2026-12-22T10:00:00.000Z",
            "blocks": [{ "type": "markdown", "text": format!("{id} says") }],
        });
        let more = more.as_object().unwrap().clone();
        message.as_object_mut().unwrap().extend(more);
        message
    }

    fn call(id: &str) -> Value {
        json!({ "type": "activity", "text": "Bash", "tool": { "id": id, "revision": 1,
            "category": "tool", "name": "Bash", "status": "complete" } })
    }

    /// The lists hear nothing as a chat opens only where its row read whole is the one they made of
    /// what is kept of it: `REAL_CHATS=<copy of the app's data> cargo test --lib rows_of_real_chats --
    /// --ignored` tells how many differ and in what.
    #[test]
    #[ignore = "needs a copy of real chats"]
    fn rows_of_real_chats_are_alike_read_either_way() {
        let folder = std::env::var("REAL_CHATS").expect("REAL_CHATS names a copy of an app's data");
        let files = std::fs::read_dir(std::path::Path::new(&folder).join("chats")).unwrap();
        let files: Vec<_> = files.map(|file| file.unwrap().path()).collect();
        let unlike: Vec<_> = files
            .par_iter()
            .map(|file| {
                let text = std::fs::read_to_string(file).unwrap();
                let listed = agent_studio_core::light::listed(text.clone()).text;
                let listed = Row::read(read::json(&listed).unwrap());
                let saved: Saved = read::json(&text).unwrap();
                listed.unlike(&Whole::from(saved).row().1)
            })
            .collect();
        let mut counts = std::collections::BTreeMap::new();
        for part in unlike.iter().flatten() {
            *counts.entry(*part).or_insert(0) += 1;
        }
        // One left with a reply that runs tells of its sub-agents, whose calls are not kept.
        let all = unlike.iter().filter(|unlike| !unlike.is_empty()).count();
        assert!(all <= 5, "{all} of {} chats: {counts:?}", files.len());
    }

    #[test]
    fn a_row_holds_what_a_list_shows() {
        let row = |messages: Value| {
            Row::read(saved(json!({
                "id": "chat", "title": "A chat", "archived": true, "messages": messages,
                "settings": { "provider": "claude", "model": "opus" }, "updatedAt": "3",
            })))
        };
        let empty = row(json!([]));
        assert_eq!((empty.title.as_ref(), empty.archived), ("A chat", true));
        assert!(empty.last().is_none() && empty.running().is_none());
        let done = row(json!([
            message("u1", "user", json!({})),
            message(
                "a1",
                "assistant",
                json!({ "blocks": [call("t"), { "type": "markdown", "text": "Done" }] })
            ),
        ]));
        assert_eq!(done.messages, 2);
        assert_eq!(done.latest_reply().unwrap().text(), "Done");
        assert_eq!(done.latest_reply().unwrap().blocks.len(), 1, "not its work");
        // The app's own compaction comes after the reply a list tells of.
        let compacted = row(json!([
            message("a1", "assistant", json!({})),
            message("u2", "user", json!({ "idleCompact": true })),
            message(
                "a2",
                "assistant",
                json!({ "idleCompact": true, "status": "running" })
            ),
        ]));
        assert_eq!(compacted.latest_reply().unwrap().id, "a1");
        assert_eq!(compacted.running().unwrap().id, "a2");
        assert_eq!(compacted.last().unwrap().id, "a2");
    }

    #[test]
    fn a_chat_read_again_keeps_the_reply_the_window_follows() {
        let mut chat = Chat::default();
        let copy = |text: &str| {
            let running = json!({ "status": "running", "runId": "run",
                "blocks": [{ "type": "markdown", "text": text }] });
            saved(json!({ "id": "chat", "title": text, "messages": [
                message("u1", "user", json!({})), message("a1", "assistant", running)] }))
        };
        chat.take(copy("One").into(), |_| false);
        let heard = chat.hear("run", vec![Event::Text("One two three".into())]);
        assert_eq!(heard, Some(Applied::Changed));
        assert_eq!(chat.hear("another", vec![]), None);
        chat.take(copy("One two").into(), |message| message.is_running());
        assert_eq!(chat.title, "One two", "its fields are taken");
        assert_eq!(chat.messages[1].text(), "One two three", "its reply is not");
        assert_eq!(chat.messages[0].changes, 0, "nothing changed there");
        // Blocks are still found where they are.
        chat.hear("run", vec![Event::Text("Done".into())]);
        assert_eq!(chat.messages[1].blocks.len(), 1);
        chat.end("run", Ok("complete".into()), 1200.);
        assert_eq!(chat.messages[1].status, Status::Complete);
        assert_eq!(chat.messages[1].duration_ms, Some(1200.));
        let changes = chat.messages[1].changes;
        chat.take(copy("Done otherwise").into(), |message| {
            message.is_running()
        });
        assert_eq!(chat.messages[1].text(), "Done otherwise");
        assert_eq!(chat.messages[1].changes, changes + 1);
    }

    #[test]
    fn a_row_of_a_whole_chat_is_the_row_of_its_saved_copy() {
        let copy = saved(json!({ "id": "chat", "title": "A chat", "messages": [
            message("u1", "user", json!({})),
            message("a1", "assistant", json!({ "status": "running", "runId": "r", "blocks": [
                call("t"), { "type": "markdown", "text": "So far" }] })),
        ] }));
        let mut chat = Chat::default();
        chat.take(copy.clone().into(), |_| false);
        let (own, read) = (chat.row(), Row::read(copy));
        assert_eq!(own.messages, read.messages);
        assert_eq!(own.running(), read.running());
        assert_eq!(own.tail().count(), read.tail().count());
        assert_eq!(own.title, read.title);
    }
}
