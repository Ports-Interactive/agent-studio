//! What the chat's context holds (asked for on 2026-12-28: "Could you unify the context and the memory tab on
//! the chat? Also can you unify the "this reply" with the "whole chat"? Also it's currently just a wall of
//! text, I would like it to be more visual"). The user picked each part from ways drawn over their own chats:
//! the context over time, or as areas; below it what the chat used, as pages or along its replies; one reply
//! lit in all of it; the line it compacts at, to be dragged; and what compacting would leave before it is done.
//! One of what it used opens as a page where the chat is (opened.rs).
mod areas;
mod before;
mod graph;
mod history;
mod limit;
mod pages;
mod plot;
mod tracks;
mod used;

pub use used::{Project, icon_of};

use super::{Of, Side, details, opened};
use crate::{
    chat::{go_to_moment, go_to_reply},
    composer,
    frame::At,
    kit::{Child, El, el, ib_of, icon, sliding_but_for, stands_as, tokens},
    look::arranged::Tab,
    model::{Chat, HasModel, Message},
    panels,
    ui::made_of,
    usage::panel::{Fill, Shown, Typed},
    work::{
        changes::path_key,
        known::{self, Along, Kind, Thing},
    },
};
use gpui_kit::{App, AppContext as _, Entity, IntoElement as _, SharedString, Window, px};
use history::{Held, KINDS, Known, NAMES, Piece, Share, Shares};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    hash::Hash,
    rc::Rc,
};
use used::Files;

/// How many pieces of a kind show until all are asked for.
const PIECES: usize = 6;
/// What of the panel's width is beside what stands in it.
const ASIDE: f32 = 28.;

#[derive(Default)]
pub struct Shows {
    /// As areas rather than over time, and what was used along the replies rather than as pages.
    areas: bool,
    tracks: bool,
    /// The kind that is looked into, and whether all its pieces show.
    kind: Option<usize>,
    all: bool,
    /// What the pointer is on among what was used, which the picture shows the moments of.
    over: Option<SharedString>,
    /// The places all of which shows.
    more: HashSet<SharedString>,
    /// The chats that are shown as compacting would leave them, each with what was done with its panel last by then:
    /// whoever goes elsewhere in that looks at it no more.
    before: HashMap<SharedString, u64>,
    /// Where the line of a chat is dragged to.
    limit: Option<limit::Drag>,
    /// The field for another size to compact at, by the chats one was opened in.
    sizes: HashMap<SharedString, Entity<Typed>>,
    /// What the chats seen last held, and how often that was asked.
    chats: HashMap<SharedString, Known>,
    asks: u64,
    /// What the projects are called whose memories a chat used, by the names of their folders.
    names: HashMap<SharedString, Option<SharedString>>,
}

impl Shows {
    /// Shows the chat as it is again, where it was shown as compacting would leave it.
    fn leaves(&mut self, chat: &str) {
        self.before.remove(chat);
    }

    /// What is known of the chat `id`, as long as nothing was asked about it since the question `nth` of all.
    fn asked(&mut self, id: &SharedString, nth: u64) -> Option<&mut Known> {
        let known = self.chats.get_mut(id)?;
        known.is_asked(nth).then_some(known)
    }

    /// What the project is called whose folder of memories is `slug`.
    pub fn called(&self, slug: &str) -> Option<SharedString> {
        self.names.get(slug).cloned().flatten()
    }
}

/// The id of the reply `at` is of, and what of it that names.
fn parted(at: &At) -> (Option<SharedString>, SharedString) {
    let own = |text: &str| SharedString::from(text.to_owned());
    match at.kind {
        "reply" => (Some(at.id.clone()), SharedString::default()),
        "memory" | "skill" => match at.id.split_once('/') {
            Some((reply, rest)) => (Some(own(reply)), own(rest)),
            None => (None, at.id.clone()),
        },
        _ => (None, SharedString::default()),
    }
}

/// Which of the replies `ids` is lit: the one `at` names, or the last.
pub fn lit(at: Option<&At>, ids: &[SharedString]) -> Option<usize> {
    let named = at.and_then(|at| parted(at).0);
    let named = named.and_then(|id| ids.iter().rposition(|own| *own == id));
    named.or(ids.len().checked_sub(1))
}

/// The replies of the chat that can be lit.
pub fn replies(of: &Of, cx: &App) -> Vec<SharedString> {
    let own = history::replies(&of.chat.read(cx).messages);
    own.into_iter().map(|own| own.id.clone()).collect()
}

/// What is open of the chat, unless its reply was taken back since.
fn opened_of(of: &Of, cx: &App) -> Option<At> {
    let at = cx.model().frame.read(cx).panel(&of.id, cx).at;
    let at = at.filter(|at| matches!(at.kind, "memory" | "skill"))?;
    let reply = parted(&at).0?;
    of.chat.read(cx).message(&reply).is_some().then_some(at)
}

/// Whether the chat is shown as compacting would leave it.
fn is_before(of: &Of, cx: &App) -> bool {
    let led = cx.model().frame.read(cx).panel(&of.id, cx).led;
    of.side.read(cx).context.before.get(&of.id) == Some(&led)
}

/// Lights the reply `reply` of the chat, and leaves what is open there so.
pub fn lights(of: &Of, reply: &SharedString, cx: &mut App) {
    let open = opened_of(of, cx);
    let is_last = replies(of, cx).last() == Some(reply);
    let at = match open {
        Some(at) => {
            let named = opened::named(of, &at, cx);
            Some(At::of(at.kind, format!("{reply}/{named}")))
        }
        // The next reply is lit as it comes.
        None if is_last => None,
        None => Some(At::of("reply", reply.clone())),
    };
    panels::show(&of.id, Tab::Context, at, cx);
}

/// Shows the chat where the reply `reply` begins, or `at` some milliseconds into it.
pub fn goes_to(of: &Of, reply: &SharedString, at: Option<u64>, cx: &mut App) {
    // What lies where the chat is goes, and the reply stays lit.
    if opened_of(of, cx).is_some() {
        let at = Some(At::of("reply", reply.clone()));
        panels::show(&of.id, Tab::Context, at, cx);
    }
    match at {
        Some(at) => go_to_moment(&of.message(reply), at, cx),
        None => go_to_reply(&of.message(reply), cx),
    }
}

/// What the user asked for that `reply` answers, in one line: what the app told its agent after a stop is none of it.
pub fn asked(messages: &[Message], reply: &str) -> SharedString {
    let at = messages.iter().position(|own| own.id == reply);
    let before = messages.get(..at.unwrap_or(0)).unwrap_or_default();
    let is_users = |own: &&Message| !own.is_reply() && own.after_stop.is_none();
    let last = before.iter().rev().find(is_users);
    let text = last.map(|own| own.text()).unwrap_or_default();
    let words: Vec<&str> = text.split_whitespace().take(60).collect();
    words.join(" ").into()
}

/// What one of what the chat used does for the panel it stands in.
#[derive(Clone)]
struct Does {
    of: Of,
    /// The reply that is lit.
    reply: SharedString,
}

impl pages::Does for Does {
    fn opens(&self, thing: &SharedString, cx: &mut App) {
        let along = known::along(&self.of.chat, cx);
        if let Some(thing) = along.things.iter().find(|own| own.key == *thing) {
            opened::open(&self.of, &self.reply, thing, cx);
        }
    }

    fn points(&self, thing: Option<SharedString>, cx: &mut App) {
        if self.of.side.read(cx).context.over != thing {
            Side::change(&self.of.side, cx, |side| side.context.over = thing);
        }
    }

    fn shows_all(&self, of: SharedString, cx: &mut App) {
        Side::change(&self.of.side, cx, |side| side.context.more.insert(of));
    }
}

/// Which of what the chat used a piece of its context is, as the lit reply left that: a skill is what that reply calls so,
/// before any other of the name.
fn thing_of<'a>(
    piece: &Piece,
    kind: usize,
    along: &'a Along,
    lit: Option<usize>,
) -> Option<&'a Thing> {
    let of_kind = || along.things.iter().filter(|own| used::kind_of(own) == kind);
    if let Some(path) = piece.path.as_deref() {
        let own = path_key(path);
        let is_it = |thing: &&Thing| thing.path.as_deref().map(path_key).as_ref() == Some(&own);
        if let Some(thing) = of_kind().find(is_it) {
            return Some(thing);
        }
    }
    let called = || along.skill(lit, &piece.name).map(|(own, _)| own);
    let skill = match piece.path.as_deref() {
        // Calls of a skill say nothing of its file, which the record may.
        Some(path) => along
            .skill_at(path)
            .or_else(|| called().filter(|own| own.path.is_none())),
        None => called(),
    };
    if let Some(skill) = skill.filter(|own| used::kind_of(own) == kind) {
        return Some(skill);
    }
    // Accounts that share their memories each name one by a path of its own.
    let key = agent_studio_core::memories::key_of(piece.path.as_deref()?);
    of_kind().find(|own| {
        let path = own.path.as_deref();
        path.is_some_and(|path| agent_studio_core::memories::key_of(path) == key)
    })
}

/// What a press on a piece of the context leads to: what it is, the reply that left it, or its moment.
fn leads(of: &Of, reply: &SharedString, piece: &Piece, kind: usize, cx: &mut App) {
    if let Some(at) = piece.reply {
        if let Some(reply) = replies(of, cx).get(at) {
            lights(of, reply, cx);
        }
        return;
    }
    let along = known::along(&of.chat, cx);
    if let Some(thing) = thing_of(piece, kind, &along, along.place(reply)) {
        return opened::open(of, reply, thing, cx);
    }
    if let Some(at) = piece.at {
        goes_to(of, reply, Some(at.max(0) as u64), cx);
    }
}

/// What the tab is drawn from.
struct Looks {
    of: Of,
    is_users: bool,
    ids: Vec<SharedString>,
    lit: usize,
    held: Held,
    shares: Shares,
    along: Rc<Along>,
    shown: Option<Shown>,
    fill: Option<Fill>,
    /// It is looked at what a compaction would leave, and that is about so much, once anybody knows.
    before: bool,
    left: Option<f64>,
}

impl Looks {
    fn reply(&self) -> &SharedString {
        &self.ids[self.lit]
    }

    fn is_last(&self) -> bool {
        self.lit + 1 == self.ids.len()
    }

    /// Whether anybody knows what is there now by its kinds, or was as the lit reply left it: not once that was compacted,
    /// until something is asked after that.
    fn has_kinds(&self) -> bool {
        let knows = self.held.history.knows(self.lit, self.is_last());
        self.held.told && self.held.holds && knows
    }

    /// How full the context was as the lit reply left it.
    fn total(&self) -> Option<f64> {
        let now = self.fill.as_ref().and_then(|fill| fill.tokens);
        let then = self.held.history.at_end_of(self.lit);
        let then = then.filter(|_| self.held.holds);
        let then = then.map(|kinds| history::whole(kinds) as f64);
        match self.is_last() {
            // What its provider said last, and nothing once that was compacted away.
            true => now.or(then.filter(|_| self.fill.is_none())),
            false => then,
        }
    }

    /// How many tokens the picture is high.
    fn room(&self) -> f64 {
        let fill = self.fill.as_ref();
        let limit = fill.and_then(|fill| fill.limit);
        let window = limit.map(|limit| limit.window);
        let window = window.or(self.held.history.window.map(|own| own as f64));
        let window = window.or(fill.and_then(|fill| fill.whole)).unwrap_or(0.);
        let most = self.held.history.most() as f64;
        window.max(most).max(self.total().unwrap_or(0.)).max(1.)
    }

    fn wide(&self) -> f32 {
        (self.of.wide.as_f32() - ASIDE).max(1.)
    }

    /// The kind that is looked into, as long as the lit reply has any of it.
    fn looks_into(&self, cx: &App) -> Option<usize> {
        let into = self.of.side.read(cx).context.kind;
        into.filter(|kind| self.has_kinds() && self.shares[*kind].all() > 0)
    }

    /// Whether its reader can move the line: while a reply runs its agent has the size it began with.
    fn moves(&self) -> bool {
        let rests = self.fill.as_ref().is_some_and(|fill| !fill.runs);
        rests && self.is_users && !self.before
    }
}

/// Where something is that is made anew with each change of it.
fn address<T>(own: &Rc<T>) -> usize {
    Rc::as_ptr(own).addr()
}

/// A part of the tab that stays as it was drawn while `told` is the same, which is of all it shows: neither the
/// pointer on another part nor the words a reply writes have it drawn again, nor scrolling the tab.
fn part(
    (name, id): (&'static str, &'static str),
    looks: &Rc<Looks>,
    told: impl Hash,
    draw: impl Fn(&Rc<Looks>, &mut Window, &mut App) -> El + 'static,
) -> Child {
    let own = looks.clone();
    let of = &looks.of;
    let but_for = [of.side.entity_id(), of.chat.entity_id()];
    let told = (made_of(told), but_for.as_slice());
    sliding_but_for(name, id, px(looks.wide()), told, move |window, cx| {
        draw(&own, window, cx).into_any_element()
    })
}

fn looks(of: &Of, at: Option<&At>, cx: &mut App) -> Option<Looks> {
    let ids = replies(of, cx);
    let last = ids.len().checked_sub(1)?;
    let before = is_before(of, cx);
    let lit = if before { last } else { lit(at, &ids)? };
    let held = history::held(of, Some(lit), cx);
    let along = known::along(&of.chat, cx);
    let shown = Shown::now(cx);
    let fill = shown.as_ref().map(|shown| shown.fill(cx));
    let shares = history::shares(&held, lit);
    let mut looks = Looks {
        before,
        of: of.clone(),
        is_users: of.is_users(cx),
        ids,
        lit,
        held,
        shares,
        along,
        shown,
        fill,
        left: None,
    };
    // What it was made of before the reply went on, or was compacted since, is not what goes.
    if before && looks.held.is_of_now && looks.has_kinds() {
        looks.left = Some(history::left(&looks.held.history, &looks.shares));
    }
    Some(looks)
}

/// How full the chat's context is, for the name of its tab.
pub fn count(cx: &mut App) -> Option<SharedString> {
    let percent = Shown::now(cx)?.percent()?;
    Some(format!("{}%", percent.round()).into())
}

/// Has the picture be the other one, or what was used stand the other way.
fn turns(of: &Of, key: &'static str, (glyph, says): (&'static str, &'static str)) -> El {
    let side = of.side.clone();
    ib_of(glyph, 15., says).key(key).press(move |_, _, cx| {
        Side::change(&side, cx, |side| {
            let own = &mut side.context;
            match key {
                "context/picture" => own.areas = !own.areas,
                _ => own.tracks = !own.tracks,
            }
        });
    })
}

/// How full it is, of how much, and where it is compacted by itself.
fn top(looks: &Looks, areas: bool, cx: &mut App) -> Vec<Child> {
    let total = looks.total();
    let fill = looks.fill.as_ref();
    let whole = fill.and_then(|fill| fill.whole);
    let was = |text: String| el("small.ct-was").child(text);
    let shows = looks.left.or(total);
    let number = el("b.ct-total").child(shows.map_or("–".into(), tokens));
    let number = match fill {
        Some(fill) if looks.is_last() => number.title(fill.read.clone()),
        _ => number,
    };
    let of = shows
        .and(whole)
        .map(|whole| el("span").child(format!("of {}", tokens(whole))));
    let was = looks
        .left
        .zip(total)
        .map(|(_, total)| was(format!("was {}", tokens(total))));
    let limit = fill.and_then(|fill| fill.limit);
    let (at, field) = match (limit, &looks.shown) {
        (Some(limit), Some(shown)) => {
            let at = limit::stands(&looks.of, &limit, cx);
            let typed = looks.of.side.update(cx, |side, cx| {
                let own = side.context.sizes.entry(looks.of.id.clone());
                own.or_insert_with(|| cx.new(|_| None)).clone()
            });
            let (at, field) = shown.compacts_at(at, !looks.moves(), typed, cx);
            (Some(at), field)
        }
        _ => (None, None),
    };
    let other = match areas {
        true => ("chart-area", "Over time"),
        false => ("map", "As areas"),
    };
    // Of what nobody knows the kinds of there are no areas.
    let turn =
        (looks.has_kinds() || looks.held.comes).then(|| turns(&looks.of, "context/picture", other));
    let head = el("div.ct-top")
        .child(number)
        .children(of)
        .children(was)
        .child(el("span.gap"))
        .child(el("span.ct-acts").children(at).children(turn));
    let mut all: Vec<Child> = vec![head.into()];
    all.extend(field.map(Child::from));
    all
}

/// The picture: the context over time, or as areas.
fn picture(looks: &Rc<Looks>, areas: bool, cx: &App) -> Child {
    let own = &looks.of.side.read(cx).context;
    let held = &looks.held;
    let limit = looks.fill.as_ref().and_then(|fill| fill.limit);
    let stands = limit.map(|limit| limit::stands(&looks.of, &limit, cx));
    let told = (
        (
            areas,
            looks.lit,
            looks.moves(),
            looks.looks_into(cx),
            &own.over,
        ),
        (address(&held.history), held.told, address(&looks.along)),
        held.one.as_ref().map(address),
        // What is measured, by its digits.
        format!("{:?}", (looks.room(), looks.total(), looks.left)),
        format!("{limit:?} {stands:?}"),
    );
    let name = ("panel/context/picture", "context/picture/part");
    part(name, looks, told, move |looks, window, cx| {
        drawn(looks, areas, window, cx)
    })
}

fn drawn(looks: &Looks, areas: bool, window: &mut Window, cx: &mut App) -> El {
    let of = &looks.of;
    let into = looks.looks_into(cx);
    let over = of.side.read(cx).context.over.clone();
    let over = over.and_then(|key| looks.along.things.iter().find(|own| own.key == key));
    let (room, wide) = (looks.room(), looks.wide());
    let limit = looks.fill.as_ref().and_then(|fill| fill.limit);
    let total = looks.total().unwrap_or(0.);
    let line = limit.map(|limit| (limit::stands(of, &limit, cx), looks.moves()));
    if areas {
        let looks_into = {
            let side = of.side.clone();
            move |kind: Option<usize>, cx: &mut App| {
                Side::change(&side, cx, |side| {
                    (side.context.kind, side.context.all) = (kind, false);
                });
            }
        };
        let goes = {
            let (of, reply) = (of.clone(), looks.reply().clone());
            move |piece: Piece, cx: &mut App| {
                let kind = of.side.read(cx).context.kind.unwrap_or(0);
                leads(&of, &reply, &piece, kind, cx);
            }
        };
        let is_over = |piece: &Piece, kind: usize| {
            over.is_some_and(|over| {
                let own = thing_of(piece, kind, &looks.along, Some(looks.lit));
                own.is_some_and(|own| own.key == over.key)
            })
        };
        let letters = stands_as(&["button.ct-tile", "span"], window, cx);
        let letters = letters.letters.size;
        let map = areas::draw(
            areas::Areas {
                one: looks.held.one.as_deref(),
                shares: &looks.shares,
                into,
                wide: f64::from(wide),
                letters: f64::from(letters),
                over: &is_over,
                before: looks.left.is_some(),
            },
            looks_into,
            goes,
        );
        let lies: limit::Lies = Rc::default();
        let own = lies.clone();
        let handle = limit.map(|limit| match looks.moves() {
            true => limit::handle(of, limit, room, (lies, true), window, cx),
            false => el("div.ct-limit.x.still").style(format!("left:{}%", limit.at / room * 100.)),
        });
        let used = looks.left.unwrap_or(total);
        let bar = el("div.ct-full")
            .lies(move |bounds, _, _| own.set(bounds))
            .child(el("i").style(format!("width:{}%", (used / room * 100.).clamp(0., 100.))))
            .children(handle);
        return el("div.ct-areas").child(bar).child(map);
    }
    let history = looks.held.history.clone();
    let pins = |axis: &graph::Axis| match over {
        Some(thing) if looks.left.is_none() => used::pins(thing, &history, axis, true),
        _ => Vec::new(),
    };
    let graph = graph::Graph {
        history: &looks.held.history,
        told: looks.held.told,
        lit: looks.lit,
        into: into.filter(|_| looks.left.is_none()),
        room,
        wide,
        limit: line,
        next: looks.left.map(|left| (total, left)),
        pins: &pins,
    };
    let picks = {
        let (of, ids) = (of.clone(), looks.ids.clone());
        move |reply: usize, cx: &mut App| {
            if let Some(id) = ids.get(reply) {
                lights(&of, id, cx);
            }
        }
    };
    let drawn = graph.draw(picks, window, cx);
    // Over the picture and not in it: a press on the line lights no reply.
    let lies: limit::Lies = Rc::new(Cell::default());
    let own = lies.clone();
    let handle = limit.filter(|_| looks.moves());
    let handle = handle.map(|limit| limit::handle(of, limit, room, (lies, false), window, cx));
    let over = handle.map(|handle| {
        el("div.ct-over")
            .style(format!("height:{}px", graph::HIGH))
            .lies(move |bounds, _, _| own.set(bounds))
            .child(handle)
    });
    drawn.children(over)
}

/// The kinds with what each takes: one that is pressed is looked into.
fn kinds(looks: &Looks, cx: &App) -> El {
    let into = looks.looks_into(cx);
    let is_known = looks.has_kinds();
    let each = (0..KINDS).map(|kind| {
        let (class, name, glyph) = NAMES[kind];
        let own = if is_known {
            looks.shares[kind]
        } else {
            Share::default()
        };
        let size = tokens(own.all() as f64);
        let mine = (own.mine > 0).then(|| format!("{} by this reply", tokens(own.mine as f64)));
        let says = if is_known {
            format!("{name}, {size}")
        } else {
            name.to_owned()
        };
        let title = [Some(says.clone()), mine].into_iter().flatten();
        let title = title.collect::<Vec<_>>().join("\n");
        let side = looks.of.side.clone();
        el("button")
            .class(&format!("c-{class}"))
            .key(SharedString::from(format!("context/kind/{class}")))
            .class_if(into == Some(kind), "on")
            .pressed(into == Some(kind))
            .disabled(own.all() == 0)
            .title(title)
            .says(says)
            .child(icon(glyph, 15.))
            .child(el("b").child(if is_known { size } else { "–".into() }))
            .press(move |_, _, cx| {
                Side::change(&side, cx, |side| {
                    let own = &mut side.context;
                    own.kind = (own.kind != Some(kind)).then_some(kind);
                    own.all = false;
                });
            })
    });
    el("div.ct-kinds").children(each)
}

/// What the kind that is looked into is made of, the largest first.
fn inside(looks: &Looks, cx: &App) -> Option<El> {
    let shows = &looks.of.side.read(cx).context;
    let kind = looks.looks_into(cx)?;
    let pieces = history::pieces(looks.held.one.as_ref()?, kind);
    let most = pieces.first()?.size.max(1);
    let shown = match shows.all || pieces.len() <= PIECES + 1 {
        true => pieces.len(),
        false => PIECES,
    };
    let (class, name, glyph) = NAMES[kind];
    let side = looks.of.side.clone();
    let rows = pieces[..shown].iter().enumerate().map(|(at, piece)| {
        let long = (piece.size as f64 / most as f64 * 100.).max(1.5);
        let count = (piece.count > 1).then(|| format!("×{}", piece.count));
        let said = count.as_ref().map(|count| format!(" {count}"));
        let said = said.unwrap_or_default();
        let count = count.map(|count| el("small").child(count));
        let leads_on = piece.reply.is_some()
            || piece.at.is_some()
            || thing_of(piece, kind, &looks.along, Some(looks.lit)).is_some();
        let (of, reply, own) = (looks.of.clone(), looks.reply().clone(), piece.clone());
        el("button.ct-part")
            .key(SharedString::from(format!("context/part/{class}/{at}")))
            .class_if(piece.mine, "ct-lit")
            .disabled(!leads_on)
            .title(piece.path.clone().unwrap_or(piece.name.clone()))
            .says(format!(
                "{}{said}, {}",
                piece.name,
                tokens(piece.size as f64)
            ))
            .child(
                el("span")
                    .child(el("span").child(piece.name.clone()))
                    .children(count),
            )
            .child(el("i").style(format!("width:{long}%")))
            .child(el("b").child(tokens(piece.size as f64)))
            .press(move |_, _, cx| leads(&of, &reply, &own, kind, cx))
    });
    let rows: Vec<El> = rows.collect();
    let all = shows.all;
    let more = (pieces.len() > PIECES + 1).then(|| {
        let side = side.clone();
        let says = match all {
            true => "Show fewer".into(),
            false => format!("Show {} more", pieces.len() - shown),
        };
        el("button.quiet.ct-more")
            .key("context/parts")
            .child(says)
            .press(move |_, _, cx| Side::change(&side, cx, |side| side.context.all = !all))
    });
    Some(
        el("div.ct-inside")
            .class(&format!("c-{class}"))
            .key(SharedString::from(format!("context/inside/{class}")))
            .child(
                el("h4")
                    .child(icon(glyph, 15.))
                    .child(name)
                    .child(el("span.gap"))
                    .child(ib_of("x", 14., "Close").key("context/inside/close").press(
                        move |_, _, cx| {
                            Side::change(&side, cx, |side| side.context.kind = None);
                        },
                    )),
            )
            .children(rows)
            .children(more),
    )
}

/// Which reply is lit, in its user's words, with the ones before and after it.
fn stepper(looks: &Looks, cx: &App) -> El {
    let (count, at) = (looks.ids.len(), looks.lit);
    let asks = asked(&looks.of.chat.read(cx).messages, looks.reply());
    let mine: u64 = looks.shares.iter().map(|own| own.mine).sum();
    // It has its room while that is looked up, for each reply anew.
    let held = &looks.held;
    let mine = (held.one.is_some() || held.told || held.comes).then(|| {
        let says = held.one.as_ref();
        let says = says.map(|_| format!("+{}", tokens(mine as f64)));
        let own = el("small").title("What this reply brought");
        own.children(says)
    });
    let step = |glyph: &'static str, says: &'static str, key: &'static str, to: Option<usize>| {
        let of = looks.of.clone();
        let to = to.and_then(|to| looks.ids.get(to)).cloned();
        ib_of(glyph, 15., says)
            .key(key)
            .disabled(to.is_none())
            .press(move |_, _, cx| {
                if let Some(to) = &to {
                    lights(&of, to, cx);
                }
            })
    };
    let name = match count {
        1 => "This reply".into(),
        _ => format!("Reply {}", at + 1),
    };
    let (of, reply) = (looks.of.clone(), looks.reply().clone());
    let cuts = graph::compactions(&looks.held.history, at);
    el("div.ct-step")
        .child(step(
            "chevron-left",
            "The reply before",
            "context/before",
            at.checked_sub(1),
        ))
        .child(
            el("button.ct-ask")
                .key("context/ask")
                .title("Go to this reply")
                .says(format!("{name}{cuts}, {asks}"))
                .child(el("b").child(name))
                .child(el("span").child(asks))
                .press(move |_, _, cx| goes_to(&of, &reply, None, cx)),
        )
        .children(mine)
        .child(step(
            "chevron-right",
            "The reply after",
            "context/after",
            Some(at + 1),
        ))
}

/// What the chat used, as pages or along its replies.
fn used_by(looks: &Rc<Looks>, cx: &mut App) -> Child {
    let of = &looks.of;
    if looks.along.things.is_empty() {
        return el("p.none").child("No skill or memory was used.").into();
    }
    let files = Files::of(of, &looks.along, cx);
    files.name_all(of, &looks.along, cx);
    let side = of.side.read(cx);
    let own = &side.context;
    let told = (
        (looks.lit, own.tracks, own.more.len(), own.names.len()),
        (address(&looks.along), address(&looks.held.history)),
        (files.told(), side.memory.changes(), looks.held.cuts),
    );
    let name = ("panel/context/used", "context/used/part");
    part(name, looks, told, move |looks, window, cx| {
        used(looks, &files, window, cx)
    })
}

fn used(looks: &Looks, files: &Files, window: &mut Window, cx: &mut App) -> El {
    let of = &looks.of;
    let groups = used::groups(&looks.along, looks.held.compacted(), looks.lit);
    let (tracks, more) = {
        let own = &of.side.read(cx).context;
        (own.tracks, own.more.clone())
    };
    let does = Does {
        of: of.clone(),
        reply: looks.reply().clone(),
    };
    let other = match tracks {
        true => ("files", "As pages"),
        false => ("chart-no-axes-gantt", "Along the replies"),
    };
    let last = turns(of, "context/used", other);
    if tracks {
        let axis = graph::Axis::new(&looks.held.history.replies, looks.wide());
        let own = tracks::Tracks {
            of,
            groups: &groups,
            files,
            history: &looks.held.history,
            axis: Rc::new(axis),
            lit: looks.lit,
            all: more.contains(tracks::REST),
        };
        return tracks::draw(own, &does, last, window, cx);
    }
    let own = pages::Pages {
        of,
        groups: &groups,
        files,
        count: looks.ids.len(),
        lit: looks.lit,
        all: &more,
    };
    el("div.ct-shelf").children(pages::draw(own, &does, last, window, cx))
}

/// What compacting would leave and what would go, as far as anybody knows, with what does it.
fn before(looks: &Looks) -> El {
    let groups = used::groups(&looks.along, looks.held.compacted(), looks.lit);
    let all = groups.mine.iter().chain(&groups.rest);
    // A skill that was used comes along by itself.
    let looked_up = |own: &&used::Used| !matches!(own.thing.kind, Kind::List | Kind::Skill);
    let read: Vec<_> = all
        .filter(|own| own.has && !own.given)
        .filter(looked_up)
        .collect();
    let can = looks.fill.as_ref().is_some_and(|fill| fill.can_compact);
    let (side, id) = (looks.of.side.clone(), looks.of.id.clone());
    let known = looks.left.map(|left| before::Known {
        shares: &looks.shares,
        left,
        read: &read,
    });
    before::draw(known, looks.held.waits, can, move |does, cx| {
        Side::change(&side, cx, |side| side.context.leaves(&id));
        if does {
            composer::compact(&id, cx);
        }
    })
}

/// The tab. It is moved as it was drawn where it scrolls, and drawn again for no words a reply writes.
pub fn draw(of: &Of, at: Option<&At>, cx: &App) -> Child {
    let wide = px(of.wide.as_f32() - ASIDE);
    let told = made_of((
        &of.id,
        at.map(|at| (at.kind, &at.id)),
        told_of(&of.chat, cx),
    ));
    let but_for = [of.chat.entity_id()];
    let (of, at) = (of.clone(), at.cloned());
    let (name, id) = ("panel/context", "context/part");
    sliding_but_for(name, id, wide, (told, &but_for), move |_, cx| {
        let all = all(&of, at.as_ref(), cx);
        el("div.ct").children(all).into_any_element()
    })
}

/// A number of all a chat tells but the words its reply writes, many times a second.
pub fn told_of(chat: &Entity<Chat>, cx: &App) -> u64 {
    let chat = chat.read(cx);
    made_of((chat.but_words(), chat.running().map(crate::work::does)))
}

fn all(of: &Of, at: Option<&At>, cx: &mut App) -> Vec<Child> {
    let Some(looks) = looks(of, at, cx) else {
        let says = Shown::now(cx).map(|shown| shown.fill(cx).missing);
        let says = says.unwrap_or("Not measured yet.");
        let mut all: Vec<Child> = vec![el("p.none").child(says).into()];
        all.extend(reads(of, cx));
        return all;
    };
    let looks = Rc::new(looks);
    let areas = of.side.read(cx).context.areas && looks.has_kinds();
    let mut all = top(&looks, areas, cx);
    if let Some(trouble) = &looks.held.trouble {
        all.push(crate::context::trouble(trouble.clone()).into());
    }
    all.push(picture(&looks, areas, cx));
    if looks.before {
        all.push(before(&looks).into());
        return all;
    }
    if looks.held.told || looks.held.comes {
        all.push(kinds(&looks, cx).into());
    }
    if !areas {
        all.extend(inside(&looks, cx).map(Child::from));
    }
    let fill = looks.fill.as_ref().filter(|_| looks.is_last());
    let missing = fill
        .filter(|fill| fill.tokens.is_none())
        .map(|fill| fill.missing.to_owned());
    let says = missing.or(fill.and_then(|fill| fill.advice.clone()));
    all.extend(says.map(|says| Child::from(el("p.none").child(says))));
    all.push(stepper(&looks, cx).into());
    all.push(used_by(&looks, cx));
    all.extend(reads(of, cx));
    all
}

/// How much of each its agent is given.
fn reads(of: &Of, cx: &mut App) -> Vec<Child> {
    vec![
        el("h4").child("What the model reads").into(),
        details::reads(of, cx).into(),
    ]
}

/// What stands below all of it: compacting it now, and how long its cache is kept.
pub fn foot(of: &Of, cx: &mut App) -> Option<El> {
    let fill = Shown::now(cx)?.fill(cx);
    let is_users = of.is_users(cx);
    let says_any = is_users || fill.idle.is_some() || fill.cache.is_some();
    if is_before(of, cx) || !fill.compacts || !says_any {
        return None;
    }
    let (side, id) = (of.side.clone(), of.id.clone());
    let now = el("button.soft")
        .key("compact-now")
        .disabled(!fill.can_compact)
        .child(icon("fold-vertical", 14.))
        .child("Compact now")
        .press(move |_, _, cx| {
            panels::show(&id, Tab::Context, None, cx);
            let frame = cx.model().frame.clone();
            let led = |chat: &str, cx: &App| frame.read(cx).panel(chat, cx).led;
            // Those whose reader went elsewhere since are over.
            let before = side.read(cx).context.before.iter();
            let before = before.filter(|(chat, own)| **own == led(chat, cx));
            let mut before: HashMap<SharedString, u64> =
                before.map(|(chat, own)| (chat.clone(), *own)).collect();
            before.insert(id.clone(), led(&id, cx));
            Side::change(&side, cx, |side| {
                (side.context.kind, side.context.before) = (None, before);
            });
        });
    let limit = fill
        .limit
        .filter(|limit| is_users && limit.at != limit.own && !fill.runs);
    let again = limit.map(|_| {
        el("button.quiet")
            .key("compact/automatic")
            .child("Automatic again")
            .press(|_, _, cx| crate::usage::panel::compact_at(None, cx))
    });
    let says = |glyph: &'static str, title: SharedString, says: SharedString| {
        el("small.ct-cache")
            .title(title.clone())
            .says(format!("{title}: {says}"))
            .child(icon(glyph, 13.))
            .child(says)
    };
    let idle = fill
        .idle
        .map(|at| says("fold-vertical", "Compacts if idle at".into(), at));
    let cache = fill.cache.map(|(own, title)| says("timer", title, own));
    Some(
        el("div.ct-foot")
            .key("context/foot")
            .children(is_users.then_some(now))
            .children(again)
            .child(el("span.gap"))
            .children(idle)
            .children(cache),
    )
}
