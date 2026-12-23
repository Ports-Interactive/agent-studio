//! A message's work as pieces of the chat's column. Every row is one, laid out alone and only near the
//! screen, so a reply of thousands of calls costs what is on screen of it; and the pieces of a
//! group whose calls did not change are the ones made before.
//!
//! A piece brings the room above it along. The first of a part and its last ask for the rooms around
//! the work, which meet those of what stands before and after it (`Piece::margins`).
use super::{
    body, entries,
    folding::{Item, Now, Tools},
    kept::{Made, Work, work},
    lane::Lane,
    links,
    moves::{self, Row},
    opened,
    rows::{self, call_name, live_name},
    subagents::{self, Found},
    timeline::{Calls, Entry, Group, NESTED, tool_at},
};
use crate::{
    chat::{Draw, Of, Piece},
    model::{Category, Message, Tool, limits::limit_of},
    reservations,
    text::Said,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// The room above a group, and above a row of one.
const GROUPS: f32 = 8.;
const ROWS: f32 = 2.;
/// The rooms around some work: above it only while its reply runs.
const ABOVE: f32 = 10.;
const BELOW: f32 = 14.;

/// A number that stands for `of`.
pub fn version(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// What a message's work shows, every part of it one after another.
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    let Some(work) = work(of, cx) else {
        return Vec::new();
    };
    let parts: Vec<SharedString> = {
        let work = work.borrow();
        work.timeline
            .parts
            .iter()
            .map(|part| part.key.clone())
            .collect()
    };
    let pieces = parts.iter().flat_map(|part| pieces_of(of, part, cx));
    pieces.collect()
}

/// What the part `part` of a message's work shows: nothing for the first, the id of the steer that
/// began it, or `after:` and the id of the message to the user that did.
pub fn pieces_of(of: &Of, part: &str, cx: &mut App) -> Vec<Piece> {
    // Read, so that the chat is drawn again as something opens.
    let _ = opened::opened(cx).read(cx);
    let Some(work) = work(of, cx) else {
        return Vec::new();
    };
    let found = {
        let known = work.borrow();
        let parts = &known.timeline.parts;
        let at = parts.iter().position(|known| known.key == part);
        at.map(|at| {
            let part = &parts[at];
            (
                at,
                part.key.clone(),
                part.told.is_some(),
                at + 1 == parts.len(),
                part.groups.is_empty(),
            )
        })
    };
    let Some((at, name, told, last, empty)) = found else {
        return Vec::new();
    };
    let Some((running, compact, limited)) = of.read(cx).map(|message| {
        (
            message.is_running(),
            message.compact,
            limit_of(message).is_some(),
        )
    }) else {
        return Vec::new();
    };
    // A /compact reply is one row of its own (compaction_row).
    if compact {
        return Vec::new();
    }
    let live = running && !told;
    let lane = Lane::new(of, &work, name, live, None);
    if empty {
        if live {
            // What comes first comes as what follows does.
            let made = &mut work.borrow_mut().made;
            made.entry(lane.made()).or_default();
        }
        return Vec::new();
    }
    if live {
        let hold = hold(&lane, cx);
        let groups = Groups {
            part: Some(at),
            above: 0.,
            last,
            hold,
        };
        let mut pieces = groups.pieces(&lane, None, cx);
        pieces.extend(links::failure(&lane, cx));
        return around(pieces, ABOVE);
    }
    let open = lane.left("history", cx).unwrap_or(limited);
    let status = of.read(cx).map(|message| message.status as u8);
    let heading = lane.piece(
        "history",
        version((open, last, status)),
        move |lane, window, cx| rows::history(lane, open, last, window, cx),
    );
    let mut pieces = vec![heading];
    if open {
        let groups = Groups {
            part: Some(at),
            above: GROUPS,
            last: false,
            hold: None,
        };
        pieces.extend(groups.pieces(&lane, None, cx));
        pieces.push(lane.piece("collapse", 0, |lane, window, cx| {
            let end = rows::history_end(lane, window, cx);
            let room = div().w_full().pt(px(6.)).pb(px(4.));
            room.child(end).into_any_element()
        }));
    }
    pieces.extend(links::failure(&lane, cx));
    around(pieces, 0.)
}

/// The pieces of some work, with the rooms around it.
fn around(mut pieces: Vec<Piece>, above: f32) -> Vec<Piece> {
    let count = pieces.len();
    for (at, piece) in pieces.iter_mut().enumerate() {
        if at == 0 || at + 1 == count {
            let above = if at == 0 { above } else { 0. };
            let below = if at + 1 == count { BELOW } else { 0. };
            *piece = piece.clone().margins(above, below);
        }
    }
    pieces
}

/// The conversation of the sub-agent `agent` of a message, as the panel beside the chat shows it:
/// what it said and did, and the sub-agents it started.
pub fn conversation(of: &Of, agent: &SharedString, cx: &mut App) -> Vec<Piece> {
    let _ = opened::opened(cx).read(cx);
    let Some(work) = work(of, cx) else {
        return Vec::new();
    };
    let name: SharedString = format!("agent/{agent}").into();
    let probe = Lane::new(of, &work, name.clone(), false, Some(agent.clone()));
    let Some((groups, live)) = probe.message(cx).and_then(|message| {
        let found = subagents::find(message, agent)?;
        let live = probe.standing(message, cx) == crate::model::Status::Running;
        Some((conversation_of(&work.borrow(), message, found, live), live))
    }) else {
        return Vec::new();
    };
    if groups.is_empty() {
        return Vec::new();
    }
    let lane = Lane::new(of, &work, name, live, Some(agent.clone()));
    let shows = Groups {
        part: None,
        above: if live { ABOVE } else { 0. },
        last: true,
        hold: None,
    };
    let mut pieces = shows.pieces(&lane, Some(groups), cx);
    pieces.extend(links::failure(&lane, cx));
    // The panel has it stand by itself.
    pieces.push(lane.piece("end", 0, |_, _, _| {
        div().w_full().h(px(BELOW)).into_any_element()
    }));
    pieces
}

/// A sub-agent's conversation in groups, each with a number that moves with what is in it.
fn conversation_of(work: &Work, message: &Message, found: Found, live: bool) -> Vec<Group> {
    let calls = work.timeline.calls_of.get(&found.agent.id);
    let calls = calls.map(Vec::as_slice).unwrap_or_default();
    let named = |at: usize| {
        tool_at(message, at)
            .map(|tool| tool.id.clone())
            .unwrap_or_default()
    };
    // Its result repeats what it said last, once it is there.
    let result = if live {
        None
    } else {
        subagents::result(found.agent)
    };
    let mut groups = subagents::conversation(found, calls, named, result.as_deref());
    for group in &mut groups {
        if let Entry::Calls(calls) = &group.entry {
            let moved = calls.all.iter().map(|at| match tool_at(message, *at) {
                Some(tool) => tool.revision,
                None => found.holder.revision,
            });
            group.stamp = version((calls.all.len(), moved.collect::<Vec<_>>()));
        }
    }
    groups
}

/// The call of the reply's own agent that waits on this computer now, and the card of what it waits
/// for, which takes its row.
fn hold(lane: &Lane, cx: &mut App) -> Option<(usize, Piece)> {
    let id = reservations::takes_row(&lane.of, cx)?;
    let call = {
        let message = lane.message(cx)?;
        let work = lane.work.borrow();
        let mut calls = work.timeline.calls.iter().rev();
        let waits = |at: &&usize| tool_at(message, **at).is_some_and(|tool| tool.id == id);
        calls.find(waits).copied()?
    };
    let card = reservations::pieces(&lane.of, cx).into_iter().next()?;
    Some((call, card))
}

/// The groups of some work, as they show.
struct Groups {
    /// Which part of a reply they are.
    part: Option<usize>,
    /// The room above the first.
    above: f32,
    /// Nothing of the work follows them: the latest call of the last keeps its row.
    last: bool,
    hold: Option<(usize, Piece)>,
}

impl Groups {
    fn pieces(&self, lane: &Rc<Lane>, own: Option<Vec<Group>>, cx: &App) -> Vec<Piece> {
        let Some(message) = lane.message(cx) else {
            return Vec::new();
        };
        let work = &mut *lane.work.borrow_mut();
        let nested = lane.call(message, NESTED);
        let nested = nested.as_deref();
        let tools = |at: usize| match at {
            NESTED => nested,
            at => tool_at(message, at),
        };
        let open = |tool: &Tool| lane.is_open(&live_name(tool), cx);
        let shows = |group: &Group| match &group.entry {
            Entry::Calls(calls) => !calls.shown.is_empty(),
            _ => true,
        };
        let groups_of = |work: &Work| match self.part {
            Some(part) => work.timeline.parts[part].groups.iter().rposition(&shows),
            None => own.as_ref().and_then(|own| own.iter().rposition(&shows)),
        };
        let latest = groups_of(work).filter(|_| self.last);
        if lane.live {
            let now = Now {
                tools: &tools,
                reply: lane.standing(message, cx),
                open: &open,
            };
            match (self.part, &own, &lane.agent) {
                (Some(part), ..) => work.fold(part, latest, now),
                (None, Some(own), Some(agent)) => {
                    work.fold_agent(agent, &lane.name, own, latest, now)
                }
                _ => {}
            }
        }
        let generation = opened::generation(&lane.of.message, cx);
        let made = work.made.remove(&lane.made());
        // What a chat shows as it opens is there at once.
        let follows = lane.live && made.is_some();
        let now = cx.background_executor().now();
        let mut made = made.unwrap_or_default();
        let groups = match (self.part, &own) {
            (Some(part), _) => &work.timeline.parts[part].groups,
            (None, Some(own)) => own,
            _ => return Vec::new(),
        };
        made.truncate(groups.len());
        let mut pieces = Vec::new();
        let mut first = true;
        for (at, group) in groups.iter().enumerate() {
            let moves = match &group.entry {
                // Its revision is the marker's own, and the reply counts none for it.
                Entry::Compaction(at) => message.compactions[*at].revision,
                _ => 0,
            };
            let holds = self.hold.as_ref().filter(|(call, _)| match &group.entry {
                Entry::Calls(calls) => calls.shown.binary_search(call).is_ok(),
                _ => false,
            });
            let held = holds.map(|(_, piece)| piece.version);
            let is_last = latest == Some(at);
            let stands = (group.stamp, moves, generation, is_last, first, held);
            let made_of = version((&group.key, stands, message.status as u8));
            if made.get(at).is_none_or(|known| known.of != made_of) {
                let above = if first { self.above } else { GROUPS };
                let maker = Maker {
                    lane,
                    message,
                    tools: &tools,
                    above,
                    generation,
                    before: made.get(at).map_or(&[][..], |made| &made.pieces),
                };
                let new = Made {
                    of: made_of,
                    ..maker.group(group, work, holds, cx)
                };
                if follows {
                    let before = made.get(at).map_or(&[][..], |made| &made.rows);
                    work.moves.changed(&group.key, before, &new.rows, now);
                }
                match made.get_mut(at) {
                    Some(known) => *known = new,
                    None => made.push(new),
                }
            }
            let own = &made[at].pieces;
            first &= own.is_empty();
            pieces.extend(own.iter().cloned());
        }
        work.made.insert(lane.made(), made);
        pieces
    }
}

/// Makes the pieces of a group.
struct Maker<'a, 'b> {
    lane: &'a Rc<Lane>,
    message: &'a Message,
    tools: Tools<'a>,
    /// The room above the group.
    above: f32,
    generation: u64,
    /// The pieces the group had, of which those of calls that did not change stay.
    before: &'b [Piece],
}

impl Maker<'_, '_> {
    fn group(&self, group: &Group, work: &Work, hold: Option<&(usize, Piece)>, cx: &App) -> Made {
        let (version, draw): (u64, entries::Draws) = match &group.entry {
            Entry::Calls(calls) if calls.shown.is_empty() => return Made::default(),
            Entry::Calls(_) if self.lane.live => return self.live(group, work, hold, cx),
            Entry::Calls(calls) => {
                let pieces = self.calls(group, calls, cx);
                return Made {
                    pieces,
                    ..Made::default()
                };
            }
            Entry::Comment(at) => (group.stamp, entries::of(*at, entries::comment)),
            Entry::Said(at) => (group.stamp, entries::of(*at, entries::said)),
            Entry::Note(at) => (group.stamp, entries::of(*at, entries::note)),
            Entry::Reasoning(at) => (group.stamp, entries::of(*at, entries::reasoning)),
            Entry::Compaction(at) => {
                let revision = self.message.compactions[*at].revision;
                let made_of = version((revision, self.message.status as u8));
                (made_of, entries::of(*at, entries::compaction))
            }
        };
        let above = self.above;
        let draw = move |lane: &Rc<Lane>, window: &mut Window, cx: &mut App| {
            let shown = draw(lane, window, cx);
            div().w_full().pt(px(above)).child(shown).into_any_element()
        };
        let (own, entry) = (self.lane.clone(), group.entry.clone());
        let says = move |cx: &mut App| entries::text_of(&own, &entry, cx);
        if !self.lane.live {
            let piece = self.lane.piece_within(&group.key, version, draw);
            return Made {
                pieces: vec![piece.says(says)],
                ..Made::default()
            };
        }
        let lane = self.lane.clone();
        let row = Row {
            key: lane.key(&group.key),
            name: group.key.clone(),
            sums: false,
            draw: Rc::new(move |window, cx| draw(&lane, window, cx)),
        };
        Made {
            pieces: vec![self.moving(group, &row, true, version).says(says)],
            rows: vec![row],
            ..Made::default()
        }
    }

    /// A row of a group while its reply runs, as a piece. The `first` one has those that fold away
    /// over it.
    fn moving(&self, group: &Group, row: &Row, first: bool, version: u64) -> Piece {
        let (lane, group) = (self.lane.clone(), group.key.clone());
        let (key, row) = (row.key.clone(), row.clone());
        Piece::new(key, version, move |window, cx| {
            moves::row(&lane, &group, &row, first, window, cx)
        })
    }

    fn row(&self, group: &Group, calls: &Calls) -> rows::Group {
        rows::Group {
            key: group.key.clone(),
            stamp: group.stamp,
            shown: calls.shown.as_slice().into(),
            all: calls.all.as_slice().into(),
        }
    }

    /// A group of Work history: its row, and its calls once it is open.
    fn calls(&self, group: &Group, calls: &Calls, cx: &App) -> Vec<Piece> {
        let open = self.lane.is_open(&group.key, cx);
        let (row, above) = (self.row(group, calls), self.above);
        let made_of = version((group.stamp, open, self.message.status as u8));
        let draw = move |lane: &Rc<Lane>, window: &mut Window, cx: &mut App| {
            let row = row.row(lane, window, cx);
            div().w_full().pt(px(above)).child(row).into_any_element()
        };
        let mut pieces = vec![self.lane.piece_within(&group.key, made_of, draw)];
        if open {
            pieces.extend(self.cards(&group.key, &calls.shown, cx));
        }
        pieces
    }

    /// The calls of an open group, beside the line that runs down from its icon.
    fn cards(&self, group: &SharedString, calls: &[usize], cx: &App) -> Vec<Piece> {
        let opens = opened::open_of(&self.lane.of.message, &self.lane.opens, "tool:", cx);
        let (count, within) = (calls.len(), version(group));
        let cards = calls.iter().enumerate().filter_map(|(place, at)| {
            let (at, tool) = (*at, (self.tools)(*at)?);
            let open = opens.contains(&tool.id);
            let of = (
                within,
                at,
                tool.revision,
                open.then_some(self.generation),
                place == 0,
                place + 1 == count,
            );
            let made_of = version((of, self.message.status as u8));
            // They follow the group's own row.
            let known = self.before.get(place + 1);
            if let Some(known) = known.filter(|known| known.version == made_of) {
                return Some(known.clone());
            }
            // The call that holds sub-agents lists them itself, one row each.
            let holds = tool.category == Category::Agent && !tool.agents.is_empty();
            let name = match at {
                NESTED => format!("{group}/nested"),
                at => format!("{group}/{at}"),
            };
            let group = group.clone();
            let draw = move |lane: &Rc<Lane>, window: &mut Window, cx: &mut App| {
                let card = match holds {
                    true => rows::agents(lane, at, window, cx),
                    false => rows::card(lane, at, window, cx),
                };
                let card = rows::beside_line(card, place == 0, place + 1 == count, cx);
                moves::revealed(lane.opened_at(&group, cx), card, window, cx)
            };
            let piece = self.lane.piece_within(name, made_of, draw);
            Some(match holds {
                true => piece,
                false => piece.says(self.held(at)),
            })
        });
        cards.collect()
    }

    /// Tells what the call at `at` holds as text, while it is open.
    fn held(&self, at: usize) -> impl Fn(&mut App) -> Vec<Said> + use<> {
        let lane = self.lane.clone();
        move |cx| body::said(&lane, at, cx)
    }

    /// A group of a reply that runs: what its folded calls came to, then the others, one row each.
    fn live(&self, group: &Group, work: &Work, hold: Option<&(usize, Piece)>, cx: &App) -> Made {
        let mut made = Made::default();
        let folds = work.folds(&self.lane.name);
        let Some(fold) = folds.and_then(|folds| folds.of(&group.key)) else {
            return made;
        };
        let id = |at: usize| {
            (self.tools)(at)
                .map(|tool| tool.id.clone())
                .unwrap_or_default()
        };
        let mut unfolded = false;
        for (place, item) in fold.items().into_iter().enumerate() {
            // The room below the calls of an open summary is more than that, and takes its place.
            let above = match place {
                0 => self.above,
                _ if std::mem::take(&mut unfolded) => 0.,
                _ => ROWS,
            };
            let over = move |shown: AnyElement| {
                div().w_full().pt(px(above)).child(shown).into_any_element()
            };
            let lane = self.lane.clone();
            let (part, name, made_of, draw): (_, _, _, Draw) = match item {
                Item::Summary => {
                    let row = rows::Group {
                        stamp: version((group.stamp, fold.folded().len(), fold.runs_again())),
                        shown: Rc::new([]),
                        ..self.row(group, &Calls::default())
                    };
                    (
                        // It takes the row of the call that folded first.
                        format!("call:{}", id(fold.first().unwrap_or(0))),
                        group.key.clone(),
                        version((row.stamp, self.lane.is_open(&group.key, cx))),
                        Rc::new(move |window, cx| over(row.row(&lane, window, cx))),
                    )
                }
                Item::More(count) => (
                    "more".to_owned(),
                    format!("{}/more", group.key).into(),
                    count as u64,
                    Rc::new(move |_, cx| over(rows::more(count, cx))),
                ),
                Item::Call(at) | Item::Again(at) => {
                    let Some(tool) = (self.tools)(at) else {
                        continue;
                    };
                    let kind = match item {
                        Item::Again(_) => "again",
                        _ => "call",
                    };
                    let (part, name) = (format!("{kind}:{}", tool.id), call_name(tool));
                    if let Some((_, hold)) = hold.filter(|(call, _)| *call == at) {
                        let (draw, made_of) = (hold.draw.clone(), hold.version);
                        let draw: Draw = Rc::new(move |window, cx| over(draw(window, cx)));
                        (part, name, made_of, draw)
                    } else {
                        // What its sub-agents do shows below it.
                        let child = work.latest_of(tool.agents.iter());
                        let revision = |at| tool_at(self.message, at).map(|tool| tool.revision);
                        let child = child.map(|at| (at, revision(at)));
                        let shows = self.lane.is_open(&live_name(tool), cx);
                        let shows = shows.then_some(self.generation);
                        let made_of = version((tool.revision, child, shows, above as u8));
                        let draw: Draw =
                            Rc::new(move |window, cx| over(rows::live(&lane, at, window, cx)));
                        (part, name, made_of, draw)
                    }
                }
            };
            let row = Row {
                key: self.lane.key(format_args!("{}/{part}", group.key)),
                name,
                sums: item == Item::Summary,
                draw,
            };
            let piece = self.moving(group, &row, place == 0, made_of);
            made.pieces.push(match item {
                Item::Call(at) | Item::Again(at) => piece.says(self.held(at)),
                _ => piece,
            });
            made.rows.push(row);
            if item == Item::Summary && self.lane.is_open(&group.key, cx) {
                let folded = fold.folded();
                made.pieces.extend(self.cards(&group.key, &folded, cx));
                unfolded = true;
            }
        }
        made
    }
}
