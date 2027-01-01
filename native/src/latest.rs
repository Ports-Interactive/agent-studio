//! What is known of something that changes elsewhere, such as a repository, a folder or a pull request. There are two of it,
//! and only one of them acts.
//!
//! - **What shows** (`shown`, with `reads` for how far it is read) is there at once, as it was read last, before this start
//!   of the app too. It is there to be looked at and to be asked about.
//! - **What is so now** (`Now`) is the answer to a question, and nothing once that failed, once it is asked again, or once
//!   something changed it. Whatever is started, sent or merged, and whatever says that something is not there, takes a
//!   `Now`, which nobody but this file can make.
//!
//! Who starts something goes by the answer to a question of its own, which `answers` hands it.
use std::{
    ops::Deref,
    sync::atomic::{AtomicU64, Ordering},
};

/// What its computer answered, and nothing is known to have changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now<T>(T);

impl<T> Now<T> {
    /// What `of` finds in it, which is so as well.
    pub fn part<U>(&self, of: impl FnOnce(&T) -> Option<U>) -> Option<Now<U>> {
        of(&self.0).map(Now)
    }
}

impl<T> Deref for Now<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

/// What was asked. It is answered once, and to the one it was asked for.
#[derive(Debug)]
pub struct Question {
    of: u64,
    at: u64,
}

/// How far what shows is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    Done,
    /// It is being read, or is to be.
    On,
    /// It could not be read, or was not asked for since something changed it.
    Failed,
}

#[derive(Debug)]
pub struct Latest<T> {
    id: u64,
    shown: Option<T>,
    /// What shows is the answer to the last question.
    is_so: bool,
    /// How many questions there were, and how many as something changed it last: those are of before that.
    questions: u64,
    changed: u64,
    /// The last one is still to be answered.
    asks: bool,
    /// One of them came to its end, be it with nothing.
    was_heard: bool,
}

impl<T: Clone> Default for Latest<T> {
    fn default() -> Self {
        Self::known(None)
    }
}

impl<T: Clone> Latest<T> {
    /// Known as `shown` before anything was asked.
    pub fn known(shown: Option<T>) -> Self {
        static ALL: AtomicU64 = AtomicU64::new(0);
        Self {
            id: ALL.fetch_add(1, Ordering::Relaxed),
            shown,
            is_so: false,
            questions: 0,
            changed: 0,
            asks: false,
            was_heard: false,
        }
    }

    /// As it was read last, which is what one sees of it.
    pub fn shown(&self) -> Option<&T> {
        self.shown.as_ref()
    }

    /// How far that is read.
    pub fn reads(&self) -> Reads {
        match () {
            () if self.is_so => Reads::Done,
            () if self.asks || !self.was_asked() => Reads::On,
            () => Reads::Failed,
        }
    }

    /// Whether nobody knows anything of it yet: the first question is still to be answered. One that came to nothing says
    /// that there is nothing to see.
    pub fn is_awaited(&self) -> bool {
        self.shown.is_none() && !self.was_heard
    }

    /// All that one sees of it, for whoever draws it only as that is another.
    pub fn seen(&self) -> (Option<T>, Reads, bool) {
        (self.shown.clone(), self.reads(), self.is_awaited())
    }

    /// The same where nothing says how far it is read: what shows, and whether nobody knows of it yet.
    pub fn stands(&self) -> (Option<T>, bool) {
        (self.shown.clone(), self.is_awaited())
    }

    /// Shows `known`, which was read before of what is asked of now.
    pub fn shows(&mut self, known: T) {
        (self.shown, self.is_so) = (Some(known), false);
    }

    /// Shows nothing any more, before something else is asked for.
    pub fn forgets(&mut self) {
        self.is_old();
        self.shown = None;
    }

    /// Asks from now on. What was asked before is still answered to whoever asked it, and shows no more.
    pub fn asks(&mut self) -> Question {
        self.questions += 1;
        (self.asks, self.is_so) = (true, false);
        Question {
            of: self.id,
            at: self.questions,
        }
    }

    /// Whether something is asked that is still to be answered.
    pub fn is_asked(&self) -> bool {
        self.asks
    }

    /// Whether anything was asked yet.
    pub fn was_asked(&self) -> bool {
        self.questions > 0
    }

    /// Whether `question` is the last one, and nothing changed it since.
    pub fn is_last(&self, question: &Question) -> bool {
        self.holds(question) && question.at == self.questions
    }

    /// Whether `question` was asked of this, and nothing changed it since.
    fn holds(&self, question: &Question) -> bool {
        question.of == self.id && question.at > self.changed
    }

    /// Takes the `answer` to `question`, or that there is none, for which what shows stays. What is so by it is handed to
    /// whoever asked, also where another asked after them: nothing where something changed it since, for which they ask
    /// again.
    pub fn answers(&mut self, question: Question, answer: Option<T>) -> Option<Now<T>> {
        if !self.holds(&question) {
            return None;
        }
        if self.is_last(&question) {
            (self.asks, self.was_heard, self.is_so) = (false, true, answer.is_some());
            if answer.is_some() {
                self.shown.clone_from(&answer);
            }
        }
        answer.map(Now)
    }

    /// The answer to the last question, while it is so.
    pub fn now(&self) -> Option<Now<T>> {
        self.shown.clone().filter(|_| self.is_so).map(Now)
    }

    /// Something changed it, or may have: what shows stays, and nothing is so before it is asked again.
    pub fn is_old(&mut self) {
        self.changed = self.questions;
        (self.asks, self.is_so) = (false, false);
    }

    /// The same, where whoever did something to it knows what `change` that made to what shows.
    pub fn changes(&mut self, change: impl FnOnce(&mut T)) {
        self.is_old();
        self.shown.as_mut().map(change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is so now, as whoever acts on it has it.
    fn now<T: Copy>(own: &Latest<T>) -> Option<T> {
        own.now().map(|now| *now)
    }

    #[test]
    fn a_question_is_answered_to_its_owner_alone() {
        let (mut one, mut other) = (Latest::<i32>::default(), Latest::<i32>::default());
        let (asked, own) = (one.asks(), other.asks());
        assert_eq!(other.answers(asked, Some(1)), None);
        assert_eq!((other.shown(), now(&other)), (None, None));
        assert_eq!(other.answers(own, Some(2)).as_deref(), Some(&2));
        assert_eq!(now(&other), Some(2));
    }

    #[test]
    fn what_is_shown_is_not_so() {
        let mut own = Latest::<i32>::default();
        let asked = own.asks();
        own.answers(asked, Some(5));
        assert_eq!(now(&own), Some(5));
        own.shows(6);
        assert_eq!((own.shown(), now(&own)), (Some(&6), None));
    }

    #[test]
    fn what_was_known_shows_and_is_acted_on_by_nobody() {
        let mut own = Latest::known(Some("main"));
        assert_eq!((own.shown(), now(&own)), (Some(&"main"), None));
        let first = own.asks();
        assert_eq!((own.shown(), now(&own)), (Some(&"main"), None));
        assert_eq!(own.reads(), Reads::On);
        own.answers(first, Some("next"));
        assert_eq!((now(&own), own.reads()), (Some("next"), Reads::Done));
        // It is asked again, and that fails: it shows, and is no more than what was known.
        let second = own.asks();
        assert_eq!((now(&own), own.reads()), (None, Reads::On));
        assert_eq!(own.answers(second, None), None);
        assert_eq!((own.shown(), now(&own)), (Some(&"next"), None));
        assert_eq!(own.reads(), Reads::Failed);
    }

    #[test]
    fn only_the_first_question_is_waited_for() {
        let mut own = Latest::<&str>::default();
        assert!(own.is_awaited());
        let first = own.asks();
        assert!(own.is_awaited());
        own.answers(first, None);
        assert!(!own.is_awaited());
        own.asks();
        assert!(!own.is_awaited(), "it is known to be none");
        assert!(!Latest::known(Some("main")).is_awaited());
    }

    /// Two ask at the same time: each has its own answer, and what shows is what was asked last.
    #[test]
    fn only_the_last_question_shows() {
        let mut own = Latest::default();
        let (parent, child) = (own.asks(), own.asks());
        assert!(!own.is_last(&parent) && own.is_last(&child));
        assert_eq!(own.answers(parent, Some("archive")), Some(Now("archive")));
        assert_eq!((own.shown(), now(&own)), (None, None));
        assert!(own.is_asked());
        own.answers(child, Some("vim"));
        assert_eq!((now(&own), own.is_asked()), (Some("vim"), false));
    }

    #[test]
    fn what_was_asked_before_it_changed_is_so_for_nobody() {
        let mut own = Latest::default();
        let (one, other) = (own.asks(), own.asks());
        own.answers(one, Some(1));
        own.changes(|shown| *shown += 1);
        assert!(!own.is_last(&other));
        assert_eq!(own.answers(other, Some(1)), None);
        assert_eq!((own.shown(), now(&own)), (None, None));
        let again = own.asks();
        own.answers(again, Some(7));
        own.changes(|shown| *shown += 1);
        assert_eq!((own.shown(), now(&own)), (Some(&8), None));
        assert_eq!(own.reads(), Reads::Failed);
    }

    #[test]
    fn a_part_of_what_is_so_is_so() {
        let now = Now(vec![1, 2, 3]);
        assert_eq!(now.part(|all| all.last().copied()), Some(Now(3)));
        assert_eq!(now.part(|all| all.get(7).copied()), None);
    }
}
