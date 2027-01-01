//! What chats need of each other (`answer_goes` of chat_message): whether a message needs an answer and
//! where that goes, which questions between chats are open, and what a reply left of them as it ended.
//!
//! A question to a chat that replies has a number, by which what is written back says that it answers it
//! (`answers`): nothing else tells an answer from a note, or which of two questions it is for. It lives as
//! long as that reply. What came for a reply and outlives it is the app's to see to (`Broker::unread`,
//! started_chats/rest.rs): a question it left has its chat go on, as one written to it at rest does, and
//! what answers a question has the chat go on that asked it. So whoever asks is always answered, once, or
//! told why not.
use super::{Broker, Message, Sent, State};
use crate::started_chats::ASKED_THROUGH;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const TOOL: &str = "chat_message (Claude: mcp__agent_studio__chat_message)";

/// Where what a chat answers to a message of another chat's agent goes, as that agent says. By the place, since
/// agents that were asked for whom it is named the user where they needed it themselves to tell them.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    /// Back to the agent that writes, which needs an answer or work from that chat.
    Here,
    /// It stays in that chat for the user, who told the agent to write there.
    There,
    /// Nothing is needed of that chat: it is a note.
    Nowhere,
}

/// The reply that is to read a message, as whoever sends that found it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReadBy<'a> {
    /// Its run: whichever its chat has then reads it where none is named.
    pub run: &'a str,
    /// The message of that chat which it answers, where the chat has both.
    pub answers: &'a str,
}

/// A chat's message to another, as its agent has it sent.
#[derive(Clone, Copy, Debug)]
pub struct Letter<'a> {
    pub from: &'a str,
    /// The message of its own chat that its agent does so for, by which stands for whom that needs what it asks
    /// (`Asker` in started_chats/requests.rs). An empty name for none.
    pub needed_for: &'a str,
    pub to: &'a str,
    pub text: &'a str,
    pub reader: ReadBy<'a>,
    pub answer_goes: Option<Answer>,
    /// The number of the question of that chat's which it answers.
    pub answers: Option<u64>,
    /// The reply that reads it works for this writer, which hears what that brings anyway.
    pub comes_back: bool,
    /// What its message says of whoever writes it, where it has that chat go on (`marks_of` in
    /// started_chats/rest.rs): no more than its chat where there is nothing here.
    pub marks: &'a Value,
    /// Its agent writes it in Plan mode, which has no chat go on.
    pub plans: bool,
}

/// A question that an agent wrote to a chat while that replied here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The message that asked it, whose number it has, as it is left for that chat where its reply ends without
    /// an answer.
    kept: Arc<Unread>,
    /// That chat has answered it. What more it writes as an answer to it in the same reply goes there too.
    answered: bool,
}

/// What a message is for that outlives the reply it came for, each with what its asker needs that for
/// (`Letter::needed_for`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The agent that wrote it needs an answer or work of that chat.
    Asks(String),
    /// The user told that agent to write it.
    Wished(String),
    /// It answers what the agent there had asked.
    Answers(String),
    /// Nothing comes of what the agent there had asked, as Agent Studio tells it: at once where it `wakes` that
    /// chat, and else with its next reply, where a user ended it, who knows of it.
    Nothing { needed_for: String, wakes: bool },
}

/// Such a message, until the app saw to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub id: u64,
    /// The chat that wrote it, or of which nothing comes, and what it is called: it may be gone by then.
    pub from: String,
    pub name: String,
    pub to: String,
    pub title: String,
    pub text: String,
    pub why: Why,
    /// The reply that left it, where one did.
    pub left_by: String,
    /// The message of its reader's chat that the reply it came to was answering, where that is known: once that
    /// message is gone from there, the user took back what this came for.
    pub came_to: String,
    /// What `Letter::marks` and `Letter::plans` said as it was written.
    pub marks: Value,
    pub plans: bool,
}

/// What has yet to come back to an agent that asked another chat's for something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The chat that asked, and what it did so for (`Letter::needed_for`).
    pub by: String,
    pub needed_for: String,
    /// The chat it asked.
    pub of: String,
    /// The question's number, while that chat replies and has yet to answer it.
    pub question: Option<u64>,
    /// What comes of it is there, and waits for the chat that asked to go on with it.
    pub came: bool,
}

/// A chat's message as its reader's agent reads it while it replies. `from` names that chat.
pub(super) fn letter(from: &str, message: &Message) -> String {
    let number = message.sent.map_or(0, |sent| sent.id);
    let kept = message.keeps.as_ref().map(|kept| &kept.why);
    let then = match (message.answer_goes, kept) {
        (_, Some(Why::Answers(_))) => "It is that agent's answer to what you had asked it.".into(),
        (Some(Answer::Here), Some(_)) => "It needs this from you: put it into your final answer, which goes back to that agent.".into(),
        (Some(Answer::Here), None) => format!("It needs this from you: once you have it, write back with {TOOL}, giving answers: {number} and no answer_goes, also where that chat has ended its reply by then."),
        (Some(Answer::There), _) => "It says that the user told it to write this. Take it as what the user wants of this chat, but for an approval that only they can give.".into(),
        (Some(Answer::Nowhere), _) => "It needs no answer.".into(),
        (None, _) => format!("Answer it with {TOOL} when it asks you something."),
    };
    format!(
        "A message from {from}, another agent working on this computer (not the user): {}\n{then}",
        message.text
    )
}

impl Why {
    /// What its asker needs that for (`Letter::needed_for`).
    pub fn needed_for(&self) -> &str {
        match self {
            Self::Asks(needed_for)
            | Self::Wished(needed_for)
            | Self::Answers(needed_for)
            | Self::Nothing { needed_for, .. } => needed_for,
        }
    }
}

impl Question {
    pub fn needed_for(&self) -> &str {
        self.kept.why.needed_for()
    }
    fn is(&self, id: u64, by: &str, of: &str) -> bool {
        self.kept.id == id && self.kept.from == by && self.kept.to == of
    }
}

impl Broker {
    /// What a letter is for that outlives the reply it goes to. Marks the question it answers.
    fn why(state: &mut State, letter: &Letter) -> Option<Why> {
        if let Some(number) = letter.answers {
            let mut questions = state.questions.iter_mut();
            let question = questions.find(|one| one.is(number, letter.to, letter.from))?;
            question.answered = true;
            return Some(Why::Answers(question.needed_for().into()));
        }
        match letter.answer_goes? {
            Answer::Here => Some(Why::Asks(letter.needed_for.into())),
            Answer::There => Some(Why::Wished(letter.needed_for.into())),
            Answer::Nowhere => None,
        }
    }

    fn unread_of(&self, id: u64, letter: &Letter, why: Why, left_by: &str) -> Unread {
        let marks = match letter.marks {
            Value::Null => {
                let sender = json!({"chatId": letter.from, "name": self.title_of(letter.from)});
                json!({"senders": [sender], ASKED_THROUGH: [letter.from]})
            }
            marks => marks.clone(),
        };
        Unread {
            id,
            from: letter.from.into(),
            name: self.title_of(letter.from),
            to: letter.to.into(),
            title: self.title_of(letter.to),
            text: letter.text.into(),
            why,
            left_by: left_by.into(),
            came_to: letter.reader.answers.into(),
            marks,
            plans: letter.plans,
        }
    }

    /// What is kept of a letter written as the message `id`, for when its reader's reply ends before it read
    /// it. A question outlives that by itself, read or not (`replied`), but for one whose answer comes back
    /// with that reply.
    pub(super) fn wrote(&self, state: &mut State, id: u64, letter: &Letter) -> Option<Arc<Unread>> {
        let why = Self::why(state, letter)?;
        let is_question = matches!(why, Why::Asks(_)) && !letter.comes_back;
        let kept = Arc::new(self.unread_of(id, letter, why, ""));
        if is_question {
            let answered = false;
            state.questions.push(Question { kept, answered });
            return None;
        }
        Some(kept)
    }

    /// The reply `run` of `conversation` ended: what it was asked and left unanswered is kept for that chat.
    pub(super) fn left_unanswered(&self, state: &mut State, conversation: &str, run: &str) {
        let questions = std::mem::take(&mut state.questions);
        let (its, others): (Vec<Question>, Vec<Question>) = questions
            .into_iter()
            .partition(|question| question.kept.to == conversation);
        state.questions = others;
        for mut question in its.into_iter().filter(|question| !question.answered) {
            Arc::make_mut(&mut question.kept).left_by = run.into();
            state.unread.push(question.kept);
        }
    }

    /// Sends a chat that replies here a message that says what it needs (`message`): to the reply it is for,
    /// where that is named.
    pub fn write(&self, letter: Letter) -> Result<String, String> {
        self.sends(letter, false)
    }

    /// Keeps what a letter asks or brings for a chat that does not read it now: the reply `left_by` of it is
    /// ending, or runs on another computer.
    pub fn keeps(&self, letter: Letter, left_by: &str) {
        let mut state = self.lock();
        state.next += 1;
        let id = state.next;
        if let Some(why) = Self::why(&mut state, &letter) {
            let unread = self.unread_of(id, &letter, why, left_by);
            state.unread.push(Arc::new(unread));
        }
        drop(state);
        self.asks_the_app();
    }

    /// Tells the agent of the chat `asker` that nothing comes of what it had asked the chat `of`, by its id
    /// and title, for this message of its own.
    pub fn nothing_comes(
        &self,
        (asker, needed_for): (&str, &str),
        (of, title): (&str, &str),
        text: String,
        wakes: bool,
    ) {
        let mut state = self.lock();
        state.next += 1;
        let unread = Unread {
            id: state.next,
            from: of.into(),
            name: title.into(),
            to: asker.into(),
            title: self.title_of(asker),
            text,
            why: Why::Nothing {
                needed_for: needed_for.into(),
                wakes,
            },
            left_by: String::new(),
            came_to: String::new(),
            marks: Value::Null,
            plans: false,
        };
        state.unread.push(Arc::new(unread));
        drop(state);
        self.asks_the_app();
    }

    /// The question of the number `id` that the chat `by` asked the chat `of`, which replies.
    pub fn question(&self, id: u64, by: &str, of: &str) -> Option<Question> {
        let state = self.lock();
        let mut questions = state.questions.iter();
        questions.find(|one| one.is(id, by, of)).cloned()
    }

    /// The number of a question of the chat `by` that the chat `of` has yet to answer.
    pub fn waits_for_answer(&self, by: &str, of: &str) -> Option<u64> {
        let state = self.lock();
        let mut questions = state.questions.iter();
        let open = |one: &&Question| !one.answered && one.is(one.kept.id, by, of);
        questions.find(open).map(|one| one.kept.id)
    }

    /// What agents have asked of other chats' that has yet to come back to them, or to be asked.
    pub fn open(&self) -> Vec<Open> {
        let state = self.lock();
        let questions = state.questions.iter().filter(|one| !one.answered);
        let questions = questions.map(|one| Open {
            by: one.kept.from.clone(),
            needed_for: one.needed_for().into(),
            of: one.kept.to.clone(),
            question: Some(one.kept.id),
            came: false,
        });
        let mail = state.messages.iter().filter(|own| own.read_by.is_empty());
        let mail = mail.filter_map(|message| message.keeps.as_ref());
        let left = state.unread.iter().chain(mail).filter_map(|own| {
            let (by, of, came) = match &own.why {
                Why::Asks(_) => (&own.from, &own.to, false),
                Why::Answers(_) | Why::Nothing { wakes: true, .. } => (&own.to, &own.from, true),
                Why::Wished(_) | Why::Nothing { .. } => return None,
            };
            Some(Open {
                by: by.clone(),
                needed_for: own.why.needed_for().into(),
                of: of.clone(),
                question: None,
                came,
            })
        });
        questions.chain(left).collect()
    }

    /// The messages that outlived the replies they came for, each until `settled_unread`.
    pub fn unread(&self) -> Vec<Arc<Unread>> {
        self.lock().unread.clone()
    }

    /// What a chat is called, where it still has a title.
    fn title_of(&self, chat: &str) -> String {
        (self.titles)(chat).unwrap_or_default().trim().to_owned()
    }

    /// Hands such a message to this reply of its reader's chat, while that runs here, which reads it with its
    /// next tool call.
    pub fn reads_after_all(&self, unread: &Arc<Unread>, reader: ReadBy) -> bool {
        let mut state = self.lock();
        let runs = reads(&state, &unread.to, reader);
        if runs {
            again(&mut state, unread, reader);
        }
        drop(state);
        if runs {
            self.version.send_modify(|version| *version += 1);
        }
        runs
    }

    /// The app has seen to such a message.
    pub fn settled_unread(&self, id: u64) {
        self.lock().unread.retain(|one| one.id != id);
    }

    /// How the app hears that a question was asked, or that a reply left something of one.
    pub fn set_asked(&self, asked: Box<dyn Fn() + Send + Sync>) {
        let _ = self.asked.set(asked);
    }

    pub(super) fn asks_the_app(&self) {
        if let Some(asked) = self.asked.get() {
            asked();
        }
    }
}

/// Whether a message that the reply `run` ended without having read is seen to all the same: it is kept for
/// that, or a question, which is kept by itself (`left_unanswered`).
pub(super) fn outlives(state: &mut State, message: &Message, run: &str) -> bool {
    if let Some(kept) = &message.keeps {
        let mut kept = kept.clone();
        Arc::make_mut(&mut kept).left_by = run.into();
        state.unread.push(kept);
        return true;
    }
    message.answer_goes == Some(Answer::Here)
}

/// A reply of `chat` takes over the last of those `before` it: what came for what that one did is none of its
/// own, and is left as by a reply that ended before it read it. Whether anything was.
pub(super) fn leaves(state: &mut State, chat: &str, before: &[String]) -> bool {
    let is_followed = |run: &String| state.runs.values().any(|own| own.before.contains(run));
    let Some(run) = before.iter().find(|run| !is_followed(run)) else {
        return false;
    };
    let is_its = |own: &Message| {
        own.to == chat && own.agent.is_none() && own.keeps.is_some() && own.read_by.is_empty()
    };
    let messages = std::mem::take(&mut state.messages).into_iter();
    let (its, others): (Vec<Message>, Vec<Message>) = messages.partition(is_its);
    state.messages = others;
    for message in &its {
        outlives(state, message, run);
    }
    !its.is_empty()
}

/// Whether the reply that is to read something runs in that chat, and none has taken it over.
pub(super) fn reads(state: &State, chat: &str, reader: ReadBy) -> bool {
    if reader.run.is_empty() {
        return super::notices::replies(state, chat);
    }
    let its = state.runs.get(reader.run);
    let mut runs = state.runs.values();
    its.is_some_and(|its| its.conversation == chat)
        && !runs.any(|other| other.before.iter().any(|run| run == reader.run))
}

/// Puts such a message among those that wait for its reader's reply, with the question it asks.
fn again(state: &mut State, unread: &Arc<Unread>, reader: ReadBy) {
    state.unread.retain(|one| one.id != unread.id);
    let mut unread = unread.clone();
    Arc::make_mut(&mut unread).came_to = reader.answers.into();
    let mut message = Message::notice(&unread.to, unread.text.clone());
    if !matches!(unread.why, Why::Nothing { .. }) {
        message.from = Some(unread.from.clone());
        message.sent = Some(Sent {
            id: unread.id,
            at: super::epoch_ms(),
        });
    }
    match &unread.why {
        Why::Asks(_) => {
            message.answer_goes = Some(Answer::Here);
            let (kept, answered) = (unread, false);
            state.questions.push(Question { kept, answered });
        }
        Why::Wished(_) => {
            message.answer_goes = Some(Answer::There);
            message.keeps = Some(unread);
        }
        Why::Answers(_) | Why::Nothing { .. } => message.keeps = Some(unread),
    }
    state.messages.push(message);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replying(chats: &[&str]) -> std::sync::Arc<Broker> {
        let titles = |chat: &str| Some(format!("The {chat}"));
        let broker = Broker::new(Box::new(|_| {}), Box::new(titles), Box::new(Vec::new), None);
        for chat in chats {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        broker
    }
    fn sends(broker: &Broker, letter: Letter) {
        let needed_for = format!("asks-{}", letter.from);
        broker
            .write(Letter {
                needed_for: &needed_for,
                ..letter
            })
            .unwrap();
    }
    fn plain<'a>(from: &'a str, to: &'a str, text: &'a str) -> Letter<'a> {
        Letter {
            from,
            needed_for: "",
            to,
            text,
            reader: ReadBy::default(),
            answer_goes: None,
            answers: None,
            comes_back: false,
            marks: &Value::Null,
            plans: false,
        }
    }
    fn write(broker: &Broker, from: &str, to: &str, text: &str, answer_goes: Option<Answer>) {
        sends(
            broker,
            Letter {
                answer_goes,
                ..plain(from, to, text)
            },
        );
    }
    fn answer(broker: &Broker, from: &str, to: &str, text: &str, question: u64) {
        sends(
            broker,
            Letter {
                answers: Some(question),
                ..plain(from, to, text)
            },
        );
    }
    /// The number of the question a chat reads last.
    fn number(read: &str) -> u64 {
        let at = read.rfind("answers: ").expect("it asks something") + "answers: ".len();
        let digits: String = read[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().unwrap()
    }
    fn open(broker: &Broker) -> Vec<(String, String)> {
        let open = broker.open().into_iter();
        open.map(|open| (open.by, open.of)).collect()
    }
    fn left(broker: &Broker) -> Vec<(String, Why)> {
        let left = broker.unread().into_iter();
        left.map(|unread| (unread.text.clone(), unread.why.clone()))
            .collect()
    }

    #[test]
    fn a_message_tells_its_reader_who_needs_an_answer() {
        for (answer_goes, ends) in [
            (None, "when it asks you something."),
            (
                Some(Answer::Here),
                ", also where that chat has ended its reply by then.",
            ),
            (
                Some(Answer::There),
                "but for an approval that only they can give.",
            ),
            (Some(Answer::Nowhere), "It needs no answer."),
        ] {
            let broker = replying(&["one", "two"]);
            write(&broker, "one", "two", "Main moved.", answer_goes);
            let read = broker.deliver("two").unwrap();
            assert!(
                read.starts_with("A message from the chat \"The one\" (id one), another agent working on this computer (not the user): Main moved.\n")
                    && read.ends_with(ends),
                "{read}"
            );
        }
    }

    #[test]
    fn only_what_names_a_question_answers_it() {
        let broker = replying(&["one", "two"]);
        write(&broker, "one", "two", "Did it fail?", Some(Answer::Here));
        let first = number(&broker.deliver("two").unwrap());
        write(&broker, "one", "two", "And the icon?", Some(Answer::Here));
        let second = number(&broker.deliver("two").unwrap());
        assert_eq!(open(&broker).len(), 2);
        // Neither a note nor what is asked back, wished or handed over answers one.
        for goes in [None, Some(Answer::Nowhere), Some(Answer::There)] {
            write(&broker, "two", "one", "Main moved.", goes);
        }
        broker.reserve("run-two", "two", "Benchmark", None);
        broker
            .message("two", "one", "Hand over, please.", true)
            .unwrap();
        assert_eq!(open(&broker).len(), 2);
        let _ = broker.deliver("one");
        // Each is answered by itself, and only by the chat that was asked.
        assert!(broker.question(first, "two", "one").is_none());
        assert_eq!(broker.waits_for_answer("one", "two"), Some(first));
        answer(&broker, "two", "one", "Yes.", first);
        assert_eq!(broker.waits_for_answer("one", "two"), Some(second));
        let read = broker.deliver("one").unwrap();
        assert!(
            read.ends_with("Yes.\nIt is that agent's answer to what you had asked it."),
            "{read}"
        );
        // What more it says of that goes there as well while its reply runs.
        let question = broker.question(first, "one", "two").unwrap();
        assert_eq!(question.needed_for(), "asks-one");
        broker.run_ended("run-two");
        assert!(broker.question(first, "one", "two").is_none());
        let asks = Why::Asks("asks-one".into());
        assert_eq!(left(&broker), [("And the icon?".into(), asks)]);
        // The reply that left it is known, by which its chat tells how that ended, and so is who asked.
        let unread = broker.unread().remove(0);
        assert_eq!(unread.left_by, "run-two");
        assert_eq!(unread.marks["senders"][0]["name"], "The one");
    }

    #[test]
    fn a_question_whose_answer_comes_back_with_the_reply_that_reads_it_needs_no_other() {
        let broker = replying(&["one", "two"]);
        let asks = |text| Letter {
            answer_goes: Some(Answer::Here),
            comes_back: true,
            ..plain("one", "two", text)
        };
        sends(&broker, asks("And on 2.0?"));
        assert_eq!(open(&broker).len(), 1);
        let read = broker.deliver("two").unwrap();
        assert!(
            read.ends_with("put it into your final answer, which goes back to that agent."),
            "{read}"
        );
        assert!(open(&broker).is_empty() && broker.waits_for_answer("one", "two").is_none());
        // One it never read is left for its chat all the same.
        sends(&broker, asks("Unread."));
        broker.run_ended("run-two");
        let asks = Why::Asks("asks-one".into());
        assert_eq!(left(&broker), [("Unread.".into(), asks)]);
    }

    #[test]
    fn that_nothing_comes_waits_for_its_reader_as_an_answer_does() {
        let broker = replying(&["one"]);
        let nothing_comes = |text: &str, wakes: bool| {
            broker.nothing_comes(("one", "asks"), ("two", "The two"), text.into(), wakes);
        };
        nothing_comes("It failed.", true);
        nothing_comes("It was deleted.", false);
        // One waits for the first, and not for what its user ended.
        assert_eq!(open(&broker), [("one".into(), "two".into())]);
        for unread in broker.unread() {
            assert!(broker.reads_after_all(&unread, ReadBy::default()));
        }
        broker.run_ended("run-one");
        let texts: Vec<String> = left(&broker).into_iter().map(|(text, _)| text).collect();
        assert_eq!(texts, ["It failed.", "It was deleted."], "it read neither");
        broker.run_started("run-later", "one");
        for unread in broker.unread() {
            broker.reads_after_all(&unread, ReadBy::default());
        }
        let read = broker.deliver("one").unwrap();
        assert_eq!(
            read,
            "Agent Studio: It failed.\n\nAgent Studio: It was deleted."
        );
        broker.run_ended("run-later");
        assert!(broker.unread().is_empty() && open(&broker).is_empty());
    }

    #[test]
    fn a_question_nobody_answered_is_left_for_the_chat_as_its_reply_ends() {
        let broker = replying(&["one", "two"]);
        let told = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = told.clone();
        broker.set_asked(Box::new(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        write(&broker, "one", "two", "Read.", Some(Answer::Here));
        broker.deliver("two").unwrap();
        write(&broker, "one", "two", "Unread.", Some(Answer::Here));
        assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 2);
        broker.run_ended("run-two");
        assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 3);
        let asks = |text: &str| (text.to_owned(), Why::Asks("asks-one".into()));
        assert_eq!(left(&broker), [asks("Read."), asks("Unread.")]);
        assert_eq!(broker.unread()[0].name, "The one");
        assert_eq!(open(&broker).len(), 2, "both still wait for their answers");
        // It replies again before the app looks, and reads both.
        broker.run_started("run-again", "two");
        for unread in broker.unread() {
            assert!(broker.reads_after_all(&unread, ReadBy::default()));
        }
        let read = broker.deliver("two").unwrap();
        assert!(read.contains("Read.") && read.contains("Unread."), "{read}");
        let last = number(&read);
        answer(&broker, "two", "one", "Unread it was.", last);
        assert_eq!(open(&broker).len(), 2, "nor has it read this one yet");
        assert!(broker.unread().is_empty());
        // Its sender hears of none that it was not read, since each is seen to.
        assert!(broker.deliver("one").unwrap().contains("Unread it was."));
        assert!(broker.deliver("one").is_none());
        assert_eq!(open(&broker).len(), 1);
    }

    #[test]
    fn what_answers_a_chat_or_its_user_wished_outlives_the_reply_that_never_read_it() {
        let broker = replying(&["one", "two"]);
        write(&broker, "one", "two", "Did it fail?", Some(Answer::Here));
        let question = number(&broker.deliver("two").unwrap());
        answer(&broker, "two", "one", "Yes.", question);
        write(&broker, "two", "one", "Go on.", Some(Answer::There));
        broker.run_ended("run-two");
        broker.run_ended("run-one");
        let answers = ("Yes.".to_owned(), Why::Answers("asks-one".into()));
        let wished = ("Go on.".to_owned(), Why::Wished("asks-two".into()));
        assert_eq!(left(&broker), [answers, wished]);
        // Its next reply reads it, also where one never came to that.
        for text in ["Twice.", "Thrice."] {
            broker.nothing_comes(("one", "asks-one"), ("two", ""), text.into(), true);
        }
        for run in ["run-later", "run-last"] {
            broker.run_started(run, "one");
            for unread in broker.unread() {
                assert!(broker.reads_after_all(&unread, ReadBy::default()));
            }
            assert!(broker.unread().is_empty());
            if run == "run-later" {
                broker.run_ended(run);
                assert_eq!(left(&broker).len(), 4, "each has a number of its own");
            }
        }
        let read = broker.deliver("one").unwrap();
        assert!(
            read.contains("Yes.\nIt is that agent's answer to what you had asked it.")
                && read.contains("Twice.")
                && read.contains("Thrice."),
            "{read}"
        );
    }

    #[test]
    fn only_the_reply_that_a_message_is_for_reads_it() {
        let broker = replying(&["one", "two"]);
        let to = |run| ReadBy { run, answers: "u" };
        let asks = |run| Letter {
            answer_goes: Some(Answer::There),
            reader: to(run),
            ..plain("one", "two", "Go on.")
        };
        // Another began since it was looked for, which may work for somebody else.
        broker.run_ended("run-two");
        broker.run_started("run-next", "two");
        assert!(broker.write(asks("run-two")).is_err());
        assert!(broker.deliver("two").is_none());
        broker.keeps(asks("run-two"), "run-two");
        let unread = broker.unread().remove(0);
        assert_eq!((&*unread.left_by, &*unread.came_to), ("run-two", "u"));
        assert!(
            !broker.reads_after_all(&unread, to("run-one")),
            "it is another chat's"
        );
        assert!(!broker.reads_after_all(&unread, to("run-two")));
        assert_eq!(broker.unread().len(), 1);
        let next = ReadBy {
            run: "run-next",
            answers: "v",
        };
        assert!(broker.reads_after_all(&unread, next));
        assert!(broker.unread().is_empty());
        broker.run_ended("run-next");
        let unread = broker.unread().remove(0);
        assert_eq!((&*unread.left_by, &*unread.came_to), ("run-next", "v"));
    }

    #[test]
    fn what_came_for_a_reply_that_another_takes_over_is_none_of_that_one_s() {
        let broker = replying(&["one", "two"]);
        write(&broker, "one", "two", "Did it fail?", Some(Answer::Here));
        let question = number(&broker.deliver("two").unwrap());
        write(&broker, "two", "one", "Main moved.", Some(Answer::Nowhere));
        answer(&broker, "two", "one", "Yes, privately.", question);
        // Its user's next message goes on in the process of that reply, which only waited.
        broker.run_started("run-next", "one");
        let read = broker.deliver("one").unwrap();
        assert!(
            read.contains("Main moved.") && !read.contains("privately"),
            "{read}"
        );
        let left = broker.unread().remove(0);
        assert_eq!(
            (&*left.text, &*left.left_by),
            ("Yes, privately.", "run-one")
        );
        // Nor is anything written to the one that was taken over, which is yet to end.
        let to = ReadBy {
            run: "run-one",
            answers: "u",
        };
        let late = Letter {
            reader: to,
            ..plain("two", "one", "Late.")
        };
        assert!(broker.write(late).is_err());
        assert!(!broker.reads_after_all(&left, to));
        broker.run_ended("run-one");
        assert_eq!(broker.unread().len(), 1);
    }

    #[test]
    fn a_note_goes_with_the_reply_that_never_read_it() {
        let broker = replying(&["one", "two"]);
        write(&broker, "one", "two", "a", None);
        write(&broker, "one", "two", "b", Some(Answer::Nowhere));
        broker.run_ended("run-two");
        assert!(broker.unread().is_empty());
        let told = broker.deliver("one").unwrap();
        assert_eq!(told.matches("was not read").count(), 2, "{told}");
    }
}
