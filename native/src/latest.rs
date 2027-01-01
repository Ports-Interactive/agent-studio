//! What is known of something that changes elsewhere, such as a repository, a folder or a pull request. It shows at once as
//! it was read last, before this start of the app too. Nothing is decided and nothing done by that: what one acts on is how it
//! stands now, which only the answer to the last question says.

/// What was asked, of what: the one answer that counts is that to the last question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question(u64);

/// Whether what shows is all there is by now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    Done,
    /// It is being read, or is to be.
    On,
    /// It could not be read, or was not asked for since something changed it.
    Failed,
}

/// Something as it was read of `K`.
#[derive(Clone, Debug)]
pub struct Latest<T, K = ()> {
    shown: Option<T>,
    /// How many questions there were, and which of them what shows answered: none where it was known before all.
    questions: u64,
    answered: u64,
    /// How many there were as something changed it last: what answered one of those is of before that.
    changed: u64,
    /// One of them came to its end, be it with nothing.
    was_heard: bool,
    /// What the last question is of, until it is answered.
    asked: Option<K>,
}

impl<T, K> Default for Latest<T, K> {
    fn default() -> Self {
        Self::known(None)
    }
}

impl<T: Clone, K> Latest<T, K> {
    /// All that one sees of it, for whoever draws it only as that is another.
    pub fn seen(&self) -> (Option<T>, Reads, bool) {
        (self.shown.clone(), self.lists(), self.is_awaited())
    }

    /// The same where nothing says how far it is read: what shows, and whether nobody knows of it yet.
    pub fn stands(&self) -> (Option<T>, bool) {
        (self.shown.clone(), self.is_awaited())
    }
}

impl<T, K> Latest<T, K> {
    /// Known as `shown` before anything was asked.
    pub fn known(shown: Option<T>) -> Self {
        Self {
            shown,
            questions: 0,
            answered: 0,
            changed: 0,
            was_heard: false,
            asked: None,
        }
    }

    /// As it was read last, which is what one sees of it.
    pub fn shown(&self) -> Option<&T> {
        self.shown.as_ref()
    }

    /// Shows `known`, which was read before of what is asked of now.
    pub fn shows(&mut self, known: T) {
        self.shown = Some(known);
    }

    /// Shows nothing any more, before something else is asked for.
    pub fn forgets(&mut self) {
        self.is_old();
        self.shown = None;
    }

    /// The same to be changed, by whoever did something to it.
    pub fn shown_mut(&mut self) -> Option<&mut T> {
        self.shown.as_mut()
    }

    /// As it stands now, which is what one acts on. None before the last question was answered, and where that failed.
    pub fn now(&self) -> Option<&T> {
        let is_now = self.questions > 0 && self.answered == self.questions;
        self.shown.as_ref().filter(|_| is_now)
    }

    /// As it was read since this began and nothing is known to have changed it, though it may be asked again just now.
    pub fn read(&self) -> Option<&T> {
        let was_read = self.answered > self.changed;
        self.shown.as_ref().filter(|_| was_read)
    }

    /// As it stood when `question` was asked or later, whatever was asked since.
    pub fn since(&self, question: Question) -> Option<&T> {
        self.shown.as_ref().filter(|_| self.answered >= question.0)
    }

    /// Asks of `of` from now on. What was asked before is answered to nobody any more.
    pub fn asks(&mut self, of: K) -> Question {
        self.questions += 1;
        self.asked = Some(of);
        Question(self.questions)
    }

    /// What is being asked of, until that is answered.
    pub fn asked(&self) -> Option<&K> {
        self.asked.as_ref()
    }

    /// Whether anything was asked yet.
    pub fn was_asked(&self) -> bool {
        self.questions > 0
    }

    /// Whether nobody knows anything of it yet: the first question is still to be answered. One that came to nothing says
    /// that there is nothing to see.
    pub fn is_awaited(&self) -> bool {
        self.shown.is_none() && !self.was_heard
    }

    /// How far the last question is.
    pub fn reads(&self) -> Reads {
        match () {
            () if self.now().is_some() => Reads::Done,
            () if self.asked.is_some() || !self.was_asked() => Reads::On,
            () => Reads::Failed,
        }
    }

    /// The same for what is a list, which was whole as it was read a moment ago: asked for again just now, it still is.
    pub fn lists(&self) -> Reads {
        match self.read() {
            Some(_) => Reads::Done,
            None => self.reads(),
        }
    }

    /// Whether `question` is the last one.
    pub fn is_last(&self, question: Question) -> bool {
        self.questions == question.0
    }

    /// Takes the `answer` to `question`, or that there is none, for which what shows stays. Whether it was the last.
    pub fn answers(&mut self, question: Question, answer: Option<T>) -> bool {
        if !self.is_last(question) || self.asked.take().is_none() {
            return false;
        }
        self.was_heard = true;
        if let Some(answer) = answer {
            (self.shown, self.answered) = (Some(answer), question.0);
        }
        true
    }

    /// What shows is the answer to `question`, which came in parts.
    pub fn is_whole(&mut self, question: Question) {
        if self.is_last(question) {
            (self.answered, self.asked) = (question.0, None);
        }
    }

    /// It may be another by now: what shows stays, and nobody acts on it before it is asked again.
    pub fn is_old(&mut self) {
        self.questions += 1;
        (self.changed, self.asked) = (self.questions, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_known_shows_and_is_acted_on_by_nobody() {
        let mut own: Latest<&str> = Latest::known(Some("main"));
        assert_eq!((own.shown(), own.now()), (Some(&"main"), None));
        assert_eq!(own.read(), None);
        let first = own.asks(());
        assert_eq!((own.shown(), own.now()), (Some(&"main"), None));
        assert_eq!(own.reads(), Reads::On);
        assert!(own.answers(first, Some("next")));
        assert_eq!(own.reads(), Reads::Done);
        assert_eq!(
            (own.now(), own.since(first)),
            (Some(&"next"), Some(&"next"))
        );
        // It is asked again, and that fails: it shows, and is no more than what was known.
        let second = own.asks(());
        assert_eq!((own.now(), own.since(first)), (None, Some(&"next")));
        assert_eq!(own.read(), Some(&"next"));
        assert_eq!((own.reads(), own.lists()), (Reads::On, Reads::Done));
        assert!(own.answers(second, None));
        assert_eq!((own.shown(), own.now()), (Some(&"next"), None));
        assert_eq!((own.since(second), own.reads()), (None, Reads::Failed));
    }

    #[test]
    fn only_the_first_question_is_waited_for() {
        let mut own: Latest<&str> = Latest::default();
        assert!(own.is_awaited());
        let first = own.asks(());
        assert!(own.is_awaited());
        assert!(own.answers(first, None));
        assert!(!own.is_awaited());
        own.asks(());
        assert!(!own.is_awaited(), "it is known to be none");
        assert!(!Latest::<&str>::known(Some("main")).is_awaited());
    }

    #[test]
    fn only_the_last_question_is_answered() {
        let mut own: Latest<&str, &str> = Latest::default();
        let parent = own.asks("C:/Projects");
        let child = own.asks("C:/Projects/tools");
        assert_eq!(own.asked(), Some(&"C:/Projects/tools"));
        assert!(!own.answers(parent, Some("archive")));
        assert!(own.answers(child, Some("vim")));
        assert!(!own.answers(child, Some("vim again")), "once");
        assert_eq!((own.now(), own.asked()), (Some(&"vim"), None));
        // Something changed it since.
        own.is_old();
        assert_eq!((own.shown(), own.now()), (Some(&"vim"), None));
        let again = own.asks("C:/Projects/tools");
        assert_eq!(own.read(), None);
        assert!(own.answers(again, Some("emacs")));
        assert_eq!((own.read(), own.now()), (Some(&"emacs"), Some(&"emacs")));
    }
}
