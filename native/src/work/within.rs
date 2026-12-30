//! A sub-agent's conversation as a chat of its own: the task it was given, what it said and did among
//! what its user wrote to it, and what it came to, made of what the replies of its chat record of it.
//!
//! What shows a chat shows this the same way: its end is followed, its work folds, words are found in it.
//! What it shows goes by the chat it works for all the same (`Chat::owner`), whose replies made its calls
//! and keep their results, and nothing in it changes that chat.
mod passes;

use passes::{Names, Passes};
pub use passes::{tells_one, told_one};

use super::{
    outcome::{self, Outcome},
    subagents::{self, Found, Runs, carried, is_carried},
};
use crate::{
    format::{self, Millis},
    model::{
        Activity, ActivityStatus, Agent, AgentTold, Block, Chat, ChatSettings, FileChanges,
        FileEdit, Message, Progress, Provider, Role, Row, Sender, Status, Steering, SteeringPlace,
        Tool, Within, WorkingAgent,
    },
};
use gpui_kit::{App, AppContext as _, Entity, SharedString};
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// What a sub-agent is called whose model nobody told.
const UNNAMED: &str = "Sub-agent";

/// The conversation of one sub-agent, kept up as its chat goes on.
pub struct Inside {
    of: Entity<Chat>,
    within: Within,
    chat: Entity<Chat>,
    /// Each reply of its chat as it was looked at last: how often it had changed, and what it told of the
    /// sub-agent, where it has it.
    looked: HashMap<SharedString, (u64, bool, Option<u64>)>,
}

impl Inside {
    /// That of the sub-agent `agent` of the chat `of`.
    pub fn new(of: Entity<Chat>, agent: SharedString, cx: &mut App) -> Self {
        let within = Within {
            chat: of.read(cx).id.clone(),
            agent,
        };
        let chat = Chat::within(of.read(cx), within.clone(), UNNAMED.into());
        let mut own = Self {
            of,
            within,
            chat: cx.new(|_| chat),
            looked: HashMap::new(),
        };
        own.follow(cx);
        own
    }

    pub fn within(&self) -> &Within {
        &self.within
    }

    /// The conversation, as a chat.
    pub fn chat(&self) -> &Entity<Chat> {
        &self.chat
    }

    /// The chat it works for.
    pub fn of(&self) -> &Entity<Chat> {
        &self.of
    }

    /// Takes in what the replies of its chat record of it now.
    pub fn follow(&mut self, cx: &mut App) {
        let of = self.of.read(cx);
        let mut moved = of.reading != self.chat.read(cx).reading;
        let mut made: Vec<(SharedString, Option<Made>)> = Vec::new();
        let (mut name, mut ran) = (None, [None, None]);
        let all_carried = carried(&of.messages);
        let replies = of.messages.iter().enumerate();
        for (at, message) in replies.filter(|(_, message)| message.is_reply()) {
            let known = self.looked.get(&message.id).copied();
            // One that never had it is looked through again once it changes.
            if known.is_some_and(|(changes, _, told)| changes == message.changes && told.is_none())
            {
                continue;
            }
            let carried = all_carried.contains(&message.id);
            let same = known.filter(|known| (known.0, known.1) == (message.changes, carried));
            let found = subagents::find(message, &self.within.agent);
            let woken = !made.is_empty();
            let beside = |found: Found| Beside {
                carried,
                passes: passes::passes(&of.messages, at, found.agent, woken),
                ran: ran.clone(),
            };
            let told = match same {
                Some((.., told)) => told,
                None => found.map(|found| mark(message, found, &beside(found))),
            };
            self.looked
                .insert(message.id.clone(), (message.changes, carried, told));
            let Some((found, told)) = found.zip(told) else {
                moved |= known.is_some_and(|known| known.2.is_some());
                continue;
            };
            name = Some(found.agent.name.clone());
            let stands = known.is_some_and(|known| known.2 == Some(told));
            moved |= !stands;
            let anew = (!stands).then(|| conversation(message, found, beside(found)));
            made.push((message.id.clone(), anew));
            ran = runs_on(found.agent, &ran);
        }
        let gone = self.looked.len();
        let there: HashSet<&SharedString> = of.messages.iter().map(|own| &own.id).collect();
        self.looked.retain(|id, _| there.contains(id));
        moved |= self.looked.len() != gone;
        if !moved {
            return;
        }
        let reading = of.reading.clone();
        self.chat.update(cx, |chat, cx| {
            let held = chat.messages.drain(..);
            let mut held: HashMap<SharedString, Message> =
                held.map(|message| (message.id.clone(), message)).collect();
            let (mut messages, mut ended) = (Vec::new(), HashMap::new());
            for (id, anew) in made {
                let ids = [task_id(&id, &self.within), reply_id(&id, &self.within)];
                let how = match &anew {
                    None => chat.ended.get(&ids[1]).copied(),
                    Some(anew) => anew.ended,
                };
                ended.extend(how.map(|how| (ids[1].clone(), how)));
                match anew {
                    None => messages.extend(ids.iter().filter_map(|id| held.remove(id))),
                    Some(anew) => {
                        for mut message in [anew.task, Some(anew.reply)].into_iter().flatten() {
                            message.id = match message.role {
                                Role::User => ids[0].clone(),
                                Role::Assistant => ids[1].clone(),
                            };
                            let before = held.get(&message.id).map(|own| own.changes);
                            message.changes = before.map_or(0, |changes| changes + 1);
                            messages.push(message);
                        }
                    }
                }
            }
            chat.goes_on(name.unwrap_or(UNNAMED.into()), messages, ended, reading);
            cx.notify();
        });
    }
}

fn task_id(message: &str, within: &Within) -> SharedString {
    format!("{message}/{}/task", within.agent).into()
}

/// The name the reply of the sub-agent `agent` has that the reply `message` of its chat records.
fn reply_id(message: &str, within: &Within) -> SharedString {
    format!("{message}/{}", within.agent).into()
}

/// What one of its records is made into. Nothing on its page reads the chat it works for, which is heard of with every
/// word its own reply writes.
struct Made {
    /// What it was asked, by whom where that was another sub-agent.
    task: Option<Message>,
    reply: Message,
    /// How it came out, where it did not come to its end.
    ended: Option<&'static str>,
}

/// The sub-agent and all that work for it, by their ids: each stands after the one that started it.
fn family<'a>(holder: &'a Tool, agent: &'a Agent) -> HashSet<&'a str> {
    let mut family = HashSet::from([agent.id.as_ref()]);
    for other in &holder.agents {
        if other
            .parent_id
            .as_ref()
            .is_some_and(|by| family.contains(by.as_ref()))
        {
            family.insert(&other.id);
        }
    }
    family
}

fn is_of(family: &HashSet<&str>, tool: &Tool) -> bool {
    let by = tool.parent_id.as_deref();
    by.is_some_and(|by| family.contains(by))
}

/// The edits those calls made.
fn edits<'a>(
    message: &'a Message,
    family: &'a HashSet<&'a str>,
) -> impl Iterator<Item = &'a FileEdit> {
    let changes = message.file_changes.as_ref();
    let calls: HashSet<&str> = match changes {
        Some(_) => message
            .tools()
            .filter(|tool| is_of(family, tool))
            .map(|tool| tool.id.as_ref())
            .collect(),
        None => HashSet::new(),
    };
    let edits = changes.into_iter().flat_map(|changes| &changes.edits);
    edits.filter(move |edit| calls.contains(edit.id.as_ref()))
}

/// What one of its records is told by beside itself.
#[derive(Default, Hash)]
struct Beside {
    /// Its reply goes on in a later one, which took it over.
    carried: bool,
    /// What its user wrote for it that the agent of its chat passed on.
    passes: Passes,
    /// What it ran on before.
    ran: [Option<SharedString>; 2],
}

/// The model of a sub-agent and how hard it thinks, as its CLI names them, by a record of it or else as it was
/// `before`: Codex tells neither of one that is woken again.
fn runs_on(agent: &Agent, before: &[Option<SharedString>; 2]) -> [Option<SharedString>; 2] {
    let [model, reasoning] = before.clone();
    match agent.model {
        Some(_) => [agent.model.clone(), agent.reasoning.clone()],
        None => [model, agent.reasoning.clone().or(reasoning)],
    }
}

/// What they are called.
fn called([model, reasoning]: &[Option<SharedString>; 2]) -> Runs {
    subagents::runs(&Agent {
        model: model.clone(),
        reasoning: reasoning.clone(),
        ..Agent::default()
    })
}

/// A number that moves with all that `message` tells of a sub-agent, and with what stands `beside` that.
fn mark(message: &Message, found: Found, beside: &Beside) -> u64 {
    let Found { holder, agent } = found;
    let family = family(holder, agent);
    let mut hash = DefaultHasher::new();
    (message.status as u8, &message.created_at, beside).hash(&mut hash);
    let connection = message.settings.as_ref();
    connection
        .and_then(|own| own.connection_id.clone())
        .hash(&mut hash);
    for own in holder
        .agents
        .iter()
        .filter(|own| family.contains(own.id.as_ref()))
    {
        (&own.name, own.status as u8, own.background).hash(&mut hash);
        (own.start_ms, own.elapsed_ms, &own.model, &own.reasoning).hash(&mut hash);
        (&own.task, &own.result, own.messages_truncated).hash(&mut hash);
        let said = own.messages.as_deref().unwrap_or_default();
        said.len().hash(&mut hash);
        for said in said {
            (said.text.len(), said.complete, said.after).hash(&mut hash);
        }
        for told in &own.told {
            (&told.id, told.after, told.said).hash(&mut hash);
        }
    }
    for tool in message.tools().filter(|tool| is_of(&family, tool)) {
        (&tool.id, tool.revision).hash(&mut hash);
    }
    for edit in edits(message, &family) {
        let lines = edit.files.iter().flat_map(|file| &file.hunks);
        let lines = lines.flatten().map(|hunk| hunk.lines.len());
        (&edit.id, edit.files.len(), lines.sum::<usize>()).hash(&mut hash);
    }
    hash.finish()
}

/// What the reply `message` of its chat records of a sub-agent, as its task and the reply to that. Of a message its
/// chat's agent wrote to it the record has a summary alone, for which the words stand that agent passed on by it.
fn conversation(message: &Message, found: Found, beside: Beside) -> Made {
    let reply = reply(message, found, &beside);
    let stands = match beside.carried {
        true => Status::Running,
        false => message.status,
    };
    let outcome = outcome::of_agent(found.agent, stands);
    let by = subagents::delegating(found.holder, found.agent);
    let opens = beside.passes.opens;
    let text = opens.or_else(|| found.agent.task.clone());
    let text = text.filter(|own| !own.trim().is_empty());
    // Whom one that another sub-agent started works for it says too where nobody recorded its task.
    let task = (text.is_some() || by.is_some()).then(|| Message {
        role: Role::User,
        blocks: text
            .into_iter()
            .map(|text| Block::Markdown { text })
            .collect(),
        created_at: reply.created_at.clone(),
        senders: by
            .map(|by| Sender {
                chat_id: by.id.clone(),
                name: by.name.clone(),
                result: None,
            })
            .into_iter()
            .collect(),
        ..Message::default()
    });
    Made {
        task,
        reply,
        ended: (outcome != Outcome::Complete).then(|| outcome.label()),
    }
}

fn comment(id: String, text: &SharedString, revision: u64) -> Block {
    Block::Activity(Box::new(Activity {
        text: text.clone(),
        progress: Some(Progress {
            id: id.into(),
            revision,
        }),
        ..Activity::default()
    }))
}

fn note(text: &'static str) -> Block {
    Block::Activity(Box::new(Activity {
        text: text.into(),
        ..Activity::default()
    }))
}

fn call(tool: Tool) -> Block {
    Block::Activity(Box::new(Activity {
        text: tool.name.clone(),
        tool: Some(Box::new(tool)),
        ..Activity::default()
    }))
}

/// What it did and said, in the order that came, with how many of its own calls and of its messages stood
/// before each.
#[derive(Default)]
struct Did {
    blocks: Vec<Block>,
    before: Vec<[u64; 2]>,
    /// When each began that is a call, as long after its chat's reply did.
    began: Vec<Option<u64>>,
    now: [u64; 2],
}

impl Did {
    fn push(&mut self, block: Block, adds: [u64; 2]) {
        self.blocks.push(block);
        self.before.push(self.now);
        self.began.push(None);
        self.now = [self.now[0] + adds[0], self.now[1] + adds[1]];
    }

    /// How many of its blocks stood there as it had made `after` calls and said `said` messages.
    fn place(&self, after: u64, said: u64) -> usize {
        let there = |before: &[u64; 2]| before[0] >= after && before[1] >= said;
        let place = self.before.iter().position(there);
        place.unwrap_or(self.blocks.len())
    }

    /// How many of them stood there `since` its chat's reply began, by the calls it had made until then.
    fn stood(&self, since: Option<u64>) -> usize {
        let later = |began: &Option<u64>| began.zip(since).is_some_and(|(own, at)| own > at);
        let place = self.began.iter().position(later);
        place.unwrap_or(self.blocks.len())
    }
}

/// What the sub-agent `found` did and said for `message`. Its closing messages are left to the report that
/// repeats them, but for one that is all of it: by that the reply knows what becomes of what was written last.
fn did(message: &Message, found: Found, report: Option<&str>) -> Did {
    let Found { holder, agent } = found;
    let family = family(holder, agent);
    let began = agent.start_ms.unwrap_or(0);
    let calls: Vec<&Tool> = message
        .tools()
        .filter(|tool| is_of(&family, tool))
        .collect();
    let is_own = |tool: &Tool| tool.parent_id.as_ref() == Some(&agent.id);
    let count = calls.iter().filter(|tool| is_own(tool)).count() as u64;
    let said = agent.messages.as_deref().unwrap_or_default();
    // One saved before its place was recorded follows the calls.
    let mut said: Vec<(u64, usize)> = said
        .iter()
        .enumerate()
        .map(|(at, own)| (own.after.unwrap_or(count).min(count), at))
        .collect();
    said.sort_unstable();
    let report = report.map(str::trim).filter(|report| !report.is_empty());
    let texts = agent.messages.as_deref().unwrap_or_default();
    let repeated = |(after, at): &(u64, usize)| {
        let text = texts[*at].text.trim();
        *after >= count && report.is_some_and(|report| report.contains(text) && report != text)
    };
    while said.last().is_some_and(repeated) {
        said.pop();
    }
    let mut said = said.into_iter().peekable();
    let mut did = Did::default();
    let says = |did: &mut Did, at: usize| {
        let own = &agent.messages.as_deref().unwrap_or_default()[at];
        let revision = (own.text.len() as u64) << 1 | u64::from(own.complete);
        let block = comment(format!("message:{}", own.id), &own.text, revision);
        did.push(block, [0, 1]);
    };
    // Those it started stand where the first of them began.
    let mut nested = subagents::nested(holder, agent).map(|mut tool| {
        let from = tool.agents.iter().filter_map(|own| own.start_ms).min();
        tool.start_ms = from.map(|from| from.saturating_sub(began));
        tool
    });
    for tool in calls {
        // What it said before it started others stands before them.
        let own = is_own(tool);
        let at = did.now[0];
        while let Some((_, message)) = said.next_if(|(after, _)| *after <= at) {
            says(&mut did, message);
        }
        let starts = tool.start_ms.map(|from| from.saturating_sub(began));
        let after = |group: &mut Tool| group.start_ms.is_some() && starts > group.start_ms || !own;
        if let Some(group) = nested.take_if(after) {
            did.push(call(group), [0, 0]);
        }
        let since = tool.start_ms;
        let mut tool = tool.clone();
        tool.start_ms = starts;
        if own {
            tool.parent_id = None;
        }
        did.push(call(tool), [u64::from(own), 0]);
        did.began.pop();
        did.began.push(since);
    }
    if let Some(group) = nested {
        let at = did.now[0];
        while let Some((_, message)) = said.next_if(|(after, _)| *after < at) {
            says(&mut did, message);
        }
        did.push(call(group), [0, 0]);
    }
    for (_, message) in said {
        says(&mut did, message);
    }
    if agent.messages_truncated == Some(true) {
        did.push(note("Older versions kept only 16 of its messages."), [0, 0]);
    }
    if subagents::is_interrupted(agent) {
        did.push(note("A message stopped before it finished."), [0, 0]);
    }
    did
}

/// What it did, and what it came to once it is over.
fn reply(message: &Message, found: Found, beside: &Beside) -> Message {
    let Found { holder, agent } = found;
    let standing = match beside.carried && agent.status == ActivityStatus::Running {
        true => Status::Running,
        false => subagents::standing(agent, message.status),
    };
    let result = subagents::result(agent).filter(|_| standing != Status::Running);
    let did = did(message, found, result.as_deref());
    // What its user wrote stands where it read that: straight, or by the agent of its chat.
    let mut heard: Vec<(usize, SharedString, SteeringPlace)> = Vec::new();
    let mut images = Vec::new();
    for told in &agent.told {
        // One without a place waits, or came too late.
        let Some(after) = told.after else {
            continue;
        };
        let place = did.place(after, told.said.unwrap_or(0));
        let own = SteeringPlace {
            id: told.id.clone(),
            after: place as u64,
            at: told.at.clone(),
            images: (!told.images.is_empty())
                .then(|| told.images.iter().map(|image| image.id.clone()).collect()),
            about: None,
        };
        heard.push((place, told.text.clone(), own));
        images.extend(told.images.iter().cloned());
    }
    for passed in &beside.passes.later {
        let place = did.stood(passed.since);
        let own = SteeringPlace {
            id: passed.id.clone(),
            after: place as u64,
            at: passed.at.clone(),
            ..SteeringPlace::default()
        };
        heard.push((place, passed.text.clone(), own));
    }
    heard.sort_by_key(|(place, ..)| *place);
    let steering = heard
        .iter()
        .zip(1..)
        .map(|((_, text, own), sequence)| Steering {
            id: own.id.clone(),
            text: text.clone(),
            run_id: message.run_id.clone().unwrap_or_default(),
            sequence,
        });
    let steering = steering.collect();
    let places = heard.into_iter().map(|(.., own)| own).collect();
    let mut blocks = did.blocks;
    let mut error = None;
    match result {
        Some(result) if standing == Status::Error => error = Some(result.into()),
        Some(result) => blocks.push(Block::Markdown {
            text: result.into(),
        }),
        None => {}
    }
    let family = family(holder, agent);
    let edits: Vec<FileEdit> = edits(message, &family).cloned().collect();
    let ran = runs_on(agent, &beside.ran);
    let runs = called(&ran);
    let [model, reasoning] = ran;
    let provider = holder.id.split(':').next().and_then(Provider::of);
    let settings = ChatSettings {
        connection_id: message
            .settings
            .as_ref()
            .and_then(|own| own.connection_id.clone()),
        provider: provider.unwrap_or(Provider::Claude),
        model: model.unwrap_or_default(),
        reasoning: reasoning.unwrap_or_default(),
        ..ChatSettings::default()
    };
    let began = format::parse(&message.created_at);
    let began = began.map(|began| began + agent.start_ms.unwrap_or(0) as Millis);
    let over = standing != Status::Running;
    Message {
        role: Role::Assistant,
        blocks,
        images,
        status: standing,
        created_at: began.map_or(message.created_at.clone(), |at| format::iso(at).into()),
        error,
        duration_ms: agent.elapsed_ms.filter(|_| over).map(|took| took as f64),
        settings: Some(Box::new(settings)),
        model_name: Some(runs.model.unwrap_or(UNNAMED.into())),
        run_id: message.run_id.clone(),
        steering,
        steering_places: places,
        file_changes: (!edits.is_empty()).then(|| {
            Arc::new(FileChanges {
                revision: message.file_changes.as_ref().map_or(0, |own| own.revision),
                edits,
                limited: None,
            })
        }),
        ..Message::default()
    }
}

/// What a sub-agent's page, its rows and its message box go by: its last record among the replies of its
/// chat, without what it said and did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub id: SharedString,
    /// What its CLI knows it by, once it said so.
    pub agent_id: Option<SharedString>,
    pub name: SharedString,
    pub provider: Provider,
    pub model: Option<SharedString>,
    /// How hard it thinks: as the Reasoning picker names it, and as its CLI does.
    pub reasoning: Option<SharedString>,
    pub level: Option<SharedString>,
    pub status: ActivityStatus,
    /// It is at work now.
    pub works: bool,
    /// When it began, and how long it ran, where that is known.
    pub began: Option<Millis>,
    pub took: Option<Millis>,
    /// What its user wrote to it that it has not read, in any of its records.
    pub unread: Vec<Unread>,
    /// What they wrote for it in its chat, by the message, that the agent there has yet to pass on.
    pub passing: Vec<(SharedString, SharedString)>,
    /// The reply of its chat that has the record.
    pub message: SharedString,
    /// The account that ran it.
    pub connection: Option<SharedString>,
}

/// What its user wrote to it that it has not read.
#[derive(Clone, Debug, PartialEq)]
pub struct Unread {
    pub told: AgentTold,
    /// It may read it yet: the reply that has the record runs it still.
    pub waits: bool,
    /// The run of that reply.
    pub run: Option<SharedString>,
}

/// The sub-agent `id` of `chat` as it is now, or none where that has none of it.
pub fn known(chat: &Chat, id: &str) -> Option<Known> {
    Records::default().known(chat, id)
}

/// The records of one sub-agent among the replies of its chat, for whoever asks with every change of that: each is
/// looked at again only once its reply changed.
#[derive(Default)]
pub struct Records(HashMap<SharedString, (u64, Option<Known>)>);

impl Records {
    pub fn known(&mut self, chat: &Chat, id: &str) -> Option<Known> {
        let mut known: Option<Known> = None;
        let replies = || chat.messages.iter().filter(|own| own.is_reply());
        for message in replies() {
            let held = self.0.get(&message.id);
            // Whether one is at work goes by the replies after its own too.
            let stands = |own: &Known| own.status != ActivityStatus::Running;
            let held = held.filter(|(changes, own)| {
                *changes == message.changes && own.as_ref().is_none_or(stands)
            });
            let own = match held {
                Some((_, own)) => own.clone(),
                None => {
                    let found = subagents::find(message, id);
                    let own = found.map(|found| of_reply(chat, message, found));
                    let looked = (message.changes, own.clone());
                    self.0.insert(message.id.clone(), looked);
                    own
                }
            };
            known = match (own, known) {
                (Some(own), Some(before)) => Some(own.after(&before)),
                (own, before) => own.or(before),
            };
        }
        if self.0.len() > replies().count() {
            let there: HashSet<&SharedString> = replies().map(|own| &own.id).collect();
            self.0.retain(|id, _| there.contains(id));
        }
        let known = known?;
        let passing = passes::passing(
            chat,
            &Names {
                id: &known.id,
                agent_id: known.agent_id.as_deref(),
                name: &known.name,
            },
        );
        Some(Known { passing, ..known })
    }
}

impl Known {
    /// It as its later record has it, with what that leaves out as it was `before`.
    fn after(self, before: &Known) -> Known {
        let unread = before.unread.iter().cloned().chain(self.unread);
        let known = Known {
            unread: unread.collect(),
            agent_id: self.agent_id.or_else(|| before.agent_id.clone()),
            ..self
        };
        if known.model.is_some() {
            return known;
        }
        Known {
            model: before.model.clone(),
            reasoning: known.reasoning.or_else(|| before.reasoning.clone()),
            level: known.level.or_else(|| before.level.clone()),
            ..known
        }
    }
}

fn of_reply(chat: &Chat, message: &Message, Found { holder, agent }: Found) -> Known {
    let runs = agent.status == ActivityStatus::Running;
    let goes_on = || message.is_running() || is_carried(&chat.messages, &message.id);
    let provider = holder.id.split(':').next().and_then(Provider::of);
    let told = subagents::runs(agent);
    let began = format::parse(&message.created_at).zip(agent.start_ms);
    let settings = message.settings.as_ref();
    let provider = provider.unwrap_or(Provider::Claude);
    let works = runs && goes_on();
    let unread = agent.told.iter().filter(|told| told.after.is_none());
    let unread = unread.map(|told| Unread {
        told: told.clone(),
        waits: works,
        run: message.run_id.clone(),
    });
    // Codex knows its own by the id they are recorded by.
    let thread = (provider == Provider::Codex).then(|| agent.id.clone());
    Known {
        id: agent.id.clone(),
        agent_id: agent.agent_id.clone().or(thread),
        name: agent.name.clone(),
        provider,
        model: told.model,
        reasoning: told.reasoning,
        level: agent.reasoning.clone().filter(|own| !own.trim().is_empty()),
        status: agent.status,
        works,
        began: began.map(|(began, start)| began + start as Millis),
        took: agent.elapsed_ms.map(|took| took as Millis),
        unread: unread.collect(),
        passing: Vec::new(),
        message: message.id.clone(),
        connection: settings.and_then(|own| own.connection_id.clone()),
    }
}

/// The sub-agents the row `row` of their chat lists, each with whether it is at work: those that are, and the
/// one `open` on its page, which stands where it was started though it is over.
pub fn listed(row: &Row, open: Option<&Known>) -> Vec<(WorkingAgent, bool)> {
    let working = row.agents().iter().cloned();
    let mut all: Vec<(WorkingAgent, bool)> = working.map(|agent| (agent, true)).collect();
    let Some(open) = open.filter(|open| all.iter().all(|(own, _)| own.id != open.id)) else {
        return all;
    };
    let later = all.iter().position(|(own, _)| own.began > open.began);
    let own = WorkingAgent {
        id: open.id.clone(),
        name: open.name.clone(),
        message: open.message.clone(),
        provider: open.provider,
        began: open.began,
        model: open.model.clone(),
    };
    all.insert(later.unwrap_or(all.len()), (own, false));
    all
}

/// Every sub-agent of `chat`, each once by its last record, in the order they were started.
pub fn all(chat: &Chat) -> Vec<Known> {
    let mut found: Vec<Known> = Vec::new();
    let mut places: HashMap<SharedString, usize> = HashMap::new();
    for message in chat.messages.iter().filter(|own| own.is_reply()) {
        for holder in message.tools().filter(|tool| !tool.agents.is_empty()) {
            for agent in &holder.agents {
                let own = of_reply(chat, message, Found { holder, agent });
                match places.entry(agent.id.clone()) {
                    Entry::Occupied(at) => {
                        let known = &mut found[*at.get()];
                        *known = own.after(known);
                    }
                    Entry::Vacant(at) => {
                        at.insert(found.len());
                        found.push(own);
                    }
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
