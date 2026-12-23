//! What is written where nothing is drawn: the text of an element run by run, as `chosen::Runs` has it
//! once it is laid out, for whoever looks through all of a chat (chat/find). It is cheap to take, and
//! goes to any thread.
use super::{
    document::Part,
    tree::{Artifacts, Block},
};
use gpui_kit::{App, SharedString};
use std::{ops::Range, rc::Rc, slice, sync::Arc};

/// The text one element draws.
#[derive(Clone, Debug)]
pub enum Said {
    Runs(Vec<SharedString>),
    /// Lines of one text, a run each.
    Lines(SharedString, Arc<[Range<usize>]>),
}

impl Said {
    /// `text`, written as it is.
    pub fn plain(text: impl Into<SharedString>) -> Self {
        Self::Runs(vec![text.into()])
    }

    /// What an element says that draws `text` as it is, and nothing where that is empty.
    pub fn one(text: impl Into<SharedString>) -> Vec<Self> {
        let text = text.into();
        let said = (!text.is_empty()).then(|| Self::plain(text));
        said.into_iter().collect()
    }

    /// `source`, Markdown.
    pub fn markdown(source: &SharedString, artifacts: Artifacts, cx: &mut App) -> Self {
        Self::blocks(&super::Document::of(source, artifacts, cx).parts)
    }

    /// A block by itself.
    pub(super) fn block(block: &Block) -> Self {
        let mut runs = Vec::new();
        add(block, &mut runs);
        Self::Runs(runs)
    }

    pub(super) fn blocks(parts: &[Rc<Part>]) -> Self {
        let mut runs = Vec::new();
        parts.iter().for_each(|part| add(&part.block, &mut runs));
        Self::Runs(runs)
    }

    /// Its runs, in the order they are read.
    pub fn runs(&self) -> impl Iterator<Item = &str> {
        let (runs, text, lines) = match self {
            Self::Runs(runs) => (&runs[..], "", &[][..]),
            Self::Lines(text, lines) => (&[][..], &**text, &lines[..]),
        };
        let lines = lines.iter().map(|line| &text[line.clone()]);
        runs.iter().map(|run| &**run).chain(lines)
    }

    /// How much text it is.
    pub fn size(&self) -> usize {
        match self {
            Self::Runs(runs) => runs.iter().map(|run| run.len()).sum(),
            Self::Lines(text, _) => text.len(),
        }
    }
}

/// Some of the blocks of a long text that is only gone through (`document::Passing`): each would be a
/// piece of its own.
#[derive(Clone, Debug)]
pub struct Blocks {
    /// The number of each among them follows this in its name.
    pub(super) name: SharedString,
    pub(super) said: Arc<[Said]>,
    pub(super) own: Range<usize>,
}

impl Blocks {
    pub fn name(&self) -> &SharedString {
        &self.name
    }

    pub fn named(self, name: SharedString) -> Self {
        Self { name, ..self }
    }
}

/// What some of the pieces of a message say, by their names.
#[derive(Clone, Debug)]
pub enum Passage {
    /// One of them, which draws an element for each text.
    Piece(SharedString, Vec<Said>),
    /// One for each block, which draws that alone.
    Blocks(Blocks),
}

impl Passage {
    /// How many pieces it is of.
    pub fn count(&self) -> usize {
        match self {
            Self::Piece(..) => 1,
            Self::Blocks(blocks) => blocks.own.len(),
        }
    }

    /// What the piece `number` of them says.
    pub fn said(&self, number: usize) -> &[Said] {
        match self {
            Self::Piece(_, said) => said,
            Self::Blocks(blocks) => slice::from_ref(&blocks.said[blocks.own.start + number]),
        }
    }

    pub fn name(&self, number: usize) -> SharedString {
        match self {
            Self::Piece(name, _) => name.clone(),
            Self::Blocks(blocks) => format!("{}:{number}", blocks.name).into(),
        }
    }

    /// Which of the pieces is called `name`.
    pub fn number(&self, name: &str) -> Option<usize> {
        match self {
            Self::Piece(own, _) => (**own == *name).then_some(0),
            Self::Blocks(blocks) => {
                let number = name.strip_prefix(&*blocks.name)?.strip_prefix(':')?;
                let number = number.parse().ok()?;
                (number < blocks.own.len()).then_some(number)
            }
        }
    }

    /// How much text it is.
    pub fn size(&self) -> usize {
        let said = match self {
            Self::Piece(_, said) => &said[..],
            Self::Blocks(blocks) => &blocks.said[blocks.own.clone()],
        };
        said.iter().map(Said::size).sum()
    }
}

/// Adds the text of each run a block is laid out in (`page::runs`): what is empty takes no room there.
fn add(block: &Block, runs: &mut Vec<SharedString>) {
    let mut all = |blocks: &[Block]| blocks.iter().for_each(|block| add(block, runs));
    match block {
        Block::Lines(_, text) if text.text.is_empty() => {}
        Block::Lines(_, text) => runs.push(text.text.clone()),
        Block::Code(code) => runs.push(code.text.clone()),
        Block::Quote(blocks) => all(blocks),
        Block::List(list) => list.items.iter().for_each(|item| all(item)),
        Block::Table(table) => {
            let cells = table.rows.iter().flatten();
            cells.for_each(|cell| all(&cell.blocks));
        }
        Block::Rule | Block::Card(_) => {}
    }
}
