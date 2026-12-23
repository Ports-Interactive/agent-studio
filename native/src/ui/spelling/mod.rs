//! The spelling of what is written, as WebView2 checks it in a page's fields: a word none of the
//! languages the system is used in knows is underlined, and the field's menu offers what it may have
//! been meant to be. Windows has the dictionaries, and takes its time now and then: a thread of its own
//! asks it, each word once. Elsewhere 1.x's window checks nothing until its user turns that on.
#![cfg_attr(
    not(any(windows, test)),
    allow(dead_code, reason = "only Windows has dictionaries to ask")
)]
#[cfg(windows)]
mod system;
#[cfg(test)]
mod tests;

use futures::{
    StreamExt as _,
    channel::mpsc::{self, UnboundedReceiver, UnboundedSender},
};
use gpui_kit::{
    App, Entity, EntityId, Global, SharedString, Task,
    base::input::{InputBaseState, InputModeKind, SpellChecker},
};
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

/// What the dictionaries are asked.
enum Ask {
    Words(Vec<SharedString>),
    /// To take a word for a right one from now on.
    Learn(SharedString),
}

/// What they say of words: nothing of a right one, and of a wrong one what it may have been meant to
/// be, the likeliest first.
type Answer = Vec<(SharedString, Option<Vec<SharedString>>)>;

/// What is known of a word that was written.
enum Word {
    Asked,
    Right,
    Wrong(Vec<SharedString>),
}

type Book = Rc<RefCell<HashMap<SharedString, Word>>>;
/// Has one field look at its words again.
type Again = Rc<dyn Fn(&mut App)>;

/// The words of every field so far, and the fields that are checked.
struct Speller {
    book: Book,
    asks: UnboundedSender<Ask>,
    fields: HashMap<EntityId, Again>,
    _hears: Task<()>,
}

impl Global for Speller {}

/// Has fields checked from now on, where the system has dictionaries for that.
pub fn init(cx: &mut App) {
    #[cfg(windows)]
    {
        let (asked, answers) = install(cx);
        system::answer(asked, answers);
    }
    #[cfg(not(windows))]
    let _ = cx;
}

/// Checks fields by whatever hears what is asked, and answers it.
fn install(cx: &mut App) -> (UnboundedReceiver<Ask>, UnboundedSender<Answer>) {
    let (asks, asked) = mpsc::unbounded();
    let (answers, mut answered) = mpsc::unbounded();
    let hears = cx.spawn(async move |cx| {
        while let Some(answer) = answered.next().await {
            cx.update(|cx| take(answer, cx));
        }
    });
    cx.set_global(Speller {
        book: Book::default(),
        asks,
        fields: HashMap::new(),
        _hears: hears,
    });
    (asked, answers)
}

/// Notes what the dictionaries said, which the fields show where a word is wrong.
fn take(answer: Answer, cx: &mut App) {
    let mut book = cx.global::<Speller>().book.borrow_mut();
    let mut any = false;
    for (word, guesses) in answer {
        any |= guesses.is_some();
        book.insert(word, guesses.map_or(Word::Right, Word::Wrong));
    }
    drop(book);
    if any {
        look_again(cx);
    }
}

/// Has every field draw its words by what is known of them now.
fn look_again(cx: &mut App) {
    let fields = cx.global::<Speller>().fields.values();
    let fields: Vec<_> = fields.cloned().collect();
    for again in fields {
        again(cx);
    }
}

/// Has what is written in `field` checked, for as long as it is there.
pub fn checked<M: InputModeKind + 'static>(field: &Entity<InputBaseState<M>>, cx: &mut App) {
    let id = field.entity_id();
    let Some(speller) = cx.try_global::<Speller>() else {
        return;
    };
    if speller.fields.contains_key(&id) {
        return;
    }
    let checker: Rc<dyn SpellChecker> = Rc::new(Checker {
        book: speller.book.clone(),
        asks: speller.asks.clone(),
        seen: RefCell::default(),
    });
    let own = field.downgrade();
    let again: Again = Rc::new(move |cx| {
        let checker = checker.clone();
        // It looks at a text anew only where that changed, or where it is given a checker.
        let _ = own.update(cx, |field, cx| field.set_spell_checker(Some(checker), cx));
    });
    let fields = &mut cx.global_mut::<Speller>().fields;
    fields.insert(id, again.clone());
    cx.observe_release(field, move |_, cx| {
        cx.global_mut::<Speller>().fields.remove(&id);
    })
    .detach();
    again(cx);
}

/// What checks one field.
struct Checker {
    book: Book,
    asks: UnboundedSender<Ask>,
    seen: RefCell<Seen>,
}

impl SpellChecker for Checker {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        let mut seen = self.seen.borrow_mut();
        seen.follow(text);
        let mut book = self.book.borrow_mut();
        let (mut wrong, mut new) = (Vec::new(), Vec::new());
        seen.doubtful.retain(|place| {
            let word = &text[place.clone()];
            match book.get(word) {
                Some(Word::Right) => return false,
                Some(Word::Wrong(_)) => wrong.push(place.clone()),
                Some(Word::Asked) => {}
                None => {
                    let word = SharedString::from(word.to_owned());
                    book.insert(word.clone(), Word::Asked);
                    new.push(word);
                }
            }
            true
        });
        if !new.is_empty() {
            let _ = self.asks.unbounded_send(Ask::Words(new));
        }
        wrong
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        match self.book.borrow().get(word) {
            Some(Word::Wrong(guesses)) => guesses.clone(),
            _ => Vec::new(),
        }
    }

    fn learn(&self, word: &str, cx: &mut App) {
        let word = SharedString::from(word.to_owned());
        self.book.borrow_mut().insert(word.clone(), Word::Right);
        let _ = self.asks.unbounded_send(Ask::Learn(word));
        // It is right in every field, this one among them, which waits until it has said so.
        cx.defer(look_again);
    }
}

/// A field's text as it was looked at last.
#[derive(Default)]
struct Seen {
    text: String,
    /// Its words not known to be right, in order.
    doubtful: Vec<Range<usize>>,
}

impl Seen {
    /// Takes the text as it is now, and reads only the words around what changed.
    fn follow(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        let (old, new) = (self.text.as_bytes(), text.as_bytes());
        let alike = |pairs: &mut dyn Iterator<Item = (&u8, &u8)>| {
            pairs.take_while(|(one, other)| one == other).count()
        };
        let before = alike(&mut old.iter().zip(new));
        let after = alike(&mut old[before..].iter().rev().zip(new[before..].iter().rev()));
        // Words are read whole, and white space parts them.
        let before = &text[..text.floor_char_boundary(before)];
        let from = before
            .trim_end_matches(|letter: char| !letter.is_whitespace())
            .len();
        let after = &text[text.ceil_char_boundary(new.len() - after)..];
        let after = after.trim_start_matches(|letter: char| !letter.is_whitespace());
        let to = new.len() - after.len();
        let was = old.len() - after.len();

        let first = self.doubtful.partition_point(|word| word.end <= from);
        let next = self.doubtful.partition_point(|word| word.start < was);
        let moved = |at: usize| at - was + to;
        let read = words(&text[from..to]).into_iter();
        let read = read.map(|word| from + word.start..from + word.end);
        let read: Vec<_> = read.collect();
        for word in &mut self.doubtful[next..] {
            *word = moved(word.start)..moved(word.end);
        }
        drop(self.doubtful.splice(first..next, read));
        self.text.replace_range(from..was, &text[from..to]);
    }
}

/// The words of `text` a dictionary may know: not those of a path, an address, a command, a name in
/// code or a number.
fn words(text: &str) -> Vec<Range<usize>> {
    /// What stands before a name that is no word of a language.
    const NAMES: &str = "/\\@#$_<>`{}=~|";
    const JOINS: [char; 4] = ['-', '–', '—', '…'];
    let mut words = Vec::new();
    for chunk in text.split(char::is_whitespace) {
        let around = |letter: char| !letter.is_alphanumeric() && !NAMES.contains(letter);
        let own = chunk.trim_matches(around);
        let is_word = |letter: char| {
            letter.is_alphabetic() || "'’".contains(letter) || JOINS.contains(&letter)
        };
        if !own.chars().all(is_word) {
            continue;
        }
        for word in own
            .split(JOINS)
            .filter(|word| word.chars().nth(1).is_some())
        {
            let at = word.as_ptr() as usize - text.as_ptr() as usize;
            words.push(at..at + word.len());
        }
    }
    words
}
