//! The lists laid out line by line. Each line's height is known without drawing it, by what the sheets
//! say of it (native/look), so a list of thousands of chats draws only what is near the screen.
use super::{
    board::Board,
    groups::{Folder, Group},
    lights::State,
    order::{Order, Space, arrange},
    state::{Lists, Mode, Scope, folder_key, section_key, under_key},
    subchats::Working,
};
use crate::{
    look::arranged::{Arranged, Density, Group as By, Past},
    model::{Row, WorkingAgent, cut_off, started},
};
use gpui_kit::SharedString;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

/// What stands in the place of an empty list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Empty {
    Active,
    History,
    Workflows,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Line {
    /// The chats that are back, by project: snoozed until now, or marked as let go of by a usage limit.
    Backs(Rc<[Vec<(SharedString, bool)>]>),
    /// The heading of the snoozed chats, which lead History.
    Snoozed,
    /// The heading of the pinned chats.
    Pins,
    /// A session or day of History, by its place in the tab.
    Section(usize),
    /// A folder of a section.
    Folder(usize, usize),
    /// A folder of History with its chats of every session, by its place among those.
    Whole(usize),
    /// Chats that do the same, by what that is: nothing for the quiet ones.
    Doing(Option<Standing>),
    /// All chats in one list.
    All,
    Draft(SharedString),
    /// A chat, and its place among the pinned ones if it is one.
    Chat {
        id: SharedString,
        pinned: Option<usize>,
    },
    /// A workflow of the Workflow mode, by its place there.
    Workflow(usize),
    /// A sub-agent at work for the chat above, or the one of it that shows on its page, and the reply that
    /// ran it.
    Agent {
        chat: SharedString,
        message: SharedString,
        agent: SharedString,
    },
    /// A chat started for the one above.
    Started(SharedString),
    /// A chat of a workflow's run.
    Worker(SharedString),
    /// A run none of whose chats works now.
    Waiting(SharedString),
    /// What makes another workflow.
    NewWorkflow,
    Empty(Empty),
}

/// What the chats of a list by their state do.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Standing {
    Needs,
    Works,
    Waits,
    Done,
}

impl Standing {
    pub const ALL: [Option<Self>; 5] = [
        Some(Self::Needs),
        Some(Self::Works),
        Some(Self::Waits),
        Some(Self::Done),
        None,
    ];

    pub fn of(state: State) -> Self {
        match state {
            State::Asks | State::Failed | State::CutOff | State::Hangs => Self::Needs,
            State::Works => Self::Works,
            State::Waits(_) => Self::Waits,
            State::Done => Self::Done,
        }
    }
}

impl Line {
    /// What the line is known by while others come and go around it.
    pub fn key(&self, board: &Board, scope: Scope) -> SharedString {
        let group = board.group_of(scope);
        match self {
            Self::Backs(_) => "backs".into(),
            Self::Snoozed => "snoozed".into(),
            Self::Pins => "pins".into(),
            Self::Whole(at) => format!("folder:{}", board.past[*at].id).into(),
            Self::Doing(what) => format!("doing:{what:?}").into(),
            Self::All => "all".into(),
            Self::Section(at) => {
                let section = &group.sections[*at];
                format!("section:{}", section_key(scope, &section.id)).into()
            }
            Self::Folder(at, folder) => {
                let section = &group.sections[*at];
                let key = section_key(scope, &section.id);
                format!("folder:{}", folder_key(&key, &section.folders[*folder].id)).into()
            }
            Self::Draft(id) => format!("draft:{id}").into(),
            Self::Chat { id, .. } => chat_key(id),
            Self::Workflow(at) => format!("workflow:{}", board.workflows[*at].0.id).into(),
            Self::Agent {
                chat,
                message,
                agent,
            } => format!("agent:{chat}:{message}:{agent}").into(),
            Self::Started(id) => format!("started:{id}").into(),
            Self::Worker(id) => format!("worker:{id}").into(),
            Self::Waiting(id) => format!("waiting:{id}").into(),
            Self::NewWorkflow => "new-workflow".into(),
            Self::Empty(_) => "empty".into(),
        }
    }

    /// What hides the lines beneath this one as its reader folds them away (`Lists::fold`), `key` being
    /// what it is known by.
    pub fn folded_by(&self, key: &str) -> SharedString {
        let name = key.split_once(':').map_or(key, |(_, name)| name);
        match self {
            Self::Pins => "pinned".into(),
            Self::Doing(_) => format!("doing/{name}").into(),
            Self::Whole(_) => folder_key("past", name),
            Self::Chat { id, .. } => under_key(id),
            _ => name.to_owned().into(),
        }
    }

    /// A line that names those beneath it, as far as the next of its kind.
    pub fn is_heading(&self) -> bool {
        let atop = matches!(
            self,
            Self::Snoozed | Self::Pins | Self::Doing(_) | Self::All
        );
        atop || matches!(self, Self::Section(_) | Self::Folder(..) | Self::Whole(_))
    }

    /// A line under a chat's or a workflow's own row, which moves and folds with it.
    pub fn is_under(&self) -> bool {
        matches!(
            self,
            Self::Agent { .. } | Self::Started(_) | Self::Worker(_) | Self::Waiting(_)
        )
    }
}

/// The key of a chat's own row.
pub fn chat_key(id: &str) -> SharedString {
    format!("chat:{id}").into()
}

/// A line where it lies in the list, from its top.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub line: Line,
    pub top: f32,
    pub height: f32,
}

impl Placed {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// How high each kind of line is as the window is arranged, as its sheets have it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    row: f32,
    /// A chat's row, which may tell what it does under its name.
    chat: f32,
    /// How much of the usual room there is between things.
    air: f32,
    /// How high a line of the interface's text is.
    line: f32,
}

/// The room between two groups, at the usual density.
const GROUPS: f32 = 10.;
/// What a row with a second line is higher by, and one under another lower.
const SECOND: f32 = 15.;
const UNDER: f32 = 3.;
/// Above a session of History, between two of them, and above a folder in one.
const DAY: f32 = 5.;
const DAYS: f32 = 7.;
const IN_DAY: f32 = 2.;
/// Beneath the chats that are back, and the snoozed ones of History, within their box and after it.
pub(super) const BACKS: [f32; 2] = [6., 10.];
/// Between the chats of two projects that stand out of their folders, with the line that parts them.
const PARTED: f32 = 11.;
/// The button that makes another, and the room above it.
const NEW: [f32; 2] = [8., 32.];
/// Beneath the whole list.
const BENEATH: f32 = 12.;

/// What a list is made of, for whatever draws one like the sidebar's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Heading,
    /// The heading of a session of History.
    Session,
    /// A chat, and one whose row says something under its name whatever the others do.
    Chat,
    Saying,
    Draft,
    /// What works for a chat, under it.
    Below,
}

/// The room between two things of a list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gap {
    Groups,
    Sessions,
    InSession,
    /// Beneath all of it.
    End,
}

impl Sizes {
    /// How high something is in a list.
    pub fn high(&self, shape: Shape) -> f32 {
        match shape {
            Shape::Heading => self.row - 1.,
            Shape::Session => DAY + self.row - 1.,
            Shape::Chat => self.chat,
            Shape::Saying => self.row + SECOND,
            Shape::Draft => self.row,
            Shape::Below => self.row - UNDER,
        }
    }

    pub fn gap(&self, gap: Gap) -> f32 {
        match gap {
            Gap::Groups => GROUPS * self.air,
            Gap::Sessions => DAYS,
            Gap::InSession => IN_DAY,
            Gap::End => BENEATH,
        }
    }

    pub fn of(own: &Arranged) -> Self {
        let row = own.row_height();
        Self {
            row,
            chat: if own.row.lines == 2 {
                row + SECOND
            } else {
                row
            },
            air: match own.density {
                Density::Compact => 0.75,
                Density::Normal => 1.,
                Density::Roomy => 1.25,
            },
            line: own.text * 1.5,
        }
    }

    fn of_line(&self, line: &Line) -> f32 {
        let heading = self.high(Shape::Heading);
        match line {
            Line::Backs(projects) => {
                // One that was snoozed says no more than its name.
                let rows = projects.iter().flatten();
                let rows = rows.map(|(_, reset)| self.row + if *reset { SECOND } else { 0. });
                let parted = PARTED * projects.len().saturating_sub(1) as f32;
                heading + rows.sum::<f32>() + parted + BACKS[0]
            }
            Line::Section(_) => self.high(Shape::Session),
            line if line.is_heading() => heading,
            Line::Chat { .. } => self.high(Shape::Chat),
            Line::Draft(_) => self.high(Shape::Draft),
            Line::Workflow(_) => self.row + SECOND,
            Line::NewWorkflow => NEW[1],
            line if line.is_under() => self.high(Shape::Below),
            _ => 40. + 20. + 8. + self.line + 40.,
        }
    }
}

/// Lays lines one under another, as blocks and columns do in CSS: margins next to each other take
/// the larger one's room, and gaps add to it.
struct Laying<'a> {
    y: f32,
    margin: f32,
    sizes: &'a Sizes,
    placed: Vec<Placed>,
}

impl Laying<'_> {
    /// A margin, which another next to it can take in.
    fn margin(&mut self, margin: f32) {
        self.margin = self.margin.max(margin);
    }

    /// Room nothing takes in.
    fn space(&mut self, room: f32) {
        self.y += std::mem::take(&mut self.margin) + room;
    }

    fn put(&mut self, line: Line) {
        let height = self.sizes.of_line(&line);
        self.put_high(line, height);
    }

    /// A line of another height than those of its kind have.
    fn put_high(&mut self, line: Line, height: f32) {
        self.space(0.);
        self.placed.push(Placed {
            line,
            top: self.y,
            height,
        });
        self.y += height;
    }

    /// What lies under the row put last.
    fn under(&mut self, lines: Vec<Line>) {
        for line in lines {
            self.put(line);
        }
    }
}

/// The lines, and how high they are together.
pub struct Whole {
    pub lines: Vec<Placed>,
    pub height: f32,
}

/// What the lists are laid out from.
pub struct Laid<'a> {
    pub board: &'a Board,
    pub lists: &'a Lists,
    pub find: &'a dyn Fn(&str) -> Option<&'a Row>,
    pub sizes: &'a Sizes,
    pub own: &'a Arranged,
    /// What a chat does now.
    pub state: &'a dyn Fn(&SharedString) -> Option<State>,
    /// Whether the sub-agents of chats, and the chats of runs, are listed under rows.
    pub agents: bool,
    pub runs: bool,
    /// The sub-agents a chat's row lists: those at work, and the one that shows on its page.
    pub theirs: &'a dyn Fn(&Row) -> Vec<WorkingAgent>,
    /// The chat on screen, and those that go on though their reply ended: a Monitor of theirs, or a
    /// chat they started, works still.
    pub open: Option<&'a str>,
    pub kept: &'a HashSet<SharedString>,
    /// Whether a chat an agent started holds an answer to its user they have not seen.
    pub unread: &'a dyn Fn(&Row) -> bool,
    /// The chats that say something under their name, though a row has one line.
    pub saying: &'a HashSet<SharedString>,
    pub now: crate::format::Millis,
}

/// Under a row lies what works now alone (requested 2026-12-24: "it should only [show] the currently
/// running chats rather than everything"). The Sub-chats of a chat's toolbar list the rest
/// (chat/toolbar/related.rs).
impl Laid<'_> {
    /// Whether a chat works now, or shows on screen, where its row says so.
    fn works(&self, row: &Row) -> bool {
        started::at_work(row) || self.kept.contains(&row.id) || self.open == Some(&row.id)
    }

    /// What lies under the row of the chat `id`.
    fn nested(&self, id: &SharedString) -> Vec<Line> {
        let board = self.board;
        let mut lines = Vec::new();
        let Some(row) = (self.find)(id) else {
            return lines;
        };
        if self.agents {
            let voice = board.compared.voice(row, self.find, self.now);
            let agents = (self.theirs)(voice).into_iter();
            lines.extend(agents.map(|agent| Line::Agent {
                chat: id.clone(),
                message: agent.message,
                agent: agent.id,
            }));
        }
        let started = board.under.rows.get(id).into_iter().flatten();
        let waits = |row: &Row| !row.archived && cut_off::waits(row, self.find);
        let shows = |row: &&Row| self.works(row) || waits(row) || (self.unread)(row);
        let started = started.filter_map(|id| (self.find)(id)).filter(shows);
        lines.extend(started.map(|row| Line::Started(row.id.clone())));
        let runs = board.places.by_chat.get(id).filter(|_| self.runs);
        lines.extend(self.working(runs.map(Vec::as_slice).unwrap_or_default()));
        lines
    }

    /// The rows of runs in progress: their chats at work, each once, or a run itself while none is.
    fn working(&self, runs: &[Working]) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        for run in runs {
            let mut chats = self.workers(Some(&run.chats));
            if chats.is_empty() {
                let run = self.board.listed.get(&run.run);
                chats.extend(run.map(|run| Line::Waiting(run.id.clone())));
            }
            chats.retain(|line| !lines.contains(line));
            lines.extend(chats);
        }
        lines
    }

    /// The rows of the chats of runs that work now.
    fn workers(&self, chats: Option<&Vec<SharedString>>) -> Vec<Line> {
        let chats = chats.filter(|_| self.runs).into_iter().flatten();
        let works = chats.filter_map(|id| (self.find)(id).filter(|row| self.works(row)));
        works.map(|row| Line::Worker(row.id.clone())).collect()
    }

    /// The lines of what the sidebar shows now.
    pub fn lay(&self) -> Whole {
        let (mode, scope) = (self.lists.mode(), self.lists.scope());
        let empty = Group::default();
        let group = match mode {
            Mode::Agent => self.board.group_of(scope),
            Mode::Workflow => &empty,
        };
        let mut laying = Laying {
            y: 0.,
            margin: 0.,
            sizes: self.sizes,
            placed: Vec::new(),
        };
        match (mode, scope) {
            (Mode::Workflow, _) => self.workflows(&mut laying),
            (Mode::Agent, Scope::Screens) => {}
            (Mode::Agent, Scope::Active) => self.active(group, &mut laying),
            (Mode::Agent, Scope::History) => self.history(group, &mut laying),
        }
        laying.space(BENEATH);
        Whole {
            lines: laying.placed,
            height: laying.y,
        }
    }

    fn workflows(&self, laying: &mut Laying) {
        for (at, (workflow, _)) in self.board.workflows.iter().enumerate() {
            laying.put(Line::Workflow(at));
            laying.under(self.workers(self.board.places.by_workflow.get(&workflow.id)));
        }
        if self.board.workflows.is_empty() {
            laying.put(Line::Empty(Empty::Workflows));
        }
        laying.margin(NEW[0]);
        laying.put(Line::NewWorkflow);
    }

    /// The room before another group.
    fn next_group(&self, laying: &mut Laying) {
        if !laying.placed.is_empty() {
            laying.margin(GROUPS * self.sizes.air);
        }
    }

    fn snoozed(&self, group: &Group, laying: &mut Laying) {
        if group.snoozed.is_empty() {
            return;
        }
        laying.put(Line::Snoozed);
        if self.lists.is_folded("snoozed") {
            laying.margin(BACKS[1]);
            return;
        }
        for (at, project) in group.snoozed.iter().enumerate() {
            laying.margin(if at == 0 { 0. } else { PARTED });
            self.rows(&[], project, laying);
        }
        // The same box the chats that are back stand in, atop Active.
        laying.space(BACKS[0]);
        laying.margin(BACKS[1]);
    }

    fn pinned(&self, group: &Group, laying: &mut Laying) {
        if group.pinned.is_empty() {
            return;
        }
        self.next_group(laying);
        laying.put(Line::Pins);
        if self.lists.is_folded("pinned") {
            return;
        }
        for (at, chat) in group.pinned.iter().enumerate() {
            self.chat(&chat.id, Some(at), laying);
        }
    }

    fn rows(&self, drafts: &[SharedString], chats: &[SharedString], laying: &mut Laying) {
        for draft in drafts {
            laying.put(Line::Draft(draft.clone()));
        }
        for chat in chats {
            self.chat(chat, None, laying);
        }
    }

    fn active(&self, group: &Group, laying: &mut Laying) {
        let board = self.board;
        if !board.backs.is_empty() {
            laying.put(Line::Backs(board.backs.clone()));
            laying.margin(BACKS[1]);
        }
        self.pinned(group, laying);
        let folders = || {
            board
                .folders
                .iter()
                .map(|(at, place)| (*at, *place, &group.sections[*at].folders[*place]))
        };
        match self.own.side.group {
            By::Project => {
                for (at, place, folder) in folders() {
                    self.next_group(laying);
                    laying.put(Line::Folder(at, place));
                    let section = section_key(Scope::Active, &group.sections[at].id);
                    if !self.lists.is_folded(&folder_key(&section, &folder.id)) {
                        self.rows(&folder.drafts, &folder.chats, laying);
                    }
                }
            }
            By::None => {
                let drafts: Vec<_> = folders().flat_map(|own| own.2.drafts.clone()).collect();
                let chats = self.latest_first(folders().map(|own| own.2));
                if !drafts.is_empty() || !chats.is_empty() {
                    self.next_group(laying);
                    laying.put(Line::All);
                    if !self.lists.is_folded("all") {
                        self.rows(&drafts, &chats, laying);
                    }
                }
            }
            By::State => {
                let mut by: HashMap<Option<Standing>, Vec<SharedString>> = HashMap::new();
                for chat in self.latest_first(folders().map(|own| own.2)) {
                    let does = (self.state)(&chat).map(Standing::of);
                    by.entry(does).or_default().push(chat);
                }
                let drafts: Vec<_> = folders().flat_map(|own| own.2.drafts.clone()).collect();
                for does in Standing::ALL {
                    let chats = by.remove(&does).unwrap_or_default();
                    // What is written and was never sent is as quiet as can be.
                    let drafts: &[_] = if does.is_none() { &drafts } else { &[] };
                    if chats.is_empty() && drafts.is_empty() {
                        continue;
                    }
                    self.next_group(laying);
                    laying.put(Line::Doing(does));
                    if !self.lists.is_folded(&format!("doing/{does:?}")) {
                        self.rows(drafts, &chats, laying);
                    }
                }
            }
        }
        if laying.placed.is_empty() {
            laying.put(Line::Empty(Empty::Active));
        }
    }

    fn history(&self, group: &Group, laying: &mut Laying) {
        self.snoozed(group, laying);
        self.pinned(group, laying);
        let past = self.own.side.past;
        if past == Past::Folders {
            for (at, folder) in self.board.past.iter().enumerate() {
                self.next_group(laying);
                laying.put(Line::Whole(at));
                if !self.lists.is_folded(&folder_key("past", &folder.id)) {
                    self.rows(&[], &folder.chats, laying);
                }
            }
        } else {
            for (at, section) in group.sections.iter().enumerate() {
                match at {
                    0 => self.next_group(laying),
                    _ => laying.margin(DAYS),
                }
                laying.put(Line::Section(at));
                let key = section_key(Scope::History, &section.id);
                if self.lists.is_away(&key, at) {
                    continue;
                }
                if past == Past::Sessions {
                    self.rows(&[], &self.latest_first(section.folders.iter()), laying);
                    continue;
                }
                for (place, folder) in section.folders.iter().enumerate() {
                    laying.margin(IN_DAY);
                    laying.put(Line::Folder(at, place));
                    if !self.lists.is_folded(&folder_key(&key, &folder.id)) {
                        self.rows(&[], &folder.chats, laying);
                    }
                }
            }
        }
        if laying.placed.is_empty() {
            laying.put(Line::Empty(Empty::History));
        }
    }

    /// The chats of these folders as a list that names none has them.
    fn latest_first<'f>(&self, folders: impl Iterator<Item = &'f Folder>) -> Vec<SharedString> {
        let mut chats: Vec<_> = folders.flat_map(|folder| folder.chats.clone()).collect();
        latest_first(&mut chats, self.find);
        chats
    }

    fn chat(&self, id: &SharedString, pinned: Option<usize>, laying: &mut Laying) {
        let line = Line::Chat {
            id: id.clone(),
            pinned,
        };
        match self.saying.contains(id) {
            true => laying.put_high(line, self.sizes.row + SECOND),
            false => laying.put(line),
        }
        if !self.lists.is_folded(&under_key(id)) {
            laying.under(self.nested(id));
        }
    }
}

/// Puts chats of several folders in the order they were used, the last one first.
pub fn latest_first<'a>(chats: &mut [SharedString], find: impl Fn(&str) -> Option<&'a Row>) {
    chats.sort_by_cached_key(|id| Reverse(find(id).map(|row| row.updated_at.clone())));
}

/// The folders of History, each with its chats of every session.
pub fn whole(group: &Group, order: &Order) -> Vec<Folder> {
    let mut all: Vec<Folder> = Vec::new();
    for folder in group.sections.iter().flat_map(|section| &section.folders) {
        match all.iter_mut().find(|known| known.id == folder.id) {
            Some(known) => known.chats.extend(folder.chats.iter().cloned()),
            None => all.push(folder.clone()),
        }
    }
    for folder in &mut all {
        arrange(&mut folder.chats, &order.chats, |id| id);
    }
    order.settle(&mut all, |folder| &folder.id);
    all
}

/// An item of a list the reader can order, with every line that moves along with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: SharedString,
    pub lines: Range<usize>,
    pub top: f32,
    pub bottom: f32,
}

/// The list the line `at` is an item of, if the reader can order it, with where it stands in it.
pub fn items_of(
    lines: &[Placed],
    at: usize,
    board: &Board,
    scope: Scope,
) -> Option<(Space, Vec<Item>, usize)> {
    let (line, group) = (&lines.get(at)?.line, board.group_of(scope));
    // Where the list begins, what begins an item of it, and what is past its end.
    type Is = fn(&Line) -> bool;
    let is_section: Is = |line| matches!(line, Line::Section(_));
    let is_folder: Is = |line| matches!(line, Line::Folder(..) | Line::Whole(_));
    let is_chat: Is = |line| matches!(line, Line::Chat { .. });
    let (space, begins, ends): (Space, Is, Is) = match line {
        Line::Folder(..) | Line::Whole(_) => (Space::Folders, is_folder, is_section),
        Line::Chat {
            pinned: Some(_), ..
        } => (Space::Pinned, is_chat, Line::is_heading),
        Line::Chat { pinned: None, .. } => (Space::Chats, is_chat, Line::is_heading),
        _ => return None,
    };
    let from = match space {
        Space::Pinned => lines[..at]
            .iter()
            .rposition(|placed| placed.line == Line::Pins)?,
        // The folders of Active are one list, whichever computer they are on.
        Space::Folders => {
            let within = lines[..at].iter().rposition(|placed| ends(&placed.line));
            within.or_else(|| lines.iter().position(|placed| is_folder(&placed.line)))?
        }
        _ => lines[..at].iter().rposition(|placed| ends(&placed.line))?,
    };
    // Only a folder's own order is one the reader gives: what is listed by its state is not.
    if space == Space::Chats && !matches!(lines[from].line, Line::Folder(..) | Line::Whole(_)) {
        return None;
    }
    let id = |line: &Line| match line {
        Line::Folder(at, folder) => group.sections[*at].folders[*folder].id.clone(),
        Line::Whole(at) => board.past[*at].id.clone(),
        Line::Chat { id, .. } => id.clone(),
        _ => SharedString::default(),
    };
    let mut items: Vec<Item> = Vec::new();
    let mut index = None;
    for (place, placed) in lines.iter().enumerate().skip(from) {
        let line = &placed.line;
        if place > from && ends(line) {
            break;
        }
        if begins(line) {
            if place == at {
                index = Some(items.len());
            }
            items.push(Item {
                id: id(line),
                lines: place..place + 1,
                top: placed.top,
                bottom: placed.bottom(),
            });
        } else if let Some(item) = items.last_mut() {
            item.lines.end = place + 1;
            item.bottom = placed.bottom();
        }
    }
    Some((space, items, index?))
}

#[cfg(test)]
mod tests;
