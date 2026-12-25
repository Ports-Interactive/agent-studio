//! The chat (docs/MIGRATION-2.0.md, ticket 7): its toolbar, the messages of the chat the window shows,
//! the composer under them, and the side panel beside.
//!
//! The messages are one column of pieces (column/), each laid out alone and only while it is on
//! screen, so a reply of thousands of calls costs what is on screen of it. message.rs makes them of
//! a message: the user's own in its bubble (bubble.rs), those others sent (notes.rs) and replies
//! (reply.rs), to which every area hands the pieces of its part: its work (work), its questions and
//! plans (questions), the files it showed (viewers), its pages and screens (panels).
//!
//! The pieces of a message are made again once it changes (`Message::changes`), its work says so
//! (`work::generation`), or something in the column was pressed. An area whose pieces come and go
//! otherwise calls `changed`.
mod ahead;
mod answer;
pub mod column;
pub mod days;
mod find;
mod folders;
mod head;
mod instructions;
mod list;
#[cfg(test)]
pub mod measures;
mod message;
mod notes;
mod page;
pub mod parts;
mod recall;
mod seen_end;
mod started;
pub mod story;
mod strip;
mod structured;
mod switches;
#[cfg(test)]
mod tests;
mod toolbar;
mod welcome;

pub use answer::placed;
pub use story::agent_work;
#[cfg(test)]
pub use find::held as search_held;
pub use find::{Find, FindNext, FindPrevious, open as open_find};
pub use folders::{FolderAsk, ask_for_folder};
pub use instructions::show as show_instructions;
pub use list::{beside, follow};
pub use notes::open_chat;
pub use page::{Card, ChatPage};

use crate::{
    model::{Chat, HasModel, Message, Place},
    text::{Blocks, Passage, Said},
    ui::made_of,
};
use gpui_kit::{
    AnyElement, App, BorrowAppContext as _, Entity, Global, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window, div, px,
};
use recall::Recalls;
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};

/// Draws something afresh with every frame.
pub type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What a press does.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Tells the text of each element that draws some.
type Texts = Rc<dyn Fn(&mut App) -> Vec<Said>>;

/// What a piece shows as text.
#[derive(Clone)]
enum Says {
    Texts(Texts),
    /// It stands for the pieces of these, which nobody is to draw.
    Blocks(Blocks),
}

/// What a piece stands within: a number for it, worked out as it is first asked for.
struct Stands {
    of: Box<dyn Fn() -> u64>,
    known: OnceCell<u64>,
}

/// One piece of the chat's column.
#[derive(Clone)]
pub struct Piece {
    /// Its name, which no other piece of the chat has and which stays while it is the same thing.
    pub key: SharedString,
    /// What it was made of, by a number that changes with it: the chat measures and draws it again.
    pub version: u64,
    pub draw: Draw,
    /// Which of all the pieces ever made it is: one made again captures what it is drawn from anew,
    /// of which its version need not tell all (`told_whole`).
    made: u64,
    /// Words of an answer, which stand together with those before and after them.
    words: bool,
    /// What it stands within, worked out once it is drawn, and by which it is drawn again too.
    stands: Option<Rc<Stands>>,
    /// The room it asks for above and below (`margins`).
    margins: [f32; 2],
    /// How far below itself it may draw (`reaches`).
    reach: f32,
    says: Option<Says>,
    /// The message whose pointed reader sees more of it (`shows_more`).
    points: Option<SharedString>,
}

/// The message the pointer rests on, of the chat the window shows.
#[derive(Default)]
struct Pointed(Option<SharedString>);

impl Global for Pointed {}

/// Whether the pointer rests on the message `id`, on any of its pieces.
fn is_pointed(id: &str, cx: &App) -> bool {
    let pointed = cx.try_global::<Pointed>();
    pointed.is_some_and(|own| own.0.as_deref() == Some(id))
}

/// The pointer rests on the message `id` now, or on none: whether that is another than before.
fn point_at(id: Option<SharedString>, cx: &mut App) -> bool {
    let pointed = cx.default_global::<Pointed>();
    let moved = pointed.0 != id;
    pointed.0 = id;
    moved
}

impl Piece {
    pub fn new(
        key: impl Into<SharedString>,
        version: u64,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        thread_local!(static MADE: Cell<u64> = const { Cell::new(0) });
        Self {
            made: MADE.replace(MADE.get() + 1),
            stands: None,
            words: false,
            key: key.into(),
            version,
            draw: Rc::new(draw),
            margins: [0.; 2],
            reach: 0.,
            says: None,
            points: None,
        }
    }

    /// It shows more while the pointer rests on the message `id`, whichever of its pieces that is on.
    fn shows_more(mut self, id: SharedString) -> Self {
        self.points = Some(id);
        self
    }

    /// What it shows as text that can be chosen, one for each element that draws some, in the order
    /// they are read: who looks for words in the chat (find) asks this of the pieces out of sight
    /// too. A piece that says nothing here shows no such text.
    pub fn says(mut self, says: impl Fn(&mut App) -> Vec<Said> + 'static) -> Self {
        self.says = Some(Says::Texts(Rc::new(says)));
        self
    }

    /// A number for all it is drawn from beside entities.
    fn made(&self) -> u64 {
        match &self.stands {
            Some(stands) => made_of((self.made, *stands.known.get_or_init(&stands.of))),
            None => self.made,
        }
    }

    /// What stands for the pieces of `blocks` where a message is only gone through.
    fn passing(blocks: Blocks) -> Self {
        let mut piece = Self::new(blocks.name().clone(), 0, |_, _| div().into_any_element());
        piece.says = Some(Says::Blocks(blocks));
        piece.words()
    }

    /// What it says, unless that is nothing.
    fn passage(&self, cx: &mut App) -> Option<Passage> {
        match self.says.as_ref()? {
            Says::Blocks(blocks) => Some(Passage::Blocks(blocks.clone())),
            Says::Texts(says) => {
                let said = says(cx);
                (!said.is_empty()).then(|| Passage::Piece(self.key.clone(), said))
            }
        }
    }

    /// It is words of an answer.
    fn words(mut self) -> Self {
        self.words = true;
        self
    }

    /// Its key and its version tell all that it is drawn from beside entities, so that one made again
    /// stays as it was drawn while they are the same: the blocks of an answer that goes on being
    /// written, of which each word changes the last alone.
    pub fn told_whole(mut self) -> Self {
        self.made = made_of(("whole", self.version));
        self
    }

    /// It as `draw` draws it, in all else what it was.
    pub fn drawn_by(self, draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        let made = Self::new(self.key.clone(), self.version, draw);
        Self {
            made: made.made,
            draw: made.draw,
            ..self
        }
    }

    /// The room it asks for above and below itself, as a block's margins in CSS: between two pieces of
    /// a reply the larger of the two that meet counts, and not their sum.
    pub fn margins(mut self, above: f32, below: f32) -> Self {
        self.margins = [above, below];
        self
    }

    /// The room it asks for around itself, of which the pieces beside it share nothing: `above` and
    /// `below` in place of the first of its margins and the last.
    pub fn inset(self, above: f32, below: f32) -> Self {
        let [over, under] = self.margins;
        let draw = self.draw.clone();
        let margins = [
            if above > 0. { 0. } else { over },
            if below > 0. { 0. } else { under },
        ];
        let version = made_of((self.version, above.to_bits(), below.to_bits()));
        let mut piece = self.drawn_by(move |window, cx| {
            let drawn = draw(window, cx);
            let room = div().w_full().pt(px(above)).pb(px(below));
            room.child(drawn).into_any_element()
        });
        (piece.margins, piece.version) = (margins, version);
        piece
    }

    /// It may draw as far as `below` under itself, beside what follows, and is drawn for as long as that
    /// shows.
    fn reaches(mut self, below: f32) -> Self {
        self.reach = below;
        self
    }
}

/// The message whose pieces are made, and what of its chat they tell.
#[derive(Clone)]
pub struct Of {
    pub chat: Entity<Chat>,
    pub chat_id: SharedString,
    pub message: SharedString,
    /// It is the chat's last message.
    pub last: bool,
    /// A chat a workflow drives takes nothing from the user.
    pub read_only: bool,
}

impl Of {
    /// The message as it is now, or none once it has gone.
    pub fn read<'a>(&self, cx: &'a App) -> Option<&'a Message> {
        self.chat.read(cx).message(&self.message)
    }

    /// A name for a piece of it.
    pub fn key(&self, part: impl std::fmt::Display) -> SharedString {
        format!("{}/{part}", self.message).into()
    }
}

/// Has the pieces of the messages of `chat` on screen made again, for what they show has come or gone
/// though none of its messages changed: an answer reached its reply, a page was read.
pub fn changed(chat: &SharedString, cx: &mut App) {
    let recalls = Recalls::of(cx);
    recalls.update(cx, |recalls, cx| recalls.changed(chat, cx));
}

/// Whether the reader of the chat the window shows is at its end, where what a reply brings shows by
/// itself.
pub fn follows_end(cx: &App) -> bool {
    page::shown(cx).is_none_or(|page| page.read(cx).follows_end(cx))
}

/// Has `chat` show its end and follow it, where the window shows that: what it was has changed.
pub fn show_end(chat: &str, cx: &mut App) {
    if let Some(page) = page::shown(cx) {
        page.update(cx, |page, cx| page.show_end(chat, cx));
    }
}

/// Has `chat` open at its end the next time the window goes to it, as when an alert leads there.
pub fn forget_place(chat: &str, cx: &mut App) {
    let recalls = Recalls::of(cx);
    recalls.update(cx, |recalls, _| recalls.forget_place(chat));
}

/// Opens the toolbar's Agent picker, where another account takes the chat's next message.
pub fn pick_account(cx: &mut App) {
    if let Some(page) = page::shown(cx) {
        page.update(cx, |page, cx| page.pick_account(cx));
    }
}

/// Opens Connections, at the account of `connection` where one is named.
pub fn open_connections(connection: Option<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| {
        nav.highlighted = connection;
        nav.go(Place::Connections, cx);
    });
}

/// Shows the entry of the reply `of` that began last before `at`, in milliseconds into it.
fn go_to_moment(of: &Of, at: u64, cx: &mut App) {
    let list = page::shown(cx).and_then(|page| page.read(cx).messages.clone());
    if let Some(list) = list {
        list.update(cx, |list, cx| list.go_to_moment(of, at, cx));
    }
}

/// The chip of the pull request of the chat `row`, in its head.
fn pulls(_: &crate::model::Row, _: &mut App) -> Option<crate::kit::El> {
    None
}
