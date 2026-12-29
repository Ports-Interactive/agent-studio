//! What a context held while its chat went on: the pieces that came into it, the requests that carried
//! them to a model, each as large as its provider counted it, and the compactions that took them out.
//!
//! A provider counts a request and its answer, each as a whole. What each piece of these takes is told from
//! its text: what an agent is told of a file or a list is counted by its words (`context_files/tokens.rs`),
//! what it says itself is as large as its answer was, and all else goes by its letters, brought to what the
//! requests say. What a letter takes was fitted over the steps between the requests of real chats (2026-12-29):
//! most of 48 stretches between two compactions grew by as much to a twentieth, and all of them to a tenth.
mod whose;

pub use whose::{Begins, Own, Whose};

use std::ops::Range;
use whose::Turn;

/// How much larger than its letters say a text may be: what is left of a request beyond that nobody can
/// tell, and is the agent's own.
const LARGER: f64 = 2.;
/// How much of a first request may be guessed for the rest of it to be the agent itself, however much that
/// is, and how much it is at most where more was.
const MUCH: f64 = 20_000.;
const AGENT: f64 = 80_000.;

/// What a piece is, in the order the window draws them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The agent itself: its prompt, its tools and what they add as they go.
    Agent,
    Instructions,
    Skills,
    Memory,
    Files,
    Commands,
    /// What was asked, answered and thought, and the summary of a compaction.
    Talk,
}

pub const KINDS: usize = 7;

/// What a context held by kind, in tokens.
pub type Held = [f64; KINDS];

/// How many tokens a piece takes.
#[derive(Clone, Copy, Debug)]
pub enum Size {
    Counted(f64),
    Guessed(f64),
}

/// By how much a piece grew, and when among all that a record tells.
#[derive(Clone, Copy, Debug)]
struct Grown {
    order: u32,
    counted: f64,
    guessed: f64,
}

#[derive(Clone, Debug)]
pub struct Piece {
    /// Its place among all pieces, requests and compactions.
    pub order: u32,
    /// When it came, in milliseconds since 1970.
    pub time: i64,
    pub kind: Kind,
    pub name: Box<str>,
    /// The file it is of what an agent is told.
    pub path: Option<Box<str>>,
    /// Said by the chat's user, whose words begin a reply rather than lie there before.
    pub said: bool,
    /// As a call, whose result comes once it ran.
    grown: Vec<Grown>,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub order: u32,
    pub time: i64,
    /// Its tokens, as the provider counted them.
    pub size: f64,
    counted: Held,
    guessed: Held,
}

#[derive(Clone, Copy, Debug)]
pub struct Cut {
    order: u32,
    time: i64,
    /// How large the context was by then, where its CLI says that.
    from: Option<f64>,
}

/// A compaction among the requests: before which of them it was, and how large the context was on both
/// sides of it, as far as that is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Between {
    pub after: usize,
    pub order: u32,
    pub from: Option<f64>,
    pub to: Option<f64>,
}

/// What there is as a model is asked, before its answer comes and says how much that was.
#[derive(Clone, Debug)]
pub struct Asked {
    order: u32,
    counted: Held,
    guessed: Held,
}

/// Some of what a record tells, by the places before its first and at its last.
pub type Stretch = (u32, u32);

/// What tells something of a record from all else in it.
pub type Name = u128;

/// All a record told so far.
#[derive(Clone, Debug, Default)]
pub struct Told {
    next: u32,
    pub pieces: Vec<Piece>,
    pub requests: Vec<Request>,
    pub cuts: Vec<Cut>,
    /// What its session worked on one after another.
    turns: Vec<Turn>,
    counted: Held,
    guessed: Held,
    /// What no piece tells of: tools whose text no record has, and what a provider adds by itself. By the first
    /// request of all, and of what each compaction left, each with its place: tools come and go.
    bases: Vec<(u32, f64)>,
    /// The window of its model.
    pub window: Option<u64>,
}

impl Told {
    fn takes(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// The place of what was told last.
    pub fn place(&self) -> u32 {
        self.next
    }

    fn cut_at(&self) -> u32 {
        self.cuts.last().map_or(0, |cut| cut.order)
    }

    /// When something came that is said to be of `time`: what was written while its agent was at work has that
    /// time, and comes with the next request.
    fn since_last(&self, time: i64) -> i64 {
        self.requests.last().map_or(time, |own| time.max(own.time))
    }

    /// Takes a piece in, and answers its place for what it grows by.
    pub fn piece(&mut self, time: i64, kind: Kind, name: &str, size: Size) -> usize {
        self.file(time, kind, name, None, size)
    }

    /// As `piece`, for one that is of a file an agent is told of.
    pub fn file(
        &mut self,
        time: i64,
        kind: Kind,
        name: &str,
        path: Option<&str>,
        size: Size,
    ) -> usize {
        let (order, time) = (self.takes(), self.since_last(time));
        self.pieces.push(Piece {
            order,
            time,
            kind,
            name: name.into(),
            path: path.map(Into::into),
            said: false,
            grown: Vec::with_capacity(1),
        });
        let at = self.pieces.len() - 1;
        self.adds(at, order, size);
        at
    }

    fn adds(&mut self, at: usize, order: u32, size: Size) {
        let piece = &mut self.pieces[at];
        let (counted, guessed) = match size {
            Size::Counted(size) => (size, 0.),
            Size::Guessed(size) => (0., size),
        };
        piece.grown.push(Grown {
            order,
            counted,
            guessed,
        });
        self.counted[piece.kind as usize] += counted;
        self.guessed[piece.kind as usize] += guessed;
    }

    /// Adds to a piece what came of it later, as a call's result. One that was compacted away since has
    /// none.
    pub fn grows(&mut self, at: usize, size: Size) {
        let cut = self.cut_at();
        if self.pieces.get(at).is_some_and(|own| own.order > cut) {
            let order = self.takes();
            self.adds(at, order, size);
        }
    }

    /// Says how large a piece really was as it came, whatever came of it since.
    pub fn was(&mut self, at: usize, size: f64) {
        let cut = self.cut_at();
        let Some(piece) = self.pieces.get_mut(at).filter(|own| own.order > cut) else {
            return;
        };
        let order = piece.order;
        let Some(first) = piece.grown.iter_mut().find(|own| own.order == order) else {
            return;
        };
        let kind = piece.kind as usize;
        self.counted[kind] += size - first.counted;
        self.guessed[kind] -= first.guessed;
        (first.counted, first.guessed) = (size, 0.);
    }

    /// Says what a piece took from its beginning, of which only the request that `asked` for it tells.
    pub fn sizes(&mut self, at: usize, size: f64, asked: &mut Asked) {
        let cut = self.cut_at();
        let Some(piece) = self.pieces.get(at).filter(|own| own.order > cut) else {
            return;
        };
        let (order, kind) = (piece.order, piece.kind as usize);
        self.adds(at, order, Size::Counted(size));
        asked.counted[kind] += size;
    }

    /// Says that a piece is another than it was taken for, once what it did is known.
    pub fn becomes(&mut self, at: usize, kind: Kind, name: &str, path: Option<&str>) {
        let cut = self.cut_at();
        let Some(piece) = self.pieces.get_mut(at) else {
            return;
        };
        if piece.order > cut {
            for grown in &piece.grown {
                self.counted[piece.kind as usize] -= grown.counted;
                self.guessed[piece.kind as usize] -= grown.guessed;
                self.counted[kind as usize] += grown.counted;
                self.guessed[kind as usize] += grown.guessed;
            }
        }
        piece.kind = kind;
        piece.name = name.into();
        piece.path = path.map(Into::into);
    }

    pub fn is_said(&mut self, at: usize) {
        self.pieces[at].said = true;
    }

    /// Its model is asked now, with all there is.
    pub fn asks(&mut self) -> Asked {
        Asked {
            order: self.takes(),
            counted: self.counted,
            guessed: self.guessed,
        }
    }

    /// Takes in a request of `size` tokens, which carried what there was as it `asked`.
    pub fn request(&mut self, asked: Asked, time: i64, size: u64) {
        // What was asked before a compaction is none of what came after it.
        let asked = match asked.order > self.cut_at() {
            true => asked,
            false => self.asks(),
        };
        let size = size as f64;
        let sum = |held: &Held| held.iter().sum::<f64>();
        let (counted, guessed) = (sum(&asked.counted), sum(&asked.guessed));
        if self.bases.last().is_none_or(|(at, _)| *at <= self.cut_at()) {
            let most = if guessed > MUCH { AGENT } else { f64::MAX };
            let base = (size - counted - guessed).clamp(0., most);
            self.bases.push((asked.order, base));
        }
        let time = self.since_last(time);
        self.requests.push(Request {
            order: asked.order,
            time,
            size,
            counted: asked.counted,
            guessed: asked.guessed,
        });
    }

    /// What a request of `size` tokens has beside all that was known as it `asked`, for a piece whose text
    /// nobody can read. None before the first.
    pub fn beside(&self, asked: &Asked, size: u64) -> Option<f64> {
        let known: f64 = asked.counted.iter().chain(&asked.guessed).sum();
        let (_, base) = self.bases.last()?;
        Some((size as f64 - known - base).max(0.))
    }

    /// Takes in a compaction at `time` of a context as large as `from`. Nothing of before is there any more but
    /// what was told at `kept`, which stays word for word. Answers where that is told from here on, for each of these.
    pub fn cut(&mut self, time: i64, from: Option<f64>, kept: &[Stretch]) -> Vec<Stretch> {
        let stays = |order: u32| {
            let mut kept = kept.iter();
            kept.any(|(before, last)| *before < order && order <= *last)
        };
        let since = self.cut_at();
        let there = self.pieces.iter().filter(|own| own.order > since);
        let there = there.filter_map(|own| {
            let grown = own.grown.iter().filter(|own| stays(own.order));
            let [counted, guessed] = grown.fold([0., 0.], |[counted, guessed], own| {
                [counted + own.counted, guessed + own.guessed]
            });
            (counted + guessed > 0.).then(|| (own.clone(), counted, guessed))
        });
        let there: Vec<(Piece, f64, f64)> = match kept.is_empty() {
            true => Vec::new(),
            false => there.collect(),
        };
        let (order, time) = (self.takes(), self.since_last(time));
        self.cuts.push(Cut { order, time, from });
        self.counted = Held::default();
        self.guessed = Held::default();
        let mut now: Vec<Stretch> = vec![(order, order); kept.len()];
        for (piece, counted, guessed) in there {
            let order = self.takes();
            for ((before, last), now) in kept.iter().zip(&mut now) {
                let mut grown = piece.grown.iter().map(|own| own.order);
                if grown.any(|own| *before < own && own <= *last) {
                    let from = if now.0 == now.1 { order - 1 } else { now.0 };
                    *now = (from, order);
                }
            }
            self.counted[piece.kind as usize] += counted;
            self.guessed[piece.kind as usize] += guessed;
            self.pieces.push(Piece {
                order,
                said: false,
                grown: vec![Grown {
                    order,
                    counted,
                    guessed,
                }],
                ..piece
            });
        }
        now
    }

    /// Takes back all that was told after `place`, from where a chat went on in another way.
    pub fn goes_back(&mut self, place: u32) {
        let upto = self.pieces.partition_point(|own| own.order <= place);
        self.pieces.truncate(upto);
        for piece in &mut self.pieces {
            piece.grown.retain(|own| own.order <= place);
        }
        let upto = self.requests.partition_point(|own| own.order <= place);
        self.requests.truncate(upto);
        self.cuts.retain(|own| own.order <= place);
        self.turns_go_back(place);
        self.bases.retain(|(order, _)| *order <= place);
        let cut = self.cut_at();
        (self.counted, self.guessed) = Default::default();
        for piece in self.pieces.iter().filter(|own| own.order > cut) {
            for grown in &piece.grown {
                self.counted[piece.kind as usize] += grown.counted;
                self.guessed[piece.kind as usize] += grown.guessed;
            }
        }
    }

    /// By how much what was guessed is off in `request`, and what the agent takes that no piece tells of.
    fn measure(&self, request: &Request) -> Measure {
        let bases = self
            .bases
            .partition_point(|(order, _)| *order <= request.order);
        let base = bases.checked_sub(1).map_or(0., |at| self.bases[at].1);
        let sum = |held: &Held| held.iter().sum::<f64>();
        let (counted, guessed) = (sum(&request.counted), sum(&request.guessed));
        let left = request.size - base - counted;
        match left >= 0. {
            true => {
                let by = match guessed > 0. {
                    true => (left / guessed).min(LARGER),
                    false => 1.,
                };
                Measure {
                    base: base + left - guessed * by,
                    counted: 1.,
                    guessed: by,
                }
            }
            // More is counted than there was: all of it by as much less.
            false => {
                let by = request.size / (base + counted + guessed).max(1.);
                Measure {
                    base: base * by,
                    counted: by,
                    guessed: by,
                }
            }
        }
    }

    /// What a request held by kind, which adds up to its size.
    pub fn held(&self, request: &Request) -> Held {
        let by = self.measure(request);
        let mut held = Held::default();
        for (at, own) in held.iter_mut().enumerate() {
            *own = request.counted[at] * by.counted + request.guessed[at] * by.guessed;
        }
        held[Kind::Agent as usize] += by.base;
        held
    }

    /// The compaction `request` came after, as the place all that is there comes after: 0 before the first.
    fn since(&self, request: &Request) -> u32 {
        let before = self.cuts.iter().rev();
        before
            .map(|cut| cut.order)
            .find(|cut| *cut < request.order)
            .unwrap_or(0)
    }

    /// What `request` carried piece by piece, with the tokens of each: first what was there before the
    /// first word since the chat began or was compacted, with the agent itself, then all that came after.
    pub fn carried(&self, request: &Request) -> Carried<'_> {
        let (since, by) = (self.since(request), self.measure(request));
        let first = self.requests.iter().find(|own| own.order > since);
        let first = first.map_or(request.order, |own| own.order);
        // What came of a piece after that was in no request yet.
        let size = |own: &Piece| {
            let grown = own.grown.iter().filter(|own| own.order < request.order);
            let sizes = grown.map(|own| own.counted * by.counted + own.guessed * by.guessed);
            sizes.sum::<f64>()
        };
        let there = self.pieces.iter();
        let there = there.filter(|own| own.order > since && own.order < request.order);
        let (begins, came) = there
            .map(|own| (own, size(own)))
            .filter(|(_, size)| *size > 0.)
            .partition(|(own, _)| own.order < first && !own.said);
        Carried {
            base: by.base,
            begins,
            came,
        }
    }

    /// The compactions among the first `count` requests and after the last of these, with the sizes on both sides:
    /// what its CLI said it was, or the last request before it, and the first after.
    pub fn between(&self, count: usize) -> Vec<Between> {
        let requests = &self.requests[..count];
        let mut since = 0;
        let each = self.cuts.iter().map(|cut| {
            let after = requests.partition_point(|own| own.order < cut.order);
            let last = after.checked_sub(1).map(|before| &requests[before]);
            let last = last.filter(|own| own.order > since);
            let next = requests.get(after);
            since = cut.order;
            Between {
                after,
                order: cut.order,
                from: cut.from.or(last.map(|own| own.size)),
                to: next.map(|own| own.size),
            }
        });
        each.collect()
    }
}

struct Measure {
    base: f64,
    counted: f64,
    guessed: f64,
}

pub struct Carried<'a> {
    /// What no piece tells of.
    pub base: f64,
    pub begins: Vec<(&'a Piece, f64)>,
    pub came: Vec<(&'a Piece, f64)>,
}

/// The part of a stretch of requests that is of these.
pub fn within(at: usize, range: &Range<usize>) -> f64 {
    let own = at.clamp(range.start, range.end) - range.start;
    own as f64 / range.len().max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.5
    }

    fn asks(told: &mut Told, time: i64, size: u64) {
        let asked = told.asks();
        told.request(asked, time, size);
    }

    fn names<'a>(pieces: &[(&'a Piece, f64)]) -> Vec<&'a str> {
        pieces.iter().map(|(own, _)| &*own.name).collect()
    }

    #[test]
    fn what_a_request_held_adds_up_to_its_size() {
        let mut told = Told::default();
        told.piece(1, Kind::Instructions, "CLAUDE.md", Size::Counted(5_000.));
        asks(&mut told, 2, 25_000);
        let call = told.piece(3, Kind::Commands, "Build", Size::Guessed(100.));
        told.grows(call, Size::Guessed(9_900.));
        asks(&mut told, 4, 40_000);
        // What nobody can tell of is the agent's, and stays as large.
        let held = told.held(&told.requests[0]);
        assert_eq!((held[0], held[1]), (20_000., 5_000.));
        let held = told.held(&told.requests[1]);
        assert_eq!((held[0], held[1], held[5]), (20_000., 5_000., 15_000.));
        // Counted as more than there was, all of it is less.
        told.cut(5, None, &[]);
        told.piece(5, Kind::Talk, "Summary", Size::Counted(30_000.));
        asks(&mut told, 6, 40_000);
        asks(&mut told, 7, 20_000);
        let held = told.held(&told.requests[3]);
        assert!(close(held.iter().sum(), 20_000.), "{held:?}");
        assert!(close(held[6], 15_000.));
    }

    /// Two letters are never a page, however much of a request nobody can tell of.
    #[test]
    fn what_nobody_can_tell_of_is_the_agent_s() {
        let mut told = Told::default();
        let said = told.piece(1, Kind::Talk, "You", Size::Guessed(1.));
        told.is_said(said);
        asks(&mut told, 2, 120_000);
        assert!(told.held(&told.requests[0])[6] < 2.);
        // Also later, as tools come that no record tells of.
        told.piece(3, Kind::Talk, "You", Size::Guessed(1_000.));
        asks(&mut told, 4, 160_000);
        let held = told.held(&told.requests[1]);
        assert!(
            close(held.iter().sum(), 160_000.) && held[6] < 2_010.,
            "{held:?}"
        );
        // A long text at the very beginning may be larger than its letters say.
        let mut told = Told::default();
        told.piece(1, Kind::Talk, "You", Size::Guessed(100_000.));
        asks(&mut told, 2, 230_000);
        let held = told.held(&told.requests[0]);
        assert_eq!((held[0], held[6]), (80_000., 150_000.));
    }

    #[test]
    fn a_compaction_leaves_nothing_of_before() {
        let mut told = Told::default();
        let call = told.piece(1, Kind::Files, "a.rs", Size::Guessed(1_000.));
        asks(&mut told, 2, 11_000);
        told.cut(2, Some(11_500.), &[]);
        // Its result came too late to be there.
        told.grows(call, Size::Guessed(50_000.));
        told.piece(3, Kind::Talk, "Summary", Size::Guessed(2_000.));
        assert_eq!(told.between(1)[0].to, None);
        asks(&mut told, 4, 12_000);
        assert_eq!(told.held(&told.requests[1])[4], 0.);
        let cut = told.between(2)[0];
        assert_eq!(
            (cut.after, cut.from, cut.to),
            (1, Some(11_500.), Some(12_000.))
        );
        let carried = told.carried(&told.requests[1]);
        assert_eq!(names(&carried.begins), ["Summary"]);
        assert!(carried.came.is_empty());
    }

    /// Of a call and its result it may keep both, one of them or none.
    #[test]
    fn what_a_compaction_keeps_is_still_there() {
        let mut told = Told::default();
        let gone = told.piece(1, Kind::Files, "a.rs", Size::Guessed(1_000.));
        told.grows(gone, Size::Guessed(1_000.));
        asks(&mut told, 2, 12_000);
        let from = told.place();
        let kept = told.piece(3, Kind::Commands, "Build", Size::Guessed(100.));
        let call = told.place();
        told.grows(kept, Size::Guessed(3_000.));
        let result = told.place();
        asks(&mut told, 4, 15_000);
        told.cut(5, None, &[(from, call), (call, result)]);
        told.piece(5, Kind::Talk, "Summary", Size::Guessed(2_000.));
        asks(&mut told, 6, 15_100);
        let carried = told.carried(&told.requests[2]);
        assert_eq!(names(&carried.begins), ["Build", "Summary"]);
        assert!(close(carried.begins[0].1, 3_100.), "{:?}", carried.begins);
        assert!(close(told.held(&told.requests[2])[5], 3_100.));
        // Of a size nobody said it is the last request's.
        assert_eq!(told.between(3)[0].from, Some(15_000.));
    }

    /// What came of a call after a request is none of what that held.
    #[test]
    fn a_result_is_carried_by_the_request_after_it() {
        let mut told = Told::default();
        told.piece(1, Kind::Talk, "You", Size::Guessed(100.));
        // Its model calls, and only then its provider says how much it was asked with.
        let asked = told.asks();
        let call = told.piece(2, Kind::Memory, "tides", Size::Guessed(50.));
        told.request(asked, 3, 10_100);
        told.grows(call, Size::Guessed(1_000.));
        assert_eq!(told.held(&told.requests[0])[3], 0.);
        assert_eq!(told.carried(&told.requests[0]).came.len(), 0);
        let begins = told.carried(&told.requests[0]).begins;
        assert_eq!(names(&begins), ["You"]);
        asks(&mut told, 4, 11_150);
        let carried = told.carried(&told.requests[1]);
        assert_eq!(names(&carried.came), ["tides"]);
        assert!(close(carried.came[0].1, 1_050.));
        // What it held before that stays as it was.
        told.grows(call, Size::Guessed(500.));
        assert!(close(told.carried(&told.requests[1]).came[0].1, 1_050.));
    }

    /// Tools that were there as a chat began may be gone after a compaction, or others come.
    #[test]
    fn the_agent_itself_is_measured_with_each_stretch() {
        let mut told = Told::default();
        told.piece(1, Kind::Talk, "You", Size::Guessed(1_000.));
        asks(&mut told, 2, 230_000);
        told.cut(3, None, &[]);
        told.piece(3, Kind::Talk, "Summary", Size::Guessed(6_000.));
        asks(&mut told, 4, 56_000);
        told.piece(5, Kind::Files, "a.rs", Size::Guessed(100_000.));
        asks(&mut told, 6, 156_000);
        let agent = told.requests.iter().map(|own| told.held(own)[0]);
        assert_eq!(agent.collect::<Vec<_>>(), [229_000., 50_000., 50_000.]);
    }

    /// How large an answer was its provider says once all of it is there, and maybe what came of it.
    #[test]
    fn an_answer_is_as_large_as_it_was_counted() {
        let mut told = Told::default();
        let asked = told.asks();
        let call = told.piece(1, Kind::Commands, "Build", Size::Guessed(100.));
        told.grows(call, Size::Guessed(2_000.));
        told.was(call, 40.);
        told.request(asked, 2, 10_000);
        asks(&mut told, 3, 12_040);
        let held = told.held(&told.requests[1]);
        assert!(
            close(held[5], 2_040.) && close(held[0], 10_000.),
            "{held:?}"
        );
        told.cut(4, None, &[]);
        told.was(call, 900.);
        assert_eq!(told.counted, Held::default());
    }

    #[test]
    fn a_piece_goes_with_what_it_turned_out_to_be() {
        let mut told = Told::default();
        let call = told.piece(1, Kind::Commands, "Script", Size::Guessed(500.));
        told.becomes(call, Kind::Files, "a.rs", None);
        asks(&mut told, 2, 10_500);
        let held = told.held(&told.requests[0]);
        assert_eq!((held[4], held[5]), (500., 0.));
    }

    #[test]
    fn a_chat_that_went_back_goes_on_from_there() {
        let whole = |further: bool| {
            let mut told = Told::default();
            let call = told.piece(1, Kind::Files, "a.rs", Size::Guessed(1_000.));
            asks(&mut told, 2, 11_000);
            let place = told.place();
            if further {
                told.grows(call, Size::Guessed(700.));
                told.piece(3, Kind::Commands, "Build", Size::Guessed(9_000.));
                asks(&mut told, 4, 30_000);
                told.cut(5, None, &[]);
                asks(&mut told, 6, 12_000);
                told.goes_back(place);
            }
            told.piece(7, Kind::Talk, "You", Size::Guessed(300.));
            asks(&mut told, 8, 11_300);
            told
        };
        let (own, plain) = (whole(true), whole(false));
        assert_eq!((own.requests.len(), own.cuts.len()), (2, 0));
        for at in 0..2 {
            let held = |told: &Told| told.held(&told.requests[at]);
            assert_eq!(held(&own), held(&plain));
        }
        let names_of = |told: &Told| {
            let carried = told.carried(&told.requests[1]);
            let all = carried.begins.iter().chain(&carried.came);
            all.map(|(own, size)| (own.name.clone(), size.round()))
                .collect::<Vec<_>>()
        };
        assert_eq!(names_of(&own), names_of(&plain));
    }

    /// What was queued while its agent worked says when it was written, and comes with the next request.
    #[test]
    fn what_was_written_before_comes_as_it_is_told() {
        let mut told = Told::default();
        asks(&mut told, 50, 10_000);
        told.piece(20, Kind::Talk, "You", Size::Guessed(10.));
        assert_eq!(told.pieces[0].time, 50);
    }
}
