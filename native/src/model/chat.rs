//! A chat as the window holds it. Lists hold a `Row` of each, its fields and its newest messages
//! without their work; one that is shown, or whose reply runs, is held whole in a `Chat`, which
//! takes in what its running reply reports (docs/standards/performance.md: one conversation moves,
//! never all).
use super::{
    events::{self, Applied, Event, Places},
    message::{self, *},
    names, read,
    settings::Head,
    started,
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
    de::{IgnoredAny, MapAccess, Visitor},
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
    /// The reply that made the plan its latest one goes on with, that one or one before it, without its work.
    planned: Option<Arc<Message>>,
    /// Its latest reply that its user hears of.
    told: Option<Told>,
    /// The sub-agents at work for its running reply.
    agents: Arc<[WorkingAgent]>,
    said: Arc<Said>,
    /// What each of its replies used and when, which usage is worked out from.
    pub spent: Records,
}

/// The latest reply of a chat that its user hears of (`toldMessages` in src/lib/started-chats.ts): what it
/// answers another chat's agent is that one's news, and leaves the chat as its user had it. That one may ask
/// the moment the reply before it ended.
#[derive(Clone, Debug)]
struct Told {
    reply: Arc<Message>,
    /// It works for the chat that started this one, and is that one's to tell.
    for_starter: bool,
}

/// Which reply of a chat that is, of those up to the one at `latest`, with the message it answers. `asks` says
/// of a message by which somebody asks for something whether an agent does that needs the answer itself.
fn told(
    latest: usize,
    is_reply: impl Fn(usize) -> bool,
    asks: impl Fn(usize) -> Option<bool>,
) -> Option<(usize, Option<usize>)> {
    let mut last = None;
    for at in (0..=latest).rev() {
        if is_reply(at) {
            last.get_or_insert(at);
        } else if let Some(for_agent) = asks(at) {
            match last {
                Some(reply) if !for_agent => return Some((reply, Some(at))),
                _ => last = None,
            }
        }
    }
    last.map(|reply| (reply, None))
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
    #[serde(default)]
    after_stop: Option<IgnoredAny>,
    #[serde(default)]
    from_work: Option<IgnoredAny>,
    #[serde(default)]
    from_chat: Option<IgnoredAny>,
    #[serde(default, deserialize_with = "read::each")]
    senders: Vec<message::Sender>,
    #[serde(default)]
    answer_to: Option<IgnoredAny>,
    #[serde(default)]
    goes_on_with: Option<IgnoredAny>,
    #[serde(default)]
    asked_for: Option<IgnoredAny>,
    #[serde(default)]
    plan: Option<IgnoredAny>,
    #[serde(default)]
    workflow: Option<IgnoredAny>,
}

/// Whether a message asks its chat for something, rather than being a reply or the app going on after a
/// usage limit or a stop, or compacting.
fn asks(role: Role, sent_by: Option<&str>, own: bool) -> bool {
    role == Role::User && sent_by != Some("limit") && !own
}

/// What a message does to the plan its chat's agent goes through.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// It asks for something new.
    Asks,
    /// It tells of a plan.
    Plans,
    /// The agent goes on with the one it has, by itself or as its app has it: what it left running reports,
    /// chats it started end, another chat writes to it or answers it, its limit resets, or it is compacted.
    GoesOn,
}

impl Turn {
    /// Of a message that `asks` for something, or `reports` what goes on beside its chat.
    fn of(
        asks: bool,
        reports: bool,
        writers: started::Writers,
        starter: Option<&SharedString>,
        plans: bool,
    ) -> Self {
        let starter = starter.map(|starter| &**starter);
        let brings = writers.brings || started::wakes(writers, starter);
        match asks && !reports && !brings {
            true => Self::Asks,
            false if plans => Self::Plans,
            false => Self::GoesOn,
        }
    }
}

impl Glance {
    fn turn(&self, starter: Option<&SharedString>) -> Turn {
        let others = self.answer_to.is_some();
        Turn::of(
            self.asks(),
            self.from_work.is_some() || self.from_chat.is_some() || others,
            self.writers(),
            starter,
            self.plan.is_some() || self.workflow.is_some(),
        )
    }

    fn writers(&self) -> started::Writers<'_> {
        started::Writers {
            senders: &self.senders,
            brings: self.goes_on_with.is_some() || self.asked_for.is_some(),
        }
    }

    fn asks(&self) -> bool {
        let own = self.idle_compact || self.after_stop.is_some();
        asks(self.role, self.sent_by.as_deref(), own)
    }
}

/// Which message made the plan that is gone through at the one at `at`: that, or the last before it that tells
/// of one, while nobody asked for something new.
fn planned(at: usize, turn: impl Fn(usize) -> Turn) -> Option<usize> {
    let mut back = (0..=at)
        .rev()
        .map(|at| (at, turn(at)))
        .take_while(|(_, turn)| *turn != Turn::Asks);
    Some(back.find(|(_, turn)| *turn == Turn::Plans)?.0)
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
        let asked = (0..from)
            .rev()
            .find(|at| known(*at).is_some_and(Glance::asks));
        let tail: Vec<Message> = (from..count).filter_map(whole).collect();
        let agents = working_agents(&tail, |id| {
            let at = (0..from).find(|at| known(*at).is_some_and(|glance| glance.id == id))?;
            whole(at).map(Cow::Owned)
        });
        let row = Self::of_head(saved.head);
        let held = |message: Message| Arc::new(light(message));
        let said = Arc::new(said(&tail));
        let tail: Vec<Arc<Message>> = tail.into_iter().map(held).collect();
        let turn = |at: usize| {
            let starter = started::starter(&row);
            known(at).map_or(Turn::GoesOn, |glance| glance.turn(starter))
        };
        let planned = reply.and_then(|reply| planned(reply, turn));
        let of_tail = |at: usize| match known(at).filter(|_| from <= at) {
            Some(glance) => tail.iter().find(|own| own.id == glance.id).cloned(),
            None => whole(at).map(held),
        };
        let planned = planned.and_then(of_tail);
        let is_reply = |at: usize| {
            known(at).is_some_and(|glance| glance.role == Role::Assistant && !glance.idle_compact)
        };
        let asks = |at: usize| {
            let glance = known(at).filter(|glance| glance.asks())?;
            Some(glance.answer_to.is_some())
        };
        let told = reply.and_then(|reply| told(reply, is_reply, asks));
        let told = told.and_then(|(reply, asked)| {
            let writers = asked.and_then(known).map(Glance::writers);
            Some(Told {
                reply: of_tail(reply)?,
                for_starter: writers.is_some_and(|by| started::by_starter(&row, by)),
            })
        });
        Self {
            messages: count,
            workflow_began: sender.as_deref() == Some("workflow"),
            spent: records::of_saved(&row.id, &row.settings, &saved.messages),
            asked: asked.and_then(whole).map(held),
            planned,
            told,
            agents: agents.into(),
            said,
            tail,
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
            planned: self.planned.clone(),
            told: self.told.clone(),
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
        let either = |a: &Option<Arc<Message>>, b: &Option<Arc<Message>>| {
            a.is_some() == b.is_some() && a.iter().zip(b).all(|(a, b)| alike(a, b))
        };
        let parts = [
            ("raw", self.raw == other.raw),
            ("messages", self.messages == other.messages),
            ("workflow", self.workflow_began == other.workflow_began),
            ("tail", tail),
            ("asked", either(&self.asked, &other.asked)),
            ("planned", either(&self.planned, &other.planned)),
            ("told", self.tells_as(other, alike)),
            ("agents", self.agents == other.agents),
            ("spent", self.spent == other.spent),
        ];
        let unlike = parts.into_iter().filter(|(_, alike)| !alike);
        unlike.map(|(name, _)| name).collect()
    }

    /// Whether two rows tell a list the same, whichever copies of the chat they were read from.
    pub fn is_like(&self, other: &Self) -> bool {
        self.is_alike(other, without_work)
    }

    /// The same, but for the answers of replies that still write them, which no list tells.
    pub fn is_no_news_to(&self, other: &Self) -> bool {
        self.is_alike(other, |message| match message.is_running() {
            true => Message {
                blocks: Vec::new(),
                ..without_work(message)
            },
            false => without_work(message),
        })
    }

    fn is_alike(&self, other: &Self, of: impl Fn(&Message) -> Message) -> bool {
        let alike = |a: &Arc<Message>, b: &Arc<Message>| same(&of(a), &of(b));
        let either = |a: &Option<Arc<Message>>, b: &Option<Arc<Message>>| {
            a.is_some() == b.is_some() && a.iter().zip(b).all(|(a, b)| alike(a, b))
        };
        self.raw == other.raw
            && (self.messages, self.workflow_began) == (other.messages, other.workflow_began)
            && self.tail.len() == other.tail.len()
            && self.tail.iter().zip(&other.tail).all(|(a, b)| alike(a, b))
            && either(&self.asked, &other.asked)
            && either(&self.planned, &other.planned)
            && self.tells_as(other, alike)
            && self.agents == other.agents
            && self.spent == other.spent
    }

    /// Whether its user hears of the same reply in two rows, by what makes two messages `alike` there.
    fn tells_as(&self, other: &Self, alike: impl Fn(&Arc<Message>, &Arc<Message>) -> bool) -> bool {
        match (&self.told, &other.told) {
            (Some(one), Some(two)) => {
                one.for_starter == two.for_starter && alike(&one.reply, &two.reply)
            }
            (one, two) => one.is_none() && two.is_none(),
        }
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
        let asks = |message: &&Arc<Message>| message.asks_its_chat();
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

    /// Its reply that runs, the app's own idle compaction among them: the newest, for one that handed
    /// over to the next is still saved while that runs.
    pub fn running(&self) -> Option<&Message> {
        let mut messages = self.tail.iter().rev().map(|message| &**message);
        messages.find(|message| message.is_reply() && message.is_running())
    }

    /// Its latest reply, but for the app's own idle compactions.
    pub fn latest_reply(&self) -> Option<&Message> {
        let mut messages = self.tail.iter().rev().map(|message| &**message);
        messages.find(|message| message.is_reply() && !message.idle_compact)
    }

    /// Its latest reply that its user hears of, but for what it did for the chat that started it: what it
    /// answers another chat's agent is that one's news, and leaves the chat as its user had it.
    pub fn told_reply(&self) -> Option<&Message> {
        self.told.as_ref().map(|told| &*told.reply)
    }

    /// Whether that reply is another chat's to tell, which started this one and has it work.
    pub fn is_told_by_starter(&self) -> bool {
        self.told.as_ref().is_some_and(|told| told.for_starter)
    }

    /// Since when it stands as it does with its last reply that its user hears of: since that asks them something,
    /// since a stop cut it off, or since it ended. Nothing where nobody noted that.
    pub fn stands_since(&self) -> Option<Millis> {
        if let Some(asks) = self.running().filter(|reply| reply.awaits_answer()) {
            return asks.asks_since();
        }
        let reply = self.latest_reply()?;
        if let Some(cut) = reply.cut_off() {
            // It asks still what it had asked by then.
            return match reply.still_asks() {
                Some(_) => reply.asks_since(),
                None => format::parse(&cut.at),
            };
        }
        // What it answered other chats' agents since leaves it as its user had it.
        let told = self.told_reply().unwrap_or(reply);
        let began = format::parse(&told.created_at)?;
        match told.duration_ms {
            Some(took) => Some(began + took as Millis),
            None if told.id != reply.id => None,
            // One that was cut off has nobody who noted when: its chat was changed last then.
            None => format::parse(&self.updated_at)
                .filter(|at| *at >= began)
                .or(Some(began)),
        }
    }

    /// The reply that tells how far its agent is with its plan: of those that run the newest that does, since
    /// one that takes over another runs beside it, else its latest, or the one whose plan that goes on with.
    pub fn planned(&self) -> Option<&Message> {
        let mut running = self.tail().rev().filter(|message| message.is_running());
        let runs = running.find(|reply| reply.has_steps());
        runs.or(self.planned.as_deref().filter(|reply| reply.has_steps()))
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

impl Message {
    /// Whether it asks its chat for something (`asks`).
    fn asks_its_chat(&self) -> bool {
        let own = self.idle_compact || self.after_stop.is_some();
        asks(self.role, self.sent_by.as_deref(), own)
    }

    fn turn(&self, starter: Option<&SharedString>) -> Turn {
        let others = self.answer_to.is_some();
        Turn::of(
            self.asks_its_chat(),
            self.from_work.is_some() || self.from_chat.is_some() || others,
            self.writers(),
            starter,
            self.plan.is_some() || self.workflow.is_some(),
        )
    }

    pub fn writers(&self) -> started::Writers<'_> {
        started::Writers {
            senders: &self.senders,
            brings: self.goes_on_with.is_some() || self.asked_for,
        }
    }
}

/// A message without the work its reply recorded, as the lists hold it.
fn light(mut message: Message) -> Message {
    message
        .blocks
        .retain(|block| matches!(block, Block::Markdown { .. }));
    message.file_changes = None;
    message.memory = None;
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

/// Whose conversation a chat is that is a sub-agent's (`work::within`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Within {
    /// The chat it works for.
    pub chat: SharedString,
    /// Its id among the sub-agents of that chat's replies.
    pub agent: SharedString,
}

impl Within {
    /// What its conversation is called among the chats the window shows.
    pub fn id(&self) -> SharedString {
        format!("{}/{}", self.chat, self.agent).into()
    }
}

/// A chat held whole.
#[derive(Debug, Default)]
pub struct Chat {
    /// None for a chat of its own.
    pub within: Option<Within>,
    /// How the replies of a sub-agent's conversation came out that did not come to their end, by each.
    pub ended: HashMap<SharedString, &'static str>,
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

    /// The conversation of a sub-agent of `of`, called `name`, with no message yet: it works where that chat
    /// does.
    pub fn within(of: &Chat, within: Within, name: SharedString) -> Self {
        let head = Head {
            id: within.id(),
            title: name,
            settings: of.settings.clone(),
            location: of.location.clone(),
            ..Head::default()
        };
        Self {
            within: Some(within),
            head: Arc::new(head),
            ..Self::default()
        }
    }

    /// The chat it is, or whose sub-agent it is of: what the workspace knows it by.
    pub fn owner(&self) -> &SharedString {
        self.within.as_ref().map_or(&self.id, |own| &own.chat)
    }

    /// Takes what a sub-agent's conversation came to, and what it is called.
    pub fn goes_on(
        &mut self,
        name: SharedString,
        messages: Vec<Message>,
        ended: HashMap<SharedString, &'static str>,
        reading: Reading,
    ) {
        if self.title != name {
            let head = Head {
                title: name,
                ..(*self.head).clone()
            };
            self.head = Arc::new(head);
        }
        (self.messages, self.ended, self.reading) = (messages, ended, reading);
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
            .rev()
            .find(|message| message.is_reply() && message.is_running())
    }

    pub fn latest_reply(&self) -> Option<&Message> {
        self.messages
            .iter()
            .rev()
            .find(|message| message.is_reply())
    }

    /// Its latest reply that did something for whoever asked. A compaction, its user's or the app's own, only made
    /// room: that is a row of the chat, which tells of itself, and what the last reply took, changed and planned is
    /// still that of the one before it.
    pub fn latest_work(&self) -> Option<&Message> {
        let mut messages = self.messages.iter().rev();
        messages.find(|message| message.is_reply() && !message.compact)
    }

    /// The reply that made the plan its agent goes through at the message `id`: that one, or the last before it
    /// that tells of a plan, as long as nobody asked for something new since.
    pub fn planned(&self, id: &str) -> Option<&Message> {
        let at = self.messages.iter().rposition(|message| message.id == id)?;
        self.planned_at(at).map(|at| &self.messages[at])
    }

    fn planned_at(&self, at: usize) -> Option<usize> {
        let starter = started::starter(&self.head);
        planned(at, |at| self.messages[at].turn(starter))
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
        let asked = before.iter().rev().find(|message| message.asks_its_chat());
        let agents = working_agents(tail, |id| {
            let mut before = before.iter().rev();
            before.find(|message| message.id == id).map(Cow::Borrowed)
        });
        let held = |message: &Message| Arc::new(without_work(message));
        let said = Arc::new(said(tail));
        let tail: Vec<Arc<Message>> = tail.iter().map(held).collect();
        let planned = reply.and_then(|reply| self.planned_at(reply));
        let of_tail = |at: usize| match at.checked_sub(from) {
            Some(at) => tail[at].clone(),
            None => held(&before[at]),
        };
        let planned = planned.map(of_tail);
        let is_reply = |at: usize| {
            let message = &self.messages[at];
            message.is_reply() && !message.idle_compact
        };
        let asks = |at: usize| {
            let message = Some(&self.messages[at]).filter(|message| message.asks_its_chat())?;
            Some(message.answer_to.is_some())
        };
        let told = reply.and_then(|reply| told(reply, is_reply, asks));
        let told = told.map(|(reply, asked)| {
            let writers = asked.map(|at| self.messages[at].writers());
            Told {
                reply: of_tail(reply),
                for_starter: writers.is_some_and(|by| started::by_starter(&self.head, by)),
            }
        });
        Row {
            raw: Arc::new(self.raw.clone()),
            head: self.head.clone(),
            messages: count,
            workflow_began: sender == Some("workflow"),
            tail,
            asked: asked.map(held),
            planned,
            told,
            agents: agents.into(),
            said,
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
        memory: None,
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
        about: message.about.clone(),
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
        cut_off: message.cut_off.clone(),
        after_stop: message.after_stop.clone(),
        sent_by: message.sent_by.clone(),
        idle_compact: message.idle_compact,
        from_chat: message.from_chat.clone(),
        from_work: message.from_work.clone(),
        senders: message.senders.clone(),
        answer_to: message.answer_to.clone(),
        goes_on_with: message.goes_on_with.clone(),
        asked_for: message.asked_for,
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

    /// Its user hears of a chat what answered them, whichever agents of others asked it something since. A row
    /// says so read from a saved chat and made of one held whole.
    #[test]
    fn its_user_hears_of_the_last_reply_that_was_for_them() {
        let told = |fields: Value, messages: &[Value]| {
            let mut chat = json!({ "id": "chat", "title": "A chat", "messages": messages });
            chat.as_object_mut()
                .unwrap()
                .extend(fields.as_object().cloned().unwrap());
            let copy = saved(chat);
            let mut whole = Chat::default();
            whole.take(copy.clone().into(), |_| false);
            let (read, own) = (Row::read(copy), whole.row());
            assert_eq!(read.unlike(&own), [""; 0]);
            assert!(read.is_like(&own));
            let id = |row: &Row| row.told_reply().map(|reply| reply.id.to_string());
            assert_eq!(id(&read), id(&own));
            assert_eq!(read.is_told_by_starter(), own.is_told_by_starter());
            (id(&read), read.is_told_by_starter())
        };
        let user = |id: &str, more: Value| message(id, "user", more);
        let reply = |id: &str| message(id, "assistant", json!({ "runId": id }));
        let by = |chat: &str| json!([{ "chatId": chat, "name": chat }]);
        let asked = |id: &str| user(id, json!({ "senders": by("asker"), "answerTo": "asker" }));
        let none = json!({});
        let own = [user("u1", none.clone()), reply("a1")];
        let is = |id: &str| (Some(id.to_owned()), false);
        assert_eq!(told(none.clone(), &own), is("a1"));
        let quiet = [own.to_vec(), vec![asked("u2"), reply("a2")]].concat();
        assert_eq!(told(none.clone(), &quiet), is("a1"));
        let limit = user("l", json!({ "sentBy": "limit" }));
        let more = [
            quiet.clone(),
            vec![limit, reply("a3"), asked("u4"), reply("a4")],
        ]
        .concat();
        assert_eq!(told(none.clone(), &more), is("a1"));
        // One an agent has yet to be answered in, and one that only agents asked.
        assert_eq!(told(none.clone(), &more[..more.len() - 1]), is("a1"));
        assert_eq!(told(none.clone(), &quiet[2..]), (None, false));
        assert_eq!(told(none.clone(), &[]), (None, false));
        // What its user asks after that is theirs again, and a compaction tells nothing.
        let compacts = message("c", "assistant", json!({ "idleCompact": true }));
        let theirs = [more, vec![user("u5", none.clone()), reply("a5"), compacts]].concat();
        assert_eq!(told(none.clone(), &theirs), is("a5"));
        // One that a started chat does for its starter is that one's to tell.
        let started = json!({ "startedBy": { "chatId": "starter" } });
        let task = user("u1", json!({ "senders": by("starter") }));
        let work = [vec![task, reply("a1")], quiet[2..].to_vec()].concat();
        assert_eq!(told(started.clone(), &work), (Some("a1".into()), true));
        assert_eq!(told(started.clone(), &quiet), is("a1"));
        // What that one brought it back is for its own user, who had it ask that.
        let back = user(
            "u6",
            json!({ "senders": by("starter"), "goesOnWith": "u1" }),
        );
        let work = [own.to_vec(), vec![back, reply("a6")]].concat();
        assert_eq!(told(started, &work), is("a6"));
    }

    /// Since when a chat stands so goes by the reply its user hears of, whatever it answered an agent since.
    #[test]
    fn a_chat_stands_so_since_its_last_reply_for_its_user() {
        let since = |messages: &[Value]| {
            let chat = json!({ "id": "chat", "title": "A chat", "messages": messages,
                "updatedAt": "2026-12-20T12:30:00.000Z" });
            Row::read(saved(chat)).stands_since()
        };
        let at = |minute: u32| format!("2026-12-20T12:{minute:02}:00.000Z");
        let time = |minute: u32| format::parse(&at(minute));
        let reply = |id: &str, minute: u32, more: Value| {
            let mut fields = json!({ "createdAt": at(minute) });
            fields
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().cloned().unwrap());
            message(id, "assistant", fields)
        };
        let user = message("u1", "user", json!({}));
        let asked = message("u2", "user", json!({ "answerTo": "asker" }));
        let took = json!({ "durationMs": 60_000 });
        let (own, answer) = (reply("a1", 10, took.clone()), reply("a2", 20, took));
        let whole = [user.clone(), own, asked.clone(), answer.clone()];
        assert_eq!(since(&whole[..2]), time(11));
        assert_eq!(since(&whole), time(11));
        assert_eq!(since(&whole[2..]), time(21), "only agents asked it");
        // Of one that nobody noted the end of, the chat's last change tells nothing any more.
        let stopped = reply("a1", 10, json!({ "status": "cancelled" }));
        assert_eq!(since(&[user.clone(), stopped.clone()]), time(30));
        assert_eq!(since(&[user, stopped, asked, answer]), None);
        let cut = json!({ "status": "cancelled", "cutOff": { "at": at(22), "by": "app" } });
        let cut = [&whole[..3], &[reply("a2", 20, cut)]].concat();
        assert_eq!(since(&cut), time(22));
    }

    /// A plan is gone through until somebody asks for something new, whichever of the agent's own turns come
    /// meanwhile. A row says so read from a saved chat and made of one held whole.
    #[test]
    fn a_plan_goes_on_through_what_nobody_asked_for() {
        let plan = |steps: &[&str]| {
            let steps = steps.iter().enumerate();
            let steps = steps.map(
                |(at, status)| json!({ "id": at.to_string(), "title": "Step", "status": status }),
            );
            json!({ "plan": { "revision": 1, "steps": steps.collect::<Vec<_>>() } })
        };
        let of = |fields: Value, turns: &[(Value, Value)]| {
            let turns = turns.iter().enumerate();
            let messages = turns.flat_map(|(at, (asked, reply))| {
                let ids = [format!("u{at}"), format!("a{at}")];
                [
                    message(&ids[0], "user", asked.clone()),
                    message(&ids[1], "assistant", reply.clone()),
                ]
            });
            let mut chat = json!({ "id": "chat", "title": "A chat", "messages": messages.collect::<Vec<_>>() });
            chat.as_object_mut()
                .unwrap()
                .extend(fields.as_object().cloned().unwrap());
            let copy = saved(chat);
            let mut whole = Chat::default();
            whole.take(copy.clone().into(), |_| false);
            let (read, own) = (Row::read(copy), whole.row());
            assert_eq!(read.unlike(&own), [""; 0]);
            assert!(read.is_like(&own));
            let id = |row: &Row| row.planned().map(|reply| reply.id.to_string());
            assert_eq!(id(&read), id(&own));
            id(&read)
        };
        let (none, asks) = (json!({}), json!({}));
        let steps = plan(&["complete", "running", "pending"]);
        let begins = |more: Value| {
            of(
                json!({}),
                &[(asks.clone(), steps.clone()), (more, none.clone())],
            )
        };
        // Its own work reports, a chat writes to it, chats it started end, a limit resets, the app compacts it.
        for more in [
            json!({ "fromWork": { "kind": "monitor" } }),
            json!({ "fromChat": { "name": "Another" } }),
            json!({ "senders": [{ "chatId": "asker", "name": "Asker" }], "answerTo": "asker" }),
            json!({ "senders": [{ "chatId": "asked", "name": "Asked" }], "askedFor": true }),
            json!({ "senders": [{ "chatId": "review", "name": "Review", "result": "complete" }] }),
            json!({ "sentBy": "limit" }),
        ] {
            assert_eq!(begins(more.clone()).as_deref(), Some("a0"), "{more}");
        }
        // Its user asks for something else, and so may the chat that started it, whatever that is saved with.
        assert_eq!(begins(json!({})), None);
        let starter =
            json!({ "senders": [{ "chatId": "starter", "name": "Mine", "result": "complete" }] });
        let started = json!({ "startedBy": { "chatId": "starter" } });
        assert_eq!(
            of(
                started,
                &[(asks.clone(), steps.clone()), (starter, none.clone())]
            ),
            None
        );
        // However many of those turns there are, and until one of them makes a plan or gives it up.
        let watch = json!({ "fromWork": { "kind": "monitor" } });
        let compacts = json!({ "idleCompact": true });
        let turn = |reply: &Value| (watch.clone(), reply.clone());
        let mut turns = vec![
            (asks.clone(), steps.clone()),
            turn(&none),
            (compacts.clone(), compacts),
            turn(&none),
        ];
        assert_eq!(of(json!({}), &turns).as_deref(), Some("a0"));
        turns.push(turn(&plan(&["running"])));
        turns.push(turn(&none));
        assert_eq!(of(json!({}), &turns).as_deref(), Some("a4"));
        turns.push(turn(&plan(&[])));
        assert_eq!(of(json!({}), &turns), None);
        // One that takes over another runs beside it, which goes on with its plan.
        let mut runs = steps.clone();
        runs["status"] = "running".into();
        let beside = [
            (asks.clone(), runs),
            (asks.clone(), json!({ "status": "running" })),
        ];
        assert_eq!(of(json!({}), &beside).as_deref(), Some("a0"));
        // The app's own compaction hides nothing.
        let compacts = json!({ "idleCompact": true, "status": "running" });
        assert_eq!(
            of(json!({}), &[(asks, steps), (compacts.clone(), compacts)]).as_deref(),
            Some("a0")
        );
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
