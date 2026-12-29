//! What a chat shows, written as the page has it: elements within one another. The chat's column lays
//! out what is near the screen alone (column/), so each leaf becomes a piece drawn by itself, within
//! the elements around it. Those know what stands before and after it there, by which the rules of the
//! sheets give it the look and the room it has among all of them.
use crate::{
    chat::{Piece, Says, Stands, Texts},
    kit::{El, el},
    text::Said,
    ui::made_of,
};
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};
use std::{cell::OnceCell, rc::Rc};

/// Makes an element with nothing in it.
pub type Makes = Rc<dyn Fn() -> El>;
type Draws = Rc<dyn Fn(&mut Window, &mut App) -> El>;

/// Something of the page.
pub enum Node {
    Around(Around),
    Leaf(Box<Leaf>),
}

/// An element around others, one below the other.
pub struct Around {
    make: Makes,
    /// It in the piece it begins with, where that has something of its own.
    begins: Option<Makes>,
    within: Vec<Node>,
}

/// An element drawn as one piece.
pub struct Leaf {
    key: SharedString,
    version: u64,
    make: Makes,
    draw: Draws,
    says: Option<Texts>,
    whole: bool,
    told_of_work: bool,
    words: bool,
    goes_on: bool,
    text: Option<SharedString>,
    answers: bool,
    folds: bool,
    points: Option<SharedString>,
    /// The piece it holds, which tells what it is drawn from and what it says.
    of: Option<Piece>,
}

/// An element around others, which `make` makes.
pub fn around(make: impl Fn() -> El + 'static) -> Around {
    Around {
        make: Rc::new(make),
        begins: None,
        within: Vec::new(),
    }
}

/// The piece `key`, whose `version` changes with what `draw` draws. `make` makes its outermost element
/// with nothing in it, which is what the rules see of it as they give others their look.
pub fn leaf(
    key: impl Into<SharedString>,
    version: u64,
    make: impl Fn() -> El + 'static,
    draw: impl Fn(El, &mut Window, &mut App) -> El + 'static,
) -> Leaf {
    let make: Makes = Rc::new(make);
    let own = make.clone();
    Leaf {
        key: key.into(),
        version,
        make,
        draw: Rc::new(move |window, cx| draw(own(), window, cx)),
        says: None,
        whole: false,
        told_of_work: false,
        words: false,
        goes_on: false,
        text: None,
        answers: false,
        folds: false,
        points: None,
        of: None,
    }
}

impl Around {
    pub fn is_empty(&self) -> bool {
        self.within.is_empty()
    }

    /// As `make` makes it where it begins.
    pub fn begins_as(mut self, make: impl Fn() -> El + 'static) -> Self {
        self.begins = Some(Rc::new(make));
        self
    }

    /// With `node` in it, unless there is nothing in that.
    pub fn child(mut self, node: impl Into<Node>) -> Self {
        self.push(node);
        self
    }

    pub fn children<N: Into<Node>>(mut self, nodes: impl IntoIterator<Item = N>) -> Self {
        self.extend(nodes);
        self
    }

    pub fn extend<N: Into<Node>>(&mut self, nodes: impl IntoIterator<Item = N>) {
        for node in nodes {
            self.push(node);
        }
    }

    pub fn push(&mut self, node: impl Into<Node>) {
        match node.into() {
            Node::Around(around) if around.is_empty() => {}
            node => self.within.push(node),
        }
    }

    /// What a reply that ended came to begins with the first of its leaves (`Piece::answers`). Whether it has one.
    pub fn answers(&mut self) -> bool {
        self.within.first_mut().is_some_and(Node::answers)
    }

    /// All that is in it by now is of the work of a reply that runs (`Piece::folds`).
    pub fn folds(&mut self) {
        for node in &mut self.within {
            match node {
                Node::Around(around) => around.folds(),
                Node::Leaf(leaf) => leaf.folds = true,
            }
        }
    }

    /// Its pieces, one for each leaf. More stands in it above them where `above`, and below them where
    /// `below`.
    pub fn pieces(self, [above, below]: [bool; 2]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        if !self.is_empty() {
            self.lay([above, below], &mut Vec::new(), &mut pieces);
        }
        pieces
    }

    /// Adds its pieces, which stand within `levels`.
    fn lay(self, [above, below]: [bool; 2], levels: &mut Vec<Level>, pieces: &mut Vec<Piece>) {
        let other: Makes = Rc::new(|| el("div"));
        let signs: Vec<Makes> = self.within.iter().map(seen).collect();
        for (at, node) in self.within.into_iter().enumerate() {
            let before = at.checked_sub(1).map(|before| signs[before].clone());
            levels.push(Level {
                make: self.make.clone(),
                begins: self.begins.clone(),
                before: before.or_else(|| above.then(|| other.clone())),
                after: signs
                    .get(at + 1)
                    .cloned()
                    .or_else(|| below.then(|| other.clone())),
            });
            match node {
                Node::Around(around) => around.lay([false; 2], levels, pieces),
                Node::Leaf(leaf) => pieces.push(leaf.piece(levels)),
            }
            levels.pop();
        }
    }
}

impl Leaf {
    /// `piece` of another part of the window, which `holds` puts in the element that `make` makes.
    pub fn holding(
        piece: Piece,
        make: impl Fn() -> El + 'static,
        holds: impl Fn(El, AnyElement) -> El + 'static,
    ) -> Self {
        let draw = piece.draw.clone();
        let mut own = leaf(
            piece.key.clone(),
            piece.version,
            make,
            move |own, window, cx| {
                let held = draw(window, cx);
                holds(own, held)
            },
        );
        own.of = Some(piece);
        own
    }

    /// What it shows as text that can be chosen (`Piece::says`).
    pub fn says(mut self, says: impl Fn(&mut App) -> Vec<Said> + 'static) -> Self {
        self.says = Some(Rc::new(says));
        self
    }

    /// It shows more while the pointer rests on the message `id` (`Piece::shows_more`).
    pub fn shows_more(mut self, id: SharedString) -> Self {
        self.points = Some(id);
        self
    }

    /// It is words of the agent's (`Piece::words`), where `words`.
    pub fn words(mut self, words: bool) -> Self {
        self.words = words;
        self
    }

    /// It begins the text `name` (`Piece::begins`), where there is one.
    pub fn begins(mut self, name: Option<SharedString>) -> Self {
        self.text = name;
        self
    }

    /// What its reply came to begins with it (`Piece::answers`), where `answers`.
    pub fn answers(mut self, answers: bool) -> Self {
        self.answers = answers;
        self
    }

    /// It grows at its end by itself (`Piece::goes_on`), where `goes_on`.
    pub fn goes_on(mut self, goes_on: bool) -> Self {
        self.goes_on = goes_on;
        self
    }

    /// Its version tells all that it is drawn from (`Piece::told_whole`).
    pub fn told_whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// Its version tells what is open of it, and what its calls returned (`Piece::told_of_work`).
    pub fn told_of_work(mut self) -> Self {
        self.told_of_work = true;
        self
    }
}

impl Node {
    /// As `Around::answers`, for one of those in it.
    pub fn answers(&mut self) -> bool {
        match self {
            Self::Around(around) => around.answers(),
            Self::Leaf(leaf) => {
                leaf.answers = true;
                true
            }
        }
    }
}

impl From<Around> for Node {
    fn from(around: Around) -> Self {
        Self::Around(around)
    }
}

impl From<Leaf> for Node {
    fn from(leaf: Leaf) -> Self {
        Self::Leaf(Box::new(leaf))
    }
}

/// One of the elements around a piece.
#[derive(Clone)]
struct Level {
    make: Makes,
    begins: Option<Makes>,
    /// What stands in it right before what it holds here, and right after.
    before: Option<Makes>,
    after: Option<Makes>,
}

/// How many of the elements in one that is drawn elsewhere are told to the rules: those at its end,
/// where a page asks for the last of something.
const TOLD: usize = 4;

/// What the rules see of `node` as it is drawn elsewhere.
fn seen(node: &Node) -> Makes {
    match node {
        Node::Leaf(leaf) => leaf.make.clone(),
        Node::Around(around) => {
            let make = around.make.clone();
            let from = around.within.len().saturating_sub(TOLD);
            let within: Vec<Makes> = around.within[from..].iter().map(seen).collect();
            Rc::new(move || make().children(within.iter().map(|make| make())))
        }
    }
}

impl Leaf {
    fn piece(self, levels: &[Level]) -> Piece {
        let levels: Rc<[Level]> = levels.into();
        let (name, around, draw) = (self.key.clone(), levels.clone(), self.draw);
        let mut piece = Piece::new(self.key, self.version, move |window, cx| {
            let own = draw(window, cx);
            within(&around, own).key(name.clone()).into_any_element()
        });
        piece.says = match &self.of {
            Some(of) => of.says.clone(),
            None => self.says.map(Says::Texts),
        };
        if let Some(message) = self.points {
            piece = piece.shows_more(message);
        }
        // What it holds may be a page.
        piece.slides = self.of.as_ref().is_none_or(|of| of.slides);
        piece.words = self.words || self.of.as_ref().is_some_and(|of| of.words);
        piece.goes_on = self.goes_on;
        piece.told_of_work = self.told_of_work;
        (piece.text, piece.begins) = match (self.text, &self.of) {
            (None, Some(of)) => (of.text.clone(), of.begins),
            (text, _) => (text.clone(), text.is_some()),
        };
        (piece.answers, piece.folds) = (self.answers, self.folds);
        if self.whole || self.of.is_some() {
            piece.made = match &self.of {
                Some(of) => of.made(),
                None => made_of(("whole", self.version)),
            };
            piece.stands = Some(Rc::new(Stands {
                of: Box::new(move || within(&levels, el("div")).told()),
                known: OnceCell::new(),
            }));
        }
        piece
    }
}

/// `own` within the elements around it. Each has its own room, and what the sheet has stand before and
/// after its children, only where it begins and ends with this one, but for what runs along all of it
/// (`El::goes_on`).
fn within(levels: &[Level], own: El) -> El {
    let (mut above, mut below) = (false, false);
    levels.iter().rev().fold(own, |own, level| {
        let before = level.before.iter().map(|before| match above {
            // What it holds begins further up, and so does the room above that.
            true => before().seen(),
            false => before().above(),
        });
        let before: Vec<El> = before.collect();
        above |= level.before.is_some();
        below |= level.after.is_some();
        let make = level.begins.as_ref().filter(|_| !above);
        let around = make.unwrap_or(&level.make)().children(before).child(own);
        let around = around.children(level.after.iter().map(|after| after().seen()));
        around.goes_on(above, below)
    })
}
