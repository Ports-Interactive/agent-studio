//! What a chat's context held along its replies, by kind: told by the computer that runs the chat from the
//! record its CLI keeps (`context_history` in the core), asked for as the tab shows and again as the chat goes
//! on. Where there is no record, as for Gemini, the sizes its replies saved tell how full it was.
use super::super::{Of, memory::Home};
use crate::{
    format::Millis,
    model::{HasModel, Message, message::Compaction},
    ui::made_of,
};
use gpui_kit::{App, SharedString};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, rc::Rc, time::Duration};

/// How many kinds there are of what a context holds.
pub const KINDS: usize = 7;
/// Tokens by kind, in the order of `NAMES`.
pub type Kinds = [u64; KINDS];

/// Each kind by what the sheets call it, its name and its icon.
pub const NAMES: [(&str, &str, &str); KINDS] = [
    ("agent", "Agent and tools", "bot"),
    ("instructions", "Instructions", "file-text"),
    ("skills", "Skills", "sparkles"),
    ("memory", "Memories", "brain"),
    ("files", "Files", "files"),
    ("commands", "Commands", "terminal"),
    ("talk", "Conversation", "message-circle"),
];
/// Which of them is what was said, and from which on none stays as a chat is compacted.
pub const TALK: usize = 6;
const FILES: usize = 4;

/// Whether what lay there at first of that kind stays as a chat is compacted.
pub fn stays(kind: usize) -> bool {
    kind < FILES
}

/// What a summary takes with all that is told again beside it, and at least.
const SUMMARY: [f64; 2] = [22_000., 6_000.];

/// How long a first answer may take before the sizes the replies saved stand in for it.
const SLOW: Duration = Duration::from_millis(400);
/// How long after an answer the next question waits: a reply that runs may ask its model often.
const PACE: Duration = Duration::from_millis(1_500);
/// How long after one that failed the same is asked again, while the tab shows.
const AGAIN: Duration = Duration::from_secs(15);
/// Of how many chats what they held is kept, for whoever comes back to one.
const KEPT: usize = 8;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct History {
    /// The window of its model, where its record says that.
    pub window: Option<u64>,
    pub replies: Vec<Along>,
    pub one: Option<One>,
}

/// What the context held along a reply.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Along {
    pub requests: usize,
    /// How far into its requests from 0 to 1, how many milliseconds into the reply, and what was there.
    pub points: Vec<(f64, i64, Kinds)>,
    pub cuts: Vec<Cut>,
}

/// A compaction, by how far into the requests of its reply it was. It was `from` nothing where nobody knows how much there
/// was.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cut {
    pub at: f64,
    pub from: u64,
    pub to: Option<u64>,
}

/// What the context is made of as a reply left it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct One {
    /// What was there before the first word, or since the last compaction.
    pub begins: Vec<Part>,
    /// What each reply before it left there.
    pub before: Vec<(usize, Kinds)>,
    /// What the reply itself brought.
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Part {
    pub kind: usize,
    pub name: SharedString,
    pub path: Option<SharedString>,
    pub size: u64,
    pub count: usize,
    /// How far into the reply the first of them came, in milliseconds.
    pub at: Option<i64>,
}

/// All of `kinds`.
pub fn whole(kinds: &Kinds) -> u64 {
    kinds.iter().sum()
}

impl History {
    /// What was there as the reply at `at` ended, or as the last one before it did that asked its model
    /// anything, where that was not compacted since.
    pub fn at_end_of(&self, at: usize) -> Option<&Kinds> {
        let upto = self.replies.get(..=at).unwrap_or(&self.replies);
        let mut asked = upto.iter().enumerate().rev();
        let (last, (.., kinds)) = asked.find_map(|(at, own)| Some((at, own.points.last()?)))?;
        (last == at || !self.is_cut_after(last, at)).then_some(kinds)
    }

    /// Whether the chat was compacted after the last request of the reply at `last` and before that at `upto` was over.
    fn is_cut_after(&self, last: usize, upto: usize) -> bool {
        let Some(own) = self.replies.get(last) else {
            return false;
        };
        let ends = own.points.last().map_or(0., |(share, ..)| *share);
        let next = self.replies.iter().take(upto + 1).skip(last + 1);
        // Nothing of a reply came after the end of it.
        let is_later = |cut: &Cut| cut.at > ends || cut.at >= 1.;
        own.cuts.iter().any(is_later) || next.flat_map(|own| &own.cuts).next().is_some()
    }

    /// Whether it is known what was there as the reply at `at` ended, or what is there now where that `is_last`: a
    /// compaction at its end leaves what nobody has measured yet.
    pub fn knows(&self, at: usize, is_last: bool) -> bool {
        let is_known = self.at_end_of(at).is_some();
        is_known && !(is_last && self.is_cut_after(at, at))
    }

    /// The most there ever was, in tokens.
    pub fn most(&self) -> u64 {
        let points = self.replies.iter().flat_map(|own| &own.points);
        let cuts = self.replies.iter().flat_map(|own| &own.cuts);
        let points = points.map(|(.., kinds)| whole(kinds));
        points.chain(cuts.map(|cut| cut.from)).max().unwrap_or(0)
    }

    /// The first compaction after `share` of the reply at `reply`, by its own reply.
    pub fn cut_after(&self, reply: usize, share: f64) -> Option<(usize, f64)> {
        let mut replies = self.replies.iter().enumerate().skip(reply);
        replies.find_map(|(at, own)| {
            let mut cuts = own.cuts.iter();
            // Nothing of a reply came after the end of it.
            let is_later = |cut: &&Cut| at > reply || cut.at > share + 1e-6 || cut.at >= 1.;
            let later = cuts.find(is_later)?;
            Some((at, later.at))
        })
    }

    /// What compacting this chat left in it on average, and how often that was.
    pub fn leaves(&self) -> Option<f64> {
        let cuts = self.replies.iter().flat_map(|own| &own.cuts);
        let left: Vec<u64> = cuts.filter_map(|cut| cut.to).collect();
        (!left.is_empty()).then(|| left.iter().sum::<u64>() as f64 / left.len() as f64)
    }

    /// What the sizes its replies saved tell of a chat, without their kinds.
    fn saved(messages: &[Message]) -> Self {
        let mut own = Self::default();
        for message in messages.iter().filter(|own| own.is_reply()) {
            let usage = message.usage.as_ref();
            let tokens = usage.and_then(|usage| usage.context_input);
            // Codex says nothing of how much there was: as much as was measured last, at least.
            let mut before = own.replies.iter().rev();
            let before = before.find_map(|own| Some(whole(&own.points.last()?.2)));
            if message.compact {
                // One that only compacted the chat did so after the reply before it.
                if let (Some(done), Some(last)) =
                    (compactions(message).next(), own.replies.last_mut())
                {
                    let from = done.pre_tokens.or(before).unwrap_or(0);
                    last.cuts.push(Cut {
                        at: 1.,
                        from,
                        to: None,
                    });
                }
                continue;
            }
            let took = message.duration_ms.unwrap_or(0.).max(0.) as i64;
            let mut kinds = Kinds::default();
            kinds[TALK] = tokens.unwrap_or(0.).max(0.) as u64;
            let many = compactions(message).count() as f64 + 1.;
            let cuts = compactions(message).enumerate().map(|(at, own)| {
                Cut {
                    at: (at + 1) as f64 / many,
                    // None where nobody ever said.
                    from: own.pre_tokens.or(before).unwrap_or(0),
                    to: None,
                }
            });
            let ends = tokens.map(|_| (1., took, kinds));
            own.replies.push(Along {
                // About as many as it had calls, each of which ends a request.
                requests: message.tools().count() + 1,
                points: ends.into_iter().collect(),
                cuts: cuts.collect(),
            });
        }
        own
    }
}

impl Along {
    /// How far into its requests something was, `ms` into the reply.
    pub fn share_at(&self, ms: Option<u64>) -> f64 {
        let Some(ms) = ms.map(|ms| ms as f64) else {
            return 0.;
        };
        let after = self.points.iter().position(|(_, at, _)| *at as f64 >= ms);
        let place = |at: usize| (self.points[at].0, self.points[at].1 as f64);
        match after {
            Some(0) => place(0).0.min(1.),
            Some(after) => {
                let ((from, began), (to, ended)) = (place(after - 1), place(after));
                let along = (ms - began) / (ended - began).max(1.);
                from + (to - from) * along.clamp(0., 1.)
            }
            // After its last request, or of a reply that asked nothing.
            None => self.points.last().map_or(0.5, |(share, ..)| *share),
        }
    }
}

/// The compactions of a reply that came to their end.
fn compactions(message: &Message) -> impl Iterator<Item = &Compaction> {
    let all = message.compactions.iter();
    all.filter(|own| own.status == "complete")
}

/// How often the chat was compacted by the end of each of its replies, with what did nothing else right after it.
fn cuts_by(messages: &[Message]) -> Vec<usize> {
    let (mut all, mut cuts) = (Vec::new(), 0);
    for message in messages.iter().filter(|own| own.is_reply()) {
        cuts += compactions(message).count();
        match message.compact {
            false => all.push(cuts),
            true => all.last_mut().into_iter().for_each(|last| *last = cuts),
        }
    }
    all
}

/// What is known of a chat, by which replies that was asked, and how often it was compacted by the end of each then.
#[derive(Default)]
pub struct Known {
    replies: Vec<SharedString>,
    cuts: Vec<usize>,
    history: Rc<History>,
    /// Its CLI's record told it, rather than what its replies saved.
    told: bool,
    /// What each reply that was lit left there. None of one whose record says nothing of that. Beside that a number of what
    /// the chat was as that was asked, and how often it was compacted by the end of that reply.
    ones: HashMap<SharedString, (u64, usize, Option<Rc<One>>)>,
    /// When it was asked about last, among all of them.
    turn: u64,
    /// What the last question was about, which of all it was, and whether its answer is yet to come. The next is asked
    /// once it had its time.
    asked: Option<u64>,
    nth: u64,
    is_open: bool,
    rests: bool,
    /// The first answer takes its time.
    slow: bool,
    trouble: Option<SharedString>,
}

/// What a chat's context held, for whoever draws it.
#[derive(Clone)]
pub struct Held {
    /// Of the chat's replies in their order, or of the first of them where more came since.
    pub history: Rc<History>,
    pub told: bool,
    /// What is told of the end of the lit reply is so still: not once the chat was compacted by then, or that went on
    /// without any news of it. What its replies saved tells of that then, and a number of how often it was.
    pub holds: bool,
    since: Option<Rc<History>>,
    pub cuts: u64,
    /// What it is made of as the lit reply left it, once that is known, and whether that was told of the chat as it is now.
    pub one: Option<Rc<One>>,
    pub is_of_now: bool,
    pub trouble: Option<SharedString>,
    /// Nothing is known yet, which it is in a moment.
    pub comes: bool,
    /// Something was asked that is yet to be answered, or to be asked.
    pub waits: bool,
}

impl Held {
    /// What tells when the chat was compacted, up to now.
    pub fn compacted(&self) -> &History {
        self.since.as_ref().unwrap_or(&self.history)
    }
}

/// The replies of the chat that have a place of their own in it: one that only compacted it has none. What that
/// did stands at the end of the one before it.
pub fn replies(messages: &[Message]) -> Vec<&Message> {
    let all = messages.iter();
    all.filter(|own| own.is_reply() && !own.compact).collect()
}

/// When a reply began, in milliseconds since 1970.
fn began(message: &Message) -> Millis {
    crate::format::parse(&message.created_at).unwrap_or(0)
}

/// A number of what a reply left in the context, which is another as it goes on.
fn left_by(reply: &Message) -> u64 {
    let usage = reply.usage.as_ref();
    let tokens = usage.and_then(|usage| usage.context_input);
    let cuts = compactions(reply).count();
    made_of((reply.is_running(), tokens.map(f64::to_bits), cuts))
}

/// What the chat's context held along its replies, with the one at `lit` told in full.
pub fn held(of: &Of, lit: Option<usize>, cx: &mut App) -> Held {
    let chat = of.chat.read(cx);
    let own = replies(&chat.messages);
    let ids: Vec<SharedString> = own.iter().map(|own| own.id.clone()).collect();
    let id = lit.and_then(|at| ids.get(at)).cloned();
    let left = lit.and_then(|at| own.get(at)).map(|own| left_by(own));
    let now = (chat.messages.last().map(left_by), left);
    let cuts = cuts_by(&chat.messages);
    let runs = lit
        .and_then(|at| own.get(at))
        .is_some_and(|own| own.is_running());
    let account = own.last().and_then(|own| own.settings.as_ref());
    let account = account.and_then(|own| own.connection_id.clone());
    let starts: Vec<Millis> = own.iter().map(|own| began(own)).collect();
    let home = Home::of(of, account.as_deref(), cx);
    // What the chat is now, whichever of its replies is lit.
    let state = made_of((&ids, now, &account, &home.environment));
    let version = made_of((state, &id));
    let asks = {
        let known = of.side.read(cx).context.chats.get(&of.id);
        known.is_none_or(|known| known.asked != Some(version) && !known.rests)
    };
    if asks && !ids.is_empty() {
        let lit = lit.map(|at| (at, state));
        ask(
            of,
            &home,
            (version, ids.clone(), starts),
            lit,
            cuts.clone(),
            cx,
        );
    }
    let known = of.side.read(cx).context.chats.get(&of.id);
    let none = Known::default();
    let known = known.unwrap_or(&none);
    let one = id.and_then(|id| known.ones.get(&id)).cloned();
    let one = one.filter(|(_, own, _)| lit.and_then(|at| cuts.get(at)) == Some(own));
    let (was, _, one) = one.unwrap_or_default();
    let holds = lit.is_some_and(|at| match known.cuts.get(at) {
        Some(own) => cuts.get(at) == Some(own),
        // The next one goes on with what the last left, until more is told of it.
        None => runs && at == known.cuts.len() && cuts.get(at) == known.cuts.last(),
    });
    let is_of_now = one.is_some() && was == state;
    let trouble = known.trouble.clone();
    let waits = known.is_open || known.asked != Some(version);
    // Told of other replies than there are, as after one was taken back.
    let is_of = ids.starts_with(&known.replies) && !known.replies.is_empty();
    let comes = waits && !known.slow && !is_of;
    let saved = |cx: &App| Rc::new(History::saved(&of.chat.read(cx).messages));
    let cuts = made_of(&cuts);
    if known.told && is_of {
        return Held {
            history: known.history.clone(),
            told: true,
            holds,
            since: (!holds).then(|| saved(cx)),
            cuts,
            one,
            is_of_now,
            trouble,
            comes: false,
            waits,
        };
    }
    Held {
        history: if comes { Rc::default() } else { saved(cx) },
        told: false,
        holds: true,
        since: None,
        cuts,
        one: None,
        is_of_now: false,
        trouble,
        comes,
        waits,
    }
}

fn ask(
    of: &Of,
    home: &Home,
    (version, ids, starts): (u64, Vec<SharedString>, Vec<Millis>),
    lit: Option<(usize, u64)>,
    cuts: Vec<usize>,
    cx: &mut App,
) {
    let one = lit.map(|(at, _)| at);
    let request = json!({
        "op": "history", "conversationId": of.id, "replies": starts, "one": one,
    });
    let args = json!({ "environmentId": home.environment, "request": request });
    let client = cx.model().client.clone();
    let asked = client.at::<Option<History>>(&home.host, "manage_context_files", args);
    let id = of.id.clone();
    of.side.update(cx, |side, cx| {
        side.context.asks += 1;
        let nth = side.context.asks;
        let known = kept(&mut side.context.chats, &id);
        (known.asked, known.nth) = (Some(version), nth);
        (known.is_open, known.rests) = (true, true);
        let is_first = known.replies.is_empty();
        if is_first {
            let id = id.clone();
            cx.spawn(async move |side, cx| {
                cx.background_executor().timer(SLOW).await;
                let _ = side.update(cx, |side, cx| {
                    let known = side.context.chats.get_mut(&id);
                    if let Some(known) = known.filter(|known| known.is_open) {
                        known.slow = true;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.spawn(async move |side, cx| {
            let answer = asked.await;
            let is_failed = answer.is_err();
            // Of a chat that made room for others meanwhile this may be no answer to what was asked last.
            let _ = side.update(cx, |side, cx| {
                if let Some(known) = side.context.asked(&id, nth) {
                    known.takes((ids, cuts), lit, answer);
                    cx.notify();
                }
            });
            cx.background_executor().timer(PACE).await;
            let _ = side.update(cx, |side, cx| {
                if let Some(known) = side.context.asked(&id, nth) {
                    known.rests = false;
                    // The chat may have gone on meanwhile, which only a drawing of it tells.
                    cx.notify();
                }
            });
            if !is_failed {
                return;
            }
            cx.background_executor().timer(AGAIN).await;
            let _ = side.update(cx, |side, cx| {
                if let Some(known) = side.context.asked(&id, nth) {
                    known.asked = None;
                    cx.notify();
                }
            });
        })
        .detach();
    });
}

/// What is known of the chat `id`, which is asked about now, beside those that were before it.
fn kept<'a>(chats: &'a mut HashMap<SharedString, Known>, id: &SharedString) -> &'a mut Known {
    let turn = chats.values().map(|own| own.turn).max().unwrap_or(0) + 1;
    chats.entry(id.clone()).or_default().turn = turn;
    while chats.len() > KEPT {
        let first = chats.iter().min_by_key(|(_, own)| own.turn);
        let first = first.map(|(id, _)| id.clone()).expect("more than are kept");
        chats.remove(&first);
    }
    chats.get_mut(id).expect("the last of them")
}

impl Known {
    /// Whether the last thing asked about it was the question `nth` of all.
    pub fn is_asked(&self, nth: u64) -> bool {
        self.nth == nth
    }

    fn takes(
        &mut self,
        (ids, cuts): (Vec<SharedString>, Vec<usize>),
        lit: Option<(usize, u64)>,
        answer: Result<Option<History>, String>,
    ) {
        self.is_open = false;
        let own = match answer {
            Ok(own) => own,
            Err(error) => {
                // What it told before stands.
                self.trouble = Some(error.into());
                self.slow = true;
                return;
            }
        };
        self.trouble = None;
        self.told = own.is_some();
        let mut own = own.unwrap_or_default();
        if let Some((at, state)) = lit
            && let (Some(id), Some(cuts)) = (ids.get(at), cuts.get(at))
        {
            let one = own.one.take().map(Rc::new);
            self.ones.insert(id.clone(), (state, *cuts, one));
        }
        self.ones.retain(|id, _| ids.contains(id));
        (self.replies, self.cuts) = (ids, cuts);
        if *self.history != own {
            self.history = Rc::new(own);
        }
    }
}

// ── What is there as a reply left it ────────────────────────────────────

/// What a kind takes: what lay there before the reply, what that brought, and what of all a compaction
/// leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub before: u64,
    pub mine: u64,
    pub stays: u64,
}

impl Share {
    pub fn all(self) -> u64 {
        self.before + self.mine
    }
}

pub type Shares = [Share; KINDS];

/// What each kind takes as the reply at `lit` left it.
pub fn shares(held: &Held, lit: usize) -> Shares {
    let mut shares = Shares::default();
    if let Some(one) = &held.one {
        for part in one.begins.iter().filter(|part| part.kind < KINDS) {
            let own = &mut shares[part.kind];
            own.before += part.size;
            own.stays += if stays(part.kind) { part.size } else { 0 };
        }
        for (_, kinds) in &one.before {
            for (own, size) in shares.iter_mut().zip(kinds) {
                own.before += size;
            }
        }
        for part in one.parts.iter().filter(|part| part.kind < KINDS) {
            shares[part.kind].mine += part.size;
        }
    } else if let Some(kinds) = held.history.at_end_of(lit).filter(|_| held.told) {
        for (own, size) in shares.iter_mut().zip(kinds) {
            own.before = *size;
        }
    }
    shares
}

/// A piece of a kind, as its list and the map of it have one.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub name: SharedString,
    pub path: Option<SharedString>,
    pub size: u64,
    pub count: usize,
    pub at: Option<i64>,
    /// The lit reply brought it.
    pub mine: bool,
    /// Which reply before it left all of this there.
    pub reply: Option<usize>,
    /// It lay there before the first word.
    pub first: bool,
}

/// The pieces of the kind `kind`, the largest first.
pub fn pieces(one: &One, kind: usize) -> Vec<Piece> {
    let of = |part: &Part, mine: bool| Piece {
        name: part.name.clone(),
        path: part.path.clone(),
        size: part.size,
        count: part.count.max(1),
        at: part.at,
        mine,
        reply: None,
        first: !mine,
    };
    let begins = one.begins.iter().filter(|part| part.kind == kind);
    let before = one.before.iter().filter(|(_, kinds)| kinds[kind] > 0);
    let before = before.map(|(reply, kinds)| Piece {
        name: format!("Reply {}", reply + 1).into(),
        path: None,
        size: kinds[kind],
        count: 1,
        at: None,
        mine: false,
        reply: Some(*reply),
        first: false,
    });
    let own = begins.map(|part| of(part, false)).chain(before);
    let own = own.chain(
        one.parts
            .iter()
            .filter(|part| part.kind == kind)
            .map(|part| of(part, true)),
    );
    let mut all: Vec<Piece> = own.filter(|piece| piece.size > 0).collect();
    all.sort_by_key(|piece| std::cmp::Reverse(piece.size));
    all
}

/// What a compaction would leave of `shares`: what was there before the first word, and a summary of all else. With
/// that the last ones of this chat left as much as they did, and it is never more than half of what it is of.
pub fn left(history: &History, shares: &Shares) -> f64 {
    let total: u64 = shares.iter().map(|own| own.all()).sum();
    let start: u64 = shares.iter().map(|own| own.stays).sum();
    let start = start as f64;
    let [usual, least] = SUMMARY;
    let summary = history.leaves().map_or(usual, |left| left - start);
    start + summary.max(least).min((total as f64 - start) / 2.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn along(points: serde_json::Value, cuts: serde_json::Value) -> Along {
        serde_json::from_value(json!({ "requests": 4, "points": points, "cuts": cuts })).unwrap()
    }

    fn history() -> History {
        let kinds = |talk: u64| json!([10, 0, 0, 0, 0, 0, talk]);
        History {
            window: Some(1000),
            replies: vec![
                along(
                    json!([[0.25, 100, kinds(90)], [0.75, 300, kinds(190)]]),
                    json!([]),
                ),
                Along::default(),
                along(
                    json!([[0.25, 0, kinds(290)], [0.75, 1000, kinds(40)]]),
                    json!([{ "at": 0.5, "from": 400, "to": 50 }]),
                ),
            ],
            one: None,
        }
    }

    #[test]
    fn a_moment_of_a_reply_stands_among_its_requests() {
        let own = &history().replies[0];
        let share = |ms: u64| own.share_at(Some(ms));
        assert_eq!((share(0), share(100)), (0.25, 0.25));
        assert_eq!((share(200), share(300)), (0.5, 0.75));
        assert_eq!((share(9_000), own.share_at(None)), (0.75, 0.));
        assert_eq!(Along::default().share_at(Some(5)), 0.5);
    }

    #[test]
    fn what_was_looked_up_stays_until_the_next_compaction() {
        let own = history();
        assert_eq!(own.cut_after(0, 0.9), Some((2, 0.5)));
        assert_eq!(own.cut_after(2, 0.25), Some((2, 0.5)));
        assert_eq!(own.cut_after(2, 0.5), None);
        // One that only compacted the chat did so after all that the reply before it looked up.
        let mut ended = history();
        let cut = Cut {
            at: 1.,
            ..Cut::default()
        };
        ended.replies[0].cuts.push(cut);
        assert_eq!(ended.cut_after(0, 1.), Some((0, 1.)));
        // What is there after a compaction nobody knows until something is asked, nor what a reply had that asked nothing.
        let known = |own: &History| [0, 1].map(|at| own.at_end_of(at).is_some());
        assert_eq!(
            (known(&history()), known(&ended)),
            ([true, true], [true, false])
        );
        assert!(ended.knows(0, false) && !ended.knows(0, true) && !ended.knows(1, true));
        assert!(own.knows(0, true) && own.knows(1, true) && own.knows(2, true));
        // The most there was is where it was compacted, which no request told.
        assert_eq!(own.most(), 400);
        assert_eq!(own.leaves(), Some(50.));
        // A reply that asked nothing has what the one before it left.
        assert_eq!(own.at_end_of(1).map(whole), Some(200));
        assert_eq!(own.at_end_of(2).map(whole), Some(50));
    }

    #[test]
    fn what_a_reply_left_is_told_by_kind_and_by_piece() {
        let one: One = serde_json::from_value(json!({
            "begins": [
                { "kind": 0, "name": "System prompt and tools", "size": 30, "count": 1 },
                { "kind": 6, "name": "Summary", "size": 7, "count": 1 },
            ],
            "before": [[0, [0, 0, 0, 5, 0, 0, 4]]],
            "parts": [
                { "kind": 3, "name": "wind", "path": "/m/wind.md", "size": 9, "count": 2, "at": 40 },
                { "kind": 5, "name": "cargo test", "size": 80, "count": 3, "at": 50 },
            ],
        }))
        .unwrap();
        let held = Held {
            history: Rc::new(history()),
            told: true,
            holds: true,
            since: None,
            cuts: 0,
            one: Some(Rc::new(one.clone())),
            is_of_now: true,
            trouble: None,
            comes: false,
            waits: false,
        };
        let own = shares(&held, 1);
        let told = |at: usize| (own[at].before, own[at].mine, own[at].stays);
        assert_eq!((told(0), told(3)), ((30, 0, 30), (5, 9, 0)));
        assert_eq!((told(5), told(6)), ((0, 80, 0), (11, 0, 0)));
        let of = |kind: usize| {
            let own = pieces(&one, kind).into_iter();
            own.map(|own| (own.name.to_string(), own.size, own.mine))
                .collect::<Vec<_>>()
        };
        let named = |name: &str, size: u64, mine: bool| (name.to_owned(), size, mine);
        assert_eq!(of(3), [named("wind", 9, true), named("Reply 1", 5, false)]);
        assert_eq!(
            of(6),
            [named("Summary", 7, false), named("Reply 1", 4, false)]
        );
        // What a compaction leaves is what the last ones did, and never more than a half of what goes beside what stays.
        assert_eq!(left(&held.history, &own), 30. + 105. / 2.);
        let large = Shares::from(std::array::from_fn(|at| Share {
            before: 100_000,
            mine: 0,
            stays: if at == 0 { 50_000 } else { 0 },
        }));
        assert_eq!(left(&History::default(), &large), 72_000.);
        assert_eq!(left(&held.history, &large), 56_000.);
        // Before that is known the picture's last point tells the kinds.
        let held = Held { one: None, ..held };
        assert_eq!(shares(&held, 1)[6].before, 190);
    }

    #[test]
    fn an_answer_that_fails_leaves_what_was_told() {
        let ids = |all: &[&'static str]| all.iter().map(|id| (*id).into()).collect::<Vec<_>>();
        let mut known = Known::default();
        let mut own = history();
        own.one = Some(One::default());
        known.takes(
            (ids(&["a", "b", "c"]), vec![1; 3]),
            Some((1, 7)),
            Ok(Some(own)),
        );
        let of = |known: &Known, id: &str| {
            let own = known.ones.get(id);
            own.map(|(state, _, one)| (*state, one.is_some()))
        };
        assert!(known.told && known.history.one.is_none());
        // It is of the chat as that was then.
        assert_eq!((of(&known, "b"), of(&known, "c")), (Some((7, true)), None));
        known.takes(
            (ids(&["a", "b", "c"]), vec![1; 3]),
            Some((0, 8)),
            Ok(Some(history())),
        );
        assert_eq!(of(&known, "a"), Some((8, false)), "its record says nothing");
        known.takes(
            (ids(&["a"]), vec![2; 3]),
            Some((0, 9)),
            Err("It is off.".into()),
        );
        assert_eq!((known.replies.len(), known.told), (3, true));
        assert_eq!(known.trouble.as_deref(), Some("It is off."));
        assert_eq!(
            (of(&known, "a"), of(&known, "b")),
            (Some((8, false)), Some((7, true)))
        );
        // The replies after the first were taken back.
        known.takes((ids(&["a", "b"]), vec![2; 3]), None, Ok(None));
        assert!(!known.told && known.trouble.is_none());
    }

    /// What a reply that runs left there is told as something else than what it left in the end.
    #[test]
    fn a_reply_that_went_on_left_something_else() {
        let left = |status: &str, tokens: u64| {
            let own = json!({ "id": "r", "role": "assistant", "status": status, "blocks": [],
                "createdAt": "2026-12-27T10:00:00.000Z", "usage": { "contextInput": tokens } });
            left_by(&serde_json::from_value(own).unwrap())
        };
        assert_eq!(left("complete", 900), left("complete", 900));
        assert_ne!(left("running", 900), left("complete", 900));
        assert_ne!(left("complete", 900), left("complete", 901));
    }

    /// Where no record tells of it a chat was compacted all the same, also by a reply that did nothing else.
    #[test]
    fn what_replies_saved_tells_of_every_compaction() {
        let reply = |more: serde_json::Value| -> Message {
            let mut own = json!({ "id": "r", "role": "assistant", "status": "complete",
                "createdAt": "2026-12-27T10:00:00.000Z", "blocks": [] });
            let more = more.as_object().unwrap().clone();
            own.as_object_mut().unwrap().extend(more);
            serde_json::from_value(own).unwrap()
        };
        let full = |tokens: u64| json!({ "contextInput": tokens });
        let done = |more: serde_json::Value| {
            let mut own =
                json!({ "id": "c", "revision": 1, "status": "complete", "trigger": "manual" });
            own.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            json!([own])
        };
        let all = [
            reply(json!({ "usage": full(100) })),
            reply(json!({ "compact": true, "compactions": done(json!({})) })),
            reply(json!({ "usage": full(20), "compactions": done(json!({ "preTokens": 150 })) })),
            reply(json!({ "compact": true, "compactions": [] })),
        ];
        let own = History::saved(&all);
        let cuts = |at: usize| {
            let own = own.replies[at].cuts.iter();
            own.map(|cut| (cut.at, cut.from)).collect::<Vec<_>>()
        };
        assert_eq!(own.replies.len(), 2);
        assert_eq!((cuts(0), cuts(1)), (vec![(1., 100)], vec![(0.5, 150)]));
        // What was looked up before it is gone.
        assert_eq!(own.cut_after(0, 0.4), Some((0, 1.)));
        // One that asked nothing after that has none of what was there before, also where nobody said how much that was.
        let [asked, cut, ..] = &all;
        let left = |all: &[Message]| {
            let own = History::saved(all);
            [0, 1].map(|at| own.at_end_of(at).map(whole))
        };
        let nothing = reply(json!({}));
        assert_eq!(
            left(&[asked.clone(), cut.clone(), nothing]),
            [Some(100), None]
        );
        // A first one that is compacted, of which nobody says how much there was, has its mark all the same.
        let first = History::saved(&[reply(json!({ "compactions": done(json!({})) }))]);
        assert_eq!((first.replies[0].cuts.len(), first.most()), (1, 0));
        // What was measured after that is none of it, and one that compacts the chat later has its mark as well.
        let measured = reply(json!({ "usage": full(25), "compactions": done(json!({})) }));
        for some in [vec![measured], vec![reply(json!({})), all[1].clone()]] {
            let own = History::saved(&some);
            assert_eq!(super::super::graph::compactions(&own, 0), ", compacted");
        }
        let by_the_end = [&all[0], &all[1], &all[2], &all[3], &reply(json!({}))].map(Clone::clone);
        assert_eq!(cuts_by(&by_the_end), [1, 2, 2]);
        assert_eq!(cuts_by(&by_the_end[1..]), [2, 2]);
        let stopped = reply(json!({ "compactions": done(json!({})) }));
        assert_eq!(left(&[asked.clone(), stopped]), [Some(100), None]);
    }

    /// Asked again word for word, as of a chat that made room for others meanwhile, it has no use for the first answer.
    #[test]
    fn an_answer_is_of_its_own_question() {
        let (mut shows, id) = (super::super::Shows::default(), SharedString::from("chat"));
        for nth in [1, 2] {
            let known = kept(&mut shows.chats, &id);
            (known.asked, known.nth) = (Some(7), nth);
        }
        assert!(shows.asked(&id, 1).is_none() && shows.asked(&id, 2).is_some());
    }

    #[test]
    fn the_chats_seen_last_are_kept() {
        let mut chats = HashMap::new();
        let id = |at: usize| SharedString::from(format!("chat-{at}"));
        for at in (0..KEPT).chain([0, KEPT, KEPT + 1]) {
            kept(&mut chats, &id(at)).told = true;
        }
        assert_eq!(chats.len(), KEPT);
        let gone = (0..KEPT + 2).filter(|at| !chats.contains_key(&id(*at)));
        assert_eq!(gone.collect::<Vec<_>>(), [1, 2]);
    }
}
