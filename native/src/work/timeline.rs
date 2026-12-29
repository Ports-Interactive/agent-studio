//! A reply's work in the order it was recorded (`replyParts` and `groupActivityEntries` in
//! src/lib/activity-groups.ts): calls one after another in a group, with comments, reasoning, notes
//! and compactions between them, in the parts its steers and its messages to the user divide it into.
//!
//! A running reply reports many times a second and can hold thousands of calls, so what is worked
//! out of it is kept, and an event moves the group it concerns alone.
mod places;
mod said;
#[cfg(test)]
mod tests;

pub use places::{Places, shows_user};
pub use said::{answer, note};

use crate::{
    model::{
        Block, Message, Status, Tool,
        limits::{is_saved_line, limit_of},
    },
    text::Marker,
};
use gpui_kit::SharedString;
use places::Marked;
use said::{is_limit, restarts};
use std::collections::{HashMap, HashSet, hash_map};

/// Calls one after another, by their blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calls {
    /// Every one, those its sub-agents made among them.
    pub all: Vec<usize>,
    /// Those that have a row: a sub-agent's own calls show in its conversation.
    pub shown: Vec<usize>,
}

/// Something of the timeline: calls, or what stands between them.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Calls(Calls),
    /// What the agent said of its progress.
    Comment(usize),
    Note(usize),
    Reasoning(usize),
    /// Where the reply's context was compacted: its place in `Message::compactions`.
    Compaction(usize),
    /// Something a sub-agent said, by its place among its messages.
    Said(usize),
    /// What the calls above sent the user, below them: its place in `Places::stands`.
    Shown(usize),
}

/// What the comment `id` is called among the groups.
pub fn comment_name(id: &str) -> String {
    format!("progress:{id}")
}

/// What the comment `block` is called among the groups, or would be if the answer did not say the same.
pub fn comment(block: &Block) -> Option<SharedString> {
    let Block::Activity(activity) = block else {
        return None;
    };
    Some(comment_name(&activity.progress.as_ref()?.id).into())
}

/// The call that stands for the sub-agents a sub-agent started, among those of its conversation.
pub const NESTED: usize = usize::MAX;

/// The call that the block at `at` is.
pub fn tool_at(message: &Message, at: usize) -> Option<&Tool> {
    match message.blocks.get(at)? {
        Block::Activity(activity) => activity.tool.as_deref(),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Its name among the others, which stays as calls join it.
    pub key: SharedString,
    pub entry: Entry,
    /// Moves with whatever changes in it.
    pub stamp: u64,
}

/// A message the agent sent its user while the reply went on.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub id: SharedString,
    pub text: SharedString,
    pub at: Option<SharedString>,
    /// What was sent right before it, which no text of the reply places.
    pub rest: Vec<Marker>,
}

/// A reply's work from one steer, or one message to its user, to the next.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// What began it: nothing for the first, a steer's id, or `after:` and a message's.
    pub key: SharedString,
    /// The steer that began it, by its place in `Message::steering`.
    pub steer: Option<usize>,
    /// When that was, where it is known.
    pub since: Option<SharedString>,
    pub groups: Vec<Group>,
    /// The message to the user that ends it, below the work that led to it.
    pub told: Option<Told>,
}

/// Notes of a reply's start, which say nothing of its work.
const STARTS: [&str; 2] = ["Starting the provider CLI", "Connected to Claude"];
/// How the notes begin that earlier releases kept beside the calls they name.
const NAMES_CALL: [&str; 5] = [
    "Using ",
    "Running command",
    "Editing files",
    "Searching the web",
    "Using connected tool",
];
/// Where each steer divides `length` records of the reply's work. Copies of a reply can have counted
/// differently, so a place lower than an earlier steer's moves up to it, and a steer saved without
/// a place takes the next steer's, or follows the work.
fn steer_places(message: &Message, length: usize) -> Vec<usize> {
    let mut floor = 0;
    let counted: Vec<Option<usize>> = message
        .steering
        .iter()
        .map(|steer| {
            let mut places = message.steering_places.iter();
            let place = places.find(|place| place.id == steer.id)?;
            floor = floor.max(length.min(place.after as usize));
            Some(floor)
        })
        .collect();
    let mut next = length;
    let mut places: Vec<usize> = counted
        .into_iter()
        .rev()
        .map(|place| {
            next = place.unwrap_or(next);
            next
        })
        .collect();
    places.reverse();
    places
}

/// What divides the work: a compaction, or a steer that begins a part.
#[derive(Clone, Copy)]
enum Mark {
    Compaction(usize),
    Steer(usize),
}

/// What tells which parts there are and what lies in them, beside the blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shape {
    steers: usize,
    places: usize,
    compactions: usize,
    told: usize,
    status: Status,
    /// The reply's own work leaves out what earlier releases kept of a usage limit in it.
    limited: bool,
}

impl Shape {
    fn of(message: &Message) -> Self {
        Self {
            steers: message.steering.len(),
            places: message.steering_places.len(),
            compactions: message.compactions.len(),
            told: message.interim.len(),
            status: message.status,
            limited: message.usage_limit.is_none() && limit_of(message).is_some(),
        }
    }
}

/// A block as it was last read.
#[derive(Clone, Debug)]
struct Seen {
    id: SharedString,
    revision: u64,
    /// The sub-agent whose call it is, and those it holds.
    parent: Option<SharedString>,
    agents: Vec<SharedString>,
    /// The part and the group that hold it.
    held: Option<(usize, usize)>,
}

/// The sub-agent whose call this is.
fn parent(tool: &Tool) -> Option<&SharedString> {
    tool.parent_id.as_ref().filter(|parent| !parent.is_empty())
}

/// What a block is called, and which report of it this is.
fn known(block: &Block) -> (&SharedString, u64) {
    match block {
        Block::Reasoning(reasoning) => (&reasoning.id, reasoning.revision),
        Block::Markdown { text } => (text, 0),
        Block::Activity(activity) => match (&activity.tool, &activity.progress) {
            (Some(tool), _) => (&tool.id, tool.revision),
            (_, Some(progress)) => (&progress.id, progress.revision),
            _ => (&activity.text, 0),
        },
    }
}

/// A reply's work, kept up as it reports more.
#[derive(Debug, Default)]
pub struct Timeline {
    pub parts: Vec<Part>,
    /// Every call, by its block.
    pub calls: Vec<usize>,
    /// The calls each sub-agent made.
    pub calls_of: HashMap<SharedString, Vec<usize>>,
    /// The call that holds each sub-agent.
    pub agents: HashMap<SharedString, usize>,
    /// Where what the agent sent the user on the way shows.
    pub places: Places,
    marked: Marked,
    /// The blocks that changed since they were last asked for (`take_touched`).
    touched: Vec<usize>,
    /// Moves with every change.
    stamp: u64,
    shape: Shape,
    seen: Vec<Seen>,
    /// Where the blocks lay in memory: elsewhere, they may be another copy of the reply's.
    buffer: usize,
    has_calls: bool,
    comments: Vec<usize>,
    /// The comments in the words of the answer, which only the answer shows.
    repeated: Vec<usize>,
    /// Some note shows that a call would hide.
    names_call: bool,
    /// Something that divides the work has no place of its own in it: it follows whatever comes.
    trails: bool,
    /// Reasoning that shows already, by its message and its text.
    thoughts: HashSet<(SharedString, SharedString)>,
}

/// What following a message came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Followed {
    /// What came was added to what was known.
    On,
    /// All of it was worked out anew, of the blocks that were known and more.
    Anew,
    /// It holds other blocks than were known.
    Another,
}

impl Timeline {
    #[cfg(test)]
    pub fn of(message: &Message) -> Self {
        let mut timeline = Self::default();
        timeline.follow(message);
        timeline
    }

    /// Takes in what changed of the message.
    pub fn follow(&mut self, message: &Message) -> Followed {
        // What shows elsewhere now divides the work anew.
        let places = Places::of(message, &mut self.marked);
        let stays = places == self.places;
        if stays && self.advance(message).is_some() {
            return Followed::On;
        }
        let blocks = &message.blocks;
        let known = self.seen.len() <= blocks.len() && self.knows(blocks);
        self.places = places;
        self.build(message);
        if known {
            Followed::Anew
        } else {
            Followed::Another
        }
    }

    /// Whether these begin with the blocks that were seen.
    fn knows(&self, blocks: &[Block]) -> bool {
        self.seen.iter().zip(blocks).all(|(seen, block)| {
            matches!(block, Block::Markdown { .. }) || seen.id == *known(block).0
        })
    }

    /// Has the group that holds the block at `at` made again.
    pub fn stale(&mut self, at: usize) {
        if let Some((part, group)) = self.place_of(at) {
            let stamp = self.next_stamp();
            self.parts[part].groups[group].stamp = stamp;
        }
    }

    /// The blocks that changed or came since this was last asked.
    pub fn take_touched(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.touched)
    }

    /// The part and the group that hold the block at `at`, where it shows.
    pub fn place_of(&self, at: usize) -> Option<(usize, usize)> {
        self.seen.get(at)?.held
    }

    /// Moves to what the message is now as far as that only adds to what was read, or moves some of
    /// it on. None where it has to be worked out anew.
    fn advance(&mut self, message: &Message) -> Option<()> {
        let blocks = &message.blocks;
        if self.parts.is_empty()
            || self.shape != Shape::of(message)
            || blocks.len() < self.seen.len()
        {
            return None;
        }
        let buffer = blocks.as_ptr() as usize;
        if self.buffer != buffer {
            if !self.knows(blocks) {
                return None;
            }
            self.buffer = buffer;
        }
        for at in 0..self.seen.len() {
            let revision = known(&blocks[at]).1;
            if self.seen[at].revision != revision {
                self.seen[at].revision = revision;
                self.moved(at, &blocks[at])?;
            }
        }
        for (at, block) in blocks.iter().enumerate().skip(self.seen.len()) {
            self.append(at, block, message)?;
        }
        (self.repeated_by(message) == self.repeated).then_some(())
    }

    fn next_stamp(&mut self) -> u64 {
        self.stamp += 1;
        self.stamp
    }

    /// The block at `at` changed where it is.
    fn moved(&mut self, at: usize, block: &Block) -> Option<()> {
        self.touched.push(at);
        if let Block::Activity(activity) = block {
            match &activity.tool {
                Some(tool) => {
                    if !self.same_agents(at, tool) {
                        return None;
                    }
                    let new = &tool.agents[self.seen[at].agents.len()..];
                    let new = new.iter().map(|agent| agent.id.clone());
                    self.seen[at].agents.extend(new);
                    self.holds(at, tool)?;
                    self.told_of(tool);
                }
                // A comment out of sight, or that ended a part, can show otherwise now.
                None if self.seen[at].held.is_none() && !self.repeated.contains(&at) => {
                    return None;
                }
                None => {}
            }
        }
        self.stale(at);
        Some(())
    }

    /// The row of the sub-agent whose call this is says what it does now.
    fn told_of(&mut self, tool: &Tool) {
        if let Some(holder) = parent(tool).and_then(|parent| self.agents.get(parent)) {
            self.stale(*holder);
        }
    }

    /// Notes the sub-agents that the call at `at` holds. None where calls of one show already as
    /// if they were the reply's.
    fn holds(&mut self, at: usize, tool: &Tool) -> Option<()> {
        for agent in &tool.agents {
            let holder = self.agents.entry(agent.id.clone());
            let new = matches!(holder, hash_map::Entry::Vacant(_));
            let holder = holder.or_insert(at);
            *holder = at.max(*holder);
            if new && self.calls_of.contains_key(&agent.id) {
                return None;
            }
        }
        Some(())
    }

    /// Whether the call at `at` is still of the same sub-agent, and holds those it held.
    fn same_agents(&self, at: usize, tool: &Tool) -> bool {
        let seen = &self.seen[at];
        let mut held = seen.agents.iter().zip(&tool.agents);
        seen.parent.as_ref() == parent(tool)
            && seen.agents.len() <= tool.agents.len()
            && held.all(|(held, agent)| *held == agent.id)
    }

    /// The comments whose words the answer is.
    fn repeated_by(&self, message: &Message) -> Vec<usize> {
        let answer = answer(message);
        let answer = answer.trim();
        let repeats = |at: &usize| {
            matches!(&message.blocks[*at], Block::Activity(activity)
                if !answer.is_empty() && activity.text.len() >= answer.len()
                    && activity.text.trim() == answer)
        };
        self.comments.iter().copied().filter(repeats).collect()
    }

    /// The block of the comment whose words the answer is, which only that shows.
    pub fn repeats(&self) -> Option<usize> {
        self.repeated.last().copied()
    }

    /// Adds what was recorded last to the last part. None where that divides the work, or hides
    /// some of it.
    fn append(&mut self, at: usize, block: &Block, message: &Message) -> Option<()> {
        if let Block::Activity(activity) = block {
            match (&activity.tool, &activity.progress) {
                (Some(tool), _) => {
                    if !std::mem::replace(&mut self.has_calls, true) && self.names_call {
                        return None;
                    }
                    self.holds(at, tool)?;
                }
                (_, Some(progress)) => {
                    if message.interim.iter().any(|told| told.id == progress.id) {
                        return None;
                    }
                    self.comments.push(at);
                }
                _ => {}
            }
        }
        if self.trails && !matches!(block, Block::Markdown { .. }) {
            return None;
        }
        self.place(at, block);
        Some(())
    }

    /// Lays the block at `at` down at the end of the last part, unless it says nothing there.
    fn place(&mut self, at: usize, block: &Block) {
        self.see(block);
        let (key, entry) = match block {
            Block::Markdown { .. } => return,
            Block::Reasoning(reasoning) => {
                // Older Claude replies saved each streamed block again from its snapshot, numbered
                // within the same message (`message:index`).
                let of = match reasoning.id.rsplit_once(':') {
                    Some((of, index)) if index.bytes().all(|digit| digit.is_ascii_digit()) => of,
                    _ => &reasoning.id,
                };
                let thought = (of.to_owned().into(), reasoning.text.clone());
                if !self.thoughts.insert(thought) {
                    return;
                }
                (format!("reasoning:{}", reasoning.id), Entry::Reasoning(at))
            }
            Block::Activity(activity) => match (&activity.tool, &activity.progress) {
                (tool, _) if is_limit(tool.as_deref()) => (format!("note:{at}"), Entry::Note(at)),
                // The app's own word, which its agent reads as it reads another chat's.
                (Some(tool), _) if restarts(tool) => (format!("note:{at}"), Entry::Note(at)),
                (Some(tool), _) => return self.call(at, tool),
                (_, Some(progress)) => {
                    let saved = self.shape.limited && is_saved_line(block);
                    let empty = activity.text.trim().is_empty();
                    if saved || empty || self.repeated.contains(&at) {
                        return;
                    }
                    (comment_name(&progress.id), Entry::Comment(at))
                }
                _ => {
                    let names = |name: &&str| activity.text.starts_with(name);
                    let names = NAMES_CALL.iter().any(names);
                    if STARTS.contains(&activity.text.trim()) || (names && self.has_calls) {
                        return;
                    }
                    self.names_call |= names;
                    (format!("note:{at}"), Entry::Note(at))
                }
            },
        };
        self.push(key.into(), entry);
        self.hold(at);
    }

    fn see(&mut self, block: &Block) {
        let (id, revision) = known(block);
        let id = match block {
            // It changes with every word, and has no name.
            Block::Markdown { .. } => SharedString::default(),
            _ => id.clone(),
        };
        let tool = match block {
            Block::Activity(activity) => activity.tool.as_deref(),
            _ => None,
        };
        let agents = tool.map(|tool| tool.agents.as_slice()).unwrap_or_default();
        self.seen.push(Seen {
            id,
            revision,
            parent: tool.and_then(parent).cloned(),
            agents: agents.iter().map(|agent| agent.id.clone()).collect(),
            held: None,
        });
    }

    fn last_part(&mut self) -> &mut Part {
        self.parts.last_mut().expect("there is always one")
    }

    /// Begins a group at the end of the last part.
    fn push(&mut self, key: SharedString, entry: Entry) {
        let stamp = self.next_stamp();
        self.last_part().groups.push(Group { key, entry, stamp });
    }

    /// The last group holds the block at `at`, which changes it.
    fn hold(&mut self, at: usize) {
        let stamp = self.next_stamp();
        let part = self.parts.len() - 1;
        let groups = &mut self.parts[part].groups;
        let group = groups.len() - 1;
        groups[group].stamp = stamp;
        self.seen[at].held = Some((part, group));
        self.touched.push(at);
    }

    /// Adds a call to the last group, or begins one with it.
    fn call(&mut self, at: usize, tool: &Tool) {
        self.calls.push(at);
        let parent = parent(tool);
        if let Some(parent) = parent {
            self.calls_of.entry(parent.clone()).or_default().push(at);
        }
        let shows = parent.is_none_or(|parent| !self.agents.contains_key(parent));
        let last = self.last_part().groups.last();
        if !last.is_some_and(|group| matches!(group.entry, Entry::Calls(_))) {
            let key = format!("tools:{}", tool.id).into();
            self.push(key, Entry::Calls(Calls::default()));
        }
        self.hold(at);
        if let Some(group) = self.last_part().groups.last_mut()
            && let Entry::Calls(calls) = &mut group.entry
        {
            calls.all.push(at);
            if shows {
                calls.shown.push(at);
            }
        }
        self.told_of(tool);
    }

    /// Works all of it out.
    fn build(&mut self, message: &Message) {
        let length = message.recorded_work() as usize;
        *self = Self {
            shape: Shape::of(message),
            buffer: message.blocks.as_ptr() as usize,
            places: std::mem::take(&mut self.places),
            marked: std::mem::take(&mut self.marked),
            stamp: self.stamp,
            trails: trails(message, length),
            parts: vec![Part::default()],
            ..Self::default()
        };
        for (at, block) in message.blocks.iter().enumerate() {
            let Block::Activity(activity) = block else {
                continue;
            };
            match (&activity.tool, &activity.progress) {
                (Some(tool), _) => {
                    self.has_calls = true;
                    let agents = tool.agents.iter().map(|agent| (agent.id.clone(), at));
                    self.agents.extend(agents);
                }
                (_, Some(_)) => self.comments.push(at),
                _ => {}
            }
        }
        self.repeated = self.repeated_by(message);
        let mut marks = marks(message, length).into_iter().peekable();
        let mut recorded = 0;
        for (at, block) in message.blocks.iter().enumerate() {
            if !matches!(block, Block::Markdown { .. }) {
                while let Some((_, mark)) = marks.next_if(|(at, _)| *at <= recorded) {
                    self.divide(message, mark);
                }
                recorded += 1;
            }
            match self.told(at, block, message) {
                Some(told) => {
                    self.see(block);
                    let next = Part {
                        key: format!("after:{}", told.id).into(),
                        since: told.at.clone(),
                        ..Part::default()
                    };
                    self.last_part().told = Some(told);
                    self.parts.push(next);
                }
                None => {
                    self.place(at, block);
                    self.shown_below(at, message);
                }
            }
        }
        marks.for_each(|(_, mark)| self.divide(message, mark));
        // Worked out anew, all of it is new to whoever kept something of it.
        self.touched = (0..message.blocks.len()).collect();
    }

    /// Lays down what the calls that end with the one at `at` sent the user, where no text of the reply
    /// places it.
    fn shown_below(&mut self, at: usize, message: &Message) {
        let mut stands = self.places.stands.iter();
        let Some(number) = stands.position(|stand| stand.after == at) else {
            return;
        };
        let first = tool_at(message, self.places.stands[number].first);
        if let Some(first) = first {
            self.push(format!("shown:{}", first.id).into(), Entry::Shown(number));
        }
    }

    /// The message to the user that the comment at `at` is, if it is one, or stands for.
    fn told(&self, at: usize, block: &Block, message: &Message) -> Option<Told> {
        let Block::Activity(activity) = block else {
            return None;
        };
        let progress = activity
            .progress
            .as_ref()
            .filter(|_| activity.tool.is_none())?;
        let told = message.interim.iter().find(|told| told.id == progress.id);
        let is_one = told.is_some() || self.places.report == Some(at);
        (is_one && !activity.text.trim().is_empty()).then(|| Told {
            id: progress.id.clone(),
            text: activity.text.clone(),
            at: told.and_then(|told| told.at.clone()),
            rest: self.places.messages.get(&at).cloned().unwrap_or_default(),
        })
    }

    fn divide(&mut self, message: &Message, mark: Mark) {
        match mark {
            Mark::Compaction(at) => {
                let key = format!("compaction:{}", message.compactions[at].id);
                self.push(key.into(), Entry::Compaction(at));
            }
            Mark::Steer(at) => {
                let steer = &message.steering[at];
                let mut places = message.steering_places.iter();
                let place = places.find(|place| place.id == steer.id);
                self.parts.push(Part {
                    key: steer.id.clone(),
                    steer: Some(at),
                    since: place.and_then(|place| place.at.clone()),
                    ..Part::default()
                });
            }
        }
    }
}

/// What divides the work, in the order it does. A compaction and a steer at the same place keep the
/// compaction with the work before the steer.
fn marks(message: &Message, length: usize) -> Vec<(usize, Mark)> {
    // A /compact reply is its compaction, which has no place in it.
    let compactions = message.compactions.iter().enumerate();
    let mut marks: Vec<(usize, Mark)> = compactions
        .filter(|_| !message.compact)
        .map(|(at, compaction)| {
            let after = compaction.after.map_or(length, |after| after as usize);
            (after.min(length), Mark::Compaction(at))
        })
        .collect();
    let steers = steer_places(message, length).into_iter().enumerate();
    marks.extend(steers.map(|(steer, at)| (at, Mark::Steer(steer))));
    marks.sort_by_key(|(at, _)| *at);
    marks
}

/// Whether something that divides the work has no place of its own in what was recorded of it.
fn trails(message: &Message, length: usize) -> bool {
    let beyond = |after: Option<u64>| after.is_none_or(|after| after as usize > length);
    let compactions = message.compactions.iter().filter(|_| !message.compact);
    let mut compactions = compactions.map(|compaction| compaction.after);
    let mut steers = message.steering.iter().map(|steer| {
        let mut places = message.steering_places.iter();
        let place = places.find(|place| place.id == steer.id);
        place.map(|place| place.after)
    });
    compactions.any(beyond) || steers.any(beyond)
}
