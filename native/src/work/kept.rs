//! What is worked out of the messages whose work shows, kept while their chats are held. A running
//! reply reports many times a second and can hold thousands of calls, so each report moves what it
//! concerns alone (docs/PERFORMANCE.md).
use super::{
    footer, opened, outputs,
    timeline::{Followed, Timeline, tool_at},
};
use crate::{
    chat::{Of, story::Reads},
    model::{ActivityStatus, Chat, FileEdit, Message},
};
use gpui_kit::{App, Entity, FocusHandle, Global, SharedString, WeakEntity};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

/// What is worked out of a message.
pub struct Work {
    chat: WeakEntity<Chat>,
    /// The `Message::changes` it was brought up to.
    seen: Option<u64>,
    pub timeline: Timeline,
    /// The calls whose work goes on beside the reply.
    pub background: BTreeSet<usize>,
    /// The edits its computer recorded, by the call that made each.
    edits: HashMap<SharedString, usize>,
    edits_seen: Option<u64>,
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
    let messages = chat.read(cx).messages.iter();
    let runs: HashSet<SharedString> = messages.filter_map(|it| it.run_id.clone()).collect();
    outputs::forget_failed(|asked| runs.contains(&asked.run), cx);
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

impl Work {
    pub fn new(chat: WeakEntity<Chat>) -> Self {
        Self {
            chat,
            seen: None,
            timeline: Timeline::default(),
            background: BTreeSet::new(),
            edits: HashMap::new(),
            edits_seen: None,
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
        }
        if followed == Followed::Another {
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
