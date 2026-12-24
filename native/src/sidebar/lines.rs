//! The lists laid out line by line (`.conversation-list` and what it holds in styles.css). Each
//! line's height is known without drawing it, so a list of thousands of chats draws only what is
//! near the screen.
use super::{
    board::Board,
    groups::{Group, Kind},
    order::Space,
    state::{Lists, Mode, Scope, folder_key, section_key},
    subchats::Working,
};
use crate::{
    look::Tokens,
    model::{Row, started},
};
use gpui_kit::SharedString;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

/// A heading above what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Title {
    Snoozed,
    Reset,
    Workflows,
    Pinned,
}

/// What stands in the place of an empty list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Empty {
    Unmatched,
    Active,
    History,
    Workflows,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Title(Title),
    /// A chat snoozed until now, or one a usage limit let go of.
    Card {
        chat: SharedString,
        reset: bool,
    },
    /// A workflow in progress atop Active.
    Run(SharedString),
    /// A computer of Active, or a session or day of History, by its place in the tab.
    Section(usize),
    /// A folder of a section.
    Folder(usize, usize),
    Draft(SharedString),
    /// A chat, and its place among the pinned ones if it is one.
    Chat {
        id: SharedString,
        pinned: Option<usize>,
    },
    /// A workflow of the Workflow mode, by its place there.
    Workflow(usize),
    /// A sub-agent at work for the chat above, and the reply that runs it.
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
    Empty(Empty),
}

impl Line {
    /// What the line is known by while others come and go around it.
    pub fn key(&self, board: &Board, scope: Scope) -> SharedString {
        let group = board.group_of(scope);
        match self {
            Self::Title(title) => format!("title:{title:?}").into(),
            Self::Card { chat, .. } => format!("card:{chat}").into(),
            Self::Run(id) => format!("run:{id}").into(),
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
            Self::Empty(_) => "empty".into(),
        }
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
    /// Within a folder, whose rows stand a step in.
    pub indented: bool,
}

impl Placed {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// How high each kind of line is in the look as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    title: f32,
    card: f32,
    computer: f32,
    session: f32,
    folder: f32,
    row: f32,
    under: f32,
    empty: f32,
}

/// The room between two blocks of the list, and between two folders.
const BLOCKS: f32 = 14.;
const FOLDERS: f32 = 2.;
/// Beneath the chats of a folder, and beneath what lies under a row.
const UNDER_CHATS: f32 = 4.;
const UNDER_ROW: f32 = 2.;
/// Between two rows, and between two cards.
const ROWS: f32 = 1.;
const CARDS: f32 = 4.;
/// Above and beneath the whole list.
const ABOVE: f32 = 4.;
const BENEATH: f32 = 8.;

impl Sizes {
    /// Those of `look` on a display of `scale` pixels to one of its own.
    pub fn of(look: &Tokens, scale: f32) -> Self {
        let line = |size: gpui_kit::Pixels| look.line(size).as_f32();
        let control = |size: f32| look.control_px(size).as_f32();
        let (xs, sm, base) = (line(look.text_xs), line(look.text_sm), line(look.text_base));
        // A border is as many whole pixels of the display as it has, one at the least, and every
        // height goes by 64ths of one, as on a page.
        let border = scale.floor().max(1.) / scale;
        let around = 8. + 2. * border;
        let tidy = |height: f32| (height * scale * 64. + 0.01).floor() / 64. / scale;
        Self {
            title: tidy((xs + 8.).max(28.)),
            card: tidy((control(24.) + around).max(base + around).max(34.)),
            computer: tidy((xs + 8.).max(28.).max(control(26.))),
            session: tidy((xs + 8.).max(28.)),
            folder: tidy((base + 10.).max(30.).max(control(26.))),
            row: tidy((base + 10.).max(30.)),
            under: tidy((sm + 6.).max(26.)),
            empty: tidy(58. + control(36.) + look.text_sm.as_f32() * look.leading_normal),
        }
    }

    fn of_line(&self, line: &Line, kind: impl Fn(usize) -> Kind) -> f32 {
        match line {
            Line::Title(_) => self.title,
            Line::Card { .. } => self.card,
            Line::Section(at) if kind(*at) == Kind::Computer => self.computer,
            Line::Section(_) => self.session,
            Line::Folder(..) => self.folder,
            Line::Run(_) | Line::Draft(_) | Line::Chat { .. } | Line::Workflow(_) => self.row,
            line if line.is_under() => self.under,
            _ => self.empty,
        }
    }
}

/// Lays lines one under another, as blocks and columns do in CSS: margins next to each other take
/// the larger one's room, and gaps add to it.
struct Laying<'a> {
    folds: HashMap<SharedString, bool>,
    y: f32,
    margin: f32,
    indented: bool,
    sizes: &'a Sizes,
    group: &'a Group,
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
        self.space(0.);
        let kind = |at: usize| self.group.sections[at].kind;
        let height = self.sizes.of_line(&line, kind);
        self.placed.push(Placed {
            line,
            top: self.y,
            height,
            indented: self.indented,
        });
        self.y += height;
    }

    /// What lies under the row put last, which folds it by `key`.
    fn under(&mut self, key: String, nested: Option<Nested>) {
        let Some(Nested { folded, lines }) = nested else {
            return;
        };
        self.folds.insert(key.into(), folded);
        if lines.is_empty() {
            return;
        }
        for line in lines {
            self.space(ROWS);
            self.put(line);
        }
        self.space(UNDER_ROW);
    }
}

/// The lines, and how high they are together.
pub struct Whole {
    pub lines: Vec<Placed>,
    pub height: f32,
    /// The rows with others under them, by `chat:`, `run:` or `workflow:` and their id, and whether
    /// those are folded away.
    pub folds: HashMap<SharedString, bool>,
}

/// What the lists are laid out from.
pub struct Laid<'a> {
    pub board: &'a Board,
    pub lists: &'a Lists,
    pub find: &'a dyn Fn(&str) -> Option<&'a Row>,
    pub sizes: &'a Sizes,
    /// Whether the sub-agents of chats, and the chats of runs, are listed under rows.
    pub agents: bool,
    pub runs: bool,
    /// The chat on screen, and those that go on though their reply ended: a Monitor of theirs, or a
    /// chat they started, works still.
    pub open: Option<&'a str>,
    pub kept: &'a HashSet<SharedString>,
    /// Whether a chat an agent started holds an answer to its user they have not seen.
    pub unread: &'a dyn Fn(&Row) -> bool,
    pub now: crate::format::Millis,
}

/// What lies under a row, whether shown or folded away.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nested {
    pub folded: bool,
    lines: Vec<Line>,
}

/// Under a row lies what works now alone (requested 2026-12-24: "it should only [show] the currently
/// running chats rather than everything"). The Sub-chats of a chat's toolbar list the rest
/// (chat/toolbar/related.rs).
impl Laid<'_> {
    /// Whether a chat works now, or shows on screen, where its row says so.
    fn works(&self, row: &Row) -> bool {
        started::at_work(row) || self.kept.contains(&row.id) || self.open == Some(&row.id)
    }

    /// What lies under the row of the chat `id`, or nothing.
    pub fn nested(&self, id: &SharedString) -> Option<Nested> {
        let board = self.board;
        let mut lines = Vec::new();
        if self.agents {
            let voice = board.compared.voice((self.find)(id)?, self.find, self.now);
            lines.extend(voice.agents().iter().map(|agent| Line::Agent {
                chat: id.clone(),
                message: agent.message.clone(),
                agent: agent.id.clone(),
            }));
        }
        let started = board.under.rows.get(id).into_iter().flatten();
        let shows = |row: &&Row| {
            let found = || self.lists.searches() && board.matched.contains(&row.id);
            self.works(row) || (self.unread)(row) || found()
        };
        let started = started.filter_map(|id| (self.find)(id)).filter(shows);
        lines.extend(started.map(|row| Line::Started(row.id.clone())));
        let runs = board.places.by_chat.get(id).filter(|_| self.runs);
        lines.extend(self.working(runs.map(Vec::as_slice).unwrap_or_default()));
        self.folds(format!("chat:{id}"), lines)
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

    pub fn under_run(&self, id: &str) -> Option<Nested> {
        let lines = self.workers(self.board.places.by_run.get(id));
        self.folds(format!("run:{id}"), lines)
    }

    pub fn under_workflow(&self, id: &str) -> Option<Nested> {
        let lines = self.workers(self.board.places.by_workflow.get(id));
        self.folds(format!("workflow:{id}"), lines)
    }

    /// What lies under the row `key`, if anything, away while its reader folded it.
    fn folds(&self, key: String, lines: Vec<Line>) -> Option<Nested> {
        let folded = self.lists.folds_under(&key);
        (!lines.is_empty()).then(|| Nested {
            folded,
            lines: if folded { Vec::new() } else { lines },
        })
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
            folds: HashMap::new(),
            y: ABOVE,
            margin: 0.,
            indented: false,
            sizes: self.sizes,
            group,
            placed: Vec::new(),
        };
        match (mode, scope) {
            (Mode::Workflow, _) => self.workflows(&mut laying),
            (Mode::Agent, Scope::Screens) => {}
            (Mode::Agent, scope) => self.chats(scope, group, &mut laying),
        }
        laying.space(BENEATH);
        Whole {
            lines: laying.placed,
            height: laying.y,
            folds: laying.folds,
        }
    }

    fn workflows(&self, laying: &mut Laying) {
        for (at, (workflow, _)) in self.board.workflows.iter().enumerate() {
            if at > 0 {
                laying.space(ROWS);
            }
            laying.put(Line::Workflow(at));
            let under = self.under_workflow(&workflow.id);
            laying.under(format!("workflow:{}", workflow.id), under);
        }
        if self.board.workflows.is_empty() {
            let none = match self.lists.searches() {
                true => Empty::Unmatched,
                false => Empty::Workflows,
            };
            laying.put(Line::Empty(none));
        }
    }

    fn chats(&self, scope: Scope, group: &Group, laying: &mut Laying) {
        let board = self.board;
        if scope == Scope::Active {
            let cards = [
                (Title::Snoozed, &board.due, false),
                (Title::Reset, &board.reset, true),
            ];
            for (title, chats, reset) in cards {
                if chats.is_empty() {
                    continue;
                }
                laying.put(Line::Title(title));
                for chat in chats {
                    laying.space(CARDS);
                    let chat = chat.clone();
                    laying.put(Line::Card { chat, reset });
                }
                laying.margin(BLOCKS);
            }
            if !board.runs.is_empty() {
                laying.put(Line::Title(Title::Workflows));
                for run in &board.runs {
                    laying.space(ROWS);
                    laying.put(Line::Run(run.clone()));
                    let under = self.under_run(run);
                    if under.as_ref().is_some_and(|under| !under.lines.is_empty()) {
                        laying.space(ROWS);
                    }
                    laying.under(format!("run:{run}"), under);
                }
                laying.margin(BLOCKS);
            }
        }
        if !group.pinned.is_empty() {
            laying.put(Line::Title(Title::Pinned));
            for (at, chat) in group.pinned.iter().enumerate() {
                if at > 0 {
                    laying.space(ROWS);
                }
                self.chat(&chat.id, Some(at), laying);
            }
            laying.margin(BLOCKS);
        }
        for (at, section) in group.sections.iter().enumerate() {
            if at > 0 {
                laying.margin(BLOCKS);
            }
            laying.put(Line::Section(at));
            let key = section_key(scope, &section.id);
            if self.lists.is_folded(&key) {
                continue;
            }
            for (place, folder) in section.folders.iter().enumerate() {
                if place > 0 {
                    laying.margin(FOLDERS);
                }
                laying.indented = true;
                laying.put(Line::Folder(at, place));
                if !self.lists.is_folded(&folder_key(&key, &folder.id)) {
                    laying.margin(ROWS);
                    let mut first = true;
                    for draft in &folder.drafts {
                        laying.space(if first { 0. } else { ROWS });
                        first = false;
                        laying.put(Line::Draft(draft.clone()));
                    }
                    for chat in &folder.chats {
                        laying.space(if first { 0. } else { ROWS });
                        first = false;
                        self.chat(chat, None, laying);
                    }
                    laying.margin(UNDER_CHATS);
                }
                laying.indented = false;
            }
        }
        if laying.placed.is_empty() {
            laying.put(Line::Empty(match scope {
                _ if self.lists.searches() => Empty::Unmatched,
                Scope::Active => Empty::Active,
                _ => Empty::History,
            }));
        }
    }

    fn chat(&self, id: &SharedString, pinned: Option<usize>, laying: &mut Laying) {
        laying.put(Line::Chat {
            id: id.clone(),
            pinned,
        });
        laying.under(format!("chat:{id}"), self.nested(id));
    }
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
pub fn items_of(lines: &[Placed], at: usize, group: &Group) -> Option<(Space, Vec<Item>, usize)> {
    let line = &lines.get(at)?.line;
    // Where the list begins, what begins an item of it, and what is past its end.
    type Is = fn(&Line) -> bool;
    let is_section: Is = |line| matches!(line, Line::Section(_));
    let is_folder: Is = |line| matches!(line, Line::Folder(..));
    let is_chat: Is = |line| matches!(line, Line::Chat { .. });
    let (space, begins, ends): (Space, Is, Is) = match line {
        Line::Section(place) if group.sections[*place].kind == Kind::Computer => {
            (Space::Computers, is_section, |_| false)
        }
        Line::Folder(..) => (Space::Folders, is_folder, is_section),
        Line::Chat {
            pinned: Some(_), ..
        } => (Space::Pinned, is_chat, is_section),
        Line::Chat { pinned: None, .. } => (Space::Chats, is_chat, |line| {
            matches!(line, Line::Section(_) | Line::Folder(..))
        }),
        _ => return None,
    };
    let from = match space {
        Space::Computers => 0,
        Space::Pinned => {
            let title = |placed: &Placed| placed.line == Line::Title(Title::Pinned);
            lines[..at].iter().rposition(title)?
        }
        _ => lines[..at].iter().rposition(|placed| ends(&placed.line))?,
    };
    let id = |line: &Line| match line {
        Line::Section(at) => group.sections[*at].id.clone(),
        Line::Folder(at, folder) => group.sections[*at].folders[*folder].id.clone(),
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
            let beneath = if line.is_under() { UNDER_ROW } else { 0. };
            item.bottom = placed.bottom() + beneath;
        }
    }
    Some((space, items, index?))
}

#[cfg(test)]
mod tests;
