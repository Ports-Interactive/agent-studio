//! What is found in a chat: its text as its messages last had it, and where in that the words stand.
//! Looking through it needs nothing of the window, and goes on away from its thread.
use crate::text::{Hit, Passage, Said, Sought};
use gpui_kit::SharedString;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

/// The text of a message, by the names of the pieces that show some.
pub type Rows = Arc<[Passage]>;

/// A piece that has some of the words.
struct Row {
    key: SharedString,
    /// Which of the pieces of its message it is, among those with text.
    nth: usize,
    /// In the order they are read.
    hits: Vec<Hit>,
}

/// How much text is looked through before what was found shows: about a millisecond's worth.
const AT_ONCE: usize = 1024 * 1024;

fn hits(sought: &Sought, said: &[Said]) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (text, said) in said.iter().enumerate() {
        for (run, words) in said.runs().enumerate() {
            hits.extend(sought.within(words).into_iter().map(|within| Hit {
                text,
                run,
                from: within.start,
                to: within.end,
            }));
        }
    }
    hits
}

fn look_through(sought: &Sought, rows: &Rows) -> Vec<Row> {
    let (mut found, mut before) = (Vec::new(), 0);
    for passage in rows.iter() {
        for number in 0..passage.count() {
            let hits = hits(sought, passage.said(number));
            if !hits.is_empty() {
                found.push(Row {
                    key: passage.name(number),
                    nth: before + number,
                    hits,
                });
            }
        }
        before += passage.count();
    }
    found
}

/// What a message has of some words: the pieces with any of them, in the order they are read.
struct Has {
    sought: Arc<Sought>,
    rows: Vec<Row>,
    /// Which of the pieces each is, by its name.
    named: HashMap<SharedString, usize>,
    count: usize,
}

impl Has {
    fn new(sought: Arc<Sought>, said: &Rows) -> Self {
        let rows = look_through(&sought, said);
        let named = rows.iter().enumerate();
        Self {
            named: named.map(|(at, row)| (row.key.clone(), at)).collect(),
            count: rows.iter().map(|row| row.hits.len()).sum(),
            sought,
            rows,
        }
    }
}

/// What nobody asks for any more. A long chat's takes its time to free.
#[derive(Default)]
struct Gone {
    rows: Vec<Rows>,
    has: Vec<Has>,
}

/// Some messages to look through, for whatever thread does.
pub struct Look {
    sought: Arc<Sought>,
    messages: Vec<(SharedString, Rows)>,
    gone: Gone,
}

/// What came of that.
pub struct Looked(Vec<(SharedString, Rows, Has)>);

impl Look {
    pub fn run(self) -> Looked {
        drop(self.gone);
        let sought = self.sought;
        let messages = self.messages.into_iter().map(|(id, rows)| {
            let has = Has::new(sought.clone(), &rows);
            (id, rows, has)
        });
        Looked(messages.collect())
    }
}

/// A message, as far as it was gone through.
#[derive(Default)]
struct Message {
    rows: Rows,
    /// What it has of the words that were looked for in it last.
    has: Option<Has>,
}

/// Words in a chat: in which message and which piece of it, and where there.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub message: SharedString,
    pub row: SharedString,
    pub hit: Hit,
}

/// Which way to go from one of the words to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    On,
    Back,
}

/// A step from a place in the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// To the first of the words from there on, one that begins there among them.
    First,
    /// To the next of them, or the one before.
    Next(Way),
}

/// Where that leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Goes {
    To(Spot),
    /// The words are nowhere in the chat.
    Nowhere,
    /// A message on the way was not looked through yet.
    Later,
}

/// The words looked for in a chat, and what is known of them.
#[derive(Default)]
pub struct Search {
    sought: Option<Arc<Sought>>,
    /// The chat's messages in their order.
    order: Vec<SharedString>,
    messages: HashMap<SharedString, Message>,
    /// Those whose text is known and was not looked through for these words.
    left: VecDeque<SharedString>,
    gone: Gone,
}

impl Search {
    pub fn sought(&self) -> Option<&Arc<Sought>> {
        self.sought.as_ref()
    }

    /// The words marked in the piece `row` of a message.
    pub fn marked(&self, message: &str, row: &str) -> Option<&Arc<Sought>> {
        let has = self.messages.get(message)?.has.as_ref()?;
        has.named.contains_key(row).then_some(&has.sought)
    }

    /// Looks for other words, in the message `from` first. What was found before shows until each
    /// message was looked through anew.
    pub fn look_for(&mut self, sought: Option<Sought>, from: Option<&str>) {
        self.sought = sought.map(Arc::new);
        self.left.clear();
        if self.sought.is_none() {
            let messages = self.messages.values_mut();
            self.gone
                .has
                .extend(messages.filter_map(|own| own.has.take()));
            return;
        }
        let first = from.and_then(|id| self.order.iter().position(|own| own == id));
        let (before, on) = self.order.split_at(first.unwrap_or(0));
        let known = |id: &&SharedString| self.messages.contains_key(*id);
        self.left = on.iter().chain(before).filter(known).cloned().collect();
    }

    /// Takes which messages the chat has now.
    pub fn follow(&mut self, order: Vec<SharedString>) {
        if self.order == order {
            return;
        }
        let gone: Vec<SharedString> = {
            let stays: std::collections::HashSet<&SharedString> = order.iter().collect();
            let known = self.messages.keys();
            known.filter(|id| !stays.contains(id)).cloned().collect()
        };
        for id in gone {
            self.messages.remove(&id);
        }
        self.order = order;
    }

    /// Takes the text of a message as it is now.
    pub fn take(&mut self, id: &SharedString, rows: Rows) {
        let message = self.messages.entry(id.clone()).or_default();
        let before = std::mem::replace(&mut message.rows, rows);
        self.gone.rows.push(before);
        if self.sought.is_some() && !self.left.contains(id) {
            self.left.push_back(id.clone());
        }
    }

    /// The next messages to look through, if any are left.
    pub fn next(&mut self) -> Option<Look> {
        let sought = self.sought.clone()?;
        let (mut messages, mut size) = (Vec::new(), 0);
        while size < AT_ONCE {
            let Some(id) = self.left.pop_front() else {
                break;
            };
            let Some(message) = self.messages.get(&id) else {
                continue;
            };
            size += message.rows.iter().map(Passage::size).sum::<usize>();
            messages.push((id, message.rows.clone()));
        }
        (!messages.is_empty()).then(|| Look {
            sought,
            messages,
            gone: std::mem::take(&mut self.gone),
        })
    }

    /// Takes what was found, but for other words than are looked for by now, and in messages that
    /// changed meanwhile.
    pub fn found(&mut self, looked: Looked) {
        let Some(sought) = self.sought.clone() else {
            return;
        };
        for (id, rows, has) in looked.0 {
            let message = self.messages.get_mut(&id);
            let is_asked = |own: &&mut Message| {
                Arc::ptr_eq(&own.rows, &rows) && Arc::ptr_eq(&has.sought, &sought)
            };
            let before = match message.filter(is_asked) {
                Some(message) => message.has.replace(has),
                None => Some(has),
            };
            self.gone.has.extend(before);
        }
    }

    /// What a message has of the words, or none where it was not looked through for them yet.
    fn has(&self, id: &str) -> Option<&Has> {
        let has = self.messages.get(id)?.has.as_ref()?;
        let sought = self.sought.as_ref()?;
        Arc::ptr_eq(sought, &has.sought).then_some(has)
    }

    /// The words in a message, in the order they are read.
    fn hits(&self, id: &str) -> impl DoubleEndedIterator<Item = (&Row, &Hit)> {
        let rows = self.has(id).map(|has| has.rows.iter()).unwrap_or_default();
        rows.flat_map(|row| row.hits.iter().map(move |hit| (row, hit)))
    }

    /// Where a spot stands in its message: its piece among those with text, and its place there.
    fn place<'a>(&self, spot: &'a Spot) -> (usize, &'a Hit) {
        let mut before = 0;
        let message = self.messages.get(&spot.message);
        for passage in message.iter().flat_map(|own| own.rows.iter()) {
            if let Some(number) = passage.number(&spot.row) {
                return (before + number, &spot.hit);
            }
            before += passage.count();
        }
        (0, &spot.hit)
    }

    /// How many were found up to `at`, itself among them, and in all.
    pub fn count(&self, at: Option<&Spot>) -> (usize, usize) {
        let (mut before, mut all) = (None, 0);
        for id in &self.order {
            if let Some(at) = at.filter(|at| at.message == *id) {
                let place = self.place(at);
                let is_past = |(row, hit): &(&Row, &Hit)| (row.nth, *hit) <= place;
                before = Some(all + self.hits(id).take_while(is_past).count());
            }
            all += self.has(id).map_or(0, |has| has.count);
        }
        (before.unwrap_or(0), all)
    }

    /// Where a step from `from` leads. Past the chat's end it goes on from its other one.
    pub fn go(&self, from: &Spot, step: Step) -> Goes {
        let count = self.order.len();
        let Some(first) = self.order.iter().position(|id| *id == from.message) else {
            return match self.order.is_empty() {
                true => Goes::Later,
                false => Goes::Nowhere,
            };
        };
        let (nth, place) = self.place(from);
        let is_on = |row: &Row, hit: &Hit| match step {
            Step::First => row.nth > nth || row.nth == nth && hit.begins_from(place),
            Step::Next(Way::On) => (row.nth, hit) > (nth, place),
            Step::Next(Way::Back) => (row.nth, hit) < (nth, place),
        };
        let way = match step {
            Step::First => Way::On,
            Step::Next(way) => way,
        };
        // Its own message comes last again, for what lies on the other side of `from`.
        for past in 0..=count {
            let at = match way {
                Way::On => (first + past) % count,
                Way::Back => (first + count - past % count) % count,
            };
            let id = &self.order[at];
            if self.has(id).is_none() {
                return Goes::Later;
            }
            let is_there = |(row, hit): &(&Row, &Hit)| past > 0 || is_on(row, hit);
            let found = match way {
                Way::On => self.hits(id).find(is_there),
                Way::Back => self.hits(id).rev().find(is_there),
            };
            if let Some((row, hit)) = found {
                return Goes::To(Spot {
                    message: id.clone(),
                    row: row.key.clone(),
                    hit: hit.clone(),
                });
            }
        }
        Goes::Nowhere
    }

    /// The spot that `before` is now: the same words at the same place, or the nearest that begin
    /// before it where the text around them changed. None where its piece has none any more.
    pub fn still(&self, before: &Spot) -> Option<Spot> {
        let has = self.has(&before.message)?;
        let row = &has.rows[*has.named.get(&before.row)?];
        let next = row.hits.partition_point(|hit| *hit <= before.hit);
        let hit = row.hits.get(next.saturating_sub(1))?.clone();
        Some(Spot {
            hit,
            ..before.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(rows: &[(&str, &[&str])]) -> Rows {
        let row = |(key, texts): &(&str, &[&str])| {
            let texts = texts.iter().map(|text| Said::plain((*text).to_owned()));
            Passage::Piece((*key).to_owned().into(), texts.collect())
        };
        rows.iter().map(row).collect()
    }

    /// Goes through whatever is left to look through.
    fn finish(search: &mut Search) {
        while let Some(look) = search.next() {
            search.found(look.run());
        }
    }

    fn of(messages: &[(&str, Rows)], words: &str) -> Search {
        let mut search = Search::default();
        search.follow(
            messages
                .iter()
                .map(|(id, _)| (*id).to_owned().into())
                .collect(),
        );
        for (id, rows) in messages {
            search.take(&(*id).to_owned().into(), rows.clone());
        }
        search.look_for(Sought::new(words), None);
        finish(&mut search);
        search
    }

    fn spot(message: &str, row: &str, text: usize, from: usize) -> Spot {
        Spot {
            message: message.to_owned().into(),
            row: row.to_owned().into(),
            hit: Hit {
                text,
                run: 0,
                from,
                to: from + 4,
            },
        }
    }

    fn told(goes: Goes) -> String {
        match goes {
            Goes::To(spot) => format!("{}/{}@{}", spot.row, spot.hit.text, spot.hit.from),
            goes => format!("{goes:?}"),
        }
    }

    #[test]
    fn the_next_of_the_words_is_the_one_that_is_read_next() {
        let search = of(
            &[
                (
                    "a",
                    rows(&[("a1", &["one plan"]), ("a2", &["no", "Plan, plan"])]),
                ),
                ("b", rows(&[("b1", &["nothing"])])),
                ("c", rows(&[("c1", &["a plan"])])),
            ],
            "plan",
        );
        let go = |from: &Spot, way| told(search.go(from, Step::Next(way)));
        assert_eq!(go(&spot("a", "a1", 0, 0), Way::On), "a1/0@4");
        assert_eq!(go(&spot("a", "a1", 0, 4), Way::On), "a2/1@0");
        assert_eq!(go(&spot("a", "a2", 1, 0), Way::On), "a2/1@6");
        assert_eq!(go(&spot("a", "a2", 1, 6), Way::On), "c1/0@2");
        // Past the end it goes on from the beginning, and the other way round.
        assert_eq!(go(&spot("c", "c1", 0, 2), Way::On), "a1/0@4");
        assert_eq!(go(&spot("a", "a1", 0, 4), Way::Back), "c1/0@2");
        assert_eq!(go(&spot("c", "c1", 0, 2), Way::Back), "a2/1@6");
        assert_eq!(go(&spot("b", "b1", 0, 3), Way::Back), "a2/1@6");
        // The one the reader is at counts as long as they write on.
        let at = spot("a", "a2", 1, 6);
        assert_eq!(told(search.go(&at, Step::First)), "a2/1@6");
        // A press where one begins is before it.
        let mut pressed = at.clone();
        pressed.hit.to = pressed.hit.from;
        assert_eq!(go(&pressed, Way::On), "a2/1@6");
        assert_eq!(go(&pressed, Way::Back), "a2/1@0");
        let counted = |spot: &Spot| search.count(search.still(spot).as_ref());
        assert_eq!(counted(&at), (3, 4));
        assert_eq!(counted(&spot("c", "c1", 0, 2)), (4, 4));
        assert_eq!(search.count(None), (0, 4));
    }

    #[test]
    fn a_chat_with_one_match_goes_round_to_it() {
        let search = of(&[("a", rows(&[("a1", &["one plan"])]))], "plan");
        let at = spot("a", "a1", 0, 4);
        assert_eq!(told(search.go(&at, Step::Next(Way::On))), "a1/0@4");
        assert_eq!(told(search.go(&at, Step::Next(Way::Back))), "a1/0@4");
        assert_eq!(of(&[], "plan").count(None), (0, 0));
        let nowhere = of(&[("a", rows(&[("a1", &["one"])]))], "plan");
        assert_eq!(nowhere.go(&at, Step::Next(Way::On)), Goes::Nowhere);
    }

    #[test]
    fn a_match_is_told_once_everything_before_it_was_looked_through() {
        let mut search = Search::default();
        search.follow(vec!["a".into(), "b".into()]);
        search.look_for(Sought::new("plan"), None);
        search.take(&"b".into(), rows(&[("b1", &["a plan"])]));
        finish(&mut search);
        let from = spot("a", "", 0, 0);
        assert_eq!(search.go(&from, Step::First), Goes::Later);
        assert_eq!(
            told(search.go(&spot("b", "b1", 0, 0), Step::First)),
            "b1/0@2"
        );
        let back = search.go(&spot("b", "b1", 0, 2), Step::Next(Way::Back));
        assert_eq!(back, Goes::Later);
        search.take(&"a".into(), rows(&[("a1", &["the plan"])]));
        finish(&mut search);
        assert_eq!(told(search.go(&from, Step::First)), "a1/0@4");
    }

    #[test]
    fn what_a_message_says_now_is_what_is_found_in_it() {
        let mut search = of(&[("a", rows(&[("a1", &["plan a"])]))], "plan");
        let at = search.still(&spot("a", "a1", 0, 0)).unwrap();
        // Found for a text that went on meanwhile, it is looked through again.
        search.take(&"a".into(), rows(&[("a1", &["plan a, plan b"])]));
        let look = search.next().unwrap();
        search.take(&"a".into(), rows(&[("a1", &["plan a, plan b, plan c"])]));
        search.found(look.run());
        assert_eq!(search.count(Some(&at)), (1, 1));
        finish(&mut search);
        assert_eq!(search.count(Some(&at)), (1, 3));
        assert!(search.marked("a", "a1").is_some() && search.marked("a", "a2").is_none());
        // Other words leave nothing of those before.
        search.look_for(Sought::new("b"), None);
        finish(&mut search);
        assert_eq!(search.count(None), (0, 1));
        search.follow(Vec::new());
        assert!(search.marked("a", "a1").is_none() && search.count(None) == (0, 0));
    }
}
