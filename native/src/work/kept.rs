//! What is worked out of the messages whose work shows, kept while their chats are held. A running
//! reply reports many times a second and can hold thousands of calls, so each report moves what it
//! concerns alone (docs/PERFORMANCE.md).
use super::{
    body::Edited,
    changes::ChangeKind,
    diff::Diff,
    folding::{Folds, Now, Tools},
    footer,
    moves::{Moves, Row},
    opened, outputs,
    tally::{ChildCalls, Summary, Tally},
    timeline::{Followed, Group, Timeline, tool_at},
};
use crate::{
    chat::{Of, Piece, story::Reads},
    model::{ActivityStatus, Chat, FileEdit, Message, Status},
};
use gpui_kit::{App, Entity, FocusHandle, Global, SharedString, WeakEntity};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

/// What was made of a group.
#[derive(Default)]
pub struct Made {
    /// A number that tells what it was made of.
    pub of: u64,
    pub pieces: Vec<Piece>,
    /// The rows among them, while the reply runs.
    pub rows: Vec<Row>,
}

/// What is worked out of a message.
pub struct Work {
    chat: WeakEntity<Chat>,
    /// The `Message::changes` it was brought up to.
    seen: Option<u64>,
    pub timeline: Timeline,
    /// The folds of each part of a reply that runs, and of each sub-agent's conversation that
    /// shows.
    folds: HashMap<SharedString, Folds>,
    /// Calls that changed since the folds of their part were brought up to them.
    changed: HashSet<usize>,
    /// The same of the sub-agents whose conversations show, by their ids.
    changed_of: HashMap<SharedString, HashSet<usize>>,
    /// Moves as the work is divided anew.
    division: u64,
    /// The calls whose work goes on beside the reply.
    pub background: BTreeSet<usize>,
    /// The edits its computer recorded, by the call that made each.
    edits: HashMap<SharedString, usize>,
    edits_seen: Option<u64>,
    children: HashMap<SharedString, Rc<Vec<ChildCalls>>>,
    summaries: HashMap<SharedString, (u64, Status, Rc<Summary>)>,
    /// The lines of the files a call changed, by the call and what they were made of.
    diffs: HashMap<SharedString, (u64, usize, Edited)>,
    /// What was last made of each group, by the part it is in and how that shows.
    pub made: HashMap<SharedString, Vec<Made>>,
    pub moves: Moves,
    /// Where the keyboard is on the Work history of each part.
    pub focuses: HashMap<SharedString, FocusHandle>,
    /// What of it is folded and shown as it is read.
    pub reads: Reads,
}

#[derive(Default)]
struct Kept {
    works: HashMap<SharedString, Rc<RefCell<Work>>>,
}

impl Global for Kept {}

/// What is worked out of the message `of` is about, brought up to what it is now, or none once it
/// has gone.
pub fn work(of: &Of, cx: &mut App) -> Option<Rc<RefCell<Work>>> {
    let chat = of.chat.downgrade();
    if !cx.has_global::<Kept>() {
        cx.set_global(Kept::default());
    }
    let kept = cx.global::<Kept>().works.get(&of.message).cloned();
    let kept = kept.filter(|work| work.borrow().chat == chat);
    let work = kept.unwrap_or_else(|| {
        let work = Rc::new(RefCell::new(Work::new(chat)));
        let works = &mut cx.global_mut::<Kept>().works;
        // Chats nobody holds any more take theirs along.
        works.retain(|_, work| work.borrow().chat.is_upgradable());
        works.insert(of.message.clone(), work.clone());
        work
    });
    work.borrow_mut().follow(of.read(cx)?);
    Some(work)
}

/// Lets go of what was made of the messages of `chat`, which shows no longer: those pieces hold the
/// chat and what is worked out of it, so that both would stay for as long as the app runs.
pub fn let_go(chat: &Entity<Chat>, cx: &mut App) {
    footer::let_go(chat, cx);
    let id = chat.read(cx).id.clone();
    opened::let_go(&id, cx);
    let messages = chat.read(cx).messages.iter();
    let runs: HashSet<SharedString> = messages.filter_map(|it| it.run_id.clone()).collect();
    outputs::forget_failed(|asked| runs.contains(&asked.run), cx);
    if !cx.has_global::<Kept>() {
        return;
    }
    let chat = chat.downgrade();
    let kept = &cx.global::<Kept>().works;
    let own = kept.values().filter(|work| work.borrow().chat == chat);
    let made: Vec<_> = own
        .map(|work| {
            let work = &mut *work.borrow_mut();
            (
                std::mem::take(&mut work.made),
                std::mem::take(&mut work.moves),
            )
        })
        .collect();
    drop(made);
}

/// Lets go of what is worked out of the message `id`, unless something shows of it: whoever goes
/// through all of a chat once needs it no more.
pub fn gone_through(id: &str, cx: &mut App) {
    if let Some(kept) = cx.try_global::<Kept>()
        && kept
            .works
            .get(id)
            .is_some_and(|work| Rc::strong_count(work) == 1)
    {
        cx.global_mut::<Kept>().works.remove(id);
    }
}

/// What a summary counts.
pub enum Counts<'a> {
    /// These calls, by their places.
    Calls(&'a [usize]),
    /// Those that folded in a group of a part.
    Folded(&'a str, &'a str),
}

impl Work {
    pub fn new(chat: WeakEntity<Chat>) -> Self {
        Self {
            chat,
            seen: None,
            timeline: Timeline::default(),
            folds: HashMap::new(),
            changed: HashSet::new(),
            changed_of: HashMap::new(),
            division: 0,
            background: BTreeSet::new(),
            edits: HashMap::new(),
            edits_seen: None,
            children: HashMap::new(),
            summaries: HashMap::new(),
            diffs: HashMap::new(),
            made: HashMap::new(),
            moves: Moves::default(),
            focuses: HashMap::new(),
            reads: Reads::default(),
        }
    }

    /// Takes in what changed of the message.
    pub fn follow(&mut self, message: &Message) {
        if self.seen.replace(message.changes) == Some(message.changes) {
            return;
        }
        let followed = self.timeline.follow(message);
        if followed != Followed::On {
            self.background.clear();
            self.children.clear();
            self.division += 1;
        }
        if followed == Followed::Another {
            self.folds.clear();
            self.changed.clear();
            self.changed_of.clear();
            self.edits_seen = None;
        }
        for at in self.timeline.take_touched() {
            let Some(tool) = tool_at(message, at) else {
                continue;
            };
            let aside = tool.background == Some(true) && tool.status == ActivityStatus::Running;
            if aside {
                self.background.insert(at);
            } else {
                self.background.remove(&at);
            }
            if let Some(parent) = &tool.parent_id {
                self.children.remove(parent);
                if let Some(changed) = self.changed_of.get_mut(parent) {
                    changed.insert(at);
                }
            }
            if followed == Followed::On {
                self.changed.insert(at);
            }
        }
        self.follow_edits(message);
    }

    /// Finds the edits that came, and has the rows of the calls that made them made again.
    fn follow_edits(&mut self, message: &Message) {
        let Some(changes) = &message.file_changes else {
            return;
        };
        if self.edits_seen == Some(changes.revision) {
            return;
        }
        let known = self.edits_seen.replace(changes.revision);
        let known = known.map(|_| self.edits.len());
        let known = known.filter(|known| *known <= changes.edits.len());
        if known.is_none() {
            self.edits.clear();
        }
        // They come in the order they were made, and the last known one may have grown.
        let from = known.unwrap_or(0).saturating_sub(1);
        let mut new = HashSet::new();
        for (at, edit) in changes.edits.iter().enumerate().skip(from) {
            self.edits.insert(edit.id.clone(), at);
            new.insert(&edit.id);
        }
        // Their calls are the latest, most of the time.
        let mut made = Vec::new();
        for call in self.timeline.calls.iter().rev() {
            if new.is_empty() {
                break;
            }
            if tool_at(message, *call).is_some_and(|tool| new.remove(&tool.id)) {
                made.push(*call);
            }
        }
        for call in made {
            self.timeline.stale(call);
        }
    }

    /// The files the call `tool` edited, as its computer recorded them.
    pub fn edit<'a>(&self, message: &'a Message, tool: &str) -> Option<&'a FileEdit> {
        let changes = message.file_changes.as_ref()?;
        let known = self.edits.get(tool).and_then(|at| changes.edits.get(*at));
        known.filter(|edit| edit.id == tool)
    }

    /// The changes of each file the call `tool` edited, by their lines.
    pub fn diffs(&mut self, message: &Message, tool: &SharedString) -> Option<Edited> {
        let edit = self.edit(message, tool)?;
        let made_of = (
            message.file_changes.as_ref()?.revision,
            edit.files.as_ptr() as usize,
        );
        if let Some((revision, of, edited)) = self.diffs.get(tool)
            && (*revision, *of) == made_of
        {
            return Some(edited.clone());
        }
        let files = edit.files.iter().map(|file| {
            let kind = ChangeKind::of(&file.kind);
            let hunks = file.hunks.as_ref().filter(|hunks| !hunks.is_empty());
            let diff = hunks.map(|hunks| Rc::new(Diff::new(hunks, kind == ChangeKind::Added)));
            (file.path.clone(), kind, diff)
        });
        let edited: Edited = files.collect();
        let kept = (made_of.0, made_of.1, edited.clone());
        self.diffs.insert(tool.clone(), kept);
        Some(edited)
    }

    /// Brings the folds of the part at `part`, which runs, up to its calls. The latest call of the
    /// group `last` keeps its row.
    pub fn fold(&mut self, part: usize, last: Option<usize>, now: Now) {
        let mut touched: HashMap<usize, Vec<usize>> = HashMap::new();
        let timeline = &self.timeline;
        self.changed.retain(|at| match timeline.place_of(*at) {
            Some((of, group)) if of == part => {
                touched.entry(group).or_default().push(*at);
                false
            }
            place => place.is_some(),
        });
        let part = &self.timeline.parts[part];
        let folds = self.folds.entry(part.key.clone()).or_default();
        folds.follow(&part.groups, &touched, last, self.division, now);
    }

    /// Brings the folds of the conversation of the sub-agent `id`, named `name`, up to `groups`.
    pub fn fold_agent(
        &mut self,
        id: &SharedString,
        name: &SharedString,
        groups: &[Group],
        last: Option<usize>,
        now: Now,
    ) {
        use super::timeline::{Entry, NESTED};
        // Its calls are followed from now on.
        let changed = self.changed_of.insert(id.clone(), HashSet::new());
        let changed = changed.unwrap_or_default();
        let mut touched: HashMap<usize, Vec<usize>> = HashMap::new();
        for (at, group) in groups.iter().enumerate() {
            if let Entry::Calls(calls) = &group.entry {
                // What stands for the sub-agents it started changes with each of them.
                let moved = |call: &&usize| changed.contains(*call) || **call == NESTED;
                let moved: Vec<usize> = calls.shown.iter().filter(moved).copied().collect();
                if !moved.is_empty() {
                    touched.insert(at, moved);
                }
            }
        }
        let folds = self.folds.entry(name.clone()).or_default();
        folds.follow(groups, &touched, last, self.division, now);
    }

    /// The folds of the part, or the conversation, named `name`.
    pub fn folds(&self, name: &str) -> Option<&Folds> {
        self.folds.get(name)
    }

    /// What some calls come to, kept under `name` while `stamp` stays.
    pub fn summary(
        &mut self,
        name: &SharedString,
        stamp: u64,
        message: &Message,
        reply: Status,
        tools: Tools,
        counts: Counts,
    ) -> Rc<Summary> {
        if let Some((was, of, summary)) = self.summaries.get(name)
            && (*was, *of) == (stamp, reply)
        {
            return summary.clone();
        }
        let (timeline, children) = (&self.timeline, &mut self.children);
        let children = |id: &str| -> Vec<ChildCalls> {
            if let Some(known) = children.get(id) {
                return known.to_vec();
            }
            let calls = timeline.calls_of.get(id).into_iter().flatten();
            let found = ChildCalls::of(calls.filter_map(|at| tool_at(message, *at)));
            children.insert(id.to_owned().into(), Rc::new(found.clone()));
            found
        };
        let none = Folds::default();
        let summary = match counts {
            Counts::Calls(calls) => {
                let calls = calls.iter().filter_map(|at| Some((*at, tools(*at)?)));
                Summary::of(&[&Tally::of(calls)], reply, children)
            }
            Counts::Folded(part, group) => {
                let folds = self.folds.get(part).unwrap_or(&none);
                match folds.of(group) {
                    Some(fold) => fold.count(tools, |calls| Summary::of(calls, reply, children)),
                    None => Summary::of(&[], reply, children),
                }
            }
        };
        let summary = Rc::new(summary);
        let kept = (stamp, reply, summary.clone());
        self.summaries.insert(name.clone(), kept);
        summary
    }

    /// The latest call of the sub-agents that `agents` names as they run, which says what they do.
    pub fn latest_of<'a>(
        &self,
        agents: impl Iterator<Item = &'a crate::model::Agent>,
    ) -> Option<usize> {
        let running = agents.filter(|agent| agent.status == ActivityStatus::Running);
        let calls = running.filter_map(|agent| self.timeline.calls_of.get(&agent.id));
        calls.filter_map(|calls| calls.last().copied()).max()
    }
}
