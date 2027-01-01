//! The chat: its toolbar, the messages of the chat the window shows,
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
mod fallbacks;
mod find;
mod folders;
mod head;
mod in_sight;
mod instructions;
mod list;
#[cfg(test)]
pub mod measures;
mod message;
mod notes;
mod page;
pub mod parts;
pub(crate) mod recall;
mod seen_end;
mod start;
pub mod story;
mod strip;
mod structured;
mod switches;
#[cfg(test)]
mod tests;
mod whose;

pub use days::said_at;
pub use fallbacks::fallbacks;
#[cfg(test)]
pub use find::held as search_held;
pub use find::{FindNext, FindPrevious, open as open_find};
pub use folders::{FolderAsk, ask_for_folder, choose_place, computer_choice};
pub use head::ends_naming;
pub use in_sight::View;
pub use instructions::show as show_instructions;
pub use list::{beside, follow};
pub use notes::open_chat;
pub use page::ChatPage;
#[cfg(feature = "checks")]
pub use page::stands;
pub use story::{addressed, begins_with, path, told_from, writer};
pub use whose::{
    agent_menu, ends_agent, face, listed, name_of, on_page, open_agent, open_agent_menu, shown_of,
    works_for,
};

use crate::{
    model::{Chat, HasModel, Message, Place, Within},
    text::{Blocks, Passage, Said},
    ui::made_of,
};
use gpui_kit::{AnyElement, App, Entity, Global, IntoElement as _, SharedString, Window, div};
use list::MessageList;
use recall::Recalls;
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};

/// Draws something afresh with every frame.
pub type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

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
    says: Option<Says>,
    /// The message whose pointed reader sees more of it (`shows_more`).
    points: Option<SharedString>,
    /// Its version tells what is open of the work it shows, and what the calls of that returned
    /// (`work::generation_of`): it stays as it was drawn while others are opened, and as what others returned
    /// arrives, which comes one after another as a chat scrolls over much work.
    told_of_work: bool,
    /// It is moved as it was drawn while the chat scrolls (`slides`).
    slides: bool,
    /// It grows at its end by itself, which is what its reader has it open for (`goes_on`).
    goes_on: bool,
    /// The text it is of, and whether that begins with it (`begins`).
    text: Option<SharedString>,
    begins: bool,
    /// What a reply that ended came to begins with it (`answers`).
    answers: bool,
    /// It is of the work of a reply that runs, which folds as that ends, unless its reader is there.
    folds: bool,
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

/// Whether it rests on any.
fn is_any_pointed(cx: &App) -> bool {
    let pointed = cx.try_global::<Pointed>();
    pointed.is_some_and(|own| own.0.is_some())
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
            says: None,
            points: None,
            told_of_work: false,
            slides: false,
            goes_on: false,
            text: None,
            begins: false,
            answers: false,
            folds: false,
        }
    }

    /// Has it moved as it was drawn while the chat scrolls, and drawn anew once that comes to rest: nothing in
    /// it goes by where it lies meanwhile, as a page does that begins once it is on screen.
    pub fn slides(mut self) -> Self {
        self.slides = true;
        self
    }

    /// Whether it grows at its end by itself while it is open, as a command does that prints: opened at the end
    /// of a chat that follows that, the chat goes on with it.
    pub fn goes_on(mut self, goes_on: bool) -> Self {
        self.goes_on = goes_on;
        self
    }

    /// It begins the text `name`, which has that name among those of its message whatever pieces it comes to
    /// be shown as: the answer of a reply is a comment among its work until it is over.
    pub fn begins(mut self, name: SharedString) -> Self {
        (self.text, self.begins) = (Some(name), true);
        self
    }

    /// What a reply that ended came to begins with it. As the work of the reply gives way to that, a chat that
    /// follows its end shows it from here, for it is read from its beginning.
    pub fn answers(mut self) -> Self {
        self.answers = true;
        self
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

    /// The conversation it stands in, by which the window recalls what is open there and where its reader
    /// is: the chat's own, or that of its sub-agent whose message it is.
    pub fn page(&self, cx: &App) -> SharedString {
        self.chat.read(cx).id.clone()
    }

    /// Whose sub-agent said it, where its message is one's.
    pub fn within<'a>(&self, cx: &'a App) -> Option<&'a Within> {
        self.chat.read(cx).within.as_ref()
    }

    /// A name for a piece of it.
    pub fn key(&self, part: impl std::fmt::Display) -> SharedString {
        format!("{}/{part}", self.message).into()
    }
}

/// Whether `chat`, which is about to show, still waits for something near its end that takes another room than is kept for
/// it: what its last calls printed, or the rows of a table. Asks for it.
pub fn awaits(chat: &Entity<Chat>, view: View, cx: &mut App) -> bool {
    let (printed, tables) = (story::awaits(chat, cx), in_sight::awaits(chat, view, cx));
    printed || tables
}

/// Has the pieces of the messages of `chat` on screen made again, for what they show has come or gone by
/// itself though none of its messages changed: an answer reached its reply, a page was read. What its
/// reader opens is told by `recall::set_open` and `work`, since the chat stays where that is.
pub fn changed(chat: &SharedString, cx: &mut App) {
    let recalls = Recalls::of(cx);
    recalls.update(cx, |recalls, cx| recalls.changed(chat, cx));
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

/// Opens `chat` where its message `reply` begins, or at its end where that is gone.
pub fn open_at(chat: &SharedString, reply: Option<&SharedString>, cx: &mut App) {
    if let Some(reply) = reply {
        let recalls = Recalls::of(cx);
        recalls.update(cx, |recalls, cx| recalls.leads(chat, reply, cx));
    }
    crate::sidebar::open(chat, cx);
}

/// The message `chat` shows from as it is next opened, unless that is its end.
#[cfg(test)]
pub fn shows_from(chat: &str, cx: &mut App) -> Option<SharedString> {
    let place = Recalls::of(cx).read(cx).place(chat);
    place.map(|place| place.message)
}

/// Opens the menu of who answers, where another account takes the chat's next message.
pub fn pick_account(cx: &mut App) {
    crate::composer::pick_account(cx);
}

/// Opens the page of the accounts, at that of `connection` where one is named.
pub fn open_connections(connection: Option<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, _| nav.highlighted = connection);
    crate::frame::go_setting("accounts", cx);
}

/// The messages `of` is one of. Beside the page of a sub-agent stands what its chat did, to which the window goes
/// for that.
fn list_of(of: &Of, cx: &mut App) -> Option<Entity<MessageList>> {
    let page = page::shown(cx)?;
    let place = cx.model().nav.read(cx).place();
    let is_theirs = matches!(place, Place::Agent { chat, .. } if *chat == of.chat_id);
    if is_theirs && of.within(cx).is_none() {
        crate::sidebar::open(&of.chat_id, cx);
        page.update(cx, |page, cx| page.follow(cx));
    }
    page.read(cx).messages.clone()
}

/// Shows the entry of the reply `of` that began last before `at`, in milliseconds into it.
pub fn go_to_moment(of: &Of, at: u64, cx: &mut App) {
    if let Some(list) = list_of(of, cx) {
        list.update(cx, |list, cx| list.go_to_moment(of, at, cx));
    }
}

/// Shows the reply `of` from where it begins.
pub fn go_to_reply(of: &Of, cx: &mut App) {
    if let Some(list) = list_of(of, cx) {
        list.update(cx, |list, cx| list.go_to_reply(&of.message, cx));
    }
}

/// The chip of the pull request of the chat `row`, in its head.
fn pulls(row: &crate::model::Row, cx: &mut App) -> Option<crate::kit::El> {
    crate::panel::pulls::chip(row, cx)
}
