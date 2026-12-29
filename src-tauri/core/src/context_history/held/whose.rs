//! Which reply of a chat what a record tells is of. A session works on one thing after another: words it is given, and
//! turns its agent begins. The record calls most of these by ids the app knows, as those of its own runs or what a
//! chat's binding names, and what it has no such name for goes by the clock.
use super::{Name, Told};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Begins {
    /// Words a person gave it.
    Words,
    /// Words of another session or of an agent of its own, which begin something where nothing goes on.
    Peer,
    /// Words nobody wrote for it: the report of something that ran, or what the app tells it, as once a chat it waits for
    /// has ended. They may begin something, or be of what goes on.
    Report,
    /// A compaction somebody asked for.
    Compaction,
    /// A turn of its agent, which has words of its own.
    Turn,
}

/// Something a session worked on.
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    /// The place from which on all is of it.
    from: u32,
    time: i64,
    /// What it is called, and what the first answer to it is.
    names: [Option<Name>; 2],
    what: Begins,
}

/// A reply of a chat as it is asked about.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    /// When it began, and ended, where that is known.
    pub began: i64,
    pub ended: Option<i64>,
    /// What the record calls it and what its user said meanwhile, as far as the chat tells that.
    pub names: Vec<Name>,
    /// The chat has yet to tell of it, as in the moment it was sent.
    pub is_new: bool,
    /// It goes on, and what its session does may be yet to be written.
    pub runs: bool,
    /// How often its user told it something meanwhile, or had the chat compacted after it.
    pub steers: usize,
}

/// The replies of a chat a record is to be told by.
pub struct Whose<'a> {
    pub replies: &'a [Own],
    /// What it calls what is of none of them.
    pub others: &'a HashSet<Name>,
    /// By how many milliseconds the app may have a reply later that a session began by itself.
    pub early: i64,
}

impl Turn {
    /// Words a reply may answer that came before it.
    fn is_words(&self) -> bool {
        matches!(self.what, Begins::Words | Begins::Peer | Begins::Report)
    }

    fn is_named(&self, names: &HashSet<Name>) -> bool {
        self.names.iter().flatten().any(|name| names.contains(name))
    }
}

/// Which of what a session worked on is of which name.
struct Called(HashMap<Name, usize>);

impl Called {
    fn of(turns: &[Turn]) -> Self {
        let mut called = HashMap::with_capacity(turns.len());
        for (at, turn) in turns.iter().enumerate() {
            for name in turn.names.into_iter().flatten() {
                called.entry(name).or_insert(at);
            }
        }
        Self(called)
    }

    /// The first and the last of what it worked on for `own`.
    fn ends_of(&self, own: &Own) -> Option<(usize, usize)> {
        let named = own.names.iter().filter_map(|name| self.0.get(name));
        Some((*named.clone().min()?, *named.max()?))
    }
}

impl Told {
    /// What is told from here on is of something its session begins to work on.
    pub fn turn(&mut self, time: i64, name: Option<Name>, what: Begins) {
        // What was written while its agent was at work comes after that.
        let last = self.turns.last().map_or(i64::MIN, |own| own.time);
        self.turns.push(Turn {
            from: self.next + 1,
            time: self.since_last(time).max(last),
            names: [name, None],
            what,
        });
    }

    /// Its model answers what it works on now, by which a reply is called that nobody asked for.
    pub fn answers(&mut self, name: Option<Name>) {
        if let Some(own) = self.turns.last_mut() {
            own.names[1] = own.names[1].or(name);
        }
    }

    pub(super) fn turns_go_back(&mut self, place: u32) {
        self.turns.retain(|turn| turn.from <= place);
        let last = self.requests.last().map_or(0, |own| own.order);
        if let Some(turn) = self.turns.last_mut().filter(|turn| turn.from > last) {
            // Whatever answered it was let go of.
            turn.names[1] = None;
        }
    }

    /// From which place on what is told is of each of the replies. After one the record has by its name it has each other so,
    /// or not at all: that one failed before its session had it, asked no model anything, another agent answered it, or its
    /// own record has yet to say anything.
    pub fn begin(&self, whose: &Whose) -> Vec<u32> {
        let called = Called::of(&self.turns);
        let names = whose.replies.iter().flat_map(|own| &own.names);
        let named: HashSet<Name> = names.chain(whose.others).copied().collect();
        let known = whose.replies.iter().map(|own| {
            let (first, _) = called.ends_of(own)?;
            Some(self.comes_with(first, own.began, &named))
        });
        let known: Vec<Option<u32>> = known.collect();
        let first = known.iter().position(Option::is_some);
        // Where the next one begins that has a name there.
        let mut next = u32::MAX;
        let until = known.iter().rev().map(|own| {
            let until = next;
            next = own.unwrap_or(next);
            until
        });
        let mut until: Vec<u32> = until.collect();
        until.reverse();
        let mut before: Option<u32> = None;
        let each = whose.replies.iter().enumerate().map(|(at, own)| {
            let is_none = !own.is_new && first.is_some_and(|first| first < at);
            let from = match known[at] {
                Some(from) => from,
                None if is_none => until[at],
                None => {
                    let words = self.words_before(own.began, before, whose.early);
                    let from = words.unwrap_or_else(|| self.place_at(own.began, before));
                    from.min(until[at])
                }
            };
            *before.insert(from.max(before.unwrap_or(0)))
        });
        each.collect()
    }

    /// From which place on something it worked on is told for a reply that `began` then, with what came right before that:
    /// words it is given at once with those, and turns its agent took for the same reply, the last of which alone may have
    /// a name. None of these has one of the `named`.
    fn comes_with(&self, turn: usize, began: i64, named: &HashSet<Name>) -> u32 {
        let own = &self.turns[turn];
        let asked = self
            .requests
            .partition_point(|request| request.order < own.from);
        let since = asked.checked_sub(1).map_or(0, |at| self.requests[at].order);
        let before = self.turns[..turn].iter().rev().take_while(|turn| {
            let is_with = match turn.what {
                Begins::Words | Begins::Peer | Begins::Report => turn.from > since,
                Begins::Turn => turn.time >= began,
                Begins::Compaction => false,
            };
            is_with && !turn.is_named(named)
        });
        before.last().map_or(own.from, |turn| turn.from)
    }

    /// The place of the first of all that came at `time` or later, among what came at `after` or later.
    fn place_at(&self, time: i64, after: Option<u32>) -> u32 {
        let after = after.unwrap_or(0);
        let pieces = self.pieces.partition_point(|own| own.order < after);
        let requests = self.requests.partition_point(|own| own.order < after);
        let pieces = self.pieces[pieces..].iter().find(|own| own.time >= time);
        let requests = &self.requests[requests..];
        let requests = requests.iter().find(|own| own.time >= time);
        let mut cuts = self.cuts.iter().filter(|own| own.order >= after);
        let all = [
            pieces.map(|own| own.order),
            requests.map(|own| own.order),
            cuts.find(|own| own.time >= time).map(|own| own.order),
        ];
        all.into_iter().flatten().min().unwrap_or(u32::MAX)
    }

    /// From which place on the words are told that were there as a reply `began` which answers them, after the one that
    /// began at the place `before`. A session that goes on by itself, as with a report, does so before the app has a reply
    /// for it.
    fn words_before(&self, began: i64, before: Option<u32>, early: i64) -> Option<u32> {
        let upto = self.turns.partition_point(|turn| turn.time < began);
        let words = |turn: &&Turn| turn.is_words();
        let last = self.turns[..upto].iter().rev().find(words)?;
        // Those it is given at once are what came since its model was asked last, by the reply before.
        let asked = self.requests.partition_point(|own| own.order < last.from);
        let since = asked.checked_sub(1).map(|at| self.requests[at].order);
        if before.is_some_and(|before| since.is_none_or(|since| since < before)) {
            return None;
        }
        // What was compacted in between was so for the reply before.
        let cuts = self.turns.iter().rev().filter(|turn| turn.from < last.from);
        let cut = cuts.clone().find(|turn| turn.what == Begins::Compaction);
        let since = since.max(cut.map(|turn| turn.from)).unwrap_or(0);
        let mut all = self.turns.iter().filter(words);
        let first = all.find(|turn| turn.from > since)?;
        // However long they waited they are what it answers, unless they had an answer by then.
        let next = self.requests.get(asked).map(|own| own.time);
        let is_unanswered = next.is_none_or(|next| next >= began.saturating_sub(early));
        is_unanswered.then_some(first.from)
    }

    /// From which place on what is told is of none of the replies, the last of which the record may not have yet: from what
    /// it worked on next after the last it has.
    pub fn over(&self, whose: &Whose) -> u32 {
        let called = Called::of(&self.turns);
        let last = whose.replies.iter().rev();
        let named = last
            .clone()
            .find_map(|own| Some((own, called.ends_of(own)?.1)));
        if let Some((own, last)) = named {
            let mut later = self.turns[last + 1..].iter();
            let next = later.find(|turn| {
                // What its CLI went on with by itself is its own, also after its end, where no other reply took that over.
                let is_later = || own.ended.is_some_and(|ended| turn.time >= ended);
                let is_next = match turn.what {
                    Begins::Words | Begins::Compaction => true,
                    Begins::Report => false,
                    Begins::Peer | Begins::Turn => is_later(),
                };
                is_next || turn.is_named(whose.others)
            });
            return next.map_or(u32::MAX, |turn| turn.from);
        }
        // Whatever it calls them it has none of them so, as the replies of a chat that was imported: it is after the last it
        // had anything of by the clock. One that was stopped before its session had it ended long after what was taken back
        // before that, and one that runs may have a record of its own that nobody wrote yet. Where it had none of them all
        // it tells is of others.
        let mut had = whose.replies.iter().zip(self.begin(whose)).rev();
        let had = had.find(|(own, _)| {
            let is_past = !own.is_new && !own.runs;
            is_past && self.has_of(own, whose.early)
        });
        let own = had.map_or(0, |(own, from)| self.over_since(own, from, whose.early));
        let others = self.turns.iter().find(|turn| turn.is_named(whose.others));
        others.map_or(own, |turn| own.min(turn.from))
    }

    /// Whether its model was asked anything while that reply ran, or it was compacted, which an importer has a reply begin
    /// right after.
    fn has_of(&self, own: &Own, early: i64) -> bool {
        let ended = own.ended.map(|ended| ended.saturating_add(early));
        let is_until = |time: i64| ended.is_none_or(|ended| time <= ended);
        let mut requests = self.requests.iter().map(|own| own.time);
        let mut cuts = self.cuts.iter().map(|own| own.time.saturating_add(early));
        requests.any(|time| time >= own.began && is_until(time))
            || cuts.any(|time| time >= own.began && is_until(time))
    }

    /// Where a reply is over that is told from the place `from` on, and that nothing there calls by a name.
    fn over_since(&self, own: &Own, from: u32, early: i64) -> u32 {
        // By the order in which it is told: from the next words of a person or a compaction they asked for, after its model
        // was asked first and what they told it as it ran, or had done after it. What is told at once is one.
        let requests = &self.requests[self.requests.partition_point(|own| own.order < from)..];
        let asked = |place: u32| requests.partition_point(|own| own.order < place);
        let first = requests.first().map_or(from, |own| own.order);
        let mut given: Vec<&Turn> = self
            .turns
            .iter()
            .filter(|turn| {
                turn.from > first && matches!(turn.what, Begins::Words | Begins::Compaction)
            })
            .collect();
        given.dedup_by_key(|turn| asked(turn.from));
        let given = given.get(own.steers).map(|turn| turn.from);
        // By the clock: from the first it worked on after the reply ended, or `early` milliseconds after that, which its
        // last request may be told of later than.
        let since = own.began.saturating_add(early);
        let ended = own.ended.map(|ended| ended.saturating_sub(early));
        let since = ended.map_or(since, |ended| since.max(ended));
        // Where nobody knows when it ended, what its session was told may be of it still.
        let is_told = |turn: &Turn| matches!(turn.what, Begins::Peer | Begins::Report);
        let mut later = self.turns.iter().filter(|turn| turn.time > since);
        let next = later.find(|turn| ended.is_some() || !is_told(turn));
        let ends = own.ended.map(|ended| ended.saturating_add(early));
        let ends = ends.map(|ends| self.place_at(ends, None));
        let all = [given, ends, next.map(|turn| turn.from)];
        all.into_iter().flatten().min().unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Kind, Size},
        *,
    };

    fn asks(told: &mut Told, time: i64, size: u64) {
        let asked = told.asks();
        told.request(asked, time, size);
    }

    fn whose<'a>(replies: &'a [Own], others: &'a HashSet<Name>) -> Whose<'a> {
        Whose {
            replies,
            others,
            early: 1_500,
        }
    }

    /// Of a reply is what came since it began, and before that only what its session began by itself.
    #[test]
    fn what_a_session_began_is_of_the_reply_that_tells_it() {
        // At which seconds it was given words, or asked its model.
        let told = |events: &[(char, i64)]| {
            let mut told = Told::default();
            for (what, second) in events {
                match what {
                    'w' => says(&mut told, *second, None, Begins::Words),
                    _ => asks(&mut told, second * 1000, 10_000),
                }
            }
            told
        };
        // How many of these events each reply has, with those before the first.
        let begin = |events: &[(char, i64)], replies: &[i64]| {
            let replies: Vec<Own> = replies.iter().map(|own| reply(*own, None, &[])).collect();
            has(&told(events), &replies)
        };
        // The last request of a reply stays its own, however soon the next one begins.
        assert_eq!(
            begin(&[('w', 0), ('r', 3), ('w', 4), ('r', 8)], &[0, 4]),
            [0, 2, 2]
        );
        assert_eq!(begin(&[('w', 1), ('r', 3), ('r', 8)], &[0, 4]), [0, 2, 1]);
        // A report came at 9, and the app heard of it once its model had answered at 12.
        let reports = [('w', 1), ('r', 3), ('w', 9), ('w', 9), ('r', 12), ('r', 15)];
        assert_eq!(begin(&reports, &[0, 13]), [0, 2, 4]);
        // Words another reply had answered long before are none of the next one's.
        assert_eq!(begin(&reports, &[0, 20]), [0, 6, 0]);
        // Those that waited long for their answer are, whenever they were written.
        let waited = [('w', 1), ('r', 3), ('w', 2), ('r', 12)];
        assert_eq!(begin(&waited, &[1, 10]), [0, 2, 2]);
        // A compaction somebody asked for in between is no answer to them, and stays with the reply before.
        let mut compacted = told(&[('w', 1), ('r', 3)]);
        compacted.turn(5_000, None, Begins::Compaction);
        compacted.piece(5_000, Kind::Talk, "Summary", Size::Guessed(9.));
        says(&mut compacted, 6, None, Begins::Words);
        says(&mut compacted, 9, None, Begins::Words);
        let replies = [reply(0, None, &[]), reply(10, None, &[])];
        assert_eq!(has(&compacted, &replies), [0, 3, 2]);
        // Those of the very first may be told before it as well.
        assert_eq!(begin(&[('w', 0), ('r', 3)], &[1]), [0, 2]);
        assert_eq!(begin(&[], &[5]), [0, 0]);
    }

    /// What its session is given at this second to work on, by this name.
    fn says(told: &mut Told, second: i64, name: Option<Name>, what: Begins) {
        told.turn(second * 1000, name, what);
        told.piece(second * 1000, Kind::Talk, "You", Size::Guessed(9.));
    }

    fn reply(began: i64, ended: Option<i64>, names: &[Name]) -> Own {
        Own {
            began: began * 1000,
            ended: ended.map(|ended| ended * 1000),
            names: names.to_vec(),
            ..Own::default()
        }
    }

    /// How many words and requests are of none of the replies, and of each.
    fn has(told: &Told, replies: &[Own]) -> Vec<usize> {
        let begin = told.begin(&whose(replies, &HashSet::new()));
        let words = told.pieces.iter().map(|own| own.order);
        let all = words.chain(told.requests.iter().map(|own| own.order));
        let mut has = vec![0; replies.len() + 1];
        for order in all {
            has[begin.partition_point(|from| *from <= order)] += 1;
        }
        has
    }

    /// Where a record calls the replies of a chat by their names, no time says whose anything is.
    #[test]
    fn a_reply_is_found_by_its_name() {
        let mut told = Told::default();
        // What the app adds to its user's words comes right before them, without a name.
        says(&mut told, 10, None, Begins::Words);
        says(&mut told, 10, Some(1), Begins::Words);
        asks(&mut told, 12_000, 10_000);
        // The next words wait for the end of that reply, and are answered long after.
        says(&mut told, 11, Some(2), Begins::Words);
        asks(&mut told, 90_000, 11_000);
        // A report nobody asked for, which another reply tells of, called by its first answer.
        says(&mut told, 95, Some(77), Begins::Report);
        told.answers(Some(3));
        asks(&mut told, 97_000, 12_000);
        told.answers(Some(78));
        asks(&mut told, 99_000, 13_000);
        // Times that say nothing of that.
        let replies = [
            reply(10, None, &[1]),
            reply(11, None, &[2]),
            reply(400, None, &[3]),
        ];
        assert_eq!(has(&told, &replies), [0, 3, 2, 3]);
        // What its user told the first in the end was given on its own, and is none of what the next one answers.
        let mut steered = told.clone();
        steered.turns[2].names[0] = Some(5);
        let first = [reply(10, None, &[1, 5]), replies[2].clone()];
        assert_eq!(has(&steered, &first), [0, 5, 3]);
        // One that failed before it was given to the session has nothing there, nor one that has just begun.
        let mut more = replies.to_vec();
        more.insert(1, reply(11, None, &[8]));
        more.push(reply(50, None, &[9]));
        assert_eq!(has(&told, &more), [0, 3, 0, 2, 3, 0]);
        // Those from before anything had a name go by when they began.
        let old = [reply(10, None, &[]), reply(11, None, &[2])];
        assert_eq!(has(&told, &old), [0, 3, 5]);
        // One the chat has yet to tell of goes by the clock as well, after those that have a name. Any other without one
        // asked nothing, whatever the clock of whoever sent it says.
        let new = Own {
            is_new: true,
            ..reply(98, None, &[])
        };
        let mut some = [replies[0].clone(), replies[2].clone(), new];
        assert_eq!(has(&told, &some), [0, 5, 2, 1]);
        some[2] = reply(96, Some(97), &[]);
        assert_eq!(has(&told, &some), [0, 5, 3, 0]);
        // Stopped before its model was asked, it keeps its own words.
        let mut told = Told::default();
        says(&mut told, 10, Some(1), Begins::Words);
        says(&mut told, 12, Some(2), Begins::Words);
        asks(&mut told, 14_000, 10_000);
        assert_eq!(has(&told, &replies[..2]), [0, 1, 2]);
        // So does what its user told it after its last answer: that is not what the next one is asked.
        let mut told = Told::default();
        says(&mut told, 10, Some(1), Begins::Words);
        asks(&mut told, 12_000, 10_000);
        says(&mut told, 13, Some(5), Begins::Words);
        says(&mut told, 60, Some(2), Begins::Words);
        asks(&mut told, 62_000, 11_000);
        let both = [reply(10, Some(14), &[1, 5]), reply(60, None, &[2])];
        assert_eq!(has(&told, &both), [0, 3, 2]);
    }

    /// What a session went on with after the last reply of a chat, as before that hears that it was taken back.
    #[test]
    fn what_is_told_after_the_last_reply_is_none_of_it() {
        let mut told = Told::default();
        says(&mut told, 10, Some(1), Begins::Words);
        asks(&mut told, 12_000, 10_000);
        // Its user told it something in the end, and what it waited for reported.
        says(&mut told, 19, Some(5), Begins::Words);
        asks(&mut told, 20_000, 11_000);
        says(&mut told, 25, None, Begins::Report);
        asks(&mut told, 27_000, 12_000);
        let own = told.place();
        says(&mut told, 30, Some(2), Begins::Words);
        asks(&mut told, 31_000, 90_000);
        let none = HashSet::new();
        let over = |replies: &[Own]| told.over(&whose(replies, &none));
        let first = reply(10, Some(28), &[1, 5]);
        assert_eq!(over(std::slice::from_ref(&first)), own + 1);
        // The next one runs already, in a session whose record is not there yet: none of this is of that.
        let next = |names: &[Name]| [first.clone(), reply(29, None, names)];
        assert_eq!(over(&next(&[9])), own + 1);
        assert_eq!(over(&next(&[2])), u32::MAX);
        // Nor where nothing has a name.
        let runs = Own {
            runs: true,
            ..reply(29, None, &[])
        };
        let steered = Own {
            steers: 1,
            ..reply(10, Some(28), &[])
        };
        let plain = [steered.clone(), runs.clone()];
        assert_eq!(over(&plain), own + 1);
        assert_eq!(over(&plain[..1]), own + 1);
        // The next one was stopped before its session had it, long after all of this.
        let stopped = reply(50, Some(51), &[9]);
        assert_eq!(over(&[steered, stopped.clone()]), own + 1);
        // Where it had none of them nothing is of any.
        assert_eq!((over(&[runs]), over(&[stopped])), (0, 0));
        // A report that came once it had ended is its own as well, but where another reply took that over.
        let earlier = [reply(10, Some(21), &[1, 5])];
        assert_eq!(over(&earlier), own + 1);
        told.turns[2].names[1] = Some(6);
        let others = HashSet::from([6]);
        assert_eq!(told.over(&whose(&earlier, &others)), own - 1);
        let over = |replies: &[Own]| told.over(&whose(replies, &none));
        assert_eq!(over(&[]), 0);
        // The next one failed before its session had it, and one of before that has no name.
        let failed = [first.clone(), reply(29, Some(29), &[9])];
        assert_eq!(over(&failed), own + 1);
        // Nor does one that was stopped before anybody heard of it say when all before it was over.
        let stopped = [first.clone(), reply(40, Some(41), &[])];
        assert_eq!(over(&stopped), own + 1);
        // Where none of them has a name there the last that ended tells it, about a second and a half.
        let nameless = [
            reply(3, Some(4), &[]),
            Own {
                steers: 1,
                ..reply(10, Some(27), &[])
            },
            reply(28, Some(28), &[9]),
        ];
        assert_eq!(over(&nameless), own + 1);
    }

    /// An agent may take several turns for one reply, as toward a goal, of which the bindings of before name the last alone.
    #[test]
    fn a_reply_may_take_several_turns() {
        let mut told = Told::default();
        for (second, name) in [(10, 1), (30, 2), (34, 3), (60, 4)] {
            says(&mut told, second, Some(name), Begins::Turn);
            asks(&mut told, second * 1000 + 1000, 10_000);
        }
        let first = reply(9, Some(12), &[1]);
        let goal = |names: &[Name], ended: Option<i64>| [first.clone(), reply(29, ended, names)];
        assert_eq!(has(&told, &goal(&[2, 3], None)), [0, 2, 6]);
        assert_eq!(has(&told, &goal(&[3], None)), [0, 2, 6]);
        // What came after it is none of it, by its end, or by whose it was where nobody knows when that was.
        let over = |replies: &[Own], others: &[Name]| {
            let others = others.iter().copied().collect();
            told.over(&whose(replies, &others))
        };
        assert_eq!(over(&goal(&[2, 3], Some(40)), &[]), 7);
        assert_eq!(over(&goal(&[2, 3], None), &[4]), 7);
        assert_eq!(over(&goal(&[2, 3], None), &[]), u32::MAX);
        assert_eq!(over(&[first], &[2, 3, 4]), 3);
    }

    /// A compaction somebody asked for goes with what it was asked in, and is none of the reply before once that was taken
    /// back.
    #[test]
    fn a_compaction_that_was_asked_for_goes_as_it_came() {
        let mut told = Told::default();
        says(&mut told, 10, Some(1), Begins::Words);
        asks(&mut told, 12_000, 10_000);
        let own = told.place();
        told.turn(20_000, None, Begins::Compaction);
        told.cut(20_000, None, &[]);
        says(&mut told, 20, Some(2), Begins::Words);
        let after = told.place();
        says(&mut told, 30, Some(3), Begins::Words);
        asks(&mut told, 32_000, 3_000);
        let none = HashSet::new();
        let over = |own: Own| told.over(&whose(&[own], &none));
        assert_eq!(over(reply(10, Some(13), &[1])), own + 1);
        assert_eq!(over(reply(10, Some(13), &[])), own + 1);
        // It stands at the end of the reply before it, whose names and end go on with its own.
        assert_eq!(over(reply(10, Some(22), &[1, 2])), after + 1);
        let nameless = Own {
            steers: 1,
            ..reply(10, Some(22), &[])
        };
        assert_eq!(over(nameless), after + 1);
        let both = [reply(10, Some(22), &[1, 2]), reply(29, None, &[3])];
        assert_eq!(told.begin(&whose(&both, &none)), [1, after + 1]);
    }
}
